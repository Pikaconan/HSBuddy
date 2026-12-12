use crate::models::{FfmpegDetectResult, FpsMetrics, RecorderStatus, TurnMarker};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityPreset {
    Ultra60,
    Native60,
    P1080_60,
}

impl QualityPreset {
    pub fn from_str(s: &str) -> Self {
        match s {
            "ultra60" => Self::Ultra60,
            "1080p60" => Self::P1080_60,
            _ => Self::Native60,
        }
    }

    pub fn use_high_profile(self) -> bool {
        matches!(self, Self::Ultra60)
    }

    /// Compute even-aligned `(dst_w, dst_h, fps, video_bitrate_bps)` for H.264 encoding.
    pub fn compute_params(self, src_w: u32, src_h: u32) -> (u32, u32, u32, u32) {
        let sw = src_w.max(64);
        let sh = src_h.max(64);
        let max_h = match self {
            Self::Ultra60 | Self::Native60 => 2160,
            Self::P1080_60 => 1080,
        };
        let (raw_w, raw_h) = if sh > max_h {
            let scale = max_h as f64 / sh as f64;
            ((sw as f64 * scale).round() as u32, max_h)
        } else {
            (sw, sh)
        };
        // H.264 NV12 requires even dimensions
        let dst_w = (raw_w & !1).max(64);
        let dst_h = (raw_h & !1).max(64);

        let (fps, bitrate) = match self {
            Self::Ultra60 => {
                let px_ratio = (dst_w as f64 * dst_h as f64) / (1920.0 * 1080.0);
                let bps = (px_ratio * 12_000_000.0).clamp(8_000_000.0, 35_000_000.0) as u32;
                (60, bps)
            }
            Self::Native60 => {
                let px_ratio = (dst_w as f64 * dst_h as f64) / (1920.0 * 1080.0);
                let bps = (px_ratio * 6_000_000.0).clamp(2_500_000.0, 12_000_000.0) as u32;
                (60, bps)
            }
            Self::P1080_60 => (60, 8_000_000),
        };
        (dst_w, dst_h, fps, bitrate)
    }
}

/// Resolve the effective recordings directory (custom dir if non-empty, else `Videos/HSBuddy`).
pub fn effective_recording_dir(custom_dir: &str) -> PathBuf {
    let trimmed = custom_dir.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    dirs::video_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HSBuddy")
}

/// Parse an HTTP `Range` header (`bytes=start-end`, `bytes=start-`, `bytes=-suffix`) into inclusive `(start, end)`.
pub fn parse_http_range(range_header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = range_header.trim().strip_prefix("bytes=")?;
    let first_range = spec.split(',').next()?.trim();
    let (start_s, end_s) = first_range.split_once('-')?;

    if start_s.is_empty() {
        // Suffix byte range: `-N` => last N bytes
        let suffix: u64 = end_s.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        Some((start, total_len - 1))
    } else {
        let start: u64 = start_s.trim().parse().ok()?;
        if start >= total_len {
            return None;
        }
        let end = if end_s.trim().is_empty() {
            total_len - 1
        } else {
            end_s.trim().parse::<u64>().ok()?.min(total_len - 1)
        };
        if end < start {
            return None;
        }
        Some((start, end))
    }
}

fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Detect whether FFmpeg is available at `custom_path` (or system `PATH` if empty).
pub fn detect_ffmpeg(custom_path: &str) -> FfmpegDetectResult {
    let candidate = if custom_path.trim().is_empty() {
        "ffmpeg".to_string()
    } else {
        custom_path.trim().to_string()
    };

    match hidden_command(&candidate).arg("-version").output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let first_line = stdout.lines().next().unwrap_or("ffmpeg").trim().to_string();
            FfmpegDetectResult {
                found: true,
                resolved_path: Some(candidate),
                version: Some(first_line),
            }
        }
        _ => FfmpegDetectResult {
            found: false,
            resolved_path: None,
            version: None,
        },
    }
}

/// Manually compress an existing MP4 recording with FFmpeg (H.264 CRF 26 + faststart + AAC 96k)
/// and atomically replace the original file on success. Returns the new file size in bytes.
pub fn compress_with_ffmpeg(custom_ffmpeg: &str, input_path: &Path) -> Result<u64, String> {
    if !input_path.exists() {
        return Err("录像文件不存在，可能已被移动或删除".to_string());
    }
    let ffmpeg_bin = if custom_ffmpeg.trim().is_empty() {
        "ffmpeg"
    } else {
        custom_ffmpeg.trim()
    };

    let parent = input_path
        .parent()
        .ok_or_else(|| "无法解析录像目录".to_string())?;
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("replay");
    let tmp_path = parent.join(format!("{}.hsbuddy_compress.mp4", stem));
    let bak_path = parent.join(format!("{}.hsbuddy_orig.bak", stem));

    let _ = std::fs::remove_file(&tmp_path);
    let _ = std::fs::remove_file(&bak_path);

    let output = hidden_command(ffmpeg_bin)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
        ])
        .arg(input_path)
        .args([
            "-c:v",
            "libx264",
            "-crf",
            "26",
            "-preset",
            "medium",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
        ])
        .arg(&tmp_path)
        .output()
        .map_err(|e| format!("无法启动 FFmpeg（请检查设置页路径或安装 FFmpeg）：{}", e))?;

    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("FFmpeg 压缩失败：{}", stderr.trim()));
    }

    let new_size = std::fs::metadata(&tmp_path)
        .map(|m| m.len())
        .unwrap_or(0);
    if new_size == 0 {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("FFmpeg 输出文件为空".to_string());
    }

    // Safe swap: orig -> bak, tmp -> orig, delete bak
    if let Err(e) = std::fs::rename(input_path, &bak_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("替换原录像文件失败（可能正在播放中）：{}", e));
    }
    if let Err(e) = std::fs::rename(&tmp_path, input_path) {
        let _ = std::fs::rename(&bak_path, input_path);
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("写入压缩后文件失败：{}", e));
    }
    let _ = std::fs::remove_file(&bak_path);
    Ok(new_size)
}

/// Lock-light rolling FPS tracker computing average Game FPS, 1% Low FPS (micro-stutter metric),
/// Encoder FPS, and dropped frame counts.
pub struct FpsTracker {
    game_state: Mutex<(Option<Instant>, VecDeque<(Instant, f64)>)>,
    encode_times: Mutex<VecDeque<Instant>>,
    dropped_frames: AtomicU64,
}

impl Default for FpsTracker {
    fn default() -> Self {
        Self {
            game_state: Mutex::new((None, VecDeque::with_capacity(256))),
            encode_times: Mutex::new(VecDeque::with_capacity(128)),
            dropped_frames: AtomicU64::new(0),
        }
    }
}

impl FpsTracker {
    pub fn record_game_frame(&self, now: Instant) {
        if let Ok(mut guard) = self.game_state.lock() {
            if let Some(prev) = guard.0 {
                let dt_ms = now.saturating_duration_since(prev).as_secs_f64() * 1000.0;
                // Ignore unrealistic micro-bursts (< 1ms) or long paused/minimized gaps (> 500ms)
                if (1.0..=500.0).contains(&dt_ms) {
                    guard.1.push_back((now, dt_ms));
                    while guard.1.len() > 240 {
                        guard.1.pop_front();
                    }
                }
            }
            guard.0 = Some(now);
            let cutoff = now.checked_sub(Duration::from_secs(2));
            if let Some(cut) = cutoff {
                while let Some(&(ts, _)) = guard.1.front() {
                    if ts < cut {
                        guard.1.pop_front();
                    } else {
                        break;
                    }
                }
            }
        }
    }

    pub fn record_encoded_frame(&self, now: Instant) {
        if let Ok(mut guard) = self.encode_times.lock() {
            guard.push_back(now);
            if let Some(cut) = now.checked_sub(Duration::from_secs(1)) {
                while let Some(&ts) = guard.front() {
                    if ts < cut {
                        guard.pop_front();
                    } else {
                        break;
                    }
                }
            }
        }
    }

    pub fn record_drop(&self) {
        self.dropped_frames.fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self, monitoring: bool, recording: bool) -> FpsMetrics {
        let now = Instant::now();
        let (game_fps, low1_fps) = if let Ok(mut guard) = self.game_state.lock() {
            if let Some(cut) = now.checked_sub(Duration::from_secs(2)) {
                while let Some(&(ts, _)) = guard.1.front() {
                    if ts < cut {
                        guard.1.pop_front();
                    } else {
                        break;
                    }
                }
            }
            let recent_1s = now.checked_sub(Duration::from_millis(1200));
            let has_recent = guard
                .0
                .map(|t| recent_1s.map(|r| t >= r).unwrap_or(true))
                .unwrap_or(false);
            if !has_recent || guard.1.is_empty() {
                (0.0, 0.0)
            } else {
                let dts: Vec<f64> = guard.1.iter().map(|&(_, dt)| dt).collect();
                let avg_dt = dts.iter().sum::<f64>() / (dts.len() as f64);
                let fps = if avg_dt > 0.0 { 1000.0 / avg_dt } else { 0.0 };

                // Standard 1% Low: mean of the slowest 1% frame intervals in the window
                let mut sorted = dts;
                sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
                let take_n = (sorted.len() / 100).max(1);
                let slow_avg = sorted[..take_n].iter().sum::<f64>() / (take_n as f64);
                let low1 = if slow_avg > 0.0 { 1000.0 / slow_avg } else { 0.0 };
                (
                    (fps * 10.0).round() / 10.0,
                    (low1 * 10.0).round() / 10.0,
                )
            }
        } else {
            (0.0, 0.0)
        };

        let encode_fps = if recording {
            if let Ok(mut guard) = self.encode_times.lock() {
                if let Some(cut) = now.checked_sub(Duration::from_secs(1)) {
                    while let Some(&ts) = guard.front() {
                        if ts < cut {
                            guard.pop_front();
                        } else {
                            break;
                        }
                    }
                }
                guard.len() as f64
            } else {
                0.0
            }
        } else {
            0.0
        };

        FpsMetrics {
            monitoring,
            recording,
            game_fps,
            low1_fps,
            encode_fps,
            dropped_frames: self.dropped_frames.load(Ordering::Relaxed),
        }
    }
}

