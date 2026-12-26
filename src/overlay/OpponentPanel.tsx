import { useCallback, useState } from "react";
import { Check, Copy } from "lucide-react";
import { api } from "../lib/tauri";
import { buildOpponentPanelMaxHeightCss } from "../lib/opponentPanelLayout";
import { CLASS_META, cardTileUrl, type AppSettings, type GameStateSnapshot } from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets, ORIGIN_META } from "./targets";
import { graveyardTotalCount, GraveyardView } from "./GraveyardView";

interface OpponentPanelProps extends OverlayTargets {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  settings: AppSettings | null;
  visible: boolean;
}

export function OpponentPanel({
  controls, state, settings, visible, registerTarget, registerInteractiveTarget, registerScrollContainer,
}: OpponentPanelProps) {
  const [copiedId, setCopiedId] = useState(false);
  const [opponentTab, setOpponentTab] = useState<"played" | "graveyard">("played");
  const showOppHandDetails = settings?.showOpponentHandDetails ?? true;
  const showGraveyardTab = settings?.showGraveyardTab ?? true;
  const showDeckOrder = settings?.showDeckOrder ?? true;
  const oppGyCount = graveyardTotalCount(state?.opponentGraveyard);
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

  if (!visible) return null;
  const panelMaxHeight = buildOpponentPanelMaxHeightCss(controls.scale);
  return (
    <DraggablePanel
      panelKey="opponentPanel"
      {...controls}
      title="对手追踪"
    >
      <div
        className="w-60 flex flex-col overflow-hidden rounded-2xl"
        style={{ maxHeight: panelMaxHeight }}
      >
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
                  className="relative flex items-center justify-between overflow-hidden rounded-lg border border-sky-400/25 bg-slate-900/75 px-2 py-[3px] text-[11px] transition hover:border-sky-300/55 hover:brightness-110"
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
                  className="relative flex items-center justify-between overflow-hidden rounded-xl border border-white/10 bg-slate-900/70 px-2 py-1 text-xs transition hover:border-rose-300/45 hover:brightness-110"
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
  );
}
