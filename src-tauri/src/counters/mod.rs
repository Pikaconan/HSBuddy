use crate::card_db::CardDb;
use crate::models::{CardInfo, Deck, MechanicCounter};
use std::collections::{HashMap, HashSet};

mod catalog;
mod deathknight;
mod fabled;
mod generic;
mod legacy;
mod nzoth;
mod raptor;
mod scarab;
#[cfg(test)]
mod tests;

pub use legacy::{
    active_herald_times, detect_cthun_ability_bit, is_active_herald_card, is_active_imbue_card,
    is_deathrattle_herald_card, is_deathrattle_imbue_card, is_deathwing_card,
    is_imbue_hero_power_card, is_kindred_card, is_ultraxion_card, is_yshaarj_card,
};

pub use catalog::{
    counter_definitions, is_known_counter, normalize_disabled_counters, CounterDefinition,
    COUNTER_CATALOG,
};

pub const NZOTH_BASE_COST: i32 = 15;

pub const ULDIR_BIT_BLOOD: u8 = 1 << 0;
pub const ULDIR_BIT_FROST: u8 = 1 << 1;
pub const ULDIR_BIT_UNHOLY: u8 = 1 << 2;

pub const RAFAAM_ULTIMATE_ID: &str = "TIME_005";
pub const RAFAAM_OTHER_IDS: [&str; 9] = [
    "TIME_005T1",
    "TIME_005T2",
    "TIME_005T3",
    "TIME_005T4",
    "TIME_005T5",
    "TIME_005T6",
    "TIME_005T7",
    "TIME_005T8",
    "TIME_005T9",
];

pub const WINDRUNNER_SYLVANAS_ID: &str = "TIME_609";
pub const WINDRUNNER_ALLERIA_ID: &str = "TIME_609T1";
pub const WINDRUNNER_VEREESA_ID: &str = "TIME_609T2";

pub const SPELL_SCHOOLS: [&str; 7] = [
    "FIRE", "FROST", "NATURE", "ARCANE", "HOLY", "SHADOW", "FEL",
];

