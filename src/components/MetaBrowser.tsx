import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowLeft,
  ArrowRight,
  BarChart3,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Copy,
  Download,
  ExternalLink,
  Flame,
  Globe,
  Languages,
  Layers,
  LayoutGrid,
  Power,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  Target,
  Trophy,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import {
  CLASS_META,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type MetaActionToast,
  type MetaArchetypeItem,
  type MetaBrowserStatus,
  type MetaDeckItem,
  type MetaDecksSnapshot,
  type MetaTierSnapshot,
} from "../types/tracker";

interface Props {
  settings: AppSettings | null;
  inGame?: boolean;
  onSettingsChanged: (s: AppSettings) => void;
  onDecksChanged: () => void;
  onActiveDeckChanged: () => void;
}

type SubTab = "decks" | "meta";
type FormatParam = "2" | "1";
type RankParam = "diamond_to_legend" | "diamond_4to1" | "top_legend" | "top_5k" | "all";
type PeriodParam = "past_3_days" | "past_7_days" | "past_day" | "current_patch";
type SortBy = "winrate" | "games" | "dust";
type MetaSortBy = "winrate" | "popularity" | "games";
type MinGamesFilter = 0 | 200 | 1000;

function isHsguruDecksUrl(url?: string | null): boolean {
  if (!url) return false;
  try {
    const parsed = new URL(url);
    return parsed.pathname.toLowerCase().startsWith("/decks");
  } catch {
    return false;
  }
}

function isHsguruMetaUrl(url?: string | null): boolean {
  if (!url) return false;
  try {
    const parsed = new URL(url);
    return /^\/(meta|archetypes?)(\/|$)/i.test(parsed.pathname);
  } catch {
    return false;
  }
}

function buildHsguruUrl(
  subTab: SubTab,
  format: FormatParam,
  rank: RankParam,
  period: PeriodParam,
  archetype?: string | null
): string {
  const params = new URLSearchParams();
  params.set("format", format);
  if (rank !== "diamond_to_legend") params.set("rank", rank);
  if (period !== "past_3_days") params.set("period", period);
  if (subTab === "decks" && archetype) {
    params.set("player_deck_archetype[]", archetype);
  }
  const path = subTab === "meta" ? "meta" : "decks";
  return `https://www.hsguru.com/${path}?${params.toString()}`;
}

