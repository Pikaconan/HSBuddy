use crate::models::{NewsBrowserStatus, NewsFeedSnapshot, NewsItem};
use crate::{app_log, AppState};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{Datelike, Local, TimeZone};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, WebviewBuilder,
    WebviewUrl,
};

pub const NEWS_WEBVIEW_LABEL: &str = "news_browser";
pub const NEWS_CACHE_TTL_SECS: i64 = 15 * 60;
pub const NEWS_IDLE_RELEASE_SECS: u64 = 120;

const NEWS_INJECT_JS: &str = include_str!("../assets/news_inject.js");

pub const BLIZZARD_NEWS_URL: &str = "https://hs.blizzard.cn/news/";
pub const IYINGDI_HS_URL: &str = "https://www.iyingdi.com/tz/tag/17";
pub const DASHEN_HS_SQUARE_ID: &str = "5bed591cd545681d1421bd58";
pub const DASHEN_HS_URL: &str = "https://ds.163.com/square/5bed591cd545681d1421bd58";

pub fn normalize_news_source(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "blizzard" | "official" | "cn" => "blizzard",
        "iyingdi" | "yingdi" => "iyingdi",
        "dashen" | "163" | "netease" => "dashen",
        _ => "blizzard",
    }
}

pub fn default_source_url(source: &str) -> &'static str {
    match normalize_news_source(source) {
        "iyingdi" => IYINGDI_HS_URL,
        "dashen" => DASHEN_HS_URL,
        _ => BLIZZARD_NEWS_URL,
    }
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn is_news_site_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "hs.blizzard.cn"
        || h.ends_with(".blizzard.cn")
        || h == "iyingdi.com"
        || h.ends_with(".iyingdi.com")
        || h == "ds.163.com"
        || h.ends_with(".ds.163.com")
}

/// Hosts allowed inside the embedded news WebView (the 3 news sites + their login/captcha helpers).
pub fn is_allowed_news_url(url: &Url) -> bool {
    match url.scheme() {
        "about" | "blob" | "data" => return true,
        "https" | "http" => {}
        _ => return false,
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    is_news_site_host(&h)
        || h == "reg.163.com"
        || h.ends_with(".reg.163.com")
        || h == "id.163.com"
        || h == "urs.163.com"
        || h.ends_with(".urs.163.com")
        || h.ends_with(".dun.163.com")
        || h.ends_with(".geetest.com")
        || h.ends_with(".gtimg.com")
        || h == "h5.ds.163.com"
        || h == "act.ds.163.com"
}

fn open_url_in_system_browser(raw_url: &str) -> Result<(), String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|e| format!("无效链接: {}", e))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持打开 http/https 链接".to_string());
    }
    let target = parsed.to_string();
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &target])
            .spawn()
            .map_err(|e| format!("无法打开系统浏览器: {}", e))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        Err("当前系统暂不支持外部打开".to_string())
    }
}

#[derive(Default)]
struct NewsRuntimeState {
    visible: bool,
    current_url: String,
    page_title: String,
    idle_since: Option<Instant>,
}

impl NewsRuntimeState {
    fn should_release(&mut self, in_game: bool, now: Instant) -> bool {
        if self.visible && !in_game {
            self.idle_since = None;
            return false;
        }
        let since = *self.idle_since.get_or_insert(now);
        now.saturating_duration_since(since) >= Duration::from_secs(NEWS_IDLE_RELEASE_SECS)
    }
}

static NEWS_RUNTIME: Lazy<Mutex<NewsRuntimeState>> =
    Lazy::new(|| Mutex::new(NewsRuntimeState::default()));
static NEWS_CREATE_LOCK: Lazy<tokio::sync::Mutex<()>> =
    Lazy::new(|| tokio::sync::Mutex::new(()));

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedNewsBridge {
    OpenExternal { url: String },
    PageMeta { data_b64: String },
}

