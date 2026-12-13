import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  FolderOpen,
  Maximize,
  Minimize2,
  Pause,
  Pin,
  PinOff,
  Play,
  RefreshCw,
  Trash2,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { api, recordingStreamUrl } from "../lib/tauri";
import {
  CLASS_META,
  formatMetaOf,
  type MatchRecord,
  type RecordingInfo,
  type TurnMarker,
} from "../types/tracker";

interface Props {
  match: MatchRecord;
  recording: RecordingInfo;
  compressingId?: string | null;
  onClose: () => void;
  onUpdated: () => void;
}

const SPEEDS = [0.5, 1, 1.5, 2, 3, 4];

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return "00:00";
  const total = Math.floor(sec);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export const ReplayVideoModal: React.FC<Props> = ({
  match,
  recording: initialRecording,
  compressingId,
  onClose,
  onUpdated,
}) => {
  const [recording, setRecording] = useState<RecordingInfo>(initialRecording);
  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(initialRecording.durationSec || 0);
  const [speed, setSpeed] = useState(1);
  const [muted, setMuted] = useState(false);
  const [volume, setVolume] = useState(0.85);
  const [videoRevision, setVideoRevision] = useState(0);
  const [unmountedForCompress, setUnmountedForCompress] = useState(false);
  const [actionMsg, setActionMsg] = useState<string | null>(null);
  const [videoError, setVideoError] = useState<string | null>(null);

  const videoRef = useRef<HTMLVideoElement | null>(null);
  const playerContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setRecording(initialRecording);
  }, [initialRecording]);

  const isCompressing = compressingId === recording.id || unmountedForCompress;

  const videoSrc = useMemo(() => {
    const base = recordingStreamUrl(recording.id);
    return videoRevision > 0 ? `${base}?v=${videoRevision}` : base;
  }, [recording.id, videoRevision]);

  const activeMarkerIdx = useMemo(() => {
    if (!recording.markers || recording.markers.length === 0) return -1;
    let idx = 0;
    for (let i = 0; i < recording.markers.length; i++) {
      if (currentTime + 0.35 >= recording.markers[i].offsetSec) {
        idx = i;
      } else {
        break;
      }
    }
    return idx;
  }, [recording.markers, currentTime]);

  const togglePlay = () => {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) {
      v.play().catch(() => {});
    } else {
      v.pause();
    }
  };

  const seekTo = (sec: number) => {
    const v = videoRef.current;
    if (!v) return;
    const clamped = Math.max(0, Math.min(duration || recording.durationSec || 0, sec));
    v.currentTime = clamped;
    setCurrentTime(clamped);
  };

  const jumpToMarker = (marker: TurnMarker) => {
    seekTo(marker.offsetSec);
    const v = videoRef.current;
    if (v && v.paused) {
      v.play().catch(() => {});
    }
  };

  const changeSpeed = (nextSpeed: number) => {
    setSpeed(nextSpeed);
    if (videoRef.current) {
      videoRef.current.playbackRate = nextSpeed;
    }
  };

  const toggleMute = () => {
    const next = !muted;
    setMuted(next);
    if (videoRef.current) {
      videoRef.current.muted = next;
    }
  };

  const handleVolumeChange = (nextVol: number) => {
    setVolume(nextVol);
    setMuted(nextVol === 0);
    if (videoRef.current) {
      videoRef.current.volume = nextVol;
      videoRef.current.muted = nextVol === 0;
    }
  };

  const handleFullscreen = () => {
    const el = playerContainerRef.current;
    if (!el) return;
    if (document.fullscreenElement) {
      document.exitFullscreen().catch(() => {});
    } else {
      el.requestFullscreen().catch(() => {});
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      } else if (e.key === " ") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        seekTo((videoRef.current?.currentTime ?? currentTime) - 5);
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        seekTo((videoRef.current?.currentTime ?? currentTime) + 5);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  const handleTogglePin = async () => {
    try {
      const updated = await api.toggleRecordingPin(recording.id, !recording.pinned);
      setRecording(updated);
      onUpdated();
      setActionMsg(updated.pinned ? "已收藏锁定，该录像不会在自动清理时被删除" : "已取消收藏锁定");
    } catch (e) {
      setActionMsg(`操作失败：${String(e)}`);
    }
  };

  const handleCompress = async () => {
    if (isCompressing) return;
    const beforeSize = recording.fileSizeBytes;
    // Unmount <video> so Windows releases any file read handle before FFmpeg replaces the MP4
    setUnmountedForCompress(true);
    setPlaying(false);
    setActionMsg("正在调用本机 FFmpeg 进行高压缩比转码，请稍候...");
    try {
      const updated = await api.compressRecording(recording.id);
      setRecording(updated);
      setVideoRevision((v) => v + 1);
      onUpdated();
      const savedPct =
        beforeSize > 0
          ? Math.max(0, Math.round((1 - updated.fileSizeBytes / beforeSize) * 100))
          : 0;
      setActionMsg(
        `压缩完成：${formatBytes(beforeSize)} → ${formatBytes(updated.fileSizeBytes)}（节省 ${savedPct}%）`
      );
    } catch (e) {
      setActionMsg(`压缩失败：${String(e)}`);
    } finally {
      setUnmountedForCompress(false);
    }
  };

  const handleDelete = async () => {
    try {
      setUnmountedForCompress(true);
      await api.deleteRecording(recording.id);
      onUpdated();
      onClose();
    } catch (e) {
      setUnmountedForCompress(false);
      setActionMsg(`删除失败：${String(e)}`);
    }
  };

  const pCls = CLASS_META[match.playerClass] ?? CLASS_META.NEUTRAL;
  const oCls = CLASS_META[match.opponentClass] ?? CLASS_META.NEUTRAL;
  const effectiveDuration = Math.max(duration, recording.durationSec, 1);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 dark:bg-black/80 p-4 backdrop-blur-md">
      <div className="flex h-[90vh] w-full max-w-6xl flex-col overflow-hidden rounded-2xl border border-[var(--border-strong)] bg-[var(--bg-elevated)] shadow-2xl">
        {/* Top Header */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)] bg-[var(--bg-elevated)] px-5 py-3">
          <div className="flex flex-wrap items-center gap-2.5 text-xs">
            <span
              className={`rounded-md px-2 py-0.5 text-[11px] font-bold ${
                match.result === "WIN"
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                  : match.result === "LOSS"
                    ? "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                    : "bg-zinc-500/15 text-zinc-600 dark:text-zinc-300"
              }`}
            >
              {match.result === "WIN" ? "胜" : match.result === "LOSS" ? "负" : "平"}
            </span>
            <span
              className={`rounded-md border px-2 py-0.5 text-[11px] font-medium ${
                formatMetaOf(match.gameFormat).badge
              }`}
            >
              {formatMetaOf(match.gameFormat).zh}
            </span>
            <span className="font-semibold text-[var(--text-primary)]">
              {match.deckName || pCls.zh}
            </span>
            <span className="text-[var(--text-tertiary)]">vs</span>
            <span className="font-semibold" style={{ color: oCls.color }}>
              {oCls.zh}
            </span>
            {match.opponentName && (
              <span className="text-[var(--text-secondary)]">({match.opponentName})</span>
            )}
            <span className="apple-subtle rounded-full px-2 py-0.5 text-[11px] text-[var(--text-secondary)]">
              {recording.width}×{recording.height} · {recording.fps}fps
            </span>
            <span className="apple-subtle rounded-full px-2 py-0.5 text-[11px] text-[var(--text-secondary)]">
              {formatBytes(recording.fileSizeBytes)}
            </span>
            {recording.hasAudio && (
              <span className="rounded-full border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2 py-0.5 text-[11px] text-[var(--accent-text)]">
                游戏音效
              </span>
            )}
            {recording.compressed && (
              <span className="rounded-full border border-emerald-500/30 bg-emerald-500/15 px-2 py-0.5 text-[11px] text-emerald-700 dark:text-emerald-300">
                已压缩
              </span>
            )}
          </div>

          <div className="flex items-center gap-2">
            <button
              onClick={handleTogglePin}
              className={`flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-medium transition ${
                recording.pinned
                  ? "border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
                  : "apple-btn-secondary"
              }`}
              title={recording.pinned ? "取消收藏锁定" : "收藏锁定（豁免自动清理）"}
            >
              {recording.pinned ? <Pin className="h-3.5 w-3.5" /> : <PinOff className="h-3.5 w-3.5" />}
              {recording.pinned ? "已收藏" : "收藏"}
            </button>

            <button
              onClick={handleCompress}
              disabled={isCompressing}
              className="flex items-center gap-1 rounded-lg border border-[var(--accent-border)] bg-[var(--accent-soft)] px-2.5 py-1 text-xs font-medium text-[var(--accent-text)] hover:brightness-105 disabled:opacity-50 transition"
              title="使用本机 FFmpeg 手动压缩体积"
            >
              {isCompressing ? (
                <RefreshCw className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Minimize2 className="h-3.5 w-3.5" />
              )}
              {isCompressing ? "压缩中..." : "FFmpeg 压缩"}
            </button>

            <button
              onClick={() => api.openRecordingFolder(recording.id)}
              className="apple-btn-secondary rounded-lg p-1.5"
              title="在文件夹中定位 MP4"
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>

            <button
              onClick={handleDelete}
              className="rounded-lg border border-rose-500/30 bg-rose-500/10 p-1.5 text-rose-600 dark:text-rose-300 hover:bg-rose-500/20 transition"
              title="删除该录像文件（保留文字战绩）"
            >
              <Trash2 className="h-3.5 w-3.5" />
            </button>

            <button
              onClick={onClose}
              className="apple-btn-secondary rounded-lg p-1.5"
              title="关闭 (Esc)"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {actionMsg && (
          <div className="border-b border-[var(--accent-border)] bg-[var(--accent-soft)] px-5 py-2 text-xs text-[var(--accent-text)]">
            {actionMsg}
          </div>
        )}

        {/* Body: Video + Turn Timeline Sidebar */}
        <div className="flex min-h-0 flex-1 flex-col lg:flex-row">
          {/* Left: Video Canvas (cinema black) + Controls */}
          <div
            ref={playerContainerRef}
            className="flex min-h-0 flex-1 flex-col bg-black"
          >
            <div
              onClick={togglePlay}
              className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-black cursor-pointer"
            >
              {unmountedForCompress ? (
                <div className="flex flex-col items-center gap-3 text-xs text-zinc-300">
                  <RefreshCw className="h-8 w-8 animate-spin text-[#2997ff]" />
                  <div>正在调用 FFmpeg 压缩视频并替换原文件...</div>
                </div>
              ) : videoError ? (
                <div className="px-6 text-center text-xs text-rose-300 space-y-3 max-w-md">
                  <div className="leading-relaxed">{videoError}</div>
                  <div className="text-zinc-500 break-all text-[11px]">{recording.filePath}</div>
                  <div>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        api.openRecordingFolder(recording.id);
                      }}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/10 px-3 py-1.5 text-xs font-medium text-white hover:bg-white/20 transition"
                    >
                      <FolderOpen className="h-3.5 w-3.5" /> 打开文件所在目录
                    </button>
                  </div>
                </div>
              ) : (
                <video
                  key={videoSrc}
                  ref={videoRef}
                  src={videoSrc}
                  className="max-h-full max-w-full object-contain"
                  preload="metadata"
                  onLoadedMetadata={(e) => {
                    const v = e.currentTarget;
                    if (Number.isFinite(v.duration) && v.duration > 0) {
                      setDuration(v.duration);
                    }
                    v.playbackRate = speed;
                    v.volume = volume;
                    v.muted = muted;
                    setVideoError(null);
                  }}
                  onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime)}
                  onPlay={() => setPlaying(true)}
                  onPause={() => setPlaying(false)}
                  onEnded={() => setPlaying(false)}
                  onError={() =>
                    setVideoError(
                      "无法在内置播放器中解码或加载该录像。若文件未被移动且采用了 HEVC (H.265) 编码，可能是系统缺少 HEVC 视频扩展，可点击下方按钮用外部播放器（如 mpv / PotPlayer）观看。"
                    )
                  }
                />
              )}
            </div>

            {/* Control Bar */}
            <div className="space-y-2 border-t border-[var(--border)] bg-[var(--bg-elevated)] px-4 py-3">
              {/* Progress Bar with Visual Turn Markers */}
              <div className="relative flex items-center pt-1">
                <input
                  type="range"
                  min={0}
                  max={effectiveDuration}
                  step={0.1}
                  value={Math.min(currentTime, effectiveDuration)}
                  onChange={(e) => seekTo(Number(e.target.value))}
                  className="relative z-10 h-1.5 w-full cursor-pointer accent-[var(--accent)]"
                />
                {/* Turn Marker Dots on Seek Bar */}
                <div className="pointer-events-none absolute inset-x-0 top-0.5 h-3">
                  {recording.markers.map((m, idx) => {
                    const pct = Math.min(
                      99,
                      Math.max(0.5, (m.offsetSec / effectiveDuration) * 100)
                    );
                    return (
                      <div
                        key={`${m.phase}-${m.turn}-${idx}`}
                        style={{ left: `${pct}%` }}
                        className={`absolute top-1 h-2 w-1 -translate-x-1/2 rounded-full ${
                          m.phase === "MULLIGAN"
                            ? "bg-purple-500"
                            : m.isPlayerTurn
                              ? "bg-[var(--accent)]"
                              : "bg-rose-500"
                        }`}
                      />
                    );
                  })}
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                <div className="flex items-center gap-3">
                  <button
                    onClick={togglePlay}
                    className="apple-btn-primary flex h-8 w-8 items-center justify-center rounded-full"
                    title="播放 / 暂停 (空格)"
                  >
                    {playing ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4 ml-0.5" />}
                  </button>
                  <span className="font-mono text-[var(--text-secondary)]">
                    {formatTime(currentTime)} / {formatTime(effectiveDuration)}
                  </span>

                  {/* Volume */}
                  <div className="flex items-center gap-1.5">
                    <button
                      onClick={toggleMute}
                      className="rounded p-1 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                      title="静音切换"
                    >
                      {muted || volume === 0 ? (
                        <VolumeX className="h-4 w-4 text-[var(--text-tertiary)]" />
                      ) : (
                        <Volume2 className="h-4 w-4" />
                      )}
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={1}
                      step={0.05}
                      value={muted ? 0 : volume}
                      onChange={(e) => handleVolumeChange(Number(e.target.value))}
                      className="w-16 accent-[var(--accent)]"
                    />
                  </div>
                </div>

                {/* Playback Speeds + Fullscreen */}
                <div className="flex items-center gap-1.5">
                  {SPEEDS.map((s) => (
                    <button
                      key={s}
                      onClick={() => changeSpeed(s)}
                      className={`rounded-md px-2 py-1 text-[11px] font-semibold transition ${
                        speed === s
                          ? "apple-btn-primary"
                          : "bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      {s}x
                    </button>
                  ))}
                  <button
                    onClick={handleFullscreen}
                    className="ml-1 rounded-lg bg-[var(--bg-subtle)] p-1.5 text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    title="全屏播放"
                  >
                    <Maximize className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          {/* Right: Turn Timeline Jump Panel */}
          <div className="flex w-full shrink-0 flex-col border-t border-[var(--border)] bg-[var(--bg)] lg:w-64 lg:border-l lg:border-t-0">
            <div className="flex items-center justify-between border-b border-[var(--border)] px-4 py-3 text-xs font-semibold text-[var(--text-primary)]">
              <span>回合时间轴</span>
              <span className="text-[11px] font-normal text-[var(--text-secondary)]">
                {recording.markers.length} 个节点
              </span>
            </div>
            <div className="flex-1 overflow-y-auto p-2 space-y-1">
              {recording.markers.length === 0 ? (
                <div className="py-8 text-center text-xs text-[var(--text-tertiary)]">
                  该录像暂无回合打点记录
                </div>
              ) : (
                recording.markers.map((marker, idx) => {
                  const isActive = idx === activeMarkerIdx;
                  return (
                    <button
                      key={`${marker.phase}-${marker.turn}-${idx}`}
                      onClick={() => jumpToMarker(marker)}
                      className={`flex w-full items-center justify-between rounded-xl px-3 py-2 text-left text-xs transition ${
                        isActive
                          ? "border border-[var(--accent-border)] bg-[var(--accent-soft)] text-[var(--accent-text)] font-semibold"
                          : "border border-transparent text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      <div className="flex items-center gap-2">
                        <span
                          className={`h-2 w-2 rounded-full ${
                            marker.phase === "MULLIGAN"
                              ? "bg-purple-500"
                              : marker.isPlayerTurn
                                ? "bg-[var(--accent)]"
                                : "bg-rose-500"
                          }`}
                        />
                        <span className="font-medium">{marker.label}</span>
                      </div>
                      <span className="font-mono text-[11px] text-[var(--text-tertiary)]">
                        {formatTime(marker.offsetSec)}
                      </span>
                    </button>
                  );
                })
              )}
            </div>
            <div className="border-t border-[var(--border)] px-3 py-2 text-[10px] text-[var(--text-tertiary)]">
              快捷键：空格 播放/暂停 · ←/→ 快退/快进 5 秒
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
