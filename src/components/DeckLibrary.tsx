import React, { useEffect, useMemo, useState } from "react";
import {
  BarChart3,
  Check,
  CheckCircle2,
  ClipboardPaste,
  Copy,
  Layers,
  Plus,
  Search,
  Sparkles,
  Star,
  Trash2,
} from "lucide-react";
import { api } from "../lib/tauri";
import { formatDeckRecord } from "../lib/deckRecord";
import { AppleSelect } from "./AppleSelect";
import {
  CLASS_META,
  cardRenderUrl,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type Deck,
  type DeckStatSummary,
  type DecodedDeckPreview,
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
  const [copiedDeckId, setCopiedDeckId] = useState<string | null>(null);
  const cardsReqSeqRef = React.useRef(0);

  useEffect(() => {
    setHoveredCard(null);
  }, [selectedId, decks]);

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

  return (
    <div className="space-y-5 lg:space-y-0 lg:flex lg:flex-col lg:gap-4 lg:flex-1 lg:min-h-0">
      {/* Clipboard auto-detected banner */}
      {clipboardPreview && (
        <div className="flex shrink-0 items-center justify-between gap-4 rounded-2xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-4 py-3">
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
              一键导入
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
      <div className="apple-card shrink-0 rounded-2xl p-4">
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
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-12 lg:flex-1 lg:min-h-0">
        {/* Left: Deck List */}
        <div className="lg:col-span-5 flex flex-col gap-2.5 lg:min-h-0">
          <div className="flex shrink-0 items-center justify-between px-1">
            <h3 className="text-xs font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
              已保存卡组 ({visibleDecks.length}/{decks.length})
            </h3>
          </div>
          {decks.length > 0 && (
            <div className="shrink-0 space-y-2">
              <label className="apple-input flex items-center gap-2 rounded-xl px-3 py-2 text-xs">
                <Search className="h-3.5 w-3.5 text-[var(--text-tertiary)]" />
                <input type="search" aria-label="搜索卡组" value={search} onChange={(e) => setSearch(e.target.value)}
                  placeholder="名称、职业或卡组代码" className="min-w-0 flex-1 bg-transparent outline-none" />
              </label>
              <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                <AppleSelect
                  aria-label="卡组模式"
                  value={format}
                  onChange={setFormat}
                  options={[
                    { value: "ALL", label: "全部模式" },
                    { value: "2", label: "标准" },
                    { value: "1", label: "狂野" },
                  ]}
                  className="rounded-lg px-2 py-1.5 text-[11px]"
                />
                <AppleSelect
                  aria-label="卡组排序"
                  value={sorting}
                  onChange={setSorting}
                  options={[
                    { value: "recent", label: "收藏优先 · 最近更新" },
                    { value: "games", label: "对局最多" },
                    { value: "name", label: "名称排序" },
                  ]}
                  className="rounded-lg px-2 py-1.5 text-[11px]"
                />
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
            <div className="space-y-2 lg:flex-1 lg:min-h-0 lg:overflow-y-auto lg:pr-1">
              {visibleDecks.map((d) => {
                const summary = statsById.get(d.id);
                const deckRecord = formatDeckRecord(summary);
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
                    <div className="mt-2 flex items-center justify-between gap-2 text-[11px] text-[var(--text-secondary)]">
                      {deckRecord ? (
                        <div
                          title={deckRecord.libraryTitle}
                          className="flex min-w-0 items-center gap-1.5 whitespace-nowrap text-[11px] font-mono leading-none tabular-nums"
                        >
                          <span className="inline-flex h-5 items-center rounded-full border border-[var(--border)] bg-[var(--bg-subtle)] px-2 font-semibold leading-none">
                            <span className="text-emerald-700 dark:text-emerald-300">
                              {deckRecord.wins}
                            </span>
                            <span className="text-[var(--text-tertiary)]">-</span>
                            <span className="text-rose-700 dark:text-rose-300">
                              {deckRecord.losses}
                            </span>
                            {deckRecord.ties > 0 && (
                              <>
                                <span className="text-[var(--text-tertiary)]">-</span>
                                <span className="text-[var(--text-secondary)]">
                                  {deckRecord.ties}
                                </span>
                              </>
                            )}
                          </span>
                          <span
                            className={`inline-flex h-5 items-center rounded-full border px-2 font-semibold leading-none ${
                              deckRecord.isWinning
                                ? "border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                                : "border-rose-500/25 bg-rose-500/12 text-rose-700 dark:text-rose-300"
                            }`}
                          >
                            {deckRecord.winRateText}
                          </span>
                        </div>
                      ) : (
                        <span className="text-[var(--text-tertiary)]">暂无战绩</span>
                      )}
                      <button
                        type="button"
                        className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap text-[var(--accent-text)] hover:underline"
                        onClick={(e) => { e.stopPropagation(); onAnalyze(d); }}
                      >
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
        <div className="apple-card lg:col-span-7 rounded-2xl p-4 lg:h-full lg:min-h-0 lg:flex lg:flex-col">
          {selectedDeck ? (
            <div className="flex flex-col gap-4 lg:min-h-0 lg:flex-1">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] pb-3 shrink-0">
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
                    className="apple-btn-secondary inline-flex w-[72px] items-center justify-center gap-1 whitespace-nowrap rounded-lg px-2 py-1 text-[11px] font-medium shrink-0"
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
              <div className="apple-subtle rounded-xl p-3 shrink-0">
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

              {/* Cards */}
              <div
                onScroll={() => setHoveredCard(null)}
                onMouseLeave={() => setHoveredCard(null)}
                className="grid grid-cols-1 gap-1.5 sm:grid-cols-2 auto-rows-max max-h-[340px] overflow-y-auto pr-1 content-start lg:flex-1 lg:min-h-0 lg:max-h-none"
              >
                {resolvedCards.map((c) => {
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
            <div className="flex h-full min-h-[260px] items-center justify-center text-xs text-[var(--text-tertiary)] lg:min-h-0 lg:flex-1">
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