/// Lightweight WGC count-only FPS monitor used when recording is OFF so the user can A/B compare
/// Hearthstone's FPS & 1% Low with vs without recording. Zero GPU copy, zero encoding.
pub struct FpsMonitorManager {
    stop_flag: Option<Arc<AtomicBool>>,
    tracker: Arc<FpsTracker>,
    worker: Option<JoinHandle<()>>,
    target_hwnd: Option<isize>,
}

impl Default for FpsMonitorManager {
    fn default() -> Self {
        Self {
            stop_flag: None,
            tracker: Arc::new(FpsTracker::default()),
            worker: None,
            target_hwnd: None,
        }
    }
}

impl FpsMonitorManager {
    pub fn is_running(&self) -> bool {
        self.worker
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
    }

    pub fn target_hwnd(&self) -> Option<isize> {
        self.target_hwnd
    }

    pub fn start(&mut self, hwnd: isize) {
        if self.target_hwnd == Some(hwnd) && self.is_running() {
            return;
        }
        self.stop();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let tracker = Arc::new(FpsTracker::default());
        let stop_clone = stop_flag.clone();
        let tracker_clone = tracker.clone();
        let handle = std::thread::spawn(move || {
            platform::fps_monitor_loop(hwnd, stop_clone, tracker_clone);
        });
        self.stop_flag = Some(stop_flag);
        self.tracker = tracker;
        self.worker = Some(handle);
        self.target_hwnd = Some(hwnd);
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        self.target_hwnd = None;
    }

    pub fn metrics(&self) -> FpsMetrics {
        self.tracker.snapshot(self.is_running(), false)
    }
}

#[derive(Debug, Clone)]
pub struct FinishedRecording {
    pub file_path: PathBuf,
    pub file_size_bytes: u64,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub has_audio: bool,
    pub markers: Vec<TurnMarker>,
}

struct ActiveSession {
    file_path: PathBuf,
    started_at: Instant,
    width: u32,
    height: u32,
    fps: u32,
    has_audio: bool,
    stop_flag: Arc<AtomicBool>,
    markers: Arc<Mutex<Vec<TurnMarker>>>,
    fps_tracker: Arc<FpsTracker>,
    worker: Option<JoinHandle<Result<u64, String>>>,
}

pub struct RecorderManager {
    active: Option<ActiveSession>,
    last_error: Option<String>,
    compressing_id: Option<String>,
}

impl Default for RecorderManager {
    fn default() -> Self {
        Self {
            active: None,
            last_error: None,
            compressing_id: None,
        }
    }
}

impl RecorderManager {
    pub fn is_recording(&self) -> bool {
        self.active.is_some()
    }

    pub fn set_compressing_id(&mut self, id: Option<String>) {
        self.compressing_id = id;
    }

    pub fn set_error(&mut self, err: Option<String>) {
        self.last_error = err;
    }

    pub fn status(&self) -> RecorderStatus {
        if let Some(sess) = &self.active {
            RecorderStatus {
                recording: true,
                active_file: Some(sess.file_path.to_string_lossy().to_string()),
                elapsed_sec: sess.started_at.elapsed().as_secs_f64(),
                has_audio: sess.has_audio,
                width: sess.width,
                height: sess.height,
                fps: sess.fps,
                last_error: self.last_error.clone(),
                compressing_id: self.compressing_id.clone(),
            }
        } else {
            RecorderStatus {
                recording: false,
                active_file: None,
                elapsed_sec: 0.0,
                has_audio: false,
                width: 0,
                height: 0,
                fps: 0,
                last_error: self.last_error.clone(),
                compressing_id: self.compressing_id.clone(),
            }
        }
    }

    pub fn fps_metrics(&self) -> Option<FpsMetrics> {
        self.active
            .as_ref()
            .map(|sess| sess.fps_tracker.snapshot(true, true))
    }

    pub fn push_marker(&self, turn: i32, phase: &str, is_player_turn: bool, label: String) {
        let Some(sess) = &self.active else {
            return;
        };
        let offset_sec = (sess.started_at.elapsed().as_secs_f64() * 10.0).round() / 10.0;
        if let Ok(mut list) = sess.markers.lock() {
            if let Some(last) = list.last_mut() {
                // Skip exact duplicate
                if last.phase == phase && last.turn == turn && last.is_player_turn == is_player_turn
                {
                    return;
                }
                // Guard against sub-second duplicate timestamps for the same phase/turn
                if last.phase == phase
                    && last.turn == turn
                    && (offset_sec - last.offset_sec).abs() < 0.8
                {
                    last.is_player_turn = is_player_turn;
                    last.label = label;
                    return;
                }
            }
            list.push(TurnMarker {
                turn,
                phase: phase.to_string(),
                is_player_turn,
                offset_sec,
                label,
            });
        }
    }

    pub fn start(
        &mut self,
        hwnd: isize,
        pid: u32,
        output_path: PathBuf,
        quality_str: &str,
        initial_phase: &str,
    ) -> Result<RecorderStatus, String> {
        if self.active.is_some() {
            let _ = self.stop();
        }
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("无法创建录像目录 {:?}: {}", parent, e))?;
        }

        let preset = QualityPreset::from_str(quality_str);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let fps_tracker = Arc::new(FpsTracker::default());
        let (init_tx, init_rx) =
            std::sync::mpsc::channel::<Result<(u32, u32, u32, bool), String>>();

        let path_clone = output_path.clone();
        let stop_clone = stop_flag.clone();
        let fps_clone = fps_tracker.clone();
        let worker = std::thread::spawn(move || {
            platform::record_window_loop(
                hwnd,
                pid,
                &path_clone,
                preset,
                stop_clone,
                fps_clone,
                init_tx,
            )
        });

        let init_res = init_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| "录屏引擎启动超时".to_string())?;

        match init_res {
            Ok((width, height, fps, has_audio)) => {
                self.last_error = None;
                let init_markers = if initial_phase == "MULLIGAN" || initial_phase == "IDLE" {
                    vec![TurnMarker {
                        turn: 0,
                        phase: "MULLIGAN".to_string(),
                        is_player_turn: true,
                        offset_sec: 0.0,
                        label: "进入棋盘 / 换牌".to_string(),
                    }]
                } else {
                    Vec::new()
                };
                self.active = Some(ActiveSession {
                    file_path: output_path,
                    started_at: Instant::now(),
                    width,
                    height,
                    fps,
                    has_audio,
                    stop_flag,
                    markers: Arc::new(Mutex::new(init_markers)),
                    fps_tracker,
                    worker: Some(worker),
                });
                Ok(self.status())
            }
            Err(err) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = worker.join();
                self.last_error = Some(err.clone());
                Err(err)
            }
        }
    }

    pub fn stop(&mut self) -> Option<Result<FinishedRecording, String>> {
        let mut sess = self.active.take()?;
        let duration_sec = sess.started_at.elapsed().as_secs_f64();
        sess.stop_flag.store(true, Ordering::SeqCst);
        let join_res = sess
            .worker
            .take()
            .map(|h| h.join())
            .unwrap_or(Ok(Ok(0)));

        let markers = sess
            .markers
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        match join_res {
            Ok(Ok(frames_written)) => {
                if frames_written == 0 {
                    let _ = std::fs::remove_file(&sess.file_path);
                    return Some(Err("未捕获到任何游戏画面帧".to_string()));
                }
                let file_size_bytes = std::fs::metadata(&sess.file_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                if file_size_bytes == 0 {
                    let _ = std::fs::remove_file(&sess.file_path);
                    return Some(Err("生成的录像文件为空".to_string()));
                }
                Some(Ok(FinishedRecording {
                    file_path: sess.file_path,
                    file_size_bytes,
                    duration_sec,
                    width: sess.width,
                    height: sess.height,
                    fps: sess.fps,
                    has_audio: sess.has_audio,
                    markers,
                }))
            }
            Ok(Err(e)) => {
                let _ = std::fs::remove_file(&sess.file_path);
                self.last_error = Some(e.clone());
                Some(Err(e))
            }
            Err(_) => {
                let _ = std::fs::remove_file(&sess.file_path);
                let msg = "录屏编码线程异常中止".to_string();
                self.last_error = Some(msg.clone());
                Some(Err(msg))
            }
        }
    }
}

