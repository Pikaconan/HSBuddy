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

/// Incrementally reads complete `\n`-terminated lines from `path`, detecting both
/// in-place truncation (`end_pos < offset`) and equal-or-longer in-place replacement
/// (via a 32-byte boundary fingerprint). Transient 0-byte `end_pos` reads do NOT reset
/// `offset` so NTFS glitches never cause full-match replays.
fn read_tail_lines(
    path: &Path,
    offset: &mut u64,
    tail_fingerprint: &mut Vec<u8>,
) -> (Vec<String>, bool) {
    let Ok(mut file) = File::open(path) else {
        return (Vec::new(), false);
    };

    let end_pos = file.seek(SeekFrom::End(0)).unwrap_or(0);
    if end_pos == 0 {
        return (Vec::new(), false);
    }

    let mut was_reset = false;
    if *offset > 0 && end_pos < *offset {
        was_reset = true;
    } else if *offset > 0 && !tail_fingerprint.is_empty() {
        let fp_len = tail_fingerprint.len() as u64;
        if *offset >= fp_len && file.seek(SeekFrom::Start(*offset - fp_len)).is_ok() {
            let mut check = vec![0u8; tail_fingerprint.len()];
            if file.read_exact(&mut check).is_err() || check != *tail_fingerprint {
                was_reset = true;
            }
        } else {
            was_reset = true;
        }
    }

    if was_reset {
        *offset = 0;
        tail_fingerprint.clear();
    }

    if file.seek(SeekFrom::Start(*offset)).is_err() {
        *offset = 0;
        tail_fingerprint.clear();
        was_reset = true;
        let _ = file.seek(SeekFrom::Start(0));
    }

    let mut reader = BufReader::new(file);
    let mut lines = Vec::new();
    let mut buf = String::new();
    while let Ok(bytes_read) = reader.read_line(&mut buf) {
        if bytes_read == 0 {
            break;
        }
        // Wait for complete newline-terminated lines so partial writes aren't misparsed
        if !buf.ends_with('\n') {
            break;
        }
        *offset += bytes_read as u64;
        update_tail_fingerprint(tail_fingerprint, buf.as_bytes());
        lines.push(buf.trim_end_matches(&['\r', '\n'][..]).to_string());
        buf.clear();
    }
    (lines, was_reset)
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
        let (_, latest_session) = find_latest_session_dir();
        let Some(session_dir) = latest_session else {
            return Vec::new();
        };
        self.poll_new_lines_in(&session_dir)
    }

    pub fn poll_new_lines_in(&mut self, session_dir: &Path) -> Vec<String> {
        let power_path = session_dir.join("Power.log");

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
                return Vec::new();
            }
        } else if self.current_path.is_none() {
            // Same active session: Power.log just appeared when the first match started -> read from byte 0
            if power_path.exists() {
                self.current_path = Some(power_path.clone());
                self.offset = 0;
                self.tail_fingerprint.clear();
            } else {
                return Vec::new();
            }
        }

        let Some(path) = self.current_path.clone() else {
            return Vec::new();
        };
        self.read_from_offset(&path)
    }

    /// If `Power.log` currently has an active (unfinished) game AND Hearthstone is live in `GAMEPLAY`,
    /// start from its `CREATE_GAME` offset so attaching mid-game reconstructs the full match; otherwise start at EOF.
    fn compute_initial_offset(path: &Path) -> u64 {
        let hs_running = crate::overlay_win32::find_hearthstone_hwnd_and_pid().is_some();
        Self::compute_initial_offset_with_running(path, hs_running)
    }

    fn compute_initial_offset_with_running(path: &Path, hs_running: bool) -> u64 {
        let Ok(mut file) = File::open(path) else {
            return 0;
        };
        let mut content = String::new();
        if file.read_to_string(&mut content).is_err() {
            return 0;
        }
        // Never replay an old unfinished match when Hearthstone isn't even running
        if !hs_running {
            return content.len() as u64;
        }
        // If sibling LoadingScreen.log explicitly shows we are NOT in GAMEPLAY (e.g. HUB / TOURNAMENT / LOGIN),
        // treat any trailing unfinished CREATE_GAME as stale and jump to EOF.
        let sibling_ls = path.with_file_name("LoadingScreen.log");
        if let Some(latest_scene) = read_latest_scene_from_file(&sibling_ls) {
            if latest_scene != "GAMEPLAY" {
                return content.len() as u64;
            }
        }
        if let Some(last_create) = content.rfind("GameState.DebugPrintPower() - CREATE_GAME") {
            let after = &content[last_create..];
            let finished = after.contains("GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE");
            if !finished {
                // Rewind to the start of the line containing GameState CREATE_GAME
                let line_start = content[..last_create]
                    .rfind('\n')
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                return line_start as u64;
            }
        }
        content.len() as u64
    }

    fn read_from_offset(&mut self, path: &Path) -> Vec<String> {
        let (lines, _) = read_tail_lines(path, &mut self.offset, &mut self.tail_fingerprint);
        lines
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
/// - On `Finding Game With Deck:` (or `Selected`), marks that deck as `is_selected = true` so HSBuddy auto-activates it
///   ONLY when the event occurs live (never overwriting user selection from historical startup replay).
pub struct DecksLogTailer {
    current_path: Option<PathBuf>,
    offset: u64,
    tail_fingerprint: Vec<u8>,
    initialized_once: bool,
    in_selected_block: bool,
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
            self.pending_name = None;
            self.pending_deck_id = None;
        }
        self.initialized_once = true;

        let (lines, was_reset) =
            read_tail_lines(&decks_path, &mut self.offset, &mut self.tail_fingerprint);
        if was_reset {
            self.in_selected_block = false;
            self.pending_name = None;
            self.pending_deck_id = None;
        }
        let mut entries = Vec::new();
        for line in lines {
            if let Some(mut entry) = self.feed_line(&line) {
                if is_initial_backfill {
                    entry.is_live_event = false;
                }
                entries.push(entry);
            }
        }
        entries
    }

    pub fn feed_line(&mut self, line: &str) -> Option<DecksLogEntry> {
        // Strip leading timestamp prefix like `I 21:52:00.6399102 `
        let payload = strip_log_prefix(line);
        if payload.is_empty() {
            return None;
        }

        if payload.starts_with("Deck Contents Received:") {
            self.in_selected_block = false;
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
            self.pending_name = None;
            self.pending_deck_id = None;
            return None;
        }

        if let Some(name) = payload.strip_prefix("### ") {
            self.pending_name = Some(name.trim().to_string());
            self.pending_deck_id = None;
            return None;
        }

        if let Some(id_str) = payload.strip_prefix("# Deck ID:") {
            self.pending_deck_id = Some(id_str.trim().to_string());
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
            return Some(DecksLogEntry {
                hs_deck_id,
                name,
                deck_code: code,
                is_selected,
                is_live_event: true,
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

impl LoadingScreenTailer {
    pub fn poll_latest_scene(&mut self) -> Option<String> {
        let (_, latest_session) = find_latest_session_dir();
        let session_dir = latest_session?;
        self.poll_latest_scene_in(&session_dir)
    }

    pub fn poll_latest_scene_in(&mut self, session_dir: &Path) -> Option<String> {
        let ls_path = session_dir.join("LoadingScreen.log");
        if !ls_path.exists() {
            return None;
        }

        if self.current_path.as_ref() != Some(&ls_path) {
            self.current_path = Some(ls_path.clone());
            self.offset = 0;
            self.tail_fingerprint.clear();
        }

        let (lines, _) = read_tail_lines(&ls_path, &mut self.offset, &mut self.tail_fingerprint);
        let mut latest_scene: Option<String> = None;
        for line in lines {
            if let Some(scene) = parse_loading_screen_scene(&line) {
                latest_scene = Some(scene);
            }
        }
        latest_scene
    }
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
    let reader = BufReader::new(file);
    let mut latest = None;
    for line in reader.lines().map_while(Result::ok) {
        if let Some(scene) = parse_loading_screen_scene(&line) {
            latest = Some(scene);
        }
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
    fn test_initial_offset_guards_against_stale_or_non_gameplay_logs() {
        let dir = std::env::temp_dir().join(format!(
            "hsbuddy_log_guard_test_{}",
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
        let f = std::env::temp_dir().join(format!("hsbuddy-tail-a5-{}.log", uuid::Uuid::new_v4()));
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
        let dir = std::env::temp_dir().join(format!("hsbuddy-decks-c11-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let decks_log = dir.join("Decks.log");

        // Pre-existing historical selection in Decks.log before HSBuddy starts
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
}
