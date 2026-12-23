import React, { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronUp,
  Sparkles,
  TrendingUp,
  Zap,
} from "lucide-react";
import {
  isHearthPilotManualActionEnabled,
  isHearthPilotMatchSupported,
} from "../lib/hearthpilot";
import { api } from "../lib/tauri";
import type {
  AppSettings,
  GameStateSnapshot,
  HearthPilotState,
} from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import type { OverlayTargets } from "./targets";

interface HearthPilotPanelProps
  extends Pick<OverlayTargets, "registerInteractiveTarget" | "registerScrollContainer"> {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  settings: AppSettings | null;
  hpState: HearthPilotState | null;
  visible: boolean;
}

export const HearthPilotPanel: React.FC<HearthPilotPanelProps> = ({
  controls,
  state,
  settings,
  hpState,
  visible,
  registerInteractiveTarget,
  registerScrollContainer,
}) => {
  const { locked } = controls;
  const [collapsed, setCollapsed] = useState(false);
  const [profileMenuOpen, setProfileMenuOpen] = useState(false);
  const [busyCmd, setBusyCmd] = useState<string | null>(null);
  const profileDropdownRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!profileMenuOpen) return;
    const onMouseDown = (ev: MouseEvent) => {
      const node = ev.target as Node | null;
      if (node && profileDropdownRef.current?.contains(node)) return;
      setProfileMenuOpen(false);
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setProfileMenuOpen(false);
    };
    const onBlur = () => setProfileMenuOpen(false);
    window.addEventListener("mousedown", onMouseDown, true);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("mousedown", onMouseDown, true);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", onBlur);
    };
  }, [profileMenuOpen]);

  const enabled = Boolean(settings?.hearthpilotEnabled);
  const isStandard = isHearthPilotMatchSupported(state?.gameFormat);
  const manualActionsEnabled = isHearthPilotManualActionEnabled({
    locked,
    gameFormat: state?.gameFormat,
    pausedReason: hpState?.pausedReason,
    busy: busyCmd !== null,
  });

  // In locked mode: only show during Standard matches when plugin is enabled.
  // Non-Standard modes (Wild / Brawl / Battlegrounds / FT_UNKNOWN etc.) stay
  // silently hidden. In unlocked layout-edit mode: show whenever plugin is
  // enabled so the user can position it, but manual actions stay disabled.
  if (!enabled) return null;
  if (locked && (!visible || !isStandard)) return null;

  const dotCls =
    hpState?.dotColor === "emerald"
      ? "bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.75)]"
      : hpState?.dotColor === "rose"
        ? "bg-rose-500 shadow-[0_0_6px_rgba(244,63,94,0.75)]"
        : "bg-amber-400 shadow-[0_0_6px_rgba(251,191,36,0.75)]";

  const winrateColorCls =
    hpState?.winrate.tone === "good"
      ? "text-emerald-300"
      : hpState?.winrate.tone === "mid"
        ? "text-amber-300"
        : hpState?.winrate.tone === "bad"
          ? "text-rose-400"
          : "text-slate-300";

  const runAction = async (
    action: "advise" | "winrate" | "select_profile",
    value?: string
  ) => {
    setBusyCmd(action);
    try {
      await api.hearthPilotAction(action, value);
    } catch {
      // Backend emits error footer state
    } finally {
      setBusyCmd(null);
    }
  };

  const handleSelectProfile = (profileId: string) => {
    setProfileMenuOpen(false);
    void runAction("select_profile", profileId);
  };

  const title = hpState?.title || "HearthPilot 助手";
  const activeProfileLabel = hpState?.activeProfileLabel || "跟随 HearthLens 卡组";
  const profiles = hpState?.profiles ?? [];
  const posteriorText = hpState?.posteriorText || "等待炉石对局";
  const winrateText = hpState?.winrate.text || "预估胜率：--";
  const footerText =
    hpState?.footer || (locked ? "等待模型就绪…" : "布局预览 · 拖动调整 HearthPilot 浮窗位置");

  return (
    <DraggablePanel
      panelKey="hearthpilotPanel"
      {...controls}
      title="HearthPilot 助手"
    >
      <div className="w-[336px] rounded-2xl text-xs">
        {/* Header Bar */}
        <div className="flex items-center justify-between gap-2 border-b border-white/10 px-3 py-2">
          <div className="flex items-center gap-2 min-w-0">
            <span className={`h-2 w-2 shrink-0 rounded-full ${dotCls}`} />
            <span className="font-bold text-slate-100 truncate">{title}</span>
            {collapsed && hpState?.winrate.winProb != null && (
              <span className={`text-[11px] font-semibold shrink-0 ${winrateColorCls}`}>
                {(hpState.winrate.winProb * 100).toFixed(1)}%
              </span>
            )}
          </div>
          <button
            ref={registerInteractiveTarget("hp-collapse-btn")}
            type="button"
            onClick={() => {
              setProfileMenuOpen(false);
              setCollapsed((v) => !v);
            }}
            title={collapsed ? "展开 HearthPilot 建议" : "折叠收起"}
            className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md border border-white/10 bg-white/5 hover:bg-white/15 text-slate-300 transition cursor-pointer"
          >
            {collapsed ? (
              <ChevronDown className="h-3.5 w-3.5" />
            ) : (
              <ChevronUp className="h-3.5 w-3.5" />
            )}
          </button>
        </div>

        {!collapsed && (
          <div className="p-2.5 space-y-2">
            {/* Control Toolbar: Profile selector + Advise + Winrate */}
            <div className="flex items-center gap-1.5">
              <div ref={profileDropdownRef} className="relative flex-1 min-w-0">
                <button
                  ref={registerInteractiveTarget("hp-profile-btn")}
                  type="button"
                  onClick={() => setProfileMenuOpen((v) => !v)}
                  title="切换 HearthPilot 卡组配置"
                  className="flex w-full items-center justify-between gap-1 rounded-lg border border-amber-400/25 bg-white/10 hover:bg-white/15 px-2 py-1 text-[11px] font-semibold text-amber-200 transition cursor-pointer"
                >
                  <span className="truncate">{activeProfileLabel}</span>
                  <ChevronDown className="h-3 w-3 shrink-0 opacity-80" />
                </button>
                {profileMenuOpen && (
                  <div
                    ref={registerInteractiveTarget("hp-profile-menu")}
                    data-no-drag="true"
                    className="absolute left-0 top-full mt-1 z-50 max-h-48 w-56 overflow-y-auto rounded-xl border border-white/15 bg-slate-950/95 p-1 shadow-2xl backdrop-blur-xl"
                  >
                    {profiles.length === 0 ? (
                      <div className="px-2 py-1.5 text-[11px] text-slate-400">
                        暂无可选配置（等待引擎就绪）
                      </div>
                    ) : (
                      profiles.map((p) => {
                        const active = p.id === hpState?.activeProfile;
                        return (
                          <button
                            key={p.id}
                            type="button"
                            onClick={() => handleSelectProfile(p.id)}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-[11px] transition cursor-pointer ${
                              active
                                ? "bg-sky-500/25 text-amber-200 font-semibold"
                                : "text-slate-200 hover:bg-white/10"
                            }`}
                          >
                            <span className="truncate">
                              {active ? "✓ " : ""}
                              {p.label}
                              {!p.hasModel ? " (待配置模型)" : ""}
                            </span>
                          </button>
                        );
                      })
                    )}
                  </div>
                )}
              </div>

              <button
                ref={registerInteractiveTarget("hp-advise-btn")}
                type="button"
                disabled={!manualActionsEnabled}
                onClick={() => void runAction("advise")}
                title={
                  locked
                    ? "手动重新分析当前局面"
                    : "布局预览模式下不可操作"
                }
                className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-white/15 bg-white/10 hover:bg-white/15 px-2 py-1 text-[11px] font-medium text-slate-100 transition cursor-pointer disabled:opacity-50"
              >
                <Sparkles className="h-3 w-3 text-sky-300" />
                分析
              </button>

              <button
                ref={registerInteractiveTarget("hp-winrate-btn")}
                type="button"
                disabled={!manualActionsEnabled}
                onClick={() => void runAction("winrate")}
                title={
                  locked ? "评估当前局面胜率" : "布局预览模式下不可操作"
                }
                className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-white/15 bg-white/10 hover:bg-white/15 px-2 py-1 text-[11px] font-medium text-slate-100 transition cursor-pointer disabled:opacity-50"
              >
                <TrendingUp className="h-3 w-3 text-emerald-300" />
                胜率
              </button>
            </div>

            {/* Opponent Inference / Stage Pill */}
            <div className="rounded-lg border border-white/10 bg-black/30 px-2.5 py-1.5 text-[11px] leading-snug text-sky-200">
              {posteriorText}
            </div>

            {/* Winrate Pill */}
            <div
              className={`rounded-lg border border-white/10 bg-black/30 px-2.5 py-1 text-[11px] font-semibold ${winrateColorCls}`}
            >
              {winrateText}
            </div>

            {/* Lethal Banner */}
            {hpState?.lethalBanner && (
              <div
                className="flex items-center gap-1.5 rounded-lg bg-rose-600 px-2.5 py-1.5 text-[11px] font-bold shadow-md"
                style={{ color: "#ffffff" }}
              >
                <Zap className="h-3.5 w-3.5 shrink-0" />
                <span>{hpState.lethalBanner}</span>
              </div>
            )}

            {/* Main Advice Content Area (scrollable via Win32 pass-through wheel too) */}
            <div
              ref={registerScrollContainer("hearthpilot-body")}
              className="max-h-[260px] overflow-y-auto rounded-xl border border-white/10 bg-black/30 p-2.5 text-[11px] leading-relaxed space-y-2"
            >
              {hpState?.responseKind === "mulligan" && hpState.mulligan && (
                <div className="space-y-2">
                  <div>
                    <div className="font-bold text-sky-300 mb-0.5">建议保留：</div>
                    {hpState.mulligan.keep.length > 0 ? (
                      <div className="space-y-0.5 pl-1.5">
                        {hpState.mulligan.keep.map((c, idx) => (
                          <div key={`${c.cardId}-${idx}`} className="font-semibold text-emerald-300">
                            ✓ {c.name} ({c.cost}费)
                          </div>
                        ))}
                      </div>
                    ) : (
                      <div className="pl-1.5 text-slate-400">（无）</div>
                    )}
                  </div>
                  <div>
                    <div className="font-bold text-sky-300 mb-0.5">建议换掉：</div>
                    {hpState.mulligan.replace.length > 0 ? (
                      <div className="space-y-0.5 pl-1.5">
                        {hpState.mulligan.replace.map((c, idx) => (
                          <div key={`${c.cardId}-${idx}`} className="text-slate-300">
                            ✕ {c.name} ({c.cost}费)
                          </div>
                        ))}
                      </div>
                    ) : (
                      <div className="pl-1.5 text-slate-400">（无）</div>
                    )}
                  </div>
                </div>
              )}

              {hpState?.responseKind === "choose" && hpState.choose && (
                <div className="space-y-1">
                  <div className="font-bold text-sky-300">推荐选择：</div>
                  <div className="space-y-1 pl-1">
                    {hpState.choose.options.map((opt) => (
                      <div
                        key={`${opt.cardId}-${opt.index}`}
                        className={
                          opt.isBest
                            ? "font-bold text-emerald-300"
                            : "text-slate-300"
                        }
                      >
                        <span>
                          {opt.isBest ? "★ 推荐选：" : `${opt.index}. `}
                          {opt.name} ({opt.cost}费)
                        </span>
                        {opt.lethal && (
                          <span className="ml-1.5 font-bold text-rose-400">
                            ⚡可斩杀！
                          </span>
                        )}
                        {opt.scoreText && (
                          <span className="ml-1.5 text-[10px] opacity-85">
                            ({opt.scoreText})
                          </span>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {hpState?.responseKind === "advise" && hpState.advise && (
                <div className="space-y-2">
                  {hpState.advise.metaLine && (
                    <div className="text-[10px] text-slate-400">
                      {hpState.advise.metaLine}
                    </div>
                  )}

                  {hpState.advise.rerankerChanged && (
                    <div className="rounded-md border border-amber-400/30 bg-amber-500/15 px-2 py-0.5 text-[10px] font-semibold text-amber-200">
                      ★ 已启用卡牌模型重排（修正了原版搜索首选）
                    </div>
                  )}

                  {hpState.advise.nextStep && (
                    <div>
                      <div className="font-bold text-sky-300">▶ 当前推荐下一步：</div>
                      <div className="mt-0.5 pl-1.5 text-xs font-bold text-emerald-300">
                        {hpState.advise.nextStep}
                      </div>
                    </div>
                  )}

                  {hpState.advise.followUps.length > 0 && (
                    <div>
                      <div className="font-bold text-sky-300">本回合后续建议：</div>
                      <div className="mt-0.5 space-y-0.5 pl-1.5 text-slate-200">
                        {hpState.advise.followUps.map((f) => (
                          <div key={f.index}>
                            {f.index}. {f.text}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {hpState.advise.candidates.length > 0 && (
                    <div>
                      <div className="font-bold text-sky-300">本步候选（Top 3）：</div>
                      <div className="mt-0.5 space-y-0.5 pl-1.5 text-slate-300">
                        {hpState.advise.candidates.map((c, idx) => (
                          <div
                            key={idx}
                            className={c.isBest ? "text-slate-100 font-medium" : ""}
                          >
                            · {c.text}{" "}
                            <span className="text-[10px] opacity-80">({c.scoreText})</span>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {hpState.advise.warnings.length > 0 && (
                    <div className="space-y-0.5 rounded-lg border border-amber-400/30 bg-amber-500/10 px-2 py-1.5 text-amber-200">
                      {hpState.advise.warnings.map((w, idx) => (
                        <div key={idx} className="flex items-start gap-1">
                          <AlertTriangle className="h-3 w-3 shrink-0 mt-0.5" />
                          <span>{w}</span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}

              {(!hpState || hpState.responseKind === "none") && (
                <div className="py-2 text-center text-slate-400">
                  {hpState?.lastError
                    ? hpState.lastError
                    : "进入标准模式对局后自动输出换牌、发现与回合建议"}
                </div>
              )}
            </div>

            {/* Footer Status Bar */}
            <div className="truncate px-0.5 text-[10px] text-slate-400" title={footerText}>
              {footerText}
            </div>
          </div>
        )}
      </div>
    </DraggablePanel>
  );
};
