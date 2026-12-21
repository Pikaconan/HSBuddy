import { useMemo } from "react";
import { BarChart3, Check, ChevronDown, Globe, RefreshCw } from "lucide-react";
import { api } from "../lib/tauri";
import {
  MULLIGAN_RANK_OPTIONS,
  formatGamesCount,
  formatImpact,
  formatMulliganScope,
  getMulliganRankLabel,
  getMulliganVerdict,
  impactTextClass,
} from "../lib/mulligan";
import {
  cardTileUrl,
  type GameStateSnapshot,
  type MulliganCardStat,
  type MulliganLookupResult,
  type ResolvedDeckCard,
} from "../types/tracker";
import { DraggablePanel, type PanelControls } from "./DraggablePanel";
import { type OverlayTargets } from "./targets";

export interface RefreshNote {
  status: "cf_challenge" | "not_ready" | "error";
  text: string;
}

interface MulliganPanelProps extends Pick<OverlayTargets, "registerInteractiveTarget" | "registerTarget"> {
  controls: PanelControls;
  state: GameStateSnapshot | null;
  openingHandCards: ResolvedDeckCard[];
  mulliganLookup: MulliganLookupResult | null;
  mulliganRefreshNote: RefreshNote | null;
  mulliganRank: string;
  mulliganRankMenuOpen: boolean;
  handleSelectMulliganRank: (rank: string) => void;
  onToggleMenu: () => void;
  onRetry: () => void;
}

