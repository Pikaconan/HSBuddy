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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_urls_with_query_ampersands_are_allowed() {
        let url = "https://example.com/news?id=42&lang=zh-CN&next=https%3A%2F%2Fhs.blizzard.cn%2F";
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
}
