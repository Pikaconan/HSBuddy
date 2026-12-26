//! HearthLens meta cloud service.
//!
//! Pure HTTP against the `HearthLens-Data` Cloudflare Worker + KV JSON
//! contract. No embedded child WebView, no Cloudflare challenge state machine.

use crate::card_db::CardDb;
use crate::deck_code::{decode_deck_string, extract_deck_code};
use crate::models::{
    class_display_zh, Deck, MetaActionToast, MetaArchetypeItem, MetaCloudManifest, MetaCloudSlice,
    MetaDeckItem, MetaDecksSnapshot, MetaManifestResponse, MetaSliceResponse, MetaTierSnapshot,
    MulliganLookupResult, ResolvedDeckCard, SideboardGroup,
};
use crate::{app_data_root, deck_support::resolve_deck_hero_class, AppState};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, Url};
use uuid::Uuid;

/// Reserved default Cloudflare Worker origin. Intentionally empty in preview.
pub const DEFAULT_META_API_BASE_URL: &str = "https://hearthlens-data.952716224.workers.dev";
pub const META_API_ENV_VAR: &str = "HEARTHLENS_META_API_URL";
pub const MULLIGAN_SYNC_UNAVAILABLE_MSG: &str =
    "当前已移除内嵌浏览器，云端留牌同步接入中；已缓存数据仍可正常查看。";

// ==================== Cloud API base URL validation ====================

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

/// Validate and normalize the configured meta cloud API base URL.
/// Empty is allowed (unconfigured). Only `https://` is accepted in production;
/// plain HTTP is limited to local development hosts (`127.0.0.1` / `localhost`).
pub fn validate_meta_api_base_url(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Ok(String::new());
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("云端数据源地址不能包含空白或控制字符".to_string());
    }
    let lower_raw = raw.to_ascii_lowercase();
    if raw.contains('\\')
        || lower_raw.contains("%2e")
        || lower_raw.contains("%2f")
        || lower_raw.contains("%5c")
    {
        return Err("云端数据源地址路径不合法".to_string());
    }
    // Validate the raw scheme prefix and raw path segments BEFORE URL parsing.
    let is_https = raw.starts_with("https://");
    let is_http = raw.starts_with("http://");
    if !is_https && !is_http {
        return Err("云端数据源仅允许 https://（本地开发可用 http://127.0.0.1 或 http://localhost）".to_string());
    }
    let raw_path = raw_path_part(raw);
    if raw_has_dot_segments(raw_path) || raw_path.contains("/.") {
        return Err("云端数据源地址路径不合法".to_string());
    }
    let parsed = Url::parse(raw).map_err(|_| "云端数据源地址格式无效".to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    if is_https {
        if parsed.scheme() != "https" {
            return Err("云端数据源仅允许 https://（本地开发可用 http://127.0.0.1 或 http://localhost）".to_string());
        }
    } else {
        if parsed.scheme() != "http"
            || !(host.eq_ignore_ascii_case("127.0.0.1") || host.eq_ignore_ascii_case("localhost"))
        {
            return Err("云端数据源仅允许 https://（本地开发可用 http://127.0.0.1 或 http://localhost）".to_string());
        }
    }
    if host.is_empty() {
        return Err("云端数据源缺少有效主机名".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("云端数据源地址不允许包含用户凭据".to_string());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("云端数据源地址不允许包含查询串或片段".to_string());
    }
    let path = parsed.path();
    if path.split('/').any(|seg| seg == "." || seg == "..") || path.contains('\\') {
        return Err("云端数据源地址路径不合法".to_string());
    }
    Ok(raw.trim_end_matches('/').to_string())
}

fn resolve_meta_api_base_url_with_env(
    _legacy_settings_value: &str,
    env_override: Option<&str>,
) -> Result<String, String> {
    let env_raw = env_override.unwrap_or("").trim();
    let raw = if !env_raw.is_empty() {
        env_raw.to_string()
    } else {
        DEFAULT_META_API_BASE_URL.to_string()
    };
    validate_meta_api_base_url(&raw)
}

/// Resolve the effective base URL: HEARTHLENS_META_API_URL env override > official default.
/// The legacy `settings.meta_api_base_url` value is intentionally ignored to avoid locking
/// users to an old temporary source after the settings UI entry was removed.
pub fn resolve_meta_api_base_url(configured: &str) -> Result<String, String> {
    let env_override = std::env::var(META_API_ENV_VAR).ok();
    resolve_meta_api_base_url_with_env(configured, env_override.as_deref())
}

// ==================== Logical day (UTC+8 08:00 boundary) ====================

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Logical day key switching every day at 08:00 UTC+8.
pub fn logical_day_key(unix_secs: i64) -> String {
    let beijing = unix_secs + 8 * 3600;
    let days = beijing.div_euclid(86400);
    let secs_of_day = beijing.rem_euclid(86400);
    let logical_days = if secs_of_day < 8 * 3600 {
        days - 1
    } else {
        days
    };
    chrono::DateTime::<chrono::Utc>::from_timestamp(logical_days * 86400, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

pub fn is_cache_day_fresh(cached_day_key: &str, now_unix_secs: i64) -> bool {
    !cached_day_key.trim().is_empty() && cached_day_key == logical_day_key(now_unix_secs)
}

// ==================== Default slice catalog ====================

fn default_slice(
    key: &str,
    kind: &str,
    format: u32,
    rank: &str,
    period: &str,
) -> MetaCloudSlice {
    MetaCloudSlice {
        key: key.to_string(),
        kind: kind.to_string(),
        format,
        rank: rank.to_string(),
        period: period.to_string(),
        count: 0,
        updated_at: 0,
        etag: None,
        path: format!("/v1/snapshots/{key}.json"),
    }
}

pub fn default_meta_slices() -> Vec<MetaCloudSlice> {
    vec![
        default_slice("standard_d5l_3d_decks", "decks", 2, "d5l", "3d"),
        default_slice("standard_d5l_3d_meta", "meta", 2, "d5l", "3d"),
        default_slice("standard_top1k_3d_decks", "decks", 2, "top1k", "3d"),
        default_slice("standard_top1k_3d_meta", "meta", 2, "top1k", "3d"),
        default_slice("wild_d5l_3d_decks", "decks", 1, "d5l", "3d"),
        default_slice("wild_d5l_3d_meta", "meta", 1, "d5l", "3d"),
    ]
}

fn default_slice_descriptor(key: &str) -> Option<MetaCloudSlice> {
    default_meta_slices().into_iter().find(|s| s.key == key)
}

pub fn validate_slice_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || key.len() > 96
        || key.contains("..")
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("分片 key 不合法".to_string());
    }
    Ok(())
}

pub fn normalize_slice_path(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("分片路径包含非法字符".to_string());
    }
    let trimmed = raw.strip_prefix('/').unwrap_or(raw);
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") || trimmed.contains('\\')
    {
        return Err("分片路径包含非法转义".to_string());
    }
    if !trimmed.starts_with("v1/snapshots/") || !trimmed.ends_with(".json") {
        return Err("分片路径不在允许的白名单前缀内".to_string());
    }
    let file = &trimmed["v1/snapshots/".len()..trimmed.len() - ".json".len()];
    validate_slice_key(file)?;
    Ok(format!("/{trimmed}"))
}

fn kind_from_key(key: &str) -> String {
    if key.ends_with("_decks") {
        "decks".to_string()
    } else if key.ends_with("_meta") {
        "meta".to_string()
    } else {
        String::new()
    }
}

fn format_from_key(key: &str) -> u32 {
    if key.starts_with("wild_") {
        1
    } else {
        2
    }
}

fn rank_from_key(key: &str) -> String {
    if key.contains("top1k") || key.contains("top_1k") || key.contains("top1000") {
        "top1k".to_string()
    } else {
        "d5l".to_string()
    }
}

fn period_from_key(key: &str) -> String {
    if key.contains("_7d_") {
        "7d".to_string()
    } else if key.contains("_1d_") || key.contains("_24h_") {
        "1d".to_string()
    } else {
        "3d".to_string()
    }
}

// ==================== Persistent cache helpers ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetaCacheMeta {
    #[serde(default)]
    etag: Option<String>,
    /// Data logical day (`dayKey`) from the cached payload/manifest.
    #[serde(default)]
    day_key: String,
    /// Local logical day when this cache entry was fetched or validated (304/200).
    #[serde(default)]
    checked_day: String,
    #[serde(default)]
    fetched_at: i64,
    #[serde(default)]
    updated_at: i64,
    #[serde(default)]
    source_url: Option<String>,
    /// Normalized effective API base URL that owns this cache entry.
    #[serde(default)]
    api_base_url: String,
}

fn source_cache_key(base: &str) -> String {
    // FNV-1a 64-bit: deterministic across runs, no extra dependencies.
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in base.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn meta_cloud_cache_subdir(root: &Path, base: &str) -> PathBuf {
    root.join("cache").join("meta_cloud").join(source_cache_key(base))
}

fn meta_cloud_dir_for_base(app: &AppHandle, base: &str) -> PathBuf {
    meta_cloud_cache_subdir(&app_data_root(app), base)
}

fn manifest_file(dir: &Path) -> PathBuf {
    dir.join("manifest.json")
}

fn manifest_meta_file(dir: &Path) -> PathBuf {
    dir.join("manifest.meta.json")
}

fn slice_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.json"))
}

fn slice_meta_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.meta.json"))
}

async fn cache_guard(path: PathBuf) -> tokio::sync::OwnedMutexGuard<()> {
    use std::sync::{Arc, LazyLock, Mutex, Weak};
    type Lock = tokio::sync::Mutex<()>;
    static LOCKS: LazyLock<Mutex<std::collections::HashMap<PathBuf, Weak<Lock>>>> =
        LazyLock::new(Default::default);
    let lock = {
        let mut locks = LOCKS.lock().unwrap();
        locks.retain(|_, v| v.strong_count() > 0);
        let entry = locks.entry(path).or_default();
        entry.upgrade().unwrap_or_else(|| {
            let lock = Arc::new(Lock::new(()));
            *entry = Arc::downgrade(&lock);
            lock
        })
    };
    lock.lock_owned().await
}
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    crate::atomic_file::replace(path, bytes)
}

fn read_cache_meta(path: &Path) -> Option<MetaCacheMeta> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<MetaCacheMeta>(&raw).ok()
}

fn write_cache_meta(path: &Path, meta: &MetaCacheMeta) -> Result<(), String> {
    let json = serde_json::to_vec(meta).map_err(|e| e.to_string())?;
    write_atomic(path, &json)
}

// ==================== Cloud contract structs ====================

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudDeckItem {
    deck_code: String,
    #[serde(default)]
    raw_name: String,
    #[serde(default)]
    hero_class: Option<String>,
    #[serde(default)]
    winrate: Option<f64>,
    #[serde(default)]
    games: Option<u32>,
    #[serde(default)]
    avg_turns: Option<f64>,
    #[serde(default)]
    dust_cost: Option<u32>,
    #[serde(default)]
    deck_url: Option<String>,
    #[serde(default)]
    hsguru_deck_id: Option<String>,
    #[serde(default)]
    hsguru_archetype: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudMetaItem {
    #[serde(default)]
    raw_name: String,
    #[serde(default)]
    hero_class: String,
    #[serde(default)]
    tier: Option<String>,
    #[serde(default)]
    winrate: Option<f64>,
    #[serde(default)]
    popularity: Option<f64>,
    #[serde(default)]
    games: Option<u32>,
    #[serde(default)]
    archetype_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudSlicePayload {
    schema_version: u32,
    kind: String,
    key: String,
    format: u32,
    rank: String,
    period: String,
    source_url: String,
    day_key: String,
    updated_at: i64,
    items: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawManifest {
    schema_version: u32,
    source: String,
    day_key: String,
    updated_at: i64,
    slices: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawManifestSlice {
    key: String,
    kind: String,
    format: u32,
    rank: String,
    period: String,
    #[serde(default)]
    count: Option<u32>,
    #[serde(default)]
    updated_at: Option<i64>,
    #[serde(default)]
    etag: Option<String>,
    path: String,
}

struct DecodedCloudSlice {
    kind: String,
    format: u32,
    rank: String,
    period: String,
    day_key: String,
    updated_at: i64,
    source_url: String,
    decks: Option<MetaDecksSnapshot>,
    tiers: Option<MetaTierSnapshot>,
}

// ==================== Local deck decoding & catalog ====================

pub fn validate_and_extract_code(
    raw: &str,
) -> Result<(String, crate::deck_code::DecodedDeck), String> {
    let clean = extract_deck_code(raw)
        .ok_or_else(|| "无效的炉石卡组代码格式（未检测到 AAE 开头代码）".to_string())?;
    let decoded = decode_deck_string(&clean)?;
    Ok((clean, decoded))
}

static META_DECK_CATALOG: once_cell::sync::Lazy<std::sync::Mutex<MetaDeckCatalog>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(MetaDeckCatalog::default()));

#[derive(Default)]
struct MetaDeckCatalog {
    loaded: bool,
    by_code: HashMap<String, MetaDeckItem>,
}

fn catalog_cache_path(app: &AppHandle) -> PathBuf {
    crate::app_data_root(app)
        .join("cache")
        .join("meta_decks_catalog.json")
}

fn ensure_catalog_loaded(app: &AppHandle, catalog: &mut MetaDeckCatalog) {
    if catalog.loaded {
        return;
    }
    catalog.loaded = true;
    let path = catalog_cache_path(app);
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(items) = serde_json::from_str::<Vec<MetaDeckItem>>(&raw) {
            for item in items {
                if !item.deck_code.is_empty() {
                    catalog.by_code.insert(item.deck_code.clone(), item);
                }
            }
        }
    }
}

fn merge_into_meta_catalog(app: &AppHandle, incoming: &[MetaDeckItem]) {
    if incoming.is_empty() {
        return;
    }
    let to_persist: Vec<MetaDeckItem> = {
        let mut catalog = META_DECK_CATALOG.lock().unwrap();
        ensure_catalog_loaded(app, &mut catalog);
        for item in incoming {
            if item.deck_code.is_empty() {
                continue;
            }
            let merged = if let Some(prev) = catalog.by_code.get(&item.deck_code) {
                let mut next = item.clone();
                if next.hsguru_deck_id.is_none() {
                    next.hsguru_deck_id = prev.hsguru_deck_id.clone();
                }
                if next.hsguru_archetype.is_none() {
                    next.hsguru_archetype = prev.hsguru_archetype.clone();
                }
                if next.raw_name.trim().is_empty() {
                    next.raw_name = prev.raw_name.clone();
                }
                next
            } else {
                item.clone()
            };
            catalog.by_code.insert(merged.deck_code.clone(), merged);
        }
        let mut all: Vec<MetaDeckItem> = catalog.by_code.values().cloned().collect();
        if all.len() > 300 {
            all.sort_by(|a, b| {
                b.hsguru_deck_id
                    .is_some()
                    .cmp(&a.hsguru_deck_id.is_some())
                    .then_with(|| b.games.unwrap_or(0).cmp(&a.games.unwrap_or(0)))
            });
            all.truncate(300);
            catalog.by_code = all
                .iter()
                .map(|d| (d.deck_code.clone(), d.clone()))
                .collect();
        }
        all
    };

    let path = catalog_cache_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(&to_persist) {
        let _ = write_atomic(&path, json.as_bytes());
    }
}

// ==================== HSGuru helpers / translation ====================

pub fn normalize_mulligan_rank(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top_legend" => "top_legend",
        "top_5k" => "top_5k",
        "legend" => "legend",
        "diamond_4to1" => "diamond_4to1",
        "bronze_plat" => "bronze_plat",
        "all" => "all",
        _ => "diamond_to_legend",
    }
}

/// Extract numeric HSGuru deck ID (e.g. `43673340`) from a raw ID, `/deck/43673340`, or
/// `/card-stats?deck_id=43673340&format=2`.
pub fn extract_hsguru_deck_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() >= 4 && trimmed.len() <= 12 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some(trimmed.to_string());
    }
    if let Ok(url) = Url::parse(trimmed) {
        for (k, v) in url.query_pairs() {
            if (k == "deck_id" || k == "highlight_deck")
                && v.len() >= 4
                && v.len() <= 12
                && v.chars().all(|c| c.is_ascii_digit())
            {
                return Some(v.into_owned());
            }
        }
        if let Some(segs) = url.path_segments() {
            let parts: Vec<&str> = segs.collect();
            for win in parts.windows(2) {
                if win[0].eq_ignore_ascii_case("deck")
                    && win[1].len() >= 4
                    && win[1].len() <= 12
                    && win[1].chars().all(|c| c.is_ascii_digit())
                {
                    return Some(win[1].to_string());
                }
            }
        }
    }
    None
}

