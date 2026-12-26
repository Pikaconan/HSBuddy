use crate::models::{CardDbStatus, CardInfo, RuneCost};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct HsJsonCard {
    #[serde(rename = "dbfId")]
    dbf_id: Option<u32>,
    id: Option<String>,
    name: Option<String>,
    cost: Option<i32>,
    #[serde(rename = "cardClass")]
    card_class: Option<String>,
    rarity: Option<String>,
    #[serde(rename = "type")]
    card_type: Option<String>,
    text: Option<String>,
    attack: Option<i32>,
    health: Option<i32>,
    durability: Option<i32>,
    armor: Option<i32>,
    set: Option<String>,
    mechanics: Option<Vec<String>>,
    collectible: Option<bool>,
    #[serde(rename = "spellSchool")]
    spell_school: Option<String>,
    races: Option<Vec<String>>,
    race: Option<String>,
    classes: Option<Vec<String>>,
    #[serde(rename = "referencedTags")]
    referenced_tags: Option<Vec<String>>,
    flavor: Option<String>,
    artist: Option<String>,
    #[serde(rename = "runeCost")]
    rune_cost: Option<RuneCost>,
}

#[derive(Debug, Deserialize)]
struct HsEnNameCard {
    #[serde(rename = "dbfId")]
    dbf_id: Option<u32>,
    name: Option<String>,
    collectible: Option<bool>,
    #[serde(rename = "type")]
    card_type: Option<String>,
}

pub struct CardDb {
    pub locale: String,
    pub cache_dir: PathBuf,
    pub source: String,
    by_dbf: HashMap<u32, CardInfo>,
    by_id: HashMap<String, CardInfo>,
    en_to_zh_names: HashMap<String, String>,
    zh_to_en_names: HashMap<String, String>,
}

impl CardDb {
    pub fn new(cache_dir: PathBuf, locale: &str) -> Self {
        let _ = fs::create_dir_all(&cache_dir);
        let mut db = Self {
            locale: locale.to_string(),
            cache_dir,
            source: "builtin-seed".to_string(),
            by_dbf: HashMap::new(),
            by_id: HashMap::new(),
            en_to_zh_names: HashMap::new(),
            zh_to_en_names: HashMap::new(),
        };
        db.load_seed_cards();
        db.load_builtin_en_to_zh_seeds();
        db
    }

