import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  BarChart3,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Copy,
  ExternalLink,
  Flame,
  Layers,
  RefreshCw,
  Search,
  Trophy,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import {
  formatLabel,
  formatMetaTimestamp,
  metaSliceStatus,
  periodLabel,
  pickSliceFor,
  rankLabel,
  resolveMetaSlices,
  sanitizeMetaErrorMessage,
  slicesForKind,
} from "../lib/metaCloud";
import {
  CLASS_META,
  cardTileUrl,
  rarityAccent,
  type MetaActionToast,
  type MetaCloudSlice,
  type MetaDeckItem,
  type MetaManifestResponse,
  type MetaSliceResponse,
} from "../types/tracker";

type SubTab = "decks" | "meta";
type SortBy = "winrate" | "games" | "dust";
type MetaSortBy = "winrate" | "popularity" | "games";
type MinGamesFilter = 0 | 200 | 1000;

function uniqueValues<T>(values: T[]): T[] {
  return Array.from(new Set(values));
}

export const MetaBrowser: React.FC = () => {
  const [subTab, setSubTab] = useState<SubTab>("decks");
  const [manifestResp, setManifestResp] = useState<MetaManifestResponse | null>(null);
  const [selectedSliceKey, setSelectedSliceKey] = useState<string | null>(null);
  const [sliceResp, setSliceResp] = useState<MetaSliceResponse | null>(null);
  const [loadingManifest, setLoadingManifest] = useState(true);
  const [loadingSlice, setLoadingSlice] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [notice, setNotice] = useState<{ tone: "info" | "err" | "ok"; text: string } | null>(null);

  const [isTwoCol, setIsTwoCol] = useState<boolean>(() => {
    if (typeof window === "undefined") return true;
    try {
      if (typeof window.matchMedia === "function") {
        return window.matchMedia("(min-width: 768px)").matches;
      }
    } catch {
      // fall through to innerWidth fallback
    }
    return window.innerWidth >= 768;
  });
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
  const [toast, setToast] = useState<MetaActionToast | null>(null);
  const [cardDbRevision, setCardDbRevision] = useState(0);
  const toastTimerRef = useRef<number | null>(null);
  const manifestSeqRef = useRef(0);
  const sliceSeqRef = useRef(0);
  const latestSourceRef = useRef("");
  const latestSliceKeyRef = useRef<string | null>(null);
  const latestSubTabRef = useRef<SubTab>("decks");
  const manifestErrorRef = useRef<string | null>(null);
  const manifestHasCacheRef = useRef(false);

  // Clear expired toast timers.
  useEffect(
    () => () => {
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    },
    []
  );

  // Responsive two-column deck masonry: wide screens use two independent flex
  // columns so expanding a card in one column never shifts the other column.
  useEffect(() => {
    if (typeof window === "undefined") return;
    let mql: MediaQueryList | null = null;
    try {
      if (typeof window.matchMedia === "function") {
        mql = window.matchMedia("(min-width: 768px)");
      }
    } catch {
      mql = null;
    }
    const apply = (matches?: boolean) => {
      if (typeof matches === "boolean") setIsTwoCol(matches);
      else if (mql) setIsTwoCol(mql.matches);
      else setIsTwoCol(window.innerWidth >= 768);
    };
    apply();
    if (mql) {
      const onChange = (event: MediaQueryListEvent) => apply(event.matches);
      if (typeof mql.addEventListener === "function") {
        mql.addEventListener("change", onChange);
        return () => mql.removeEventListener("change", onChange);
      }
      mql.addListener(onChange);
      return () => mql.removeListener(onChange);
    }
    const onResize = () => apply();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // Listen to action toasts and card DB readiness (re-decode cached slices when ready).
  useEffect(() => {
    const unlistenToast = events.onMetaActionToast((t) => {
      setToast(t);
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = window.setTimeout(() => setToast(null), 6500);
    });
    const unlistenCardDb = events.onCardDbUpdated(() => {
      setCardDbRevision((v) => v + 1);
    });
    return () => {
      void unlistenToast.then((fn) => fn());
      void unlistenCardDb.then((fn) => fn());
    };
  }, []);

  // Load cached manifest first (0ms), then auto-refresh when stale or missing.
  // Config edits are applied explicitly by the save/test handler below.
  useEffect(() => {
    let cancelled = false;
    const seq = ++manifestSeqRef.current;
    (async () => {
      setLoadingManifest(true);
      try {
        const local = await api.getMetaCloudManifest();
        if (cancelled || seq !== manifestSeqRef.current) return;
        setManifestResp(local);
        if (local.error && !local.manifest) {
          setNotice({ tone: "err", text: local.error });
        }
        if (local.configured && (local.stale || !local.manifest)) {
          const remote = await api.refreshMetaCloudManifest();
          if (cancelled || seq !== manifestSeqRef.current) return;
          setManifestResp(remote);
          if (remote.error) {
            setNotice({
              tone: remote.manifest ? "info" : "err",
              text: remote.error,
            });
          }
        }
      } catch (e) {
        if (!cancelled && seq === manifestSeqRef.current) {
          setNotice({ tone: "err", text: `读取云端目录失败：${String(e)}` });
        }
      } finally {
        if (!cancelled && seq === manifestSeqRef.current) setLoadingManifest(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const manifestSlices = useMemo(
    () => resolveMetaSlices(manifestResp?.manifest?.slices),
    [manifestResp]
  );
  const availableSlices = useMemo(
    () => slicesForKind(manifestSlices, subTab),
    [manifestSlices, subTab]
  );
  const hasMetaSlices = useMemo(
    () => manifestSlices.some((s) => s.kind === "meta"),
    [manifestSlices]
  );

  const activeSlice = useMemo<MetaCloudSlice | null>(
    () => pickSliceFor(manifestSlices, subTab, selectedSliceKey),
    [manifestSlices, subTab, selectedSliceKey]
  );

  useEffect(() => {
    if (activeSlice && activeSlice.key !== selectedSliceKey) {
      setSelectedSliceKey(activeSlice.key);
    }
  }, [activeSlice, selectedSliceKey]);

  const configured = Boolean(manifestResp?.configured);
  const logicalDay = manifestResp?.logicalDayKey ?? "";
  const baseSource = manifestResp?.baseUrl ?? "";
  latestSourceRef.current = baseSource;
  latestSliceKeyRef.current = activeSlice?.key ?? null;
  latestSubTabRef.current = subTab;
  manifestErrorRef.current = manifestResp?.error ?? null;
  manifestHasCacheRef.current = Boolean(manifestResp?.manifest);

  // If the current manifest only contains decks slices, fall back to decks view.
  useEffect(() => {
    if (subTab !== "meta" || hasMetaSlices) return;
    setSubTab("decks");
    setClassFilter("ALL");
    setMinGamesFilter(0);
    setSearchQuery("");
    setActiveArchetypeFilter(null);
    setNotice(null);
    const fallback = pickSliceFor(
      manifestSlices,
      "decks",
      null,
      activeSlice?.format,
      activeSlice?.rank,
      activeSlice?.period
    );
    if (fallback) setSelectedSliceKey(fallback.key);
  }, [subTab, hasMetaSlices, manifestSlices, activeSlice?.format, activeSlice?.rank, activeSlice?.period]);

  // Load local slice cache first (0ms); refresh from cloud when stale or missing.
  useEffect(() => {
    const slice = activeSlice;
    if (!slice) return;
    let cancelled = false;
    const seq = ++sliceSeqRef.current;
    const capturedSource = manifestResp?.baseUrl ?? "";
    (async () => {
      setLoadingSlice(true);
      setSliceResp(null);
      try {
        const local = await api.getMetaCloudSlice(slice.key);
        if (
          cancelled ||
          seq !== sliceSeqRef.current ||
          latestSourceRef.current !== capturedSource ||
          latestSliceKeyRef.current !== slice.key ||
          local.baseUrl !== capturedSource ||
          local.sliceKey !== slice.key
        ) {
          return;
        }
        const hasLocalData = Boolean(local.decks || local.tiers);
        setSliceResp(local);
        setLoadingSlice(!hasLocalData);
        if (local.error && hasLocalData) {
          setNotice({ tone: "info", text: local.error });
        }
        const needsRefresh = configured && (local.stale || !hasLocalData);
        if (needsRefresh) {
          setRefreshing(true);
          const remote = await api.refreshMetaCloudSlice(slice.key);
          if (
            cancelled ||
            seq !== sliceSeqRef.current ||
            latestSourceRef.current !== capturedSource ||
            latestSliceKeyRef.current !== slice.key ||
            remote.baseUrl !== capturedSource ||
            remote.sliceKey !== slice.key
          ) {
            return;
          }
          const hasRemoteData = Boolean(remote.decks || remote.tiers);
          if (hasRemoteData && remote.sliceKey === slice.key) {
            setSliceResp(remote);
          } else if (remote.error) {
            setSliceResp({ ...local, error: remote.error });
          }
          if (remote.error) {
            setNotice({
              tone: hasRemoteData || hasLocalData ? "info" : "err",
              text: remote.error,
            });
          } else if (manifestErrorRef.current) {
            setNotice({
              tone: manifestHasCacheRef.current ? "info" : "err",
              text: manifestErrorRef.current,
            });
          } else {
            setNotice(null);
          }
          setRefreshing(false);
        }
      } catch (e) {
        if (
          cancelled ||
          seq !== sliceSeqRef.current ||
          latestSourceRef.current !== capturedSource ||
          latestSliceKeyRef.current !== slice.key
        ) {
          return;
        }
        setNotice({ tone: "err", text: `读取环境数据失败：${String(e)}` });
      } finally {
        if (
          !cancelled &&
          seq === sliceSeqRef.current &&
          latestSliceKeyRef.current === slice.key
        ) {
          setLoadingSlice(false);
          setRefreshing(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeSlice?.key, configured, logicalDay, cardDbRevision, manifestResp?.baseUrl]);

  const formatOptions = useMemo(
    () => uniqueValues(availableSlices.map((s) => s.format)).sort((a, b) => b - a),
    [availableSlices]
  );
  const rankOptions = useMemo(
    () =>
      uniqueValues(
        availableSlices
          .filter((s) => s.format === activeSlice?.format)
          .map((s) => s.rank)
      ),
    [availableSlices, activeSlice?.format]
  );
  const periodOptions = useMemo(
    () =>
      uniqueValues(
        availableSlices
          .filter(
            (s) => s.format === activeSlice?.format && s.rank === activeSlice?.rank
          )
          .map((s) => s.period)
      ),
    [availableSlices, activeSlice?.format, activeSlice?.rank]
  );

  const selectSlice = useCallback(
    (slice: MetaCloudSlice | undefined | null) => {
      if (!slice) return;
      setSelectedSliceKey(slice.key);
      setSearchQuery("");
      setClassFilter("ALL");
      setMinGamesFilter(0);
      setActiveArchetypeFilter(null);
      setNotice(null);
    },
    []
  );

  const chooseFormat = useCallback(
    (format: number) => {
      const pool = availableSlices.filter((s) => s.format === format);
      const next =
        pool.find(
          (s) => s.rank === activeSlice?.rank && s.period === activeSlice?.period
        ) ??
        pool.find((s) => s.rank === activeSlice?.rank) ??
        pool[0];
      selectSlice(next);
    },
    [availableSlices, activeSlice, selectSlice]
  );

  const chooseRank = useCallback(
    (rank: string) => {
      const pool = availableSlices.filter(
        (s) => s.format === activeSlice?.format && s.rank === rank
      );
      const next =
        pool.find((s) => s.period === activeSlice?.period) ?? pool[0];
      selectSlice(next);
    },
    [availableSlices, activeSlice, selectSlice]
  );

  const choosePeriod = useCallback(
    (period: string) => {
      const next = availableSlices.find(
        (s) =>
          s.format === activeSlice?.format &&
          s.rank === activeSlice?.rank &&
          s.period === period
      );
      selectSlice(next);
    },
    [availableSlices, activeSlice, selectSlice]
  );

  const handleTabChange = (next: SubTab) => {
    if (next === "meta" && !hasMetaSlices) return;
    setSubTab(next);
    setClassFilter("ALL");
    setMinGamesFilter(0);
    setSearchQuery("");
    setActiveArchetypeFilter(null);
    setNotice(null);
    const nextSlice = pickSliceFor(
      manifestSlices,
      next,
      null,
      activeSlice?.format,
      activeSlice?.rank,
      activeSlice?.period
    );
    if (nextSlice) setSelectedSliceKey(nextSlice.key);
  };

  const handleRefresh = async () => {
    if (!activeSlice) return;
    const sliceKey = activeSlice.key;
    const source = manifestResp?.baseUrl ?? "";
    const mseq = ++manifestSeqRef.current;
    const sseq = ++sliceSeqRef.current;
    setRefreshing(true);
    setNotice(null);
    try {
      const manifest = await api.refreshMetaCloudManifest();
      if (mseq !== manifestSeqRef.current) return;
      if (latestSourceRef.current !== source) return;
      setManifestResp(manifest);
      const expectedSource = manifest.baseUrl || source;
      const remote = await api.refreshMetaCloudSlice(sliceKey);
      if (
        sseq !== sliceSeqRef.current ||
        latestSourceRef.current !== expectedSource ||
        latestSliceKeyRef.current !== sliceKey
      ) {
        return;
      }
      if (remote.baseUrl !== expectedSource || remote.sliceKey !== sliceKey) {
        return;
      }
      const hasData = Boolean(remote.decks || remote.tiers);
      if (hasData) {
        setSliceResp(remote);
      } else if (remote.error) {
        setSliceResp((prev) => ({ ...(prev ?? remote), error: remote.error }));
      }
      // Priority: manifest fallback/refresh errors must never be hidden by a slice 304.
      if (manifest.error) {
        setNotice({ tone: manifest.manifest ? "info" : "err", text: manifest.error });
      } else if (remote.error) {
        setNotice({ tone: hasData ? "info" : "err", text: remote.error });
      } else if (remote.notModified || manifest.fromCache) {
        setNotice({ tone: "ok", text: "已是最新云端数据（304 未变更）" });
      } else {
        setNotice({ tone: "ok", text: "已刷新云端数据" });
      }
    } catch (e) {
      if (sseq === sliceSeqRef.current && mseq === manifestSeqRef.current) {
        setNotice({ tone: "err", text: `刷新失败：${String(e)}` });
      }
    } finally {
      if (mseq === manifestSeqRef.current) setLoadingManifest(false);
      if (sseq === sliceSeqRef.current) {
        setLoadingSlice(false);
        setRefreshing(false);
      }
    }
  };

  const handleOpenExternal = useCallback(async (url: string) => {
    try {
      await api.openExternalUrl(url);
    } catch (e) {
      setNotice({ tone: "err", text: `无法打开链接：${String(e)}` });
    }
  }, []);

  const handleCopyDeck = async (deck: MetaDeckItem) => {
    try {
      await api.metaCopyDeck(deck.deckCode, deck.nameZh);
      setCopiedId(deck.id);
      window.setTimeout(() => {
        setCopiedId((cur) => (cur === deck.id ? null : cur));
      }, 1800);
    } catch (e) {
      setNotice({ tone: "err", text: String(e) });
    }
  };

  // Never render stale response data belonging to a previously selected slice.
  const sliceMatchesSelection = Boolean(
    activeSlice &&
      sliceResp?.sliceKey === activeSlice.key &&
      (sliceResp?.baseUrl ?? "") === baseSource
  );
  const currentSlice = sliceMatchesSelection ? sliceResp : null;
  const decks = subTab === "decks" ? currentSlice?.decks?.decks ?? [] : [];
  const archetypes = subTab === "meta" ? currentSlice?.tiers?.archetypes ?? [] : [];

  const classCounts = useMemo(() => {
    const map: Record<string, number> = {};
    for (const d of decks) {
      const cls = d.heroClass.toUpperCase();
      map[cls] = (map[cls] ?? 0) + 1;
    }
    return map;
  }, [decks]);

  const metaClassShares = useMemo(() => {
    const byClass: Record<string, { pop: number; games: number; count: number }> = {};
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
      if (classFilter !== "ALL" && a.heroClass.toUpperCase() !== classFilter) return false;
      if (minGamesFilter > 0 && (a.games ?? 0) < minGamesFilter) return false;
      if (!q) return true;
    return (
        a.nameZh.toLowerCase().includes(q) ||
        a.rawName.toLowerCase().includes(q) ||
        (CLASS_META[a.heroClass]?.zh ?? "").includes(q)
      );
    });
    const sorted = [...list];
    sorted.sort((a, b) => {
      if (metaSortBy === "popularity") return (b.popularity ?? 0) - (a.popularity ?? 0);
      if (metaSortBy === "games") return (b.games ?? 0) - (a.games ?? 0);
      return (b.winrate ?? 0) - (a.winrate ?? 0);
    });
    return sorted;
  }, [archetypes, classFilter, minGamesFilter, searchQuery, metaSortBy]);

  const filteredDecks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const archRaw = activeArchetypeFilter?.rawName.trim().toLowerCase() ?? "";
    const archZh = activeArchetypeFilter?.nameZh.trim().toLowerCase() ?? "";
    const list = decks.filter((d) => {
      if (classFilter !== "ALL" && d.heroClass.toUpperCase() !== classFilter) return false;
      if (activeArchetypeFilter) {
        const hay = `${d.nameZh} ${d.rawName} ${d.hsguruArchetype ?? ""}`.toLowerCase();
        if (archRaw && hay.includes(archRaw)) {
          // matched
        } else if (archZh && hay.includes(archZh)) {
          // matched
        } else {
          return false;
        }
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
      if (sortBy === "games") return (b.games ?? 0) - (a.games ?? 0);
      if (sortBy === "dust") return a.dustCost - b.dustCost;
      return (b.winrate ?? 0) - (a.winrate ?? 0);
    });
    return sorted;
  }, [decks, classFilter, searchQuery, sortBy, activeArchetypeFilter]);

  const universalLoading = loadingManifest || refreshing || loadingSlice;
  const dataDay =
    currentSlice?.dayKey ||
    manifestResp?.manifest?.dayKey ||
    logicalDay ||
    "—";
  const updatedAt = currentSlice?.updatedAt ?? manifestResp?.manifest?.updatedAt ?? null;
  const sourceLabel = (() => {
    const raw = manifestResp?.manifest?.source ?? "hsguru";
    const src = raw.toLowerCase();
    if (src === "hsguru") return "HSGuru";
    return sanitizeMetaErrorMessage(raw) || "HSGuru";
  })();
  const statusLabel = metaSliceStatus(currentSlice, subTab, universalLoading);
  const statusClass =
    statusLabel === "连接异常"
      ? "border-rose-500/35 bg-rose-500/12 text-rose-700 dark:text-rose-200"
      : statusLabel === "离线回退"
        ? "border-amber-500/35 bg-amber-500/12 text-amber-700 dark:text-amber-300"
        : statusLabel === "本地缓存"
          ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
          : "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]";

      const renderDeckCard = (deck: MetaDeckItem, idx: number) => {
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
                        className="apple-card apple-card-hover rounded-2xl"
                      >
                        <div className="p-3 space-y-2.5">
                          <div className="flex h-11 items-start justify-between gap-2">
                            <div className="min-w-0 flex-1 space-y-1">
                              <div className="flex h-5 min-w-0 items-center gap-1.5">
                                <span
                                  className={`shrink-0 rounded-md border px-1.5 py-0.5 text-[10px] font-bold leading-none ${cls.bg}`}
                                >
                                  {cls.zh}
                                </span>
                                <span
                                  className={`shrink-0 rounded-md border px-1.5 py-0.5 text-[10px] font-medium leading-none ${
                                    deck.format === 2
                                      ? "border-sky-500/30 bg-sky-500/15 text-sky-700 dark:text-sky-300"
                                      : "border-amber-500/30 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                                  }`}
                                >
                                  {formatLabel(deck.format)}
                                </span>
                                <h3 className="min-w-0 truncate text-[13px] font-bold leading-5 text-[var(--text-primary)]">
                                  {deck.nameZh}
                                </h3>
                              </div>
                              <div className="h-4 truncate text-[10px] leading-4 text-[var(--text-tertiary)]">
                                {deck.rawName && deck.rawName !== deck.nameZh
                                  ? deck.rawName
                                  : "\u00A0"}
                              </div>
                            </div>
                            <div className="flex h-5 shrink-0 items-center">
                              {wr != null && (
                                <span
                                  className={`rounded-lg border px-2 py-0.5 font-mono text-[13px] leading-none font-extrabold ${wrBadge}`}
                                >
                                  {wr.toFixed(1)}%
                                </span>
                              )}
                            </div>
                          </div>

                          <div className="apple-subtle flex h-[48px] items-center justify-between gap-2 rounded-xl px-2.5 py-2">
                            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2.5 gap-y-0.5 text-[11px] leading-4 text-[var(--text-secondary)]">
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

                            <div
                              className="flex h-7 shrink-0 items-end gap-0.5"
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

                          <div className="flex h-7 items-center justify-between gap-2">
                            <div className="flex min-w-0 items-center gap-1.5">
                              <button
                                type="button"
                                onClick={() => void handleCopyDeck(deck)}
                                className="inline-flex items-center gap-1 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2 py-1 text-[11px] font-medium text-[var(--accent-text)] hover:brightness-105 transition"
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

                              {deck.deckUrl && (
                                <button
                                  type="button"
                                  onClick={() => void handleOpenExternal(deck.deckUrl!)}
                                  className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium"
                                  title="在系统浏览器打开只读原卡组页面"
                                >
                                  <ExternalLink className="h-3.5 w-3.5" />
                                  原页面
                                </button>
                              )}
                            </div>

                            <button
                              type="button"
                              onClick={() => setExpandedDeckId(expanded ? null : deck.id)}
                              className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px]"
                            >
                              <Layers className="h-3 w-3" />
                              {expanded ? "收起卡表" : `卡表 (${deck.totalCards})`}
                              {expanded ? (
                                <ChevronUp className="h-3.5 w-3.5" />
                              ) : (
                                <ChevronDown className="h-3.5 w-3.5" />
                              )}
                            </button>
                          </div>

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
  };

  return (
    <div className="mx-auto max-w-7xl space-y-4 pb-8">
      {/* Header: title + logical day / updated time / source / refresh / config */}
      <div className="flex flex-wrap items-start justify-between gap-3 border-b border-[var(--border)] pb-3">
        <div className="min-w-0">
          <h1 className="text-lg font-bold tracking-tight text-[var(--text-primary)]">环境卡组</h1>
          <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
            纯 HTTP 云端只读直连（Cloudflare Worker + KV），0 内嵌 WebView2 开销
          </p>
          <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[11px]">
            <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[var(--text-secondary)]">
              数据日 <strong className="font-mono text-[var(--text-primary)]">{dataDay}</strong>
            </span>
            <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[var(--text-secondary)]">
              更新于 <span className="font-mono text-[var(--text-primary)]">{formatMetaTimestamp(updatedAt)}</span>
            </span>
            <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[var(--text-secondary)]">
              来源 <strong className="text-[var(--text-primary)]">{sourceLabel}</strong>
            </span>
            <span className={`rounded-full border px-2.5 py-0.5 font-medium ${statusClass}`}>
              {statusLabel}
            </span>
          </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void handleRefresh()}
            disabled={loadingManifest || refreshing || !activeSlice}
            title="手动刷新云端数据（发送 If-None-Match 检查更新）"
            className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
            刷新
          </button>
        </div>
      </div>

      {/* Notice banners (non-destructive fallback/error messages) */}
      {notice && (
        <div
          role="status"
          className={`flex items-start justify-between gap-3 rounded-xl border px-4 py-2.5 text-xs ${
            notice.tone === "err"
              ? "border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-200"
              : notice.tone === "ok"
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-200"
                : "border-amber-500/30 bg-amber-500/10 text-amber-800 dark:text-amber-200"
          }`}
        >
          <span className="break-all leading-relaxed">
            {sanitizeMetaErrorMessage(notice.text)}
          </span>
          <button
            type="button"
            onClick={() => setNotice(null)}
            className="shrink-0 rounded p-0.5 opacity-70 hover:opacity-100"
            aria-label="关闭提示"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

          {/* Sub-tab + dynamic filters strictly matched to cloud slices */}
          <div className="apple-card flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3">
            <div className="flex flex-wrap items-center gap-2">
              <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
                <button
                  type="button"
                  onClick={() => handleTabChange("decks")}
                  className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium transition-all ${
                    subTab === "decks"
                      ? "bg-[var(--bg-elevated)] text-[var(--accent-text)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                      : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <Flame className="h-3.5 w-3.5" />
                  卡组榜
                </button>
                <button
                  type="button"
                  disabled={!hasMetaSlices}
                  onClick={() => handleTabChange("meta")}
                  title={hasMetaSlices ? "查看环境梯队" : "当前云端 manifest 未提供环境梯队分片"}
                  className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium transition-all disabled:opacity-40 disabled:cursor-not-allowed ${
                    subTab === "meta"
                      ? "bg-[var(--bg-elevated)] text-[var(--accent-text)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                      : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <Trophy className="h-3.5 w-3.5" />
                  环境梯队
                </button>
              </div>

              <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
                {formatOptions.map((format) => (
                  <button
                    key={format}
                    type="button"
                    onClick={() => chooseFormat(format)}
                    className={`rounded-lg px-2.5 py-1 text-xs font-medium transition-all ${
                      activeSlice?.format === format
                        ? "apple-btn-primary font-semibold shadow-xs"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    {formatLabel(format)}
                  </button>
                ))}
              </div>

              {rankOptions.length > 0 && (
                <select
                  value={activeSlice?.rank ?? ""}
                  onChange={(e) => chooseRank(e.target.value)}
                  className="apple-input rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs"
                  title="筛选分段"
                >
                  {rankOptions.map((rank) => (
                    <option key={rank} value={rank}>
                      {rankLabel(rank)}
                    </option>
                  ))}
                </select>
              )}

              {periodOptions.length > 0 && (
                <select
                  value={activeSlice?.period ?? ""}
                  onChange={(e) => choosePeriod(e.target.value)}
                  className="apple-input rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs"
                  title="筛选时间范围"
                >
                  {periodOptions.map((period) => (
                    <option key={period} value={period}>
                      {periodLabel(period)}
                    </option>
                  ))}
                </select>
              )}
            </div>

            <div className="flex items-center gap-2 text-[11px] text-[var(--text-secondary)]">
              <span>
                当前分片：<code className="font-mono text-[var(--text-primary)]">{activeSlice?.key ?? "—"}</code>
              </span>
            </div>
          </div>

          {/* Action Toast (Copy / Import) */}
          {toast && (
            <div
              className={`flex items-center justify-between gap-3 rounded-xl border px-4 py-2 text-xs ${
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
                <span className="font-semibold shrink-0">
                  {sanitizeMetaErrorMessage(toast.title)}
                </span>
                <span className="truncate opacity-85">
                  {sanitizeMetaErrorMessage(toast.message)}
                </span>
              </div>
              <div className="flex items-center gap-2 shrink-0">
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

          {subTab === "meta" ? (
            /* ==================== Meta Tier List View ==================== */
            <div className="space-y-5">
              {archetypes.length > 0 && metaClassShares.length > 0 && (
                <div className="apple-card rounded-2xl p-4 space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <div className="flex h-7 w-7 items-center justify-center rounded-xl bg-[var(--accent-soft)] text-[var(--accent)]">
                        <BarChart3 className="h-4 w-4" />
                      </div>
                      <div>
                        <div className="text-xs font-bold text-[var(--text-primary)]">
                          {formatLabel(activeSlice?.format ?? 2)}天梯职业环境占比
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
                  <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-[11px]">
                    {(
                      [
                        { id: "winrate", label: "胜率" },
                        { id: "popularity", label: "热度" },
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

              {archetypes.length === 0 ? (
                <div className="apple-card rounded-2xl p-10 text-center space-y-4">
                  <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
                    <RefreshCw className={`h-6 w-6 ${universalLoading ? "animate-spin" : ""}`} />
                  </div>
                  <div className="space-y-1">
                    <div className="text-sm font-semibold text-[var(--text-primary)]">
                      {universalLoading
                        ? "正在同步云端环境梯队数据..."
                        : statusLabel === "暂无数据"
                          ? "当前分片暂无梯队数据"
                          : "暂未获取到云端环境梯队数据"}
                    </div>
                    <p className="mx-auto max-w-md text-xs text-[var(--text-secondary)] leading-relaxed">
                      {statusLabel === "暂无数据"
                        ? "可切换段位或统计周期查看其他数据。"
                        : "可稍后点击「刷新」重试。网络不可用时会保留本地缓存。"}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center justify-center gap-2">
                    <button
                      type="button"
                      onClick={() => void handleRefresh()}
                      disabled={loadingManifest || refreshing || !activeSlice}
                      className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-50"
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      刷新云端数据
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
                        className="apple-card apple-card-hover rounded-2xl"
                      >
                        <div className="p-3 space-y-2.5">
                          <div className="flex h-11 items-start justify-between gap-2">
                            <div className="min-w-0 flex-1 space-y-1">
                              <div className="flex h-5 min-w-0 items-center gap-1.5">
                                <span className="shrink-0 rounded-md border border-[var(--border)] bg-[var(--bg-subtle)] px-1.5 py-0.5 font-mono text-[10px] font-bold leading-none text-[var(--text-secondary)]">
                                  #{idx + 1}
                                </span>
                                <span
                                  className={`shrink-0 rounded-md border px-1.5 py-0.5 text-[10px] font-bold leading-none ${cls.bg}`}
                                >
                                  {cls.zh}
                                </span>
                                <h3 className="min-w-0 truncate text-[13px] font-bold leading-5 text-[var(--text-primary)]">
                                  {arch.nameZh}
                                </h3>
                              </div>
                              <div className="h-4 truncate text-[10px] leading-4 text-[var(--text-tertiary)]">
                                {arch.rawName && arch.rawName !== arch.nameZh
                                  ? arch.rawName
                                  : "\u00A0"}
                              </div>
                            </div>
                            <div className="flex h-5 shrink-0 items-center">
                              {wr != null && (
                                <span
                                  className={`rounded-lg border px-2 py-0.5 font-mono text-[13px] leading-none font-extrabold ${wrBadge}`}
                                >
                                  {wr.toFixed(1)}%
                                </span>
                              )}
                            </div>
                          </div>

                          <div className="apple-subtle flex h-[48px] flex-col justify-center gap-1.5 rounded-xl px-2.5 py-2">
                            <div className="flex items-center justify-between text-[11px] leading-4 text-[var(--text-secondary)]">
                              <span>
                                出场率{" "}
                                <strong className="font-mono text-[var(--text-primary)]">
                                  {popPct != null ? `${popPct.toFixed(1)}%` : "--"}
                                </strong>
                              </span>
                              <span>
                                样本{" "}
                                <strong className="font-mono text-[var(--text-primary)]">
                                  {arch.games != null ? `${arch.games.toLocaleString()} 场` : "--"}
                                </strong>
                              </span>
                            </div>
                            {popPct != null ? (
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
                            ) : (
                              <div className="h-1.5 w-full rounded-full bg-black/5 dark:bg-white/5" />
                            )}
                          </div>

                          <div className="flex h-7 items-center justify-end gap-1.5">
                            {arch.archetypeUrl && (
                              <button
                                type="button"
                                onClick={() => void handleOpenExternal(arch.archetypeUrl!)}
                                className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium"
                                title="在系统浏览器打开只读原型页面"
                              >
                                <ExternalLink className="h-3.5 w-3.5" />
                                原页面
                              </button>
                            )}
                            <button
                              type="button"
                              onClick={() => {
                                setActiveArchetypeFilter({
                                  nameZh: arch.nameZh,
                                  rawName: arch.rawName,
                                });
                                setSubTab("decks");
                                setClassFilter("ALL");
                                setMinGamesFilter(0);
                                setSearchQuery("");
                                const deckSlice = pickSliceFor(
                                  manifestSlices,
                                  "decks",
                                  null,
                                  arch.format,
                                  activeSlice?.rank,
                                  activeSlice?.period
                                );
                                if (deckSlice) setSelectedSliceKey(deckSlice.key);
                              }}
                              className="inline-flex items-center gap-1 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-[var(--accent-text)] hover:brightness-105 transition"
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
            /* ==================== Popular Decks View ==================== */
            <div className="space-y-4">
              {activeArchetypeFilter && (
                <div className="flex items-center justify-between gap-2 rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3.5 py-2 text-xs text-[var(--accent-text)]">
                  <div className="flex items-center gap-2 min-w-0">
                    <Trophy className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
                    <span className="truncate">
                      正在查看原型构筑：<strong>{activeArchetypeFilter.nameZh}</strong>
                      {activeArchetypeFilter.rawName !== activeArchetypeFilter.nameZh && (
                        <span className="ml-1.5 opacity-75">({activeArchetypeFilter.rawName})</span>
                      )}
                    </span>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={() => {
                        setSubTab("meta");
                        setActiveArchetypeFilter(null);
                        const metaSlice = pickSliceFor(
                          manifestSlices,
                          "meta",
                          null,
                          activeSlice?.format,
                          activeSlice?.rank,
                          activeSlice?.period
                        );
                        if (metaSlice) setSelectedSliceKey(metaSlice.key);
                      }}
                      className="apple-btn-secondary rounded-lg px-2 py-1 text-[11px]"
                    >
                      返回环境梯队
                    </button>
                    <button
                      type="button"
                      onClick={() => setActiveArchetypeFilter(null)}
                      className="apple-btn-primary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium"
                    >
                      <X className="h-3 w-3" />
                      查看全部卡组
                    </button>
                  </div>
                </div>
              )}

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
                      共 <strong className="text-[var(--text-primary)]">{filteredDecks.length}</strong> 套热门卡组
                      <span className="ml-1.5 text-[var(--text-tertiary)]">· 源：{sourceLabel}</span>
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

              {decks.length === 0 ? (
                <div className="apple-card rounded-2xl p-10 text-center space-y-4">
                  <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)]">
                    <RefreshCw className={`h-6 w-6 ${universalLoading ? "animate-spin" : ""}`} />
                  </div>
                  <div className="space-y-1">
                    <div className="text-sm font-semibold text-[var(--text-primary)]">
                      {universalLoading
                        ? "正在同步云端环境卡组数据..."
                        : statusLabel === "暂无数据"
                          ? "当前分片暂无卡组数据"
                          : "暂未获取到云端环境卡组数据"}
                    </div>
                    <p className="mx-auto max-w-md text-xs text-[var(--text-secondary)] leading-relaxed">
                      {statusLabel === "暂无数据"
                        ? "可切换段位或统计周期查看其他数据。"
                        : "可稍后点击「刷新」重试。网络不可用时会保留本地缓存。"}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center justify-center gap-2">
                    <button
                      type="button"
                      onClick={() => void handleRefresh()}
                      disabled={loadingManifest || refreshing || !activeSlice}
                      className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-50"
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      刷新云端数据
                    </button>
                  </div>
                </div>
              ) : filteredDecks.length === 0 ? (
                <div className="apple-card rounded-2xl py-12 text-center text-xs text-[var(--text-secondary)]">
                  当前职业或搜索关键词下暂无匹配卡组
                </div>
              ) : (
                isTwoCol ? (
                  <div className="grid grid-cols-2 gap-3 items-start">
                    <div className="flex flex-col gap-3 min-w-0">
                      {filteredDecks.map((deck, idx) =>
                        idx % 2 === 0 ? renderDeckCard(deck, idx) : null
                      )}
                    </div>
                    <div className="flex flex-col gap-3 min-w-0">
                      {filteredDecks.map((deck, idx) =>
                        idx % 2 === 1 ? renderDeckCard(deck, idx) : null
                      )}
                    </div>
                  </div>
                ) : (
                  <div className="flex flex-col gap-3">
                    {filteredDecks.map((deck, idx) => renderDeckCard(deck, idx))}
                  </div>
                )
              )}
            </div>
          )}
    </div>
  );
};
