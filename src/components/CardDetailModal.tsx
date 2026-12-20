import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowUpRight,
  Check,
  Compass,
  Copy,
  Layers,
  Palette,
  Shield,
  Sparkles,
  Swords,
  X,
} from "lucide-react";
import { api } from "../lib/tauri";
import {
  CARD_TYPE_ZH,
  MECHANIC_ZH,
  RACE_ZH,
  RARITY_ZH,
  SPELL_SCHOOL_ZH,
  cardClassList,
  expandRuneTokens,
  findDecksUsingCard,
} from "../lib/cardMetadata";
import {
  CLASS_META,
  cardRenderUrl,
  cardTileUrl,
  rarityAccent,
  type CardBrowserFormat,
  type CardBrowserItem,
  type CardDetailResult,
  type Deck,
} from "../types/tracker";

interface Props {
  cardId: string | null;
  initialItem?: CardBrowserItem | null;
  locale: string;
  browseFormat: CardBrowserFormat;
  decks: Deck[];
  onClose: () => void;
  onOpenDeck: (deckId: string) => void;
}

export const CardDetailModal: React.FC<Props> = ({
  cardId,
  initialItem,
  locale,
  browseFormat,
  decks,
  onClose,
  onOpenDeck,
}) => {
  const [activeCardId, setActiveCardId] = useState<string | null>(cardId);
  const [history, setHistory] = useState<string[]>([]);
  const [detail, setDetail] = useState<CardDetailResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [artStage, setArtStage] = useState<"512x" | "256x" | "fallback">("512x");
  const [copiedName, setCopiedName] = useState(false);
  const reqSeqRef = useRef(0);

  useEffect(() => {
    setActiveCardId(cardId);
    setHistory([]);
  }, [cardId]);

  useEffect(() => {
    if (!activeCardId) {
      setDetail(null);
      return;
    }
    const seq = ++reqSeqRef.current;
    setLoading(true);
    setError(null);
    setArtStage("512x");
    setCopiedName(false);

    api
      .getCardDetail(activeCardId, browseFormat)
      .then((res) => {
        if (seq !== reqSeqRef.current) return;
        setDetail(res);
      })
      .catch((err) => {
        if (seq !== reqSeqRef.current) return;
        setError(String(err));
      })
      .finally(() => {
        if (seq === reqSeqRef.current) {
          setLoading(false);
        }
      });
  }, [activeCardId, browseFormat]);

  useEffect(() => {
    if (!activeCardId) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeCardId, onClose]);

  const card = detail?.card ?? (activeCardId === initialItem?.cardId ? initialItem : null);

  const usedInDecks = useMemo(
    () => (card ? findDecksUsingCard(decks, card.dbfId) : []),
    [decks, card]
  );

  const keywords = useMemo(() => {
    if (!card) return [];
    const seen = new Set<string>();
    const out: string[] = [];
    for (const raw of [...(card.mechanics ?? []), ...(card.referencedTags ?? [])]) {
      const code = raw.toUpperCase();
      const label = MECHANIC_ZH[code];
      if (label && !seen.has(label)) {
        seen.add(label);
        out.push(label);
      }
    }
    return out;
  }, [card]);

  if (!activeCardId) return null;

  const navigateToCard = (nextCardId: string) => {
    if (!nextCardId || nextCardId === activeCardId) return;
    setHistory((prev) => [...prev, activeCardId]);
    setActiveCardId(nextCardId);
  };

  const navigateBack = () => {
    setHistory((prev) => {
      if (prev.length === 0) return prev;
      const next = prev[prev.length - 1];
      setActiveCardId(next);
      return prev.slice(0, -1);
    });
  };

  const handleCopyName = async () => {
    if (!card) return;
    try {
      await api.copyToClipboard(card.name);
      setCopiedName(true);
      setTimeout(() => setCopiedName(false), 1600);
    } catch {
      // Ignore clipboard failures
    }
  };

  const classes = card ? cardClassList(card.cardClass, card.classes) : [];
  const runes = expandRuneTokens(card?.runeCost);
  const effHealth = card?.health ?? card?.durability ?? null;
  const isWeaponOrLoc =
    card?.cardType === "WEAPON" || card?.cardType === "LOCATION";

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label={card ? `卡牌详情：${card.name}` : "卡牌详情"}
      onClick={onClose}
    >
      <div
        className="apple-card flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-[var(--border)] px-5 py-3.5">
          <div className="flex min-w-0 items-center gap-2.5">
            {history.length > 0 && (
              <button
                type="button"
                onClick={navigateBack}
                className="apple-btn-secondary flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium"
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                返回上一张
              </button>
            )}
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <h2 className="truncate text-base font-bold text-[var(--text-primary)]">
                  {card?.name ?? "加载中..."}
                </h2>
                {card && (
                  <button
                    type="button"
                    onClick={() => void handleCopyName()}
                    title="复制卡牌名称"
                    className="inline-flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--bg-subtle)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition"
                  >
                    {copiedName ? (
                      <>
                        <Check className="h-3 w-3 text-emerald-500" />
                        已复制
                      </>
                    ) : (
                      <>
                        <Copy className="h-3 w-3" />
                        复制卡名
                      </>
                    )}
                  </button>
                )}
              </div>
              {card?.englishName && (
                <div className="truncate text-xs text-[var(--text-tertiary)]">
                  {card.englishName} · <span className="font-mono text-[11px]">{card.cardId}</span>
                </div>
              )}
              {card && !card.englishName && (
                <div className="truncate font-mono text-[11px] text-[var(--text-tertiary)]">
                  {card.cardId}
                </div>
              )}
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label="关闭详情"
            className="rounded-xl p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] transition"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5">
          {error && (
            <div className="mb-4 rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-600 dark:text-rose-300">
              加载卡牌详情失败：{error}
            </div>
          )}

          {card && (
            <div className="grid grid-cols-1 gap-6 md:grid-cols-[260px_minmax(0,1fr)]">
              {/* Left: High-res Card Art */}
              <div className="flex flex-col items-center gap-3">
                <div className="relative flex w-full max-w-[260px] items-center justify-center rounded-2xl bg-[var(--bg-subtle)]/60 p-3 border border-[var(--border)]">
                  {artStage !== "fallback" ? (
                    <img
                      key={`${card.cardId}-${artStage}`}
                      src={cardRenderUrl(card.cardId, locale, artStage)}
                      alt={card.name}
                      className="h-auto w-full object-contain drop-shadow-xl select-none"
                      onError={() => {
                        setArtStage((prev) => (prev === "512x" ? "256x" : "fallback"));
                      }}
                    />
                  ) : (
                    <div className="flex aspect-[3/4.2] w-full flex-col justify-between rounded-xl border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-4">
                      <div className="flex items-center justify-between">
                        <span className="flex h-8 w-8 items-center justify-center rounded-full bg-sky-500/20 text-sm font-bold text-sky-600 dark:text-sky-300">
                          {card.cost}
                        </span>
                        <span
                          className="h-3 w-3 rounded-full"
                          style={{ backgroundColor: rarityAccent(card.rarity) }}
                        />
                      </div>
                      <div className="space-y-2 text-center">
                        <div className="text-sm font-bold text-[var(--text-primary)]">
                          {card.name}
                        </div>
                        <div className="text-xs leading-relaxed text-[var(--text-secondary)]">
                          {card.text || "（无卡牌描述）"}
                        </div>
                      </div>
                      <div className="flex items-center justify-between text-xs font-bold">
                        <span className="text-amber-600 dark:text-amber-400">
                          {card.attack != null ? `攻 ${card.attack}` : ""}
                        </span>
                        <span className="text-rose-600 dark:text-rose-400">
                          {effHealth != null ? `${isWeaponOrLoc ? "耐" : "血"} ${effHealth}` : ""}
                        </span>
                      </div>
                    </div>
                  )}
                </div>

                {/* Quick stat summary under art */}
                <div className="flex flex-wrap items-center justify-center gap-1.5 text-[11px]">
                  <span
                    className={`rounded-full border px-2.5 py-0.5 font-semibold ${
                      card.isStandard
                        ? "border-sky-500/30 bg-sky-500/15 text-sky-700 dark:text-sky-300"
                        : "border-amber-500/30 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                    }`}
                  >
                    {card.isStandard ? "标准模式" : "狂野模式"}
                  </span>
                  {!card.collectible && (
                    <span className="rounded-full border border-purple-500/30 bg-purple-500/15 px-2.5 py-0.5 font-semibold text-purple-700 dark:text-purple-300">
                      衍生 / 不可收集
                    </span>
                  )}
                  <span className="rounded-full border border-[var(--border)] bg-[var(--bg-subtle)] px-2.5 py-0.5 font-medium text-[var(--text-secondary)]">
                    {card.setNameZh}
                  </span>
                </div>
              </div>

              {/* Right: Metadata, Description, Flavor, Related, Discover, Decks */}
              <div className="min-w-0 space-y-5">
                {/* Core Attributes */}
                <div className="space-y-3">
                  <div className="flex flex-wrap items-center gap-2 text-xs">
                    {classes.map((cls) => {
                      const meta = CLASS_META[cls] ?? CLASS_META.NEUTRAL;
                      return (
                        <span
                          key={cls}
                          className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 font-semibold ${meta.bg}`}
                        >
                          <span
                            className="h-2 w-2 rounded-full"
                            style={{ backgroundColor: meta.color }}
                          />
                          {meta.zh}
                        </span>
                      );
                    })}
                    <span className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border)] bg-[var(--bg-subtle)] px-2.5 py-1 font-medium text-[var(--text-primary)]">
                      <span
                        className="h-2 w-2 rounded-full"
                        style={{ backgroundColor: rarityAccent(card.rarity) }}
                      />
                      {RARITY_ZH[card.rarity] ?? card.rarity}
                    </span>
                    <span className="rounded-lg border border-[var(--border)] bg-[var(--bg-subtle)] px-2.5 py-1 font-medium text-[var(--text-secondary)]">
                      {CARD_TYPE_ZH[card.cardType] ?? card.cardType}
                    </span>
                    {card.spellSchool && (
                      <span className="rounded-lg border border-indigo-500/30 bg-indigo-500/12 px-2.5 py-1 font-medium text-indigo-700 dark:text-indigo-300">
                        {SPELL_SCHOOL_ZH[card.spellSchool] ?? card.spellSchool}法术
                      </span>
                    )}
                    {card.races?.map((race) => (
                      <span
                        key={race}
                        className="rounded-lg border border-teal-500/30 bg-teal-500/12 px-2.5 py-1 font-medium text-teal-700 dark:text-teal-300"
                      >
                        {RACE_ZH[race] ?? race}
                      </span>
                    ))}
                  </div>

                  {/* Numeric Stats & DK Runes */}
                  <div className="flex flex-wrap items-center gap-2 text-xs">
                    <span className="inline-flex items-center gap-1.5 rounded-xl bg-sky-500/12 px-3 py-1.5 font-semibold text-sky-700 dark:text-sky-300">
                      法力值 {card.cost}
                    </span>
                    {card.attack != null && (
                      <span className="inline-flex items-center gap-1 rounded-xl bg-amber-500/12 px-3 py-1.5 font-semibold text-amber-700 dark:text-amber-300">
                        <Swords className="h-3.5 w-3.5" />
                        攻击 {card.attack}
                      </span>
                    )}
                    {effHealth != null && (
                      <span className="inline-flex items-center gap-1 rounded-xl bg-rose-500/12 px-3 py-1.5 font-semibold text-rose-700 dark:text-rose-300">
                        {isWeaponOrLoc ? "耐久" : "生命"} {effHealth}
                      </span>
                    )}
                    {card.armor != null && card.armor > 0 && (
                      <span className="inline-flex items-center gap-1 rounded-xl bg-zinc-500/15 px-3 py-1.5 font-semibold text-[var(--text-primary)]">
                        <Shield className="h-3.5 w-3.5" />
                        护甲 {card.armor}
                      </span>
                    )}
                    {runes.length > 0 && (
                      <span className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] px-3 py-1.5 font-medium text-[var(--text-primary)]">
                        <span>符文</span>
                        <span className="flex items-center gap-1">
                          {runes.map((r, i) => (
                            <span
                              key={`${r.code}-${i}`}
                              title={r.zh}
                              className={`h-2.5 w-2.5 rounded-full ${r.dot}`}
                            />
                          ))}
                        </span>
                      </span>
                    )}
                  </div>

                  {/* Card Text */}
                  <div className="rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)]/70 p-3.5 text-sm leading-relaxed text-[var(--text-primary)]">
                    {card.text || (
                      <span className="text-[var(--text-tertiary)]">（该卡牌没有效果描述）</span>
                    )}
                  </div>

                  {/* Keywords */}
                  {keywords.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1.5">
                      {keywords.map((kw) => (
                        <span
                          key={kw}
                          className="rounded-md border border-[var(--border)] bg-[var(--bg-elevated)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)]"
                        >
                          {kw}
                        </span>
                      ))}
                    </div>
                  )}

                  {/* Flavor & Artist */}
                  {(card.flavor || card.artist) && (
                    <div className="space-y-1.5 rounded-xl border border-dashed border-[var(--border-strong)] px-3.5 py-2.5 text-xs text-[var(--text-secondary)]">
                      {card.flavor && <p className="italic leading-relaxed">“{card.flavor}”</p>}
                      {card.artist && (
                        <div className="flex items-center gap-1.5 text-[11px] text-[var(--text-tertiary)]">
                          <Palette className="h-3 w-3" />
                          画师：{card.artist}
                        </div>
                      )}
                    </div>
                  )}
                </div>

                {/* My Decks Using This Card */}
                <section className="space-y-2">
                  <div className="flex items-center gap-1.5 text-xs font-semibold text-[var(--text-primary)]">
                    <Layers className="h-3.5 w-3.5 text-[var(--accent)]" />
                    我的卡组引用（{usedInDecks.length}）
                  </div>
                  {usedInDecks.length === 0 ? (
                    <div className="rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)]/50 px-3 py-2 text-xs text-[var(--text-tertiary)]">
                      当前卡组库中暂无套牌携带此卡牌
                    </div>
                  ) : (
                    <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                      {usedInDecks.map(({ deck, count, inSideboard }) => {
                        const clsMeta = CLASS_META[deck.heroClass] ?? CLASS_META.NEUTRAL;
                        return (
                          <button
                            key={deck.id}
                            type="button"
                            onClick={() => {
                              onOpenDeck(deck.id);
                              onClose();
                            }}
                            className="flex items-center justify-between gap-2 rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] px-3 py-2 text-left text-xs hover:border-[var(--accent-border)] hover:bg-[var(--accent-soft)]/50 transition"
                          >
                            <div className="flex min-w-0 items-center gap-2">
                              <span
                                className="h-2.5 w-2.5 shrink-0 rounded-full"
                                style={{ backgroundColor: clsMeta.color }}
                              />
                              <div className="min-w-0">
                                <div className="truncate font-semibold text-[var(--text-primary)]">
                                  {deck.name}
                                </div>
                                <div className="text-[11px] text-[var(--text-tertiary)]">
                                  {clsMeta.zh} · {deck.format === 2 ? "标准" : "狂野"}
                                  {inSideboard ? " · 含备牌" : ""}
                                </div>
                              </div>
                            </div>
                            <div className="flex shrink-0 items-center gap-1.5">
                              <span className="rounded-md bg-[var(--bg-subtle)] px-1.5 py-0.5 font-mono text-[11px] font-semibold text-[var(--text-primary)]">
                                ×{count}
                              </span>
                              <ArrowUpRight className="h-3.5 w-3.5 text-[var(--text-tertiary)]" />
                            </div>
                          </button>
                        );
                      })}
                    </div>
                  )}
                </section>

                {/* Related / Token Cards */}
                {detail && detail.relatedCards.length > 0 && (
                  <section className="space-y-2">
                    <div className="flex items-center gap-1.5 text-xs font-semibold text-[var(--text-primary)]">
                      <Sparkles className="h-3.5 w-3.5 text-amber-500" />
                      关联衍生牌（{detail.relatedCards.length}）
                    </div>
                    <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                      {detail.relatedCards.map((rel) => (
                        <button
                          key={rel.cardId}
                          type="button"
                          onClick={() => navigateToCard(rel.cardId)}
                          className="group relative flex items-center gap-2.5 overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] px-2.5 py-2 text-left hover:border-[var(--accent-border)] transition"
                        >
                          <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-sky-500/15 font-mono text-xs font-bold text-sky-600 dark:text-sky-300">
                            {rel.cost}
                          </span>
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-xs font-semibold text-[var(--text-primary)] group-hover:text-[var(--accent-text)]">
                              {rel.name}
                            </div>
                            <div className="truncate text-[11px] text-[var(--text-tertiary)]">
                              {CARD_TYPE_ZH[rel.cardType] ?? rel.cardType}
                              {rel.attack != null && (rel.health ?? rel.durability) != null
                                ? ` · ${rel.attack}/${rel.health ?? rel.durability}`
                                : ""}
                            </div>
                          </div>
                          <img
                            src={cardTileUrl(rel.cardId)}
                            alt=""
                            loading="lazy"
                            className="h-9 w-16 shrink-0 rounded-lg object-cover opacity-80 group-hover:opacity-100"
                            onError={(e) => {
                              (e.currentTarget as HTMLImageElement).style.display = "none";
                            }}
                          />
                        </button>
                      ))}
                    </div>
                  </section>
                )}

                {/* Discover Pool Preview */}
                {detail?.discoverPool && detail.discoverPool.candidates.length > 0 && (
                  <section className="space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <div className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)]">
                        <Compass className="h-3.5 w-3.5 text-emerald-500" />
                        发现池预览 · {detail.discoverPool.ruleLabel}
                      </div>
                      <span className="text-[11px] text-[var(--text-tertiary)]">
                        共 {detail.discoverPool.totalCount} 张 · 单张命中率{" "}
                        {detail.discoverPool.hitRatePercent.toFixed(1)}%
                      </span>
                    </div>
                    <div className="flex max-h-44 flex-wrap gap-1.5 overflow-y-auto rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)]/50 p-2.5">
                      {detail.discoverPool.candidates.map((cand) => (
                        <button
                          key={cand.cardId}
                          type="button"
                          onClick={() => navigateToCard(cand.cardId)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border)] bg-[var(--bg-elevated)] px-2 py-1 text-[11px] hover:border-[var(--accent-border)] hover:text-[var(--accent-text)] transition"
                        >
                          <span className="font-mono font-bold text-sky-600 dark:text-sky-400">
                            {cand.cost}
                          </span>
                          <span
                            className="h-1.5 w-1.5 rounded-full"
                            style={{ backgroundColor: rarityAccent(cand.rarity) }}
                          />
                          <span className="font-medium text-[var(--text-primary)]">
                            {cand.name}
                          </span>
                        </button>
                      ))}
                    </div>
                  </section>
                )}

                {loading && !detail && (
                  <div className="py-4 text-center text-xs text-[var(--text-tertiary)]">
                    正在加载关联衍生牌与发现池...
                  </div>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
