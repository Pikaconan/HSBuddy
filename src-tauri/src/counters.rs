use crate::card_db::CardDb;
use crate::models::{CardInfo, Deck, MechanicCounter};
use std::collections::HashSet;

// 4-bit bitmask for C'Thun, Eye of the Empire (Reign of the Black Empire)
const CTHUN_BIT_WRATH: u8 = 1 << 0; // 克苏恩的愤怒 / 克苏恩之怒 / Wrath of C'Thun
const CTHUN_BIT_DOMAIN: u8 = 1 << 1; // 克苏恩的领域 / 克苏恩领域 / Domain of C'Thun
const CTHUN_BIT_GLARE: u8 = 1 << 2; // 克苏恩的凝视 / 克苏恩凝视 / Glare of C'Thun
const CTHUN_BIT_SERVANTS: u8 = 1 << 3; // 克苏恩的仆从 / 克苏恩仆从 / Servants of C'Thun

const YSHAARJ_MANA_TARGET: i32 = 30;

#[derive(Debug, Clone, Default)]
pub struct PlayerMechanicState {
    // 1. C'Thun (Standard: Eye of the Empire 4 abilities + classic C'Thun buff compatibility)
    pub cthun_ability_mask: u8,
    pub cthun_trigger_count: i32,
    pub cthun_attack_buff: i32,
    pub cthun_health_buff: i32,
    pub seen_cthun_card: bool,
    pub cthun_ability_texts: [Option<String>; 4],
    seen_cthun_entities: HashSet<i32>,

    // 2. Herald (Cataclysm: 0 -> 2 [Tier 1] -> 4 [Max Tier])
    pub herald_count: i32,
    pub herald_tag_count: Option<i32>,
    pub seen_herald_card: bool,

    // 3. Deathwing Cost Reduction (Ultraxion & live Deathwing COST observation)
    pub deathwing_discount: i32,
    pub deathwing_observed_cost: Option<i32>,
    pub deathwing_base_cost: i32,
    pub seen_deathwing_synergy: bool,

    // 4. Imbue (Into the Emerald Dream: Hero Power upgrades)
    pub imbue_count: i32,
    pub imbue_tag_count: Option<i32>,
    pub imbue_hp_level: i32,
    pub seen_imbue_card: bool,

    // 5. Kindred (The Lost City of Un'Goro: same minion type / spell school played last turn)
    pub prev_turn_kindred_tags: HashSet<String>,
    pub curr_turn_kindred_tags: HashSet<String>,
    pub seen_kindred_card: bool,

    // 6. Y'Shaarj, Titan Bane (Reign of the Black Empire: 30 Mana spent on minions -> Immune)
    pub minion_mana_spent: i32,
    pub yshaarj_observed_progress: i32,
}

pub struct CounterContext<'a> {
    pub is_local_player: bool,
    pub in_game: bool,
    pub turn: i32,
    pub deck_remaining: i32,
    pub fatigue: i32,
    pub active_deck: Option<&'a Deck>,
    pub has_yshaarj_in_live_deck: bool,
}

impl PlayerMechanicState {
    pub fn on_new_turn(&mut self) {
        self.prev_turn_kindred_tags = std::mem::take(&mut self.curr_turn_kindred_tags);
    }

    pub fn effective_herald_count(&self) -> i32 {
        match self.herald_tag_count {
            Some(tag_val) => self.herald_count.max(tag_val),
            None => self.herald_count,
        }
    }

    pub fn effective_deathwing_discount(&self) -> i32 {
        let base = if self.deathwing_base_cost > 0 {
            self.deathwing_base_cost
        } else {
            10
        };
        if let Some(obs) = self.deathwing_observed_cost {
            let observed_disc = (base - obs).max(0);
            if observed_disc > 0 {
                return observed_disc;
            }
        }
        self.deathwing_discount
    }

    pub fn effective_imbue_count(&self) -> i32 {
        let from_tag = self.imbue_tag_count.unwrap_or(0);
        self.imbue_count.max(from_tag).max(self.imbue_hp_level)
    }

    pub fn effective_yshaarj_mana(&self) -> i32 {
        self.minion_mana_spent.max(self.yshaarj_observed_progress)
    }

    /// Observe ONLY exact known PlayerEntity tags from Power.log.
    /// Never wildcard-match `HERALD`/`IMBUE` tags because Hearthstone sets internal enum/ID tags
    /// (e.g. class/colossal ID = 8) at Turn 0 during CREATE_GAME.
    pub fn on_player_tag(&mut self, tag: &str, value: &str) {
        let up = tag.to_uppercase();
        if let Ok(v) = value.parse::<i32>() {
            if up == "CTHUN_ATTACK_BUFF" {
                self.cthun_attack_buff = v;
                if v > 0 {
                    self.seen_cthun_card = true;
                }
            } else if up == "CTHUN_HEALTH_BUFF" {
                self.cthun_health_buff = v;
                if v > 0 {
                    self.seen_cthun_card = true;
                }
            }
        }
    }

    /// Observe TAG_SCRIPT_DATA_NUM_1 on an Imbued Hero Power in PLAY.
    pub fn on_imbue_hero_power_script_data(&mut self, value: i32) {
        if value > 0 {
            self.imbue_hp_level = self.imbue_hp_level.max(value);
            self.seen_imbue_card = true;
        }
    }

    /// Observe TAG_SCRIPT_DATA_NUM_1 on Y'Shaarj, Titan Bane (tracks live mana progress if emitted).
    pub fn on_yshaarj_script_data(&mut self, value: i32) {
        if (0..=100).contains(&value) {
            self.yshaarj_observed_progress = self.yshaarj_observed_progress.max(value);
        }
    }

