import { openingHand } from "../lib/openingHand";
import { subscribeGame } from "../lib/gameSubscription";
import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Lock, RotateCcw } from "lucide-react";
import { api, events } from "../lib/tauri";
import { normalizeMulliganRank } from "../lib/mulligan";
import {
  isDiscoverPinnableTarget,
  resolveEscapeAction,
  resolvePinToggleAction,
} from "../lib/pinnedDiscoverPreview";
import { findDeckStatById, isSameDeckStat } from "../lib/deckRecord";
import {
  applyOverlayTheme,
  normalizeOverlayThemeMode,
  normalizeThemeMode,
  subscribeSystemTheme,
} from "../lib/theme";
import {
  type AppSettings,
  type CardInfo,
  type DeckStatSummary,
  type DiscoverPoolPreview,
  type FpsMetrics,
  type GameStateSnapshot,
  type HearthPilotState,
  type MulliganLookupResult,
  type OverlayLayout,
  type PanelPosition,
  type RecorderStatus,
} from "../types/tracker";
import { type HoverMeta, type HoverItem } from "./targets";
import { type RefreshNote, MulliganPanel } from "./MulliganPanel";
import { TimerPanel } from "./TimerPanel";
import { StatusPanels } from "./StatusPanels";
import { PlayerPanel } from "./PlayerPanel";
import { OpponentPanel } from "./OpponentPanel";
import { BoardPanels } from "./BoardPanels";
import { HearthPilotPanel } from "./HearthPilotPanel";
import { AiAdvisorPanel } from "./AiAdvisorPanel";
import { HoverPreview } from "./HoverPreview";

