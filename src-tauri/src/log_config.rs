use crate::log_watcher::find_latest_power_log;
use crate::models::LogConfigStatus;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const REQUIRED_SECTIONS: &[&str] = &["Power", "LoadingScreen", "Decks"];

pub fn log_config_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Blizzard")
        .join("Hearthstone")
        .join("log.config")
}

fn parse_ini(content: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = String::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current = trimmed[1..trimmed.len() - 1].trim().to_string();
            sections.entry(current.clone()).or_default();
        } else if let Some((k, v)) = trimmed.split_once('=') {
            if !current.is_empty() {
                sections
                    .entry(current.clone())
                    .or_default()
                    .insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    sections
}

fn serialize_ini(sections: &BTreeMap<String, BTreeMap<String, String>>) -> String {
    let mut out = String::new();
    for (name, kv) in sections {
        out.push_str(&format!("[{}]\n", name));
        for (k, v) in kv {
            out.push_str(&format!("{}={}\n", k, v));
        }
        out.push('\n');
    }
    out
}

pub fn check_log_config() -> LogConfigStatus {
    let path = log_config_path();
    let exists = path.exists();
    let (logs_dir, latest) = find_latest_power_log();

    let mut missing = Vec::new();
    if exists {
        if let Ok(content) = fs::read_to_string(&path) {
            let sections = parse_ini(&content);
            for &sec in REQUIRED_SECTIONS {
                let ok = sections.get(sec).map(|kv| {
                    kv.get("LogLevel").map(|v| v == "1").unwrap_or(false)
                        && kv
                            .get("FilePrinting")
                            .map(|v| v.eq_ignore_ascii_case("true"))
                            .unwrap_or(false)
                        && (sec != "Power"
                            || kv
                                .get("Verbose")
                                .map(|v| v.eq_ignore_ascii_case("true"))
                                .unwrap_or(false))
                });
                if !ok.unwrap_or(false) {
                    missing.push(sec.to_string());
                }
            }
        } else {
            missing = REQUIRED_SECTIONS.iter().map(|s| s.to_string()).collect();
        }
    } else {
        missing = REQUIRED_SECTIONS.iter().map(|s| s.to_string()).collect();
    }

    LogConfigStatus {
        path: path.to_string_lossy().to_string(),
        exists,
        configured: exists && missing.is_empty(),
        missing_sections: missing,
        logs_dir: logs_dir.to_string_lossy().to_string(),
        latest_log_file: latest.map(|p| p.to_string_lossy().to_string()),
    }
}

/// Safely backup existing `log.config` (if present) and merge required Hearthstone logging sections.
pub fn ensure_log_config() -> Result<LogConfigStatus, String> {
    let path = log_config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("无法创建炉石配置目录: {}", e))?;
    }

    let mut sections = if path.exists() {
        let backup_path = path.with_extension("config.hsbuddy.bak");
        if !backup_path.exists() {
            let _ = fs::copy(&path, &backup_path);
        }
        let existing = fs::read_to_string(&path).unwrap_or_default();
        parse_ini(&existing)
    } else {
        BTreeMap::new()
    };

    for &sec in REQUIRED_SECTIONS {
        let entry = sections.entry(sec.to_string()).or_default();
        entry.insert("LogLevel".to_string(), "1".to_string());
        entry.insert("FilePrinting".to_string(), "true".to_string());
        entry.insert("ConsolePrinting".to_string(), "false".to_string());
        entry.insert("ScreenPrinting".to_string(), "false".to_string());
        if sec == "Power" {
            entry.insert("Verbose".to_string(), "true".to_string());
        }
    }

    let serialized = serialize_ini(&sections);
    fs::write(&path, serialized).map_err(|e| format!("写入 log.config 失败: {}", e))?;

    Ok(check_log_config())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ini_roundtrip_preserves_custom_sections() {
        let raw = "[Zone]\nLogLevel=1\nFilePrinting=true\n";
        let mut parsed = parse_ini(raw);
        let power = parsed.entry("Power".to_string()).or_default();
        power.insert("LogLevel".to_string(), "1".to_string());
        power.insert("Verbose".to_string(), "true".to_string());
        let out = serialize_ini(&parsed);
        assert!(out.contains("[Zone]"));
        assert!(out.contains("[Power]"));
        assert!(out.contains("Verbose=true"));
    }
}
