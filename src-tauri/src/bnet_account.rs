use crate::app_log;
use crate::models::{BnetAccount, BnetLiveState, BnetPathDetectResult, BnetRegionInfo};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Known Battle.net browser login cookie files (aligned with SteamTools `AddNewFilesToClear`).
/// ONLY deleted during "Login New Account" so Chromium/CEF does not auto-login back into the previous account.
pub const BROWSER_COOKIE_FILENAMES: &[&str] = &[
    "Cookies",
    "Cookies-journal",
    "Cookies-wal",
    "Cookies-shm",
];

/// Return `%AppData%\Battle.net\Battle.net.config` on Windows.
pub fn battle_net_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Battle.net")
        .join("Battle.net.config")
}

/// Return the 4 Battle.net embedded browser cookie paths under `%LocalAppData%\Battle.net\BrowserCaches\common\Network`.
pub fn browser_cookie_paths() -> Vec<PathBuf> {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Battle.net")
        .join("BrowserCaches")
        .join("common")
        .join("Network");
    browser_cookie_paths_in(&base)
}

pub fn browser_cookie_paths_in(network_dir: &Path) -> Vec<PathBuf> {
    BROWSER_COOKIE_FILENAMES
        .iter()
        .map(|name| network_dir.join(name))
        .collect()
}

