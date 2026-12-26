import React, { useMemo, useState } from "react";
import { AlertTriangle, Layers, Sparkles } from "lucide-react";
import { partitionDeckByOrder } from "../lib/deckOrder";
import { resolveDeckStatusBanner } from "../lib/deckStatusBanner";
import { formatDeckRecord, matchActiveDeckStat } from "../lib/deckRecord";
import {
  CLASS_META,
  cardTileUrl,
  rarityAccent,
  type AppSettings,
  type DeckStatSummary,
  type GameStateSnapshot,
  type ResolvedDeckCard,
  type SideboardGroup,
} from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets } from "./targets";
import { graveyardTotalCount, GraveyardView } from "./GraveyardView";

interface PlayerPanelProps extends OverlayTargets {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  settings: AppSettings | null;
  activeDeckStats?: DeckStatSummary | null;
  visible: boolean;
}

export function PlayerPanel({
  controls, state, settings, activeDeckStats, visible, registerTarget, registerInteractiveTarget, registerScrollContainer,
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

  const { topCards, middleCards, bottomCards } = useMemo(
    () =>
      partitionDeckByOrder(
        state?.playerDeck ?? [],
        state?.playerDeckTop,
        state?.playerDeckBottom,
        showDeckOrder
      ),
    [state?.playerDeck, state?.playerDeckTop, state?.playerDeckBottom, showDeckOrder]
  );

  const middleCardIds = useMemo(
    () => new Set(middleCards.map((c) => c.cardId)),
    [middleCards]
  );

  const renderSideboardTree = (sideboard: SideboardGroup | undefined) => {
    if (!sideboard || sideboard.cards.length === 0) return null;
    return (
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
              discoverOwner: "player",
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
    );
  };

  const renderPinnedDeckRow = (
    card: ResolvedDeckCard,
    position: "top" | "bottom",
    idx: number,
    attachSideboard: boolean
  ) => {
    const isTop = position === "top";
    const key = `${isTop ? "ptop" : "pbot"}-${card.cardId}-${idx}`;
    const sideboard =
      attachSideboard && showRelatedCards
        ? sideboardByOwnerCardId.get(card.cardId)
        : undefined;
    return (
      <React.Fragment key={key}>
        <div
          ref={registerTarget(key, {
            kind: "card",
            cardId: card.cardId,
            name: card.name,
            cost: card.cost,
            text: card.text,
            discoverOwner: "player",
          })}
            className={`relative flex items-center justify-between overflow-hidden rounded-lg border px-2 py-[3px] text-[11px] transition hover:brightness-110 ${
            isTop
              ? "border-amber-400/35 bg-amber-950/30 hover:border-amber-300/60"
              : "border-indigo-400/35 bg-indigo-950/35 hover:border-indigo-300/60"
          }`}
        >
          <div
            className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-40 bg-cover bg-center"
            style={{
              backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
            }}
          />
          <div className="relative flex items-center gap-1.5 min-w-0">
            <span
              className={`flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded text-[10px] font-bold ${
                isTop
                  ? "bg-amber-500/30 text-amber-200"
                  : "bg-indigo-500/30 text-indigo-200"
              }`}
            >
              {card.cost}
            </span>
            <span
              className="h-1.5 w-1.5 rounded-full shrink-0"
              style={{ backgroundColor: rarityAccent(card.rarity) }}
            />
            <span className="truncate font-medium text-slate-100">{card.name}</span>
            {sideboard && <Layers className="h-2.5 w-2.5 shrink-0 text-purple-300" />}
          </div>
          <span
            className={`relative ml-1 shrink-0 rounded px-1.5 py-[1px] font-mono text-[9px] font-bold ${
              isTop
                ? "bg-amber-500/25 text-amber-200"
                : "bg-indigo-500/30 text-indigo-200"
            }`}
          >
            {isTop ? `顶#${idx + 1}` : "置底"}
          </span>
        </div>
        {renderSideboardTree(sideboard)}
      </React.Fragment>
    );
  };
  const playerGyCount = graveyardTotalCount(state?.playerGraveyard);
  const matchedActiveDeckStats = matchActiveDeckStat(state?.activeDeckId, activeDeckStats);
  const deckRecord = formatDeckRecord(matchedActiveDeckStats);
  const deckStatusBanner = resolveDeckStatusBanner(state?.deckStatus, {
    showHighlanderAlert,
    inGame: Boolean(state?.inGame),
  });

  if (!visible) return null;
  return (
    <DraggablePanel
      panelKey="playerDeck"
      {...controls}
      title="我方牌库"
    >
      <div className="w-60 overflow-hidden rounded-2xl">
        <div className="border-b border-white/10 px-3 py-2">
          <div className="flex items-center justify-between gap-1.5">
            <div className="min-w-0 truncate text-xs font-bold text-slate-100">
              {state?.activeDeckName || "我方牌库"}
            </div>
            <span
              className="shrink-0 whitespace-nowrap rounded-md px-1.5 py-0.5 text-[10px] font-semibold"
              style={{
                color: CLASS_META[state?.playerClass ?? "MAGE"]?.color,
                backgroundColor: "rgba(255,255,255,0.06)",
              }}
            >
              {CLASS_META[state?.playerClass ?? "MAGE"]?.zh}
            </span>
          </div>
          {deckRecord && (
            <div
              title={deckRecord.overlayTitle}
              className="mt-1 flex items-center gap-1.5 whitespace-nowrap text-[11px] font-mono leading-none tabular-nums"
            >
              <span className="inline-flex h-5 items-center rounded-full border border-white/15 bg-white/[0.07] px-2 font-semibold leading-none">
                <span className="text-emerald-300">{deckRecord.wins}</span>
                <span className="text-slate-400">-</span>
                <span className="text-rose-300">{deckRecord.losses}</span>
                {deckRecord.ties > 0 && (
                  <>
                    <span className="text-slate-400">-</span>
                    <span className="text-slate-300">{deckRecord.ties}</span>
                  </>
                )}
              </span>
              <span
                className={`inline-flex h-5 items-center rounded-full border px-2 font-semibold leading-none ${
                  deckRecord.isWinning
                    ? "border-emerald-500/35 bg-emerald-500/15 text-emerald-300"
                    : "border-rose-500/35 bg-rose-500/15 text-rose-300"
                }`}
              >
                {deckRecord.winRateText}
              </span>
            </div>
          )}
        </div>

        {/* Phase 2.2: Highlander / Duplicate Alert Strip */}
        {deckStatusBanner && (
          <div
            title={deckStatusBanner.title}
            className={`flex items-center gap-1.5 border-b px-2.5 py-1.5 text-[10px] font-semibold ${
              deckStatusBanner.tone === "alert"
                ? "border-rose-400/30 bg-rose-500/20 text-rose-200"
                : "border-emerald-400/25 bg-emerald-500/15 text-emerald-200"
            }`}
          >
            {deckStatusBanner.tone === "alert" ? (
              <>
                <AlertTriangle className="h-3 w-3 shrink-0 text-amber-300" />
                <span className="truncate">{deckStatusBanner.summaryText}</span>
              </>
            ) : (
              <>
                <Sparkles className="h-3 w-3 shrink-0 text-emerald-300" />
                <span>{deckStatusBanner.summaryText}</span>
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
              {/* Section 1: Player Deck (Unified with Known Top / Bottom Order + Sideboards) */}
              <div className="space-y-0.5">
                <div className="flex items-center justify-between px-1 text-[10px] text-slate-400">
                  <span>牌库剩余 ({state?.playerDeckCount ?? 0})</span>
                  {showDeckOrder && (topCards.length > 0 || bottomCards.length > 0) && (
                    <span className="flex items-center gap-1.5 text-[9px]">
                      {topCards.length > 0 && (
                        <span className="text-amber-300">▲顶 {topCards.length}</span>
                      )}
                      {bottomCards.length > 0 && (
                        <span className="text-indigo-300">▼底 {bottomCards.length}</span>
                      )}
                    </span>
                  )}
                </div>

                {(!state ||
                  (state.playerDeck.length === 0 &&
                    topCards.length === 0 &&
                    bottomCards.length === 0)) && (
                  <div className="py-2 text-center text-[10px] text-slate-500">
                    进入选牌界面自动读取套牌，或在主控台导入
                  </div>
                )}

                {/* Integrated Top-of-Deck Section */}
                {topCards.length > 0 && (
                  <div className="space-y-0.5 pb-1">
                    <div className="flex items-center gap-1.5 px-1 text-[9px] font-semibold text-amber-300/90">
                      <span>▲ 牌库顶 (1→{topCards.length})</span>
                      <span className="h-px flex-1 bg-amber-400/25" />
                    </div>
                    {topCards.map((card, idx) =>
                      renderPinnedDeckRow(
                        card,
                        "top",
                        idx,
                        !middleCardIds.has(card.cardId) &&
                          topCards.findIndex((c) => c.cardId === card.cardId) === idx
                      )
                    )}
                  </div>
                )}

                {/* Unknown-Order Middle Deck Cards (counts deducted for Top/Bottom) */}
                {middleCards.map((card) => {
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
                          discoverOwner: "player",
                        })}
                        className={`relative flex items-center justify-between overflow-hidden rounded-lg border px-2 py-[3px] text-[11px] transition ${
                          empty
                            ? "border-white/5 bg-slate-950/40 opacity-40 hover:opacity-70"
                            : "border-white/10 bg-slate-900/70 hover:border-sky-300/45 hover:brightness-110"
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
                      {renderSideboardTree(sideboard)}
                    </React.Fragment>
                  );
                })}

                {/* Integrated Bottom-of-Deck Section */}
                {bottomCards.length > 0 && (
                  <div className="space-y-0.5 pt-1">
                    <div className="flex items-center gap-1.5 px-1 text-[9px] font-semibold text-indigo-300/90">
                      <span>▼ 牌库底 ({bottomCards.length})</span>
                      <span className="h-px flex-1 bg-indigo-400/25" />
                    </div>
                    {bottomCards.map((card, idx) =>
                      renderPinnedDeckRow(
                        card,
                        "bottom",
                        idx,
                        !middleCardIds.has(card.cardId) &&
                          !topCards.some((c) => c.cardId === card.cardId) &&
                          bottomCards.findIndex((c) => c.cardId === card.cardId) === idx
                      )
                    )}
                  </div>
                )}
              </div>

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
                          discoverOwner: "player",
                        })}
                        className="relative flex items-center justify-between overflow-hidden rounded-lg border border-sky-400/20 bg-sky-950/40 px-2 py-[3px] text-[11px] transition hover:border-sky-300/50 hover:brightness-110"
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
                      className="relative flex items-center justify-between overflow-hidden rounded-lg border border-white/10 bg-slate-900/70 px-2 py-[3px] text-[11px] transition hover:border-emerald-300/45 hover:brightness-110"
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

        {/* Footer: Counts */}
        <div className="border-t border-white/10 bg-black/30 px-3 py-2 text-[10px] text-slate-300">
          <div className="flex items-center justify-between">
            <span>牌库 {state?.playerDeckCount ?? 0}</span>
            <span>手牌 {state?.playerHandCount ?? 0}</span>
            <span className={(state?.playerFatigue ?? 0) > 0 ? "text-rose-400 font-bold" : ""}>
              疲劳 {state?.playerFatigue ?? 0}
            </span>
          </div>
        </div>
      </div>
    </DraggablePanel>
  );
}