pub fn parse_news_bridge_url(url: &Url) -> Option<ParsedNewsBridge> {
    if url.scheme() != "hsbuddy-news" {
        return None;
    }
    let action = url.host_str()?.to_ascii_lowercase();
    match action.as_str() {
        "open-external" => {
            for (k, v) in url.query_pairs() {
                if k == "u" && !v.trim().is_empty() {
                    return Some(ParsedNewsBridge::OpenExternal {
                        url: v.into_owned(),
                    });
                }
            }
            None
        }
        "page-meta" => {
            for (k, v) in url.query_pairs() {
                if k == "d" && !v.trim().is_empty() {
                    return Some(ParsedNewsBridge::PageMeta {
                        data_b64: v.into_owned(),
                    });
                }
            }
            None
        }
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
struct RawPageMetaPayload {
    #[serde(default)]
    u: String,
    #[serde(default)]
    t: String,
}

async fn handle_news_bridge_action(app: AppHandle, action: ParsedNewsBridge) {
    match action {
        ParsedNewsBridge::OpenExternal { url } => {
            let _ = open_url_in_system_browser(&url);
        }
        ParsedNewsBridge::PageMeta { data_b64 } => {
            let Ok(bytes) = URL_SAFE_NO_PAD.decode(data_b64.trim()) else {
                return;
            };
            let Ok(meta) = serde_json::from_slice::<RawPageMetaPayload>(&bytes) else {
                return;
            };
            {
                let mut rt = NEWS_RUNTIME.lock().unwrap();
                if !meta.u.trim().is_empty() {
                    rt.current_url = meta.u.trim().to_string();
                }
                if !meta.t.trim().is_empty() {
                    rt.page_title = meta.t.trim().to_string();
                }
            }
            let st = get_news_status(&app).await;
            let _ = app.emit("news-status-updated", &st);
            // Push authoritative current app theme + news_dark_web whenever a page finishes loading
            // so cross-article navigations never revert to stale initialization_script config.
            let _ = eval_news_action(&app, "sync_config").await;
        }
    }
}

fn build_news_config_json(app: &AppHandle) -> String {
    static CFG_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let (seq, theme_mode, news_dark_web) = {
        let state = app.state::<AppState>();
        let s = state.settings.lock().unwrap();
        let seq = CFG_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        (seq, s.theme_mode.clone(), s.news_dark_web)
    };
    // For "dark"/"light", pass an explicit boolean. For "system", pass `null` so `news_inject.js`
    // uses WebView2's own `matchMedia('(prefers-color-scheme: dark)')` — avoiding Tauri/Win32
    // `window.theme()` falsely returning `Light` when `set_theme(None)` is active in system mode.
    let app_is_dark: Option<bool> = match theme_mode.as_str() {
        "dark" => Some(true),
        "light" => Some(false),
        _ => None,
    };
    serde_json::json!({
        "seq": seq,
        "themeMode": theme_mode,
        "appIsDark": app_is_dark,
        "newsDarkWeb": news_dark_web,
    })
    .to_string()
}

fn build_news_init_script(app: &AppHandle) -> String {
    let init_cfg = build_news_config_json(app);
    NEWS_INJECT_JS.replace("__HSBUDDY_NEWS_CONFIG__", &init_cfg)
}

// ==================== HTML Entity Decoding & Pure Rust HTTP Parsers ====================

fn decode_html_entities(input: &str) -> String {
    let mut s = input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&mdash;", "—")
        .replace("&middot;", "·");

    static DEC_ENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#(\d+);").unwrap());
    static HEX_ENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#[xX]([0-9a-fA-F]+);").unwrap());

    s = DEC_ENT
        .replace_all(&s, |caps: &regex::Captures| {
            caps.get(1)
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned();

    s = HEX_ENT
        .replace_all(&s, |caps: &regex::Captures| {
            caps.get(1)
                .and_then(|m| u32::from_str_radix(m.as_str(), 16).ok())
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_else(|| caps[0].to_string())
        })
        .into_owned();

    s
}

fn strip_html_tags(input: &str) -> String {
    static TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]+>").unwrap());
    static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
    let no_tags = TAG_RE.replace_all(input, " ");
    let decoded = decode_html_entities(&no_tags);
    WS_RE.replace_all(&decoded, " ").trim().to_string()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut iter = s.chars();
    let collected: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{}…", collected.trim_end())
    } else {
        collected
    }
}

fn normalize_url_with_base(raw: &str, base: &str) -> Option<String> {
    let trimmed = decode_html_entities(raw.trim());
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("//") {
        return Some(format!("https:{}", trimmed));
    }
    if let Ok(u) = Url::parse(&trimmed) {
        return Some(u.to_string());
    }
    Url::parse(base)
        .ok()
        .and_then(|b| b.join(&trimmed).ok())
        .map(|u| u.to_string())
}

fn format_timestamp_zh(unix_secs: i64) -> Option<String> {
    if unix_secs <= 0 {
        return None;
    }
    let now = now_unix_secs();
    let diff = now - unix_secs;
    if (0..3600).contains(&diff) {
        return Some(format!("{}分钟前", (diff / 60).max(1)));
    }
    if (0..86400).contains(&diff) {
        return Some(format!("{}小时前", diff / 3600));
    }
    let dt = Local.timestamp_opt(unix_secs, 0).single()?;
    let cur_year = Local::now().year();
    if dt.year() == cur_year {
        Some(dt.format("%m-%d").to_string())
    } else {
        Some(dt.format("%Y-%m-%d").to_string())
    }
}

pub fn parse_blizzard_news_html(html: &str) -> Vec<NewsItem> {
    static ITEM_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<a\s+([^>]*class="[^"]*\barticle-item\b[^"]*"[^>]*)>(.*?)</a>"#).unwrap()
    });
    static HREF_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"href="([^"]+)""#).unwrap());
    static NEWSID_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"data-newsid="([^"]+)""#).unwrap());
    static IMG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<img[^>]+src="([^"]+)""#).unwrap());
    static TITLE_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*\btitle\b[^"]*"[^>]*>(.*?)</div>"#).unwrap()
    });
    static DESC_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<p[^>]*class="[^"]*\bdesc\b[^"]*"[^>]*>(.*?)</p>"#).unwrap()
    });
    static DATE_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*\bdate\b[^"]*"([^>]*)>(.*?)</div>"#).unwrap()
    });
    static TS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"data-timestamp="(\d+)""#).unwrap());
    static TIME_ATTR_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"data-time="([^"]+)""#).unwrap());

    let mut items = Vec::new();
    let mut seen = HashSet::new();

    for cap in ITEM_RE.captures_iter(html) {
        let attrs = &cap[1];
        let inner = &cap[2];
        let Some(href_raw) = HREF_RE
            .captures(attrs)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
        else {
            continue;
        };
        let Some(url) = normalize_url_with_base(href_raw, BLIZZARD_NEWS_URL) else {
            continue;
        };
        let news_id = NEWSID_RE
            .captures(attrs)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| url.clone());
        let id = format!("blizzard:{}", news_id);
        if !seen.insert(id.clone()) {
            continue;
        }

        let title = TITLE_RE
            .captures(inner)
            .map(|c| strip_html_tags(&c[1]))
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let summary = DESC_RE
            .captures(inner)
            .map(|c| strip_html_tags(&c[1]))
            .unwrap_or_default();
        let cover_image = IMG_RE
            .captures(inner)
            .and_then(|c| c.get(1))
            .and_then(|m| normalize_url_with_base(m.as_str(), BLIZZARD_NEWS_URL));

        let (published_text, published_at) = if let Some(dc) = DATE_RE.captures(inner) {
            let date_attrs = &dc[1];
            let date_text = TIME_ATTR_RE
                .captures(date_attrs)
                .map(|c| c[1].trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| strip_html_tags(&dc[2]));
            let ts = TS_RE
                .captures(date_attrs)
                .and_then(|c| c[1].parse::<i64>().ok())
                .map(|ms| if ms > 1_000_000_000_000 { ms / 1000 } else { ms });
            (
                if date_text.is_empty() {
                    None
                } else {
                    Some(date_text)
                },
                ts,
            )
        } else {
            (None, None)
        };

        let mut tags = Vec::new();
        if title.contains("补丁") {
            tags.push("补丁说明".to_string());
        } else if title.contains("黄金") || title.contains("赛") || title.contains("竞技") {
            tags.push("赛事".to_string());
        } else {
            tags.push("官方公告".to_string());
        }

        items.push(NewsItem {
            id,
            source: "blizzard".to_string(),
            title,
            summary,
            url,
            cover_image,
            author: Some("炉石传说国服官方".to_string()),
            published_text,
            published_at,
            tags,
            metrics: None,
        });
    }

    items
}

