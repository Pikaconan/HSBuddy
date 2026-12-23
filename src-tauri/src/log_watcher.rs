use crate::overlay_win32::find_hearthstone_install_dir;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

fn candidate_logs_dirs() -> Vec<PathBuf> {
    let mut dirs_list = Vec::new();
    // 1. Live running Hearthstone.exe directory (most accurate on any drive/custom install)
    if let Some(install_dir) = find_hearthstone_install_dir() {
        dirs_list.push(install_dir.join("Logs"));
    }
    // 2. Common Windows Hearthstone installation paths
    for p in [
        r"C:\Program Files (x86)\Hearthstone\Logs",
        r"C:\Program Files\Hearthstone\Logs",
        r"D:\Hearthstone\Logs",
        r"D:\Games\Hearthstone\Logs",
        r"D:\Battle.net\Hearthstone\Logs",
        r"E:\Hearthstone\Logs",
        r"E:\Games\Hearthstone\Logs",
        r"C:\Hearthstone\Logs",
    ] {
        let pb = PathBuf::from(p);
        if !dirs_list.contains(&pb) {
            dirs_list.push(pb);
        }
    }
    // 3. Fallback: %LOCALAPPDATA%\Blizzard\Hearthstone\Logs
    let local = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Blizzard")
        .join("Hearthstone")
        .join("Logs");
    if !dirs_list.contains(&local) {
        dirs_list.push(local);
    }
    dirs_list
}

/// Find the newest Hearthstone session directory (`Hearthstone_YYYY_MM_DD_HH_MM_SS`),
/// regardless of whether `Power.log` has been created yet in this session.
pub fn find_latest_session_dir() -> (PathBuf, Option<PathBuf>) {
    let candidates = candidate_logs_dirs();
    let mut best_dir: Option<PathBuf> = None;
    let mut newest: Option<(String, std::time::SystemTime, PathBuf, PathBuf)> = None;

    for base in &candidates {
        if !base.exists() {
            continue;
        }
        if best_dir.is_none() {
            best_dir = Some(base.clone());
        }
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let folder_name = entry.file_name().to_string_lossy().to_string();
                    let is_hs_session = folder_name.starts_with("Hearthstone_")
                        || path.join("LoadingScreen.log").exists()
                        || path.join("Power.log").exists()
                        || path.join("Decks.log").exists();
                    if !is_hs_session {
                        continue;
                    }
                    let mtime = path
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    // Folder names are `Hearthstone_YYYY_MM_DD_HH_MM_SS`, so lexicographical order is chronological
                    let is_newer = match &newest {
                        None => true,
                        Some((prev_name, prev_time, _, _)) => {
                            if folder_name.starts_with("Hearthstone_")
                                && prev_name.starts_with("Hearthstone_")
                            {
                                folder_name > *prev_name
                            } else {
                                mtime > *prev_time
                            }
                        }
                    };
                    if is_newer {
                        newest = Some((folder_name, mtime, base.clone(), path));
                    }
                }
            }
        }
    }

    if let Some((_, _, base, session_dir)) = newest {
        (base, Some(session_dir))
    } else {
        (
            best_dir.unwrap_or_else(|| candidates.into_iter().next().unwrap_or_default()),
            None,
        )
    }
}

/// Find the newest Hearthstone `Power.log` across the running install directory, common install paths, and LocalAppData.
/// Used by Settings diagnostics (`log_config::check_log_config`).
pub fn find_latest_power_log() -> (PathBuf, Option<PathBuf>) {
    let candidates = candidate_logs_dirs();
    let mut best_dir: Option<PathBuf> = None;
    let mut newest: Option<(String, std::time::SystemTime, PathBuf, PathBuf)> = None;

    for base in &candidates {
        if !base.exists() {
            continue;
        }
        if best_dir.is_none() {
            best_dir = Some(base.clone());
        }
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let folder_name = entry.file_name().to_string_lossy().to_string();
                    let candidate = path.join("Power.log");
                    if candidate.exists() {
                        let mtime = path
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        // Folder names are `Hearthstone_YYYY_MM_DD_HH_MM_SS`, so lexicographical order is chronological
                        let is_newer = match &newest {
                            None => true,
                            Some((prev_name, prev_time, _, _)) => {
                                if folder_name.starts_with("Hearthstone_")
                                    && prev_name.starts_with("Hearthstone_")
                                {
                                    folder_name > *prev_name
                                } else {
                                    mtime > *prev_time
                                }
                            }
                        };
                        if is_newer {
                            newest = Some((folder_name, mtime, base.clone(), candidate));
                        }
                    }
                }
            }
        }
    }

    if let Some((_, _, base, power_log)) = newest {
        (base, Some(power_log))
    } else {
        (
            best_dir.unwrap_or_else(|| candidates.into_iter().next().unwrap_or_default()),
            None,
        )
    }
}

