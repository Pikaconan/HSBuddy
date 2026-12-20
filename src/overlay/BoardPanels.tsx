import { ShieldAlert, Swords } from "lucide-react";
import { CLASS_META, type GameStateSnapshot } from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets } from "./targets";

interface BoardPanelsProps {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  registerTarget: OverlayTargets["registerTarget"];
}

export function BoardPanels({ controls, state, registerTarget }: BoardPanelsProps) {
  const { locked } = controls;
  return (
    <>
      <DraggablePanel
        panelKey="opponentAttack"
        {...controls}
        title="敌方场攻"
      >
        <div className="flex items-center gap-2 px-3 py-1.5 min-w-[96px]">
          <Swords className="h-4 w-4 text-rose-400 shrink-0" />
          <div className="leading-tight">
            <div className="text-[9px] text-slate-400">
              <span>敌方场攻</span>
            </div>
            <div className="text-base font-extrabold text-rose-300 tabular-nums">
              {state?.isPlayerTurn === false
                ? (state?.opponentReadyAttack ?? 0)
                : (state?.opponentBoardAttack ?? 0)}
            </div>
          </div>
        </div>
      </DraggablePanel>

      <DraggablePanel
        panelKey="playerAttack"
        {...controls}
        title="我方场攻"
      >
        <div className="flex items-center gap-2 px-3 py-1.5 min-w-[96px]">
          <Swords className="h-4 w-4 text-amber-400 shrink-0" />
          <div className="leading-tight">
            <div className="text-[9px] text-slate-400">
              <span>我方场攻</span>
            </div>
            <div className="flex items-baseline gap-1 tabular-nums">
              <span className="text-base font-extrabold text-amber-300">
                {state?.isPlayerTurn
                  ? (state?.playerReadyAttack ?? 0)
                  : (state?.playerBoardAttack ?? 0)}
              </span>
            </div>
          </div>
        </div>
      </DraggablePanel>

      {/* Secret candidates */}
      {((state && state.activeSecrets.length > 0) || !locked) && (
        <DraggablePanel
          panelKey="secretPanel"
          {...controls}
          title="奥秘提示器"
        >
          <div className="w-56 p-2.5 space-y-2">
            <div className="flex items-center gap-1.5 text-xs font-bold text-amber-300">
              <ShieldAlert className="h-3.5 w-3.5" />
              对手奥秘推测 ({state?.activeSecrets.length ?? 0})
            </div>
            {(!state || state.activeSecrets.length === 0) && (
              <div className="text-[11px] text-slate-400">对手挂上奥秘时自动展开</div>
            )}
            {state?.activeSecrets.map((group) => (
              <div key={group.entityId} className="space-y-1">
                <div className="text-[10px] text-slate-400">
                  第 {group.turnPlayed} 回合 ·{" "}
                  {CLASS_META[group.heroClass]?.zh ?? group.heroClass}
                </div>
                {group.candidates.map((c) => (
                  <div
                    key={c.cardId}
                    ref={registerTarget(`s-${group.entityId}-${c.cardId}`, {
                      kind: "card",
                      cardId: c.cardId,
                      name: c.name,
                      cost: c.cost,
                      text: c.text,
                    })}
                    className={`flex items-center justify-between rounded-lg border px-2 py-1 text-[11px] transition ${
                      c.excluded
                        ? "border-white/5 bg-black/20 text-slate-500 line-through opacity-45"
                        : "border-amber-400/25 bg-amber-500/10 text-amber-100"
                    }`}
                  >
                    <span className="truncate">{c.name}</span>
                    {c.excludeReason && (
                      <span className="ml-1 shrink-0 text-[9px] text-rose-400 no-underline">
                        排除
                      </span>
                    )}
                  </div>
                ))}
              </div>
            ))}
          </div>
        </DraggablePanel>
      )}
    </>
  );
}