pub fn parse_iyingdi_news_html(html: &str) -> Vec<NewsItem> {
    static START_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"<a\s+href="(/tz/post/(\d+))"[^>]*class="[^"]*feed-list-rich[^"]*"[^>]*>"#)
            .unwrap()
    });
    static IMG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<img[^>]+src="([^"]+)""#).unwrap());
    static TITLE_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*\btitle\b[^"]*"[^>]*>(.*?)</div>"#).unwrap()
    });
    static DESC_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*\bdesc\b[^"]*"[^>]*>(.*?)</div>"#).unwrap()
    });
    static TAGS_BLOCK_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*\btags\b[^"]*"[^>]*>(.*?)</div>"#).unwrap()
    });
    static TAG_SPAN_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"(?s)<span[^>]*>(.*?)</span>"#).unwrap());
    static INFO_BLOCK_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?s)<div[^>]*class="[^"]*\binfo\b[^"]*"[^>]*>(.*?)</div>"#).unwrap()
    });

    let matches: Vec<(usize, usize, String, String)> = START_RE
        .captures_iter(html)
        .filter_map(|cap| {
            let whole = cap.get(0)?;
            let path = cap.get(1)?.as_str().to_string();
            let post_id = cap.get(2)?.as_str().to_string();
            Some((whole.start(), whole.end(), path, post_id))
        })
        .collect();

    let mut items = Vec::new();
    let mut seen = HashSet::new();

    for (i, &(_, body_start, ref path, ref post_id)) in matches.iter().enumerate() {
        let mut slice_end = if i + 1 < matches.len() {
            matches[i + 1].0
        } else {
            (body_start + 6000).min(html.len())
        };
        while slice_end < html.len() && !html.is_char_boundary(slice_end) {
            slice_end += 1;
        }
        let chunk = &html[body_start..slice_end];
        let id = format!("iyingdi:{}", post_id);
        if !seen.insert(id.clone()) {
            continue;
        }
        let url = format!("https://www.iyingdi.com{}", path);

        let title = TITLE_RE
            .captures(chunk)
            .map(|c| strip_html_tags(&c[1]))
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let summary = DESC_RE
            .captures(chunk)
            .map(|c| strip_html_tags(&c[1]))
            .unwrap_or_default();
        let cover_image = IMG_RE
            .captures(chunk)
            .and_then(|c| c.get(1))
            .and_then(|m| normalize_url_with_base(m.as_str(), IYINGDI_HS_URL));

        let mut tags = Vec::new();
        if let Some(tb) = TAGS_BLOCK_RE.captures(chunk) {
            for sp in TAG_SPAN_RE.captures_iter(&tb[1]) {
                let t = strip_html_tags(&sp[1]);
                if !t.is_empty() && !tags.contains(&t) {
                    tags.push(t);
                }
            }
        }
        if tags.is_empty() {
            tags.push("炉石传说".to_string());
        }

        let mut published_text: Option<String> = None;
        let mut metric_parts: Vec<String> = Vec::new();
        if let Some(ib) = INFO_BLOCK_RE.captures(chunk) {
            for sp in TAG_SPAN_RE.captures_iter(&ib[1]) {
                let txt = strip_html_tags(&sp[1]);
                if txt.is_empty() {
                    continue;
                }
                if txt.contains("点火")
                    || txt.contains("回复")
                    || txt.contains("评论")
                    || txt.contains("赞")
                {
                    metric_parts.push(txt);
                } else {
                    published_text = Some(txt);
                }
            }
        }

        items.push(NewsItem {
            id,
            source: "iyingdi".to_string(),
            title,
            summary,
            url,
            cover_image,
            author: None,
            published_text,
            published_at: None,
            tags,
            metrics: if metric_parts.is_empty() {
                None
            } else {
                Some(metric_parts.join(" · "))
            },
        });
    }

    items
}