const TAIL_FINGERPRINT_LEN: usize = 32;

fn capture_tail_fingerprint(path: &Path, offset: u64) -> Vec<u8> {
    if offset == 0 {
        return Vec::new();
    }
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let take = (offset as usize).min(TAIL_FINGERPRINT_LEN);
    let start = offset - take as u64;
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = vec![0u8; take];
    if file.read_exact(&mut buf).is_ok() {
        buf
    } else {
        Vec::new()
    }
}

fn update_tail_fingerprint(fp: &mut Vec<u8>, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    if bytes.len() >= TAIL_FINGERPRINT_LEN {
        fp.clear();
        fp.extend_from_slice(&bytes[bytes.len() - TAIL_FINGERPRINT_LEN..]);
    } else {
        fp.extend_from_slice(bytes);
        if fp.len() > TAIL_FINGERPRINT_LEN {
            let excess = fp.len() - TAIL_FINGERPRINT_LEN;
            fp.drain(0..excess);
        }
    }
}

// Report counts only. A damaged line can still contain player data.
fn report_invalid_lines(count: usize) {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static INVALID: Mutex<(Option<Instant>, usize)> = Mutex::new((None, 0));
    if let Ok(mut stats) = INVALID.lock() {
        stats.1 = stats.1.saturating_add(count);
        if stats.0.is_none_or(|last| last.elapsed() >= Duration::from_secs(60)) {
            crate::app_log::warn("log_watcher", format!("Skipped {} invalid UTF-8 lines", stats.1));
            *stats = (Some(Instant::now()), 0);
        }
    }
}

/// Incrementally reads complete `\n`-terminated lines from `path`, detecting both
/// in-place truncation (`end_pos < offset`) and equal-or-longer in-place replacement
/// (via a 32-byte boundary fingerprint). Transient 0-byte `end_pos` reads do NOT reset
/// `offset` so NTFS glitches never cause full-match replays.
/// Returns `(complete_lines, was_reset, has_trailing_partial_line)`.
fn read_tail_lines(
    path: &Path,
    offset: &mut u64,
    tail_fingerprint: &mut Vec<u8>,
) -> (Vec<String>, bool, bool) {
    let Ok(mut file) = File::open(path) else {
        return (Vec::new(), false, false);
    };

    let end_pos = file.seek(SeekFrom::End(0)).unwrap_or(0);
    if end_pos == 0 {
        return (Vec::new(), false, false);
    }

    let mut was_reset = false;
    if *offset > 0 && end_pos < *offset {
        was_reset = true;
    } else if *offset > 0 && !tail_fingerprint.is_empty() {
        let fp_len = tail_fingerprint.len() as u64;
        if *offset >= fp_len && file.seek(SeekFrom::Start(*offset - fp_len)).is_ok() {
            let mut check = vec![0u8; tail_fingerprint.len()];
            if file.read_exact(&mut check).is_err() {
                return (Vec::new(), false, false);
            }
            was_reset = check != *tail_fingerprint;
        } else {
            return (Vec::new(), false, false);
        }
    }

    let start = if was_reset { 0 } else { *offset };
    if file.seek(SeekFrom::Start(start)).is_err() {
        return (Vec::new(), false, false);
    }
    if was_reset {
        *offset = 0;
        tail_fingerprint.clear();
    }

    let mut reader = BufReader::new(file);
    let mut lines = Vec::new();
    let mut buf = Vec::new();
    let mut invalid = 0;
    let mut has_partial = false;
    while let Ok(bytes_read) = reader.read_until(b'\n', &mut buf) {
        if bytes_read == 0 {
            break;
        }
        // Keep partial lines, including split multibyte characters, for the next poll.
        if !buf.ends_with(b"\n") {
            has_partial = true;
            break;
        }
        *offset += bytes_read as u64;
        update_tail_fingerprint(tail_fingerprint, &buf);
        match std::str::from_utf8(&buf) {
            Ok(line) => lines.push(line.trim_end_matches(['\r', '\n']).to_string()),
            Err(_) => invalid += 1,
        }
        buf.clear();
    }
    if invalid > 0 {
        report_invalid_lines(invalid);
    }
    (lines, was_reset, has_partial)
}

#[derive(Debug, Clone, Default)]
pub struct PowerPollBatch {
    pub lines: Vec<String>,
    pub was_reset: bool,
    pub session_id: Option<String>,
}