    fn rebuild_zh_to_en_index(&mut self) {
        let mut reverse: HashMap<String, String> = HashMap::with_capacity(self.en_to_zh_names.len());
        let mut pairs: Vec<(&String, &String)> = self.en_to_zh_names.iter().collect();
        // Deterministic ordering: prefer shorter canonical English names if multiple map to the same zh name
        pairs.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(b.0)));
        for (en, zh) in pairs {
            reverse.entry(zh.clone()).or_insert_with(|| en.clone());
        }
        self.zh_to_en_names = reverse;
    }

    pub fn english_name_for_zh(&self, zh: &str) -> Option<&str> {
        self.zh_to_en_names.get(zh.trim()).map(|s| s.as_str())
    }

    fn insert_card(&mut self, card: CardInfo) {
        self.by_dbf.insert(card.dbf_id, card.clone());
        self.by_id.insert(card.card_id.clone(), card);
    }

    #[cfg(test)]
    pub fn insert_card_for_test(&mut self, card: CardInfo) {
        self.insert_card(card);
    }

    pub fn cards_cache_path(&self) -> PathBuf {
        self.cache_dir
            .join(format!("cards_{}.json", self.locale))
    }

    pub fn en_to_zh_cache_path(&self) -> PathBuf {
        self.cache_dir.join("card_names_en_to_zh.json")
    }

    pub fn load_en_to_zh_cache(&mut self) -> Result<usize, String> {
        let path = self.en_to_zh_cache_path();
        if !path.exists() {
            return Err("No cached card_names_en_to_zh.json found".to_string());
        }
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let map: HashMap<String, String> =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid en_to_zh cache: {}", e))?;
        if map.is_empty() {
            return Err("Empty en_to_zh cache".to_string());
        }
        for (en, zh) in map {
            self.en_to_zh_names.insert(en, zh);
        }
        self.rebuild_zh_to_en_index();
        Ok(self.en_to_zh_names.len())
    }

    /// Build slim `enName -> zhName` mapping by joining `enUS` JSON `dbfId` against local `zhCN` `by_dbf`,
    /// writing ONLY the compact JSON dictionary (~250-400 KB) to disk and dropping the raw `enUS` payload.
    pub fn build_en_to_zh_from_en_json(&mut self, en_raw: &str) -> Result<usize, String> {
        let parsed: Vec<HsEnNameCard> =
            serde_json::from_str(en_raw).map_err(|e| format!("Invalid enUS JSON: {}", e))?;

        let mut map: HashMap<String, String> = HashMap::new();
        // Pass 1: collectible cards have highest priority so canonical card names never get shadowed by tokens
        for item in &parsed {
            if !item.collectible.unwrap_or(false) {
                continue;
            }
            let (Some(dbf_id), Some(en_name)) = (item.dbf_id, item.name.as_deref()) else {
                continue;
            };
            let en_trim = en_name.trim();
            if en_trim.len() < 2 {
                continue;
            }
            if let Some(zh_card) = self.by_dbf.get(&dbf_id) {
                let zh_trim = zh_card.name.trim();
                if !zh_trim.is_empty() && !en_trim.eq_ignore_ascii_case(zh_trim) {
                    map.insert(en_trim.to_string(), zh_trim.to_string());
                }
            }
        }
        // Pass 2: notable non-collectible tokens/heroes/spells (skip pure ENCHANTMENT)
        for item in &parsed {
            if item.collectible.unwrap_or(false) {
                continue;
            }
            if matches!(
                item.card_type.as_deref(),
                Some("ENCHANTMENT") | Some("HERO_POWER")
            ) {
                continue;
            }
            let (Some(dbf_id), Some(en_name)) = (item.dbf_id, item.name.as_deref()) else {
                continue;
            };
            let en_trim = en_name.trim();
            if en_trim.len() < 3 || map.contains_key(en_trim) {
                continue;
            }
            if let Some(zh_card) = self.by_dbf.get(&dbf_id) {
                let zh_trim = zh_card.name.trim();
                if !zh_trim.is_empty() && !en_trim.eq_ignore_ascii_case(zh_trim) {
                    map.insert(en_trim.to_string(), zh_trim.to_string());
                }
            }
        }

        if map.is_empty() {
            return Err("No matching dbfId pairs found to build en_to_zh map".to_string());
        }

        let _ = fs::create_dir_all(&self.cache_dir);
        let serialized = serde_json::to_string(&map).map_err(|e| e.to_string())?;
        fs::write(self.en_to_zh_cache_path(), serialized)
            .map_err(|e| format!("Failed writing en_to_zh cache: {}", e))?;

        for (en, zh) in map {
            self.en_to_zh_names.insert(en, zh);
        }
        self.rebuild_zh_to_en_index();
        Ok(self.en_to_zh_names.len())
    }

    pub async fn fetch_en_us_cards_json() -> Result<String, String> {
        let url = "https://api.hearthstonejson.com/v1/latest/enUS/cards.json";
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(25))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch enUS HearthstoneJSON: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!("enUS HearthstoneJSON HTTP {}", resp.status()));
        }
        resp.text().await.map_err(|e| e.to_string())
    }

    pub async fn ensure_en_to_zh_name_map(&mut self, force_refresh: bool) -> Result<usize, String> {
        if !force_refresh && self.load_en_to_zh_cache().is_ok() {
            return Ok(self.en_to_zh_names.len());
        }
        let body = Self::fetch_en_us_cards_json().await?;
        self.build_en_to_zh_from_en_json(&body)
    }

    pub fn en_to_zh_names_json(&self) -> String {
        serde_json::to_string(&self.en_to_zh_names).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn en_to_zh_count(&self) -> usize {
        self.en_to_zh_names.len()
    }

    pub fn translate_en_card_name(&self, en: &str) -> Option<String> {
        let trim = en.trim();
        if trim.is_empty() {
            return None;
        }
        if let Some(zh) = self.en_to_zh_names.get(trim) {
            return Some(zh.clone());
        }
        for (k, v) in &self.en_to_zh_names {
            if k.eq_ignore_ascii_case(trim) {
                return Some(v.clone());
            }
        }
        None
    }

    fn load_builtin_en_to_zh_seeds(&mut self) {
        let pairs: &[(&str, &str)] = &[
            ("Fireball", "火球术"),
            ("Frostbolt", "寒冰箭"),
            ("Arcane Intellect", "奥术智慧"),
            ("Mana Wyrm", "法力浮龙"),
            ("Blizzard", "暴风雪"),
            ("Flamestrike", "烈焰风暴"),
            ("Bloodmage Thalnos", "血法师萨尔诺斯"),
            ("Reno, Lone Ranger", "孤胆游侠雷诺"),
            ("Zilliax Deluxe 3000", "奇利亚斯豪华版3000型"),
            ("E.T.C., Band Manager", "乐队经理精英牛头人酋长"),
            ("Tracking", "追踪术"),
            ("Kill Command", "杀戮命令"),
            ("Ice Block", "寒冰屏障"),
            ("Counterspell", "法术反制"),
            ("Explosive Runes", "爆炸符文"),
            ("Fire Fly", "火羽精灵"),
            ("Wand Thief", "魔杖窃贼"),
        ];
        for &(en, zh) in pairs {
            self.en_to_zh_names
                .entry(en.to_string())
                .or_insert_with(|| zh.to_string());
        }
        self.rebuild_zh_to_en_index();
    }

    pub fn load_from_disk_cache(&mut self) -> Result<usize, String> {
        let path = self.cards_cache_path();
        if !path.exists() {
            return Err("No cached cards.json found".to_string());
        }
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let count = self.parse_and_load_json(&raw)?;
        self.source = "local-cache".to_string();
        Ok(count)
    }

    pub fn parse_and_load_json(&mut self, raw: &str) -> Result<usize, String> {
        let parsed: Vec<HsJsonCard> =
            serde_json::from_str(raw).map_err(|e| format!("Invalid HearthstoneJSON: {}", e))?;
        let mut cards = Vec::with_capacity(parsed.len());
        for item in parsed {
            let (Some(dbf_id), Some(card_id), Some(name)) = (item.dbf_id, item.id, item.name)
            else {
                continue;
            };
            if dbf_id == 0 || card_id.trim().is_empty() || name.trim().is_empty() {
                continue;
            }
            let mut races: Vec<String> = item
                .races
                .unwrap_or_default()
                .into_iter()
                .map(|r| r.trim().to_uppercase())
                .filter(|r| !r.is_empty() && r != "INVALID")
                .collect();
            if let Some(single_race) = item.race {
                let norm = single_race.trim().to_uppercase();
                if !norm.is_empty() && norm != "INVALID" && !races.iter().any(|r| r == &norm) {
                    races.push(norm);
                }
            }
            let classes: Vec<String> = item
                .classes
                .unwrap_or_default()
                .into_iter()
                .map(|c| c.trim().to_uppercase())
                .filter(|c| !c.is_empty())
                .collect();
            let referenced_tags: Vec<String> = item
                .referenced_tags
                .unwrap_or_default()
                .into_iter()
                .map(|t| t.trim().to_uppercase())
                .filter(|t| !t.is_empty())
                .collect();
            let spell_school = item
                .spell_school
                .map(|s| s.trim().to_uppercase())
                .filter(|s| !s.is_empty() && s != "NONE");

            let flavor = item
                .flavor
                .map(|f| strip_html_tags(&f))
                .filter(|f| !f.is_empty());
            let artist = item
                .artist
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty());
            let rune_cost = item
                .rune_cost
                .filter(|rc| rc.blood > 0 || rc.frost > 0 || rc.unholy > 0);

            cards.push(CardInfo {
                dbf_id,
                card_id,
                name,
                cost: item.cost.unwrap_or(0),
                card_class: item.card_class.unwrap_or_else(|| "NEUTRAL".to_string()),
                rarity: item.rarity.unwrap_or_else(|| "FREE".to_string()),
                card_type: item.card_type.unwrap_or_else(|| "SPELL".to_string()),
                text: strip_html_tags(&item.text.unwrap_or_default()),
                attack: item.attack,
                health: item.health,
                durability: item.durability,
                armor: item.armor,
                set: item.set.unwrap_or_default(),
                mechanics: item.mechanics.unwrap_or_default(),
                collectible: item.collectible.unwrap_or(false),
                spell_school,
                races,
                classes,
                referenced_tags,
                flavor,
                artist,
                rune_cost,
            });
        }
        if cards.is_empty() {
            return Err("HearthstoneJSON 卡牌数据为空或缺少关键字段，已拒绝加载".to_string());
        }
        // Replace builtin offline seed cards completely so obsolete/placeholder seed IDs
        // (e.g. rotated CORE_* entries) never linger alongside the authoritative HearthstoneJSON dataset.
        self.by_dbf.clear();
        self.by_id.clear();
        let loaded = cards.len();
        for info in cards {
            self.insert_card(info);
        }
        Ok(loaded)
    }

    pub async fn sync_from_hearthstonejson(&mut self, locale: &str) -> Result<CardDbStatus, String> {
        let url = format!(
            "https://api.hearthstonejson.com/v1/latest/{}/cards.json",
            locale
        );
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(25))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch HearthstoneJSON: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!("HearthstoneJSON HTTP {}", resp.status()));
        }
        let body = resp.text().await.map_err(|e| e.to_string())?;

        // A7: Parse and validate into a temporary CardDb BEFORE touching disk cache or live memory
        let mut staged = CardDb::new(self.cache_dir.clone(), locale);
        let loaded = staged.parse_and_load_json(&body)?;
        if loaded < 500 {
            return Err(format!(
                "HearthstoneJSON 全量卡库条数异常（仅 {} 条），已保留原有缓存",
                loaded
            ));
        }

        let path = staged.cards_cache_path();
        fs::create_dir_all(&self.cache_dir)
            .map_err(|e| format!("Failed to create cache dir: {}", e))?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, &body).map_err(|e| format!("Failed to write temp cache: {}", e))?;
        if let Err(rename_err) = fs::rename(&tmp_path, &path) {
            if let Err(copy_err) = fs::copy(&tmp_path, &path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!(
                    "Failed to commit cache file: {} / {}",
                    rename_err, copy_err
                ));
            }
            let _ = fs::remove_file(&tmp_path);
        }

        staged.source = "hearthstonejson".to_string();
        staged.en_to_zh_names = std::mem::take(&mut self.en_to_zh_names);
        staged.rebuild_zh_to_en_index();
        let unknown_sets = staged.unknown_collectible_sets();
        if !unknown_sets.is_empty() {
            crate::app_log::warn(
                "card_db",
                format!(
                    "CardDb sync ({}): detected unrecognized collectible sets {:?} — review STANDARD_SETS ({})",
                    locale, unknown_sets, STANDARD_ROTATION_VERSION
                ),
            );
        }
        *self = staged;
        Ok(self.status())
    }

    pub fn art_source(&self) -> CardArtSource {
        CardArtSource {
            cache_dir: self.cache_dir.clone(),
            locale: self.locale.clone(),
        }
    }
}