    /// Observe a card/entity passively (e.g. created in SETASIDE as a choice option or sitting in deck/hand).
    /// NEVER counts C'Thun abilities as triggered — only records that C'Thun / Deathwing / Imbue / Kindred synergy is present.
    pub fn on_card_observed(&mut self, card_id: &str, info: Option<&CardInfo>) {
        if let Some(bit) = detect_cthun_ability_bit(card_id, info) {
            self.seen_cthun_card = true;
            self.record_cthun_ability_text(bit, info);
        }
        if let Some(ci) = info {
            if is_cthun_synergy_card(ci) {
                self.seen_cthun_card = true;
            }
            if is_deathwing_card(ci) {
                self.seen_deathwing_synergy = true;
                if ci.cost > 0 {
                    self.deathwing_base_cost = ci.cost;
                }
            }
            if is_imbue_hero_power_card(ci) {
                self.seen_imbue_card = true;
            }
        }
    }

    fn record_cthun_ability_text(&mut self, bit: u8, info: Option<&CardInfo>) {
        let Some(idx) = cthun_bit_index(bit) else {
            return;
        };
        if let Some(ci) = info {
            if let Some(cleaned) = clean_cthun_effect_text(&ci.text) {
                self.cthun_ability_texts[idx] = Some(cleaned);
            }
        }
    }

    /// Record an ACTUALLY executed C'Thun ability (from BLOCK_START or direct cast from hand).
    /// Returns `Some(bit)` if a C'Thun ability was recognized (even if deduplicated).
    pub fn on_cthun_ability_triggered(
        &mut self,
        entity_id: Option<i32>,
        card_id: &str,
        info: Option<&CardInfo>,
    ) -> Option<u8> {
        let bit = detect_cthun_ability_bit(card_id, info)?;
        self.record_cthun_ability_text(bit, info);
        let is_new_entity = match entity_id {
            Some(eid) if eid > 0 => self.seen_cthun_entities.insert(eid),
            _ => true,
        };
        self.cthun_ability_mask |= bit;
        self.seen_cthun_card = true;
        if is_new_entity {
            self.cthun_trigger_count += 1;
        }
        Some(bit)
    }

    /// Called when a card is played from hand by this player.
    pub fn on_card_played(
        &mut self,
        entity_id: i32,
        card_id: &str,
        info: Option<&CardInfo>,
        card_type: &str,
        actual_mana_cost: Option<i32>,
        paid_with_alt_resource: bool,
    ) {
        self.on_card_observed(card_id, info);
        // If one of the 4 C'Thun abilities is directly played as a spell from hand, count it
        self.on_cthun_ability_triggered(Some(entity_id), card_id, info);

        let effective_type = if !card_type.is_empty() {
            card_type
        } else {
            info.map(|i| i.card_type.as_str()).unwrap_or("")
        };

        // Y'Shaarj, Titan Bane (Patch 37.0.3): only actual Mana spent on playing minions counts
        if effective_type == "MINION" && !paid_with_alt_resource {
            let cost = actual_mana_cost
                .or_else(|| info.map(|i| i.cost))
                .unwrap_or(0)
                .max(0);
            self.minion_mana_spent += cost;
        }

        let Some(ci) = info else {
            return;
        };

        // Kindred tracking: record minion races and spell schools played this turn
        if is_kindred_card(ci) {
            self.seen_kindred_card = true;
        }
        if effective_type == "MINION" {
            for r in &ci.races {
                let up = r.to_uppercase();
                if !up.is_empty() {
                    self.curr_turn_kindred_tags.insert(up);
                }
            }
        } else if effective_type == "SPELL" {
            if let Some(school) = ci.spell_school.as_deref() {
                let up = school.to_uppercase();
                if !up.is_empty() {
                    self.curr_turn_kindred_tags.insert(up);
                }
            }
        }

        // Imbue tracking (active Battlecry/Spell Imbue cards)
        if is_active_imbue_card(ci) {
            self.imbue_count = self.effective_imbue_count() + 1;
            self.seen_imbue_card = true;
        }

        // Ultraxion (奥卓克希昂): "Battlecry: Herald your Colossal minion. Deathwing costs (1) less (improved by your Heralds)."
        // Actual discount applied equals `1 + heralds_before_ultraxion`, and Ultraxion also increments Herald count by 1.
        if is_ultraxion_card(ci) {
            let heralds_before = self.effective_herald_count();
            let discount_delta = 1 + heralds_before;
            self.deathwing_discount += discount_delta;
            self.herald_count = heralds_before + 1;
            self.seen_herald_card = true;
            self.seen_deathwing_synergy = true;
            return;
        }

        // Generic Deathwing cost-reduction card detection
        if let Some(delta) = parse_deathwing_discount_from_card(ci) {
            self.deathwing_discount += delta;
            self.seen_deathwing_synergy = true;
        }

        // Active Herald trigger cards (Cataclysm: supports 1x or 2x Herald cards)
        let herald_times = active_herald_times(ci);
        if herald_times > 0 {
            self.herald_count = self.effective_herald_count() + herald_times;
            self.seen_herald_card = true;
        } else if is_herald_payoff_card(ci) {
            self.seen_herald_card = true;
        }
    }

    /// Called on repeated Battlecry executions (e.g. Double/Triple Battlecry via Brann, Shudderblock,
    /// or repeat-Battlecry triggers) so Ultraxion / Herald / Imbue minions count each extra execution.
    pub fn on_battlecry_triggered(&mut self, info: Option<&CardInfo>) {
        let Some(ci) = info else {
            return;
        };

        if is_active_imbue_card(ci) {
            self.imbue_count = self.effective_imbue_count() + 1;
            self.seen_imbue_card = true;
        }

        if is_ultraxion_card(ci) {
            let heralds_before = self.effective_herald_count();
            let discount_delta = 1 + heralds_before;
            self.deathwing_discount += discount_delta;
            self.herald_count = heralds_before + 1;
            self.seen_herald_card = true;
            self.seen_deathwing_synergy = true;
            return;
        }

        if let Some(delta) = parse_deathwing_discount_from_card(ci) {
            self.deathwing_discount += delta;
            self.seen_deathwing_synergy = true;
        }

        let herald_times = active_herald_times(ci);
        if herald_times > 0 {
            self.herald_count = self.effective_herald_count() + herald_times;
            self.seen_herald_card = true;
        }
    }

