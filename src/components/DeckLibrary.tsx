import React, { useEffect, useMemo, useState } from "react";
import {
  CheckCircle2,
  ClipboardPaste,
  Layers,
  Plus,
  Sparkles,
  Trash2,
} from "lucide-react";
import { api } from "../lib/tauri";
import {
  CLASS_META,
  cardTileUrl,
  rarityAccent,
  type Deck,
  type DecodedDeckPreview,
  type ResolvedDeckCard,
} from "../types/tracker";

interface Props {
  decks: Deck[];
  activeDeckId?: string | null;
  clipboardPreview?: DecodedDeckPreview | null;
  onDismissClipboard: () => void;
  onDecksChanged: () => void;
  onActiveDeckChanged: () => void;
}

export const DeckLibrary: React.FC<Props> = ({
  decks,
  activeDeckId,
  clipboardPreview,
  onDismissClipboard,
  onDecksChanged,
  onActiveDeckChanged,
}) => {
  const [selectedId, setSelectedId] = useState<string | null>(decks[0]?.id ?? null);
  const [resolvedCards, setResolvedCards] = useState<ResolvedDeckCard[]>([]);
  const [rawCode, setRawCode] = useState("");
  const [customName, setCustomName] = useState("");
  const [preview, setPreview] = useState<DecodedDeckPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);

  useEffect(() => {
    if (!selectedId && decks.length > 0) {
      setSelectedId(decks[0].id);
    } else if (selectedId && !decks.some((d) => d.id === selectedId)) {
      setSelectedId(decks[0]?.id ?? null);
    }
  }, [decks, selectedId]);

  useEffect(() => {
    if (!selectedId) {
      setResolvedCards([]);
      return;
    }
    api
      .resolveDeckCards(selectedId)
      .then(setResolvedCards)
      .catch(() => setResolvedCards([]));
  }, [selectedId, decks]);

  const selectedDeck = useMemo(
    () => decks.find((d) => d.id === selectedId) ?? null,
    [decks, selectedId]
  );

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
      setSelectedId(created.id);
      await api.setActiveDeck(created.id);
      onDecksChanged();
      onActiveDeckChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setImporting(false);
    }
  };

  const handleDelete = async (id: string) => {
    await api.deleteDeck(id);
    onDecksChanged();
    onActiveDeckChanged();
  };

  const handleSetActive = async (id: string) => {
    await api.setActiveDeck(id);
    onActiveDeckChanged();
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
              已保存卡组 ({decks.length})
            </h3>
          </div>
          {decks.length === 0 ? (
            <div className="apple-card rounded-2xl border-dashed p-8 text-center text-xs text-[var(--text-tertiary)]">
              还没有保存的卡组，请在上方粘贴卡组代码导入
            </div>
          ) : (
            <div className="space-y-2">
              {decks.map((d) => {
                const cls = CLASS_META[d.heroClass] ?? CLASS_META.NEUTRAL;
                const isSelected = d.id === selectedId;
                const isActive = d.id === activeDeckId;
                return (
                  <div
                    key={d.id}
                    onClick={() => setSelectedId(d.id)}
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
                        {!isActive && (
                          <button
                            onClick={(e) => {
                              e.stopPropagation();
                              handleSetActive(d.id);
                            }}
                            className="apple-btn-secondary rounded-lg px-2.5 py-1 text-[11px] font-medium"
                          >
                            设为当前
                          </button>
                        )}
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            handleDelete(d.id);
                          }}
                          className="rounded-lg p-1.5 text-[var(--text-tertiary)] hover:bg-rose-500/12 hover:text-rose-500 transition"
                          title="删除卡组"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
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
              <div className="flex items-center justify-between border-b border-[var(--border)] pb-3">
                <div>
                  <h3 className="text-base font-bold text-[var(--text-primary)]">
                    {selectedDeck.name}
                  </h3>
                  <p className="text-xs text-[var(--text-secondary)]">
                    {CLASS_META[selectedDeck.heroClass]?.zh ?? selectedDeck.heroClass} ·{" "}
                    {selectedDeck.format === 2 ? "标准" : "狂野"} · 共{" "}
                    {resolvedCards.reduce((s, c) => s + c.count, 0)} 张
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <Layers className="h-4 w-4 text-[var(--text-tertiary)]" />
                  <code className="apple-subtle max-w-[180px] truncate rounded-lg px-2 py-1 text-[10px] text-[var(--text-secondary)]">
                    {selectedDeck.deckCode}
                  </code>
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

              {/* Cards */}
              <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2 max-h-[340px] overflow-y-auto pr-1">
                {resolvedCards.map((c) => (
                  <div
                    key={`${c.cardId}-${c.dbfId}`}
                    className="relative flex items-center justify-between overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] px-2.5 py-1.5"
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
                    <span
                      className={`relative ml-2 rounded-md border border-[var(--border)] bg-[var(--bg-elevated)]/90 px-1.5 py-0.5 text-[11px] font-bold backdrop-blur-xs ${
                        c.rarity === "LEGENDARY"
                          ? "text-amber-500"
                          : "text-[var(--text-primary)]"
                      }`}
                    >
                      {c.rarity === "LEGENDARY" ? "★" : `×${c.count}`}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          ) : (
            <div className="flex h-full min-h-[260px] items-center justify-center text-xs text-[var(--text-tertiary)]">
              选择左侧卡组查看法力曲线与卡牌明细
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