pub(super) const SEEN_NZOTH: &str = "nzoth";
pub(super) const SEEN_CORPSE: &str = "corpse";
pub(super) const SEEN_ULDIR: &str = "uldir";
pub(super) const SEEN_GHUUN: &str = "ghuun";
pub(super) const SEEN_FRIENDLY_DEAD_GAME: &str = "friendly_dead_game";
pub(super) const SEEN_FRIENDLY_DEAD_TURN: &str = "friendly_dead_turn";
pub(super) const SEEN_DEAD_TURN: &str = "dead_turn";
pub(super) const SEEN_CARDS_PLAYED_TURN: &str = "cards_played_turn";
pub(super) const SEEN_SPELLS_PLAYED_TURN: &str = "spells_played_turn";
pub(super) const SEEN_OVERLOAD: &str = "overload";
pub(super) const SEEN_DISCARD: &str = "discard";
pub(super) const SEEN_FRIENDLY_ATTACKS: &str = "friendly_attacks";
pub(super) const SEEN_HERO_ATTACKS: &str = "hero_attacks";
pub(super) const SEEN_NOT_IN_DECK: &str = "not_in_deck";
pub(super) const SEEN_RAFAAM: &str = "rafaam";
pub(super) const SEEN_WINDRUNNER: &str = "windrunner";
pub(super) const SEEN_LEYLINE: &str = "leyline";
pub(super) const SEEN_THERAZANE: &str = "therazane";
pub(super) const SEEN_TYRANDE: &str = "tyrande";
pub(super) const SEEN_AVIANA: &str = "aviana";
pub(super) const SEEN_YSONDRE: &str = "ysondre";
pub(super) const SEEN_RENFERAL: &str = "renferal";
pub(super) const SEEN_DIVE_QUEST: &str = "dive_quest";
pub(super) const SEEN_GODFREY: &str = "godfrey";
pub(super) const SEEN_SILVER_HAND: &str = "silver_hand";
pub(super) const SEEN_ANIMAL_COMPANION: &str = "animal_companion";
pub(super) const SEEN_BASHANA: &str = "bashana";
pub(super) const SEEN_SPELLWEAVER: &str = "spellweaver";
pub(super) const SEEN_AQIR: &str = "aqir";
pub(super) const SEEN_JADE: &str = "jade";
pub(super) const SEEN_TREANT_DEAD: &str = "treant_dead";
pub(super) const SEEN_FEL_SPELLS: &str = "fel_spells";
pub(super) const SEEN_HERO_POWER: &str = "hero_power_use";
pub(super) const SEEN_HERO_DAMAGE: &str = "hero_damage_instances";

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

    // --- N'Zoth, Dream's End (BE_017) ---
    pub nzoth_deathrattle_summoned: i32,
    pub nzoth_observed_cost: Option<i32>,
    pub nzoth_observed_cost_entity: Option<i32>,
    pub nzoth_base_cost: i32,
    pub seen_nzoth_card: bool,
    nzoth_in_play_counted: HashSet<i32>,

    // --- Death Knight: Corpses / Uldir Quarantine / G'huun ---
    pub corpses_tag: i32,
    pub corpses_tag_seen: bool,
    pub corpses_max_seen: i32,
    pub corpses_saw_decrease: bool,
    pub corpses_spent_tag: Option<i32>,
    pub corpses_spent_fallback: i32,
    /// Display/effective mask (best progress among in-play Uldir instances; 0 when none in play).
    pub uldir_runes_mask: u8,
    /// Per in-play Uldir Quarantine location instance (entity_id -> lit rune mask).
    pub uldir_instances: HashMap<i32, u8>,
    pub ghuun_blood_runes: i32,

    // --- Generic base counters ---
    pub friendly_dead_minions: i32,
    pub friendly_dead_minions_turn: i32,
    pub dead_minions_turn: i32,
    pub cards_played_turn: i32,
    pub spells_played_turn: i32,
    pub spell_schools_played_turn: HashSet<String>,
    pub overload_this_game: i32,
    pub overload_this_game_tag: Option<i32>,
    pub overload_owed_last: i32,
    pub overload_owed_seen: bool,
    pub overload_owed_accumulated: i32,
    pub overload_card_fallback: i32,
    pub cards_discarded: i32,
    pub friendly_attacks: i32,
    pub hero_attacks: i32,
    pub cards_not_in_deck: i32,

    // --- Fabled / Aura counters ---
    pub rafaam_played: HashSet<String>,
    pub windrunner_played: HashSet<String>,
    pub leyline_discount: i32,
    pub leyline_power: i32,
    pub leyline_extra_triggers: i32,
    pub leyline_counted_entities: HashSet<i32>,
    pub leyline_chosen_entities: HashSet<i32>,
    pub therazane_active: bool,
    pub therazane_remaining: HashSet<String>,

    // --- 2025 Raptor Year counters (raptor.rs) ---
    pub tyrande_spells_remaining: i32,
    pub aviana_turns_remaining: i32,
    pub aviana_full_moon: bool,
    pub ysondre_deaths: i32,
    pub renferal_played_count: i32,
    pub dive_quest_active: bool,
    pub dive_progress: i32,
    pub dive_completed: i32,
    pub dive_progress_tag_seen: bool,
    pub dive_murlocs_summoned: i32,

    // --- 2026 Scarab Year counters (scarab.rs) ---
    pub godfrey_active: bool,
    pub godfrey_enchantment_entity: Option<i32>,
    pub godfrey_stored_count_tag: Option<i32>,
    pub godfrey_stored_cards: HashMap<i32, String>,
    pub silver_hand_attack_buff: i32,
    pub silver_hand_health_buff: i32,
    pub animal_companion_extra: i32,
    pub animal_companion_cost_bonus: i32,
    pub bashana_total_carved: i32,
    pub bashana_remaining_mana: i32,
    pub bashana_pending_treants: i32,
    pub bashana_unknown_treants: i32,
    pub spell_damage_dealt_turn: i32,
    pub spellweaver_observed_cost: Option<i32>,
    pub spellweaver_observed_cost_entity: Option<i32>,
    pub combo_cards_played_turn: i32,
    pub aqir_observed_cost: Option<i32>,
    pub aqir_observed_cost_entity: Option<i32>,
    pub cards_played_for_two_mana_game: i32,
    pub jade_observed_cost: Option<i32>,
    pub jade_observed_cost_entity: Option<i32>,
    pub treant_dead: i32,
    pub fel_spells_cast_game: i32,
    pub hero_power_use_count: i32,
    pub hero_power_use_tag: Option<i32>,
    pub hero_power_use_fallback: i32,
    pub enemy_hero_damage_instances_turn: i32,
    pub coyote_observed_cost: Option<i32>,
    pub coyote_observed_cost_entity: Option<i32>,

    /// Category keys of payoff cards that have been observed (visible hand/deck/board/played).
    pub seen_categories: HashSet<String>,
    /// Exact card_ids observed in visible zones / played (uppercase).
    pub seen_card_ids: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NewPlaySnapshot {
    tyrande_spells_remaining: i32,
    aviana_turns_remaining: i32,
    aviana_full_moon: bool,
    renferal_played_count: i32,
    dive_quest_active: bool,
    dive_progress: i32,
    dive_completed: i32,
    dive_progress_tag_seen: bool,
    dive_murlocs_summoned: i32,
    silver_hand_attack_buff: i32,
    silver_hand_health_buff: i32,
    animal_companion_extra: i32,
    animal_companion_cost_bonus: i32,
    bashana_total_carved: i32,
    bashana_remaining_mana: i32,
    bashana_pending_treants: i32,
    bashana_unknown_treants: i32,
    combo_cards_played_turn: i32,
    cards_played_for_two_mana_game: i32,
    fel_spells_cast_game: i32,
    godfrey_active: bool,
    seen_categories: HashSet<String>,
    seen_card_ids: HashSet<String>,
}

