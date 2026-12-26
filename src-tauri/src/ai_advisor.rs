//! BYOK AI advisor (live in-game questions + post-match review) backed by any
//! OpenAI-compatible chat completions endpoint.
//!
//! Privacy invariants:
//! - The API key is never logged, echoed in errors, or included in prompts.
//! - All prompts/timelines describe sides only as 「我方」 / 「对手」; real
//!   Battle.net nicknames, local absolute paths and emails are never emitted.
//! - Everything here is read-only with respect to Hearthstone; requests are
//!   only sent on explicit user action (or explicit review generation).
use crate::game_state::ai_context::{
    class_zh, format_zh, AiLiveContext, CompactPlayed, CompactRoundState,
};
use crate::models::{
    AiAdvisorConnectionResult, AiAdvisorLiveResponse, AppSettings, MatchAiReview, MatchRecord,
    MatchTimelineRecord, MetaDeckItem, MetaDecksSnapshot, MetaTierSnapshot,
};
use crate::{app_log, app_data_root, AppState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

pub const MAX_EXTRA_PROMPT_CHARS: usize = 600;
pub const MAX_TIMELINE_BYTES: usize = 64 * 1024;
const LIVE_TIMEOUT_SECS: u64 = 35;
const REVIEW_TIMEOUT_SECS: u64 = 90;
const CONNECT_TIMEOUT_SECS: u64 = 15;

// ==================== URL validation ====================

pub fn is_loopback_base_url(normalized: &str) -> bool {
    let Some(rest) = normalized
        .split_once("://")
        .map(|(_, rest)| rest)
        .or(Some(normalized))
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority
            .find(']')
            .map(|i| authority[..=i].to_string())
            .unwrap_or_default()
    } else {
        authority
            .rsplit_once(':')
            .map(|(h, _)| h.to_string())
            .unwrap_or_else(|| authority.to_string())
    };
    let host_l = host.to_ascii_lowercase();
    host_l == "127.0.0.1" || host_l == "localhost"
}

fn ipv4_is_public(addr: std::net::Ipv4Addr) -> bool {
    let [a, b, c, _d] = addr.octets();
    if a == 0 || a == 10 || a == 127 || a >= 224 {
        return false;
    }
    if a == 100 && (64..=127).contains(&b) {
        return false; // CGNAT 100.64.0.0/10
    }
    if a == 169 && b == 254 {
        return false; // link-local
    }
    if a == 172 && (16..=31).contains(&b) {
        return false;
    }
    if a == 192 && b == 168 {
        return false;
    }
    if a == 192 && b == 0 && (c == 0 || c == 2) {
        return false; // protocol assignments / TEST-NET-1
    }
    if a == 198 && (b == 18 || b == 19) {
        return false; // benchmarking
    }
    if (a == 198 && b == 51 && c == 100) || (a == 203 && b == 0 && c == 113) {
        return false; // TEST-NET-2/3
    }
    if a == 192 && b == 88 && c == 99 {
        return false; // 6to4 relay anycast
    }
    true
}

fn ipv6_is_public(addr: std::net::Ipv6Addr) -> bool {
    if addr.is_loopback() || addr.is_unspecified() || addr.is_multicast() {
        return false;
    }
    let segs = addr.segments();
    if (segs[0] & 0xfe00) == 0xfc00 {
        return false; // ULA fc00::/7
    }
    if (segs[0] & 0xffc0) == 0xfe80 {
        return false; // link-local fe80::/10
    }
    if let Some(v4) = addr.to_ipv4_mapped() {
        if !ipv4_is_public(v4) {
            return false;
        }
    }
    true
}

/// Strict Base URL validation shared by the frontend rules:
/// - only `https://`, or `http://` for loopback hosts (`127.0.0.1` / `localhost` / `[::1]`)
/// - no userinfo, query string, fragment, whitespace/control chars, or `..` traversal
/// - valid non-empty host and optional numeric port
pub fn validate_ai_base_url(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| c.is_control()) {
        return Err("Base URL 不能包含空白或控制字符".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请填写模型服务 Base URL".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace()) {
        return Err("Base URL 不能包含空白或控制字符".to_string());
    }
    if trimmed.contains('?') {
        return Err("Base URL 不能包含查询参数（?）".to_string());
    }
    if trimmed.contains('#') {
        return Err("Base URL 不能包含片段（#）".to_string());
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err("Base URL 必须以 https:// 或本地 http:// 开头".to_string());
    };
    let scheme_l = scheme.to_ascii_lowercase();
    if scheme_l != "https" && scheme_l != "http" {
        return Err("Base URL 仅支持 https://（本地回环可用 http://）".to_string());
    }
    if rest.is_empty() {
        return Err("Base URL 缺少主机名".to_string());
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err("Base URL 缺少主机名".to_string());
    }
    if authority.contains('@') {
        return Err("Base URL 不允许包含用户凭据（user:pass@）".to_string());
    }
    if authority.contains('\\') {
        return Err("Base URL 主机格式无效".to_string());
    }
    let (host, port) = if authority.starts_with('[') {
        let Some(end) = authority.find(']') else {
            return Err("Base URL 主机格式无效".to_string());
        };
        let host = &authority[..=end];
        let port_part = &authority[end + 1..];
        if port_part.is_empty() {
            (host, None)
        } else if let Some(p) = port_part.strip_prefix(':') {
            (host, Some(p))
        } else {
            return Err("Base URL 端口格式无效".to_string());
        }
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if h.contains(':') {
            return Err("Base URL 主机格式无效".to_string());
        }
        (h, Some(p))
    } else {
        (authority, None)
    };
    if host.is_empty() {
        return Err("Base URL 缺少主机名".to_string());
    }
    if let Some(p) = port {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) || p.len() > 5 {
            return Err("Base URL 端口格式无效".to_string());
        }
        let pn: u32 = p
            .parse()
            .map_err(|_| "Base URL 端口格式无效".to_string())?;
        if pn == 0 || pn > 65535 {
            return Err("Base URL 端口超出范围".to_string());
        }
    }
    let host_l = host.to_ascii_lowercase();
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'))
    {
        return Err("Base URL 主机名包含非法字符".to_string());
    }
    if host_l.contains("..") || host_l.starts_with('.') || host_l.ends_with('.') || host_l.starts_with('-')
    {
        return Err("Base URL 主机名无效".to_string());
    }
    // SSRF guard: reject private/loopback/link-local/unspecified literals and
    // enforce the loopback-only http allowlist (127.0.0.1 / localhost only).
    let is_bracketed_v6 = host_l.starts_with('[') && host_l.ends_with(']');
    if is_bracketed_v6 {
        let inner = &host_l[1..host_l.len() - 1];
        let addr: std::net::Ipv6Addr = inner
            .parse()
            .map_err(|_| "Base URL 主机名无效".to_string())?;
        let segs = addr.segments();
        let ula = (segs[0] & 0xfe00) == 0xfc00;
        let link_local = (segs[0] & 0xffc0) == 0xfe80;
        let mapped_bad = addr
            .to_ipv4_mapped()
            .map(|v4| {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
            })
            .unwrap_or(false);
        if scheme_l == "http" {
            return Err("http:// 仅允许主机 127.0.0.1 或 localhost".to_string());
        }
        if addr.is_loopback() || addr.is_unspecified() || ula || link_local || mapped_bad {
            return Err("Base URL 不允许指向私网、回环、链路本地或未指定地址".to_string());
        }
    } else if host_l.chars().all(|c| c.is_ascii_digit() || c == '.') {
        let addr: std::net::Ipv4Addr = host_l
            .parse()
            .map_err(|_| "Base URL 主机名无效".to_string())?;
        let bad_v4 = addr.is_loopback()
            || addr.is_private()
            || addr.is_link_local()
            || addr.is_unspecified()
            || addr.is_broadcast()
            || addr.is_multicast()
            || addr.octets()[0] == 0;
        if scheme_l == "http" {
            if host_l != "127.0.0.1" {
                return Err("http:// 仅允许主机 127.0.0.1 或 localhost".to_string());
            }
        } else if bad_v4 {
            return Err("Base URL 不允许指向私网、回环、链路本地或未指定地址".to_string());
        }
    } else if scheme_l == "http" {
        if host_l != "localhost" {
            return Err("http:// 仅允许主机 127.0.0.1 或 localhost".to_string());
        }
    } else if host_l == "localhost" {
        return Err("https:// 不允许指向 localhost，请使用公网域名或允许的 https 服务".to_string());
    }
    if path.contains("..") {
        return Err("Base URL 路径不允许包含路径穿越（..）".to_string());
    }
    let path_lower = path.to_ascii_lowercase();
    if path_lower.contains("%2e") || path_lower.contains("%2f") || path_lower.contains("%5c") {
        return Err("Base URL 路径不允许包含编码后的路径穿越或反斜杠".to_string());
    }
    if path.contains('\\') {
        return Err("Base URL 路径包含非法字符".to_string());
    }
    if path.split('/').any(|seg| seg == "." || seg == "..") {
        return Err("Base URL 路径不允许包含 . 或 .. 段".to_string());
    }
    if path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Base URL 路径包含空白或控制字符".to_string());
    }
    let mut normalized_path = path.trim_end_matches('/').to_string();
    if normalized_path == "/" {
        normalized_path.clear();
    }
    if !normalized_path.is_empty() && !normalized_path.starts_with('/') {
        return Err("Base URL 路径格式无效".to_string());
    }
    let authority_norm = match port {
        Some(p) => format!("{}:{}", host_l, p),
        None => host_l.clone(),
    };
    let candidate = format!("{scheme_l}://{authority_norm}{normalized_path}");
    // Re-parse with the same WHATWG URL parser used for actual requests so
    // obfuscated IPv4 forms (0x7f000001, 2130706433, 127.1, 0177.0.0.1) cannot
    // sneak past the string checks and resolve to loopback/private targets.
    let parsed = reqwest::Url::parse(&candidate)
        .map_err(|_| "Base URL 格式无效".to_string())?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("Base URL 不允许包含凭据、查询参数或片段".to_string());
    }
    let canonical_host = parsed
        .host_str()
        .ok_or_else(|| "Base URL 缺少主机名".to_string())?
        .to_ascii_lowercase();
    let bare_host = canonical_host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if let Ok(v4) = bare_host.parse::<std::net::Ipv4Addr>() {
        if scheme_l == "http" {
            if v4 != std::net::Ipv4Addr::LOCALHOST || host_l != "127.0.0.1" {
                return Err("http:// 仅允许主机 127.0.0.1 或 localhost".to_string());
            }
        } else if !ipv4_is_public(v4) {
            return Err("Base URL 不允许指向私网、回环、链路本地或保留地址".to_string());
        }
    } else if let Ok(v6) = bare_host.parse::<std::net::Ipv6Addr>() {
        if scheme_l == "http" {
            return Err("http:// 仅允许主机 127.0.0.1 或 localhost".to_string());
        }
        if !ipv6_is_public(v6) {
            return Err("Base URL 不允许指向私网、回环、链路本地或未指定地址".to_string());
        }
    } else if scheme_l == "http" {
        if bare_host != "localhost" || host_l != "localhost" {
            return Err("http:// 仅允许主机 127.0.0.1 或 localhost".to_string());
        }
    } else {
        let domain = bare_host.trim_end_matches('.');
        if domain == "localhost"
            || domain.ends_with(".localhost")
            || domain.ends_with(".local")
            || domain.ends_with(".internal")
            || domain.ends_with(".home.arpa")
            || !domain.contains('.')
        {
            return Err("Base URL 不允许指向本地或非公网域名".to_string());
        }
    }
    let mut out = parsed.as_str().trim_end_matches('/').to_string();
    if out.is_empty() {
        out = candidate;
    }
    Ok(out)
}

/// Build the canonical chat-completions endpoint URL from a validated base URL.
fn chat_completions_url(base_url: &str) -> Result<reqwest::Url, String> {
    let mut url = reqwest::Url::parse(base_url)
        .map_err(|_| "Base URL 格式无效".to_string())?;
    let next_path = format!("{}/chat/completions", url.path().trim_end_matches('/'));
    url.set_path(&next_path);
    Ok(url)
}

// ==================== Secret redaction ====================