/// Incremental file tailer that follows `Power.log` strictly inside the newest Hearthstone session directory,
/// handles session rollover, detects in-place truncation/replacement without stale NTFS `metadata().len()`,
/// and only catches up mid-game when Hearthstone is live and currently in `GAMEPLAY`.
pub struct PowerLogTailer {
    current_session_dir: Option<PathBuf>,
    current_path: Option<PathBuf>,
    offset: u64,
    tail_fingerprint: Vec<u8>,
}

impl Default for PowerLogTailer {
    fn default() -> Self {
        Self {
            current_session_dir: None,
            current_path: None,
            offset: 0,
            tail_fingerprint: Vec::new(),
        }
    }
}

impl PowerLogTailer {
    pub fn poll_new_lines(&mut self) -> Vec<String> {
        self.poll_batch().lines
    }

    pub fn poll_batch(&mut self) -> PowerPollBatch {
        let (_, latest_session) = find_latest_session_dir();
        let Some(session_dir) = latest_session else {
            return PowerPollBatch::default();
        };
        self.poll_batch_in(&session_dir)
    }

    pub fn poll_new_lines_in(&mut self, session_dir: &Path) -> Vec<String> {
        self.poll_batch_in(session_dir).lines
    }

    pub fn poll_batch_in(&mut self, session_dir: &Path) -> PowerPollBatch {
        let power_path = session_dir.join("Power.log");
        let session_id = session_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string());

        // Detect session directory rollover (Hearthstone restarted -> new Hearthstone_YYYY_MM_DD_... folder)
        if self.current_session_dir.as_deref() != Some(session_dir) {
            self.current_session_dir = Some(session_dir.to_path_buf());
            if power_path.exists() {
                self.current_path = Some(power_path.clone());
                self.offset = Self::compute_initial_offset(&power_path);
                self.tail_fingerprint = capture_tail_fingerprint(&power_path, self.offset);
            } else {
                // Brand-new session has not created Power.log yet: never fall back to an older dead session!
                self.current_path = None;
                self.offset = 0;
                self.tail_fingerprint.clear();
                return PowerPollBatch {
                    lines: Vec::new(),
                    was_reset: false,
                    session_id,
                };
            }
        } else if self.current_path.is_none() {
            // Same active session: Power.log just appeared when the first match started -> read from byte 0
            if power_path.exists() {
                self.current_path = Some(power_path.clone());
                self.offset = 0;
                self.tail_fingerprint.clear();
            } else {
                return PowerPollBatch {
                    lines: Vec::new(),
                    was_reset: false,
                    session_id,
                };
            }
        }