pub struct CounterContext<'a> {
    pub is_local_player: bool,
    pub in_game: bool,
    pub turn: i32,
    pub deck_remaining: i32,
    pub fatigue: i32,
    pub active_deck: Option<&'a Deck>,
    pub has_yshaarj_in_live_deck: bool,
    pub player_class: &'a str,
    pub live_cards: &'a [&'a CardInfo],
}

impl PlayerMechanicState {
    pub fn on_new_turn(&mut self) {
        self.prev_turn_kindred_tags = std::mem::take(&mut self.curr_turn_kindred_tags);
    }

    /// Clear every turn-scoped counter. Must be applied to BOTH players on every turn switch.
    pub fn reset_turn_counters(&mut self) {
        self.friendly_dead_minions_turn = 0;
        self.dead_minions_turn = 0;
        self.cards_played_turn = 0;
        self.spells_played_turn = 0;
        self.spell_schools_played_turn.clear();
        self.spell_damage_dealt_turn = 0;
        self.combo_cards_played_turn = 0;
        self.enemy_hero_damage_instances_turn = 0;
        self.spellweaver_observed_cost = None;
        self.spellweaver_observed_cost_entity = None;
        self.aqir_observed_cost = None;
        self.aqir_observed_cost_entity = None;
        self.coyote_observed_cost = None;
        self.coyote_observed_cost_entity = None;
    }

    pub fn snapshot_new_play_fields(&self) -> NewPlaySnapshot {
        NewPlaySnapshot {
            tyrande_spells_remaining: self.tyrande_spells_remaining,
            aviana_turns_remaining: self.aviana_turns_remaining,
            aviana_full_moon: self.aviana_full_moon,
            renferal_played_count: self.renferal_played_count,
            dive_quest_active: self.dive_quest_active,
            dive_progress: self.dive_progress,
            dive_completed: self.dive_completed,
            dive_progress_tag_seen: self.dive_progress_tag_seen,
            dive_murlocs_summoned: self.dive_murlocs_summoned,
            silver_hand_attack_buff: self.silver_hand_attack_buff,
            silver_hand_health_buff: self.silver_hand_health_buff,
            animal_companion_extra: self.animal_companion_extra,
            animal_companion_cost_bonus: self.animal_companion_cost_bonus,
            bashana_total_carved: self.bashana_total_carved,
            bashana_remaining_mana: self.bashana_remaining_mana,
            bashana_pending_treants: self.bashana_pending_treants,
            bashana_unknown_treants: self.bashana_unknown_treants,
            combo_cards_played_turn: self.combo_cards_played_turn,
            cards_played_for_two_mana_game: self.cards_played_for_two_mana_game,
            fel_spells_cast_game: self.fel_spells_cast_game,
            godfrey_active: self.godfrey_active,
            seen_categories: self.seen_categories.clone(),
            seen_card_ids: self.seen_card_ids.clone(),
        }
    }