/// Recursively locate the `VIEW_ARTICLE` ("长文推荐") module inside Dashen's `square/basic/facade` `confList`
/// and return `(query_json_string, fixed_feed_ids_csv)` for its first tab.
pub fn extract_dashen_article_module_params(facade_json: &Value) -> Option<(String, String)> {
    fn find_view_article(node: &Value) -> Option<&Value> {
        match node {
            Value::Object(map) => {
                if map.get("confType").and_then(Value::as_str) == Some("VIEW_ARTICLE") {
                    return Some(node);
                }
                for v in map.values() {
                    if let Some(found) = find_view_article(v) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Array(arr) => {
                for v in arr {
                    if let Some(found) = find_view_article(v) {
                        return Some(found);
                    }
                }
                None
            }
            _ => None,
        }
    }

    let conf_list = facade_json.pointer("/result/confList")?;
    let view_article = find_view_article(conf_list)?;
    let first_tab = view_article.get("itemList")?.as_array()?.first()?;
    let query = first_tab
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let fixed_ids = first_tab
        .get("itemList")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.get("content").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    Some((query, fixed_ids))
}

/// Parse NetEase Dashen `/v1/web/feed/basic/getFeedByIds` JSON into `NewsItem`s,
/// preserving the exact 6-article order from `ordered_ids`.
pub fn parse_dashen_feeds_by_ids_json(
    doc: &Value,
    ordered_ids: &[String],
) -> Vec<NewsItem> {
    let Some(res) = doc.get("result") else {
        return Vec::new();
    };

    let mut user_map: HashMap<String, String> = HashMap::new();
    if let Some(users) = res.get("userInfos").and_then(Value::as_array) {
        for entry in users {
            let user_obj = entry.get("user").unwrap_or(entry);
            if let (Some(uid), Some(nick)) = (
                user_obj.get("uid").and_then(Value::as_str),
                user_obj.get("nick").and_then(Value::as_str),
            ) {
                if !nick.trim().is_empty() {
                    user_map.insert(uid.to_string(), nick.trim().to_string());
                }
            }
        }
    }

    let mut feed_map: HashMap<String, NewsItem> = HashMap::new();
    let Some(feeds) = res.get("feeds").and_then(Value::as_array) else {
        return Vec::new();
    };

    for feed in feeds {
        let Some(fid) = feed.get("id").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if fid.is_empty() {
            continue;
        }
        let ftype = feed.get("type").and_then(Value::as_i64).unwrap_or(6);
        let content_val: Value = match feed.get("content") {
            Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(Value::Null),
            Some(v @ Value::Object(_)) => v.clone(),
            _ => Value::Null,
        };
        let body = content_val.get("body").unwrap_or(&Value::Null);
        let title = body
            .get("title")
            .and_then(Value::as_str)
            .map(strip_html_tags)
            .filter(|s| !s.is_empty())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }

        let long_text = body
            .get("longText")
            .and_then(Value::as_str)
            .map(strip_html_tags)
            .unwrap_or_default();
        let short_text = body
            .get("text")
            .and_then(Value::as_str)
            .map(strip_html_tags)
            .unwrap_or_default();
        let sub_title = body
            .get("subTitle")
            .and_then(Value::as_str)
            .map(strip_html_tags)
            .unwrap_or_default();

        // Prefer substantive body summary over a short text that merely repeats the title/hashtag
        let raw_summary = if !long_text.is_empty() {
            long_text
        } else if !short_text.is_empty() && !short_text.starts_with(&title) {
            short_text
        } else if !sub_title.is_empty() {
            sub_title
        } else {
            short_text
        };
        let summary = truncate_chars(&raw_summary, 120);

        let cover_image = body
            .get("media")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|m| {
                m.get("url")
                    .or_else(|| m.get("cover"))
                    .or_else(|| m.get("pic"))
                    .and_then(Value::as_str)
            })
            .and_then(|u| normalize_url_with_base(u, DASHEN_HS_URL));

        let author = feed
            .get("uid")
            .and_then(Value::as_str)
            .and_then(|uid| user_map.get(uid).cloned());

        let create_ms = feed
            .get("createTime")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let published_at = if create_ms > 1_000_000_000_000 {
            Some(create_ms / 1000)
        } else if create_ms > 1_000_000_000 {
            Some(create_ms)
        } else {
            None
        };
        let published_text = published_at.and_then(format_timestamp_zh);

        let mut metric_parts = Vec::new();
        if let Some(rec) = feed.get("record") {
            let likes = rec.get("likeCount").and_then(Value::as_i64).unwrap_or(0);
            let comments = rec.get("commentCount").and_then(Value::as_i64).unwrap_or(0);
            if likes > 0 {
                metric_parts.push(format!("{} 赞", likes));
            }
            if comments > 0 {
                metric_parts.push(format!("{} 评论", comments));
            }
        }

        let path_prefix = if ftype == 6 { "article" } else { "feed" };
        feed_map.insert(
            fid.to_string(),
            NewsItem {
                id: format!("dashen:{}", fid),
                source: "dashen".to_string(),
                title,
                summary,
                url: format!("https://ds.163.com/{}/{}/", path_prefix, fid),
                cover_image,
                author,
                published_text,
                published_at,
                tags: vec!["长文推荐".to_string()],
                metrics: if metric_parts.is_empty() {
                    None
                } else {
                    Some(metric_parts.join(" · "))
                },
            },
        );
    }

    let mut out = Vec::new();
    for id in ordered_ids {
        if let Some(item) = feed_map.remove(id) {
            out.push(item);
        }
    }
    if out.is_empty() {
        out.extend(feed_map.into_values());
    }
    out.truncate(6);
    out
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {}", e))
}

