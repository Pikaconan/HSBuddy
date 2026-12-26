import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  BrainCircuit,
  Check,
  Copy,
  Loader2,
  RefreshCw,
  Sparkles,
  X,
} from "lucide-react";
import { api } from "../lib/tauri";
import {
  formatAdvisorFooter,
  parseReviewBlocks,
  splitInlineBold,
  type ReviewBlock,
} from "../lib/aiAdvisor";
import {
  CLASS_META,
  formatMetaOf,
  type MatchAiReview,
  type ReviewableMatchItem,
} from "../types/tracker";

interface AiReviewModalProps {
  match: ReviewableMatchItem;
  onClose: () => void;
  onReviewUpdated?: (matchId: string, hasReview: boolean) => void;
}

function renderInline(text: string): React.ReactNode {
  return splitInlineBold(text).map((seg, idx) =>
    seg.bold ? (
      <strong key={idx} className="font-semibold text-[var(--text-primary)]">
        {seg.text}
      </strong>
    ) : (
      <React.Fragment key={idx}>{seg.text}</React.Fragment>
    )
  );
}

function renderReviewBlock(block: ReviewBlock, idx: number): React.ReactNode {
  if (block.type === "heading") {
    const cls =
      block.level <= 2
        ? "mt-4 first:mt-0 text-base font-bold text-[var(--text-primary)]"
        : "mt-3 first:mt-0 text-sm font-bold text-[var(--text-primary)]";
    return (
      <h3 key={idx} className={cls}>
        {renderInline(block.text)}
      </h3>
    );
  }
  if (block.type === "list") {
    return (
      <ul key={idx} className="ml-4 list-disc space-y-1.5 text-xs leading-relaxed text-[var(--text-secondary)]">
        {block.items.map((item, i) => (
          <li key={i}>{renderInline(item)}</li>
        ))}
      </ul>
    );
  }
  if (block.type === "ordered") {
    return (
      <ol key={idx} className="ml-4 list-decimal space-y-1.5 text-xs leading-relaxed text-[var(--text-secondary)]">
        {block.items.map((item, i) => (
          <li key={i}>{renderInline(item)}</li>
        ))}
      </ol>
    );
  }
  return (
    <p key={idx} className="text-xs leading-relaxed text-[var(--text-secondary)]">
      {renderInline(block.text)}
    </p>
  );
}