    /// Called when a minion dies on board (catches Deathrattle: Herald and Deathrattle: Imbue).
    pub fn on_minion_deathrattle(&mut self, info: Option<&CardInfo>) {
        if let Some(ci) = info {
            if is_deathrattle_herald_card(ci) {
                self.herald_count = self.effective_herald_count() + 1;
                self.seen_herald_card = true;
            }
            if is_deathrattle_imbue_card(ci) {
                self.imbue_count = self.effective_imbue_count() + 1;
                self.seen_imbue_card = true;
            }
        }
    }

    /// Called when a live Deathwing entity in hand/deck reports an updated `COST` tag.
    pub fn on_deathwing_cost_observed(&mut self, base_cost: i32, observed_cost: i32) {
        if base_cost > 0 {
            self.deathwing_base_cost = base_cost;
        }
        if observed_cost >= 0 {
            self.deathwing_observed_cost = Some(observed_cost);
            let base = if self.deathwing_base_cost > 0 {
                self.deathwing_base_cost
            } else {
                10
            };
            if observed_cost < base {
                self.deathwing_discount = (base - observed_cost).max(0);
            }
            self.seen_deathwing_synergy = true;
        }
    }
}

pub fn is_deathwing_card(info: &CardInfo) -> bool {
    let name_l = info.name.to_lowercase();
    info.name.contains("死亡之翼") || name_l.contains("deathwing")
}

pub fn is_yshaarj_card(info: &CardInfo) -> bool {
    let name_l = info.name.to_lowercase();
    info.name.contains("亚煞极") || name_l.contains("y'shaarj")
}

pub fn is_ultraxion_card(info: &CardInfo) -> bool {
    let name_l = info.name.to_lowercase();
    info.name.contains("奥卓克希昂")
        || name_l.contains("ultraxion")
        || ((info.text.contains("死亡之翼") && info.text.contains("兆示") && info.text.contains("减少"))
            || (info.text.to_lowercase().contains("deathwing")
                && info.text.to_lowercase().contains("herald")
                && info.text.to_lowercase().contains("costs")))
}

