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

/// Safely backup existing `log.config` (if present) and merge required Hearthstone logging sections
/// at `path`. Refuses to overwrite if an existing file cannot be read (e.g. non-UTF-8 / locked) or backed up.
pub fn ensure_log_config_at(path: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("无法创建炉石配置目录: {}", e))?;
    }

    let mut sections = if path.exists() {
        let existing = fs::read_to_string(path).map_err(|e| {
            format!(
                "无法读取现有 log.config（可能编码非 UTF-8 或权限不足），已中止写入以避免破坏原配置: {}",
                e
            )
        })?;
        let backup_path = path.with_extension("config.hearthlens.bak");
        let legacy_backup_path = path.with_extension("config.hsbuddy.bak");
        // Preserve whichever original backup already exists (new or legacy HSBuddy name).
        if !backup_path.exists() && !legacy_backup_path.exists() {
            fs::copy(path, &backup_path)
                .map_err(|e| format!("备份现有 log.config 失败，已中止写入: {}", e))?;
        }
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
    // Validate roundtrip before replacing the live config file
    let reparsed = parse_ini(&serialized);
    for &sec in REQUIRED_SECTIONS {
        if !reparsed.contains_key(sec) {
            return Err(format!("生成的 log.config 校验失败，缺少节 [{}]", sec));
        }
    }

    let tmp_path = path.with_extension("config.hearthlens.tmp");
    fs::write(&tmp_path, &serialized).map_err(|e| format!("写入临时 log.config 失败: {}", e))?;
    // On Windows fs::rename fails when destination exists; copy-then-remove keeps write atomic-safe
    // while preserving the existing backup in case of failure.
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        if let Err(copy_err) = fs::copy(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "替换 log.config 失败: {} / {}",
                rename_err, copy_err
            ));
        }
        let _ = fs::remove_file(&tmp_path);
    }

    Ok(())
}

/// Safely backup existing `log.config` (if present) and merge required Hearthstone logging sections.
pub fn ensure_log_config() -> Result<LogConfigStatus, String> {
    let path = log_config_path();
    ensure_log_config_at(&path)?;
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

    #[test]
    fn test_ensure_log_config_at_refuses_invalid_utf8_and_preserves_custom_sections() {
        let dir = std::env::temp_dir().join(format!("hearthlens-logcfg-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("log.config");

        // 1. Non-UTF8 existing file -> MUST fail without overwriting original bytes
        let invalid_bytes = vec![0xFF, 0xFE, 0x00, 0x61];
        fs::write(&cfg, &invalid_bytes).unwrap();
        assert!(ensure_log_config_at(&cfg).is_err());
        assert_eq!(fs::read(&cfg).unwrap(), invalid_bytes);

        // 2. Valid UTF-8 file with custom section -> merges required sections and writes backup
        fs::write(&cfg, "[CustomSection]\nFoo=Bar\n").unwrap();
        ensure_log_config_at(&cfg).unwrap();
        let updated = fs::read_to_string(&cfg).unwrap();
        assert!(updated.contains("[CustomSection]"));
        assert!(updated.contains("Foo=Bar"));
        assert!(updated.contains("[Power]"));
        assert!(updated.contains("Verbose=true"));
        assert!(cfg.with_extension("config.hearthlens.bak").exists());
        assert!(!cfg.with_extension("config.hsbuddy.bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ensure_log_config_at_preserves_existing_legacy_backup() {
        let dir = std::env::temp_dir().join(format!("hearthlens-logcfg-legacy-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("log.config");
        let legacy_bak = cfg.with_extension("config.hsbuddy.bak");
        fs::write(&cfg, "[CustomSection]\nFoo=Bar\n").unwrap();
        fs::write(&legacy_bak, "ORIGINAL LEGACY BACKUP").unwrap();

        ensure_log_config_at(&cfg).unwrap();

        assert!(legacy_bak.exists());
        assert_eq!(fs::read_to_string(&legacy_bak).unwrap(), "ORIGINAL LEGACY BACKUP");
        assert!(
            !cfg.with_extension("config.hearthlens.bak").exists(),
            "Must not create a second backup when a legacy backup already exists"
        );

        // A second write must also leave the legacy backup untouched.
        ensure_log_config_at(&cfg).unwrap();
        assert_eq!(fs::read_to_string(&legacy_bak).unwrap(), "ORIGINAL LEGACY BACKUP");

        let _ = fs::remove_dir_all(&dir);
    }
}
