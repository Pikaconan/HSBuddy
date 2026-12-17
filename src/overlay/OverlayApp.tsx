import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  Activity,
  AlertTriangle,
  BarChart3,
  Check,
  ChevronDown,
  Compass,
  Copy,
  Flame,
  GripHorizontal,
  Layers,
  Lock,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  Skull,
  Sparkles,
  Swords,
  Timer,
  Volume2,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import {
  MULLIGAN_RANK_OPTIONS,
  formatGamesCount,
  formatImpact,
  formatMulliganScope,
  getMulliganRankLabel,
  getMulliganVerdict,
  impactTextClass,
  normalizeMulliganRank,
} from "../lib/mulligan";
import {
  applyOverlayTheme,
  normalizeOverlayThemeMode,
  normalizeThemeMode,
  subscribeSystemTheme,
} from "../lib/theme";
import {
  CLASS_META,
  cardRenderUrl,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type CardInfo,
  type DiscoverPoolPreview,
  type FpsMetrics,
  type GameStateSnapshot,
  type GraveyardSnapshot,
  type MechanicCounter,
  type MulliganCardStat,
  type MulliganLookupResult,
  type OpponentHandCard,
  type OverlayLayout,
  type PanelPosition,
  type RecorderStatus,
  type ResolvedDeckCard,
  type SideboardGroup,
} from "../types/tracker";

type HoverMeta =
  | {
      kind: "card";
      cardId: string;
      name: string;
      cost: number;
      text: string;
      isHandCard?: boolean;
    }
  | {
      kind: "oppHand";
      hand: OpponentHandCard;
    }
  | {
      kind: "counter";
      counter: MechanicCounter;
    };

type HoverItem = HoverMeta & { rect: DOMRect };

interface DraggablePanelProps {
  panelKey: keyof OverlayLayout;
  pos: PanelPosition;
  locked: boolean;
  scale: number;
  title: string;
  onMove: (key: keyof OverlayLayout, pos: PanelPosition) => void;
  children: React.ReactNode;
}

const DraggablePanel: React.FC<DraggablePanelProps> = ({
  panelKey,
  pos,
  locked,
  scale,
  title,
  onMove,
  children,
}) => {
  const dragRef = useRef<{ startX: number; startY: number; origX: number; origY: number } | null>(
    null
  );

  const handleMouseDown = (e: React.MouseEvent) => {
    if (locked) return;
    e.preventDefault();
    dragRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      origX: pos.x,
      origY: pos.y,
    };
    const onMouseMove = (ev: MouseEvent) => {
      if (!dragRef.current) return;
      const nx = Math.max(0, dragRef.current.origX + (ev.clientX - dragRef.current.startX));
      const ny = Math.max(0, dragRef.current.origY + (ev.clientY - dragRef.current.startY));
      onMove(panelKey, { x: Math.round(nx), y: Math.round(ny) });
    };
    const onMouseUp = () => {
      dragRef.current = null;
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };
    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  return (
    <div
      style={{
        left: `${pos.x}px`,
        top: `${pos.y}px`,
        transform: `scale(${scale})`,
        transformOrigin: "top left",
      }}
      className={`fixed rounded-2xl glass-panel text-slate-100 transition-shadow ${
        !locked ? "ring-2 ring-[#2997ff]/70 cursor-move" : ""
      }`}
    >
      {!locked && (
        <div
          onMouseDown={handleMouseDown}
          className="flex items-center justify-between border-b border-[#2997ff]/35 bg-[#0071e3]/20 px-2.5 py-1 rounded-t-2xl text-[10px] font-semibold text-sky-200 select-none"
        >
          <span className="flex items-center gap-1">
            <GripHorizontal className="h-3 w-3" /> {title}
          </span>
          <span>拖拽移动</span>
        </div>
      )}
      {children}
    </div>
  );
};

const ORIGIN_META: Record<string, { short: string; label: string }> = {
  COIN: { short: "C", label: "幸运币" },
  GENERATED: { short: "G", label: "衍生获得" },
  MULLIGAN: { short: "M", label: "起手保留" },
  BOUNCED: { short: "B", label: "战场回手" },
  COPIED: { short: "CP", label: "复制获得" },
  DRAW: { short: "·", label: "正常抽取" },
};

const SPELL_SCHOOL_BADGE: Record<string, { zh: string; cls: string }> = {
  FIRE: { zh: "火", cls: "bg-orange-500/25 text-orange-200" },
  FROST: { zh: "冰", cls: "bg-cyan-500/25 text-cyan-200" },
  ARCANE: { zh: "奥", cls: "bg-fuchsia-500/25 text-fuchsia-200" },
  NATURE: { zh: "自", cls: "bg-emerald-500/25 text-emerald-200" },
  HOLY: { zh: "圣", cls: "bg-amber-400/25 text-amber-200" },
  SHADOW: { zh: "暗", cls: "bg-purple-500/25 text-purple-200" },
  FEL: { zh: "邪", cls: "bg-lime-500/25 text-lime-200" },
};

const RACE_ZH: Record<string, string> = {
  ELEMENTAL: "元素",
  DRAGON: "龙",
  MECH: "机械",
  UNDEAD: "亡灵",
  PIRATE: "海盗",
  MURLOC: "鱼人",
  BEAST: "野兽",
  DEMON: "恶魔",
  NAGA: "纳迦",
  TOTEM: "图腾",
  DRAENEI: "德莱尼",
  ALL: "全种族",
};

function counterToneClasses(tone: string): string {
  switch (tone) {
    case "emerald":
      return "border-emerald-400/40 bg-emerald-500/20 text-emerald-200";
    case "warning":
      return "border-amber-400/50 bg-amber-500/20 text-amber-200";
    case "rose":
      return "border-rose-400/50 bg-rose-500/20 text-rose-200";
    case "purple":
      return "border-purple-400/40 bg-purple-500/20 text-purple-200";
    case "active":
      return "border-sky-400/40 bg-sky-500/20 text-sky-200";
    default:
      return "border-white/15 bg-slate-900/70 text-slate-200";
  }
}

function graveyardTotalCount(gy?: GraveyardSnapshot): number {
  if (!gy) return 0;
  const sum = (arr: ResolvedDeckCard[]) => arr.reduce((s, c) => s + c.count, 0);
  return (
    sum(gy.deadMinions) +
    sum(gy.castSpells) +
    sum(gy.discardedCards) +
    sum(gy.burnedCards)
  );
}

interface GraveyardViewProps {
  prefix: string;
  graveyard?: GraveyardSnapshot;
  registerTarget: (key: string, meta: HoverMeta) => (el: HTMLElement | null) => void;
}