export function MulliganPanel({
  controls, state, openingHandCards, mulliganLookup, mulliganRefreshNote, mulliganRank,
  mulliganRankMenuOpen, handleSelectMulliganRank, onToggleMenu, onRetry,
  registerInteractiveTarget, registerTarget,
}: MulliganPanelProps) {
  const { locked } = controls;
  const mulliganStatIndex = useMemo(() => {
    const byDbf = new Map<number, MulliganCardStat>();
    const byCardId = new Map<string, MulliganCardStat>();
    for (const c of mulliganLookup?.guide?.cards ?? []) {
      if (c.dbfId > 0) byDbf.set(c.dbfId, c);
      if (c.cardId) byCardId.set(c.cardId, c);
    }
    return { byDbf, byCardId };
  }, [mulliganLookup]);

  const effectiveMulliganNote = useMemo(() => {
    if (mulliganRefreshNote) return mulliganRefreshNote;
    const rs = mulliganLookup?.refreshState;
    if (rs === "cf_challenge" || rs === "not_ready" || rs === "error") {
      return {
        status: rs as "cf_challenge" | "not_ready" | "error",
        text: mulliganLookup?.refreshMessage || "",
      };
    }
    return null;
  }, [mulliganRefreshNote, mulliganLookup]);

  const inMulliganDecision = Boolean(
    state?.inGame && state.phase === "MULLIGAN" && !state.localMulliganDone
  );

  const shouldShowMulliganPanel =
    ((inMulliganDecision &&
      (Boolean(mulliganLookup?.guide && mulliganLookup.guide.cards.length > 0) ||
        Boolean(mulliganLookup?.refreshingMatchup) ||
        Boolean(mulliganLookup?.linkedSourceKey) ||
        Boolean(effectiveMulliganNote))) ||
      !locked);

  if (!shouldShowMulliganPanel) return null;
  return (
    <DraggablePanel
      panelKey="mulliganGuide"
      {...controls}
      title="起手留牌建议"
    >
      <div className="w-[264px] rounded-2xl">
        <div className="relative border-b border-white/10 px-2.5 py-2 space-y-1">
          <div className="flex items-center justify-between gap-1.5">
            <div className="flex items-center gap-1.5 min-w-0">
              <BarChart3 className="h-3.5 w-3.5 shrink-0 text-emerald-300" />
              <span className="text-xs font-bold text-slate-100 truncate">
                起手留牌建议
              </span>
            </div>
            <div className="relative shrink-0">
              <button
                ref={registerInteractiveTarget("mulligan-rank-btn")}
                type="button"
                onClick={onToggleMenu}
                title="切换留牌数据段位"
                className="inline-flex items-center gap-0.5 rounded-md border border-white/15 bg-white/10 hover:bg-white/15 px-1.5 py-0.5 text-[10px] font-semibold text-sky-200 transition cursor-pointer"
              >
                <span>{getMulliganRankLabel(mulliganRank, true)}</span>
                <ChevronDown className="h-2.5 w-2.5 opacity-80" />
              </button>
              {mulliganRankMenuOpen && (
                <div
                  ref={registerInteractiveTarget("mulligan-rank-menu")}
                  data-no-drag="true"
                  className="absolute right-0 top-full mt-1 z-40 w-28 rounded-xl border border-white/15 bg-slate-950/95 p-1 shadow-2xl backdrop-blur-xl"
                >
                  {MULLIGAN_RANK_OPTIONS.map((opt) => {
                    const active = opt.id === mulliganRank;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => handleSelectMulliganRank(opt.id)}
                        className={`flex w-full items-center justify-between rounded-lg px-2 py-1 text-left text-[10px] transition cursor-pointer ${
                          active
                            ? "bg-sky-500/25 font-bold text-sky-200"
                            : "text-slate-300 hover:bg-white/10 hover:text-white"
                        }`}
                      >
                        <span>{opt.label}</span>
                        {active && <Check className="h-2.5 w-2.5 text-sky-300" />}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
          <div className="flex items-center justify-between gap-1.5 text-[10px]">
            {mulliganLookup?.guide ? (
              <span className="truncate text-slate-300">
                {formatMulliganScope(mulliganLookup.guide)}
              </span>
            ) : (
              <span className="truncate text-slate-400">
                {inMulliganDecision
                  ? "当前分段暂未缓存"
                  : "换牌阶段自动显示"}
              </span>
            )}
            {mulliganLookup?.refreshingMatchup ? (
              <span className="inline-flex items-center gap-1 shrink-0 rounded bg-sky-500/20 px-1.5 py-0.5 text-[9px] text-sky-200">
                <RefreshCw className="h-2.5 w-2.5 animate-spin" />
                同步中
              </span>
            ) : effectiveMulliganNote ? (
              <button
                ref={registerInteractiveTarget("mulligan-retry-btn")}
                type="button"
                onClick={onRetry}
                title={effectiveMulliganNote.text}
                className="inline-flex items-center gap-1 shrink-0 rounded bg-amber-500/20 px-1.5 py-0.5 text-[9px] text-amber-200 hover:bg-amber-500/30 transition cursor-pointer"
              >
                <RefreshCw className="h-2.5 w-2.5" />
                {effectiveMulliganNote.status === "cf_challenge"
                  ? "需人机验证·重试"
                  : effectiveMulliganNote.status === "not_ready"
                    ? "未验证·重试"
                    : "刷新失败·重试"}
              </button>
            ) : null}
          </div>
        </div>

        {inMulliganDecision ? (
          <div className="p-2 space-y-1.5">
            {effectiveMulliganNote &&
              (effectiveMulliganNote.status === "cf_challenge" ||
                effectiveMulliganNote.status === "not_ready") && (
                <div className="rounded-xl border border-amber-400/35 bg-amber-500/12 px-2.5 py-2 text-[10px] leading-relaxed text-amber-100 space-y-1">
                  <div className="font-bold text-amber-200">
                    {effectiveMulliganNote.status === "cf_challenge"
                      ? "需要手动通过 Cloudflare 人机验证"
                      : "需先在「环境卡组」完成一次验证"}
                  </div>
                  <div className="text-amber-100/90 space-y-0.5">
                    <div>1. 点击下方按钮前往主窗口「环境卡组」</div>
                    <div>2. 在页面中完成 Cloudflare 人机验证</div>
                    <div>3. 完成后切回游戏自动刷新（或点右上角「重试」）</div>
                  </div>
                  <button
                    ref={registerInteractiveTarget("mulligan-open-meta-btn")}
                    type="button"
                    onClick={() => void api.openMainTab("meta")}
                    className="mt-1 flex w-full items-center justify-center gap-1.5 rounded-lg bg-amber-400/25 border border-amber-300/45 px-2.5 py-1.5 text-[10px] font-bold text-amber-100 hover:bg-amber-400/35 transition cursor-pointer"
                  >
                    <Globe className="h-3 w-3 shrink-0" />
                    一键前往「环境卡组」过验证
                  </button>
                </div>
              )}
            {openingHandCards.length === 0 ? (
              <div className="py-3 text-center text-[11px] text-slate-400">
                等待读取起手手牌...
              </div>
            ) : !mulliganLookup?.guide ? (
              <div className="py-2.5 text-center text-[11px] text-sky-200">
                {mulliganLookup?.refreshingMatchup
                  ? `正在拉取「${getMulliganRankLabel(mulliganRank)}」留牌数据...`
                  : effectiveMulliganNote &&
                      (effectiveMulliganNote.status === "cf_challenge" ||
                        effectiveMulliganNote.status === "not_ready")
                    ? `当前「${getMulliganRankLabel(mulliganRank)}」尚无本地缓存，按上方步骤完成验证即可加载`
                    : `「${getMulliganRankLabel(mulliganRank)}」暂未缓存，可切换其他段位或在卡组库同步`}
              </div>
            ) : (
              openingHandCards.map((c) => {
                const stat =
                  mulliganStatIndex.byDbf.get(c.dbfId) ??
                  mulliganStatIndex.byCardId.get(c.cardId);
                const verdict = getMulliganVerdict(stat);
                const showKeptLine =
                  stat != null && stat.keptImpact != null && stat.keptSamples >= 20;
                return (
                  <div
                    key={`mg-${c.cardId}-${c.dbfId}`}
                    ref={registerTarget(`mg-${c.cardId}-${c.dbfId}`, {
                      kind: "card",
                      cardId: c.cardId,
                      name: c.name,
                      cost: c.cost,
                      text: c.text,
                      isHandCard: true,
                    })}
                    className="relative overflow-hidden rounded-xl border border-white/12 bg-slate-900/75 px-2 py-1.5 space-y-1"
                  >
                    <div
                      className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-30 bg-cover bg-center"
                      style={{
                        backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(c.cardId)})`,
                      }}
                    />
                    <div className="relative flex items-center justify-between gap-1.5">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded bg-sky-500/35 text-[10px] font-bold text-sky-100">
                          {c.cost}
                        </span>
                        <span className="truncate text-[11px] font-semibold text-slate-100">
                          {c.name}
                        </span>
                        {c.count > 1 && (
                          <span className="shrink-0 rounded bg-white/15 px-1 text-[9px] font-bold text-amber-200">
                            ×{c.count}
                          </span>
                        )}
                      </div>
                      <span
                        className={`shrink-0 rounded-md border px-1.5 py-0.5 text-[10px] font-bold ${verdict.overlayBadgeClass}`}
                      >
                        {verdict.label}
                      </span>
                    </div>

                    <div className="relative pl-6 space-y-0.5 text-[10px] leading-snug">
                      {stat && stat.mulliganImpact != null ? (
                        <>
                          <div className="text-slate-300">
                            起手胜率影响{" "}
                            <span
                              className={`font-mono font-bold ${impactTextClass(stat.mulliganImpact, true)}`}
                            >
                              {formatImpact(stat.mulliganImpact)}
                            </span>
                            <span className="text-slate-400">
                              （{formatGamesCount(stat.mulliganSamples)}）
                            </span>
                          </div>
                          {showKeptLine && (
                            <div className="text-slate-400">
                              主动留牌影响{" "}
                              <span
                                className={`font-mono font-semibold ${impactTextClass(stat.keptImpact, true)}`}
                              >
                                {formatImpact(stat.keptImpact)}
                              </span>
                              <span>（{formatGamesCount(stat.keptSamples)}）</span>
                            </div>
                          )}
                        </>
                      ) : (
                        <div className="text-slate-400">暂无该卡缓存数据</div>
                      )}
                    </div>
                  </div>
                );
              })
            )}
            {mulliganLookup?.guide && !mulliganLookup.exactMatch && (
              <div className="pt-0.5 text-center text-[9px] text-slate-400">
                当前对阵样本不足，已自动使用 {formatMulliganScope(mulliganLookup.guide)} 数据
              </div>
            )}
            {mulliganLookup?.guide &&
              mulliganLookup.exactMatch &&
              mulliganLookup.linkedSourceKey?.startsWith("deck:") &&
              mulliganLookup.guide.sourceKey.startsWith("arch:") && (
                <div className="pt-0.5 text-center text-[9px] text-slate-400">
                  单套构筑对阵样本不足，已自动使用同原型对阵数据
                </div>
              )}
          </div>
        ) : (
          <div className="p-2 space-y-1.5 text-[11px] text-slate-300">
            <div className="rounded-lg border border-white/10 bg-slate-900/60 px-2 py-1.5 space-y-0.5">
              <div className="flex items-center justify-between">
                <span className="font-medium text-slate-100">示例：起手核心牌</span>
                <span className="rounded border border-emerald-400/45 bg-emerald-500/25 px-1.5 py-0.5 text-[9px] font-bold text-emerald-200">
                  必留
                </span>
              </div>
              <div className="text-[10px] text-slate-300">
                起手胜率影响{" "}
                <span className="font-mono font-bold text-emerald-300">+4.2%</span>
                <span className="text-slate-400">（5,653局）</span>
              </div>
              <div className="text-[10px] text-slate-400">
                主动留牌影响{" "}
                <span className="font-mono font-semibold text-emerald-300">+4.2%</span>
                <span>（3,532局）</span>
              </div>
            </div>
            <div className="rounded-lg border border-white/10 bg-slate-900/60 px-2 py-1.5 space-y-0.5">
              <div className="flex items-center justify-between">
                <span className="font-medium text-slate-100">示例：高费后期牌</span>
                <span className="rounded border border-rose-400/40 bg-rose-500/20 px-1.5 py-0.5 text-[9px] font-bold text-rose-200">
                  建议换
                </span>
              </div>
              <div className="text-[10px] text-slate-300">
                起手胜率影响{" "}
                <span className="font-mono font-bold text-rose-300">-3.8%</span>
                <span className="text-slate-400">（1,420局）</span>
              </div>
            </div>
            <div className="text-[10px] text-slate-400">
              在「卡组库」同步驴子网留牌数据后，进入换牌阶段自动展示
            </div>
          </div>
        )}
      </div>
    </DraggablePanel>
  );
}