pub fn redact_secret(input: &str, secret: &str) -> String {
    let mut out = input.to_string();
    let key = secret.trim();
    if !key.is_empty() {
        out = out.replace(key, "[redacted]");
    }
    static AUTH: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)authorization\s*[:=]\s*bearer\s+\S+").unwrap()
    });
    static BEARER: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)\bbearer\s+[A-Za-z0-9._\-]{6,}").unwrap()
    });
    static SK: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"\bsk-[A-Za-z0-9_\-]{6,}\b").unwrap()
    });
    out = AUTH.replace_all(&out, "Authorization: [redacted]").into_owned();
    out = BEARER.replace_all(&out, "Bearer [redacted]").into_owned();
    out = SK.replace_all(&out, "[redacted]").into_owned();
    out
}

/// Sanitize any free-form text before it leaves the machine (cloud Prompt) or
/// returns to the UI: masks BattleTags, emails, local absolute paths and secrets.
pub fn sanitize_outbound_text(input: &str, api_key: &str) -> String {
    let mut out = redact_secret(input, api_key);
    static EMAIL: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)+").unwrap()
    });
    static BATTLETAG: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        // Native Unicode letters/numbers cover ASCII, CJK, Hangul, Kana, Cyrillic, etc.
        regex::Regex::new(r"[\p{L}\p{N}_.\-]{2,32}#\d{3,8}").unwrap()
    });
    static WINPATH: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        // Drive-letter paths with either slash direction, allowed spaces, and
        // NO \b boundary (so Chinese text directly before C:\ still matches).
        regex::Regex::new(
            r#"(?i)(^|[^A-Za-z0-9_])([A-Za-z]:[\\/][^\r\n"'<>|;，。；！？）】》]+)"#,
        )
        .unwrap()
    });
    static UNCPATH: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(
            r#"(?i)(^|[^A-Za-z0-9_\\])(\\\\[^\r\n"'<>|;，。；！？）】》]+)"#,
        )
        .unwrap()
    });
    static UNIXPATH: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(
            r#"(?i)(^|[^A-Za-z0-9_])((?:/(?:Users|home|root|tmp|var|etc|opt|mnt|Volumes|Library|Applications|System|private)/|~/)[^\r\n"'<>|;，。；！？）】》]+)"#,
        )
        .unwrap()
    });
    static KEYVAL: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r#"(?i)\b(api[_-]?key|token|authorization|secret)\s*[:=]\s*[^\s"',;]+"#)
            .unwrap()
    });
    out = EMAIL.replace_all(&out, "[邮箱已隐藏]").into_owned();
    out = BATTLETAG.replace_all(&out, "[玩家昵称已隐藏]").into_owned();
    out = WINPATH
        .replace_all(&out, "${1}[本地路径已隐藏]")
        .into_owned();
    out = UNCPATH
        .replace_all(&out, "${1}[本地路径已隐藏]")
        .into_owned();
    out = UNIXPATH
        .replace_all(&out, "${1}[本地路径已隐藏]")
        .into_owned();
    out = KEYVAL.replace_all(&out, "$1: [已隐藏]").into_owned();
    redact_secret(&out, api_key)
}

pub fn truncate_extra_prompt(raw: &str) -> String {
    raw.chars().take(MAX_EXTRA_PROMPT_CHARS).collect()
}

// ==================== HTTP / OpenAI helpers ====================

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", redact_secret(&e.to_string(), "")))
}

fn apply_auth(
    builder: reqwest::RequestBuilder,
    base_url: &str,
    api_key: &str,
) -> reqwest::RequestBuilder {
    let key = api_key.trim();
    if !key.is_empty() {
        builder.bearer_auth(key)
    } else if is_loopback_base_url(base_url) {
        builder
    } else {
        builder
    }
}

fn check_config(
    base_url_raw: &str,
    api_key: &str,
    model: &str,
    require_model: bool,
) -> Result<(String, String), String> {
    let normalized = validate_ai_base_url(base_url_raw)?;
    if !is_loopback_base_url(&normalized) && api_key.trim().is_empty() {
        return Err("请先填写 API Key（本地 Ollama 可留空）".to_string());
    }
    let model = model.trim();
    if require_model && model.is_empty() {
        return Err("请先填写模型名称".to_string());
    }
    Ok((normalized, model.to_string()))
}

fn classify_status_error(status: u16) -> String {
    // Fixed, locally-authored messages only: NEVER echo upstream response bodies.
    match status {
        300..=399 => "目标接口发生重定向，已拦截以防凭据泄露".to_string(),
        400 => "请求被模型服务拒绝（400），请检查模型名称与 Base URL".to_string(),
        401 => "API Key 无效或未授权（401），请检查 API Key".to_string(),
        403 => "无权访问该模型或接口（403），请检查 API Key 权限与模型名".to_string(),
        404 => "模型或接口路径不存在（404），请检查 Base URL 与模型名称".to_string(),
        429 => "请求过于频繁或额度不足（429），请稍后重试".to_string(),
        500..=599 => format!("模型服务暂时不可用（{status}），请稍后重试"),
        _ => format!("模型服务返回异常状态（{status}）"),
    }
}

fn network_error_message(err: &reqwest::Error, api_key: &str) -> String {
    let message = if err.is_timeout() {
        "请求超时，请检查网络连接或稍后重试".to_string()
    } else if err.is_connect() {
        "连接失败，请检查 Base URL 与网络连接".to_string()
    } else if err.is_decode() {
        "模型响应解析失败，请确认接口兼容 OpenAI Chat Completions".to_string()
    } else {
        redact_secret(&format!("请求失败：{err}"), api_key)
    };
    redact_secret(&message, api_key)
}

async fn read_text_sanitized(resp: reqwest::Response, api_key: &str) -> Result<String, String> {
    resp.text()
        .await
        .map_err(|e| redact_secret(&network_error_message(&e, api_key), api_key))
}

// ==================== Chat completion response parsing ====================

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatCompletionOutput {
    pub content: String,
    pub model: Option<String>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
}

fn extract_content_from_value(content: &serde_json::Value) -> Option<String> {
    match content {
        serde_json::Value::String(s) => {
            if s.trim().is_empty() {
                None
            } else {
                Some(s.clone())
            }
        }
        serde_json::Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part
                    .get("text")
                    .and_then(|v| v.as_str())
                    .or_else(|| part.get("content").and_then(|v| v.as_str()))
                {
                    out.push_str(text);
                }
            }
            if out.trim().is_empty() {
                None
            } else {
                Some(out)
            }
        }
        _ => None,
    }
}

fn extract_json_object(text: &str) -> Option<serde_json::Value> {
    let trimmed = text.trim();
    let candidate = if trimmed.starts_with("```") {
        let after_fence = trimmed
            .strip_prefix("```json")
            .or_else(|| trimmed.strip_prefix("```JSON"))
            .or_else(|| trimmed.strip_prefix("```"))
            .unwrap_or(trimmed);
        let body = after_fence.trim();
        match body.rfind("```") {
            Some(idx) => &body[..idx],
            None => body,
        }
        .trim()
    } else {
        trimmed
    };
    if !candidate.starts_with('{') {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(candidate).ok()
}

fn string_or_join(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::trim))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("；"),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn list_from_value(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::Array(items) => items
            .iter()
            .map(|v| match v {
                serde_json::Value::String(s) => s.trim().trim_start_matches('-').trim().to_string(),
                _ => string_or_join(v),
            })
            .filter(|s| !s.is_empty())
            .collect(),
        serde_json::Value::String(s) => s
            .lines()
            .map(|l| {
                l.trim()
                    .trim_start_matches('-')
                    .trim_start_matches('•')
                    .trim_start_matches('*')
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn normalize_assistant_content(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(value) = extract_json_object(trimmed) {
        let core = value
            .get("core_advice")
            .or_else(|| value.get("coreAdvice"))
            .or_else(|| value.get("core"))
            .or_else(|| value.get("核心建议"))
            .map(string_or_join)
            .unwrap_or_default();
        let steps = value
            .get("steps")
            .or_else(|| value.get("recommended_steps"))
            .or_else(|| value.get("recommendedSteps"))
            .or_else(|| value.get("推荐步骤"))
            .map(list_from_value)
            .unwrap_or_default();
        let cautions = value
            .get("cautions")
            .or_else(|| value.get("notes"))
            .or_else(|| value.get("warnings"))
            .or_else(|| value.get("注意事项"))
            .map(list_from_value)
            .unwrap_or_default();
        if !core.is_empty() || !steps.is_empty() || !cautions.is_empty() {
            let mut out = String::new();
            if !core.is_empty() {
                out.push_str("### 核心建议\n");
                out.push_str(&core);
                out.push_str("\n\n");
            }
            if !steps.is_empty() {
                out.push_str("### 推荐步骤\n");
                for (idx, step) in steps.iter().enumerate() {
                    out.push_str(&format!("{}. {}\n", idx + 1, step));
                }
                out.push('\n');
            }
            if !cautions.is_empty() {
                out.push_str("### 注意事项\n");
                for caution in &cautions {
                    out.push_str(&format!("- {}\n", caution));
                }
            }
            return out.trim().to_string();
        }
    }
    trimmed.to_string()
}

/// Robustly parse an OpenAI-compatible Chat Completions JSON body.
/// Handles `message.content`, reasoning fallback, fenced JSON and plain text.
pub fn parse_chat_completion(raw: &str, fallback_model: &str) -> Result<ChatCompletionOutput, String> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| "模型响应不是合法 JSON，请确认接口兼容 OpenAI Chat Completions".to_string())?;
    if let Some(err) = value.get("error") {
        let non_empty = match err {
            serde_json::Value::Null => false,
            serde_json::Value::String(text) => !text.trim().is_empty(),
            serde_json::Value::Object(map) => !map.is_empty(),
            serde_json::Value::Array(items) => !items.is_empty(),
            _ => true,
        };
        if non_empty {
            return Err("服务端返回错误（OpenAI 兼容接口 error 字段）".to_string());
        }
    }
    let choices = value
        .get("choices")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "模型响应缺少 choices 字段".to_string())?;
    let first = choices
        .first()
        .ok_or_else(|| "模型响应 choices 为空".to_string())?;
    let message = first.get("message");
    let content = message
        .and_then(|m| m.get("content"))
        .and_then(extract_content_from_value)
        .or_else(|| {
            message
                .and_then(|m| m.get("reasoning_content"))
                .and_then(extract_content_from_value)
        })
        .or_else(|| first.get("text").and_then(extract_content_from_value))
        .ok_or_else(|| "模型未返回有效内容".to_string())?;
    let content = normalize_assistant_content(&content);
    if content.trim().is_empty() {
        return Err("模型未返回有效内容".to_string());
    }
    let model = value
        .get("model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if fallback_model.trim().is_empty() {
                None
            } else {
                Some(fallback_model.trim().to_string())
            }
        });
    let usage = value.get("usage");
    let prompt_tokens = usage
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(|v| v.as_i64());
    let completion_tokens = usage
        .and_then(|u| u.get("completion_tokens"))
        .and_then(|v| v.as_i64());
    Ok(ChatCompletionOutput {
        content,
        model,
        prompt_tokens,
        completion_tokens,
    })
}

// ==================== Prompts ====================

fn render_side_block(label: &str, side: &crate::game_state::ai_context::AiSideSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "【{}】职业：{}（{}）；英雄：{}；生命 {}/{}；护甲 {}；法力可用 {}（总水晶 {}，本回合过载锁定 {}，下回合过载 {}）；英雄技能：{}；武器：{}\n",
        label,
        side.class_zh,
        side.class_code,
        side.hero,
        side.health,
        side.max_health,
        side.armor,
        side.mana,
        side.max_mana,
        side.overload,
        side.overload_owed,
        side.hero_power,
        side.weapon
    ));
    out.push_str(&format!(
        "  手牌 {} 张，牌库 {} 张\n",
        side.hand_count, side.deck_count
    ));
    if side.board.is_empty() {
        out.push_str("  场面：无\n");
    } else {
        out.push_str("  场面（从左到右）：\n");
        for unit in &side.board {
            let status = if unit.statuses.is_empty() {
                String::new()
            } else {
                format!(" [{}]", unit.statuses.join("/"))
            };
            if unit.effect.is_empty() {
                out.push_str(&format!("    - {} {}{}\n", unit.name, unit.stats, status));
            } else {
                out.push_str(&format!(
                    "    - {} {}{}；效果：{}\n",
                    unit.name, unit.stats, status, unit.effect
                ));
            }
        }
    }
    out
}

