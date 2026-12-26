import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  BookOpen,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Database,
  Filter,
  LayoutGrid,
  List,
  RefreshCw,
  RotateCcw,
  Search,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { api } from "../lib/tauri";
import {
  CARD_TYPE_ZH,
  CLASS_ORDER,
  MANA_COST_OPTIONS,
  RACE_ZH,
  RARITY_ZH,
  RUNE_OPTIONS,
  SORT_OPTIONS,
  SPELL_SCHOOL_ZH,
  buildActiveFilterChips,
  cardClassList,
  countAdvancedFilters,
  expandRuneTokens,
  type ActiveFilterChip,
} from "../lib/cardMetadata";
import {
  CLASS_META,
  cardRenderUrl,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type CardBrowserFormat,
  type CardBrowserItem,
  type CardBrowserSortBy,
  type CardBrowserSortDir,
  type CardDbStatus,
  type CardFacetOptions,
  type CardPageResult,
  type CardQueryFilter,
  type Deck,
} from "../types/tracker";
import { CardDetailModal } from "./CardDetailModal";

const PAGE_SIZE = 48;

interface Props {
  cardDb: CardDbStatus | null;
  decks: Deck[];
  settings: AppSettings | null;
  onCardDbChanged: (status: CardDbStatus) => void;
  onOpenDeck: (deckId: string) => void;
}

function toggleValue<T>(list: T[], val: T): T[] {
  return list.includes(val) ? list.filter((item) => item !== val) : [...list, val];
}

function parseOptionalInt(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isNaN(parsed) ? null : parsed;
}

function buildPageNumbers(current: number, total: number): Array<number | "ellipsis"> {
  if (total <= 7) {
    return Array.from({ length: total }, (_, i) => i + 1);
  }
  const pages: Array<number | "ellipsis"> = [1];
  const start = Math.max(2, current - 1);
  const end = Math.min(total - 1, current + 1);
  if (start > 2) pages.push("ellipsis");
  for (let p = start; p <= end; p++) pages.push(p);
  if (end < total - 1) pages.push("ellipsis");
  pages.push(total);
  return pages;
}