pub struct CardArtSource {
    cache_dir: PathBuf,
    locale: String,
}

impl CardArtSource {
    pub async fn ensure_card_art(&self, card_id: &str, kind: &str) -> Result<String, String> {
        let sub_dir = self.cache_dir.join("art").join(kind);
        let _ = fs::create_dir_all(&sub_dir);
        let ext = if kind == "tile" { "jpg" } else { "png" };
        let file_path = sub_dir.join(format!("{}.{}", card_id, ext));
        if file_path.exists() {
            return Ok(file_path.to_string_lossy().to_string());
        }

        let url = if kind == "tile" {
            format!("https://art.hearthstonejson.com/v1/tiles/{}.jpg", card_id)
        } else {
            format!(
                "https://art.hearthstonejson.com/v1/render/latest/{}/256x/{}.png",
                self.locale, card_id
            )
        };

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Art download failed: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!("Art HTTP {}", resp.status()));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        fs::write(&file_path, &bytes).map_err(|e| e.to_string())?;
        Ok(file_path.to_string_lossy().to_string())
    }
}
#[tokio::test]
async fn art_request_does_not_borrow_the_database() {
    let db = tokio::sync::RwLock::new(CardDb::new("target/art-lock".into(), "zhCN"));
    let source = db.read().await.art_source();
    let request = source.ensure_card_art("fixture", "tile");
    assert!(db.try_write().is_ok());
    drop(request);
}
impl CardDb {
    pub fn get_by_dbf(&self, dbf_id: u32) -> Option<&CardInfo> {
        self.by_dbf.get(&dbf_id)
    }