const GraveyardView: React.FC<GraveyardViewProps> = ({ prefix, graveyard, registerTarget }) => {
  const sections: {
    id: string;
    title: string;
    accent: string;
    badgeCls: string;
    cards: ResolvedDeckCard[];
    showMinionTags?: boolean;
    showSchoolTag?: boolean;
  }[] = [
    {
      id: "dead",
      title: "死亡随从（复活池）",
      accent: "text-rose-300",
      badgeCls: "bg-rose-500/30 text-rose-200",
      cards: graveyard?.deadMinions ?? [],
      showMinionTags: true,
    },
    {
      id: "spells",
      title: "已施放法术",
      accent: "text-sky-300",
      badgeCls: "bg-sky-500/30 text-sky-200",
      cards: graveyard?.castSpells ?? [],
      showSchoolTag: true,
    },
    {
      id: "discard",
      title: "弃牌",
      accent: "text-purple-300",
      badgeCls: "bg-purple-500/30 text-purple-200",
      cards: graveyard?.discardedCards ?? [],
    },
    {
      id: "burn",
      title: "爆牌 / 摧毁",
      accent: "text-amber-300",
      badgeCls: "bg-amber-500/30 text-amber-200",
      cards: graveyard?.burnedCards ?? [],
    },
  ].filter((s) => s.cards.length > 0);

  if (sections.length === 0) {
    return <div className="py-6 text-center text-[11px] text-slate-500">墓地暂无记录</div>;
  }

  return (
    <div className="space-y-2">
      {sections.map((sec) => {
        const countSum = sec.cards.reduce((s, c) => s + c.count, 0);
        return (
          <div key={sec.id} className="space-y-0.5">
            <div className={`px-1 text-[10px] font-medium ${sec.accent}`}>
              {sec.title} ({countSum})
            </div>
            {sec.cards.map((card) => {
              const isDr = card.mechanics?.some((m) => m.toUpperCase() === "DEATHRATTLE");
              const firstRace = card.races?.[0] ? RACE_ZH[card.races[0].toUpperCase()] : null;
              const schoolBadge =
                sec.showSchoolTag && card.spellSchool
                  ? SPELL_SCHOOL_BADGE[card.spellSchool.toUpperCase()]
                  : null;
              return (
                <div
                  key={`${prefix}-gy-${sec.id}-${card.cardId}`}
                  ref={registerTarget(`${prefix}-gy-${sec.id}-${card.cardId}`, {
                    kind: "card",
                    cardId: card.cardId,
                    name: card.name,
                    cost: card.cost,
                    text: card.text,
                  })}
                  className="relative flex items-center justify-between overflow-hidden rounded-lg border border-white/10 bg-slate-900/70 px-2 py-[3px] text-[11px]"
                >
                  <div
                    className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                    style={{
                      backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
                    }}
                  />
                  <div className="relative flex items-center gap-1 min-w-0">
                    <span
                      className={`flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded text-[10px] font-bold ${sec.badgeCls}`}
                    >
                      {card.cost}
                    </span>
                    <span className="truncate font-medium text-slate-100">{card.name}</span>
                    {sec.showMinionTags && isDr && (
                      <Skull className="h-2.5 w-2.5 shrink-0 text-amber-300" />
                    )}
                    {sec.showMinionTags && firstRace && (
                      <span className="shrink-0 rounded bg-white/10 px-1 text-[8px] text-slate-300">
                        {firstRace}
                      </span>
                    )}
                    {schoolBadge && (
                      <span
                        className={`shrink-0 rounded px-1 text-[8px] font-semibold ${schoolBadge.cls}`}
                      >
                        {schoolBadge.zh}
                      </span>
                    )}
                  </div>
                  <span className="relative ml-1 rounded bg-black/50 px-1.5 py-[1px] text-[10px] font-bold text-slate-200">
                    ×{card.count}
                  </span>
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
};

export const OverlayApp: React.FC = () => {
  const [state, setState] = useState<GameStateSnapshot | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [recorderStatus, setRecorderStatus] = useState<RecorderStatus | null>(null);
  const [fpsMetrics, setFpsMetrics] = useState<FpsMetrics | null>(null);
  const [hovered, setHovered] = useState<HoverItem | null>(null);
  const [cachedRenderSrc, setCachedRenderSrc] = useState<Record<string, string>>({});
  const [copiedId, setCopiedId] = useState(false);
  const [playerTab, setPlayerTab] = useState<"deck" | "graveyard">("deck");
  const [opponentTab, setOpponentTab] = useState<"played" | "graveyard">("played");
  const [dismissedDiscoverKey, setDismissedDiscoverKey] = useState<string | null>(null);
  const [relatedCards, setRelatedCards] = useState<CardInfo[]>([]);
  const [hoveredDiscoverInfo, setHoveredDiscoverInfo] = useState<DiscoverPoolPreview | null>(null);
  const [mulliganLookup, setMulliganLookup] = useState<MulliganLookupResult | null>(null);
  const [mulliganRev, setMulliganRev] = useState(0);
  const [mulliganRankMenuOpen, setMulliganRankMenuOpen] = useState(false);
  const [mulliganRefreshNote, setMulliganRefreshNote] = useState<{
    status: "cf_challenge" | "not_ready" | "error";
    text: string;
  } | null>(null);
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
  const relatedCacheRef = useRef<Map<string, CardInfo[]>>(new Map());
  const discoverCacheRef = useRef<Map<string, DiscoverPoolPreview | null>>(new Map());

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

  // On-demand Discover pool summary when hovering a card in player's hand
  useEffect(() => {
    const showDiscover = settings?.showDiscoverPool ?? true;
    if (!showDiscover || hovered?.kind !== "card" || !hovered.isHandCard) {
      setHoveredDiscoverInfo(null);
      return;
    }
    const cid = hovered.cardId;
    if (!cid || cid.startsWith("ENT_")) {
      setHoveredDiscoverInfo(null);
      return;
    }
    const cacheKey = `${cid}|${state?.playerClass ?? ""}|${state?.gameFormat ?? ""}|${state?.activeDeckId ?? ""}|v${cardDbVersion}`;
    if (discoverCacheRef.current.has(cacheKey)) {
      setHoveredDiscoverInfo(discoverCacheRef.current.get(cacheKey) ?? null);
      return;
    }
    const reqGen = ++discoverReqGenRef.current;
    let active = true;
    api
      .queryDiscoverPool(cid, state?.playerClass, state?.gameFormat)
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
    state?.gameFormat,
    state?.activeDeckId,
    cardDbVersion,
  ]);

  // Clear dismissed state when activeDiscoverPool disappears or changes
  useEffect(() => {
    if (!state?.activeDiscoverPool) {
      setDismissedDiscoverKey(null);
    }
  }, [state?.activeDiscoverPool]);

  const hitTargetsRef = useRef<Map<string, { el: HTMLElement; meta: HoverMeta }>>(new Map());
  const saveTimerRef = useRef<number | null>(null);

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
    api.getGameState().then(setState).catch(console.error);
    api.getSettings().then(setSettings).catch(console.error);
    api.getRecorderStatus().then(setRecorderStatus).catch(console.error);
    api.getFpsMetrics().then(setFpsMetrics).catch(console.error);

    const unlisteners = [
      events.onGameState(setState),
      events.onSettingsUpdated(setSettings),
      events.onRecorderStatus(setRecorderStatus),
      events.onFpsMetrics(setFpsMetrics),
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
            text: "检测到驴子网触发 Cloudflare 人机验证：请切回 HSBuddy 主窗口 → 打开「环境卡组」手动完成验证后，返回游戏即可自动刷新。",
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
            found = { ...meta, rect };
            break;
          }
        }
        setHovered(found);
      }),
      events.onMouseWheel((ev) => {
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
      unlisteners.forEach((p) => p.then((fn) => fn()));
    };
  }, []);

  const pendingLayoutPatchRef = useRef<Partial<OverlayLayout>>({});

  const handlePanelMove = (key: keyof OverlayLayout, pos: PanelPosition) => {
    pendingLayoutPatchRef.current = { ...pendingLayoutPatchRef.current, [key]: pos };
    setSettings((prev) => {
      if (!prev) return prev;
      const next: AppSettings = {
        ...prev,
        layout: { ...prev.layout, [key]: pos },
      };
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = window.setTimeout(() => {
        const layoutPatch = pendingLayoutPatchRef.current;
        pendingLayoutPatchRef.current = {};
        if (Object.keys(layoutPatch).length > 0) {
          api.patchSettings({ layout: layoutPatch }).catch(console.error);
        }
      }, 250);
      return next;
    });
  };

  const locked = settings?.overlayLocked ?? true;
  const scale = settings?.overlayScale ?? 1.0;
  const opacity = settings?.overlayOpacity ?? 0.78;
  const blur = settings?.overlayBlur ?? 14;

  const showOppHandDetails = settings?.showOpponentHandDetails ?? true;
  const showGraveyardTab = settings?.showGraveyardTab ?? true;
  const showDeckOrder = settings?.showDeckOrder ?? true;
  const showHighlanderAlert = settings?.showHighlanderAlert ?? true;
  const showCounters = settings?.showCounters ?? true;
  const showDiscoverPool = settings?.showDiscoverPool ?? true;
  const showRelatedCards = settings?.showRelatedCards ?? true;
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

  const isCoinCard = useCallback((c: ResolvedDeckCard): boolean => {
    const cid = (c.cardId || "").toUpperCase();
    if (cid === "GAME_005" || cid.endsWith("_GAME_005")) return true;
    if (/^(?:[A-Z0-9]+_)?COIN(?:\d*[A-Z]?|_[A-Z0-9]+)?$/.test(cid)) return true;
    const name = (c.name || "").trim();
    if (c.cost === 0 && (name === "幸运币" || name === "幸運幣" || name.toLowerCase() === "the coin")) {
      return true;
    }
    const txt = (c.text || "").trim();
    if (
      c.cost === 0 &&
      (txt.includes("获得一个法力水晶") || /gain 1 mana crystal this turn only/i.test(txt))
    ) {
      return true;
    }
    return false;
  }, []);

  const hasCoinInHand = useMemo(
    () => (state?.playerHand ?? []).some(isCoinCard),
    [state?.playerHand, isCoinCard]
  );

  // Lookup cached mulligan guide (0ms SQLite) + optional silent live matchup fetch during MULLIGAN phase
  useEffect(() => {
    if (
      !showMulliganGuide ||
      !state?.inGame ||
      state.phase !== "MULLIGAN" ||
      !state.activeDeckId
    ) {
      if (state?.phase !== "MULLIGAN") {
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
    state?.inGame,
    state?.phase,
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

  const layout: OverlayLayout = settings?.layout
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
      };

  const handleCopyOpponentId = useCallback(async () => {
    const name = state?.opponentName;
    if (!name || name === "对手" || name === "UNKNOWN HUMAN PLAYER") return;
    try {
      await api.copyToClipboard(name);
      setCopiedId(true);
      window.setTimeout(() => setCopiedId(false), 1600);
    } catch (e) {
      console.error("Copy failed:", e);
    }
  }, [state?.opponentName]);

  const handleLockNow = useCallback(async () => {
    try {
      const next = await api.setOverlayLocked(true);
      setSettings(next);
    } catch (e) {
      console.error("Failed to lock overlay:", e);
    }
  }, []);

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
    };
    const next: AppSettings = { ...settings, layout: defaultLayout };
    setSettings(next);
    pendingLayoutPatchRef.current = {};
    await api.patchSettings({ layout: defaultLayout }).catch(console.error);
  }, [settings]);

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

  const sideboardByOwnerCardId = useMemo(() => {
    const map = new Map<string, SideboardGroup>();
    for (const grp of state?.playerSideboards ?? []) {
      map.set(grp.ownerCardId, grp);
    }
    return map;
  }, [state?.playerSideboards]);

  const timerPct = state
    ? Math.max(0, Math.min(100, (state.turnSecondsRemaining / state.turnDuration) * 100))
    : 100;
  const isRope = (state?.turnSecondsRemaining ?? 75) <= 15;
  const showGameplayPanels =
    !locked || Boolean(state?.inGame) || state?.scene === "GAMEPLAY";

  const playerGyCount = graveyardTotalCount(state?.playerGraveyard);
  const oppGyCount = graveyardTotalCount(state?.opponentGraveyard);

  const deckStatus = state?.deckStatus;
  const hasGeneratedDuplicate = Boolean(deckStatus?.duplicates?.some((d) => d.isGenerated));
  const shouldShowHighlanderBanner =
    showHighlanderAlert &&
    Boolean(state?.inGame) &&
    Boolean(deckStatus && (deckStatus.isHighlanderDeck || hasGeneratedDuplicate));

  const activeDiscoverPool = state?.activeDiscoverPool ?? null;
  const discoverKey = activeDiscoverPool
    ? `${activeDiscoverPool.sourceCardId}:${activeDiscoverPool.totalCount}`
    : null;
  const shouldShowDiscoverPanel =
    showDiscoverPool &&
    ((Boolean(activeDiscoverPool) && dismissedDiscoverKey !== discoverKey) || !locked);

  const openingHandCards = useMemo(
    () => (state?.playerHand ?? []).filter((c) => !isCoinCard(c)),
    [state?.playerHand, isCoinCard]
  );

  const mulliganStatIndex = useMemo(() => {
    const byDbf = new Map<number, MulliganCardStat>();
    const byCardId = new Map<string, MulliganCardStat>();
    for (const c of mulliganLookup?.guide?.cards ?? []) {
      if (c.dbfId > 0) byDbf.set(c.dbfId, c);
      if (c.cardId) byCardId.set(c.cardId, c);
    }
    return { byDbf, byCardId };
  }, [mulliganLookup]);

  const effectiveMulliganNote = useMemo(() => {
    if (mulliganRefreshNote) return mulliganRefreshNote;
    const rs = mulliganLookup?.refreshState;
    if (rs === "cf_challenge" || rs === "not_ready" || rs === "error") {
      return {
        status: rs as "cf_challenge" | "not_ready" | "error",
        text: mulliganLookup?.refreshMessage || "",
      };
    }
    return null;
  }, [mulliganRefreshNote, mulliganLookup]);

  const shouldShowMulliganPanel =
    showMulliganGuide &&
    ((Boolean(state?.inGame) &&
      state?.phase === "MULLIGAN" &&
      (Boolean(mulliganLookup?.guide && mulliganLookup.guide.cards.length > 0) ||
        Boolean(mulliganLookup?.refreshingMatchup) ||
        Boolean(mulliganLookup?.linkedSourceKey) ||
        Boolean(effectiveMulliganNote))) ||
      !locked);

  const playerCounters = state?.playerCounters ?? [];
  const opponentCounters = state?.opponentCounters ?? [];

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

      {/* 1. Unified Turn / Mulligan Timer + Integrated Counters Dock (Firestone-style) */}
      {showGameplayPanels && (
        <DraggablePanel
          panelKey="turnTimer"
          pos={layout.turnTimer}
          locked={locked}
          scale={scale}
          title="回合计时与机制计数"
          onMove={handlePanelMove}
        >
          {(() => {
            const visiblePlayerCounters = showCounters ? playerCounters : [];
            const visibleOpponentCounters = showCounters ? opponentCounters : [];
            const hasPlayer = visiblePlayerCounters.length > 0;
            const hasOpponent = visibleOpponentCounters.length > 0;
            const hasCounters = hasPlayer || hasOpponent;
            const hasBothSides = hasPlayer && hasOpponent;
            const renderCounterCol = (side: "player" | "opponent", list: MechanicCounter[]) => {
              const isMine = side === "player";
              return (
                <div className="flex flex-col gap-1 min-w-0">
                  <div className="flex items-center gap-1 px-0.5 text-[9px] font-bold tracking-wide">
                    <span
                      className={`h-1.5 w-1.5 rounded-full shrink-0 ${
                        isMine ? "bg-sky-400" : "bg-rose-400"
                      }`}
                    />
                    <span className={isMine ? "text-sky-300" : "text-rose-300"}>
                      {isMine ? "我方" : "敌方"}
                    </span>
                  </div>
                  {list.map((c) => {
                    const targetKey = `${isMine ? "pc" : "oc"}-${c.id}`;
                    return (
                      <div
                        key={targetKey}
                        ref={registerTarget(targetKey, {
                          kind: "counter",
                          counter: {
                            ...c,
                            label: `${isMine ? "我方" : "敌方"} · ${c.label}`,
                          },
                        })}
                        className={`flex items-center justify-between gap-1 rounded-lg border px-1.5 py-0.5 text-[10px] font-semibold leading-tight ${counterToneClasses(c.tone)}`}
                      >
                        <span className="truncate opacity-90">{c.label}</span>
                        <span className="flex items-center gap-0.5 shrink-0 tabular-nums">
                          <span className="font-bold">{c.value}</span>
                          {c.subText && (
                            <span className="text-[9px] opacity-80">{c.subText}</span>
                          )}
                        </span>
                      </div>
                    );
                  })}
                </div>
              );
            };
            return (
              <div
                className={`px-2.5 py-1.5 transition-all ${hasBothSides ? "w-[228px]" : "w-44"}`}
              >
                <div className="flex items-center justify-between text-[11px] font-semibold">
                  <span className="flex items-center gap-1.5 text-slate-200">
                    <Timer
                      className={`h-3.5 w-3.5 ${
                        isRope
                          ? "text-rose-400 animate-pulse"
                          : state?.phase === "MULLIGAN"
                            ? "text-purple-400"
                            : "text-sky-400"
                      }`}
                    />
                    {!state?.inGame
                      ? "等待对局"
                      : state.phase === "MULLIGAN"
                        ? "换牌阶段"
                        : state.isPlayerTurn
                          ? `我方回合 · T${state.turn}`
                          : `对手回合 · T${state.turn}`}
                  </span>
                  <span className={isRope ? "text-rose-400 font-bold" : "text-amber-300"}>
                    {state?.turnSecondsRemaining ?? 75}s
                    <span className="ml-0.5 text-[9px] text-slate-400 font-normal">
                      /{state?.turnDuration ?? 75}s
                    </span>
                  </span>
                </div>
                <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-white/10">
                  <div
                    className={`h-full rounded-full transition-all duration-300 ${
                      isRope
                        ? "bg-gradient-to-r from-rose-500 to-amber-400"
                        : state?.phase === "MULLIGAN"
                          ? "bg-gradient-to-r from-purple-400 to-fuchsia-400"
                          : state?.isPlayerTurn
                            ? "bg-gradient-to-r from-sky-400 to-cyan-300"
                            : "bg-gradient-to-r from-amber-500 to-orange-400"
                    }`}
                    style={{ width: `${timerPct}%` }}
                  />
                </div>

                {/* Integrated Standard Counters (Vertical Columns: Player | Opponent) */}
                {showCounters && (hasCounters || !locked) && (
                  <div className="mt-1.5 border-t border-white/10 pt-1.5">
                    {!hasCounters ? (
                      <div className="flex items-center gap-1 text-[10px] text-slate-400">
                        <Flame className="h-3 w-3 text-sky-400 shrink-0" />
                        <span className="truncate">克苏恩 · 兆示 · 死亡之翼 · 灌注 · 延系 · 亚煞极 · 疲劳</span>
                      </div>
                    ) : (
                      <div className={`grid gap-1.5 ${hasBothSides ? "grid-cols-2" : "grid-cols-1"}`}>
                        {hasPlayer && renderCounterCol("player", visiblePlayerCounters)}
                        {hasOpponent && renderCounterCol("opponent", visibleOpponentCounters)}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })()}
        </DraggablePanel>
      )}

      {/* 1.5 Recording Status Indicator */}
      {(recorderStatus?.recording || !locked) && (
        <DraggablePanel
          panelKey="recordingIndicator"
          pos={layout.recordingIndicator ?? defaultRecIndicatorPos}
          locked={locked}
          scale={scale}
          title="录像状态"
          onMove={handlePanelMove}
        >
          <div className="flex items-center gap-2 px-3 py-1.5 text-[11px] font-semibold">
            {recorderStatus?.recording ? (
              <>
                <span className="relative flex h-2.5 w-2.5">
                  <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-rose-400 opacity-75" />
                  <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-rose-500" />
                </span>
                <span className="tracking-wide text-rose-300">REC</span>
                <span className="font-mono text-slate-100">
                  {`${String(Math.floor(recorderStatus.elapsedSec / 60)).padStart(2, "0")}:${String(
                    Math.floor(recorderStatus.elapsedSec % 60)
                  ).padStart(2, "0")}`}
                </span>
                <span className="text-[10px] font-normal text-slate-400">
                  {recorderStatus.fps}fps
                  {recorderStatus.codec
                    ? ` · ${recorderStatus.codec === "hevc" ? "HEVC" : "H.264"}`
                    : ""}
                </span>
                {recorderStatus.hasAudio && <Volume2 className="h-3 w-3 text-sky-300" />}
              </>
            ) : (
              <>
                <span className="h-2 w-2 rounded-full bg-slate-500" />
                <span className="text-slate-400 font-normal">录像提示（对局自动显示）</span>
              </>
            )}
          </div>
        </DraggablePanel>
      )}

      {/* 1.6 Real-time Game FPS & 1% Low Monitor */}
      {(((settings?.fpsMonitorEnabled ?? true) &&
        (showGameplayPanels || Boolean(settings?.fpsMonitorAlwaysVisible))) ||
        !locked) && (
        <DraggablePanel
          panelKey="fpsMonitor"
          pos={layout.fpsMonitor ?? defaultFpsMonitorPos}
          locked={locked}
          scale={scale}
          title="帧率监测"
          onMove={handlePanelMove}
        >
          <div className="flex items-center gap-2.5 px-3 py-1.5 text-[11px] font-mono">
            <Activity className="h-3.5 w-3.5 text-emerald-400 shrink-0" />
            <div className="flex items-center gap-1">
              <span className="font-sans text-[10px] text-slate-400">游戏</span>
              <span
                className={`font-bold ${
                  !fpsMetrics || fpsMetrics.gameFps <= 0
                    ? "text-slate-400"
                    : fpsMetrics.gameFps >= 55
                      ? "text-emerald-300"
                      : fpsMetrics.gameFps >= 35
                        ? "text-amber-300"
                        : "text-rose-400"
                }`}
              >
                {fpsMetrics && fpsMetrics.gameFps > 0 ? Math.round(fpsMetrics.gameFps) : "--"}
              </span>
              <span className="text-[9px] text-slate-500">fps</span>
            </div>

            <div className="h-3 w-px bg-white/10" />

            <div className="flex items-center gap-1">
              <span className="font-sans text-[10px] text-slate-400">1%低</span>
              <span
                className={`font-semibold ${
                  !fpsMetrics || fpsMetrics.low1Fps <= 0
                    ? "text-slate-400"
                    : fpsMetrics.low1Fps >= 40
                      ? "text-sky-300"
                      : fpsMetrics.low1Fps >= 25
                        ? "text-amber-300"
                        : "text-rose-400"
                }`}
              >
                {fpsMetrics && fpsMetrics.low1Fps > 0 ? Math.round(fpsMetrics.low1Fps) : "--"}
              </span>
            </div>

            {fpsMetrics?.recording ? (
              <>
                <div className="h-3 w-px bg-white/10" />
                <div className="flex items-center gap-1">
                  <span className="font-sans text-[10px] text-slate-400">编码</span>
                  <span className="font-semibold text-amber-200">
                    {Math.round(fpsMetrics.encodeFps)}
                  </span>
                </div>
                {fpsMetrics.droppedFrames > 0 && (
                  <span className="font-sans text-[10px] text-rose-400">
                    丢{fpsMetrics.droppedFrames}
                  </span>
                )}
              </>
            ) : (
              <span className="font-sans text-[10px] text-slate-500">未录屏</span>
            )}
          </div>
        </DraggablePanel>
      )}

      {/* 2. Player Deck Panel */}
      {showGameplayPanels && (
        <>
          <DraggablePanel
            panelKey="playerDeck"
            pos={layout.playerDeck}
            locked={locked}
            scale={scale}
            title="我方牌库"
            onMove={handlePanelMove}
          >
            <div className="w-60 overflow-hidden rounded-2xl">
              <div className="flex items-center justify-between border-b border-white/10 px-3 py-2">
                <div className="truncate text-xs font-bold text-slate-100">
                  {state?.activeDeckName || "我方牌库"}
                </div>
                <span
                  className="rounded-md px-1.5 py-0.5 text-[10px] font-semibold"
                  style={{
                    color: CLASS_META[state?.playerClass ?? "MAGE"]?.color,
                    backgroundColor: "rgba(255,255,255,0.06)",
                  }}
                >
                  {CLASS_META[state?.playerClass ?? "MAGE"]?.zh}
                </span>
              </div>

              {/* Phase 2.2: Highlander / Duplicate Alert Strip */}
              {shouldShowHighlanderBanner && deckStatus && (
                <div
                  className={`flex items-center gap-1.5 border-b px-2.5 py-1.5 text-[10px] font-semibold ${
                    deckStatus.hasDuplicates
                      ? "border-rose-400/30 bg-rose-500/20 text-rose-200"
                      : "border-emerald-400/25 bg-emerald-500/15 text-emerald-200"
                  }`}
                >
                  {deckStatus.hasDuplicates ? (
                    <>
                      <AlertTriangle className="h-3 w-3 shrink-0 text-amber-300" />
                      <span className="truncate">
                        {deckStatus.isHighlanderDeck ? "宇宙失效 · " : "牌库重复 · "}
                        {deckStatus.duplicates
                          .slice(0, 2)
                          .map((d) => `${d.name}×${d.count}`)
                          .join("、")}
                      </span>
                    </>
                  ) : (
                    <>
                      <Sparkles className="h-3 w-3 shrink-0 text-emerald-300" />
                      <span>✦ 宇宙就绪（无重复牌）</span>
                    </>
                  )}
                </div>
              )}

              {/* Phase 3.1: Player Deck / Graveyard Tab Switch */}
              {showGraveyardTab && (
                <div className="flex border-b border-white/10 bg-black/20 p-1 text-[10px]">
                  <button
                    ref={registerInteractiveTarget("player-tab-deck")}
                    type="button"
                    onClick={() => setPlayerTab("deck")}
                    className={`flex-1 rounded-md py-0.5 font-medium transition cursor-pointer ${
                      playerTab === "deck"
                        ? "bg-white/15 text-slate-100"
                        : "text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    牌库/手牌
                  </button>
                  <button
                    ref={registerInteractiveTarget("player-tab-gy")}
                    type="button"
                    onClick={() => setPlayerTab("graveyard")}
                    className={`flex-1 rounded-md py-0.5 font-medium transition cursor-pointer ${
                      playerTab === "graveyard"
                        ? "bg-white/15 text-slate-100"
                        : "text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    墓地 ({playerGyCount})
                  </button>
                </div>
              )}

              <div
                ref={registerScrollContainer("player-main")}
                className="max-h-[calc(100vh-170px)] overflow-y-auto p-1.5 space-y-2"
              >
                {playerTab === "graveyard" && showGraveyardTab ? (
                  <GraveyardView
                    prefix="p"
                    graveyard={state?.playerGraveyard}
                    registerTarget={registerTarget}
                  />
                ) : (
                  <>
                    {/* Phase 2.3: Known Top of Deck */}
                    {showDeckOrder && (state?.playerDeckTop?.length ?? 0) > 0 && (
                      <div className="space-y-0.5 rounded-xl border border-amber-400/30 bg-amber-500/10 p-1">
                        <div className="px-1 text-[10px] font-semibold text-amber-300">
                          ▲ 牌库顶已知 (1→{state!.playerDeckTop!.length})
                        </div>
                        {state!.playerDeckTop!.map((card, idx) => (
                          <div
                            key={`ptop-${card.cardId}-${idx}`}
                            ref={registerTarget(`ptop-${card.cardId}-${idx}`, {
                              kind: "card",
                              cardId: card.cardId,
                              name: card.name,
                              cost: card.cost,
                              text: card.text,
                            })}
                            className="flex items-center justify-between rounded-md bg-slate-950/70 px-1.5 py-[2px] text-[10px]"
                          >
                            <div className="flex items-center gap-1 min-w-0">
                              <span className="font-mono text-[9px] text-amber-300">#{idx + 1}</span>
                              <span className="flex h-4 w-4 shrink-0 items-center justify-center rounded bg-sky-500/30 text-[9px] font-bold text-sky-200">
                                {card.cost}
                              </span>
                              <span className="truncate text-slate-100">{card.name}</span>
                            </div>
                          </div>
                        ))}
                      </div>
                    )}

                    {/* Section 1: Player Deck + Sideboards */}
                    <div className="space-y-0.5">
                      <div className="flex items-center justify-between px-1 text-[10px] text-slate-400">
                        <span>牌库剩余 ({state?.playerDeckCount ?? 0})</span>
                      </div>
                      {(!state || state.playerDeck.length === 0) && (
                        <div className="py-2 text-center text-[10px] text-slate-500">
                          进入选牌界面自动读取套牌，或在主控台导入
                        </div>
                      )}
                      {state?.playerDeck.map((card) => {
                        const empty = card.remaining <= 0;
                        const sideboard = showRelatedCards
                          ? sideboardByOwnerCardId.get(card.cardId)
                          : undefined;
                        return (
                          <React.Fragment key={`p-${card.cardId}-${card.generated}`}>
                            <div
                              ref={registerTarget(`p-${card.cardId}-${card.generated}`, {
                                kind: "card",
                                cardId: card.cardId,
                                name: card.name,
                                cost: card.cost,
                                text: card.text,
                              })}
                              className={`relative flex items-center justify-between overflow-hidden rounded-lg border px-2 py-[3px] text-[11px] transition ${
                                empty
                                  ? "border-white/5 bg-slate-950/40 opacity-40"
                                  : "border-white/10 bg-slate-900/70"
                              }`}
                            >
                              <div
                                className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-40 bg-cover bg-center"
                                style={{
                                  backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
                                }}
                              />
                              <div className="relative flex items-center gap-1.5 min-w-0">
                                <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-sky-500/30 text-[10px] font-bold text-sky-200">
                                  {card.cost}
                                </span>
                                <span
                                  className="h-1.5 w-1.5 rounded-full shrink-0"
                                  style={{ backgroundColor: rarityAccent(card.rarity) }}
                                />
                                <span className="truncate font-medium text-slate-100">
                                  {card.name}
                                </span>
                                {card.generated && (
                                  <Sparkles className="h-3 w-3 shrink-0 text-amber-300" />
                                )}
                                {sideboard && (
                                  <Layers className="h-2.5 w-2.5 shrink-0 text-purple-300" />
                                )}
                              </div>
                              <span className="relative ml-1 rounded bg-black/50 px-1.5 py-[1px] text-[10px] font-bold text-amber-300">
                                {card.remaining}
                              </span>
                            </div>

                            {/* Phase 3.2: Nested Sideboard Tree */}
                            {sideboard && sideboard.cards.length > 0 && (
                              <div className="ml-3 border-l border-purple-400/35 pl-2 space-y-0.5 py-0.5">
                                {sideboard.cards.map((sb) => (
                                  <div
                                    key={`sb-${sideboard.ownerDbfId}-${sb.cardId}`}
                                    ref={registerTarget(`sb-${sideboard.ownerDbfId}-${sb.cardId}`, {
                                      kind: "card",
                                      cardId: sb.cardId,
                                      name: sb.name,
                                      cost: sb.cost,
                                      text: sb.text,
                                    })}
                                    className={`flex items-center justify-between rounded-md border border-purple-400/20 bg-purple-950/35 px-1.5 py-[2px] text-[10px] ${
                                      sb.remaining <= 0 ? "opacity-40 line-through" : ""
                                    }`}
                                  >
                                    <div className="flex items-center gap-1 min-w-0">
                                      <span className="flex h-4 w-4 shrink-0 items-center justify-center rounded bg-purple-500/30 text-[9px] font-bold text-purple-200">
                                        {sb.cost}
                                      </span>
                                      <span className="truncate text-slate-200">{sb.name}</span>
                                    </div>
                                    <span className="ml-1 text-[9px] text-purple-300">
                                      {sb.remaining > 0 ? "侧板" : "已取"}
                                    </span>
                                  </div>
                                ))}
                              </div>
                            )}
                          </React.Fragment>
                        );
                      })}
                    </div>

                    {/* Phase 2.3: Known Bottom of Deck */}
                    {showDeckOrder && (state?.playerDeckBottom?.length ?? 0) > 0 && (
                      <div className="space-y-0.5 rounded-xl border border-indigo-400/30 bg-indigo-500/10 p-1">
                        <div className="px-1 text-[10px] font-semibold text-indigo-300">
                          ▼ 牌库底已知 ({state!.playerDeckBottom!.length})
                        </div>
                        {state!.playerDeckBottom!.map((card, idx) => (
                          <div
                            key={`pbot-${card.cardId}-${idx}`}
                            ref={registerTarget(`pbot-${card.cardId}-${idx}`, {
                              kind: "card",
                              cardId: card.cardId,
                              name: card.name,
                              cost: card.cost,
                              text: card.text,
                            })}
                            className="flex items-center justify-between rounded-md bg-slate-950/70 px-1.5 py-[2px] text-[10px]"
                          >
                            <div className="flex items-center gap-1 min-w-0">
                              <span className="flex h-4 w-4 shrink-0 items-center justify-center rounded bg-indigo-500/30 text-[9px] font-bold text-indigo-200">
                                {card.cost}
                              </span>
                              <span className="truncate text-slate-200">{card.name}</span>
                            </div>
                          </div>
                        ))}
                      </div>
                    )}

                    {/* Section 2: Player Hand */}
                    {state && state.inGame && (
                      <div className="border-t border-white/10 pt-1.5 space-y-0.5">
                        <div className="flex items-center justify-between px-1 text-[10px] text-sky-300/90">
                          <span>我方手牌 ({state.playerHand.length})</span>
                        </div>
                        {state.playerHand.length === 0 ? (
                          <div className="py-1 text-center text-[10px] text-slate-500">
                            当前无手牌
                          </div>
                        ) : (
                          state.playerHand.map((card, idx) => (
                            <div
                              key={`ph-${card.cardId}-${idx}`}
                              ref={registerTarget(`ph-${card.cardId}-${idx}`, {
                                kind: "card",
                                cardId: card.cardId,
                                name: card.name,
                                cost: card.cost,
                                text: card.text,
                                isHandCard: true,
                              })}
                              className="relative flex items-center justify-between overflow-hidden rounded-lg border border-sky-400/20 bg-sky-950/40 px-2 py-[3px] text-[11px]"
                            >
                              <div
                                className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                                style={{
                                  backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
                                }}
                              />
                              <div className="relative flex items-center gap-1.5 min-w-0">
                                <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-cyan-500/30 text-[10px] font-bold text-cyan-200">
                                  {card.cost}
                                </span>
                                <span className="truncate font-medium text-slate-100">
                                  {card.name}
                                </span>
                                {card.generated && (
                                  <Sparkles className="h-3 w-3 shrink-0 text-amber-300" />
                                )}
                              </div>
                            </div>
                          ))
                        )}
                      </div>
                    )}

                    {/* Section 3: Player Played Cards */}
                    {state && state.playerPlayed.length > 0 && (
                      <div className="border-t border-white/10 pt-1.5 space-y-0.5">
                        <div className="px-1 text-[10px] text-emerald-300/90">
                          我方已打出 ({state.playerPlayed.reduce((s, c) => s + c.count, 0)})
                        </div>
                        {state.playerPlayed.map((card) => (
                          <div
                            key={`pp-${card.cardId}`}
                            ref={registerTarget(`pp-${card.cardId}`, {
                              kind: "card",
                              cardId: card.cardId,
                              name: card.name,
                              cost: card.cost,
                              text: card.text,
                            })}
                            className="relative flex items-center justify-between overflow-hidden rounded-lg border border-white/10 bg-slate-900/70 px-2 py-[3px] text-[11px]"
                          >
                            <div
                              className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-40 bg-cover bg-center"
                              style={{
                                backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
                              }}
                            />
                            <div className="relative flex items-center gap-1.5 min-w-0">
                              <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-emerald-500/30 text-[10px] font-bold text-emerald-200">
                                {card.cost}
                              </span>
                              <span className="truncate font-medium text-slate-100">
                                {card.name}
                              </span>
                              {card.generated && (
                                <Sparkles className="h-3 w-3 shrink-0 text-amber-300" />
                              )}
                            </div>
                            <span className="relative ml-1 rounded bg-black/50 px-1.5 py-[1px] text-[10px] font-bold text-slate-200">
                              ×{card.count}
                            </span>
                          </div>
                        ))}
                      </div>
                    )}
                  </>
                )}
              </div>

              {/* Footer: Counts & Draw Probabilities */}
              <div className="border-t border-white/10 bg-black/30 px-3 py-2 text-[10px] text-slate-300 space-y-1">
                <div className="flex items-center justify-between">
                  <span>牌库 {state?.playerDeckCount ?? 0}</span>
                  <span>手牌 {state?.playerHandCount ?? 0}</span>
                  <span className={(state?.playerFatigue ?? 0) > 0 ? "text-rose-400 font-bold" : ""}>
                    疲劳 {state?.playerFatigue ?? 0}
                  </span>
                </div>
                <div className="flex items-center justify-between text-sky-300">
                  <span>抽1张: {(state?.drawProbOne ?? 0).toFixed(1)}%</span>
                  <span>抽2张: {(state?.drawProbTwo ?? 0).toFixed(1)}%</span>
                </div>
              </div>
            </div>
          </DraggablePanel>

          {/* 3. Opponent Panel */}
          <DraggablePanel
            panelKey="opponentPanel"
            pos={layout.opponentPanel}
            locked={locked}
            scale={scale}
            title="对手追踪"
            onMove={handlePanelMove}
          >
            <div className="w-60 max-h-[calc(100vh-80px)] flex flex-col overflow-hidden rounded-2xl">
              <div className="flex items-center justify-between gap-1.5 border-b border-white/10 px-3 py-2 shrink-0">
                <div className="flex items-center gap-1 min-w-0">
                  <span className="truncate text-xs font-bold text-slate-100">
                    {state?.opponentName || "对手"}
                  </span>
                  {state?.opponentName &&
                    state.opponentName !== "对手" &&
                    state.opponentName !== "UNKNOWN HUMAN PLAYER" && (
                      <button
                        ref={registerInteractiveTarget("copy-opponent-id")}
                        onClick={handleCopyOpponentId}
                        title="复制对手战网 ID"
                        className="shrink-0 rounded-md p-1 text-slate-400 hover:bg-white/10 hover:text-amber-300 transition cursor-pointer"
                      >
                        {copiedId ? (
                          <Check className="h-3 w-3 text-emerald-400" />
                        ) : (
                          <Copy className="h-3 w-3" />
                        )}
                      </button>
                    )}
                </div>
                <span
                  className="shrink-0 rounded-md px-1.5 py-0.5 text-[10px] font-semibold"
                  style={{
                    color: CLASS_META[state?.opponentClass ?? "NEUTRAL"]?.color,
                    backgroundColor: "rgba(255,255,255,0.06)",
                  }}
                >
                  {state?.opponentClass && state.opponentClass !== "NEUTRAL"
                    ? (CLASS_META[state.opponentClass]?.zh ?? state.opponentClass)
                    : "识别中"}
                </span>
              </div>

              {/* Phase 2.1: Deep Opponent Hand Strip */}
              <div className="border-b border-white/10 px-2.5 py-2 shrink-0">
                <div className="mb-1.5 flex items-center justify-between text-[10px] text-slate-400">
                  <span>对手手牌 ({state?.opponentHand.length ?? 0})</span>
                  <span>牌库 {state?.opponentDeckCount ?? 0}</span>
                </div>
                <div className="flex flex-wrap gap-1">
                  {(!state || state.opponentHand.length === 0) && (
                    <span className="text-[10px] text-slate-500">暂无手牌</span>
                  )}
                  {state?.opponentHand.map((h) => {
                    const originKey =
                      h.originKind ||
                      (h.isCoin
                        ? "COIN"
                        : h.isGenerated
                          ? "GENERATED"
                          : h.isMulligan
                            ? "MULLIGAN"
                            : "DRAW");
                    const origin = ORIGIN_META[originKey] ?? ORIGIN_META.DRAW;
                    const known = showOppHandDetails && Boolean(h.revealedCardId);
                    const costDelta =
                      h.baseCost != null && h.currentCost != null
                        ? h.currentCost - h.baseCost
                        : 0;
                    const toneCls = h.isCoin
                      ? "border-amber-400/50 bg-amber-500/20 text-amber-200"
                      : originKey === "BOUNCED"
                        ? "border-cyan-400/50 bg-cyan-500/20 text-cyan-200"
                        : originKey === "COPIED"
                          ? "border-fuchsia-400/50 bg-fuchsia-500/20 text-fuchsia-200"
                          : h.isGenerated
                            ? "border-purple-400/40 bg-purple-500/20 text-purple-200"
                            : h.isMulligan
                              ? "border-sky-400/40 bg-sky-500/15 text-sky-200"
                              : "border-white/10 bg-white/5 text-slate-200";
                    return (
                      <div
                        key={h.entityId}
                        ref={
                          showOppHandDetails
                            ? registerTarget(`oh-${h.entityId}`, { kind: "oppHand", hand: h })
                            : undefined
                        }
                        className={`relative flex flex-col items-center justify-center rounded-lg border px-1.5 py-1 text-[10px] leading-tight ${
                          known ? "min-w-[54px] max-w-[104px]" : "min-w-[30px]"
                        } ${toneCls}`}
                      >
                        {showOppHandDetails && h.isBuffed && (
                          <span className="absolute -top-1 -right-1 flex h-3 w-3 items-center justify-center rounded-full bg-emerald-500 text-[8px] font-black text-slate-950">
                            +
                          </span>
                        )}
                        {known ? (
                          <div className="flex w-full items-center gap-1 min-w-0">
                            {h.currentCost != null && (
                              <span
                                className={`shrink-0 font-bold ${
                                  costDelta < 0
                                    ? "text-sky-300"
                                    : costDelta > 0
                                      ? "text-rose-300"
                                      : "text-slate-100"
                                }`}
                              >
                                {h.currentCost}
                              </span>
                            )}
                            <span className="truncate text-[9px] font-medium">
                              {h.revealedName || h.revealedCardId}
                            </span>
                          </div>
                        ) : (
                          <>
                            <span className="font-bold">T{h.turnAcquired}</span>
                            <span className="text-[9px] opacity-85">{origin.short}</span>
                          </>
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Opponent Known Deck Cards (Start-of-Game effect cards, removed automatically when played) */}
              {(state?.opponentKnownDeck?.length ?? 0) > 0 && (
                <div className="border-b border-white/10 bg-sky-500/[0.06] px-2.5 py-2 shrink-0 space-y-1">
                  <div className="flex items-center justify-between text-[10px] text-sky-300/95">
                    <span className="font-semibold">
                      对手牌库（已知 {state!.opponentKnownDeck!.reduce((s, c) => s + c.count, 0)}）
                    </span>
                    <span className="text-[9px] text-slate-400">打出后自动移除</span>
                  </div>
                  <div className="space-y-0.5">
                    {state!.opponentKnownDeck!.map((c) => (
                      <div
                        key={`okd-${c.cardId}`}
                        ref={registerTarget(`okd-${c.cardId}`, {
                          kind: "card",
                          cardId: c.cardId,
                          name: c.name,
                          cost: c.cost,
                          text: c.text,
                        })}
                        className="relative flex items-center justify-between overflow-hidden rounded-lg border border-sky-400/25 bg-slate-900/75 px-2 py-[3px] text-[11px]"
                      >
                        <div
                          className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                          style={{
                            backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(c.cardId)})`,
                          }}
                        />
                        <div className="relative flex items-center gap-1.5 min-w-0">
                          <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-sky-500/35 text-[10px] font-bold text-sky-100">
                            {c.cost}
                          </span>
                          <span className="truncate font-medium text-slate-100">{c.name}</span>
                        </div>
                        <span className="relative ml-1 rounded bg-black/50 px-1.5 py-[1px] text-[10px] font-bold text-sky-200">
                          {c.rarity === "LEGENDARY" ? "★" : `×${c.count}`}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Phase 2.3: Opponent Known Top of Deck */}
              {showDeckOrder && (state?.opponentDeckTop?.length ?? 0) > 0 && (
                <div className="border-b border-amber-400/25 bg-amber-500/10 px-2.5 py-1.5 shrink-0">
                  <div className="text-[9px] font-semibold text-amber-300">▲ 对手牌库顶已知</div>
                  {state!.opponentDeckTop!.map((c, idx) => (
                    <div
                      key={`otop-${c.cardId}-${idx}`}
                      ref={registerTarget(`otop-${c.cardId}-${idx}`, {
                        kind: "card",
                        cardId: c.cardId,
                        name: c.name,
                        cost: c.cost,
                        text: c.text,
                      })}
                      className="mt-0.5 flex items-center gap-1 text-[10px] text-slate-100"
                    >
                      <span className="rounded bg-rose-500/30 px-1 text-[9px] font-bold text-rose-200">
                        {c.cost}
                      </span>
                      <span className="truncate">{c.name}</span>
                    </div>
                  ))}
                </div>
              )}

              {/* Phase 3.1: Opponent Played / Graveyard Tab Switch */}
              {showGraveyardTab && (
                <div className="flex border-b border-white/10 bg-black/20 p-1 text-[10px] shrink-0">
                  <button
                    ref={registerInteractiveTarget("opp-tab-played")}
                    type="button"
                    onClick={() => setOpponentTab("played")}
                    className={`flex-1 rounded-md py-0.5 font-medium transition cursor-pointer ${
                      opponentTab === "played"
                        ? "bg-white/15 text-slate-100"
                        : "text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    已打出
                  </button>
                  <button
                    ref={registerInteractiveTarget("opp-tab-gy")}
                    type="button"
                    onClick={() => setOpponentTab("graveyard")}
                    className={`flex-1 rounded-md py-0.5 font-medium transition cursor-pointer ${
                      opponentTab === "graveyard"
                        ? "bg-white/15 text-slate-100"
                        : "text-slate-400 hover:text-slate-200"
                    }`}
                  >
                    墓地 ({oppGyCount})
                  </button>
                </div>
              )}

              {/* Opponent Played / Graveyard Scroll Area */}
              <div
                ref={registerScrollContainer("opponent-main")}
                className="flex-1 min-h-0 overflow-y-auto p-1.5 space-y-0.5"
              >
                {opponentTab === "graveyard" && showGraveyardTab ? (
                  <GraveyardView
                    prefix="o"
                    graveyard={state?.opponentGraveyard}
                    registerTarget={registerTarget}
                  />
                ) : (
                  <>
                    <div className="px-1 text-[10px] text-slate-400">已打出卡牌</div>
                    {(!state || state.opponentPlayed.length === 0) && (
                      <div className="py-4 text-center text-[11px] text-slate-500">尚未打出卡牌</div>
                    )}
                    {state?.opponentPlayed.map((card) => (
                      <div
                        key={`o-${card.cardId}`}
                        ref={registerTarget(`o-${card.cardId}`, {
                          kind: "card",
                          cardId: card.cardId,
                          name: card.name,
                          cost: card.cost,
                          text: card.text,
                        })}
                        className="relative flex items-center justify-between overflow-hidden rounded-xl border border-white/10 bg-slate-900/70 px-2 py-1 text-xs"
                      >
                        <div
                          className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-40 bg-cover bg-center"
                          style={{
                            backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
                          }}
                        />
                        <div className="relative flex items-center gap-1.5 min-w-0">
                          <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-rose-500/30 text-[11px] font-bold text-rose-200">
                            {card.cost}
                          </span>
                          <span className="truncate font-medium text-slate-100">{card.name}</span>
                        </div>
                        <span className="relative ml-1 rounded bg-black/50 px-1.5 py-0.5 text-[10px] font-bold text-slate-200">
                          ×{card.count}
                        </span>
                      </div>
                    ))}
                  </>
                )}
              </div>
            </div>
          </DraggablePanel>

          {/* 4. Board Attack Calculators (no Taunt judgement; active turn excludes sleeping & already-attacked minions) */}
          <DraggablePanel
            panelKey="opponentAttack"
            pos={layout.opponentAttack ?? defaultOpponentAtkPos}
            locked={locked}
            scale={scale}
            title="敌方场攻"
            onMove={handlePanelMove}
          >
            <div className="flex items-center gap-2 px-3 py-1.5 min-w-[96px]">
              <Swords className="h-4 w-4 text-rose-400 shrink-0" />
              <div className="leading-tight">
                <div className="text-[9px] text-slate-400">
                  <span>敌方场攻</span>
                </div>
                <div className="text-base font-extrabold text-rose-300 tabular-nums">
                  {state?.isPlayerTurn === false
                    ? (state?.opponentReadyAttack ?? 0)
                    : (state?.opponentBoardAttack ?? 0)}
                </div>
              </div>
            </div>
          </DraggablePanel>

          <DraggablePanel
            panelKey="playerAttack"
            pos={layout.playerAttack ?? defaultPlayerAtkPos}
            locked={locked}
            scale={scale}
            title="我方场攻"
            onMove={handlePanelMove}
          >
            <div className="flex items-center gap-2 px-3 py-1.5 min-w-[96px]">
              <Swords className="h-4 w-4 text-amber-400 shrink-0" />
              <div className="leading-tight">
                <div className="text-[9px] text-slate-400">
                  <span>我方场攻</span>
                </div>
                <div className="flex items-baseline gap-1 tabular-nums">
                  <span className="text-base font-extrabold text-amber-300">
                    {state?.isPlayerTurn
                      ? (state?.playerReadyAttack ?? 0)
                      : (state?.playerBoardAttack ?? 0)}
                  </span>
                </div>
              </div>
            </div>
          </DraggablePanel>

          {/* 5. Secret Helper Panel */}
          {((state && state.activeSecrets.length > 0) || !locked) && (
            <DraggablePanel
              panelKey="secretPanel"
              pos={layout.secretPanel}
              locked={locked}
              scale={scale}
              title="奥秘提示器"
              onMove={handlePanelMove}
            >
              <div className="w-56 p-2.5 space-y-2">
                <div className="flex items-center gap-1.5 text-xs font-bold text-amber-300">
                  <ShieldAlert className="h-3.5 w-3.5" />
                  对手奥秘推测 ({state?.activeSecrets.length ?? 0})
                </div>
                {(!state || state.activeSecrets.length === 0) && (
                  <div className="text-[11px] text-slate-400">对手挂上奥秘时自动展开</div>
                )}
                {state?.activeSecrets.map((group) => (
                  <div key={group.entityId} className="space-y-1">
                    <div className="text-[10px] text-slate-400">
                      第 {group.turnPlayed} 回合 ·{" "}
                      {CLASS_META[group.heroClass]?.zh ?? group.heroClass}
                    </div>
                    {group.candidates.map((c) => (
                      <div
                        key={c.cardId}
                        ref={registerTarget(`s-${group.entityId}-${c.cardId}`, {
                          kind: "card",
                          cardId: c.cardId,
                          name: c.name,
                          cost: c.cost,
                          text: c.text,
                        })}
                        className={`flex items-center justify-between rounded-lg border px-2 py-1 text-[11px] transition ${
                          c.excluded
                            ? "border-white/5 bg-black/20 text-slate-500 line-through opacity-45"
                            : "border-amber-400/25 bg-amber-500/10 text-amber-100"
                        }`}
                      >
                        <span className="truncate">{c.name}</span>
                        {c.excludeReason && (
                          <span className="ml-1 shrink-0 text-[9px] text-rose-400 no-underline">
                            排除
                          </span>
                        )}
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            </DraggablePanel>
          )}

          {/* 5.5 Phase 4.2: Live Discover Pool Panel */}
          {shouldShowDiscoverPanel && (
            <DraggablePanel
              panelKey="discoverPool"
              pos={layout.discoverPool ?? defaultDiscoverPoolPos}
              locked={locked}
              scale={scale}
              title="发现池预览"
              onMove={handlePanelMove}
            >
              <div className="w-72 overflow-hidden rounded-2xl">
                <div className="flex items-center justify-between gap-2 border-b border-white/10 px-2.5 py-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 text-xs font-bold text-sky-300">
                      <Compass className="h-3.5 w-3.5 shrink-0" />
                      <span className="truncate">
                        {activeDiscoverPool?.sourceName ?? "发现池预览"}
                      </span>
                    </div>
                    {activeDiscoverPool ? (
                      <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-slate-300">
                        <span>{activeDiscoverPool.ruleLabel}</span>
                        <span>·</span>
                        <span className="text-amber-300 font-semibold">
                          {activeDiscoverPool.totalCount} 张 (命中{" "}
                          {activeDiscoverPool.hitRatePercent.toFixed(1)}%)
                        </span>
                      </div>
                    ) : (
                      <div className="mt-0.5 text-[10px] text-slate-400">
                        触发发现抉择时自动展开候选卡池
                      </div>
                    )}
                  </div>
                  {activeDiscoverPool && (
                    <button
                      ref={registerInteractiveTarget("discover-close")}
                      type="button"
                      onClick={() => setDismissedDiscoverKey(discoverKey)}
                      className="shrink-0 rounded-md p-1 text-slate-400 hover:bg-white/10 hover:text-slate-100 cursor-pointer"
                      title="关闭本次发现池"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  )}
                </div>

                {activeDiscoverPool && (
                  <div
                    ref={registerScrollContainer("discover-pool")}
                    className="max-h-64 overflow-y-auto p-1.5 grid grid-cols-2 gap-1"
                  >
                    {activeDiscoverPool.candidates.map((c) => (
                      <div
                        key={`dp-${c.cardId}`}
                        ref={registerTarget(`dp-${c.cardId}`, {
                          kind: "card",
                          cardId: c.cardId,
                          name: c.name,
                          cost: c.cost,
                          text: c.text,
                        })}
                        className="relative flex items-center gap-1 overflow-hidden rounded-lg border border-white/10 bg-slate-900/75 px-1.5 py-1 text-[10px]"
                      >
                        <div
                          className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                          style={{
                            backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(c.cardId)})`,
                          }}
                        />
                        <span className="relative flex h-4 w-4 shrink-0 items-center justify-center rounded bg-sky-500/30 text-[9px] font-bold text-sky-200">
                          {c.cost}
                        </span>
                        <span className="relative truncate font-medium text-slate-100">
                          {c.name}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </DraggablePanel>
          )}

          {/* 5.6 Mulligan Guide Panel (HSGuru stats during MULLIGAN phase) */}
          {shouldShowMulliganPanel && (
            <DraggablePanel
              panelKey="mulliganGuide"
              pos={layout.mulliganGuide ?? defaultMulliganGuidePos}
              locked={locked}
              scale={scale}
              title="起手留牌建议"
              onMove={handlePanelMove}
            >
              <div className="w-[264px] rounded-2xl">
                <div className="relative border-b border-white/10 px-2.5 py-2 space-y-1">
                  <div className="flex items-center justify-between gap-1.5">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <BarChart3 className="h-3.5 w-3.5 shrink-0 text-emerald-300" />
                      <span className="text-xs font-bold text-slate-100 truncate">
                        起手留牌建议
                      </span>
                    </div>
                    <div className="relative shrink-0">
                      <button
                        ref={registerInteractiveTarget("mulligan-rank-btn")}
                        type="button"
                        onClick={() => setMulliganRankMenuOpen((v) => !v)}
                        title="切换留牌数据段位"
                        className="inline-flex items-center gap-0.5 rounded-md border border-white/15 bg-white/10 hover:bg-white/15 px-1.5 py-0.5 text-[10px] font-semibold text-sky-200 transition cursor-pointer"
                      >
                        <span>{getMulliganRankLabel(mulliganRank, true)}</span>
                        <ChevronDown className="h-2.5 w-2.5 opacity-80" />
                      </button>
                      {mulliganRankMenuOpen && (
                        <div
                          ref={registerInteractiveTarget("mulligan-rank-menu")}
                          className="absolute right-0 top-full mt-1 z-40 w-28 rounded-xl border border-white/15 bg-slate-950/95 p-1 shadow-2xl backdrop-blur-xl"
                        >
                          {MULLIGAN_RANK_OPTIONS.map((opt) => {
                            const active = opt.id === mulliganRank;
                            return (
                              <button
                                key={opt.id}
                                type="button"
                                onClick={() => handleSelectMulliganRank(opt.id)}
                                className={`flex w-full items-center justify-between rounded-lg px-2 py-1 text-left text-[10px] transition cursor-pointer ${
                                  active
                                    ? "bg-sky-500/25 font-bold text-sky-200"
                                    : "text-slate-300 hover:bg-white/10 hover:text-white"
                                }`}
                              >
                                <span>{opt.label}</span>
                                {active && <Check className="h-2.5 w-2.5 text-sky-300" />}
                              </button>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  </div>
                  <div className="flex items-center justify-between gap-1.5 text-[10px]">
                    {mulliganLookup?.guide ? (
                      <span className="truncate text-slate-300">
                        {formatMulliganScope(mulliganLookup.guide)}
                      </span>
                    ) : (
                      <span className="truncate text-slate-400">
                        {state?.inGame && state.phase === "MULLIGAN"
                          ? "当前分段暂未缓存"
                          : "换牌阶段自动显示"}
                      </span>
                    )}
                    {mulliganLookup?.refreshingMatchup ? (
                      <span className="inline-flex items-center gap-1 shrink-0 rounded bg-sky-500/20 px-1.5 py-0.5 text-[9px] text-sky-200">
                        <RefreshCw className="h-2.5 w-2.5 animate-spin" />
                        同步中
                      </span>
                    ) : effectiveMulliganNote ? (
                      <button
                        ref={registerInteractiveTarget("mulligan-retry-btn")}
                        type="button"
                        onClick={() => {
                          mulliganLiveAttemptRef.current = null;
                          setMulliganRefreshNote(null);
                          setMulliganRev((v) => v + 1);
                        }}
                        title={effectiveMulliganNote.text}
                        className="inline-flex items-center gap-1 shrink-0 rounded bg-amber-500/20 px-1.5 py-0.5 text-[9px] text-amber-200 hover:bg-amber-500/30 transition cursor-pointer"
                      >
                        <RefreshCw className="h-2.5 w-2.5" />
                        {effectiveMulliganNote.status === "cf_challenge"
                          ? "需人机验证·重试"
                          : effectiveMulliganNote.status === "not_ready"
                            ? "未验证·重试"
                            : "刷新失败·重试"}
                      </button>
                    ) : null}
                  </div>
                </div>

                {state?.inGame && state.phase === "MULLIGAN" ? (
                  <div className="p-2 space-y-1.5">
                    {effectiveMulliganNote &&
                      (effectiveMulliganNote.status === "cf_challenge" ||
                        effectiveMulliganNote.status === "not_ready") && (
                        <div className="rounded-xl border border-amber-400/35 bg-amber-500/12 px-2.5 py-2 text-[10px] leading-relaxed text-amber-100 space-y-1">
                          <div className="font-bold text-amber-200">
                            {effectiveMulliganNote.status === "cf_challenge"
                              ? "需要手动通过 Cloudflare 人机验证"
                              : "需先在「环境卡组」完成一次验证"}
                          </div>
                          <div className="text-amber-100/90 space-y-0.5">
                            <div>1. 切回 HSBuddy 主窗口 → 点击左侧「环境卡组」</div>
                            <div>2. 在页面中完成 Cloudflare 人机验证</div>
                            <div>3. 完成后切回游戏自动刷新（或点右上角「重试」）</div>
                          </div>
                        </div>
                      )}
                    {openingHandCards.length === 0 ? (
                      <div className="py-3 text-center text-[11px] text-slate-400">
                        等待读取起手手牌...
                      </div>
                    ) : !mulliganLookup?.guide ? (
                      <div className="py-2.5 text-center text-[11px] text-sky-200">
                        {mulliganLookup?.refreshingMatchup
                          ? `正在拉取「${getMulliganRankLabel(mulliganRank)}」留牌数据...`
                          : effectiveMulliganNote &&
                              (effectiveMulliganNote.status === "cf_challenge" ||
                                effectiveMulliganNote.status === "not_ready")
                            ? `当前「${getMulliganRankLabel(mulliganRank)}」尚无本地缓存，按上方步骤完成验证即可加载`
                            : `「${getMulliganRankLabel(mulliganRank)}」暂未缓存，可切换其他段位或在卡组库同步`}
                      </div>
                    ) : (
                      openingHandCards.map((c) => {
                        const stat =
                          mulliganStatIndex.byDbf.get(c.dbfId) ??
                          mulliganStatIndex.byCardId.get(c.cardId);
                        const verdict = getMulliganVerdict(stat);
                        const showKeptLine =
                          stat != null && stat.keptImpact != null && stat.keptSamples >= 20;
                        return (
                          <div
                            key={`mg-${c.cardId}-${c.dbfId}`}
                            ref={registerTarget(`mg-${c.cardId}-${c.dbfId}`, {
                              kind: "card",
                              cardId: c.cardId,
                              name: c.name,
                              cost: c.cost,
                              text: c.text,
                              isHandCard: true,
                            })}
                            className="relative overflow-hidden rounded-xl border border-white/12 bg-slate-900/75 px-2 py-1.5 space-y-1"
                          >
                            <div
                              className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-30 bg-cover bg-center"
                              style={{
                                backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(c.cardId)})`,
                              }}
                            />
                            <div className="relative flex items-center justify-between gap-1.5">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-sky-500/35 text-[10px] font-bold text-sky-100">
                                  {c.cost}
                                </span>
                                <span className="truncate text-[11px] font-semibold text-slate-100">
                                  {c.name}
                                </span>
                                {c.count > 1 && (
                                  <span className="shrink-0 rounded bg-white/15 px-1 text-[9px] font-bold text-amber-200">
                                    ×{c.count}
                                  </span>
                                )}
                              </div>
                              <span
                                className={`shrink-0 rounded-md border px-1.5 py-0.5 text-[10px] font-bold ${verdict.overlayBadgeClass}`}
                              >
                                {verdict.label}
                              </span>
                            </div>

                            <div className="relative pl-6 space-y-0.5 text-[10px] leading-snug">
                              {stat && stat.mulliganImpact != null ? (
                                <>
                                  <div className="text-slate-300">
                                    起手胜率影响{" "}
                                    <span
                                      className={`font-mono font-bold ${impactTextClass(stat.mulliganImpact, true)}`}
                                    >
                                      {formatImpact(stat.mulliganImpact)}
                                    </span>
                                    <span className="text-slate-400">
                                      （{formatGamesCount(stat.mulliganSamples)}）
                                    </span>
                                  </div>
                                  {showKeptLine && (
                                    <div className="text-slate-400">
                                      主动留牌影响{" "}
                                      <span
                                        className={`font-mono font-semibold ${impactTextClass(stat.keptImpact, true)}`}
                                      >
                                        {formatImpact(stat.keptImpact)}
                                      </span>
                                      <span>（{formatGamesCount(stat.keptSamples)}）</span>
                                    </div>
                                  )}
                                </>
                              ) : (
                                <div className="text-slate-400">暂无该卡缓存数据</div>
                              )}
                            </div>
                          </div>
                        );
                      })
                    )}
                    {mulliganLookup?.guide && !mulliganLookup.exactMatch && (
                      <div className="pt-0.5 text-center text-[9px] text-slate-400">
                        当前对阵样本不足，已自动使用 {formatMulliganScope(mulliganLookup.guide)} 数据
                      </div>
                    )}
                    {mulliganLookup?.guide &&
                      mulliganLookup.exactMatch &&
                      mulliganLookup.linkedSourceKey?.startsWith("deck:") &&
                      mulliganLookup.guide.sourceKey.startsWith("arch:") && (
                        <div className="pt-0.5 text-center text-[9px] text-slate-400">
                          单套构筑对阵样本不足，已自动使用同原型对阵数据
                        </div>
                      )}
                  </div>
                ) : (
                  <div className="p-2 space-y-1.5 text-[11px] text-slate-300">
                    <div className="rounded-lg border border-white/10 bg-slate-900/60 px-2 py-1.5 space-y-0.5">
                      <div className="flex items-center justify-between">
                        <span className="font-medium text-slate-100">示例：起手核心牌</span>
                        <span className="rounded border border-emerald-400/45 bg-emerald-500/25 px-1.5 py-0.5 text-[9px] font-bold text-emerald-200">
                          必留
                        </span>
                      </div>
                      <div className="text-[10px] text-slate-300">
                        起手胜率影响{" "}
                        <span className="font-mono font-bold text-emerald-300">+4.2%</span>
                        <span className="text-slate-400">（5,653局）</span>
                      </div>
                      <div className="text-[10px] text-slate-400">
                        主动留牌影响{" "}
                        <span className="font-mono font-semibold text-emerald-300">+4.2%</span>
                        <span>（3,532局）</span>
                      </div>
                    </div>
                    <div className="rounded-lg border border-white/10 bg-slate-900/60 px-2 py-1.5 space-y-0.5">
                      <div className="flex items-center justify-between">
                        <span className="font-medium text-slate-100">示例：高费后期牌</span>
                        <span className="rounded border border-rose-400/40 bg-rose-500/20 px-1.5 py-0.5 text-[9px] font-bold text-rose-200">
                          建议换
                        </span>
                      </div>
                      <div className="text-[10px] text-slate-300">
                        起手胜率影响{" "}
                        <span className="font-mono font-bold text-rose-300">-3.8%</span>
                        <span className="text-slate-400">（1,420局）</span>
                      </div>
                    </div>
                    <div className="text-[10px] text-slate-400">
                      在「卡组库」同步驴子网留牌数据后，进入换牌阶段自动展示
                    </div>
                  </div>
                )}
              </div>
            </DraggablePanel>
          )}
        </>
      )}

      {/* 6. Click-through Hover Preview Tooltip (Card + Related Cards / Opp Hand Intel / Counter Details) */}
      {hovered && (() => {
        const openLeft = hovered.rect.left > window.innerWidth / 2;
        const topPx = Math.max(12, Math.min(window.innerHeight - 330, hovered.rect.top - 40));

        if (hovered.kind === "counter") {
          const leftPx = openLeft
            ? Math.max(12, hovered.rect.left - 268)
            : Math.min(window.innerWidth - 268, hovered.rect.right + 10);
          return (
            <div
              style={{ left: `${leftPx}px`, top: `${Math.max(12, hovered.rect.top - 8)}px` }}
              className="pointer-events-none fixed z-50 w-64 rounded-xl glass-panel p-2.5 shadow-2xl space-y-1"
            >
              <div className="text-xs font-bold text-slate-100">
                {hovered.counter.label} · {hovered.counter.value}
              </div>
              {hovered.counter.details.map((line, i) => (
                <div key={i} className="text-[10px] text-slate-300 leading-snug">
                  • {line}
                </div>
              ))}
            </div>
          );
        }

        if (hovered.kind === "oppHand") {
          const h = hovered.hand;
          const origin =
            ORIGIN_META[
              h.originKind ||
                (h.isCoin
                  ? "COIN"
                  : h.isGenerated
                    ? "GENERATED"
                    : h.isMulligan
                      ? "MULLIGAN"
                      : "DRAW")
            ] ?? ORIGIN_META.DRAW;
          const leftPx = openLeft
            ? Math.max(12, hovered.rect.left - 224)
            : Math.min(window.innerWidth - 224, hovered.rect.right + 12);

          return (
            <div
              style={{ left: `${leftPx}px`, top: `${topPx}px` }}
              className="pointer-events-none fixed z-50 w-52 rounded-2xl glass-panel p-2.5 shadow-2xl space-y-1.5"
            >
              {h.revealedCardId ? (
                <img
                  src={
                    cachedRenderSrc[h.revealedCardId] ||
                    cardRenderUrl(h.revealedCardId, settings?.locale ?? "zhCN")
                  }
                  alt={h.revealedName || h.revealedCardId}
                  className="w-full rounded-xl object-contain"
                  onError={(e) => {
                    (e.target as HTMLImageElement).style.display = "none";
                  }}
                />
              ) : (
                <div className="flex items-center justify-between border-b border-white/10 pb-1.5">
                  <span className="text-xs font-bold text-slate-100">未知对手手牌</span>
                  <span className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] text-amber-300">
                    第 {h.turnAcquired} 回合
                  </span>
                </div>
              )}

              <div className="space-y-1 text-[10px] text-slate-300">
                <div className="flex items-center justify-between">
                  <span className="text-slate-400">入手方式</span>
                  <span className="font-semibold text-slate-100">
                    {origin.label} · T{h.turnAcquired}
                  </span>
                </div>

                {h.creatorName && (
                  <div className="rounded-lg border border-purple-400/25 bg-purple-500/15 p-1.5 space-y-1">
                    <div className="text-[10px] text-purple-200 font-medium">
                      {h.originKind === "BOUNCED" ? "原衍生来源：" : "衍生来源："}
                      {h.creatorName}
                    </div>
                    {!h.revealedCardId && h.creatorCardId && (
                      <img
                        src={cardTileUrl(h.creatorCardId)}
                        alt={h.creatorName}
                        className="h-9 w-full rounded object-cover opacity-90"
                        onError={(e) => {
                          (e.target as HTMLImageElement).style.display = "none";
                        }}
                      />
                    )}
                  </div>
                )}

                {h.currentCost != null && (
                  <div className="flex items-center justify-between">
                    <span className="text-slate-400">费用变化</span>
                    <span className="font-mono font-semibold text-sky-300">
                      {h.baseCost != null && h.baseCost !== h.currentCost
                        ? `${h.baseCost} → ${h.currentCost} 费`
                        : `${h.currentCost} 费`}
                    </span>
                  </div>
                )}

                {((h.buffAttack ?? 0) !== 0 || (h.buffHealth ?? 0) !== 0) && (
                  <div className="flex items-center justify-between">
                    <span className="text-slate-400">手牌身材 Buff</span>
                    <span className="font-mono font-bold text-emerald-300">
                      {(h.buffAttack ?? 0) >= 0 ? `+${h.buffAttack ?? 0}` : h.buffAttack}/
                      {(h.buffHealth ?? 0) >= 0 ? `+${h.buffHealth ?? 0}` : h.buffHealth}
                    </span>
                  </div>
                )}

                {h.enchantmentNames && h.enchantmentNames.length > 0 && (
                  <div className="space-y-0.5 pt-0.5 border-t border-white/10">
                    <div className="text-[9px] text-emerald-300 font-semibold">手牌附魔</div>
                    {h.enchantmentNames.slice(0, 4).map((en, i) => (
                      <div key={i} className="truncate text-[10px] text-slate-200">
                        ✦ {en}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          );
        }

        // Default: kind === "card" (with optional Related Cards strip + Hand Discover Pool badge)
        const relToShow = showRelatedCards ? relatedCards.slice(0, 4) : [];
        const totalWidth = 208 + (relToShow.length > 0 ? Math.min(relToShow.length, 2) * 144 + 8 : 0);
        const leftPx = openLeft
          ? Math.max(12, hovered.rect.left - totalWidth - 12)
          : Math.min(window.innerWidth - totalWidth - 12, hovered.rect.right + 12);

        return (
          <div
            style={{ left: `${leftPx}px`, top: `${topPx}px` }}
            className={`pointer-events-none fixed z-50 flex items-start gap-2 ${
              openLeft ? "flex-row-reverse" : "flex-row"
            }`}
          >
            <div className="w-52 rounded-2xl glass-panel p-2.5 shadow-2xl">
              <img
                src={
                  cachedRenderSrc[hovered.cardId] ||
                  cardRenderUrl(hovered.cardId, settings?.locale ?? "zhCN")
                }
                alt={hovered.name}
                className="w-full rounded-xl object-contain"
                onError={(e) => {
                  (e.target as HTMLImageElement).style.display = "none";
                }}
              />
              <div className="mt-1.5 space-y-0.5 px-1">
                <div className="flex items-center justify-between text-xs font-bold text-slate-100">
                  <span className="truncate">{hovered.name}</span>
                  <span className="shrink-0 text-sky-300">{hovered.cost} 费</span>
                </div>
                {hovered.text && (
                  <p className="text-[10px] leading-snug text-slate-300">{hovered.text}</p>
                )}
                {hoveredDiscoverInfo && (
                  <div className="mt-1.5 rounded-lg border border-sky-400/30 bg-sky-500/15 px-2 py-1 text-[10px] text-sky-200">
                    <div className="font-semibold">
                      候选池 {hoveredDiscoverInfo.totalCount} 张 · 命中{" "}
                      {hoveredDiscoverInfo.hitRatePercent.toFixed(1)}%
                    </div>
                    <div className="text-[9px] text-sky-300/80">
                      {hoveredDiscoverInfo.ruleLabel}（
                      {hoveredDiscoverInfo.isStandardPool ? "标准池" : "狂野池"}）
                    </div>
                  </div>
                )}
              </div>
            </div>

            {relToShow.length > 0 && (
              <div className="grid grid-cols-2 gap-1.5 max-w-[292px]">
                {relToShow.map((rc) => (
                  <div
                    key={rc.cardId}
                    className="w-36 rounded-xl glass-panel p-1.5 shadow-xl space-y-1"
                  >
                    <img
                      src={cardRenderUrl(rc.cardId, settings?.locale ?? "zhCN")}
                      alt={rc.name}
                      className="w-full rounded-lg object-contain"
                      onError={(e) => {
                        (e.target as HTMLImageElement).style.display = "none";
                      }}
                    />
                    <div className="flex items-center justify-between text-[10px] font-semibold text-slate-100 px-0.5">
                      <span className="truncate">{rc.name}</span>
                      <span className="shrink-0 text-sky-300">{rc.cost}</span>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        );
      })()}
    </div>
  );
};

export default OverlayApp;
