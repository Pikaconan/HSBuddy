use crate::card_db::CardDb;
use crate::deck_code::{decode_deck_string, extract_deck_code};
use crate::meta_script::{
    build_initialization_script, build_set_card_dict_eval, build_set_config_eval, config_json,
};
use crate::models::{
    class_display_zh, default_meta_last_url, Deck, MetaActionToast, MetaArchetypeItem,
    MetaBrowserStatus, MetaDeckItem, MetaDecksSnapshot, MetaTierSnapshot, MulliganCardStat,
    MulliganGuide, MulliganLookupResult, ResolvedDeckCard, SideboardGroup,
};
use crate::{app_data_root, deck_support::resolve_deck_hero_class, AppState};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, WebviewBuilder,
    WebviewUrl,
};
use uuid::Uuid;

pub const META_WEBVIEW_LABEL: &str = "meta_browser";

/// Check if a URL is allowed to load inside the embedded meta child WebView.
/// Allows internal browser schemes (`about:`, `blob:`, `data:`) required by Cloudflare Turnstile
/// as well as HSGuru/d0nkey and Cloudflare challenge domains (passive user verification only).
pub fn is_allowed_meta_url(url: &Url) -> bool {
    match url.scheme() {
        "about" | "blob" | "data" => return true,
        "https" | "http" => {}
        _ => return false,
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    h == "hsguru.com"
        || h.ends_with(".hsguru.com")
        || h == "d0nkey.top"
        || h.ends_with(".d0nkey.top")
        || h == "cloudflare.com"
        || h.ends_with(".cloudflare.com")
        || h == "cloudflareinsights.com"
        || h.ends_with(".cloudflareinsights.com")
        || h == "hcaptcha.com"
        || h.ends_with(".hcaptcha.com")
}

/// Check if a URL is an actual HSGuru/d0nkey browsing page (excluding Cloudflare `/cdn-cgi/` and `__cf_chl` URLs),
/// suitable for saving as `meta_last_url` and opening in external browser.
pub fn is_hsguru_page_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "https" | "http") {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    let is_hsguru = h == "hsguru.com"
        || h.ends_with(".hsguru.com")
        || h == "d0nkey.top"
        || h.ends_with(".d0nkey.top");
    let has_cf_token = url
        .query()
        .map(|q| q.contains("__cf_chl"))
        .unwrap_or(false);
    is_hsguru && !url.path().starts_with("/cdn-cgi/") && !has_cf_token
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedMetaAction {
    DeckAction {
        action: String, // "copy" | "import"
        code: String,
        name: Option<String>,
    },
    CfState {
        active: bool,
    },
    Snapshot {
        data_b64: String,
    },
    MetaTierSnapshot {
        data_b64: String,
    },
    MulliganSnapshot {
        data_b64: String,
    },
    MulliganError {
        req_id: String,
        cf: bool,
        message: String,
    },
    DeckResolved {
        data_b64: String,
    },
    DeckResolveError {
        req_id: String,
        cf: bool,
        message: String,
    },
}

/// Parse `hsbuddy-action://` messages sent from the isolated child WebView.
pub fn parse_hsbuddy_action(url: &Url) -> Option<ParsedMetaAction> {
    if url.scheme() != "hsbuddy-action" {
        return None;
    }
    let action = url.host_str()?.to_ascii_lowercase();
    match action.as_str() {
        "copy" | "import" => {
            let mut code = String::new();
            let mut name: Option<String> = None;
            for (k, v) in url.query_pairs() {
                match k.as_ref() {
                    "code" => code = v.trim().to_string(),
                    "name" => {
                        let n = v.trim().to_string();
                        if !n.is_empty() {
                            name = Some(n);
                        }
                    }
                    _ => {}
                }
            }
            if code.is_empty() {
                return None;
            }
            Some(ParsedMetaAction::DeckAction { action, code, name })
        }
        "cf-state" => {
            let mut active = false;
            for (k, v) in url.query_pairs() {
                if k == "active" {
                    active = v == "1" || v.eq_ignore_ascii_case("true");
                }
            }
            Some(ParsedMetaAction::CfState { active })
        }
        "snapshot" => {
            for (k, v) in url.query_pairs() {
                if k == "d" && !v.is_empty() {
                    return Some(ParsedMetaAction::Snapshot {
                        data_b64: v.into_owned(),
                    });
                }
            }
            None
        }
        "meta-snapshot" => {
            for (k, v) in url.query_pairs() {
                if k == "d" && !v.is_empty() {
                    return Some(ParsedMetaAction::MetaTierSnapshot {
                        data_b64: v.into_owned(),
                    });
                }
            }
            None
        }
        "mulligan-snapshot" => {
            for (k, v) in url.query_pairs() {
                if k == "d" && !v.is_empty() {
                    return Some(ParsedMetaAction::MulliganSnapshot {
                        data_b64: v.into_owned(),
                    });
                }
            }
            None
        }
        "mulligan-error" => {
            let mut req_id = String::new();
            let mut cf = false;
            let mut message = String::new();
            for (k, v) in url.query_pairs() {
                match k.as_ref() {
                    "reqId" => req_id = v.into_owned(),
                    "cf" => cf = v == "1" || v.eq_ignore_ascii_case("true"),
                    "msg" => message = v.into_owned(),
                    _ => {}
                }
            }
            Some(ParsedMetaAction::MulliganError {
                req_id,
                cf,
                message,
            })
        }
        "deck-resolved" => {
            for (k, v) in url.query_pairs() {
                if k == "d" && !v.is_empty() {
                    return Some(ParsedMetaAction::DeckResolved {
                        data_b64: v.into_owned(),
                    });
                }
            }
            None
        }
        "deck-resolve-error" => {
            let mut req_id = String::new();
            let mut cf = false;
            let mut message = String::new();
            for (k, v) in url.query_pairs() {
                match k.as_ref() {
                    "reqId" => req_id = v.into_owned(),
                    "cf" => cf = v == "1" || v.eq_ignore_ascii_case("true"),
                    "msg" => message = v.into_owned(),
                    _ => {}
                }
            }
            Some(ParsedMetaAction::DeckResolveError {
                req_id,
                cf,
                message,
            })
        }
        _ => None,
    }
}

/// Validate deck code strictly with `decode_deck_string` before performing clipboard copy or DB upsert.
pub fn validate_and_extract_code(
    raw: &str,
) -> Result<(String, crate::deck_code::DecodedDeck), String> {
    let clean = extract_deck_code(raw)
        .ok_or_else(|| "无效的炉石卡组代码格式（未检测到 AAE 开头代码）".to_string())?;
    let decoded = decode_deck_string(&clean)?;
    Ok((clean, decoded))
}

#[derive(Debug, Deserialize)]
struct RawSnapshotPayload {
    u: Option<String>,
    #[serde(default)]
    cid: Option<String>,
    #[serde(default)]
    idx: Option<usize>,
    #[serde(default)]
    tot: Option<usize>,
    items: Vec<RawExtractedDeck>,
}

#[derive(Debug, Deserialize)]
struct RawExtractedDeck {
    c: String,
    #[serde(default)]
    n: String,
    #[serde(default)]
    a: Option<String>,
    #[serde(default)]
    w: Option<f64>,
    #[serde(default)]
    g: Option<u32>,
    #[serde(default)]
    t: Option<f64>,
    #[serde(default)]
    d: Option<u32>,
    #[serde(default)]
    u: Option<String>,
    #[serde(default)]
    id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawDeckResolvePayload {
    #[serde(default, rename = "reqId")]
    req_id: Option<String>,
    #[serde(default)]
    u: Option<String>,
    #[serde(default)]
    did: Option<String>,
    #[serde(default)]
    arch: Option<String>,
    #[serde(default)]
    items: Vec<RawExtractedDeck>,
}

#[derive(Debug, Clone)]
struct DecodedDeckResolve {
    did: Option<String>,
    arch: Option<String>,
    decks: Vec<MetaDeckItem>,
}

#[derive(Debug, Deserialize)]
struct RawMulliganCard {
    d: u32,
    #[serde(default)]
    m: Option<f64>,
    #[serde(default)]
    ms: u32,
    #[serde(default)]
    r: Option<f64>,
    #[serde(default)]
    rs: u32,
    #[serde(default)]
    n: Option<f64>,
    #[serde(default)]
    ns: u32,
    #[serde(default)]
    k: Option<f64>,
    #[serde(default)]
    ks: u32,
}

#[derive(Debug, Deserialize)]
struct RawMulliganPayload {
    #[serde(default)]
    u: Option<String>,
    #[serde(default)]
    did: Option<String>,
    #[serde(default)]
    arch: Option<String>,
    #[serde(default)]
    fmt: Option<u32>,
    #[serde(default)]
    rk: Option<String>,
    #[serde(default)]
    cm: Option<String>,
    #[serde(default)]
    opp: Option<String>,
    #[serde(default, rename = "reqId")]
    req_id: Option<String>,
    #[serde(default)]
    cards: Vec<RawMulliganCard>,
}

static MULLIGAN_WAITERS: once_cell::sync::Lazy<
    std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<Result<MulliganGuide, String>>>>,
> = once_cell::sync::Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

static DECK_RESOLVE_WAITERS: once_cell::sync::Lazy<
    std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<Result<DecodedDeckResolve, String>>>>,
> = once_cell::sync::Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

#[derive(Default)]
struct MetaDeckCatalog {
    loaded: bool,
    by_code: HashMap<String, MetaDeckItem>,
}

static META_DECK_CATALOG: once_cell::sync::Lazy<std::sync::Mutex<MetaDeckCatalog>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(MetaDeckCatalog::default()));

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
        // Cap persisted catalog to 300 entries (preferring entries with deck_id & higher games)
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
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::copy(&tmp, &path);
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}

