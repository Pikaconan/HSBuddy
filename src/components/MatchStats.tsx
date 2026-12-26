import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Award,
  BarChart3,
  Check,
  ChevronLeft,
  ChevronRight,
  BrainCircuit,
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
import { MatchupAnalysis } from "./MatchupAnalysis";
import { AppleSelect } from "./AppleSelect";
import { api } from "../lib/tauri";
import {
  CLASS_META,
  formatMetaOf,
  type DailyReportItem,
  type DailyReportOverview,
  type MatchPageResult,
  type MatchRecord,
  type MatchStatsOverview,
  type RecorderStatus,
  type RecordingListItem,
  type RecordingStorageSummary,
  type ReviewableMatchItem,
} from "../types/tracker";
import { ReplayVideoModal, formatBytes, formatTime } from "./ReplayVideoModal";
import { AiReviewModal } from "./AiReviewModal";

type FormatFilter = "ALL" | "STANDARD" | "WILD" | "CASUAL" | "OTHER";
type DateRangeFilter = "ALL" | "TODAY" | "7D" | "30D";
type ResultFilter = "ALL" | "WIN" | "LOSS" | "TIE";
type StatsSubTab = "overview" | "matches" | "recordings";
type RecordingFilter = "ALL" | "PINNED" | "UNLINKED";