pub fn extract_hsguru_archetype(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    for (k, v) in url.query_pairs() {
        if matches!(
            k.as_ref(),
            "archetype" | "player_deck_archetype[]" | "player_deck_archetype"
        ) && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

pub fn build_mulligan_source_key(
    deck_id_num: Option<&str>,
    archetype: Option<&str>,
) -> Option<String> {
    if let Some(did) = deck_id_num.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(format!("deck:{}", did));
    }
    if let Some(arch) = archetype.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(format!("arch:{}", arch));
    }
    None
}

/// Construct an official HSGuru `/card-stats` URL for a given deck/archetype, format, rank bracket,
/// coin state, and optional opponent class.
pub fn build_card_stats_url(
    deck_id_num: Option<&str>,
    archetype: Option<&str>,
    format: u32,
    rank_bracket: &str,
    coin_mode: &str,
    opponent_class: &str,
) -> Option<String> {
    let mut url = Url::parse("https://www.hsguru.com/card-stats").ok()?;
    let rank = normalize_mulligan_rank(rank_bracket);
    {
        let mut qp = url.query_pairs_mut();
        if let Some(did) = deck_id_num.map(str::trim).filter(|s| !s.is_empty()) {
            qp.append_pair("deck_id", did);
        } else if let Some(arch) = archetype.map(str::trim).filter(|s| !s.is_empty()) {
            qp.append_pair("archetype", arch);
        } else {
            return None;
        }
        qp.append_pair("format", if format == 1 { "1" } else { "2" });
        qp.append_pair("rank", rank);
        match coin_mode {
            "first" => {
                qp.append_pair("player_has_coin", "no");
            }
            "coin" => {
                qp.append_pair("player_has_coin", "yes");
            }
            _ => {}
        }
        let opp_up = opponent_class.trim().to_uppercase();
        if !opp_up.is_empty() && opp_up != "ALL" && opp_up != "NEUTRAL" {
            qp.append_pair("opponent_class", &opp_up);
        }
    }
    Some(url.to_string())
}

fn extract_meta_deck_identity(meta: &MetaDeckItem) -> (Option<String>, Option<String>) {
    let did = meta
        .hsguru_deck_id
        .clone()
        .or_else(|| meta.deck_url.as_deref().and_then(extract_hsguru_deck_id));
    let arch = meta
        .hsguru_archetype
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| meta.deck_url.as_deref().and_then(extract_hsguru_archetype))
        .or_else(|| {
            let trimmed = meta.raw_name.trim();
            if !trimmed.is_empty() {
                Some(trimmed.to_string())
            } else {
                None
            }
        });
    (did, arch)
}

pub fn match_deck_to_items<'a>(
    deck: &Deck,
    items: impl IntoIterator<Item = &'a MetaDeckItem>,
) -> (Option<String>, Option<String>) {
    let candidates: Vec<&MetaDeckItem> = items.into_iter().collect();
    if let Some(exact) = candidates.iter().find(|d| d.deck_code == deck.deck_code) {
        let (did, arch) = extract_meta_deck_identity(exact);
        if did.is_some() || arch.is_some() {
            return (did, arch);
        }
    }

    let mut local_counts: HashMap<u32, u32> = HashMap::new();
    for c in &deck.cards {
        if c.sideboard_owner.is_none() {
            *local_counts.entry(c.dbf_id).or_insert(0) += c.count;
        }
    }
    if local_counts.is_empty() {
        return (None, None);
    }

    let mut best: Option<(u32, bool, Option<String>, Option<String>)> = None;
    for meta in candidates {
        if !meta.hero_class.eq_ignore_ascii_case(&deck.hero_class) || meta.format != deck.format {
            continue;
        }
        let (did, arch) = extract_meta_deck_identity(meta);
        if did.is_none() && arch.is_none() {
            continue;
        }
        let mut overlap = 0u32;
        for c in &meta.cards {
            if let Some(&lc) = local_counts.get(&c.dbf_id) {
                overlap += lc.min(c.count);
            }
        }
        if overlap >= 22 {
            let has_did = did.is_some();
            let better = best
                .as_ref()
                .map(|(b_ov, b_did, _, _)| overlap > *b_ov || (overlap == *b_ov && has_did && !*b_did))
                .unwrap_or(true);
            if better {
                best = Some((overlap, has_did, did, arch));
            }
        }
    }

    match best {
        Some((_, _, did, arch)) => (did, arch),
        None => (None, None),
    }
}

pub fn match_deck_to_hsguru(
    deck: &Deck,
    snapshot: &MetaDecksSnapshot,
) -> (Option<String>, Option<String>) {
    match_deck_to_items(deck, snapshot.decks.iter())
}

fn infer_hero_class_from_text(hint: Option<&str>, raw_name: &str) -> String {
    let candidates = [hint.unwrap_or(""), raw_name];
    for text in candidates {
        let lower = text.to_ascii_lowercase();
        if lower.contains("death knight")
            || lower.contains("deathknight")
            || lower.ends_with(" dk")
            || lower == "dk"
        {
            return "DEATHKNIGHT".to_string();
        }
        if lower.contains("demon hunter")
            || lower.contains("demonhunter")
            || lower.ends_with(" dh")
            || lower == "dh"
        {
            return "DEMONHUNTER".to_string();
        }
        for (needle, cls) in [
            ("warrior", "WARRIOR"),
            ("shaman", "SHAMAN"),
            ("rogue", "ROGUE"),
            ("paladin", "PALADIN"),
            ("hunter", "HUNTER"),
            ("druid", "DRUID"),
            ("warlock", "WARLOCK"),
            ("mage", "MAGE"),
            ("priest", "PRIEST"),
        ] {
            if lower.contains(needle) {
                return cls.to_string();
            }
        }
    }
    "NEUTRAL".to_string()
}

fn normalize_tier(raw_tier: Option<&str>, winrate: Option<f64>) -> String {
    if let Some(t) = raw_tier {
        let up = t.trim().to_uppercase();
        if up.contains('1') || up == "S" {
            return "T1".to_string();
        }
        if up.contains('2') || up == "A" {
            return "T2".to_string();
        }
        if up.contains('3') || up == "B" {
            return "T3".to_string();
        }
        if up.contains('4') || up == "C" || up == "D" {
            return "T4".to_string();
        }
    }
    match winrate {
        Some(w) if w >= 54.0 => "T1".to_string(),
        Some(w) if w >= 51.0 => "T2".to_string(),
        Some(w) if w >= 48.0 => "T3".to_string(),
        _ => "T4".to_string(),
    }
}

fn rarity_dust(rarity: &str) -> u32 {
    match rarity.to_uppercase().as_str() {
        "COMMON" => 40,
        "RARE" => 100,
        "EPIC" => 400,
        "LEGENDARY" => 1600,
        _ => 0,
    }
}

fn modifier_to_zh(token: &str) -> Option<&'static str> {
    match token.to_ascii_lowercase().as_str() {
        "aggro" => Some("快攻"),
        "control" => Some("控制"),
        "midrange" => Some("中速"),
        "combo" => Some("组合技"),
        "tempo" => Some("节奏"),
        "miracle" => Some("奇迹"),
        "reno" | "highlander" | "singleton" => Some("宇宙"),
        "rainbow" => Some("彩虹"),
        "elemental" => Some("元素"),
        "dragon" => Some("龙"),
        "mech" => Some("机械"),
        "murloc" => Some("鱼人"),
        "pirate" => Some("海盗"),
        "beast" => Some("野兽"),
        "demon" => Some("恶魔"),
        "undead" => Some("亡灵"),
        "naga" => Some("纳迦"),
        "totem" => Some("图腾"),
        "draenei" => Some("德莱尼"),
        "secret" => Some("奥秘"),
        "spell" => Some("法术"),
        "big" => Some("大哥"),
        "handbuff" => Some("污手"),
        "buff" => Some("增益"),
        "burn" => Some("直伤"),
        "ramp" => Some("跳费"),
        "token" => Some("超生"),
        "zoo" => Some("动物园"),
        "pain" => Some("自残"),
        "plague" => Some("疫病"),
        "blood" => Some("鲜血"),
        "frost" => Some("冰霜"),
        "unholy" => Some("邪恶"),
        "starship" => Some("星舰"),
        "zerg" => Some("虫族"),
        "protoss" => Some("星灵"),
        "terran" => Some("人族"),
        "discover" => Some("发现"),
        "location" => Some("地标"),
        "weapon" => Some("武器"),
        "enrage" => Some("激怒"),
        "taunt" => Some("嘲讽"),
        "deathrattle" => Some("亡语"),
        "battlecry" => Some("战吼"),
        "overheal" => Some("过量治疗"),
        "shadow" => Some("暗影"),
        "holy" => Some("神圣"),
        "nature" => Some("自然"),
        "fire" => Some("火焰"),
        "arcane" => Some("奥术"),
        "fel" => Some("邪能"),
        "asteroid" => Some("小行星"),
        "libram" => Some("圣契"),
        "imbue" => Some("灌注"),
        "leech" => Some("水蛭"),
        "cycle" => Some("过牌"),
        "mill" => Some("爆牌"),
        "otk" => Some("OTK"),
        "quest" => Some("任务"),
        "even" => Some("偶数"),
        "odd" => Some("奇数"),
        "freeze" => Some("冰"),
        "fatigue" => Some("疲劳"),
        "sludge" => Some("淤泥"),
        "excavate" => Some("发掘"),
        "egg" => Some("蛋"),
        "cube" => Some("魔块"),
        "wheel" => Some("轮盘"),
        "treant" => Some("树人"),
        "swarm" | "flood" => Some("铺场"),
        "menagerie" => Some("馆长"),
        "shopper" => Some("橱窗"),
        "armor" => Some("叠甲"),
        "zarimi" => Some("扎里米"),
        "dungar" => Some("杜加尔"),
        "odyn" => Some("奥丁"),
        "lynessa" => Some("莱妮莎"),
        "nebula" => Some("星云"),
        "hydration" => Some("补水"),
        "drunk" => Some("醉酒"),
        "wisp" => Some("小精灵"),
        "ashamane" => Some("阿莎曼"),
        "ursal" => Some("乌索尔"),
        "shaffar" => Some("沙法尔"),
        "cliff" => Some("跳崖"),
        "dive" => Some(""),
        _ => None,
    }
}

/// Translate an English HSGuru archetype title into crisp Chinese using both
/// built-in archetype modifiers and the local official HearthstoneJSON `enUS -> zhCN` dictionary.
pub fn translate_archetype_name(
    raw_name: &str,
    hero_class: &str,
    format: u32,
    card_db: &CardDb,
) -> String {
    let trimmed = raw_name.trim();
    let mode_zh = if format == 2 { "标准" } else { "狂野" };
    let cls_zh = class_display_zh(hero_class);
    if trimmed.is_empty() {
        return format!("{}{}", mode_zh, cls_zh);
    }
    if trimmed.chars().any(|c| ('\u{4e00}'..='\u{9fa5}').contains(&c)) {
        return trimmed.to_string();
    }
    if let Some(zh) = card_db.translate_en_card_name(trimmed) {
        return zh;
    }

    let lower = trimmed.to_ascii_lowercase();
    let class_suffixes: &[(&str, &str)] = &[
        ("death knight", "死亡骑士"),
        ("demon hunter", "恶魔猎手"),
        ("druid", "德鲁伊"),
        ("hunter", "猎人"),
        ("mage", "法师"),
        ("paladin", "圣骑士"),
        ("priest", "牧师"),
        ("rogue", "潜行者"),
        ("shaman", "萨满"),
        ("warlock", "术士"),
        ("warrior", "战士"),
        ("dk", "死骑"),
        ("dh", "恶魔猎手"),
    ];

    for &(suffix, suffix_zh) in class_suffixes {
        if lower == suffix {
            return format!("{}{}", mode_zh, suffix_zh);
        }
        if let Some(prefix_raw) = lower.strip_suffix(&format!(" {}", suffix)) {
            let prefix = prefix_raw.trim();
            if prefix.is_empty() {
                return format!("{}{}", mode_zh, suffix_zh);
            }
            if prefix == "big spell" {
                return format!("大法术{}", suffix_zh);
            }
            if prefix == "hero power" {
                return format!("技能{}", suffix_zh);
            }
            if prefix == "cliff dive" {
                return format!("跳崖{}", suffix_zh);
            }
            if let Some(m) = modifier_to_zh(prefix) {
                return format!("{}{}", m, suffix_zh);
            }
            if let Some(card_zh) = card_db.translate_en_card_name(prefix) {
                return format!("{}{}", card_zh, suffix_zh);
            }
            let words: Vec<&str> = prefix.split_whitespace().collect();
            let mut matched_any = false;
            let mut parts: Vec<String> = Vec::new();
            for w in words {
                if let Some(m) = modifier_to_zh(w) {
                    matched_any = true;
                    if !m.is_empty() {
                        parts.push(m.to_string());
                    }
                } else if let Some(card_zh) = card_db.translate_en_card_name(w) {
                    matched_any = true;
                    parts.push(card_zh);
                } else {
                    parts.push(w.to_string());
                }
            }
            if matched_any {
                return format!("{}{}", parts.join(""), suffix_zh);
            }
            return format!("{} {}", trimmed, suffix_zh);
        }
    }

    trimmed.to_string()
}

