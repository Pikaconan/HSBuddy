import React, { useMemo, useState } from "react";
import { AlertTriangle, Layers, Sparkles } from "lucide-react";
import {
  CLASS_META,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type GameStateSnapshot,
  type SideboardGroup,
} from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets } from "./targets";
import { graveyardTotalCount, GraveyardView } from "./GraveyardView";

interface PlayerPanelProps extends OverlayTargets {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  settings: AppSettings | null;
  visible: boolean;
}

export function PlayerPanel({
  controls, state, settings, visible, registerTarget, registerInteractiveTarget, registerScrollContainer,
}: PlayerPanelProps) {
  const [playerTab, setPlayerTab] = useState<"deck" | "graveyard">("deck");
  const showGraveyardTab = settings?.showGraveyardTab ?? true;
  const showDeckOrder = settings?.showDeckOrder ?? true;
  const showHighlanderAlert = settings?.showHighlanderAlert ?? true;
  const showRelatedCards = settings?.showRelatedCards ?? true;
  const sideboardByOwnerCardId = useMemo(() => {
    const map = new Map<string, SideboardGroup>();
    for (const grp of state?.playerSideboards ?? []) {
      map.set(grp.ownerCardId, grp);
    }
    return map;
  }, [state?.playerSideboards]);
  const playerGyCount = graveyardTotalCount(state?.playerGraveyard);
  const deckStatus = state?.deckStatus;
  const hasGeneratedDuplicate = Boolean(deckStatus?.duplicates?.some((d) => d.isGenerated));
  const shouldShowHighlanderBanner =
    showHighlanderAlert &&
    Boolean(state?.inGame) &&
    Boolean(deckStatus && (deckStatus.isHighlanderDeck || hasGeneratedDuplicate));

  if (!visible) return null;
  return (
    <DraggablePanel
      panelKey="playerDeck"
      {...controls}
      title="我方牌库"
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
  );
}
