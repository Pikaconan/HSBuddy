import { useEffect, useState } from "react";
import { Compass, X } from "lucide-react";
import { cardTileUrl, type AppSettings, type GameStateSnapshot } from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets } from "./targets";

interface DiscoverPanelProps extends OverlayTargets {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  settings: AppSettings | null;
  visible: boolean;
}

export function DiscoverPanel({
  controls, state, settings, visible, registerTarget, registerInteractiveTarget, registerScrollContainer,
}: DiscoverPanelProps) {
  const { locked } = controls;
  const [dismissedDiscoverKey, setDismissedDiscoverKey] = useState<string | null>(null);
  const showDiscoverPool = settings?.showDiscoverPool ?? true;
  const activeDiscoverPool = state?.activeDiscoverPool ?? null;
  const discoverKey = activeDiscoverPool
    ? `${activeDiscoverPool.sourceCardId}:${activeDiscoverPool.totalCount}`
    : null;
  const shouldShowDiscoverPanel =
    showDiscoverPool &&
    ((Boolean(activeDiscoverPool) && dismissedDiscoverKey !== discoverKey) || !locked);

  useEffect(() => {
    if (!state?.activeDiscoverPool) {
      setDismissedDiscoverKey(null);
    }
  }, [state?.activeDiscoverPool]);

  if (!visible || !shouldShowDiscoverPanel) return null;
  return (
    <DraggablePanel
      panelKey="discoverPool"
      {...controls}
      title="发现池预览"
    >
      <div className="w-72 overflow-hidden rounded-2xl">
        <div className="flex items-center justify-between gap-2 border-b border-white/10 px-2.5 py-2">
          <div className="min-w-0">
            <div className="flex items-center gap-1.5 text-xs font-bold text-sky-300">
              <Compass className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">
                {activeDiscoverPool?.sourceName ?? "发现池预览"}
              </span>
            </div>
            {activeDiscoverPool ? (
              <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-slate-300">
                <span>{activeDiscoverPool.ruleLabel}</span>
                <span>·</span>
                <span className="text-amber-300 font-semibold">
                  {activeDiscoverPool.totalCount} 张 (命中{" "}
                  {activeDiscoverPool.hitRatePercent.toFixed(1)}%)
                </span>
              </div>
            ) : (
              <div className="mt-0.5 text-[10px] text-slate-400">
                触发发现抉择时自动展开候选卡池
              </div>
            )}
          </div>
          {activeDiscoverPool && (
            <button
              ref={registerInteractiveTarget("discover-close")}
              type="button"
              onClick={() => setDismissedDiscoverKey(discoverKey)}
              className="shrink-0 rounded-md p-1 text-slate-400 hover:bg-white/10 hover:text-slate-100 cursor-pointer"
              title="关闭本次发现池"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        {activeDiscoverPool && (
          <div
            ref={registerScrollContainer("discover-pool")}
            className="max-h-64 overflow-y-auto p-1.5 grid grid-cols-2 gap-1"
          >
            {activeDiscoverPool.candidates.map((c) => (
              <div
                key={`dp-${c.cardId}`}
                ref={registerTarget(`dp-${c.cardId}`, {
                  kind: "card",
                  cardId: c.cardId,
                  name: c.name,
                  cost: c.cost,
                  text: c.text,
                })}
                className="relative flex items-center gap-1 overflow-hidden rounded-lg border border-white/10 bg-slate-900/75 px-1.5 py-1 text-[10px]"
              >
                <div
                  className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                  style={{
                    backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(c.cardId)})`,
                  }}
                />
                <span className="relative flex h-4 w-4 shrink-0 items-center justify-center rounded bg-sky-500/30 text-[9px] font-bold text-sky-200">
                  {c.cost}
                </span>
                <span className="relative truncate font-medium text-slate-100">
                  {c.name}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>
    </DraggablePanel>
  );
}