    pub fn restore_new_play_fields(&mut self, snap: &NewPlaySnapshot) {
        self.tyrande_spells_remaining = snap.tyrande_spells_remaining;
        self.aviana_turns_remaining = snap.aviana_turns_remaining;
        self.aviana_full_moon = snap.aviana_full_moon;
        self.renferal_played_count = snap.renferal_played_count;
        self.dive_quest_active = snap.dive_quest_active;
        self.dive_progress = snap.dive_progress;
        self.dive_completed = snap.dive_completed;
        self.dive_progress_tag_seen = snap.dive_progress_tag_seen;
        self.dive_murlocs_summoned = snap.dive_murlocs_summoned;
        self.silver_hand_attack_buff = snap.silver_hand_attack_buff;
        self.silver_hand_health_buff = snap.silver_hand_health_buff;
        self.animal_companion_extra = snap.animal_companion_extra;
        self.animal_companion_cost_bonus = snap.animal_companion_cost_bonus;
        self.bashana_total_carved = snap.bashana_total_carved;
        self.bashana_remaining_mana = snap.bashana_remaining_mana;
        self.bashana_pending_treants = snap.bashana_pending_treants;
        self.bashana_unknown_treants = snap.bashana_unknown_treants;
        self.combo_cards_played_turn = snap.combo_cards_played_turn;
        self.cards_played_for_two_mana_game = snap.cards_played_for_two_mana_game;
        self.fel_spells_cast_game = snap.fel_spells_cast_game;
        self.godfrey_active = snap.godfrey_active;
        self.seen_categories = snap.seen_categories.clone();
        self.seen_card_ids = snap.seen_card_ids.clone();
    }

    pub(super) fn mark_seen(&mut self, key: &str) {
        self.seen_categories.insert(key.to_string());
    }

    pub(super) fn has_seen(&self, key: &str) -> bool {
        self.seen_categories.contains(key)
    }

    pub(super) fn has_seen_card(&self, id: &str) -> bool {
        self.seen_card_ids.contains(&id.to_uppercase())
    }

    pub(super) fn has_seen_card_prefix(&self, prefix: &str) -> bool {
        let up = prefix.to_uppercase();
        self.seen_card_ids.iter().any(|id| id.starts_with(&up))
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
                return;
            }
            if up == "CTHUN_HEALTH_BUFF" {
                self.cthun_health_buff = v;
                if v > 0 {
                    self.seen_cthun_card = true;
                }
                return;
            }
        }
        self.observe_deathknight_player_tag(&up, value);
        self.observe_generic_player_tag(&up, value);
    }

    /// Observe a card/entity passively (e.g. created in SETASIDE as a choice option or sitting in deck/hand).
    /// NEVER counts C'Thun abilities as triggered — only records that synergy is present.
    /// Observe a card in a hidden choice zone (SETASIDE) for legacy C'Thun ability text only.
    /// Never lights any new payoff/visibility counter.
    pub fn on_card_observed_hidden(&mut self, card_id: &str, info: Option<&CardInfo>) {
        self.observe_legacy_card(card_id, info);
    }

    pub fn on_card_observed(&mut self, card_id: &str, info: Option<&CardInfo>) {
        let observed_id = info
            .map(|ci| ci.card_id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| card_id.to_string());
        if !observed_id.is_empty() {
            self.seen_card_ids.insert(observed_id.to_uppercase());
        }
        self.observe_legacy_card(card_id, info);
        self.observe_nzoth_card(card_id, info);
        self.observe_deathknight_card(card_id, info);
        self.observe_generic_card(card_id, info);
        self.observe_fabled_card(card_id, info);
        self.observe_raptor_card(card_id, info);
        self.observe_scarab_card(card_id, info);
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
        from_initial_deck: bool,
    ) {
        self.on_card_observed(card_id, info);
        self.record_card_played_generic(card_id, info, card_type, from_initial_deck);
        self.record_card_played_nzoth(card_id, info);
        self.record_card_played_deathknight(entity_id, card_id, info);
        self.record_card_played_fabled(entity_id, card_id, info, card_type);
        self.record_card_played_raptor(entity_id, card_id, info, card_type);
        self.record_card_played_scarab(
            entity_id,
            card_id,
            info,
            card_type,
            actual_mana_cost,
            paid_with_alt_resource,
        );
        self.on_card_played_legacy(
            entity_id,
            card_id,
            info,
            card_type,
            actual_mana_cost,
            paid_with_alt_resource,
        );
    }

    /// Called on repeated Battlecry executions (e.g. Double/Triple Battlecry via Brann, Shudderblock,
    /// or repeat-Battlecry triggers) so Ultraxion / Herald / Imbue / Leyline / Therazane count each extra execution.
    pub fn on_battlecry_triggered(&mut self, info: Option<&CardInfo>) {
        self.on_battlecry_triggered_legacy(info);
        self.on_battlecry_triggered_fabled(info);
        self.on_battlecry_triggered_raptor(info);
        self.on_battlecry_triggered_scarab(info);
    }

    /// Called once per own turn start boundary (for lunar-cycle style counters).
    pub fn on_own_turn_started(&mut self) {
        if self.aviana_turns_remaining > 0 {
            self.aviana_turns_remaining -= 1;
            if self.aviana_turns_remaining == 0 {
                self.aviana_full_moon = true;
            }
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

pub fn build_mechanic_counters(
    state: &PlayerMechanicState,
    ctx: &CounterContext<'_>,
    card_db: &CardDb,
) -> Vec<MechanicCounter> {
    let mut out = Vec::new();
    legacy::build_legacy_counters(state, ctx, card_db, &mut out);
    nzoth::build_nzoth_counters(state, ctx, card_db, &mut out);
    deathknight::build_deathknight_counters(state, ctx, card_db, &mut out);
    generic::build_generic_counters(state, ctx, card_db, &mut out);
    fabled::build_fabled_counters(state, ctx, card_db, &mut out);
    raptor::build_raptor_counters(state, ctx, card_db, &mut out);
    scarab::build_scarab_counters(state, ctx, card_db, &mut out);
    out
}

/// Scan both the configured active deck (local player only) and live observed cards
/// (deck/hand/play) into a single card-info iterator for payoff detection.
pub(super) fn scan_payoff_infos<'a>(
    _state: &PlayerMechanicState,
    ctx: &CounterContext<'a>,
    card_db: &'a CardDb,
    mut on_info: impl FnMut(&CardInfo),
) {
    if let Some(deck) = ctx.active_deck {
        for entry in &deck.cards {
            if let Some(info) = card_db.get_by_dbf(entry.dbf_id) {
                on_info(info);
            }
        }
    }
    for info in ctx.live_cards {
        on_info(info);
    }
    // Seen categories are merged directly by callers via `state.has_seen(...)`.
}

pub(super) fn is_cosmetic_or_hero(info: &CardInfo) -> bool {
    matches!(
        info.card_type.to_uppercase().as_str(),
        "HERO" | "HERO_POWER" | "ENCHANTMENT"
    ) || info.set.eq_ignore_ascii_case("HERO_SKINS")
}

pub fn is_nzoth_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "BE_017"
        || id.starts_with("BE_017T")
        || (!is_cosmetic_or_hero(info) && info.name.contains("恩佐斯，梦境之末"))
}