async fn fetch_dashen_http() -> Result<NewsFeedSnapshot, String> {
    let client = build_http_client()?;

    // 1. Fetch Hearthstone square facade config to locate the 「长文推荐」 (`VIEW_ARTICLE`) module
    let facade_url = format!(
        "https://inf.ds.163.com/v1/web/square/basic/facade?squareId={}",
        DASHEN_HS_SQUARE_ID
    );
    let facade_val: Value = client
        .get(&facade_url)
        .header("Referer", DASHEN_HS_URL)
        .header("Accept", "application/json, text/plain, */*")
        .send()
        .await
        .map_err(|e| format!("请求网易大神广场配置失败: {}", e))?
        .json()
        .await
        .map_err(|e| format!("解析网易大神广场配置失败: {}", e))?;

    let (query, fixed_ids) = extract_dashen_article_module_params(&facade_val)
        .ok_or_else(|| "未在网易大神炉石板块找到「长文推荐」模块".to_string())?;

    // 2. Fetch the exact 6 recommended long-article feed IDs for `.c-article-module__content`
    let rec_val: Value = client
        .get("https://inf.ds.163.com/v1/web/recommend/square/feed/custom/with-fixed-feedIds")
        .header("Referer", DASHEN_HS_URL)
        .header("Accept", "application/json, text/plain, */*")
        .query(&[
            ("count", "6"),
            ("page", "0"),
            ("squareId", DASHEN_HS_SQUARE_ID),
            ("query", query.as_str()),
            ("feedIdList", fixed_ids.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("请求网易大神长文推荐列表失败: {}", e))?
        .json()
        .await
        .map_err(|e| format!("解析网易大神长文推荐列表失败: {}", e))?;

    let ordered_ids: Vec<String> = rec_val
        .pointer("/result/feedIdList")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(6)
                .collect()
        })
        .unwrap_or_default();

    if ordered_ids.is_empty() {
        return Err("网易大神「长文推荐」暂未返回文章列表，可切换至「原网页」查看".to_string());
    }

    // 3. Hydrate the exact 6 articles with title, cover, summary, author, timestamp & metrics
    let ids_csv = ordered_ids.join(",");
    let feeds_val: Value = client
        .get("https://inf.ds.163.com/v1/web/feed/basic/getFeedByIds")
        .header("Referer", DASHEN_HS_URL)
        .header("Accept", "application/json, text/plain, */*")
        .query(&[("feedIdList", ids_csv.as_str())])
        .send()
        .await
        .map_err(|e| format!("请求网易大神长文详情失败: {}", e))?
        .json()
        .await
        .map_err(|e| format!("解析网易大神长文详情失败: {}", e))?;

    let items = parse_dashen_feeds_by_ids_json(&feeds_val, &ordered_ids);
    if items.is_empty() {
        return Err("未能解析网易大神长文内容，可切换至「原网页」查看".to_string());
    }

    Ok(NewsFeedSnapshot {
        source: "dashen".to_string(),
        source_url: DASHEN_HS_URL.to_string(),
        fetch_mode: "http".to_string(),
        updated_at: now_unix_secs(),
        items,
    })
}