fn parse_deathwing_discount_from_card(info: &CardInfo) -> Option<i32> {
    if is_ultraxion_card(info) {
        return None;
    }
    let text = &info.text;
    let text_l = text.to_lowercase();
    let mentions_dw = text.contains("死亡之翼") || text_l.contains("deathwing");
    if !mentions_dw {
        return None;
    }
    if text.contains("法力值消耗减少") {
        if let Some(idx) = text.find("减少") {
            let after = &text[idx + "减少".len()..];
            let digits: String = after
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(n) = digits.parse::<i32>() {
                if n > 0 {
                    return Some(n);
                }
            }
        }
        return Some(1);
    }
    if text_l.contains("costs (") && text_l.contains("less") {
        if let Some(idx) = text_l.find("costs (") {
            let after = &text_l[idx + "costs (".len()..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<i32>() {
                if n > 0 {
                    return Some(n);
                }
            }
        }
        return Some(1);
    }
    None
}

fn strip_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// How many times a card actively triggers Herald when played (`0`, `1`, or `2`).
pub fn active_herald_times(info: &CardInfo) -> i32 {
    if !is_active_herald_card(info) {
        return 0;
    }
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();
    let en_without_payoff = clean_l
        .replace("herald twice to upgrade", "")
        .replace("herald twice to double", "");
    if clean.contains("兆示两次")
        || clean.contains("兆示你的巨型随从两次")
        || en_without_payoff.contains("herald twice")
        || en_without_payoff.contains("herald your colossal twice")
    {
        2
    } else {
        1
    }
}

/// Detect whether a card actively triggers a Herald when played (excluding Deathrattle-only & pure payoff cards).
pub fn is_active_herald_card(info: &CardInfo) -> bool {
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();

    if is_deathrattle_herald_card(info) && !clean.contains("战吼") && !clean_l.contains("battlecry") {
        return false;
    }
    if is_deathwing_card(info) {
        return false;
    }

    if info
        .mechanics
        .iter()
        .any(|m| m.eq_ignore_ascii_case("HERALD"))
    {
        return true;
    }

    let zh_active = clean.starts_with("兆示")
        || clean.contains("：兆示")
        || clean.contains(":兆示")
        || clean.contains("。兆示")
        || clean.contains("，兆示")
        || clean.contains("兆示你的")
        || clean.contains("兆示一次")
        || clean.contains("兆示两次");
    if zh_active {
        return true;
    }

    let en_without_payoff = clean_l
        .replace("herald twice to upgrade", "")
        .replace("herald to improve", "")
        .replace("improved by your heralds", "");
    en_without_payoff.starts_with("herald")
        || en_without_payoff.contains("battlecry: herald")
        || en_without_payoff.contains("herald your")
        || en_without_payoff.contains(". herald")
        || en_without_payoff.contains(", herald")
}

pub fn is_deathrattle_herald_card(info: &CardInfo) -> bool {
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();
    (clean.contains("亡语") && clean.contains("兆示"))
        || (clean_l.contains("deathrattle") && clean_l.contains("herald"))
}

fn is_herald_payoff_card(info: &CardInfo) -> bool {
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();
    clean.contains("兆示") || clean_l.contains("herald")
}

/// Detect whether a card actively triggers Imbue when played (Into the Emerald Dream).
pub fn is_active_imbue_card(info: &CardInfo) -> bool {
    if info.card_type.eq_ignore_ascii_case("HERO_POWER") {
        return false;
    }
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();

    if is_deathrattle_imbue_card(info) && !clean.contains("战吼") && !clean_l.contains("battlecry") {
        return false;
    }

    if info
        .mechanics
        .iter()
        .any(|m| m.eq_ignore_ascii_case("IMBUE"))
    {
        return true;
    }

    let zh_active = clean.starts_with("灌注")
        || clean.contains("灌注你的英雄技能")
        || clean.contains("：灌注")
        || clean.contains(":灌注")
        || clean.contains("。灌注")
        || clean.contains("，灌注");
    if zh_active {
        return true;
    }

    clean_l.starts_with("imbue")
        || clean_l.contains("imbue your hero power")
        || clean_l.contains("battlecry: imbue")
        || clean_l.contains(". imbue")
        || clean_l.contains(", imbue")
}

pub fn is_deathrattle_imbue_card(info: &CardInfo) -> bool {
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();
    (clean.contains("亡语") && clean.contains("灌注"))
        || (clean_l.contains("deathrattle") && clean_l.contains("imbue"))
}

pub fn is_imbue_hero_power_card(info: &CardInfo) -> bool {
    if !info.card_type.eq_ignore_ascii_case("HERO_POWER") {
        return false;
    }
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();
    info.set.eq_ignore_ascii_case("EMERALD_DREAM")
        || info.card_id.to_uppercase().contains("EDR_")
        || clean.contains("灌注")
        || clean_l.contains("imbue")
}

pub fn is_kindred_card(info: &CardInfo) -> bool {
    if info
        .mechanics
        .iter()
        .any(|m| m.eq_ignore_ascii_case("KINDRED"))
    {
        return true;
    }
    let clean = strip_html(&info.text);
    let clean_l = clean.to_lowercase();
    clean.contains("延系：")
        || clean.contains("延系:")
        || clean_l.contains("kindred:")
}

fn is_cthun_synergy_card(info: &CardInfo) -> bool {
    let name_l = info.name.to_lowercase();
    let text_l = info.text.to_lowercase();
    info.name.contains("克苏恩")
        || name_l.contains("c'thun")
        || info.text.contains("克苏恩")
        || text_l.contains("c'thun")
}

fn cthun_bit_index(bit: u8) -> Option<usize> {
    match bit {
        CTHUN_BIT_WRATH => Some(0),
        CTHUN_BIT_DOMAIN => Some(1),
        CTHUN_BIT_GLARE => Some(2),
        CTHUN_BIT_SERVANTS => Some(3),
        _ => None,
    }
}

fn clean_cthun_effect_text(raw: &str) -> Option<String> {
    let stripped = strip_html(raw)
        .replace("[x]", "")
        .replace('$', "")
        .replace('#', "")
        .replace("\\n", "")
        .replace('\n', "")
        .trim()
        .trim_end_matches('。')
        .trim_end_matches('.')
        .to_string();
    if stripped.is_empty() || stripped.contains('{') || stripped.contains('@') {
        None
    } else {
        Some(stripped)
    }
}

/// Detect which of the 4 abilities of `C'Thun, Eye of the Empire` a card/effect represents.
pub fn detect_cthun_ability_bit(card_id: &str, info: Option<&CardInfo>) -> Option<u8> {
    if let Some(ci) = info {
        let name = ci.name.as_str();
        let name_l = name.to_lowercase();
        let is_cthun = name.contains("克苏恩") || name_l.contains("c'thun");
        if is_cthun {
            if name.contains("愤怒") || name.contains("之怒") || name_l.contains("wrath") {
                return Some(CTHUN_BIT_WRATH);
            }
            if name.contains("领域") || name_l.contains("domain") || name_l.contains("realm") {
                return Some(CTHUN_BIT_DOMAIN);
            }
            if name.contains("凝视") || name_l.contains("glare") || name_l.contains("gaze") {
                return Some(CTHUN_BIT_GLARE);
            }
            if name.contains("仆从") || name_l.contains("servant") {
                return Some(CTHUN_BIT_SERVANTS);
            }
        }
    }
    // Stable IDs also work before the localized card cache has loaded.
    match card_id {
        "BE_013t1" => return Some(CTHUN_BIT_WRATH),
        "BE_013t2" => return Some(CTHUN_BIT_DOMAIN),
        "BE_013t3" | "BE_013t6" => return Some(CTHUN_BIT_GLARE),
        "BE_013t4" => return Some(CTHUN_BIT_SERVANTS),
        _ => {}
    }
    let cid_u = card_id.to_uppercase();
    if cid_u.contains("CTHUN") {
        if cid_u.contains("WRATH") {
            return Some(CTHUN_BIT_WRATH);
        }
        if cid_u.contains("DOMAIN") || cid_u.contains("REALM") {
            return Some(CTHUN_BIT_DOMAIN);
        }
        if cid_u.contains("GLARE") || cid_u.contains("GAZE") {
            return Some(CTHUN_BIT_GLARE);
        }
        if cid_u.contains("SERVANT") {
            return Some(CTHUN_BIT_SERVANTS);
        }
    }
    None
}

fn kindred_tag_zh(tag: &str) -> &'static str {
    match tag {
        "BEAST" => "野兽",
        "ELEMENTAL" => "元素",
        "DRAGON" => "龙",
        "MECH" => "机械",
        "UNDEAD" => "亡灵",
        "PIRATE" => "海盗",
        "MURLOC" => "鱼人",
        "DEMON" => "恶魔",
        "NAGA" => "纳迦",
        "TOTEM" => "图腾",
        "DRAENEI" => "德莱尼",
        "QUILBOAR" => "野猪人",
        "ALL" => "全种族",
        "FIRE" => "火焰",
        "FROST" => "冰霜",
        "ARCANE" => "奥术",
        "NATURE" => "自然",
        "HOLY" => "神圣",
        "SHADOW" => "暗影",
        "FEL" => "邪能",
        _ => "其他",
    }
}

fn is_minion_race_tag(tag: &str) -> bool {
    matches!(
        tag,
        "BEAST"
            | "ELEMENTAL"
            | "DRAGON"
            | "MECH"
            | "UNDEAD"
            | "PIRATE"
            | "MURLOC"
            | "DEMON"
            | "NAGA"
            | "TOTEM"
            | "DRAENEI"
            | "QUILBOAR"
            | "ALL"
    )
}

#[derive(Default)]
struct DeckScanFlags {
    has_cthun: bool,
    has_herald: bool,
    has_deathwing: bool,
    has_imbue: bool,
    has_kindred: bool,
    kindred_target_tags: HashSet<String>,
    has_yshaarj: bool,
}