static LIVE_MULLIGAN_COOLDOWN: once_cell::sync::Lazy<
    std::sync::Mutex<HashMap<(String, u32, String, String, String), Instant>>,
> = once_cell::sync::Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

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

/// Extract HSGuru archetype query parameter if user pasted an archetype card-stats or decks URL.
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

pub fn decode_mulligan_snapshot_payload(
    data_b64: &str,
    card_db: &CardDb,
) -> Result<(Option<String>, MulliganGuide), String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Mulligan base64 decode error: {}", e))?;
    let payload: RawMulliganPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Mulligan JSON decode error: {}", e))?;

    let deck_id_num = payload
        .did
        .as_deref()
        .and_then(extract_hsguru_deck_id)
        .or_else(|| payload.u.as_deref().and_then(extract_hsguru_deck_id));
    let archetype = payload
        .arch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| payload.u.as_deref().and_then(extract_hsguru_archetype));
    let source_key = build_mulligan_source_key(deck_id_num.as_deref(), archetype.as_deref())
        .ok_or_else(|| "Mulligan payload missing deck_id and archetype".to_string())?;

    let format = if payload.fmt == Some(1) { 1 } else { 2 };
    let rank_bracket = normalize_mulligan_rank(payload.rk.as_deref().unwrap_or("")).to_string();
    let coin_mode = match payload.cm.as_deref() {
        Some("first") => "first".to_string(),
        Some("coin") => "coin".to_string(),
        _ => "all".to_string(),
    };
    let opponent_class = payload
        .opp
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ALL".to_string());

    let mut cards: Vec<MulliganCardStat> = payload
        .cards
        .into_iter()
        .filter(|c| c.d > 0)
        .filter_map(|c| {
            let info = card_db.get_by_dbf(c.d);
            if info.is_some_and(|i| crate::models::is_coin_card(&i.card_id, Some(i))) {
                return None;
            }
            Some(MulliganCardStat {
                dbf_id: c.d,
                card_id: info
                    .map(|i| i.card_id.clone())
                    .unwrap_or_else(|| format!("DBF_{}", c.d)),
                name: info
                    .map(|i| i.name.clone())
                    .unwrap_or_else(|| format!("卡牌 #{}", c.d)),
                cost: info.map(|i| i.cost).unwrap_or(0),
                mulligan_impact: c.m,
                mulligan_samples: c.ms,
                drawn_impact: c.r,
                drawn_samples: c.rs,
                not_drawn_impact: c.n,
                not_drawn_samples: c.ns,
                kept_impact: c.k,
                kept_samples: c.ks,
            })
        })
        .collect();

    cards.sort_by(|a, b| {
        b.mulligan_impact
            .unwrap_or(f64::NEG_INFINITY)
            .partial_cmp(&a.mulligan_impact.unwrap_or(f64::NEG_INFINITY))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cost.cmp(&b.cost))
    });

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    Ok((
        payload.req_id,
        MulliganGuide {
            source_key,
            deck_id_num,
            archetype,
            format,
            rank_bracket,
            coin_mode,
            opponent_class,
            source_url: payload.u.unwrap_or_default(),
            cards,
            fetched_at: now,
        },
    ))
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

    // 1. Exact deck code match
    if let Some(exact) = candidates.iter().find(|d| d.deck_code == deck.deck_code) {
        let (did, arch) = extract_meta_deck_identity(exact);
        if did.is_some() || arch.is_some() {
            return (did, arch);
        }
    }

    // 2. Card multiset overlap (mainboard >= 22 cards shared in same class & format)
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

/// Match a local deck (even if tweaked by 2-4 tech cards) to the best HSGuru deck/archetype
/// present in the cached `MetaDecksSnapshot`.
pub fn match_deck_to_hsguru(
    deck: &Deck,
    snapshot: &MetaDecksSnapshot,
) -> (Option<String>, Option<String>) {
    match_deck_to_items(deck, snapshot.decks.iter())
}

#[derive(Debug, Deserialize)]
struct RawMetaTierPayload {
    u: Option<String>,
    #[serde(default)]
    cid: Option<String>,
    #[serde(default)]
    idx: Option<usize>,
    #[serde(default)]
    tot: Option<usize>,
    items: Vec<RawExtractedArchetype>,
}

struct DeckChunkBatch {
    cid: String,
    source_url: String,
    total_chunks: usize,
    chunks: HashMap<usize, Vec<MetaDeckItem>>,
}

struct TierChunkBatch {
    cid: String,
    source_url: String,
    total_chunks: usize,
    chunks: HashMap<usize, Vec<MetaArchetypeItem>>,
}

static DECK_CHUNK_BATCH: once_cell::sync::Lazy<std::sync::Mutex<Option<DeckChunkBatch>>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(None));
static TIER_CHUNK_BATCH: once_cell::sync::Lazy<std::sync::Mutex<Option<TierChunkBatch>>> =
    once_cell::sync::Lazy::new(|| std::sync::Mutex::new(None));

#[derive(Debug, Deserialize)]
struct RawExtractedArchetype {
    n: String,
    #[serde(default)]
    t: Option<String>,
    #[serde(default)]
    w: Option<f64>,
    #[serde(default)]
    p: Option<f64>,
    #[serde(default)]
    g: Option<u32>,
    #[serde(default)]
    c: Option<String>,
    #[serde(default)]
    u: Option<String>,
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
        if lower.contains("warrior") {
            return "WARRIOR".to_string();
        }
        if lower.contains("shaman") {
            return "SHAMAN".to_string();
        }
        if lower.contains("rogue") {
            return "ROGUE".to_string();
        }
        if lower.contains("paladin") {
            return "PALADIN".to_string();
        }
        if lower.contains("hunter") {
            return "HUNTER".to_string();
        }
        if lower.contains("druid") {
            return "DRUID".to_string();
        }
        if lower.contains("warlock") {
            return "WARLOCK".to_string();
        }
        if lower.contains("mage") {
            return "MAGE".to_string();
        }
        if lower.contains("priest") {
            return "PRIEST".to_string();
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

/// Decode Base64URL `/meta` archetype tier payload from `meta_inject.js`,
pub fn decode_meta_tier_payload_with_chunks(
    data_b64: &str,
    card_db: &CardDb,
) -> Result<MetaTierSnapshot, String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Meta tier base64 decode error: {}", e))?;
    let payload: RawMetaTierPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Meta tier JSON decode error: {}", e))?;
    let chunk_meta = payload
        .cid
        .clone()
        .zip(payload.idx)
        .zip(payload.tot)
        .filter(|((_, _), tot)| *tot > 1);
    let snap = decode_raw_meta_tier_payload(payload, card_db);

    if let Some(((cid, idx), tot)) = chunk_meta {
        let mut guard = TIER_CHUNK_BATCH.lock().unwrap();
        let needs_reset = guard
            .as_ref()
            .map(|b| b.cid != cid || b.total_chunks != tot)
            .unwrap_or(true);
        if needs_reset {
            *guard = Some(TierChunkBatch {
                cid,
                source_url: snap.source_url.clone(),
                total_chunks: tot,
                chunks: HashMap::new(),
            });
        }
        let batch = guard.as_mut().unwrap();
        batch.chunks.insert(idx, snap.archetypes);
        let mut merged: Vec<MetaArchetypeItem> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for i in 0..batch.total_chunks {
            if let Some(list) = batch.chunks.get(&i) {
                for a in list {
                    if seen.insert(a.id.clone()) {
                        merged.push(a.clone());
                    }
                }
            }
        }
        let out = MetaTierSnapshot {
            source_url: batch.source_url.clone(),
            format: snap.format,
            cf_challenge: false,
            updated_at: snap.updated_at,
            archetypes: merged,
        };
        if batch.chunks.len() >= batch.total_chunks {
            *guard = None;
        }
        return Ok(out);
    }

    Ok(snap)
}

/// translating archetype names into Chinese.
pub fn decode_meta_tier_payload(
    data_b64: &str,
    card_db: &CardDb,
) -> Result<MetaTierSnapshot, String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Meta tier base64 decode error: {}", e))?;
    let payload: RawMetaTierPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Meta tier JSON decode error: {}", e))?;
    Ok(decode_raw_meta_tier_payload(payload, card_db))
}

