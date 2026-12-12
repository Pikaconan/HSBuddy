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

/// Incremental file tailer that follows `Power.log` strictly inside the newest Hearthstone session directory,
/// handles session rollover, avoids stale NTFS `metadata().len()`, and only catches up mid-game when
/// Hearthstone is live and currently in `GAMEPLAY`.
pub struct PowerLogTailer {
    current_session_dir: Option<PathBuf>,
    current_path: Option<PathBuf>,
    offset: u64,
}

impl Default for PowerLogTailer {
    fn default() -> Self {
        Self {
            current_session_dir: None,
            current_path: None,
            offset: 0,
        }
    }
}

impl PowerLogTailer {
    pub fn poll_new_lines(&mut self) -> Vec<String> {
        let (_, latest_session) = find_latest_session_dir();
        let Some(session_dir) = latest_session else {
            return Vec::new();
        };

        let power_path = session_dir.join("Power.log");

        // Detect session directory rollover (Hearthstone restarted -> new Hearthstone_YYYY_MM_DD_... folder)
        if self.current_session_dir.as_ref() != Some(&session_dir) {
            self.current_session_dir = Some(session_dir.clone());
            if power_path.exists() {
                self.current_path = Some(power_path.clone());
                self.offset = Self::compute_initial_offset(&power_path);
            } else {
                // Brand-new session has not created Power.log yet: never fall back to an older dead session!
                self.current_path = None;
                self.offset = 0;
                return Vec::new();
            }
        } else if self.current_path.is_none() {
            // Same active session: Power.log just appeared when the first match started -> read from byte 0
            if power_path.exists() {
                self.current_path = Some(power_path.clone());
                self.offset = 0;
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
        let Ok(mut file) = File::open(path) else {
            return Vec::new();
        };
        // Seek directly to `self.offset` without checking `metadata().len()` because NTFS
        // often reports stale `0` length while Hearthstone holds the file open for writing.
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            self.offset = 0;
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
            self.offset += bytes_read as u64;
            lines.push(buf.trim_end_matches(&['\r', '\n'][..]).to_string());
            buf.clear();
        }
        lines
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecksLogEntry {
    pub hs_deck_id: Option<String>,
    pub name: String,
    pub deck_code: String,
    pub is_selected: bool,
}

/// Tailer for Hearthstone `Decks.log`:
/// - On `Deck Contents Received:` / `Finished Editing Deck:`, reads all decks & deduplicates them.
/// - On `Finding Game With Deck:` (or `Selected`), marks that deck as `is_selected = true` so HSBuddy auto-activates it.
pub struct DecksLogTailer {
    current_path: Option<PathBuf>,
    offset: u64,
    in_selected_block: bool,
    pending_name: Option<String>,
    pending_deck_id: Option<String>,
}

impl Default for DecksLogTailer {
    fn default() -> Self {
        Self {
            current_path: None,
            offset: 0,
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
        let decks_path = session_dir.join("Decks.log");
        if !decks_path.exists() {
            return Vec::new();
        }

        if self.current_path.as_ref() != Some(&decks_path) {
            self.current_path = Some(decks_path.clone());
            // Read from offset 0 so all decks in the current Hearthstone session are synced immediately
            self.offset = 0;
            self.in_selected_block = false;
            self.pending_name = None;
            self.pending_deck_id = None;
        }

        let Ok(mut file) = File::open(&decks_path) else {
            return Vec::new();
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            self.offset = 0;
            let _ = file.seek(SeekFrom::Start(0));
        }

        let mut reader = BufReader::new(file);
        let mut entries = Vec::new();
        let mut buf = String::new();
        while let Ok(bytes_read) = reader.read_line(&mut buf) {
            if bytes_read == 0 {
                break;
            }
            if !buf.ends_with('\n') {
                break;
            }
            self.offset += bytes_read as u64;
            let line = buf.trim_end_matches(&['\r', '\n'][..]);
            if let Some(entry) = self.feed_line(line) {
                entries.push(entry);
            }
            buf.clear();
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
}

impl Default for LoadingScreenTailer {
    fn default() -> Self {
        Self {
            current_path: None,
            offset: 0,
        }
    }
}

impl LoadingScreenTailer {
    pub fn poll_latest_scene(&mut self) -> Option<String> {
        let (_, latest_session) = find_latest_session_dir();
        let session_dir = latest_session?;
        let ls_path = session_dir.join("LoadingScreen.log");
        if !ls_path.exists() {
            return None;
        }

        if self.current_path.as_ref() != Some(&ls_path) {
            self.current_path = Some(ls_path.clone());
            self.offset = 0;
        }

        let Ok(mut file) = File::open(&ls_path) else {
            return None;
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            self.offset = 0;
            let _ = file.seek(SeekFrom::Start(0));
        }

        let mut reader = BufReader::new(file);
        let mut latest_scene: Option<String> = None;
        let mut buf = String::new();
        while let Ok(bytes_read) = reader.read_line(&mut buf) {
            if bytes_read == 0 {
                break;
            }
            if !buf.ends_with('\n') {
                break;
            }
            self.offset += bytes_read as u64;
            if let Some(scene) = parse_loading_screen_scene(&buf) {
                latest_scene = Some(scene);
            }
            buf.clear();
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
}