/// Expand Windows-style `%VAR%` environment placeholders in a path string.
pub fn expand_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let end = i + 1 + rel_end;
                let var_name: String = chars[i + 1..end].iter().collect();
                if !var_name.is_empty() {
                    if let Ok(val) = std::env::var(&var_name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Parse `$.Client.SavedAccountNames` (comma-separated) into trimmed non-empty account identifiers.
pub fn parse_saved_account_names(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn normalize_dir_for_match(raw: &str) -> String {
    let mut s = raw.trim().replace('/', "\\");
    while s.ends_with('\\') {
        s.pop();
    }
    if s.to_ascii_lowercase().ends_with("\\battle.net.exe") {
        let new_len = s.len() - "\\battle.net.exe".len();
        s.truncate(new_len);
        while s.ends_with('\\') {
            s.pop();
        }
    }
    s.to_ascii_lowercase()
}

fn find_target_instance_key(val: &Value, install_dir: Option<&Path>) -> Option<String> {
    let root = val.as_object()?;
    let target_norm = install_dir.map(|p| normalize_dir_for_match(&p.to_string_lossy()));

    // Pass 1: exact normalized Path match containing a Services object
    if let Some(ref target) = target_norm {
        if !target.is_empty() {
            for (k, v) in root {
                if k.eq_ignore_ascii_case("Client") {
                    continue;
                }
                let Some(obj) = v.as_object() else {
                    continue;
                };
                if !obj.get("Services").map(|s| s.is_object()).unwrap_or(false) {
                    continue;
                }
                if let Some(path_str) = obj.get("Path").and_then(|p| p.as_str()) {
                    if normalize_dir_for_match(path_str) == *target {
                        return Some(k.clone());
                    }
                }
            }
        }
    }

    // Pass 2: fallback to first top-level node with a Services object having non-empty LastLoginRegion
    let mut first_with_services: Option<String> = None;
    for (k, v) in root {
        if k.eq_ignore_ascii_case("Client") {
            continue;
        }
        let Some(obj) = v.as_object() else {
            continue;
        };
        let Some(services) = obj.get("Services").and_then(|s| s.as_object()) else {
            continue;
        };
        if first_with_services.is_none() {
            first_with_services = Some(k.clone());
        }
        let has_region = services
            .get("LastLoginRegion")
            .and_then(|r| r.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if has_region {
            return Some(k.clone());
        }
    }

    first_with_services
}

/// Extract region metadata from the Battle.net instance node matching `install_dir`.
pub fn extract_region_info(val: &Value, install_dir: Option<&Path>) -> Option<BnetRegionInfo> {
    let key = find_target_instance_key(val, install_dir)?;
    let services = val.get(&key)?.get("Services")?.as_object()?;
    let region = services
        .get("LastLoginRegion")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())?;
    let login_address = services
        .get("LastLoginAddress")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let login_tassadar = services
        .get("LastLoginTassadar")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(BnetRegionInfo {
        region,
        login_address,
        login_tassadar,
    })
}

/// Read and parse `Battle.net.config` (UTF-8 BOM safe, read-only).
pub fn read_live_bnet_state_at(
    config_path: &Path,
    install_dir: Option<&Path>,
) -> Result<BnetLiveState, String> {
    let path_str = config_path.to_string_lossy().to_string();
    if !config_path.exists() {
        return Ok(BnetLiveState {
            config_path: path_str,
            config_exists: false,
            current_email: None,
            saved_account_names: Vec::new(),
            current_region: None,
        });
    }

    let raw = fs::read_to_string(config_path)
        .map_err(|e| format!("读取 Battle.net.config 失败 ({}): {}", path_str, e))?;
    let clean = raw.trim_start_matches('\u{feff}');
    let val: Value = serde_json::from_str(clean)
        .map_err(|e| format!("解析 Battle.net.config JSON 失败（文件可能已损坏）: {}", e))?;

    let saved_account_names = val
        .get("Client")
        .and_then(|c| c.get("SavedAccountNames"))
        .and_then(|v| v.as_str())
        .map(parse_saved_account_names)
        .unwrap_or_default();
    let current_email = saved_account_names.first().cloned();
    let current_region = extract_region_info(&val, install_dir);

    Ok(BnetLiveState {
        config_path: path_str,
        config_exists: true,
        current_email,
        saved_account_names,
        current_region,
    })
}

/// Safely patch `$.Client.SavedAccountNames` (and optionally the matched instance's `Services`
/// region fields) in `Battle.net.config` while preserving all unknown fields verbatim.
/// Creates a one-time `.hearthlens.bak` backup before the first write and writes atomically via `.tmp`.
/// An existing legacy `.hsbuddy.bak` backup is also honored and never overwritten.
pub fn patch_and_write_config(
    config_path: &Path,
    email: &str,
    region_opt: Option<&BnetRegionInfo>,
    install_dir: Option<&Path>,
) -> Result<(), String> {
    if !config_path.exists() {
        return Err(format!(
            "未找到战网配置文件 ({})，请先正常启动并登录一次战网客户端",
            config_path.display()
        ));
    }

    let raw = fs::read_to_string(config_path)
        .map_err(|e| format!("读取 Battle.net.config 失败: {}", e))?;
    let clean = raw.trim_start_matches('\u{feff}');
    let mut val: Value = serde_json::from_str(clean)
        .map_err(|e| format!("Battle.net.config JSON 格式异常，已拒绝写入以防损坏: {}", e))?;

    if !val.is_object() {
        return Err("Battle.net.config 根节点不是有效的 JSON 对象，已拒绝写入".to_string());
    }

    // One-time backup before first modification (honor existing legacy HSBuddy backup too)
    let config_file_name = config_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Battle.net.config");
    let backup_path = config_path.with_file_name(format!("{}.hearthlens.bak", config_file_name));
    let legacy_backup_path =
        config_path.with_file_name(format!("{}.hsbuddy.bak", config_file_name));
    if !backup_path.exists() && !legacy_backup_path.exists() {
        fs::copy(config_path, &backup_path)
            .map_err(|e| format!("创建 Battle.net.config 备份失败: {}", e))?;
    }

    // Patch $.Client.SavedAccountNames
    {
        let root_map = val
            .as_object_mut()
            .ok_or_else(|| "Battle.net.config 根节点不是对象".to_string())?;
        let client_val = root_map
            .entry("Client".to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !client_val.is_object() {
            *client_val = Value::Object(serde_json::Map::new());
        }
        if let Some(client_map) = client_val.as_object_mut() {
            client_map.insert(
                "SavedAccountNames".to_string(),
                Value::String(email.trim().to_string()),
            );
        }
    }

    // Optionally patch Services.LastLoginRegion / Address / Tassadar on the exact matching node
    if let Some(region_info) = region_opt {
        let reg_up = region_info.region.trim().to_uppercase();
        if !reg_up.is_empty() {
            if let Some(target_key) = find_target_instance_key(&val, install_dir) {
                if let Some(services) = val
                    .get_mut(&target_key)
                    .and_then(|n| n.get_mut("Services"))
                    .and_then(|s| s.as_object_mut())
                {
                    services.insert("LastLoginRegion".to_string(), Value::String(reg_up));
                    if let Some(ref addr) = region_info.login_address {
                        let t = addr.trim();
                        if !t.is_empty() {
                            services.insert(
                                "LastLoginAddress".to_string(),
                                Value::String(t.to_string()),
                            );
                        }
                    }
                    if let Some(ref tassadar) = region_info.login_tassadar {
                        let t = tassadar.trim();
                        if !t.is_empty() {
                            services.insert(
                                "LastLoginTassadar".to_string(),
                                Value::String(t.to_string()),
                            );
                        }
                    }
                }
            }
        }
    }

    // Pretty-serialize + roundtrip validation before touching disk
    let serialized = serde_json::to_string_pretty(&val)
        .map_err(|e| format!("序列化 Battle.net.config 失败: {}", e))?;
    let _: Value = serde_json::from_str(&serialized)
        .map_err(|e| format!("序列化校验失败: {}", e))?;

    let tmp_path = config_path.with_file_name(format!(
        "{}.hearthlens.tmp",
        config_file_name
    ));
    fs::write(&tmp_path, serialized.as_bytes())
        .map_err(|e| format!("写入临时配置文件失败: {}", e))?;

    if fs::rename(&tmp_path, config_path).is_err() {
        fs::copy(&tmp_path, config_path)
            .map_err(|e| format!("替换 Battle.net.config 失败: {}", e))?;
        let _ = fs::remove_file(&tmp_path);
    }

    Ok(())
}

/// Remove only the 4 known Battle.net browser login cookie files (with lock retry).
pub fn clear_cookie_files_at(paths: &[PathBuf]) -> Vec<String> {
    let mut removed = Vec::new();
    let allowed: HashSet<&str> = BROWSER_COOKIE_FILENAMES.iter().copied().collect();

    for path in paths {
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !allowed.contains(fname) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }

        let mut deleted = false;
        for attempt in 0..3 {
            match fs::remove_file(path) {
                Ok(()) => {
                    deleted = true;
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    break;
                }
                Err(e) => {
                    if attempt == 2 {
                        app_log::warn(
                            "bnet",
                            format!("清理战网登录缓存 Cookie 失败 ({:?})", e.kind()),
                        );
                    } else {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }
        }
        if deleted {
            removed.push(path.to_string_lossy().to_string());
        }
    }
    removed
}

pub fn clear_new_login_browser_cookies() -> Vec<String> {
    clear_cookie_files_at(&browser_cookie_paths())
}

/// Match the live Battle.net email (+ region) against saved SQLite accounts.
pub fn match_saved_account_id(accounts: &[BnetAccount], live: &BnetLiveState) -> Option<String> {
    let email = live.current_email.as_deref()?.trim();
    if email.is_empty() {
        return None;
    }
    let live_region = live
        .current_region
        .as_ref()
        .map(|r| r.region.trim().to_uppercase())
        .unwrap_or_default();

    // 1. Exact email + region match
    if !live_region.is_empty() {
        if let Some(acc) = accounts.iter().find(|a| {
            a.account_email.eq_ignore_ascii_case(email)
                && a.region.eq_ignore_ascii_case(&live_region)
        }) {
            return Some(acc.id.clone());
        }
    }

    // 2. Email match with empty saved region
    if let Some(acc) = accounts
        .iter()
        .find(|a| a.account_email.eq_ignore_ascii_case(email) && a.region.trim().is_empty())
    {
        return Some(acc.id.clone());
    }

    // 3. Fallback: if only one saved account uses this email
    let same_email: Vec<&BnetAccount> = accounts
        .iter()
        .filter(|a| a.account_email.eq_ignore_ascii_case(email))
        .collect();
    if same_email.len() == 1 {
        return Some(same_email[0].id.clone());
    }

    None
}

fn extract_exe_from_command_line(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").trim()
    } else {
        // Handle unquoted paths possibly ending with ",0" (DisplayIcon) or arguments
        let before_comma = trimmed.split(',').next().unwrap_or(trimmed).trim();
        if let Some(pos) = before_comma.to_ascii_lowercase().find(".exe") {
            &before_comma[..pos + 4]
        } else {
            before_comma
        }
    };
    let expanded = expand_env_vars(candidate);
    let path = PathBuf::from(expanded);
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
        && path.is_file()
    {
        Some(path)
    } else {
        None
    }
}

fn validate_custom_bnet_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_env_vars(trimmed);
    let p = PathBuf::from(&expanded);
    if p.is_file()
        && p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
    {
        return Some(p);
    }
    if p.is_dir() {
        let exe = p.join("Battle.net.exe");
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

fn detect_bnet_exe_from_config(config_path: &Path) -> Option<PathBuf> {
    let raw = fs::read_to_string(config_path).ok()?;
    let val: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let root = val.as_object()?;
    for (k, v) in root {
        if k.eq_ignore_ascii_case("Client") {
            continue;
        }
        if let Some(path_str) = v.get("Path").and_then(|p| p.as_str()) {
            if let Some(valid) = validate_custom_bnet_path(path_str) {
                return Some(valid);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{app_log, extract_exe_from_command_line, validate_custom_bnet_path};
    use std::collections::HashSet;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, BOOL, ERROR_ACCESS_DENIED, HWND, LPARAM, WPARAM,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_VALUE_TYPE,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_target_bnet_exe_name(name: &str) -> bool {
        name.eq_ignore_ascii_case("Battle.net.exe")
            || name.eq_ignore_ascii_case("Battle.net Launcher.exe")
    }

    pub fn find_bnet_pids() -> Vec<u32> {
        let mut pids = Vec::new();
        let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        unsafe {
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    if is_target_bnet_exe_name(&exe_name) && entry.th32ProcessID != 0 {
                        pids.push(entry.th32ProcessID);
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
        pids
    }

    pub fn find_running_bnet_exe() -> Option<PathBuf> {
        for pid in find_bnet_pids() {
            let Ok(handle) =
                (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
            else {
                continue;
            };
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = unsafe {
                QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    PWSTR(buf.as_mut_ptr()),
                    &mut size,
                )
            }
            .is_ok();
            unsafe {
                let _ = CloseHandle(handle);
            }
            if ok && size > 0 {
                let path = PathBuf::from(String::from_utf16_lossy(&buf[..size as usize]));
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        None
    }

    fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey)
        };
        if status.is_err() {
            return None;
        }

        let val_w = to_wide(value_name);
        let val_ptr = if value_name.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(val_w.as_ptr())
        };
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        let query_len = unsafe {
            RegQueryValueExW(hkey, val_ptr, None, Some(&mut reg_type), None, Some(&mut byte_len))
        };
        if query_len.is_err() || byte_len == 0 {
            unsafe {
                let _ = RegCloseKey(hkey);
            }
            return None;
        }

        let mut buf = vec![0u8; byte_len as usize + 2];
        let mut actual_len = byte_len;
        let query_val = unsafe {
            RegQueryValueExW(
                hkey,
                val_ptr,
                None,
                Some(&mut reg_type),
                Some(buf.as_mut_ptr()),
                Some(&mut actual_len),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if query_val.is_err() || actual_len == 0 {
            return None;
        }

        let u16_len = (actual_len as usize) / 2;
        let mut words = Vec::with_capacity(u16_len);
        for chunk in buf[..u16_len * 2].chunks_exact(2) {
            words.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let nul_pos = words.iter().position(|&c| c == 0).unwrap_or(words.len());
        let s = String::from_utf16_lossy(&words[..nul_pos]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    pub fn detect_bnet_exe_from_registry() -> Option<PathBuf> {
        let uninstall_keys = [
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net",
        ];
        for key in uninstall_keys {
            if let Some(loc) = read_reg_string(HKEY_LOCAL_MACHINE, key, "InstallLocation") {
                if let Some(valid) = validate_custom_bnet_path(&loc) {
                    return Some(valid);
                }
            }
            if let Some(icon) = read_reg_string(HKEY_LOCAL_MACHINE, key, "DisplayIcon") {
                if let Some(valid) = extract_exe_from_command_line(&icon) {
                    return Some(valid);
                }
            }
        }
        if let Some(cmd) = read_reg_string(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Classes\battlenet\shell\open\command",
            "",
        ) {
            if let Some(valid) = extract_exe_from_command_line(&cmd) {
                return Some(valid);
            }
        }
        None
    }

    struct EnumCloseCtx {
        target_pids: HashSet<u32>,
    }

    unsafe extern "system" fn enum_windows_close_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const EnumCloseCtx);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 && ctx.target_pids.contains(&pid) {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        BOOL(1)
    }

    /// Gracefully close all Battle.net processes (`WM_CLOSE` up to 2.5s), then fall back to
    /// `TerminateProcess`, and verify full exit before returning so config/cookie files are unlocked.
    pub fn close_bnet_processes() -> Result<(), String> {
        let initial_pids = find_bnet_pids();
        if initial_pids.is_empty() {
            return Ok(());
        }

        app_log::info(
            "bnet",
            format!("Closing Battle.net processes (pids={:?})", initial_pids),
        );

        // Stage 1: Graceful WM_CLOSE (up to 2500ms) so Battle.net flushes latest Battle.net.config
        let ctx = EnumCloseCtx {
            target_pids: initial_pids.into_iter().collect(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_close_proc),
                LPARAM(&ctx as *const EnumCloseCtx as isize),
            );
        }

        let graceful_start = Instant::now();
        while graceful_start.elapsed() < Duration::from_millis(2500) {
            if find_bnet_pids().is_empty() {
                std::thread::sleep(Duration::from_millis(200));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(150));
        }

        // Stage 2: Force terminate remaining PIDs
        let remaining = find_bnet_pids();
        for pid in remaining {
            let open_res =
                unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) };
            match open_res {
                Ok(handle) => {
                    let term_res = unsafe { TerminateProcess(handle, 1) };
                    if let Err(err) = term_res {
                        let last_err = unsafe { GetLastError() };
                        unsafe {
                            let _ = CloseHandle(handle);
                        }
                        if last_err == ERROR_ACCESS_DENIED {
                            return Err("无法关闭战网进程（权限不足，可能战网正以管理员权限运行）。请手动完全退出战网客户端后重试。".to_string());
                        }
                        app_log::warn(
                            "bnet",
                            format!("TerminateProcess failed for pid {}: {}", pid, err),
                        );
                    } else {
                        unsafe {
                            let _ = WaitForSingleObject(handle, 5000);
                            let _ = CloseHandle(handle);
                        }
                    }
                }
                Err(err) => {
                    let last_err = unsafe { GetLastError() };
                    if last_err == ERROR_ACCESS_DENIED
                        || err.code() == ERROR_ACCESS_DENIED.to_hresult()
                    {
                        return Err("无法关闭战网进程（权限不足，可能战网正以管理员权限运行）。请手动完全退出战网客户端后重试。".to_string());
                    }
                    // Process may have exited in the meantime; verify below
                }
            }
        }

        // Stage 3: Confirm exit & wait briefly for file handle release
        let wait_start = Instant::now();
        while wait_start.elapsed() < Duration::from_millis(3000) {
            if find_bnet_pids().is_empty() {
                std::thread::sleep(Duration::from_millis(200));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }

        if !find_bnet_pids().is_empty() {
            return Err(
                "等待战网客户端完全退出超时，请手动在系统托盘退出战网后重试。".to_string(),
            );
        }

        std::thread::sleep(Duration::from_millis(200));
        Ok(())
    }

    pub fn launch_bnet_exe(exe_path: &Path) -> Result<(), String> {
        if !exe_path.is_file() {
            return Err(format!(
                "找不到战网可执行文件：{}",
                exe_path.display()
            ));
        }
        let mut cmd = Command::new(exe_path);
        if let Some(parent) = exe_path.parent() {
            cmd.current_dir(parent);
        }
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        cmd.spawn()
            .map_err(|e| format!("启动战网客户端失败 ({}): {}", exe_path.display(), e))?;
        app_log::info("bnet", "Launched Battle.net client");
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::path::{Path, PathBuf};

    pub fn find_bnet_pids() -> Vec<u32> {
        Vec::new()
    }

    pub fn find_running_bnet_exe() -> Option<PathBuf> {
        None
    }

    pub fn detect_bnet_exe_from_registry() -> Option<PathBuf> {
        None
    }

    pub fn close_bnet_processes() -> Result<(), String> {
        Ok(())
    }

    pub fn launch_bnet_exe(_exe_path: &Path) -> Result<(), String> {
        Err("当前仅支持在 Windows 平台自动启动战网客户端".to_string())
    }
}

pub use platform::{close_bnet_processes, find_bnet_pids, launch_bnet_exe};

pub fn is_bnet_running() -> bool {
    !find_bnet_pids().is_empty()
}

/// 5-tier automatic Battle.net.exe path detection:
/// `custom` -> `running` -> `registry` -> `config` -> `default` -> `not_found`.
pub fn detect_bnet_exe_path(custom_path: Option<&str>) -> BnetPathDetectResult {
    // 1. Custom path
    if let Some(raw) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(p) = validate_custom_bnet_path(raw) {
            return BnetPathDetectResult {
                found: true,
                resolved_path: Some(p.to_string_lossy().to_string()),
                source: "custom".to_string(),
            };
        }
    }

    // 2. Running Battle.net.exe process
    if let Some(p) = platform::find_running_bnet_exe() {
        return BnetPathDetectResult {
            found: true,
            resolved_path: Some(p.to_string_lossy().to_string()),
            source: "running".to_string(),
        };
    }

    // 3. Windows Registry
    if let Some(p) = platform::detect_bnet_exe_from_registry() {
        return BnetPathDetectResult {
            found: true,
            resolved_path: Some(p.to_string_lossy().to_string()),
            source: "registry".to_string(),
        };
    }

    // 4. Battle.net.config top-level Path entries
    if let Some(p) = detect_bnet_exe_from_config(&battle_net_config_path()) {
        return BnetPathDetectResult {
            found: true,
            resolved_path: Some(p.to_string_lossy().to_string()),
            source: "config".to_string(),
        };
    }

    // 5. Common default install paths
    let defaults = [
        r"%ProgramFiles(x86)%\Battle.net\Battle.net.exe",
        r"%ProgramFiles%\Battle.net\Battle.net.exe",
        r"C:\Program Files (x86)\Battle.net\Battle.net.exe",
        r"D:\Battle.net\Battle.net.exe",
        r"D:\Program Files (x86)\Battle.net\Battle.net.exe",
    ];
    for cand in defaults {
        if let Some(p) = validate_custom_bnet_path(cand) {
            return BnetPathDetectResult {
                found: true,
                resolved_path: Some(p.to_string_lossy().to_string()),
                source: "default".to_string(),
            };
        }
    }

    BnetPathDetectResult {
        found: false,
        resolved_path: None,
        source: "not_found".to_string(),
    }
}

/// Derive a neutral privacy-safe default display name (never exposing email local-part).
pub fn default_neutral_display_name(existing_count: usize) -> String {
    format!("账号 {}", existing_count + 1)
}

/// Fallback neutral display name that never leaks the email prefix.
pub fn default_display_name_from_email(_email: &str) -> String {
    "战网账号".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(1);

    fn make_temp_test_dir(tag: &str) -> PathBuf {
        let seq = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "hearthlens_bnet_test_{}_{}_{}",
            tag,
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_parse_saved_account_names_variants() {
        assert_eq!(
            parse_saved_account_names("alice@example.com"),
            vec!["alice@example.com"]
        );
        assert_eq!(
            parse_saved_account_names("  alice@example.com , bob@qq.com , , charlie@163.com  "),
            vec!["alice@example.com", "bob@qq.com", "charlie@163.com"]
        );
        assert!(parse_saved_account_names("").is_empty());
        assert!(parse_saved_account_names("   , ,  ").is_empty());

        // Missing field in config file -> empty vec & current_email = None
        let dir = make_temp_test_dir("missing_field");
        let cfg = dir.join("Battle.net.config");
        fs::write(&cfg, r#"{"Client": {"AutoLogin": "true"}}"#).unwrap();
        let state = read_live_bnet_state_at(&cfg, None).unwrap();
        assert!(state.config_exists);
        assert!(state.current_email.is_none());
        assert!(state.saved_account_names.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_and_patch_config_preserves_unknown_fields() {
        let dir = make_temp_test_dir("preserve_unknown");
        let cfg = dir.join("Battle.net.config");
        let original = r#"{
  "1111111111111111": {
    "Path": "C:\\Program Files (x86)\\Battle.net",
    "Services": {
      "LastLoginRegion": "CN",
      "LastLoginAddress": "cn.actual.battle.net",
      "LastLoginTassadar": "www.battlenet.com.cn",
      "CustomServiceFlag": 42
    },
    "KeepMe": ["a", "b"]
  },
  "Client": {
    "SavedAccountNames": "old@qq.com,backup@qq.com",
    "AutoLogin": "true",
    "HardwareAcceleration": "false",
    "AllowedRegions": "CN;US;EU;KR"
  },
  "ExtraTopLevel": {
    "Nested": true
  }
}"#;
        fs::write(&cfg, original).unwrap();

        let install_dir = PathBuf::from(r"C:\Program Files (x86)\Battle.net");
        let live_before = read_live_bnet_state_at(&cfg, Some(&install_dir)).unwrap();
        assert_eq!(live_before.current_email.as_deref(), Some("old@qq.com"));
        assert_eq!(
            live_before.current_region,
            Some(BnetRegionInfo {
                region: "CN".into(),
                login_address: Some("cn.actual.battle.net".into()),
                login_tassadar: Some("www.battlenet.com.cn".into()),
            })
        );

        let target_region = BnetRegionInfo {
            region: "US".into(),
            login_address: Some("us.actual.battle.net".into()),
            login_tassadar: Some("account.battle.net".into()),
        };
        patch_and_write_config(&cfg, "new@gmail.com", Some(&target_region), Some(&install_dir))
            .unwrap();

        let updated_raw = fs::read_to_string(&cfg).unwrap();
        let v: Value = serde_json::from_str(&updated_raw).unwrap();
        assert_eq!(v["Client"]["SavedAccountNames"], "new@gmail.com");
        assert_eq!(v["Client"]["AutoLogin"], "true");
        assert_eq!(v["Client"]["HardwareAcceleration"], "false");
        assert_eq!(v["Client"]["AllowedRegions"], "CN;US;EU;KR");
        assert_eq!(v["ExtraTopLevel"]["Nested"], true);
        assert_eq!(v["1111111111111111"]["Services"]["LastLoginRegion"], "US");
        assert_eq!(
            v["1111111111111111"]["Services"]["LastLoginAddress"],
            "us.actual.battle.net"
        );
        assert_eq!(
            v["1111111111111111"]["Services"]["LastLoginTassadar"],
            "account.battle.net"
        );
        assert_eq!(v["1111111111111111"]["Services"]["CustomServiceFlag"], 42);
        assert_eq!(v["1111111111111111"]["KeepMe"][1], "b");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_patch_config_multi_install_dir_matches_exact_path() {
        let dir = make_temp_test_dir("multi_install");
        let cfg = dir.join("Battle.net.config");
        let original = r#"{
  "aaaa": {
    "Path": "C:\\Program Files (x86)\\Battle.net\\",
    "Services": {
      "LastLoginRegion": "CN",
      "LastLoginAddress": "cn.actual.battle.net"
    }
  },
  "bbbb": {
    "Path": "D:\\Games\\Battle.net",
    "Services": {
      "LastLoginRegion": "EU",
      "LastLoginAddress": "eu.actual.battle.net"
    }
  },
  "Client": {
    "SavedAccountNames": "first@example.com"
  }
}"#;
        fs::write(&cfg, original).unwrap();

        let target_dir = PathBuf::from(r"d:\games\battle.net\");
        let reg = BnetRegionInfo {
            region: "KR".into(),
            login_address: Some("kr.actual.battle.net".into()),
            login_tassadar: None,
        };
        patch_and_write_config(&cfg, "second@example.com", Some(&reg), Some(&target_dir)).unwrap();

        let v: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
        // Node "aaaa" must remain untouched!
        assert_eq!(v["aaaa"]["Services"]["LastLoginRegion"], "CN");
        assert_eq!(v["aaaa"]["Services"]["LastLoginAddress"], "cn.actual.battle.net");
        // Node "bbbb" (matching D:\Games\Battle.net) must be updated!
        assert_eq!(v["bbbb"]["Services"]["LastLoginRegion"], "KR");
        assert_eq!(v["bbbb"]["Services"]["LastLoginAddress"], "kr.actual.battle.net");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_write_config_creates_backup_once_and_refuses_corrupt_json() {
        let dir = make_temp_test_dir("backup_and_corrupt");
        let cfg = dir.join("Battle.net.config");
        let bak = dir.join("Battle.net.config.hearthlens.bak");
        let v1 = r#"{"Client":{"SavedAccountNames":"first@example.com"}}"#;
        fs::write(&cfg, v1).unwrap();

        // First write creates backup with v1 content
        patch_and_write_config(&cfg, "second@example.com", None, None).unwrap();
        assert!(bak.is_file(), "Backup must be created on first write");
        assert_eq!(fs::read_to_string(&bak).unwrap(), v1);

        // Second write must NOT overwrite the original backup
        patch_and_write_config(&cfg, "third@example.com", None, None).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), v1);

        // Corrupt JSON must be rejected without modifying the file
        let corrupt = "{ not valid json !!!";
        fs::write(&cfg, corrupt).unwrap();
        let err = patch_and_write_config(&cfg, "fourth@example.com", None, None).unwrap_err();
        assert!(err.contains("JSON"), "Unexpected error: {}", err);
        assert_eq!(fs::read_to_string(&cfg).unwrap(), corrupt);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_write_config_preserves_existing_legacy_backup() {
        let dir = make_temp_test_dir("legacy_backup");
        let cfg = dir.join("Battle.net.config");
        let legacy_bak = dir.join("Battle.net.config.hsbuddy.bak");
        let new_bak = dir.join("Battle.net.config.hearthlens.bak");
        fs::write(&cfg, r#"{"Client":{"SavedAccountNames":"first@example.com"}}"#).unwrap();
        fs::write(&legacy_bak, "ORIGINAL LEGACY BACKUP").unwrap();

        patch_and_write_config(&cfg, "second@example.com", None, None).unwrap();

        assert_eq!(fs::read_to_string(&legacy_bak).unwrap(), "ORIGINAL LEGACY BACKUP");
        assert!(
            !new_bak.exists(),
            "Must not create a new backup when a legacy .hsbuddy.bak exists"
        );

        patch_and_write_config(&cfg, "third@example.com", None, None).unwrap();
        assert_eq!(fs::read_to_string(&legacy_bak).unwrap(), "ORIGINAL LEGACY BACKUP");
        assert!(!new_bak.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_utf8_bom_config_roundtrip() {
        let dir = make_temp_test_dir("utf8_bom");
        let cfg = dir.join("Battle.net.config");
        let with_bom = "\u{feff}{\"Client\":{\"SavedAccountNames\":\"bom@example.com\"}}";
        fs::write(&cfg, with_bom.as_bytes()).unwrap();

        let state = read_live_bnet_state_at(&cfg, None).unwrap();
        assert_eq!(state.current_email.as_deref(), Some("bom@example.com"));

        patch_and_write_config(&cfg, "after-bom@example.com", None, None).unwrap();
        let after = read_live_bnet_state_at(&cfg, None).unwrap();
        assert_eq!(after.current_email.as_deref(), Some("after-bom@example.com"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_clear_cookie_files_only_targets_known_files() {
        let dir = make_temp_test_dir("cookies");
        for name in BROWSER_COOKIE_FILENAMES {
            fs::write(dir.join(name), b"cookie-data").unwrap();
        }
        let unrelated = dir.join("TransportSecurity");
        let other = dir.join("ImportantUserFile.dat");
        fs::write(&unrelated, b"keep-1").unwrap();
        fs::write(&other, b"keep-2").unwrap();

        let mut targets = browser_cookie_paths_in(&dir);
        // Even if a caller mistakenly passes an unrelated path, clear_cookie_files_at must refuse it
        targets.push(other.clone());
        let removed = clear_cookie_files_at(&targets);

        assert_eq!(removed.len(), 4);
        for name in BROWSER_COOKIE_FILENAMES {
            assert!(!dir.join(name).exists(), "{} should be deleted", name);
        }
        assert!(unrelated.is_file(), "Unrelated file must remain untouched");
        assert!(other.is_file(), "Non-whitelisted file must remain untouched");

        let _ = fs::remove_dir_all(&dir);
    }
}