fn decode_raw_meta_tier_payload(
    payload: RawMetaTierPayload,
    card_db: &CardDb,
) -> MetaTierSnapshot {

    let source_url = payload
        .u
        .unwrap_or_else(|| "https://www.hsguru.com/meta?format=2".to_string());
    let format = if source_url.contains("format=1") { 1 } else { 2 };

    let mut seen: HashSet<String> = HashSet::new();
    let mut archetypes: Vec<MetaArchetypeItem> = Vec::new();

    for item in payload.items {
        let raw_name = item.n.trim().to_string();
        if raw_name.len() < 2 {
            continue;
        }
        let key = raw_name.to_ascii_lowercase();
        if !seen.insert(key.clone()) {
            continue;
        }
        let hero_class = infer_hero_class_from_text(item.c.as_deref(), &raw_name);
        let name_zh = translate_archetype_name(&raw_name, &hero_class, format, card_db);
        let tier = normalize_tier(item.t.as_deref(), item.w);

        archetypes.push(MetaArchetypeItem {
            id: format!("{}:{}", format, key),
            name_zh,
            raw_name,
            hero_class,
            format,
            tier,
            winrate: item.w,
            popularity: item.p,
            games: item.g,
            archetype_url: item.u,
        });
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    MetaTierSnapshot {
        source_url,
        format,
        cf_challenge: false,
        updated_at: now,
        archetypes,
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
    // Already Chinese
    if trimmed.chars().any(|c| ('\u{4e00}'..='\u{9fa5}').contains(&c)) {
        return trimmed.to_string();
    }
    // Direct card name match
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

/// Decode Base64URL snapshot payload (with optional C6 multi-chunk reassembly).
pub fn decode_snapshot_payload_with_chunks(
    data_b64: &str,
    card_db: &CardDb,
) -> Result<MetaDecksSnapshot, String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Snapshot base64 decode error: {}", e))?;
    let payload: RawSnapshotPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Snapshot JSON decode error: {}", e))?;
    let chunk_meta = payload
        .cid
        .clone()
        .zip(payload.idx)
        .zip(payload.tot)
        .filter(|((_, _), tot)| *tot > 1);
    let snap = decode_raw_snapshot_payload(payload, card_db);

    if let Some(((cid, idx), tot)) = chunk_meta {
        let mut guard = DECK_CHUNK_BATCH.lock().unwrap();
        let needs_reset = guard
            .as_ref()
            .map(|b| b.cid != cid || b.total_chunks != tot)
            .unwrap_or(true);
        if needs_reset {
            *guard = Some(DeckChunkBatch {
                cid,
                source_url: snap.source_url.clone(),
                total_chunks: tot,
                chunks: HashMap::new(),
            });
        }
        let batch = guard.as_mut().unwrap();
        batch.chunks.insert(idx, snap.decks);
        let mut merged: Vec<MetaDeckItem> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for i in 0..batch.total_chunks {
            if let Some(list) = batch.chunks.get(&i) {
                for d in list {
                    if seen.insert(d.deck_code.clone()) {
                        merged.push(d.clone());
                    }
                }
            }
        }
        let out = MetaDecksSnapshot {
            source_url: batch.source_url.clone(),
            cf_challenge: false,
            updated_at: snap.updated_at,
            decks: merged,
        };
        if batch.chunks.len() >= batch.total_chunks {
            *guard = None;
        }
        return Ok(out);
    }

    Ok(snap)
}

/// Decode Base64URL snapshot payload from `meta_inject.js`, strictly validating each deck code
/// and hydrating all 30+ cards, sideboards, mana curves, dust costs, and Chinese names locally via `CardDb`.
pub fn decode_snapshot_payload(data_b64: &str, card_db: &CardDb) -> Result<MetaDecksSnapshot, String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Snapshot base64 decode error: {}", e))?;
    let payload: RawSnapshotPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Snapshot JSON decode error: {}", e))?;
    Ok(decode_raw_snapshot_payload(payload, card_db))
}

fn decode_raw_snapshot_payload(payload: RawSnapshotPayload, card_db: &CardDb) -> MetaDecksSnapshot {
    let decks = decode_raw_decks(payload.items, card_db);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    MetaDecksSnapshot {
        source_url: payload.u.unwrap_or_else(default_meta_last_url),
        cf_challenge: false,
        updated_at: now,
        decks,
    }
}

fn decode_raw_decks(items: Vec<RawExtractedDeck>, card_db: &CardDb) -> Vec<MetaDeckItem> {
    let mut seen_codes: HashSet<String> = HashSet::new();
    let mut decks: Vec<MetaDeckItem> = Vec::new();

    for item in items {
        let Ok((clean_code, decoded)) = validate_and_extract_code(&item.c) else {
            continue;
        };
        if !seen_codes.insert(clean_code.clone()) {
            continue;
        }
        let hero_dbf_id = decoded.heroes.first().copied().unwrap_or(637);
        let hero_class = resolve_deck_hero_class(hero_dbf_id, &decoded.cards, card_db);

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

        let name_zh = translate_archetype_name(&item.n, &hero_class, decoded.format, card_db);
        let dust_cost = item.d.filter(|&d| d > 0).unwrap_or(computed_dust);
        let hsguru_deck_id = item
            .id
            .as_deref()
            .and_then(extract_hsguru_deck_id)
            .or_else(|| item.u.as_deref().and_then(extract_hsguru_deck_id));
        let hsguru_archetype = item
            .a
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| item.u.as_deref().and_then(extract_hsguru_archetype));

        decks.push(MetaDeckItem {
            id: clean_code.clone(),
            deck_code: clean_code,
            name_zh,
            raw_name: item.n,
            hero_class,
            format: decoded.format,
            winrate: item.w,
            games: item.g,
            avg_turns: item.t,
            dust_cost,
            deck_url: item.u,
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

fn decode_deck_resolve_payload(
    data_b64: &str,
    card_db: &CardDb,
) -> Result<(Option<String>, DecodedDeckResolve), String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Deck resolve base64 decode error: {}", e))?;
    let payload: RawDeckResolvePayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Deck resolve JSON decode error: {}", e))?;
    let did = payload
        .did
        .as_deref()
        .and_then(extract_hsguru_deck_id)
        .or_else(|| payload.u.as_deref().and_then(extract_hsguru_deck_id));
    let arch = payload
        .arch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| payload.u.as_deref().and_then(extract_hsguru_archetype));
    let decks = decode_raw_decks(payload.items, card_db);
    Ok((payload.req_id, DecodedDeckResolve { did, arch, decks }))
}

/// Native helper: copy a validated deck code (with Chinese name comment) to clipboard
/// while suppressing the clipboard auto-jump watcher for 5s.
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

/// Native helper: import a validated deck code silently into SQLite deck library (deduplicated)
/// and optionally set it as the active tracking deck immediately.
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

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let (meta_deck_id, meta_archetype) = {
        let snap = state.meta_decks.lock().unwrap();
        snap.decks
            .iter()
            .find(|d| d.deck_code == clean_code)
            .map(|d| {
                (
                    d.hsguru_deck_id
                        .clone()
                        .or_else(|| d.deck_url.as_deref().and_then(extract_hsguru_deck_id)),
                    if !d.raw_name.trim().is_empty() {
                        Some(d.raw_name.trim().to_string())
                    } else {
                        None
                    },
                )
            })
            .unwrap_or((None, None))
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

async fn handle_hsbuddy_action(app: AppHandle, parsed: ParsedMetaAction) {
    match parsed {
        ParsedMetaAction::DeckAction { action, code, name } => {
            let res = if action == "copy" {
                copy_meta_deck(&app, &code, name).await
            } else {
                import_meta_deck(&app, &code, name, false).await
            };
            if let Err(err) = res {
                let _ = app.emit(
                    "meta-action-toast",
                    MetaActionToast {
                        kind: "error".to_string(),
                        title: "卡组操作失败".to_string(),
                        message: err,
                        deck_id: None,
                        deck_name: None,
                    },
                );
            }
        }
        ParsedMetaAction::CfState { active } => {
            let state = app.state::<AppState>();
            {
                let mut snap = state.meta_decks.lock().unwrap();
                snap.cf_challenge = active;
            }
            {
                let mut tsnap = state.meta_tiers.lock().unwrap();
                tsnap.cf_challenge = active;
            }
            let _ = app.emit("meta-cf-state", active);
        }
        ParsedMetaAction::Snapshot { data_b64 } => {
            let state = app.state::<AppState>();
            let decoded_res = {
                let db = state.card_db.read().await;
                decode_snapshot_payload_with_chunks(&data_b64, &db)
            };
            if let Ok(snapshot) = decoded_res {
                merge_into_meta_catalog(&app, &snapshot.decks);
                {
                    let mut guard = state.meta_decks.lock().unwrap();
                    *guard = snapshot.clone();
                }
                let _ = app.emit("meta-cf-state", false);
                let _ = app.emit("meta-decks-updated", &snapshot);
            }
        }
        ParsedMetaAction::MetaTierSnapshot { data_b64 } => {
            let state = app.state::<AppState>();
            let decoded_res = {
                let db = state.card_db.read().await;
                decode_meta_tier_payload_with_chunks(&data_b64, &db)
            };
            if let Ok(snapshot) = decoded_res {
                {
                    let mut guard = state.meta_tiers.lock().unwrap();
                    *guard = snapshot.clone();
                }
                let _ = app.emit("meta-cf-state", false);
                let _ = app.emit("meta-tiers-updated", &snapshot);
            }
        }
        ParsedMetaAction::MulliganSnapshot { data_b64 } => {
            let state = app.state::<AppState>();
            let decoded_res = {
                let db = state.card_db.read().await;
                decode_mulligan_snapshot_payload(&data_b64, &db)
            };
            match decoded_res {
                Ok((req_id, guide)) => {
                    if let Ok(storage) = state.storage.lock() {
                        if let Err(e) = storage.upsert_mulligan_guide(&guide) {
                            crate::app_log::error(
                                "mulligan",
                                format!("Failed to persist mulligan guide: {}", e),
                            );
                        }
                    }
                    if let Some(rid) = req_id {
                        if let Some(tx) = MULLIGAN_WAITERS.lock().unwrap().remove(&rid) {
                            let _ = tx.send(Ok(guide.clone()));
                        }
                    }
                    let _ = app.emit("mulligan-guide-updated", &guide);
                }
                Err(e) => {
                    crate::app_log::warn("mulligan", format!("Decode mulligan payload failed: {}", e));
                }
            }
        }
        ParsedMetaAction::MulliganError {
            req_id,
            cf,
            message,
        } => {
            if cf {
                let state = app.state::<AppState>();
                {
                    state.meta_decks.lock().unwrap().cf_challenge = true;
                    state.meta_tiers.lock().unwrap().cf_challenge = true;
                }
                let _ = app.emit("meta-cf-state", true);
            }
            if !req_id.is_empty() {
                if let Some(tx) = MULLIGAN_WAITERS.lock().unwrap().remove(&req_id) {
                    let _ = tx.send(Err(if message.is_empty() {
                        "获取留牌数据失败".to_string()
                    } else {
                        message
                    }));
                }
            }
        }
        ParsedMetaAction::DeckResolved { data_b64 } => {
            let state = app.state::<AppState>();
            let decoded_res = {
                let db = state.card_db.read().await;
                decode_deck_resolve_payload(&data_b64, &db)
            };
            match decoded_res {
                Ok((req_id, resolved)) => {
                    if !resolved.decks.is_empty() {
                        merge_into_meta_catalog(&app, &resolved.decks);
                    }
                    if let Some(rid) = req_id {
                        if let Some(tx) = DECK_RESOLVE_WAITERS.lock().unwrap().remove(&rid) {
                            let _ = tx.send(Ok(resolved));
                        }
                    }
                }
                Err(e) => {
                    crate::app_log::warn(
                        "mulligan",
                        format!("Decode deck resolve payload failed: {}", e),
                    );
                }
            }
        }
        ParsedMetaAction::DeckResolveError {
            req_id,
            cf,
            message,
        } => {
            if cf {
                let state = app.state::<AppState>();
                {
                    state.meta_decks.lock().unwrap().cf_challenge = true;
                    state.meta_tiers.lock().unwrap().cf_challenge = true;
                }
                let _ = app.emit("meta-cf-state", true);
            }
            if !req_id.is_empty() {
                if let Some(tx) = DECK_RESOLVE_WAITERS.lock().unwrap().remove(&req_id) {
                    let _ = tx.send(Err(if message.is_empty() {
                        "自动匹配驴子网构筑失败".to_string()
                    } else {
                        message
                    }));
                }
            }
        }
    }
}

async fn ensure_meta_webview_ready(app: &AppHandle) -> Result<tauri::Webview, String> {
    if app.get_webview(META_WEBVIEW_LABEL).is_none() {
        sync_meta_webview(app, false, 0.0, 0.0, 0.0, 0.0, true).await?;
        tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    }
    app.get_webview(META_WEBVIEW_LABEL)
        .ok_or_else(|| "内置环境浏览器未就绪，请先打开「环境卡组」页面".to_string())
}

async fn resolve_deck_hsguru_via_webview(
    app: &AppHandle,
    deck: &Deck,
    deck_sig: &str,
) -> Result<(Option<String>, Option<String>), String> {
    let wv = ensure_meta_webview_ready(app).await?;
    let req_id = Uuid::new_v4().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<DecodedDeckResolve, String>>();
    DECK_RESOLVE_WAITERS
        .lock()
        .unwrap()
        .insert(req_id.clone(), tx);

    let req_json = serde_json::to_string(&req_id).map_err(|e| e.to_string())?;
    let code_json = serde_json::to_string(&deck.deck_code).map_err(|e| e.to_string())?;
    let cls_json = serde_json::to_string(&deck.hero_class).map_err(|e| e.to_string())?;
    let js = format!(
        "(function(){{ if(window.__HSBUDDY_META__ && window.__HSBUDDY_META__.resolveDeck){{ window.__HSBUDDY_META__.resolveDeck({},{},{},{}); }} else {{ window.location.href='hsbuddy-action://deck-resolve-error?reqId='+encodeURIComponent({})+'&cf=1&msg='+encodeURIComponent('请先在「环境卡组」页面完成一次加载或 Cloudflare 验证'); }} }})();",
        req_json, code_json, deck.format, cls_json, req_json
    );

    if let Err(e) = wv.eval(&js) {
        DECK_RESOLVE_WAITERS.lock().unwrap().remove(&req_id);
        return Err(format!("调用内置浏览器匹配卡组失败: {}", e));
    }

    let resolved = match tokio::time::timeout(std::time::Duration::from_secs(14), rx).await {
        Ok(Ok(res)) => res?,
        Ok(Err(_)) => return Err("卡组匹配请求意外中断".to_string()),
        Err(_) => {
            DECK_RESOLVE_WAITERS.lock().unwrap().remove(&req_id);
            return Err("自动匹配驴子网构筑超时（请先在「环境卡组」页面确认已完成 Cloudflare 验证）".to_string());
        }
    };

    let matched = if resolved.did.is_some() || resolved.arch.is_some() {
        (resolved.did, resolved.arch)
    } else if !resolved.decks.is_empty() {
        match_deck_to_items(deck, resolved.decks.iter())
    } else {
        (None, None)
    };

    if matched.0.is_some() || matched.1.is_some() {
        let state = app.state::<AppState>();
        let written = state
            .storage
            .lock()
            .ok()
            .and_then(|storage| {
                storage
                    .update_deck_hsguru_link_if_signature(
                        &deck.id,
                        Some(deck_sig),
                        matched.0.as_deref(),
                        matched.1.as_deref(),
                    )
                    .ok()
            })
            .unwrap_or(false);
        if written {
            if let Ok(mut gs) = state.game_state.lock() {
                if let Some(ref mut active) = gs.active_deck {
                    if active.id == deck.id {
                        active.hsguru_deck_id = matched.0.clone();
                        active.hsguru_archetype = matched.1.clone();
                    }
                }
            }
            let _ = app.emit("decks-updated", ());
        }
    }

    Ok(matched)
}

/// Fetch a single HSGuru `/card-stats` URL using the user's already-authenticated embedded WebView session.
pub async fn fetch_card_stats_via_webview(
    app: &AppHandle,
    target_url: &str,
) -> Result<MulliganGuide, String> {
    let parsed = Url::parse(target_url).map_err(|e| format!("URL 无效: {}", e))?;
    if !is_hsguru_page_url(&parsed) {
        return Err("仅支持从驴子网（hsguru.com）获取留牌数据".to_string());
    }

    let wv = ensure_meta_webview_ready(app).await?;

    let req_id = Uuid::new_v4().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<MulliganGuide, String>>();
    MULLIGAN_WAITERS
        .lock()
        .unwrap()
        .insert(req_id.clone(), tx);

    let req_json = serde_json::to_string(&req_id).map_err(|e| e.to_string())?;
    let url_json = serde_json::to_string(target_url).map_err(|e| e.to_string())?;
    let js = format!(
        "(function(){{ if(window.__HSBUDDY_META__ && window.__HSBUDDY_META__.fetchCardStats){{ window.__HSBUDDY_META__.fetchCardStats({},{}); }} else {{ window.location.href='hsbuddy-action://mulligan-error?reqId='+encodeURIComponent({})+'&cf=1&msg='+encodeURIComponent('请先在「环境卡组」页面完成一次加载或 Cloudflare 验证'); }} }})();",
        req_json, url_json, req_json
    );

    if let Err(e) = wv.eval(&js) {
        MULLIGAN_WAITERS.lock().unwrap().remove(&req_id);
        return Err(format!("调用内置浏览器拉取失败: {}", e));
    }

    match tokio::time::timeout(std::time::Duration::from_secs(12), rx).await {
        Ok(Ok(res)) => res,
        Ok(Err(_)) => Err("留牌数据请求意外中断".to_string()),
        Err(_) => {
            MULLIGAN_WAITERS.lock().unwrap().remove(&req_id);
            Err("拉取留牌数据超时（请先在「环境卡组」页面确认已完成 Cloudflare 验证）".to_string())
        }
    }
}

/// Resolve (and auto-link if possible) HSGuru `(deck_id_num, archetype)` for a local `Deck`.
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

/// Bind a local deck to a user-provided HSGuru deck ID, `/deck/<id>` URL, or `/card-stats` URL.
pub async fn link_deck_hsguru(
    app: &AppHandle,
    deck_id: &str,
    raw_input: &str,
) -> Result<Deck, String> {
    let state = app.state::<AppState>();
    let trimmed = raw_input.trim();
    let (did, arch) = if trimmed.is_empty() {
        (None, None)
    } else {
        let parsed_did = extract_hsguru_deck_id(trimmed);
        let parsed_arch = extract_hsguru_archetype(trimmed);
        if parsed_did.is_none() && parsed_arch.is_none() {
            return Err("无法识别驴子网 ID 或链接（支持纯数字 ID、/deck/43673340 或 /card-stats?... 链接）".to_string());
        }
        (parsed_did, parsed_arch)
    };

    let updated = {
        let storage = state.storage.lock().unwrap();
        storage.update_deck_hsguru_link(deck_id, did.as_deref(), arch.as_deref())?;
        storage
            .get_deck(deck_id)?
            .ok_or_else(|| "卡组不存在".to_string())?
    };
    // Keep active_deck in GameState synced with the new HSGuru metadata
    {
        let mut gs = state.game_state.lock().unwrap();
        if gs.active_deck.as_ref().map(|d| d.id.as_str()) == Some(deck_id) {
            gs.active_deck = Some(updated.clone());
        }
    }
    let _ = app.emit("decks-updated", ());
    Ok(updated)
}

/// Sync Overall + Going First + With Coin mulligan guides for a local deck and cache them in SQLite.
pub async fn sync_deck_mulligan(
    app: &AppHandle,
    deck_id: &str,
    include_coin_splits: bool,
    rank_bracket: Option<String>,
) -> Result<Vec<MulliganGuide>, String> {
    let state = app.state::<AppState>();
    let rank = {
        let fallback = state.settings.lock().unwrap().mulligan_rank.clone();
        normalize_mulligan_rank(rank_bracket.as_deref().unwrap_or(&fallback)).to_string()
    };
    let deck = {
        let storage = state.storage.lock().unwrap();
        storage
            .get_deck(deck_id)?
            .ok_or_else(|| "卡组不存在".to_string())?
    };

    let deck_sig = crate::storage::compute_deck_signature(&deck.hero_class, deck.format, &deck.cards);
    let (mut did, mut arch) = resolve_and_persist_deck_hsguru(app, &deck);
    if did.is_none() && arch.is_none() {
        let resolved = resolve_deck_hsguru_via_webview(app, &deck, &deck_sig).await?;
        did = resolved.0;
        arch = resolved.1;
    }
    if did.is_none() && arch.is_none() {
        return Err("未能自动在驴子网找到高度匹配的构筑（主牌库需与热门卡组重合 ≥ 22 张）：你可以点击下方「绑定驴子网ID」手动粘贴同原型的链接或数字 ID".to_string());
    }

    let modes: &[&str] = if include_coin_splits {
        &["all", "first", "coin"]
    } else {
        &["all"]
    };

    let mut fetched = Vec::new();
    let mut first_err: Option<String> = None;

    for (idx, &mode) in modes.iter().enumerate() {
        if idx > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        }
        let Some(url) = build_card_stats_url(
            did.as_deref(),
            arch.as_deref(),
            deck.format,
            &rank,
            mode,
            "ALL",
        ) else {
            continue;
        };
        match fetch_card_stats_via_webview(app, &url).await {
            Ok(guide) => {
                // If HSGuru's card-stats page revealed the official archetype, persist it onto the deck
                // ONLY if the deck build signature hasn't changed while fetching.
                if deck.hsguru_archetype.is_none() {
                    if let Some(ref discovered_arch) = guide.archetype {
                        let written = state
                            .storage
                            .lock()
                            .ok()
                            .and_then(|storage| {
                                storage
                                    .update_deck_hsguru_link_if_signature(
                                        &deck.id,
                                        Some(&deck_sig),
                                        did.as_deref(),
                                        Some(discovered_arch.as_str()),
                                    )
                                    .ok()
                            })
                            .unwrap_or(false);
                        if written {
                            let _ = app.emit("decks-updated", ());
                        }
                    }
                }
                fetched.push(guide);
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e.clone());
                }
                // Stop immediately on Cloudflare verification errors instead of repeating requests
                if e.contains("Cloudflare") || e.contains("验证") {
                    break;
                }
            }
        }
    }

    if fetched.is_empty() {
        return Err(first_err.unwrap_or_else(|| "未能获取到留牌数据".to_string()));
    }
    Ok(fetched)
}

