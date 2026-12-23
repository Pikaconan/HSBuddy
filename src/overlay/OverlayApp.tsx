import { openingHand } from "../lib/openingHand";
import { subscribeGame } from "../lib/gameSubscription";
import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Lock, RotateCcw } from "lucide-react";
import { api, events } from "../lib/tauri";
import { normalizeMulliganRank } from "../lib/mulligan";
import {
  applyOverlayTheme,
  normalizeOverlayThemeMode,
  normalizeThemeMode,
  subscribeSystemTheme,
} from "../lib/theme";
import {
  type AppSettings,
  type CardInfo,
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
  const [hoveredDiscoverInfo, setHoveredDiscoverInfo] = useState<DiscoverPoolPreview | null>(null);
  const [mulliganLookup, setMulliganLookup] = useState<MulliganLookupResult | null>(null);
  const [mulliganRev, setMulliganRev] = useState(0);
  const [mulliganRankMenuOpen, setMulliganRankMenuOpen] = useState(false);
  const [mulliganRefreshNote, setMulliganRefreshNote] = useState<RefreshNote | null>(null);
  const mulliganLiveAttemptRef = useRef<string | null>(null);
  const mulliganLookupSeqRef = useRef(0);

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
  const activeDragRef = useRef(false);
  const lastNativeWheelAtRef = useRef(0);
  const relatedCacheRef = useRef<Map<string, CardInfo[]>>(new Map());
  const discoverCacheRef = useRef<Map<string, DiscoverPoolPreview | null>>(new Map());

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

  const hoveredCardId = useMemo(() => {
    if (!hovered) return null;
    if (hovered.kind === "card") return hovered.cardId;
    if (hovered.kind === "oppHand") {
      return hovered.hand.revealedCardId || hovered.hand.creatorCardId || null;
    }
    return null;
  }, [hovered]);

  // Cache local card render art for hovered card
  useEffect(() => {
    const cid = hoveredCardId;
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
  }, [hoveredCardId, cachedRenderSrc]);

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
  }, [state?.activeDeckId, state?.gameFormat, cardDbVersion]);

  // On-demand Discover pool preview when hovering:
  // 1) Local player's pre-play hand/deck card (to decide whether to play it)
  // 2) Opponent's unrevealed hand card generated by a Discover/random creator (to play around it)
  useEffect(() => {
    const showDiscover = settings?.showDiscoverPool ?? true;
    if (!showDiscover || !hovered) {
      setHoveredDiscoverInfo(null);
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
      setHoveredDiscoverInfo(null);
      return;
    }
    const cacheKey = `${cid}|${heroClass ?? ""}|${state?.gameFormat ?? ""}|${state?.activeDeckId ?? ""}|v${cardDbVersion}`;
    if (discoverCacheRef.current.has(cacheKey)) {
      setHoveredDiscoverInfo(discoverCacheRef.current.get(cacheKey) ?? null);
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
        }
        setHoveredDiscoverInfo(pool);
      })
      .catch(() => {
        if (reqGen === discoverReqGenRef.current && active) {
          setHoveredDiscoverInfo(null);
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
    window.addEventListener("hearthlens-settings-error", onSaveError);
    window.addEventListener("wheel", onNativeWheel, { passive: true, capture: true });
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
      events.onMulliganGuideUpdated(() => {
        setMulliganRefreshNote(null);
        setMulliganRev((v) => v + 1);
      }),
      events.onMetaCfState((cfActive) => {
        if (cfActive) {
          mulliganLiveAttemptRef.current = null;
          setMulliganRefreshNote({
            status: "cf_challenge",
            text: "检测到驴子网触发 Cloudflare 人机验证：请切回 HearthLens 主窗口 → 打开「环境卡组」手动完成验证后，返回游戏即可自动刷新。",
          });
        } else {
          // User completed Cloudflare verification in Meta Browser -> auto-retry Mulligan fetch
          mulliganLiveAttemptRef.current = null;
          setMulliganRefreshNote((prev) =>
            prev && (prev.status === "cf_challenge" || prev.status === "not_ready") ? null : prev
          );
          setMulliganRev((v) => v + 1);
        }
      }),
      events.onMulliganRefreshStatus((ev) => {
        if (ev.status === "success") {
          setMulliganRefreshNote(null);
          setMulliganLookup((prev) =>
            prev ? { ...prev, refreshingMatchup: false, refreshState: "idle", refreshMessage: null } : prev
          );
          setMulliganRev((v) => v + 1);
        } else {
          // Terminal cf_challenge / not_ready / error state: clear spinner & allow controlled retry
          mulliganLiveAttemptRef.current = null;
          setMulliganLookup((prev) =>
            prev
              ? { ...prev, refreshingMatchup: false, refreshState: ev.status, refreshMessage: ev.error ?? null }
              : prev
          );
          setMulliganRefreshNote({
            status: ev.status,
            text:
              ev.error ||
              (ev.status === "cf_challenge"
                ? "检测到驴子网触发 Cloudflare 人机验证：请切回主窗口 → 打开「环境卡组」完成验证后点此重试"
                : ev.status === "not_ready"
                  ? "请先在主窗口打开一次「环境卡组」并完成 Cloudflare 验证，再点此重试"
                  : "留牌刷新失败，可稍后重试"),
          });
        }
      }),
      events.onCursorPos((cursor) => {
        if (activeDragRef.current) {
          setHovered(null);
          return;
        }
        if (!cursor.inside) {
          setHovered(null);
          if (interactiveHotspotRef.current) {
            interactiveHotspotRef.current = false;
            api.setOverlayInteractive(false).catch(() => {});
          }
          return;
        }

        // Toggle click-through off ONLY while cursor is directly over any registered interactive hotspot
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

        let found: HoverItem | null = null;
        for (const { el, meta } of hitTargetsRef.current.values()) {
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
              found = { ...meta, rect };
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
      unlisteners.forEach((p) => p.then((fn) => fn()));
    };
  }, []);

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
        mulliganLiveAttemptRef.current = null;
      }
      return;
    }

    const coinMode: "first" | "coin" =
      state.wentFirst === false || hasCoinInHand ? "coin" : "first";
    const oppClass = state.opponentClass ? state.opponentClass.toUpperCase() : "ALL";
    const formatOverride =
      state.gameFormat === "WILD" ? 1 : state.gameFormat === "STANDARD" ? 2 : null;
    const reqKey = `${state.activeDeckId}|${formatOverride ?? "auto"}|${mulliganRank}|${coinMode}|${oppClass}`;
    const shouldAllowLiveFetch = mulliganLiveAttemptRef.current !== reqKey;
    const seq = ++mulliganLookupSeqRef.current;

    let active = true;
    api
      .lookupMulliganGuide(state.activeDeckId, {
        formatOverride,
        rankBracket: mulliganRank,
        coinMode,
        opponentClass: oppClass,
        allowLiveFetch: shouldAllowLiveFetch,
      })
      .then((res) => {
        if (!active || seq !== mulliganLookupSeqRef.current) return;
        // Only mark this reqKey as attempted when a background fetch actually launched
        if (shouldAllowLiveFetch && res.refreshingMatchup) {
          mulliganLiveAttemptRef.current = reqKey;
          setMulliganRefreshNote(null);
        } else if (
          res.refreshState === "cf_challenge" ||
          res.refreshState === "not_ready" ||
          res.refreshState === "error"
        ) {
          mulliganLiveAttemptRef.current = null;
          setMulliganRefreshNote({
            status: res.refreshState,
            text:
              res.refreshMessage ||
              (res.refreshState === "cf_challenge"
                ? "检测到驴子网触发 Cloudflare 人机验证：请切回主窗口打开「环境卡组」完成验证"
                : "请先在主窗口打开一次「环境卡组」并完成 Cloudflare 验证"),
          });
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
    };
    pending.current = defaultLayout;
    setDraft(defaultLayout);
    await flushLayout().catch(() => {});
  }, [settings, flushLayout]);

  useEffect(() => {
    if (locked) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        handleLockNow();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [locked, handleLockNow]);

  const showGameplayPanels =
    !locked || Boolean(state?.inGame) || state?.scene === "GAMEPLAY";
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
      <PlayerPanel {...trackingPanels} />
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
            mulliganLiveAttemptRef.current = null;
            setMulliganRefreshNote(null);
            setMulliganRev((v) => v + 1);
          }}
          registerTarget={registerTarget}
          registerInteractiveTarget={registerInteractiveTarget}
        />
      )}
      {hovered && (
        <HoverPreview
          hovered={hovered}
          locale={settings?.locale ?? "zhCN"}
          cachedRenderSrc={cachedRenderSrc}
          relatedCards={relatedCards}
          hoveredDiscoverInfo={hoveredDiscoverInfo}
          showRelatedCards={settings?.showRelatedCards ?? true}
        />
      )}
    </div>
  );
};

export default OverlayApp;
