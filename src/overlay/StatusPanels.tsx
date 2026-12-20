import { Activity, Volume2 } from "lucide-react";
import { type AppSettings, type FpsMetrics, type RecorderStatus } from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";

interface StatusPanelsProps {
  controls: PanelControls;
  settings: AppSettings | null;
  recorderStatus: RecorderStatus | null;
  fpsMetrics: FpsMetrics | null;
  showGameplayPanels: boolean;
}

export function StatusPanels({
  controls, settings, recorderStatus, fpsMetrics, showGameplayPanels,
}: StatusPanelsProps) {
  const { locked } = controls;
  return (
    <>
      {(recorderStatus?.recording || !locked) && (
        <DraggablePanel
          panelKey="recordingIndicator"
          {...controls}
          title="录像状态"
        >
          <div className="flex items-center gap-2 px-3 py-1.5 text-[11px] font-semibold">
            {recorderStatus?.recording ? (
              <>
                <span className="relative flex h-2.5 w-2.5">
                  <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-rose-400 opacity-75" />
                  <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-rose-500" />
                </span>
                <span className="tracking-wide text-rose-300">REC</span>
                <span className="font-mono text-slate-100">
                  {`${String(Math.floor(recorderStatus.elapsedSec / 60)).padStart(2, "0")}:${String(
                    Math.floor(recorderStatus.elapsedSec % 60)
                  ).padStart(2, "0")}`}
                </span>
                <span className="text-[10px] font-normal text-slate-400">
                  {recorderStatus.fps}fps
                  {recorderStatus.codec
                    ? ` · ${recorderStatus.codec === "hevc" ? "HEVC" : "H.264"}`
                    : ""}
                </span>
                {recorderStatus.hasAudio && <Volume2 className="h-3 w-3 text-sky-300" />}
              </>
            ) : (
              <>
                <span className="h-2 w-2 rounded-full bg-slate-500" />
                <span className="text-slate-400 font-normal">录像提示（对局自动显示）</span>
              </>
            )}
          </div>
        </DraggablePanel>
      )}

      {(((settings?.fpsMonitorEnabled ?? true) &&
        (showGameplayPanels || Boolean(settings?.fpsMonitorAlwaysVisible))) ||
        !locked) && (
        <DraggablePanel
          panelKey="fpsMonitor"
          {...controls}
          title="帧率监测"
        >
          <div className="flex items-center gap-2.5 px-3 py-1.5 text-[11px] font-mono">
            <Activity className="h-3.5 w-3.5 text-emerald-400 shrink-0" />
            <div className="flex items-center gap-1">
              <span className="font-sans text-[10px] text-slate-400">游戏</span>
              <span
                className={`font-bold ${
                  !fpsMetrics || fpsMetrics.gameFps <= 0
                    ? "text-slate-400"
                    : fpsMetrics.gameFps >= 55
                      ? "text-emerald-300"
                      : fpsMetrics.gameFps >= 35
                        ? "text-amber-300"
                        : "text-rose-400"
                }`}
              >
                {fpsMetrics && fpsMetrics.gameFps > 0 ? Math.round(fpsMetrics.gameFps) : "--"}
              </span>
              <span className="text-[9px] text-slate-500">fps</span>
            </div>

            <div className="h-3 w-px bg-white/10" />

            <div className="flex items-center gap-1">
              <span className="font-sans text-[10px] text-slate-400">1%低</span>
              <span
                className={`font-semibold ${
                  !fpsMetrics || fpsMetrics.low1Fps <= 0
                    ? "text-slate-400"
                    : fpsMetrics.low1Fps >= 40
                      ? "text-sky-300"
                      : fpsMetrics.low1Fps >= 25
                        ? "text-amber-300"
                        : "text-rose-400"
                }`}
              >
                {fpsMetrics && fpsMetrics.low1Fps > 0 ? Math.round(fpsMetrics.low1Fps) : "--"}
              </span>
            </div>

            {fpsMetrics?.recording ? (
              <>
                <div className="h-3 w-px bg-white/10" />
                <div className="flex items-center gap-1">
                  <span className="font-sans text-[10px] text-slate-400">编码</span>
                  <span className="font-semibold text-amber-200">
                    {Math.round(fpsMetrics.encodeFps)}
                  </span>
                </div>
                {fpsMetrics.droppedFrames > 0 && (
                  <span className="font-sans text-[10px] text-rose-400">
                    丢{fpsMetrics.droppedFrames}
                  </span>
                )}
              </>
            ) : (
              <span className="font-sans text-[10px] text-slate-500">未录屏</span>
            )}
          </div>
        </DraggablePanel>
      )}
    </>
  );
}