        let Some(path) = self.current_path.clone() else {
            return PowerPollBatch {
                lines: Vec::new(),
                was_reset: false,
                session_id,
            };
        };
        let (lines, was_reset) = self.read_from_offset_with_reset(&path);
        PowerPollBatch {
            lines,
            was_reset,
            session_id,
        }
    }

    /// If `Power.log` currently has an active (unfinished) game AND Hearthstone is live in `GAMEPLAY`,
    /// start from its `CREATE_GAME` offset so attaching mid-game reconstructs the full match; otherwise start at EOF.
    fn compute_initial_offset(path: &Path) -> u64 {
        let hs_running = crate::overlay_win32::find_hearthstone_hwnd_and_pid().is_some();
        Self::compute_initial_offset_with_running(path, hs_running)
    }

    fn compute_initial_offset_with_running(path: &Path, hs_running: bool) -> u64 {
        let Ok(file) = File::open(path) else {
            return 0;
        };
        let end = file.metadata().map(|m| m.len()).unwrap_or(0);
        if !hs_running || read_latest_scene_from_file(&path.with_file_name("LoadingScreen.log"))
            .is_some_and(|scene| scene != "GAMEPLAY")
        {
            return end;
        }

        // Scan complete records without converting byte offsets to lossy string offsets.
        let mut reader = BufReader::new(file);
        let mut offset = 0;
        let mut active = None;
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let Ok(bytes) = reader.read_until(b'\n', &mut buf) else {
                return offset;
            };
            if !buf.ends_with(b"\n") {
                return active.unwrap_or(offset);
            }
            if let Ok(line) = std::str::from_utf8(&buf) {
                if line.contains("GameState.DebugPrintPower() - CREATE_GAME") {
                    active = Some(offset);
                } else if line.contains("GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE") {
                    active = None;
                }
            }
            offset += bytes as u64;
        }
    }

    #[allow(dead_code)]
    fn read_from_offset(&mut self, path: &Path) -> Vec<String> {
        self.read_from_offset_with_reset(path).0
    }

    fn read_from_offset_with_reset(&mut self, path: &Path) -> (Vec<String>, bool) {
        let (lines, was_reset, _) =
            read_tail_lines(path, &mut self.offset, &mut self.tail_fingerprint);
        (lines, was_reset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecksLogEntry {
    pub hs_deck_id: Option<String>,
    pub name: String,
    pub deck_code: String,
    pub is_selected: bool,
    /// True for newly appended live log lines; false during initial startup backfill of historical lines.
    pub is_live_event: bool,
}

/// Tailer for Hearthstone `Decks.log`:
/// - On `Deck Contents Received:` / `Finished Editing Deck:`, reads all decks & deduplicates them.
/// - On `Finding Game With Deck:` (or `Selected`), marks that deck as `is_selected = true` so HearthLens auto-activates it
///   ONLY when the event occurs live (never overwriting user selection from historical startup replay or split lines).
pub struct DecksLogTailer {
    current_path: Option<PathBuf>,
    offset: u64,
    tail_fingerprint: Vec<u8>,
    initialized_once: bool,
    in_selected_block: bool,
    block_is_live: bool,
    pending_entry_is_live: Option<bool>,
    trailing_partial_is_historical: bool,
    pending_name: Option<String>,
    pending_deck_id: Option<String>,
}

impl Default for DecksLogTailer {
    fn default() -> Self {
        Self {
            current_path: None,
            offset: 0,
            tail_fingerprint: Vec::new(),
            initialized_once: false,
            in_selected_block: false,
            block_is_live: true,
            pending_entry_is_live: None,
            trailing_partial_is_historical: false,
            pending_name: None,
            pending_deck_id: None,
        }
    }
}

impl DecksLogTailer {
    pub fn poll_entries(&mut self) -> Vec<DecksLogEntry> {
        let (_, latest_session) = find_latest_session_dir();
        let Some(session_dir) = latest_session else {
            return Vec::new();
        };
        self.poll_entries_in(&session_dir)
    }

    pub fn poll_entries_in(&mut self, session_dir: &Path) -> Vec<DecksLogEntry> {
        let decks_path = session_dir.join("Decks.log");
        if !decks_path.exists() {
            // Mark initialized so if Decks.log is created later during this session, its entries are live!
            self.initialized_once = true;
            return Vec::new();
        }

        let is_initial_backfill = !self.initialized_once;
        if self.current_path.as_ref() != Some(&decks_path) {
            self.current_path = Some(decks_path.clone());
            // Read from offset 0 so all decks in the current Hearthstone session are synced immediately
            self.offset = 0;
            self.tail_fingerprint.clear();
            self.in_selected_block = false;
            self.block_is_live = !is_initial_backfill;
            self.pending_entry_is_live = None;
            self.trailing_partial_is_historical = false;
            self.pending_name = None;
            self.pending_deck_id = None;
        }
        self.initialized_once = true;

        let (lines, was_reset, has_partial) =
            read_tail_lines(&decks_path, &mut self.offset, &mut self.tail_fingerprint);
        // Any lines coming from initial startup backfill or file truncation/reset replay are historical.
        let poll_is_live = !is_initial_backfill && !was_reset;
        if was_reset {
            self.in_selected_block = false;
            self.block_is_live = false;
            self.pending_entry_is_live = None;
            self.trailing_partial_is_historical = false;
            self.pending_name = None;
            self.pending_deck_id = None;
        }
        let mut entries = Vec::new();
        for (idx, line) in lines.into_iter().enumerate() {
            let line_is_live = if idx == 0 && self.trailing_partial_is_historical {
                self.trailing_partial_is_historical = false;
                false
            } else {
                poll_is_live
            };
            if let Some(entry) = self.feed_line_with_live(&line, line_is_live) {
                entries.push(entry);
            }
        }
        if has_partial && !poll_is_live {
            self.trailing_partial_is_historical = true;
        } else if !has_partial {
            self.trailing_partial_is_historical = false;
        }
        entries
    }

    pub fn feed_line(&mut self, line: &str) -> Option<DecksLogEntry> {
        self.feed_line_with_live(line, true)
    }

    fn feed_line_with_live(&mut self, line: &str, line_is_live: bool) -> Option<DecksLogEntry> {
        // Strip leading timestamp prefix like `I 21:52:00.6399102 `
        let payload = strip_log_prefix(line);
        if payload.is_empty() {
            return None;
        }

        if payload.starts_with("Deck Contents Received:") {
            self.in_selected_block = false;
            self.block_is_live = line_is_live;
            self.pending_entry_is_live = None;
            self.pending_name = None;
            self.pending_deck_id = None;
            return None;
        }

        if payload.starts_with("Finding Game With Deck:")
            || payload.starts_with("Finished Editing Deck:")
            || payload.starts_with("Deck Selected:")
            || payload.starts_with("Selected Deck:")
        {
            self.in_selected_block = true;
            self.block_is_live = line_is_live;
            self.pending_entry_is_live = None;
            self.pending_name = None;
            self.pending_deck_id = None;
            return None;
        }

        if let Some(name) = payload.strip_prefix("### ") {
            self.pending_name = Some(name.trim().to_string());
            self.pending_deck_id = None;
            self.pending_entry_is_live = Some(line_is_live && self.block_is_live);
            return None;
        }

        if let Some(id_str) = payload.strip_prefix("# Deck ID:") {
            self.pending_deck_id = Some(id_str.trim().to_string());
            if self.pending_entry_is_live.is_none() {
                self.pending_entry_is_live = Some(line_is_live && self.block_is_live);
            }
            return None;
        }

        if payload.starts_with("AAE") && payload.len() >= 16 {
            let code = payload.split_whitespace().next().unwrap_or(payload).to_string();
            let name = self
                .pending_name
                .take()
                .unwrap_or_else(|| "炉石套牌".to_string());
            let hs_deck_id = self.pending_deck_id.take();
            let is_selected = self.in_selected_block;
            let entry_origin_live = self
                .pending_entry_is_live
                .take()
                .unwrap_or(self.block_is_live);
            return Some(DecksLogEntry {
                hs_deck_id,
                name,
                deck_code: code,
                is_selected,
                is_live_event: entry_origin_live && line_is_live,
            });
        }

        None
    }
}

fn strip_log_prefix(line: &str) -> &str {
    let trimmed = line.trim();
    // Format: `I 21:52:00.6399102 <payload>`
    let bytes = trimmed.as_bytes();
    if bytes.len() > 2 && bytes[1] == b' ' {
        if let Some(rest) = trimmed.get(2..) {
            if let Some(space_idx) = rest.find(' ') {
                return rest[space_idx + 1..].trim();
            }
        }
    }
    trimmed
}

/// Tailer for Hearthstone `LoadingScreen.log` to detect current UI scene
/// (`HUB`, `TOURNAMENT`, `COLLECTIONMANAGER`, `DRAFT`, `FRIENDLY`, `GAMEPLAY`, etc.).
pub struct LoadingScreenTailer {
    current_path: Option<PathBuf>,
    offset: u64,
    tail_fingerprint: Vec<u8>,
}

impl Default for LoadingScreenTailer {
    fn default() -> Self {
        Self {
            current_path: None,
            offset: 0,
            tail_fingerprint: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneTransition {
    pub prev_scene: Option<String>,
    pub curr_scene: String,
}

impl LoadingScreenTailer {
    pub fn poll_scene_transitions(&mut self) -> Vec<SceneTransition> {
        let (_, latest_session) = find_latest_session_dir();
        let Some(session_dir) = latest_session else {
            return Vec::new();
        };
        self.poll_scene_transitions_in(&session_dir)
    }

    pub fn poll_scene_transitions_in(&mut self, session_dir: &Path) -> Vec<SceneTransition> {
        let ls_path = session_dir.join("LoadingScreen.log");
        if !ls_path.exists() {
            return Vec::new();
        }

        if self.current_path.as_ref() != Some(&ls_path) {
            self.current_path = Some(ls_path.clone());
            self.offset = 0;
            self.tail_fingerprint.clear();
        }

        let (lines, _, _) =
            read_tail_lines(&ls_path, &mut self.offset, &mut self.tail_fingerprint);
        let mut transitions = Vec::new();
        for line in lines {
            if let Some(tr) = parse_loading_screen_transition(&line) {
                transitions.push(tr);
            }
        }
        transitions
    }

    pub fn poll_scenes(&mut self) -> Vec<String> {
        self.poll_scene_transitions()
            .into_iter()
            .map(|t| t.curr_scene)
            .collect()
    }

    pub fn poll_scenes_in(&mut self, session_dir: &Path) -> Vec<String> {
        self.poll_scene_transitions_in(session_dir)
            .into_iter()
            .map(|t| t.curr_scene)
            .collect()
    }

    pub fn poll_latest_scene(&mut self) -> Option<String> {
        self.poll_scenes().into_iter().last()
    }

    pub fn poll_latest_scene_in(&mut self, session_dir: &Path) -> Option<String> {
        self.poll_scenes_in(session_dir).into_iter().last()
    }
}

pub fn parse_loading_screen_transition(line: &str) -> Option<SceneTransition> {
    if !line.contains("LoadingScreen.OnSceneLoaded()") {
        return None;
    }
    let curr_scene = parse_loading_screen_scene(line)?;
    let prev_scene = line.find("prevMode=").and_then(|idx| {
        let rest = &line[idx + "prevMode=".len()..];
        let s = rest.split_whitespace().next()?.trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_uppercase())
        }
    });
    Some(SceneTransition {
        prev_scene,
        curr_scene,
    })
}

pub fn parse_loading_screen_scene(line: &str) -> Option<String> {
    if !line.contains("LoadingScreen.OnSceneLoaded()") {
        return None;
    }
    let idx = line.find("currMode=")?;
    let rest = &line[idx + "currMode=".len()..];
    let scene = rest.split_whitespace().next()?.trim();
    if scene.is_empty() {
        None
    } else {
        Some(scene.to_uppercase())
    }
}

fn read_latest_scene_from_file(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut latest = None;
    let mut buf = Vec::new();
    while reader.read_until(b'\n', &mut buf).is_ok() && buf.ends_with(b"\n") {
        if let Some(scene) = std::str::from_utf8(&buf).ok().and_then(parse_loading_screen_scene) {
            latest = Some(scene);
        }
        buf.clear();
    }
    latest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decks_log_tailer_parses_collection_and_selected_deck() {
        let mut tailer = DecksLogTailer::default();
        let lines = [
            "I 21:52:00.6399102 Deck Contents Received:",
            "I 21:52:00.6399102 ### 虚空克瞎",
            "I 21:52:00.6399102 # Deck ID: 9574242052",
            "I 21:52:00.6399102 AAECAcylBwaongbDgweD2gfX6Qen9wfziQgM4fgF0J4G3v8G/oMHqocHtpcHm7AHlb8Ht+EHqvoHvoEI+4kIAAA=",
            "I 21:54:28.4011514 Finding Game With Deck:",
            "I 21:54:28.4011514 ### 随从克萨",
            "I 21:54:28.4011514 # Deck ID: 9603072863",
            "I 21:54:28.4011514 AAECAbKQCAjDgwePvgfQvweC1Aeb1AfQ2weI3QfziQgL7eYG15cH4J0HsbAHycAHyOUH1+kH5v0Ht/4HwP8H+4kIAAA=",
        ];

        let entries: Vec<DecksLogEntry> = lines
            .iter()
            .filter_map(|l| tailer.feed_line(l))
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "虚空克瞎");
        assert_eq!(entries[0].hs_deck_id.as_deref(), Some("9574242052"));
        assert!(!entries[0].is_selected);

        assert_eq!(entries[1].name, "随从克萨");
        assert_eq!(entries[1].hs_deck_id.as_deref(), Some("9603072863"));
        assert!(entries[1].is_selected);
    }

    #[test]
    fn malformed_line_does_not_block_following_records_or_split_utf8() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("hearthlens-tail-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for name in ["Power.log", "LoadingScreen.log", "Decks.log"] {
            let path = dir.join(name);
            let mut file = File::create(&path).unwrap();
            let complete = b"before\r\ninvalid\xff\nvalid\n";
            file.write_all(complete).unwrap();
            let split = "追加\r\n".as_bytes();
            file.write_all(&split[..1]).unwrap();
            let mut pos = 0;
            let mut fp = Vec::new();
            let (lines, reset, partial) = read_tail_lines(&path, &mut pos, &mut fp);
            assert_eq!(lines, ["before", "valid"]);
            assert!(!reset && partial);
            assert_eq!(pos, complete.len() as u64);
            assert_eq!(fp, complete);
            file.write_all(&split[1..]).unwrap();
            let (lines, reset, partial) = read_tail_lines(&path, &mut pos, &mut fp);
            assert_eq!(lines, ["追加"]);
            assert!(!reset && !partial);
            assert!(read_tail_lines(&path, &mut pos, &mut fp).0.is_empty());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn session_rollover_after_bad_bytes_never_replays_the_old_session() {
        let root = std::env::temp_dir().join(format!("hearthlens-roll-{}", uuid::Uuid::new_v4()));
        let old = root.join("Hearthstone_A");
        let new = root.join("Hearthstone_B");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        let mut tailer = PowerLogTailer::default();
        assert!(tailer.poll_batch_in(&old).lines.is_empty());
        fs::write(old.join("Power.log"), b"bad\xff\nold\n").unwrap();
        assert_eq!(tailer.poll_batch_in(&old).lines, ["old"]);
        assert!(tailer.poll_batch_in(&new).lines.is_empty());
        fs::write(old.join("Power.log"), b"stale\n").unwrap();
        assert!(tailer.poll_batch_in(&new).lines.is_empty());
        fs::write(new.join("Power.log"), b"new\n").unwrap();
        let batch = tailer.poll_batch_in(&new);
        assert_eq!(batch.session_id.as_deref(), Some("Hearthstone_B"));
        assert_eq!(batch.lines, ["new"]);
        assert!(!batch.was_reset);
        assert!(tailer.poll_batch_in(&new).lines.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_offsets_use_original_bytes_and_last_complete_scene() {
        let dir = std::env::temp_dir().join(format!("hearthlens-attach-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let power = dir.join("Power.log");
        let scene = dir.join("LoadingScreen.log");
        let history = b"GameState.DebugPrintPower() - CREATE_GAME\nbad\xff\n";
        let active = b"D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME\n";
        fs::write(&power, [history.as_slice(), active].concat()).unwrap();
        fs::write(&scene, b"LoadingScreen.OnSceneLoaded() - prevMode=GAMEPLAY currMode=HUB\n\xff\nLoadingScreen.OnSceneLoaded() - prevMode=HUB currMode=GAMEPLAY\n").unwrap();
        let offset = PowerLogTailer::compute_initial_offset_with_running;
        assert_eq!(offset(&power, true), history.len() as u64);
        assert_eq!(offset(&power, false), (history.len() + active.len()) as u64);
        fs::write(&power, b"bad\xff\nD 12:00:00.001 GameState.DebugPrintPower() - CREATE_G").unwrap();
        assert_eq!(offset(&power, true), 5);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_initial_offset_guards_against_stale_or_non_gameplay_logs() {
        let dir = std::env::temp_dir().join(format!(
            "hearthlens_log_guard_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let power = dir.join("Power.log");
        let ls = dir.join("LoadingScreen.log");
        let unfinished_power = "D 12:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME\nD 12:00:01.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1\n";
        fs::write(&power, unfinished_power).unwrap();

        // 1. Hearthstone not running -> must jump to EOF (never replay stale match)
        assert_eq!(
            PowerLogTailer::compute_initial_offset_with_running(&power, false),
            unfinished_power.len() as u64
        );

        // 2. Hearthstone running, but LoadingScreen.log says HUB -> must jump to EOF
        fs::write(
            &ls,
            "D 12:00:00.0000000 LoadingScreen.OnSceneLoaded() - prevMode=GAMEPLAY currMode=HUB\n",
        )
        .unwrap();
        assert_eq!(
            PowerLogTailer::compute_initial_offset_with_running(&power, true),
            unfinished_power.len() as u64
        );

        // 3. Hearthstone running AND LoadingScreen.log says GAMEPLAY -> rewind to CREATE_GAME (mid-game catch-up)
        fs::write(
            &ls,
            "D 12:00:00.0000000 LoadingScreen.OnSceneLoaded() - prevMode=TOURNAMENT currMode=GAMEPLAY\n",
        )
        .unwrap();
        assert_eq!(
            PowerLogTailer::compute_initial_offset_with_running(&power, true),
            0
        );

        // 4. Match finished with STATE=COMPLETE -> jump to EOF even in GAMEPLAY
        let finished_power = format!(
            "{}D 12:05:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n",
            unfinished_power
        );
        fs::write(&power, &finished_power).unwrap();
        assert_eq!(
            PowerLogTailer::compute_initial_offset_with_running(&power, true),
            finished_power.len() as u64
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_tailer_detects_truncation_same_length_replace_and_ignores_transient_zero() {
        let f = std::env::temp_dir().join(format!("hearthlens-tail-a5-{}.log", uuid::Uuid::new_v4()));
        let mut t = PowerLogTailer::default();

        fs::write(&f, "previous long line\n").unwrap();
        assert_eq!(t.read_from_offset(&f), vec!["previous long line"]);

        // 1. Transient 0-byte read must NOT reset offset or replay on restore
        fs::write(&f, "").unwrap();
        assert!(t.read_from_offset(&f).is_empty());
        fs::write(&f, "previous long line\nappended\n").unwrap();
        assert_eq!(t.read_from_offset(&f), vec!["appended"]);

        // 2. Truncated to shorter new content -> must reset and read "new"
        fs::write(&f, "new\n").unwrap();
        assert_eq!(t.read_from_offset(&f), vec!["new"]);

        // 3. Equal-length in-place replacement -> boundary fingerprint mismatch resets offset
        fs::write(&f, "alt\n").unwrap();
        assert_eq!(t.read_from_offset(&f), vec!["alt"]);

        let _ = fs::remove_file(&f);
    }

    #[test]
    fn test_c11_decks_log_distinguishes_historical_backfill_from_live_selection() {
        let dir = std::env::temp_dir().join(format!("hearthlens-decks-c11-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let decks_log = dir.join("Decks.log");

        // Pre-existing historical selection in Decks.log before HearthLens starts
        let initial = "\
I 12:00:00.000 Finding Game With Deck:\n\
I 12:00:00.001 ### Historical Deck\n\
I 12:00:00.002 # Deck ID: 1001\n\
I 12:00:00.003 AAECAf0EBMABoIoE8dMEvO0EDfyeBP+iBPuiBMagBI2yBKqYBeDDBf3EBfPyBfGABoWOBgAA\n";
        fs::write(&decks_log, initial).unwrap();

        let mut tailer = DecksLogTailer::default();
        let hist = tailer.poll_entries_in(&dir);
        assert_eq!(hist.len(), 1);
        assert!(hist[0].is_selected);
        assert!(!hist[0].is_live_event, "Initial startup backfill must NOT auto-activate deck");

        // Live appended selection during session
        let live_append = "\
I 12:05:00.000 Finding Game With Deck:\n\
I 12:05:00.001 ### Live Deck\n\
I 12:05:00.002 # Deck ID: 1002\n\
I 12:05:00.003 AAECAf0EBMABoIoE8dMEvO0EDfyeBP+iBPuiBMagBI2yBKqYBeDDBf3EBfPyBfGABoWOBgAA\n";
        fs::write(&decks_log, format!("{}{}", initial, live_append)).unwrap();
        let live = tailer.poll_entries_in(&dir);
        assert_eq!(live.len(), 1);
        assert!(live[0].is_selected);
        assert!(live[0].is_live_event, "Newly appended live selection MUST activate deck");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_d6_historical_selection_split_across_polls_stays_non_live() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("hearthlens-decks-d6-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let decks_log = dir.join("Decks.log");

        // Initial historical selection missing trailing newline
        fs::write(
            &decks_log,
            "I 12:00:00.000 Finding Game With Deck:\n\
             I 12:00:00.001 ### Historical Deck\n\
             I 12:00:00.002 # Deck ID: 1001\n\
             I 12:00:00.003 AAECAf0EBMABoIoE8dMEvO0EDfyeBP+iBPuiBMagBI2yBKqYBeDDBf3EBfPyBfGABoWOBgAA",
        )
        .unwrap();

        let mut tailer = DecksLogTailer::default();
        assert!(tailer.poll_entries_in(&dir).is_empty());

        fs::OpenOptions::new()
            .append(true)
            .open(&decks_log)
            .unwrap()
            .write_all(b"\n")
            .unwrap();
        let entries = tailer.poll_entries_in(&dir);
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].is_live_event);

        // Subsequent brand-new selection block MUST be live
        fs::OpenOptions::new()
            .append(true)
            .open(&decks_log)
            .unwrap()
            .write_all(
                b"I 12:05:00.000 Finding Game With Deck:\n\
                  I 12:05:00.001 ### Live Deck\n\
                  I 12:05:00.002 # Deck ID: 1002\n\
                  I 12:05:00.003 AAECAf0EBMABoIoE8dMEvO0EDfyeBP+iBPuiBMagBI2yBKqYBeDDBf3EBfPyBfGABoWOBgAA\n",
            )
            .unwrap();
        let live_entries = tailer.poll_entries_in(&dir);
        assert_eq!(live_entries.len(), 1);
        assert!(live_entries[0].is_live_event);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_d2_loading_screen_poll_scene_transitions_preserves_order() {
        let dir = std::env::temp_dir().join(format!("hearthlens-ls-d2-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("LoadingScreen.log"),
            "D 12:00:00.001 LoadingScreen.OnSceneLoaded() - prevMode=GAMEPLAY currMode=HUB\n\
             D 12:00:09.001 LoadingScreen.OnSceneLoaded() - prevMode=HUB currMode=GAMEPLAY\n",
        )
        .unwrap();

        let mut tailer = LoadingScreenTailer::default();
        let transitions = tailer.poll_scene_transitions_in(&dir);
        assert_eq!(transitions.len(), 2);
        assert_eq!(transitions[0].prev_scene.as_deref(), Some("GAMEPLAY"));
        assert_eq!(transitions[0].curr_scene, "HUB");
        assert_eq!(transitions[1].prev_scene.as_deref(), Some("HUB"));
        assert_eq!(transitions[1].curr_scene, "GAMEPLAY");

        let _ = fs::remove_dir_all(&dir);
    }
}