interface Props {
  initialDeck?: { id: string; name: string } | null;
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
  initialDeck,
  stats: allStats,
  matches,
  recorderStatus,
  storageSummary,
  maxRecordingCount,
  onRefresh,
}) => {
  const top = React.useRef<HTMLDivElement>(null);
  const [formatFilter, setFormatFilter] = useState<FormatFilter>("ALL");
  const [reportDays, setReportDays] = useState<7 | 30>(7);
  const [filteredStats, setFilteredStats] = useState<MatchStatsOverview | null>(allStats);
  const [dailyReport, setDailyReport] = useState<DailyReportOverview | null>(null);
  const [hoveredDay, setHoveredDay] = useState<DailyReportItem | null>(null);
  const [copiedReport, setCopiedReport] = useState(false);

  const [dateRangeFilter, setDateRangeFilter] = useState<DateRangeFilter>("ALL");
  const [deckFilter, setDeckFilter] = useState(initialDeck ? `id:${initialDeck.id}` : "ALL");
  const [opponent, setOpponent] = useState("ALL");
  const [initiative, setInitiative] = useState("ALL");
  const [pageError, setPageError] = useState(false);
  const [resultFilter, setResultFilter] = useState<ResultFilter>("ALL");
  const [page, setPage] = useState<number>(1);
  const [matchPage, setMatchPage] = useState<MatchPageResult | null>(null);
  const [loadingPage, setLoadingPage] = useState(false);

  const [subTab, setSubTab] = useState<StatsSubTab>(initialDeck ? "matches" : "overview");
  const [recordingFilter, setRecordingFilter] = useState<RecordingFilter>("ALL");
  const [allRecordings, setAllRecordings] = useState<RecordingListItem[]>([]);
  const [loadingRecordings, setLoadingRecordings] = useState(false);
  const [pendingDeleteMatch, setPendingDeleteMatch] = useState<MatchRecord | null>(null);
  const [confirmPinnedDelete, setConfirmPinnedDelete] = useState(false);
  const [deletingBusy, setDeletingBusy] = useState(false);

  const [activeReplayMatch, setActiveReplayMatch] = useState<MatchRecord | null>(null);
  const [reviewableMatches, setReviewableMatches] = useState<Record<string, ReviewableMatchItem>>({});
  const [aiAdvisorEnabled, setAiAdvisorEnabled] = useState(false);
  const [activeAiReview, setActiveAiReview] = useState<ReviewableMatchItem | null>(null);
  const [rowMessage, setRowMessage] = useState<string | null>(null);
  const matchPageSeqRef = React.useRef(0);
  const recordingsSeqRef = React.useRef(0);

  const fetchMatchPage = useCallback(async () => {
    const seq = ++matchPageSeqRef.current;
    setLoadingPage(true);
    setPageError(false);
    try {
      const days = { TODAY: 1, "7D": 7, "30D": 30, ALL: 0 }[dateRangeFilter];
      const start = new Date();
      start.setHours(0, 0, 0, 0);
      start.setDate(start.getDate() - days + 1);
      const sinceTs = days ? Math.floor(start.getTime() / 1000) : null;
      const res = await api.queryMatches({
        gameFormat: formatFilter === "ALL" ? null : formatFilter,
        deckId: deckFilter === "ALL" ? null : deckFilter,
        result: resultFilter === "ALL" ? null : resultFilter,
        wentFirst: initiative === "ALL" ? null : initiative === "FIRST",
        opponentClass: opponent === "ALL" ? null : opponent,
        sinceTs,
        page,
        pageSize: 25,
      });
      if (seq !== matchPageSeqRef.current) return;
      setMatchPage(res);
      if (res.page !== page) {
        setPage(res.page);
      }
    } catch {
      if (seq !== matchPageSeqRef.current) return;
      setMatchPage(null);
      setPageError(true);
    } finally {
      if (seq === matchPageSeqRef.current) {
        setLoadingPage(false);
      }
    }
  }, [formatFilter, dateRangeFilter, deckFilter, resultFilter, initiative, opponent, page]);

  const loadReviewables = useCallback(async () => {
    try {
      const map: Record<string, ReviewableMatchItem> = {};
      for (const m of matchPage?.items ?? []) {
        if (m.hasTimeline || m.hasReview) map[m.id] = { ...m, matchId: m.id };
      }
      setReviewableMatches(map);
      const settings = await api.getSettings().catch(() => null);
      setAiAdvisorEnabled(Boolean(settings?.aiAdvisorEnabled));
    } catch {
      // Older databases / disabled plugin: simply no AI review buttons.
    }
  }, [matchPage]);

  useEffect(() => {
    void loadReviewables();
  }, [loadReviewables]);

  const fetchAllRecordings = useCallback(async () => {
    const seq = ++recordingsSeqRef.current;
    setLoadingRecordings(true);
    try {
      const list = await api.listRecordingsWithMatch();
      if (seq !== recordingsSeqRef.current) return;
      setAllRecordings(list);
    } catch (e) {
      if (seq !== recordingsSeqRef.current) return;
      console.error("Failed to list recordings:", e);
    } finally {
      if (seq === recordingsSeqRef.current) {
        setLoadingRecordings(false);
      }
    }
  }, []);

  useEffect(() => {
    void fetchMatchPage();
  }, [fetchMatchPage, allStats, matches]);

  useEffect(() => {
    void fetchAllRecordings();
  }, [fetchAllRecordings, allStats, matches, storageSummary]);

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

  const pagedMatches = matchPage?.items ?? [];
  const totalFilteredCount = matchPage?.totalCount ?? 0;
  const totalPages = matchPage?.totalPages ?? 1;
  const deckOptions = matchPage?.deckOptions ?? [];

  const filteredRecordings = useMemo(() => {
    if (recordingFilter === "PINNED") {
      return allRecordings.filter((r) => r.recording.pinned);
    }
    if (recordingFilter === "UNLINKED") {
      return allRecordings.filter((r) => !r.recording.matchId || !r.matchResult);
    }
    return allRecordings;
  }, [allRecordings, recordingFilter]);

  const unlinkedRecCount = useMemo(
    () => allRecordings.filter((r) => !r.recording.matchId || !r.matchResult).length,
    [allRecordings]
  );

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
        ? `[HearthLens 战报 · ${modeTag}] 今日 ${sess.todayWins}胜 ${sess.todayLosses}负${
            sess.todayTies > 0 ? ` ${sess.todayTies}平` : ""
          } (${sess.todayWinRate.toFixed(1)}%) · 总耗时 ${formatDurationHuman(
            sess.todayDurationSec
          )} · 场均 ${formatDurationMMSS(sess.todayAvgDurationSec)}${deckText}${streakText}`
        : `[HearthLens 战报 · ${modeTag}] 今日暂未对战（历史总计 ${stats?.wins ?? 0}胜 ${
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

  const handleRequestDeleteMatch = async (m: MatchRecord) => {
    if (m.recording) {
      setConfirmPinnedDelete(false);
      setPendingDeleteMatch(m);
      return;
    }
    try {
      await api.deleteMatch(m.id, false);
      onRefresh();
    } catch (e) {
      setRowMessage(`删除战绩失败：${String(e)}`);
    }
  };

  const handleConfirmDeleteMatch = async (deleteRec: boolean) => {
    if (!pendingDeleteMatch) return;
    setDeletingBusy(true);
    try {
      await api.deleteMatch(pendingDeleteMatch.id, deleteRec);
      setPendingDeleteMatch(null);
      setConfirmPinnedDelete(false);
      onRefresh();
      await Promise.all([fetchMatchPage(), fetchAllRecordings()]);
    } catch (e) {
      setRowMessage(`删除失败：${String(e)}`);
    } finally {
      setDeletingBusy(false);
    }
  };

  const handleDeleteStandaloneRecording = async (item: RecordingListItem) => {
    if (item.recording.pinned) {
      setRowMessage("该录像已收藏锁定，请先取消收藏后再删除");
      return;
    }
    try {
      await api.deleteRecording(item.recording.id);
      onRefresh();
      await Promise.all([fetchMatchPage(), fetchAllRecordings()]);
    } catch (e) {
      setRowMessage(`删除录像失败：${String(e)}`);
    }
  };

  const handlePlayRecordingItem = (item: RecordingListItem) => {
    const syntheticMatch: MatchRecord = {
      id: item.recording.matchId ?? `unlinked-${item.recording.id}`,
      deckName: item.deckName ?? "未绑定对局",
      playerClass: item.playerClass ?? "NEUTRAL",
      opponentClass: item.opponentClass ?? "NEUTRAL",
      opponentName: item.opponentName ?? null,
      gameFormat: item.gameFormat ?? "STANDARD",
      result: (item.matchResult as "WIN" | "LOSS" | "TIE") || "TIE",
      wentFirst: true,
      turns: 0,
      durationSec: Math.round(item.recording.durationSec),
      playedAt: item.playedAt ?? item.recording.createdAt,
      recording: item.recording,
    };
    setActiveReplayMatch(syntheticMatch);
  };

  const handleTogglePin = async (recordingId: string, currentPinned: boolean) => {
    try {
      await api.toggleRecordingPin(recordingId, !currentPinned);
      onRefresh();
      await Promise.all([fetchMatchPage(), fetchAllRecordings()]);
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
      await Promise.all([fetchMatchPage(), fetchAllRecordings()]);
    } catch (e) {
      setRowMessage(`压缩失败：${String(e)}`);
    }
  };

  const sess = dailyReport?.session;
  const dur = dailyReport?.duration;
  const dailySeries = dailyReport?.daily ?? [];
  const maxDailyGames = Math.max(1, ...dailySeries.map((d) => d.totalGames));

  const hasActiveMatchFilters =
    initiative !== "ALL" || opponent !== "ALL" ||
    dateRangeFilter !== "ALL" ||
    resultFilter !== "ALL" ||
    deckFilter !== "ALL" ||
    formatFilter !== "ALL";

  const showRecords = (deck = "ALL", against = "ALL") => {
    top.current?.scrollIntoView({ block: "start" });
    setSubTab("matches");
    setDeckFilter(deck);
    setOpponent(against);
    setInitiative("ALL");
    setDateRangeFilter("ALL");
    setResultFilter("ALL");
    setPage(1);
  };

  const handleResetMatchFilters = () => {
    setFormatFilter("ALL");
    showRecords();
  };

  return (
    <div ref={top} className="space-y-4 scroll-mt-6">
      {/* Page Header */}
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[var(--border)] pb-3">
        <div>
          <h1 className="text-lg font-bold tracking-tight text-[var(--text-primary)]">战绩统计</h1>
          <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
            按模式追踪胜率趋势与每日战报，集中管理历史对局记录与游戏录像
          </p>
        </div>
      </div>

      {/* Unified compact toolbar: sub-tabs on the left, context actions on the right */}
      <div className="space-y-2.5">
        <div className="apple-card flex flex-wrap items-center justify-between gap-x-3 gap-y-2 rounded-2xl px-4 py-2.5">
          <div className="inline-flex flex-wrap items-center gap-0.5 rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
            <button
              type="button"
              onClick={() => setSubTab("overview")}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium transition-all ${
                subTab === "overview"
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              }`}
            >
              <BarChart3 className="h-3 w-3 text-[var(--accent)]" />
              <span>战绩总览</span>
            </button>
            <button
              type="button"
              onClick={() => setSubTab("matches")}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium transition-all ${
                subTab === "matches"
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              }`}
            >
              <Swords className="h-3 w-3 text-rose-500" />
              <span>对局记录</span>
              <span
                className={`rounded-full px-1.5 py-0.5 text-[10px] font-mono text-[var(--text-secondary)] ${
                  subTab === "matches" ? "bg-[var(--bg-subtle)]" : "bg-[var(--bg-elevated)]"
                }`}
              >
                {totalFilteredCount}
              </span>
            </button>
            <button
              type="button"
              onClick={() => setSubTab("recordings")}
              className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium transition-all ${
                subTab === "recordings"
                  ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                  : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              }`}
            >
              <Film className="h-3 w-3 text-[var(--accent)]" />
              <span>录像管理</span>
              <span
                className={`rounded-full px-1.5 py-0.5 text-[10px] font-mono text-[var(--text-secondary)] ${
                  subTab === "recordings" ? "bg-[var(--bg-subtle)]" : "bg-[var(--bg-elevated)]"
                }`}
              >
                {allRecordings.length}
              </span>
              {unlinkedRecCount > 0 && (
                <span className="rounded-full bg-amber-500/20 px-1.5 py-0.2 text-[10px] font-semibold text-amber-600 dark:text-amber-300">
                  {unlinkedRecCount} 未绑定
                </span>
              )}
            </button>
          </div>

          <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
            {(subTab === "overview" || subTab === "matches") ? (
              <div className="inline-flex flex-wrap items-center gap-0.5 rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
                {filterTabs.map((t) => {
                  const active = formatFilter === t.id;
                  return (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => {
                        setFormatFilter(t.id);
                        setOpponent("ALL");
                        setDeckFilter("ALL");
                        setPage(1);
                      }}
                      className={`inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium transition-all ${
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
            ) : (
              <>
                {storageSummary && (
                  <span className="apple-subtle inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] text-[var(--text-secondary)]">
                    <Film className="h-3 w-3 text-[var(--accent)]" />
                    录像 {storageSummary.totalCount} 局（自动保留最近 {maxRecordingCount} 局
                    {storageSummary.pinnedCount > 0 ? `，含 ${storageSummary.pinnedCount} 收藏` : ""}）·{" "}
                    <strong className="text-[var(--text-primary)]">
                      {formatBytes(storageSummary.totalBytes)}
                    </strong>
                  </span>
                )}
                <button
                  type="button"
                  onClick={() => api.openRecordingsRoot()}
                  className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px]"
                  title="打开录像存放目录"
                >
                  <FolderOpen className="h-3 w-3" /> 录像目录
                </button>
              </>
            )}
          </div>
        </div>

        {/* Secondary status strip: recording state + quick recording storage shortcut (keeps main toolbar balanced) */}
        {(recorderStatus?.recording || subTab === "matches") && (
          <div className="flex flex-wrap items-center justify-end gap-2 text-[11px]">
            {recorderStatus?.recording && (
              <span className="inline-flex items-center gap-1.5 rounded-full border border-rose-500/40 bg-rose-500/12 px-2.5 py-1 font-medium text-rose-700 dark:text-rose-200">
                <span className="h-2 w-2 rounded-full bg-rose-500 animate-pulse" />
                正在录制 {formatTime(recorderStatus.elapsedSec)} · {recorderStatus.width}×
                {recorderStatus.height} {recorderStatus.fps}fps
                {recorderStatus.codec
                  ? ` · ${recorderStatus.codec === "hevc" ? "HEVC" : "H.264"}`
                  : ""}
                {recorderStatus.zeroCopy ? " · GPU零拷贝" : ""}
                {recorderStatus.hasAudio ? " · 含音效" : ""}
              </span>
            )}
            {subTab === "matches" && storageSummary && (
              <span className="apple-subtle inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[var(--text-secondary)]">
                <Film className="h-3 w-3 text-[var(--accent)]" />
                录像 {storageSummary.totalCount} 局（自动保留最近 {maxRecordingCount} 局
                {storageSummary.pinnedCount > 0 ? `，含 ${storageSummary.pinnedCount} 收藏` : ""}）·{" "}
                <strong className="text-[var(--text-primary)]">
                  {formatBytes(storageSummary.totalBytes)}
                </strong>
              </span>
            )}
            {subTab === "matches" && (
              <button
                type="button"
                onClick={() => api.openRecordingsRoot()}
                className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2.5 py-1"
                title="打开录像存放目录"
              >
                <FolderOpen className="h-3 w-3" /> 录像目录
              </button>
            )}
          </div>
        )}
      </div>

      {/* Sub-Tab 1: Overview */}
      {subTab === "overview" && (
        <div className="space-y-5">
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
                  onClick={() => {
                    setFormatFilter(fmtKey);
                    setDeckFilter("ALL");
                    setPage(1);
                  }}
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
                  <button
                    key={`${d.deckId ?? d.deckName}-${i}`}
                    type="button"
                    title="查看这套牌的对阵分析"
                    onClick={() => showRecords(d.deckId ? `id:${d.deckId}` : `cls:${d.playerClass}`)}
                    className="apple-subtle w-full rounded-xl p-3 text-left hover:ring-1 hover:ring-[var(--accent)]"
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
                  </button>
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
                  <button key={o.opponentClass} type="button" title="查看对阵记录"
                    onClick={() => showRecords("ALL", o.opponentClass.trim().toUpperCase() || "UNKNOWN")}
                    className="apple-subtle rounded-xl p-3 text-left hover:ring-1 hover:ring-[var(--accent)]">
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
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>
        </div>
      )}

      {/* Sub-Tab 2: Full-History Match Records (C3) */}
      {subTab === "matches" && (
        <div className="apple-card rounded-2xl p-4 space-y-3">
          {rowMessage && (
            <div className="flex items-center justify-between rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3 py-2 text-xs text-[var(--accent-text)]">
              <span>{rowMessage}</span>
              <button
                type="button"
                onClick={() => setRowMessage(null)}
                className="text-[11px] hover:underline"
              >
                关闭
              </button>
            </div>
          )}

          {/* Backend Full-History Table Filters (Date Range / Deck ID / Result) */}
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <div className="flex flex-wrap items-center gap-2">
              <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
                {(
                  [
                    { id: "ALL", label: "全部时间" },
                    { id: "TODAY", label: "今日" },
                    { id: "7D", label: "近7天" },
                    { id: "30D", label: "近30天" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => {
                      setDateRangeFilter(opt.id);
                      setPage(1);
                    }}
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
                    { id: "TIE", label: "平" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => {
                      setResultFilter(opt.id);
                      setPage(1);
                    }}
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

              <AppleSelect
                aria-label="先后手"
                value={initiative}
                onChange={(v) => {
                  setInitiative(v);
                  setPage(1);
                }}
                options={[
                  { value: "ALL", label: "全部先后手" },
                  { value: "FIRST", label: "先手" },
                  { value: "COIN", label: "后手" },
                ]}
                className="rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1 text-[11px]"
              />
              {(deckOptions.length > 0 || deckFilter !== "ALL") && (
                <AppleSelect
                  aria-label="战绩卡组"
                  style={{ maxWidth: "min(18rem, 100%)" }}
                  value={deckFilter}
                  onChange={(v) => {
                    setDeckFilter(v);
                    setPage(1);
                  }}
                  options={[
                    { value: "ALL", label: "全部卡组" },
                    ...(deckFilter !== "ALL" &&
                    !deckOptions.some((opt) => opt.key === deckFilter)
                      ? [
                          {
                            value: deckFilter,
                            label:
                              initialDeck && deckFilter === `id:${initialDeck.id}`
                                ? initialDeck.name
                                : "所选卡组",
                          },
                        ]
                      : []),
                    ...deckOptions.map((opt) => {
                      const clsZh = CLASS_META[opt.playerClass]?.zh ?? opt.playerClass;
                      const display =
                        opt.label === opt.playerClass ? `${clsZh} (未绑定)` : opt.label;
                      return {
                        value: opt.key,
                        label: `${display} (${opt.count})`,
                      };
                    }),
                  ]}
                  className="rounded-xl bg-[var(--bg-elevated)] px-2.5 py-1 text-[11px]"
                />
              )}

              {hasActiveMatchFilters && (
                <button
                  type="button"
                  onClick={handleResetMatchFilters}
                  className="rounded-lg px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] transition"
                >
                  重置筛选
                </button>
              )}
            </div>

            {loadingPage && (
              <span className="inline-flex items-center gap-1 text-[var(--text-tertiary)]">
                <RefreshCw className="h-3 w-3 animate-spin" /> 查询中...
              </span>
            )}
          </div>

          {!loadingPage && matchPage && (
            <MatchupAnalysis rows={matchPage.matchups} opponent={opponent}
              onChoose={(id) => { setOpponent(id); setPage(1); }} />
          )}
          {pageError ? (
            <div role="alert" className="py-6 text-center text-xs text-[var(--text-secondary)]">
              未能读取对局记录
              <button type="button" className="ml-2 text-[var(--accent-text)]" onClick={fetchMatchPage}>重试</button>
            </div>
          ) : loadingPage ? null : pagedMatches.length === 0 ? (
            <div className="flex flex-col items-center justify-center gap-3 py-14 text-center">
              <div className="rounded-2xl bg-[var(--bg-subtle)] p-3 text-[var(--text-tertiary)]">
                <Swords className="h-5 w-5" />
              </div>
              <p className="text-xs text-[var(--text-tertiary)]">
                当前筛选条件下暂无对局记录
              </p>
              {hasActiveMatchFilters && (
                <button
                  type="button"
                  onClick={handleResetMatchFilters}
                  className="apple-btn-secondary rounded-xl px-3 py-1.5 text-xs font-medium"
                >
                  查看全部对局
                </button>
              )}
            </div>
          ) : (
              <>
                <div className="overflow-x-auto">
                  <table className="w-full whitespace-nowrap text-left text-xs">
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
                      {pagedMatches.map((m) => {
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
                              <span title={m.deckName || pCls.zh} className="inline-block max-w-36 truncate align-middle font-medium text-[var(--text-primary)]">
                                {m.deckName || pCls.zh}
                              </span>
                              <span
                                className="ml-1.5 text-[11px] font-medium"
                                style={{ color: pCls.color }}
                              >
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
                            <td className="py-2.5 pr-3 text-[var(--text-secondary)]">
                              {m.turns} 回合
                            </td>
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
                              <div className="inline-flex items-center justify-end gap-1">
                                {reviewableMatches[m.id] && (
                                  <button
                                    type="button"
                                    disabled={!aiAdvisorEnabled && !reviewableMatches[m.id].hasReview}
                                    onClick={() => setActiveAiReview(reviewableMatches[m.id])}
                                    className="inline-flex items-center gap-1 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2 py-1 text-[11px] font-semibold text-[var(--accent-text)] hover:brightness-105 transition disabled:opacity-45 disabled:cursor-not-allowed"
                                    title={
                                      !aiAdvisorEnabled && !reviewableMatches[m.id].hasReview
                                        ? "请先开启「AI 军师与战后复盘」插件后再生成复盘"
                                        : reviewableMatches[m.id].hasReview
                                          ? "只读查看已缓存的 AI 深度复盘"
                                          : "生成并查看该局的 AI 深度复盘"
                                    }
                                  >
                                    <BrainCircuit className="h-3 w-3" />
                                    {reviewableMatches[m.id].hasReview
                                      ? "查看复盘"
                                      : aiAdvisorEnabled
                                        ? "AI 复盘"
                                        : "需先启用"}
                                  </button>
                                )}
                                <button
                                  onClick={() => handleRequestDeleteMatch(m)}
                                  className="rounded-lg p-1 text-[var(--text-tertiary)] hover:bg-rose-500/12 hover:text-rose-500 transition"
                                  title="删除战绩记录"
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>

                {/* Pagination Bar */}
                {totalPages > 1 && (
                  <div className="flex items-center justify-between border-t border-[var(--border)] pt-3 text-xs text-[var(--text-secondary)]">
                    <span>
                      共 <strong className="text-[var(--text-primary)]">{totalFilteredCount}</strong>{" "}
                      条记录 · 第{" "}
                      <strong className="text-[var(--text-primary)]">{page}</strong> / {totalPages}{" "}
                      页
                    </span>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={page <= 1 || loadingPage}
                        onClick={() => setPage((p) => Math.max(1, p - 1))}
                        className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2.5 py-1 disabled:opacity-40"
                      >
                        <ChevronLeft className="h-3.5 w-3.5" /> 上一页
                      </button>
                      <button
                        type="button"
                        disabled={page >= totalPages || loadingPage}
                        onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                        className="apple-btn-secondary inline-flex items-center gap-1 rounded-lg px-2.5 py-1 disabled:opacity-40"
                      >
                        下一页 <ChevronRight className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                )}
              </>
          )}
        </div>
      )}

      {/* Sub-Tab 3: Standalone Recording Manager (B4) */}
      {subTab === "recordings" && (
        <div className="apple-card rounded-2xl p-4 space-y-3">
          {rowMessage && (
            <div className="flex items-center justify-between rounded-xl border border-[var(--accent-border)] bg-[var(--accent-soft)] px-3 py-2 text-xs text-[var(--accent-text)]">
              <span>{rowMessage}</span>
              <button
                type="button"
                onClick={() => setRowMessage(null)}
                className="text-[11px] hover:underline"
              >
                关闭
              </button>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <div className="inline-flex rounded-xl border border-[var(--border)] bg-[var(--bg-subtle)] p-0.5">
              {(
                [
                  { id: "ALL", label: `全部录像 (${allRecordings.length})` },
                  {
                    id: "PINNED",
                    label: `已收藏 (${allRecordings.filter((r) => r.recording.pinned).length})`,
                  },
                  { id: "UNLINKED", label: `未绑定对局 (${unlinkedRecCount})` },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setRecordingFilter(opt.id)}
                  className={`rounded-lg px-2.5 py-1 transition-all ${
                    recordingFilter === opt.id
                      ? "bg-[var(--bg-elevated)] text-[var(--text-primary)] shadow-xs ring-1 ring-[var(--border-strong)] font-semibold"
                      : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>
            {loadingRecordings && (
              <span className="inline-flex items-center gap-1 text-[var(--text-tertiary)]">
                <RefreshCw className="h-3 w-3 animate-spin" /> 加载中...
              </span>
            )}
          </div>

          {filteredRecordings.length === 0 ? (
            <div className="flex flex-col items-center justify-center gap-3 py-14 text-center">
              <div className="rounded-2xl bg-[var(--bg-subtle)] p-3 text-[var(--text-tertiary)]">
                <Film className="h-5 w-5" />
              </div>
              <p className="text-xs text-[var(--text-tertiary)]">
                当前分类下暂无录像文件
              </p>
              {recordingFilter !== "ALL" && (
                <button
                  type="button"
                  onClick={() => setRecordingFilter("ALL")}
                  className="apple-btn-secondary rounded-xl px-3 py-1.5 text-xs font-medium"
                >
                  查看全部录像
                </button>
              )}
            </div>
          ) : (
              <div className="overflow-x-auto">
                <table className="w-full text-left text-xs">
                  <thead className="border-b border-[var(--border)] text-[11px] text-[var(--text-secondary)]">
                    <tr>
                      <th className="py-2 pr-3">关联状态</th>
                      <th className="py-2 pr-3">对局信息</th>
                      <th className="py-2 pr-3">时长 / 规格</th>
                      <th className="py-2 pr-3">体积</th>
                      <th className="py-2 pr-3">录制时间</th>
                      <th className="py-2 text-right">操作</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-[var(--border)]">
                    {filteredRecordings.map((item) => {
                      const rec = item.recording;
                      const isLinked = Boolean(rec.matchId && item.matchResult);
                      const isRowCompressing = recorderStatus?.compressingId === rec.id;
                      const oCls = item.opponentClass
                        ? CLASS_META[item.opponentClass] ?? CLASS_META.NEUTRAL
                        : null;
                      return (
                        <tr key={rec.id} className="hover:bg-[var(--bg-hover)] transition-colors">
                          <td className="py-2.5 pr-3">
                            {isLinked ? (
                              <span
                                className={`inline-block rounded-md px-2 py-0.5 text-[10px] font-bold ${
                                  item.matchResult === "WIN"
                                    ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                    : item.matchResult === "LOSS"
                                      ? "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                                      : "bg-zinc-500/15 text-zinc-600 dark:text-zinc-300"
                                }`}
                              >
                                {item.matchResult === "WIN"
                                  ? "已绑定 · 胜"
                                  : item.matchResult === "LOSS"
                                    ? "已绑定 · 负"
                                    : "已绑定 · 平"}
                              </span>
                            ) : (
                              <span className="inline-block rounded-md bg-amber-500/15 px-2 py-0.5 text-[10px] font-semibold text-amber-700 dark:text-amber-300">
                                未绑定对局
                              </span>
                            )}
                          </td>
                          <td className="py-2.5 pr-3">
                            {isLinked ? (
                              <span className="text-[var(--text-primary)]">
                                {item.deckName ||
                                  (item.playerClass ? CLASS_META[item.playerClass]?.zh : "对局")}
                                {oCls && (
                                  <span className="ml-1.5 text-[var(--text-secondary)]">
                                    vs {oCls.zh}
                                    {item.opponentName ? ` (${item.opponentName})` : ""}
                                  </span>
                                )}
                              </span>
                            ) : (
                              <span className="text-[var(--text-tertiary)] truncate max-w-[240px] inline-block align-bottom">
                                {rec.filePath.split(/[\\/]/).pop()}
                              </span>
                            )}
                          </td>
                          <td className="py-2.5 pr-3 font-mono text-[var(--text-secondary)]">
                            {formatTime(rec.durationSec)} · {rec.width}×{rec.height} {rec.fps}fps
                          </td>
                          <td className="py-2.5 pr-3">
                            <span className="text-[var(--text-primary)] font-medium">
                              {formatBytes(rec.fileSizeBytes)}
                            </span>
                            {rec.compressed && (
                              <span className="ml-1.5 rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-300">
                                已压
                              </span>
                            )}
                          </td>
                          <td className="py-2.5 pr-3 text-[var(--text-tertiary)]">
                            {new Date(rec.createdAt * 1000).toLocaleString("zh-CN", {
                              month: "2-digit",
                              day: "2-digit",
                              hour: "2-digit",
                              minute: "2-digit",
                            })}
                          </td>
                          <td className="py-2.5 text-right">
                            <div className="inline-flex items-center gap-1.5">
                              <button
                                onClick={() => handlePlayRecordingItem(item)}
                                className="inline-flex items-center gap-1 rounded-lg bg-[var(--accent-soft)] border border-[var(--accent-border)] px-2 py-1 text-[11px] font-semibold text-[var(--accent-text)] hover:brightness-105 transition"
                              >
                                <Play className="h-3 w-3 fill-current" /> 播放
                              </button>
                              <button
                                onClick={() => handleTogglePin(rec.id, rec.pinned)}
                                className={`rounded p-1 transition ${
                                  rec.pinned
                                    ? "text-[var(--accent)] hover:bg-[var(--accent-soft)]"
                                    : "text-[var(--text-tertiary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                                }`}
                                title={rec.pinned ? "取消收藏锁定" : "收藏锁定（豁免自动清理）"}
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
                                title="使用 FFmpeg 压缩"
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
                                title="打开所在文件夹"
                              >
                                <FolderOpen className="h-3.5 w-3.5" />
                              </button>
                              <button
                                disabled={rec.pinned || isRowCompressing}
                                onClick={() => handleDeleteStandaloneRecording(item)}
                                className="rounded p-1 text-[var(--text-tertiary)] hover:bg-rose-500/12 hover:text-rose-500 disabled:opacity-35 disabled:cursor-not-allowed transition"
                                title={
                                  rec.pinned
                                    ? "已收藏录像不可直接删除，请先取消收藏"
                                    : "永久删除该录像文件"
                                }
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
        </div>
      )}

      {/* Delete Match With Recording Confirmation Modal (B4) */}
      {pendingDeleteMatch && pendingDeleteMatch.recording && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-xs p-4">
          <div className="apple-card w-full max-w-md rounded-2xl p-5 shadow-2xl space-y-4">
            <div className="flex items-start gap-3">
              <div className="rounded-xl bg-amber-500/15 p-2 text-amber-500 shrink-0">
                <AlertTriangle className="h-5 w-5" />
              </div>
              <div className="min-w-0 space-y-1">
                <h3 className="text-sm font-bold text-[var(--text-primary)]">
                  该局包含关联录像，是否一并删除？
                </h3>
                <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                  录像文件大小{" "}
                  <strong className="text-[var(--text-primary)]">
                    {formatBytes(pendingDeleteMatch.recording.fileSizeBytes)}
                  </strong>
                  （时长 {formatTime(pendingDeleteMatch.recording.durationSec)}）。
                  如果选择保留录像，该文件将保留在磁盘中，可在「录像管理 → 未绑定对局」随时查看或播放。
                </p>
              </div>
            </div>

            {pendingDeleteMatch.recording.pinned && (
              <label className="flex items-center gap-2 rounded-xl border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={confirmPinnedDelete}
                  onChange={(e) => setConfirmPinnedDelete(e.target.checked)}
                  className="rounded"
                />
                <span>该录像已标记为「收藏」，我确认要永久删除该收藏录像文件</span>
              </label>
            )}

            <div className="flex flex-wrap items-center justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={deletingBusy}
                onClick={() => {
                  setPendingDeleteMatch(null);
                  setConfirmPinnedDelete(false);
                }}
                className="apple-btn-secondary rounded-xl px-3.5 py-2 text-xs font-medium"
              >
                取消
              </button>
              <button
                type="button"
                disabled={deletingBusy}
                onClick={() => void handleConfirmDeleteMatch(false)}
                className="apple-btn-primary rounded-xl px-3.5 py-2 text-xs font-semibold"
              >
                仅删战绩（保留录像）
              </button>
              <button
                type="button"
                disabled={
                  deletingBusy ||
                  (pendingDeleteMatch.recording.pinned && !confirmPinnedDelete)
                }
                onClick={() => void handleConfirmDeleteMatch(true)}
                className="rounded-xl bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-40 disabled:cursor-not-allowed transition"
              >
                一并删除录像
              </button>
            </div>
          </div>
        </div>
      )}

      {activeReplayMatch && activeReplayMatch.recording && (
        <ReplayVideoModal
          match={activeReplayMatch}
          recording={
            allRecordings.find((x) => x.recording.id === activeReplayMatch.recording?.id)
              ?.recording ??
            pagedMatches.find((x) => x.id === activeReplayMatch.id)?.recording ??
            activeReplayMatch.recording
          }
          compressingId={recorderStatus?.compressingId}
          onClose={() => setActiveReplayMatch(null)}
          onUpdated={() => {
            onRefresh();
            void fetchMatchPage();
            void fetchAllRecordings();
          }}
        />
      )}

      {activeAiReview && (
        <AiReviewModal
          match={activeAiReview}
          onClose={() => setActiveAiReview(null)}
          onReviewUpdated={(matchId, hasReview) => {
            setReviewableMatches((prev) =>
              prev[matchId] ? { ...prev, [matchId]: { ...prev[matchId], hasReview } } : prev
            );
            setActiveAiReview((prev) =>
              prev && prev.matchId === matchId ? { ...prev, hasReview } : prev
            );
          }}
        />
      )}
    </div>
  );
};
