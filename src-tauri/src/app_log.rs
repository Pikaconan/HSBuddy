use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB per file (with 1 rotated backup => <= 4 MiB total)
const MAX_MESSAGE_CHARS: usize = 4000;

struct RotatingFileLogger {
    path: PathBuf,
    max_bytes: u64,
}

impl RotatingFileLogger {
    fn new(path: PathBuf, max_bytes: u64) -> Self {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        Self { path, max_bytes }
    }

    fn rotate_if_needed(&self) {
        let size = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        if size < self.max_bytes {
            return;
        }
        let backup = rotated_path(&self.path);
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(&self.path, &backup);
    }

    fn write_entry(&self, level: &str, source: &str, message: &str) {
        self.rotate_if_needed();
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let clean_source = sanitize_inline(&redact_identifiers(source), 48);
        let clean_msg = sanitize_message(&redact_identifiers(message), MAX_MESSAGE_CHARS);
        let line = format!("{} [{}] [{}] {}\n", ts, level, clean_source, clean_msg);

        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = file.write_all(line.as_bytes());
        }

        #[cfg(debug_assertions)]
        {
            eprint!("{}", line);
        }
    }
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| "hearthlens.log".into());
    name.push(".1");
    path.with_file_name(name)
}

// Free-form nicknames must be omitted at the source. Also filter recognizable
// email addresses and BattleTags before truncation and debug output.
fn redact_identifiers(value: &str) -> std::borrow::Cow<'_, str> {
    static IDENTIFIER: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"[^\s@<>]+@[^\s@<>]+|[\w.-]+#[0-9]{3,}").unwrap()
    });
    IDENTIFIER.replace_all(value, "[redacted]")
}

fn sanitize_inline(s: &str, max_chars: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .take(max_chars)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "app".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_message(s: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(s.len().min(max_chars));
    let mut count = 0;
    for ch in s.chars() {
        if count >= max_chars {
            out.push_str("...[truncated]");
            break;
        }
        match ch {
            '\r' => {}
            '\n' => out.push_str(" | "),
            c => out.push(c),
        }
        count += 1;
    }
    out.trim().to_string()
}

static LOGGER: OnceLock<Mutex<RotatingFileLogger>> = OnceLock::new();

/// Initialize the global persistent log file at `<app_data_root>/logs/hearthlens.log`.
pub fn init(log_dir: &Path) -> PathBuf {
    let _ = fs::create_dir_all(log_dir);
    let log_path = log_dir.join("hearthlens.log");
    let _ = LOGGER.set(Mutex::new(RotatingFileLogger::new(
        log_path.clone(),
        MAX_LOG_BYTES,
    )));
    log_path
}

/// Keep the panic location. Payloads can contain user-supplied data.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        log("PANIC", "rust-panic", &format!("at {}", location));
        prev(panic_info);
    }));
}

pub fn current_log_path() -> Option<PathBuf> {
    LOGGER
        .get()
        .and_then(|m| m.lock().ok())
        .map(|l| l.path.clone())
}

pub fn log(level: &str, source: &str, message: &str) {
    let norm_level = match level.trim().to_ascii_uppercase().as_str() {
        "DEBUG" => "DEBUG",
        "INFO" => "INFO",
        "WARN" | "WARNING" => "WARN",
        "ERROR" => "ERROR",
        "PANIC" => "PANIC",
        _ => "INFO",
    };
    if let Some(lock) = LOGGER.get() {
        if let Ok(guard) = lock.lock() {
            guard.write_entry(norm_level, source, message);
            return;
        }
    }
    #[cfg(debug_assertions)]
    {
        eprintln!("[{}] [{}] {}", norm_level, redact_identifiers(source), redact_identifiers(message));
    }
}

pub fn info(source: &str, message: impl AsRef<str>) {
    log("INFO", source, message.as_ref());
}

pub fn warn(source: &str, message: impl AsRef<str>) {
    log("WARN", source, message.as_ref());
}

pub fn error(source: &str, message: impl AsRef<str>) {
    log("ERROR", source, message.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_redact_emails_and_battletags() {
        let path = std::env::temp_dir().join(format!("hearthlens-{}.log", uuid::Uuid::new_v4()));
        let logger = RotatingFileLogger::new(path.clone(), 4096);
        logger.write_entry("ERROR", "Player#12345", "retry 测试玩家#1234 user+test@example.invalid");
        let entry = fs::read_to_string(&path).unwrap();
        assert!(entry.contains("retry"));
        assert!(!entry.contains("Player") && !entry.contains("测试玩家") && !entry.contains("user+test"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn bridge_stderr_summary_never_persists_sensitive_raw_text() {
        let mut summary = crate::hearthpilot::BridgeStderrSummary::default();
        summary.observe("bridge stderr: PlayerName=SampleNick");
        summary.observe("ModuleNotFoundError: No module named 'decision_client'");
        summary.observe("value=secret@example.invalid");
        let summary_line = summary.format_summary();

        let path = std::env::temp_dir().join(format!("hearthlens-stderr-{}.log", uuid::Uuid::new_v4()));
        let logger = RotatingFileLogger::new(path.clone(), 4096);
        logger.write_entry("WARN", "hearthpilot", &summary_line);
        let entry = fs::read_to_string(&path).unwrap();
        assert!(!entry.contains("SampleNick"), "entry: {entry}");
        assert!(!entry.contains("secret@example.invalid"), "entry: {entry}");
        assert!(!entry.contains("decision_client"), "entry: {entry}");
        assert!(entry.contains("bridge stderr summary"));
        assert!(entry.contains("lines=3"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn test_rotating_logger_writes_and_rotates() {
        let dir = std::env::temp_dir().join(format!("hearthlens-applog-{}", uuid::Uuid::new_v4()));
        let path = dir.join("hearthlens.log");
        let logger = RotatingFileLogger::new(path.clone(), 120);

        logger.write_entry("INFO", "startup", "first entry hello world");
        logger.write_entry("ERROR", "init", "second entry with\nnewline");
        assert!(path.exists());
        let first_content = fs::read_to_string(&path).unwrap();
        assert!(first_content.contains("[INFO] [startup] first entry hello world"));
        assert!(first_content.contains("[ERROR] [init] second entry with | newline"));

        // Trigger rotation (> 120 bytes)
        logger.write_entry("WARN", "rot", &"x".repeat(150));
        logger.write_entry("INFO", "after", "post-rotation entry");

        let backup = rotated_path(&path);
        assert!(backup.exists(), "Rotated backup .log.1 must be created");
        let current = fs::read_to_string(&path).unwrap();
        assert!(current.contains("post-rotation entry"));

        let _ = fs::remove_dir_all(&dir);
    }
}
