import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  ExternalLink,
  Flame,
  Layers,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import { AppleSelect } from "./AppleSelect";
import {
  buildArchetypeNameMap,
  formatLabel,
  formatMetaTimestamp,
  hasUnmatchedArchetype,
  metaSliceStatus,
  normalizeArchetypeKey,
  periodLabel,
  pickSliceFor,
  rankLabel,
  resolveDeckDisplayName,
  resolveMetaSlices,
  sanitizeMetaErrorMessage,
  shouldRefreshArchetypes,
  deckArchetype,
  popularArchetypes,
} from "../lib/metaCloud";
import {
  CLASS_META,
  cardTileUrl,
  rarityAccent,
  type MetaActionToast,
  type MetaArchetypesResponse,
  type MetaCloudSlice,
  type MetaDeckItem,
  type MetaManifestResponse,
  type MetaSliceResponse,
} from "../types/tracker";

type SortBy = "winrate" | "games" | "dust";
type MinGamesFilter = 0 | 200 | 1000;
type NoticeBanner = { tone: "info" | "err" | "ok"; text: string };

const filterStyle = "rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs";

function sliceCacheKey(baseSource: string, sliceKey: string): string {
  return `${baseSource}::${sliceKey}`;
}

function uniqueValues<T>(values: T[]): T[] {
  return Array.from(new Set(values));
}