async fn fetch_http_source(source: &str) -> Result<NewsFeedSnapshot, String> {
    if source == "dashen" {
        return fetch_dashen_http().await;
    }

    let url = default_source_url(source);
    let client = build_http_client()?;
    let resp = client
        .get(url)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .send()
        .await
        .map_err(|e| format!("请求资讯页面失败: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("站点返回 HTTP {}", resp.status().as_u16()));
    }
    let html = resp
        .text()
        .await
        .map_err(|e| format!("读取页面内容失败: {}", e))?;

    let items = match source {
        "blizzard" => parse_blizzard_news_html(&html),
        "iyingdi" => parse_iyingdi_news_html(&html),
        _ => Vec::new(),
    };

    if items.is_empty() {
        return Err("未能从页面解析到资讯列表，可切换至「原网页」直接浏览".to_string());
    }

    Ok(NewsFeedSnapshot {
        source: source.to_string(),
        source_url: url.to_string(),
        fetch_mode: "http".to_string(),
        updated_at: now_unix_secs(),
        items,
    })
}

pub async fn fetch_news_feed(
    app: &AppHandle,
    raw_source: &str,
    force_refresh: bool,
) -> Result<NewsFeedSnapshot, String> {
    let source = normalize_news_source(raw_source);
    let state = app.state::<AppState>();
    let now = now_unix_secs();

    let cached = state
        .storage
        .lock()
        .ok()
        .and_then(|s| s.get_news_feed(source).ok().flatten());

    if !force_refresh {
        if let Some(ref snap) = cached {
            // Treat legacy non-http Dashen cache (e.g. old 10-item WebView scrape) as stale so it
            // immediately refreshes to the exact 6 「长文推荐」 articles via pure HTTP.
            let valid_cache = source != "dashen"
                || (snap.fetch_mode == "http" && snap.items.len() <= 6);
            if !snap.items.is_empty()
                && valid_cache
                && (now - snap.updated_at).abs() < NEWS_CACHE_TTL_SECS
            {
                let mut out = snap.clone();
                out.fetch_mode = "cache".to_string();
                return Ok(out);
            }
        }
    }

    match fetch_http_source(source).await {
        Ok(snap) => {
            if let Ok(storage) = state.storage.lock() {
                let _ = storage.save_news_feed(&snap);
            }
            let _ = app.emit("news-feed-updated", &snap);
            Ok(snap)
        }
        Err(err) => {
            app_log::warn("news", format!("HTTP fetch for {} failed: {}", source, err));
            if let Some(mut stale) = cached {
                if !stale.items.is_empty() {
                    stale.fetch_mode = "cache".to_string();
                    return Ok(stale);
                }
            }
            Err(err)
        }
    }
}

// ==================== Child WebView Lifecycle (Shared WebView2 Environment) ====================

async fn ensure_news_webview_loaded(app: &AppHandle, target_url: &str) -> Result<bool, String> {
    let _guard = NEWS_CREATE_LOCK.lock().await;
    if app.get_webview(NEWS_WEBVIEW_LABEL).is_some() {
        return Ok(false);
    }
    let parsed_url = Url::parse(target_url.trim())
        .ok()
        .filter(is_allowed_news_url)
        .unwrap_or_else(|| Url::parse(BLIZZARD_NEWS_URL).unwrap());

    let main_window = app
        .get_window("main")
        .ok_or_else(|| "主窗口未找到".to_string())?;

    let init_script = build_news_init_script(app);

    let app_for_nav = app.clone();
    // Intentionally omit `.data_directory(...)` so `news_browser` shares the main app's
    // already-running WebView2 Browser/GPU/Network processes (zero duplicate base process tree),
    // while remaining strictly isolated with zero Tauri IPC capabilities per `capabilities/default.json`.
    let builder = WebviewBuilder::new(NEWS_WEBVIEW_LABEL, WebviewUrl::External(parsed_url.clone()))
        .initialization_script(&init_script)
        .on_navigation(move |url| {
            if let Some(bridge) = parse_news_bridge_url(url) {
                let app_clone = app_for_nav.clone();
                tauri::async_runtime::spawn(async move {
                    handle_news_bridge_action(app_clone, bridge).await;
                });
                return false;
            }
            if !is_allowed_news_url(url) {
                if matches!(url.scheme(), "http" | "https") {
                    let _ = open_url_in_system_browser(url.as_str());
                }
                return false;
            }
            if matches!(url.scheme(), "http" | "https") {
                let url_str = url.to_string();
                let app_clone = app_for_nav.clone();
                tauri::async_runtime::spawn(async move {
                    {
                        let mut rt = NEWS_RUNTIME.lock().unwrap();
                        if rt.current_url != url_str {
                            rt.current_url = url_str.clone();
                        }
                    }
                    let st = get_news_status(&app_clone).await;
                    let _ = app_clone.emit("news-status-updated", &st);
                    // Sync live theme after navigation commits so new pages always match current app theme
                    tokio::time::sleep(Duration::from_millis(180)).await;
                    let _ = eval_news_action(&app_clone, "sync_config").await;
                    tokio::time::sleep(Duration::from_millis(450)).await;
                    let _ = eval_news_action(&app_clone, "sync_config").await;
                });
            }
            true
        });

    let wv = main_window
        .add_child(
            builder,
            LogicalPosition::new(-20000.0, 0.0),
            LogicalSize::new(1280.0, 900.0),
        )
        .map_err(|e| format!("创建内置资讯浏览器失败: {}", e))?;

    let _ = wv.hide();
    {
        let mut rt = NEWS_RUNTIME.lock().unwrap();
        rt.current_url = parsed_url.to_string();
        rt.visible = false;
    }
    app_log::info(
        "news",
        format!("Lazily created shared-env news_browser at {}", parsed_url),
    );
    Ok(true)
}

pub async fn sync_news_webview(
    app: &AppHandle,
    visible: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    url: Option<String>,
) -> Result<NewsBrowserStatus, String> {
    if !visible {
        if let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) {
            let _ = wv.hide();
            let _ = wv.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(0.0, 0.0).into(),
            });
            let mut rt = NEWS_RUNTIME.lock().unwrap();
            rt.visible = false;
            if rt.idle_since.is_none() {
                rt.idle_since = Some(Instant::now());
            }
        }
        return Ok(get_news_status(app).await);
    }

    if width < 20.0 || height < 20.0 {
        if let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) {
            let _ = wv.hide();
        }
        return Ok(get_news_status(app).await);
    }

    let initial_url = url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(BLIZZARD_NEWS_URL);

    let created_now = ensure_news_webview_loaded(app, initial_url).await?;

    if let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        if !created_now {
            if let Some(ref target) = url {
                let target_trim = target.trim();
                if !target_trim.is_empty() {
                    let cur = NEWS_RUNTIME.lock().unwrap().current_url.clone();
                    if cur != target_trim {
                        if let Ok(parsed) = Url::parse(target_trim) {
                            if is_allowed_news_url(&parsed) {
                                {
                                    let mut rt = NEWS_RUNTIME.lock().unwrap();
                                    rt.current_url = parsed.to_string();
                                    rt.page_title.clear();
                                }
                                let _ = wv.navigate(parsed);
                            }
                        }
                    }
                }
            }
        }

        let rect = Rect {
            position: LogicalPosition::new(x.max(0.0), y.max(0.0)).into(),
            size: LogicalSize::new(width.max(20.0), height.max(20.0)).into(),
        };
        wv.set_bounds(rect).map_err(|e| e.to_string())?;
        wv.show().map_err(|e| e.to_string())?;
        {
            let mut rt = NEWS_RUNTIME.lock().unwrap();
            rt.visible = true;
            rt.idle_since = None;
        }
        // Always push latest theme & news_dark_web when showing the WebView
        let _ = eval_news_action(app, "sync_config").await;
    }

    let st = get_news_status(app).await;
    let _ = app.emit("news-status-updated", &st);
    Ok(st)
}

