import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  BarChart3,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Copy,
  Layers,
  Link2,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Star,
  Trash2,
  X,
} from "lucide-react";
import { api, events } from "../lib/tauri";
import {
  MULLIGAN_RANK_OPTIONS,
  formatGamesCount,
  formatImpact,
  formatMulliganScope,
  formatSyncAge,
  getMulliganRankLabel,
  getMulliganVerdict,
  impactTextClass,
  normalizeMulliganRank,
} from "../lib/mulligan";
import {
  CLASS_META,
  cardRenderUrl,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type Deck,
  type DeckStatSummary,
  type DecodedDeckPreview,
  type MulliganCardStat,
  type MulliganGuide,
  type MulliganRankBracket,
  type ResolvedDeckCard,
} from "../types/tracker";

const RARITY_ZH: Record<string, string> = {
  LEGENDARY: "传说",
  EPIC: "史诗",
  RARE: "稀有",
  COMMON: "普通",
  FREE: "免费",
};

const SPELL_SCHOOL_ZH: Record<string, string> = {
  FIRE: "火焰",
  FROST: "冰霜",
  ARCANE: "奥术",
  NATURE: "自然",
  SHADOW: "暗影",
  HOLY: "神圣",
  FEL: "邪能",
};

const RACE_ZH: Record<string, string> = {
  BEAST: "野兽",
  MURLOC: "鱼人",
  MECHANICAL: "机械",
  DRAGON: "龙",
  DEMON: "恶魔",
  ELEMENTAL: "元素",
  PIRATE: "海盗",
  TOTEM: "图腾",
  UNDEAD: "亡灵",
  NAGA: "纳迦",
  QUILBOAR: "野猪人",
  DRAENEI: "德莱尼",
  ALL: "全部",
};

interface Props {
  decks: Deck[];
  initialDeckId?: string | null;
  onInitialDeckConsumed?: () => void;
  settings: AppSettings | null;
  deckStats: DeckStatSummary[];
  onSettingsChanged: (s: AppSettings) => void;
  onAnalyze: (deck: Deck) => void;
  onOpenMeta?: () => void;
  activeDeckId?: string | null;
  inGame?: boolean;
  clipboardPreview?: DecodedDeckPreview | null;
  onDismissClipboard: () => void;
  onDecksChanged: () => void;
}