// ==================== Cloud slice decoding ====================

fn decode_cloud_decks(
    items: Vec<CloudDeckItem>,
    format: u32,
    card_db: &CardDb,
) -> Vec<MetaDeckItem> {
    let mut seen_codes: HashSet<String> = HashSet::new();
    let mut decks: Vec<MetaDeckItem> = Vec::new();

    for item in items {
        let Ok((clean_code, decoded)) = validate_and_extract_code(&item.deck_code) else {
            continue;
        };
        if !seen_codes.insert(clean_code.clone()) {
            continue;
        }
        let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
        let mut hero_class = resolve_deck_hero_class(hero_dbf_id, &decoded.cards, card_db);
        if hero_class.eq_ignore_ascii_case("NEUTRAL") {
            if let Some(hint) = item
                .hero_class
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                hero_class = hint.to_ascii_uppercase();
            }
        }

        let mut cards: Vec<ResolvedDeckCard> = Vec::new();
        let mut sideboard_by_owner: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let mut mana_curve = [0u32; 8];
        let mut total_cards = 0u32;
        let mut computed_dust = 0u32;

        for entry in &decoded.cards {
            let info = card_db.get_by_dbf(entry.dbf_id);
            if let Some(owner_dbf) = entry.sideboard_owner {
                sideboard_by_owner
                    .entry(owner_dbf)
                    .or_default()
                    .push((entry.dbf_id, entry.count));
                if let Some(ci) = info {
                    computed_dust += rarity_dust(&ci.rarity) * entry.count;
                }
                continue;
            }
            let card_id = info
                .map(|c| c.card_id.clone())
                .unwrap_or_else(|| format!("DBF_{}", entry.dbf_id));
            let resolved = ResolvedDeckCard::from_card_info(
                entry.dbf_id,
                card_id,
                format!("卡牌 #{}", entry.dbf_id),
                info,
                entry.count,
                entry.count as i32,
                false,
            );
            let bucket = resolved.cost.clamp(0, 7) as usize;
            mana_curve[bucket] += entry.count;
            total_cards += entry.count;
            computed_dust += rarity_dust(&resolved.rarity) * entry.count;
            cards.push(resolved);
        }
        cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));

        let mut sideboards: Vec<SideboardGroup> = sideboard_by_owner
            .into_iter()
            .map(|(owner_dbf_id, list)| {
                let owner_info = card_db.get_by_dbf(owner_dbf_id);
                let owner_card_id = owner_info
                    .map(|c| c.card_id.clone())
                    .unwrap_or_else(|| format!("DBF_{}", owner_dbf_id));
                let owner_name = owner_info
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| format!("侧板 #{}", owner_dbf_id));
                let mut sb_cards: Vec<ResolvedDeckCard> = list
                    .into_iter()
                    .map(|(dbf_id, count)| {
                        let info = card_db.get_by_dbf(dbf_id);
                        let cid = info
                            .map(|c| c.card_id.clone())
                            .unwrap_or_else(|| format!("DBF_{}", dbf_id));
                        ResolvedDeckCard::from_card_info(
                            dbf_id,
                            cid,
                            format!("卡牌 #{}", dbf_id),
                            info,
                            count,
                            count as i32,
                            false,
                        )
                    })
                    .collect();
                sb_cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
                SideboardGroup {
                    owner_dbf_id,
                    owner_card_id,
                    owner_name,
                    cards: sb_cards,
                }
            })
            .collect();
        sideboards.sort_by(|a, b| a.owner_name.cmp(&b.owner_name));

        let raw_name = item.raw_name.trim().to_string();
        let name_zh = translate_archetype_name(&raw_name, &hero_class, decoded.format, card_db);
        let dust_cost = item.dust_cost.filter(|&d| d > 0).unwrap_or(computed_dust);
        let hsguru_deck_id = item
            .hsguru_deck_id
            .as_deref()
            .and_then(extract_hsguru_deck_id)
            .or_else(|| item.deck_url.as_deref().and_then(extract_hsguru_deck_id));
        let hsguru_archetype = item
            .hsguru_archetype
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| item.deck_url.as_deref().and_then(extract_hsguru_archetype));

        let _ = format; // payload format is kept by the slice metadata
        decks.push(MetaDeckItem {
            id: clean_code.clone(),
            deck_code: clean_code,
            name_zh,
            raw_name,
            hero_class,
            format: decoded.format,
            winrate: item.winrate,
            games: item.games,
            avg_turns: item.avg_turns,
            dust_cost,
            deck_url: item.deck_url,
            hsguru_deck_id,
            hsguru_archetype,
            total_cards,
            mana_curve,
            cards,
            sideboards,
        });
    }

    decks
}

fn decode_cloud_tiers(
    items: Vec<CloudMetaItem>,
    format: u32,
    card_db: &CardDb,
) -> Vec<MetaArchetypeItem> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut archetypes: Vec<MetaArchetypeItem> = Vec::new();
    for item in items {
        let raw_name = item.raw_name.trim().to_string();
        if raw_name.len() < 2 {
            continue;
        }
        let key = raw_name.to_ascii_lowercase();
        if !seen.insert(key.clone()) {
            continue;
        }
        let hint = item.hero_class.trim();
        let hero_class = if !hint.is_empty() {
            hint.to_ascii_uppercase()
        } else {
            infer_hero_class_from_text(None, &raw_name)
        };
        let name_zh = translate_archetype_name(&raw_name, &hero_class, format, card_db);
        let tier = normalize_tier(item.tier.as_deref(), item.winrate);
        archetypes.push(MetaArchetypeItem {
            id: format!("{}:{}", format, key),
            name_zh,
            raw_name,
            hero_class,
            format,
            tier,
            winrate: item.winrate,
            popularity: item.popularity,
            games: item.games,
            archetype_url: item.archetype_url,
        });
    }
    archetypes
}

fn valid_day_key(day: &str) -> bool {
    let trimmed = day.trim();
    !trimmed.is_empty() && chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_ok()
}

fn decode_cloud_slice_raw_with_expected(
    raw: &str,
    requested_key: &str,
    expected: Option<&MetaCloudSlice>,
    card_db: &CardDb,
) -> Result<DecodedCloudSlice, String> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| "云端环境数据格式异常，请稍后重试".to_string())?;
    if value.get("schemaVersion").and_then(|v| v.as_u64()) != Some(1) {
        return Err("云端数据 schemaVersion 不受支持（仅支持 1）".to_string());
    }
    let payload: CloudSlicePayload = serde_json::from_value(value)
        .map_err(|_| "云端环境数据格式异常，请稍后重试".to_string())?;
    if payload.schema_version != 1 {
        return Err("云端数据 schemaVersion 不受支持（仅支持 1）".to_string());
    }
    if payload.key.trim() != requested_key {
        return Err(format!(
            "云端分片 key 不匹配：请求 {}，返回 {}",
            requested_key, payload.key
        ));
    }
    let kind = payload.kind.trim().to_ascii_lowercase();
    if kind != "decks" && kind != "meta" {
        return Err(format!("不支持的云端分片类型: {kind}"));
    }
    let inferred_kind = kind_from_key(requested_key);
    if !inferred_kind.is_empty() && inferred_kind != kind {
        return Err(format!(
            "云端分片 kind 与 key 不一致：key={}，kind={}",
            requested_key, kind
        ));
    }
    if payload.format != 1 && payload.format != 2 {
        return Err("云端分片 format 必须为 1 或 2".to_string());
    }
    if requested_key.starts_with("standard_") && payload.format != 2 {
        return Err("云端分片 format 与 key 赛制不一致".to_string());
    }
    if requested_key.starts_with("wild_") && payload.format != 1 {
        return Err("云端分片 format 与 key 赛制不一致".to_string());
    }
    let rank = payload.rank.trim().to_string();
    let period = payload.period.trim().to_string();
    if rank.is_empty() || period.is_empty() {
        return Err("云端分片缺少 rank/period".to_string());
    }
    if let Some(exp) = expected {
        if exp.kind != kind
            || exp.format != payload.format
            || exp.rank != rank
            || exp.period != period
        {
            return Err("云端分片 kind/format/rank/period 与 manifest 不一致".to_string());
        }
    }
    let day_key = payload.day_key.trim().to_string();
    if !valid_day_key(&day_key) {
        return Err("云端分片缺少合法 dayKey".to_string());
    }
    if payload.updated_at < 0 {
        return Err("云端分片 updatedAt 不合法".to_string());
    }
    let source_url = payload.source_url.trim().to_string();
    if source_url.is_empty() {
        return Err("云端分片缺少 sourceUrl".to_string());
    }

    match kind.as_str() {
        "decks" => {
            let mut items = Vec::with_capacity(payload.items.len());
            for v in payload.items.iter() {
                if let Ok(item) = serde_json::from_value::<CloudDeckItem>(v.clone()) {
                    items.push(item);
                }
            }
            let decoded_count = payload.items.len();
            let decks = decode_cloud_decks(items, payload.format, card_db);
            if decoded_count > 0 && decks.is_empty() {
                return Err("云端分片 items 全部无效（卡组代码校验失败）".to_string());
            }
            let snapshot = MetaDecksSnapshot {
                source_url: source_url.clone(),
                updated_at: payload.updated_at,
                decks,
            };
            Ok(DecodedCloudSlice {
                kind,
                format: payload.format,
                rank,
                period,
                day_key,
                updated_at: payload.updated_at,
                source_url,
                decks: Some(snapshot),
                tiers: None,
            })
        }
        "meta" => {
            let mut items = Vec::with_capacity(payload.items.len());
            for v in payload.items.iter() {
                if let Ok(item) = serde_json::from_value::<CloudMetaItem>(v.clone()) {
                    items.push(item);
                }
            }
            let decoded_count = payload.items.len();
            let archetypes = decode_cloud_tiers(items, payload.format, card_db);
            if decoded_count > 0 && archetypes.is_empty() {
                return Err("云端分片 items 全部无效".to_string());
            }
            let snapshot = MetaTierSnapshot {
                source_url: source_url.clone(),
                format: payload.format,
                updated_at: payload.updated_at,
                archetypes,
            };
            Ok(DecodedCloudSlice {
                kind,
                format: payload.format,
                rank,
                period,
                day_key,
                updated_at: payload.updated_at,
                source_url,
                decks: None,
                tiers: Some(snapshot),
            })
        }
        other => Err(format!("不支持的云端分片类型: {other}")),
    }
}

#[cfg(test)]
fn decode_cloud_slice_raw(
    raw: &str,
    key: &str,
    card_db: &CardDb,
) -> Result<DecodedCloudSlice, String> {
    decode_cloud_slice_raw_with_expected(raw, key, None, card_db)
}

fn build_slice_response(
    decoded: DecodedCloudSlice,
    key: &str,
    checked_day: Option<&str>,
    now_secs: i64,
    from_cache: bool,
    not_modified: bool,
) -> MetaSliceResponse {
    let logical = logical_day_key(now_secs);
    let data_fresh = is_cache_day_fresh(&decoded.day_key, now_secs);
    let checked_fresh = checked_day
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|d| is_cache_day_fresh(d, now_secs))
        .unwrap_or(false);
    let stale = !(data_fresh && checked_fresh);
    MetaSliceResponse {
        slice_key: key.to_string(),
        kind: decoded.kind,
        format: decoded.format,
        rank: decoded.rank,
        period: decoded.period,
        configured: false,
        base_url: String::new(),
        logical_day_key: logical,
        day_key: Some(decoded.day_key),
        updated_at: if decoded.updated_at > 0 {
            Some(decoded.updated_at)
        } else {
            None
        },
        source_url: Some(decoded.source_url),
        from_cache,
        not_modified,
        stale,
        error: None,
        decks: decoded.decks,
        tiers: decoded.tiers,
    }
}

fn empty_slice_response(key: &str, now_secs: i64, error: Option<String>) -> MetaSliceResponse {
    let error = error.map(|e| sanitize_meta_error_message(&e));
    MetaSliceResponse {
        slice_key: key.to_string(),
        kind: kind_from_key(key),
        format: format_from_key(key),
        rank: rank_from_key(key),
        period: period_from_key(key),
        configured: false,
        base_url: String::new(),
        logical_day_key: logical_day_key(now_secs),
        day_key: None,
        updated_at: None,
        source_url: None,
        from_cache: false,
        not_modified: false,
        stale: true,
        error,
        decks: None,
        tiers: None,
    }
}

/// AI priors can only read built-in slices with metadata matching the active source.
pub(crate) fn prior_slice(
    root: &Path,
    base: &str,
    key: &str,
    db: &CardDb,
) -> Option<MetaSliceResponse> {
    let expected = default_slice_descriptor(key)?;
    let dir = meta_cloud_cache_subdir(root, base);
    read_cached_slice(&dir, base, key, Some(&expected), db, now_unix_secs()).ok()
}

fn read_cached_slice(
    cache_dir: &Path,
    base: &str,
    key: &str,
    expected: Option<&MetaCloudSlice>,
    card_db: &CardDb,
    now_secs: i64,
) -> Result<MetaSliceResponse, String> {
    let meta = read_cache_meta(&slice_meta_file(cache_dir, key))
        .ok_or_else(|| "尚未缓存该分片".to_string())?;
    if meta.api_base_url != base {
        return Err("缓存来源不匹配".to_string());
    }
    let raw = std::fs::read_to_string(slice_file(cache_dir, key))
        .map_err(|_| "尚未缓存该分片".to_string())?;
    let decoded = decode_cloud_slice_raw_with_expected(&raw, key, expected, card_db)?;
    Ok(build_slice_response(
        decoded,
        key,
        Some(meta.checked_day.as_str()),
        now_secs,
        true,
        false,
    ))
}