pub async fn navigate_news_webview(
    app: &AppHandle,
    raw_url: &str,
) -> Result<NewsBrowserStatus, String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|e| format!("URL 格式错误: {}", e))?;
    if !is_allowed_news_url(&parsed) {
        open_url_in_system_browser(parsed.as_str())?;
        return Ok(get_news_status(app).await);
    }
    let clean = parsed.to_string();
    if let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        {
            let mut rt = NEWS_RUNTIME.lock().unwrap();
            rt.current_url = clean;
            rt.page_title.clear();
            rt.idle_since = None;
        }
        wv.navigate(parsed).map_err(|e| e.to_string())?;
    } else {
        ensure_news_webview_loaded(app, &clean).await?;
    }
    let st = get_news_status(app).await;
    let _ = app.emit("news-status-updated", &st);
    Ok(st)
}

pub async fn eval_news_action(app: &AppHandle, action: &str) -> Result<NewsBrowserStatus, String> {
    if let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        let js = match action {
            "back" => "window.history.back();".to_string(),
            "forward" => "window.history.forward();".to_string(),
            "reload" => "window.location.reload();".to_string(),
            "sync_config" => {
                let cfg_json = build_news_config_json(app);
                let fallback_boot = NEWS_INJECT_JS.replace("__HSBUDDY_NEWS_CONFIG__", &cfg_json);
                format!(
                    "if (window.__HSBUDDY_NEWS__) {{ window.__HSBUDDY_NEWS__.setConfig({}); }} else {{ {} }}",
                    cfg_json, fallback_boot
                )
            }
            _ => return Err(format!("未知的资讯浏览器动作: {}", action)),
        };
        let _ = wv.eval(&js);
    }
    Ok(get_news_status(app).await)
}

pub async fn destroy_news_webview(app: &AppHandle) -> Result<NewsBrowserStatus, String> {
    if let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) {
        let _ = wv.close();
        app_log::info("news", "Destroyed news_browser WebView and released memory");
    }
    {
        let mut rt = NEWS_RUNTIME.lock().unwrap();
        rt.visible = false;
        rt.page_title.clear();
        rt.idle_since = None;
    }
    let st = get_news_status(app).await;
    let _ = app.emit("news-status-updated", &st);
    Ok(st)
}

pub async fn open_news_external(app: &AppHandle, raw_url: Option<String>) -> Result<(), String> {
    let target = raw_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            app.get_webview(NEWS_WEBVIEW_LABEL)
                .and_then(|wv| wv.url().ok())
                .map(|u| u.to_string())
        })
        .or_else(|| {
            let u = NEWS_RUNTIME.lock().unwrap().current_url.clone();
            if u.is_empty() {
                None
            } else {
                Some(u)
            }
        })
        .unwrap_or_else(|| BLIZZARD_NEWS_URL.to_string());
    open_url_in_system_browser(&target)
}

pub async fn get_news_status(app: &AppHandle) -> NewsBrowserStatus {
    let wv_opt = app.get_webview(NEWS_WEBVIEW_LABEL);
    let active = wv_opt.is_some();
    let live_url = wv_opt.and_then(|wv| wv.url().ok()).map(|u| u.to_string());
    let rt = NEWS_RUNTIME.lock().unwrap();
    NewsBrowserStatus {
        active,
        visible: active && rt.visible,
        current_url: live_url.unwrap_or_else(|| rt.current_url.clone()),
        page_title: rt.page_title.clone(),
    }
}

