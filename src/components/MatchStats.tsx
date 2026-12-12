import React, { useEffect, useMemo, useState } from "react";
import {
  Award,
  BarChart3,
  Check,
  Clock,
  Copy,
  Film,
  Flame,
  FolderOpen,
  Layers,
  Minimize2,
  Pin,
  PinOff,
  Play,
  RefreshCw,
  Swords,
  Trash2,
  TrendingUp,
} from "lucide-react";
import { api } from "../lib/tauri";
import {
  CLASS_META,
  formatMetaOf,
  type DailyReportItem,
  type DailyReportOverview,
  type MatchRecord,
  type MatchStatsOverview,
  type RecorderStatus,
  type RecordingStorageSummary,
} from "../types/tracker";
import { ReplayVideoModal, formatBytes, formatTime } from "./ReplayVideoModal";

type FormatFilter = "ALL" | "STANDARD" | "WILD" | "CASUAL" | "OTHER";
type DateRangeFilter = "ALL" | "TODAY" | "7D";
type ResultFilter = "ALL" | "WIN" | "LOSS";

interface Props {
  stats: MatchStatsOverview | null;
  matches: MatchRecord[];
  recorderStatus: RecorderStatus | null;
  storageSummary: RecordingStorageSummary | null;
  maxRecordingCount: number;
  onRefresh: () => void;
}