pub fn render_live_prompt(
    ctx: &AiLiveContext,
    extra_prompt: &str,
    meta_prior: Option<&str>,
) -> String {
    let ask_phase = if ctx.phase == "MULLIGAN" {
        "当前处于换牌阶段，请优先给出留牌/换牌建议，并说明理由与后续 1-2 回合计划。"
    } else {
        "当前处于正式对局，请给出本回合最优打法与后续节奏规划。"
    };
    let mut prompt = String::new();
    prompt.push_str("你是 HearthLens 的炉石传说对战军师。请基于下面脱敏后的战况信息，给出简洁、可执行的中文建议。\n");
    prompt.push_str("严格输出以下 Markdown 结构（即使信息不足也必须给出可执行建议，不要提及或猜测任何玩家昵称）：\n");
    prompt.push_str("### 核心建议\n（一到两句最关键结论）\n### 推荐步骤\n1. ...\n2. ...\n### 注意事项\n- ...（防解/风险提醒）\n\n");
    prompt.push_str("=== 战况信息 ===\n");
    prompt.push_str(&format!(
        "模式：{}；阶段：{}；当前回合：第 {} 回合；先后手：{}；当前行动方：{}；我方换牌完成：{}\n",
        ctx.format_label,
        ctx.phase_label,
        ctx.turn.max(1),
        if ctx.went_first { "先手" } else { "后手" },
        if ctx.is_player_turn { "我方" } else { "对手" },
        if ctx.local_mulligan_done { "是" } else { "否" }
    ));
    prompt.push_str(&format!("{}\n", ask_phase));
    prompt.push_str(&render_side_block("我方", &ctx.player));
    prompt.push_str(&render_side_block("对手", &ctx.opponent));

    prompt.push_str(&format!("【我方手牌】共 {} 张：\n", ctx.player_hand.len()));
    if ctx.player_hand.is_empty() {
        prompt.push_str("  （无）\n");
    } else {
        for card in &ctx.player_hand {
            let stats = if card.stats.is_empty() {
                String::new()
            } else {
                format!(" {}", card.stats)
            };
            if card.text.is_empty() {
                prompt.push_str(&format!("  - {}（{}费{}）\n", card.name, card.cost, stats));
            } else {
                prompt.push_str(&format!(
                    "  - {}（{}费{}）：{}\n",
                    card.name, card.cost, stats, card.text
                ));
            }
        }
    }

    prompt.push_str(&format!(
        "【已知敌方手牌】共 {} 张（牌库剩余 {} 张）：\n",
        ctx.opponent_hand.len(),
        ctx.opponent.deck_count
    ));
    if ctx.opponent_hand.is_empty() {
        prompt.push_str("  （无手牌信息）\n");
    } else {
        for (idx, card) in ctx.opponent_hand.iter().enumerate() {
            let origin = match card.origin.as_str() {
                "COIN" => "幸运币",
                "GENERATED" => "衍生",
                "MULLIGAN" => "起手保留",
                "BOUNCED" => "回手",
                "COPIED" => "复制",
                _ => "抽取",
            };
            prompt.push_str(&format!(
                "  {}. {}（{}，第 {} 回合入手）\n",
                idx + 1,
                card.summary,
                origin,
                card.turn_acquired
            ));
        }
    }

    prompt.push_str(&format!(
        "【对手已打出关键牌】{}；【我方已打出】{}\n",
        if ctx.opponent_played.is_empty() {
            "（无）".to_string()
        } else {
            ctx.opponent_played.join("、")
        },
        if ctx.player_played.is_empty() {
            "（无）".to_string()
        } else {
            ctx.player_played.join("、")
        }
    ));
    let deck_preview: Vec<String> = ctx.player_deck_summary.iter().take(24).cloned().collect();
    prompt.push_str(&format!(
        "【我方剩余牌库摘要】剩余 {} 张：{}\n",
        ctx.player.deck_count,
        if deck_preview.is_empty() {
            "（未知）".to_string()
        } else {
            deck_preview.join("、")
        }
    ));
    if !ctx.active_secrets.is_empty() {
        prompt.push_str(&format!(
            "【场上活跃奥秘候选】{}\n",
            ctx.active_secrets.join("；")
        ));
    }
    if !ctx.discover_pool.is_empty() {
        prompt.push_str(&format!("【当前待抉择发现池】{}\n", ctx.discover_pool.join("；")));
    }
    if let Some(meta) = meta_prior {
        if !meta.trim().is_empty() {
            prompt.push_str(&format!("【本地缓存的对手职业环境先验】\n{}\n", meta.trim()));
        }
    }
    let extra = sanitize_outbound_text(&truncate_extra_prompt(extra_prompt.trim()), "");
    if !extra.is_empty() {
        prompt.push_str(&format!("【用户自定义补充指令】{}\n", extra));
    }
    prompt.push_str("\n请开始作答：");
    sanitize_outbound_text(&prompt, "")
}

pub fn render_review_prompt(
    match_summary: &crate::models::ReviewableMatchItem,
    timeline_json: &str,
    extra_prompt: &str,
) -> String {
    let mut prompt = String::new();
    prompt.push_str("你是 HearthLens 的炉石传说战后复盘教练。请根据下面脱敏后的整局回合时间轴与结果，产出一份深度、具体、可执行的中文复盘报告。\n");
    prompt.push_str("严格输出以下 Markdown 结构（一级/二级标题与列表清晰，不要提及或猜测任何玩家昵称）：\n");
    prompt.push_str("## 本局总评\n## 关键转折回合\n## 留牌与资源评估\n## 潜在伏笔或错斩检查\n## 下次对阵改进建议\n\n");
    prompt.push_str("=== 对局概要 ===\n");
    prompt.push_str(&format!(
        "模式：{}；结果：{}；我方职业：{}；对手职业：{}；回合数：{}；先后手：{}\n",
        format_zh(&match_summary.game_format),
        match match_summary.result.as_str() {
            "WIN" => "胜利",
            "LOSS" => "失败",
            "TIE" => "平局",
            other => other,
        },
        class_zh(&match_summary.player_class),
        class_zh(&match_summary.opponent_class),
        match_summary.turns,
        if match_summary.went_first { "先手" } else { "后手" }
    ));
    // NOTE: user-defined deck_name is deliberately never sent to the model.
    prompt.push_str("=== 脱敏回合时间轴（JSON） ===\n");
    prompt.push_str(timeline_json);
    prompt.push_str("\n\n");
    let extra = sanitize_outbound_text(&truncate_extra_prompt(extra_prompt.trim()), "");
    if !extra.is_empty() {
        prompt.push_str(&format!("【用户自定义补充指令】{}\n\n", extra));
    }
    prompt.push_str("请开始输出复盘报告：");
    sanitize_outbound_text(&prompt, "")
}

// ==================== Meta prior (cache only, no network) ====================

fn format_code_for_meta(game_format: &str) -> u32 {
    if game_format.trim().eq_ignore_ascii_case("WILD") {
        1
    } else {
        2
    }
}

fn deck_core_cards(deck: &MetaDeckItem) -> String {
    let mut cards: Vec<&crate::models::ResolvedDeckCard> = deck.cards.iter().collect();
    cards.sort_by(|a, b| b.cost.cmp(&a.cost).then_with(|| a.name.cmp(&b.name)));
    let names: Vec<String> = cards
        .iter()
        .take(3)
        .map(|c| c.name.clone())
        .filter(|n| !n.is_empty())
        .collect();
    names.join("、")
}