/// Convert top-down BGRA (`src_w x src_h`, row stride `src_pitch` bytes) into top-down NV12
/// (`dst_w x dst_h`, even dimensions) with bilinear scaling when dimensions differ.
pub fn bgra_to_nv12(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_pitch: usize,
    dst_w: u32,
    dst_h: u32,
    nv12_out: &mut [u8],
) {
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let sw = src_w as usize;
    let sh = src_h as usize;
    let y_plane_len = dw * dh;
    debug_assert!(nv12_out.len() >= y_plane_len + y_plane_len / 2);

    let (y_plane, uv_plane) = nv12_out.split_at_mut(y_plane_len);
    let same_size = sw == dw && sh == dh;

    // Fast path: 1:1 resolution (no scaling)
    if same_size {
        for y in 0..dh {
            let row_off = y * src_pitch;
            let y_row = &mut y_plane[y * dw..(y + 1) * dw];
            for x in 0..dw {
                let px = row_off + x * 4;
                let b = src[px] as i32;
                let g = src[px + 1] as i32;
                let r = src[px + 2] as i32;
                // BT.601 studio swing Y: [16..235]
                let yv = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
                y_row[x] = yv.clamp(0, 255) as u8;
            }
        }

        for cy in 0..(dh / 2) {
            let sy0 = (cy * 2) * src_pitch;
            let sy1 = (cy * 2 + 1) * src_pitch;
            let uv_row = &mut uv_plane[cy * dw..(cy + 1) * dw];
            for cx in 0..(dw / 2) {
                let x0 = cx * 8;
                let x1 = x0 + 4;
                let b = (src[sy0 + x0] as i32
                    + src[sy0 + x1] as i32
                    + src[sy1 + x0] as i32
                    + src[sy1 + x1] as i32)
                    >> 2;
                let g = (src[sy0 + x0 + 1] as i32
                    + src[sy0 + x1 + 1] as i32
                    + src[sy1 + x0 + 1] as i32
                    + src[sy1 + x1 + 1] as i32)
                    >> 2;
                let r = (src[sy0 + x0 + 2] as i32
                    + src[sy0 + x1 + 2] as i32
                    + src[sy1 + x0 + 2] as i32
                    + src[sy1 + x1 + 2] as i32)
                    >> 2;
                let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                uv_row[cx * 2] = u.clamp(0, 255) as u8;
                uv_row[cx * 2 + 1] = v.clamp(0, 255) as u8;
            }
        }
        return;
    }

    // Scaled path: fixed-point 16.16 bilinear sampling for crisp card text
    let scale_x_fp = ((sw as u64) << 16) / (dw as u64);
    let scale_y_fp = ((sh as u64) << 16) / (dh as u64);
    let max_sx = sw.saturating_sub(1);
    let max_sy = sh.saturating_sub(1);

    let sample_bgra = |fx: u64, fy: u64| -> (i32, i32, i32) {
        let x0 = ((fx >> 16) as usize).min(max_sx);
        let y0 = ((fy >> 16) as usize).min(max_sy);
        let x1 = (x0 + 1).min(max_sx);
        let y1 = (y0 + 1).min(max_sy);
        let wx = ((fx & 0xFFFF) >> 8) as i32; // 0..255
        let wy = ((fy & 0xFFFF) >> 8) as i32;
        let inv_x = 256 - wx;
        let inv_y = 256 - wy;

        let p00 = y0 * src_pitch + x0 * 4;
        let p10 = y0 * src_pitch + x1 * 4;
        let p01 = y1 * src_pitch + x0 * 4;
        let p11 = y1 * src_pitch + x1 * 4;

        let w00 = inv_x * inv_y;
        let w10 = wx * inv_y;
        let w01 = inv_x * wy;
        let w11 = wx * wy;

        let b = (src[p00] as i32 * w00
            + src[p10] as i32 * w10
            + src[p01] as i32 * w01
            + src[p11] as i32 * w11)
            >> 16;
        let g = (src[p00 + 1] as i32 * w00
            + src[p10 + 1] as i32 * w10
            + src[p01 + 1] as i32 * w01
            + src[p11 + 1] as i32 * w11)
            >> 16;
        let r = (src[p00 + 2] as i32 * w00
            + src[p10 + 2] as i32 * w10
            + src[p01 + 2] as i32 * w01
            + src[p11 + 2] as i32 * w11)
            >> 16;
        (b, g, r)
    };

    for y in 0..dh {
        let fy = (y as u64) * scale_y_fp;
        let y_row = &mut y_plane[y * dw..(y + 1) * dw];
        let uv_row_idx = y / 2;
        let write_uv = (y & 1) == 0;
        for x in 0..dw {
            let fx = (x as u64) * scale_x_fp;
            let (b, g, r) = sample_bgra(fx, fy);
            let yv = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            y_row[x] = yv.clamp(0, 255) as u8;
            if write_uv && (x & 1) == 0 {
                let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                let uv_idx = uv_row_idx * dw + x;
                uv_plane[uv_idx] = u.clamp(0, 255) as u8;
                uv_plane[uv_idx + 1] = v.clamp(0, 255) as u8;
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{bgra_to_nv12, FpsTracker, QualityPreset};
    use std::mem::{size_of, ManuallyDrop};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use windows::core::{implement, Interface, PCWSTR, PROPVARIANT};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Graphics::Capture::{
        Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Foundation::{BOOL, HMODULE, HWND};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
        ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor,
        ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
        ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
        D3D11_SDK_VERSION, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
        D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
        D3D11_VPOV_DIMENSION_TEXTURE2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    use windows::Win32::Media::Audio::{
        ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
        IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
        IAudioCaptureClient, IAudioClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
        AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
    };
    use windows::Win32::Media::MediaFoundation::{
        eAVEncH264VProfile_High, eAVEncH264VProfile_Main, IMFAttributes, IMFMediaBuffer,
        IMFMediaType, IMFSample, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM,
        MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup,
        MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFSTARTUP_NOSOCKET,
        MF_LOW_LATENCY, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
        MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
        MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO,
        MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
        MF_SINK_WRITER_DISABLE_THROTTLING, MF_VERSION,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, BLOB, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::VT_BLOB;
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

    const AUDIO_SAMPLE_RATE: u32 = 48_000;
    const AUDIO_CHANNELS: u16 = 2;
    const AUDIO_BITS_PER_SAMPLE: u16 = 16;
    const AUDIO_BLOCK_ALIGN: u16 = AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8); // 4
    const AUDIO_AVG_BYTES_PER_SEC: u32 = AUDIO_SAMPLE_RATE * (AUDIO_BLOCK_ALIGN as u32); // 192000
    const WAVE_FORMAT_PCM_TAG: u16 = 1;

    struct ComMfGuard {
        com_ok: bool,
        mf_ok: bool,
    }

    impl ComMfGuard {
        fn init() -> Result<Self, String> {
            let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let com_ok = com_hr.is_ok();
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }
                .map_err(|e| format!("MFStartup 失败: {}", e))?;
            Ok(Self {
                com_ok,
                mf_ok: true,
            })
        }
    }

    impl Drop for ComMfGuard {
        fn drop(&mut self) {
            if self.mf_ok {
                let _ = unsafe { MFShutdown() };
            }
            if self.com_ok {
                unsafe { CoUninitialize() };
            }
        }
    }

    #[inline]
    fn pack_u64(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct LoopbackCompletionHandler {
        done: Arc<(Mutex<bool>, Condvar)>,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for LoopbackCompletionHandler_Impl {
        fn ActivateCompleted(
            &self,
            _activateoperation: Option<&IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let (lock, cvar) = &*self.done;
            if let Ok(mut guard) = lock.lock() {
                *guard = true;
                cvar.notify_all();
            }
            Ok(())
        }
    }

    struct ProcessAudioCapture {
        audio_client: IAudioClient,
        capture_client: IAudioCaptureClient,
    }

    /// Try to initialize Windows 10 2004+ / Win11 WASAPI Process Loopback exclusively for Hearthstone's PID.
    fn try_init_process_loopback(pid: u32) -> Result<ProcessAudioCapture, String> {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };

        #[repr(C)]
        struct RawBlobPropVariant {
            vt: u16,
            w_reserved1: u16,
            w_reserved2: u16,
            w_reserved3: u16,
            blob: BLOB,
        }

        let prop = RawBlobPropVariant {
            vt: VT_BLOB.0,
            w_reserved1: 0,
            w_reserved2: 0,
            w_reserved3: 0,
            blob: BLOB {
                cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                pBlobData: &mut params as *mut _ as *mut u8,
            },
        };
        debug_assert_eq!(size_of::<RawBlobPropVariant>(), size_of::<PROPVARIANT>());

        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let handler: IActivateAudioInterfaceCompletionHandler = LoopbackCompletionHandler {
            done: done.clone(),
        }
        .into();

        let op = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&prop as *const RawBlobPropVariant as *const PROPVARIANT),
                &handler,
            )
        }
        .map_err(|e| format!("ActivateAudioInterfaceAsync 失败: {}", e))?;

        // Wait up to 1.5s for async activation
        {
            let (lock, cvar) = &*done;
            let guard = lock.lock().map_err(|_| "Audio lock poisoned".to_string())?;
            let (finished, _) = cvar
                .wait_timeout_while(guard, Duration::from_millis(1500), |ready| !*ready)
                .map_err(|_| "Audio wait failed".to_string())?;
            if !*finished {
                return Err("Process Loopback 激活超时".to_string());
            }
        }

        let mut activate_hr = windows::core::HRESULT(0);
        let mut activated_unknown = None;
        unsafe {
            op.GetActivateResult(&mut activate_hr, &mut activated_unknown)
                .map_err(|e| format!("GetActivateResult 失败: {}", e))?;
        }
        activate_hr
            .ok()
            .map_err(|e| format!("Process Loopback HRESULT 失败: {}", e))?;

        let unknown = activated_unknown.ok_or_else(|| "IAudioClient 为空".to_string())?;
        let audio_client: IAudioClient = unknown
            .cast()
            .map_err(|e| format!("Cast IAudioClient 失败: {}", e))?;

        let wfx = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM_TAG,
            nChannels: AUDIO_CHANNELS,
            nSamplesPerSec: AUDIO_SAMPLE_RATE,
            nAvgBytesPerSec: AUDIO_AVG_BYTES_PER_SEC,
            nBlockAlign: AUDIO_BLOCK_ALIGN,
            wBitsPerSample: AUDIO_BITS_PER_SAMPLE,
            cbSize: 0,
        };

        unsafe {
            audio_client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    500_000, // 50ms buffer
                    0,
                    &wfx as *const WAVEFORMATEX,
                    None,
                )
                .map_err(|e| format!("IAudioClient::Initialize 失败: {}", e))?;
        }

        let capture_client: IAudioCaptureClient = unsafe {
            audio_client
                .GetService()
                .map_err(|e| format!("获取 IAudioCaptureClient 失败: {}", e))?
        };
        unsafe {
            audio_client
                .Start()
                .map_err(|e| format!("IAudioClient::Start 失败: {}", e))?;
        }

        Ok(ProcessAudioCapture {
            audio_client,
            capture_client,
        })
    }

    fn build_sink_writer(
        output_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        high_profile: bool,
        with_audio: bool,
        use_hw: bool,
    ) -> Result<(IMFSinkWriter, u32, Option<u32>), String> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4)
                .map_err(|e| format!("MFCreateAttributes 失败: {}", e))?;
            let attrs = attrs.unwrap();
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, if use_hw { 1 } else { 0 });
            let _ = attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);
            let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);

            let wide_path = to_wide(&output_path.to_string_lossy());
            let writer = MFCreateSinkWriterFromURL(PCWSTR(wide_path.as_ptr()), None, &attrs)
                .map_err(|e| format!("MFCreateSinkWriterFromURL 失败: {}", e))?;

            // 1. Video Output (H.264)
            let video_out: IMFMediaType =
                MFCreateMediaType().map_err(|e| format!("MFCreateMediaType 失败: {}", e))?;
            video_out
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            video_out
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(|e| e.to_string())?;
            video_out
                .SetUINT32(&MF_MT_AVG_BITRATE, bitrate)
                .map_err(|e| e.to_string())?;
            video_out
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| e.to_string())?;
            video_out
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))
                .map_err(|e| e.to_string())?;
            video_out
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))
                .map_err(|e| e.to_string())?;
            video_out
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                .map_err(|e| e.to_string())?;
            let profile = if high_profile {
                eAVEncH264VProfile_High.0 as u32
            } else {
                eAVEncH264VProfile_Main.0 as u32
            };
            let _ = video_out.SetUINT32(&MF_MT_MPEG2_PROFILE, profile);

            let video_stream_idx = writer
                .AddStream(&video_out)
                .map_err(|e| format!("AddStream(H264) 失败: {}", e))?;

            // 2. Video Input (NV12)
            let video_in: IMFMediaType =
                MFCreateMediaType().map_err(|e| format!("MFCreateMediaType 失败: {}", e))?;
            video_in
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            video_in
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .map_err(|e| e.to_string())?;
            video_in
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| e.to_string())?;
            video_in
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))
                .map_err(|e| e.to_string())?;
            video_in
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))
                .map_err(|e| e.to_string())?;
            video_in
                .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                .map_err(|e| e.to_string())?;

            writer
                .SetInputMediaType(video_stream_idx, &video_in, None)
                .map_err(|e| format!("SetInputMediaType(NV12) 失败: {}", e))?;

            // 3. Optional Audio Stream (PCM -> AAC 96kbps)
            let audio_stream_idx = if with_audio {
                let audio_out: IMFMediaType =
                    MFCreateMediaType().map_err(|e| format!("MFCreateMediaType 失败: {}", e))?;
                audio_out
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                    .map_err(|e| e.to_string())?;
                audio_out
                    .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
                    .map_err(|e| e.to_string())?;
                audio_out
                    .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)
                    .map_err(|e| e.to_string())?;
                audio_out
                    .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
                    .map_err(|e| e.to_string())?;
                audio_out
                    .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)
                    .map_err(|e| e.to_string())?;
                audio_out
                    .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 12_000) // 96 kbps
                    .map_err(|e| e.to_string())?;
                let _ = audio_out.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0);

                let a_idx = writer
                    .AddStream(&audio_out)
                    .map_err(|e| format!("AddStream(AAC) 失败: {}", e))?;

                let audio_in: IMFMediaType =
                    MFCreateMediaType().map_err(|e| format!("MFCreateMediaType 失败: {}", e))?;
                audio_in
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                    .map_err(|e| e.to_string())?;
                audio_in
                    .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                    .map_err(|e| e.to_string())?;
                audio_in
                    .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)
                    .map_err(|e| e.to_string())?;
                audio_in
                    .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
                    .map_err(|e| e.to_string())?;
                audio_in
                    .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)
                    .map_err(|e| e.to_string())?;
                audio_in
                    .SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, AUDIO_BLOCK_ALIGN as u32)
                    .map_err(|e| e.to_string())?;
                audio_in
                    .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_AVG_BYTES_PER_SEC)
                    .map_err(|e| e.to_string())?;

                writer
                    .SetInputMediaType(a_idx, &audio_in, None)
                    .map_err(|e| format!("SetInputMediaType(PCM) 失败: {}", e))?;
                Some(a_idx)
            } else {
                None
            };

            writer
                .BeginWriting()
                .map_err(|e| format!("SinkWriter::BeginWriting 失败: {}", e))?;

            Ok((writer, video_stream_idx, audio_stream_idx))
        }
    }

    fn write_sample(
        writer: &IMFSinkWriter,
        stream_idx: u32,
        data: &[u8],
        sample_time_hns: i64,
        duration_hns: i64,
    ) -> Result<(), String> {
        unsafe {
            let buffer: IMFMediaBuffer = MFCreateMemoryBuffer(data.len() as u32)
                .map_err(|e| format!("MFCreateMemoryBuffer 失败: {}", e))?;
            let mut ptr = std::ptr::null_mut();
            buffer
                .Lock(&mut ptr, None, None)
                .map_err(|e| format!("Buffer::Lock 失败: {}", e))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            let _ = buffer.Unlock();
            buffer
                .SetCurrentLength(data.len() as u32)
                .map_err(|e| format!("SetCurrentLength 失败: {}", e))?;

            let sample: IMFSample =
                MFCreateSample().map_err(|e| format!("MFCreateSample 失败: {}", e))?;
            sample
                .AddBuffer(&buffer)
                .map_err(|e| format!("AddBuffer 失败: {}", e))?;
            sample
                .SetSampleTime(sample_time_hns)
                .map_err(|e| format!("SetSampleTime 失败: {}", e))?;
            sample
                .SetSampleDuration(duration_hns)
                .map_err(|e| format!("SetSampleDuration 失败: {}", e))?;

            writer
                .WriteSample(stream_idx, &sample)
                .map_err(|e| format!("WriteSample 失败: {}", e))?;
        }
        Ok(())
    }

    struct TimerPeriodGuard;

    impl TimerPeriodGuard {
        fn new() -> Self {
            unsafe {
                let _ = timeBeginPeriod(1);
            }
            Self
        }
    }

    impl Drop for TimerPeriodGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
    }

    /// GPU-accelerated BGRA -> NV12 color converter and high-quality scaler using D3D11 VideoProcessor.
    /// Runs in ~0.3ms on GPU (even in unoptimized debug builds!), eliminating CPU per-pixel loops.
    struct GpuNv12Converter {
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        video_context: ID3D11VideoContext,
        processor: ID3D11VideoProcessor,
        _enumerator: ID3D11VideoProcessorEnumerator,
        bgra_in_tex: ID3D11Texture2D,
        input_view: ID3D11VideoProcessorInputView,
        nv12_out_tex: ID3D11Texture2D,
        output_view: ID3D11VideoProcessorOutputView,
        /// Double-buffered ping-pong staging textures so Map() reads the previous frame
        /// without stalling the GPU pipeline (eliminates micro-stutters).
        nv12_staging_tex: [ID3D11Texture2D; 2],
        write_slot: usize,
        pending_slot: Option<(usize, i64)>,
    }

    impl GpuNv12Converter {
        fn new(
            device: &ID3D11Device,
            context: &ID3D11DeviceContext,
            src_w: u32,
            src_h: u32,
            dst_w: u32,
            dst_h: u32,
            fps: u32,
        ) -> Result<Self, String> {
            let video_device: ID3D11VideoDevice = device
                .cast()
                .map_err(|e| format!("Cast ID3D11VideoDevice 失败: {}", e))?;
            let video_context: ID3D11VideoContext = context
                .cast()
                .map_err(|e| format!("Cast ID3D11VideoContext 失败: {}", e))?;

            let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL {
                    Numerator: fps,
                    Denominator: 1,
                },
                InputWidth: src_w,
                InputHeight: src_h,
                OutputFrameRate: DXGI_RATIONAL {
                    Numerator: fps,
                    Denominator: 1,
                },
                OutputWidth: dst_w,
                OutputHeight: dst_h,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };

            let enumerator = unsafe {
                video_device
                    .CreateVideoProcessorEnumerator(&content_desc)
                    .map_err(|e| format!("CreateVideoProcessorEnumerator 失败: {}", e))?
            };
            let processor = unsafe {
                video_device
                    .CreateVideoProcessor(&enumerator, 0)
                    .map_err(|e| format!("CreateVideoProcessor 失败: {}", e))?
            };

            // Intermediate BGRA GPU texture with VP-compatible bind flags
            let bgra_desc = D3D11_TEXTURE2D_DESC {
                Width: src_w,
                Height: src_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut bgra_in_tex = None;
            unsafe {
                device
                    .CreateTexture2D(&bgra_desc, None, Some(&mut bgra_in_tex))
                    .map_err(|e| format!("CreateTexture2D(BGRA in) 失败: {}", e))?;
            }
            let bgra_in_tex = bgra_in_tex.unwrap();

            let input_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: 0,
                    },
                },
            };
            let bgra_res: ID3D11Resource = bgra_in_tex.cast().map_err(|e| e.to_string())?;
            let mut input_view = None;
            unsafe {
                video_device
                    .CreateVideoProcessorInputView(
                        &bgra_res,
                        &enumerator,
                        &input_view_desc,
                        Some(&mut input_view),
                    )
                    .map_err(|e| format!("CreateVideoProcessorInputView 失败: {}", e))?;
            }
            let input_view = input_view.unwrap();

            // NV12 GPU output texture
            let nv12_desc = D3D11_TEXTURE2D_DESC {
                Width: dst_w,
                Height: dst_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut nv12_out_tex = None;
            unsafe {
                device
                    .CreateTexture2D(&nv12_desc, None, Some(&mut nv12_out_tex))
                    .map_err(|e| format!("CreateTexture2D(NV12 out) 失败: {}", e))?;
            }
            let nv12_out_tex = nv12_out_tex.unwrap();

            let output_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let nv12_res: ID3D11Resource = nv12_out_tex.cast().map_err(|e| e.to_string())?;
            let mut output_view = None;
            unsafe {
                video_device
                    .CreateVideoProcessorOutputView(
                        &nv12_res,
                        &enumerator,
                        &output_view_desc,
                        Some(&mut output_view),
                    )
                    .map_err(|e| format!("CreateVideoProcessorOutputView 失败: {}", e))?;
            }
            let output_view = output_view.unwrap();

            // Double-buffered NV12 CPU-readable staging textures (ping-pong)
            let mut nv12_staging_desc = nv12_desc;
            nv12_staging_desc.Usage = D3D11_USAGE_STAGING;
            nv12_staging_desc.BindFlags = 0;
            nv12_staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging_0 = None;
            let mut staging_1 = None;
            unsafe {
                device
                    .CreateTexture2D(&nv12_staging_desc, None, Some(&mut staging_0))
                    .map_err(|e| format!("CreateTexture2D(NV12 staging 0) 失败: {}", e))?;
                device
                    .CreateTexture2D(&nv12_staging_desc, None, Some(&mut staging_1))
                    .map_err(|e| format!("CreateTexture2D(NV12 staging 1) 失败: {}", e))?;
            }

            Ok(Self {
                src_w,
                src_h,
                dst_w,
                dst_h,
                video_context,
                processor,
                _enumerator: enumerator,
                bgra_in_tex,
                input_view,
                nv12_out_tex,
                output_view,
                nv12_staging_tex: [staging_0.unwrap(), staging_1.unwrap()],
                write_slot: 0,
                pending_slot: None,
            })
        }

        fn read_staging_slot(
            &self,
            d3d_context: &ID3D11DeviceContext,
            slot: usize,
            nv12_out: &mut [u8],
        ) -> Result<(), String> {
            unsafe {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                d3d_context
                    .Map(
                        &self.nv12_staging_tex[slot],
                        0,
                        D3D11_MAP_READ,
                        0,
                        Some(&mut mapped),
                    )
                    .map_err(|e| format!("Map(NV12 staging) 失败: {}", e))?;

                let pitch = mapped.RowPitch as usize;
                let dw = self.dst_w as usize;
                let dh = self.dst_h as usize;
                let total_rows = dh + dh / 2;
                if !mapped.pData.is_null() && nv12_out.len() >= dw * total_rows {
                    let src_base = mapped.pData as *const u8;
                    let dst_base = nv12_out.as_mut_ptr();
                    if pitch == dw {
                        std::ptr::copy_nonoverlapping(src_base, dst_base, dw * total_rows);
                    } else {
                        for row in 0..total_rows {
                            std::ptr::copy_nonoverlapping(
                                src_base.add(row * pitch),
                                dst_base.add(row * dw),
                                dw,
                            );
                        }
                    }
                }
                d3d_context.Unmap(&self.nv12_staging_tex[slot], 0);
            }
            Ok(())
        }

        /// Submit current BGRA texture asynchronously into `write_slot`, and read back the
        /// *previous* frame from `pending_slot` (already finished on GPU -> zero pipeline stall).
        fn submit_and_read_previous(
            &mut self,
            d3d_context: &ID3D11DeviceContext,
            src_bgra_tex: &ID3D11Texture2D,
            ts_hns: i64,
            nv12_out: &mut [u8],
        ) -> Result<Option<i64>, String> {
            let cur_slot = self.write_slot;
            unsafe {
                d3d_context.CopyResource(&self.bgra_in_tex, src_bgra_tex);
                let streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                    Enable: BOOL(1),
                    OutputIndex: 0,
                    InputFrameOrField: 0,
                    PastFrames: 0,
                    FutureFrames: 0,
                    ppPastSurfaces: std::ptr::null_mut(),
                    pInputSurface: ManuallyDrop::new(Some(self.input_view.clone())),
                    ppFutureSurfaces: std::ptr::null_mut(),
                    ppPastSurfacesRight: std::ptr::null_mut(),
                    pInputSurfaceRight: ManuallyDrop::new(None),
                    ppFutureSurfacesRight: std::ptr::null_mut(),
                }];
                let blt_res = self
                    .video_context
                    .VideoProcessorBlt(&self.processor, &self.output_view, 0, &streams);
                let [stream] = streams;
                let _ = ManuallyDrop::into_inner(stream.pInputSurface);
                blt_res.map_err(|e| format!("VideoProcessorBlt 失败: {}", e))?;

                // Queue async GPU -> staging copy for current frame
                d3d_context.CopyResource(&self.nv12_staging_tex[cur_slot], &self.nv12_out_tex);
            }

            let prev = self.pending_slot.replace((cur_slot, ts_hns));
            self.write_slot ^= 1;

            if let Some((prev_slot, prev_ts)) = prev {
                self.read_staging_slot(d3d_context, prev_slot, nv12_out)?;
                Ok(Some(prev_ts))
            } else {
                Ok(None)
            }
        }

        fn flush_pending(
            &mut self,
            d3d_context: &ID3D11DeviceContext,
            nv12_out: &mut [u8],
        ) -> Result<Option<i64>, String> {
            if let Some((prev_slot, prev_ts)) = self.pending_slot.take() {
                self.read_staging_slot(d3d_context, prev_slot, nv12_out)?;
                Ok(Some(prev_ts))
            } else {
                Ok(None)
            }
        }
    }

    fn create_staging_texture(
        device: &ID3D11Device,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> Result<ID3D11Texture2D, String> {
        let mut staging_desc = *desc;
        staging_desc.Usage = D3D11_USAGE_STAGING;
        staging_desc.BindFlags = 0;
        staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        staging_desc.MiscFlags = 0;
        let mut tex = None;
        unsafe {
            device
                .CreateTexture2D(&staging_desc, None, Some(&mut tex))
                .map_err(|e| format!("CreateTexture2D(Staging) 失败: {}", e))?;
        }
        tex.ok_or_else(|| "Staging texture is None".to_string())
    }

    /// Lightweight WGC count-only loop: records Hearthstone's real frame submission rate & 1% Low
    /// without any GPU copy, color conversion, or video encoding.
    pub fn fps_monitor_loop(
        hwnd: isize,
        stop_flag: Arc<AtomicBool>,
        fps_tracker: Arc<FpsTracker>,
    ) {
        let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let _ = fps_monitor_loop_inner(hwnd, stop_flag, fps_tracker);
        if com_ok {
            unsafe { CoUninitialize() };
        }
    }

    fn fps_monitor_loop_inner(
        hwnd: isize,
        stop_flag: Arc<AtomicBool>,
        fps_tracker: Arc<FpsTracker>,
    ) -> Result<(), String> {
        let mut d3d_device: Option<ID3D11Device> = None;
        let feature_levels = [D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )
        }
        .map_err(|e| e.to_string())?;
        let d3d_device = d3d_device.unwrap();
        let dxgi_device: IDXGIDevice = d3d_device.cast().map_err(|e| e.to_string())?;
        let inspectable =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) }.map_err(|e| e.to_string())?;
        let winrt_device: IDirect3DDevice = inspectable.cast().map_err(|e| e.to_string())?;

        let item: GraphicsCaptureItem =
            windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                .and_then(|interop| unsafe { interop.CreateForWindow(HWND(hwnd as *mut _)) })
                .map_err(|e| e.to_string())?;
        let src_size = item.Size().map_err(|e| e.to_string())?;
        if src_size.Width <= 0 || src_size.Height <= 0 {
            return Err("invalid window size".to_string());
        }

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            src_size,
        )
        .map_err(|e| e.to_string())?;

        let closed_flag = Arc::new(AtomicBool::new(false));
        let closed_cb = closed_flag.clone();
        let closed_token = item
            .Closed(&TypedEventHandler::<
                GraphicsCaptureItem,
                windows::core::IInspectable,
            >::new(move |_, _| {
                closed_cb.store(true, Ordering::SeqCst);
                Ok(())
            }))
            .ok();

        let frame_count = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let frame_count_cb = frame_count.clone();
        let pending_resize: Arc<Mutex<Option<windows::Graphics::SizeInt32>>> =
            Arc::new(Mutex::new(None));
        let pending_resize_cb = pending_resize.clone();
        let last_size = Arc::new(Mutex::new(src_size));
        let last_size_cb = last_size.clone();
        let tracker_cb = fps_tracker.clone();
        let token = frame_pool
            .FrameArrived(&TypedEventHandler::<
                Direct3D11CaptureFramePool,
                windows::core::IInspectable,
            >::new(move |sender, _| {
                if let Some(pool) = sender {
                    while let Ok(frame) = pool.TryGetNextFrame() {
                        tracker_cb.record_game_frame(Instant::now());
                        frame_count_cb.fetch_add(1, Ordering::Relaxed);
                        if let Ok(sz) = frame.ContentSize() {
                            if sz.Width > 0 && sz.Height > 0 {
                                if let Ok(mut cur) = last_size_cb.lock() {
                                    if cur.Width != sz.Width || cur.Height != sz.Height {
                                        *cur = sz;
                                        if let Ok(mut pr) = pending_resize_cb.lock() {
                                            *pr = Some(sz);
                                        }
                                    }
                                }
                            }
                        }
                        let _ = frame.Close();
                    }
                }
                Ok(())
            }))
            .map_err(|e| e.to_string())?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .map_err(|e| e.to_string())?;
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 0 });
        session.StartCapture().map_err(|e| e.to_string())?;

        let started_at = Instant::now();
        while !stop_flag.load(Ordering::Relaxed) && !closed_flag.load(Ordering::Relaxed) {
            if let Some(new_sz) = pending_resize.lock().ok().and_then(|mut pr| pr.take()) {
                let _ = frame_pool.Recreate(
                    &winrt_device,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    new_sz,
                );
            }
            // If WGC attached too early while Unity/D3D11 was still initializing and delivered 0 frames
            // for 3.5s, exit cleanly so the supervisor auto-restarts capture without manual toggle.
            if frame_count.load(Ordering::Relaxed) == 0
                && started_at.elapsed() >= Duration::from_millis(3500)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        if let Some(ct) = closed_token {
            let _ = item.RemoveClosed(ct);
        }
        let _ = frame_pool.RemoveFrameArrived(token);
        let _ = session.Close();
        let _ = frame_pool.Close();
        Ok(())
    }

    pub fn record_window_loop(
        hwnd: isize,
        pid: u32,
        output_path: &Path,
        preset: QualityPreset,
        stop_flag: Arc<AtomicBool>,
        fps_tracker: Arc<FpsTracker>,
        init_tx: Sender<Result<(u32, u32, u32, bool), String>>,
    ) -> Result<u64, String> {
        let _timer_guard = TimerPeriodGuard::new();
        let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();

        let res = record_window_loop_inner(
            hwnd,
            pid,
            output_path,
            preset,
            stop_flag,
            fps_tracker,
            init_tx,
        );

        if com_ok {
            unsafe { CoUninitialize() };
        }
        res
    }

    fn record_window_loop_inner(
        hwnd: isize,
        pid: u32,
        output_path: &Path,
        preset: QualityPreset,
        stop_flag: Arc<AtomicBool>,
        fps_tracker: Arc<FpsTracker>,
        init_tx: Sender<Result<(u32, u32, u32, bool), String>>,
    ) -> Result<u64, String> {
        // 1. Create D3D11 device with VIDEO_SUPPORT + BGRA_SUPPORT for GPU VideoProcessor NV12
        let mut d3d_device: Option<ID3D11Device> = None;
        let mut d3d_context: Option<ID3D11DeviceContext> = None;
        let feature_levels = [D3D_FEATURE_LEVEL_11_0];
        let d3d_res = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_context),
            )
        }
        .or_else(|_| unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_context),
            )
        });
        if let Err(e) = d3d_res {
            let msg = format!("D3D11CreateDevice 失败: {}", e);
            let _ = init_tx.send(Err(msg.clone()));
            return Err(msg);
        }
        let d3d_device = d3d_device.unwrap();
        let d3d_context = d3d_context.unwrap();

        let dxgi_device: IDXGIDevice = match d3d_device.cast() {
            Ok(d) => d,
            Err(e) => {
                let msg = format!("获取 IDXGIDevice 失败: {}", e);
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };
        let inspectable = match unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) } {
            Ok(i) => i,
            Err(e) => {
                let msg = format!("CreateDirect3D11DeviceFromDXGIDevice 失败: {}", e);
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };
        let winrt_device: IDirect3DDevice = match inspectable.cast() {
            Ok(d) => d,
            Err(e) => {
                let msg = format!("Cast IDirect3DDevice 失败: {}", e);
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        // 2. Create WGC GraphicsCaptureItem for Hearthstone HWND (excludes overlay!)
        let item: GraphicsCaptureItem = match windows::core::factory::<
            GraphicsCaptureItem,
            IGraphicsCaptureItemInterop,
        >()
        .and_then(|interop| unsafe { interop.CreateForWindow(HWND(hwnd as *mut _)) })
        {
            Ok(it) => it,
            Err(e) => {
                let msg = format!("WGC 绑定炉石窗口失败: {}", e);
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        let src_size = match item.Size() {
            Ok(s) if s.Width > 0 && s.Height > 0 => s,
            _ => {
                let msg = "炉石窗口尺寸无效（可能已最小化）".to_string();
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        let (dst_w, dst_h, fps, bitrate) =
            preset.compute_params(src_size.Width as u32, src_size.Height as u32);
        let high_profile = preset.use_high_profile();

        // 3. Start dedicated MTA audio capture thread for WASAPI Process Loopback
        let (audio_tx, audio_rx) = mpsc::sync_channel::<Vec<u8>>(128);
        let (audio_ready_tx, audio_ready_rx) = mpsc::channel::<bool>();
        let audio_stop_flag = Arc::new(AtomicBool::new(false));
        let audio_stop_clone = audio_stop_flag.clone();
        let main_stop_for_audio = stop_flag.clone();

        let audio_thread = std::thread::spawn(move || {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            match try_init_process_loopback(pid) {
                Ok(ac) => {
                    let _ = audio_ready_tx.send(true);
                    let mut chunk = Vec::with_capacity(AUDIO_AVG_BYTES_PER_SEC as usize / 20);
                    while !main_stop_for_audio.load(Ordering::Relaxed)
                        && !audio_stop_clone.load(Ordering::Relaxed)
                    {
                        loop {
                            let packet_len =
                                match unsafe { ac.capture_client.GetNextPacketSize() } {
                                    Ok(n) => n,
                                    Err(_) => break,
                                };
                            if packet_len == 0 {
                                break;
                            }
                            let mut data_ptr = std::ptr::null_mut();
                            let mut num_frames = 0u32;
                            let mut flags = 0u32;
                            let res = unsafe {
                                ac.capture_client.GetBuffer(
                                    &mut data_ptr,
                                    &mut num_frames,
                                    &mut flags,
                                    None,
                                    None,
                                )
                            };
                            if res.is_err() {
                                break;
                            }
                            let byte_len = (num_frames as usize) * (AUDIO_BLOCK_ALIGN as usize);
                            if byte_len > 0 {
                                chunk.clear();
                                if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0
                                    || data_ptr.is_null()
                                {
                                    chunk.resize(byte_len, 0u8);
                                } else {
                                    let slice = unsafe {
                                        std::slice::from_raw_parts(data_ptr, byte_len)
                                    };
                                    chunk.extend_from_slice(slice);
                                }
                                let _ = audio_tx.try_send(chunk.clone());
                            }
                            let _ = unsafe { ac.capture_client.ReleaseBuffer(num_frames) };
                        }
                        std::thread::sleep(Duration::from_millis(8));
                    }
                    let _ = unsafe { ac.audio_client.Stop() };
                    drop(ac);
                }
                Err(_) => {
                    let _ = audio_ready_tx.send(false);
                }
            }
            if com_ok {
                unsafe { CoUninitialize() };
            }
        });

        let has_audio = audio_ready_rx
            .recv_timeout(Duration::from_millis(1800))
            .unwrap_or(false);

        // 4. Spawn dedicated Media Foundation Encoder Thread (decouples WriteSample from capture loop)
        let (video_tx, video_rx) = mpsc::sync_channel::<(i64, Vec<u8>)>(8);
        let (recycle_tx, recycle_rx) = mpsc::sync_channel::<Vec<u8>>(10);
        let recycle_tx_enc = recycle_tx.clone();
        let (enc_ready_tx, enc_ready_rx) = mpsc::channel::<Result<bool, String>>();
        let out_path_buf = output_path.to_path_buf();
        let frame_duration_hns = (10_000_000i64) / (fps as i64);
        let fps_for_enc = fps_tracker.clone();

        let encoder_thread = std::thread::spawn(move || -> Result<u64, String> {
            let _mf_guard = match ComMfGuard::init() {
                Ok(g) => g,
                Err(e) => {
                    let _ = enc_ready_tx.send(Err(e.clone()));
                    return Err(e);
                }
            };

            let (writer, video_stream_idx, audio_stream_idx, final_has_audio) =
                match build_sink_writer(
                    &out_path_buf,
                    dst_w,
                    dst_h,
                    fps,
                    bitrate,
                    high_profile,
                    has_audio,
                    true,
                )
                .or_else(|_| {
                    build_sink_writer(
                        &out_path_buf,
                        dst_w,
                        dst_h,
                        fps,
                        bitrate,
                        false,
                        has_audio,
                        true,
                    )
                })
                .or_else(|_| {
                    build_sink_writer(
                        &out_path_buf,
                        dst_w,
                        dst_h,
                        fps,
                        bitrate,
                        false,
                        has_audio,
                        false,
                    )
                }) {
                    Ok((w, v, a)) => (w, v, a, a.is_some()),
                    Err(first_err) if has_audio => {
                        match build_sink_writer(
                            &out_path_buf,
                            dst_w,
                            dst_h,
                            fps,
                            bitrate,
                            high_profile,
                            false,
                            true,
                        )
                        .or_else(|_| {
                            build_sink_writer(
                                &out_path_buf,
                                dst_w,
                                dst_h,
                                fps,
                                bitrate,
                                false,
                                false,
                                false,
                            )
                        }) {
                            Ok((w, v, a)) => (w, v, a, false),
                            Err(e) => {
                                let msg = format!("初始化 MP4 编码器失败: {} / {}", first_err, e);
                                let _ = enc_ready_tx.send(Err(msg.clone()));
                                return Err(msg);
                            }
                        }
                    }
                    Err(e) => {
                        let msg = format!("初始化 MP4 编码器失败: {}", e);
                        let _ = enc_ready_tx.send(Err(msg.clone()));
                        return Err(msg);
                    }
                };

            let _ = enc_ready_tx.send(Ok(final_has_audio));

            let mut video_frames_written: u64 = 0;
            let mut audio_frames_written: u64 = 0;

            let drain_audio = |written: &mut u64| {
                if let Some(a_idx) = audio_stream_idx {
                    while let Ok(pcm) = audio_rx.try_recv() {
                        let frames = (pcm.len() / (AUDIO_BLOCK_ALIGN as usize)) as u64;
                        if frames == 0 {
                            continue;
                        }
                        let ts_hns = ((*written as u128) * 10_000_000u128
                            / (AUDIO_SAMPLE_RATE as u128)) as i64;
                        let dur_hns = ((frames as u128) * 10_000_000u128
                            / (AUDIO_SAMPLE_RATE as u128)) as i64;
                        if write_sample(&writer, a_idx, &pcm, ts_hns, dur_hns.max(1)).is_ok() {
                            *written += frames;
                        }
                    }
                }
            };

            loop {
                drain_audio(&mut audio_frames_written);
                match video_rx.recv_timeout(Duration::from_millis(8)) {
                    Ok((ts_hns, buf)) => {
                        if write_sample(
                            &writer,
                            video_stream_idx,
                            &buf,
                            ts_hns,
                            frame_duration_hns,
                        )
                        .is_ok()
                        {
                            video_frames_written += 1;
                            fps_for_enc.record_encoded_frame(Instant::now());
                        }
                        let _ = recycle_tx_enc.try_send(buf);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }

            // Drain any remaining trailing audio packets
            drain_audio(&mut audio_frames_written);

            unsafe {
                writer
                    .Finalize()
                    .map_err(|e| format!("MP4 Finalize 失败: {}", e))?;
            }
            Ok(video_frames_written)
        });

        let final_has_audio = match enc_ready_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(has_a)) => has_a,
            Ok(Err(e)) => {
                audio_stop_flag.store(true, Ordering::SeqCst);
                drop(video_tx);
                let _ = audio_thread.join();
                let _ = encoder_thread.join();
                let _ = init_tx.send(Err(e.clone()));
                return Err(e);
            }
            Err(_) => {
                audio_stop_flag.store(true, Ordering::SeqCst);
                drop(video_tx);
                let _ = audio_thread.join();
                let _ = encoder_thread.join();
                let msg = "MP4 编码线程启动超时".to_string();
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        if !final_has_audio {
            audio_stop_flag.store(true, Ordering::SeqCst);
        }

        // 5. Start WGC FramePool & CaptureSession
        let frame_pool = match Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            3,
            src_size,
        ) {
            Ok(p) => p,
            Err(e) => {
                audio_stop_flag.store(true, Ordering::SeqCst);
                drop(video_tx);
                let _ = audio_thread.join();
                let _ = encoder_thread.join();
                let msg = format!("创建 WGC FramePool 失败: {}", e);
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };

        let frame_signal: Arc<(Mutex<Option<(Direct3D11CaptureFrame, Instant)>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let signal_for_cb = frame_signal.clone();
        let fps_for_cb = fps_tracker.clone();
        let token = frame_pool
            .FrameArrived(&TypedEventHandler::<
                Direct3D11CaptureFramePool,
                windows::core::IInspectable,
            >::new(move |sender, _| {
                if let Some(pool) = sender {
                    while let Ok(frame) = pool.TryGetNextFrame() {
                        let arrival = Instant::now();
                        fps_for_cb.record_game_frame(arrival);
                        let (lock, cvar) = &*signal_for_cb;
                        if let Ok(mut guard) = lock.lock() {
                            if let Some((old, _)) = guard.replace((frame, arrival)) {
                                let _ = old.Close();
                            }
                            cvar.notify_one();
                        }
                    }
                }
                Ok(())
            }))
            .map_err(|e| format!("注册 FrameArrived 失败: {}", e));
        let token = match token {
            Ok(t) => t,
            Err(e) => {
                audio_stop_flag.store(true, Ordering::SeqCst);
                drop(video_tx);
                let _ = audio_thread.join();
                let _ = encoder_thread.join();
                let _ = init_tx.send(Err(e.clone()));
                return Err(e);
            }
        };

        let session = match frame_pool.CreateCaptureSession(&item) {
            Ok(s) => s,
            Err(e) => {
                audio_stop_flag.store(true, Ordering::SeqCst);
                drop(video_tx);
                let _ = audio_thread.join();
                let _ = encoder_thread.join();
                let msg = format!("创建 WGC CaptureSession 失败: {}", e);
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        };
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(true);
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 0 });
        if let Err(e) = session.StartCapture() {
            audio_stop_flag.store(true, Ordering::SeqCst);
            drop(video_tx);
            let _ = audio_thread.join();
            let _ = encoder_thread.join();
            let msg = format!("StartCapture 失败: {}", e);
            let _ = init_tx.send(Err(msg.clone()));
            return Err(msg);
        }

        // Notify caller that recording started successfully
        let _ = init_tx.send(Ok((dst_w, dst_h, fps, final_has_audio)));

        // 6. Event-Driven High-FPS Capture Loop (Plan A: WGC Condvar wake + Ping-Pong GPU Staging VFR)
        let start_instant = Instant::now();
        let frame_interval = Duration::from_secs_f64(1.0 / (fps as f64));
        // Drift-free accumulator so 160Hz/144Hz sources sample cleanly at 60.0fps instead of locking to 160/3=53.3fps
        let mut next_accept_time = start_instant;
        let accept_early_tol = Duration::from_micros(2500);
        let mut last_video_hns: i64 = -1;
        let mut last_emitted_instant = start_instant;

        let nv12_size = (dst_w as usize) * (dst_h as usize) * 3 / 2;
        let mut last_nv12_cache = vec![0u8; nv12_size];
        let mut has_valid_nv12 = false;

        let mut gpu_conv: Option<GpuNv12Converter> = GpuNv12Converter::new(
            &d3d_device,
            &d3d_context,
            src_size.Width as u32,
            src_size.Height as u32,
            dst_w,
            dst_h,
            fps,
        )
        .ok();
        let mut gpu_conv_disabled = gpu_conv.is_none();
        let mut cpu_staging: Option<(u32, u32, ID3D11Texture2D)> = None;
        let mut last_pool_size = src_size;

        struct EmitCtx<'a> {
            last_nv12_cache: &'a mut Vec<u8>,
            has_valid_nv12: &'a mut bool,
            last_video_hns: &'a mut i64,
            last_emitted_instant: &'a mut Instant,
            video_tx: &'a mpsc::SyncSender<(i64, Vec<u8>)>,
            recycle_tx: &'a mpsc::SyncSender<Vec<u8>>,
            fps_tracker: &'a Arc<FpsTracker>,
        }

        impl<'a> EmitCtx<'a> {
            fn emit(&mut self, out_buf: Vec<u8>, raw_ts_hns: i64, now_inst: Instant) {
                self.last_nv12_cache.copy_from_slice(&out_buf);
                *self.has_valid_nv12 = true;
                let mut ts_hns = raw_ts_hns;
                if ts_hns <= *self.last_video_hns {
                    ts_hns = *self.last_video_hns + 10_000;
                }
                *self.last_video_hns = ts_hns;
                *self.last_emitted_instant = now_inst;
                if let Err(mpsc::TrySendError::Full((_, dropped_buf))) =
                    self.video_tx.try_send((ts_hns, out_buf))
                {
                    self.fps_tracker.record_drop();
                    let _ = self.recycle_tx.try_send(dropped_buf);
                }
            }
        }

        let mut emit_ctx = EmitCtx {
            last_nv12_cache: &mut last_nv12_cache,
            has_valid_nv12: &mut has_valid_nv12,
            last_video_hns: &mut last_video_hns,
            last_emitted_instant: &mut last_emitted_instant,
            video_tx: &video_tx,
            recycle_tx: &recycle_tx,
            fps_tracker: &fps_tracker,
        };

        while !stop_flag.load(Ordering::Relaxed) {
            // Wake immediately on WGC FrameArrived (zero 2ms polling miss), timeout 25ms to check stop/heartbeat
            let frame_opt = {
                let (lock, cvar) = &*frame_signal;
                let guard = lock.lock().unwrap();
                if guard.is_some() {
                    let mut g = guard;
                    g.take()
                } else {
                    let (mut g, _) = cvar
                        .wait_timeout(guard, Duration::from_millis(25))
                        .unwrap();
                    g.take()
                }
            };

            let now = Instant::now();
            if let Some((frame, arrival)) = frame_opt {
                // Respect target FPS cap with drift-free virtual clock so 160Hz sources don't beat to 53.3fps
                if arrival + accept_early_tol < next_accept_time {
                    let _ = frame.Close();
                    continue;
                }
                next_accept_time += frame_interval;
                if next_accept_time + frame_interval < arrival {
                    next_accept_time = arrival + frame_interval;
                }

                if let Ok(content_size) = frame.ContentSize() {
                    if content_size.Width > 0
                        && content_size.Height > 0
                        && (content_size.Width != last_pool_size.Width
                            || content_size.Height != last_pool_size.Height)
                    {
                        let _ = frame_pool.Recreate(
                            &winrt_device,
                            DirectXPixelFormat::B8G8R8A8UIntNormalized,
                            3,
                            content_size,
                        );
                        last_pool_size = content_size;
                    }
                }

                let cur_ts_hns = (arrival.saturating_duration_since(start_instant).as_nanos() / 100) as i64;

                if let Ok(surface) = frame.Surface() {
                    if let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() {
                        if let Ok(tex) = unsafe { access.GetInterface::<ID3D11Texture2D>() } {
                            let mut desc = D3D11_TEXTURE2D_DESC::default();
                            unsafe { tex.GetDesc(&mut desc) };

                            let mut out_buf_opt = Some({
                                let mut b = recycle_rx
                                    .try_recv()
                                    .unwrap_or_else(|_| vec![0u8; nv12_size]);
                                if b.len() != nv12_size {
                                    b.resize(nv12_size, 0);
                                }
                                b
                            });

                            let mut handled_by_gpu = false;
                            if !gpu_conv_disabled {
                                let need_reinit = match &gpu_conv {
                                    Some(c) => c.src_w != desc.Width || c.src_h != desc.Height,
                                    None => true,
                                };
                                if need_reinit {
                                    // Flush pending frame from old converter before resizing
                                    if let Some(ref mut old_conv) = gpu_conv {
                                        let mut flush_buf = recycle_rx
                                            .try_recv()
                                            .unwrap_or_else(|_| vec![0u8; nv12_size]);
                                        if flush_buf.len() != nv12_size {
                                            flush_buf.resize(nv12_size, 0);
                                        }
                                        if let Ok(Some(pts)) =
                                            old_conv.flush_pending(&d3d_context, &mut flush_buf)
                                        {
                                            emit_ctx.emit(flush_buf, pts, now);
                                        }
                                    }
                                    match GpuNv12Converter::new(
                                        &d3d_device,
                                        &d3d_context,
                                        desc.Width,
                                        desc.Height,
                                        dst_w,
                                        dst_h,
                                        fps,
                                    ) {
                                        Ok(c) => gpu_conv = Some(c),
                                        Err(_) => {
                                            gpu_conv = None;
                                            gpu_conv_disabled = true;
                                        }
                                    }
                                }

                                if let Some(ref mut conv) = gpu_conv {
                                    if let Some(mut buf) = out_buf_opt.take() {
                                        match conv.submit_and_read_previous(
                                            &d3d_context,
                                            &tex,
                                            cur_ts_hns,
                                            &mut buf,
                                        ) {
                                            Ok(Some(prev_ts_hns)) => {
                                                emit_ctx.emit(buf, prev_ts_hns, now);
                                                handled_by_gpu = true;
                                            }
                                            Ok(None) => {
                                                // First frame queued into ping-pong slot 0; recycle unused buf
                                                let _ = recycle_tx.try_send(buf);
                                                handled_by_gpu = true;
                                            }
                                            Err(_) => {
                                                out_buf_opt = Some(buf);
                                                gpu_conv = None;
                                                gpu_conv_disabled = true;
                                            }
                                        }
                                    }
                                }
                            }

                            // Fallback path: CPU conversion if GPU VideoProcessor is unavailable
                            if !handled_by_gpu {
                                if let Some(mut buf) = out_buf_opt.take() {
                                    let need_new_staging = match &cpu_staging {
                                        Some((w, h, _)) => *w != desc.Width || *h != desc.Height,
                                        None => true,
                                    };
                                    if need_new_staging {
                                        if let Ok(st) = create_staging_texture(&d3d_device, &desc) {
                                            cpu_staging = Some((desc.Width, desc.Height, st));
                                        }
                                    }
                                    let mut converted = false;
                                    if let Some((sw, sh, ref st_tex)) = cpu_staging {
                                        unsafe { d3d_context.CopyResource(st_tex, &tex) };
                                        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                                        if unsafe {
                                            d3d_context.Map(
                                                st_tex,
                                                0,
                                                D3D11_MAP_READ,
                                                0,
                                                Some(&mut mapped),
                                            )
                                        }
                                        .is_ok()
                                        {
                                            let pitch = mapped.RowPitch as usize;
                                            let total_bytes = pitch * (sh as usize);
                                            if !mapped.pData.is_null() && total_bytes > 0 {
                                                let src_slice = unsafe {
                                                    std::slice::from_raw_parts(
                                                        mapped.pData as *const u8,
                                                        total_bytes,
                                                    )
                                                };
                                                bgra_to_nv12(
                                                    src_slice,
                                                    sw,
                                                    sh,
                                                    pitch,
                                                    dst_w,
                                                    dst_h,
                                                    &mut buf,
                                                );
                                                converted = true;
                                            }
                                            unsafe { d3d_context.Unmap(st_tex, 0) };
                                        }
                                    }
                                    if converted {
                                        emit_ctx.emit(buf, cur_ts_hns, now);
                                    } else {
                                        let _ = recycle_tx.try_send(buf);
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = frame.Close();
            } else if *emit_ctx.has_valid_nv12
                && now.duration_since(*emit_ctx.last_emitted_instant) >= Duration::from_millis(100)
            {
                // Static-screen VFR heartbeat every 100ms so player scrubbing stays crisp
                let mut out_buf = recycle_rx
                    .try_recv()
                    .unwrap_or_else(|_| vec![0u8; nv12_size]);
                if out_buf.len() != nv12_size {
                    out_buf.resize(nv12_size, 0);
                }
                out_buf.copy_from_slice(emit_ctx.last_nv12_cache);
                let ts_hns = (now.duration_since(start_instant).as_nanos() / 100) as i64;
                emit_ctx.emit(out_buf, ts_hns, now);
            }
        }

        // Flush the final ping-pong frame still sitting in GPU staging before closing
        if let Some(ref mut conv) = gpu_conv {
            let mut flush_buf = recycle_rx
                .try_recv()
                .unwrap_or_else(|_| vec![0u8; nv12_size]);
            if flush_buf.len() != nv12_size {
                flush_buf.resize(nv12_size, 0);
            }
            if let Ok(Some(pts)) = conv.flush_pending(&d3d_context, &mut flush_buf) {
                emit_ctx.emit(flush_buf, pts, Instant::now());
            }
        }
        drop(emit_ctx);

        // Shutdown capture cleanly, stop audio, then close video channel so encoder finalizes MP4
        let _ = frame_pool.RemoveFrameArrived(token);
        let _ = session.Close();
        let _ = frame_pool.Close();

        audio_stop_flag.store(true, Ordering::SeqCst);
        let _ = audio_thread.join();
        drop(video_tx);

        match encoder_thread.join() {
            Ok(res) => res,
            Err(_) => Err("MP4 编码线程异常退出".to_string()),
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::{FpsTracker, QualityPreset};
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::Sender;
    use std::sync::Arc;

    pub fn fps_monitor_loop(
        _hwnd: isize,
        _stop_flag: Arc<AtomicBool>,
        _fps_tracker: Arc<FpsTracker>,
    ) {
    }

    pub fn record_window_loop(
        _hwnd: isize,
        _pid: u32,
        _output_path: &Path,
        _preset: QualityPreset,
        _stop_flag: Arc<AtomicBool>,
        _fps_tracker: Arc<FpsTracker>,
        init_tx: Sender<Result<(u32, u32, u32, bool), String>>,
    ) -> Result<u64, String> {
        let msg = "当前系统暂不支持原生窗口录屏".to_string();
        let _ = init_tx.send(Err(msg.clone()));
        Err(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quality_preset_even_dimensions() {
        let (w, h, fps, bps) = QualityPreset::Native60.compute_params(1919, 1079);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        assert_eq!(fps, 60);
        assert!(bps >= 2_500_000 && bps <= 12_000_000);

        let (w4k, h4k, fps4k, bps4k) = QualityPreset::Ultra60.compute_params(3840, 2160);
        assert_eq!(w4k, 3840);
        assert_eq!(h4k, 2160);
        assert_eq!(fps4k, 60);
        assert_eq!(bps4k, 35_000_000);

        let (w1080, h1080, fps1080, bps1080) = QualityPreset::P1080_60.compute_params(3840, 2160);
        assert_eq!(w1080, 1920);
        assert_eq!(h1080, 1080);
        assert_eq!(fps1080, 60);
        assert_eq!(bps1080, 8_000_000);
    }

    #[test]
    fn test_parse_http_range() {
        assert_eq!(parse_http_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_http_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_http_range("bytes=500-2000", 1000), Some((500, 999)));
        assert_eq!(parse_http_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_http_range("bytes=1000-", 1000), None);
        assert_eq!(parse_http_range("bytes=200-100", 1000), None);
    }

    #[test]
    fn test_bgra_to_nv12_basic() {
        // 4x4 pure white BGRA -> Y ~ 235, U ~ 128, V ~ 128
        let src = vec![255u8; 4 * 4 * 4];
        let mut nv12 = vec![0u8; 4 * 4 * 3 / 2];
        bgra_to_nv12(&src, 4, 4, 16, 4, 4, &mut nv12);
        assert!(nv12[0] >= 230 && nv12[0] <= 240);
        assert!((nv12[16] as i32 - 128).abs() <= 2);
        assert!((nv12[17] as i32 - 128).abs() <= 2);

        // Scaled 4x4 -> 2x2
        let mut nv12_small = vec![0u8; 2 * 2 * 3 / 2];
        bgra_to_nv12(&src, 4, 4, 16, 2, 2, &mut nv12_small);
        assert!(nv12_small[0] >= 230 && nv12_small[0] <= 240);
    }

    #[test]
    fn test_fps_tracker_average_and_low1() {
        let tracker = FpsTracker::default();
        let base = Instant::now();
        // Simulate 100 frames: 99 at ~16.67ms (60fps) + 1 hitch at 50ms (20fps)
        let mut t = base;
        tracker.record_game_frame(t);
        for i in 0..100 {
            let dt = if i == 50 {
                Duration::from_millis(50)
            } else {
                Duration::from_micros(16_667)
            };
            t += dt;
            tracker.record_game_frame(t);
        }
        let m = tracker.snapshot(true, false);
        assert!(m.monitoring);
        assert!(m.game_fps > 55.0 && m.game_fps < 61.0);
        // Slowest 1% (1 frame of 50ms) => ~20 fps
        assert!(m.low1_fps > 18.0 && m.low1_fps < 22.0);
    }
}