export const MetaBrowser: React.FC<Props> = ({
  settings,
  inGame = false,
  onSettingsChanged,
  onDecksChanged,
  onActiveDeckChanged,
}) => {
  const webHostRef = useRef<HTMLDivElement | null>(null);
  const [subTab, setSubTab] = useState<SubTab>("decks");
  const [viewMode, setViewMode] = useState<"native" | "web">("native");
  const [cfChallenge, setCfChallenge] = useState(false);
  const [released, setReleased] = useState(false);
  const [loadingDecks, setLoadingDecks] = useState(true);
  const [loadingTiers, setLoadingTiers] = useState(false);

  const [formatParam, setFormatParam] = useState<FormatParam>("2");
  const [rankParam, setRankParam] = useState<RankParam>("diamond_to_legend");
  const [periodParam, setPeriodParam] = useState<PeriodParam>("past_3_days");
  const [activeArchetypeFilter, setActiveArchetypeFilter] = useState<{
    nameZh: string;
    rawName: string;
  } | null>(null);

  const [classFilter, setClassFilter] = useState<string>("ALL");
  const [minGamesFilter, setMinGamesFilter] = useState<MinGamesFilter>(0);
  const [searchQuery, setSearchQuery] = useState("");
  const [sortBy, setSortBy] = useState<SortBy>("winrate");
  const [metaSortBy, setMetaSortBy] = useState<MetaSortBy>("winrate");
  const [expandedDeckId, setExpandedDeckId] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const [status, setStatus] = useState<MetaBrowserStatus | null>(null);
  const [snapshot, setSnapshot] = useState<MetaDecksSnapshot | null>(null);
  const [tierSnapshot, setTierSnapshot] = useState<MetaTierSnapshot | null>(null);
  const [toast, setToast] = useState<MetaActionToast | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const webEntryUrlRef = useRef<string | null>(null);
  const webNavigatedRef = useRef(false);
  const viewModeRef = useRef<"native" | "web">("native");

  useEffect(() => {
    viewModeRef.current = viewMode;
  }, [viewMode]);

  const enhancedStyle = settings?.metaEnhancedStyle ?? true;
  const translateZh = settings?.metaTranslateZh ?? true;

  // Show the live child WebView whenever Cloudflare asks for verification OR user chose "原网页"
  const showWebView = !released && (viewMode === "web" || cfChallenge);

  const syncWebView = useCallback(async () => {
    if (released) {
      await api.metaBrowserSync(false, 0, 0, 0, 0, false).catch(() => {});
      return;
    }
    if (!showWebView) {
      // Keep child WebView loaded off-screen (1280x900 hidden) so HSGuru renders & extracts cleanly
      try {
        const st = await api.metaBrowserSync(false, 0, 0, 0, 0, true);
        setStatus(st);
        setErrorMsg(null);
      } catch (e) {
        setErrorMsg(String(e));
      }
      return;
    }
    const el = webHostRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width < 20 || rect.height < 20) return;
    try {
      const st = await api.metaBrowserSync(
        true,
        Math.round(rect.left),
        Math.round(rect.top),
        Math.round(rect.width),
        Math.round(rect.height),
        true
      );
      setStatus(st);
      setErrorMsg(null);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }, [released, showWebView]);

  // Initial load + ResizeObserver when WebView is visible + hide on unmount
  useEffect(() => {
    const rafId = window.requestAnimationFrame(() => {
      syncWebView();
    });

    const el = webHostRef.current;
    let ro: ResizeObserver | null = null;
    if (el) {
      ro = new ResizeObserver(() => {
        syncWebView();
      });
      ro.observe(el);
    }

    const onWinResize = () => syncWebView();
    window.addEventListener("resize", onWinResize);

    return () => {
      window.cancelAnimationFrame(rafId);
      ro?.disconnect();
      window.removeEventListener("resize", onWinResize);
      api.metaBrowserSync(false, 0, 0, 0, 0, false).catch(() => {});
    };
  }, [syncWebView]);

  // Re-sync bounds when toast/banner changes height in WebView mode
  useEffect(() => {
    if (!showWebView) return;
    const id = window.requestAnimationFrame(() => syncWebView());
    return () => window.cancelAnimationFrame(id);
  }, [showWebView, toast, errorMsg, cfChallenge, syncWebView]);

  // Hydrate existing snapshots & listen for live updates from backend
  useEffect(() => {
    api
      .getMetaDecks()
      .then((snap) => {
        if (snap && snap.decks.length > 0) {
          setSnapshot(snap);
          setLoadingDecks(false);
        }
        if (snap?.cfChallenge) {
          setCfChallenge(true);
        }
      })
      .catch(() => {});

    api
      .getMetaTiers()
      .then((snap) => {
        if (snap && snap.archetypes.length > 0) {
          setTierSnapshot(snap);
          setLoadingTiers(false);
        }
        if (snap?.cfChallenge) {
          setCfChallenge(true);
        }
      })
      .catch(() => {});

    api
      .metaBrowserStatus()
      .then((st) => {
        setStatus(st);
        if (st.cfChallenge) setCfChallenge(true);
        if (st.currentUrl && /\/(meta|archetypes?)(\?|$|\/)/i.test(st.currentUrl)) {
          setSubTab("meta");
        }
      })
      .catch(() => {});

    const unlisteners = [
      events.onMetaDecksUpdated((snap) => {
        setSnapshot(snap);
        setCfChallenge(false);
        setLoadingDecks(false);
      }),
      events.onMetaTiersUpdated((snap) => {
        setTierSnapshot(snap);
        setCfChallenge(false);
        setLoadingTiers(false);
      }),
      events.onMetaUrlChanged((nextUrl) => {
        setStatus((prev) => (prev ? { ...prev, currentUrl: nextUrl } : prev));
        if (
          viewModeRef.current === "web" &&
          webEntryUrlRef.current &&
          nextUrl &&
          nextUrl !== webEntryUrlRef.current
        ) {
          webNavigatedRef.current = true;
        }
      }),
      events.onMetaCfState((active) => {
        setCfChallenge(active);
        if (active) {
          setLoadingDecks(false);
          setLoadingTiers(false);
        }
      }),
      events.onMetaActionToast((t) => {
        setToast(t);
        if (t.kind === "import") {
          onDecksChanged();
        }
        if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
        toastTimerRef.current = window.setTimeout(() => {
          setToast(null);
        }, 6500);
      }),
    ];

    return () => {
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
      unlisteners.forEach((p) => p.then((fn) => fn()));
    };
  }, [onDecksChanged]);

  const navigateWithFilters = async (
    nextSubTab: SubTab,
    nextFmt: FormatParam,
    nextRank: RankParam,
    nextPeriod: PeriodParam,
    archetypeOverride?: { nameZh: string; rawName: string; url?: string | null } | null
  ) => {
    setSubTab(nextSubTab);
    setFormatParam(nextFmt);
    setRankParam(nextRank);
    setPeriodParam(nextPeriod);
    setClassFilter("ALL");
    setMinGamesFilter(0);
    setSearchQuery("");
    setErrorMsg(null);

    if (nextSubTab === "decks" && archetypeOverride) {
      setActiveArchetypeFilter({
        nameZh: archetypeOverride.nameZh,
        rawName: archetypeOverride.rawName,
      });
    } else {
      setActiveArchetypeFilter(null);
    }

    if (nextSubTab === "meta") {
      setLoadingTiers(true);
    } else {
      setLoadingDecks(true);
      if (archetypeOverride) {
        setSnapshot(null);
      }
    }

    if (released) setReleased(false);
    const url =
      nextSubTab === "decks" && isHsguruDecksUrl(archetypeOverride?.url)
        ? archetypeOverride!.url!
        : buildHsguruUrl(
            nextSubTab,
            nextFmt,
            nextRank,
            nextPeriod,
            archetypeOverride?.rawName ?? null
          );
    webEntryUrlRef.current = url;
    webNavigatedRef.current = false;
    try {
      const st = await api.metaBrowserNavigate(url);
      setStatus(st);
      window.requestAnimationFrame(() => syncWebView());
      window.setTimeout(() => {
        api.metaBrowserEvalAction("extract").catch(() => {});
      }, 3500);
    } catch (e) {
      setErrorMsg(String(e));
      setLoadingDecks(false);
      setLoadingTiers(false);
    }
  };

  const handleEnterWebMode = async () => {
    webNavigatedRef.current = false;
    try {
      const st = await api.metaBrowserStatus();
      setStatus(st);
      webEntryUrlRef.current = st.currentUrl || status?.currentUrl || null;
    } catch {
      webEntryUrlRef.current = status?.currentUrl || null;
    }
    setViewMode("web");
  };

  const handleReturnToNative = async () => {
    const wasInWeb = viewMode === "web";
    setViewMode("native");

    if (wasInWeb && !cfChallenge && !released) {
      let liveUrl = status?.currentUrl || "";
      try {
        const st = await api.metaBrowserStatus();
        setStatus(st);
        if (st.currentUrl) liveUrl = st.currentUrl;
      } catch {
        // Fallback to cached status URL
      }

      const matchesCurrentTab =
        subTab === "meta" ? isHsguruMetaUrl(liveUrl) : isHsguruDecksUrl(liveUrl);
      const urlChangedInWeb =
        webNavigatedRef.current ||
        (Boolean(webEntryUrlRef.current) && Boolean(liveUrl) && liveUrl !== webEntryUrlRef.current);

      webNavigatedRef.current = false;
      if (!matchesCurrentTab || urlChangedInWeb) {
        await navigateWithFilters(
          subTab,
          formatParam,
          rankParam,
          periodParam,
          subTab === "decks" ? activeArchetypeFilter : null
        );
        return;
      }
    }

    if (
      !cfChallenge &&
      ((subTab === "decks" && decks.length === 0) ||
        (subTab === "meta" && archetypes.length === 0))
    ) {
      api.metaBrowserEvalAction("extract").catch(() => {});
    }
  };

  const handleInspectArchetypeDecks = (arch: MetaArchetypeItem) => {
    setViewMode("native");
    navigateWithFilters("decks", formatParam, rankParam, periodParam, {
      nameZh: arch.nameZh,
      rawName: arch.rawName,
      url: arch.archetypeUrl,
    });
  };

  const handleRefresh = async () => {
    if (subTab === "meta") {
      setLoadingTiers(true);
    } else {
      setLoadingDecks(true);
    }
    setErrorMsg(null);
    if (released) {
      setReleased(false);
      return;
    }
    await api.metaBrowserEvalAction("reload").catch(() => {});
  };

  const handleToggleEnhanced = async () => {
    try {
      const base = settings ?? (await api.getSettings());
      const saved = await api.patchSettings({
        metaEnhancedStyle: !(base.metaEnhancedStyle ?? true),
      });
      onSettingsChanged(saved);
      await api.metaBrowserEvalAction("sync_config").catch(() => {});
    } catch (e) {
      setErrorMsg(`切换网页净化模式失败：${String(e)}`);
    }
  };

  const handleToggleTranslate = async () => {
    try {
      const base = settings ?? (await api.getSettings());
      const saved = await api.patchSettings({
        metaTranslateZh: !(base.metaTranslateZh ?? true),
      });
      onSettingsChanged(saved);
      await api.metaBrowserEvalAction("sync_config").catch(() => {});
    } catch (e) {
      setErrorMsg(`切换翻译开关失败：${String(e)}`);
    }
  };

  const handleReleaseMemory = async () => {
    try {
      const st = await api.metaBrowserDestroy();
      setStatus(st);
      setReleased(true);
      setCfChallenge(false);
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleCopyDeck = async (deck: MetaDeckItem) => {
    try {
      await api.metaCopyDeck(deck.deckCode, deck.nameZh);
      setCopiedId(deck.id);
      window.setTimeout(() => {
        setCopiedId((cur) => (cur === deck.id ? null : cur));
      }, 1800);
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleImportDeck = async (deck: MetaDeckItem, setActive: boolean) => {
    try {
      await api.metaImportDeck(deck.deckCode, deck.nameZh, setActive);
      onDecksChanged();
      if (setActive) {
        onActiveDeckChanged();
      }
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleSetActiveImportedDeck = async (deckId: string) => {
    await api.setActiveDeck(deckId);
    onActiveDeckChanged();
    setToast({
      kind: "copy",
      title: "已切换为当前追踪卡组",
      message: "对局开始后将自动在右侧浮窗追踪该套牌",
    });
  };

  const decks = snapshot?.decks ?? [];
  const archetypes = tierSnapshot?.archetypes ?? [];

  // Class counts for quick class pills (Decks view)
  const classCounts = useMemo(() => {
    const map: Record<string, number> = {};
    for (const d of decks) {
      const cls = d.heroClass.toUpperCase();
      map[cls] = (map[cls] ?? 0) + 1;
    }
    return map;
  }, [decks]);

  // Class meta share aggregation for Meta Tier List view
  const metaClassShares = useMemo(() => {
    const byClass: Record<
      string,
      { pop: number; games: number; count: number }
    > = {};
    let totalPop = 0;
    let totalGames = 0;
    for (const a of archetypes) {
      const cls = a.heroClass.toUpperCase();
      if (!byClass[cls]) byClass[cls] = { pop: 0, games: 0, count: 0 };
      const p = a.popularity ?? 0;
      const g = a.games ?? 0;
      byClass[cls].pop += p;
      byClass[cls].games += g;
      byClass[cls].count += 1;
      totalPop += p;
      totalGames += g;
    }

    const usePop = totalPop > 1;
    const useGames = !usePop && totalGames > 0;
    const denom = usePop ? totalPop : useGames ? totalGames : Math.max(1, archetypes.length);

    return Object.entries(byClass)
      .filter(([k]) => k !== "NEUTRAL")
      .map(([cls, v]) => {
        const raw = usePop ? v.pop : useGames ? v.games : v.count;
        const share = (raw / denom) * 100;
        return { cls, share, count: v.count, games: v.games };
      })
      .sort((a, b) => b.share - a.share);
  }, [archetypes]);

  const metaTotalGames = useMemo(
    () => archetypes.reduce((acc, a) => acc + (a.games ?? 0), 0),
    [archetypes]
  );

  const maxArchetypePop = useMemo(
    () => Math.max(1, ...archetypes.map((a) => a.popularity ?? 0)),
    [archetypes]
  );

  const filteredArchetypes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const list = archetypes.filter((a) => {
      if (classFilter !== "ALL" && a.heroClass.toUpperCase() !== classFilter) {
        return false;
      }
      if (minGamesFilter > 0 && (a.games ?? 0) < minGamesFilter) {
        return false;
      }
      if (!q) return true;
      return (
        a.nameZh.toLowerCase().includes(q) ||
        a.rawName.toLowerCase().includes(q) ||
        (CLASS_META[a.heroClass]?.zh ?? "").includes(q)
      );
    });

    const sorted = [...list];
    sorted.sort((a, b) => {
      if (metaSortBy === "popularity") {
        return (b.popularity ?? 0) - (a.popularity ?? 0);
      }
      if (metaSortBy === "games") {
        return (b.games ?? 0) - (a.games ?? 0);
      }
      return (b.winrate ?? 0) - (a.winrate ?? 0);
    });
    return sorted;
  }, [archetypes, classFilter, minGamesFilter, searchQuery, metaSortBy]);

  const filteredDecks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const list = decks.filter((d) => {
      if (classFilter !== "ALL" && d.heroClass.toUpperCase() !== classFilter) {
        return false;
      }
      if (!q) return true;
      if (
        d.nameZh.toLowerCase().includes(q) ||
        d.rawName.toLowerCase().includes(q) ||
        (CLASS_META[d.heroClass]?.zh ?? "").includes(q)
      ) {
        return true;
      }
      return d.cards.some((c) => c.name.toLowerCase().includes(q));
    });

    const sorted = [...list];
    sorted.sort((a, b) => {
      if (sortBy === "games") {
        return (b.games ?? 0) - (a.games ?? 0);
      }
      if (sortBy === "dust") {
        return a.dustCost - b.dustCost;
      }
      return (b.winrate ?? 0) - (a.winrate ?? 0);
    });
    return sorted;
  }, [decks, classFilter, searchQuery, sortBy]);

  const isLoadingCurrent = subTab === "meta" ? loadingTiers : loadingDecks;

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-[var(--bg)]">
      {/* 52px Native Toolbar */}
      <div className="flex min-h-[52px] shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] bg-[var(--nav-bg)] px-4 py-2 backdrop-blur-xl">
        {/* Left: Sub-Tab (热门卡组 / 环境梯队) + Native Chinese Format / Rank / Period Controls */}
        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
            <button
              type="button"
              onClick={() => navigateWithFilters("decks", formatParam, rankParam, periodParam)}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium transition-all ${
                subTab === "decks"
                  ? "bg-[var(--bg-elevated)] text-[var(--accent-text)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <Flame className="h-3.5 w-3.5" />
              热门卡组
            </button>
            <button
              type="button"
              onClick={() => navigateWithFilters("meta", formatParam, rankParam, periodParam)}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium transition-all ${
                subTab === "meta"
                  ? "bg-[var(--bg-elevated)] text-[var(--accent-text)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <Trophy className="h-3.5 w-3.5" />
              环境排行
            </button>
          </div>

          <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
            {(
              [
                { id: "2", label: "标准" },
                { id: "1", label: "狂野" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => navigateWithFilters(subTab, opt.id, rankParam, periodParam)}
                className={`rounded-lg px-2.5 py-1 text-xs font-medium transition-all ${
                  formatParam === opt.id
                    ? "apple-btn-primary font-semibold shadow-xs"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>

          <select
            value={rankParam}
            onChange={(e) =>
              navigateWithFilters(subTab, formatParam, e.target.value as RankParam, periodParam)
            }
            className="apple-input rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs"
            title="筛选分段"
          >
            <option value="diamond_to_legend">钻五至传说</option>
            <option value="diamond_4to1">钻4 - 钻1</option>
            <option value="top_legend">传说前 1000</option>
            <option value="top_5k">传说前 5000</option>
            <option value="all">全分段</option>
          </select>

          <select
            value={periodParam}
            onChange={(e) =>
              navigateWithFilters(subTab, formatParam, rankParam, e.target.value as PeriodParam)
            }
            className="apple-input rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs"
            title="筛选时间范围"
          >
            <option value="past_3_days">最近 3 天</option>
            <option value="past_7_days">最近 7 天</option>
            <option value="past_day">最近 24 小时</option>
            <option value="current_patch">当前补丁</option>
          </select>
        </div>

        {/* Right: Native vs Web View Mode + Refresh / External / Release */}
        <div className="flex items-center gap-1.5">
          <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-[11px]">
            <button
              type="button"
              onClick={handleReturnToNative}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 font-medium transition-all ${
                !showWebView
                  ? "bg-[var(--bg-elevated)] text-[var(--accent-text)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <LayoutGrid className="h-3 w-3" />
              原生卡片
            </button>
            <button
              type="button"
              onClick={handleEnterWebMode}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 font-medium transition-all ${
                showWebView
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <Globe className="h-3 w-3" />
              原网页
            </button>
          </div>

          <button
            type="button"
            onClick={handleRefresh}
            title={subTab === "meta" ? "刷新环境梯队数据" : "刷新环境卡组数据"}
            className="apple-btn-secondary rounded-lg p-1.5"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${isLoadingCurrent && !cfChallenge ? "animate-spin" : ""}`}
            />
          </button>

          <button
            type="button"
            onClick={() => api.metaBrowserOpenExternal().catch(console.error)}
            title="在外部系统浏览器中打开"
            className="apple-btn-secondary rounded-lg p-1.5"
          >
            <ExternalLink className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            disabled={released}
            onClick={handleReleaseMemory}
            title="销毁内嵌 WebView 进程释放内存"
            className="inline-flex items-center gap-1 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2 py-1.5 text-[11px] text-[var(--text-secondary)] hover:border-rose-500/40 hover:bg-rose-500/12 hover:text-rose-600 dark:hover:text-rose-300 disabled:opacity-35 transition"
          >
            <Power className="h-3 w-3" />
            释放内存
          </button>
        </div>
      </div>

      {/* Extra Web-Mode Controls Sub-bar (only when viewing raw webpage) */}
      {showWebView && !cfChallenge && (
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--border)] bg-[var(--bg-elevated)] px-4 py-1.5 text-[11px]">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => api.metaBrowserEvalAction("back").catch(() => {})}
              className="apple-btn-secondary rounded-md p-1"
              title="后退"
            >
              <ArrowLeft className="h-3 w-3" />
            </button>
            <button
              type="button"
              onClick={() => api.metaBrowserEvalAction("forward").catch(() => {})}
              className="apple-btn-secondary rounded-md p-1"
              title="前进"
            >
              <ArrowRight className="h-3 w-3" />
            </button>
            <button
              type="button"
              onClick={() => {
                if (status?.currentUrl && /\/(meta|archetypes?)(\?|$|\/)/i.test(status.currentUrl)) {
                  setSubTab("meta");
                }
                api.metaBrowserEvalAction("extract").catch(() => {});
                setViewMode("native");
              }}
              className="ml-1 inline-flex items-center gap-1 rounded-md border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2 py-0.5 font-medium text-[var(--accent-text)] hover:brightness-105"
            >
              <LayoutGrid className="h-3 w-3" />
              提取当前页到原生卡片视图
            </button>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={handleToggleEnhanced}
              title="隐藏广告位、赞助横幅、Cookie 弹窗与冗余页脚并优化滚动条（保留原站配色）"
              className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 transition ${
                enhancedStyle
                  ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                  : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)]"
              }`}
            >
              <Sparkles className="h-3 w-3" />
              {enhancedStyle ? "网页去广告净化" : "网页原版样式"}
            </button>
            <button
              type="button"
              onClick={handleToggleTranslate}
              className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 transition ${
                translateZh
                  ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                  : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)]"
              }`}
            >
              <Languages className="h-3 w-3" />
              {translateZh ? "网页中文翻译" : "网页英文原版"}
            </button>
          </div>
        </div>
      )}

      {/* Cloudflare Verification Banner (Auto-surfaced when needed, zero bypass) */}
      {cfChallenge && !released && (
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-amber-500/30 bg-amber-500/12 px-4 py-2 text-xs text-amber-800 dark:text-amber-200">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
            <span>
              <strong>需要完成 Cloudflare 人机验证</strong>
              ：请直接点击下方验证框，通过后会自动保存本地会话并切回原生中文卡组视图。
            </span>
          </div>
        </div>
      )}

      {/* Action Toast (Copy / Silent Deck Import) */}
      {toast && (
        <div
          className={`flex shrink-0 items-center justify-between gap-3 border-b px-4 py-2 text-xs ${
            toast.kind === "error"
              ? "border-rose-500/30 bg-rose-500/12 text-rose-700 dark:text-rose-200"
              : "border-emerald-500/30 bg-emerald-500/12 text-emerald-800 dark:text-emerald-200"
          }`}
        >
          <div className="flex items-center gap-2 min-w-0">
            {toast.kind === "error" ? (
              <AlertCircle className="h-4 w-4 shrink-0 text-rose-500" />
            ) : (
              <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-500" />
            )}
            <span className="font-semibold shrink-0">{toast.title}</span>
            <span className="truncate opacity-85">{toast.message}</span>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            {toast.kind === "import" && toast.deckId && (
              <button
                type="button"
                onClick={() => handleSetActiveImportedDeck(toast.deckId!)}
                className="apple-btn-primary rounded-lg px-2.5 py-1 text-[11px] font-semibold"
              >
                设为当前卡组
              </button>
            )}
            <button
              type="button"
              onClick={() => setToast(null)}
              className="rounded p-0.5 opacity-70 hover:opacity-100"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}

      {errorMsg && (
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-rose-500/30 bg-rose-500/12 px-4 py-2 text-xs text-rose-700 dark:text-rose-200">
          <span>环境数据异常：{errorMsg}</span>
          <button
            type="button"
            onClick={() => setErrorMsg(null)}
            className="text-[11px] underline"
          >
            关闭
          </button>
        </div>
      )}

      {/* Main Content Area: Either Released Placeholder, Live WebView Host, or 100% Native Card Gallery */}
      {released ? (
        <div className="flex flex-1 items-center justify-center p-6">
          <div className="apple-card max-w-sm rounded-2xl p-6 text-center space-y-4">
            <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
              <Globe className="h-6 w-6" />
            </div>
            <div className="space-y-1">
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                已释放内嵌浏览器内存
              </div>
              <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                已销毁驴子网 WebView2 子进程；你的 Cookie 验证会话已持久化保存，随时可恢复加载。
              </p>
            </div>
            <button
              type="button"
              onClick={() => {
                setReleased(false);
                if (subTab === "meta") setLoadingTiers(true);
                else setLoadingDecks(true);
              }}
              className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold"
            >
              <RefreshCw className="h-3.5 w-3.5" />
              重新加载环境数据
            </button>
          </div>
        </div>
      ) : showWebView ? (
        <div ref={webHostRef} className="relative flex-1 min-h-0 w-full bg-[var(--bg)]">
          <div className="flex h-full w-full items-center justify-center text-xs text-[var(--text-tertiary)] select-none">
            正在显示驴子网原网页...
          </div>
        </div>
      ) : subTab === "meta" ? (
        /* ==================== Native Meta Tier List View (/meta) ==================== */
        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          {/* Class Meta Share Overview Card */}
          {archetypes.length > 0 && metaClassShares.length > 0 && (
            <div className="apple-card rounded-2xl p-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <div className="flex h-7 w-7 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
                    <BarChart3 className="h-4 w-4" />
                  </div>
                  <div>
                    <div className="text-xs font-bold text-[var(--text-primary)]">
                      {formatParam === "2" ? "标准天梯" : "狂野天梯"}职业环境占比
                    </div>
                    <div className="text-[11px] text-[var(--text-secondary)]">
                      共 {archetypes.length} 个环境原型
                      {metaTotalGames > 0 && (
                        <span> · 总样本 {metaTotalGames.toLocaleString()} 场</span>
                      )}
                    </div>
                  </div>
                </div>
                {classFilter !== "ALL" && (
                  <button
                    type="button"
                    onClick={() => setClassFilter("ALL")}
                    className="inline-flex items-center gap-1 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2 py-1 text-[11px] font-medium text-[var(--accent-text)] hover:brightness-105 transition"
                  >
                    <X className="h-3 w-3" />
                    清除职业筛选
                  </button>
                )}
              </div>

              {/* Segmented Horizontal Class Share Bar */}
              <div className="flex h-2.5 w-full overflow-hidden rounded-full bg-[var(--bg-subtle)] border border-[var(--border)]">
                {metaClassShares.map(({ cls, share }) => {
                  const meta = CLASS_META[cls] ?? CLASS_META.NEUTRAL;
                  const dimmed = classFilter !== "ALL" && classFilter !== cls;
                  return (
                    <button
                      key={cls}
                      type="button"
                      onClick={() => setClassFilter(classFilter === cls ? "ALL" : cls)}
                      style={{
                        width: `${Math.max(1.2, share)}%`,
                        backgroundColor: meta.color,
                        opacity: dimmed ? 0.22 : 0.92,
                      }}
                      title={`${meta.zh}：${share.toFixed(1)}%`}
                      className="h-full transition-opacity hover:opacity-100"
                    />
                  );
                })}
              </div>

              {/* Interactive Class Share Legend Pills */}
              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setClassFilter("ALL")}
                  className={`rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                    classFilter === "ALL"
                      ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)] font-semibold"
                      : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  全部职业
                </button>
                {metaClassShares.map(({ cls, share, count }) => {
                  const meta = CLASS_META[cls] ?? CLASS_META.NEUTRAL;
                  const active = classFilter === cls;
                  return (
                    <button
                      key={cls}
                      type="button"
                      onClick={() => setClassFilter(active ? "ALL" : cls)}
                      className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                        active
                          ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent-text)] font-semibold"
                          : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-primary)] hover:border-[var(--border-strong)]"
                      }`}
                    >
                      <span
                        className="h-2 w-2 rounded-full"
                        style={{ backgroundColor: meta.color }}
                      />
                      {meta.zh}
                      <span className="font-mono text-[10px] text-[var(--text-secondary)]">
                        {share.toFixed(1)}%
                      </span>
                      <span className="text-[10px] opacity-55">({count})</span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {/* Search, Min Games Filter & Sort Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="relative flex-1 min-w-[220px] max-w-md">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--text-tertiary)]" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="搜中文或英文原型名..."
                className="apple-input w-full rounded-xl bg-[var(--bg-elevated)] pl-9 pr-8 py-2 text-xs"
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => setSearchQuery("")}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[var(--text-tertiary)] hover:text-[var(--text-primary)]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2 text-xs">
              <span className="text-[11px] text-[var(--text-secondary)]">
                共 <strong className="text-[var(--text-primary)]">{filteredArchetypes.length}</strong> 个原型
              </span>

              {/* Minimum Sample Filter Pills */}
              <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-[11px]">
                {(
                  [
                    { value: 0, label: "全部样本" },
                    { value: 200, label: "≥200场" },
                    { value: 1000, label: "≥1000场" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() => setMinGamesFilter(opt.value)}
                    className={`rounded-lg px-2 py-1 transition-all ${
                      minGamesFilter === opt.value
                        ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>

              {/* Sort Pills */}
              <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-[11px]">
                {(
                  [
                    { id: "winrate", label: "胜率" },
                    { id: "popularity", label: "出场率" },
                    { id: "games", label: "场次" },
                  ] as const
                ).map((s) => (
                  <button
                    key={s.id}
                    type="button"
                    onClick={() => setMetaSortBy(s.id)}
                    className={`rounded-lg px-2.5 py-1 transition-all ${
                      metaSortBy === s.id
                        ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    {s.label}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Loading / Empty State or Flat Ranked Archetype Grid */}
          {archetypes.length === 0 ? (
            <div className="apple-card rounded-2xl p-10 text-center space-y-4">
              <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
                <RefreshCw className={`h-6 w-6 ${loadingTiers ? "animate-spin" : ""}`} />
              </div>
              <div className="space-y-1">
                <div className="text-sm font-semibold text-[var(--text-primary)]">
                  {loadingTiers
                    ? "正在同步驴子网环境排行数据..."
                    : "暂未从当前环境页解析到环境原型"}
                </div>
                <p className="mx-auto max-w-md text-xs text-[var(--text-secondary)] leading-relaxed">
                  首次加载若长时间未显示，可能是 Cloudflare 需要手动验证，或页面尚在渲染。可点击下方切至原网页查看或重试刷新。
                </p>
              </div>
              <div className="flex flex-wrap items-center justify-center gap-2">
                <button
                  type="button"
                  onClick={() => setViewMode("web")}
                  className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold"
                >
                  <Globe className="h-3.5 w-3.5" />
                  切至原网页查看 / 过验证
                </button>
                <button
                  type="button"
                  onClick={handleRefresh}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  重试刷新
                </button>
              </div>
            </div>
          ) : filteredArchetypes.length === 0 ? (
            <div className="apple-card rounded-2xl py-12 text-center text-xs text-[var(--text-secondary)]">
              当前筛选条件下暂无匹配的卡组原型
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
              {filteredArchetypes.map((arch, idx) => {
                const cls = CLASS_META[arch.heroClass] ?? CLASS_META.NEUTRAL;
                const wr = arch.winrate;
                const wrBadge =
                  wr == null
                    ? "bg-[var(--bg-subtle)] text-[var(--text-secondary)] border-[var(--border)]"
                    : wr >= 54
                      ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/35"
                      : wr >= 50
                        ? "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/35"
                        : "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/35";
                const popPct = arch.popularity;
                const popBarWidth =
                  popPct != null
                    ? Math.min(100, Math.max(6, (popPct / maxArchetypePop) * 100))
                    : 0;

                return (
                  <div
                    key={arch.id}
                    className="apple-card apple-card-hover group overflow-hidden rounded-2xl"
                  >
                    <div
                      className="h-1 w-full"
                      style={{
                        background: `linear-gradient(90deg, ${cls.color}, transparent 85%)`,
                      }}
                    />
                    <div className="p-3.5 space-y-3">
                      {/* Top Row: Rank + Class + Chinese Name + Winrate */}
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0 space-y-1">
                          <div className="flex items-center gap-1.5">
                            <span className="rounded-md border border-[var(--border)] bg-[var(--bg-subtle)] px-1.5 py-0.5 font-mono text-[10px] font-bold text-[var(--text-secondary)] shrink-0">
                              #{idx + 1}
                            </span>
                            <span
                              className={`rounded-md border px-1.5 py-0.5 text-[10px] font-bold shrink-0 ${cls.bg}`}
                            >
                              {cls.zh}
                            </span>
                          </div>
                          <h3 className="truncate text-sm font-bold text-[var(--text-primary)]">
                            {arch.nameZh}
                          </h3>
                          {arch.rawName && arch.rawName !== arch.nameZh && (
                            <div className="truncate text-[11px] text-[var(--text-tertiary)]">
                              {arch.rawName}
                            </div>
                          )}
                        </div>

                        {wr != null && (
                          <span
                            className={`shrink-0 rounded-xl border px-2.5 py-1 font-mono text-sm font-extrabold ${wrBadge}`}
                          >
                            {wr.toFixed(1)}%
                          </span>
                        )}
                      </div>

                      {/* Stats Strip: Popularity bar + Games */}
                      <div className="apple-subtle rounded-xl px-3 py-2 space-y-1.5">
                        <div className="flex items-center justify-between text-[11px] text-[var(--text-secondary)]">
                          <span>
                            出场率{" "}
                            <strong className="font-mono text-[var(--text-primary)]">
                              {popPct != null ? `${popPct.toFixed(1)}%` : "--"}
                            </strong>
                          </span>
                          <span>
                            样本{" "}
                            <strong className="font-mono text-[var(--text-primary)]">
                              {arch.games != null
                                ? `${arch.games.toLocaleString()} 场`
                                : "--"}
                            </strong>
                          </span>
                        </div>
                        {popPct != null && (
                          <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/8 dark:bg-white/8">
                            <div
                              className="h-full rounded-full transition-all"
                              style={{
                                width: `${popBarWidth}%`,
                                backgroundColor: cls.color,
                                opacity: 0.88,
                              }}
                            />
                          </div>
                        )}
                      </div>

                      {/* Footer Action: Jump to Archetype Decklists */}
                      <div className="flex items-center justify-end">
                        <button
                          type="button"
                          onClick={() => handleInspectArchetypeDecks(arch)}
                          className="inline-flex items-center gap-1 rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-semibold text-[var(--accent-text)] hover:brightness-105 transition"
                        >
                          查看热门构筑
                          <ChevronRight className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      ) : (
        /* ==================== Native Popular Decks View (/decks) ==================== */
        <div className="flex-1 overflow-y-auto p-5 space-y-4">
          {/* Active Archetype Filter Banner (when jumped from 环境梯队) */}
          {activeArchetypeFilter && (
            <div className="flex items-center justify-between gap-2 rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3.5 py-2 text-xs text-[var(--accent-text)]">
              <div className="flex items-center gap-2 min-w-0">
                <Trophy className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
                <span className="truncate">
                  正在查看原型构筑：<strong>{activeArchetypeFilter.nameZh}</strong>
                  {activeArchetypeFilter.rawName !== activeArchetypeFilter.nameZh && (
                    <span className="ml-1.5 opacity-75">
                      ({activeArchetypeFilter.rawName})
                    </span>
                  )}
                </span>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={() => navigateWithFilters("meta", formatParam, rankParam, periodParam)}
                  className="apple-btn-secondary rounded-lg px-2 py-1 text-[11px]"
                >
                  返回环境排行
                </button>
                <button
                  type="button"
                  onClick={() => navigateWithFilters("decks", formatParam, rankParam, periodParam)}
                  className="apple-btn-primary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium"
                >
                  <X className="h-3 w-3" />
                  查看全部卡组
                </button>
              </div>
            </div>
          )}

          {/* Local Search, Sort & Class Filter Bar */}
          <div className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="relative flex-1 min-w-[220px] max-w-md">
                <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--text-tertiary)]" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="搜中文卡组名或包含单卡..."
                  className="apple-input w-full rounded-xl bg-[var(--bg-elevated)] pl-9 pr-8 py-2 text-xs"
                />
                {searchQuery && (
                  <button
                    type="button"
                    onClick={() => setSearchQuery("")}
                    className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[var(--text-tertiary)] hover:text-[var(--text-primary)]"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>

              <div className="flex items-center gap-2 text-xs">
                <span className="text-[11px] text-[var(--text-secondary)]">
                  共 <strong className="text-[var(--text-primary)]">{filteredDecks.length}</strong>{" "}
                  套热门卡组
                  {status && status.enNameCount > 0 && (
                    <span className="ml-1.5 text-[var(--text-tertiary)]">· 源：HSGuru</span>
                  )}
                </span>
                <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-[11px]">
                  {(
                    [
                      { id: "winrate", label: "胜率" },
                      { id: "games", label: "场次" },
                      { id: "dust", label: "尘耗" },
                    ] as const
                  ).map((s) => (
                    <button
                      key={s.id}
                      type="button"
                      onClick={() => setSortBy(s.id)}
                      className={`rounded-lg px-2.5 py-1 transition-all ${
                        sortBy === s.id
                          ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                          : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      {s.label}
                    </button>
                  ))}
                </div>
              </div>
            </div>

            {/* Class Filter Pills */}
            {decks.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setClassFilter("ALL")}
                  className={`rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                    classFilter === "ALL"
                      ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)] font-semibold"
                      : "border-[var(--border)] bg-[var(--bg-elevated)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  全部职业 ({decks.length})
                </button>
                {Object.entries(CLASS_META)
                  .filter(([key]) => key !== "NEUTRAL" && (classCounts[key] ?? 0) > 0)
                  .map(([clsKey, meta]) => {
                    const active = classFilter === clsKey;
                    return (
                      <button
                        key={clsKey}
                        type="button"
                        onClick={() => setClassFilter(active ? "ALL" : clsKey)}
                        className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                          active
                            ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent-text)] font-semibold"
                            : "border-[var(--border)] bg-[var(--bg-elevated)] text-[var(--text-primary)] hover:border-[var(--border-strong)]"
                        }`}
                      >
                        <span
                          className="h-2 w-2 rounded-full"
                          style={{ backgroundColor: meta.color }}
                        />
                        {meta.zh}
                        <span className="text-[10px] opacity-65">{classCounts[clsKey]}</span>
                      </button>
                    );
                  })}
              </div>
            )}
          </div>

          {/* Loading Skeleton or Empty State */}
          {decks.length === 0 ? (
            <div className="apple-card rounded-2xl p-10 text-center space-y-4">
              <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
                <RefreshCw
                  className={`h-6 w-6 ${loadingDecks ? "animate-spin" : ""}`}
                />
              </div>
              <div className="space-y-1">
                <div className="text-sm font-semibold text-[var(--text-primary)]">
                  {loadingDecks
                    ? "正在同步驴子网环境卡组数据..."
                    : "暂未从当前页面解析到卡组列表"}
                </div>
                <p className="mx-auto max-w-md text-xs text-[var(--text-secondary)] leading-relaxed">
                  首次进入如果长时间未出数据，可能是 Cloudflare 需要你手动勾选一次人机验证。可以点下方按钮切到原网页查看或完成验证，通过后会自动切回本视图。
                </p>
              </div>
              <div className="flex flex-wrap items-center justify-center gap-2">
                <button
                  type="button"
                  onClick={() => setViewMode("web")}
                  className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold"
                >
                  <Globe className="h-3.5 w-3.5" />
                  切至原网页查看 / 过验证
                </button>
                <button
                  type="button"
                  onClick={handleRefresh}
                  className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  重试刷新
                </button>
              </div>
            </div>
          ) : filteredDecks.length === 0 ? (
            <div className="apple-card rounded-2xl py-12 text-center text-xs text-[var(--text-secondary)]">
              当前职业或搜索关键词下暂无匹配卡组
            </div>
          ) : (
            /* Native 2-Column Apple-Clean Deck Gallery */
            <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
              {filteredDecks.map((deck) => {
                const cls = CLASS_META[deck.heroClass] ?? CLASS_META.NEUTRAL;
                const expanded = expandedDeckId === deck.id;
                const maxCurve = Math.max(1, ...deck.manaCurve);
                const wr = deck.winrate;
                const wrBadge =
                  wr == null
                    ? "bg-[var(--bg-subtle)] text-[var(--text-secondary)] border-[var(--border)]"
                    : wr >= 55
                      ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/35"
                      : wr >= 50
                        ? "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/35"
                        : "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/35";

                return (
                  <div
                    key={deck.id}
                    className="apple-card apple-card-hover overflow-hidden rounded-2xl"
                  >
                    {/* Class Accent Bar */}
                    <div
                      className="h-1 w-full"
                      style={{
                        background: `linear-gradient(90deg, ${cls.color}, transparent 85%)`,
                      }}
                    />

                    <div className="p-4 space-y-3">
                      {/* Header: Title + Class + Winrate */}
                      <div className="flex items-start justify-between gap-3">
                        <div className="min-w-0 space-y-1">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span
                              className={`rounded-md border px-1.5 py-0.5 text-[10px] font-bold ${cls.bg}`}
                            >
                              {cls.zh}
                            </span>
                            <span
                              className={`rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${
                                deck.format === 2
                                  ? "border-sky-500/30 bg-sky-500/15 text-sky-700 dark:text-sky-300"
                                  : "border-amber-500/30 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                              }`}
                            >
                              {deck.format === 2 ? "标准" : "狂野"}
                            </span>
                            <h3 className="truncate text-sm font-bold text-[var(--text-primary)]">
                              {deck.nameZh}
                            </h3>
                          </div>
                          {deck.rawName && deck.rawName !== deck.nameZh && (
                            <div className="truncate text-[11px] text-[var(--text-tertiary)]">
                              {deck.rawName}
                            </div>
                          )}
                        </div>

                        <div className="flex shrink-0 items-center gap-2">
                          {wr != null && (
                            <span
                              className={`rounded-xl border px-2.5 py-1 font-mono text-sm font-extrabold ${wrBadge}`}
                            >
                              {wr.toFixed(1)}%
                            </span>
                          )}
                        </div>
                      </div>

                      {/* Stats Strip + Mini Mana Curve */}
                      <div className="apple-subtle flex items-end justify-between gap-3 rounded-xl px-3 py-2">
                        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-[var(--text-secondary)]">
                          {deck.games != null && (
                            <span>
                              场次{" "}
                              <strong className="font-mono text-[var(--text-primary)]">
                                {deck.games.toLocaleString()}
                              </strong>
                            </span>
                          )}
                          <span>
                            尘耗{" "}
                            <strong className="font-mono text-[var(--accent-text)]">
                              {deck.dustCost.toLocaleString()}
                            </strong>
                          </span>
                          {deck.avgTurns != null && (
                            <span>
                              均{" "}
                              <strong className="font-mono text-[var(--text-primary)]">
                                {deck.avgTurns.toFixed(1)}T
                              </strong>
                            </span>
                          )}
                        </div>

                        {/* 8-bar Mana Curve (0..7+) */}
                        <div
                          className="flex items-end gap-1 h-7 shrink-0"
                          title="法力曲线 (0费 ~ 7+费)"
                        >
                          {deck.manaCurve.map((cnt, costIdx) => (
                            <div
                              key={costIdx}
                              className="flex flex-col items-center justify-end h-full w-2.5"
                            >
                              <div
                                className="w-full rounded-t bg-[var(--accent)] transition-all"
                                style={{
                                  height: `${cnt > 0 ? Math.max(16, (cnt / maxCurve) * 100) : 6}%`,
                                  opacity: cnt > 0 ? 0.88 : 0.16,
                                }}
                              />
                              <span className="text-[8px] font-mono text-[var(--text-tertiary)] leading-none mt-0.5">
                                {costIdx === 7 ? "7+" : costIdx}
                              </span>
                            </div>
                          ))}
                        </div>
                      </div>

                      {/* Action Buttons */}
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() => handleCopyDeck(deck)}
                            className="inline-flex items-center gap-1 rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2.5 py-1.5 text-xs font-medium text-[var(--accent-text)] hover:brightness-105 transition"
                          >
                            {copiedId === deck.id ? (
                              <>
                                <Check className="h-3.5 w-3.5 text-emerald-500" /> 已复制
                              </>
                            ) : (
                              <>
                                <Copy className="h-3.5 w-3.5" /> 复制代码
                              </>
                            )}
                          </button>

                          <button
                            type="button"
                            onClick={() => handleImportDeck(deck, false)}
                            className="apple-btn-primary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-semibold"
                          >
                            <Download className="h-3.5 w-3.5" />
                            导入卡组库
                          </button>

                          <button
                            type="button"
                            disabled={inGame}
                            onClick={() => handleImportDeck(deck, true)}
                            className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/35 bg-emerald-500/12 px-2.5 py-1.5 text-xs font-medium text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40 disabled:cursor-not-allowed transition"
                            title={
                              inGame
                                ? "对局进行中不可切换追踪卡组（可使用左侧「导入卡组库」）"
                                : "静默导入并立即设为当前记牌器追踪卡组"
                            }
                          >
                            <Target className="h-3.5 w-3.5" />
                            导入并追踪
                          </button>
                        </div>

                        <button
                          type="button"
                          onClick={() => setExpandedDeckId(expanded ? null : deck.id)}
                          className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs"
                        >
                          <Layers className="h-3.5 w-3.5" />
                          {expanded ? "收起卡表" : `卡表 (${deck.totalCards})`}
                          {expanded ? (
                            <ChevronUp className="h-3.5 w-3.5" />
                          ) : (
                            <ChevronDown className="h-3.5 w-3.5" />
                          )}
                        </button>
                      </div>

                      {/* Expanded Native 30-Card Decklist */}
                      {expanded && (
                        <div className="border-t border-[var(--border)] pt-3 space-y-2.5">
                          <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                            {deck.cards.map((card) => (
                              <div
                                key={`${deck.id}-${card.cardId}`}
                                title={card.text || card.name}
                                className="relative flex items-center justify-between overflow-hidden rounded-lg border border-[var(--border)] bg-[var(--bg-elevated)] px-2 py-1 text-[11px]"
                              >
                                <div
                                  className="pointer-events-none absolute inset-y-0 right-0 w-3/5 opacity-30 dark:opacity-40 bg-cover bg-center"
                                  style={{ backgroundImage: `url(${cardTileUrl(card.cardId)})` }}
                                />
                                <div className="card-row-fade pointer-events-none absolute inset-0" />
                                <div className="relative flex items-center gap-1.5 min-w-0">
                                  <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-[var(--accent)] text-[10px] font-bold text-white">
                                    {card.cost}
                                  </span>
                                  <span
                                    className="h-1.5 w-1.5 shrink-0 rounded-full ring-1 ring-black/10 dark:ring-white/15"
                                    style={{ backgroundColor: rarityAccent(card.rarity) }}
                                  />
                                  <span className="truncate font-medium text-[var(--text-primary)]">
                                    {card.name}
                                  </span>
                                </div>
                                <span
                                  className={`relative ml-1 rounded border border-[var(--border)] bg-[var(--bg-elevated)]/90 px-1.5 py-[1px] text-[10px] font-bold ${
                                    card.rarity.toUpperCase() === "LEGENDARY" && card.count === 1
                                      ? "text-amber-500"
                                      : "text-[var(--text-primary)]"
                                  }`}
                                >
                                  {card.rarity.toUpperCase() === "LEGENDARY" && card.count === 1
                                    ? "★"
                                    : `×${card.count}`}
                                </span>
                              </div>
                            ))}
                          </div>

                          {/* Sideboards (e.g. E.T.C. / Zilliax) */}
                          {deck.sideboards && deck.sideboards.length > 0 && (
                            <div className="space-y-1.5 rounded-xl border border-purple-500/25 bg-purple-500/8 p-2.5">
                              {deck.sideboards.map((sb) => (
                                <div key={sb.ownerDbfId} className="space-y-1">
                                  <div className="text-[10px] font-semibold text-purple-700 dark:text-purple-300">
                                    侧板 · {sb.ownerName}
                                  </div>
                                  <div className="grid grid-cols-1 gap-1 sm:grid-cols-3">
                                    {sb.cards.map((sc) => (
                                      <div
                                        key={`${sb.ownerDbfId}-${sc.cardId}`}
                                        className="flex items-center gap-1.5 rounded-lg border border-purple-500/20 bg-[var(--bg-elevated)] px-2 py-1 text-[10px]"
                                      >
                                        <span className="flex h-4 w-4 shrink-0 items-center justify-center rounded bg-purple-500/20 text-[9px] font-bold text-purple-700 dark:text-purple-200">
                                          {sc.cost}
                                        </span>
                                        <span className="truncate text-[var(--text-primary)]">
                                          {sc.name}
                                        </span>
                                      </div>
                                    ))}
                                  </div>
                                </div>
                              ))}
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
