//! Shared, shell-free external URL opening.
//!
//! Never hand untrusted URLs to `cmd /C start` (or any shell): `&` and other
//! metacharacters in query strings would be interpreted by cmd.exe. Validate
//! strictly (http/https only, no control characters or whitespace) and invoke
//! Win32 `ShellExecuteW` directly on Windows.

/// Validate and normalize a URL that may be opened in the system browser.
/// Only `http://` and `https://` URLs without control characters or embedded
/// credentials are accepted.
pub fn validate_external_url(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("链接为空".to_string());
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("链接包含非法字符".to_string());
    }
    let trimmed = raw;
    let parsed = tauri::Url::parse(trimmed).map_err(|e| format!("无效链接: {}", e))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持打开 http/https 链接".to_string());
    }
    if parsed.host_str().map_or(true, |h| h.is_empty()) {
        return Err("链接缺少有效主机名".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("链接不允许包含用户凭据".to_string());
    }
    Ok(parsed.to_string())
}

fn raw_path_part(raw: &str) -> &str {
    let Some((_, rest)) = raw.split_once("://") else {
        return "";
    };
    let rest = rest
        .split_once(|c| c == '?' || c == '#')
        .map(|(before, _)| before)
        .unwrap_or(rest);
    match rest.find('/') {
        Some(idx) => &rest[idx..],
        None => "",
    }
}

fn raw_has_dot_segments(path: &str) -> bool {
    path.split('/').any(|seg| seg == "." || seg == "..")
}

fn hsguru_readonly_path(path: &str) -> bool {
    if path.is_empty() || path == "/" {
        return true;
    }
    if path.starts_with("/cdn-cgi/") || path == "/cdn-cgi" {
        return false;
    }
    let trimmed = path.trim_end_matches('/');
    if matches!(
        trimmed,
        "/meta" | "/decks" | "/archetypes" | "/archetype" | "/card-stats"
    ) {
        return true;
    }
    let safe_segment = |seg: &str| {
        !seg.is_empty()
            && seg.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '-' | '_' | '.' | '%' | '+' | '\'' | '~' | '!')
            })
    };
    if let Some(rest) = trimmed.strip_prefix("/deck/") {
        return !rest.is_empty() && !rest.contains('/') && safe_segment(rest);
    }
    if let Some(rest) = trimmed.strip_prefix("/archetype/") {
        return !rest.is_empty() && rest.split('/').all(safe_segment);
    }
    if let Some(rest) = trimmed.strip_prefix("/archetypes/") {
        return !rest.is_empty() && rest.split('/').all(safe_segment);
    }
    // Also allow the plural/scoped read-only list paths under /decks/ and /meta/.
    if let Some(rest) = trimmed.strip_prefix("/decks/") {
        return !rest.is_empty() && rest.split('/').all(safe_segment);
    }
    if let Some(rest) = trimmed.strip_prefix("/meta/") {
        return !rest.is_empty() && rest.split('/').all(safe_segment);
    }
    false
}

/// Strict allow-list for user-facing external links opened from the app.
///
/// Only exact HTTPS origins (no credentials, no custom port, no control
/// characters or whitespace) and known repository path boundaries are accepted.
/// Lookalike subdomains, sibling repositories such as `HearthLens-evil`, and
/// `..` / percent-encoded traversal segments are rejected.
pub fn validate_web_url(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("链接为空".to_string());
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("链接包含非法字符".to_string());
    }
    // Require the literal HTTPS prefix before parsing so uppercase/odd schemes
    // and lookalike prefixes can never slip through.
    if !raw.starts_with("https://") || raw.contains('\\') {
        return Err("仅支持打开受信任的 https 链接".to_string());
    }
    // Validate raw path segments and encoded traversal before URL normalization.
    let raw_path = raw_path_part(raw);
    let lower_raw_path = raw_path.to_ascii_lowercase();
    if raw_has_dot_segments(raw_path)
        || raw_path.contains("/.")
        || lower_raw_path.contains("%2e")
        || lower_raw_path.contains("%2f")
        || lower_raw_path.contains("%5c")
    {
        return Err("链接路径不合法".to_string());
    }
    let parsed = tauri::Url::parse(raw).map_err(|_| "无效链接".to_string())?;
    if parsed.scheme() != "https" {
        return Err("仅支持打开受信任的 https 链接".to_string());
    }
    if parsed.host_str().map_or(true, |h| h.is_empty())
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("仅支持打开受信任的 https 链接".to_string());
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = parsed.path();
    let lower_path = path.to_ascii_lowercase();
    let lower_raw = raw.to_ascii_lowercase();
    if path.split('/').any(|seg| seg == "." || seg == "..")
        || lower_path.contains("%2e")
        || lower_path.contains("%2f")
        || lower_path.contains("%5c")
        || lower_raw.contains("%2e%2e")
        || lower_raw.contains("..%2f")
        || lower_raw.contains("%2f..")
    {
        return Err("链接路径不合法".to_string());
    }
    let allow_query = match host.as_str() {
        "github.com" => {
            if parsed.query().is_some() || parsed.fragment().is_some() {
                return Err("受信任链接不允许携带查询串或片段".to_string());
            }
            let repo_allowed =
                |prefix: &str| path == prefix || path.starts_with(&format!("{prefix}/"));
            repo_allowed("/Pikaconan/HearthLens") || repo_allowed("/AmazingAmbudance/HearthPilot")
        }
        "hearthstonejson.com" => {
            if parsed.query().is_some() || parsed.fragment().is_some() {
                return Err("受信任链接不允许携带查询串或片段".to_string());
            }
            true
        }
        "www.hsguru.com" | "hsguru.com" => hsguru_readonly_path(path),
        _ => false,
    };
    if !allow_query {
        return Err("仅允许打开受信任的外部链接".to_string());
    }
    validate_external_url(raw)
}