// ==================== HTTP & cache refresh ====================

/// Strip any URL, host or service-domain fragment from a message that will be
/// shown to the user. Defense-in-depth: user-facing errors must never reveal the
/// hard-coded cloud endpoints (or env override hosts).
pub fn sanitize_meta_error_message(input: &str) -> String {
    static URL_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r#"(?i)https?://[^\s，。；;\"'<>）)]+"#).unwrap()
    });
    static HOST_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)\b[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+)+\b").unwrap()
    });
    let mut out = URL_RE.replace_all(input, "云端数据服务").into_owned();
    out = out.replace("hearthlens-data", "云端数据服务");
    out = out.replace("952716224", "");
    out = HOST_RE.replace_all(&out, "云端数据服务").into_owned();
    out = out.replace("http://", "").replace("https://", "");
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // Avoid noisy stacked replacements like "云端数据服务云端数据服务".
    let mut cleaned = collapsed;
    while cleaned.contains("云端数据服务云端数据服务") {
        cleaned = cleaned.replace("云端数据服务云端数据服务", "云端数据服务");
    }
    if cleaned.chars().count() > 240 {
        cleaned = cleaned.chars().take(239).collect::<String>() + "…";
    }
    cleaned.trim().to_string()
}

fn classify_meta_request_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "云端环境数据请求超时，请检查网络后重试".to_string()
    } else if err.is_connect() {
        "无法连接云端环境数据服务，请检查网络或代理设置后重试".to_string()
    } else if err.is_decode() {
        "云端环境数据格式异常，请稍后重试".to_string()
    } else {
        "云端环境数据请求失败，请稍后重试".to_string()
    }
}

fn classify_meta_http_status_error(status: u16) -> String {
    format!("云端环境数据服务返回异常（HTTP {status}）")
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(5))
        .user_agent(format!("HearthLens/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "初始化网络客户端失败，请稍后重试".to_string())
}

#[derive(Debug)]
enum HttpBodyOutcome {
    NotModified { etag: Option<String> },
    Modified { body: String, etag: Option<String> },
}

async fn http_get_conditional(
    client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
) -> Result<HttpBodyOutcome, String> {
    let mut req = client.get(url);
    if let Some(tag) = etag.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header(reqwest::header::IF_NONE_MATCH, tag);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| sanitize_meta_error_message(&classify_meta_request_error(&e)))?;
    let status = resp.status();
    let header_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(HttpBodyOutcome::NotModified { etag: header_etag });
    }
    // Strictly accept only 200 OK; 206 Partial Content and other statuses are rejected.
    if status != reqwest::StatusCode::OK {
        return Err(sanitize_meta_error_message(&classify_meta_http_status_error(
            status.as_u16(),
        )));
    }
    let body = resp.text().await.map_err(|e| {
        if e.is_timeout() {
            "云端环境数据请求超时，请检查网络后重试".to_string()
        } else {
            "读取云端环境数据失败，请稍后重试".to_string()
        }
    })?;
    Ok(HttpBodyOutcome::Modified {
        body,
        etag: header_etag,
    })
}

async fn http_get_conditional_resilient(
    client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
    has_cached_body: bool,
) -> Result<HttpBodyOutcome, String> {
    let outcome = http_get_conditional(client, url, etag).await?;
    if matches!(outcome, HttpBodyOutcome::NotModified { .. })
        && (etag.is_none() || !has_cached_body)
    {
        // A 304 without a usable cached body is not reusable: retry unconditionally once.
        let retry = http_get_conditional(client, url, None).await?;
        if matches!(retry, HttpBodyOutcome::NotModified { .. }) {
            return Err("云端返回 304 但本地没有可复用缓存".to_string());
        }
        return Ok(retry);
    }
    Ok(outcome)
}

fn parse_manifest_body(body: &str) -> Result<MetaCloudManifest, String> {
    let raw: RawManifest = serde_json::from_str(body)
        .map_err(|_| "云端环境数据格式异常，请稍后重试".to_string())?;
    if raw.schema_version != 1 {
        return Err("云端 manifest schemaVersion 不受支持（仅支持 1）".to_string());
    }
    let source = raw.source.trim().to_string();
    if source.is_empty() {
        return Err("云端 manifest 缺少 source".to_string());
    }
    let day_key = raw.day_key.trim().to_string();
    if !valid_day_key(&day_key) {
        return Err("云端 manifest 缺少合法 dayKey".to_string());
    }
    if raw.updated_at < 0 {
        return Err("云端 manifest updatedAt 不合法".to_string());
    }
    let mut slices: Vec<MetaCloudSlice> = Vec::with_capacity(raw.slices.len());
    for value in raw.slices {
        let rs: RawManifestSlice = serde_json::from_value(value)
            .map_err(|_| "云端环境数据格式异常，请稍后重试".to_string())?;
        let key = rs.key.trim().to_string();
        validate_slice_key(&key)?;
        let kind = rs.kind.trim().to_ascii_lowercase();
        if kind != "decks" && kind != "meta" {
            return Err(format!("云端 manifest 分片 kind 不合法: {kind}"));
        }
        let inferred_kind = kind_from_key(&key);
        if !inferred_kind.is_empty() && inferred_kind != kind {
            return Err(format!("云端 manifest 分片 kind 与 key 不一致: {key}"));
        }
        if rs.format != 1 && rs.format != 2 {
            return Err("云端 manifest 分片 format 必须为 1 或 2".to_string());
        }
        if key.starts_with("standard_") && rs.format != 2 {
            return Err("云端 manifest 分片 format 与 key 赛制不一致".to_string());
        }
        if key.starts_with("wild_") && rs.format != 1 {
            return Err("云端 manifest 分片 format 与 key 赛制不一致".to_string());
        }
        let rank = rs.rank.trim().to_string();
        let period = rs.period.trim().to_string();
        if rank.is_empty() || period.is_empty() {
            return Err("云端 manifest 分片缺少 rank/period".to_string());
        }
        let expected_path = format!("/v1/snapshots/{key}.json");
        let path = normalize_slice_path(&rs.path)?;
        if path != expected_path {
            return Err(format!(
                "云端 manifest 分片 path 与 key 不一致：{path} != {expected_path}"
            ));
        }
        slices.push(MetaCloudSlice {
            key,
            kind,
            format: rs.format,
            rank,
            period,
            count: rs.count.unwrap_or(0),
            updated_at: rs.updated_at.unwrap_or(0),
            etag: rs.etag,
            path,
        });
    }
    Ok(MetaCloudManifest {
        schema_version: 1,
        source,
        day_key,
        updated_at: raw.updated_at,
        slices,
    })
}

fn manifest_day_fresh(checked_day: &str, manifest_day: &str, now_secs: i64) -> bool {
    is_cache_day_fresh(manifest_day, now_secs) && is_cache_day_fresh(checked_day, now_secs)
}

fn resolve_base_setting(_app: &AppHandle) -> Result<String, String> {
    resolve_meta_api_base_url("")
}

fn base_manifest_response(
    base: &str,
    manifest: Option<MetaCloudManifest>,
    from_cache: bool,
    stale: bool,
    error: Option<String>,
    now_secs: i64,
) -> MetaManifestResponse {
    MetaManifestResponse {
        configured: !base.is_empty(),
        base_url: base.to_string(),
        default_api_base_url: DEFAULT_META_API_BASE_URL.to_string(),
        logical_day_key: logical_day_key(now_secs),
        manifest,
        from_cache,
        stale,
        error: error.map(|e| sanitize_meta_error_message(&e)),
    }
}

fn read_manifest_cache(
    cache_dir: &Path,
    base: &str,
    now_secs: i64,
) -> (Option<MetaCloudManifest>, Option<MetaCacheMeta>, bool) {
    let meta = match read_cache_meta(&manifest_meta_file(cache_dir)) {
        Some(m) if m.api_base_url == base => m,
        _ => return (None, None, true),
    };
    let manifest = std::fs::read_to_string(manifest_file(cache_dir))
        .ok()
        .and_then(|raw| parse_manifest_body(&raw).ok());
    let stale = match &manifest {
        Some(m) => !manifest_day_fresh(&meta.checked_day, &m.day_key, now_secs),
        None => true,
    };
    (manifest, Some(meta), stale)
}

fn manifest_fallback(
    base: &str,
    cache_dir: &Path,
    now_secs: i64,
    prefix: &str,
    detail: &str,
) -> MetaManifestResponse {
    let (cached, _m, stale) = read_manifest_cache(cache_dir, base, now_secs);
    let has = cached.is_some();
    let msg = sanitize_meta_error_message(&if has {
        format!("{prefix}，已回退本地缓存：{detail}")
    } else {
        format!("{prefix}：{detail}")
    });
    base_manifest_response(base, cached, has, stale, Some(msg), now_secs)
}

pub async fn get_meta_cloud_manifest(app: &AppHandle) -> MetaManifestResponse {
    let now = now_unix_secs();
    let (base, base_err) = match resolve_base_setting(app) {
        Ok(b) => (b, None),
        Err(e) => (String::new(), Some(e)),
    };
    if base.is_empty() {
        return base_manifest_response("", None, false, true, base_err, now);
    }
    let dir = meta_cloud_dir_for_base(app, &base);
    let _guard = cache_guard(dir.join("manifest")).await;
    let (manifest, _meta, stale) = read_manifest_cache(&dir, &base, now);
    let has_cache = manifest.is_some();
    base_manifest_response(&base, manifest, has_cache, stale, None, now)
}

#[allow(clippy::too_many_arguments)]
fn apply_manifest_outcome(
    cache_dir: &Path,
    base: &str,
    cached_manifest: Option<MetaCloudManifest>,
    cached_meta: Option<MetaCacheMeta>,
    fetched: Result<HttpBodyOutcome, String>,
    now: i64,
) -> MetaManifestResponse {
    match fetched {
        Ok(HttpBodyOutcome::NotModified { etag: resp_etag }) => {
            if let Some(manifest) = cached_manifest {
                let mut meta = cached_meta.unwrap_or_default();
                if !meta.api_base_url.is_empty() && meta.api_base_url != base {
                    return manifest_fallback(
                        base,
                        cache_dir,
                        now,
                        "缓存来源不匹配",
                        "local manifest belongs to another source",
                    );
                }
                meta.api_base_url = base.to_string();
                meta.day_key = manifest.day_key.clone();
                meta.checked_day = logical_day_key(now);
                meta.fetched_at = now;
                meta.updated_at = manifest.updated_at;
                if let Some(tag) = resp_etag {
                    meta.etag = Some(tag);
                }
                let _ = write_cache_meta(&manifest_meta_file(cache_dir), &meta);
                let stale = !manifest_day_fresh(&meta.checked_day, &manifest.day_key, now);
                return base_manifest_response(base, Some(manifest), true, stale, None, now);
            }
            base_manifest_response(
                base,
                None,
                false,
                true,
                Some("云端返回 304 但本地没有可复用缓存".to_string()),
                now,
            )
        }
        Ok(HttpBodyOutcome::Modified { body, etag: resp_etag }) => {
            match parse_manifest_body(&body) {
                Ok(manifest) => {
                    let json = match serde_json::to_vec(&manifest) {
                        Ok(j) => j,
                        Err(e) => {
                            return manifest_fallback(
                                base,
                                cache_dir,
                                now,
                                "云端数据格式异常",
                                &e.to_string(),
                            )
                        }
                    };
                    if let Err(e) = write_atomic(&manifest_file(cache_dir), &json) {
                        return manifest_fallback(base, cache_dir, now, "写入本地缓存失败", &e);
                    }
                    let checked = logical_day_key(now);
                    let meta = MetaCacheMeta {
                        etag: resp_etag,
                        day_key: manifest.day_key.clone(),
                        checked_day: checked.clone(),
                        fetched_at: now,
                        updated_at: manifest.updated_at,
                        source_url: None,
                        api_base_url: base.to_string(),
                    };
                    // Metadata is written only after the body file was atomically stored.
                    let _ = write_cache_meta(&manifest_meta_file(cache_dir), &meta);
                    let stale = !manifest_day_fresh(&checked, &manifest.day_key, now);
                    base_manifest_response(base, Some(manifest), false, stale, None, now)
                }
                Err(e) => manifest_fallback(base, cache_dir, now, "云端数据格式异常", &e),
            }
        }
        Err(e) => manifest_fallback(base, cache_dir, now, "云端刷新失败", &e),
    }
}

pub async fn refresh_meta_cloud_manifest(app: &AppHandle) -> MetaManifestResponse {
    let now = now_unix_secs();
    let base = match resolve_base_setting(app) {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => return base_manifest_response("", None, false, true, None, now),
        Err(e) => return base_manifest_response("", None, false, true, Some(e), now),
    };
    let dir = meta_cloud_dir_for_base(app, &base);
    let _guard = cache_guard(dir.join("manifest")).await;

    let (cached_manifest, cached_meta, _) = read_manifest_cache(&dir, &base, now);
    let has_cache = cached_manifest.is_some();
    let etag = if has_cache {
        cached_meta
            .as_ref()
            .filter(|m| m.api_base_url == base)
            .and_then(|m| m.etag.clone())
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };
    let url = format!("{base}/v1/manifest.json");

    let fetched = match build_http_client() {
        Ok(client) => {
            http_get_conditional_resilient(&client, &url, etag.as_deref(), has_cache).await
        }
        Err(e) => Err(e),
    };
    apply_manifest_outcome(&dir, &base, cached_manifest, cached_meta, fetched, now)
}

async fn fetch_slice_http(
    base: &str,
    path: &str,
    etag: Option<&str>,
    has_cached_body: bool,
) -> Result<HttpBodyOutcome, String> {
    let client = build_http_client()?;
    let url = format!("{base}{path}");
    http_get_conditional_resilient(&client, &url, etag, has_cached_body).await
}