fn scan_deck_flags(deck: Option<&Deck>, card_db: &CardDb) -> DeckScanFlags {
    let mut flags = DeckScanFlags::default();
    let Some(deck) = deck else {
        return flags;
    };
    for entry in &deck.cards {
        if let Some(info) = card_db.get_by_dbf(entry.dbf_id) {
            if is_cthun_synergy_card(info) {
                flags.has_cthun = true;
            }
            if is_active_herald_card(info)
                || is_deathrattle_herald_card(info)
                || is_herald_payoff_card(info)
            {
                flags.has_herald = true;
            }
            if is_deathwing_card(info) || is_ultraxion_card(info) {
                flags.has_deathwing = true;
            }
            if is_active_imbue_card(info) || is_deathrattle_imbue_card(info) {
                flags.has_imbue = true;
            }
            if is_kindred_card(info) {
                flags.has_kindred = true;
                for r in &info.races {
                    let up = r.to_uppercase();
                    if !up.is_empty() {
                        flags.kindred_target_tags.insert(up);
                    }
                }
                if let Some(school) = info.spell_school.as_deref() {
                    let up = school.to_uppercase();
                    if !up.is_empty() {
                        flags.kindred_target_tags.insert(up);
                    }
                }
            }
            if is_yshaarj_card(info) {
                flags.has_yshaarj = true;
            }
        }
    }
    flags
}

fn format_kindred_tag_list(tags: &HashSet<String>, filter: Option<&HashSet<String>>) -> Vec<String> {
    let has_all_amalgam = tags.contains("ALL");
    let mut matched: Vec<String> = if let Some(targets) = filter {
        if targets.is_empty() {
            tags.iter().cloned().collect()
        } else {
            targets
                .iter()
                .filter(|t| {
                    tags.contains(*t) || (has_all_amalgam && is_minion_race_tag(t.as_str()))
                })
                .cloned()
                .collect()
        }
    } else {
        tags.iter().cloned().collect()
    };
    matched.sort();
    matched
        .into_iter()
        .map(|t| kindred_tag_zh(&t).to_string())
        .collect()
}