fn meta_prior_from_memory(
    decks: &MetaDecksSnapshot,
    tiers: &MetaTierSnapshot,
    format_code: u32,
    opponent_class: &str,
) -> Option<String> {
    let cls = opponent_class.trim().to_ascii_uppercase();
    let mut matched_decks: Vec<&MetaDeckItem> = decks
        .decks
        .iter()
        .filter(|d| d.format == format_code && d.hero_class.eq_ignore_ascii_case(&cls))
        .collect();
    matched_decks.sort_by(|a, b| {
        b.winrate
            .unwrap_or(0.0)
            .partial_cmp(&a.winrate.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.games.unwrap_or(0).cmp(&a.games.unwrap_or(0)))
    });
    let mut seen = std::collections::HashSet::new();
    let mut lines: Vec<String> = Vec::new();
    for deck in matched_decks {
        let label = if !deck.name_zh.trim().is_empty() {
            deck.name_zh.trim().to_string()
        } else if !deck.raw_name.trim().is_empty() {
            deck.raw_name.trim().to_string()
        } else {
            continue;
        };
        if !seen.insert(label.to_lowercase()) {
            continue;
        }
        let mut line = format!("{}. {}", lines.len() + 1, label);
        if let Some(wr) = deck.winrate {
            line.push_str(&format!("（胜率 {:.1}%", wr));
            if let Some(games) = deck.games {
                line.push_str(&format!("，样本 {} 场", games));
            }
            line.push('）');
        }
        let core = deck_core_cards(deck);
        if !core.is_empty() {
            line.push_str(&format!("，核心卡：{}", core));
        }
        lines.push(line);
        if lines.len() >= 3 {
            break;
        }
    }
    if lines.is_empty() && !tiers.archetypes.is_empty() {
        let mut arch: Vec<&crate::models::MetaArchetypeItem> = tiers
            .archetypes
            .iter()
            .filter(|a| a.format == format_code && a.hero_class.eq_ignore_ascii_case(&cls))
            .collect();
        arch.sort_by(|a, b| {
            b.popularity
                .unwrap_or(0.0)
                .partial_cmp(&a.popularity.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    b.winrate
                        .unwrap_or(0.0)
                        .partial_cmp(&a.winrate.unwrap_or(0.0))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        let mut seen = std::collections::HashSet::new();
        for item in arch {
            let label = if !item.name_zh.trim().is_empty() {
                item.name_zh.trim().to_string()
            } else {
                item.raw_name.trim().to_string()
            };
            if label.is_empty() || !seen.insert(label.to_lowercase()) {
                continue;
            }
            let mut line = format!("{}. {}（{}", lines.len() + 1, label, item.tier);
            if let Some(wr) = item.winrate {
                line.push_str(&format!("，胜率 {:.1}%", wr));
            }
            line.push('）');
            lines.push(line);
            if lines.len() >= 3 {
                break;
            }
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(format!(
            "对手职业 {} 主流形态（本地缓存，仅供参考）：\n{}",
            class_zh(&cls),
            lines.join("\n")
        ))
    }
}

fn meta_cloud_root(app: &AppHandle) -> PathBuf {
    app_data_root(app).join("cache").join("meta_cloud")
}

fn find_cached_slice(app: &AppHandle, keys: &[&str]) -> Option<serde_json::Value> {
    let root = meta_cloud_root(app);
    let entries = std::fs::read_dir(&root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    // Prefer the most recently modified cache directory (latest fetched source).
    dirs.sort_by_key(|dir| {
        keys.iter()
            .filter_map(|key| std::fs::metadata(dir.join(format!("{key}.meta.json"))).ok())
            .filter_map(|m| m.modified().ok())
            .max()
    });
    dirs.reverse();
    for dir in dirs {
        for key in keys {
            let path = dir.join(format!("{key}.json"));
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
                    return Some(value);
                }
            }
        }
    }
    None
}

fn meta_prior_from_disk_cache(
    app: &AppHandle,
    format_code: u32,
    opponent_class: &str,
) -> Option<String> {
    let cls = opponent_class.trim().to_ascii_uppercase();
    let deck_keys: Vec<&str> = if format_code == 1 {
        vec!["wild_d5l_3d_decks"]
    } else {
        vec!["standard_d5l_3d_decks", "standard_top1k_3d_decks"]
    };
    let meta_keys: Vec<&str> = if format_code == 1 {
        vec!["wild_d5l_3d_meta"]
    } else {
        vec!["standard_d5l_3d_meta", "standard_top1k_3d_meta"]
    };
    if let Some(payload) = find_cached_slice(app, &deck_keys) {
        let actual_fmt = payload
            .get("format")
            .and_then(|v| v.as_u64())
            .unwrap_or(format_code as u64);
        if actual_fmt == format_code as u64 {
            let items = payload
                .get("items")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut decks: Vec<(String, Option<f64>, Option<u32>, String)> = Vec::new();
            for item in items {
                let hero = item
                    .get("heroClass")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                if !hero.is_empty() && hero != cls {
                    continue;
                }
                let raw_name = item
                    .get("rawName")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("");
                if raw_name.is_empty() {
                    continue;
                }
                let winrate = item.get("winrate").and_then(|v| v.as_f64());
                let games = item
                    .get("games")
                    .and_then(|v| v.as_u64())
                    .map(|g| g as u32);
                let deck_code = item
                    .get("deckCode")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                decks.push((raw_name.to_string(), winrate, games, deck_code));
            }
            decks.sort_by(|a, b| {
                b.1.unwrap_or(0.0)
                    .partial_cmp(&a.1.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.2.unwrap_or(0).cmp(&a.2.unwrap_or(0)))
            });
            let catalog = std::fs::read_to_string(
                app_data_root(app)
                    .join("cache")
                    .join("meta_decks_catalog.json"),
            )
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<MetaDeckItem>>(&raw).ok())
            .unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
            let mut lines: Vec<String> = Vec::new();
            for (name, winrate, games, code) in decks {
                if !seen.insert(name.to_lowercase()) {
                    continue;
                }
                let mut line = format!("{}. {}", lines.len() + 1, name);
                if let Some(wr) = winrate {
                    line.push_str(&format!("（胜率 {:.1}%", wr));
                    if let Some(g) = games {
                        line.push_str(&format!("，样本 {} 场", g));
                    }
                    line.push('）');
                }
                if let Some(deck) = catalog.iter().find(|d| d.deck_code == code) {
                    let core = deck_core_cards(deck);
                    if !core.is_empty() {
                        line.push_str(&format!("，核心卡：{}", core));
                    }
                }
                lines.push(line);
                if lines.len() >= 3 {
                    break;
                }
            }
            if !lines.is_empty() {
                return Some(format!(
                    "对手职业 {} 主流形态（本地缓存，仅供参考）：\n{}",
                    class_zh(&cls),
                    lines.join("\n")
                ));
            }
        }
    }
    // Fall back to cached meta tier slice.
    if let Some(payload) = find_cached_slice(app, &meta_keys) {
        let items = payload
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut arch: Vec<(String, String, Option<f64>, Option<f64>)> = Vec::new();
        for item in items {
            let hero = item
                .get("heroClass")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            if !hero.is_empty() && hero != cls {
                continue;
            }
            let raw_name = item
                .get("rawName")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("");
            if raw_name.is_empty() {
                continue;
            }
            arch.push((
                raw_name.to_string(),
                item.get("tier")
                    .and_then(|v| v.as_str())
                    .unwrap_or("T?")
                    .to_string(),
                item.get("popularity").and_then(|v| v.as_f64()),
                item.get("winrate").and_then(|v| v.as_f64()),
            ));
        }
        arch.sort_by(|a, b| {
            b.2.unwrap_or(0.0)
                .partial_cmp(&a.2.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    b.3.unwrap_or(0.0)
                        .partial_cmp(&a.3.unwrap_or(0.0))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        let mut seen = std::collections::HashSet::new();
        let mut lines: Vec<String> = Vec::new();
        for (name, tier, _pop, winrate) in arch {
            if !seen.insert(name.to_lowercase()) {
                continue;
            }
            let mut line = format!("{}. {}（{}", lines.len() + 1, name, tier);
            if let Some(wr) = winrate {
                line.push_str(&format!("，胜率 {:.1}%", wr));
            }
            line.push('）');
            lines.push(line);
            if lines.len() >= 3 {
                break;
            }
        }
        if !lines.is_empty() {
            return Some(format!(
                "对手职业 {} 主流形态（本地缓存，仅供参考）：\n{}",
                class_zh(&cls),
                lines.join("\n")
            ));
        }
    }
    None
}

pub fn build_meta_prior(
    app: &AppHandle,
    state: &AppState,
    game_format: &str,
    opponent_class: &str,
) -> Option<String> {
    let format_code = format_code_for_meta(game_format);
    let cls = opponent_class.trim();
    if cls.is_empty() || cls.eq_ignore_ascii_case("NEUTRAL") {
        // Still allow tier fallback when class is unknown? Skip to avoid noise.
        return None;
    }
    let from_mem = {
        let decks = state.meta_decks.lock().ok()?.clone();
        let tiers = state.meta_tiers.lock().ok()?.clone();
        meta_prior_from_memory(&decks, &tiers, format_code, cls)
    };
    if from_mem.is_some() {
        return from_mem;
    }
    meta_prior_from_disk_cache(app, format_code, cls)
}

// ==================== Timeline collector ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRound {
    pub turn: i32,
    pub snapshot: CompactRoundState,
    #[serde(default)]
    pub plays_since_previous: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchTimelineDoc {
    pub format: String,
    pub player_class: String,
    pub opponent_class: String,
    pub went_first: bool,
    #[serde(default)]
    pub mulligan_summary: String,
    #[serde(default)]
    pub rounds: Vec<TimelineRound>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub total_turns: i32,
    #[serde(default)]
    pub duration_sec: i32,
    #[serde(default)]
    pub truncated: bool,
}

fn counts_from_played(list: &[String]) -> HashMap<String, i32> {
    let mut map = HashMap::new();
    for item in list {
        if let Some((name, count)) = item.rsplit_once(" x") {
            if let Ok(n) = count.parse::<i32>() {
                *map.entry(name.to_string()).or_insert(0) += n;
                continue;
            }
        }
        *map.entry(item.clone()).or_insert(0) += 1;
    }
    map
}

fn diff_counts(prev: &HashMap<String, i32>, next: &HashMap<String, i32>) -> Vec<String> {
    let mut entries: Vec<(String, i32)> = Vec::new();
    for (name, count) in next {
        let delta = count - prev.get(name).copied().unwrap_or(0);
        if delta > 0 {
            entries.push((name.clone(), delta));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
        .into_iter()
        .map(|(name, n)| if n > 1 { format!("{} x{}", name, n) } else { name })
        .collect()
}

/// Multiset diff between the opening hand and the post-mulligan hand.
/// Returns `(kept, replaced, added)` preserving original card order.
pub fn compute_mulligan_diff(
    opening: &[String],
    kept: &[String],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut opening_counts: HashMap<&str, i32> = HashMap::new();
    let mut kept_counts: HashMap<&str, i32> = HashMap::new();
    for name in opening {
        *opening_counts.entry(name.as_str()).or_insert(0) += 1;
    }
    for name in kept {
        *kept_counts.entry(name.as_str()).or_insert(0) += 1;
    }
    let mut common: HashMap<&str, i32> = HashMap::new();
    for (name, open_n) in &opening_counts {
        let shared = (*open_n).min(kept_counts.get(name).copied().unwrap_or(0));
        common.insert(name, shared);
    }
    let kept_common: Vec<String> = {
        let mut remaining = common.clone();
        let mut out = Vec::new();
        for name in opening {
            if let Some(slot) = remaining.get_mut(name.as_str()) {
                if *slot > 0 {
                    *slot -= 1;
                    out.push(name.clone());
                }
            }
        }
        out
    };
    let replaced: Vec<String> = {
        let mut remaining = common.clone();
        let mut out = Vec::new();
        for name in opening {
            if let Some(slot) = remaining.get_mut(name.as_str()) {
                if *slot > 0 {
                    *slot -= 1;
                } else {
                    out.push(name.clone());
                }
            } else {
                out.push(name.clone());
            }
        }
        out
    };
    let added: Vec<String> = {
        let mut remaining = common;
        let mut out = Vec::new();
        for name in kept {
            if let Some(slot) = remaining.get_mut(name.as_str()) {
                if *slot > 0 {
                    *slot -= 1;
                } else {
                    out.push(name.clone());
                }
            } else {
                out.push(name.clone());
            }
        }
        out
    };
    (kept_common, replaced, added)
}

fn format_names_or_none(names: &[String]) -> String {
    if names.is_empty() {
        "（无）".to_string()
    } else {
        names.join("、")
    }
}

fn hand_names_from_snapshot(snap: &CompactRoundState) -> Vec<String> {
    snap.player_hand
        .iter()
        .map(|entry| {
            // Compact hand entries look like "Name（2费 2/3）": keep the card name.
            entry
                .split_once('（')
                .map(|(name, _)| name.trim().to_string())
                .unwrap_or_else(|| entry.trim().to_string())
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct TimelineCollector {
    match_sequence: u64,
    mulligan_opening: Vec<String>,
    mulligan_kept: Vec<String>,
    mulligan_summary: String,
    mulligan_done: bool,
    rounds: Vec<TimelineRound>,
    pending_plays: Vec<String>,
    prev_player_played: HashMap<String, i32>,
    prev_opponent_played: HashMap<String, i32>,
    finished: bool,
}

impl TimelineCollector {
    pub fn reset(&mut self) {
        let seq = self.match_sequence;
        *self = Self::default();
        self.match_sequence = seq;
    }

    /// Follow `GameState.match_sequence`: a genuine new game (not a reconnect)
    /// increments the sequence and resets the collector so rounds never leak
    /// across matches (e.g. unfinished match followed by HUB -> GAMEPLAY).
    pub fn sync_match(&mut self, sequence: u64) {
        if self.match_sequence != sequence {
            *self = Self::default();
            self.match_sequence = sequence;
        }
    }

    fn take_new_plays_lists(
        &mut self,
        player_played: &[String],
        opponent_played: &[String],
    ) -> Vec<String> {
        let next_player = counts_from_played(player_played);
        let next_opp = counts_from_played(opponent_played);
        let mut plays: Vec<String> = Vec::new();
        for entry in diff_counts(&self.prev_player_played, &next_player) {
            plays.push(format!("我方打出：{}", entry));
        }
        for entry in diff_counts(&self.prev_opponent_played, &next_opp) {
            plays.push(format!("对手打出：{}", entry));
        }
        self.prev_player_played = next_player;
        self.prev_opponent_played = next_opp;
        plays
    }

    fn take_new_plays(&mut self, snap: &CompactRoundState) -> Vec<String> {
        self.take_new_plays_lists(&snap.player_played, &snap.opponent_played)
    }

    /// Record card-play events as they happen (appended to the active round,
    /// or buffered until the next round snapshot if none exists yet).
    pub fn observe_plays(&mut self, played: CompactPlayed) {
        if self.finished {
            return;
        }
        let plays = self.take_new_plays_lists(&played.player_played, &played.opponent_played);
        if plays.is_empty() {
            return;
        }
        if let Some(last) = self.rounds.last_mut() {
            last.plays_since_previous.extend(plays);
        } else {
            self.pending_plays.extend(plays);
        }
    }

    fn finish_mulligan(&mut self, snap: &CompactRoundState) {
        if self.mulligan_done {
            return;
        }
        self.mulligan_done = true;
        let kept = hand_names_from_snapshot(snap);
        self.mulligan_kept = kept.clone();
        let (retained, replaced, added) = compute_mulligan_diff(&self.mulligan_opening, &kept);
        let mut summary = String::new();
        if !self.mulligan_opening.is_empty() {
            summary.push_str(&format!("起手手牌：{}；", self.mulligan_opening.join("、")));
        }
        summary.push_str(&format!("换牌后手牌：{}；", kept.join("、")));
        summary.push_str(&format!(
            "保留：{}；换出：{}；换入：{}",
            if self.mulligan_opening.is_empty() {
                "（无记录）".to_string()
            } else {
                format_names_or_none(&retained)
            },
            if self.mulligan_opening.is_empty() {
                "（无记录）".to_string()
            } else {
                format_names_or_none(&replaced)
            },
            if self.mulligan_opening.is_empty() {
                "（无记录）".to_string()
            } else {
                format_names_or_none(&added)
            }
        ));
        self.mulligan_summary = summary;
    }

    /// Observe a `BEGIN_MULLIGAN` / `MAIN_READY` milestone.
    pub fn observe_step(&mut self, step: &str, snap: CompactRoundState) {
        if self.finished {
            return;
        }
        if step == "BEGIN_MULLIGAN" || snap.phase == "MULLIGAN" {
            if self.mulligan_opening.is_empty() {
                self.mulligan_opening = hand_names_from_snapshot(&snap);
            }
            return;
        }
        if snap.phase != "PLAYING" {
            return;
        }
        self.finish_mulligan(&snap);
        let mut plays = std::mem::take(&mut self.pending_plays);
        plays.extend(self.take_new_plays(&snap));
        if let Some(last) = self.rounds.last_mut() {
            if last.turn == snap.turn {
                last.snapshot = snap;
                last.plays_since_previous.extend(plays);
                return;
            }
        }
        if self.rounds.len() >= 150 {
            self.rounds.remove(0);
        }
        self.rounds.push(TimelineRound {
            turn: snap.turn,
            snapshot: snap,
            plays_since_previous: plays,
        });
    }

    /// Finalize the timeline at match end and return the doc for persistence.
    pub fn finish(&mut self, final_snap: CompactRoundState, rec: &MatchRecord) -> MatchTimelineDoc {
        self.finished = true;
        self.finish_mulligan(&final_snap);
        let mut plays = std::mem::take(&mut self.pending_plays);
        plays.extend(self.take_new_plays(&final_snap));
        let last_turn = self.rounds.last().map(|r| r.turn);
        match last_turn {
            Some(turn) if turn == rec.turns => {
                if let Some(last) = self.rounds.last_mut() {
                    last.snapshot = final_snap;
                    last.plays_since_previous.extend(plays);
                }
            }
            Some(turn) => self.rounds.push(TimelineRound {
                turn: rec.turns.max(turn),
                snapshot: final_snap,
                plays_since_previous: plays,
            }),
            None => self.rounds.push(TimelineRound {
                turn: rec.turns.max(1),
                snapshot: final_snap,
                plays_since_previous: plays,
            }),
        }
        MatchTimelineDoc {
            format: rec.game_format.clone(),
            player_class: rec.player_class.clone(),
            opponent_class: rec.opponent_class.clone(),
            went_first: rec.went_first,
            mulligan_summary: self.mulligan_summary.clone(),
            rounds: self.rounds.clone(),
            result: Some(rec.result.clone()),
            total_turns: rec.turns,
            duration_sec: rec.duration_sec,
            truncated: false,
        }
    }
}

fn shrink_round(round: &mut TimelineRound) {
    let truncate = |s: &str, max: usize| -> String {
        if s.chars().count() <= max {
            s.to_string()
        } else {
            s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
        }
    };
    let shrink_side = |side: &mut crate::game_state::ai_context::CompactSide| {
        side.hero = truncate(&side.hero, 40);
        side.hero_power = truncate(&side.hero_power, 50);
        side.weapon = truncate(&side.weapon, 50);
        side.board.truncate(8);
        for unit in &mut side.board {
            *unit = truncate(unit, 48);
        }
    };
    shrink_side(&mut round.snapshot.player);
    shrink_side(&mut round.snapshot.opponent);
    round.snapshot.player_hand.truncate(10);
    for card in &mut round.snapshot.player_hand {
        *card = truncate(card, 40);
    }
    round.snapshot.player_played.truncate(15);
    for card in &mut round.snapshot.player_played {
        *card = truncate(card, 40);
    }
    round.snapshot.opponent_played.truncate(15);
    for card in &mut round.snapshot.opponent_played {
        *card = truncate(card, 40);
    }
    round.snapshot.secrets.truncate(4);
    for secret in &mut round.snapshot.secrets {
        *secret = truncate(secret, 80);
    }
    round.plays_since_previous.truncate(20);
    for play in &mut round.plays_since_previous {
        *play = truncate(play, 60);
    }
}

/// Serialize a timeline doc while strictly keeping the JSON <= 64 KiB and valid.
pub fn serialize_timeline_capped(mut doc: MatchTimelineDoc) -> String {
    let serialize = |d: &MatchTimelineDoc| -> String {
        serde_json::to_string(d).unwrap_or_else(|_| "{}".to_string())
    };
    let mut out = serialize(&doc);
    if out.len() <= MAX_TIMELINE_BYTES {
        return out;
    }
    doc.truncated = true;
    doc.mulligan_summary = doc
        .mulligan_summary
        .chars()
        .take(600)
        .collect::<String>();
    for round in &mut doc.rounds {
        shrink_round(round);
    }
    out = serialize(&doc);
    if out.len() <= MAX_TIMELINE_BYTES {
        return out;
    }
    while doc.rounds.len() > 2 {
        doc.rounds.remove(0);
        out = serialize(&doc);
        if out.len() <= MAX_TIMELINE_BYTES {
            return out;
        }
    }
    doc.rounds.clear();
    out = serialize(&doc);
    if out.len() <= MAX_TIMELINE_BYTES {
        return out;
    }
    serde_json::json!({
        "format": doc.format,
        "playerClass": doc.player_class,
        "opponentClass": doc.opponent_class,
        "wentFirst": doc.went_first,
        "mulliganSummary": "",
        "rounds": [],
        "result": doc.result,
        "totalTurns": doc.total_turns,
        "durationSec": doc.duration_sec,
        "truncated": true
    })
    .to_string()
}

// ==================== Request orchestration ====================

#[derive(Default)]
pub struct AiAdvisorManager {
    pub timeline: TimelineCollector,
    generation: u64,
    cancel_tx: Option<tokio::sync::oneshot::Sender<()>>,
    review_generation: u64,
    review_match_id: Option<String>,
    review_cancel: Option<tokio::sync::oneshot::Sender<()>>,
}

impl AiAdvisorManager {
    pub fn begin_live_request(&mut self) -> (u64, tokio::sync::oneshot::Receiver<()>) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.cancel_tx = Some(tx);
        (self.generation, rx)
    }

    pub fn cancel_live(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
    }

    pub fn finish_live_request(&mut self, generation: u64) {
        if self.generation == generation {
            self.cancel_tx = None;
        }
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }

    pub fn begin_review_request(
        &mut self,
        match_id: &str,
    ) -> (u64, tokio::sync::oneshot::Receiver<()>) {
        self.review_generation = self.review_generation.wrapping_add(1);
        if let Some(tx) = self.review_cancel.take() {
            let _ = tx.send(());
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.review_cancel = Some(tx);
        self.review_match_id = Some(match_id.to_string());
        (self.review_generation, rx)
    }

    pub fn cancel_review(&mut self) {
        self.review_generation = self.review_generation.wrapping_add(1);
        self.review_match_id = None;
        if let Some(tx) = self.review_cancel.take() {
            let _ = tx.send(());
        }
    }

    pub fn cancel_review_for_match(&mut self, match_id: &str) {
        if self.review_match_id.as_deref() == Some(match_id.trim()) {
            self.cancel_review();
        }
    }

    pub fn finish_review_request(&mut self, generation: u64) {
        if self.review_generation == generation {
            self.review_cancel = None;
            self.review_match_id = None;
        }
    }

    pub fn is_review_current(&self, generation: u64) -> bool {
        self.review_generation == generation
    }

    pub fn clear_timeline(&mut self) {
        self.timeline = TimelineCollector::default();
    }
}

pub fn ensure_ai_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        Ok(())
    } else {
        Err("AI 军师插件未启用，请先在「扩展插件 → AI 军师」中开启".to_string())
    }
}

fn sanitize_error(msg: &str, api_key: &str) -> String {
    redact_secret(&redact_secret(msg, api_key), "")
}

/// Validate that a probe response is a genuine OpenAI-compatible Chat
/// Completions JSON payload. Non-JSON HTML or error payloads are rejected.
pub fn parse_probe_response(raw: &str, requested_model: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| "目标接口返回的不是 OpenAI 兼容 JSON 响应".to_string())?;
    let obj = value
        .as_object()
        .ok_or_else(|| "目标接口返回的不是 OpenAI 兼容 JSON 响应".to_string())?;
    if let Some(err) = obj.get("error") {
        let non_empty = match err {
            serde_json::Value::Null => false,
            serde_json::Value::String(text) => !text.trim().is_empty(),
            serde_json::Value::Object(map) => !map.is_empty(),
            serde_json::Value::Array(items) => !items.is_empty(),
            _ => true,
        };
        if non_empty {
            return Err("服务端返回错误（OpenAI 兼容接口 error 字段）".to_string());
        }
    }
    let choices = obj
        .get("choices")
        .and_then(|c| c.as_array())
        .ok_or_else(|| "目标接口返回的不是有效的 OpenAI Chat Completions 响应（缺少 choices）".to_string())?;
    if choices.is_empty() {
        return Err("目标接口返回的不是有效的 OpenAI Chat Completions 响应（choices 为空）".to_string());
    }
    let Some(first) = choices[0].as_object() else {
        return Err("目标接口返回的不是有效的 OpenAI Chat Completions 响应（choices 结构异常）".to_string());
    };
    let has_message = first.get("message").map(|v| v.is_object()).unwrap_or(false);
    let has_text = first.get("text").map(|v| v.is_string()).unwrap_or(false);
    let has_delta = first.get("delta").map(|v| v.is_object()).unwrap_or(false);
    if !has_message && !has_text && !has_delta {
        return Err("目标接口返回的不是有效的 OpenAI Chat Completions 响应（choices 结构异常）".to_string());
    }
    Ok(obj
        .get("model")
        .and_then(|m| m.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| requested_model.to_string()))
}

/// One-click connectivity probe: minimal chat completion with 15s timeout.
pub async fn test_connection(
    base_url_raw: &str,
    api_key: &str,
    model: Option<&str>,
) -> AiAdvisorConnectionResult {
    let started = Instant::now();
    let requested_model = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("gpt-4o-mini");
    let (base_url, _) = match check_config(base_url_raw, api_key, requested_model, true) {
        Ok(v) => v,
        Err(message) => {
            return AiAdvisorConnectionResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                model: None,
                message: sanitize_error(&message, api_key),
            };
        }
    };
    let client = match build_http_client(CONNECT_TIMEOUT_SECS) {
        Ok(c) => c,
        Err(message) => {
            return AiAdvisorConnectionResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                model: None,
                message: sanitize_error(&message, api_key),
            };
        }
    };
    let url = match chat_completions_url(&base_url) {
        Ok(url) => url,
        Err(message) => {
            return AiAdvisorConnectionResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                model: None,
                message: sanitize_error(&message, api_key),
            };
        }
    };
    let body = serde_json::json!({
        "model": requested_model,
        "messages": [{ "role": "user", "content": "ping" }],
        "max_tokens": 16,
        "stream": false
    });
    let req = apply_auth(client.post(url).json(&body), &base_url, api_key);
    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let latency_ms = started.elapsed().as_millis() as u64;
            if !status.is_success() {
                // Never read or echo the upstream response body on failures.
                return AiAdvisorConnectionResult {
                    ok: false,
                    latency_ms,
                    model: None,
                    message: sanitize_error(&classify_status_error(status.as_u16()), api_key),
                };
            }
            let raw = match read_text_sanitized(resp, api_key).await {
                Ok(text) => text,
                Err(err) => {
                    return AiAdvisorConnectionResult {
                        ok: false,
                        latency_ms: started.elapsed().as_millis() as u64,
                        model: None,
                        message: sanitize_error(&err, api_key),
                    };
                }
            };
            match parse_probe_response(&raw, requested_model) {
                Ok(model_name) => AiAdvisorConnectionResult {
                    ok: true,
                    latency_ms,
                    model: Some(model_name.clone()),
                    message: format!("连接成功，响应模型：{}", model_name),
                },
                Err(message) => AiAdvisorConnectionResult {
                    ok: false,
                    latency_ms,
                    model: None,
                    message: sanitize_error(&message, api_key),
                },
            }
        }
        Err(err) => AiAdvisorConnectionResult {
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            model: None,
            message: sanitize_error(&network_error_message(&err, api_key), api_key),
        },
    }
}

async fn post_chat_completion(
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: u32,
    timeout_secs: u64,
    mut cancel_rx: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<Result<ChatCompletionOutput, String>, ()> {
    let client = match build_http_client(timeout_secs) {
        Ok(c) => c,
        Err(err) => return Ok(Err(err)),
    };
    let url = match chat_completions_url(base_url) {
        Ok(url) => url,
        Err(err) => return Ok(Err(err)),
    };
    let body = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ],
        "max_tokens": max_tokens,
        "stream": false
    });
    let request = apply_auth(client.post(url).json(&body), base_url, api_key);
    let send_fut = request.send();
    let resp = if let Some(ref mut rx) = cancel_rx {
        tokio::select! {
            _ = &mut *rx => return Err(()),
            r = send_fut => r,
        }
    } else {
        send_fut.await
    };
    let resp = match resp {
        Ok(r) => r,
        Err(err) => return Ok(Err(sanitize_error(&network_error_message(&err, api_key), api_key))),
    };
    let status = resp.status();
    if !status.is_success() {
        // Never read or echo the upstream response body on failures.
        return Ok(Err(classify_status_error(status.as_u16())));
    }
    let read_fut = resp.text();
    let raw = if let Some(ref mut rx) = cancel_rx {
        tokio::select! {
            _ = &mut *rx => return Err(()),
            r = read_fut => r,
        }
    } else {
        read_fut.await
    };
    let raw = match raw {
        Ok(text) => text,
        Err(err) => {
            return Ok(Err(sanitize_error(
                &network_error_message(&err, api_key),
                api_key,
            )))
        }
    };
    Ok(parse_chat_completion(&raw, model).map_err(|e| sanitize_error(&e, api_key)))
}