/// Only the actual N'Zoth, Dream's End card (never BE_017t* tokens) may calibrate cost.
pub fn is_nzoth_base_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "BE_017" || (!is_cosmetic_or_hero(info) && info.name == "恩佐斯，梦境之末")
}

pub fn is_uldir_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "BE_780" || (!is_cosmetic_or_hero(info) && info.name.contains("奥迪尔隔离区"))
}

pub fn is_ghuun_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "BE_287" || (!is_cosmetic_or_hero(info) && info.name == "戈霍恩")
}

pub fn is_therazane_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "BE_337" || (!is_cosmetic_or_hero(info) && info.name.contains("地母塞拉赞恩"))
}

pub fn is_rafaam_minion_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == RAFAAM_ULTIMATE_ID || RAFAAM_OTHER_IDS.iter().any(|x| *x == id)
}

pub fn is_rafaam_system_card(info: &CardInfo) -> bool {
    // TIME_031 (draw 3 different-cost cards) is NOT part of the 10-Rafaam system
    // and must not light the counter on its own.
    is_rafaam_minion_card(info)
}

pub fn is_windrunner_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == WINDRUNNER_SYLVANAS_ID
        || id == WINDRUNNER_ALLERIA_ID
        || id == WINDRUNNER_VEREESA_ID
}

pub fn is_leyline_core_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    matches!(
        id.as_str(),
        "MEND_500" | "MEND_501" | "MEND_502" | "MEND_503" | "MEND_504" | "MEND_505" | "MEND_506"
    )
}

pub fn is_leyline_upgrade_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    matches!(id.as_str(), "MEND_505T" | "MEND_505T2" | "MEND_505T3")
}

pub fn is_leyline_any_card(info: &CardInfo) -> bool {
    is_leyline_core_card(info) || is_leyline_upgrade_card(info)
}

pub fn is_corpse_card(info: &CardInfo) -> bool {
    if is_cosmetic_or_hero(info) {
        return false;
    }
    let text = &info.text;
    text.contains("残骸") || text.to_lowercase().contains("corpse")
}