/// Instant (0ms) local SQLite lookup for a deck's best cached MulliganGuide, with optional
/// silent background live-fetch for the exact `(rank_bracket, coin_mode, opponent_class)` matchup during Mulligan.
pub async fn lookup_mulligan_guide_for_deck(
    app: &AppHandle,
    deck_id: &str,
    format_override: Option<u32>,
    rank_bracket: Option<String>,
    coin_mode: &str,
    opponent_class: &str,
    allow_live_fetch: bool,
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

    let deck_sig_bg = crate::storage::compute_deck_signature(&deck.hero_class, deck.format, &deck.cards);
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
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let opp_up = opponent_class.trim().to_uppercase();
    let has_specific_opp = !opp_up.is_empty() && opp_up != "ALL" && opp_up != "NEUTRAL";

    let (guide, exact_match, deck_exact_cached, arch_exact_cached, base_all_cached) = {
        let storage = state.storage.lock().unwrap();
        let (g, exact) =
            storage.find_best_mulligan_guide(&source_keys, fmt, &rank, coin_mode, opponent_class)?;
        let deck_cached = if has_specific_opp {
            if let Some(ref d) = did {
                storage
                    .get_mulligan_guide(&format!("deck:{}", d), fmt, &rank, coin_mode, &opp_up)
                    .ok()
                    .flatten()
            } else {
                None
            }
        } else {
            None
        };
        let arch_cached = if has_specific_opp {
            if let Some(ref a) = arch {
                storage
                    .get_mulligan_guide(&format!("arch:{}", a), fmt, &rank, coin_mode, &opp_up)
                    .ok()
                    .flatten()
            } else {
                None
            }
        } else {
            None
        };
        let base_cached = if let Some(primary) = source_keys.first() {
            storage
                .get_mulligan_guide(primary, fmt, &rank, coin_mode, "ALL")
                .ok()
                .flatten()
        } else {
            None
        };
        (g, exact, deck_cached, arch_cached, base_cached)
    };

    let is_fresh = |g: &Option<MulliganGuide>| {
        g.as_ref()
            .map(|x| now_ts.saturating_sub(x.fetched_at) <= 24 * 3600)
            .unwrap_or(false)
    };

    let meta_webview_open = app.get_webview(META_WEBVIEW_LABEL).is_some();
    let cf_challenge_active = state.meta_decks.lock().unwrap().cf_challenge;
    let webview_ready_and_clean = meta_webview_open && !cf_challenge_active;

    let mut refreshing_matchup = false;
    let mut refresh_state = "idle".to_string();
    let mut refresh_message: Option<String> = None;

    if allow_live_fetch {
        let need_deck_fetch = has_specific_opp && did.is_some() && !is_fresh(&deck_exact_cached);
        let deck_is_reliable = deck_exact_cached
            .as_ref()
            .map(crate::storage::Storage::guide_has_reliable_samples)
            .unwrap_or(false);
        let need_arch_fetch =
            has_specific_opp && arch.is_some() && !deck_is_reliable && !is_fresh(&arch_exact_cached);
        let need_base_fetch = !is_fresh(&base_all_cached)
            && guide
                .as_ref()
                .map(|g| !crate::storage::Storage::guide_has_reliable_samples(g))
                .unwrap_or(true);

        if need_deck_fetch || need_arch_fetch || need_base_fetch {
            if !webview_ready_and_clean {
                // Distinguish explicit Cloudflare challenge vs Meta Browser not yet opened/verified
                let (st_code, st_msg) = if cf_challenge_active {
                    (
                        "cf_challenge",
                        "检测到驴子网触发 Cloudflare 人机验证：请切回 HSBuddy 主窗口 → 打开「环境卡组」手动完成验证后，返回游戏即可自动刷新（或点击重试）。",
                    )
                } else {
                    (
                        "not_ready",
                        "尚未通过驴子网 Cloudflare 验证：请切回 HSBuddy 主窗口 → 点击左侧「环境卡组」完成一次人机验证，返回游戏后即可获取留牌数据。",
                    )
                };
                refresh_state = st_code.to_string();
                refresh_message = Some(st_msg.to_string());
                let _ = app.emit(
                    "mulligan-refresh-status",
                    serde_json::json!({
                        "deckId": deck.id,
                        "rankBracket": rank,
                        "coinMode": coin_mode,
                        "opponentClass": if has_specific_opp { opp_up.as_str() } else { "ALL" },
                        "status": st_code,
                        "error": st_msg
                    }),
                );
            } else {
                let target_key = if need_deck_fetch {
                    format!("deck:{}", did.as_deref().unwrap_or(""))
                } else if need_arch_fetch {
                    format!("arch:{}", arch.as_deref().unwrap_or(""))
                } else {
                    format!("base:{}", source_keys.first().map(|s| s.as_str()).unwrap_or(""))
                };
                let cooldown_key = (
                    target_key,
                    fmt,
                    rank.clone(),
                    coin_mode.to_string(),
                    if has_specific_opp { opp_up.clone() } else { "ALL".to_string() },
                );
                let should_fetch = {
                    let mut map = LIVE_MULLIGAN_COOLDOWN.lock().unwrap();
                    let recent = map
                        .get(&cooldown_key)
                        .map(|t| t.elapsed() < std::time::Duration::from_secs(300))
                        .unwrap_or(false);
                    if !recent {
                        map.insert(cooldown_key.clone(), Instant::now());
                        true
                    } else {
                        false
                    }
                };
                if should_fetch {
                    let deck_url = if need_deck_fetch {
                        build_card_stats_url(did.as_deref(), None, fmt, &rank, coin_mode, &opp_up)
                    } else {
                        None
                    };
                    let arch_for_bg = arch.clone();
                    let deck_id_bg = deck.id.clone();
                    let did_bg = did.clone();
                    let rank_bg = rank.clone();
                    let coin_bg = coin_mode.to_string();
                    let opp_bg = opp_up.clone();
                    let opp_label_bg = if has_specific_opp {
                        opp_up.clone()
                    } else {
                        "ALL".to_string()
                    };
                    let app_bg = app.clone();
                    if deck_url.is_some() || need_arch_fetch || need_base_fetch {
                        refreshing_matchup = true;
                        refresh_state = "refreshing".to_string();
                        tauri::async_runtime::spawn(async move {
                            let mut resolved_arch = arch_for_bg;
                            let mut reliable_found = deck_is_reliable;
                            let mut did_any_fetch = false;
                            let mut any_succeeded = false;
                            let mut hit_cf = false;
                            let mut last_error: Option<String> = None;

                            let is_cf_err = |msg: &str| {
                                let low = msg.to_lowercase();
                                low.contains("cloudflare") || msg.contains("人机验证") || msg.contains("验证")
                            };

                            if let Some(url) = deck_url {
                                did_any_fetch = true;
                                match fetch_card_stats_via_webview(&app_bg, &url).await {
                                    Ok(fetched) => {
                                        any_succeeded = true;
                                        if resolved_arch.is_none() {
                                            if let Some(ref discovered) = fetched.archetype {
                                                resolved_arch = Some(discovered.clone());
                                                let st = app_bg.state::<AppState>();
                                                if let Ok(storage) = st.storage.lock() {
                                                    let _ = storage
                                                        .update_deck_hsguru_link_if_signature(
                                                            &deck_id_bg,
                                                            Some(&deck_sig_bg),
                                                            did_bg.as_deref(),
                                                            Some(discovered.as_str()),
                                                        );
                                                };
                                            }
                                        }
                                        reliable_found =
                                            crate::storage::Storage::guide_has_reliable_samples(
                                                &fetched,
                                            );
                                    }
                                    Err(e) => {
                                        if is_cf_err(&e) {
                                            hit_cf = true;
                                        }
                                        last_error = Some(e.clone());
                                        crate::app_log::warn(
                                            "mulligan",
                                            format!(
                                                "Background deck matchup mulligan fetch skipped/failed: {}",
                                                e
                                            ),
                                        );
                                    }
                                }
                            }
                            if !hit_cf && has_specific_opp && !reliable_found {
                                if let Some(ref arch_name) = resolved_arch {
                                    if let Some(arch_url) = build_card_stats_url(
                                        None,
                                        Some(arch_name.as_str()),
                                        fmt,
                                        &rank_bg,
                                        &coin_bg,
                                        &opp_bg,
                                    ) {
                                        if did_any_fetch {
                                            tokio::time::sleep(std::time::Duration::from_millis(350))
                                                .await;
                                        }
                                        did_any_fetch = true;
                                        match fetch_card_stats_via_webview(&app_bg, &arch_url).await {
                                            Ok(fetched) => {
                                                any_succeeded = true;
                                                reliable_found =
                                                    crate::storage::Storage::guide_has_reliable_samples(
                                                        &fetched,
                                                    );
                                            }
                                            Err(e) => {
                                                if is_cf_err(&e) {
                                                    hit_cf = true;
                                                }
                                                last_error = Some(e.clone());
                                                crate::app_log::warn(
                                                    "mulligan",
                                                    format!(
                                                        "Background archetype matchup mulligan fetch skipped/failed: {}",
                                                        e
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            // If user switched to a new rank bracket without cached all-class fallback yet
                            // and the specific matchup still lacked reliable samples, fetch (coin_mode, ALL) too.
                            if !hit_cf && need_base_fetch && !reliable_found {
                                if let Some(base_url) = build_card_stats_url(
                                    did_bg.as_deref(),
                                    resolved_arch.as_deref(),
                                    fmt,
                                    &rank_bg,
                                    &coin_bg,
                                    "ALL",
                                ) {
                                    if did_any_fetch {
                                        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                                    }
                                    match fetch_card_stats_via_webview(&app_bg, &base_url).await {
                                        Ok(_) => {
                                            any_succeeded = true;
                                        }
                                        Err(e) => {
                                            if is_cf_err(&e) {
                                                hit_cf = true;
                                            }
                                            last_error = Some(e.clone());
                                            crate::app_log::warn(
                                                "mulligan",
                                                format!(
                                                    "Background base mulligan fetch skipped/failed: {}",
                                                    e
                                                ),
                                            );
                                        }
                                    }
                                }
                            }

                            if !any_succeeded {
                                // Clear cooldown on failure so controlled user retry is allowed promptly
                                LIVE_MULLIGAN_COOLDOWN.lock().unwrap().remove(&cooldown_key);
                            }
                            let cf_now = hit_cf
                                || app_bg
                                    .state::<AppState>()
                                    .meta_decks
                                    .lock()
                                    .map(|m| m.cf_challenge)
                                    .unwrap_or(false);
                            let (final_status, final_err) = if any_succeeded {
                                ("success", None)
                            } else if cf_now {
                                (
                                    "cf_challenge",
                                    Some(
                                        "检测到驴子网触发 Cloudflare 人机验证：请切回 HSBuddy 主窗口 → 打开「环境卡组」手动完成验证后，返回游戏即可自动刷新（或点击重试）。".to_string(),
                                    ),
                                )
                            } else {
                                ("error", last_error)
                            };
                            let _ = app_bg.emit(
                                "mulligan-refresh-status",
                                serde_json::json!({
                                    "deckId": deck_id_bg,
                                    "rankBracket": rank_bg,
                                    "coinMode": coin_bg,
                                    "opponentClass": opp_label_bg,
                                    "status": final_status,
                                    "error": final_err
                                }),
                            );
                        });
                    }
                }
            }
        }
    }

    Ok(MulliganLookupResult {
        guide,
        exact_match,
        refreshing_matchup,
        linked_source_key,
        refresh_state,
        refresh_message,
    })
}

pub async fn sync_meta_webview(
    app: &AppHandle,
    visible: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    ensure_loaded: bool,
) -> Result<MetaBrowserStatus, String> {
    let state = app.state::<AppState>();

    // Hide existing webview when not visible
    if !visible {
        if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
            let _ = wv.hide();
            // Keep off-screen desktop size when ensure_loaded is true so HSGuru renders full deck cards
            // for native DOM extraction while staying 100% invisible & non-interactive.
            let (bw, bh) = if ensure_loaded { (1280.0, 900.0) } else { (0.0, 0.0) };
            let _ = wv.set_bounds(Rect {
                position: LogicalPosition::new(if ensure_loaded { -20000.0 } else { 0.0 }, 0.0)
                    .into(),
                size: LogicalSize::new(bw, bh).into(),
            });
            return get_status(app).await;
        }
        if !ensure_loaded {
            return get_status(app).await;
        }
    }

    if visible && (width < 20.0 || height < 20.0) {
        if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
            let _ = wv.hide();
        }
        return get_status(app).await;
    }

    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        let rect = Rect {
            position: LogicalPosition::new(x.max(0.0), y.max(0.0)).into(),
            size: LogicalSize::new(width.max(20.0), height.max(20.0)).into(),
        };
        wv.set_bounds(rect).map_err(|e| e.to_string())?;
        wv.show().map_err(|e| e.to_string())?;
        return get_status(app).await;
    }

    // Lazy creation (either visible or hidden off-screen for native card mode)
    let (target_url_str, initial_config) = {
        let s = state.settings.lock().unwrap();
        let u = if s.meta_last_url.trim().is_empty() {
            default_meta_last_url()
        } else {
            s.meta_last_url.clone()
        };
        (u, config_json(&s))
    };

    let parsed_url = Url::parse(&target_url_str)
        .ok()
        .filter(is_hsguru_page_url)
        .unwrap_or_else(|| Url::parse(&default_meta_last_url()).unwrap());

    let card_dict_json = state
        .card_db
        .try_read()
        .map(|db| db.en_to_zh_names_json())
        .unwrap_or_else(|_| "{}".to_string());
    let init_script = build_initialization_script(&initial_config, &card_dict_json);
    let data_dir = app_data_root(app).join("meta_webview");
    let _ = std::fs::create_dir_all(&data_dir);

    let main_window = app
        .get_window("main")
        .ok_or_else(|| "主窗口未找到".to_string())?;

    let app_for_nav = app.clone();
    let builder = WebviewBuilder::new(META_WEBVIEW_LABEL, WebviewUrl::External(parsed_url))
        .data_directory(data_dir)
        .initialization_script(&init_script)
        .on_page_load(|wv, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
                && is_hsguru_page_url(payload.url())
            {
                // Skip resyncing while a Cloudflare challenge is active so we never
                // evaluate extra scripts or re-trigger navigations mid-verification.
                let cf_active = wv
                    .state::<AppState>()
                    .meta_decks
                    .lock()
                    .map(|s| s.cf_challenge)
                    .unwrap_or(false);
                if cf_active {
                    return;
                }
                // The startup script is fixed at WebView creation. A different
                // origin or disabled sessionStorage needs the current settings.
                tauri::async_runtime::spawn(async move {
                    let _ = sync_meta_config(&wv);
                });
            }
        })
        .on_navigation(move |url| {
            if let Some(action) = parse_hsbuddy_action(url) {
                let app_clone = app_for_nav.clone();
                tauri::async_runtime::spawn(async move {
                    handle_hsbuddy_action(app_clone, action).await;
                });
                return false;
            }
            if !is_allowed_meta_url(url) {
                crate::app_log::warn(
                    "meta_nav",
                    format!(
                        "Blocked navigation in meta WebView: scheme={} host={}",
                        url.scheme(),
                        url.host_str().unwrap_or("<none>")
                    ),
                );
                return false;
            }
            if is_hsguru_page_url(url) {
                let url_str = url.to_string();
                let app_clone = app_for_nav.clone();
                tauri::async_runtime::spawn(async move {
                    let st = app_clone.state::<AppState>();
                    let changed = {
                        let mut s = st.settings.lock().unwrap();
                        if s.meta_last_url != url_str {
                            let mut next = s.clone();
                            next.meta_last_url = url_str.clone();
                            if st.storage.lock().unwrap().commit_settings(&mut s, next).is_err() {
                                crate::app_log::warn("meta", "Could not save last navigation");
                            }
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = app_clone.emit("meta-url-changed", &url_str);
                    }
                });
            }
            true
        });

    let (init_pos, init_size) = if visible {
        (
            LogicalPosition::new(x.max(0.0), y.max(0.0)),
            LogicalSize::new(width.max(20.0), height.max(20.0)),
        )
    } else {
        (
            LogicalPosition::new(-20000.0, 0.0),
            LogicalSize::new(1280.0, 900.0),
        )
    };

    let wv = main_window
        .add_child(builder, init_pos, init_size)
        .map_err(|e| format!("创建内嵌环境浏览器失败: {}", e))?;

    if !visible {
        let _ = wv.hide();
    }

    get_status(app).await
}

pub async fn navigate_meta_webview(
    app: &AppHandle,
    raw_url: &str,
) -> Result<MetaBrowserStatus, String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|e| format!("URL 格式错误: {}", e))?;
    if !is_hsguru_page_url(&parsed) {
        return Err("仅允许访问驴子网（hsguru.com / d0nkey.top）域名".to_string());
    }
    let clean_url = parsed.to_string();
    {
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        let mut next = s.clone();
        next.meta_last_url = clean_url.clone();
        state.storage.lock().unwrap().commit_settings(&mut s, next)?;
    }
    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        wv.navigate(parsed).map_err(|e| e.to_string())?;
    }
    let _ = app.emit("meta-url-changed", &clean_url);
    get_status(app).await
}

fn sync_meta_config(wv: &tauri::Webview) -> tauri::Result<()> {
    let state = wv.state::<AppState>();
    let cfg = config_json(&state.settings.lock().unwrap());
    let dict = state
        .card_db
        .try_read()
        .map(|db| db.en_to_zh_names_json())
        .unwrap_or_else(|_| "{}".to_string());
    wv.eval(build_set_config_eval(&cfg, &dict))
}

pub async fn eval_meta_action(app: &AppHandle, action: &str) -> Result<MetaBrowserStatus, String> {
    let state = app.state::<AppState>();
    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        let js = match action {
            "back" => "window.history.back();".to_string(),
            "forward" => "window.history.forward();".to_string(),
            "reload" => "window.location.reload();".to_string(),
            "extract" => "if (window.__HSBUDDY_META__) { window.__HSBUDDY_META__.extractNow(); }"
                .to_string(),
            "sync_config" => {
                sync_meta_config(&wv).map_err(|e| e.to_string())?;
                return get_status(app).await;
            }
            "sync_dict" => {
                let json = state
                    .card_db
                    .try_read()
                    .map(|db| db.en_to_zh_names_json())
                    .unwrap_or_else(|_| "{}".to_string());
                build_set_card_dict_eval(&json)
            }
            _ => return Err(format!("未知的浏览器动作: {}", action)),
        };
        let _ = wv.eval(&js);
    }
    get_status(app).await
}