/// Ask the configured live model about the current match. Never called automatically.
pub async fn ask_live(
    app: &AppHandle,
    state: &AppState,
) -> Result<AiAdvisorLiveResponse, String> {
    let settings = state.settings.lock().unwrap().clone();
    ensure_ai_enabled(settings.ai_advisor_enabled)?;
    let api_key = settings.ai_advisor_api_key.trim().to_string();
    let (base_url, model) = check_config(
        &settings.ai_advisor_base_url,
        &api_key,
        &settings.ai_advisor_live_model,
        true,
    )
    .map_err(|e| sanitize_error(&e, &api_key))?;

    let (ctx, turn, phase) = {
        let db = state.card_db.read().await;
        let gs = state.game_state.lock().unwrap();
        let ctx = gs.ai_live_context(&db);
        let turn = ctx.turn;
        let phase = ctx.phase.clone();
        (ctx, turn, phase)
    };
    let meta_prior = if settings.ai_advisor_include_meta {
        build_meta_prior(app, state, &ctx.game_format, &ctx.opponent_class)
    } else {
        None
    };
    let user_prompt = sanitize_outbound_text(
        &render_live_prompt(&ctx, &settings.ai_advisor_extra_prompt, meta_prior.as_deref()),
        &api_key,
    );
    let system_prompt =
        "你是炉石传说对战军师 HearthLens AI。只依据给定战况给出可执行建议，使用简体中文并遵循要求的 Markdown 结构。";

    let (generation, cancel_rx) = state.ai_advisor.lock().unwrap().begin_live_request();
    let started = Instant::now();
    let result = post_chat_completion(
        &base_url,
        &api_key,
        &model,
        system_prompt,
        &user_prompt,
        1200,
        LIVE_TIMEOUT_SECS,
        Some(cancel_rx),
    )
    .await;
    let latency_ms = started.elapsed().as_millis() as u64;

    let mut manager = state.ai_advisor.lock().unwrap();
    let still_current = manager.is_current(generation);
    manager.finish_live_request(generation);
    if !still_current {
        return Ok(AiAdvisorLiveResponse {
            ok: false,
            cancelled: true,
            turn,
            phase,
            ..Default::default()
        });
    }
    match result {
        Err(()) => {
            app_log::info("ai_advisor", "live request cancelled by user");
            Ok(AiAdvisorLiveResponse {
                ok: false,
                cancelled: true,
                turn,
                phase,
                ..Default::default()
            })
        }
        Ok(Err(err)) => {
            app_log::warn("ai_advisor", "live request failed");
            Ok(AiAdvisorLiveResponse {
                ok: false,
                error: Some(sanitize_error(&err, &api_key)),
                latency_ms,
                model: Some(model),
                turn,
                phase,
                ..Default::default()
            })
        }
        Ok(Ok(output)) => {
            app_log::info("ai_advisor", "live request completed");
            Ok(AiAdvisorLiveResponse {
                ok: true,
                cancelled: false,
                content: output.content,
                model: output.model.or(Some(model)),
                latency_ms,
                prompt_tokens: output.prompt_tokens,
                completion_tokens: output.completion_tokens,
                turn,
                phase,
                error: None,
            })
        }
    }
}