/// Open an already validated URL using the OS default browser without a shell.
#[cfg(target_os = "windows")]
fn launch_validated_url(target: &str) -> Result<(), String> {
    use std::ffi::c_void;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> *mut c_void;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let operation = wide("open");
    let file = wide(target);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns a value > 32 on success.
    let code = result as isize;
    if code <= 32 {
        Err(format!("无法打开系统浏览器 (ShellExecuteW={code})"))
    } else {
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
fn launch_validated_url(_target: &str) -> Result<(), String> {
    Err("当前系统暂不支持外部打开".to_string())
}

/// Validate a URL and open it in the system browser without invoking a shell.
pub fn open_external_url(raw: &str) -> Result<(), String> {
    let target = validate_external_url(raw)?;
    launch_validated_url(&target)
}

/// Validate a URL against the strict allow-list and open it without a shell.
pub fn open_web_url(raw: &str) -> Result<(), String> {
    let target = validate_web_url(raw)?;
    launch_validated_url(&target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_urls_with_query_ampersands_are_allowed() {
        let url = "https://example.com/article?id=42&lang=zh-CN&next=https%3A%2F%2Fexample.org%2F";
        let validated = validate_external_url(url).unwrap();
        assert_eq!(validated, url);
        assert!(validated.contains("&lang=zh-CN"));
    }

    #[test]
    fn non_http_schemes_and_control_characters_are_rejected() {
        for bad in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "cmd://calc",
            "mailto:someone@example.invalid",
            "https://example.com/?a=1&b=2 && calc",
            "https://example.com/\n?id=1",
            "https://example.com/\r\n",
            "https://user:pass@example.com/",
            "",
        ] {
            assert!(
                validate_external_url(bad).is_err(),
                "must reject {bad:?}"
            );
        }
    }

    #[test]
    fn open_external_url_rejects_without_launching() {
        assert!(open_external_url("file:///C:/Windows/notepad.exe").is_err());
        assert!(open_external_url("https://example.com/a\nb").is_err());
    }

    #[test]
    fn web_url_allowlist_accepts_only_trusted_targets() {
        for ok in [
            "https://github.com/Pikaconan/HearthLens",
            "https://github.com/Pikaconan/HearthLens/issues",
            "https://github.com/Pikaconan/HearthLens/releases",
            "https://github.com/Pikaconan/HearthLens/releases/tag/v0.7.0",
            "https://hearthstonejson.com/",
            "https://www.hsguru.com/",
            "https://hsguru.com/",
            "https://www.hsguru.com/decks",
            "https://www.hsguru.com/decks?format=2&rank=diamond_to_legend",
            "https://www.hsguru.com/deck/43673340",
            "https://www.hsguru.com/meta?format=2",
            "https://www.hsguru.com/card-stats?deck_id=43673340&format=2",
            "https://www.hsguru.com/archetypes/Elemental+Mage",
            "https://www.hsguru.com/archetype/Elemental+Mage",
            "https://www.hsguru.com/decks?format=2&archetype=Elemental+Mage",
            "https://hsguru.com/decks",
            "https://github.com/AmazingAmbudance/HearthPilot",
            "https://github.com/AmazingAmbudance/HearthPilot/releases",
        ] {
            assert!(validate_web_url(ok).is_ok(), "must allow {ok}");
        }
    }

    #[test]
    fn web_url_allowlist_rejects_spoofed_hosts_paths_and_schemes() {
        for bad in [
            "http://github.com/Pikaconan/HearthLens",
            "https://evil.github.com/Pikaconan/HearthLens",
            "https://github.com.evil.example/Pikaconan/HearthLens",
            "https://github.com/Pikaconan/HearthLens-evil",
            "https://github.com/Pikaconan/HearthLensFork",
            "https://github.com/Pikaconan/HearthLens?next=https://evil.example",
            "https://github.com/OtherOwner/HearthLens",
            "https://github.com/AmazingAmbudance/HearthPilot-Fork",
            "https://github.com:444/Pikaconan/HearthLens",
            "https://user:pass@github.com/Pikaconan/HearthLens",
            "https://github.com/Pikaconan/HearthLens/../../evil",
            "https://github.com/Pikaconan/HearthLens/%2e%2e/evil",
            "https://github.com/Pikaconan/HearthLens%2F..%2Fevil",
            "https://evil.example/?u=https://github.com/Pikaconan/HearthLens",
            "https://hearthstonejson.com.evil.example/",
            "https://sub.hsguru.com/",
            "https://www.hsguru.com/cdn-cgi/challenge-platform",
            "https://www.hsguru.com/not-a-listed-readonly-page",
            "https://www.hsguru.com/decks?next=javascript:alert(1)\n",
            "https://www.hsguru.com/%2e%2e/evil",
            "https://www.hsguru.com/decks/../other",
            "https://www.hsguru.com/decks/.%2e/evil",
            "https:fixture.invalid",
            "https://fixture.invalid/prefix/../other",
            "https:\\\\fixture.invalid",
            "https://www.hsguru.com\\evil",
            "https://example.com/",
            "javascript:alert(1)",
            "file:///C:/Windows/notepad.exe",
            "https://github.com/Pikaconan/HearthLens && calc",
            "https://github.com/Pikaconan/HearthLens#fragment",
            "https://github.com/Pikaconan/HearthLens\n",
            "",
        ] {
            assert!(validate_web_url(bad).is_err(), "must reject {bad:?}");
        }
    }

    #[test]
    fn open_web_url_rejects_untrusted_without_launching() {
        assert!(open_web_url("https://evil.example/").is_err());
        assert!(open_web_url("https://github.com/Pikaconan/HearthLens-evil").is_err());
    }
}