    pub fn get_by_id(&self, card_id: &str) -> Option<&CardInfo> {
        self.by_id.get(card_id)
    }

    pub fn iter_cards(&self) -> impl Iterator<Item = &CardInfo> {
        self.by_id.values()
    }

    pub fn filter_collectible(
        &self,
        standard_only: bool,
        predicate: impl Fn(&CardInfo) -> bool,
    ) -> Vec<CardInfo> {
        let mut results: Vec<CardInfo> = self
            .by_id
            .values()
            .filter(|c| {
                c.collectible && (!standard_only || is_standard_set(&c.set)) && predicate(c)
            })
            .cloned()
            .collect();
        results.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
        results
    }

    /// Find non-collectible token/derivative cards sharing the same base ID prefix
    /// (e.g. `XXX_001` -> `XXX_001t`, `XXX_001t1`, `XXX_001a`, `XXX_001b`).
    pub fn find_related_by_prefix(&self, card_id: &str) -> Vec<&CardInfo> {
        if card_id.is_empty() {
            return Vec::new();
        }
        let mut results: Vec<&CardInfo> = self
            .by_id
            .values()
            .filter(|c| {
                if c.card_id == card_id || c.collectible {
                    return false;
                }
                if !c.card_id.starts_with(card_id) {
                    return false;
                }
                let suffix = &c.card_id[card_id.len()..];
                if suffix.is_empty() {
                    return false;
                }
                // Match standard Hearthstone derivative suffixes: t, t1, a, b, p, h, _t, etc.
                // Exclude pure enchantments (usually ending in 'e' / 'e2' or card_type == ENCHANTMENT).
                let first = suffix.chars().next().unwrap_or(' ');
                if first.is_ascii_digit() {
                    // Avoid matching XXX_0010 when looking up XXX_001
                    return false;
                }
                matches!(
                    c.card_type.as_str(),
                    "MINION" | "SPELL" | "WEAPON" | "LOCATION" | "HERO_POWER" | "HERO"
                )
            })
            .collect();
        results.sort_by(|a, b| {
            a.card_id
                .cmp(&b.card_id)
                .then_with(|| a.cost.cmp(&b.cost))
        });
        results
    }

    pub fn all_secrets_for_class(&self, hero_class: &str, standard_only: bool) -> Vec<CardInfo> {
        self.all_secrets_filtered(Some(hero_class), None, standard_only)
    }

    /// Query collectible secrets with optional hero-class and spell-school filters
    /// (e.g. Fyrakk the Blazing only casts FIRE spells, narrowing Standard secrets to Explosive Trap).
    /// Excludes non-constructed sets (e.g. `VANILLA`, `CORE_HIDDEN`) and deduplicates reprints
    /// across Core / Legacy / expansion sets so Wild secret lists never show duplicate entries.
    pub fn all_secrets_filtered(
        &self,
        hero_class: Option<&str>,
        spell_school: Option<&str>,
        standard_only: bool,
    ) -> Vec<CardInfo> {
        let cls_up = hero_class.map(|s| s.to_uppercase());
        let school_up = spell_school.map(|s| s.to_uppercase());
        let mut by_key: HashMap<(String, String), CardInfo> = HashMap::new();
        for c in self.by_id.values() {
            if !c.collectible
                || !is_constructed_playable_set(&c.set)
                || !c.mechanics.iter().any(|m| m.eq_ignore_ascii_case("SECRET"))
            {
                continue;
            }
            if standard_only && !is_standard_set(&c.set) {
                continue;
            }
            if let Some(cls) = cls_up.as_deref() {
                if !c.card_class.eq_ignore_ascii_case(cls) {
                    continue;
                }
            }
            if let Some(sch) = school_up.as_deref() {
                let matches_school = c
                    .spell_school
                    .as_deref()
                    .map(|cs| cs.eq_ignore_ascii_case(sch))
                    .unwrap_or(false);
                if !matches_school {
                    continue;
                }
            }

            let dedup_key = (
                c.card_class.trim().to_uppercase(),
                c.name.trim().to_string(),
            );
            match by_key.get(&dedup_key) {
                Some(existing) if !secret_print_preferred(c, existing) => {}
                _ => {
                    by_key.insert(dedup_key, c.clone());
                }
            }
        }
        let mut results: Vec<CardInfo> = by_key.into_values().collect();
        results.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
        results
    }