pub async fn push_card_dict_if_open(app: &AppHandle) {
    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        let state = app.state::<AppState>();
        let json = state
            .card_db
            .try_read()
            .map(|db| db.en_to_zh_names_json())
            .unwrap_or_else(|_| "{}".to_string());
        let js = build_set_card_dict_eval(&json);
        let _ = wv.eval(&js);
    }
}

pub async fn destroy_meta_webview(app: &AppHandle) -> Result<MetaBrowserStatus, String> {
    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        wv.close().map_err(|e| e.to_string())?;
    }
    get_status(app).await
}

pub async fn open_meta_external(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let current = app
        .get_webview(META_WEBVIEW_LABEL)
        .and_then(|wv| wv.url().ok())
        .filter(is_hsguru_page_url)
        .map(|u| u.to_string())
        .unwrap_or_else(|| {
            let s = state.settings.lock().unwrap().meta_last_url.clone();
            if Url::parse(&s).ok().filter(is_hsguru_page_url).is_some() {
                s
            } else {
                default_meta_last_url()
            }
        });

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &current])
            .spawn()
            .map_err(|e| format!("无法打开系统浏览器: {}", e))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = current;
    }
    Ok(())
}

pub async fn get_status(app: &AppHandle) -> Result<MetaBrowserStatus, String> {
    let state = app.state::<AppState>();
    let (saved_url, enhanced_style, translate_zh) = {
        let s = state.settings.lock().unwrap();
        (
            s.meta_last_url.clone(),
            s.meta_enhanced_style,
            s.meta_translate_zh,
        )
    };
    let (cf_challenge, extracted_count) = {
        let snap = state.meta_decks.lock().unwrap();
        (snap.cf_challenge, snap.decks.len())
    };
    let en_name_count = state
        .card_db
        .try_read()
        .map(|db| db.en_to_zh_count())
        .unwrap_or(0);
    let wv = app.get_webview(META_WEBVIEW_LABEL);
    let active = wv.is_some();
    let current_url = wv
        .as_ref()
        .and_then(|w| w.url().ok())
        .filter(is_hsguru_page_url)
        .map(|u| u.to_string())
        .unwrap_or(saved_url);
    Ok(MetaBrowserStatus {
        active,
        visible: active,
        current_url,
        enhanced_style,
        translate_zh,
        en_name_count,
        cf_challenge,
        extracted_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck_code::{encode_deck_string, DecodedDeck};
    use crate::models::DeckCardEntry;
    use std::path::PathBuf;

    #[test]
    fn test_allowed_meta_urls_and_whitelist() {
        assert!(is_allowed_meta_url(
            &Url::parse("https://www.hsguru.com/decks?format=2").unwrap()
        ));
        assert!(is_allowed_meta_url(
            &Url::parse("https://hsguru.com/meta").unwrap()
        ));
        assert!(is_allowed_meta_url(
            &Url::parse("https://www.d0nkey.top/decks").unwrap()
        ));
        assert!(is_allowed_meta_url(
            &Url::parse("https://challenges.cloudflare.com/turnstile").unwrap()
        ));
        assert!(is_allowed_meta_url(&Url::parse("about:blank").unwrap()));
        assert!(is_allowed_meta_url(
            &Url::parse("blob:https://challenges.cloudflare.com/abc").unwrap()
        ));
        assert!(!is_allowed_meta_url(
            &Url::parse("https://evil-ad.example.com/click").unwrap()
        ));
        assert!(!is_allowed_meta_url(&Url::parse("javascript:alert(1)").unwrap()));

        assert!(is_hsguru_page_url(
            &Url::parse("https://www.hsguru.com/decks?format=1").unwrap()
        ));
        assert!(!is_hsguru_page_url(
            &Url::parse("https://www.hsguru.com/cdn-cgi/challenge-platform").unwrap()
        ));
        assert!(!is_hsguru_page_url(
            &Url::parse("https://www.hsguru.com/decks?__cf_chl_tk=abc").unwrap()
        ));
        assert!(!is_hsguru_page_url(
            &Url::parse("https://challenges.cloudflare.com/turnstile").unwrap()
        ));
    }

    #[test]
    fn test_parse_hsbuddy_action_and_strict_code_validation() {
        let sample = DecodedDeck {
            format: 2,
            heroes: vec![637],
            cards: vec![DeckCardEntry {
                dbf_id: 315,
                count: 2,
                sideboard_owner: None,
            }],
        };
        let valid_code = encode_deck_string(&sample);
        let url_str = format!(
            "hsbuddy-action://import?code={}&name=%E5%85%83%E7%B4%A0%E6%B3%95%E5%B8%88",
            valid_code
                .replace('+', "%2B")
                .replace('/', "%2F")
                .replace('=', "%3D")
        );
        let parsed = parse_hsbuddy_action(&Url::parse(&url_str).unwrap()).unwrap();
        match parsed {
            ParsedMetaAction::DeckAction { action, code, name } => {
                assert_eq!(action, "import");
                assert_eq!(name.as_deref(), Some("元素法师"));
                assert!(validate_and_extract_code(&code).is_ok());
            }
            _ => panic!("expected DeckAction"),
        }

        // CF state action
        assert_eq!(
            parse_hsbuddy_action(&Url::parse("hsbuddy-action://cf-state?active=1").unwrap()),
            Some(ParsedMetaAction::CfState { active: true })
        );

        // Malformed / invalid code MUST be rejected
        let bad_url = Url::parse("hsbuddy-action://import?code=invalid_not_a_deck_code").unwrap();
        match parse_hsbuddy_action(&bad_url).unwrap() {
            ParsedMetaAction::DeckAction { code, .. } => {
                assert!(validate_and_extract_code(&code).is_err());
            }
            _ => panic!("expected DeckAction"),
        }

        // Unknown action rejected
        let bad_action = Url::parse("hsbuddy-action://exec?code=AAEtest").unwrap();
        assert!(parse_hsbuddy_action(&bad_action).is_none());
    }

    #[test]
    fn test_snapshot_decoding_and_archetype_translation() {
        let db = CardDb::new(PathBuf::from("target/test_cache_snap"), "zhCN");
        let sample = DecodedDeck {
            format: 2,
            heroes: vec![637], // Mage
            cards: vec![
                DeckCardEntry { dbf_id: 315, count: 2, sideboard_owner: None }, // Fireball (4 mana, COMMON = 40*2)
                DeckCardEntry { dbf_id: 69620, count: 1, sideboard_owner: None }, // Thalnos (2 mana, LEGENDARY = 1600)
            ],
        };
        let valid_code = encode_deck_string(&sample);
        let json = serde_json::json!({
            "u": "https://www.hsguru.com/decks?format=2",
            "items": [
                { "c": valid_code, "n": "Elemental Mage", "w": 57.3, "g": 1280, "t": 7.1 },
                { "c": "INVALID_CODE", "n": "Bad Deck", "w": 99.0 }
            ]
        })
        .to_string();
        let b64 = URL_SAFE_NO_PAD.encode(json.as_bytes());
        let snap = decode_snapshot_payload(&b64, &db).unwrap();
        assert_eq!(snap.decks.len(), 1, "invalid deck code must be filtered out");
        let d = &snap.decks[0];
        assert_eq!(d.name_zh, "元素法师");
        assert_eq!(d.hero_class, "MAGE");
        assert_eq!(d.total_cards, 3);
        assert_eq!(d.dust_cost, 1680);
        assert_eq!(d.mana_curve[2], 1);
        assert_eq!(d.mana_curve[4], 2);
        assert_eq!(
            translate_archetype_name("Rainbow Death Knight", "DEATHKNIGHT", 2, &db),
            "彩虹死亡骑士"
        );
        assert_eq!(
            translate_archetype_name("Reno Warrior", "WARRIOR", 1, &db),
            "宇宙战士"
        );
    }

    #[test]
    fn test_meta_tier_snapshot_decoding() {
        let db = CardDb::new(PathBuf::from("target/test_cache_tier"), "zhCN");
        let json = serde_json::json!({
            "u": "https://www.hsguru.com/meta?format=2",
            "items": [
                {
                    "n": "Elemental Mage",
                    "t": "Tier 1",
                    "w": 56.8,
                    "p": 9.4,
                    "g": 18420,
                    "u": "https://www.hsguru.com/decks?format=2&archetype=Elemental+Mage"
                },
                {
                    "n": "Rainbow Death Knight",
                    "w": 52.1,
                    "p": 11.2,
                    "g": 22100
                }
            ]
        })
        .to_string();
        let b64 = URL_SAFE_NO_PAD.encode(json.as_bytes());
        let snap = decode_meta_tier_payload(&b64, &db).unwrap();
        assert_eq!(snap.format, 2);
        assert_eq!(snap.archetypes.len(), 2);
        assert_eq!(snap.archetypes[0].name_zh, "元素法师");
        assert_eq!(snap.archetypes[0].hero_class, "MAGE");
        assert_eq!(snap.archetypes[0].tier, "T1");
        assert_eq!(snap.archetypes[0].popularity, Some(9.4));
        assert_eq!(snap.archetypes[1].name_zh, "彩虹死亡骑士");
        assert_eq!(snap.archetypes[1].hero_class, "DEATHKNIGHT");
        assert_eq!(snap.archetypes[1].tier, "T2");
    }

    #[test]
    fn test_mulligan_id_extraction_url_builder_and_payload_decode() {
        assert_eq!(extract_hsguru_deck_id("43673340").as_deref(), Some("43673340"));
        assert_eq!(
            extract_hsguru_deck_id("https://www.hsguru.com/deck/43673340?format=2").as_deref(),
            Some("43673340")
        );
        assert_eq!(
            extract_hsguru_deck_id("https://www.hsguru.com/card-stats?deck_id=43673340&format=2")
                .as_deref(),
            Some("43673340")
        );
        assert_eq!(
            extract_hsguru_deck_id("https://www.hsguru.com/deck/AAEBAa0GAA=="),
            None
        );
        assert_eq!(
            extract_hsguru_archetype(
                "https://www.hsguru.com/card-stats?archetype=C%27Thun+Druid&format=2"
            )
            .as_deref(),
            Some("C'Thun Druid")
        );

        let u_exact = build_card_stats_url(
            Some("43673340"),
            None,
            2,
            "top_5k",
            "coin",
            "HUNTER",
        )
        .unwrap();
        assert_eq!(
            u_exact,
            "https://www.hsguru.com/card-stats?deck_id=43673340&format=2&rank=top_5k&player_has_coin=yes&opponent_class=HUNTER"
        );
        let u_arch = build_card_stats_url(
            None,
            Some("C'Thun Druid"),
            2,
            "diamond_to_legend",
            "first",
            "ALL",
        )
        .unwrap();
        assert_eq!(
            u_arch,
            "https://www.hsguru.com/card-stats?archetype=C%27Thun+Druid&format=2&rank=diamond_to_legend&player_has_coin=no"
        );

        let db = CardDb::new(PathBuf::from("target/test_cache_mulligan"), "zhCN");
        let payload = serde_json::json!({
            "reqId": "m-1",
            "u": "https://www.hsguru.com/card-stats?deck_id=43673340&format=2",
            "did": "43673340",
            "arch": "C'Thun Druid",
            "fmt": 2,
            "cm": "all",
            "opp": "ALL",
            "cards": [
                { "d": 1746, "m": 9.0, "ms": 500, "ks": 0, "rs": 0 },
                { "d": 315, "m": -1.5, "ms": 400, "k": -1.2, "ks": 120, "r": 0.4, "rs": 900 },
                { "d": 69620, "m": 4.2, "ms": 5653, "k": 4.2, "ks": 5600, "r": 1.1, "rs": 4000 }
            ]
        })
        .to_string();
        let b64 = URL_SAFE_NO_PAD.encode(payload.as_bytes());
        let (req_id, guide) = decode_mulligan_snapshot_payload(&b64, &db).unwrap();
        assert_eq!(req_id.as_deref(), Some("m-1"));
        assert_eq!(guide.source_key, "deck:43673340");
        assert_eq!(guide.archetype.as_deref(), Some("C'Thun Druid"));
        assert_eq!(guide.cards.len(), 2);
        // Sorted descending by mulligan_impact
        assert_eq!(guide.cards[0].dbf_id, 69620);
        assert_eq!(guide.cards[0].mulligan_impact, Some(4.2));
        assert_eq!(guide.cards[0].mulligan_samples, 5653);
        assert_eq!(guide.cards[1].dbf_id, 315);
        assert_eq!(guide.cards[1].mulligan_impact, Some(-1.5));
    }

    #[test]
    fn test_match_deck_to_hsguru_by_similarity() {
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
            .take(12) // 24 / 30 overlap (>= 22 threshold)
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
            cf_challenge: false,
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
    fn test_deck_resolve_actions_and_player_deck_archetype_extraction() {
        assert_eq!(
            extract_hsguru_archetype(
                "https://www.hsguru.com/decks?format=2&player_deck_archetype[]=Elemental+Mage"
            )
            .as_deref(),
            Some("Elemental Mage")
        );

        let resolved_url = Url::parse("hsbuddy-action://deck-resolved?d=abc123").unwrap();
        assert_eq!(
            parse_hsbuddy_action(&resolved_url),
            Some(ParsedMetaAction::DeckResolved {
                data_b64: "abc123".to_string()
            })
        );

        let err_url =
            Url::parse("hsbuddy-action://deck-resolve-error?reqId=r1&cf=1&msg=need+cf").unwrap();
        assert_eq!(
            parse_hsbuddy_action(&err_url),
            Some(ParsedMetaAction::DeckResolveError {
                req_id: "r1".to_string(),
                cf: true,
                message: "need cf".to_string()
            })
        );
    }
}