pub fn build_mechanic_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
) -> Vec<MechanicCounter> {
    let mut out = Vec::new();
    let flags = scan_deck_flags(ctx.active_deck, card_db);

    // 1. C'Thun Counter (Standard: Eye of the Empire 4 abilities; Classic fallback: +atk/+hp)
    // For opponent, ONLY show once an actual C'Thun ability or buff has been triggered!
    let has_classic_cthun_buff = state.cthun_attack_buff > 0 || state.cthun_health_buff > 0;
    let show_cthun = if ctx.is_local_player {
        state.cthun_ability_mask != 0
            || state.seen_cthun_card
            || flags.has_cthun
            || has_classic_cthun_buff
    } else {
        state.cthun_ability_mask != 0 || has_classic_cthun_buff || state.seen_cthun_card
    };
    if show_cthun {
        if state.cthun_ability_mask != 0 || !has_classic_cthun_buff {
            let done_count = state.cthun_ability_mask.count_ones() as i32;
            let abilities = [
                (
                    0usize,
                    CTHUN_BIT_WRATH,
                    "怒",
                    "克苏恩的愤怒",
                    "造成6点伤害，随机分配到所有敌人身上",
                ),
                (
                    1usize,
                    CTHUN_BIT_DOMAIN,
                    "域",
                    "克苏恩的领域",
                    "随机使两个其他友方随从获得+2/+2",
                ),
                (
                    2usize,
                    CTHUN_BIT_GLARE,
                    "视",
                    "克苏恩的凝视",
                    "吸血。对一个敌方随从造成5点伤害",
                ),
                (
                    3usize,
                    CTHUN_BIT_SERVANTS,
                    "仆",
                    "克苏恩的仆从",
                    "召唤两个2/2并具有嘲讽的狂热者",
                ),
            ];
            let done_shorts: Vec<&str> = abilities
                .iter()
                .filter(|(_, bit, _, _, _)| (state.cthun_ability_mask & bit) != 0)
                .map(|(_, _, short, _, _)| *short)
                .collect();
            let sub_text = if done_count >= 4 {
                Some("四倍就绪".to_string())
            } else if !done_shorts.is_empty() {
                Some(done_shorts.join("·"))
            } else {
                None
            };
            let mut details: Vec<String> = abilities
                .iter()
                .map(|(idx, bit, _, full, fallback_effect)| {
                    let ok = (state.cthun_ability_mask & bit) != 0;
                    let effect = state.cthun_ability_texts[*idx]
                        .as_deref()
                        .unwrap_or(*fallback_effect);
                    format!("{} {}：{}", if ok { "✓" } else { "○" }, full, effect)
                })
                .collect();
            if state.cthun_trigger_count > 0 {
                details.push(format!("本局累计触发：{} 次", state.cthun_trigger_count));
            }
            if done_count >= 4 {
                details.push("已集齐全部 4 项异能，克苏恩本体获得四倍强化".to_string());
            }

            out.push(MechanicCounter {
                id: "cthun".to_string(),
                label: "克苏恩".to_string(),
                value: format!("{}/4", done_count),
                sub_text,
                tone: if done_count >= 4 {
                    "emerald".to_string()
                } else if done_count > 0 {
                    "purple".to_string()
                } else {
                    "neutral".to_string()
                },
                details,
            });
        } else {
            let atk = 6 + state.cthun_attack_buff;
            let hp = 6 + state.cthun_health_buff;
            out.push(MechanicCounter {
                id: "cthun".to_string(),
                label: "克苏恩".to_string(),
                value: format!("{}/{}", atk, hp),
                sub_text: None,
                tone: "purple".to_string(),
                details: vec![
                    format!("克苏恩当前身材：{}/{}", atk, hp),
                    format!(
                        "累计增益：+{}/+{}",
                        state.cthun_attack_buff, state.cthun_health_buff
                    ),
                ],
            });
        }
    }

    // 2. Herald Counter (Cataclysm: 0 -> 2 [Tier 1] -> 4 [Max Tier])
    // For opponent, ONLY show once they have actually played/triggered a Herald card!
    let heralds = state.effective_herald_count();
    let show_herald = if ctx.is_local_player {
        heralds > 0 || state.seen_herald_card || flags.has_herald
    } else {
        heralds > 0 || state.seen_herald_card
    };
    if show_herald {
        let (sub_text, tone, stage_desc) = if heralds >= 4 {
            (
                Some("满阶".to_string()),
                "emerald",
                "已达满阶（4/4）：衍生物满级，灭世者死亡之翼可释放全部 4 项灾变".to_string(),
            )
        } else if heralds >= 2 {
            (
                Some("1阶".to_string()),
                "warning",
                format!(
                    "已达 1 阶升级（{}/4）：灭世者死亡之翼可释放 2 项灾变，再兆示 {} 次满阶",
                    heralds,
                    4 - heralds
                ),
            )
        } else {
            (
                Some(format!("{}/2", heralds)),
                if heralds > 0 { "active" } else { "neutral" },
                format!("未升级（{}/2）：再兆示 {} 次达成 1 阶升级", heralds, 2 - heralds),
            )
        };
        out.push(MechanicCounter {
            id: "herald".to_string(),
            label: "兆示".to_string(),
            value: format!("{}次", heralds),
            sub_text,
            tone: tone.to_string(),
            details: vec![
                format!("本局累计兆示：{} 次", heralds),
                stage_desc,
                format!("此时打出奥卓克希昂可为死亡之翼减 -{} 费", 1 + heralds),
            ],
        });
    }

    // 3. Deathwing Cost Reduction Counter
    // For opponent, ONLY show once an actual Deathwing discount has occurred!
    let dw_discount = state.effective_deathwing_discount();
    let base_cost = if state.deathwing_base_cost > 0 {
        state.deathwing_base_cost
    } else {
        10
    };
    let show_deathwing = if ctx.is_local_player {
        dw_discount > 0 || state.seen_deathwing_synergy || flags.has_deathwing
    } else {
        dw_discount > 0
    };
    if show_deathwing {
        let est_cost = (base_cost - dw_discount).max(0);
        out.push(MechanicCounter {
            id: "deathwing_discount".to_string(),
            label: "死亡之翼".to_string(),
            value: format!("-{}费", dw_discount),
            sub_text: if dw_discount > 0 {
                Some(format!("现{}费", est_cost))
            } else {
                None
            },
            tone: if dw_discount > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("累计减费：-{} 费", dw_discount),
                format!("原 {} 费 → 预计当前 {} 费", base_cost, est_cost),
                format!("当前兆示计数：{} 次", heralds),
            ],
        });
    }

    // 4. Imbue Counter (Into the Emerald Dream)
    // For opponent, ONLY show once they have actually Imbued at least once!
    let imbues = state.effective_imbue_count();
    let show_imbue = if ctx.is_local_player {
        imbues > 0 || state.seen_imbue_card || flags.has_imbue
    } else {
        imbues > 0
    };
    if show_imbue {
        out.push(MechanicCounter {
            id: "imbue".to_string(),
            label: "灌注".to_string(),
            value: format!("{}次", imbues),
            sub_text: None,
            tone: if imbues > 0 {
                "active".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局累计灌注：{} 次", imbues),
                if imbues > 0 {
                    format!("英雄技能当前为第 {} 阶灌注形态", imbues)
                } else {
                    "尚未触发灌注，打出任意灌注牌后自动升级英雄技能".to_string()
                },
            ],
        });
    }

    // 5. Kindred Reminder (The Lost City of Un'Goro)
    if flags.has_kindred || state.seen_kindred_card {
        let filter = if !flags.kindred_target_tags.is_empty() {
            Some(&flags.kindred_target_tags)
        } else {
            None
        };
        let active_now = format_kindred_tag_list(&state.prev_turn_kindred_tags, filter);
        let ready_next = format_kindred_tag_list(&state.curr_turn_kindred_tags, filter);
        let all_prev = format_kindred_tag_list(&state.prev_turn_kindred_tags, None);
        let all_curr = format_kindred_tag_list(&state.curr_turn_kindred_tags, None);

        let mut details = vec![
            format!(
                "本回合可触发延系（上回合打出）：{}",
                if all_prev.is_empty() {
                    "无".to_string()
                } else {
                    all_prev.join("、")
                }
            ),
            format!(
                "下回合将激活延系（本回合打出）：{}",
                if all_curr.is_empty() {
                    "无".to_string()
                } else {
                    all_curr.join("、")
                }
            ),
        ];
        if !flags.kindred_target_tags.is_empty() {
            let targets = format_kindred_tag_list(&flags.kindred_target_tags, None);
            details.push(format!("卡组内延系需求：{}", targets.join("、")));
        }

        let (value, sub_text, tone) = if !active_now.is_empty() {
            let preview = active_now.iter().take(2).cloned().collect::<Vec<_>>().join("·");
            (preview, Some("已激活".to_string()), "emerald")
        } else if !ready_next.is_empty() {
            let next_preview = ready_next.iter().take(2).cloned().collect::<Vec<_>>().join("·");
            ("未激活".to_string(), Some(format!("下回:{}", next_preview)), "neutral")
        } else {
            ("未激活".to_string(), None, "neutral")
        };

        out.push(MechanicCounter {
            id: "kindred".to_string(),
            label: "延系".to_string(),
            value,
            sub_text,
            tone: tone.to_string(),
            details,
        });
    }

    // 6. Y'Shaarj, Titan Bane — Mana spent on minions (30 for Immune; ONLY shown when Y'Shaarj is in player's deck!)
    if ctx.is_local_player && (flags.has_yshaarj || ctx.has_yshaarj_in_live_deck) {
        let spent = state.effective_yshaarj_mana();
        let ready = spent >= YSHAARJ_MANA_TARGET;
        let remaining = (YSHAARJ_MANA_TARGET - spent).max(0);
        out.push(MechanicCounter {
            id: "yshaarj_mana".to_string(),
            label: "亚煞极".to_string(),
            value: format!("{}/{}", spent, YSHAARJ_MANA_TARGET),
            sub_text: if ready {
                Some("免疫就绪".to_string())
            } else {
                Some(format!("差{}", remaining))
            },
            tone: if ready {
                "emerald".to_string()
            } else if spent >= 20 {
                "warning".to_string()
            } else if spent > 0 {
                "purple".to_string()
            } else {
                "neutral".to_string()
            },
            details: vec![
                format!("本局随从已消耗法力：{} / {} 点", spent, YSHAARJ_MANA_TARGET),
                if ready {
                    "已达 30 点门槛，打出亚煞极即可触发 1 回合免疫！".to_string()
                } else {
                    format!("还差 {} 点随从法力消耗触发亚煞极免疫特效", remaining)
                },
                "仅统计实际消耗在随从牌上的法力值（不含生命/护甲支付）".to_string(),
            ],
        });
    }

    // 7. Fatigue Damage Warning (when deck is empty after game setup OR fatigue has already started)
    if ctx.in_game && (ctx.fatigue > 0 || (ctx.deck_remaining == 0 && ctx.turn >= 2)) {
        let next1 = ctx.fatigue + 1;
        let sum2 = next1 + (next1 + 1);
        let sum3 = sum2 + (next1 + 2);
        out.push(MechanicCounter {
            id: "fatigue".to_string(),
            label: "疲劳".to_string(),
            value: format!("下抽-{}", next1),
            sub_text: if ctx.fatigue > 0 {
                Some(format!("已{}次", ctx.fatigue))
            } else {
                Some("牌库空".to_string())
            },
            tone: if next1 >= 4 {
                "rose".to_string()
            } else {
                "warning".to_string()
            },
            details: vec![
                format!("当前剩余牌库：{} 张", ctx.deck_remaining.max(0)),
                format!("下一次抽牌将受到：{} 点疲劳伤害", next1),
                format!("连抽 2 张累计：{} 点 · 连抽 3 张累计：{} 点", sum2, sum3),
            ],
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DeckCardEntry;
    use std::path::PathBuf;

    fn mock_card(
        id: &str,
        name: &str,
        cost: i32,
        card_type: &str,
        text: &str,
        mechanics: &[&str],
    ) -> CardInfo {
        CardInfo {
            dbf_id: 1,
            card_id: id.to_string(),
            name: name.to_string(),
            cost,
            card_class: "NEUTRAL".to_string(),
            rarity: "LEGENDARY".to_string(),
            card_type: card_type.to_string(),
            text: text.to_string(),
            attack: None,
            health: None,
            set: "CATACLYSM".to_string(),
            mechanics: mechanics.iter().map(|s| s.to_string()).collect(),
            collectible: true,
            spell_school: None,
            races: Vec::new(),
            classes: Vec::new(),
            referenced_tags: Vec::new(),
            ..Default::default()
        }
    }

    #[test]
    fn test_standard_cthun_herald_and_deathwing_discount_counters() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let mut st = PlayerMechanicState::default();

        // 1. Herald x2 via regular Herald cards -> reaches Tier 1
        let herald_minion = mock_card(
            "CAT_001",
            "末世特使",
            3,
            "MINION",
            "<b>战吼：</b><b>兆示</b>你的巨型随从。",
            &["BATTLECRY", "HERALD"],
        );
        st.on_card_played(10, "CAT_001", Some(&herald_minion), "MINION", Some(3), false);
        st.on_card_played(11, "CAT_001", Some(&herald_minion), "MINION", Some(3), false);
        assert_eq!(st.effective_herald_count(), 2);

        // 2. Ultraxion played with 2 prior Heralds -> discounts Deathwing by 1 + 2 = 3, and Heralds becomes 3!
        let ultraxion = mock_card(
            "CAT_099",
            "奥卓克希昂",
            6,
            "MINION",
            "<b>战吼：</b><b>兆示</b>你的巨型随从。死亡之翼的法力值消耗减少（1）点<i>（随你的兆示次数提升）</i>。",
            &["BATTLECRY", "HERALD"],
        );
        st.on_card_played(12, "CAT_099", Some(&ultraxion), "MINION", Some(6), false);
        assert_eq!(st.effective_herald_count(), 3);
        assert_eq!(st.effective_deathwing_discount(), 3);

        // 3. One more Herald -> reaches Max Tier (4)
        st.on_card_played(13, "CAT_001", Some(&herald_minion), "MINION", Some(3), false);
        assert_eq!(st.effective_herald_count(), 4);

        // 4. Direct live Deathwing COST observation (e.g. discounted further to 5 mana -> -5)
        st.on_deathwing_cost_observed(10, 5);
        assert_eq!(st.effective_deathwing_discount(), 5);

        // 5. C'Thun, Eye of the Empire: creating all 4 in SETASIDE must NOT count as triggered!
        let cthun_wrath = mock_card("RBE_101", "克苏恩的愤怒", 0, "SPELL", "造成6点伤害", &[]);
        let cthun_domain = mock_card("RBE_102", "克苏恩的领域", 0, "SPELL", "获得+2/+2", &[]);
        let cthun_glare = mock_card("RBE_103", "克苏恩的凝视", 0, "SPELL", "吸血，造成5点伤害", &[]);
        let cthun_servants = mock_card("RBE_104", "克苏恩的仆从", 0, "SPELL", "召唤两个嘲讽", &[]);

        st.on_card_observed("RBE_101", Some(&cthun_wrath));
        st.on_card_observed("RBE_102", Some(&cthun_domain));
        st.on_card_observed("RBE_103", Some(&cthun_glare));
        st.on_card_observed("RBE_104", Some(&cthun_servants));
        assert_eq!(st.cthun_ability_mask, 0);
        assert_eq!(st.cthun_trigger_count, 0);

        st.on_cthun_ability_triggered(Some(20), "RBE_101", Some(&cthun_wrath));
        st.on_cthun_ability_triggered(Some(20), "RBE_101", Some(&cthun_wrath));
        assert_eq!(st.cthun_trigger_count, 1);

        st.on_cthun_ability_triggered(Some(21), "RBE_102", Some(&cthun_domain));
        let base_ctx = CounterContext {
            is_local_player: true,
            in_game: true,
            turn: 8,
            deck_remaining: 15,
            fatigue: 0,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
        };
        let mid_counters = build_mechanic_counters(&st, &base_ctx, &db);
        let cthun_mid = mid_counters.iter().find(|c| c.id == "cthun").unwrap();
        assert_eq!(cthun_mid.value, "2/4");
        assert_eq!(cthun_mid.sub_text.as_deref(), Some("怒·域"));
        // Without Y'Shaarj in deck, yshaarj_mana counter must NOT appear!
        assert!(!mid_counters.iter().any(|c| c.id == "yshaarj_mana"));

        st.on_cthun_ability_triggered(Some(22), "RBE_103", Some(&cthun_glare));
        st.on_cthun_ability_triggered(Some(23), "RBE_104", Some(&cthun_servants));
        assert_eq!(st.cthun_trigger_count, 4);

        let counters = build_mechanic_counters(&st, &base_ctx, &db);
        let cthun = counters.iter().find(|c| c.id == "cthun").unwrap();
        assert_eq!(cthun.value, "4/4");
        assert_eq!(cthun.sub_text.as_deref(), Some("四倍就绪"));
        assert_eq!(cthun.tone, "emerald");

        let herald = counters.iter().find(|c| c.id == "herald").unwrap();
        assert_eq!(herald.value, "4次");
        assert_eq!(herald.sub_text.as_deref(), Some("满阶"));
        assert_eq!(herald.tone, "emerald");

        let dw = counters.iter().find(|c| c.id == "deathwing_discount").unwrap();
        assert_eq!(dw.value, "-5费");
        assert_eq!(dw.sub_text.as_deref(), Some("现5费"));
    }

    #[test]
    fn test_imbue_kindred_fatigue_and_yshaarj_counters() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let mut st = PlayerMechanicState::default();

        // 1. Imbue x2 + Hero Power script data level 3
        let imbue_card = mock_card(
            "EDR_010",
            "梦境灌注者",
            2,
            "MINION",
            "<b>战吼：</b><b>灌注</b>你的英雄技能。",
            &["BATTLECRY", "IMBUE"],
        );
        st.on_card_played(1, "EDR_010", Some(&imbue_card), "MINION", Some(2), false);
        st.on_card_played(2, "EDR_010", Some(&imbue_card), "MINION", Some(2), false);
        st.on_imbue_hero_power_script_data(3);
        assert_eq!(st.effective_imbue_count(), 3);

        // 2. Kindred: play a Dragon minion on turn N, rotate to turn N+1 -> Dragon active!
        let mut dragon_kindred = mock_card(
            "TLC_020",
            "延系巨龙",
            5,
            "MINION",
            "<b>延系：</b>获得+3/+3。",
            &["KINDRED"],
        );
        dragon_kindred.races = vec!["DRAGON".to_string()];
        st.on_card_played(3, "TLC_020", Some(&dragon_kindred), "MINION", Some(4), false); // discounted to 4 mana
        st.on_new_turn();

        // 3. Y'Shaarj mana tracking:
        //    2 + 2 + 4 = 8 mana so far; add a 22-mana total minion spend (e.g. 22 via 2x10 + 2),
        //    AND a health-paid minion (5 cost, paid_with_alt_resource = true) which MUST NOT count!
        let big_minion = mock_card("RBE_200", "泰坦巨像", 10, "MINION", "", &[]);
        st.on_card_played(4, "RBE_200", Some(&big_minion), "MINION", Some(10), false);
        st.on_card_played(5, "RBE_200", Some(&big_minion), "MINION", Some(10), false);
        st.on_card_played(6, "RBE_200", Some(&big_minion), "MINION", Some(5), true); // paid with Health -> 0 mana!
        assert_eq!(st.effective_yshaarj_mana(), 28);

        let fake_deck = Deck {
            id: "d1".to_string(),
            name: "测试".to_string(),
            hero_class: "WARRIOR".to_string(),
            format: 2,
            deck_code: String::new(),
            cards: vec![DeckCardEntry {
                dbf_id: 999999,
                count: 1,
                sideboard_owner: None,
            }],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };

        // 4. With Y'Shaarj in live deck & empty deck (fatigue = 2 -> next draw -3)
        let ctx_with_ys = CounterContext {
            is_local_player: true,
            in_game: true,
            turn: 20,
            deck_remaining: 0,
            fatigue: 2,
            active_deck: Some(&fake_deck),
            has_yshaarj_in_live_deck: true,
        };
        let list = build_mechanic_counters(&st, &ctx_with_ys, &db);

        let imbue = list.iter().find(|c| c.id == "imbue").unwrap();
        assert_eq!(imbue.value, "3次");

        let kindred = list.iter().find(|c| c.id == "kindred").unwrap();
        assert_eq!(kindred.value, "龙");
        assert_eq!(kindred.sub_text.as_deref(), Some("已激活"));
        assert_eq!(kindred.tone, "emerald");

        let ys = list.iter().find(|c| c.id == "yshaarj_mana").unwrap();
        assert_eq!(ys.value, "28/30");
        assert_eq!(ys.sub_text.as_deref(), Some("差2"));

        let fat = list.iter().find(|c| c.id == "fatigue").unwrap();
        assert_eq!(fat.value, "下抽-3");
        assert_eq!(fat.sub_text.as_deref(), Some("已2次"));
        assert_eq!(fat.tone, "warning");

        // Spend 2 more mana on a minion -> reaches 30/30 Immune Ready!
        st.on_card_played(7, "EDR_010", Some(&imbue_card), "MINION", Some(2), false);
        let list2 = build_mechanic_counters(&st, &ctx_with_ys, &db);
        let ys2 = list2.iter().find(|c| c.id == "yshaarj_mana").unwrap();
        assert_eq!(ys2.value, "30/30");
        assert_eq!(ys2.sub_text.as_deref(), Some("免疫就绪"));
        assert_eq!(ys2.tone, "emerald");

        // Opponent view must NEVER display Y'Shaarj counter even if has_yshaarj_in_live_deck were true
        let opp_ctx = CounterContext {
            is_local_player: false,
            in_game: true,
            turn: 20,
            deck_remaining: 0,
            fatigue: 3,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
        };
        let opp_list = build_mechanic_counters(&st, &opp_ctx, &db);
        assert!(!opp_list.iter().any(|c| c.id == "yshaarj_mana"));
        let opp_fat = opp_list.iter().find(|c| c.id == "fatigue").unwrap();
        assert_eq!(opp_fat.value, "下抽-4");
        assert_eq!(opp_fat.tone, "rose");
    }
}