pub fn spell_school_zh(school: &str) -> &'static str {
    match school {
        "FIRE" => "火焰",
        "FROST" => "冰霜",
        "NATURE" => "自然",
        "ARCANE" => "奥术",
        "HOLY" => "神圣",
        "SHADOW" => "暗影",
        "FEL" => "邪能",
        _ => "其他",
    }
}

pub fn spell_school_short_zh(school: &str) -> &'static str {
    match school {
        "FIRE" => "火",
        "FROST" => "冰",
        "NATURE" => "自",
        "ARCANE" => "奥",
        "HOLY" => "神",
        "SHADOW" => "暗",
        "FEL" => "邪",
        _ => "?",
    }
}

pub fn is_tyrande_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "EDR_464" || (!is_cosmetic_or_hero(info) && info.name == "泰兰德")
}

pub fn is_aviana_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "EDR_895"
        || (!is_cosmetic_or_hero(info) && info.name.contains("艾维娜，艾露恩钦选者"))
}

pub fn is_aviana_full_moon_card(info: &CardInfo) -> bool {
    info.card_id.eq_ignore_ascii_case("EDR_895e")
}

pub fn is_ysondre_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "EDR_465" || (!is_cosmetic_or_hero(info) && info.name == "伊森德雷")
}

pub fn is_renferal_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "EDR_526" || (!is_cosmetic_or_hero(info) && info.name.contains("雷弗拉尔"))
}

pub fn is_dive_quest_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "TLC_426" || (!is_cosmetic_or_hero(info) && info.name.contains("潜入葛拉卡"))
}

pub fn is_godfrey_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "JAIL_509" || (!is_cosmetic_or_hero(info) && info.name.contains("背叛者高弗雷"))
}

pub fn is_godfrey_enchant_card(info: &CardInfo) -> bool {
    info.card_id.eq_ignore_ascii_case("JAIL_509e")
}

pub fn is_silver_hand_aura_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    matches!(id.as_str(), "MEND_800" | "MEND_801" | "MEND_803")
}

pub fn is_talya_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "MEND_304" || (!is_cosmetic_or_hero(info) && info.name.contains("塔雅"))
}

pub fn is_animal_companion_aura_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    matches!(id.as_str(), "MEND_304" | "MEND_300" | "MEND_303" | "MEND_307")
        || (!is_cosmetic_or_hero(info)
            && (info.name.contains("塔雅")
                || info.name.contains("驯服宠物")
                || info.name.contains("迁徙的雷象")
                || info.name.contains("自由漫步")))
}

pub fn is_bashana_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "MEND_046" || (!is_cosmetic_or_hero(info) && info.name.contains("巴珊娜"))
}

pub fn is_bashana_treant_card(info: &CardInfo) -> bool {
    info.card_id.eq_ignore_ascii_case("MEND_046t")
}

pub fn is_spellweaver_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "CATA_452" || (!is_cosmetic_or_hero(info) && info.name.contains("织法者的光辉"))
}

pub fn is_aqir_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "BE_721" || (!is_cosmetic_or_hero(info) && info.name == "亚基巨怪")
}

pub fn is_jade_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "JAIL_474" || (!is_cosmetic_or_hero(info) && info.name.contains("青玉守卫"))
}

pub fn is_splintered_reality_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "END_009" || (!is_cosmetic_or_hero(info) && info.name.contains("破碎现实"))
}

pub fn is_treant_card(info: &CardInfo) -> bool {
    if is_cosmetic_or_hero(info) || !info.card_type.eq_ignore_ascii_case("MINION") {
        return false;
    }
    let id = info.card_id.to_uppercase();
    matches!(
        id.as_str(),
        "CATA_134T3" | "EDR_271T" | "END_009T" | "MEND_046T" | "TLC_230T"
    ) || info.name.contains("树人")
        || info.name.to_lowercase().contains("treant")
}

pub fn is_fel_fisher_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "CATA_529" || (!is_cosmetic_or_hero(info) && info.name.contains("贪婪的邪能钓鱼者"))
}

pub fn is_glowroot_lure_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "EDR_477" || (!is_cosmetic_or_hero(info) && info.name.contains("明根捕食花"))
}

pub fn is_devious_coyote_card(info: &CardInfo) -> bool {
    let id = info.card_id.to_uppercase();
    id == "TIME_047" || (!is_cosmetic_or_hero(info) && info.name.contains("狡诈的郊狼"))
}