pub fn cancel_live(state: &AppState) {
    state.ai_advisor.lock().unwrap().cancel_live();
}

/// Cancel the in-flight post-match review request (optionally scoped to one match).
pub fn cancel_review(state: &AppState, match_id: Option<&str>) {
    let mut mgr = state.ai_advisor.lock().unwrap();
    match match_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => mgr.cancel_review_for_match(id),
        None => mgr.cancel_review(),
    }
}

pub fn effective_review_model(settings: &AppSettings) -> String {
    let review = settings.ai_advisor_review_model.trim();
    if !review.is_empty() {
        review.to_string()
    } else {
        settings.ai_advisor_live_model.trim().to_string()
    }
}

/// Generate (or return cached) post-match review.
pub async fn generate_review(
    state: &AppState,
    match_id: &str,
    force: bool,
) -> Result<MatchAiReview, String> {
    let match_id = match_id.trim();
    if match_id.is_empty() {
        return Err("缺少对局 ID".to_string());
    }
    let settings = state.settings.lock().unwrap().clone();
    ensure_ai_enabled(settings.ai_advisor_enabled)?;
    let api_key = settings.ai_advisor_api_key.trim().to_string();
    if !force {
        let cached = state
            .storage
            .lock()
            .unwrap()
            .get_match_review(match_id)?;
        if let Some(review) = cached {
            return Ok(review);
        }
    }
    let timeline = state
        .storage
        .lock()
        .unwrap()
        .get_match_timeline(match_id)?
        .ok_or_else(|| {
            "该对局暂无可复盘的时间轴数据（仅开启 AI 军师插件期间完成的对局支持复盘）"
                .to_string()
        })?;
    let summary = state
        .storage
        .lock()
        .unwrap()
        .get_reviewable_match(match_id)?
        .ok_or_else(|| "未找到该对局记录（可能已被删除）".to_string())?;
    let review_model = effective_review_model(&settings);
    let (base_url, model) = check_config(
        &settings.ai_advisor_base_url,
        &api_key,
        &review_model,
        true,
    )
    .map_err(|e| sanitize_error(&e, &api_key))?;
    // Parse the stored timeline to guarantee we only send valid, desensitized JSON.
    let timeline_value: serde_json::Value = serde_json::from_str(&timeline.timeline_json)
        .map_err(|_| "该对局时间轴数据已损坏，无法生成复盘".to_string())?;
    let compact_json = serde_json::to_string(&timeline_value).map_err(|e| e.to_string())?;
    let raw_prompt = render_review_prompt(&summary, &compact_json, &settings.ai_advisor_extra_prompt);
    let user_prompt = sanitize_outbound_text(&raw_prompt, &api_key);
    let system_prompt =
        "你是炉石传说战后复盘教练 HearthLens AI。只依据给定时间轴分析，使用简体中文并遵循要求的 Markdown 结构。";

    let (generation, cancel_rx) = state
        .ai_advisor
        .lock()
        .unwrap()
        .begin_review_request(match_id);
    let result = post_chat_completion(
        &base_url,
        &api_key,
        &model,
        system_prompt,
        &user_prompt,
        2000,
        REVIEW_TIMEOUT_SECS,
        Some(cancel_rx),
    )
    .await;
    let still_current = {
        let mut mgr = state.ai_advisor.lock().unwrap();
        let current = mgr.is_review_current(generation);
        if current {
            mgr.finish_review_request(generation);
        }
        current
    };
    if !still_current {
        return Err("复盘请求已取消".to_string());
    }
    let output = match result {
        Err(()) => return Err("复盘请求已取消".to_string()),
        Ok(Err(err)) => {
            app_log::warn("ai_advisor", "review request failed");
            return Err(sanitize_error(&err, &api_key));
        }
        Ok(Ok(out)) => out,
    };
    // Re-validate the plugin switch right before persisting the result.
    ensure_ai_enabled(state.settings.lock().unwrap().ai_advisor_enabled)
        .map_err(|_| "AI 军师插件已关闭，未保存本次复盘".to_string())?;
    let review = MatchAiReview {
        match_id: match_id.to_string(),
        model: output.model.unwrap_or_else(|| model.clone()),
        review_markdown: output.content,
        prompt_tokens: output.prompt_tokens,
        completion_tokens: output.completion_tokens,
        created_at: now_secs(),
        cached: false,
    };
    state
        .storage
        .lock()
        .unwrap()
        .save_match_review(&review)
        .map_err(|e| format!("保存复盘结果失败：{}", sanitize_error(&e, &api_key)))?;
    app_log::info("ai_advisor", "review generated and cached");
    Ok(review)
}