export const CardBrowser: React.FC<Props> = ({
  cardDb,
  decks,
  settings,
  onCardDbChanged,
  onOpenDeck,
}) => {
  const locale = settings?.locale ?? "zhCN";

  // High-frequency filters
  const [searchInput, setSearchInput] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const [format, setFormat] = useState<CardBrowserFormat>("standard");
  const [classes, setClasses] = useState<string[]>([]);
  const [costs, setCosts] = useState<number[]>([]);

  // Advanced filters
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [sets, setSets] = useState<string[]>([]);
  const [rarities, setRarities] = useState<string[]>([]);
  const [cardTypes, setCardTypes] = useState<string[]>([]);
  const [races, setRaces] = useState<string[]>([]);
  const [spellSchools, setSpellSchools] = useState<string[]>([]);
  const [mechanics, setMechanics] = useState<string[]>([]);
  const [runes, setRunes] = useState<string[]>([]);
  const [attackMinText, setAttackMinText] = useState("");
  const [attackMaxText, setAttackMaxText] = useState("");
  const [healthMinText, setHealthMinText] = useState("");
  const [healthMaxText, setHealthMaxText] = useState("");
  const [includeUncollectible, setIncludeUncollectible] = useState(false);
  const [showAllMechanics, setShowAllMechanics] = useState(false);

  // View, sorting & pagination
  const [viewMode, setViewMode] = useState<"grid" | "list">("grid");
  const [sortBy, setSortBy] = useState<CardBrowserSortBy>("cost");
  const [sortDir, setSortDir] = useState<CardBrowserSortDir>("asc");
  const [page, setPage] = useState(1);

  // Data state
  const [facets, setFacets] = useState<CardFacetOptions | null>(null);
  const [pageData, setPageData] = useState<CardPageResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [syncingDb, setSyncingDb] = useState(false);
  const [syncNotice, setSyncNotice] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const syncNoticeTimerRef = useRef<number | null>(null);
  const [failedRenderIds, setFailedRenderIds] = useState<Record<string, boolean>>({});
  const [selectedCard, setSelectedCard] = useState<CardBrowserItem | null>(null);
  const [showBackToTop, setShowBackToTop] = useState(false);

  const querySeqRef = useRef(0);
  const facetSeqRef = useRef(0);
  const topAnchorRef = useRef<HTMLDivElement | null>(null);

  useEffect(
    () => () => {
      if (syncNoticeTimerRef.current !== null) {
        window.clearTimeout(syncNoticeTimerRef.current);
      }
    },
    []
  );

  // Track nearest scrollable container (<main>) to show floating Back-to-Top button
  useEffect(() => {
    const scrollEl = topAnchorRef.current?.closest("main");
    if (!scrollEl) return;
    const onScroll = () => {
      setShowBackToTop(scrollEl.scrollTop > 320);
    };
    onScroll();
    scrollEl.addEventListener("scroll", onScroll, { passive: true });
    return () => scrollEl.removeEventListener("scroll", onScroll);
  }, []);

  const scrollToTop = useCallback(() => {
    const scrollEl = topAnchorRef.current?.closest("main");
    if (scrollEl) {
      scrollEl.scrollTo({ top: 0, behavior: "smooth" });
    } else {
      topAnchorRef.current?.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  }, []);

  // Debounce search text
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebouncedSearch(searchInput.trim());
    }, 160);
    return () => window.clearTimeout(timer);
  }, [searchInput]);

  // Reset to page 1 whenever any filter or sort changes
  useEffect(() => {
    setPage(1);
  }, [
    debouncedSearch,
    format,
    classes,
    costs,
    sets,
    rarities,
    cardTypes,
    races,
    spellSchools,
    mechanics,
    runes,
    attackMinText,
    attackMaxText,
    healthMinText,
    healthMaxText,
    includeUncollectible,
    sortBy,
    sortDir,
  ]);

  // Precompute dbfId -> how many decks use this card
  const deckUsageCountByDbf = useMemo(() => {
    const map = new Map<number, number>();
    for (const deck of decks) {
      const seenInDeck = new Set<number>();
      for (const entry of deck.cards) {
        if (entry.count > 0 && !seenInDeck.has(entry.dbfId)) {
          seenInDeck.add(entry.dbfId);
          map.set(entry.dbfId, (map.get(entry.dbfId) ?? 0) + 1);
        }
      }
    }
    return map;
  }, [decks]);

  // Build active filter object
  const activeFilter: CardQueryFilter = useMemo(
    () => ({
      format,
      includeUncollectible,
      search: debouncedSearch || undefined,
      classes,
      costs,
      sets,
      rarities,
      cardTypes,
      races,
      spellSchools,
      mechanics,
      runes,
      attackMin: parseOptionalInt(attackMinText),
      attackMax: parseOptionalInt(attackMaxText),
      healthMin: parseOptionalInt(healthMinText),
      healthMax: parseOptionalInt(healthMaxText),
      sortBy,
      sortDir,
      page,
      pageSize: PAGE_SIZE,
    }),
    [
      format,
      includeUncollectible,
      debouncedSearch,
      classes,
      costs,
      sets,
      rarities,
      cardTypes,
      races,
      spellSchools,
      mechanics,
      runes,
      attackMinText,
      attackMaxText,
      healthMinText,
      healthMaxText,
      sortBy,
      sortDir,
      page,
    ]
  );

  // Fetch facet counts when format / includeUncollectible / cardDb changes
  useEffect(() => {
    const seq = ++facetSeqRef.current;
    api
      .getCardFacets(format, includeUncollectible)
      .then((res) => {
        if (seq !== facetSeqRef.current) return;
        setFacets(res);
        // Drop selected set codes that are no longer valid when switching back to Standard
        if (format === "standard") {
          const validSets = new Set(res.sets.map((s) => s.code));
          setSets((prev) => {
            const next = prev.filter((s) => validSets.has(s));
            return next.length === prev.length ? prev : next;
          });
        }
      })
      .catch(() => {});
  }, [format, includeUncollectible, cardDb?.cardCount, cardDb?.source]);

  // Fetch paginated cards
  useEffect(() => {
    const seq = ++querySeqRef.current;
    setLoading(true);
    setError(null);
    api
      .queryCards(activeFilter)
      .then((res) => {
        if (seq !== querySeqRef.current) return;
        setPageData(res);
        if (res.page !== page) {
          setPage(res.page);
        }
      })
      .catch((err) => {
        if (seq !== querySeqRef.current) return;
        setError(String(err));
      })
      .finally(() => {
        if (seq === querySeqRef.current) {
          setLoading(false);
        }
      });
  }, [activeFilter, cardDb?.cardCount, cardDb?.source]);

  const totalPages = pageData?.totalPages ?? 1;
  const goToPage = useCallback(
    (nextPage: number) => {
      const clamped = Math.max(1, Math.min(totalPages, nextPage));
      setPage(clamped);
      scrollToTop();
    },
    [totalPages, scrollToTop]
  );

  // Keyboard ArrowLeft / ArrowRight pagination
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (selectedCard) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (e.key === "ArrowLeft" && page > 1) {
        e.preventDefault();
        goToPage(page - 1);
      } else if (e.key === "ArrowRight" && page < totalPages) {
        e.preventDefault();
        goToPage(page + 1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [page, totalPages, selectedCard, goToPage]);

  const resetAllFilters = () => {
    setSearchInput("");
    setDebouncedSearch("");
    setClasses([]);
    setCosts([]);
    setSets([]);
    setRarities([]);
    setCardTypes([]);
    setRaces([]);
    setSpellSchools([]);
    setMechanics([]);
    setRunes([]);
    setAttackMinText("");
    setAttackMaxText("");
    setHealthMinText("");
    setHealthMaxText("");
    setIncludeUncollectible(false);
    setPage(1);
  };

  const removeFilterChip = (chip: ActiveFilterChip) => {
    switch (chip.group) {
      case "search":
        setSearchInput("");
        setDebouncedSearch("");
        break;
      case "classes":
        setClasses((prev) => prev.filter((c) => c !== chip.value));
        break;
      case "costs":
        setCosts((prev) => prev.filter((c) => c !== chip.value));
        break;
      case "sets":
        setSets((prev) => prev.filter((s) => s !== chip.value));
        break;
      case "rarities":
        setRarities((prev) => prev.filter((r) => r !== chip.value));
        break;
      case "cardTypes":
        setCardTypes((prev) => prev.filter((t) => t !== chip.value));
        break;
      case "races":
        setRaces((prev) => prev.filter((r) => r !== chip.value));
        break;
      case "spellSchools":
        setSpellSchools((prev) => prev.filter((s) => s !== chip.value));
        break;
      case "mechanics":
        setMechanics((prev) => prev.filter((m) => m !== chip.value));
        break;
      case "runes":
        setRunes((prev) => prev.filter((r) => r !== chip.value));
        break;
      case "attack":
        setAttackMinText("");
        setAttackMaxText("");
        break;
      case "health":
        setHealthMinText("");
        setHealthMaxText("");
        break;
      case "includeUncollectible":
        setIncludeUncollectible(false);
        break;
    }
  };

  const handleSyncCardDb = async () => {
    if (syncingDb) return;
    setSyncingDb(true);
    setError(null);
    setSyncNotice(null);
    if (syncNoticeTimerRef.current !== null) {
      window.clearTimeout(syncNoticeTimerRef.current);
      syncNoticeTimerRef.current = null;
    }
    try {
      const status = await api.syncCardDb(locale);
      onCardDbChanged(status);
      setSyncNotice({
        kind: "ok",
        text: `卡牌数据已同步：共 ${status.cardCount} 张（${status.locale}）`,
      });
      syncNoticeTimerRef.current = window.setTimeout(() => {
        setSyncNotice((cur) =>
          cur && cur.kind === "ok" ? null : cur
        );
        syncNoticeTimerRef.current = null;
      }, 4500);
    } catch (err) {
      setSyncNotice({ kind: "err", text: `同步卡牌数据失败：${String(err)}` });
    } finally {
      setSyncingDb(false);
    }
  };

  const isSeedDb = !cardDb || cardDb.source === "builtin-seed";
  const advancedCount = countAdvancedFilters(activeFilter);
  const activeChips = useMemo(
    () => buildActiveFilterChips(activeFilter, facets),
    [activeFilter, facets]
  );

  const standardSets = useMemo(
    () => facets?.sets.filter((s) => s.isStandard) ?? [],
    [facets]
  );
  const wildSets = useMemo(
    () => facets?.sets.filter((s) => !s.isStandard) ?? [],
    [facets]
  );
  const visibleMechanics = useMemo(() => {
    const all = facets?.mechanics ?? [];
    if (showAllMechanics || all.length <= 18) return all;
    return all.slice(0, 18);
  }, [facets, showAllMechanics]);

  const items = pageData?.items ?? [];

  return (
    <div ref={topAnchorRef} className="space-y-4">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="flex items-center gap-2 text-lg font-bold tracking-tight text-[var(--text-primary)]">
            <BookOpen className="h-5 w-5 text-[var(--accent)]" />
            卡牌图鉴
          </h1>
          <p className="text-xs text-[var(--text-secondary)]">
            按职业、费用、扩展包、种族、派系、关键字、符文与攻血自由检索，点击卡牌查看完整详情与卡组引用
          </p>
        </div>
        <div className="flex flex-wrap items-center justify-end gap-2 text-xs text-[var(--text-secondary)]">
          <button
            type="button"
            disabled={syncingDb}
            onClick={() => void handleSyncCardDb()}
            title="从 HearthstoneJSON 同步最新全量卡牌数据"
            className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium disabled:opacity-60 disabled:cursor-not-allowed"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${syncingDb ? "animate-spin" : ""}`} />
            {syncingDb ? "同步中..." : "同步最新卡牌"}
          </button>
          <span className="rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] px-3 py-1.5 font-medium">
            当前范围共{" "}
            <span className="font-mono font-bold text-[var(--text-primary)]">
              {facets?.totalInScope ?? 0}
            </span>{" "}
            张
          </span>
        </div>
      </div>

      {syncNotice && (
        <div
          role={syncNotice.kind === "err" ? "alert" : "status"}
          className={`flex items-start justify-between gap-3 rounded-xl border px-4 py-2.5 text-xs ${
            syncNotice.kind === "ok"
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-200"
              : "border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-200"
          }`}
        >
          <div className="flex items-start gap-2 min-w-0">
            {syncNotice.kind === "ok" ? (
              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
            ) : (
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            )}
            <span className="break-all leading-relaxed">{syncNotice.text}</span>
          </div>
          <button
            type="button"
            aria-label="关闭同步提示"
            onClick={() => {
              setSyncNotice(null);
              if (syncNoticeTimerRef.current !== null) {
                window.clearTimeout(syncNoticeTimerRef.current);
                syncNoticeTimerRef.current = null;
              }
            }}
            className="shrink-0 rounded p-0.5 opacity-70 hover:opacity-100"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {/* Unsynced Seed DB Banner */}
      {isSeedDb && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-amber-500/35 bg-amber-500/10 px-4 py-3 text-xs">
          <div className="flex items-center gap-2.5 text-amber-700 dark:text-amber-300">
            <Database className="h-4 w-4 shrink-0" />
            <span>
              当前仅加载内置精简种子库（{cardDb?.cardCount ?? 0} 张），同步完整 HearthstoneJSON
              卡牌库即可浏览全量标准与狂野卡牌。
            </span>
          </div>
          <button
            type="button"
            disabled={syncingDb}
            onClick={() => void handleSyncCardDb()}
            className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 font-semibold disabled:opacity-60"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${syncingDb ? "animate-spin" : ""}`} />
            {syncingDb ? "同步中..." : "立即同步卡牌库"}
          </button>
        </div>
      )}

      {/* Persistent High-Frequency Filter Bar */}
      <div className="apple-card space-y-3 rounded-2xl p-4">
        {/* Row 1: Search + Format + Sort + View + More Filters */}
        <div className="flex flex-wrap items-center gap-2.5">
          {/* Search Input */}
          <div className="relative min-w-[240px] flex-1">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--text-tertiary)]" />
            <input
              type="text"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
              placeholder="搜索中文名、描述、英文名、种族、关键字、系列（空格多词，如“龙 发现”）..."
              className="apple-input w-full rounded-xl py-2 pl-9 pr-8 text-xs"
            />
            {searchInput && (
              <button
                type="button"
                aria-label="清空搜索"
                onClick={() => {
                  setSearchInput("");
                  setDebouncedSearch("");
                }}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-0.5 text-[var(--text-tertiary)] hover:text-[var(--text-primary)]"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>

          {/* Format Toggle */}
          <div
            className="flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-xs"
            role="radiogroup"
            aria-label="卡牌范围模式"
          >
            {(
              [
                { id: "standard", label: "标准" },
                { id: "wild", label: "全部 (狂野)" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                role="radio"
                aria-checked={format === opt.id}
                onClick={() => setFormat(opt.id)}
                className={`rounded-lg px-3 py-1.5 font-semibold transition ${
                  format === opt.id
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-sm ring-1 ring-[var(--border-strong)]"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>

          {/* Sort Controls */}
          <div className="flex items-center gap-1 rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-xs">
            <select
              aria-label="排序字段"
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as CardBrowserSortBy)}
              className="bg-transparent px-2.5 py-1.5 font-medium text-[var(--text-primary)] focus:outline-none"
            >
              {SORT_OPTIONS.map((opt) => (
                <option
                  key={opt.value}
                  value={opt.value}
                  className="bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                >
                  按{opt.label}
                </option>
              ))}
            </select>
            <button
              type="button"
              title={sortDir === "asc" ? "当前升序，点击切换降序" : "当前降序，点击切换升序"}
              onClick={() => setSortDir((d) => (d === "asc" ? "desc" : "asc"))}
              className="flex items-center gap-1 rounded-lg bg-[var(--bg-elevated)] px-2 py-1.5 font-medium text-[var(--text-primary)] shadow-sm hover:bg-[var(--bg-hover)]"
            >
              {sortDir === "asc" ? (
                <>
                  <ArrowUp className="h-3.5 w-3.5" />
                  升序
                </>
              ) : (
                <>
                  <ArrowDown className="h-3.5 w-3.5" />
                  降序
                </>
              )}
            </button>
          </div>

          {/* View Mode Switcher */}
          <div
            className="flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-xs"
            role="radiogroup"
            aria-label="展示视图"
          >
            <button
              type="button"
              role="radio"
              aria-checked={viewMode === "grid"}
              title="高清卡图网格视图"
              onClick={() => setViewMode("grid")}
              className={`flex items-center gap-1 rounded-lg px-2.5 py-1.5 font-medium transition ${
                viewMode === "grid"
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-sm ring-1 ring-[var(--border-strong)]"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <LayoutGrid className="h-3.5 w-3.5" />
              网格
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={viewMode === "list"}
              title="紧凑列表视图"
              onClick={() => setViewMode("list")}
              className={`flex items-center gap-1 rounded-lg px-2.5 py-1.5 font-medium transition ${
                viewMode === "list"
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-sm ring-1 ring-[var(--border-strong)]"
                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              <List className="h-3.5 w-3.5" />
              列表
            </button>
          </div>

          {/* Advanced Filters Toggle */}
          <button
            type="button"
            onClick={() => setAdvancedOpen((v) => !v)}
            className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-2 text-xs font-semibold transition ${
              advancedOpen || advancedCount > 0
                ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                : "border-[var(--border-strong)] bg-[var(--bg-elevated)] text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
            }`}
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
            更多筛选
            {advancedCount > 0 && (
              <span className="rounded-full bg-[var(--accent)] px-1.5 py-0.2 text-[10px] font-bold text-white">
                {advancedCount}
              </span>
            )}
          </button>
        </div>

        {/* Row 2: Class Multi-select Pills */}
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="mr-1 text-[11px] font-semibold text-[var(--text-tertiary)]">职业</span>
          <button
            type="button"
            onClick={() => setClasses([])}
            className={`rounded-lg border px-2.5 py-1 text-[11px] font-semibold transition ${
              classes.length === 0
                ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            全部
          </button>
          {CLASS_ORDER.map((cls) => {
            const meta = CLASS_META[cls];
            const active = classes.includes(cls);
            return (
              <button
                key={cls}
                type="button"
                onClick={() => setClasses((prev) => toggleValue(prev, cls))}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] font-medium transition ${
                  active
                    ? `${meta.bg} font-semibold shadow-xs`
                    : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                <span
                  className="h-2 w-2 rounded-full"
                  style={{ backgroundColor: meta.color }}
                />
                {meta.zh}
              </button>
            );
          })}
        </div>

        {/* Row 3: Mana Cost Multi-select Pills */}
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="mr-1 text-[11px] font-semibold text-[var(--text-tertiary)]">费用</span>
          <button
            type="button"
            onClick={() => setCosts([])}
            className={`rounded-lg border px-2.5 py-1 text-[11px] font-semibold transition ${
              costs.length === 0
                ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            全部
          </button>
          {MANA_COST_OPTIONS.map((cost) => {
            const active = costs.includes(cost);
            return (
              <button
                key={cost}
                type="button"
                onClick={() => setCosts((prev) => toggleValue(prev, cost))}
                className={`min-w-[34px] rounded-lg border px-2.5 py-1 font-mono text-[11px] font-semibold transition ${
                  active
                    ? "border-sky-500/40 bg-sky-500/20 text-sky-700 dark:text-sky-300"
                    : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {cost >= 7 ? "7+" : cost}
              </button>
            );
          })}
        </div>

        {/* Collapsible Advanced Filters Drawer */}
        {advancedOpen && (
          <div className="space-y-3.5 border-t border-[var(--border)] pt-3.5 text-xs">
            {/* Expansion Sets */}
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-semibold text-[var(--text-secondary)]">
                  扩展包（支持多选）
                </span>
                {sets.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setSets([])}
                    className="text-[11px] text-[var(--accent-text)] hover:underline"
                  >
                    清空扩展包
                  </button>
                )}
              </div>
              {standardSets.length > 0 && (
                <div className="space-y-1">
                  <div className="text-[10px] font-medium text-sky-600 dark:text-sky-400">
                    标准系列
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {standardSets.map((s) => {
                      const active = sets.includes(s.code);
                      return (
                        <button
                          key={s.code}
                          type="button"
                          onClick={() => setSets((prev) => toggleValue(prev, s.code))}
                          className={`rounded-lg border px-2.5 py-1 text-[11px] transition ${
                            active
                              ? "border-[var(--accent-border)] bg-[var(--accent-soft)] font-semibold text-[var(--accent-text)]"
                              : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          }`}
                        >
                          {s.labelZh}
                          <span className="ml-1 font-mono text-[10px] opacity-70">{s.count}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
              {wildSets.length > 0 && (
                <div className="space-y-1">
                  <div className="text-[10px] font-medium text-amber-600 dark:text-amber-400">
                    狂野系列
                  </div>
                  <div className="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto pr-1">
                    {wildSets.map((s) => {
                      const active = sets.includes(s.code);
                      return (
                        <button
                          key={s.code}
                          type="button"
                          onClick={() => setSets((prev) => toggleValue(prev, s.code))}
                          className={`rounded-lg border px-2.5 py-1 text-[11px] transition ${
                            active
                              ? "border-amber-500/40 bg-amber-500/15 font-semibold text-amber-700 dark:text-amber-300"
                              : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          }`}
                        >
                          {s.labelZh}
                          <span className="ml-1 font-mono text-[10px] opacity-70">{s.count}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>

            {/* Rarity + Card Type + Spell School */}
            <div className="grid grid-cols-1 gap-3 lg:grid-cols-3">
              {/* Rarity */}
              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[var(--text-secondary)]">稀有度</div>
                <div className="flex flex-wrap gap-1.5">
                  {(facets?.rarities ?? []).map((r) => {
                    const active = rarities.includes(r.code);
                    return (
                      <button
                        key={r.code}
                        type="button"
                        onClick={() => setRarities((prev) => toggleValue(prev, r.code))}
                        className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] transition ${
                          active
                            ? "border-[var(--accent-border)] bg-[var(--accent-soft)] font-semibold text-[var(--accent-text)]"
                            : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <span
                          className="h-2 w-2 rounded-full"
                          style={{ backgroundColor: rarityAccent(r.code) }}
                        />
                        {r.labelZh}
                        <span className="font-mono text-[10px] opacity-70">{r.count}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Card Type */}
              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[var(--text-secondary)]">
                  卡牌类型
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {(facets?.cardTypes ?? []).map((t) => {
                    const active = cardTypes.includes(t.code);
                    return (
                      <button
                        key={t.code}
                        type="button"
                        onClick={() => setCardTypes((prev) => toggleValue(prev, t.code))}
                        className={`rounded-lg border px-2.5 py-1 text-[11px] transition ${
                          active
                            ? "border-[var(--accent-border)] bg-[var(--accent-soft)] font-semibold text-[var(--accent-text)]"
                            : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {t.labelZh}
                        <span className="ml-1 font-mono text-[10px] opacity-70">{t.count}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Spell School */}
              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[var(--text-secondary)]">
                  法术派系
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {(facets?.spellSchools ?? []).map((s) => {
                    const active = spellSchools.includes(s.code);
                    return (
                      <button
                        key={s.code}
                        type="button"
                        onClick={() => setSpellSchools((prev) => toggleValue(prev, s.code))}
                        className={`rounded-lg border px-2.5 py-1 text-[11px] transition ${
                          active
                            ? "border-indigo-500/40 bg-indigo-500/15 font-semibold text-indigo-700 dark:text-indigo-300"
                            : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {s.labelZh}
                        <span className="ml-1 font-mono text-[10px] opacity-70">{s.count}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>

            {/* Races */}
            {(facets?.races.length ?? 0) > 0 && (
              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[var(--text-secondary)]">种族</div>
                <div className="flex flex-wrap gap-1.5">
                  {(facets?.races ?? []).map((r) => {
                    const active = races.includes(r.code);
                    return (
                      <button
                        key={r.code}
                        type="button"
                        onClick={() => setRaces((prev) => toggleValue(prev, r.code))}
                        className={`rounded-lg border px-2.5 py-1 text-[11px] transition ${
                          active
                            ? "border-teal-500/40 bg-teal-500/15 font-semibold text-teal-700 dark:text-teal-300"
                            : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {r.labelZh}
                        <span className="ml-1 font-mono text-[10px] opacity-70">{r.count}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {/* Keywords / Mechanics */}
            {(facets?.mechanics.length ?? 0) > 0 && (
              <div className="space-y-1.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-semibold text-[var(--text-secondary)]">
                    关键字 / 机制（多选同时满足，含引用关键字）
                  </span>
                  {(facets?.mechanics.length ?? 0) > 18 && (
                    <button
                      type="button"
                      onClick={() => setShowAllMechanics((v) => !v)}
                      className="text-[11px] text-[var(--accent-text)] hover:underline"
                    >
                      {showAllMechanics
                        ? "收起更多关键字"
                        : `展开全部 ${facets?.mechanics.length} 个`}
                    </button>
                  )}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {visibleMechanics.map((m) => {
                    const active = mechanics.includes(m.code);
                    return (
                      <button
                        key={m.code}
                        type="button"
                        onClick={() => setMechanics((prev) => toggleValue(prev, m.code))}
                        className={`rounded-lg border px-2.5 py-1 text-[11px] transition ${
                          active
                            ? "border-[var(--accent-border)] bg-[var(--accent-soft)] font-semibold text-[var(--accent-text)]"
                            : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        {m.labelZh}
                        <span className="ml-1 font-mono text-[10px] opacity-70">{m.count}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {/* DK Runes + Stat Ranges + Uncollectible Toggle */}
            <div className="grid grid-cols-1 gap-3 border-t border-[var(--border)] pt-3 md:grid-cols-3">
              {/* Death Knight Runes */}
              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[var(--text-secondary)]">
                  死骑符文
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {RUNE_OPTIONS.map((r) => {
                    const active = runes.includes(r.code);
                    return (
                      <button
                        key={r.code}
                        type="button"
                        onClick={() => setRunes((prev) => toggleValue(prev, r.code))}
                        className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] transition ${
                          active
                            ? `${r.badge} font-semibold`
                            : "border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <span className={`h-2 w-2 rounded-full ${r.dot}`} />
                        {r.zh}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Attack & Health Ranges */}
              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[var(--text-secondary)]">
                  攻击力 / 生命值（耐久）范围
                </div>
                <div className="flex flex-wrap items-center gap-2 text-[11px]">
                  <div className="flex items-center gap-1">
                    <span className="text-[var(--text-tertiary)]">攻</span>
                    <input
                      type="number"
                      min={0}
                      max={99}
                      placeholder="最小"
                      value={attackMinText}
                      onChange={(e) => setAttackMinText(e.target.value)}
                      className="apple-input w-14 rounded-lg px-2 py-1 text-center font-mono text-[11px]"
                    />
                    <span className="text-[var(--text-tertiary)]">-</span>
                    <input
                      type="number"
                      min={0}
                      max={99}
                      placeholder="最大"
                      value={attackMaxText}
                      onChange={(e) => setAttackMaxText(e.target.value)}
                      className="apple-input w-14 rounded-lg px-2 py-1 text-center font-mono text-[11px]"
                    />
                  </div>
                  <div className="flex items-center gap-1">
                    <span className="text-[var(--text-tertiary)]">血</span>
                    <input
                      type="number"
                      min={0}
                      max={99}
                      placeholder="最小"
                      value={healthMinText}
                      onChange={(e) => setHealthMinText(e.target.value)}
                      className="apple-input w-14 rounded-lg px-2 py-1 text-center font-mono text-[11px]"
                    />
                    <span className="text-[var(--text-tertiary)]">-</span>
                    <input
                      type="number"
                      min={0}
                      max={99}
                      placeholder="最大"
                      value={healthMaxText}
                      onChange={(e) => setHealthMaxText(e.target.value)}
                      className="apple-input w-14 rounded-lg px-2 py-1 text-center font-mono text-[11px]"
                    />
                  </div>
                </div>
              </div>

              {/* Include Uncollectible / Tokens */}
              <div className="flex items-end">
                <label className="flex cursor-pointer items-center gap-2 rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] px-3 py-2 text-[11px] font-medium text-[var(--text-primary)] select-none hover:border-[var(--border-strong)]">
                  <input
                    type="checkbox"
                    checked={includeUncollectible}
                    onChange={(e) => setIncludeUncollectible(e.target.checked)}
                    className="h-3.5 w-3.5 accent-[var(--accent)]"
                  />
                  包含衍生 / 不可收集牌
                </label>
              </div>
            </div>
          </div>
        )}

        {/* Active Filter Chips */}
        {activeChips.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5 border-t border-[var(--border)] pt-2.5">
            <span className="inline-flex items-center gap-1 text-[11px] text-[var(--text-tertiary)]">
              <Filter className="h-3 w-3" />
              已选条件：
            </span>
            {activeChips.map((chip) => (
              <button
                key={chip.key}
                type="button"
                onClick={() => removeFilterChip(chip)}
                className="inline-flex items-center gap-1 rounded-full border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--accent-text)] hover:opacity-80"
              >
                {chip.label}
                <X className="h-3 w-3" />
              </button>
            ))}
            <button
              type="button"
              onClick={resetAllFilters}
              className="ml-1 inline-flex items-center gap-1 rounded-full border border-[var(--border)] bg-[var(--bg-subtle)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            >
              <RotateCcw className="h-3 w-3" />
              重置全部
            </button>
          </div>
        )}
      </div>

      {/* Status / Error */}
      {error && (
        <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-600 dark:text-rose-300">
          {error}
        </div>
      )}

      {/* Results Header */}
      <div className="flex flex-wrap items-center justify-between gap-2 px-1 text-xs text-[var(--text-secondary)]">
        <div>
          共匹配{" "}
          <span className="font-mono font-bold text-[var(--text-primary)]">
            {pageData?.total ?? 0}
          </span>{" "}
          张卡牌
          {loading && <span className="ml-2 text-[var(--text-tertiary)]">检索中...</span>}
        </div>
        {totalPages > 1 && (
          <div className="text-[11px] text-[var(--text-tertiary)]">
            第 {page} / {totalPages} 页 · 支持键盘 ← / → 翻页
          </div>
        )}
      </div>

      {/* Empty State */}
      {!loading && items.length === 0 ? (
        <div className="apple-card flex flex-col items-center justify-center gap-3 rounded-2xl py-16 text-center">
          <BookOpen className="h-10 w-10 text-[var(--text-tertiary)] opacity-60" />
          <div className="space-y-1">
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              没有找到符合条件的卡牌
            </div>
            <div className="text-xs text-[var(--text-secondary)]">
              可以尝试切换至「全部 (狂野)」、勾选「包含衍生 / 不可收集牌」或放宽筛选条件
            </div>
          </div>
          {activeChips.length > 0 && (
            <button
              type="button"
              onClick={resetAllFilters}
              className="apple-btn-primary mt-1 inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              重置全部筛选
            </button>
          )}
        </div>
      ) : viewMode === "grid" ? (
        /* Grid View */
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6">
          {items.map((card) => {
            const renderFailed = failedRenderIds[card.cardId];
            const deckCount = deckUsageCountByDbf.get(card.dbfId) ?? 0;
            const clsMeta =
              CLASS_META[card.cardClass?.toUpperCase()] ?? CLASS_META.NEUTRAL;
            const effHealth = card.health ?? card.durability;

            return (
              <button
                key={card.cardId}
                type="button"
                onClick={() => setSelectedCard(card)}
                className="apple-card apple-card-hover group relative flex flex-col items-center overflow-hidden rounded-2xl p-2 text-left transition-transform duration-150 hover:-translate-y-0.5"
              >
                {/* Badges overlay */}
                <div className="pointer-events-none absolute left-2 top-2 z-10 flex flex-wrap gap-1">
                  {!card.collectible && (
                    <span className="rounded-md bg-purple-600/90 px-1.5 py-0.5 text-[10px] font-semibold text-white shadow-sm">
                      衍生
                    </span>
                  )}
                  {deckCount > 0 && (
                    <span className="rounded-md bg-[var(--accent)]/90 px-1.5 py-0.5 text-[10px] font-semibold text-white shadow-sm">
                      {deckCount}套在用
                    </span>
                  )}
                </div>

                {/* Card Render or Graceful Fallback */}
                <div className="flex aspect-[256/360] w-full items-center justify-center">
                  {!renderFailed ? (
                    <img
                      src={cardRenderUrl(card.cardId, locale, "256x")}
                      alt={card.name}
                      loading="lazy"
                      className="h-full w-full object-contain drop-shadow-md transition-transform duration-150 group-hover:scale-[1.03]"
                      onError={() =>
                        setFailedRenderIds((prev) => ({ ...prev, [card.cardId]: true }))
                      }
                    />
                  ) : (
                    <div className="flex h-full w-full flex-col justify-between rounded-xl border border-[var(--border-strong)] bg-[var(--bg-subtle)] p-2.5">
                      <div className="flex items-center justify-between">
                        <span className="flex h-6 w-6 items-center justify-center rounded-full bg-sky-500/20 font-mono text-xs font-bold text-sky-600 dark:text-sky-300">
                          {card.cost}
                        </span>
                        <span
                          className="h-2.5 w-2.5 rounded-full"
                          style={{ backgroundColor: rarityAccent(card.rarity) }}
                        />
                      </div>
                      <div className="space-y-1 text-center">
                        <div className="line-clamp-2 text-xs font-bold text-[var(--text-primary)]">
                          {card.name}
                        </div>
                        <div className="line-clamp-4 text-[10px] leading-snug text-[var(--text-secondary)]">
                          {card.text || CARD_TYPE_ZH[card.cardType] || ""}
                        </div>
                      </div>
                      <div className="flex items-center justify-between text-[11px] font-bold">
                        <span className="text-amber-600 dark:text-amber-400">
                          {card.attack != null ? card.attack : ""}
                        </span>
                        <span className="text-rose-600 dark:text-rose-400">
                          {effHealth != null ? effHealth : ""}
                        </span>
                      </div>
                    </div>
                  )}
                </div>

                {/* Compact Caption under card */}
                <div className="mt-1.5 w-full space-y-0.5 px-1">
                  <div className="flex items-center gap-1.5">
                    <span
                      className="h-2 w-2 shrink-0 rounded-full"
                      style={{ backgroundColor: clsMeta.color }}
                    />
                    <span className="truncate text-xs font-semibold text-[var(--text-primary)] group-hover:text-[var(--accent-text)]">
                      {card.name}
                    </span>
                  </div>
                  <div className="flex items-center justify-between text-[10px] text-[var(--text-tertiary)]">
                    <span className="truncate">{card.setNameZh}</span>
                    <span className="shrink-0">
                      {RARITY_ZH[card.rarity] ?? card.rarity}
                    </span>
                  </div>
                </div>
              </button>
            );
          })}
        </div>
      ) : (
        /* Compact List View */
        <div className="apple-card overflow-hidden rounded-2xl">
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-[var(--border)] bg-[var(--bg-subtle)]/70 text-[11px] font-semibold text-[var(--text-secondary)]">
                  <th className="w-12 px-3 py-2.5 text-center">费用</th>
                  <th className="min-w-[200px] px-3 py-2.5">卡牌名称</th>
                  <th className="w-24 px-3 py-2.5">职业</th>
                  <th className="w-20 px-3 py-2.5">类型</th>
                  <th className="w-20 px-3 py-2.5">身材</th>
                  <th className="w-28 px-3 py-2.5">系列</th>
                  <th className="min-w-[240px] px-3 py-2.5">效果描述</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border)]">
                {items.map((card) => {
                  const classesList = cardClassList(card.cardClass, card.classes);
                  const effHealth = card.health ?? card.durability;
                  const runesList = expandRuneTokens(card.runeCost);
                  const deckCount = deckUsageCountByDbf.get(card.dbfId) ?? 0;

                  return (
                    <tr
                      key={card.cardId}
                      onClick={() => setSelectedCard(card)}
                      className="cursor-pointer transition hover:bg-[var(--bg-hover)]"
                    >
                      <td className="px-3 py-2 text-center">
                        <span className="inline-flex h-6 w-6 items-center justify-center rounded-lg bg-sky-500/15 font-mono text-xs font-bold text-sky-600 dark:text-sky-300">
                          {card.cost}
                        </span>
                      </td>
                      <td className="px-3 py-2">
                        <div className="flex items-center gap-2.5">
                          <img
                            src={cardTileUrl(card.cardId)}
                            alt=""
                            loading="lazy"
                            className="h-7 w-12 shrink-0 rounded-md object-cover bg-[var(--bg-subtle)]"
                            onError={(e) => {
                              (e.currentTarget as HTMLImageElement).style.visibility = "hidden";
                            }}
                          />
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5">
                              <span
                                className="h-2 w-2 shrink-0 rounded-full"
                                style={{ backgroundColor: rarityAccent(card.rarity) }}
                                title={RARITY_ZH[card.rarity] ?? card.rarity}
                              />
                              <span className="truncate font-semibold text-[var(--text-primary)]">
                                {card.name}
                              </span>
                              {!card.collectible && (
                                <span className="rounded bg-purple-500/15 px-1 py-0.2 text-[10px] font-medium text-purple-600 dark:text-purple-300">
                                  衍生
                                </span>
                              )}
                              {deckCount > 0 && (
                                <span className="rounded bg-[var(--accent-soft)] px-1 py-0.2 text-[10px] font-medium text-[var(--accent-text)]">
                                  {deckCount}套
                                </span>
                              )}
                            </div>
                            {card.englishName && (
                              <div className="truncate text-[10px] text-[var(--text-tertiary)]">
                                {card.englishName}
                              </div>
                            )}
                          </div>
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        <div className="flex flex-wrap items-center gap-1">
                          {classesList.map((cls) => {
                            const meta = CLASS_META[cls] ?? CLASS_META.NEUTRAL;
                            return (
                              <span
                                key={cls}
                                className="inline-flex items-center gap-1 text-[11px] text-[var(--text-secondary)]"
                              >
                                <span
                                  className="h-2 w-2 rounded-full"
                                  style={{ backgroundColor: meta.color }}
                                />
                                {meta.zh}
                              </span>
                            );
                          })}
                        </div>
                      </td>
                      <td className="px-3 py-2 text-[11px] text-[var(--text-secondary)]">
                        <div>{CARD_TYPE_ZH[card.cardType] ?? card.cardType}</div>
                        {(card.races?.length || card.spellSchool) && (
                          <div className="text-[10px] text-[var(--text-tertiary)]">
                            {card.spellSchool
                              ? SPELL_SCHOOL_ZH[card.spellSchool] ?? card.spellSchool
                              : card.races?.map((r) => RACE_ZH[r] ?? r).join("/")}
                          </div>
                        )}
                      </td>
                      <td className="px-3 py-2 font-mono text-[11px] text-[var(--text-primary)]">
                        {card.attack != null || effHealth != null ? (
                          <span>
                            {card.attack ?? "-"} / {effHealth ?? "-"}
                          </span>
                        ) : card.armor ? (
                          <span>甲 {card.armor}</span>
                        ) : (
                          <span className="text-[var(--text-tertiary)]">—</span>
                        )}
                        {runesList.length > 0 && (
                          <div className="mt-0.5 flex items-center gap-0.5">
                            {runesList.map((r, idx) => (
                              <span
                                key={`${r.code}-${idx}`}
                                className={`h-2 w-2 rounded-full ${r.dot}`}
                                title={r.zh}
                              />
                            ))}
                          </div>
                        )}
                      </td>
                      <td className="px-3 py-2 text-[11px] text-[var(--text-secondary)]">
                        <div className="truncate max-w-[110px]" title={card.setNameZh}>
                          {card.setNameZh}
                        </div>
                      </td>
                      <td className="px-3 py-2 text-[11px] text-[var(--text-secondary)]">
                        <div className="line-clamp-2 max-w-md leading-relaxed">
                          {card.text || "—"}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* Pagination Footer */}
      {totalPages > 1 && (
        <div className="flex flex-wrap items-center justify-between gap-3 pt-1 text-xs">
          <div className="text-[var(--text-secondary)]">
            显示第 {(page - 1) * PAGE_SIZE + 1} –{" "}
            {Math.min(page * PAGE_SIZE, pageData?.total ?? 0)} 张，共 {pageData?.total ?? 0} 张
          </div>
          <div className="flex items-center gap-1">
            <button
              type="button"
              disabled={page <= 1}
              onClick={() => goToPage(page - 1)}
              className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 font-medium disabled:opacity-40"
            >
              <ChevronLeft className="h-3.5 w-3.5" />
              上一页
            </button>
            {buildPageNumbers(page, totalPages).map((token, idx) =>
              token === "ellipsis" ? (
                <span key={`el-${idx}`} className="px-1.5 text-[var(--text-tertiary)]">
                  …
                </span>
              ) : (
                <button
                  key={token}
                  type="button"
                  onClick={() => goToPage(token)}
                  className={`min-w-[32px] rounded-xl px-2 py-1.5 font-mono text-xs font-semibold transition ${
                    token === page
                      ? "apple-btn-primary"
                      : "apple-btn-secondary"
                  }`}
                >
                  {token}
                </button>
              )
            )}
            <button
              type="button"
              disabled={page >= totalPages}
              onClick={() => goToPage(page + 1)}
              className="apple-btn-secondary inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 font-medium disabled:opacity-40"
            >
              下一页
              <ChevronRight className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* Floating Back-to-Top Button */}
      {showBackToTop && !selectedCard && (
        <button
          type="button"
          onClick={scrollToTop}
          aria-label="返回顶部"
          title="返回顶部"
          className="fixed bottom-6 right-6 z-40 inline-flex items-center gap-1.5 rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)]/95 px-3.5 py-2 text-xs font-semibold text-[var(--text-primary)] shadow-lg backdrop-blur-md transition hover:-translate-y-0.5 hover:border-[var(--accent-border)] hover:text-[var(--accent-text)]"
        >
          <ArrowUp className="h-3.5 w-3.5" />
          返回顶部
        </button>
      )}

      {/* Card Detail Modal */}
      <CardDetailModal
        cardId={selectedCard?.cardId ?? null}
        initialItem={selectedCard}
        locale={locale}
        browseFormat={format}
        decks={decks}
        onClose={() => setSelectedCard(null)}
        onOpenDeck={onOpenDeck}
      />
    </div>
  );
};