fn slice_fallback(
    key: &str,
    now_secs: i64,
    cached: Option<MetaSliceResponse>,
    prefix: &str,
    detail: &str,
) -> MetaSliceResponse {
    match cached {
        Some(mut resp) => {
            let has_data = resp.decks.is_some() || resp.tiers.is_some();
            resp.error = Some(sanitize_meta_error_message(&if has_data {
                format!("{prefix}，已回退本地缓存：{detail}")
            } else {
                format!("{prefix}：{detail}")
            }));
            resp.from_cache = has_data;
            resp
        }
        None => empty_slice_response(key, now_secs, Some(format!("{prefix}：{detail}"))),
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_slice_outcome(
    cache_dir: &Path,
    base: &str,
    key: &str,
    manifest_etag: Option<&str>,
    cached_meta: Option<MetaCacheMeta>,
    cached_resp: Option<MetaSliceResponse>,
    expected: Option<&MetaCloudSlice>,
    fetched: Result<HttpBodyOutcome, String>,
    card_db: &CardDb,
    now_secs: i64,
) -> MetaSliceResponse {
    match fetched {
        Ok(HttpBodyOutcome::NotModified { etag: resp_etag }) => {
            let Some(mut resp) = cached_resp else {
                return empty_slice_response(
                    key,
                    now_secs,
                    Some("云端返回 304 但本地没有可复用缓存".to_string()),
                );
            };
            let mut meta = cached_meta.unwrap_or_default();
            if !meta.api_base_url.is_empty() && meta.api_base_url != base {
                return slice_fallback(
                    key,
                    now_secs,
                    Some(resp),
                    "缓存来源不匹配",
                    "local cache belongs to another source",
                );
            }
            meta.api_base_url = base.to_string();
            meta.day_key = resp.day_key.clone().unwrap_or_default();
            meta.checked_day = logical_day_key(now_secs);
            meta.fetched_at = now_secs;
            if let Some(tag) = resp_etag {
                meta.etag = Some(tag);
            }
            let _ = write_cache_meta(&slice_meta_file(cache_dir, key), &meta);
            let data_fresh = resp
                .day_key
                .as_deref()
                .map(|d| is_cache_day_fresh(d, now_secs))
                .unwrap_or(false);
            let checked_fresh = is_cache_day_fresh(&meta.checked_day, now_secs);
            resp.stale = !(data_fresh && checked_fresh);
            resp.from_cache = true;
            resp.not_modified = true;
            resp.error = None;
            resp
        }
        Ok(HttpBodyOutcome::Modified { body, etag: resp_etag }) => {
            match decode_cloud_slice_raw_with_expected(&body, key, expected, card_db) {
                Ok(decoded) => {
                    if let Err(e) = write_atomic(&slice_file(cache_dir, key), body.as_bytes()) {
                        return slice_fallback(
                            key,
                            now_secs,
                            cached_resp,
                            "写入本地缓存失败",
                            &e,
                        );
                    }
                    let checked = logical_day_key(now_secs);
                    let meta = MetaCacheMeta {
                        etag: resp_etag.or_else(|| manifest_etag.map(|s| s.to_string())),
                        day_key: decoded.day_key.clone(),
                        checked_day: checked.clone(),
                        fetched_at: now_secs,
                        updated_at: decoded.updated_at,
                        source_url: Some(decoded.source_url.clone()),
                        api_base_url: base.to_string(),
                    };
                    // Metadata is written only after the body file was atomically stored.
                    let _ = write_cache_meta(&slice_meta_file(cache_dir, key), &meta);
                    build_slice_response(
                        decoded,
                        key,
                        Some(checked.as_str()),
                        now_secs,
                        false,
                        false,
                    )
                }
                Err(e) => slice_fallback(
                    key,
                    now_secs,
                    cached_resp,
                    "云端数据格式异常",
                    &e,
                ),
            }
        }
        Err(e) => slice_fallback(key, now_secs, cached_resp, "云端刷新失败", &e),
    }
}

fn apply_slice_to_state(app: &AppHandle, resp: &MetaSliceResponse) {
    if let Some(decks) = &resp.decks {
        {
            let state = app.state::<AppState>();
            *state.meta_decks.lock().unwrap() = decks.clone();
        }
        merge_into_meta_catalog(app, &decks.decks);
    }
    if let Some(tiers) = &resp.tiers {
        let state = app.state::<AppState>();
        *state.meta_tiers.lock().unwrap() = tiers.clone();
    }
}

fn decorate_slice_response(resp: &mut MetaSliceResponse, base: &str) {
    resp.configured = !base.is_empty();
    resp.base_url = base.to_string();
}

pub async fn get_meta_cloud_slice(app: &AppHandle, key: &str) -> MetaSliceResponse {
    let now = now_unix_secs();
    let (base, base_err) = match resolve_base_setting(app) {
        Ok(b) => (b, None),
        Err(e) => (String::new(), Some(e)),
    };
    if let Err(e) = validate_slice_key(key) {
        let mut resp = empty_slice_response("", now, Some(e));
        decorate_slice_response(&mut resp, &base);
        return resp;
    }
    if base.is_empty() {
        let mut resp = empty_slice_response(key, now, base_err);
        decorate_slice_response(&mut resp, "");
        return resp;
    }
    let dir = meta_cloud_dir_for_base(app, &base);
    let _guard = cache_guard(dir.join(key.to_ascii_lowercase())).await;
    let expected_desc = match resolve_slice_descriptor_for_dir(&dir, &base, key, now) {
        Ok(d) => d,
        Err(e) => {
            let mut resp = empty_slice_response(key, now, Some(e));
            decorate_slice_response(&mut resp, &base);
            return resp;
        }
    };
    let db = app.state::<AppState>().card_db.clone();
    let db_guard = db.read().await;
    let mut resp = match read_cached_slice(
        &dir,
        &base,
        key,
        Some(&expected_desc),
        &db_guard,
        now,
    ) {
        Ok(r) => r,
        Err(e) => empty_slice_response(
            key,
            now,
            if e == "尚未缓存该分片" { None } else { Some(e) },
        ),
    };
    drop(db_guard);
    decorate_slice_response(&mut resp, &base);
    if resp.decks.is_some() || resp.tiers.is_some() {
        apply_slice_to_state(app, &resp);
    }
    resp
}

fn find_manifest_slice(
    cache_dir: &Path,
    base: &str,
    key: &str,
    now: i64,
) -> Option<MetaCloudSlice> {
    let (manifest, _meta, _stale) = read_manifest_cache(cache_dir, base, now);
    manifest.and_then(|m| m.slices.into_iter().find(|s| s.key == key))
}

/// Resolve the expected slice descriptor from the local manifest first, then from
/// the six core built-in descriptors. Unknown keys are rejected until a manifest
/// explicitly declares them.
fn resolve_slice_descriptor_for_dir(
    cache_dir: &Path,
    base: &str,
    key: &str,
    now: i64,
) -> Result<MetaCloudSlice, String> {
    validate_slice_key(key)?;
    if let Some(slice) = find_manifest_slice(cache_dir, base, key, now) {
        return Ok(slice);
    }
    if let Some(slice) = default_slice_descriptor(key) {
        return Ok(slice);
    }
    Err(format!(
        "未知分片 {key}：本地 manifest 尚未包含该分片，请先拉取包含它的 manifest"
    ))
}

pub async fn refresh_meta_cloud_slice(app: &AppHandle, key: &str) -> MetaSliceResponse {
    let now = now_unix_secs();
    let base = match resolve_base_setting(app) {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => {
            return empty_slice_response(key, now, None);
        }
        Err(e) => {
            let mut resp = empty_slice_response(key, now, Some(e));
            decorate_slice_response(&mut resp, "");
            return resp;
        }
    };
    if let Err(e) = validate_slice_key(key) {
        let mut resp = empty_slice_response("", now, Some(e));
        decorate_slice_response(&mut resp, &base);
        return resp;
    }
    let dir = meta_cloud_dir_for_base(app, &base);
    let _guard = cache_guard(dir.join(key.to_ascii_lowercase())).await;

    // Without a local manifest, the six core slices still use their built-in
    // descriptors; unknown keys are rejected until a manifest declares them.
    let slice_desc = match resolve_slice_descriptor_for_dir(&dir, &base, key, now) {
        Ok(d) => d,
        Err(e) => {
            let mut resp = empty_slice_response(key, now, Some(e));
            decorate_slice_response(&mut resp, &base);
            return resp;
        }
    };
    let expected_path = format!("/v1/snapshots/{key}.json");
    let path = match normalize_slice_path(&slice_desc.path) {
        Ok(p) if p == expected_path => p,
        Ok(p) => {
            drop(_guard);
            let mut resp = get_meta_cloud_slice(app, key).await;
            resp.error = Some(sanitize_meta_error_message(&format!(
                "云端 manifest 分片路径非法：{p}"
            )));
            return resp;
        }
        Err(e) => {
            drop(_guard);
            let mut resp = get_meta_cloud_slice(app, key).await;
            resp.error = Some(sanitize_meta_error_message(&format!(
                "云端 manifest 分片路径非法：{e}"
            )));
            return resp;
        }
    };
    let manifest_etag = slice_desc
        .etag
        .clone()
        .filter(|s| !s.trim().is_empty());

    let db = app.state::<AppState>().card_db.clone();
    // Short cache read + decode, never across the network await.
    let (cached_meta, cached_resp) = {
        let guard = db.read().await;
        let resp = read_cached_slice(&dir, &base, key, Some(&slice_desc), &guard, now).ok();
        let meta = read_cache_meta(&slice_meta_file(&dir, key))
            .filter(|m| m.api_base_url == base);
        (meta, resp)
    };
    // Only send If-None-Match when we own a locally decodable cached body and
    // the ETag is stored alongside that body.
    let etag = if cached_resp.is_some() {
        cached_meta
            .as_ref()
            .filter(|m| m.api_base_url == base)
            .and_then(|m| m.etag.clone())
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };

    let fetched = fetch_slice_http(&base, &path, etag.as_deref(), cached_resp.is_some()).await;

    // Short decode/apply phase only; the HTTP await above does not hold the lock.
    let mut resp = {
        let guard = db.read().await;
        apply_slice_outcome(
            &dir,
            &base,
            key,
            manifest_etag.as_deref(),
            cached_meta,
            cached_resp,
            Some(&slice_desc),
            fetched,
            &guard,
            now,
        )
    };
    decorate_slice_response(&mut resp, &base);
    if resp.decks.is_some() || resp.tiers.is_some() {
        apply_slice_to_state(app, &resp);
    }
    resp
}

#[cfg(test)]
async fn refresh_slice_in_dir(
    cache_dir: &Path,
    base: &str,
    key: &str,
    path: &str,
    manifest_etag: Option<&str>,
    expected: Option<&MetaCloudSlice>,
    card_db: &CardDb,
    now_secs: i64,
) -> MetaSliceResponse {
    let resolved_expected: MetaCloudSlice = match expected {
        Some(d) => d.clone(),
        None => match resolve_slice_descriptor_for_dir(cache_dir, base, key, now_secs) {
            Ok(d) => d,
            Err(e) => return empty_slice_response(key, now_secs, Some(e)),
        },
    };
    let cached_meta =
        read_cache_meta(&slice_meta_file(cache_dir, key)).filter(|m| m.api_base_url == base);
    let cached_resp = read_cached_slice(
        cache_dir,
        base,
        key,
        Some(&resolved_expected),
        card_db,
        now_secs,
    )
    .ok();
    let etag = if cached_resp.is_some() {
        cached_meta
            .as_ref()
            .and_then(|m| m.etag.clone())
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };
    let fetched =
        fetch_slice_http(base, path, etag.as_deref(), cached_resp.is_some()).await;
    apply_slice_outcome(
        cache_dir,
        base,
        key,
        manifest_etag,
        cached_meta,
        cached_resp,
        Some(&resolved_expected),
        fetched,
        card_db,
        now_secs,
    )
}

// ==================== Clipboard copy / deck import ====================

pub async fn copy_meta_deck(
    app: &AppHandle,
    raw_code: &str,
    custom_name: Option<String>,
) -> Result<MetaActionToast, String> {
    let state = app.state::<AppState>();
    let (clean_code, decoded) = validate_and_extract_code(raw_code)?;
    let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
    let hero_class = {
        let db = state.card_db.read().await;
        resolve_deck_hero_class(hero_dbf_id, &decoded.cards, &db)
    };
    let mode_zh = if decoded.format == 2 { "标准" } else { "狂野" };
    let final_name = custom_name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("{}{}", mode_zh, class_display_zh(&hero_class)));

    *state.last_meta_copied_code.lock().unwrap() = Some((clean_code.clone(), Instant::now()));
    let paste_text = format!("### {}\n{}", final_name, clean_code);
    tokio::task::spawn_blocking(move || {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.set_text(paste_text).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    let toast = MetaActionToast {
        kind: "copy".to_string(),
        title: format!("已复制《{}》", final_name),
        message: "卡组代码已写入剪贴板，切回炉石即可直接粘贴组牌".to_string(),
        deck_id: None,
        deck_name: Some(final_name),
    };
    let _ = app.emit("meta-action-toast", &toast);
    Ok(toast)
}

pub async fn import_meta_deck(
    app: &AppHandle,
    raw_code: &str,
    custom_name: Option<String>,
    set_active: bool,
) -> Result<MetaActionToast, String> {
    let state = app.state::<AppState>();
    let (clean_code, decoded) = validate_and_extract_code(raw_code)?;
    let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
    let hero_class = {
        let db = state.card_db.read().await;
        resolve_deck_hero_class(hero_dbf_id, &decoded.cards, &db)
    };
    let mode_zh = if decoded.format == 2 { "标准" } else { "狂野" };
    let final_name = custom_name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("{}{}", mode_zh, class_display_zh(&hero_class)));

    let now = now_unix_secs();
    let (meta_deck_id, meta_archetype) = {
        let snap = state.meta_decks.lock().unwrap();
        let from_snapshot = snap
            .decks
            .iter()
            .find(|d| d.deck_code == clean_code)
            .map(extract_meta_deck_identity);
        from_snapshot.unwrap_or_else(|| {
            let mut catalog = META_DECK_CATALOG.lock().unwrap();
            ensure_catalog_loaded(app, &mut catalog);
            catalog
                .by_code
                .get(&clean_code)
                .map(extract_meta_deck_identity)
                .unwrap_or((None, None))
        })
    };

    let (deck, updated_existing) = {
        let storage = state.storage.lock().unwrap();
        let existing = storage.list_decks().unwrap_or_default();
        let matched = existing.iter().find(|d| d.deck_code == clean_code);
        let (id, created_at, old_did, old_arch, updated_existing) = if let Some(old) = matched {
            (
                old.id.clone(),
                old.created_at,
                old.hsguru_deck_id.clone(),
                old.hsguru_archetype.clone(),
                true,
            )
        } else {
            (Uuid::new_v4().to_string(), now, None, None, false)
        };
        let deck = Deck {
            id,
            name: final_name.clone(),
            hero_class,
            format: decoded.format,
            deck_code: clean_code,
            cards: decoded.cards,
            created_at,
            updated_at: now,
            hsguru_deck_id: meta_deck_id.or(old_did),
            hsguru_archetype: meta_archetype.or(old_arch),
        };
        storage.upsert_deck(&deck)?;
        (deck, updated_existing)
    };

    let deck_id = deck.id.clone();

    let actually_activated = if set_active {
        let db = state.card_db.read().await;
        state.try_track(app, &db, Some(&deck_id))?
    } else {
        false
    };

    let _ = app.emit("decks-updated", ());
    let toast = MetaActionToast {
        kind: "import".to_string(),
        title: if actually_activated {
            format!("已导入并设为追踪《{}》", final_name)
        } else if set_active {
            format!("已导入《{}》（对局中暂未切换追踪）", final_name)
        } else if updated_existing {
            format!("已更新卡组《{}》", final_name)
        } else {
            format!("已导入卡组《{}》", final_name)
        },
        message: if actually_activated {
            "对局开始后右侧浮窗将自动追踪该套牌".to_string()
        } else if set_active {
            "卡组已保存至卡组库；为保证战绩归属准确，请在本局结束后切换追踪卡组".to_string()
        } else {
            "已静默保存至卡组库，可继续浏览或一键设为当前追踪卡组".to_string()
        },
        deck_id: Some(deck_id),
        deck_name: Some(final_name),
    };
    let _ = app.emit("meta-action-toast", &toast);
    Ok(toast)
}

// ==================== Deck link & cached mulligan lookup ====================

fn resolve_and_persist_deck_hsguru(
    app: &AppHandle,
    deck: &Deck,
) -> (Option<String>, Option<String>) {
    if deck.hsguru_deck_id.is_some() || deck.hsguru_archetype.is_some() {
        return (deck.hsguru_deck_id.clone(), deck.hsguru_archetype.clone());
    }
    let deck_sig = crate::storage::compute_deck_signature(&deck.hero_class, deck.format, &deck.cards);
    let state = app.state::<AppState>();
    let matched = {
        let snap = state.meta_decks.lock().unwrap();
        let from_live = match_deck_to_hsguru(deck, &snap);
        if from_live.0.is_some() || from_live.1.is_some() {
            from_live
        } else {
            let mut catalog = META_DECK_CATALOG.lock().unwrap();
            ensure_catalog_loaded(app, &mut catalog);
            match_deck_to_items(deck, catalog.by_code.values())
        }
    };
    if matched.0.is_some() || matched.1.is_some() {
        let written = state
            .storage
            .lock()
            .ok()
            .and_then(|storage| {
                storage
                    .update_deck_hsguru_link_if_signature(
                        &deck.id,
                        Some(&deck_sig),
                        matched.0.as_deref(),
                        matched.1.as_deref(),
                    )
                    .ok()
            })
            .unwrap_or(false);
        if written {
            let _ = app.emit("decks-updated", ());
        }
    }
    matched
}

/// Instant (0ms) local SQLite lookup for a deck's best cached MulliganGuide.
pub async fn lookup_mulligan_guide_for_deck(
    app: &AppHandle,
    deck_id: &str,
    format_override: Option<u32>,
    rank_bracket: Option<String>,
    coin_mode: &str,
    opponent_class: &str,
) -> Result<MulliganLookupResult, String> {
    let state = app.state::<AppState>();
    let rank = {
        let fallback = state.settings.lock().unwrap().mulligan_rank.clone();
        normalize_mulligan_rank(rank_bracket.as_deref().unwrap_or(&fallback)).to_string()
    };
    let deck = {
        let storage = state.storage.lock().unwrap();
        storage.get_deck(deck_id)?
    };
    let Some(deck) = deck else {
        return Ok(MulliganLookupResult {
            guide: None,
            exact_match: false,
            refreshing_matchup: false,
            linked_source_key: None,
            refresh_state: "idle".to_string(),
            refresh_message: None,
        });
    };

    let (did, arch) = resolve_and_persist_deck_hsguru(app, &deck);
    let mut source_keys = Vec::new();
    if let Some(ref d) = did {
        source_keys.push(format!("deck:{}", d));
    }
    if let Some(ref a) = arch {
        source_keys.push(format!("arch:{}", a));
    }
    let linked_source_key = source_keys.first().cloned();
    if source_keys.is_empty() {
        return Ok(MulliganLookupResult {
            guide: None,
            exact_match: false,
            refreshing_matchup: false,
            linked_source_key: None,
            refresh_state: "idle".to_string(),
            refresh_message: None,
        });
    }

    let fmt = format_override.unwrap_or(deck.format);
    let (guide, exact_match) = {
        let storage = state.storage.lock().unwrap();
        storage.find_best_mulligan_guide(&source_keys, fmt, &rank, coin_mode, opponent_class)?
    };

    let (refresh_state, refresh_message) = if guide.is_none() {
        (
            "disabled".to_string(),
            Some(MULLIGAN_SYNC_UNAVAILABLE_MSG.to_string()),
        )
    } else {
        ("idle".to_string(), None)
    };

    Ok(MulliganLookupResult {
        guide,
        exact_match,
        refreshing_matchup: false,
        linked_source_key,
        refresh_state,
        refresh_message,
    })
}

// ==================== Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck_code::{encode_deck_string, DecodedDeck};
    use crate::models::DeckCardEntry;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    fn sample_deck_code() -> String {
        let sample = DecodedDeck {
            format: 2,
            heroes: vec![637],
            cards: vec![
                DeckCardEntry {
                    dbf_id: 315,
                    count: 2,
                    sideboard_owner: None,
                },
                DeckCardEntry {
                    dbf_id: 69620,
                    count: 1,
                    sideboard_owner: None,
                },
            ],
        };
        encode_deck_string(&sample)
    }

    fn sample_decks_slice(day_key: &str) -> String {
        serde_json::json!({
            "schemaVersion": 1,
            "kind": "decks",
            "key": "standard_d5l_3d_decks",
            "format": 2,
            "rank": "d5l",
            "period": "3d",
            "sourceUrl": "https://www.hsguru.com/decks?format=2",
            "dayKey": day_key,
            "updatedAt": 1_700_000_000_i64,
            "items": [
                {
                    "deckCode": sample_deck_code(),
                    "rawName": "Elemental Mage",
                    "heroClass": "MAGE",
                    "winrate": 57.3,
                    "games": 1280,
                    "avgTurns": 7.1,
                    "dustCost": 1680,
                    "deckUrl": "https://www.hsguru.com/deck/43673340",
                    "hsguruDeckId": "43673340",
                    "hsguruArchetype": "Elemental Mage"
                },
                {
                    "deckCode": "INVALID_CODE",
                    "rawName": "Bad Deck",
                    "heroClass": "MAGE",
                    "winrate": 99.0
                }
            ]
        })
        .to_string()
    }

    fn sample_meta_slice(day_key: &str) -> String {
        serde_json::json!({
            "schemaVersion": 1,
            "kind": "meta",
            "key": "standard_d5l_3d_meta",
            "format": 2,
            "rank": "d5l",
            "period": "3d",
            "sourceUrl": "https://www.hsguru.com/meta?format=2",
            "dayKey": day_key,
            "updatedAt": 1_700_000_100_i64,
            "items": [
                {
                    "rawName": "Elemental Mage",
                    "heroClass": "MAGE",
                    "tier": "Tier 1",
                    "winrate": 56.8,
                    "popularity": 9.4,
                    "games": 18420,
                    "archetypeUrl": "https://www.hsguru.com/decks?format=2&archetype=Elemental+Mage"
                },
                {
                    "rawName": "Rainbow Death Knight",
                    "heroClass": "DEATHKNIGHT",
                    "winrate": 52.1,
                    "popularity": 11.2,
                    "games": 22100
                }
            ]
        })
        .to_string()
    }

    fn test_cache_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hearthlens-meta-cloud-{}-{}",
            name,
            Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn redirect_blocked_and_cache_lock_is_per_key() {
        let (base,_)=spawn_http_server("HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",None);
        let resp = build_http_client().unwrap().get(base).send().await.unwrap();
        assert_eq!(resp.status(), 302);
        let lock = cache_guard("a".into()).await;
        let _other = cache_guard("b".into()).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(10), cache_guard("a".into()))
                .await
                .is_err()
        );
        drop(lock);
        let _again = cache_guard("a".into()).await;
    }

    fn spawn_http_server(
        response: &'static str,
        expected_if_none_match: Option<&'static str>,
    ) -> (String, Arc<AtomicBool>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let saw_header = Arc::new(AtomicBool::new(false));
        let saw_clone = saw_header.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                if let Some(expected) = expected_if_none_match {
                    if req.contains(&format!("if-none-match: {}", expected.to_ascii_lowercase())) {
                        saw_clone.store(true, Ordering::SeqCst);
                    }
                }
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{}", addr), saw_header)
    }

    fn spawn_http_sequence(responses: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = seen.clone();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                seen_clone.lock().unwrap().push(req);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{}", addr), seen)
    }

    fn http_ok_json(body: &str, etag: Option<&str>) -> &'static str {
        let etag_line = etag
            .map(|e| format!("ETag: {e}\r\n"))
            .unwrap_or_default();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{etag_line}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        Box::leak(resp.into_boxed_str())
    }

    fn descriptor_for(key: &str, kind: &str, format: u32, rank: &str, period: &str) -> MetaCloudSlice {
        MetaCloudSlice {
            key: key.to_string(),
            kind: kind.to_string(),
            format,
            rank: rank.to_string(),
            period: period.to_string(),
            count: 1,
            updated_at: 1_700_000_000,
            etag: Some("\"manifest-etag\"".to_string()),
            path: format!("/v1/snapshots/{key}.json"),
        }
    }

    #[test]
    fn logical_day_switches_at_utc8_0800() {
        let day_0759 = chrono::DateTime::parse_from_rfc3339("2026-12-24T07:59:59+08:00")
            .unwrap()
            .timestamp();
        let day_0800 = chrono::DateTime::parse_from_rfc3339("2026-12-24T08:00:00+08:00")
            .unwrap()
            .timestamp();
        assert_eq!(logical_day_key(day_0759), "2026-12-23");
        assert_eq!(logical_day_key(day_0800), "2026-12-24");
        assert!(!is_cache_day_fresh("2026-12-23", day_0800));
        assert!(is_cache_day_fresh("2026-12-24", day_0800));
    }

    #[test]
    fn default_and_env_resolution_never_locked_by_legacy_settings() {
        assert_eq!(
            DEFAULT_META_API_BASE_URL,
            "https://hearthlens-data.952716224.workers.dev"
        );
        assert_eq!(
            resolve_meta_api_base_url_with_env("", None).unwrap(),
            DEFAULT_META_API_BASE_URL
        );
        // Legacy settings value must never override the official default.
        assert_eq!(
            resolve_meta_api_base_url_with_env("https://old-temp.example.com", None).unwrap(),
            DEFAULT_META_API_BASE_URL
        );
        // Environment variable override has highest priority.
        assert_eq!(
            resolve_meta_api_base_url_with_env(
                "https://old-temp.example.com",
                Some("https://env-override.example.com/")
            )
            .unwrap(),
            "https://env-override.example.com"
        );
        assert_eq!(
            resolve_meta_api_base_url_with_env("", Some("  https://env.example.com  ")).unwrap(),
            "https://env.example.com"
        );
        assert!(resolve_meta_api_base_url_with_env("", Some("http://evil.example")).is_err());
    }

    #[test]
    fn env_var_override_has_priority_over_legacy_settings() {
        static ENV_LOCK: once_cell::sync::Lazy<std::sync::Mutex<()>> =
            once_cell::sync::Lazy::new(|| std::sync::Mutex::new(()));
        let _guard = ENV_LOCK.lock().unwrap();
        let previous = std::env::var(META_API_ENV_VAR).ok();
        std::env::set_var(META_API_ENV_VAR, "https://env-override.example.com/");
        assert_eq!(
            resolve_meta_api_base_url("https://old-temp.example.com").unwrap(),
            "https://env-override.example.com"
        );
        match previous {
            Some(v) => std::env::set_var(META_API_ENV_VAR, v),
            None => std::env::remove_var(META_API_ENV_VAR),
        }
    }

    #[test]
    fn meta_api_base_url_validation_strictness() {
        assert_eq!(validate_meta_api_base_url("").unwrap(), "");
        assert_eq!(
            validate_meta_api_base_url("https://meta.example.com///").unwrap(),
            "https://meta.example.com"
        );
        assert_eq!(
            validate_meta_api_base_url("https://meta.example.com/api/").unwrap(),
            "https://meta.example.com/api"
        );
        assert_eq!(
            validate_meta_api_base_url("http://127.0.0.1:8787/").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert_eq!(
            validate_meta_api_base_url("http://localhost:8787").unwrap(),
            "http://localhost:8787"
        );
        for bad in [
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "http://example.com",
            "http://127.0.0.1.evil.example",
            "https://user:pass@example.com",
            "https://example.com/?a=1",
            "https://example.com/#frag",
            " https://example.com",
            "https://example.com/a b",
            "https://example.com/%2e%2e/evil",
            "https://fixture.invalid/prefix/../other",
            "https://fixture.invalid/prefix/./other",
            "https:fixture.invalid",
            "https://example.com\\evil",
            "https://example.com/foo%2fbar",
            "https://example.com/foo%5cbar",
            "not-a-url",
        ] {
            assert!(
                validate_meta_api_base_url(bad).is_err(),
                "must reject {bad:?}"
            );
        }
    }

    #[test]
    fn slice_key_and_path_whitelist_rejects_traversal() {
        for ok in [
            "/v1/snapshots/standard_d5l_3d_decks.json",
            "v1/snapshots/wild_d5l_3d_meta.json",
        ] {
            assert!(normalize_slice_path(ok).is_ok(), "must allow {ok}");
        }
        for bad in [
            "/v1/snapshots/../evil.json",
            "/v1/snapshots/a/b.json",
            "/v1/other/foo.json",
            "/v1/snapshots/foo%2e%2e.json",
            "https://evil.example/v1/snapshots/foo.json",
            "/v1/snapshots/.json",
        ] {
            assert!(normalize_slice_path(bad).is_err(), "must reject {bad:?}");
        }
        assert!(validate_slice_key("standard_d5l_3d_decks").is_ok());
        assert!(validate_slice_key("../evil").is_err());
        assert!(validate_slice_key("a/b").is_err());
    }

    #[test]
    fn cloud_deck_and_tier_slices_decode_locally() {
        let db = CardDb::new(test_cache_dir("decode"), "zhCN");
        let decks = decode_cloud_slice_raw("", "standard_d5l_3d_decks", &db);
        assert!(decks.is_err());

        let raw = sample_decks_slice("2026-12-24");
        let decoded = decode_cloud_slice_raw(&raw, "standard_d5l_3d_decks", &db).unwrap();
        assert_eq!(decoded.kind, "decks");
        let snap = decoded.decks.unwrap();
        assert_eq!(snap.decks.len(), 1, "invalid deck code must be filtered out");
        let d = &snap.decks[0];
        assert_eq!(d.name_zh, "元素法师");
        assert_eq!(d.hero_class, "MAGE");
        assert_eq!(d.total_cards, 3);
        assert_eq!(d.dust_cost, 1680);
        assert_eq!(d.mana_curve[2], 1);
        assert_eq!(d.mana_curve[4], 2);
        assert_eq!(d.hsguru_deck_id.as_deref(), Some("43673340"));

        let meta = decode_cloud_slice_raw(
            &sample_meta_slice("2026-12-24"),
            "standard_d5l_3d_meta",
            &db,
        )
        .unwrap();
        let tiers = meta.tiers.unwrap();
        assert_eq!(tiers.format, 2);
        assert_eq!(tiers.archetypes.len(), 2);
        assert_eq!(tiers.archetypes[0].name_zh, "元素法师");
        assert_eq!(tiers.archetypes[0].hero_class, "MAGE");
        assert_eq!(tiers.archetypes[0].tier, "T1");
        assert_eq!(tiers.archetypes[1].name_zh, "彩虹死亡骑士");
        assert_eq!(tiers.archetypes[1].hero_class, "DEATHKNIGHT");
        assert_eq!(tiers.archetypes[1].tier, "T2");

        // Strict schema validation rejects sparse / mismatched payloads.
        assert!(decode_cloud_slice_raw("{\"schemaVersion\":1}", "standard_d5l_3d_decks", &db).is_err());
        let mut all_bad = serde_json::from_str::<serde_json::Value>(&raw).unwrap();
        all_bad["items"] = serde_json::json!([{ "deckCode": "INVALID_1" }, { "deckCode": "INVALID_2" }]);
        assert!(decode_cloud_slice_raw(
            &all_bad.to_string(),
            "standard_d5l_3d_decks",
            &db
        )
        .is_err());
        let mut wrong_key = serde_json::from_str::<serde_json::Value>(&raw).unwrap();
        wrong_key["key"] = serde_json::json!("standard_top1k_3d_decks");
        assert!(decode_cloud_slice_raw(
            &wrong_key.to_string(),
            "standard_d5l_3d_decks",
            &db
        )
        .is_err());
        let mut wrong_kind = serde_json::from_str::<serde_json::Value>(&raw).unwrap();
        wrong_kind["kind"] = serde_json::json!("meta");
        assert!(decode_cloud_slice_raw(
            &wrong_kind.to_string(),
            "standard_d5l_3d_decks",
            &db
        )
        .is_err());
        let mut empty_items = serde_json::from_str::<serde_json::Value>(&raw).unwrap();
        empty_items["items"] = serde_json::json!([]);
        let empty_decoded = decode_cloud_slice_raw(
            &empty_items.to_string(),
            "standard_d5l_3d_decks",
            &db,
        )
        .unwrap();
        assert_eq!(empty_decoded.decks.unwrap().decks.len(), 0);
    }

    #[tokio::test]
    async fn slice_refresh_handles_etag_304_and_keeps_data_day_stale() {
        let cache_dir = test_cache_dir("etag304");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let old_day = "2026-12-23";
        let (base, saw_etag) = spawn_http_server(
            "HTTP/1.1 304 Not Modified\r\nETag: \"etag-v1\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            Some("\"etag-v1\""),
        );
        std::fs::write(slice_file(&cache_dir, key), sample_decks_slice(old_day)).unwrap();
        write_cache_meta(
            &slice_meta_file(&cache_dir, key),
            &MetaCacheMeta {
                etag: Some("\"etag-v1\"".to_string()),
                day_key: old_day.to_string(),
                checked_day: old_day.to_string(),
                fetched_at: 1,
                updated_at: 1_700_000_000,
                source_url: None,
                api_base_url: base.clone(),
            },
        )
        .unwrap();

        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T08:00:00+08:00")
            .unwrap()
            .timestamp();
        let resp = refresh_slice_in_dir(
            &cache_dir,
            &base,
            key,
            "/v1/snapshots/standard_d5l_3d_decks.json",
            None,
            None,
            &db,
            now,
        )
        .await;
        assert!(saw_etag.load(Ordering::SeqCst), "If-None-Match must be sent");
        assert!(resp.not_modified);
        assert!(resp.from_cache);
        assert!(resp.error.is_none());
        assert!(
            resp.stale,
            "304 only updates checked_day; old data dayKey must remain stale"
        );
        assert_eq!(resp.decks.as_ref().unwrap().decks.len(), 1);
        let meta = read_cache_meta(&slice_meta_file(&cache_dir, key)).unwrap();
        assert_eq!(meta.day_key, old_day);
        assert_eq!(meta.checked_day, "2026-12-24");
        assert_eq!(meta.etag.as_deref(), Some("\"etag-v1\""));
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn slice_refresh_falls_back_to_existing_cache_when_offline() {
        let cache_dir = test_cache_dir("offline");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let old_day = "2026-12-23";

        // Bind then drop to obtain a definitely closed local port.
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let base = format!("http://127.0.0.1:{}", port);
        std::fs::write(slice_file(&cache_dir, key), sample_decks_slice(old_day)).unwrap();
        write_cache_meta(
            &slice_meta_file(&cache_dir, key),
            &MetaCacheMeta {
                etag: Some("\"etag-v1\"".to_string()),
                day_key: old_day.to_string(),
                checked_day: old_day.to_string(),
                fetched_at: 1,
                updated_at: 1_700_000_000,
                source_url: None,
                api_base_url: base.clone(),
            },
        )
        .unwrap();

        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let resp = refresh_slice_in_dir(
            &cache_dir,
            &base,
            key,
            "/v1/snapshots/standard_d5l_3d_decks.json",
            None,
            None,
            &db,
            now,
        )
        .await;
        assert!(resp.error.as_deref().unwrap_or("").contains("已回退本地缓存"));
        assert_eq!(
            resp.decks.as_ref().unwrap().decks.len(),
            1,
            "existing cache must never be cleared on network failure"
        );
        assert!(slice_file(&cache_dir, key).exists());
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn cold_cache_never_sends_manifest_etag_and_retries_304_unconditionally() {
        let cache_dir = test_cache_dir("cold304");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let body = sample_decks_slice("2026-12-24");
        let ok = http_ok_json(&body, Some("\"fresh-etag\""));
        let (base, seen) = spawn_http_sequence(vec![
            "HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ok,
        ]);
        let desc = descriptor_for(key, "decks", 2, "d5l", "3d");
        let resp = refresh_slice_in_dir(
            &cache_dir,
            &base,
            key,
            "/v1/snapshots/standard_d5l_3d_decks.json",
            Some("\"manifest-etag\""),
            Some(&desc),
            &db,
            now,
        )
        .await;
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2, "304 without body must retry once");
        for req in requests.iter() {
            assert!(
                !req.contains("if-none-match"),
                "cold cache must never send manifest ETag: {req}"
            );
        }
        assert!(resp.error.is_none());
        assert_eq!(resp.decks.as_ref().unwrap().decks.len(), 1);
        assert!(slice_file(&cache_dir, key).exists());
        let meta = read_cache_meta(&slice_meta_file(&cache_dir, key)).unwrap();
        assert_eq!(meta.api_base_url, base);
        assert_eq!(meta.etag.as_deref(), Some("\"fresh-etag\""));
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn abnormal_slice_responses_do_not_overwrite_good_cache() {
        let cache_dir = test_cache_dir("abnormal");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let good = sample_decks_slice("2026-12-24");

        let response_206 = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            good.len(),
            good
        );
        let response_206: &'static str = Box::leak(response_206.into_boxed_str());
        let response_sparse = http_ok_json("{\"schemaVersion\":1}", None);

        let mut all_bad = serde_json::from_str::<serde_json::Value>(&good).unwrap();
        all_bad["items"] = serde_json::json!([
            { "deckCode": "INVALID_1", "rawName": "Bad A" },
            { "deckCode": "INVALID_2", "rawName": "Bad B" }
        ]);
        let bad_body = all_bad.to_string();
        let response_all_bad = http_ok_json(&bad_body, None);

        let mut wrong_key = serde_json::from_str::<serde_json::Value>(&good).unwrap();
        wrong_key["key"] = serde_json::json!("standard_top1k_3d_decks");
        let wrong_key_body = wrong_key.to_string();
        let response_wrong_key = http_ok_json(&wrong_key_body, None);

        let (base, _seen) = spawn_http_sequence(vec![
            response_206,
            response_sparse,
            response_all_bad,
            response_wrong_key,
        ]);
        std::fs::write(slice_file(&cache_dir, key), &good).unwrap();
        write_cache_meta(
            &slice_meta_file(&cache_dir, key),
            &MetaCacheMeta {
                etag: Some("\"good-etag\"".to_string()),
                day_key: "2026-12-24".to_string(),
                checked_day: "2026-12-24".to_string(),
                fetched_at: 1,
                updated_at: 1_700_000_000,
                source_url: None,
                api_base_url: base.clone(),
            },
        )
        .unwrap();

        for _ in 0..4 {
            let resp = refresh_slice_in_dir(
                &cache_dir,
                &base,
                key,
                "/v1/snapshots/standard_d5l_3d_decks.json",
                None,
                None,
                &db,
                now,
            )
            .await;
            assert!(
                resp.error.as_deref().unwrap_or("").contains("已回退本地缓存"),
                "abnormal response must fall back: {:?}",
                resp.error
            );
            assert_eq!(resp.decks.as_ref().unwrap().decks.len(), 1);
            assert_eq!(
                std::fs::read_to_string(slice_file(&cache_dir, key)).unwrap(),
                good,
                "good cache body must not be overwritten"
            );
            let meta = read_cache_meta(&slice_meta_file(&cache_dir, key)).unwrap();
            assert_eq!(meta.etag.as_deref(), Some("\"good-etag\""));
            assert_eq!(meta.day_key, "2026-12-24");
        }
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn old_data_day_response_is_marked_stale() {
        let cache_dir = test_cache_dir("oldday");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let old_body = sample_decks_slice("2026-12-23");
        let ok = http_ok_json(&old_body, Some("\"old-etag\""));
        let (base, _seen) = spawn_http_sequence(vec![ok]);
        let resp = refresh_slice_in_dir(
            &cache_dir,
            &base,
            key,
            "/v1/snapshots/standard_d5l_3d_decks.json",
            None,
            None,
            &db,
            now,
        )
        .await;
        assert!(resp.error.is_none());
        assert!(
            resp.stale,
            "24th receiving 23rd data must be marked stale instead of masquerading as today's data"
        );
        assert_eq!(resp.day_key.as_deref(), Some("2026-12-23"));
        let meta = read_cache_meta(&slice_meta_file(&cache_dir, key)).unwrap();
        assert_eq!(meta.day_key, "2026-12-23");
        assert_eq!(meta.checked_day, "2026-12-24");
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn manifest_parse_is_strict_and_failed_refresh_preserves_cache() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let cache_dir = test_cache_dir("manifest");
        let base = "https://meta-a.example.com";
        let body = serde_json::json!({
            "schemaVersion": 1,
            "source": "hsguru",
            "dayKey": "2026-12-24",
            "updatedAt": 1_700_000_200_i64,
            "slices": [
                {
                    "key": "standard_d5l_3d_decks",
                    "kind": "decks",
                    "format": 2,
                    "rank": "d5l",
                    "period": "3d",
                    "count": 30,
                    "updatedAt": 1_700_000_000_i64,
                    "etag": "\"etag-v1\"",
                    "path": "/v1/snapshots/standard_d5l_3d_decks.json"
                }
            ]
        })
        .to_string();
        let manifest = parse_manifest_body(&body).unwrap();
        assert_eq!(manifest.slices.len(), 1);
        assert_eq!(manifest.slices[0].key, "standard_d5l_3d_decks");
        assert_eq!(manifest.slices[0].path, "/v1/snapshots/standard_d5l_3d_decks.json");

        // `{}` / missing slices / mismatched path are rejected strictly.
        assert!(parse_manifest_body("{}").is_err());
        assert!(parse_manifest_body("{\"schemaVersion\":1}").is_err());
        let mut bad_path = serde_json::from_str::<serde_json::Value>(&body).unwrap();
        bad_path["slices"][0]["path"] = serde_json::json!("/v1/snapshots/other.json");
        assert!(parse_manifest_body(&bad_path.to_string()).is_err());

        let json = serde_json::to_vec(&manifest).unwrap();
        write_atomic(&manifest_file(&cache_dir), &json).unwrap();
        let meta = MetaCacheMeta {
            etag: Some("\"manifest-v1\"".to_string()),
            day_key: "2026-12-24".to_string(),
            checked_day: "2026-12-24".to_string(),
            fetched_at: now,
            updated_at: manifest.updated_at,
            source_url: None,
            api_base_url: base.to_string(),
        };
        write_cache_meta(&manifest_meta_file(&cache_dir), &meta).unwrap();
        let (cached, cached_meta, stale) = read_manifest_cache(&cache_dir, base, now);
        assert!(cached.is_some());
        assert_eq!(cached_meta.as_ref().unwrap().etag.as_deref(), Some("\"manifest-v1\""));
        assert!(!stale);

        // A malformed `{}` 200 response must fall back and keep the cached manifest file.
        let before = std::fs::read(manifest_file(&cache_dir)).unwrap();
        let resp = apply_manifest_outcome(
            &cache_dir,
            base,
            cached.clone(),
            cached_meta,
            Ok(HttpBodyOutcome::Modified {
                body: "{}".to_string(),
                etag: Some("\"bad\"".to_string()),
            }),
            now,
        );
        assert!(resp.error.as_deref().unwrap_or("").contains("已回退本地缓存"));
        assert!(resp.manifest.is_some());
        assert_eq!(std::fs::read(manifest_file(&cache_dir)).unwrap(), before);
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn switching_sources_isolates_cache_and_etag() {
        let root = test_cache_dir("sources");
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let db = CardDb::new(root.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";

        let dir_a = meta_cloud_cache_subdir(&root, "https://meta-a.example.com");
        let dir_b = meta_cloud_cache_subdir(&root, "https://meta-b.example.com");
        let dir_a_prefix = meta_cloud_cache_subdir(&root, "https://meta-a.example.com/prefix");
        assert_ne!(dir_a, dir_b);
        assert_ne!(dir_a, dir_a_prefix);
        assert_ne!(source_cache_key("https://meta-a.example.com"), source_cache_key("https://meta-b.example.com"));

        std::fs::create_dir_all(&dir_a).unwrap();
        let good_a = sample_decks_slice("2026-12-24");
        std::fs::write(slice_file(&dir_a, key), &good_a).unwrap();
        write_cache_meta(
            &slice_meta_file(&dir_a, key),
            &MetaCacheMeta {
                etag: Some("\"etag-from-a\"".to_string()),
                day_key: "2026-12-24".to_string(),
                checked_day: "2026-12-24".to_string(),
                fetched_at: 1,
                updated_at: 1_700_000_000,
                source_url: None,
                api_base_url: "https://meta-a.example.com".to_string(),
            },
        )
        .unwrap();

        assert!(prior_slice(&root, "https://meta-a.example.com", key, &db).is_some());
        assert!(prior_slice(&root, "https://meta-b.example.com", key, &db).is_none());
        assert!(prior_slice(&root, "https://meta-a.example.com", "../other", &db).is_none());
        // Source B cannot read source A's cache either by directory or by metadata mismatch.
        let expected_desc = default_slice_descriptor(key).unwrap();
        assert!(read_cached_slice(
            &dir_b,
            "https://meta-b.example.com",
            key,
            Some(&expected_desc),
            &db,
            now
        )
        .is_err());
        assert!(read_cached_slice(
            &dir_a,
            "https://meta-b.example.com",
            key,
            Some(&expected_desc),
            &db,
            now
        )
        .is_err());

        // Refreshing B from its own empty dir must not send A's manifest ETag.
        let body_b = sample_decks_slice("2026-12-24");
        let ok_b = http_ok_json(&body_b, Some("\"etag-from-b\""));
        let (base_b, seen_b) = spawn_http_sequence(vec![ok_b]);
        let dir_b_actual = meta_cloud_cache_subdir(&root, &base_b);
        let resp = refresh_slice_in_dir(
            &dir_b_actual,
            &base_b,
            key,
            "/v1/snapshots/standard_d5l_3d_decks.json",
            Some("\"etag-from-a\""),
            None,
            &db,
            now,
        )
        .await;
        let requests = seen_b.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            !requests[0].contains("if-none-match"),
            "source B must not receive source A's ETag"
        );
        assert!(resp.error.is_none());
        let meta_b = read_cache_meta(&slice_meta_file(&dir_b_actual, key)).unwrap();
        assert_eq!(meta_b.api_base_url, base_b);
        // Source A cache remains untouched.
        assert_eq!(std::fs::read_to_string(slice_file(&dir_a, key)).unwrap(), good_a);
        let meta_a = read_cache_meta(&slice_meta_file(&dir_a, key)).unwrap();
        assert_eq!(meta_a.api_base_url, "https://meta-a.example.com");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn slice_descriptor_mismatch_without_manifest_is_rejected_and_preserves_cache() {
        let cache_dir = test_cache_dir("descriptor-mismatch");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let good = sample_decks_slice("2026-12-24");

        let mut wrong_rank = serde_json::from_str::<serde_json::Value>(&good).unwrap();
        wrong_rank["rank"] = serde_json::json!("top1k");
        let wrong_rank_body = wrong_rank.to_string();
        let resp_rank = http_ok_json(&wrong_rank_body, None);

        let mut wrong_period = serde_json::from_str::<serde_json::Value>(&good).unwrap();
        wrong_period["period"] = serde_json::json!("7d");
        let wrong_period_body = wrong_period.to_string();
        let resp_period = http_ok_json(&wrong_period_body, None);

        let (base, _seen) = spawn_http_sequence(vec![resp_rank, resp_period]);
        std::fs::write(slice_file(&cache_dir, key), &good).unwrap();
        write_cache_meta(
            &slice_meta_file(&cache_dir, key),
            &MetaCacheMeta {
                etag: Some("\"good-etag\"".to_string()),
                day_key: "2026-12-24".to_string(),
                checked_day: "2026-12-24".to_string(),
                fetched_at: 1,
                updated_at: 1_700_000_000,
                source_url: None,
                api_base_url: base.clone(),
            },
        )
        .unwrap();

        // No local manifest: the built-in descriptor for standard_d5l_3d_decks must be used.
        for _ in 0..2 {
            let resp = refresh_slice_in_dir(
                &cache_dir,
                &base,
                key,
                "/v1/snapshots/standard_d5l_3d_decks.json",
                None,
                None,
                &db,
                now,
            )
            .await;
            assert!(
                resp.error.as_deref().unwrap_or("").contains("已回退本地缓存"),
                "descriptor mismatch must fall back: {:?}",
                resp.error
            );
            assert_eq!(resp.decks.as_ref().unwrap().decks.len(), 1);
            assert_eq!(
                std::fs::read_to_string(slice_file(&cache_dir, key)).unwrap(),
                good,
                "mismatched rank/period must not overwrite good cache"
            );
        }
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn unknown_slice_key_without_manifest_is_rejected() {
        let cache_dir = test_cache_dir("unknown-key");
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let base = "https://meta.example.com";
        let expected = resolve_slice_descriptor_for_dir(
            &cache_dir,
            base,
            "standard_d5l_3d_decks",
            now,
        )
        .unwrap();
        assert_eq!(expected.kind, "decks");
        assert_eq!(expected.format, 2);
        assert_eq!(expected.rank, "d5l");
        assert_eq!(expected.period, "3d");
        assert!(resolve_slice_descriptor_for_dir(
            &cache_dir,
            base,
            "custom_unknown_decks",
            now
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn cached_slice_descriptor_mismatch_is_rejected() {
        let cache_dir = test_cache_dir("cached-mismatch");
        let db = CardDb::new(cache_dir.join("cards"), "zhCN");
        let key = "standard_d5l_3d_decks";
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-24T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let base = "https://meta-a.example.com";
        let mut wrong_rank = serde_json::from_str::<serde_json::Value>(&sample_decks_slice("2026-12-24")).unwrap();
        wrong_rank["rank"] = serde_json::json!("top1k");
        std::fs::write(slice_file(&cache_dir, key), wrong_rank.to_string()).unwrap();
        write_cache_meta(
            &slice_meta_file(&cache_dir, key),
            &MetaCacheMeta {
                etag: Some("\"cached\"".to_string()),
                day_key: "2026-12-24".to_string(),
                checked_day: "2026-12-24".to_string(),
                fetched_at: 1,
                updated_at: 1_700_000_000,
                source_url: None,
                api_base_url: base.to_string(),
            },
        )
        .unwrap();
        let expected = default_slice_descriptor(key).unwrap();
        assert!(
            read_cached_slice(&cache_dir, base, key, Some(&expected), &db, now).is_err(),
            "cached body whose rank does not match the descriptor must be rejected"
        );
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn mulligan_link_parsing_and_url_builder_still_work() {
        assert_eq!(extract_hsguru_deck_id("43673340").as_deref(), Some("43673340"));
        assert_eq!(
            extract_hsguru_deck_id("https://www.hsguru.com/deck/43673340?format=2").as_deref(),
            Some("43673340")
        );
        assert_eq!(
            extract_hsguru_archetype(
                "https://www.hsguru.com/card-stats?archetype=C%27Thun+Druid&format=2"
            )
            .as_deref(),
            Some("C'Thun Druid")
        );
        let url = build_card_stats_url(
            Some("43673340"),
            None,
            2,
            "top_5k",
            "coin",
            "HUNTER",
        )
        .unwrap();
        assert_eq!(
            url,
            "https://www.hsguru.com/card-stats?deck_id=43673340&format=2&rank=top_5k&player_has_coin=yes&opponent_class=HUNTER"
        );
    }

    #[test]
    fn match_deck_to_hsguru_by_similarity() {
        let mut cards = Vec::new();
        for i in 1..=15 {
            cards.push(DeckCardEntry {
                dbf_id: 1000 + i,
                count: 2,
                sideboard_owner: None,
            });
        }
        let local = Deck {
            id: "d-local".into(),
            name: "测试德".into(),
            hero_class: "DRUID".into(),
            format: 2,
            deck_code: "AAE_LOCAL".into(),
            cards: cards.clone(),
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };
        let meta_cards: Vec<ResolvedDeckCard> = cards
            .iter()
            .take(12)
            .map(|c| ResolvedDeckCard {
                is_coin: false,
                dbf_id: c.dbf_id,
                card_id: format!("C_{}", c.dbf_id),
                name: format!("Card {}", c.dbf_id),
                cost: 2,
                rarity: "COMMON".into(),
                card_class: "DRUID".into(),
                count: c.count,
                remaining: c.count as i32,
                generated: false,
                text: String::new(),
                attack: None,
                health: None,
                spell_school: None,
                races: Vec::new(),
                mechanics: Vec::new(),
            })
            .collect();
        let snap = MetaDecksSnapshot {
            source_url: "https://www.hsguru.com/decks".into(),
            updated_at: 100,
            decks: vec![MetaDeckItem {
                id: "AAE_META".into(),
                deck_code: "AAE_META".into(),
                name_zh: "克苏恩德".into(),
                raw_name: "C'Thun Druid".into(),
                hero_class: "DRUID".into(),
                format: 2,
                winrate: Some(55.0),
                games: Some(1000),
                avg_turns: Some(8.2),
                dust_cost: 6400,
                deck_url: Some("https://www.hsguru.com/deck/43673340".into()),
                hsguru_deck_id: Some("43673340".into()),
                hsguru_archetype: Some("C'Thun Druid".into()),
                total_cards: 30,
                mana_curve: [0; 8],
                cards: meta_cards,
                sideboards: Vec::new(),
            }],
        };
        let matched = match_deck_to_hsguru(&local, &snap);
        assert_eq!(matched.0.as_deref(), Some("43673340"));
        assert_eq!(matched.1.as_deref(), Some("C'Thun Druid"));
    }

    #[test]
    fn meta_error_sanitizer_strips_urls_domains_and_hosts() {
        let raw = format!(
            "网络请求失败: error sending request for url ({} /v1/manifest.json): connection failed",
            DEFAULT_META_API_BASE_URL
        );
        let clean = sanitize_meta_error_message(&raw);
        for forbidden in [
            DEFAULT_META_API_BASE_URL,
            "workers.dev",
            "hearthlens-data",
            "https://",
            "http://",
        ] {
            assert!(!clean.contains(forbidden), "leaked {forbidden}: {clean}");
        }
        let env = sanitize_meta_error_message(
            "请求 http://127.0.0.1:8787/v1/x 与 https://env.example.com/path 失败",
        );
        assert!(!env.contains("http://"));
        assert!(!env.contains("https://"));
        assert!(!env.contains("example.com"));
        assert!(!env.contains("127.0.0.1"));
    }

    #[test]
    fn meta_http_status_errors_never_include_domain_or_url() {
        let msg = sanitize_meta_error_message(&classify_meta_http_status_error(502));
        assert!(msg.contains("HTTP 502"), "{msg}");
        for forbidden in [
            DEFAULT_META_API_BASE_URL,
            "workers.dev",
            "hearthlens-data",
            "https://",
            "http://",
        ] {
            assert!(!msg.contains(forbidden), "{msg}");
        }
    }

    #[tokio::test]
    async fn meta_request_errors_classify_timeout_connect_and_http_502_without_urls() {
        // HTTP 502 from a local mock server -> fixed status message, no host.
        let (base, _) = spawn_http_server(
            "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            None,
        );
        let err = http_get_conditional(&build_http_client().unwrap(), &format!("{base}/v1/manifest.json"), None)
            .await
            .unwrap_err();
        assert!(err.contains("HTTP 502"), "{err}");
        for forbidden in [DEFAULT_META_API_BASE_URL, "workers.dev", "hearthlens-data", "https://", "http://"] {
            assert!(!err.contains(forbidden), "leaked {forbidden}: {err}");
        }

        // Connection failure -> classified friendly message, no URL even if reqwest embeds one.
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(120))
            .build()
            .unwrap();
        let connect_err = client
            .get(format!("{DEFAULT_META_API_BASE_URL}/v1/manifest.json"))
            .send()
            .await
            .unwrap_err();
        let connect_msg = sanitize_meta_error_message(&classify_meta_request_error(&connect_err));
        assert!(!connect_msg.is_empty());
        for forbidden in [DEFAULT_META_API_BASE_URL, "workers.dev", "hearthlens-data", "https://", "http://"] {
            assert!(!connect_msg.contains(forbidden), "leaked {forbidden}: {connect_msg}");
        }

        // Timeout against a local listener that accepts but never answers.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _hold = std::thread::spawn(move || {
            if let Ok((_stream, _)) = listener.accept() {
                std::thread::sleep(std::time::Duration::from_millis(600));
            }
        });
        let timeout_err = client
            .get(format!("http://{addr}/v1/manifest.json"))
            .send()
            .await
            .unwrap_err();
        assert!(timeout_err.is_timeout(), "expected timeout error");
        let timeout_msg = sanitize_meta_error_message(&classify_meta_request_error(&timeout_err));
        assert!(timeout_msg.contains("超时"), "{timeout_msg}");
        for forbidden in [DEFAULT_META_API_BASE_URL, "workers.dev", "hearthlens-data", "https://", "http://"] {
            assert!(!timeout_msg.contains(forbidden), "leaked {forbidden}: {timeout_msg}");
        }
    }

    #[tokio::test]
    async fn manifest_and_slice_errors_never_include_fixed_domain() {
        // 502 on manifest refresh falls back with sanitized error.
        let (base, _) = spawn_http_server(
            "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            None,
        );
        let dir = std::env::temp_dir().join(format!("hearthlens-meta-err-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = now_unix_secs();
        let fetched = fetch_slice_http(&base, "/v1/snapshots/standard_d5l_3d_decks.json", None, false).await;
        let db = CardDb::new("target/test_meta_err".into(), "zhCN");
        let resp = apply_slice_outcome(
            &dir,
            &base,
            "standard_d5l_3d_decks",
            None,
            None,
            None,
            None,
            fetched,
            &db,
            now,
        );
        let err = resp.error.unwrap_or_default();
        assert!(err.contains("HTTP 502"), "{err}");
        for forbidden in [DEFAULT_META_API_BASE_URL, "workers.dev", "hearthlens-data", "https://", "http://"] {
            assert!(!err.contains(forbidden), "leaked {forbidden}: {err}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

}