export const MetaBrowser: React.FC = () => {
  const [manifestResp, setManifestResp] = useState<MetaManifestResponse | null>(null);
  const [archetypesResp, setArchetypesResp] = useState<MetaArchetypesResponse | null>(null);
  const [archetypesLoaded, setArchetypesLoaded] = useState(false);
  const [selectedSliceKey, setSelectedSliceKey] = useState<string | null>(null);
  const [sliceResp, setSliceResp] = useState<MetaSliceResponse | null>(null);
  const [loadingManifest, setLoadingManifest] = useState(true);
  const [loadingSlice, setLoadingSlice] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshRevision, setRefreshRevision] = useState(0);
  const manualSliceRef = useRef<string | null>(null);
  const [manifestNotice, setManifestNotice] = useState<NoticeBanner | null>(null);
  const [sliceNotice, setSliceNotice] = useState<NoticeBanner | null>(null);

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
  const [activeArchetypeFilter, setActiveArchetypeFilter] = useState<string | null>(null);
  const [classFilter, setClassFilter] = useState<string>("ALL");
  const [minGamesFilter, setMinGamesFilter] = useState<MinGamesFilter>(0);
  const [searchQuery, setSearchQuery] = useState("");
  const [sortBy, setSortBy] = useState<SortBy>("winrate");
  const [expandedDeckId, setExpandedDeckId] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [toast, setToast] = useState<MetaActionToast | null>(null);
  const [cardDbRevision, setCardDbRevision] = useState(0);
  const toastTimerRef = useRef<number | null>(null);
  const manifestSeqRef = useRef(0);
  const sliceSeqRef = useRef(0);
  const archetypesSeqRef = useRef(0);
  const archetypesInFlightRef = useRef(false);
  const archetypesLastAttemptRef = useRef<number | null>(null);
  const archetypesLastAttemptEtagRef = useRef<string | null>(null);
  const archetypesBaseRef = useRef("");
  const latestSourceRef = useRef("");
  const latestSliceKeyRef = useRef<string | null>(null);
  const sliceCacheRef = useRef<Map<string, MetaSliceResponse>>(new Map());
  const cacheCardDbRevRef = useRef(0);
  const cacheBaseSourceRef = useRef("");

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

  // Render the cached catalog immediately. Its logical day cannot tell us
  // whether another sync has published new snapshots since the last visit.
  useEffect(() => {
    let cancelled = false;
    const seq = ++manifestSeqRef.current;
    (async () => {
      setLoadingManifest(true);
      let local: MetaManifestResponse | undefined;
      try {
        local = await api.getMetaCloudManifest();
        if (cancelled || seq !== manifestSeqRef.current) return;
        setManifestResp(local);
        if (local.error && !local.manifest) {
          setManifestNotice({ tone: "err", text: local.error });
        } else {
          setManifestNotice(null);
        }
        if (local.configured) {
          const remote = await api.refreshMetaCloudManifest();
          if (cancelled || seq !== manifestSeqRef.current) return;
          setManifestResp(remote.error && !remote.manifest && local.baseUrl === remote.baseUrl
            ? { ...local, error: remote.error }
            : remote);
          if (remote.error) {
            setManifestNotice({
              tone: remote.manifest || local.manifest ? "info" : "err",
              text: remote.error,
            });
          } else {
            setManifestNotice(null);
          }
        }
      } catch (e) {
        if (!cancelled && seq === manifestSeqRef.current) {
          const error = "读取云端目录失败：" + String(e);
          if (!local) setLoadingSlice(false);
          else setManifestResp({ ...local, error });
          setManifestNotice({ tone: local?.manifest ? "info" : "err", text: error });
        }
      } finally {
        if (!cancelled && seq === manifestSeqRef.current) setLoadingManifest(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  // Load locally cached manual archetype dictionary immediately at 0ms.
  useEffect(() => {
    let cancelled = false;
    const seq = ++archetypesSeqRef.current;
    (async () => {
      try {
        const local = await api.getMetaCloudArchetypes();
        if (cancelled || seq !== archetypesSeqRef.current) return;
        if (latestSourceRef.current && local.baseUrl && local.baseUrl !== latestSourceRef.current) {
          return;
        }
        archetypesBaseRef.current = local.baseUrl;
        setArchetypesResp(local);
      } catch {
        // Silent fallback: built-in rules and raw names remain usable.
      } finally {
        if (!cancelled && seq === archetypesSeqRef.current) {
          setArchetypesLoaded(true);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const availableSlices = useMemo(
    () => resolveMetaSlices(manifestResp?.manifest?.slices),
    [manifestResp]
  );
  const activeSlice = useMemo<MetaCloudSlice | null>(
    () => pickSliceFor(availableSlices, selectedSliceKey),
    [availableSlices, selectedSliceKey]
  );

  const configured = Boolean(manifestResp?.configured);
  const logicalDay = manifestResp?.logicalDayKey ?? "";
  const baseSource = manifestResp?.baseUrl ?? "";
  latestSourceRef.current = baseSource;
  latestSliceKeyRef.current = activeSlice?.key ?? null;

  // Invalidate per-session slice snapshots whenever CardDb updates or the data source changes.
  if (cacheCardDbRevRef.current !== cardDbRevision || cacheBaseSourceRef.current !== baseSource) {
    sliceCacheRef.current.clear();
    cacheCardDbRevRef.current = cardDbRevision;
    cacheBaseSourceRef.current = baseSource;
  }

  // Reset archetype cache state and cooldown when switching to a different data source.
  useEffect(() => {
    if (!baseSource || !archetypesBaseRef.current || archetypesBaseRef.current === baseSource) {
      return;
    }
    let cancelled = false;
    const seq = ++archetypesSeqRef.current;
    archetypesBaseRef.current = baseSource;
    archetypesInFlightRef.current = false;
    archetypesLastAttemptRef.current = null;
    archetypesLastAttemptEtagRef.current = null;
    setArchetypesResp(null);
    setArchetypesLoaded(false);
    (async () => {
      try {
        const local = await api.getMetaCloudArchetypes();
        if (cancelled || seq !== archetypesSeqRef.current || latestSourceRef.current !== baseSource) {
          return;
        }
        if (local.baseUrl && local.baseUrl !== baseSource) return;
        setArchetypesResp(local);
      } catch {
        // Silent fallback.
      } finally {
        if (!cancelled && seq === archetypesSeqRef.current) {
          setArchetypesLoaded(true);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [baseSource]);

  const triggerArchetypesRefresh = useCallback(
    (expectedSource: string, attemptedManifestEtag: string | null) => {
      if (!expectedSource || archetypesInFlightRef.current) return;
      const seq = ++archetypesSeqRef.current;
      archetypesInFlightRef.current = true;
      archetypesLastAttemptRef.current = Date.now();
      archetypesLastAttemptEtagRef.current = attemptedManifestEtag;
      void (async () => {
        try {
          const remote = await api.refreshMetaCloudArchetypes();
          if (seq !== archetypesSeqRef.current || latestSourceRef.current !== expectedSource) {
            return;
          }
          if (remote.baseUrl && remote.baseUrl !== expectedSource) {
            return;
          }
          archetypesBaseRef.current = expectedSource;
          setArchetypesResp((prev) => {
            if (remote.error && prev?.hasCache) return prev;
            if (remote.hasCache) return remote;
            if (prev?.hasCache) return prev;
            return remote;
          });
        } catch {
          // Silent degradation: never surface archetype dictionary network errors in banners.
        } finally {
          if (seq === archetypesSeqRef.current) {
            archetypesInFlightRef.current = false;
          }
        }
      })();
    },
    []
  );

  useEffect(() => {
    setExpandedDeckId(null);
  }, [activeSlice?.key, baseSource]);

  useEffect(() => {
    setActiveArchetypeFilter(null);
  }, [baseSource]);

  // Track version fields, never the whole manifest object. A 304 returns a new
  // object but should not start a second snapshot request.
  const sliceKey = activeSlice?.key;
  const sliceEtag = activeSlice?.etag?.trim().replace(/^w\/\s*/i, "").replace(/^"|"$/g, "").trim() ?? "";
  const sliceUpdatedAt = activeSlice?.updatedAt ?? 0;
  const manifestReady = manifestResp !== null;
  useEffect(() => {
    if (!sliceKey || !manifestReady) return;
    const seq = ++sliceSeqRef.current;
    const manual = manualSliceRef.current === sliceKey;
    manualSliceRef.current = null;
    let cancelled = false;
    const current = () => !cancelled && seq === sliceSeqRef.current &&
      latestSourceRef.current === baseSource && latestSliceKeyRef.current === sliceKey;
    const matches = (response: MetaSliceResponse | null) =>
      response?.baseUrl === baseSource && response.sliceKey === sliceKey;
    const memKey = sliceCacheKey(baseSource, sliceKey);

    (async () => {
      setLoadingSlice(true);
      let local: MetaSliceResponse | undefined;
      try {
        local = await api.getMetaCloudSlice(sliceKey);
        if (!current() || !matches(local)) return;
        // Keep the visible list during revalidation. The render guard already
        // excludes responses belonging to a different source or selection.
        const cached = local;
        const prevMem = sliceCacheRef.current.get(memKey) ?? null;
        const nextLocal = !cached.decks && prevMem?.decks ? prevMem : cached;
        if (nextLocal.decks) sliceCacheRef.current.set(memKey, nextLocal);
        setSliceResp((prev) => !cached.decks && matches(prev) && prev?.decks ? prev : nextLocal);
        if (!configured) return;

        const remote = await api.refreshMetaCloudSlice(sliceKey);
        if (!current() || !matches(remote)) return;
        const baseMem = sliceCacheRef.current.get(memKey) ?? (local.decks ? local : null);
        const nextRemote = baseMem?.decks
          ? remote.notModified
            ? { ...baseMem, ...remote, decks: baseMem.decks }
            : !remote.decks
              ? { ...baseMem, error: remote.error }
              : remote
          : remote;
        if (nextRemote.decks) sliceCacheRef.current.set(memKey, nextRemote);
        setSliceResp((prev) => {
          if (matches(prev) && prev?.decks) {
            if (remote.notModified) return { ...prev, ...remote, decks: prev.decks };
            if (!remote.decks) return { ...prev, error: remote.error };
          }
          return nextRemote;
        });
        if (remote.error) {
          const hasCache = Boolean(local.decks || remote.decks || baseMem?.decks);
          setSliceNotice({ tone: hasCache ? "info" : "err", text: remote.error });
        } else if (manual) {
          setSliceNotice({ tone: "ok", text: remote.notModified ? "已是最新云端数据（304 未变更）" : "已刷新云端数据" });
        } else {
          setSliceNotice(null);
        }
      } catch (e) {
        if (!current()) return;
        const error = "读取环境数据失败：" + String(e);
        const baseMem = sliceCacheRef.current.get(memKey) ?? null;
        if (baseMem?.decks) sliceCacheRef.current.set(memKey, { ...baseMem, error });
        setSliceResp((prev) => {
          if (matches(prev) && prev) return { ...prev, error };
          return baseMem ? { ...baseMem, error } : prev;
        });
        setSliceNotice({ tone: local?.decks || baseMem?.decks ? "info" : "err", text: error });
      } finally {
        if (current()) setLoadingSlice(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [manifestReady, configured, baseSource, sliceKey, sliceEtag, sliceUpdatedAt, cardDbRevision, refreshRevision]);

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
      setSliceNotice(null);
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

  const handleRefresh = async () => {
    if (!sliceKey) return;
    const mseq = ++manifestSeqRef.current;
    const sseq = sliceSeqRef.current;
    setRefreshing(true);
    setManifestNotice(null);
    setSliceNotice(null);
    try {
      const manifest = await api.refreshMetaCloudManifest();
      if (mseq !== manifestSeqRef.current || latestSourceRef.current !== baseSource) return;
      setManifestResp(manifest.error && !manifest.manifest && manifestResp?.baseUrl === manifest.baseUrl
        ? { ...manifestResp, error: manifest.error }
        : manifest);
      if (manifest.error) {
        setManifestNotice({
          tone: manifest.manifest || manifestResp?.manifest ? "info" : "err",
          text: manifest.error,
        });
      } else {
        setManifestNotice(null);
      }
      // React batches both updates. Even a changed descriptor triggers just one
      // revalidation, and switching filters while awaiting the catalog wins.
      if (sseq === sliceSeqRef.current && latestSliceKeyRef.current === sliceKey) {
        manualSliceRef.current = sliceKey;
        setRefreshRevision((revision) => revision + 1);
      }
      const nextManifestArchetypesEtag = manifest.manifest?.archetypesEtag ?? null;
      const sameSourceArchetypes =
        archetypesResp && (!archetypesResp.baseUrl || archetypesResp.baseUrl === baseSource)
          ? archetypesResp
          : null;
      // Explicit manual refresh may retry the current manifest archetypesEtag once.
      archetypesLastAttemptEtagRef.current = null;
      if (
        configured &&
        archetypesLoaded &&
        shouldRefreshArchetypes({
          configured,
          inFlight: archetypesInFlightRef.current,
          hasCache: Boolean(sameSourceArchetypes?.hasCache),
          localEtag: sameSourceArchetypes?.etag ?? null,
          manifestArchetypesEtag: nextManifestArchetypesEtag,
          hasUnmatched,
          lastAttemptAt: archetypesLastAttemptRef.current,
          lastAttemptedManifestEtag: archetypesLastAttemptEtagRef.current,
        })
      ) {
        triggerArchetypesRefresh(baseSource, nextManifestArchetypesEtag);
      }
    } catch (e) {
      if (mseq === manifestSeqRef.current && sseq === sliceSeqRef.current) {
        setManifestNotice({
          tone: manifestResp?.manifest || sliceResp?.decks ? "info" : "err",
          text: "刷新失败：" + String(e),
        });
      }
    } finally {
      if (mseq === manifestSeqRef.current) {
        setLoadingManifest(false);
        setRefreshing(false);
      }
    }
  };

  const handleOpenExternal = useCallback(async (url: string) => {
    try {
      await api.openExternalUrl(url);
    } catch (e) {
      setSliceNotice({ tone: "err", text: `无法打开链接：${String(e)}` });
    }
  }, []);

  const handleCopyDeck = async (deck: MetaDeckItem, displayName: string) => {
    try {
      await api.metaCopyDeck(deck.deckCode, displayName);
      setCopiedId(deck.id);
      window.setTimeout(() => {
        setCopiedId((cur) => (cur === deck.id ? null : cur));
      }, 1800);
    } catch (e) {
      setSliceNotice({ tone: "err", text: String(e) });
    }
  };

  // Never render stale response data belonging to a previously selected slice,
  // while immediately serving the current session's snapshot on A -> B -> A switches.
  const sliceMatchesSelection = Boolean(
    activeSlice &&
      sliceResp?.sliceKey === activeSlice.key &&
      (sliceResp?.baseUrl ?? "") === baseSource
  );
  const memSnapshot = activeSlice
    ? sliceCacheRef.current.get(sliceCacheKey(baseSource, activeSlice.key)) ?? null
    : null;
  const currentSlice = sliceMatchesSelection
    ? sliceResp
    : memSnapshot &&
        memSnapshot.sliceKey === activeSlice?.key &&
        (memSnapshot.baseUrl ?? "") === baseSource
      ? memSnapshot
      : null;
  const notice =
    sliceNotice?.tone === "err"
      ? sliceNotice
      : manifestNotice ?? sliceNotice;
  const decks = currentSlice?.decks?.decks ?? [];
  const sameSourceArchetypes =
    archetypesResp && (!archetypesResp.baseUrl || archetypesResp.baseUrl === baseSource)
      ? archetypesResp
      : null;
  const archetypeMap = useMemo(
    () => buildArchetypeNameMap(sameSourceArchetypes?.names),
    [sameSourceArchetypes?.names]
  );
  const localArchetypesHasCache = Boolean(sameSourceArchetypes?.hasCache);
  const localArchetypesEtag = sameSourceArchetypes?.etag ?? null;
  const manifestArchetypesEtag = manifestResp?.manifest?.archetypesEtag ?? null;
  const hasUnmatched = useMemo(
    () => hasUnmatchedArchetype(decks, archetypeMap),
    [decks, archetypeMap]
  );

  // On-demand silent background refresh for the manual archetype translation dictionary.
  useEffect(() => {
    if (!manifestReady || !configured || !baseSource || !archetypesLoaded) return;
    if (
      shouldRefreshArchetypes({
        configured,
        inFlight: archetypesInFlightRef.current,
        hasCache: localArchetypesHasCache,
        localEtag: localArchetypesEtag,
        manifestArchetypesEtag,
        hasUnmatched,
        lastAttemptAt: archetypesLastAttemptRef.current,
        lastAttemptedManifestEtag: archetypesLastAttemptEtagRef.current,
      })
    ) {
      triggerArchetypesRefresh(baseSource, manifestArchetypesEtag);
    }
  }, [
    manifestReady,
    configured,
    baseSource,
    archetypesLoaded,
    localArchetypesHasCache,
    localArchetypesEtag,
    manifestArchetypesEtag,
    hasUnmatched,
    triggerArchetypesRefresh,
  ]);

  const popular = useMemo(() => popularArchetypes(decks, archetypeMap), [decks, archetypeMap]);
  const selectedArchetype = popular.find((item) => item.key === activeArchetypeFilter)?.key;
  const hasLocalFilters =
    classFilter !== "ALL" ||
    minGamesFilter !== 0 ||
    searchQuery.trim() !== "" ||
    Boolean(selectedArchetype);

  const classCounts = useMemo(() => {
    const map: Record<string, number> = {};
    for (const d of decks) {
      const cls = d.heroClass.toUpperCase();
      map[cls] = (map[cls] ?? 0) + 1;
    }
    return map;
  }, [decks]);

  const filteredDecks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const list = decks.filter((d) => {
      if (classFilter !== "ALL" && d.heroClass.toUpperCase() !== classFilter) return false;
      if ((d.games ?? 0) < minGamesFilter) return false;
      if (selectedArchetype && normalizeArchetypeKey(deckArchetype(d)) !== selectedArchetype) {
        return false;
      }
      if (!q) return true;
      const displayName = resolveDeckDisplayName(d, archetypeMap);
      if (
        displayName.toLowerCase().includes(q) ||
        d.hsguruArchetype?.toLowerCase().includes(q) ||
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
  }, [decks, archetypeMap, classFilter, minGamesFilter, searchQuery, sortBy, selectedArchetype]);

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
  const statusLabel = metaSliceStatus(currentSlice, universalLoading);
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
    const displayName = resolveDeckDisplayName(deck, archetypeMap);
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
        role="group"
        aria-label={"第 " + (idx + 1) + " 名"}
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
                  {sanitizeMetaErrorMessage(displayName)}
                </h3>
              </div>
              <div className="h-4 truncate text-[10px] leading-4 text-[var(--text-tertiary)]">
                {deck.rawName && deck.rawName !== displayName
                  ? sanitizeMetaErrorMessage(deck.rawName)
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
                onClick={() => void handleCopyDeck(deck, displayName)}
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
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[var(--border)] pb-3">
        <div className="min-w-0">
          <h1 className="text-lg font-bold tracking-tight text-[var(--text-primary)]">环境卡组</h1>
          <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
            按模式、分段与周期浏览云端热门卡组，支持筛选与一键复制代码
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void handleRefresh()}
            disabled={universalLoading || !activeSlice}
            title="手动刷新云端数据（发送 If-None-Match 检查更新）"
            className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${universalLoading ? "animate-spin" : ""}`} />
            刷新
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
        <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[var(--text-secondary)]">
          数据日 <strong className="font-mono text-[var(--text-primary)]">{dataDay}</strong>
        </span>
        <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[var(--text-secondary)]">
          更新于 <span className="font-mono text-[var(--text-primary)]">{formatMetaTimestamp(updatedAt)}</span>
        </span>
        <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[var(--text-secondary)]">
          来源 <strong className="text-[var(--text-primary)]">{sourceLabel}</strong>
        </span>
        {activeSlice?.period === "current_patch" && (
          <span className="apple-subtle max-w-full truncate rounded-full px-2.5 py-0.5">
            {periodLabel(activeSlice.period, currentSlice?.periodLabel?.trim() || activeSlice.periodLabel)}
          </span>
        )}
        <span className={`rounded-full border px-2.5 py-0.5 font-medium ${statusClass}`}>
          {statusLabel}
        </span>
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
            onClick={() => {
              setManifestNotice(null);
              setSliceNotice(null);
            }}
            className="shrink-0 rounded p-0.5 opacity-70 hover:opacity-100"
            aria-label="关闭提示"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      <div className="apple-card flex flex-wrap items-center gap-2 rounded-2xl px-4 py-3">
        <AppleSelect
          aria-label="筛选模式"
          value={activeSlice?.format ?? 2}
          onChange={chooseFormat}
          options={formatOptions.map((format) => ({ value: format, label: formatLabel(format) }))}
          className={filterStyle}
        />
        {rankOptions.length > 0 && (
          <AppleSelect
            aria-label="筛选分段"
            value={activeSlice?.rank ?? ""}
            onChange={chooseRank}
            options={rankOptions.map((rank) => ({
              value: rank,
              label: rankLabel(rank),
            }))}
            className={filterStyle}
            title="筛选分段"
          />
        )}

        {periodOptions.length > 0 && (
          <AppleSelect
            aria-label="筛选时间范围"
            value={activeSlice?.period ?? ""}
            onChange={choosePeriod}
            options={periodOptions.map((period) => ({
              value: period,
              label: periodLabel(period),
            }))}
            className={filterStyle}
            title="筛选时间范围"
          />
        )}
        <AppleSelect
          aria-label="筛选职业"
          value={classFilter}
          onChange={setClassFilter}
          options={[
            { value: "ALL", label: "全部职业" },
            ...Object.entries(CLASS_META)
              .filter(([key]) => key !== "NEUTRAL" && (classCounts[key] || key === classFilter))
              .map(([key, meta]) => ({
                value: key,
                label: meta.zh + " (" + (classCounts[key] ?? 0) + ")",
              })),
          ]}
          className={filterStyle}
        />
        <AppleSelect<MinGamesFilter>
          aria-label="最低场次"
          value={minGamesFilter}
          onChange={setMinGamesFilter}
          options={[
            { value: 0, label: "场次不限" },
            { value: 200, label: "200+ 场" },
            { value: 1000, label: "1000+ 场" },
          ]}
          className={filterStyle}
        />
        <AppleSelect<SortBy>
          aria-label="排序"
          value={sortBy}
          onChange={setSortBy}
          options={[
            { value: "winrate", label: "胜率" },
            { value: "games", label: "场次" },
            { value: "dust", label: "尘耗" },
          ]}
          className={filterStyle}
        />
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
      </div>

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

      {popular.length > 1 && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 text-xs">
          <span className="inline-flex items-center gap-1 text-[var(--text-secondary)]">
            <Flame className="h-3.5 w-3.5" />热门原型
          </span>
          {popular.map(({ key, label, count }) => (
            <button
              type="button"
              key={key}
              aria-pressed={selectedArchetype === key}
              onClick={() => setActiveArchetypeFilter(selectedArchetype === key ? null : key)}
              className="shrink-0 rounded-full border border-[var(--border)] px-2.5 py-1 hover:bg-[var(--bg-subtle)] aria-pressed:bg-[var(--accent-soft)] aria-pressed:text-[var(--accent-text)]"
            >
              {sanitizeMetaErrorMessage(label)} <span className="opacity-70">{count} 套</span>
            </button>
          ))}
        </div>
      )}
      {decks.length > 0 && <p className="text-xs text-[var(--text-secondary)]">共 {filteredDecks.length} 套卡组</p>}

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
              disabled={universalLoading || !activeSlice}
              className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-50"
            >
              <RefreshCw className="h-3.5 w-3.5" />
              刷新云端数据
            </button>
          </div>
        </div>
      ) : filteredDecks.length === 0 ? (
        <div className="apple-card rounded-2xl py-12 text-center space-y-3 text-xs text-[var(--text-secondary)]">
          <div>当前筛选条件下暂无匹配卡组</div>
          {hasLocalFilters && (
            <button
              type="button"
              onClick={() => {
                setClassFilter("ALL");
                setMinGamesFilter(0);
                setSearchQuery("");
                setActiveArchetypeFilter(null);
              }}
              className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium"
            >
              重置筛选
            </button>
          )}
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
  );
};