export const OverlayApp: React.FC = () => {
  const [state, setState] = useState<GameStateSnapshot | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [recorderStatus, setRecorderStatus] = useState<RecorderStatus | null>(null);
  const [fpsMetrics, setFpsMetrics] = useState<FpsMetrics | null>(null);
  const [hpState, setHpState] = useState<HearthPilotState | null>(null);
  const [hovered, setHovered] = useState<HoverItem | null>(null);
  const [cachedRenderSrc, setCachedRenderSrc] = useState<Record<string, string>>({});
  const [relatedCards, setRelatedCards] = useState<CardInfo[]>([]);
  const [hoveredDiscover, setHoveredDiscover] = useState<{
    targetKey: string;
    pool: DiscoverPoolPreview;
  } | null>(null);
  const [pinnedPreview, setPinnedPreview] = useState<{
    targetKey: string;
    item: HoverItem;
    pool: DiscoverPoolPreview;
  } | null>(null);
  const [pinnedHoveredCandidate, setPinnedHoveredCandidate] = useState<CardInfo | null>(null);
  const [activeDeckStats, setActiveDeckStats] = useState<DeckStatSummary | null>(null);
  const [mulliganLookup, setMulliganLookup] = useState<MulliganLookupResult | null>(null);
  const [mulliganRev, setMulliganRev] = useState(0);
  const [mulliganRankMenuOpen, setMulliganRankMenuOpen] = useState(false);
  const [mulliganRefreshNote, setMulliganRefreshNote] = useState<RefreshNote | null>(null);
  const mulliganLookupSeqRef = useRef(0);
  const deckStatsReqSeqRef = useRef(0);
  const activeDeckIdRef = useRef<string | null>(null);
  activeDeckIdRef.current = state?.activeDeckId ?? null;

  const refreshActiveDeckStats = useCallback((deckIdOverride?: string | null) => {
    const targetDeckId =
      deckIdOverride !== undefined ? deckIdOverride : activeDeckIdRef.current;
    const seq = ++deckStatsReqSeqRef.current;
    if (!targetDeckId) {
      setActiveDeckStats((prev) => (prev === null ? prev : null));
      return;
    }
    api
      .getMatchStats(null)
      .then((overview) => {
        if (seq !== deckStatsReqSeqRef.current) return;
        const matched = findDeckStatById(overview?.byDeck, targetDeckId);
        setActiveDeckStats((prev) => (isSameDeckStat(prev, matched) ? prev : matched));
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    refreshActiveDeckStats(state?.activeDeckId ?? null);
  }, [state?.activeDeckId, state?.inGame, refreshActiveDeckStats]);

  // Sync overlay theme (defaults to graphite dark; supports independent light or follow-main)
  useEffect(() => {
    const ovTheme = normalizeOverlayThemeMode(settings?.overlayTheme);
    const mainTheme = normalizeThemeMode(settings?.themeMode);
    applyOverlayTheme(ovTheme, mainTheme);
    if (ovTheme === "follow" && mainTheme === "system") {
      return subscribeSystemTheme(() => {
        applyOverlayTheme("follow", "system");
      });
    }
  }, [settings?.overlayTheme, settings?.themeMode]);

  const interactiveTargetsRef = useRef<Map<string, HTMLElement>>(new Map());
  const scrollContainersRef = useRef<Map<string, HTMLElement>>(new Map());
  const interactiveHotspotRef = useRef(false);
  const lastCursorPosRef = useRef<{ inside: boolean; x: number; y: number } | null>(null);
  const activeDragRef = useRef(false);
  const lastNativeWheelAtRef = useRef(0);
  const relatedCacheRef = useRef<Map<string, CardInfo[]>>(new Map());
  const discoverCacheRef = useRef<Map<string, DiscoverPoolPreview | null>>(new Map());
  const hoveredDiscoverRef = useRef<{ targetKey: string; pool: DiscoverPoolPreview } | null>(null);
  const pinnedPreviewRef = useRef<{
    targetKey: string;
    item: HoverItem;
    pool: DiscoverPoolPreview;
  } | null>(null);
  const discoverContextRef = useRef<{
    showDiscoverPool: boolean;
    playerClass?: string;
    opponentClass?: string;
    gameFormat?: string;
    activeDeckId?: string | null;
    cardDbVersion: number;
  }>({
    showDiscoverPool: true,
    cardDbVersion: 0,
  });

  const syncInteractiveHotspot = useCallback(() => {
    if (activeDragRef.current) return;
    const cursor = lastCursorPosRef.current;
    if (!cursor || !cursor.inside) {
      if (interactiveHotspotRef.current) {
        interactiveHotspotRef.current = false;
        api.setOverlayInteractive(false).catch(() => {});
      }
      return;
    }

    let overInteractive = false;
    for (const el of interactiveTargetsRef.current.values()) {
      const r = el.getBoundingClientRect();
      if (
        r.width > 0 &&
        r.height > 0 &&
        cursor.x >= r.left - 2 &&
        cursor.x <= r.right + 2 &&
        cursor.y >= r.top - 2 &&
        cursor.y <= r.bottom + 2
      ) {
        overInteractive = true;
        break;
      }
    }
    if (overInteractive !== interactiveHotspotRef.current) {
      interactiveHotspotRef.current = overInteractive;
      api.setOverlayInteractive(overInteractive).catch(() => {});
    }
  }, []);

  const handleDragStateChange = useCallback((dragging: boolean) => {
    activeDragRef.current = dragging;
    if (dragging) {
      setHovered(null);
      if (!interactiveHotspotRef.current) {
        interactiveHotspotRef.current = true;
        api.setOverlayInteractive(true).catch(() => {});
      }
    } else if (interactiveHotspotRef.current) {
      interactiveHotspotRef.current = false;
      api.setOverlayInteractive(false).catch(() => {});
    }
  }, []);

  const registerInteractiveTarget = useCallback(
    (key: string) => (el: HTMLElement | null) => {
      if (el) {
        interactiveTargetsRef.current.set(key, el);
      } else {
        interactiveTargetsRef.current.delete(key);
      }
    },
    []
  );

  const registerScrollContainer = useCallback(
    (key: string) => (el: HTMLElement | null) => {
      if (el) {
        scrollContainersRef.current.set(key, el);
      } else {
        scrollContainersRef.current.delete(key);
      }
    },
    []
  );

  const activePreviewCardId = useMemo(() => {
    if (pinnedPreview) {
      if (pinnedHoveredCandidate) return pinnedHoveredCandidate.cardId;
      if (pinnedPreview.item.kind === "card") return pinnedPreview.item.cardId;
      if (pinnedPreview.item.kind === "oppHand") {
        return pinnedPreview.item.hand.revealedCardId || pinnedPreview.item.hand.creatorCardId || null;
      }
      return null;
    }
    if (!hovered) return null;
    if (hovered.kind === "card") return hovered.cardId;
    if (hovered.kind === "oppHand") {
      return hovered.hand.revealedCardId || hovered.hand.creatorCardId || null;
    }
    return null;
  }, [pinnedPreview, pinnedHoveredCandidate, hovered]);

  // Cache local card render art for hovered card or pinned preview / hovered candidate
  useEffect(() => {
    const cid = activePreviewCardId;
    if (!cid || cid.startsWith("ENT_") || cachedRenderSrc[cid]) return;
    let active = true;
    api
      .getCardArtPath(cid, "render")
      .then((localPath) => {
        if (active && localPath) {
          setCachedRenderSrc((prev) => ({ ...prev, [cid]: convertFileSrc(localPath) }));
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [activePreviewCardId, cachedRenderSrc]);

  // Fetch related / sideboard cards on hover (with in-memory cache)
  useEffect(() => {
    const showRelated = settings?.showRelatedCards ?? true;
    const cid =
      hovered?.kind === "card"
        ? hovered.cardId
        : hovered?.kind === "oppHand"
          ? hovered.hand.revealedCardId ?? null
          : null;
    if (!showRelated || !cid || cid.startsWith("ENT_")) {
      setRelatedCards([]);
      return;
    }
    const cached = relatedCacheRef.current.get(cid);
    if (cached) {
      setRelatedCards(cached);
      return;
    }
    let active = true;
    api
      .getRelatedCards(cid)
      .then((list) => {
        relatedCacheRef.current.set(cid, list);
        if (active) setRelatedCards(list);
      })
      .catch(() => {
        if (active) setRelatedCards([]);
      });
    return () => {
      active = false;
    };
  }, [hovered, settings?.showRelatedCards, state?.activeDeckId]);

  // Reset related cache when active deck changes (sideboards may differ)
  useEffect(() => {
    relatedCacheRef.current.clear();
  }, [state?.activeDeckId]);

  // C7: Track card DB revision + match changes + async request generation so Discover cache
  // never serves stale pools across Casual format switches or pre-download empty lookups.
  const [cardDbVersion, setCardDbVersion] = useState(0);
  const discoverReqGenRef = useRef(0);
  const prevInGameRef = useRef(false);

  useEffect(() => {
    const nowInGame = Boolean(state?.inGame);
    if (nowInGame && !prevInGameRef.current) {
      discoverCacheRef.current.clear();
    }
    prevInGameRef.current = nowInGame;
  }, [state?.inGame]);

  useEffect(() => {
    discoverCacheRef.current.clear();
    setPinnedPreview(null);
    setPinnedHoveredCandidate(null);
  }, [state?.activeDeckId, state?.gameFormat, cardDbVersion]);

  useEffect(() => {
    if (settings?.showDiscoverPool === false) {
      setPinnedPreview(null);
      setPinnedHoveredCandidate(null);
    }
  }, [settings?.showDiscoverPool]);

  const hoveredDiscoverInfo =
    hovered?.targetKey && hoveredDiscover?.targetKey === hovered.targetKey
      ? hoveredDiscover.pool
      : null;

  hoveredDiscoverRef.current = hoveredDiscover;
  pinnedPreviewRef.current = pinnedPreview;
  discoverContextRef.current = {
    showDiscoverPool: settings?.showDiscoverPool ?? true,
    playerClass: state?.playerClass,
    opponentClass: state?.opponentClass,
    gameFormat: state?.gameFormat,
    activeDeckId: state?.activeDeckId,
    cardDbVersion,
  };

  // On-demand Discover pool preview when hovering:
  // 1) Local player's pre-play hand/deck card (to decide whether to play it)
  // 2) Opponent's unrevealed hand card generated by a Discover/random creator (to play around it)
  useEffect(() => {
    const showDiscover = settings?.showDiscoverPool ?? true;
    const targetKey = hovered?.targetKey ?? null;
    if (!showDiscover || !hovered || !targetKey) {
      setHoveredDiscover(null);
      return;
    }

    let cid: string | null = null;
    let heroClass: string | undefined;
    if (hovered.kind === "card" && (hovered.discoverOwner === "player" || hovered.isHandCard)) {
      cid = hovered.cardId;
      heroClass = state?.playerClass;
    } else if (
      hovered.kind === "oppHand" &&
      !hovered.hand.revealedCardId &&
      hovered.hand.creatorCardId
    ) {
      cid = hovered.hand.creatorCardId;
      heroClass = state?.opponentClass;
    }

    if (!cid || cid.startsWith("ENT_")) {
      setHoveredDiscover(null);
      return;
    }
    const cacheKey = `${cid}|${heroClass ?? ""}|${state?.gameFormat ?? ""}|${state?.activeDeckId ?? ""}|v${cardDbVersion}`;
    if (discoverCacheRef.current.has(cacheKey)) {
      const cachedPool = discoverCacheRef.current.get(cacheKey) ?? null;
      setHoveredDiscover((prev) => {
        if (!cachedPool) return null;
        if (prev?.targetKey === targetKey && prev.pool === cachedPool) return prev;
        return { targetKey, pool: cachedPool };
      });
      return;
    }
    const reqGen = ++discoverReqGenRef.current;
    let active = true;
    api
      .queryDiscoverPool(cid, heroClass, state?.gameFormat)
      .then((pool) => {
        if (reqGen !== discoverReqGenRef.current || !active) return;
        // Only cache non-empty results so pre-download / transient empty lookups re-query cleanly
        if (pool) {
          discoverCacheRef.current.set(cacheKey, pool);
          setHoveredDiscover({ targetKey, pool });
        } else {
          setHoveredDiscover(null);
        }
      })
      .catch(() => {
        if (reqGen === discoverReqGenRef.current && active) {
          setHoveredDiscover(null);
        }
      });
    return () => {
      active = false;
    };
  }, [
    hovered,
    settings?.showDiscoverPool,
    state?.playerClass,
    state?.opponentClass,
    state?.gameFormat,
    state?.activeDeckId,
    cardDbVersion,
  ]);

  const hitTargetsRef = useRef<Map<string, { el: HTMLElement; meta: HoverMeta }>>(new Map());
  const [saveError, setSaveError] = useState(false);

  // Expose any currently hovered Discover-capable card as an interactive hotspot so double-click
  // works reliably even when overlay_position_locked === true (full click-through mode), and
  // immediately re-sync click-through when the pool arrives or pinned preview closes.
  useEffect(() => {
    const targetKey = hovered?.targetKey ?? null;
    if (targetKey && isDiscoverPinnableTarget(hovered, hoveredDiscoverInfo)) {
      const el = hitTargetsRef.current.get(targetKey)?.el ?? null;
      if (el) {
        interactiveTargetsRef.current.set("pinnable-discover-target", el);
      } else {
        interactiveTargetsRef.current.delete("pinnable-discover-target");
      }
    } else {
      interactiveTargetsRef.current.delete("pinnable-discover-target");
    }
    syncInteractiveHotspot();
    return () => {
      interactiveTargetsRef.current.delete("pinnable-discover-target");
    };
  }, [hovered, hoveredDiscoverInfo, pinnedPreview, syncInteractiveHotspot]);

  const registerTarget = useCallback(
    (key: string, meta: HoverMeta) => (el: HTMLElement | null) => {
      if (el) {
        hitTargetsRef.current.set(key, { el, meta });
      } else {
        hitTargetsRef.current.delete(key);
      }
    },
    []
  );

  useEffect(() => {
    const game = subscribeGame(events.onGameState, api.getGameState, setState);
    void game.refresh().catch(console.error);
    const prefs = subscribeGame(events.onSettingsUpdated, api.getSettings, setSettings);
    void prefs.refresh().catch(() => setSaveError(true));
    const onSaveError = () => setSaveError(true);
    const onNativeWheel = () => {
      lastNativeWheelAtRef.current = performance.now();
    };
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
    };
    const onDblClick = (e: MouseEvent) => {
      if (!discoverContextRef.current.showDiscoverPool) return;
      const targetEl = e.target as HTMLElement | null;
      if (targetEl?.closest("[data-pinned-discover='true']")) {
        return;
      }

      let matched: { key: string; el: HTMLElement; meta: HoverMeta } | null = null;
      if (targetEl instanceof Node) {
        for (const [key, entry] of hitTargetsRef.current.entries()) {
          if (entry.el.contains(targetEl)) {
            matched = { key, el: entry.el, meta: entry.meta };
            break;
          }
        }
      }
      if (!matched) {
        for (const [key, entry] of hitTargetsRef.current.entries()) {
          const rect = entry.el.getBoundingClientRect();
          if (
            rect.width > 0 &&
            rect.height > 0 &&
            e.clientX >= rect.left &&
            e.clientX <= rect.right &&
            e.clientY >= rect.top &&
            e.clientY <= rect.bottom
          ) {
            let clipped = false;
            for (const container of scrollContainersRef.current.values()) {
              if (container.contains(entry.el)) {
                const cr = container.getBoundingClientRect();
                if (
                  e.clientX < cr.left ||
                  e.clientX > cr.right ||
                  e.clientY < cr.top ||
                  e.clientY > cr.bottom
                ) {
                  clipped = true;
                }
                break;
              }
            }
            if (!clipped) {
              matched = { key, el: entry.el, meta: entry.meta };
              break;
            }
          }
        }
      }
      if (!matched) return;

      let pool: DiscoverPoolPreview | null =
        hoveredDiscoverRef.current?.targetKey === matched.key
          ? hoveredDiscoverRef.current.pool
          : null;
      if (!pool) {
        const ctx = discoverContextRef.current;
        let cid: string | null = null;
        let heroClass: string | undefined;
        if (
          matched.meta.kind === "card" &&
          (matched.meta.discoverOwner === "player" || matched.meta.isHandCard)
        ) {
          cid = matched.meta.cardId;
          heroClass = ctx.playerClass;
        } else if (
          matched.meta.kind === "oppHand" &&
          !matched.meta.hand.revealedCardId &&
          matched.meta.hand.creatorCardId
        ) {
          cid = matched.meta.hand.creatorCardId;
          heroClass = ctx.opponentClass;
        }
        if (cid && !cid.startsWith("ENT_")) {
          const cacheKey = `${cid}|${heroClass ?? ""}|${ctx.gameFormat ?? ""}|${ctx.activeDeckId ?? ""}|v${ctx.cardDbVersion}`;
          pool = discoverCacheRef.current.get(cacheKey) ?? null;
        }
      }

      if (!isDiscoverPinnableTarget(matched.meta, pool) || !pool) return;

      e.preventDefault();
      const action = resolvePinToggleAction(pinnedPreviewRef.current?.targetKey, matched.key);
      if (action === "unpin") {
        setPinnedPreview(null);
        setPinnedHoveredCandidate(null);
        return;
      }
      const r = matched.el.getBoundingClientRect();
      const rectSnapshot = {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
        width: r.width,
        height: r.height,
        x: r.x,
        y: r.y,
        toJSON: () => ({}),
      } as DOMRect;
      setPinnedPreview({
        targetKey: matched.key,
        item: { ...matched.meta, rect: rectSnapshot, targetKey: matched.key },
        pool,
      });
      setPinnedHoveredCandidate(null);
    };
    window.addEventListener("hearthlens-settings-error", onSaveError);
    window.addEventListener("wheel", onNativeWheel, { passive: true, capture: true });
    window.addEventListener("contextmenu", onContextMenu, { capture: true });
    window.addEventListener("dblclick", onDblClick, { capture: true });
    api.getRecorderStatus().then(setRecorderStatus).catch(console.error);
    api.getFpsMetrics().then(setFpsMetrics).catch(console.error);
    api.getHearthPilotState().then(setHpState).catch(() => {});

    const unlisteners = [
      events.onRecorderStatus(setRecorderStatus),
      events.onFpsMetrics(setFpsMetrics),
      events.onHearthPilotState(setHpState),
      events.onCardDbUpdated(() => {
        setCardDbVersion((v) => v + 1);
      }),
      events.onMatchesUpdated(() => {
        refreshActiveDeckStats();
      }),
      events.onCursorPos((cursor) => {
        lastCursorPosRef.current = cursor;
        if (activeDragRef.current) {
          setHovered(null);
          return;
        }
        if (!cursor.inside) {
          setHovered(null);
          syncInteractiveHotspot();
          return;
        }

        // Toggle click-through off ONLY while cursor is directly over any registered interactive hotspot
        syncInteractiveHotspot();

        // When cursor is inside the pinned discover preview, do not let background cards underneath
        // overwrite the hovered target or steal the pinnable hotspot.
        const pinnedEl = interactiveTargetsRef.current.get("pinned-discover-preview");
        if (pinnedEl) {
          const pr = pinnedEl.getBoundingClientRect();
          if (
            pr.width > 0 &&
            pr.height > 0 &&
            cursor.x >= pr.left &&
            cursor.x <= pr.right &&
            cursor.y >= pr.top &&
            cursor.y <= pr.bottom
          ) {
            setHovered(null);
            return;
          }
        }

        let found: HoverItem | null = null;
        for (const [key, { el, meta }] of hitTargetsRef.current.entries()) {
          const rect = el.getBoundingClientRect();
          if (
            rect.width > 0 &&
            rect.height > 0 &&
            cursor.x >= rect.left &&
            cursor.x <= rect.right &&
            cursor.y >= rect.top &&
            cursor.y <= rect.bottom
          ) {
            // Skip elements scrolled outside their visible scroll container viewport
            let clipped = false;
            for (const container of scrollContainersRef.current.values()) {
              if (container.contains(el)) {
                const cr = container.getBoundingClientRect();
                if (
                  cursor.x < cr.left ||
                  cursor.x > cr.right ||
                  cursor.y < cr.top ||
                  cursor.y > cr.bottom
                ) {
                  clipped = true;
                }
                break;
              }
            }
            if (!clipped) {
              found = { ...meta, rect, targetKey: key };
              break;
            }
          }
        }
        setHovered(found);
      }),
      events.onMouseWheel((ev) => {
        // Avoid double-scrolling when click-through is temporarily off (live-drag surface)
        // and WebView2 already delivered a native DOM wheel event.
        if (performance.now() - lastNativeWheelAtRef.current < 80) return;
        // Scroll whichever registered scroll container the cursor is hovering over, keeping click-through intact
        for (const container of scrollContainersRef.current.values()) {
          const r = container.getBoundingClientRect();
          if (
            r.width > 0 &&
            r.height > 0 &&
            ev.x >= r.left &&
            ev.x <= r.right &&
            ev.y >= r.top &&
            ev.y <= r.bottom
          ) {
            container.scrollTop -= (ev.delta / 120) * 48;
            break;
          }
        }
      }),
    ];

    return () => {
      game.close();
      prefs.close();
      window.removeEventListener("hearthlens-settings-error", onSaveError);
      window.removeEventListener("wheel", onNativeWheel, true);
      window.removeEventListener("contextmenu", onContextMenu, true);
      window.removeEventListener("dblclick", onDblClick, true);
      unlisteners.forEach((p) => p.then((fn) => fn()));
    };
  }, [syncInteractiveHotspot, refreshActiveDeckStats]);

  // Keep optimistic coordinates separate from authoritative settings. A theme
  // event or an earlier drag acknowledgement cannot replace a newer edit.
  const pending = useRef<Partial<OverlayLayout>>({});
  const [draft, setDraft] = useState<Partial<OverlayLayout>>({});
  const timer = useRef<number | undefined>(undefined);
  const inFlight = useRef<{ patch: Partial<OverlayLayout>; saved: Promise<AppSettings> } | null>(null);
  const layoutEpoch = settings?.layoutEpoch ?? 0;
  const draftEpoch = useRef(layoutEpoch);
  useLayoutEffect(() => {
    if (draftEpoch.current === layoutEpoch) return;
    draftEpoch.current = layoutEpoch;
    window.clearTimeout(timer.current);
    pending.current = {};
    setDraft({});
    setSaveError(false);
  }, [layoutEpoch]);

  const flushLayout = useCallback(async () => {
    window.clearTimeout(timer.current);
    const patch = pending.current;
    if (!Object.keys(patch).length) return;
    try {
      if (inFlight.current?.patch !== patch) {
        const epoch = draftEpoch.current;
        inFlight.current = {
          patch,
          saved: api.patchSettings({ layout: patch, ...(epoch ? { layoutEpoch: epoch } : {}) }),
        };
      }
      const saved = await inFlight.current.saved;
      setSettings(saved);
      if (pending.current === patch) {
        pending.current = {};
        setDraft({});
        setSaveError(false);
      }
    } catch {
      // A superseded drag no longer needs a retry.
      if (pending.current !== patch) return;
      setSaveError(true);
      throw new Error("布局保存失败");
    } finally {
      if (inFlight.current?.patch === patch) inFlight.current = null;
    }
  }, []);

  useEffect(() => {
    const finish = () => { void flushLayout().catch(() => {}); };
    window.addEventListener("pagehide", finish);
    return () => {
      window.removeEventListener("pagehide", finish);
      window.clearTimeout(timer.current);
    };
  }, [flushLayout]);

  const handlePanelMove = (key: keyof OverlayLayout, pos: PanelPosition) => {
    // A drag may still own the mouse after a different profile was applied.
    if (draftEpoch.current !== layoutEpoch) return;
    pending.current = { ...pending.current, [key]: pos };
    setDraft(pending.current);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => { void flushLayout().catch(() => {}); }, 250);
  };

  const locked = settings?.overlayLocked ?? true;
  const positionLocked = settings?.overlayPositionLocked ?? false;
  const scale = settings?.overlayScale ?? 1.0;
  const opacity = settings?.overlayOpacity ?? 0.78;
  const blur = settings?.overlayBlur ?? 14;

  const showMulliganGuide = settings?.showMulliganGuide ?? true;
  const mulliganRank = normalizeMulliganRank(settings?.mulliganRank);

  const handleSelectMulliganRank = useCallback(async (nextRank: string) => {
    setMulliganRankMenuOpen(false);
    try {
      const updated = await api.setMulliganRank(nextRank);
      setSettings(updated);
    } catch (e) {
      console.error("Failed to switch mulligan rank:", e);
    }
  }, []);

  const { cards: openingHandCards, hasCoin: hasCoinInHand } = useMemo(
    () => openingHand(state?.playerHand),
    [state?.playerHand]
  );

  // Lookup cached mulligan guide (0ms SQLite) + optional silent live matchup fetch during MULLIGAN decision
  const inMulliganDecision = Boolean(
    state?.inGame && state.phase === "MULLIGAN" && !state.localMulliganDone
  );
  useEffect(() => {
    if (!showMulliganGuide || !inMulliganDecision || !state?.activeDeckId) {
      if (!inMulliganDecision) {
        setMulliganLookup(null);
        setMulliganRefreshNote(null);
        setMulliganRankMenuOpen(false);
      }
      return;
    }

    const coinMode: "first" | "coin" =
      state.wentFirst === false || hasCoinInHand ? "coin" : "first";
    const oppClass = state.opponentClass ? state.opponentClass.toUpperCase() : "ALL";
    const formatOverride =
      state.gameFormat === "WILD" ? 1 : state.gameFormat === "STANDARD" ? 2 : null;
    const seq = ++mulliganLookupSeqRef.current;

    let active = true;
    api
      .lookupMulliganGuide(state.activeDeckId, {
        formatOverride,
        rankBracket: mulliganRank,
        coinMode,
        opponentClass: oppClass,
      })
      .then((res) => {
        if (!active || seq !== mulliganLookupSeqRef.current) return;
        if (res.refreshState === "disabled" || res.refreshState === "error") {
          setMulliganRefreshNote({
            status: res.refreshState,
            text: res.refreshMessage || "云端留牌同步接入中；已缓存数据仍可正常查看。",
          });
        } else {
          setMulliganRefreshNote(null);
        }
        setMulliganLookup(res);
      })
      .catch(() => {
        if (!active || seq !== mulliganLookupSeqRef.current) return;
        setMulliganLookup(null);
      });

    return () => {
      active = false;
    };
  }, [
    showMulliganGuide,
    inMulliganDecision,
    state?.activeDeckId,
    state?.gameFormat,
    state?.wentFirst,
    state?.opponentClass,
    hasCoinInHand,
    mulliganRank,
    mulliganRev,
  ]);

  const defaultPlayerAtkPos: PanelPosition = {
    x: Math.max(16, window.innerWidth - 380),
    y: Math.max(200, Math.round(window.innerHeight * 0.66)),
  };
  const defaultOpponentAtkPos: PanelPosition = {
    x: Math.max(16, window.innerWidth - 380),
    y: Math.max(100, Math.round(window.innerHeight * 0.22)),
  };
  const defaultRecIndicatorPos: PanelPosition = {
    x: Math.max(16, Math.round(window.innerWidth / 2 - 260)),
    y: 14,
  };
  const defaultFpsMonitorPos: PanelPosition = { x: 16, y: 14 };
  const defaultPlayerCountersPos: PanelPosition = {
    x: 272,
    y: Math.max(240, Math.round(window.innerHeight * 0.74)),
  };
  const defaultOpponentCountersPos: PanelPosition = {
    x: 272,
    y: Math.max(80, Math.round(window.innerHeight * 0.14)),
  };
  const defaultDiscoverPoolPos: PanelPosition = {
    x: 272,
    y: Math.max(140, Math.round(window.innerHeight * 0.26)),
  };
  const defaultMulliganGuidePos: PanelPosition = {
    x: Math.max(16, Math.round(window.innerWidth / 2 - 210)),
    y: Math.max(96, Math.round(window.innerHeight * 0.16)),
  };
  const defaultHearthPilotPos: PanelPosition = {
    x: 268,
    y: Math.max(120, Math.round(window.innerHeight * 0.22)),
  };
  const defaultAiAdvisorPos: PanelPosition = {
    x: Math.max(16, window.innerWidth - 380),
    y: 180,
  };

  const baseLayout: Required<OverlayLayout> = settings?.layout
    ? {
        ...settings.layout,
        playerAttack: settings.layout.playerAttack ?? defaultPlayerAtkPos,
        opponentAttack: settings.layout.opponentAttack ?? defaultOpponentAtkPos,
        recordingIndicator: settings.layout.recordingIndicator ?? defaultRecIndicatorPos,
        fpsMonitor: settings.layout.fpsMonitor ?? defaultFpsMonitorPos,
        playerCounters: settings.layout.playerCounters ?? defaultPlayerCountersPos,
        opponentCounters: settings.layout.opponentCounters ?? defaultOpponentCountersPos,
        discoverPool: settings.layout.discoverPool ?? defaultDiscoverPoolPos,
        mulliganGuide: settings.layout.mulliganGuide ?? defaultMulliganGuidePos,
        hearthpilotPanel: settings.layout.hearthpilotPanel ?? defaultHearthPilotPos,
        aiAdvisorPanel: settings.layout.aiAdvisorPanel ?? defaultAiAdvisorPos,
      }
    : {
        playerDeck: { x: Math.max(16, window.innerWidth - 260), y: 40 },
        opponentPanel: { x: 16, y: 40 },
        secretPanel: { x: 268, y: 40 },
        turnTimer: { x: Math.max(16, Math.round(window.innerWidth / 2 - 104)), y: 14 },
        playerAttack: defaultPlayerAtkPos,
        opponentAttack: defaultOpponentAtkPos,
        recordingIndicator: defaultRecIndicatorPos,
        fpsMonitor: defaultFpsMonitorPos,
        playerCounters: defaultPlayerCountersPos,
        opponentCounters: defaultOpponentCountersPos,
        discoverPool: defaultDiscoverPoolPos,
        mulliganGuide: defaultMulliganGuidePos,
        hearthpilotPanel: defaultHearthPilotPos,
        aiAdvisorPanel: defaultAiAdvisorPos,
      };

  const layout = { ...baseLayout, ...draft };
  const handleLockNow = useCallback(async () => {
    try {
      await flushLayout();
      const next = await api.setOverlayLocked(true);
      setSettings(next);
      setSaveError(false);
    } catch {
      setSaveError(true);
    }
  }, [flushLayout]);

  const handleResetLayout = useCallback(async () => {
    if (!settings) return;
    const defaultLayout: OverlayLayout = {
      playerDeck: { x: Math.max(16, window.innerWidth - 264), y: 40 },
      opponentPanel: { x: 16, y: 40 },
      secretPanel: { x: 272, y: 40 },
      turnTimer: { x: Math.max(16, Math.round(window.innerWidth / 2 - 104)), y: 14 },
      playerAttack: {
        x: Math.max(16, window.innerWidth - 380),
        y: Math.max(200, Math.round(window.innerHeight * 0.66)),
      },
      opponentAttack: {
        x: Math.max(16, window.innerWidth - 380),
        y: Math.max(100, Math.round(window.innerHeight * 0.22)),
      },
      recordingIndicator: {
        x: Math.max(16, Math.round(window.innerWidth / 2 - 260)),
        y: 14,
      },
      fpsMonitor: { x: 16, y: 14 },
      playerCounters: {
        x: 272,
        y: Math.max(240, Math.round(window.innerHeight * 0.74)),
      },
      opponentCounters: {
        x: 272,
        y: Math.max(80, Math.round(window.innerHeight * 0.14)),
      },
      discoverPool: {
        x: 272,
        y: Math.max(140, Math.round(window.innerHeight * 0.26)),
      },
      mulliganGuide: {
        x: Math.max(16, Math.round(window.innerWidth / 2 - 210)),
        y: Math.max(96, Math.round(window.innerHeight * 0.16)),
      },
      hearthpilotPanel: {
        x: 268,
        y: Math.max(120, Math.round(window.innerHeight * 0.22)),
      },
      aiAdvisorPanel: {
        x: Math.max(16, window.innerWidth - 380),
        y: 180,
      },
    };
    pending.current = defaultLayout;
    setDraft(defaultLayout);
    await flushLayout().catch(() => {});
  }, [settings, flushLayout]);

  useEffect(() => {
    if (locked && !pinnedPreview) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const action = resolveEscapeAction({
        hasPinnedPreview: Boolean(pinnedPreview),
        overlayLocked: locked,
      });
      if (action === "unpin_preview") {
        e.preventDefault();
        setPinnedPreview(null);
        setPinnedHoveredCandidate(null);
      } else if (action === "lock_overlay") {
        handleLockNow();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [locked, pinnedPreview, handleLockNow]);

  const showGameplayPanels =
    !locked || Boolean(state?.inGame) || state?.scene === "GAMEPLAY";

  useEffect(() => {
    if (!showGameplayPanels || !state?.inGame) {
      setPinnedPreview(null);
      setPinnedHoveredCandidate(null);
    }
  }, [showGameplayPanels, state?.inGame]);
  const handleLiveDragEnd = useCallback(() => {
    void flushLayout().catch(() => {});
  }, [flushLayout]);
  const controls = {
    layout,
    locked,
    positionLocked,
    scale,
    onMove: handlePanelMove,
    onDragEnd: handleLiveDragEnd,
    onDragStateChange: handleDragStateChange,
    registerInteractiveTarget,
  };
  const targets = { registerTarget, registerInteractiveTarget, registerScrollContainer };
  const trackingPanels = { controls, state, settings, visible: showGameplayPanels, ...targets };

  return (
    <div
      className={`relative h-screen w-screen overflow-hidden transition-colors ${
        locked ? "bg-transparent" : "bg-black/25 ring-2 ring-inset ring-[#2997ff]/60"
      }`}
      style={
        {
          "--overlay-opacity": opacity,
          "--overlay-blur": `${blur}px`,
        } as React.CSSProperties
      }
    >
      {saveError && (
        <div role="alert" className="pointer-events-none fixed top-16 left-1/2 z-50 -translate-x-1/2 rounded-lg bg-rose-950 px-3 py-2 text-sm text-white">
          设置保存失败，请重试或检查本地数据目录。
        </div>
      )}
      {/* Unlocked mode floating toolbar */}
      {!locked && (
        <div className="fixed top-3 left-1/2 -translate-x-1/2 z-50 flex items-center gap-3 rounded-2xl border border-[var(--accent-border)] bg-[var(--bg-elevated)]/95 px-4 py-2 text-xs text-[var(--text-primary)] shadow-2xl backdrop-blur-xl">
          <span className="font-medium">
            布局编辑模式：拖拽面板顶部移动（按{" "}
            <kbd className="rounded bg-[var(--bg-subtle)] border border-[var(--border)] px-1.5 py-0.5 text-[10px] font-bold text-[var(--text-primary)]">
              Esc
            </kbd>{" "}
            快速锁定）
          </span>
          <button
            onClick={handleResetLayout}
            className="apple-btn-secondary flex items-center gap-1 rounded-xl px-2.5 py-1 text-[11px] font-medium cursor-pointer"
          >
            <RotateCcw className="h-3 w-3" />
            重置位置
          </button>
          <button
            onClick={handleLockNow}
            className="apple-btn-primary flex items-center gap-1 rounded-xl px-3 py-1 text-[11px] font-bold cursor-pointer shadow-sm"
          >
            <Lock className="h-3 w-3" />
            完成并锁定穿透
          </button>
        </div>
      )}

      {showGameplayPanels && (
        <TimerPanel
          controls={controls}
          state={state}
          showCounters={settings?.showCounters ?? true}
          disabledCounters={settings?.disabledCounters ?? []}
          registerTarget={registerTarget}
          registerScrollContainer={registerScrollContainer}
        />
      )}
      <StatusPanels
        controls={controls}
        settings={settings}
        recorderStatus={recorderStatus}
        fpsMetrics={fpsMetrics}
        showGameplayPanels={showGameplayPanels}
      />
      <PlayerPanel {...trackingPanels} activeDeckStats={activeDeckStats} />
      <OpponentPanel {...trackingPanels} />
      {showGameplayPanels && (
        <BoardPanels
          controls={controls}
          state={state}
          registerTarget={registerTarget}
          registerScrollContainer={registerScrollContainer}
        />
      )}
      <HearthPilotPanel
        controls={controls}
        state={state}
        settings={settings}
        hpState={hpState}
        visible={showGameplayPanels}
        registerInteractiveTarget={registerInteractiveTarget}
        registerScrollContainer={registerScrollContainer}
      />
      <AiAdvisorPanel
        controls={controls}
        state={state}
        settings={settings}
        visible={showGameplayPanels}
        registerInteractiveTarget={registerInteractiveTarget}
        registerScrollContainer={registerScrollContainer}
      />
      {showGameplayPanels && showMulliganGuide && (
        <MulliganPanel
          controls={controls}
          state={state}
          openingHandCards={openingHandCards}
          mulliganLookup={mulliganLookup}
          mulliganRefreshNote={mulliganRefreshNote}
          mulliganRank={mulliganRank}
          mulliganRankMenuOpen={mulliganRankMenuOpen}
          handleSelectMulliganRank={handleSelectMulliganRank}
          onToggleMenu={() => setMulliganRankMenuOpen((v) => !v)}
          onRetry={() => {
            setMulliganRefreshNote(null);
            setMulliganRev((v) => v + 1);
          }}
          registerTarget={registerTarget}
          registerInteractiveTarget={registerInteractiveTarget}
        />
      )}
      {pinnedPreview ? (
        <HoverPreview
          hovered={pinnedPreview.item}
          locale={settings?.locale ?? "zhCN"}
          cachedRenderSrc={cachedRenderSrc}
          relatedCards={[]}
          hoveredDiscoverInfo={pinnedPreview.pool}
          showRelatedCards={false}
          pinned
          hoveredCandidate={pinnedHoveredCandidate}
          onCandidateHover={setPinnedHoveredCandidate}
          onUnpin={() => {
            setPinnedPreview(null);
            setPinnedHoveredCandidate(null);
          }}
          registerInteractiveTarget={registerInteractiveTarget}
          registerScrollContainer={registerScrollContainer}
        />
      ) : (
        hovered && (
          <HoverPreview
            hovered={hovered}
            locale={settings?.locale ?? "zhCN"}
            cachedRenderSrc={cachedRenderSrc}
            relatedCards={relatedCards}
            hoveredDiscoverInfo={hoveredDiscoverInfo}
            showRelatedCards={settings?.showRelatedCards ?? true}
          />
        )
      )}
    </div>
  );
};

export default OverlayApp;