    pub fn status(&self) -> CardDbStatus {
        CardDbStatus {
            locale: self.locale.clone(),
            card_count: self.by_id.len(),
            source: self.source.clone(),
            cache_dir: self.cache_dir.to_string_lossy().to_string(),
        }
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Built-in core/classic/secret seed cards so offline use and replay tests work immediately.
    fn load_seed_cards(&mut self) {
        let seeds: Vec<CardInfo> = vec![
            // Neutral / Coin
            seed(1746, "GAME_005", "幸运币", 0, "NEUTRAL", "FREE", "SPELL", "在本回合中，获得一个法力水晶。", None, None, "CORE", &[], false),
            seed_ext(90749, "ETC_080", "乐队经理精英牛头人酋长", 4, "NEUTRAL", "LEGENDARY", "MINION", "战吼：从你的乐队中发现一张牌。", Some(4), Some(4), "CORE", &["BATTLECRY"], true, None, &[], &["DISCOVER"]),
            seed(113, "CORE_CS2_189", "精灵弓箭手", 1, "NEUTRAL", "COMMON", "MINION", "战吼：造成1点伤害。", Some(1), Some(1), "CORE", &["BATTLECRY"], true),
            seed_ext(69620, "CORE_EX1_012", "血法师萨尔诺斯", 2, "NEUTRAL", "LEGENDARY", "MINION", "法术伤害+1，亡语：抽一张牌。", Some(1), Some(1), "CORE", &["DEATHRATTLE", "SPELLPOWER"], true, None, &["UNDEAD"], &[]),
            seed_ext(41201, "UNG_020", "火羽精灵", 1, "NEUTRAL", "COMMON", "MINION", "战吼：将一张1/2的元素牌置入你的手牌。", Some(1), Some(2), "CORE", &["BATTLECRY"], true, None, &["ELEMENTAL"], &[]),
            seed_ext(41202, "UNG_020t1", "烈焰元素", 1, "NEUTRAL", "FREE", "MINION", "", Some(1), Some(2), "CORE", &[], false, None, &["ELEMENTAL"], &[]),
            seed_ext(100253, "WW_0700", "孤胆游侠雷诺", 10, "NEUTRAL", "LEGENDARY", "HERO", "战吼：如果你的牌库里没有相同的牌，清空敌方战场。", None, None, "WHIZBANGS_WORKSHOP", &["BATTLECRY"], true, None, &[], &[]),
            seed_ext(115584, "FIR_959", "火光之龙菲莱克", 9, "NEUTRAL", "LEGENDARY", "MINION", "战吼：施放总法力值消耗为20点的火焰法术（目标随机而定）。", Some(7), Some(7), "EMERALD_DREAM", &["BATTLECRY"], true, None, &["DRAGON"], &[]),
            seed_ext(120746, "TIME_701", "波涛形塑", 1, "DRUID", "RARE", "SPELL", "从你的牌库中发现一张牌。将其余选项置于牌库底。", None, None, "TIME_TRAVEL", &[], true, Some("NATURE"), &[], &["DISCOVER"]),
            seed_ext(98121, "TTN_454t", "冰霜疫病", 1, "DEATHKNIGHT", "FREE", "SPELL", "抽到时施放。造成2点伤害，你的下一张牌法力值消耗增加（1）点。", None, None, "TITANS", &[], false, Some("FROST"), &[], &[]),
            // Mage cards
            seed_ext(315, "CORE_CS2_029", "火球术", 4, "MAGE", "COMMON", "SPELL", "造成6点伤害。", None, None, "CORE", &[], true, Some("FIRE"), &[], &[]),
            seed_ext(662, "CORE_CS2_024", "寒冰箭", 2, "MAGE", "COMMON", "SPELL", "对一个角色造成3点伤害，并使其冻结。", None, None, "CORE", &[], true, Some("FROST"), &[], &[]),
            seed_ext(555, "CORE_CS2_023", "奥术智慧", 3, "MAGE", "COMMON", "SPELL", "抽两张牌。", None, None, "CORE", &[], true, Some("ARCANE"), &[], &[]),
            seed_ext(405, "CORE_NEW1_012", "法力浮龙", 1, "MAGE", "COMMON", "MINION", "每当你施放一个法术，便获得+1攻击力。", Some(1), Some(3), "CORE", &[], true, None, &[], &[]),
            seed_ext(77, "CORE_CS2_028", "暴风雪", 6, "MAGE", "RARE", "SPELL", "对所有敌方随从造成2点伤害，并使其冻结。", None, None, "CORE", &[], true, Some("FROST"), &[], &[]),
            seed_ext(1004, "CORE_CS2_032", "烈焰风暴", 7, "MAGE", "EPIC", "SPELL", "对所有敌方随从造成5点伤害。", None, None, "CORE", &[], true, Some("FIRE"), &[], &[]),
            seed_ext(69607, "CORE_EX1_275", "冰锥术", 3, "MAGE", "COMMON", "SPELL", "冻结一个随从和其相邻的随从，并对它们造成1点伤害。", None, None, "CORE", &[], true, Some("FROST"), &[], &[]),
            seed_ext(69603, "CORE_EX1_277", "奥术飞弹", 1, "MAGE", "COMMON", "SPELL", "造成3点伤害，随机分配到所有敌人身上。", None, None, "CORE", &[], true, Some("ARCANE"), &[], &[]),
            seed_ext(61921, "SCH_350", "魔杖窃贼", 1, "MAGE", "COMMON", "MINION", "连击：发现一张法师法术牌。", Some(1), Some(2), "CORE", &["COMBO"], true, None, &[], &["DISCOVER"]),
            seed_ext(97400, "TTN_075", "诺甘农", 6, "MAGE", "LEGENDARY", "MINION", "泰坦。", Some(3), Some(8), "TITANS", &["TITAN"], true, None, &[], &[]),
            // Mage Secrets
            seed_ext(696070, "CORE_EX1_287", "法术反制", 3, "MAGE", "RARE", "SPELL", "奥秘：当你的对手施放一个法术时，反制该法术。", None, None, "CORE", &["SECRET"], true, Some("ARCANE"), &[], &[]),
            seed_ext(696071, "CORE_LOOT_101", "爆炸符文", 3, "MAGE", "RARE", "SPELL", "奥秘：在你的对手使用一张随从牌后，对该随从造成6点伤害，超过其生命值的伤害将由敌方英雄承受。", None, None, "LOOTAPALOOZA", &["SECRET"], true, Some("FIRE"), &[], &[]),
            seed_ext(696072, "CORE_EX1_294", "镜像实体", 3, "MAGE", "COMMON", "SPELL", "奥秘：在你的对手使用一张随从牌后，召唤一个该随从的复制。", None, None, "CORE", &["SECRET"], true, Some("ARCANE"), &[], &[]),
            seed_ext(696073, "CORE_EX1_289", "寒冰护体", 3, "MAGE", "COMMON", "SPELL", "奥秘：当你的英雄受到攻击时，获得8点护甲值。", None, None, "CORE", &["SECRET"], true, Some("FROST"), &[], &[]),
            seed_ext(192, "EX1_295", "寒冰屏障", 3, "MAGE", "EPIC", "SPELL", "奥秘：当你的英雄将要承受致命伤害时，防止这些伤害，并使其在本回合中获得免疫。", None, None, "LEGACY", &["SECRET"], true, Some("FROST"), &[], &[]),
            seed_ext(78015, "REV_513", "异议！", 3, "MAGE", "RARE", "SPELL", "奥秘：当你的对手使用一张随从牌时，反制该随从。", None, None, "CORE", &["SECRET"], true, Some("ARCANE"), &[], &[]),
            // Hunter cards & Secrets
            seed_ext(296, "CORE_DS1_184", "追踪术", 1, "HUNTER", "COMMON", "SPELL", "从你的牌库中发现一张牌。", None, None, "CORE", &[], true, None, &[], &["DISCOVER"]),
            seed(877, "CORE_EX1_539", "杀戮命令", 3, "HUNTER", "COMMON", "SPELL", "造成3点伤害。如果你控制野兽，则改为造成5点伤害。", None, None, "CORE", &[], true),
            seed_ext(437, "CORE_EX1_531", "森林狼", 1, "HUNTER", "COMMON", "MINION", "你的其他野兽获得+1攻击力。", Some(1), Some(1), "CORE", &[], true, None, &["BEAST"], &[]),
            seed_ext(1261, "CORE_EX1_534", "长鬃草原狮", 6, "HUNTER", "RARE", "MINION", "亡语：召唤两只2/2的土狼。", Some(6), Some(5), "CORE", &["DEATHRATTLE"], true, None, &["BEAST"], &[]),
            seed_ext(696080, "CORE_EX1_610", "爆炸陷阱", 2, "HUNTER", "COMMON", "SPELL", "奥秘：当你的英雄受到攻击，对所有敌人造成2点伤害。", None, None, "CORE", &["SECRET"], true, Some("FIRE"), &[], &[]),
            seed_ext(696081, "CORE_EX1_611", "冰冻陷阱", 2, "HUNTER", "COMMON", "SPELL", "奥秘：当一个敌方随从攻击时，将其移回拥有者的手牌，并且法力值消耗增加（2）点。", None, None, "CORE", &["SECRET"], true, Some("FROST"), &[], &[]),
            seed_ext(696082, "CORE_EX1_554", "毒蛇陷阱", 2, "HUNTER", "EPIC", "SPELL", "奥秘：当你的随从受到攻击时，召唤三条1/1的蛇。", None, None, "CORE", &["SECRET"], true, Some("NATURE"), &[], &[]),
            seed(696083, "CORE_KAR_004", "豹子戏法", 2, "HUNTER", "RARE", "SPELL", "奥秘：在你的对手施放一个法术后，召唤一只4/2并具有潜行的猎豹。", None, None, "CORE", &["SECRET"], true),
            seed(696084, "CORE_EX1_609", "狙击", 2, "HUNTER", "COMMON", "SPELL", "奥秘：在你的对手使用一张随从牌后，对该随从造成4点伤害。", None, None, "CORE", &["SECRET"], true),
            // Paladin Secrets
            seed_ext(696090, "CORE_EX1_130", "崇高牺牲", 1, "PALADIN", "COMMON", "SPELL", "奥秘：当一个敌人攻击时，召唤一个2/1的防御者，并使其成为攻击的新目标。", None, None, "CORE", &["SECRET"], true, Some("HOLY"), &[], &[]),
            seed_ext(696091, "CORE_FP1_020", "复仇", 1, "PALADIN", "COMMON", "SPELL", "奥秘：当你的随从死亡时，随机使一个友方随从获得+3/+2。", None, None, "CORE", &["SECRET"], true, Some("HOLY"), &[], &[]),
            seed_ext(696092, "CORE_EX1_136", "救赎", 1, "PALADIN", "COMMON", "SPELL", "奥秘：当一个友方随从死亡时，使其回到战场，并具有1点生命值。", None, None, "CORE", &["SECRET"], true, Some("HOLY"), &[], &[]),
            // Rogue Secrets
            seed(696100, "CORE_BT_709", "伏击", 2, "ROGUE", "RARE", "SPELL", "奥秘：在你的对手使用一张随从牌后，召唤一个2/3并具有剧毒的伏击者。", None, None, "CORE", &["SECRET"], true),
            seed(696101, "CORE_BT_707", "邪恶计谋", 2, "ROGUE", "COMMON", "SPELL", "奥秘：在你的对手施放一个法术后，抽两张牌。", None, None, "CORE", &["SECRET"], true),
            seed(696102, "CORE_LOOT_214", "闪避", 2, "ROGUE", "EPIC", "SPELL", "奥秘：在你的英雄受到伤害后，在本回合中获得免疫。", None, None, "CORE", &["SECRET"], true),
        ];

        for c in seeds {
            self.insert_card(c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn seed(
    dbf_id: u32,
    card_id: &str,
    name: &str,
    cost: i32,
    card_class: &str,
    rarity: &str,
    card_type: &str,
    text: &str,
    attack: Option<i32>,
    health: Option<i32>,
    set: &str,
    mechanics: &[&str],
    collectible: bool,
) -> CardInfo {
    seed_ext(
        dbf_id,
        card_id,
        name,
        cost,
        card_class,
        rarity,
        card_type,
        text,
        attack,
        health,
        set,
        mechanics,
        collectible,
        None,
        &[],
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
fn seed_ext(
    dbf_id: u32,
    card_id: &str,
    name: &str,
    cost: i32,
    card_class: &str,
    rarity: &str,
    card_type: &str,
    text: &str,
    attack: Option<i32>,
    health: Option<i32>,
    set: &str,
    mechanics: &[&str],
    collectible: bool,
    spell_school: Option<&str>,
    races: &[&str],
    referenced_tags: &[&str],
) -> CardInfo {
    CardInfo {
        dbf_id,
        card_id: card_id.to_string(),
        name: name.to_string(),
        cost,
        card_class: card_class.to_string(),
        rarity: rarity.to_string(),
        card_type: card_type.to_string(),
        text: text.to_string(),
        attack,
        health,
        set: set.to_string(),
        mechanics: mechanics.iter().map(|s| s.to_string()).collect(),
        collectible,
        spell_school: spell_school.map(|s| s.to_string()),
        races: races.iter().map(|s| s.to_string()).collect(),
        classes: Vec::new(),
        referenced_tags: referenced_tags.iter().map(|s| s.to_string()).collect(),
        durability: None,
        armor: None,
        flavor: None,
        artist: None,
        rune_cost: None,
    }
}

/// Version metadata for the active Standard rotation table (2026 Year of the Scarab).
pub const STANDARD_ROTATION_VERSION: &str = "2026-Year-of-the-Scarab-v2";
pub const STANDARD_SETS: &[&str] = &[
    "CORE",
    "EVENT",
    // 2025 (Year of the Raptor)
    "EMERALD_DREAM",
    "THE_LOST_CITY",
    "TIME_TRAVEL",
    // 2026 (Year of the Scarab)
    "CATACLYSM",
    "ESCAPEFROM_VIOLET_HOLD",
    "BE",
];

const KNOWN_NON_STANDARD_SETS: &[&str] = &[
    "SPACE",
    "ISLAND_VACATION",
    "WHIZBANGS_WORKSHOP",
    "CORE_HIDDEN",
    "LEGACY",
    "EXPERT1",
    "NAXX",
    "GVG",
    "BRM",
    "TGT",
    "LOE",
    "OG",
    "KARA",
    "GANGS",
    "UNGORO",
    "ICECROWN",
    "LOOTAPALOOZA",
    "GILNEAS",
    "BOOMSDAY",
    "TROLL",
    "DALARAN",
    "ULDUM",
    "DRAGONS",
    "YEAR_OF_THE_DRAGON",
    "BLACK_TEMPLE",
    "DEMON_HUNTER_INITIATE",
    "SCHOLOMANCE",
    "DARKMOON_FAIRE",
    "THE_BARRENS",
    "STORMWIND",
    "ALTERAC_VALLEY",
    "THE_SUNKEN_CITY",
    "REVENDRETH",
    "PATH_OF_ARTHAS",
    "RETURN_OF_THE_LICH_KING",
    "BATTLE_OF_THE_BANDS",
    "TITANS",
    "WILD_WEST",
    "WONDERS",
    "VANILLA",
    "HERO_SKINS",
    "MISSIONS",
    "TUTORIAL",
    "CREDITS",
    "TB",
    "BATTLEGROUNDS",
    "MERCENARIES_DEV",
    "LETTUCE",
    "PLACEHOLDER_202204",
];

const NON_CONSTRUCTED_SETS: &[&str] = &[
    "HERO_SKINS",
    "VANILLA",
    "CORE_HIDDEN",
    "BATTLEGROUNDS",
    "LETTUCE",
    "MERCENARIES_DEV",
    "MISSIONS",
    "TUTORIAL",
    "TB",
    "CREDITS",
    "PLACEHOLDER_202204",
    "TAVERNS_OF_TIME",
    "CHEAT",
    "DEBUG_SP",
    "SLUSH",
    "BLANK",
    "INVALID",
    "TEST_TEMPORARY",
    "PROLOGUE",
];

pub fn is_constructed_playable_set(set: &str) -> bool {
    let norm = set.trim().to_uppercase();
    !norm.is_empty() && !NON_CONSTRUCTED_SETS.iter().any(|&s| s == norm)
}

fn secret_print_rank(c: &CardInfo) -> (u8, u8, &str) {
    let std_rank = if is_standard_set(&c.set) { 0 } else { 1 };
    let reprint_rank = if c.card_id.starts_with("CORE_") {
        1
    } else if c.card_id.starts_with("WON_") {
        2
    } else {
        0
    };
    (std_rank, reprint_rank, c.card_id.as_str())
}

fn secret_print_preferred(candidate: &CardInfo, existing: &CardInfo) -> bool {
    secret_print_rank(candidate) < secret_print_rank(existing)
}

pub fn is_standard_set(set: &str) -> bool {
    let norm = set.trim().to_uppercase();
    STANDARD_SETS.iter().any(|&s| s == norm)
}

impl CardDb {
    /// Returns collectible expansion set codes present in the loaded database that are neither
    /// in `STANDARD_SETS` nor in `KNOWN_NON_STANDARD_SETS`, helping detect newly released expansions.
    pub fn unknown_collectible_sets(&self) -> Vec<String> {
        let mut unknown: Vec<String> = Vec::new();
        for info in self.by_dbf.values() {
            if !info.collectible || info.set.trim().is_empty() {
                continue;
            }
            let norm = info.set.trim().to_uppercase();
            let known = STANDARD_SETS.iter().any(|&s| s == norm)
                || KNOWN_NON_STANDARD_SETS.iter().any(|&s| s == norm);
            if !known && !unknown.contains(&norm) {
                unknown.push(norm);
            }
        }
        unknown.sort();
        unknown
    }
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("\\n", " ").replace('\n', " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_en_to_zh_card_name_map_build_and_cache() {
        let dir = PathBuf::from("target/test_cache_en_zh");
        let _ = fs::remove_dir_all(&dir);
        let mut db = CardDb::new(dir.clone(), "zhCN");
        let en_json = r#"[
            {"dbfId": 315, "name": "Fireball", "collectible": true, "type": "SPELL"},
            {"dbfId": 662, "name": "Frostbolt", "collectible": true, "type": "SPELL"},
            {"dbfId": 100253, "name": "Reno, Lone Ranger", "collectible": true, "type": "HERO"},
            {"dbfId": 999999, "name": "Unknown Card", "collectible": true, "type": "MINION"}
        ]"#;
        let count = db.build_en_to_zh_from_en_json(en_json).unwrap();
        assert!(count >= 3);
        assert!(db.en_to_zh_cache_path().exists());

        let mut db2 = CardDb::new(dir.clone(), "zhCN");
        db2.en_to_zh_names.clear();
        let loaded = db2.load_en_to_zh_cache().unwrap();
        assert_eq!(loaded, 3);
        assert_eq!(
            db2.en_to_zh_names.get("Reno, Lone Ranger").map(|s| s.as_str()),
            Some("孤胆游侠雷诺")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_rejects_empty_and_invalid_dataset() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_empty"), "zhCN");
        let seed_count = db.by_id.len();
        assert!(seed_count > 0);
        assert!(db.parse_and_load_json("[]").is_err());
        assert!(db.parse_and_load_json(r#"[{"dbfId":0,"id":"","name":""}]"#).is_err());
        assert_eq!(db.by_id.len(), seed_count);
    }

    #[test]
    fn test_parse_replaces_builtin_seed_cards() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_replace"), "zhCN");
        assert!(db.get_by_id("CORE_EX1_277").is_some());
        let raw = r#"[
            {"dbfId": 564, "id": "EX1_277", "name": "奥术飞弹", "cost": 1, "cardClass": "MAGE", "rarity": "FREE", "type": "SPELL", "set": "LEGACY", "collectible": true}
        ]"#;
        let loaded = db.parse_and_load_json(raw).unwrap();
        assert_eq!(loaded, 1);
        assert!(db.get_by_id("CORE_EX1_277").is_none());
        assert!(db.get_by_id("EX1_277").is_some());
    }

    #[test]
    fn test_wild_secrets_exclude_vanilla_and_deduplicate_reprints() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_wild_secrets"), "zhCN");
        let raw = r#"[
            {"dbfId": 113, "id": "EX1_287", "name": "法术反制", "cost": 3, "cardClass": "MAGE", "rarity": "RARE", "type": "SPELL", "set": "LEGACY", "mechanics": ["SECRET"], "collectible": true},
            {"dbfId": 69607, "id": "CORE_EX1_287", "name": "法术反制", "cost": 3, "cardClass": "MAGE", "rarity": "RARE", "type": "SPELL", "set": "CORE", "mechanics": ["SECRET"], "collectible": true},
            {"dbfId": 68452, "id": "VAN_EX1_287", "name": "法术反制", "cost": 3, "cardClass": "MAGE", "rarity": "RARE", "type": "SPELL", "set": "VANILLA", "mechanics": ["SECRET"], "collectible": true},
            {"dbfId": 192, "id": "EX1_295", "name": "寒冰屏障", "cost": 3, "cardClass": "MAGE", "rarity": "EPIC", "type": "SPELL", "set": "LEGACY", "mechanics": ["SECRET"], "collectible": true},
            {"dbfId": 68453, "id": "VAN_EX1_295", "name": "寒冰屏障", "cost": 3, "cardClass": "MAGE", "rarity": "EPIC", "type": "SPELL", "set": "VANILLA", "mechanics": ["SECRET"], "collectible": true},
            {"dbfId": 78015, "id": "REV_513", "name": "异议！", "cost": 3, "cardClass": "MAGE", "rarity": "RARE", "type": "SPELL", "set": "REVENDRETH", "mechanics": ["SECRET"], "collectible": true},
            {"dbfId": 99999, "id": "CORE_HIDDEN_SECRET", "name": "测试隐藏奥秘", "cost": 3, "cardClass": "MAGE", "rarity": "RARE", "type": "SPELL", "set": "CORE_HIDDEN", "mechanics": ["SECRET"], "collectible": true}
        ]"#;
        db.parse_and_load_json(raw).unwrap();

        let wild = db.all_secrets_for_class("MAGE", false);
        assert_eq!(wild.len(), 3, "Expected 3 unique Mage secrets in Wild, got: {:?}", wild.iter().map(|c| (&c.card_id, &c.name)).collect::<Vec<_>>());
        assert!(wild.iter().any(|c| c.card_id == "CORE_EX1_287"));
        assert!(wild.iter().any(|c| c.card_id == "EX1_295"));
        assert!(wild.iter().any(|c| c.card_id == "REV_513"));
        assert!(!wild.iter().any(|c| c.set == "VANILLA" || c.set == "CORE_HIDDEN"));
    }
}