export const AiReviewModal: React.FC<AiReviewModalProps> = ({ match, onClose, onReviewUpdated }) => {
  const [review, setReview] = useState<MatchAiReview | null>(null);
  const [loading, setLoading] = useState(true);
  const [generating, setGenerating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [pluginEnabled, setPluginEnabled] = useState<boolean | null>(null);
  const pluginEnabledRef = useRef<boolean | null>(null);
  const seqRef = useRef(0);
  const busyRef = useRef(true);
  const onReviewUpdatedRef = useRef(onReviewUpdated);
  onReviewUpdatedRef.current = onReviewUpdated;

  const timelineAvailable = match.hasTimeline !== false;

  const cancelInflight = useCallback(() => {
    if (!busyRef.current) return;
    busyRef.current = false;
    api.cancelAiAdvisorReview(match.matchId).catch(() => {});
  }, [match.matchId]);

  const generate = useCallback(
    async (force: boolean) => {
      if (!timelineAvailable) {
        setError("该局时间轴已滚出保留上限，当前仅支持只读查看已缓存复盘。");
        return;
      }
      if (pluginEnabledRef.current === false) {
        setError("AI 军师插件当前已关闭；如需生成新复盘请先在「扩展插件 → AI 军师」中开启插件。");
        return;
      }
      const seq = ++seqRef.current;
      busyRef.current = true;
      setGenerating(true);
      setError(null);
      try {
        const result = await api.generateMatchAiReview(match.matchId, force);
        if (seq !== seqRef.current) return;
        setReview(result);
        onReviewUpdatedRef.current?.(match.matchId, true);
      } catch (err) {
        if (seq !== seqRef.current) return;
        const message = String(err);
        if (!/取消/.test(message)) {
          setError(message || "生成复盘失败，请稍后重试");
        }
      } finally {
        if (seq === seqRef.current) {
          busyRef.current = false;
          setGenerating(false);
          setLoading(false);
        }
      }
    },
    [match.matchId, timelineAvailable]
  );

  useEffect(() => {
    let active = true;
    const seq = ++seqRef.current;
    busyRef.current = true;
    setLoading(true);
    setError(null);
    Promise.all([
      api.getMatchAiReview(match.matchId),
      api.getSettings().catch(() => null),
    ])
      .then(([cached, settings]) => {
        if (!active || seq !== seqRef.current) return;
        const enabled = Boolean(settings?.aiAdvisorEnabled);
        pluginEnabledRef.current = enabled;
        setPluginEnabled(enabled);
        if (cached) {
          // Cached reviews stay readable even when the plugin is disabled or
          // the timeline rolled out of the 50-match retention window.
          busyRef.current = false;
          setReview(cached);
          setLoading(false);
          return;
        }
        if (!timelineAvailable) {
          busyRef.current = false;
          setReview(null);
          setLoading(false);
          setError("该局时间轴已滚出保留上限，当前仅支持只读查看已缓存复盘。");
          return;
        }
        if (!enabled) {
          // Disabled: never start a network generation request.
          busyRef.current = false;
          setReview(null);
          setLoading(false);
          setError(
            "AI 军师插件当前已关闭，无法生成新的复盘；请先在「扩展插件 → AI 军师」中开启插件后再试。"
          );
          return;
        }
        // One-click review: generate immediately when no cache exists and enabled.
        void generate(false);
      })
      .catch((err) => {
        if (!active || seq !== seqRef.current) return;
        busyRef.current = false;
        setError(String(err) || "读取复盘缓存失败");
        setLoading(false);
      });
    return () => {
      active = false;
      seqRef.current += 1;
      // Closing/unmounting the modal must abort any in-flight review request.
      if (busyRef.current) {
        busyRef.current = false;
        api.cancelAiAdvisorReview(match.matchId).catch(() => {});
      }
    };
  }, [match.matchId, generate, timelineAvailable]);

  const handleClose = useCallback(() => {
    cancelInflight();
    onClose();
  }, [cancelInflight, onClose]);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") handleClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleClose]);

  const handleCopy = async () => {
    if (!review?.reviewMarkdown) return;
    try {
      await api.copyToClipboard(review.reviewMarkdown);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard failure
    }
  };

  const pCls = CLASS_META[match.playerClass] ?? CLASS_META.NEUTRAL;
  const oCls = CLASS_META[match.opponentClass] ?? CLASS_META.NEUTRAL;
  const fMeta = formatMetaOf(match.gameFormat);
  const blocks = review ? parseReviewBlocks(review.reviewMarkdown) : [];
  const busy = generating || loading;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm"
      onClick={(e) => {
        if (e.target === e.currentTarget) handleClose();
      }}
    >
      <div className="apple-card flex max-h-[86vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border border-[var(--border)] shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-[var(--border)] px-5 py-4">
          <div className="min-w-0 space-y-1.5">
            <div className="flex items-center gap-2">
              <BrainCircuit className="h-4.5 w-4.5 text-[var(--accent)]" />
              <h2 className="text-sm font-bold text-[var(--text-primary)]">AI 战后复盘</h2>
              <span
                className={`inline-block rounded-md px-2 py-0.5 text-[10px] font-bold ${
                  match.result === "WIN"
                    ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                    : match.result === "LOSS"
                      ? "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                      : "bg-zinc-500/15 text-zinc-600 dark:text-zinc-300"
                }`}
              >
                {match.result === "WIN" ? "胜" : match.result === "LOSS" ? "负" : "平"}
              </span>
              <span className={`inline-block rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${fMeta.badge}`}>
                {fMeta.zh}
              </span>
            </div>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-[var(--text-secondary)]">
              <span>
                <span style={{ color: pCls.color }} className="font-semibold">
                  {match.deckName || pCls.zh}
                </span>
                <span className="mx-1 opacity-60">vs</span>
                <span style={{ color: oCls.color }} className="font-semibold">
                  {oCls.zh}
                </span>
              </span>
              <span>{match.turns} 回合</span>
              <span>
                {new Date(match.playedAt * 1000).toLocaleString("zh-CN", {
                  month: "2-digit",
                  day: "2-digit",
                  hour: "2-digit",
                  minute: "2-digit",
                })}
              </span>
            </div>
          </div>
          <button
            type="button"
            onClick={handleClose}
            title="关闭"
            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-3 overflow-y-auto px-5 py-4">
          {loading || (generating && !review) ? (
            <div className="flex flex-col items-center justify-center gap-2.5 py-14 text-center">
              <Loader2 className="h-6 w-6 animate-spin text-[var(--accent)]" />
              <p className="text-xs font-medium text-[var(--text-primary)]">AI 正在复盘整局关键回合…</p>
              <p className="text-[11px] text-[var(--text-tertiary)]">
                正在读取脱敏回合时间轴并生成深度复盘，通常需要 10–40 秒
              </p>
            </div>
          ) : error && !review ? (
            <div className="space-y-3">
              <div
                role="alert"
                className="flex items-start gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-3 text-xs text-rose-700 dark:text-rose-200"
              >
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                <span className="break-words">{error}</span>
              </div>
              {pluginEnabled !== false && timelineAvailable && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void generate(false)}
                  className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold disabled:opacity-50"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  重试生成
                </button>
              )}
            </div>
          ) : review ? (
            <>
              {!timelineAvailable && (
                <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-[11px] text-amber-700 dark:text-amber-200">
                  该局时间轴已滚出保留上限，当前仅支持只读查看已缓存复盘。
                </div>
              )}
              {timelineAvailable && pluginEnabled === false && (
                <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-[11px] text-amber-700 dark:text-amber-200">
                  当前为只读缓存复盘：AI 军师插件已关闭，重新生成需先启用插件。
                </div>
              )}
              {error && (
                <div
                  role="alert"
                  className="flex items-start gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-[11px] text-amber-700 dark:text-amber-200"
                >
                  <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                  <span className="break-words">{error}</span>
                </div>
              )}
              {blocks.length > 0 ? (
                <div className="space-y-2.5 rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)]/60 p-4">
                  {blocks.map(renderReviewBlock)}
                </div>
              ) : (
                <pre className="whitespace-pre-wrap break-words rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)]/60 p-4 font-sans text-xs leading-relaxed text-[var(--text-secondary)]">
                  {review.reviewMarkdown}
                </pre>
              )}
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-[var(--text-tertiary)]">
                <Sparkles className="h-3 w-3" />
                <span>{formatAdvisorFooter({ model: review.model, promptTokens: review.promptTokens, completionTokens: review.completionTokens })}</span>
                <span>·</span>
                <span>{review.cached ? "缓存结果" : "刚刚生成"}</span>
                <span>·</span>
                <span>{new Date(review.createdAt * 1000).toLocaleString("zh-CN")}</span>
              </div>
            </>
          ) : (
            <p className="py-6 text-center text-xs text-[var(--text-tertiary)]">暂无可展示的复盘内容</p>
          )}
        </div>

        {/* Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border)] px-5 py-3">
          <div className="text-[11px] text-[var(--text-tertiary)]">
            复盘基于本局脱敏回合时间轴生成，仅保存在本地数据库
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={!review || busy}
              onClick={() => void handleCopy()}
              className="apple-btn-secondary inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            >
              {copied ? <Check className="h-3.5 w-3.5 text-emerald-500" /> : <Copy className="h-3.5 w-3.5" />}
              {copied ? "已复制" : "复制复盘"}
            </button>
            <button
              type="button"
              disabled={busy || pluginEnabled === false || !timelineAvailable}
              title={
                !timelineAvailable
                  ? "该局时间轴已滚出保留上限，仅支持只读查看"
                  : pluginEnabled === false
                    ? "请先在「扩展插件 → AI 军师」中启用插件"
                    : undefined
              }
              onClick={() => void generate(true)}
              className="apple-btn-primary inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold disabled:opacity-50"
            >
              {generating ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" />
              )}
              {generating ? "正在重新生成…" : "重新生成"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