export const DeckLibrary: React.FC<Props> = ({
  decks,
  initialDeckId,
  onInitialDeckConsumed,
  settings,
  deckStats,
  onSettingsChanged,
  onAnalyze,
  onOpenMeta,
  activeDeckId,
  inGame = false,
  clipboardPreview,
  onDismissClipboard,
  onDecksChanged,
}) => {
  const [selected, setSelectedId] = useState<string | null>(initialDeckId ?? null);
  const [search, setSearch] = useState("");
  const [format, setFormat] = useState("ALL");
  const [onlyStars, setOnlyStars] = useState(false);

  useEffect(() => {
    if (!initialDeckId) return;
    setFormat("ALL");
    setOnlyStars(false);
    setSearch("");
    setSelectedId(initialDeckId);
    onInitialDeckConsumed?.();
  }, [initialDeckId, onInitialDeckConsumed]);
  const [sorting, setSorting] = useState("recent");
  const [busyDeck, setBusyDeck] = useState(false);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const favorites = useMemo(() => new Set(settings?.favoriteDeckIds), [settings?.favoriteDeckIds]);
  const statsById = useMemo(() => new Map(deckStats.map((s) => [s.deckId, s])), [deckStats]);
  const visibleDecks = useMemo(() => {
    const words = search.trim().toLowerCase().split(/\s+/);
    const games = (id: string) => {
      const s = statsById.get(id);
      return s ? s.wins + s.losses + s.ties : 0;
    };
    return decks.filter((d) => {
      if (onlyStars && !favorites.has(d.id)) return false;
      if (format !== "ALL" && d.format !== Number(format)) return false;
      const text = [d.name, d.heroClass, CLASS_META[d.heroClass]?.zh, d.deckCode].join(" ").toLowerCase();
      return words.every((word) => text.includes(word));
    }).sort((a, b) => {
      const starred = Number(favorites.has(b.id)) - Number(favorites.has(a.id));
      if (starred && sorting === "recent") return starred;
      if (sorting === "name") return a.name.localeCompare(b.name, "zh-CN");
      if (sorting === "games") return games(b.id) - games(a.id);
      return b.updatedAt - a.updatedAt;
    });
  }, [decks, favorites, format, onlyStars, search, sorting, statsById]);
  const selectedDeck = visibleDecks.find((d) => d.id === selected) ?? visibleDecks[0] ?? null;
  const selectedId = selectedDeck?.id ?? null;
  const resetFilters = () => { setFormat("ALL"); setOnlyStars(false); setSearch(""); };
  const toggleStar = async (id: string) => {
    const next = new Set(favorites);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setBusyDeck(true);
    setError(null);
    try {
      onSettingsChanged(await api.patchSettings({ favoriteDeckIds: [...next] }));
    } catch {
      setError("收藏保存失败，请重试");
    } finally {
      setBusyDeck(false);
    }
  };
  const [resolvedCards, setResolvedCards] = useState<ResolvedDeckCard[]>([]);
  const [rawCode, setRawCode] = useState("");
  const [customName, setCustomName] = useState("");
  const [preview, setPreview] = useState<DecodedDeckPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [hoveredCard, setHoveredCard] = useState<{
    card: ResolvedDeckCard;
    left: number;
    top: number;
  } | null>(null);
  const [failedRenderIds, setFailedRenderIds] = useState<Record<string, boolean>>({});
  const [mulliganGuides, setMulliganGuides] = useState<MulliganGuide[]>([]);
  const [mulliganRank, setMulliganRank] = useState<MulliganRankBracket>("diamond_to_legend");
  const [mulliganCoinTab, setMulliganCoinTab] = useState<"all" | "first" | "coin">("all");
  const [mulliganOppFilter, setMulliganOppFilter] = useState<string>("ALL");
  const [mulliganExpanded, setMulliganExpanded] = useState(false);
  const [syncingMulligan, setSyncingMulligan] = useState(false);
  const [mulliganNotice, setMulliganNotice] = useState<{
    tone: "info" | "error";
    text: string;
  } | null>(null);
  const [showLinkEditor, setShowLinkEditor] = useState(false);
  const [linkInput, setLinkInput] = useState("");
  const [linkingHsguru, setLinkingHsguru] = useState(false);
  const [copiedDeckId, setCopiedDeckId] = useState<string | null>(null);
  const mulliganReqSeqRef = React.useRef(0);
  const cardsReqSeqRef = React.useRef(0);

  const refreshMulliganGuides = useCallback(
    (deckId: string | null, rankOverride?: MulliganRankBracket) => {
      const seq = ++mulliganReqSeqRef.current;
      if (!deckId) {
        setMulliganGuides([]);
        return;
      }
      api
        .listDeckMulliganGuides(deckId, rankOverride ?? mulliganRank)
        .then((list) => {
          if (seq !== mulliganReqSeqRef.current) return;
          setMulliganGuides(list);
        })
        .catch(() => {
          if (seq !== mulliganReqSeqRef.current) return;
          setMulliganGuides([]);
        });
    },
    [mulliganRank]
  );

  useEffect(() => {
    api
      .getSettings()
      .then((s) => setMulliganRank(normalizeMulliganRank(s.mulliganRank)))
      .catch(() => {});
    const unlisten = events.onSettingsUpdated((s) => {
      setMulliganRank(normalizeMulliganRank(s.mulliganRank));
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    setHoveredCard(null);
  }, [selectedId, decks]);

  useEffect(() => {
    setMulliganGuides([]);
    setMulliganNotice(null);
    setShowLinkEditor(false);
    setMulliganOppFilter("ALL");
    refreshMulliganGuides(selectedId, mulliganRank);
  }, [selectedId, decks, mulliganRank, refreshMulliganGuides]);

  useEffect(() => {
    const unlisten = events.onMulliganGuideUpdated(() => {
      refreshMulliganGuides(selectedId, mulliganRank);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [selectedId, mulliganRank, refreshMulliganGuides]);

  const handleCardMouseEnter = (
    card: ResolvedDeckCard,
    e: React.MouseEvent<HTMLDivElement>
  ) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const popoverW = 248;
    const estH = 380;
    const gap = 12;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    // Prefer left side of the card row so it floats cleanly over the deck list without clipping right edge
    let left = rect.left - popoverW - gap;
    if (left < 12) {
      left = Math.min(rect.right + gap, vw - popoverW - 12);
    }
    const top = Math.max(12, Math.min(rect.top - 40, vh - estH - 12));
    setHoveredCard({ card, left, top });
  };

  useEffect(() => {
    setDeleteId(null);
  }, [search, format, onlyStars, sorting, inGame]);

  useEffect(() => {
    const seq = ++cardsReqSeqRef.current;
    setResolvedCards([]);
    if (!selectedId) return;
    api
      .resolveDeckCards(selectedId)
      .then((cards) => {
        if (seq !== cardsReqSeqRef.current) return;
        setResolvedCards(cards);
      })
      .catch(() => {
        if (seq !== cardsReqSeqRef.current) return;
        setResolvedCards([]);
      });
  }, [selectedId, decks]);

  const availableOppClasses = useMemo(() => {
    const set = new Set<string>(["ALL"]);
    for (const g of mulliganGuides) {
      if (g.opponentClass) set.add(g.opponentClass.toUpperCase());
    }
    return Array.from(set);
  }, [mulliganGuides]);

  const activeMulliganGuide = useMemo(() => {
    if (mulliganGuides.length === 0) return null;
    return (
      mulliganGuides.find(
        (g) => g.coinMode === mulliganCoinTab && g.opponentClass.toUpperCase() === mulliganOppFilter
      ) ?? null
    );
  }, [mulliganGuides, mulliganCoinTab, mulliganOppFilter]);

  // Keep coin tab synced to an available mode whenever opponent filter or cached guides change
  useEffect(() => {
    if (mulliganGuides.length === 0) return;
    const exactExists = mulliganGuides.some(
      (g) => g.coinMode === mulliganCoinTab && g.opponentClass.toUpperCase() === mulliganOppFilter
    );
    if (exactExists) return;
    const forOpp = mulliganGuides.filter(
      (g) => g.opponentClass.toUpperCase() === mulliganOppFilter
    );
    if (forOpp.length > 0) {
      const preferred =
        forOpp.find((g) => g.coinMode === "all") ??
        forOpp.find((g) => g.coinMode === "first") ??
        forOpp[0];
      if (preferred && (preferred.coinMode === "all" || preferred.coinMode === "first" || preferred.coinMode === "coin")) {
        setMulliganCoinTab(preferred.coinMode);
      }
    }
  }, [mulliganGuides, mulliganCoinTab, mulliganOppFilter]);

  const overallStatMap = useMemo(() => {
    const guide =
      mulliganGuides.find((g) => g.coinMode === "all" && g.opponentClass.toUpperCase() === "ALL") ??
      mulliganGuides[0];
    const byDbf = new Map<number, MulliganCardStat>();
    const byCardId = new Map<string, MulliganCardStat>();
    if (guide) {
      for (const c of guide.cards) {
        if (c.dbfId > 0) byDbf.set(c.dbfId, c);
        if (c.cardId) byCardId.set(c.cardId, c);
      }
    }
    return { byDbf, byCardId };
  }, [mulliganGuides]);

  const handleLinkHsguru = async () => {
    if (!selectedDeck || !linkInput.trim()) return;
    setLinkingHsguru(true);
    setMulliganNotice(null);
    try {
      const updated = await api.linkDeckHsguru(selectedDeck.id, linkInput.trim());
      setShowLinkEditor(false);
      setLinkInput("");
      const tag = updated.hsguruDeckId
        ? `ID ${updated.hsguruDeckId}`
        : updated.hsguruArchetype
          ? `原型 ${updated.hsguruArchetype}`
          : "已绑定";
      setMulliganNotice({
        tone: "info",
        text: `已关联驴子网（${tag}），点击「同步留牌」即可获取数据`,
      });
      onDecksChanged();
      refreshMulliganGuides(selectedDeck.id);
    } catch (e) {
      setMulliganNotice({ tone: "error", text: String(e) });
    } finally {
      setLinkingHsguru(false);
    }
  };

  const handleChangeMulliganRank = async (nextRank: MulliganRankBracket) => {
    setMulliganRank(nextRank);
    setMulliganNotice(null);
    try {
      await api.setMulliganRank(nextRank);
    } catch (e) {
      console.error("Failed to save mulligan rank:", e);
    }
    refreshMulliganGuides(selectedId, nextRank);
  };

  const handleSyncMulligan = async () => {
    if (!selectedDeck) return;
    setSyncingMulligan(true);
    setMulliganNotice(null);
    try {
      const synced = await api.syncDeckMulligan(selectedDeck.id, true, mulliganRank);
      const count = synced[0]?.cards.length ?? 0;
      const modes = synced
        .map((g) => (g.coinMode === "first" ? "先手" : g.coinMode === "coin" ? "后手" : "综合"))
        .join(" / ");
      setMulliganNotice({
        tone: "info",
        text: `同步成功（${getMulliganRankLabel(mulliganRank)}）：已缓存 ${count} 张卡牌（${modes}）`,
      });
      setMulliganExpanded(true);
      onDecksChanged();
      refreshMulliganGuides(selectedDeck.id, mulliganRank);
    } catch (e) {
      setMulliganNotice({ tone: "error", text: String(e) });
    } finally {
      setSyncingMulligan(false);
    }
  };

  const manaCurve = useMemo(() => {
    const buckets = [0, 0, 0, 0, 0, 0, 0, 0]; // 0,1,2,3,4,5,6,7+
    for (const c of resolvedCards) {
      const idx = Math.min(Math.max(c.cost, 0), 7);
      buckets[idx] += c.count;
    }
    const max = Math.max(...buckets, 1);
    return buckets.map((count, cost) => ({
      label: cost === 7 ? "7+" : `${cost}`,
      count,
      heightPct: Math.round((count / max) * 100),
    }));
  }, [resolvedCards]);

  const handlePreviewCode = async (text: string) => {
    setRawCode(text);
    setError(null);
    if (!text.trim()) {
      setPreview(null);
      return;
    }
    try {
      const p = await api.decodeDeckPreview(text);
      setPreview(p);
      if (!customName.trim()) {
        setCustomName(p.suggestedName);
      }
    } catch (e) {
      setPreview(null);
      setError(String(e));
    }
  };

  const handleImport = async (codeText?: string, nameOverride?: string) => {
    const src = codeText ?? rawCode;
    if (!src.trim()) return;
    setImporting(true);
    setError(null);
    try {
      const created = await api.importDeck(src, nameOverride ?? customName);
      setRawCode("");
      setCustomName("");
      setPreview(null);
      resetFilters();
      setSelectedId(created.id);
      if (!inGame) {
        await api.setActiveDeck(created.id);
      }
      onDecksChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setImporting(false);
    }
  };

  const handleDelete = async (id: string) => {
    setError(null);
    try {
      setBusyDeck(true);
      await api.deleteDeck(id);
      setDeleteId(null);
      onDecksChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyDeck(false);
    }
  };

  const handleSetActive = async (id: string) => {
    if (inGame) return;
    setError(null);
    try {
      await api.setActiveDeck(id);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="space-y-5">
      {/* Clipboard auto-detected banner */}
      {clipboardPreview && (
        <div className="flex items-center justify-between gap-4 rounded-2xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-4 py-3">
          <div className="flex items-center gap-3">
            <ClipboardPaste className="h-5 w-5 text-[var(--accent)] shrink-0" />
            <div>
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                检测到剪贴板卡组代码：{clipboardPreview.suggestedName}
              </div>
              <div className="text-xs text-[var(--text-secondary)]">
                {CLASS_META[clipboardPreview.heroClass]?.zh ?? clipboardPreview.heroClass} ·{" "}
                {clipboardPreview.format === 2 ? "标准" : "狂野"} · 共{" "}
                {clipboardPreview.totalCards} 张牌
              </div>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={async () => {
                await handleImport(clipboardPreview.deckCode, clipboardPreview.suggestedName);
                onDismissClipboard();
              }}
              className="apple-btn-primary rounded-xl px-3.5 py-1.5 text-xs font-semibold"
            >
              一键导入并启用
            </button>
            <button
              onClick={onDismissClipboard}
              className="apple-btn-secondary rounded-xl px-3 py-1.5 text-xs"
            >
              忽略
            </button>
          </div>
        </div>
      )}

      {/* Import Box */}
      <div className="apple-card rounded-2xl p-4">
        <div className="mb-3 flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
            <Plus className="h-4 w-4 text-[var(--accent)]" />
            导入炉石卡组代码（Deck String）
          </div>
          {preview && (
            <span className="rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-xs font-medium text-emerald-700 dark:text-emerald-300 border border-emerald-500/30">
              已识别：{CLASS_META[preview.heroClass]?.zh ?? preview.heroClass} ·{" "}
              {preview.totalCards} 张
            </span>
          )}
        </div>
        <div className="grid grid-cols-1 gap-3 md:grid-cols-12">
          <textarea
            value={rawCode}
            onChange={(e) => handlePreviewCode(e.target.value)}
            placeholder="直接粘贴炉石游戏内复制的卡组代码（支持带 ### 注释的多行文本或纯 AAE... 代码）"
            rows={2}
            className="apple-input md:col-span-7 rounded-xl px-3 py-2 text-xs"
          />
          <input
            value={customName}
            onChange={(e) => setCustomName(e.target.value)}
            placeholder="卡组名称（可选）"
            className="apple-input md:col-span-3 rounded-xl px-3 py-2 text-xs"
          />
          <button
            disabled={!preview || importing}
            onClick={() => handleImport()}
            className="apple-btn-primary md:col-span-2 flex items-center justify-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold shadow-sm disabled:opacity-40 disabled:cursor-not-allowed"
          >
            <Sparkles className="h-3.5 w-3.5" />
            导入卡组
          </button>
        </div>
        {error && <p className="mt-2 text-xs text-rose-600 dark:text-rose-400">{error}</p>}
      </div>

      {/* Main Split: Deck List + Selected Deck Detail */}
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-12">
        {/* Left: Deck List */}
        <div className="lg:col-span-5 space-y-2.5">
          <div className="flex items-center justify-between px-1">
            <h3 className="text-xs font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
              已保存卡组 ({visibleDecks.length}/{decks.length})
            </h3>
          </div>
          {decks.length > 0 && (
            <div className="space-y-2">
              <label className="apple-input flex items-center gap-2 rounded-xl px-3 py-2 text-xs">
                <Search className="h-3.5 w-3.5 text-[var(--text-tertiary)]" />
                <input type="search" aria-label="搜索卡组" value={search} onChange={(e) => setSearch(e.target.value)}
                  placeholder="名称、职业或卡组代码" className="min-w-0 flex-1 bg-transparent outline-none" />
              </label>
              <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                <select className="apple-input rounded-lg px-2 py-1.5" aria-label="卡组模式" value={format}
                  onChange={(e) => setFormat(e.target.value)}>
                  <option value="ALL">全部模式</option><option value="2">标准</option><option value="1">狂野</option>
                </select>
                <select className="apple-input rounded-lg px-2 py-1.5" aria-label="卡组排序" value={sorting}
                  onChange={(e) => setSorting(e.target.value)}>
                  <option value="recent">收藏优先 · 最近更新</option>
                  <option value="games">对局最多</option>
                  <option value="name">名称排序</option>
                </select>
                <button type="button" aria-pressed={onlyStars} onClick={() => setOnlyStars(!onlyStars)}
                  className={`inline-flex items-center gap-1 rounded-lg px-2 py-1.5 ${onlyStars ? "apple-btn-primary" : "apple-btn-secondary"}`}>
                  <Star className="h-3 w-3" /> 只看收藏
                </button>
              </div>
            </div>
          )}
          {decks.length === 0 ? (
            <div className="apple-card rounded-2xl border-dashed p-8 text-center text-xs text-[var(--text-tertiary)]">
              还没有保存的卡组，请在上方粘贴卡组代码导入
            </div>
          ) : !visibleDecks.length ? (
            <div className="apple-card rounded-xl p-5 text-center text-xs text-[var(--text-secondary)]">
              暂无匹配卡组
              <button className="ml-2 text-[var(--accent-text)]" onClick={resetFilters}>清空筛选</button>
            </div>
          ) : (
            <div className="space-y-2">
              {visibleDecks.map((d) => {
                const summary = statsById.get(d.id);
                const starred = favorites.has(d.id);
                const cls = CLASS_META[d.heroClass] ?? CLASS_META.NEUTRAL;
                const isSelected = d.id === selectedId;
                const isActive = d.id === activeDeckId;
                return (
                  <div
                    key={d.id}
                    onClick={() => { setSelectedId(d.id); setDeleteId(null); }}
                    className={`group cursor-pointer rounded-2xl border p-3.5 transition-all ${
                      isSelected
                        ? "border-[var(--accent)] bg-[var(--bg-elevated)] shadow-[var(--shadow-hover)] ring-1 ring-[var(--accent-border)]"
                        : "apple-card apple-card-hover"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2.5 min-w-0">
                        <span
                          className="h-8 w-1.5 rounded-full shrink-0"
                          style={{ backgroundColor: cls.color }}
                        />
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="truncate text-sm font-semibold text-[var(--text-primary)]">
                              {d.name}
                            </span>
                            {isActive && (
                              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-300 border border-emerald-500/30 shrink-0">
                                <CheckCircle2 className="h-3 w-3" /> 当前追踪
                              </span>
                            )}
                          </div>
                          <div className="mt-0.5 flex items-center gap-2 text-[11px] text-[var(--text-secondary)]">
                            <span>{cls.zh}</span>
                            <span>·</span>
                            <span>{d.format === 2 ? "标准模式" : "狂野模式"}</span>
                          </div>
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <button type="button" aria-pressed={starred} disabled={busyDeck || !settings}
                          title={starred ? "取消收藏卡组" : "收藏卡组"}
                          onClick={(e) => { e.stopPropagation(); void toggleStar(d.id); }}
                          className="rounded-lg p-1.5 text-[var(--text-tertiary)] hover:text-amber-500">
                          <Star className={`h-3.5 w-3.5 ${starred ? "fill-amber-400 text-amber-500" : ""}`} />
                        </button>
                        {!isActive && (
                          <button
                            disabled={inGame}
                            title={inGame ? "对局进行中不可切换追踪卡组" : "设为当前追踪卡组"}
                            onClick={(e) => {
                              e.stopPropagation();
                              handleSetActive(d.id);
                            }}
                            className="apple-btn-secondary rounded-lg px-2.5 py-1 text-[11px] font-medium disabled:opacity-40 disabled:cursor-not-allowed"
                          >
                            设为当前
                          </button>
                        )}
                        <button
                          disabled={busyDeck || (inGame && isActive)}
                          onClick={(e) => {
                            e.stopPropagation();
                            setDeleteId(deleteId === d.id ? null : d.id);
                          }}
                          className="rounded-lg p-1.5 text-[var(--text-tertiary)] hover:bg-rose-500/12 hover:text-rose-500 disabled:opacity-35 disabled:cursor-not-allowed transition"
                          title={inGame && isActive ? "对局中不可删除正在追踪的卡组" : "删除卡组"}
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                    <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--text-secondary)]">
                      <span>{summary ? `${summary.wins + summary.losses + summary.ties} 局 · 胜率 ${summary.winRate.toFixed(1)}%` : "暂无战绩"}</span>
                      <button type="button" className="inline-flex items-center gap-1 text-[var(--accent-text)] hover:underline"
                        onClick={(e) => { e.stopPropagation(); onAnalyze(d); }}>
                        <BarChart3 className="h-3 w-3" /> 对阵分析
                      </button>
                    </div>
                    {deleteId === d.id && (
                      <div className="mt-2 flex flex-wrap items-center gap-3 border-t border-[var(--border)] pt-2 text-[11px]"
                        onClick={(e) => e.stopPropagation()}>
                        <span className="flex-1 text-[var(--text-secondary)]">删除后保留历史对局，解除卡组关联。</span>
                        <button disabled={busyDeck} onClick={() => setDeleteId(null)}>取消</button>
                        <button disabled={busyDeck || (inGame && isActive)} onClick={() => handleDelete(d.id)}
                          className="font-semibold text-rose-500">确认删除</button>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Right: Mana Curve & Card List */}
        <div className="apple-card lg:col-span-7 rounded-2xl p-4">
          {selectedDeck ? (
            <div className="space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] pb-3">
                <div className="min-w-0">
                  <h3 className="break-all text-base font-bold text-[var(--text-primary)]">
                    {selectedDeck.name}
                  </h3>
                  <p className="text-xs text-[var(--text-secondary)]">
                    {CLASS_META[selectedDeck.heroClass]?.zh ?? selectedDeck.heroClass} ·{" "}
                    {selectedDeck.format === 2 ? "标准" : "狂野"} · 共{" "}
                    {resolvedCards.reduce((s, c) => s + c.count, 0)} 张
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <Layers className="h-4 w-4 text-[var(--text-tertiary)] shrink-0" />
                  <code className="apple-subtle max-w-[180px] truncate rounded-lg px-2 py-1 text-[10px] text-[var(--text-secondary)]">
                    {selectedDeck.deckCode}
                  </code>
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        await api.metaCopyDeck(selectedDeck.deckCode, selectedDeck.name);
                        setCopiedDeckId(selectedDeck.id);
                        window.setTimeout(() => {
                          setCopiedDeckId((cur) => (cur === selectedDeck.id ? null : cur));
                        }, 2000);
                      } catch (e) {
                        setError(String(e));
                      }
                    }}
                    title="复制卡组代码到剪贴板"
                    className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium shrink-0"
                  >
                    {copiedDeckId === selectedDeck.id ? (
                      <>
                        <Check className="h-3 w-3 text-emerald-500" />
                        已复制
                      </>
                    ) : (
                      <>
                        <Copy className="h-3 w-3" />
                        复制
                      </>
                    )}
                  </button>
                </div>
              </div>

              {/* Mana Curve */}
              <div className="apple-subtle rounded-xl p-3">
                <div className="mb-2 text-[11px] font-medium text-[var(--text-secondary)]">
                  法力曲线
                </div>
                <div className="grid grid-cols-8 gap-2 h-20 items-end">
                  {manaCurve.map((b) => (
                    <div
                      key={b.label}
                      className="flex flex-col items-center gap-1 h-full justify-end"
                    >
                      <span className="text-[10px] text-[var(--text-secondary)]">
                        {b.count || ""}
                      </span>
                      <div className="w-full flex-1 flex items-end">
                        <div
                          className="w-full rounded-t-md bg-[var(--accent)] opacity-85 transition-all"
                          style={{ height: `${Math.max(b.heightPct, b.count > 0 ? 12 : 4)}%` }}
                        />
                      </div>
                      <span className="text-[10px] font-semibold text-[var(--text-primary)]">
                        {b.label}
                      </span>
                    </div>
                  ))}
                </div>
              </div>

              {/* Mulligan Guide Sync & Table */}
              <div className="apple-subtle rounded-xl p-3 space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <BarChart3 className="h-3.5 w-3.5 text-[var(--accent)] shrink-0" />
                    <span className="text-xs font-semibold text-[var(--text-primary)]">
                      起手留牌数据（驴子网）
                    </span>
                    {selectedDeck.hsguruDeckId || selectedDeck.hsguruArchetype ? (
                      <span className="truncate rounded-full border border-[var(--border)] bg-[var(--bg-elevated)] px-2 py-0.5 text-[10px] font-medium text-[var(--text-secondary)]">
                        {selectedDeck.hsguruDeckId
                          ? `Deck #${selectedDeck.hsguruDeckId}`
                          : selectedDeck.hsguruArchetype}
                        {selectedDeck.hsguruDeckId && selectedDeck.hsguruArchetype
                          ? ` · ${selectedDeck.hsguruArchetype}`
                          : ""}
                      </span>
                    ) : (
                      <span className="text-[10px] text-[var(--text-tertiary)]">
                        未绑定（同步时将自动匹配热门卡组）
                      </span>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                    <select
                      value={mulliganRank}
                      onChange={(e) =>
                        handleChangeMulliganRank(normalizeMulliganRank(e.target.value))
                      }
                      title="留牌数据段位筛选"
                      className="apple-input rounded-lg px-2 py-1 text-[11px] font-medium"
                    >
                      {MULLIGAN_RANK_OPTIONS.map((opt) => (
                        <option key={opt.id} value={opt.id}>
                          {opt.label}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      onClick={() => {
                        setShowLinkEditor((v) => !v);
                        setLinkInput(
                          selectedDeck.hsguruDeckId || selectedDeck.hsguruArchetype || ""
                        );
                      }}
                      className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium"
                    >
                      <Link2 className="h-3 w-3" />
                      绑定ID
                    </button>
                    <button
                      type="button"
                      disabled={syncingMulligan}
                      onClick={handleSyncMulligan}
                      className="apple-btn-primary inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-semibold disabled:opacity-50"
                    >
                      <RefreshCw
                        className={`h-3 w-3 ${syncingMulligan ? "animate-spin" : ""}`}
                      />
                      {syncingMulligan ? "同步中..." : "同步留牌"}
                    </button>
                    {mulliganGuides.length > 0 && (
                      <button
                        type="button"
                        onClick={() => setMulliganExpanded((v) => !v)}
                        className="apple-btn-secondary inline-flex items-center gap-0.5 rounded-lg px-2 py-1 text-[11px] font-medium"
                      >
                        {mulliganExpanded ? (
                          <>
                            收起 <ChevronUp className="h-3 w-3" />
                          </>
                        ) : (
                          <>
                            留牌榜 <ChevronDown className="h-3 w-3" />
                          </>
                        )}
                      </button>
                    )}
                  </div>
                </div>

                {/* Cached status line */}
                {activeMulliganGuide ? (
                  <div className="flex flex-wrap items-center justify-between gap-2 text-[10px] text-[var(--text-secondary)]">
                    <span>
                      {getMulliganRankLabel(mulliganRank)} · 已缓存{" "}
                      {activeMulliganGuide.cards.length} 张牌 ·{" "}
                      {mulliganGuides
                        .filter((g) => g.opponentClass.toUpperCase() === "ALL")
                        .map((g) =>
                          g.coinMode === "first"
                            ? "先手"
                            : g.coinMode === "coin"
                              ? "后手"
                              : "综合"
                        )
                        .join("/") || "综合"}
                      {availableOppClasses.length > 1
                        ? ` + ${availableOppClasses.length - 1} 个职业对阵`
                        : ""}
                    </span>
                    <span>{formatSyncAge(activeMulliganGuide.fetchedAt)}</span>
                  </div>
                ) : (selectedDeck.hsguruDeckId || selectedDeck.hsguruArchetype) ? (
                  <div className="text-[10px] text-[var(--text-tertiary)]">
                    「{getMulliganRankLabel(mulliganRank)}」暂未缓存，点击「同步留牌」即可获取
                  </div>
                ) : null}

                {/* Inline HSGuru link editor */}
                {showLinkEditor && (
                  <div className="flex items-center gap-1.5 pt-0.5">
                    <input
                      value={linkInput}
                      onChange={(e) => setLinkInput(e.target.value)}
                      placeholder="输入驴子网数字 ID（如 43673340）、卡组链接或原型英文名"
                      className="apple-input flex-1 rounded-lg px-2.5 py-1.5 text-[11px]"
                    />
                    <button
                      type="button"
                      disabled={linkingHsguru || !linkInput.trim()}
                      onClick={handleLinkHsguru}
                      className="apple-btn-primary rounded-lg px-2.5 py-1.5 text-[11px] font-semibold disabled:opacity-40"
                    >
                      保存
                    </button>
                    <button
                      type="button"
                      onClick={() => setShowLinkEditor(false)}
                      className="apple-btn-secondary rounded-lg p-1.5"
                      title="取消"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                )}

                {/* Feedback / Error notice */}
                {mulliganNotice && (
                  <div
                    className={`flex items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-[11px] ${
                      mulliganNotice.tone === "error"
                        ? "border border-rose-500/30 bg-rose-500/10 text-rose-600 dark:text-rose-300"
                        : "border border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                    }`}
                  >
                    <span className="leading-snug flex-1">{mulliganNotice.text}</span>
                    {mulliganNotice.tone === "error" &&
                      onOpenMeta &&
                      (mulliganNotice.text.includes("Cloudflare") ||
                        mulliganNotice.text.includes("验证") ||
                        mulliganNotice.text.includes("环境卡组")) && (
                        <button
                          type="button"
                          onClick={onOpenMeta}
                          className="shrink-0 rounded-md border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 text-[11px] font-semibold text-amber-700 dark:text-amber-300 hover:bg-amber-500/25 transition"
                        >
                          前往环境卡组
                        </button>
                      )}
                    <button
                      type="button"
                      onClick={() => setMulliganNotice(null)}
                      className="shrink-0 opacity-70 hover:opacity-100"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  </div>
                )}

                {/* Expanded Mulligan Ranking Table */}
                {mulliganExpanded && mulliganGuides.length > 0 && (
                  <div className="space-y-2 border-t border-[var(--border)] pt-2.5">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="inline-flex rounded-lg border border-[var(--border)] bg-[var(--bg)] p-0.5 text-[11px]">
                        {(
                          [
                            { id: "all", label: "综合" },
                            { id: "first", label: "先手" },
                            { id: "coin", label: "后手" },
                          ] as const
                        ).map((tab) => {
                          const hasMode = mulliganGuides.some(
                            (g) =>
                              g.coinMode === tab.id &&
                              g.opponentClass.toUpperCase() === mulliganOppFilter
                          );
                          const active = mulliganCoinTab === tab.id;
                          return (
                            <button
                              key={tab.id}
                              type="button"
                              disabled={!hasMode && !active}
                              onClick={() => setMulliganCoinTab(tab.id)}
                              className={`rounded-md px-2.5 py-0.5 font-medium transition ${
                                active
                                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs font-semibold"
                                  : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] disabled:opacity-35"
                              }`}
                            >
                              {tab.label}
                            </button>
                          );
                        })}
                      </div>

                      {availableOppClasses.length > 1 && (
                        <select
                          value={mulliganOppFilter}
                          onChange={(e) => {
                            const nextOpp = e.target.value;
                            setMulliganOppFilter(nextOpp);
                            const forOpp = mulliganGuides.filter(
                              (g) => g.opponentClass.toUpperCase() === nextOpp
                            );
                            if (
                              forOpp.length > 0 &&
                              !forOpp.some((g) => g.coinMode === mulliganCoinTab)
                            ) {
                              const preferred =
                                forOpp.find((g) => g.coinMode === "all") ??
                                forOpp.find((g) => g.coinMode === "first") ??
                                forOpp[0];
                              if (
                                preferred &&
                                (preferred.coinMode === "all" ||
                                  preferred.coinMode === "first" ||
                                  preferred.coinMode === "coin")
                              ) {
                                setMulliganCoinTab(preferred.coinMode);
                              }
                            }
                          }}
                          className="apple-input rounded-lg px-2 py-1 text-[11px]"
                        >
                          {availableOppClasses.map((opp) => (
                            <option key={opp} value={opp}>
                              {opp === "ALL"
                                ? "对阵：全职业"
                                : `对阵：${CLASS_META[opp]?.zh ?? opp}`}
                            </option>
                          ))}
                        </select>
                      )}
                    </div>

                    {activeMulliganGuide ? (
                      <div className="space-y-1.5">
                        <div className="flex items-center justify-between text-[10px] text-[var(--text-tertiary)] px-0.5">
                          <span>
                            当前表格口径：{formatMulliganScope(activeMulliganGuide)}
                          </span>
                          <span>
                            {activeMulliganGuide.sourceKey.startsWith("arch:")
                              ? "原型汇总数据"
                              : "精确卡组数据"}
                          </span>
                        </div>
                        <div className="max-h-56 overflow-y-auto rounded-lg border border-[var(--border)] bg-[var(--bg-elevated)]">
                      <table className="w-full text-left text-[11px]">
                        <thead className="sticky top-0 bg-[var(--bg-subtle)] text-[10px] text-[var(--text-secondary)] border-b border-[var(--border)]">
                          <tr>
                            <th className="py-1.5 pl-2.5 pr-2 font-medium">卡牌</th>
                            <th className="py-1.5 px-2 font-medium">建议</th>
                            <th className="py-1.5 px-2 text-right font-medium">起手胜率影响</th>
                            <th className="py-1.5 px-2 text-right font-medium">主动留牌影响</th>
                            <th className="py-1.5 pl-2 pr-2.5 text-right font-medium">抽到胜率影响</th>
                          </tr>
                        </thead>
                        <tbody className="divide-y divide-[var(--border)]">
                          {activeMulliganGuide.cards.map((row) => {
                            const verdict = getMulliganVerdict(row);
                            return (
                              <tr
                                key={`${row.dbfId}-${row.cardId}`}
                                className="hover:bg-[var(--bg-hover)]/60"
                              >
                                <td className="py-1.5 pl-2.5 pr-2">
                                  <div className="flex items-center gap-1.5 min-w-0">
                                    <span className="flex h-4 w-4 shrink-0 items-center justify-center rounded bg-[var(--accent)] text-[10px] font-bold text-white">
                                      {row.cost}
                                    </span>
                                    <span className="truncate font-medium text-[var(--text-primary)] max-w-[140px]">
                                      {row.name}
                                    </span>
                                  </div>
                                </td>
                                <td className="py-1.5 px-2">
                                  <span
                                    className={`inline-block rounded-md px-1.5 py-0.5 text-[10px] font-semibold ${verdict.badgeClass}`}
                                  >
                                    {verdict.label}
                                  </span>
                                </td>
                                <td className="py-1.5 px-2 text-right font-mono">
                                  <div
                                    className={`font-semibold ${impactTextClass(row.mulliganImpact)}`}
                                  >
                                    {formatImpact(row.mulliganImpact)}
                                  </div>
                                  <div className="text-[9px] text-[var(--text-tertiary)]">
                                    {formatGamesCount(row.mulliganSamples)}
                                  </div>
                                </td>
                                <td className="py-1.5 px-2 text-right font-mono">
                                  <div
                                    className={`font-medium ${impactTextClass(row.keptImpact)}`}
                                  >
                                    {formatImpact(row.keptImpact)}
                                  </div>
                                  <div className="text-[9px] text-[var(--text-tertiary)]">
                                    {formatGamesCount(row.keptSamples)}
                                  </div>
                                </td>
                                <td
                                  className={`py-1.5 pl-2 pr-2.5 text-right font-mono ${impactTextClass(row.drawnImpact)}`}
                                >
                                  {formatImpact(row.drawnImpact)}
                                </td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                      </div>
                    ) : (
                      <div className="rounded-lg border border-dashed border-[var(--border)] bg-[var(--bg)] px-3 py-4 text-center text-[11px] text-[var(--text-tertiary)]">
                        当前筛选组合暂无缓存数据，请切换其他先后手/职业或重新同步。
                      </div>
                    )}
                  </div>
                )}
              </div>

              {/* Cards */}
              <div
                onScroll={() => setHoveredCard(null)}
                onMouseLeave={() => setHoveredCard(null)}
                className="grid grid-cols-1 gap-1.5 sm:grid-cols-2 max-h-[340px] overflow-y-auto pr-1"
              >
                {resolvedCards.map((c) => {
                  const mStat =
                    overallStatMap.byDbf.get(c.dbfId) ?? overallStatMap.byCardId.get(c.cardId);
                  return (
                    <div
                      key={`${c.cardId}-${c.dbfId}`}
                      onMouseEnter={(e) => handleCardMouseEnter(c, e)}
                      onMouseLeave={() =>
                        setHoveredCard((cur) => (cur?.card.cardId === c.cardId ? null : cur))
                      }
                      className="relative flex items-center justify-between overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] px-2.5 py-1.5 hover:border-[var(--accent-border)] transition-colors cursor-default"
                    >
                      <div
                        className="pointer-events-none absolute inset-y-0 right-0 w-3/5 opacity-30 dark:opacity-40 bg-cover bg-center"
                        style={{ backgroundImage: `url(${cardTileUrl(c.cardId)})` }}
                      />
                      <div className="card-row-fade pointer-events-none absolute inset-0" />
                      <div className="relative flex items-center gap-2 min-w-0">
                        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-[var(--accent)] text-xs font-bold text-white shadow-xs">
                          {c.cost}
                        </span>
                        <span
                          className="h-2 w-2 rounded-full shrink-0 ring-1 ring-black/10 dark:ring-white/15"
                          style={{ backgroundColor: rarityAccent(c.rarity) }}
                        />
                        <span className="truncate text-xs font-medium text-[var(--text-primary)]">
                          {c.name}
                        </span>
                      </div>
                      <div className="relative ml-2 flex items-center gap-1 shrink-0">
                        {mStat?.mulliganImpact != null && (
                          <span
                            title={`起手胜率影响 ${formatImpact(mStat.mulliganImpact)}（${formatGamesCount(mStat.mulliganSamples)}）`}
                            className={`rounded-md border border-[var(--border)] bg-[var(--bg-elevated)]/90 px-1 py-0.5 font-mono text-[10px] font-semibold backdrop-blur-xs ${impactTextClass(mStat.mulliganImpact)}`}
                          >
                            {formatImpact(mStat.mulliganImpact)}
                          </span>
                        )}
                        <span
                          className={`rounded-md border border-[var(--border)] bg-[var(--bg-elevated)]/90 px-1.5 py-0.5 text-[11px] font-bold backdrop-blur-xs ${
                            c.rarity === "LEGENDARY"
                              ? "text-amber-500"
                              : "text-[var(--text-primary)]"
                          }`}
                        >
                          {c.rarity === "LEGENDARY" ? "★" : `×${c.count}`}
                        </span>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          ) : (
            <div className="flex h-full min-h-[260px] items-center justify-center text-xs text-[var(--text-tertiary)]">
              选择左侧卡组查看法力曲线与卡牌明细
            </div>
          )}
        </div>
      </div>

      {/* Card Detail Hover Popover */}
      {hoveredCard && (() => {
        const { card, left, top } = hoveredCard;
        const clsMeta = CLASS_META[card.cardClass?.toUpperCase()] ?? CLASS_META.NEUTRAL;
        const rarityLabel = RARITY_ZH[card.rarity?.toUpperCase()] ?? card.rarity ?? "";
        const schoolLabel = card.spellSchool
          ? SPELL_SCHOOL_ZH[card.spellSchool.toUpperCase()] ?? card.spellSchool
          : null;
        const raceLabels = (card.races ?? [])
          .map((r) => RACE_ZH[r.toUpperCase()] ?? r)
          .filter(Boolean);
        const showRender =
          Boolean(card.cardId) &&
          !card.cardId.startsWith("DBF_") &&
          !failedRenderIds[card.cardId];

        return (
          <div
            className="pointer-events-none fixed z-50 w-[248px] rounded-2xl border border-[var(--border-strong)] bg-[var(--bg-elevated)]/95 p-3 shadow-2xl backdrop-blur-md space-y-2"
            style={{ left, top }}
          >
            {showRender && (
              <div className="flex justify-center -mt-2 -mb-1">
                <img
                  src={cardRenderUrl(card.cardId)}
                  alt={card.name}
                  className="h-[236px] w-auto object-contain drop-shadow-lg"
                  onError={() =>
                    setFailedRenderIds((prev) => ({ ...prev, [card.cardId]: true }))
                  }
                />
              </div>
            )}

            <div
              className={
                showRender ? "space-y-1.5 border-t border-[var(--border)] pt-2" : "space-y-1.5"
              }
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 min-w-0">
                  <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-[var(--accent)] text-[11px] font-bold text-white">
                    {card.cost}
                  </span>
                  <span className="truncate text-xs font-bold text-[var(--text-primary)]">
                    {card.name}
                  </span>
                </div>
                {rarityLabel && (
                  <span
                    className="shrink-0 text-[10px] font-semibold"
                    style={{ color: rarityAccent(card.rarity) }}
                  >
                    {rarityLabel}
                  </span>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                <span
                  className="rounded-md border border-[var(--border)] bg-[var(--bg-subtle)] px-1.5 py-0.5 font-medium"
                  style={{ color: clsMeta.color }}
                >
                  {clsMeta.zh}
                </span>
                {card.attack != null && card.health != null && (
                  <span className="rounded-md border border-[var(--border)] bg-[var(--bg-subtle)] px-1.5 py-0.5 font-mono font-semibold text-[var(--text-primary)]">
                    {card.attack} 攻 / {card.health} 血
                  </span>
                )}
                {schoolLabel && (
                  <span className="rounded-md bg-purple-500/12 px-1.5 py-0.5 font-medium text-purple-600 dark:text-purple-300">
                    {schoolLabel}
                  </span>
                )}
                {raceLabels.map((race) => (
                  <span
                    key={race}
                    className="rounded-md bg-amber-500/12 px-1.5 py-0.5 font-medium text-amber-700 dark:text-amber-300"
                  >
                    {race}
                  </span>
                ))}
              </div>

              {card.text && (
                <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]">
                  {card.text}
                </p>
              )}
            </div>
          </div>
        );
      })()}
    </div>
  );
};
