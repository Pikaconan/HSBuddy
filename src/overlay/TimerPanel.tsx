import { Flame, Timer } from "lucide-react";
import { filterEnabledCounters } from "../lib/counters";
import { type GameStateSnapshot, type MechanicCounter } from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets } from "./targets";

function counterToneClasses(tone: string): string {
  switch (tone) {
    case "emerald":
      return "border-emerald-400/40 bg-emerald-500/20 text-emerald-200";
    case "warning":
      return "border-amber-400/50 bg-amber-500/20 text-amber-200";
    case "rose":
      return "border-rose-400/50 bg-rose-500/20 text-rose-200";
    case "purple":
      return "border-purple-400/40 bg-purple-500/20 text-purple-200";
    case "active":
      return "border-sky-400/40 bg-sky-500/20 text-sky-200";
    default:
      return "border-white/15 bg-slate-900/70 text-slate-200";
  }
}

interface TimerPanelProps {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  showCounters: boolean;
  disabledCounters?: string[];
  registerTarget: OverlayTargets["registerTarget"];
  registerScrollContainer: OverlayTargets["registerScrollContainer"];
}

export function TimerPanel({
  controls,
  state,
  showCounters,
  disabledCounters,
  registerTarget,
  registerScrollContainer,
}: TimerPanelProps) {
  const { locked } = controls;
  const timerPct = state
    ? Math.max(0, Math.min(100, (state.turnSecondsRemaining / state.turnDuration) * 100))
    : 100;
  const isRope = (state?.turnSecondsRemaining ?? 75) <= 15;
  const playerCounters = state?.playerCounters ?? [];
  const opponentCounters = state?.opponentCounters ?? [];
  const visiblePlayerCounters = showCounters
    ? filterEnabledCounters(playerCounters, disabledCounters)
    : [];
  const visibleOpponentCounters = showCounters
    ? filterEnabledCounters(opponentCounters, disabledCounters)
    : [];
  const hasPlayer = visiblePlayerCounters.length > 0;
  const hasOpponent = visibleOpponentCounters.length > 0;
  const hasCounters = hasPlayer || hasOpponent;
  const hasBothSides = hasPlayer && hasOpponent;
  const renderCounterCol = (side: "player" | "opponent", list: MechanicCounter[]) => {
    const isMine = side === "player";
    return (
      <div className="flex flex-col gap-1 min-w-0">
        <div className="flex items-center gap-1 px-0.5 text-[9px] font-bold tracking-wide">
          <span
            className={`h-1.5 w-1.5 rounded-full shrink-0 ${
              isMine ? "bg-sky-400" : "bg-rose-400"
            }`}
          />
          <span className={isMine ? "text-sky-300" : "text-rose-300"}>
            {isMine ? "我方" : "敌方"}
          </span>
        </div>
        {list.map((c) => {
          const targetKey = `${isMine ? "pc" : "oc"}-${c.id}`;
          return (
            <div
              key={targetKey}
              ref={registerTarget(targetKey, {
                kind: "counter",
                counter: {
                  ...c,
                  label: `${isMine ? "我方" : "敌方"} · ${c.label}`,
                },
              })}
              className={`flex items-center justify-between gap-1 rounded-lg border px-1.5 py-0.5 text-[10px] font-semibold leading-tight ${counterToneClasses(c.tone)}`}
            >
              <span className="truncate opacity-90">{c.label}</span>
              <span className="flex items-center gap-0.5 shrink-0 tabular-nums">
                <span className="font-bold">{c.value}</span>
                {c.subText && (
                  <span className="text-[9px] opacity-80">{c.subText}</span>
                )}
              </span>
            </div>
          );
        })}
      </div>
    );
  };

  return (
    <DraggablePanel
      panelKey="turnTimer"
      {...controls}
      title="回合计时与机制计数"
    >
      <div
        className={`px-2.5 py-1.5 transition-all ${hasBothSides ? "w-[228px]" : "w-44"}`}
      >
        <div className="flex items-center justify-between text-[11px] font-semibold">
          <span className="flex items-center gap-1.5 text-slate-200">
            <Timer
              className={`h-3.5 w-3.5 ${
                isRope
                  ? "text-rose-400 animate-pulse"
                  : state?.phase === "MULLIGAN"
                    ? "text-purple-400"
                    : "text-sky-400"
              }`}
            />
            {!state?.inGame
              ? "等待对局"
              : state.phase === "MULLIGAN"
                ? "换牌阶段"
                : state.isPlayerTurn
                  ? `我方回合 · T${state.turn}`
                  : `对手回合 · T${state.turn}`}
          </span>
          <span className={isRope ? "text-rose-400 font-bold" : "text-amber-300"}>
            {state?.turnSecondsRemaining ?? 75}s
            <span className="ml-0.5 text-[9px] text-slate-400 font-normal">
              /{state?.turnDuration ?? 75}s
            </span>
          </span>
        </div>
        <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-white/10">
          <div
            className={`h-full rounded-full transition-all duration-300 ${
              isRope
                ? "bg-gradient-to-r from-rose-500 to-amber-400"
                : state?.phase === "MULLIGAN"
                  ? "bg-gradient-to-r from-purple-400 to-fuchsia-400"
                  : state?.isPlayerTurn
                    ? "bg-gradient-to-r from-sky-400 to-cyan-300"
                    : "bg-gradient-to-r from-amber-500 to-orange-400"
            }`}
            style={{ width: `${timerPct}%` }}
          />
        </div>

        {/* Integrated Standard Counters (Vertical Columns: Player | Opponent) */}
        {showCounters && (hasCounters || !locked) && (
          <div className="mt-1.5 border-t border-white/10 pt-1.5">
            {!hasCounters ? (
              <div className="flex items-center gap-1 text-[10px] text-slate-400">
                <Flame className="h-3 w-3 text-sky-400 shrink-0" />
                <span className="truncate">按需显示：古神 · 死骑 · 通用计数 · 奇闻光环</span>
              </div>
            ) : (
              <div
                ref={registerScrollContainer("timer-counters")}
                className={`grid gap-1.5 max-h-[240px] overflow-y-auto overscroll-contain pr-0.5 ${
                  hasBothSides ? "grid-cols-2" : "grid-cols-1"
                }`}
              >
                {hasPlayer && renderCounterCol("player", visiblePlayerCounters)}
                {hasOpponent && renderCounterCol("opponent", visibleOpponentCounters)}
              </div>
            )}
          </div>
        )}
      </div>
    </DraggablePanel>
  );
}