function formatDurationHuman(sec: number): string {
  const s = Math.max(0, Math.round(sec));
  if (s === 0) return "--";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${String(r).padStart(2, "0")}s`;
  return `${r}s`;
}

function formatDurationMMSS(sec: number): string {
  const s = Math.max(0, Math.round(sec));
  if (s <= 0) return "--";
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

export const MatchStats: React.FC<Props> = ({
  stats: allStats,
  matches,
  recorderStatus,
  storageSummary,
  maxRecordingCount,
  onRefresh,
}) => {
  const [formatFilter, setFormatFilter] = useState<FormatFilter>("ALL");
  const [reportDays, setReportDays] = useState<7 | 30>(7);
  const [filteredStats, setFilteredStats] = useState<MatchStatsOverview | null>(allStats);
  const [dailyReport, setDailyReport] = useState<DailyReportOverview | null>(null);
  const [hoveredDay, setHoveredDay] = useState<DailyReportItem | null>(null);
  const [copiedReport, setCopiedReport] = useState(false);

  const [dateRangeFilter, setDateRangeFilter] = useState<DateRangeFilter>("ALL");
  const [deckFilter, setDeckFilter] = useState<string>("ALL");
  const [resultFilter, setResultFilter] = useState<ResultFilter>("ALL");

  const [activeReplayMatch, setActiveReplayMatch] = useState<MatchRecord | null>(null);
  const [rowMessage, setRowMessage] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    const fmtParam = formatFilter === "ALL" ? null : formatFilter;

    if (formatFilter === "ALL") {
      setFilteredStats(allStats);
    } else {
      api
        .getMatchStats(formatFilter)
        .then((res) => {
          if (active) setFilteredStats(res);
        })
        .catch(console.error);
    }

    api
      .getDailyReport(reportDays, fmtParam)
      .then((rep) => {
        if (active) {
          setDailyReport(rep);
          setHoveredDay(null);
        }
      })
      .catch(console.error);

    return () => {
      active = false;
    };
  }, [formatFilter, reportDays, allStats, matches.length]);

  const stats = formatFilter === "ALL" ? allStats : filteredStats;

  const formatCounts = useMemo(() => {
    const byFormat = allStats?.byFormat ?? [];
    const map: Record<
      string,
      { games: number; wins: number; losses: number; ties: number; winRate: number; avgDurationSec: number }
    > = {};
    let total = 0;
    let otherGames = 0;
    for (const f of byFormat) {
      const key = f.gameFormat.toUpperCase();
      const games = f.wins + f.losses + f.ties;
      total += games;
      map[key] = {
        games,
        wins: f.wins,
        losses: f.losses,
        ties: f.ties,
        winRate: f.winRate,
        avgDurationSec: f.avgDurationSec ?? 0,
      };
      if (key !== "STANDARD" && key !== "WILD" && key !== "CASUAL") {
        otherGames += games;
      }
    }
    return { map, total, otherGames };
  }, [allStats]);

  const formatFilteredMatches = useMemo(() => {
    if (formatFilter === "ALL") return matches;
    if (formatFilter === "OTHER") {
      return matches.filter((m) => {
        const f = (m.gameFormat || "STANDARD").toUpperCase();
        return f !== "STANDARD" && f !== "WILD" && f !== "CASUAL";
      });
    }
    return matches.filter(
      (m) => (m.gameFormat || "STANDARD").toUpperCase() === formatFilter
    );
  }, [matches, formatFilter]);

  const availableDeckNames = useMemo(() => {
    const set = new Set<string>();
    for (const m of formatFilteredMatches) {
      const name = m.deckName || (CLASS_META[m.playerClass]?.zh ?? m.playerClass);
      if (name) set.add(name);
    }
    return Array.from(set).sort();
  }, [formatFilteredMatches]);

  const filteredMatches = useMemo(() => {
    const now = new Date();
    const todayStartSec = Math.floor(
      new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() / 1000
    );
    const sevenDaysAgoSec = todayStartSec - 6 * 86400;

    return formatFilteredMatches.filter((m) => {
      if (dateRangeFilter === "TODAY" && m.playedAt < todayStartSec) return false;
      if (dateRangeFilter === "7D" && m.playedAt < sevenDaysAgoSec) return false;
      if (resultFilter !== "ALL" && m.result !== resultFilter) return false;
      if (deckFilter !== "ALL") {
        const name = m.deckName || (CLASS_META[m.playerClass]?.zh ?? m.playerClass);
        if (name !== deckFilter) return false;
      }
      return true;
    });
  }, [formatFilteredMatches, dateRangeFilter, deckFilter, resultFilter]);

  const filterTabs: { id: FormatFilter; label: string; count: number }[] = useMemo(() => {
    const base: { id: FormatFilter; label: string; count: number }[] = [
      { id: "ALL", label: "全部模式", count: formatCounts.total },
      { id: "STANDARD", label: "标准", count: formatCounts.map.STANDARD?.games ?? 0 },
      { id: "WILD", label: "狂野", count: formatCounts.map.WILD?.games ?? 0 },
      { id: "CASUAL", label: "休闲", count: formatCounts.map.CASUAL?.games ?? 0 },
    ];
    if (formatCounts.otherGames > 0 || formatFilter === "OTHER") {
      base.push({ id: "OTHER", label: "其他模式", count: formatCounts.otherGames });
    }
    return base;
  }, [formatCounts, formatFilter]);

  const activeFormatLabel =
    filterTabs.find((x) => x.id === formatFilter)?.label ?? "全部模式";

  const handleCopyDailyReport = async () => {
    const sess = dailyReport?.session;
    if (!sess) return;
    const modeTag = formatFilter === "ALL" ? "全模式" : activeFormatLabel;
    const streakText =
      sess.currentStreak > 1
        ? ` · 当前 ${sess.currentStreak} 连胜`
        : sess.currentStreak < -1
          ? ` · 当前 ${Math.abs(sess.currentStreak)} 连败`
          : "";
    const deckText = sess.todayTopDeckName ? ` · 主力 ${sess.todayTopDeckName}` : "";
    const summary =
      sess.todayGames > 0
        ? `[HSBuddy 战报 · ${modeTag}] 今日 ${sess.todayWins}胜 ${sess.todayLosses}负${
            sess.todayTies > 0 ? ` ${sess.todayTies}平` : ""
          } (${sess.todayWinRate.toFixed(1)}%) · 总耗时 ${formatDurationHuman(
            sess.todayDurationSec
          )} · 场均 ${formatDurationMMSS(sess.todayAvgDurationSec)}${deckText}${streakText}`
        : `[HSBuddy 战报 · ${modeTag}] 今日暂未对战（历史总计 ${stats?.wins ?? 0}胜 ${
            stats?.losses ?? 0
          }负，胜率 ${(stats?.winRate ?? 0).toFixed(1)}%）`;
    try {
      await api.copyToClipboard(summary);
      setCopiedReport(true);
      window.setTimeout(() => setCopiedReport(false), 1800);
    } catch (e) {
      setRowMessage(`复制战报失败：${String(e)}`);
    }
  };

  const handleDelete = async (id: string) => {
    await api.deleteMatch(id);
    onRefresh();
  };

  const handleTogglePin = async (recordingId: string, currentPinned: boolean) => {
    try {
      await api.toggleRecordingPin(recordingId, !currentPinned);
      onRefresh();
    } catch (e) {
      setRowMessage(`切换收藏状态失败：${String(e)}`);
    }
  };

  const handleCompressRow = async (recordingId: string) => {
    setRowMessage("正在调用本机 FFmpeg 压缩该场录像，请稍候...");
    try {
      const updated = await api.compressRecording(recordingId);
      setRowMessage(`压缩完成，当前体积 ${formatBytes(updated.fileSizeBytes)}`);
      onRefresh();
    } catch (e) {
      setRowMessage(`压缩失败：${String(e)}`);
    }
  };

  const sess = dailyReport?.session;
  const dur = dailyReport?.duration;
  const dailySeries = dailyReport?.daily ?? [];
  const maxDailyGames = Math.max(1, ...dailySeries.map((d) => d.totalGames));

  return (
    <div className="space-y-5">
      {/* Mode Filter Bar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex flex-wrap items-center gap-1 rounded-2xl border border-[var(--border)] bg-[var(--bg-subtle)] p-1">
          {filterTabs.map((t) => {
            const active = formatFilter === t.id;
            return (
              <button
                key={t.id}
                type="button"
                onClick={() => {
                  setFormatFilter(t.id);
                  setDeckFilter("ALL");
                }}
                className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium transition-all ${
                  active
                    ? "apple-btn-primary font-semibold shadow-xs"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                }`}
              >
                <span>{t.label}</span>
                <span
                  className={`rounded-full px-1.5 py-0.5 text-[10px] font-mono ${
                    active
                      ? "bg-white/20 text-white"
                      : "bg-[var(--bg-elevated)] text-[var(--text-secondary)]"
                  }`}
                >
                  {t.count}
                </span>
              </button>
            );
          })}
        </div>

        {formatFilter !== "ALL" && (
          <span className="text-xs text-[var(--text-secondary)]">
            当前筛选：
            <strong className="text-[var(--accent-text)]">{activeFormatLabel}</strong>
          </span>
        )}
      </div>

      {/* Phase 5.2: Today & Current Session Summary Banner */}
      {sess && (
        <div className="apple-card rounded-2xl border-[var(--accent-border)] bg-[var(--bg-elevated)] px-4 py-3.5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-3 text-xs">
              <span className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2.5 py-1 font-semibold text-[var(--accent-text)]">
                <Flame className="h-3.5 w-3.5 text-[var(--accent)]" />
                [{formatFilter === "ALL" ? "全模式" : activeFormatLabel}] 今日战报
              </span>

              {sess.todayGames > 0 ? (
                <>
                  <span className="font-semibold text-[var(--text-primary)]">
                    <span className="text-emerald-600 dark:text-emerald-400">
                      {sess.todayWins}胜
                    </span>{" "}
                    <span className="text-rose-600 dark:text-rose-400">
                      {sess.todayLosses}负
                    </span>
                    {sess.todayTies > 0 && (
                      <span className="text-[var(--text-secondary)]"> {sess.todayTies}平</span>
                    )}
                    <span className="ml-1.5 font-mono text-[var(--accent-text)]">
                      {sess.todayWinRate.toFixed(1)}%
                    </span>
                  </span>
                  <span className="text-[var(--text-tertiary)]">·</span>
                  <span className="text-[var(--text-secondary)]">
                    耗时{" "}
                    <strong className="text-[var(--text-primary)]">
                      {formatDurationHuman(sess.todayDurationSec)}
                    </strong>
                    {sess.todayAvgDurationSec > 0 && (
                      <span className="ml-1 text-[var(--text-tertiary)]">
                        (场均 {formatDurationMMSS(sess.todayAvgDurationSec)})
                      </span>
                    )}
                  </span>
                  {sess.todayTopDeckName && (
                    <>
                      <span className="text-[var(--text-tertiary)]">·</span>
                      <span className="text-[var(--text-secondary)]">
                        主力{" "}
                        <strong className="text-[var(--accent-text)]">
                          {sess.todayTopDeckName}
                        </strong>
                      </span>
                    </>
                  )}
                </>
              ) : (
                <span className="text-[var(--text-secondary)]">今日暂无该模式对局记录</span>
              )}

              {sess.currentStreak !== 0 && (
                <span
                  className={`rounded-full px-2 py-0.5 text-[11px] font-bold ${
                    sess.currentStreak > 0
                      ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                      : "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                  }`}
                >
                  {sess.currentStreak > 0
                    ? `当前 ${sess.currentStreak} 连胜`
                    : `当前 ${Math.abs(sess.currentStreak)} 连败`}
                </span>
              )}

              {sess.sessionGames > 0 && (
                <span className="apple-subtle rounded-full px-2.5 py-0.5 text-[11px] text-[var(--text-secondary)]">
                  本次连打 {sess.sessionWins}胜{sess.sessionLosses}负 (
                  {sess.sessionWinRate.toFixed(0)}%) · {formatDurationHuman(sess.sessionDurationSec)}
                </span>
              )}
            </div>

            <button
              type="button"
              onClick={handleCopyDailyReport}
              className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3 py-1.5 text-xs font-medium text-[var(--accent-text)] hover:brightness-105 transition"
            >
              {copiedReport ? (
                <>
                  <Check className="h-3.5 w-3.5 text-emerald-500" /> 已复制战报
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" /> 一键复制战报
                </>
              )}
            </button>
          </div>
        </div>
      )}

      {/* KPI Cards */}
      <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
        <div className="apple-card rounded-2xl p-4">
          <div className="text-xs text-[var(--text-secondary)]">总对局数</div>
          <div className="mt-1.5 text-2xl font-bold text-[var(--text-primary)]">
            {stats?.totalGames ?? 0}
          </div>
          <div className="mt-1 text-[11px] text-[var(--text-secondary)]">
            {stats?.wins ?? 0} 胜 · {stats?.losses ?? 0} 负 · {stats?.ties ?? 0} 平
          </div>
        </div>
        <div className="apple-card rounded-2xl p-4">
          <div className="text-xs text-[var(--text-secondary)]">综合胜率</div>
          <div className="mt-1.5 text-2xl font-bold text-[var(--accent)]">
            {(stats?.winRate ?? 0).toFixed(1)}%
          </div>
          <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-[var(--bg-subtle)]">
            <div
              className="h-full rounded-full bg-[var(--accent)]"
              style={{ width: `${Math.min(stats?.winRate ?? 0, 100)}%` }}
            />
          </div>
        </div>
        <div className="apple-card rounded-2xl p-4">
          <div className="text-xs text-[var(--text-secondary)]">先手胜率</div>
          <div className="mt-1.5 text-2xl font-bold text-emerald-600 dark:text-emerald-400">
            {(stats?.firstWinRate ?? 0).toFixed(1)}%
          </div>
          <div className="mt-1 text-[11px] text-[var(--text-tertiary)]">先手开局表现</div>
        </div>
        <div className="apple-card rounded-2xl p-4">
          <div className="text-xs text-[var(--text-secondary)]">后手（硬币）胜率</div>
          <div className="mt-1.5 text-2xl font-bold text-indigo-600 dark:text-indigo-400">
            {(stats?.coinWinRate ?? 0).toFixed(1)}%
          </div>
          <div className="mt-1 text-[11px] text-[var(--text-tertiary)]">后手开局表现</div>
        </div>
      </div>

      {/* Phase 5.2: Duration Insights Card Row */}
      {dur && sess && (
        <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
          <div className="apple-card rounded-2xl p-4">
            <div className="flex items-center gap-1.5 text-xs text-[var(--text-secondary)]">
              <Clock className="h-3.5 w-3.5 text-[var(--accent)]" />
              场均对局耗时
            </div>
            <div className="mt-1.5 text-xl font-bold text-[var(--text-primary)] font-mono">
              {formatDurationMMSS(dur.avgDurationSec)}
            </div>
            <div className="mt-1 text-[11px] text-[var(--text-secondary)]">
              累计游玩 {formatDurationHuman(dur.totalDurationSec)}
            </div>
          </div>

          <div className="apple-card rounded-2xl p-4">
            <div className="text-xs text-[var(--text-secondary)]">胜场 vs 负场均耗</div>
            <div className="mt-1.5 flex items-baseline gap-2 font-mono text-lg font-bold">
              <span className="text-emerald-600 dark:text-emerald-400">
                {formatDurationMMSS(dur.avgWinDurationSec)}
              </span>
              <span className="text-xs text-[var(--text-tertiary)]">/</span>
              <span className="text-rose-600 dark:text-rose-400">
                {formatDurationMMSS(dur.avgLossDurationSec)}
              </span>
            </div>
            <div className="mt-1 text-[11px] text-[var(--text-secondary)]">
              绿=胜场均值 · 红=负场均值
            </div>
          </div>

          <div className="apple-card rounded-2xl p-4">
            <div className="text-xs text-[var(--text-secondary)]">场均回合 / 单回合耗时</div>
            <div className="mt-1.5 flex items-baseline gap-2">
              <span className="text-xl font-bold text-[var(--accent)] font-mono">
                {dur.avgTurns > 0 ? dur.avgTurns.toFixed(1) : "--"}
              </span>
              <span className="text-xs text-[var(--text-secondary)]">
                回合 ·{" "}
                {dur.avgSecPerTurn > 0 ? `${Math.round(dur.avgSecPerTurn)}s/回合` : "--"}
              </span>
            </div>
            <div className="mt-1 text-[11px] text-[var(--text-secondary)]">
              最快 {formatDurationMMSS(dur.fastestMatchSec)} · 最长{" "}
              {formatDurationMMSS(dur.longestMatchSec)}
            </div>
          </div>

          <div className="apple-card rounded-2xl p-4">
            <div className="text-xs text-[var(--text-secondary)]">连胜 / 连败记录</div>
            <div className="mt-1.5 flex items-baseline gap-2">
              <span className="text-xl font-bold text-emerald-600 dark:text-emerald-400">
                {sess.bestWinStreak} 连胜
              </span>
              <span className="text-xs text-[var(--text-secondary)]">
                (最差 {sess.worstLossStreak} 连败)
              </span>
            </div>
            <div className="mt-1 text-[11px] text-[var(--text-secondary)]">
              {sess.currentStreak > 0
                ? `正在保持 ${sess.currentStreak} 连胜`
                : sess.currentStreak < 0
                  ? `当前 ${Math.abs(sess.currentStreak)} 连败`
                  : "暂无连胜/连败"}
            </div>
          </div>
        </div>
      )}

      {/* Phase 5.2: Daily Battle Report Stacked Bar + Win Rate Trend Chart */}
      {dailyReport && (
        <div className="apple-card rounded-2xl p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
              <BarChart3 className="h-4 w-4 text-[var(--accent)]" />
              每日战报趋势（近 {reportDays} 天）
            </div>

            <div className="flex items-center gap-2">
              {hoveredDay && (
                <div className="apple-subtle rounded-lg px-2.5 py-1 text-[11px] text-[var(--text-primary)]">
                  <span className="font-mono font-semibold text-[var(--accent-text)]">
                    {hoveredDay.date}
                  </span>{" "}
                  ·{" "}
                  <span className="text-emerald-600 dark:text-emerald-400">
                    {hoveredDay.wins}胜
                  </span>{" "}
                  <span className="text-rose-600 dark:text-rose-400">
                    {hoveredDay.losses}负
                  </span>
                  {hoveredDay.totalGames > 0 && (
                    <>
                      {" "}
                      ({hoveredDay.winRate.toFixed(1)}%) · 耗时{" "}
                      {formatDurationHuman(hoveredDay.totalDurationSec)}
                      {hoveredDay.topDeckName ? ` · ${hoveredDay.topDeckName}` : ""}
                    </>
                  )}
                </div>
              )}
              <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5 text-[11px]">
                {([7, 30] as const).map((d) => (
                  <button
                    key={d}
                    type="button"
                    onClick={() => setReportDays(d)}
                    className={`rounded-lg px-2.5 py-1 font-medium transition-all ${
                      reportDays === d
                        ? "apple-btn-primary font-semibold"
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    近 {d} 天
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Pure SVG Stacked Bars (Wins emerald / Losses rose) + Win-rate Polyline */}
          <div className="apple-subtle rounded-xl p-3">
            {dailySeries.every((d) => d.totalGames === 0) ? (
              <div className="py-10 text-center text-xs text-[var(--text-tertiary)]">
                近 {reportDays} 天内暂无该模式对局数据
              </div>
            ) : (
              <svg
                viewBox="0 0 700 165"
                className="w-full h-40 overflow-visible"
                onMouseLeave={() => setHoveredDay(null)}
              >
                {/* Horizontal guide lines */}
                {[0, 0.5, 1].map((t) => {
                  const y = 130 - t * 110;
                  return (
                    <line
                      key={t}
                      x1={0}
                      x2={700}
                      y1={y}
                      y2={y}
                      stroke="var(--border)"
                      strokeDasharray="3 3"
                    />
                  );
                })}

                {dailySeries.map((item, idx) => {
                  const slotW = 700 / dailySeries.length;
                  const barW = Math.max(6, Math.min(28, slotW * 0.56));
                  const cx = idx * slotW + slotW / 2;
                  const bx = cx - barW / 2;
                  const totalH = (item.totalGames / maxDailyGames) * 105;
                  const winH =
                    item.totalGames > 0 ? (item.wins / item.totalGames) * totalH : 0;
                  const lossH = totalH - winH;
                  const isHovered = hoveredDay?.date === item.date;
                  const showLabel =
                    dailySeries.length <= 10 ||
                    idx % 5 === 0 ||
                    idx === dailySeries.length - 1;

                  return (
                    <g
                      key={item.date}
                      onMouseEnter={() => setHoveredDay(item)}
                      className="cursor-pointer"
                    >
                      <rect
                        x={idx * slotW}
                        y={10}
                        width={slotW}
                        height={130}
                        fill={isHovered ? "var(--bg-hover)" : "transparent"}
                        rx={4}
                      />
                      {lossH > 0 && (
                        <rect
                          x={bx}
                          y={130 - totalH}
                          width={barW}
                          height={lossH}
                          rx={2}
                          fill="rgba(244,63,94,0.78)"
                        />
                      )}
                      {winH > 0 && (
                        <rect
                          x={bx}
                          y={130 - winH}
                          width={barW}
                          height={winH}
                          rx={2}
                          fill="rgba(16,185,129,0.85)"
                        />
                      )}
                      {item.totalGames > 0 && dailySeries.length <= 10 && (
                        <text
                          x={cx}
                          y={124 - totalH}
                          textAnchor="middle"
                          fontSize="10"
                          fill="var(--accent-text)"
                          fontWeight={600}
                        >
                          {Math.round(item.winRate)}%
                        </text>
                      )}
                      {showLabel && (
                        <text
                          x={cx}
                          y={150}
                          textAnchor="middle"
                          fontSize="10"
                          fill="var(--text-tertiary)"
                        >
                          {item.date.slice(5)}
                        </text>
                      )}
                    </g>
                  );
                })}

                {/* Win rate polyline across active days */}
                {(() => {
                  const slotW = 700 / dailySeries.length;
                  const pts = dailySeries
                    .map((item, idx) =>
                      item.totalGames > 0
                        ? `${(idx * slotW + slotW / 2).toFixed(1)},${(
                            128 -
                            (item.winRate / 100) * 104
                          ).toFixed(1)}`
                        : null
                    )
                    .filter(Boolean) as string[];
                  if (pts.length < 2) return null;
                  return (
                    <polyline
                      fill="none"
                      stroke="var(--accent)"
                      strokeWidth={2}
                      strokeLinejoin="round"
                      points={pts.join(" ")}
                      className="pointer-events-none"
                    />
                  );
                })()}
              </svg>
            )}
          </div>

          {/* Time-of-day 4-bucket breakdown */}
          <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
            {dailyReport.byTimeBucket.map((b) => (
              <div
                key={b.bucket}
                className="apple-subtle flex items-center justify-between rounded-xl px-3 py-2 text-[11px]"
              >
                <div>
                  <div className="text-[var(--text-primary)] font-medium">{b.bucket}</div>
                  <div className="text-[10px] text-[var(--text-tertiary)]">
                    {b.wins}胜 {b.losses}负 ({b.totalGames}局)
                  </div>
                </div>
                <span
                  className={`font-mono font-bold ${
                    b.totalGames === 0
                      ? "text-[var(--text-tertiary)]"
                      : b.winRate >= 50
                        ? "text-emerald-600 dark:text-emerald-400"
                        : "text-rose-600 dark:text-rose-400"
                  }`}
                >
                  {b.totalGames > 0 ? `${b.winRate.toFixed(0)}%` : "--"}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Format Breakdown Overview (shown in ALL view for quick comparison, including avg duration) */}
      {formatFilter === "ALL" && (
        <div className="apple-card rounded-2xl p-4">
          <div className="mb-3 flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
            <Layers className="h-4 w-4 text-[var(--accent)]" />
            标准 / 狂野 / 休闲 分模式胜率
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
            {(["STANDARD", "WILD", "CASUAL"] as const).map((fmtKey) => {
              const meta = formatMetaOf(fmtKey);
              const item = formatCounts.map[fmtKey];
              const games = item?.games ?? 0;
              const winRate = item?.winRate ?? 0;
              return (
                <button
                  key={fmtKey}
                  type="button"
                  onClick={() => setFormatFilter(fmtKey)}
                  className="apple-subtle rounded-xl p-3 text-left transition hover:border-[var(--border-strong)]"
                >
                  <div className="flex items-center justify-between">
                    <span
                      className={`inline-block rounded-md border px-2 py-0.5 text-[11px] font-semibold ${meta.badge}`}
                    >
                      {meta.zh}
                    </span>
                    <span
                      className={`text-sm font-bold ${
                        games > 0 ? meta.accent : "text-[var(--text-tertiary)]"
                      }`}
                    >
                      {games > 0 ? `${winRate.toFixed(1)}%` : "--"}
                    </span>
                  </div>
                  <div className="mt-2 flex items-center justify-between text-[11px] text-[var(--text-secondary)]">
                    <span>
                      {games} 局
                      {item && item.avgDurationSec > 0
                        ? ` · 均 ${formatDurationMMSS(item.avgDurationSec)}`
                        : ""}
                    </span>
                    <span>
                      {item?.wins ?? 0} 胜 · {item?.losses ?? 0} 负
                    </span>
                  </div>
                  <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-black/8 dark:bg-white/8">
                    <div
                      className={`h-full rounded-full ${meta.bar}`}
                      style={{ width: `${Math.min(winRate, 100)}%` }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* By Deck & By Opponent Class */}
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
        <div className="apple-card rounded-2xl p-4">
          <div className="mb-3 flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
            <Award className="h-4 w-4 text-[var(--accent)]" />
            各卡组胜率统计
          </div>
          {!stats || stats.byDeck.length === 0 ? (
            <p className="py-6 text-center text-xs text-[var(--text-tertiary)]">
              暂无战绩数据，完成一局炉石对战后自动记录
            </p>
          ) : (
            <div className="space-y-2.5">
              {stats.byDeck.map((d, i) => {
                const cls = CLASS_META[d.playerClass] ?? CLASS_META.NEUTRAL;
                return (
                  <div
                    key={`${d.deckId ?? d.deckName}-${i}`}
                    className="apple-subtle rounded-xl p-3"
                  >
                    <div className="flex items-center justify-between text-xs">
                      <div className="flex flex-wrap items-center gap-2">
                        <span
                          className="h-2.5 w-2.5 rounded-full"
                          style={{ backgroundColor: cls.color }}
                        />
                        <span className="font-medium text-[var(--text-primary)]">
                          {d.deckName}
                        </span>
                        <span className="text-[var(--text-tertiary)]">
                          ({d.wins}W - {d.losses}L)
                        </span>
                        {(d.avgDurationSec ?? 0) > 0 && (
                          <span className="text-[10px] font-mono text-[var(--text-secondary)]">
                            均 {formatDurationMMSS(d.avgDurationSec!)}
                            {(d.avgTurns ?? 0) > 0 ? ` · ${d.avgTurns!.toFixed(1)}T` : ""}
                          </span>
                        )}
                      </div>
                      <span className="font-bold text-emerald-600 dark:text-emerald-400">
                        {d.winRate.toFixed(1)}%
                      </span>
                    </div>
                    <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-black/8 dark:bg-white/8">
                      <div
                        className="h-full rounded-full bg-emerald-500 dark:bg-emerald-400"
                        style={{ width: `${Math.min(d.winRate, 100)}%` }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="apple-card rounded-2xl p-4">
          <div className="mb-3 flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
            <TrendingUp className="h-4 w-4 text-[var(--accent)]" />
            对阵各职业胜率矩阵
          </div>
          {!stats || stats.byOpponentClass.length === 0 ? (
            <p className="py-6 text-center text-xs text-[var(--text-tertiary)]">
              暂无职业对阵统计
            </p>
          ) : (
            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
              {stats.byOpponentClass.map((o) => {
                const cls = CLASS_META[o.opponentClass] ?? CLASS_META.NEUTRAL;
                return (
                  <div key={o.opponentClass} className="apple-subtle rounded-xl p-3">
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-semibold" style={{ color: cls.color }}>
                        vs {cls.zh}
                      </span>
                      <span className="text-xs font-bold text-[var(--text-primary)]">
                        {o.winRate.toFixed(0)}%
                      </span>
                    </div>
                    <div className="mt-1 text-[11px] text-[var(--text-secondary)]">
                      {o.wins} 胜 {o.losses} 负
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* Recent Match History */}
      <div className="apple-card rounded-2xl p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
            <Swords className="h-4 w-4 text-rose-500" />
            近期对局记录 ({filteredMatches.length})
          </div>

          <div className="flex flex-wrap items-center gap-2 text-[11px]">
            {recorderStatus?.recording && (
              <span className="inline-flex items-center gap-1.5 rounded-full border border-rose-500/40 bg-rose-500/12 px-2.5 py-1 font-medium text-rose-700 dark:text-rose-200">
                <span className="h-2 w-2 rounded-full bg-rose-500 animate-pulse" />
                正在录制 {formatTime(recorderStatus.elapsedSec)} · {recorderStatus.width}×
                {recorderStatus.height} {recorderStatus.fps}fps
                {recorderStatus.hasAudio ? " · 含音效" : ""}
              </span>
            )}
            {storageSummary && (
              <span className="apple-subtle inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[var(--text-secondary)]">
                <Film className="h-3 w-3 text-[var(--accent)]" />
                录像 {storageSummary.totalCount} 局（自动保留最近 {maxRecordingCount} 局
                {storageSummary.pinnedCount > 0 ? `，含 ${storageSummary.pinnedCount} 收藏` : ""}）·{" "}
                <strong className="text-[var(--text-primary)]">
                  {formatBytes(storageSummary.totalBytes)}
                </strong>
              </span>
            )}
            <button
              onClick={() => api.openRecordingsRoot()}
              className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2.5 py-1"
              title="打开录像存放目录"
            >
              <FolderOpen className="h-3 w-3" /> 录像目录
            </button>
          </div>
        </div>

        {/* Phase 5.2: Lightweight Table Filters (Date Range / Deck / Result) */}
        <div className="flex flex-wrap items-center gap-2 text-[11px]">
          <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
            {(
              [
                { id: "ALL", label: "全部时间" },
                { id: "TODAY", label: "今日" },
                { id: "7D", label: "近7天" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => setDateRangeFilter(opt.id)}
                className={`rounded-lg px-2 py-1 transition-all ${
                  dateRangeFilter === opt.id
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>

          <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
            {(
              [
                { id: "ALL", label: "全部结果" },
                { id: "WIN", label: "胜" },
                { id: "LOSS", label: "负" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => setResultFilter(opt.id)}
                className={`rounded-lg px-2 py-1 transition-all ${
                  resultFilter === opt.id
                    ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                    : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>

          {availableDeckNames.length > 0 && (
            <select
              value={deckFilter}
              onChange={(e) => setDeckFilter(e.target.value)}
              className="apple-input rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1 text-[11px]"
            >
              <option value="ALL">全部卡组</option>
              {availableDeckNames.map((name) => (
                <option key={name} value={name}>
                  {name}
                </option>
              ))}
            </select>
          )}
        </div>

        {rowMessage && (
          <div className="flex items-center justify-between rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3 py-2 text-xs text-[var(--accent-text)]">
            <span>{rowMessage}</span>
            <button
              onClick={() => setRowMessage(null)}
              className="text-[11px] hover:underline"
            >
              关闭
            </button>
          </div>
        )}

        {filteredMatches.length === 0 ? (
          <p className="py-6 text-center text-xs text-[var(--text-tertiary)]">
            当前筛选条件下暂无对局记录
          </p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead className="border-b border-[var(--border)] text-[11px] text-[var(--text-secondary)]">
                <tr>
                  <th className="py-2 pr-3">结果</th>
                  <th className="py-2 pr-3">模式</th>
                  <th className="py-2 pr-3">我方卡组 / 职业</th>
                  <th className="py-2 pr-3">对手职业 / ID</th>
                  <th className="py-2 pr-3">先后手</th>
                  <th className="py-2 pr-3">回合</th>
                  <th className="py-2 pr-3">耗时</th>
                  <th className="py-2 pr-3">时间</th>
                  <th className="py-2 pr-3">录像回放</th>
                  <th className="py-2 text-right">操作</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border)]">
                {filteredMatches.map((m) => {
                  const pCls = CLASS_META[m.playerClass] ?? CLASS_META.NEUTRAL;
                  const oCls = CLASS_META[m.opponentClass] ?? CLASS_META.NEUTRAL;
                  const fMeta = formatMetaOf(m.gameFormat);
                  const rec = m.recording;
                  const isRowCompressing = rec && recorderStatus?.compressingId === rec.id;
                  return (
                    <tr key={m.id} className="hover:bg-[var(--bg-hover)] transition-colors">
                      <td className="py-2.5 pr-3">
                        <span
                          className={`inline-block rounded-md px-2 py-0.5 text-[11px] font-bold ${
                            m.result === "WIN"
                              ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                              : m.result === "LOSS"
                                ? "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                                : "bg-zinc-500/15 text-zinc-600 dark:text-zinc-300"
                          }`}
                        >
                          {m.result === "WIN" ? "胜" : m.result === "LOSS" ? "负" : "平"}
                        </span>
                      </td>
                      <td className="py-2.5 pr-3">
                        <span
                          className={`inline-block rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${fMeta.badge}`}
                        >
                          {fMeta.zh}
                        </span>
                      </td>
                      <td className="py-2.5 pr-3">
                        <span className="font-medium text-[var(--text-primary)]">
                          {m.deckName || pCls.zh}
                        </span>
                        <span className="ml-1.5 text-[11px] font-medium" style={{ color: pCls.color }}>
                          {pCls.zh}
                        </span>
                      </td>
                      <td className="py-2.5 pr-3">
                        <span style={{ color: oCls.color }} className="font-medium">
                          {oCls.zh}
                        </span>
                        {m.opponentName && (
                          <span className="ml-1.5 text-[var(--text-secondary)]">
                            {m.opponentName}
                          </span>
                        )}
                      </td>
                      <td className="py-2.5 pr-3 text-[var(--text-secondary)]">
                        {m.wentFirst ? "先手" : "后手"}
                      </td>
                      <td className="py-2.5 pr-3 text-[var(--text-secondary)]">{m.turns} 回合</td>
                      <td className="py-2.5 pr-3 font-mono text-[var(--text-secondary)]">
                        {formatDurationMMSS(m.durationSec)}
                      </td>
                      <td className="py-2.5 pr-3 text-[var(--text-tertiary)]">
                        {new Date(m.playedAt * 1000).toLocaleString("zh-CN", {
                          month: "2-digit",
                          day: "2-digit",
                          hour: "2-digit",
                          minute: "2-digit",
                        })}
                      </td>
                      <td className="py-2.5 pr-3">
                        {rec ? (
                          <div className="flex flex-wrap items-center gap-1.5">
                            <button
                              onClick={() => setActiveReplayMatch(m)}
                              className="inline-flex items-center gap-1 rounded-lg bg-[var(--accent-soft)] border border-[var(--accent-border)] px-2 py-1 text-[11px] font-semibold text-[var(--accent-text)] hover:brightness-105 transition"
                            >
                              <Play className="h-3 w-3 fill-current" /> 回放
                            </button>
                            <span className="text-[11px] text-[var(--text-secondary)]">
                              {formatBytes(rec.fileSizeBytes)}
                            </span>
                            {rec.compressed && (
                              <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-300">
                                已压
                              </span>
                            )}
                            <button
                              onClick={() => handleTogglePin(rec.id, rec.pinned)}
                              className={`rounded p-1 transition ${
                                rec.pinned
                                  ? "text-[var(--accent)] hover:bg-[var(--accent-soft)]"
                                  : "text-[var(--text-tertiary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                              }`}
                              title={rec.pinned ? "已收藏（豁免自动清理）" : "收藏锁定该录像"}
                            >
                              {rec.pinned ? (
                                <Pin className="h-3.5 w-3.5" />
                              ) : (
                                <PinOff className="h-3.5 w-3.5" />
                              )}
                            </button>
                            <button
                              disabled={Boolean(recorderStatus?.compressingId)}
                              onClick={() => handleCompressRow(rec.id)}
                              className="rounded p-1 text-[var(--text-secondary)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent-text)] disabled:opacity-40 transition"
                              title="使用本机 FFmpeg 手动压缩体积"
                            >
                              {isRowCompressing ? (
                                <RefreshCw className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" />
                              ) : (
                                <Minimize2 className="h-3.5 w-3.5" />
                              )}
                            </button>
                            <button
                              onClick={() => api.openRecordingFolder(rec.id)}
                              className="rounded p-1 text-[var(--text-tertiary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] transition"
                              title="打开 MP4 所在位置"
                            >
                              <FolderOpen className="h-3.5 w-3.5" />
                            </button>
                          </div>
                        ) : (
                          <span className="text-[var(--text-tertiary)]">-</span>
                        )}
                      </td>
                      <td className="py-2.5 text-right">
                        <button
                          onClick={() => handleDelete(m.id)}
                          className="rounded-lg p-1 text-[var(--text-tertiary)] hover:bg-rose-500/12 hover:text-rose-500 transition"
                          title="删除战绩记录"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {activeReplayMatch && activeReplayMatch.recording && (
        <ReplayVideoModal
          match={activeReplayMatch}
          recording={
            matches.find((x) => x.id === activeReplayMatch.id)?.recording ??
            activeReplayMatch.recording
          }
          compressingId={recorderStatus?.compressingId}
          onClose={() => setActiveReplayMatch(null)}
          onUpdated={onRefresh}
        />
      )}
    </div>
  );
};
