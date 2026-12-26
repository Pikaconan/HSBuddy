import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  BrainCircuit,
  ChevronDown,
  ChevronUp,
  Loader2,
  Sparkles,
  XCircle,
} from "lucide-react";
import { api } from "../lib/tauri";
import {
  checkAiAdvisorConfig,
  formatAdvisorFooter,
  isAdvisorAnswerStale,
  parseAdvisorContent,
} from "../lib/aiAdvisor";
import type {
  AiAdvisorLiveResponse,
  AppSettings,
  GameStateSnapshot,
} from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import type { OverlayTargets } from "./targets";

interface AiAdvisorPanelProps
  extends Pick<OverlayTargets, "registerInteractiveTarget" | "registerScrollContainer"> {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  settings: AppSettings | null;
  visible: boolean;
}

interface AdvisorAnswer {
  content: string;
  model?: string | null;
  latencyMs?: number;
  promptTokens?: number | null;
  completionTokens?: number | null;
  turn: number;
  phase: string;
}

export const AiAdvisorPanel: React.FC<AiAdvisorPanelProps> = ({
  controls,
  state,
  settings,
  registerInteractiveTarget,
  registerScrollContainer,
}) => {
  const { locked } = controls;
  const enabled = Boolean(settings?.aiAdvisorEnabled);
  const inGame = Boolean(state?.inGame);
  const [collapsed, setCollapsed] = useState(false);
  const [loading, setLoading] = useState(false);
  const [answer, setAnswer] = useState<AdvisorAnswer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const seqRef = useRef(0);
  const prevInGameRef = useRef(false);
  const prevPhaseRef = useRef<string>("IDLE");

  // Reset the previous match's advice when a brand-new game starts.
  useEffect(() => {
    const prevInGame = prevInGameRef.current;
    const prevPhase = prevPhaseRef.current;
    const phase = state?.phase ?? "IDLE";
    const startedNewGame =
      (inGame && !prevInGame) ||
      (inGame && phase === "MULLIGAN" && prevPhase === "PLAYING");
    if (startedNewGame) {
      seqRef.current += 1;
      setAnswer(null);
      setError(null);
      setNotice(null);
      setLoading(false);
    }
    prevInGameRef.current = inGame;
    prevPhaseRef.current = phase;
  }, [inGame, state?.phase]);

  // Never keep a spinner running if the plugin is disabled mid-request.
  useEffect(() => {
    if (!enabled && loading) {
      seqRef.current += 1;
      setLoading(false);
      api.cancelAiAdvisorLive().catch(() => {});
    }
  }, [enabled, loading]);

  const handleAsk = useCallback(async () => {
    if (loading) return;
    if (!locked) return;
    const check = checkAiAdvisorConfig(settings, "live");
    if (!check.ready) {
      setNotice(
        `请前往主窗口「扩展插件 → AI 军师」完成配置：${check.reason ?? "请检查 Base URL 与模型设置"}`
      );
      setError(null);
      return;
    }
    const seq = ++seqRef.current;
    setLoading(true);
    setError(null);
    setNotice(null);
    try {
      const res: AiAdvisorLiveResponse = await api.askAiAdvisorLive();
      if (seq !== seqRef.current) return;
      if (res.cancelled) return;
      if (!res.ok) {
        setError(res.error || "AI 军师请求失败，请稍后重试");
        return;
      }
      setAnswer({
        content: res.content ?? "",
        model: res.model,
        latencyMs: res.latencyMs,
        promptTokens: res.promptTokens,
        completionTokens: res.completionTokens,
        turn: res.turn ?? 0,
        phase: res.phase ?? "",
      });
    } catch (err) {
      if (seq !== seqRef.current) return;
      setError(String(err) || "AI 军师请求失败，请稍后重试");
    } finally {
      if (seq === seqRef.current) setLoading(false);
    }
  }, [loading, locked, settings]);

  const handleCancel = useCallback(() => {
    seqRef.current += 1;
    setLoading(false);
    api.cancelAiAdvisorLive().catch(() => {});
  }, []);

  // Visibility gate: off => not rendered at all; locked => only during an active match;
  // unlocked layout-edit mode => simple preview card for positioning.
  if (!enabled) return null;
  if (!inGame && locked) return null;

  const phase = state?.phase ?? "IDLE";
  const inMulligan = phase === "MULLIGAN";
  const preview = !inGame;
  const askLabel = inMulligan ? "问留牌" : "问打法";
  const currentPhase = phase;
  const currentTurn = state?.turn ?? 0;
  const stale = isAdvisorAnswerStale(
    answer ? { turn: answer.turn, phase: answer.phase } : null,
    { turn: currentTurn, phase: currentPhase }
  );
  const parsed = answer ? parseAdvisorContent(answer.content) : null;

  return (
    <DraggablePanel panelKey="aiAdvisorPanel" {...controls} title="AI 军师">
      <div className="w-[340px] rounded-2xl text-xs">
        {/* Compact header bar */}
        <div className="flex items-center justify-between gap-2 border-b border-white/10 px-3 py-2">
          <div className="flex min-w-0 items-center gap-1.5">
            <BrainCircuit className="h-3.5 w-3.5 shrink-0 text-sky-300" />
            <span className="truncate font-bold text-slate-100">AI 军师</span>
            {answer && collapsed && (
              <span className="truncate text-[10px] text-sky-300/90">
                {stale ? "上回合建议" : inMulligan ? "留牌建议" : "打法建议"}
              </span>
            )}
          </div>
          <div className="flex shrink-0 items-center gap-1">
            {!preview && !loading && (
              <button
                ref={registerInteractiveTarget("ai-advisor-ask-btn")}
                type="button"
                disabled={!locked}
                onClick={() => void handleAsk()}
                title={locked ? undefined : "布局预览模式下不可操作"}
                className="inline-flex items-center gap-1 rounded-lg border border-sky-400/30 bg-sky-500/20 px-2 py-1 text-[11px] font-semibold text-sky-100 transition hover:bg-sky-500/30 cursor-pointer disabled:opacity-50"
              >
                <Sparkles className="h-3 w-3" />
                {askLabel}
              </button>
            )}
            {loading && (
              <button
                ref={registerInteractiveTarget("ai-advisor-cancel-btn")}
                type="button"
                onClick={handleCancel}
                className="inline-flex items-center gap-1 rounded-lg border border-rose-400/30 bg-rose-500/20 px-2 py-1 text-[11px] font-semibold text-rose-100 transition hover:bg-rose-500/30 cursor-pointer"
              >
                <XCircle className="h-3 w-3" />
                取消
              </button>
            )}
            <button
              ref={registerInteractiveTarget("ai-advisor-collapse-btn")}
              type="button"
              onClick={() => setCollapsed((v) => !v)}
              title={collapsed ? "展开 AI 建议" : "折叠 AI 建议"}
              className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md border border-white/10 bg-white/5 text-slate-300 transition hover:bg-white/15 cursor-pointer"
            >
              {collapsed ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronUp className="h-3.5 w-3.5" />
              )}
            </button>
          </div>
        </div>

        {!collapsed && (
          <div className="space-y-2 p-2.5">
            {preview ? (
              <div className="rounded-xl border border-white/10 bg-black/30 px-2.5 py-2.5 text-[11px] leading-relaxed text-slate-300">
                <div className="mb-1 font-semibold text-sky-300">布局预览 · 按需调用</div>
                进入对局后，顶部按钮会在换牌阶段显示「问留牌」、正式对局显示「问打法」。
                只有点击按钮才会调用你配置的大模型，不会自动请求；关闭插件时零浮窗、零采集、零网络开销。
              </div>
            ) : (
              <>
                {notice && (
                  <div className="rounded-lg border border-amber-400/30 bg-amber-500/15 px-2.5 py-1.5 text-[11px] leading-snug text-amber-200">
                    {notice}
                  </div>
                )}
                {error && (
                  <div
                    role="alert"
                    className="flex items-start gap-1.5 rounded-lg border border-rose-400/30 bg-rose-500/15 px-2.5 py-1.5 text-[11px] leading-snug text-rose-200"
                  >
                    <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                    <span className="break-words">{error}</span>
                  </div>
                )}

                {loading && (
                  <div className="flex items-center gap-2 rounded-xl border border-white/10 bg-black/30 px-2.5 py-2 text-[11px] text-slate-300">
                    <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-300" />
                    <span>军师思考中… 可随时点击「取消」中断</span>
                  </div>
                )}

                {!loading && !answer && !error && !notice && (
                  <div className="rounded-xl border border-white/10 bg-black/30 px-2.5 py-2 text-center text-[11px] text-slate-400">
                    点击右上角「{askLabel}」按需询问当前回合建议
                  </div>
                )}

                {answer && (
                  <>
                    {stale && (
                      <div className="rounded-lg border border-amber-400/30 bg-amber-500/15 px-2.5 py-1 text-[10px] font-medium text-amber-200">
                        上回合建议，可重新询问
                      </div>
                    )}
                    <div
                      ref={registerScrollContainer("ai-advisor-body")}
                      className="max-h-[270px] space-y-2 overflow-y-auto rounded-xl border border-white/10 bg-black/30 p-2.5 text-[11px] leading-relaxed"
                    >
                      {parsed?.structured ? (
                        <>
                          {parsed.core && (
                            <div>
                              <div className="mb-0.5 font-bold text-sky-300">核心建议</div>
                              <div className="rounded-lg border border-sky-400/25 bg-sky-500/15 px-2 py-1.5 font-semibold text-slate-100">
                                {parsed.core}
                              </div>
                            </div>
                          )}
                          {parsed.steps.length > 0 && (
                            <div>
                              <div className="mb-0.5 font-bold text-sky-300">推荐步骤</div>
                              <ol className="space-y-0.5 pl-4 list-decimal text-slate-200">
                                {parsed.steps.map((step, idx) => (
                                  <li key={idx}>{step}</li>
                                ))}
                              </ol>
                            </div>
                          )}
                          {parsed.cautions.length > 0 && (
                            <div>
                              <div className="mb-0.5 font-bold text-amber-300">注意事项</div>
                              <div className="space-y-0.5 rounded-lg border border-amber-400/25 bg-amber-500/10 px-2 py-1.5 text-amber-200">
                                {parsed.cautions.map((caution, idx) => (
                                  <div key={idx} className="flex items-start gap-1">
                                    <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                                    <span>{caution}</span>
                                  </div>
                                ))}
                              </div>
                            </div>
                          )}
                        </>
                      ) : (
                        <div className="whitespace-pre-wrap break-words text-slate-200">
                          {answer.content}
                        </div>
                      )}
                    </div>
                    <div className="space-y-0.5 px-0.5 text-[10px] text-slate-400">
                      {formatAdvisorFooter({
                        model: answer.model,
                        latencyMs: answer.latencyMs,
                        promptTokens: answer.promptTokens,
                        completionTokens: answer.completionTokens,
                      }) && (
                        <div className="truncate">
                          {formatAdvisorFooter({
                            model: answer.model,
                            latencyMs: answer.latencyMs,
                            promptTokens: answer.promptTokens,
                            completionTokens: answer.completionTokens,
                          })}
                        </div>
                      )}
                      <div className="truncate">
                        对应：第 {answer.turn > 0 ? answer.turn : 1} 回合 ·{" "}
                        {answer.phase === "MULLIGAN" ? "换牌阶段" : "正式对局"}
                      </div>
                    </div>
                  </>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </DraggablePanel>
  );
};