/// Periodic watchdog called by the background loop: auto-destroys `news_browser`
/// after 2 minutes of inactivity while hidden OR while the player is inside a Hearthstone match.
pub fn tick_idle_release(app: &AppHandle, in_game: bool) {
    let Some(wv) = app.get_webview(NEWS_WEBVIEW_LABEL) else {
        return;
    };

    let should_release = NEWS_RUNTIME.lock().unwrap().should_release(in_game, Instant::now());

    if should_release {
        let _ = wv.close();
        {
            let mut rt = NEWS_RUNTIME.lock().unwrap();
            rt.visible = false;
            rt.page_title.clear();
            rt.idle_since = None;
        }
        app_log::info(
            "news",
            format!(
                "Auto-released idle news_browser WebView after {}s (in_game={})",
                NEWS_IDLE_RELEASE_SECS, in_game
            ),
        );
        let st = NewsBrowserStatus {
            active: false,
            visible: false,
            current_url: NEWS_RUNTIME.lock().unwrap().current_url.clone(),
            page_title: String::new(),
        };
        let _ = app.emit("news-status-updated", &st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_release_requires_two_continuous_minutes_hidden_or_in_game() {
        let mut reader = NewsRuntimeState::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        assert!(!reader.should_release(false, start));
        assert!(!reader.should_release(false, at(119)));
        assert!(reader.should_release(false, at(120)));
        reader.visible = true;
        assert!(!reader.should_release(false, at(121)));
        assert!(!reader.should_release(true, at(122)));
        assert!(!reader.should_release(true, at(241)));
        assert!(reader.should_release(true, at(242)));
        assert!(!reader.should_release(false, at(243)));
        reader.visible = false;
        assert!(!reader.should_release(false, at(244)));
    }

    #[test]
    fn test_parse_blizzard_news_html() {
        let sample = r#"
        <div class="article-container">
          <a href="https://hs.blizzard.cn/news/24323167/index.html" class="article-item" data-newsid="1322660">
            <div class="article-img">
              <img src="https://nie.res.netease.com/r/pic/20261210/test.png" alt="37.2.2补丁说明" />
            </div>
            <div class="article-content">
              <div class="title">37.2.2补丁说明</div>
              <p class="desc">查看传统对战、竞技模式和酒馆战棋的最新一波平衡性调整。</p>
              <div class="date" data-timestamp="1796922000000" data-time="2026-12-11">2026-12-11</div>
            </div>
          </a>
        </div>
        "#;
        let items = parse_blizzard_news_html(sample);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "blizzard:1322660");
        assert_eq!(items[0].title, "37.2.2补丁说明");
        assert_eq!(items[0].published_text.as_deref(), Some("2026-12-11"));
        assert_eq!(items[0].published_at, Some(1796922000));
        assert_eq!(
            items[0].cover_image.as_deref(),
            Some("https://nie.res.netease.com/r/pic/20261210/test.png")
        );
        assert_eq!(items[0].tags, vec!["补丁说明".to_string()]);
    }

    #[test]
    fn test_parse_iyingdi_news_html_with_nested_tag_anchors() {
        let sample = r#"
        <div class="block"><a href="/tz/post/5848300" target="_blank" class="block feed-list-rich">
          <div class="left"><img src="https://pic.iyingdi.com/post/cover/test.jpg" alt="旅法师营地" class="cover"></div>
          <div class="right">
            <div>
              <div class="title">炉石37.2补丁bug修复进展</div>
              <div class="desc">按照惯例，新补丁上线后必有新bug...</div>
            </div>
            <div>
              <div class="tags">
                <object><a href="/tz/tag/17"><span class="text-gray-250">炉石传说</span></a></object>
                <object><a href="/tz/tag/29"><span class="text-gray-250">竞技场</span></a></object>
              </div>
              <div class="info"><span>9 点火</span> <span class="dot"></span> <span>50 回复</span> <span class="dot"></span> <span>12月11日</span></div>
            </div>
          </div>
        </a></div>
        "#;
        let items = parse_iyingdi_news_html(sample);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "iyingdi:5848300");
        assert_eq!(items[0].url, "https://www.iyingdi.com/tz/post/5848300");
        assert_eq!(items[0].title, "炉石37.2补丁bug修复进展");
        assert_eq!(
            items[0].tags,
            vec!["炉石传说".to_string(), "竞技场".to_string()]
        );
        assert_eq!(items[0].metrics.as_deref(), Some("9 点火 · 50 回复"));
        assert_eq!(items[0].published_text.as_deref(), Some("12月11日"));
    }

    #[test]
    fn test_parse_iyingdi_news_html_utf8_boundary_safe() {
        let filler = "炉石传说模式".repeat(450);
        let sample = format!(
            r#"<div class="block"><a href="/tz/post/999999" target="_blank" class="block feed-list-rich">
            <div class="right"><div class="title">边界测试</div><div class="desc">摘要</div></div>
            </a></div>{}"#,
            filler
        );
        let items = parse_iyingdi_news_html(&sample);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "边界测试");
    }

    #[test]
    fn test_parse_dashen_facade_and_feeds_json() {
        let facade = serde_json::json!({
            "code": 200,
            "result": {
                "confList": [{
                    "confType": "VIEW_LIST",
                    "itemList": [{
                        "confType": "VIEW_ARTICLE",
                        "showName": "长文推荐",
                        "itemList": [{
                            "showName": "长文",
                            "content": "{\"feedTypes\":[6]}"
                        }]
                    }]
                }]
            }
        });
        let (query, fixed) = extract_dashen_article_module_params(&facade).unwrap();
        assert_eq!(query, "{\"feedTypes\":[6]}");
        assert_eq!(fixed, "");

        let feeds_doc = serde_json::json!({
            "code": 200,
            "result": {
                "userInfos": [
                    { "user": { "uid": "u1", "nick": "村雨不会下棋" } }
                ],
                "feeds": [
                    {
                        "id": "6b1b60c4f80e8820a527be65",
                        "uid": "u1",
                        "type": 6,
                        "createTime": 1796956338954_i64,
                        "record": { "likeCount": 63, "commentCount": 11 },
                        "content": "{\"body\":{\"title\":\"卡雷史诗级加强！【战棋一图流】\",\"text\":\"卡雷史诗级加强！\",\"longText\":\"<p>超大补丁来了！简单总结一下。</p>\",\"media\":[{\"url\":\"https://ok.166.net/test.jpg\"}]}}"
                    }
                ]
            }
        });
        let items = parse_dashen_feeds_by_ids_json(
            &feeds_doc,
            &["6b1b60c4f80e8820a527be65".to_string()],
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "卡雷史诗级加强！【战棋一图流】");
        assert_eq!(items[0].author.as_deref(), Some("村雨不会下棋"));
        assert_eq!(items[0].summary, "超大补丁来了！简单总结一下。");
        assert_eq!(
            items[0].url,
            "https://ds.163.com/article/6b1b60c4f80e8820a527be65/"
        );
        assert_eq!(items[0].metrics.as_deref(), Some("63 赞 · 11 评论"));
    }

    #[test]
    fn test_parse_news_bridge_urls() {
        let u = Url::parse("hsbuddy-news://open-external?u=https%3A%2F%2Fbilibili.com%2Fvideo%2F1")
            .unwrap();
        assert_eq!(
            parse_news_bridge_url(&u),
            Some(ParsedNewsBridge::OpenExternal {
                url: "https://bilibili.com/video/1".to_string()
            })
        );
        let allowed = Url::parse("https://ds.163.com/article/675800000/").unwrap();
        assert!(is_allowed_news_url(&allowed));
        let ext = Url::parse("https://www.bilibili.com/").unwrap();
        assert!(!is_allowed_news_url(&ext));
    }
}
