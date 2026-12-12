use crate::card_db::CardDb;
use crate::deck_code::{decode_deck_string, extract_deck_code};
use crate::meta_script::{
    build_initialization_script, build_set_card_dict_eval, build_set_config_eval,
};
use crate::models::{
    class_display_zh, default_meta_last_url, Deck, MetaActionToast, MetaArchetypeItem,
    MetaBrowserStatus, MetaDeckItem, MetaDecksSnapshot, MetaTierSnapshot, ResolvedDeckCard,
    SideboardGroup,
};
use crate::{app_data_root, resolve_deck_hero_class, AppState};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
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
    items: Vec<RawExtractedDeck>,
}

#[derive(Debug, Deserialize)]
struct RawExtractedDeck {
    c: String,
    #[serde(default)]
    n: String,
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
}

#[derive(Debug, Deserialize)]
struct RawMetaTierPayload {
    u: Option<String>,
    items: Vec<RawExtractedArchetype>,
}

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
/// translating archetype names into Chinese and grouping cleanly into T1–T4 tiers.
pub fn decode_meta_tier_payload(
    data_b64: &str,
    card_db: &CardDb,
) -> Result<MetaTierSnapshot, String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Meta tier base64 decode error: {}", e))?;
    let payload: RawMetaTierPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Meta tier JSON decode error: {}", e))?;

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

    Ok(MetaTierSnapshot {
        source_url,
        format,
        cf_challenge: false,
        updated_at: now,
        archetypes,
    })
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

/// Decode Base64URL snapshot payload from `meta_inject.js`, strictly validating each deck code
/// and hydrating all 30+ cards, sideboards, mana curves, dust costs, and Chinese names locally via `CardDb`.
pub fn decode_snapshot_payload(data_b64: &str, card_db: &CardDb) -> Result<MetaDecksSnapshot, String> {
    let raw_bytes = URL_SAFE_NO_PAD
        .decode(data_b64.trim())
        .map_err(|e| format!("Snapshot base64 decode error: {}", e))?;
    let payload: RawSnapshotPayload = serde_json::from_slice(&raw_bytes)
        .map_err(|e| format!("Snapshot JSON decode error: {}", e))?;

    let mut seen_codes: HashSet<String> = HashSet::new();
    let mut decks: Vec<MetaDeckItem> = Vec::new();

    for item in payload.items {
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
            total_cards,
            mana_curve,
            cards,
            sideboards,
        });
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    Ok(MetaDecksSnapshot {
        source_url: payload.u.unwrap_or_else(default_meta_last_url),
        cf_challenge: false,
        updated_at: now,
        decks,
    })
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

    let (deck, updated_existing) = {
        let storage = state.storage.lock().unwrap();
        let existing = storage.list_decks().unwrap_or_default();
        let matched = existing.iter().find(|d| d.deck_code == clean_code);
        let (id, created_at, updated_existing) = if let Some(old) = matched {
            (old.id.clone(), old.created_at, true)
        } else {
            (Uuid::new_v4().to_string(), now, false)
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
        };
        storage.upsert_deck(&deck)?;
        (deck, updated_existing)
    };

    let deck_id = deck.id.clone();

    if set_active {
        {
            let mut s = state.settings.lock().unwrap();
            s.active_deck_id = Some(deck_id.clone());
            let storage_guard = state.storage.lock();
            if let Ok(storage) = storage_guard {
                let _ = storage.save_settings(&s);
            }
        }
        let snap = {
            let db = state.card_db.read().await;
            let mut gs = state.game_state.lock().unwrap();
            gs.set_active_deck(Some(deck));
            gs.snapshot(&db)
        };
        let _ = app.emit("game-state-updated", &snap);
    }

    let _ = app.emit("decks-updated", ());
    let toast = MetaActionToast {
        kind: "import".to_string(),
        title: if set_active {
            format!("已导入并设为追踪《{}》", final_name)
        } else if updated_existing {
            format!("已更新卡组《{}》", final_name)
        } else {
            format!("已导入卡组《{}》", final_name)
        },
        message: if set_active {
            "对局开始后右侧浮窗将自动追踪该套牌".to_string()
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
                decode_snapshot_payload(&data_b64, &db)
            };
            if let Ok(snapshot) = decoded_res {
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
                decode_meta_tier_payload(&data_b64, &db)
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
    }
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
    let (target_url_str, enhanced_style, translate_zh) = {
        let s = state.settings.lock().unwrap();
        let u = if s.meta_last_url.trim().is_empty() {
            default_meta_last_url()
        } else {
            s.meta_last_url.clone()
        };
        (u, s.meta_enhanced_style, s.meta_translate_zh)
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
    let init_script = build_initialization_script(enhanced_style, translate_zh, &card_dict_json);
    let data_dir = app_data_root(app).join("meta_webview");
    let _ = std::fs::create_dir_all(&data_dir);

    let main_window = app
        .get_window("main")
        .ok_or_else(|| "主窗口未找到".to_string())?;

    let app_for_nav = app.clone();
    let builder = WebviewBuilder::new(META_WEBVIEW_LABEL, WebviewUrl::External(parsed_url))
        .data_directory(data_dir)
        .initialization_script(&init_script)
        .on_navigation(move |url| {
            if let Some(action) = parse_hsbuddy_action(url) {
                let app_clone = app_for_nav.clone();
                tauri::async_runtime::spawn(async move {
                    handle_hsbuddy_action(app_clone, action).await;
                });
                return false;
            }
            if !is_allowed_meta_url(url) {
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
                            s.meta_last_url = url_str.clone();
                            let cloned = s.clone();
                            let storage_guard = st.storage.lock();
                            if let Ok(storage) = storage_guard {
                                let _ = storage.save_settings(&cloned);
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
        s.meta_last_url = clean_url.clone();
        let storage_guard = state.storage.lock();
        if let Ok(storage) = storage_guard {
            let _ = storage.save_settings(&s);
        }
    }
    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        wv.navigate(parsed).map_err(|e| e.to_string())?;
    }
    let _ = app.emit("meta-url-changed", &clean_url);
    get_status(app).await
}

pub async fn eval_meta_action(app: &AppHandle, action: &str) -> Result<MetaBrowserStatus, String> {
    let state = app.state::<AppState>();
    let (enhanced, translate) = {
        let s = state.settings.lock().unwrap();
        (s.meta_enhanced_style, s.meta_translate_zh)
    };
    if let Some(wv) = app.get_webview(META_WEBVIEW_LABEL) {
        let js = match action {
            "back" => "window.history.back();".to_string(),
            "forward" => "window.history.forward();".to_string(),
            "reload" => "window.location.reload();".to_string(),
            "extract" => "if (window.__HSBUDDY_META__) { window.__HSBUDDY_META__.extractNow(); }"
                .to_string(),
            "sync_config" => {
                let dict_json = state
                    .card_db
                    .try_read()
                    .map(|db| db.en_to_zh_names_json())
                    .unwrap_or_else(|_| "{}".to_string());
                let fallback_boot = build_initialization_script(enhanced, translate, &dict_json);
                format!(
                    "if (window.__HSBUDDY_META__) {{ {} }} else {{ {} }}",
                    build_set_config_eval(enhanced, translate),
                    fallback_boot
                )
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
}