/// Hook used by the background power-log loop at match end.
pub fn persist_timeline(
    state: &AppState,
    rec: &MatchRecord,
    doc: MatchTimelineDoc,
) {
    // Never resurrect timeline rows for a match the user explicitly deleted.
    if state
        .storage
        .lock()
        .unwrap()
        .get_deleted_match_intent(&rec.id)
        .ok()
        .flatten()
        .is_some()
    {
        return;
    }
    let timeline_json = serialize_timeline_capped(doc);
    let record = MatchTimelineRecord {
        match_id: rec.id.clone(),
        format: rec.game_format.clone(),
        player_class: rec.player_class.clone(),
        opponent_class: rec.opponent_class.clone(),
        timeline_json,
        created_at: rec.played_at.max(now_secs()),
    };
    let result = state
        .storage
        .lock()
        .unwrap()
        .save_match_timeline(&record);
    if result.is_err() {
        // Only a desensitized summary: never log timeline contents or personal data.
        app_log::warn("ai_advisor", "match timeline persistence failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::ai_context::{CompactSide, CompactRoundState};

    #[test]
    fn url_validation_accepts_https_and_local_loopback_only() {
        assert_eq!(
            validate_ai_base_url(" https://api.deepseek.com/v1/ ").unwrap(),
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            validate_ai_base_url("https://api.openai.com/v1").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            validate_ai_base_url("http://127.0.0.1:11434/v1/").unwrap(),
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            validate_ai_base_url("http://localhost:11434/v1").unwrap(),
            "http://localhost:11434/v1"
        );
        assert_eq!(
            validate_ai_base_url("https://generativelanguage.googleapis.com/v1beta/openai")
                .unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/openai"
        );
        for bad in [
            "",
            "ftp://example.com/v1",
            "file:///C:/secret",
            "http://api.example.com/v1",
            "https://",
            "https:///v1",
            "https://user:pass@api.example.com/v1",
            "https://api.example.com/v1?key=1",
            "https://api.example.com/v1#frag",
            "https://api.example.com/v1/../admin",
            "https://api.example.com/v1/\n",
            "https://api.example.com:abc/v1",
            "https://api.example.com:70000/v1",
            "https://api.example.com/v 1",
            "https://api.example.com/v1/%2e%2e/new",
            "https://api.example.com/v1/%2E%2E/new",
            "https://api.example.com/v1/%2fnew",
            "https://api.example.com/v1/%5cnew",
            "https://api.example.com/v1/./x",
            "http://[::1]:11434/v1",
            "http://[::1]/v1",
            "https://[::1]/v1",
            "https://127.0.0.1/v1",
            "https://localhost/v1",
            "https://10.0.0.1/v1",
            "https://172.16.0.1/v1",
            "https://192.168.1.1/v1",
            "https://169.254.169.254/v1",
            "https://0.0.0.0/v1",
            "https://[fc00::1]/v1",
            "https://[fe80::1]/v1",
            "https://0x7f000001/v1",
            "https://2130706433/v1",
            "https://127.1/v1",
            "https://0177.0.0.1/v1",
            "https://[::ffff:127.0.0.1]/v1",
            "https://100.64.0.1/v1",
            "https://192.0.2.10/v1",
            "https://198.18.0.1/v1",
            "https://240.0.0.1/v1",
            "https://[ff02::1]/v1",
            "https://service.internal/v1",
            "https://printer.local/v1",
            "https://foo.localhost/v1",
            "http://0x7f000001:11434/v1",
            "http://2130706433:11434/v1",
            "http://127.1:11434/v1",
        ] {
            assert!(validate_ai_base_url(bad).is_err(), "expected invalid: {bad:?}");
        }
    }

    #[test]
    fn secret_redaction_removes_key_and_authorization_headers() {
        let key = "sk-test-secret-abcdef123456";
        let raw = format!(
            "401 Unauthorized: invalid api key {} ; Authorization: Bearer {}",
            key,
            key
        );
        let clean = redact_secret(&raw, key);
        assert!(!clean.contains(key));
        assert!(!clean.contains("sk-test"));
        assert!(clean.contains("[redacted]"));
        let header = redact_secret("Authorization: Bearer abcdefghijklmnop", "");
        assert!(!header.contains("abcdefghijklmnop"));
        let bearer = redact_secret("bearer 1234567890abcdef", "");
        assert!(!bearer.contains("1234567890abcdef"));
    }

    #[test]
    fn status_errors_are_fixed_sanitized_and_actionable() {
        assert!(classify_status_error(401).contains("API Key 无效"));
        assert!(classify_status_error(403).contains("403"));
        assert!(classify_status_error(404).contains("模型或接口路径不存在"));
        assert!(classify_status_error(429).contains("429"));
        assert!(classify_status_error(500).contains("500"));
        assert!(classify_status_error(400).contains("400"));
        assert!(classify_status_error(307).contains("重定向"));
        // Fixed messages can never echo upstream body secrets.
        let msg = classify_status_error(400);
        assert!(!msg.contains("sk-"));
        assert!(!msg.contains("@"));
        assert!(!msg.contains("Demo#1234"));
    }

    #[test]
    fn outbound_sanitizer_masks_battletags_emails_paths_and_keys() {
        let raw = "昵称 Demo#1234 邮箱 user@example.com 路径 C:\\Users\\alice\\secret.txt 与 /home/alice/deck.txt 以及 Authorization: Bearer sk-test-1234567890";
        let clean = sanitize_outbound_text(raw, "sk-test-1234567890");
        for leaked in ["Demo#1234", "user@example.com", "alice", "secret.txt", "sk-test-1234567890"] {
            assert!(!clean.contains(leaked), "leaked {leaked}: {clean}");
        }
        assert!(clean.contains("[玩家昵称已隐藏]"));
        assert!(clean.contains("[邮箱已隐藏]"));
        assert!(clean.contains("[本地路径已隐藏]"));
    }

    #[test]
    fn review_prompt_never_sends_deck_name_or_unsafe_extra_prompt() {
        let summary = crate::models::ReviewableMatchItem {
            match_id: "m1".into(),
            result: "WIN".into(),
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            game_format: "STANDARD".into(),
            turns: 8,
            played_at: 1000,
            deck_name: Some("Demo#1234 user@example.com C:\\Users\\alice\\deck".into()),
            went_first: true,
            has_timeline: true,
            has_review: true,
        };
        let extra = "请结合 Demo#1234 与 user@example.com，日志在 C:\\Users\\alice\\log.txt 和 /home/alice/data";
        let prompt = render_review_prompt(&summary, "{\"result\":\"WIN\"}", extra);
        for leaked in ["Demo#1234", "user@example.com", "alice", "log.txt", "deck"] {
            assert!(!prompt.contains(leaked), "leaked {leaked}: {prompt}");
        }
        assert!(prompt.contains("[玩家昵称已隐藏]") || prompt.contains("补充指令"));
        assert!(prompt.contains("标准"));
        assert!(prompt.contains("法师"));
    }

    #[test]
    fn final_prompts_mask_chinese_attached_paths_slash_paths_spaces_unc_and_unicode_battletags() {
        let api_key = "sk-ant-api03-verysecret123";
        let dirty = [
            "日志在C:\\Users\\Demo\\Power.log",
            "C:/Users/Demo/Power.log",
            "C:\\Users\\My Name\\Power.log",
            "C:\\Program Files\\Hearthstone\\Power.log",
            "\\\\fileserver\\share\\Power.log",
            "路径在/Users/demo/Power.log",
            "在~/Documents/test",
            "昵称 가나다#1234",
            "тест#9876",
            "邮箱 user@example.com",
            "key sk-ant-api03-verysecret123",
        ]
        .join("\n");

        // Live prompt final output
        let ctx = AiLiveContext {
            format_label: "标准".into(),
            phase_label: "正式对局".into(),
            phase: "PLAYING".into(),
            turn: 2,
            went_first: true,
            is_player_turn: true,
            local_mulligan_done: true,
            player: crate::game_state::ai_context::AiSideSummary {
                class_zh: "法师".into(),
                class_code: "MAGE".into(),
                hero: "吉安娜".into(),
                health: 30,
                max_health: 30,
                armor: 0,
                mana: 2,
                max_mana: 2,
                overload: 0,
                overload_owed: 0,
                hero_power: "火焰冲击".into(),
                weapon: "无".into(),
                board: vec![],
                hand_count: 1,
                deck_count: 25,
            },
            opponent: crate::game_state::ai_context::AiSideSummary {
                class_zh: "猎人".into(),
                class_code: "HUNTER".into(),
                hero: "雷克萨".into(),
                health: 30,
                max_health: 30,
                armor: 0,
                mana: 0,
                max_mana: 0,
                overload: 0,
                overload_owed: 0,
                hero_power: "稳固射击".into(),
                weapon: "无".into(),
                board: vec![],
                hand_count: 3,
                deck_count: 26,
            },
            player_hand: vec![],
            opponent_hand: vec![],
            player_played: vec![],
            opponent_played: vec![],
            player_deck_summary: vec![],
            active_secrets: vec![],
            discover_pool: vec![],
            game_format: "STANDARD".into(),
            opponent_class: "HUNTER".into(),
        };
        let live_prompt = sanitize_outbound_text(&render_live_prompt(&ctx, &dirty, None), api_key);
        let review_summary = crate::models::ReviewableMatchItem {
            match_id: "m1".into(),
            result: "WIN".into(),
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            game_format: "STANDARD".into(),
            turns: 2,
            played_at: 1,
            deck_name: None,
            went_first: true,
            has_timeline: true,
            has_review: false,
        };
        let review_prompt = sanitize_outbound_text(
            &render_review_prompt(&review_summary, "{\"result\":\"WIN\"}", &dirty),
            api_key,
        );
        for (label, prompt) in [("live", live_prompt), ("review", review_prompt)] {
            for leaked in [
                "C:\\Users\\Demo\\Power.log",
                "C:/Users/Demo/Power.log",
                "My Name",
                "Program Files",
                "Hearthstone",
                "fileserver",
                "share",
                "Power.log",
                "/Users/demo",
                "Documents/test",
                "가나다",
                "1234",
                "тест#9876",
                "user@example.com",
                "sk-ant-api03-verysecret123",
            ] {
                assert!(
                    !prompt.contains(leaked),
                    "{label} prompt leaked {leaked:?}: {prompt}"
                );
            }
            assert!(
                prompt.contains("[本地路径已隐藏]"),
                "{label} prompt missing path mask"
            );
            assert!(
                prompt.contains("[玩家昵称已隐藏]") || prompt.contains("[邮箱已隐藏]"),
                "{label} prompt missing identity mask"
            );
        }
    }

    #[test]
    fn chat_completions_endpoint_uses_canonical_validated_url() {
        assert_eq!(
            chat_completions_url("http://127.0.0.1:11434/v1")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://api.deepseek.com/v1")
                .unwrap()
                .as_str(),
            "https://api.deepseek.com/v1/chat/completions"
        );
    }

    #[test]
    fn upstream_error_body_is_never_echoed_from_chat_parser() {
        let body = serde_json::json!({
            "error": {"message": "Invalid request for user@example.com Demo#1234 C:\\Users\\alice"}
        })
        .to_string();
        let err = parse_chat_completion(&body, "m").unwrap_err();
        assert!(!err.contains("user@example.com"));
        assert!(!err.contains("Demo#1234"));
        assert!(!err.contains("Users"));
    }

    #[test]
    fn probe_response_validation_rejects_html_and_error_payloads() {
        assert!(parse_probe_response("<html>oops</html>", "m").is_err());
        let err = parse_probe_response(
            r#"{"error":{"message":"boom user@example.com"}}"#,
            "m",
        )
        .unwrap_err();
        assert!(!err.contains("example.com"));
        assert!(parse_probe_response(r#"{"choices":[]}"#, "m").is_err());
        assert!(parse_probe_response(r#"{"choices":[{}]}"#, "m").is_err());
        assert!(parse_probe_response(r#"{"model":"x"}"#, "m").is_err());
        assert_eq!(
            parse_probe_response(r#"{"choices":[{"text":"pong"}]}"#, "m").unwrap(),
            "m"
        );
        assert_eq!(
            parse_probe_response(r#"{"choices":[{"delta":{"content":"pong"}}]}"#, "m").unwrap(),
            "m"
        );
        assert_eq!(
            parse_probe_response(
                r#"{"model":"mock-model","choices":[{"message":{"content":"pong"}}]}"#,
                "m"
            )
            .unwrap(),
            "mock-model"
        );
        assert_eq!(
            parse_probe_response(r#"{"choices":[{"message":{"content":"pong"}}]}"#, "fallback")
                .unwrap(),
            "fallback"
        );
    }

    #[test]
    fn ai_enabled_gate_blocks_disabled_requests() {
        assert!(ensure_ai_enabled(true).is_ok());
        assert!(ensure_ai_enabled(false).unwrap_err().contains("未启用"));
    }

    async fn spawn_mock(status_line: &'static str, headers: &'static str, body: &'static str) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let _ = socket.read(&mut buf).await;
                let response = format!(
                    "HTTP/1.1 {status_line}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        port
    }

    #[tokio::test]
    async fn test_connection_rejects_html_error_json_and_accepts_valid_chat_json() {
        let port = spawn_mock("200 OK", "", "<html>not an api</html>").await;
        let res = test_connection(&format!("http://127.0.0.1:{port}/v1"), "", Some("m")).await;
        assert!(!res.ok);
        assert!(res.message.contains("OpenAI") || res.message.contains("JSON"), "{}", res.message);

        let port = spawn_mock(
            "200 OK",
            "",
            r#"{"error":{"message":"boom user@example.com"}}"#,
        )
        .await;
        let res = test_connection(&format!("http://127.0.0.1:{port}/v1"), "", Some("m")).await;
        assert!(!res.ok);
        assert!(!res.message.contains("example.com"));
        assert!(res.message.contains("服务端返回错误"));

        let port = spawn_mock(
            "200 OK",
            "",
            r#"{"model":"mock-model","choices":[{"message":{"content":"pong"}}]}"#,
        )
        .await;
        let res = test_connection(&format!("http://127.0.0.1:{port}/v1"), "", Some("m")).await;
        assert!(res.ok, "{}", res.message);
        assert_eq!(res.model.as_deref(), Some("mock-model"));
    }

    #[tokio::test]
    async fn test_connection_blocks_307_redirect_and_hides_400_upstream_body() {
        let port = spawn_mock(
            "307 Temporary Redirect",
            "Location: http://example.com/evil?x=1\r\n",
            "",
        )
        .await;
        let res = test_connection(&format!("http://127.0.0.1:{port}/v1"), "", Some("m")).await;
        assert!(!res.ok);
        assert!(res.message.contains("重定向"), "{}", res.message);

        let port = spawn_mock(
            "400 Bad Request",
            "",
            r#"{"error":"user@example.com Demo#1234 C:\Users\alice"}"#,
        )
        .await;
        let res = test_connection(&format!("http://127.0.0.1:{port}/v1"), "", Some("m")).await;
        assert!(!res.ok);
        for leaked in ["example.com", "Demo#1234", "Users"] {
            assert!(!res.message.contains(leaked), "leaked {leaked}: {}", res.message);
        }
    }

    #[test]
    fn review_request_supersedes_previous_and_cancels_by_match() {
        let mut mgr = AiAdvisorManager::default();
        let (g1, mut rx1) = mgr.begin_review_request("m1");
        let (g2, mut rx2) = mgr.begin_review_request("m1");
        assert_ne!(g1, g2);
        assert!(!mgr.is_review_current(g1));
        assert!(mgr.is_review_current(g2));
        assert!(rx1.try_recv().is_ok());
        mgr.cancel_review_for_match("other");
        assert!(mgr.is_review_current(g2));
        mgr.cancel_review_for_match("m1");
        assert!(!mgr.is_review_current(g2));
        assert!(rx2.try_recv().is_ok());
        mgr.cancel_review();
        assert!(!mgr.is_review_current(g2));
    }

    #[test]
    fn mulligan_multiset_diff_and_collector_handle_duplicates() {
        let opening = vec!["A".to_string(), "B".to_string(), "B".to_string()];
        let kept = vec!["B".to_string(), "C".to_string(), "D".to_string()];
        let (retained, replaced, added) = compute_mulligan_diff(&opening, &kept);
        assert_eq!(retained, vec!["B"]);
        assert_eq!(replaced, vec!["A", "B"]);
        assert_eq!(added, vec!["C", "D"]);

        let mut collector = TimelineCollector::default();
        collector.sync_match(1);
        let mut mulligan = sample_snapshot(0, vec![]);
        mulligan.phase = "MULLIGAN".into();
        mulligan.player_hand = vec![
            "A（1费）".into(),
            "B（2费）".into(),
            "B（2费）".into(),
        ];
        collector.observe_step("BEGIN_MULLIGAN", mulligan);
        let mut post = sample_snapshot(1, vec![]);
        post.player_hand = vec!["B（2费）".into(), "C（3费）".into(), "D（4费）".into()];
        collector.observe_step("MAIN_READY", post);
        let rec = match_record_for_test("m-mulligan");
        let doc = collector.finish(sample_snapshot(1, vec![]), &rec);
        assert!(
            doc.mulligan_summary
                .contains("保留：B；换出：A、B；换入：C、D"),
            "{}",
            doc.mulligan_summary
        );
    }

    #[test]
    fn timeline_resets_when_match_sequence_advances() {
        let mut collector = TimelineCollector::default();
        collector.sync_match(1);
        let mut old_mulligan = sample_snapshot(0, vec![]);
        old_mulligan.phase = "MULLIGAN".into();
        old_mulligan.player_hand = vec!["老局起手（1费）".into()];
        collector.observe_step("BEGIN_MULLIGAN", old_mulligan);
        collector.observe_step("MAIN_READY", sample_snapshot(1, vec!["老局随从".into()]));
        // Unfinished match followed by a genuine new game (HUB -> GAMEPLAY -> CREATE_GAME).
        collector.sync_match(2);
        let mut new_mulligan = sample_snapshot(0, vec![]);
        new_mulligan.phase = "MULLIGAN".into();
        new_mulligan.player_hand = vec!["新局起手（1费）".into()];
        collector.observe_step("BEGIN_MULLIGAN", new_mulligan);
        collector.observe_step("MAIN_READY", sample_snapshot(1, vec![]));
        let rec = match_record_for_test("m-new");
        let doc = collector.finish(sample_snapshot(1, vec![]), &rec);
        assert!(doc.mulligan_summary.contains("新局起手"));
        assert!(!doc.mulligan_summary.contains("老局"));
        assert!(
            !serde_json::to_string(&doc).unwrap().contains("老局"),
            "old match data leaked into new match timeline"
        );
        assert!(!doc
            .rounds
            .iter()
            .any(|r| r.snapshot.player_hand.iter().any(|c| c.contains("老局"))));
        // Reconnect with the same sequence must not reset the collector.
        let mut reconnect = TimelineCollector::default();
        reconnect.sync_match(3);
        reconnect.observe_step("MAIN_READY", sample_snapshot(1, vec![]));
        reconnect.sync_match(3);
        reconnect.observe_step("MAIN_READY", sample_snapshot(2, vec![]));
        let doc2 = reconnect.finish(sample_snapshot(2, vec![]), &match_record_for_test("m-reconnect"));
        assert_eq!(doc2.rounds.len(), 2);
    }

    fn match_record_for_test(id: &str) -> MatchRecord {
        MatchRecord {
            id: id.into(),
            deck_id: None,
            deck_name: None,
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            opponent_name: Some("Secret#1234".into()),
            game_format: "STANDARD".into(),
            result: "WIN".into(),
            went_first: true,
            turns: 2,
            duration_sec: 120,
            played_at: 1000,
            recording: None,
        }
    }

    #[test]
    fn config_gate_requires_key_outside_loopback_and_model() {
        assert!(check_config("https://api.deepseek.com/v1", "", "deepseek-chat", true).is_err());
        assert!(check_config("http://127.0.0.1:11434/v1", "", "qwen2.5:14b", true).is_ok());
        assert!(check_config("https://api.deepseek.com/v1", "sk-x", "", true).is_err());
        assert!(check_config("https://api.deepseek.com/v1", "sk-x", "deepseek-chat", true).is_ok());
    }

    #[test]
    fn chat_completion_parses_plain_and_reasoning_fallback() {
        let plain = "{\"model\":\"deepseek-chat\",\"choices\":[{\"message\":{\"content\":\"### 核心建议\\n直接打脸\"}}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":8}}";
        let out = parse_chat_completion(plain, "fallback").unwrap();
        assert_eq!(out.model.as_deref(), Some("deepseek-chat"));
        assert_eq!(out.prompt_tokens, Some(12));
        assert_eq!(out.completion_tokens, Some(8));
        assert!(out.content.contains("核心建议"));

        let reasoning = r#"{"choices":[{"message":{"content":"","reasoning_content":"先解场再站场"}}]}"#;
        let out = parse_chat_completion(reasoning, "reasoner").unwrap();
        assert_eq!(out.content, "先解场再站场");
        assert_eq!(out.model.as_deref(), Some("reasoner"));

        assert!(parse_chat_completion("not json", "m").is_err());
        assert!(parse_chat_completion(r#"{"choices":[]}"#, "m").is_err());
    }

    #[test]
    fn chat_completion_normalizes_fenced_json_or_degrades_to_plain_text() {
        let json_content = "```json\n{\"core_advice\":\"解场\",\"steps\":[\"用法术解怪\",\"再上随从\"],\"cautions\":[\"防AOE\"]}\n```";
        let body = serde_json::json!({
            "choices": [{"message": {"content": json_content}}]
        })
        .to_string();
        let out = parse_chat_completion(&body, "m").unwrap();
        assert!(out.content.contains("### 核心建议"));
        assert!(out.content.contains("1. 用法术解怪"));
        assert!(out.content.contains("- 防AOE"));

        let raw_content = "先打脸，再看情况解场。";
        let body = serde_json::json!({
            "choices": [{"message": {"content": raw_content}}]
        })
        .to_string();
        let out = parse_chat_completion(&body, "m").unwrap();
        assert_eq!(out.content, raw_content);
    }

    #[test]
    fn live_prompt_uses_neutral_side_labels_and_never_nicknames() {
        let ctx = AiLiveContext {
            format_label: "标准".into(),
            phase_label: "正式对局".into(),
            phase: "PLAYING".into(),
            turn: 3,
            went_first: true,
            is_player_turn: true,
            local_mulligan_done: true,
            player: crate::game_state::ai_context::AiSideSummary {
                class_zh: "法师".into(),
                class_code: "MAGE".into(),
                hero: "吉安娜".into(),
                health: 25,
                max_health: 30,
                armor: 2,
                mana: 3,
                max_mana: 3,
                overload: 0,
                overload_owed: 0,
                hero_power: "火焰冲击（2费，本回合可用）".into(),
                weapon: "无".into(),
                board: vec![],
                hand_count: 1,
                deck_count: 20,
            },
            opponent: crate::game_state::ai_context::AiSideSummary {
                class_zh: "猎人".into(),
                class_code: "HUNTER".into(),
                hero: "雷克萨".into(),
                health: 28,
                max_health: 30,
                armor: 0,
                mana: 0,
                max_mana: 2,
                overload: 0,
                overload_owed: 0,
                hero_power: "稳固射击（2费）".into(),
                weapon: "无".into(),
                board: vec![],
                hand_count: 4,
                deck_count: 22,
            },
            player_hand: vec![crate::game_state::ai_context::AiHandCard {
                name: "火球术".into(),
                cost: 4,
                stats: String::new(),
                text: "造成6点伤害。".into(),
            }],
            opponent_hand: vec![],
            player_played: vec![],
            opponent_played: vec![],
            player_deck_summary: vec![],
            active_secrets: vec![],
            discover_pool: vec![],
            game_format: "STANDARD".into(),
            opponent_class: "HUNTER".into(),
        };
        let prompt = render_live_prompt(&ctx, "注意留解牌", Some("1. 快攻猎"));
        assert!(prompt.contains("我方"));
        assert!(prompt.contains("对手"));
        assert!(prompt.contains("火球术"));
        assert!(prompt.contains("注意留解牌"));
        assert!(prompt.contains("快攻猎"));
        assert!(prompt.contains("推荐步骤"));
    }

    fn sample_snapshot(turn: i32, player_played: Vec<String>) -> CompactRoundState {
        CompactRoundState {
            phase: "PLAYING".into(),
            turn,
            is_player_turn: true,
            player: CompactSide {
                class_code: "MAGE".into(),
                hero: "吉安娜".into(),
                health: 30,
                armor: 0,
                mana: turn.min(10),
                max_mana: turn.min(10),
                overload: 0,
                overload_owed: 0,
                hero_power: "火焰冲击".into(),
                weapon: "无".into(),
                board: vec!["测试随从 2/3".into()],
                hand_count: 2,
                deck_count: 25,
            },
            opponent: CompactSide {
                class_code: "HUNTER".into(),
                hero: "雷克萨".into(),
                health: 30,
                armor: 0,
                mana: 0,
                max_mana: turn.min(10),
                overload: 0,
                overload_owed: 0,
                hero_power: "稳固射击".into(),
                weapon: "无".into(),
                board: vec![],
                hand_count: 4,
                deck_count: 26,
            },
            player_hand: vec!["火球术（4费）".into()],
            player_played,
            opponent_played: vec![],
            secrets: vec![],
        }
    }

    #[test]
    fn timeline_collector_records_mulligan_turn_and_result() {
        let mut collector = TimelineCollector::default();
        let mut mulligan = sample_snapshot(0, vec![]);
        mulligan.phase = "MULLIGAN".into();
        mulligan.player_hand = vec!["火球术（4费）".into(), "寒冰箭（2费）".into()];
        collector.observe_step("BEGIN_MULLIGAN", mulligan.clone());
        collector.observe_step("MAIN_READY", sample_snapshot(1, vec![]));
        collector.observe_step("MAIN_READY", sample_snapshot(2, vec!["火球术".into()]));
        let rec = MatchRecord {
            id: "m1".into(),
            deck_id: None,
            deck_name: Some("测试卡组".into()),
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            opponent_name: Some("Secret#1234".into()),
            game_format: "STANDARD".into(),
            result: "WIN".into(),
            went_first: true,
            turns: 2,
            duration_sec: 120,
            played_at: 1000,
            recording: None,
        };
        let doc = collector.finish(sample_snapshot(2, vec!["火球术".into(), "火球术".into()]), &rec);
        assert_eq!(doc.result.as_deref(), Some("WIN"));
        assert_eq!(doc.total_turns, 2);
        assert!(doc.mulligan_summary.contains("起手"));
        assert_eq!(doc.rounds.len(), 2);
        assert!(doc.rounds[1].plays_since_previous.iter().any(|p| p.contains("火球术")));
        let json = serialize_timeline_capped(doc.clone());
        assert!(!json.contains("Secret#1234"));
        assert!(json.len() <= MAX_TIMELINE_BYTES);
    }

    #[test]
    fn timeline_serialization_is_capped_to_64kb_and_stays_valid_json() {
        let mut collector = TimelineCollector::default();
        for turn in 1..=120 {
            let mut snap = sample_snapshot(turn, vec![format!("超长卡牌名称{}", "测".repeat(200))]);
            snap.player.board = (0..20).map(|i| format!("随从{} {}", i, "x".repeat(300))).collect();
            snap.player_hand = (0..20).map(|i| format!("手牌{} {}", i, "y".repeat(300))).collect();
            collector.observe_step("MAIN_READY", snap);
        }
        let rec = MatchRecord {
            id: "m2".into(),
            deck_id: None,
            deck_name: None,
            player_class: "MAGE".into(),
            opponent_class: "HUNTER".into(),
            opponent_name: None,
            game_format: "STANDARD".into(),
            result: "LOSS".into(),
            went_first: false,
            turns: 120,
            duration_sec: 600,
            played_at: 1000,
            recording: None,
        };
        let doc = collector.finish(sample_snapshot(120, vec![]), &rec);
        let json = serialize_timeline_capped(doc);
        assert!(json.len() <= MAX_TIMELINE_BYTES, "serialized size {}", json.len());
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value.get("result").and_then(|v| v.as_str()), Some("LOSS"));
        assert_eq!(value.get("truncated").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn extra_prompt_is_truncated_to_600_chars() {
        let long = "字".repeat(800);
        let cut = truncate_extra_prompt(&long);
        assert_eq!(cut.chars().count(), 600);
    }
}
