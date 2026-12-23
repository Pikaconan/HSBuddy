use crate::card_db::CardDb;
use crate::counters::{
    detect_cthun_ability_bit, is_deathwing_card, is_imbue_hero_power_card,
    is_yshaarj_card, PlayerMechanicState,
};
use crate::models::{hero_card_id_to_class, Deck, MatchRecord};
use crate::parser::PowerEvent;
use crate::secret_engine::SecretEngine;
use std::collections::{HashMap, HashSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

mod board;
mod decks;
mod rewind;
mod snapshot;

const CTHUN_SKILLS: [(&str, &str); 4] = [
    ("ACTIVATABLE_MINION_ABILITY_USED_1", "BE_013t1"),
    ("ACTIVATABLE_MINION_ABILITY_USED_2", "BE_013t2"),
    ("ACTIVATABLE_MINION_ABILITY_USED_3", "BE_013t3"),
    ("ACTIVATABLE_MINION_ABILITY_USED_4", "BE_013t4"),
];

#[derive(Debug, Clone, Default)]
struct Entity {
    id: i32,
    card_id: String,
    original_card_id: String,
    remembered_card_id: String,
    controller: i32,
    initial_controller: i32,
    zone: String,
    zone_position: i32,
    card_type: String,
    creator_id: Option<i32>,
    displayed_creator_id: Option<i32>,
    creator_dbf_id: Option<u32>,
    turn_entered_hand: i32,
    turn_entered_play: i32,
    is_mulligan_kept: bool,
    initial_in_deck: bool,
    transformed: bool,
    origin_kind: String,
    sog_revealed_card_id: Option<String>,
    hide_from_opponent_hand: bool,
    tags: HashMap<String, String>,
}

impl Entity {
    fn has_any_creator(&self) -> bool {
        self.creator_id.is_some()
            || self.displayed_creator_id.is_some()
            || self.creator_dbf_id.is_some()
            || self
                .tags
                .get("COPIED_FROM_ENTITY_ID")
                .and_then(|v| v.parse::<i32>().ok())
                .map(|id| id > 0)
                .unwrap_or(false)
    }

    fn effective_initial_controller(&self) -> i32 {
        if self.initial_controller > 0 {
            self.initial_controller
        } else {
            self.controller
        }
    }

    fn base_deck_card_id(&self) -> Option<&str> {
        if !self.original_card_id.is_empty() {
            Some(self.original_card_id.as_str())
        } else if !self.transformed && !self.card_id.is_empty() {
            Some(self.card_id.as_str())
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
struct BaseEntityOrigin {
    original_card_id: String,
    initial_controller: i32,
    initial_in_deck: bool,
    transformed: bool,
    was_drawn: bool,
}

#[derive(Debug, Clone, Default)]
struct DeckOrderState {
    known_top: Vec<i32>,    // index 0 is very top of deck
    known_bottom: Vec<i32>, // index 0 is very bottom of deck
    /// Card IDs known to be on the bottom of deck when Discover-from-deck choices use
    /// temporary `SETASIDE` proxy entities without linking to hidden `DECK` entity IDs
    /// (e.g. Waveshaping / `TIME_701`). Cleared on `SHUFFLE_DECK` and clamped by remaining deck copies.
    known_bottom_cards: Vec<String>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
struct PendingChoice {
    choice_id: i32,
    player_id: i32,
    choice_type: String,
    source_entity_id: Option<i32>,
    source_card_id: String,
    options: Vec<(usize, i32, String)>,
    is_dredge: bool,
    is_put_others_on_bottom: bool,
    bottom_recorded: bool,
}

#[derive(Debug, Clone, Default)]
struct PlayerGraveyardLog {
    dead_minions: Vec<(i32, String)>,
    cast_spells: Vec<(i32, String)>,
    discarded_cards: Vec<(i32, String)>,
    burned_cards: Vec<(i32, String)>,
    entry_seq: HashMap<i32, u32>,
    recorded_keys: HashSet<(i32, u32)>,
}

#[derive(Debug, Clone)]
struct BlockFrame {
    block_type: String,
    entity_id: Option<i32>,
    target_id: Option<i32>,
    effect_card_id: String,
    secret_triggered: bool,
    opp_hero_damaged_non_lethal: bool,
    cthun_triggered_mask: u8,
}

pub struct GameState {
    pub in_game: bool,
    pub scene: String,
    pub phase: String, // "IDLE" | "MULLIGAN" | "PLAYING"
    pub game_format: String,
    raw_game_type: Option<String>,
    raw_format_type: Option<String>,
    pub turn: i32,
    pub current_player_id: i32,
    pub local_player_id: i32,
    pub local_player_detected: bool,
    pub game_entity_id: i32,
    pub player_entity_ids: HashMap<i32, i32>, // player_id -> entity_id
    pub hero_entity_ids: HashMap<i32, i32>,   // player_id -> current hero_entity_id
    /// Initial opening hero entity per player. Recorded only from the first
    /// HERO_ENTITY assignment and never overwritten by hero-card transforms.
    pub opening_hero_entity_ids: HashMap<i32, i32>,
    pub player_names: HashMap<i32, String>,
    pub player_classes: HashMap<i32, String>,
    player_class_locked: HashMap<i32, bool>,
    pub player_fatigue: HashMap<i32, i32>,
    pub player_timeouts: HashMap<i32, i32>,   // player_id -> seconds from tag=TIMEOUT
    pub first_player_id: Option<i32>,
    pub went_first: bool,
    pub started_at: Option<Instant>,
    pub turn_started_at: Option<Instant>,
    last_log_tod_secs: Option<f64>,
    log_clock_secs: Option<f64>,
    last_log_wall: Option<Instant>,
    match_started_log_secs: Option<f64>,
    turn_started_log_secs: Option<f64>,
    pub active_deck: Option<Deck>,
    pub suggested_deck: Option<(String, String)>,
    pub last_event: String,

    entities: HashMap<i32, Entity>,
    current_entity_id: Option<i32>,
    block_stack: Vec<BlockFrame>,
    before_play: Option<Box<rewind::BeforePlay>>,
    reset_dump: Option<rewind::ResetDump>,
    drawn_from_base_entities: HashSet<i32>,
    pre_reconnect_origins: HashMap<i32, BaseEntityOrigin>,
    reconnected_match: bool,
    reconnect_snapshot_complete: bool,
    pub left_match_for_lobby: bool,
    log_session_id: Option<String>,
    current_create_game_ts: Option<String>,
    recorded_match_keys: HashSet<String>,
    player_played_entities: HashSet<i32>,
    opponent_played_entities: HashSet<i32>,
    battlecry_played_entities: HashSet<i32>,
    battlecry_power_counts: HashMap<i32, i32>,
    deck_orders: HashMap<i32, DeckOrderState>,
    pending_choice: Option<PendingChoice>,
    resolving_choice: Option<PendingChoice>,
    recent_chosen_cthun: Option<(i32, u8)>,
    graveyards: HashMap<i32, PlayerGraveyardLog>,
    mechanic_states: HashMap<i32, PlayerMechanicState>,
    sog_triggers: Vec<(i32, Option<i32>, String)>,
    player_playstates: HashMap<i32, String>,
    player_mulligan_states: HashMap<i32, String>,
    mulligan_choice_ids: HashMap<i32, i32>,
    known_local_player_name: Option<String>,
    pub match_recorded: bool,
    pub secret_engine: SecretEngine,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            in_game: false,
            scene: "UNKNOWN".to_string(),
            phase: "IDLE".to_string(),
            game_format: "STANDARD".to_string(),
            raw_game_type: None,
            raw_format_type: None,
            turn: 0,
            current_player_id: 1,
            local_player_id: 1,
            local_player_detected: false,
            game_entity_id: 1,
            player_entity_ids: HashMap::new(),
            hero_entity_ids: HashMap::new(),
            opening_hero_entity_ids: HashMap::new(),
            player_names: HashMap::new(),
            player_classes: HashMap::new(),
            player_class_locked: HashMap::new(),
            player_fatigue: HashMap::new(),
            player_timeouts: HashMap::new(),
            first_player_id: None,
            went_first: true,
            started_at: None,
            turn_started_at: None,
            last_log_tod_secs: None,
            log_clock_secs: None,
            last_log_wall: None,
            match_started_log_secs: None,
            turn_started_log_secs: None,
            active_deck: None,
            suggested_deck: None,
            last_event: "等待对局开始...".to_string(),
            entities: HashMap::new(),
            current_entity_id: None,
            block_stack: Vec::new(),
            before_play: None,
            reset_dump: None,
            drawn_from_base_entities: HashSet::new(),
            pre_reconnect_origins: HashMap::new(),
            reconnected_match: false,
            reconnect_snapshot_complete: true,
            left_match_for_lobby: false,
            log_session_id: None,
            current_create_game_ts: None,
            recorded_match_keys: HashSet::new(),
            player_played_entities: HashSet::new(),
            opponent_played_entities: HashSet::new(),
            battlecry_played_entities: HashSet::new(),
            battlecry_power_counts: HashMap::new(),
            deck_orders: HashMap::new(),
            pending_choice: None,
            resolving_choice: None,
            recent_chosen_cthun: None,
            graveyards: HashMap::new(),
            mechanic_states: HashMap::new(),
            sog_triggers: Vec::new(),
            player_playstates: HashMap::new(),
            player_mulligan_states: HashMap::new(),
            mulligan_choice_ids: HashMap::new(),
            known_local_player_name: None,
            match_recorded: false,
            secret_engine: SecretEngine::default(),
        }
    }
}

impl GameState {
    /// C2: Advance monotonic log clock from `Power.log` `HH:MM:SS.fff` timestamps,
    /// handling midnight rollover cleanly so mid-game catch-up recovers true match & turn duration.
    pub fn observe_log_timestamp(&mut self, tod_secs: f64) {
        if !tod_secs.is_finite() || !(0.0..86_400.0).contains(&tod_secs) {
            return;
        }
        let next_clock = match (self.last_log_tod_secs, self.log_clock_secs) {
            (Some(prev_tod), Some(prev_clock)) => {
                let mut delta = tod_secs - prev_tod;
                if delta < -3600.0 {
                    // Crossed midnight (e.g. 23:59:50 -> 00:00:10)
                    delta += 86_400.0;
                }
                if (0.0..=86_400.0).contains(&delta) {
                    prev_clock + delta
                } else {
                    prev_clock
                }
            }
            _ => tod_secs,
        };
        self.last_log_tod_secs = Some(tod_secs);
        self.log_clock_secs = Some(next_clock);
        self.last_log_wall = Some(Instant::now());
    }

    pub fn set_active_deck(&mut self, deck: Option<Deck>) {
        self.active_deck = deck;
        self.suggested_deck = None;
    }

    fn refresh_went_first(&mut self) {
        if let Some(fpid) = self.first_player_id {
            self.went_first = fpid == self.local_player_id;
        }
    }

    /// Lock a player's class from their opening HERO entity so cross-class generated/discovered cards
    /// (and later hero-card transforms) never overwrite the starting class during the match.
    fn lock_player_class_from_hero(&mut self, player_id: i32, class: String) {
        if player_id <= 0 || class.is_empty() || class.eq_ignore_ascii_case("NEUTRAL") {
            return;
        }
        if self.player_class_locked.get(&player_id).copied().unwrap_or(false) {
            return;
        }
        self.player_classes.insert(player_id, class.to_uppercase());
        self.player_class_locked.insert(player_id, true);
    }

    /// Best-effort fallback when reconnecting mid-game before the opening HERO entity is seen.
    /// Does not lock so the authoritative HERO entity can still override and lock once observed.
    fn infer_player_class_fallback(&mut self, player_id: i32, class: String) {
        if player_id <= 0 || class.is_empty() || class.eq_ignore_ascii_case("NEUTRAL") {
            return;
        }
        if self.player_class_locked.get(&player_id).copied().unwrap_or(false)
            || self.player_classes.contains_key(&player_id)
        {
            return;
        }
        self.player_classes.insert(player_id, class.to_uppercase());
    }

    pub fn set_log_session_id(&mut self, session_id: Option<String>) {
        self.log_session_id = session_id;
    }

    pub fn note_power_log_reset(&mut self) {
        // File truncation/rewrite detected by PowerLogTailer.
        // Keep `recorded_match_keys` intact so replayed completed matches are never emitted twice.
        self.current_entity_id = None;
        self.block_stack.clear();
        self.before_play = None;
        self.reset_dump = None;
    }

    fn is_transient_reconnect_scene(scene: &str) -> bool {
        matches!(
            scene,
            "GAMEPLAY" | "LOGIN" | "RESET" | "STARTUP" | "INVALID" | "UNKNOWN"
        )
    }

    pub fn set_scene(&mut self, scene: String) {
        self.apply_scene_transition(None, scene);
    }

    pub fn apply_scene_transition(&mut self, prev_scene: Option<&str>, curr_scene: String) {
        // If Hearthstone explicitly reports transitioning FROM a non-gameplay lobby menu
        // (e.g. prevMode=HUB currMode=GAMEPLAY), preserve the match-exit boundary even if
        // an intermediate HUB event was in the same poll batch.
        if let Some(prev) = prev_scene {
            if !Self::is_transient_reconnect_scene(prev)
                && (self.in_game || self.started_at.is_some())
            {
                self.left_match_for_lobby = true;
            }
        }
        self.scene = curr_scene.clone();
        // Do NOT wipe in_game on transient reconnect scenes (LOGIN / RESET / STARTUP / INVALID);
        // only confirmed non-gameplay UI menus clear in_game and close any unfinished match boundary.
        if !Self::is_transient_reconnect_scene(&curr_scene) {
            if self.in_game || self.started_at.is_some() {
                self.left_match_for_lobby = true;
            }
            if self.in_game {
                self.in_game = false;
                self.phase = "IDLE".to_string();
            }
        }
    }

    fn recompute_game_format(&mut self) {
        if let Some(ref gt) = self.raw_game_type {
            match gt.as_str() {
                "GT_CASUAL" => {
                    self.game_format = "CASUAL".to_string();
                    return;
                }
                "GT_ARENA" => {
                    self.game_format = "ARENA".to_string();
                    return;
                }
                "GT_VS_FRIEND" => {
                    self.game_format = "FRIENDLY".to_string();
                    return;
                }
                "GT_VS_AI" => {
                    self.game_format = "PRACTICE".to_string();
                    return;
                }
                "GT_BATTLEGROUNDS" => {
                    self.game_format = "BATTLEGROUNDS".to_string();
                    return;
                }
                "GT_TUTORIAL" => {
                    self.game_format = "TUTORIAL".to_string();
                    return;
                }
                "GT_UNKNOWN" => {
                    self.game_format = "UNKNOWN".to_string();
                    return;
                }
                s if s.contains("BRAWL") => {
                    self.game_format = "BRAWL".to_string();
                    return;
                }
                "GT_RANKED" | "GT_UNRANKED" => {}
                _ => {
                    // Unknown/unsupported game types must never masquerade as Standard.
                    self.game_format = "UNKNOWN".to_string();
                    return;
                }
            }
        }
        if let Some(ref ft) = self.raw_format_type {
            match ft.as_str() {
                "FT_WILD" => {
                    self.game_format = "WILD".to_string();
                    return;
                }
                "FT_STANDARD" => {
                    self.game_format = "STANDARD".to_string();
                    return;
                }
                "FT_TWIST" => {
                    self.game_format = "TWIST".to_string();
                    return;
                }
                "FT_CLASSIC" => {
                    self.game_format = "CLASSIC".to_string();
                    return;
                }
                "FT_UNKNOWN" => {
                    self.game_format = "UNKNOWN".to_string();
                    return;
                }
                _ => {
                    self.game_format = "UNKNOWN".to_string();
                    return;
                }
            }
        }
        if let Some(ref deck) = self.active_deck {
            self.game_format = match deck.format {
                1 => "WILD".to_string(),
                _ => "STANDARD".to_string(),
            };
        } else {
            self.game_format = "STANDARD".to_string();
        }
    }

    /// Independent applicability check for HearthPilot (and any Standard-only
    /// analysis). Non-constructed modes (Battlegrounds/Arena/Brawl/Vs-AI) and
    /// `FT_UNKNOWN` must never be treated as Standard.
    pub fn is_standard_constructed(&self) -> bool {
        if let Some(ref gt) = self.raw_game_type {
            match gt.as_str() {
                "GT_RANKED" | "GT_UNRANKED" => {}
                _ => return false,
            }
        }
        if let Some(ref ft) = self.raw_format_type {
            return ft == "FT_STANDARD";
        }
        self.game_format.eq_ignore_ascii_case("STANDARD")
    }

    /// Authoritative card-pool format check: Casual mode sets `game_format = "CASUAL"`,
    /// so we MUST inspect `raw_format_type` first (FT_STANDARD vs FT_WILD/FT_TWIST),
    /// then fall back to `active_deck.format == 2`, then `game_format == "STANDARD"`.
    pub fn is_standard_card_pool(&self) -> bool {
        if let Some(ref gt) = self.raw_game_type {
            match gt.as_str() {
                "GT_RANKED" | "GT_UNRANKED" | "GT_CASUAL" | "GT_VS_FRIEND" => {}
                _ => return false,
            }
        }
        if let Some(ref ft) = self.raw_format_type {
            return ft == "FT_STANDARD";
        }
        if let Some(ref deck) = self.active_deck {
            return deck.format == 2;
        }
        self.game_format == "STANDARD"
    }

    pub fn reset_for_new_game(&mut self) {
        self.reset_for_new_game_with_ts(None);
    }

    fn reset_for_new_game_with_ts(&mut self, create_game_ts: Option<String>) {
        // Only treat CREATE_GAME as an in-game disconnect/reconnect when the previous match
        // neither recorded a result NOR returned to a non-gameplay lobby scene (HUB/TOURNAMENT/etc.).
        let is_reconnect =
            !self.match_recorded && !self.left_match_for_lobby && self.started_at.is_some();
        self.left_match_for_lobby = false;
        let prev_started_at = if is_reconnect { self.started_at } else { None };
        let prev_started_log = if is_reconnect {
            self.match_started_log_secs
        } else {
            None
        };
        let prev_create_game_ts = if is_reconnect {
            self.current_create_game_ts.clone()
        } else {
            None
        };
        let prev_names = if is_reconnect {
            self.player_names.clone()
        } else {
            HashMap::new()
        };
        let prev_classes = if is_reconnect {
            self.player_classes.clone()
        } else {
            HashMap::new()
        };
        let prev_class_locked = if is_reconnect {
            self.player_class_locked.clone()
        } else {
            HashMap::new()
        };
        let prev_opening_heroes = if is_reconnect {
            self.opening_hero_entity_ids.clone()
        } else {
            HashMap::new()
        };
        let prev_local_pid = if is_reconnect && self.local_player_detected {
            Some(self.local_player_id)
        } else {
            None
        };
        let prev_first_player_id = if is_reconnect {
            self.first_player_id
        } else {
            None
        };
        let prev_went_first = if is_reconnect { self.went_first } else { true };
        let prev_game_type = if is_reconnect {
            self.raw_game_type.clone()
        } else {
            None
        };
        let prev_format_type = if is_reconnect {
            self.raw_format_type.clone()
        } else {
            None
        };
        let mut prev_origins: HashMap<i32, BaseEntityOrigin> = if is_reconnect {
            self.pre_reconnect_origins.clone()
        } else {
            HashMap::new()
        };
        if is_reconnect {
            for (&eid, ent) in &self.entities {
                if ent.initial_in_deck && !ent.has_any_creator() {
                    let was_drawn = self.drawn_from_base_entities.contains(&eid)
                        || ent.zone != "DECK"
                        || ent.controller != ent.effective_initial_controller();
                    prev_origins.insert(
                        eid,
                        BaseEntityOrigin {
                            original_card_id: ent
                                .base_deck_card_id()
                                .unwrap_or_default()
                                .to_string(),
                            initial_controller: ent.effective_initial_controller(),
                            initial_in_deck: true,
                            transformed: ent.transformed,
                            was_drawn,
                        },
                    );
                }
            }
        }

        self.in_game = true;
        self.scene = "GAMEPLAY".to_string();
        self.phase = if is_reconnect {
            "PLAYING".to_string()
        } else {
            "MULLIGAN".to_string()
        };
        self.raw_game_type = prev_game_type;
        self.raw_format_type = prev_format_type;
        self.recompute_game_format();
        self.turn = 0;
        self.current_player_id = 1;
        self.local_player_id = prev_local_pid.unwrap_or(1);
        self.local_player_detected = prev_local_pid.is_some();
        self.game_entity_id = 1;
        self.player_entity_ids.clear();
        self.hero_entity_ids.clear();
        self.opening_hero_entity_ids = prev_opening_heroes;
        self.player_names = prev_names;
        self.player_classes = prev_classes;
        self.player_class_locked = prev_class_locked;
        self.player_fatigue.clear();
        self.player_timeouts.clear();
        self.player_playstates.clear();
        self.player_mulligan_states.clear();
        self.mulligan_choice_ids.clear();
        self.first_player_id = prev_first_player_id;
        self.went_first = prev_went_first;
        self.refresh_went_first();
        self.started_at = prev_started_at.or_else(|| Some(Instant::now()));
        self.turn_started_at = Some(Instant::now());
        self.match_started_log_secs = prev_started_log.or(self.log_clock_secs);
        self.turn_started_log_secs = self.log_clock_secs;
        self.suggested_deck = None;
        self.entities.clear();
        self.current_entity_id = None;
        self.block_stack.clear();
        self.before_play = None;
        self.reset_dump = None;
        self.drawn_from_base_entities.clear();
        self.pre_reconnect_origins = prev_origins;
        self.reconnected_match = is_reconnect;
        self.reconnect_snapshot_complete = !is_reconnect;
        self.current_create_game_ts = prev_create_game_ts.or(create_game_ts);
        self.player_played_entities.clear();
        self.opponent_played_entities.clear();
        self.battlecry_played_entities.clear();
        self.battlecry_power_counts.clear();
        self.deck_orders.clear();
        self.pending_choice = None;
        self.resolving_choice = None;
        self.recent_chosen_cthun = None;
        self.graveyards.clear();
        self.mechanic_states.clear();
        self.sog_triggers.clear();
        self.match_recorded = false;
        self.secret_engine.reset();
        self.last_event = if is_reconnect {
            "断线重连，已恢复对局追踪".to_string()
        } else {
            "新对局已开始".to_string()
        };
    }

    /// Process a single parsed PowerEvent. Returns `Some(MatchRecord)` if the game just ended.
    pub fn apply_event(
        &mut self,
        event: PowerEvent,
        card_db: &CardDb,
        saved_decks: &[Deck],
    ) -> Option<MatchRecord> {
        if self.read_reset(&event) {
            return None;
        }
        match event {
            PowerEvent::ResetGame => self.begin_reset(),
            PowerEvent::CreateGame { log_timestamp } => {
                self.reset_for_new_game_with_ts(log_timestamp);
            }
            PowerEvent::GameEntity { entity_id } => {
                self.game_entity_id = entity_id;
                self.current_entity_id = Some(entity_id);
                self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
            }
            PowerEvent::PlayerEntity {
                entity_id,
                player_id,
            } => {
                self.player_entity_ids.insert(player_id, entity_id);
                self.current_entity_id = Some(entity_id);
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    controller: player_id,
                    ..Default::default()
                });
                ent.controller = player_id;
            }
            PowerEvent::PlayerNameMapping { player_id, name } => {
                // If one player is UNKNOWN HUMAN PLAYER, the other with a real BattleTag is the local player
                // (works regardless of whether UNKNOWN HUMAN PLAYER arrives first or second).
                let is_unknown = name.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER");
                self.player_names.insert(player_id, name.clone());
                let other_pid = if player_id == 1 { 2 } else { 1 };
                if !is_unknown
                    && self
                        .known_local_player_name
                        .as_deref()
                        .map(|known| known == name)
                        .unwrap_or(false)
                {
                    self.local_player_id = player_id;
                    self.local_player_detected = true;
                } else if !self.local_player_detected && !is_unknown {
                    if self
                        .player_names
                        .get(&other_pid)
                        .map(|n| n.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER"))
                        .unwrap_or(false)
                    {
                        self.local_player_id = player_id;
                        self.local_player_detected = true;
                        self.known_local_player_name = Some(name);
                    }
                } else if !self.local_player_detected && is_unknown {
                    if let Some(other_name) = self.player_names.get(&other_pid).cloned() {
                        if !other_name.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER") {
                            self.local_player_id = other_pid;
                            self.local_player_detected = true;
                            self.known_local_player_name = Some(other_name);
                        }
                    }
                } else if self.local_player_detected
                    && player_id == self.local_player_id
                    && !is_unknown
                {
                    self.known_local_player_name = Some(name);
                }
                self.refresh_went_first();
            }
            PowerEvent::GameType(gt) => {
                self.raw_game_type = Some(gt);
                self.recompute_game_format();
            }
            PowerEvent::FormatType(ft) => {
                self.raw_format_type = Some(ft);
                self.recompute_game_format();
            }
            PowerEvent::FullEntity { entity_id, card_id } => {
                self.current_entity_id = Some(entity_id);
                let restored_origin = self.pre_reconnect_origins.remove(&entity_id);
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
                if let Some(prev) = restored_origin {
                    ent.initial_in_deck = prev.initial_in_deck;
                    if prev.initial_controller > 0 && ent.initial_controller == 0 {
                        ent.initial_controller = prev.initial_controller;
                    }
                    ent.transformed = prev.transformed;
                    if !prev.original_card_id.is_empty() && ent.original_card_id.is_empty() {
                        ent.original_card_id = prev.original_card_id;
                    }
                    if prev.was_drawn {
                        self.drawn_from_base_entities.insert(entity_id);
                    }
                }
                if !card_id.is_empty() {
                    let is_sog = self.turn <= 1
                        && card_db
                            .get_by_id(&card_id)
                            .map(is_start_of_game_card)
                            .unwrap_or(false);
                    if ent.original_card_id.is_empty() && !ent.transformed {
                        ent.original_card_id = card_id.clone();
                    }
                    ent.card_id = card_id.clone();
                    ent.remembered_card_id = card_id.clone();
                    if is_sog && matches!(ent.zone.as_str(), "" | "DECK" | "HAND" | "SETASIDE") {
                        ent.sog_revealed_card_id = Some(card_id.clone());
                        ent.hide_from_opponent_hand = true;
                    }
                    // Only a HERO entity already mapped as an opening hero via
                    // HERO_ENTITY may establish the player's class here. Deck/hand
                    // hero cards must not lock (or overwrite) the opening class.
                    let mapped_owner = self
                        .hero_entity_ids
                        .iter()
                        .find_map(|(&pid, &hid)| if hid == entity_id { Some(pid) } else { None });
                    if let Some(pid) = mapped_owner {
                        let deck_origin = self.drawn_from_base_entities.contains(&entity_id)
                            || self.pre_reconnect_origins.contains_key(&entity_id)
                            || self
                                .entities
                                .get(&entity_id)
                                .map(|e| e.initial_in_deck || e.has_any_creator())
                                .unwrap_or(false);
                        if !deck_origin {
                            let cls = resolve_hero_class(&card_id, card_db).or_else(|| {
                                self.entities
                                    .get(&entity_id)
                                    .and_then(|e| e.tags.get("CLASS"))
                                    .and_then(|v| parse_class_tag_value(v))
                            });
                            if let Some(cls) = cls {
                                self.lock_player_class_from_hero(pid, cls);
                            }
                        }
                    }
                }
            }
            PowerEvent::ShowEntity { entity_id, card_id } => {
                if self.reconnected_match {
                    self.reconnect_snapshot_complete = true;
                }
                self.current_entity_id = Some(entity_id);
                let turn = self.turn;
                let is_sog = !card_id.is_empty()
                    && card_db
                        .get_by_id(&card_id)
                        .map(is_start_of_game_card)
                        .unwrap_or(false);
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
                if !card_id.is_empty() {
                    if ent.original_card_id.is_empty() && !ent.transformed {
                        ent.original_card_id = card_id.clone();
                    }
                    ent.card_id = card_id.clone();
                    ent.remembered_card_id = card_id.clone();
                    if is_sog
                        && turn <= 1
                        && matches!(ent.zone.as_str(), "" | "DECK" | "HAND" | "SETASIDE")
                    {
                        ent.sog_revealed_card_id = Some(card_id.clone());
                        ent.hide_from_opponent_hand = true;
                    } else if turn > 1 {
                        ent.hide_from_opponent_hand = false;
                    }
                }
                let controller = ent.controller;
                // Detecting local player: during opening hand / mulligan (turn <= 1),
                // SHOW_ENTITY is ONLY emitted for the local player's cards (except Start-of-Game triggers).
                if !self.local_player_detected
                    && !is_sog
                    && !card_id.is_empty()
                    && !is_coin_card(&card_id, card_db)
                    && controller > 0
                    && turn <= 1
                {
                    self.local_player_id = controller;
                    self.local_player_detected = true;
                    self.refresh_went_first();
                    if let Some(name) = self.player_names.get(&controller) {
                        if !name.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER") {
                            self.known_local_player_name = Some(name.clone());
                        }
                    }
                }
                // Do NOT mark as drawn on SHOW_ENTITY alone: Start-of-Game cards (e.g. Mug'thol/Renathal)
                // and Joust/Dredge reveals emit SHOW_ENTITY while staying in ZONE=DECK.
                // Actual deck deduction is driven by ZONE transitions away from DECK.
                if let Some(info) = card_db.get_by_id(&card_id) {
                    self.last_event = format!("展示卡牌：{}", info.name);
                    // If a card in SECRET zone is revealed and is NOT a Secret (e.g. Quest/Sidequest/Sigil/Objective), remove it from secret_engine
                    let is_secret_card = info
                        .mechanics
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case("SECRET"));
                    if !is_secret_card {
                        self.secret_engine.remove_secret(entity_id);
                    }
                } else if !card_id.is_empty() {
                    // Any face-up card revealed in SECRET zone is not a hidden opponent secret (e.g. Quest)
                    if self
                        .entities
                        .get(&entity_id)
                        .map(|e| e.zone == "SECRET")
                        .unwrap_or(false)
                    {
                        self.secret_engine.remove_secret(entity_id);
                    }
                }
            }
            PowerEvent::HideEntity {
                entity_id,
                tag,
                value,
            } => {
                let mut left_deck = false;
                let turn = self.turn;
                if let Some(ent) = self.entities.get_mut(&entity_id) {
                    if tag == "ZONE" {
                        let prev = ent.zone.clone();
                        ent.zone = value.clone();
                        if prev == "DECK" && value != "DECK" {
                            left_deck = true;
                        }
                        if prev == "PLAY" && value == "HAND" {
                            // Hearthstone emits HIDE_ENTITY(ZONE=HAND) right before TAG_CHANGE(ZONE=HAND)
                            // when bouncing an opponent minion (e.g. Dream / Sap / Freezing Trap).
                            // Record BOUNCED & turn here before TAG_CHANGE sees prev_zone == "HAND".
                            ent.origin_kind = "BOUNCED".to_string();
                            ent.is_mulligan_kept = false;
                            ent.turn_entered_hand = (turn + 1) / 2;
                            ent.hide_from_opponent_hand = false;
                        }
                        if value == "DECK" {
                            // Card returned to deck (e.g. Mulligan swap or Tradeable):
                            // Only restore original deck slot if the card was not transformed into a different card
                            // and still belongs to its original owner.
                            let still_original = !ent.transformed
                                || ent.original_card_id.is_empty()
                                || ent.card_id.is_empty()
                                || ent.card_id == ent.original_card_id;
                            if still_original
                                && ent.controller == ent.effective_initial_controller()
                            {
                                self.drawn_from_base_entities.remove(&entity_id);
                            }
                        }
                        // Note: keep ent.remembered_card_id on HIDE_ENTITY (e.g. bounced back to HAND)
                        // so opponent hand memory persists until CHANGE_ENTITY or SHUFFLE_DECK.
                    }
                }
                if left_deck {
                    self.remove_from_deck_orders(entity_id);
                }
            }
            PowerEvent::ShuffleDeck { player_id } => {
                if let Some(order) = self.deck_orders.get_mut(&player_id) {
                    order.known_top.clear();
                    order.known_bottom.clear();
                    order.known_bottom_cards.clear();
                }
                // Clear remembered card IDs for cards currently hidden inside the shuffled deck
                for ent in self.entities.values_mut() {
                    if ent.controller == player_id && ent.zone == "DECK" && ent.card_id.is_empty() {
                        ent.remembered_card_id.clear();
                    }
                }
            }
            PowerEvent::ChangeEntity { entity_id, card_id } => {
                if self.reconnected_match {
                    self.reconnect_snapshot_complete = true;
                }
                self.current_entity_id = Some(entity_id);
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
                if ent.original_card_id.is_empty() && !ent.transformed && !ent.card_id.is_empty() {
                    ent.original_card_id = ent.card_id.clone();
                }
                ent.transformed = true;
                ent.card_id = card_id.clone();
                // Clear stale combat/keyword/stat tags so transformed minions never keep ghost
                // TAUNT / STEALTH / DORMANT / FROZEN / WINDFURY / LAUNCHPAD tags from before transform.
                for stale_tag in [
                    "TAUNT",
                    "STEALTH",
                    "DORMANT",
                    "IMMUNE",
                    "UNTOUCHABLE",
                    "CANT_BE_ATTACKED",
                    "LAUNCHPAD",
                    "TO_BE_DESTROYED",
                    "FROZEN",
                    "CANT_ATTACK",
                    "CANT_ATTACK_HEROES",
                    "WINDFURY",
                    "MEGA_WINDFURY",
                    "CHARGE",
                    "RUSH",
                    "ACTIVATABLE_MINION",
                    "EXTRA_ATTACKS_THIS_TURN",
                    "TITAN",
                    "TITAN_ABILITY_USED_1",
                    "TITAN_ABILITY_USED_2",
                    "TITAN_ABILITY_USED_3",
                    "SILENCED",
                    "DIVINE_SHIELD",
                    "ATK",
                    "HEALTH",
                    "DAMAGE",
                    "EXHAUSTED",
                    "JUST_PLAYED",
                ] {
                    ent.tags.remove(stale_tag);
                }
                for (tag, _) in CTHUN_SKILLS {
                    ent.tags.remove(tag);
                }
                if card_id.is_empty() {
                    ent.remembered_card_id.clear();
                } else {
                    ent.remembered_card_id = card_id;
                }
                if self.turn > 1 {
                    ent.hide_from_opponent_hand = false;
                }
            }
            PowerEvent::EntityChoicesStart {
                choice_id,
                player_id,
                player_name,
                choice_type,
                source_entity_id,
                source_card_id,
            } => {
                let resolved_pid = player_id
                    .or_else(|| {
                        player_name.as_deref().and_then(|name| {
                            self.player_names
                                .iter()
                                .find_map(|(&pid, n)| if n == name { Some(pid) } else { None })
                        })
                    })
                    .unwrap_or(self.local_player_id);
                let src_cid = if !source_card_id.is_empty() {
                    source_card_id
                } else {
                    source_entity_id
                        .and_then(|eid| self.entities.get(&eid))
                        .map(|e| e.card_id.clone())
                        .filter(|s| !s.is_empty())
                        .or_else(|| {
                            self.block_stack.iter().rev().find_map(|f| {
                                if !f.effect_card_id.is_empty() {
                                    Some(f.effect_card_id.clone())
                                } else {
                                    f.entity_id
                                        .and_then(|eid| self.entities.get(&eid))
                                        .map(|e| e.card_id.clone())
                                        .filter(|s| !s.is_empty())
                                }
                            })
                        })
                        .unwrap_or_default()
                };
                let is_put_others_on_bottom =
                    is_put_others_on_bottom_source(&src_cid, card_db);
                let is_dredge = !is_put_others_on_bottom && is_dredge_source(&src_cid, card_db);
                if choice_type == "MULLIGAN" && resolved_pid > 0 {
                    self.mulligan_choice_ids.insert(choice_id, resolved_pid);
                }
                self.recent_chosen_cthun = None;
                self.resolving_choice = None;
                self.pending_choice = Some(PendingChoice {
                    choice_id,
                    player_id: resolved_pid,
                    choice_type,
                    source_entity_id,
                    source_card_id: src_cid,
                    options: Vec::new(),
                    is_dredge,
                    is_put_others_on_bottom,
                    bottom_recorded: false,
                });
            }
            PowerEvent::EntityChoicesSource { entity_id, card_id } => {
                if let Some(ref mut pc) = self.pending_choice {
                    pc.source_entity_id = entity_id.or(pc.source_entity_id);
                    let resolved_cid = if !card_id.is_empty() {
                        card_id
                    } else {
                        pc.source_entity_id
                            .and_then(|eid| self.entities.get(&eid))
                            .map(|e| e.card_id.clone())
                            .unwrap_or_default()
                    };
                    if !resolved_cid.is_empty() {
                        pc.source_card_id = resolved_cid;
                        if is_put_others_on_bottom_source(&pc.source_card_id, card_db) {
                            pc.is_put_others_on_bottom = true;
                            pc.is_dredge = false;
                        } else if !pc.is_put_others_on_bottom {
                            pc.is_dredge =
                                pc.is_dredge || is_dredge_source(&pc.source_card_id, card_db);
                        }
                    }
                }
            }
            PowerEvent::EntityChoiceOption {
                index,
                entity_id,
                card_id,
            } => {
                if let Some(ent) = self.entities.get_mut(&entity_id) {
                    if !card_id.is_empty() {
                        if ent.original_card_id.is_empty() && !ent.transformed {
                            ent.original_card_id = card_id.clone();
                        }
                        ent.card_id = card_id.clone();
                        ent.remembered_card_id = card_id.clone();
                    }
                }
                let in_deck = self
                    .entities
                    .get(&entity_id)
                    .map(|e| e.zone == "DECK")
                    .unwrap_or(false);
                if let Some(ref mut pc) = self.pending_choice {
                    pc.options.push((index, entity_id, card_id));
                    if in_deck && pc.choice_type == "GENERAL" && !pc.is_put_others_on_bottom {
                        // Options that currently reside in DECK during a GENERAL choice indicate Dredge
                        pc.is_dredge = true;
                    }
                }
                // Record dredge options on the bottom of deck until one is placed on top
                if let Some(pc) = self.pending_choice.as_ref() {
                    if pc.is_dredge && in_deck {
                        let pid = pc.player_id;
                        let order = self.deck_orders.entry(pid).or_default();
                        if !order.known_bottom.contains(&entity_id)
                            && !order.known_top.contains(&entity_id)
                        {
                            order.known_bottom.push(entity_id);
                        }
                    }
                }
            }
            PowerEvent::EntitiesChosen {
                choice_id,
                player_id,
            } => {
                if let Some(pid) = self
                    .mulligan_choice_ids
                    .remove(&choice_id)
                    .or_else(|| {
                        self.pending_choice
                            .as_ref()
                            .filter(|pc| pc.choice_id == choice_id && pc.choice_type == "MULLIGAN")
                            .map(|pc| player_id.filter(|&p| p > 0).unwrap_or(pc.player_id))
                    })
                {
                    let entry = self
                        .player_mulligan_states
                        .entry(pid)
                        .or_insert_with(|| "DEALING".to_string());
                    if !matches!(entry.as_str(), "WAITING" | "DONE") {
                        *entry = "DEALING".to_string();
                    }
                }
                if self
                    .pending_choice
                    .as_ref()
                    .map(|pc| pc.choice_id == choice_id)
                    .unwrap_or(false)
                {
                    // Move into `resolving_choice` instead of dropping immediately so the
                    // immediately-following `EntityChosenItem` lines can identify unselected options
                    // (e.g. Waveshaping / `TIME_701` putting the other 2 options on the bottom of deck).
                    self.resolving_choice = self.pending_choice.take();
                }
            }
            PowerEvent::EntityChosenItem {
                entity_id,
                card_id,
                player_id,
            } => {
                // Waveshaping (`TIME_701`) & similar "Discover from deck, put others on bottom" choices:
                // record the unselected options onto the bottom of the player's deck.
                let pending_bottom = self
                    .resolving_choice
                    .as_mut()
                    .or(self.pending_choice.as_mut())
                    .and_then(|pc| {
                        if pc.is_put_others_on_bottom && !pc.bottom_recorded {
                            pc.bottom_recorded = true;
                            let pid = player_id
                                .filter(|&p| p > 0)
                                .unwrap_or(pc.player_id);
                            let unselected: Vec<(i32, String)> = pc
                                .options
                                .iter()
                                .filter(|(_, opt_eid, _)| *opt_eid != entity_id)
                                .map(|(_, opt_eid, opt_cid)| (*opt_eid, opt_cid.clone()))
                                .collect();
                            Some((pid, unselected))
                        } else {
                            None
                        }
                    });
                if let Some((pid, unselected)) = pending_bottom {
                    self.record_unselected_choice_to_deck_bottom(pid, &unselected);
                }

                // Chosen choice option (e.g. Arcane Seal / C'Thun Ritual picking 1 of the 4 C'Thun abilities)
                if self.phase != "MULLIGAN" {
                    let (ent_ctrl, ent_cid) = self
                        .entities
                        .get(&entity_id)
                        .map(|e| (e.controller, e.card_id.clone()))
                        .unwrap_or((0, String::new()));
                    let effective_cid = if !card_id.is_empty() { card_id } else { ent_cid };
                    if !effective_cid.is_empty() {
                        let owner_pid = player_id
                            .filter(|&p| p > 0)
                            .or_else(|| if ent_ctrl > 0 { Some(ent_ctrl) } else { None })
                            .unwrap_or(self.current_player_id);
                        if owner_pid > 0 {
                            self.record_cthun_ability_trigger(
                                owner_pid,
                                Some(entity_id),
                                &effective_cid,
                                true,
                                card_db,
                            );
                        }
                    }
                }
            }
            PowerEvent::SubSpellStart { source_entity_id } => {
                if let Some(eid) = source_entity_id {
                    if let Some((owner_pid, cid)) = self
                        .entities
                        .get(&eid)
                        .map(|e| (e.controller, e.card_id.clone()))
                    {
                        if owner_pid > 0 && !cid.is_empty() {
                            self.record_cthun_ability_trigger(
                                owner_pid,
                                Some(eid),
                                &cid,
                                false,
                                card_db,
                            );
                        }
                    }
                }
            }
            PowerEvent::EntityTag { tag, value } => {
                if let Some(eid) = self.current_entity_id {
                    let match_rec = self.apply_tag(eid, &tag, &value, card_db);
                    if match_rec.is_some() {
                        return match_rec;
                    }
                }
            }
            PowerEvent::TagChange {
                entity_raw,
                entity_id,
                tag,
                value,
            } => {
                if self.reconnected_match {
                    self.reconnect_snapshot_complete = true;
                }
                // If an unknown opponent player's real BattleTag appears in TAG_CHANGE (e.g. MULLIGAN_STATE / TIMEOUT / TURN),
                // replace "UNKNOWN HUMAN PLAYER" with their actual name.
                if entity_id.is_none()
                    && entity_raw != "GameEntity"
                    && !entity_raw.starts_with('[')
                    && matches!(
                        tag.as_str(),
                        "MULLIGAN_STATE" | "TIMEOUT" | "TURN" | "CURRENT_PLAYER" | "PLAYSTATE"
                    )
                    && !self.player_names.values().any(|n| n == &entity_raw)
                {
                    if let Some((&unknown_pid, _)) = self
                        .player_names
                        .iter()
                        .find(|(_, n)| n.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER"))
                    {
                        self.player_names.insert(unknown_pid, entity_raw.clone());
                    }
                }
                let resolved_id = entity_id.or_else(|| self.resolve_entity_by_name(&entity_raw));
                if let Some(eid) = resolved_id {
                    let match_rec = self.apply_tag(eid, &tag, &value, card_db);
                    if match_rec.is_some() {
                        return match_rec;
                    }
                }
            }
            PowerEvent::BlockStart {
                block_type,
                entity_id,
                target_id,
                effect_card_id,
            } => {
                if self.reconnected_match {
                    self.reconnect_snapshot_complete = true;
                }
                if block_type == "PLAY" {
                    self.remember_play(entity_id);
                    self.recent_chosen_cthun = None;
                }
                // Detect repeated Battlecry POWER executions (Double/Triple Battlecry: Brann, Shudderblock, etc.)
                // Must check BEFORE pushing the new frame so nested sub-blocks of the same entity don't double-count.
                if block_type == "POWER" {
                    if let Some(eid) = entity_id {
                        let already_nested = self
                            .block_stack
                            .iter()
                            .any(|f| f.block_type == "POWER" && f.entity_id == Some(eid));
                        if !already_nested {
                            if let Some((owner_pid, cid, ctype)) = self
                                .entities
                                .get(&eid)
                                .map(|e| (e.controller, e.card_id.clone(), e.card_type.clone()))
                            {
                                let info = if !cid.is_empty() {
                                    card_db.get_by_id(&cid)
                                } else {
                                    None
                                };
                                let is_minion = ctype == "MINION"
                                    || info
                                        .map(|ci| ci.card_type.eq_ignore_ascii_case("MINION"))
                                        .unwrap_or(false);
                                if owner_pid > 0 && is_minion && info.is_some() {
                                    let exec_count = *self
                                        .battlecry_power_counts
                                        .entry(eid)
                                        .and_modify(|c| *c += 1)
                                        .or_insert(1);
                                    if !self.battlecry_played_entities.contains(&eid)
                                        || exec_count >= 2
                                    {
                                        self.mechanic_states
                                            .entry(owner_pid)
                                            .or_default()
                                            .on_battlecry_triggered(info);
                                    }
                                }
                            }
                        }
                    }
                }
                self.block_stack.push(BlockFrame {
                    block_type: block_type.clone(),
                    entity_id,
                    target_id,
                    effect_card_id: effect_card_id.clone(),
                    secret_triggered: false,
                    opp_hero_damaged_non_lethal: false,
                    cthun_triggered_mask: 0,
                });

                // Track Start-of-Game effect triggers (so opponent SOG cards are recorded in opponent_known_deck
                // and never leaked as known cards in opponent's hand).
                if block_type == "TRIGGER" && self.turn <= 1 {
                    let ent_meta = entity_id
                        .and_then(|eid| self.entities.get(&eid))
                        .map(|e| (e.controller, e.card_id.clone(), e.zone.clone()));
                    let sog_cid = if !effect_card_id.is_empty()
                        && card_db
                            .get_by_id(&effect_card_id)
                            .map(is_start_of_game_card)
                            .unwrap_or(false)
                    {
                        Some(effect_card_id.clone())
                    } else if let Some((_, ref cid, _)) = ent_meta {
                        if !cid.is_empty()
                            && card_db
                                .get_by_id(cid)
                                .map(is_start_of_game_card)
                                .unwrap_or(false)
                        {
                            Some(cid.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(cid) = sog_cid {
                        let owner_pid = ent_meta
                            .as_ref()
                            .map(|(c, _, _)| *c)
                            .filter(|&c| c > 0)
                            .unwrap_or(0);
                        if owner_pid > 0
                            && !self
                                .sog_triggers
                                .iter()
                                .any(|(p, e, c)| *p == owner_pid && *e == entity_id && c == &cid)
                        {
                            self.sog_triggers.push((owner_pid, entity_id, cid.clone()));
                        }
                        if let Some(eid) = entity_id {
                            if let Some(ent) = self.entities.get_mut(&eid) {
                                if matches!(ent.zone.as_str(), "" | "DECK" | "HAND" | "SETASIDE") {
                                    ent.sog_revealed_card_id = Some(cid);
                                    ent.hide_from_opponent_hand = true;
                                }
                            }
                        }
                    }
                }

                // Count ACTUALLY executed C'Thun abilities inside POWER/TRIGGER/PLAY blocks.
                if matches!(block_type.as_str(), "POWER" | "TRIGGER" | "PLAY") {
                    let ent_card = entity_id
                        .and_then(|eid| self.entities.get(&eid))
                        .map(|e| (e.controller, e.card_id.clone()));

                    let (matched_eid, matched_cid) = if !effect_card_id.is_empty()
                        && detect_cthun_ability_bit(&effect_card_id, card_db.get_by_id(&effect_card_id))
                            .is_some()
                    {
                        let ent_is_same_ability = ent_card
                            .as_ref()
                            .map(|(_, cid)| {
                                detect_cthun_ability_bit(cid, card_db.get_by_id(cid)).is_some()
                            })
                            .unwrap_or(false);
                        (
                            if ent_is_same_ability { entity_id } else { None },
                            Some(effect_card_id.clone()),
                        )
                    } else if let Some((_, ref cid)) = ent_card {
                        if !cid.is_empty()
                            && detect_cthun_ability_bit(cid, card_db.get_by_id(cid)).is_some()
                        {
                            (entity_id, Some(cid.clone()))
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    };

                    if let Some(cid) = matched_cid {
                        let owner_pid = ent_card
                            .as_ref()
                            .map(|(c, _)| *c)
                            .filter(|&c| c > 0)
                            .unwrap_or(self.current_player_id);
                        if owner_pid > 0 {
                            self.record_cthun_ability_trigger(
                                owner_pid,
                                matched_eid,
                                &cid,
                                false,
                                card_db,
                            );
                        }
                    }
                }
            }
            PowerEvent::BlockEnd => {
                if let Some(frame) = self.block_stack.pop() {
                    self.handle_block_end(frame, card_db);
                }
            }
            PowerEvent::MetaData { meta, data } => {
                if meta == "DAMAGE" && data > 0 {
                    // Track non-lethal hero damage for Evasion exclusion when relevant
                    if let Some(frame) = self.block_stack.last() {
                        if !frame.secret_triggered && frame.block_type == "PLAY" {
                            // Keep conservative unless directly targeting opponent hero
                        }
                    }
                }
            }
        }

        self.try_auto_suggest_deck(card_db, saved_decks);
        None
    }

    fn record_cthun_ability_trigger(
        &mut self,
        owner_pid: i32,
        entity_id: Option<i32>,
        card_id: &str,
        from_choice: bool,
        card_db: &CardDb,
    ) {
        let info = card_db.get_by_id(card_id);
        let Some(bit) = detect_cthun_ability_bit(card_id, info) else {
            return;
        };
        if self
            .block_stack
            .iter()
            .any(|f| (f.cthun_triggered_mask & bit) != 0)
        {
            return;
        }
        if !from_choice && self.recent_chosen_cthun == Some((owner_pid, bit)) {
            return;
        }
        self.mechanic_states
            .entry(owner_pid)
            .or_default()
            .on_cthun_ability_triggered(entity_id, card_id, info);
        if let Some(top) = self.block_stack.last_mut() {
            top.cthun_triggered_mask |= bit;
        }
        // A nested POWER can resolve BE_013t6 before the parent's USED_3 tag.
        // Remember it for this activation only, not for unrelated sibling effects.
        if let Some(play) = self
            .block_stack
            .iter_mut()
            .rev()
            .find(|f| f.block_type == "PLAY")
        {
            if play
                .entity_id
                .and_then(|id| self.entities.get(&id))
                .is_some_and(|e| e.card_id == "BE_013" && e.controller == owner_pid)
            {
                play.cthun_triggered_mask |= bit;
            }
        }
        if from_choice {
            self.recent_chosen_cthun = Some((owner_pid, bit));
        }
    }

    fn resolve_entity_by_name(&self, raw: &str) -> Option<i32> {
        if raw == "GameEntity" {
            return Some(self.game_entity_id);
        }
        for (&pid, name) in &self.player_names {
            if name == raw {
                return self.player_entity_ids.get(&pid).copied();
            }
        }
        if let Some(ref known_local) = self.known_local_player_name {
            if known_local == raw {
                return self.player_entity_ids.get(&self.local_player_id).copied();
            }
        }
        None
    }

    fn apply_tag(
        &mut self,
        entity_id: i32,
        tag: &str,
        value: &str,
        card_db: &CardDb,
    ) -> Option<MatchRecord> {
        let prev_zone = self
            .entities
            .get(&entity_id)
            .map(|e| e.zone.clone())
            .unwrap_or_default();
        let prev_zone_pos = self
            .entities
            .get(&entity_id)
            .map(|e| e.zone_position)
            .unwrap_or(0);

        // GameEntity tags
        if entity_id == self.game_entity_id {
            match tag {
                "STEP" => match value {
                    "BEGIN_MULLIGAN" => {
                        if self.started_at.is_none() {
                            self.started_at = Some(Instant::now());
                        }
                        if self.match_started_log_secs.is_none() {
                            self.match_started_log_secs = self.log_clock_secs;
                        }
                        self.phase = "MULLIGAN".to_string();
                        self.turn_started_at = Some(Instant::now());
                        self.turn_started_log_secs = self.log_clock_secs;
                        self.last_event = "换牌阶段开始".to_string();
                    }
                    "MAIN_READY" => {
                        if self.started_at.is_none() {
                            self.started_at = Some(Instant::now());
                        }
                        if self.match_started_log_secs.is_none() {
                            self.match_started_log_secs = self.log_clock_secs;
                        }
                        if self.phase != "PLAYING" {
                            self.phase = "PLAYING".to_string();
                            self.last_event = "对局正式开始".to_string();
                        }
                        self.turn_started_at = Some(Instant::now());
                        self.turn_started_log_secs = self.log_clock_secs;
                    }
                    _ => {}
                },
                "TURN" => {
                    if self.started_at.is_none() {
                        self.started_at = Some(Instant::now());
                    }
                    if self.match_started_log_secs.is_none() {
                        self.match_started_log_secs = self.log_clock_secs;
                    }
                    if let Ok(t) = value.parse::<i32>() {
                        if self.turn != t {
                            self.before_play = None;
                        }
                        self.turn = t;
                        if self.phase == "PLAYING" {
                            self.turn_started_at = Some(Instant::now());
                            self.turn_started_log_secs = self.log_clock_secs;
                            self.last_event = format!("第 {} 回合", (t + 1) / 2);
                        }
                    }
                }
                "STATE" if value == "COMPLETE" => {
                    self.in_game = false;
                    self.phase = "IDLE".to_string();
                    // Fallback: if PLAYSTATE for local_player_id was missed (e.g. reconnect name mismatch),
                    // derive match outcome from recorded player_playstates so the match is never lost.
                    if !self.match_recorded {
                        let opp_pid = if self.local_player_id == 1 { 2 } else { 1 };
                        let inferred_result = match self
                            .player_playstates
                            .get(&self.local_player_id)
                            .map(|s| s.as_str())
                        {
                            Some("WON") => Some("WIN"),
                            Some("LOST") | Some("CONCEDED") => Some("LOSS"),
                            Some("TIED") => Some("TIE"),
                            _ => match self.player_playstates.get(&opp_pid).map(|s| s.as_str()) {
                                Some("WON") => Some("LOSS"),
                                Some("LOST") | Some("CONCEDED") => Some("WIN"),
                                Some("TIED") => Some("TIE"),
                                _ => None,
                            },
                        };
                        if let Some(res) = inferred_result {
                            self.last_event = format!("对局结束：{}", res);
                            return self.finalize_match_record(res.to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        // Player entity tags
        let player_for_entity = self
            .player_entity_ids
            .iter()
            .find_map(|(&pid, &eid)| if eid == entity_id { Some(pid) } else { None });

        if let Some(pid) = player_for_entity {
            match tag {
                "HERO_ENTITY" => {
                    if let Ok(hid) = value.parse::<i32>() {
                        self.hero_entity_ids.insert(pid, hid);
                        // Only the first assignment is the opening hero; later
                        // transform hero cards update the current hero pointer
                        // but must not overwrite the opening hero identity.
                        self.opening_hero_entity_ids.entry(pid).or_insert(hid);
                        let hero_cls = self.entities.get(&hid).and_then(|hero_ent| {
                            resolve_hero_class(&hero_ent.card_id, card_db).or_else(|| {
                                hero_ent
                                    .tags
                                    .get("CLASS")
                                    .and_then(|v| parse_class_tag_value(v))
                            })
                        });
                        let deck_origin = self.drawn_from_base_entities.contains(&hid)
                            || self.pre_reconnect_origins.contains_key(&hid)
                            || self
                                .entities
                                .get(&hid)
                                .map(|e| e.initial_in_deck || e.has_any_creator())
                                .unwrap_or(false);
                        if let Some(cls) = hero_cls {
                            if !deck_origin {
                                self.lock_player_class_from_hero(pid, cls);
                            }
                        }
                    }
                }
                "TIMEOUT" => {
                    if let Ok(secs) = value.parse::<i32>() {
                        if secs > 0 {
                            self.player_timeouts.insert(pid, secs);
                        }
                    }
                }
                "CURRENT_PLAYER" if value == "1" => {
                    self.current_player_id = pid;
                    self.pending_choice = None;
                    self.mechanic_states.entry(pid).or_default().on_new_turn();
                    if self.phase == "PLAYING" {
                        self.turn_started_at = Some(Instant::now());
                        self.turn_started_log_secs = self.log_clock_secs;
                    }
                }
                "FIRST_PLAYER" if value == "1" => {
                    self.first_player_id = Some(pid);
                    self.refresh_went_first();
                }
                "FATIGUE" => {
                    if let Ok(f) = value.parse::<i32>() {
                        self.player_fatigue.insert(pid, f);
                    }
                }
                "MULLIGAN_STATE" => {
                    self.player_mulligan_states.insert(pid, value.to_string());
                }
                "PLAYSTATE" => {
                    self.player_playstates.insert(pid, value.to_string());
                    if pid == self.local_player_id
                        && !self.match_recorded
                        && matches!(value, "WON" | "LOST" | "TIED")
                    {
                        self.in_game = false;
                        let result = match value {
                            "WON" => "WIN",
                            "LOST" => "LOSS",
                            _ => "TIE",
                        }
                        .to_string();
                        self.last_event = format!("对局结束：{}", result);
                        return self.finalize_match_record(result);
                    }
                }
                _ => {
                    self.mechanic_states
                        .entry(pid)
                        .or_default()
                        .on_player_tag(tag, value);
                }
            }
        }

        // Some activations have no separate effect entity in Power.log. Count the
        // rising edge only, and never attribute another activatable minion to C'Thun.
        if value == "1" && tag.starts_with("ACTIVATABLE_MINION_ABILITY_USED_") {
            let actor = self.entities.get(&entity_id).filter(|ent| {
                ent.card_id == "BE_013"
                    && ent.controller > 0
                    && !ent.tags.get(tag).is_some_and(|old| old == "1")
            });
            let skill = CTHUN_SKILLS.iter().find(|(key, _)| *key == tag);
            if let (Some(ent), Some((_, ability))) = (actor, skill) {
                self.record_cthun_ability_trigger(ent.controller, None, ability, false, card_db);
            }
        }

        // General entity tags
        let turn = self.turn;
        let local_pid = self.local_player_id;

        let prev_damage: i32 = self
            .entities
            .get(&entity_id)
            .and_then(|e| e.tags.get("DAMAGE"))
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);

        let (
            controller,
            initial_controller,
            card_id,
            new_zone,
            card_type,
            initial_in_deck,
            has_creator,
            transformed_different,
        ) = {
            let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                id: entity_id,
                ..Default::default()
            });
            ent.tags.insert(tag.to_string(), value.to_string());

            match tag {
                "CONTROLLER" => {
                    if let Ok(c) = value.parse::<i32>() {
                        if ent.initial_controller == 0 && c > 0 {
                            ent.initial_controller = c;
                        }
                        ent.controller = c;
                    }
                }
                "CLASS" => {}
                "ZONE" => {
                    if prev_zone.is_empty() && value == "DECK" {
                        ent.initial_in_deck = true;
                    }
                    if value == "PLAY" && prev_zone != "PLAY" {
                        ent.turn_entered_play = if prev_zone.is_empty() && self.reconnected_match {
                            -1
                        } else {
                            turn
                        };
                    }
                    if value == "HAND" && prev_zone != "HAND" {
                        // On mid-game reconnect, Hearthstone dumps local player's hand via FULL_ENTITY with known CardID,
                        // while opponent's hand cards have empty CardID. Only use non-generated cards to avoid
                        // misidentifying face-up opponent tokens (e.g. Fire Fly Flame Elemental).
                        let is_generated_card = ent.has_any_creator();
                        let is_coin = is_coin_card(&ent.card_id, card_db);
                        if !self.local_player_detected
                            && prev_zone.is_empty()
                            && !is_generated_card
                            && !ent.card_id.is_empty()
                            && !is_coin
                            && ent.controller > 0
                            && ent.card_type != "HERO"
                            && ent.card_type != "HERO_POWER"
                        {
                            self.local_player_id = ent.controller;
                            self.local_player_detected = true;
                            if let Some(fpid) = self.first_player_id {
                                self.went_first = fpid == self.local_player_id;
                            }
                            if let Some(name) = self.player_names.get(&ent.controller) {
                                if !name.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER") {
                                    self.known_local_player_name = Some(name.clone());
                                }
                            }
                        }
                        ent.turn_entered_hand = (turn + 1) / 2;
                        // The same entity can return to DECK at mulligan and be drawn much later.
                        ent.is_mulligan_kept = turn <= 1 && !is_coin && prev_zone == "DECK";
                        if is_coin {
                            ent.origin_kind = "COIN".to_string();
                        } else if prev_zone == "PLAY" {
                            ent.origin_kind = "BOUNCED".to_string();
                        } else if ent
                            .tags
                            .get("COPIED_FROM_ENTITY_ID")
                            .and_then(|v| v.parse::<i32>().ok())
                            .map(|id| id > 0)
                            .unwrap_or(false)
                        {
                            ent.origin_kind = "COPIED".to_string();
                        } else if ent.displayed_creator_id.is_some()
                            || ent.creator_id.is_some()
                            || ent.creator_dbf_id.is_some()
                            || (prev_zone != "DECK" && !ent.initial_in_deck)
                        {
                            ent.origin_kind = "GENERATED".to_string();
                        } else if ent.is_mulligan_kept {
                            ent.origin_kind = "MULLIGAN".to_string();
                        } else {
                            ent.origin_kind = "DRAW".to_string();
                        }
                    }
                    ent.zone = value.to_string();
                }
                "ZONE_POSITION" => {
                    if let Ok(pos) = value.parse::<i32>() {
                        ent.zone_position = pos;
                    }
                }
                "CARDTYPE" => {
                    ent.card_type = value.to_string();
                }
                "CREATOR" => {
                    if let Ok(cid) = value.parse::<i32>() {
                        if cid > 0 {
                            ent.creator_id = Some(cid);
                            if ent.origin_kind.is_empty() || ent.origin_kind == "DRAW" {
                                ent.origin_kind = "GENERATED".to_string();
                            }
                        }
                    }
                }
                "DISPLAYED_CREATOR" => {
                    if let Ok(cid) = value.parse::<i32>() {
                        if cid > 0 {
                            ent.displayed_creator_id = Some(cid);
                            if ent.origin_kind.is_empty() || ent.origin_kind == "DRAW" {
                                ent.origin_kind = "GENERATED".to_string();
                            }
                        }
                    }
                }
                "CREATOR_DBID" => {
                    if let Ok(dbf) = value.parse::<u32>() {
                        if dbf > 0 {
                            ent.creator_dbf_id = Some(dbf);
                            if ent.origin_kind.is_empty() || ent.origin_kind == "DRAW" {
                                ent.origin_kind = "GENERATED".to_string();
                            }
                        }
                    }
                }
                "COPIED_FROM_ENTITY_ID" => {
                    if let Ok(cid) = value.parse::<i32>() {
                        if cid > 0 && ent.origin_kind != "BOUNCED" {
                            ent.origin_kind = "COPIED".to_string();
                        }
                    }
                }
                _ => {}
            }

            let transformed_different = ent.transformed
                && !ent.original_card_id.is_empty()
                && !ent.card_id.is_empty()
                && ent.card_id != ent.original_card_id;
            (
                ent.controller,
                ent.effective_initial_controller(),
                ent.card_id.clone(),
                ent.zone.clone(),
                ent.card_type.clone(),
                ent.initial_in_deck,
                ent.has_any_creator(),
                transformed_different,
            )
        };

        // Detect hero class only from the HERO_ENTITY mapping or an opening hero
        // already on the board (PLAY). A hero card sitting in DECK/HAND (or played
        // from hand later) must not lock or overwrite the starting class.
        let owner_from_hero_map = self
            .hero_entity_ids
            .iter()
            .find_map(|(&pid, &hid)| if hid == entity_id { Some(pid) } else { None });
        let effective_controller = if controller > 0 {
            controller
        } else {
            owner_from_hero_map.unwrap_or(0)
        };

        if effective_controller > 0 {
            let hero_class_hint = resolve_hero_class(&card_id, card_db);
            let is_hero = card_type == "HERO"
                || owner_from_hero_map.is_some()
                || hero_class_hint.is_some();
            if is_hero {
                let opening_hero_on_board = new_zone == "PLAY"
                    && prev_zone != "HAND"
                    && prev_zone != "DECK"
                    && !has_creator;
                if owner_from_hero_map.is_some() || opening_hero_on_board {
                    if opening_hero_on_board && !has_creator {
                        self.opening_hero_entity_ids
                            .entry(effective_controller)
                            .or_insert(entity_id);
                    }
                    if let Some(cls) = hero_class_hint {
                        self.lock_player_class_from_hero(effective_controller, cls);
                    } else if let Some(cls_tag) = self
                        .entities
                        .get(&entity_id)
                        .and_then(|e| e.tags.get("CLASS"))
                        .and_then(|v| parse_class_tag_value(v))
                    {
                        self.lock_player_class_from_hero(effective_controller, cls_tag);
                    }
                }
            } else if !card_id.is_empty()
                && !has_creator
                && !self.player_class_locked.get(&effective_controller).copied().unwrap_or(false)
                && !self.player_classes.contains_key(&effective_controller)
                && matches!(
                    new_zone.as_str(),
                    "DECK" | "HAND" | "PLAY" | "GRAVEYARD" | "SECRET"
                )
            {
                // Fallback: infer player's class from a non-generated, non-neutral class card in play/hand/deck
                if let Some(info) = card_db.get_by_id(&card_id) {
                    if !info.card_class.is_empty()
                        && !info.card_class.eq_ignore_ascii_case("NEUTRAL")
                    {
                        self.infer_player_class_fallback(
                            effective_controller,
                            info.card_class.to_uppercase(),
                        );
                    }
                }
            }
        }

        // C5: Detect confirmed non-lethal damage to the opponent HERO for post-block Evasion exclusion.
        // Never excludes solely on raw META_DATA (which lacks target ID); requires confirmed opponent
        // HERO entity DAMAGE increase with remaining health > 0, evaluated only after BLOCK_END.
        if tag == "DAMAGE" && !self.secret_engine.active.is_empty() {
            let opp_pid = if local_pid == 1 { 2 } else { 1 };
            let is_opp_hero = self.hero_entity_ids.get(&opp_pid) == Some(&entity_id)
                || (card_type == "HERO" && controller == opp_pid);
            if is_opp_hero {
                if let Ok(new_dmg) = value.parse::<i32>() {
                    let hero_health = self
                        .entities
                        .get(&entity_id)
                        .and_then(|e| e.tags.get("HEALTH"))
                        .and_then(|v| v.parse::<i32>().ok())
                        .unwrap_or(30);
                    let opp_alive = !matches!(
                        self.player_playstates.get(&opp_pid).map(|s| s.as_str()),
                        Some("LOST" | "CONCEDED" | "TIED")
                    );
                    if new_dmg > prev_damage && hero_health > 0 && new_dmg < hero_health && opp_alive {
                        if let Some(frame) = self.block_stack.last_mut() {
                            frame.opp_hero_damaged_non_lethal = true;
                        }
                    }
                }
            }
        }

        // Track live Deathwing COST tag changes (handles any arrival order of COST / CONTROLLER / ZONE)
        if matches!(tag, "COST" | "CONTROLLER" | "ZONE") && controller > 0 && !card_id.is_empty() {
            if let Some(info) = card_db.get_by_id(&card_id) {
                if is_deathwing_card(info) {
                    let live_cost = if tag == "COST" {
                        value.parse::<i32>().ok()
                    } else {
                        self.entities
                            .get(&entity_id)
                            .and_then(|e| e.tags.get("COST"))
                            .and_then(|v| v.parse::<i32>().ok())
                    };
                    if let Some(new_cost) = live_cost {
                        self.mechanic_states
                            .entry(controller)
                            .or_default()
                            .on_deathwing_cost_observed(info.cost, new_cost);
                    }
                }
            }
        }

        // Track live TAG_SCRIPT_DATA_NUM_1 for Imbued Hero Powers and Y'Shaarj progress
        if tag == "TAG_SCRIPT_DATA_NUM_1" && controller > 0 && !card_id.is_empty() {
            if let (Ok(script_val), Some(info)) =
                (value.parse::<i32>(), card_db.get_by_id(&card_id))
            {
                if is_imbue_hero_power_card(info) {
                    self.mechanic_states
                        .entry(controller)
                        .or_default()
                        .on_imbue_hero_power_script_data(script_val);
                } else if is_yshaarj_card(info) {
                    self.mechanic_states
                        .entry(controller)
                        .or_default()
                        .on_yshaarj_script_data(script_val);
                }
            }
        }

        // Zone transition side-effects
        if tag == "ZONE" && prev_zone != new_zone {
            // Once an entity enters a public zone (PLAY/GRAVEYARD/SECRET/REMOVEDFROMGAME) or bounces
            // from PLAY back to HAND, clear the Start-of-Game hand-hide suppression.
            if matches!(
                new_zone.as_str(),
                "PLAY" | "GRAVEYARD" | "SECRET" | "REMOVEDFROMGAME"
            ) || (prev_zone == "PLAY" && new_zone == "HAND")
            {
                if let Some(ent) = self.entities.get_mut(&entity_id) {
                    ent.hide_from_opponent_hand = false;
                }
            }

            // Track base deck cards leaving/returning to DECK for any player (filtered by initial_controller at snapshot time
            // so late local_player_id detection never drops mulligan/early draws).
            if initial_in_deck && !has_creator {
                if prev_zone == "DECK" && new_zone != "DECK" {
                    self.drawn_from_base_entities.insert(entity_id);
                } else if new_zone == "DECK" {
                    if !transformed_different && controller == initial_controller {
                        self.drawn_from_base_entities.remove(&entity_id);
                    }
                }
            }

            // Local player played a card
            let is_discard_tag = self
                .entities
                .get(&entity_id)
                .and_then(|e| e.tags.get("DISCARDED"))
                .map(|v| v == "1")
                .unwrap_or(false);
            let in_play_block_for_entity = self
                .block_stack
                .iter()
                .any(|f| f.block_type == "PLAY" && f.entity_id == Some(entity_id));
            let is_hand_discard = prev_zone == "HAND"
                && new_zone == "GRAVEYARD"
                && (is_discard_tag
                    || (!in_play_block_for_entity
                        && !self.block_stack.is_empty()
                        && self
                            .block_stack
                            .last()
                            .map(|f| matches!(f.block_type.as_str(), "POWER" | "TRIGGER" | "DEATHS"))
                            .unwrap_or(false)));

            // Passively observe C'Thun / Deathwing / Imbue presence ONLY in real visible zones
            // (never count SETASIDE choice options as triggered, and never trigger opponent presence on Turn 0 hidden entities).
            if controller > 0
                && !card_id.is_empty()
                && (controller == local_pid || matches!(new_zone.as_str(), "PLAY" | "GRAVEYARD"))
            {
                let info = card_db.get_by_id(&card_id);
                self.mechanic_states
                    .entry(controller)
                    .or_default()
                    .on_card_observed(&card_id, info);
            }

            // Catch any C'Thun ability entity that actually enters PLAY or GRAVEYARD (random triggers,
            // opponent's hidden choices resolving, or spawned effect entities), deduplicated against choice/block!
            if controller > 0
                && !card_id.is_empty()
                && matches!(new_zone.as_str(), "PLAY" | "GRAVEYARD")
                && prev_zone != "DECK"
                && !is_hand_discard
            {
                self.record_cthun_ability_trigger(
                    controller,
                    Some(entity_id),
                    &card_id,
                    false,
                    card_db,
                );
            }

            if controller == local_pid
                && controller > 0
                && prev_zone == "HAND"
                && matches!(new_zone.as_str(), "PLAY" | "GRAVEYARD" | "SECRET")
                && !is_hand_discard
                && !card_id.is_empty()
                && card_type != "HERO_POWER"
            {
                self.player_played_entities.insert(entity_id);
                let info = card_db.get_by_id(&card_id);
                if card_type == "MINION"
                    || info
                        .map(|ci| ci.card_type.eq_ignore_ascii_case("MINION"))
                        .unwrap_or(false)
                {
                    self.battlecry_played_entities.insert(entity_id);
                }
                let (actual_cost, paid_alt) = self
                    .entities
                    .get(&entity_id)
                    .map(|e| {
                        let c = e
                            .tags
                            .get("COST")
                            .and_then(|v| v.parse::<i32>().ok())
                            .or_else(|| info.map(|ci| ci.cost));
                        let alt = e
                            .tags
                            .get("CARD_COSTS_HEALTH")
                            .map(|v| v == "1")
                            .unwrap_or(false)
                            || e.tags
                                .get("CARD_COSTS_ARMOR")
                                .map(|v| v == "1")
                                .unwrap_or(false);
                        (c, alt)
                    })
                    .unwrap_or((info.map(|ci| ci.cost), false));
                self.mechanic_states
                    .entry(controller)
                    .or_default()
                    .on_card_played(entity_id, &card_id, info, &card_type, actual_cost, paid_alt);
            }

            // Opponent played a card
            if controller != local_pid
                && controller > 0
                && prev_zone == "HAND"
                && matches!(new_zone.as_str(), "PLAY" | "GRAVEYARD" | "SECRET")
                && !is_hand_discard
                && !card_id.is_empty()
                && card_type != "HERO_POWER"
            {
                self.opponent_played_entities.insert(entity_id);
                let info = card_db.get_by_id(&card_id);
                if card_type == "MINION"
                    || info
                        .map(|ci| ci.card_type.eq_ignore_ascii_case("MINION"))
                        .unwrap_or(false)
                {
                    self.battlecry_played_entities.insert(entity_id);
                }
                let (actual_cost, paid_alt) = self
                    .entities
                    .get(&entity_id)
                    .map(|e| {
                        let c = e
                            .tags
                            .get("COST")
                            .and_then(|v| v.parse::<i32>().ok())
                            .or_else(|| info.map(|ci| ci.cost));
                        let alt = e
                            .tags
                            .get("CARD_COSTS_HEALTH")
                            .map(|v| v == "1")
                            .unwrap_or(false)
                            || e.tags
                                .get("CARD_COSTS_ARMOR")
                                .map(|v| v == "1")
                                .unwrap_or(false);
                        (c, alt)
                    })
                    .unwrap_or((info.map(|ci| ci.cost), false));
                self.mechanic_states
                    .entry(controller)
                    .or_default()
                    .on_card_played(entity_id, &card_id, info, &card_type, actual_cost, paid_alt);
                if let Some(info) = info {
                    self.last_event = format!("对手打出：{}", info.name);
                }
            }

            // Graveyard four-way classification (dead minions / cast spells / discarded / burned)
            if controller > 0 && new_zone == "GRAVEYARD" && !card_id.is_empty() {
                let info = card_db.get_by_id(&card_id);
                let eff_type = if !card_type.is_empty() {
                    card_type.as_str()
                } else {
                    info.map(|c| c.card_type.as_str()).unwrap_or("")
                };
                if !matches!(eff_type, "ENCHANTMENT" | "HERO_POWER") {
                    let gy = self.graveyards.entry(controller).or_default();
                    let seq = {
                        let c = gy.entry_seq.entry(entity_id).or_insert(0);
                        *c += 1;
                        *c
                    };
                    if gy.recorded_keys.insert((entity_id, seq)) {
                        if prev_zone == "DECK" {
                            gy.burned_cards.push((entity_id, card_id.clone()));
                        } else if is_hand_discard {
                            gy.discarded_cards.push((entity_id, card_id.clone()));
                        } else if prev_zone == "PLAY" && eff_type == "MINION" {
                            gy.dead_minions.push((entity_id, card_id.clone()));
                            self.mechanic_states
                                .entry(controller)
                                .or_default()
                                .on_minion_deathrattle(info);
                        } else if eff_type == "SPELL"
                            && matches!(prev_zone.as_str(), "HAND" | "PLAY" | "SECRET")
                        {
                            gy.cast_spells.push((entity_id, card_id.clone()));
                        }
                    }
                }
            }

            // If an entity receives a Quest / Sidequest / Questline / Sigil / Objective tag, ensure it's never tracked as a Secret
            if matches!(tag, "QUEST" | "SIDEQUEST" | "QUESTLINE" | "SIGIL" | "OBJECTIVE")
                && value == "1"
            {
                self.secret_engine.remove_secret(entity_id);
            }

            // Opponent secret entered SECRET zone (exclude Quests, Sidequests, Sigils, Objectives & face-up cards)
            if controller != local_pid && controller > 0 && new_zone == "SECRET" {
                let is_non_secret_tag = self
                    .entities
                    .get(&entity_id)
                    .map(|e| {
                        ["QUEST", "SIDEQUEST", "QUESTLINE", "SIGIL", "OBJECTIVE"]
                            .iter()
                            .any(|k| e.tags.get(*k).map(|v| v == "1").unwrap_or(false))
                    })
                    .unwrap_or(false);
                // Opponent secrets are always face-down (empty card_id) when played; Quests/Objectives are face-up
                let is_face_up_non_secret = !card_id.is_empty()
                    && !card_db
                        .get_by_id(&card_id)
                        .map(|info| {
                            info.mechanics
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case("SECRET"))
                        })
                        .unwrap_or(false);

                if !is_non_secret_tag && !is_face_up_non_secret {
                    let secret_class_tag = self
                        .entities
                        .get(&entity_id)
                        .and_then(|e| e.tags.get("CLASS"))
                        .and_then(|v| parse_class_tag_value(v));
                    let from_fyrakk = self.is_entity_or_block_from_fyrakk(entity_id, card_db);
                    let standard_only = self.is_standard_card_pool();
                    if from_fyrakk {
                        self.secret_engine.add_secret_filtered(
                            entity_id,
                            secret_class_tag.as_deref(),
                            Some("FIRE"),
                            (self.turn + 1) / 2,
                            standard_only,
                            card_db,
                        );
                        self.last_event = "对手由菲莱克挂上了火焰奥秘".to_string();
                    } else {
                        let effective_class = secret_class_tag
                            .or_else(|| self.player_classes.get(&controller).cloned())
                            .unwrap_or_else(|| "MAGE".to_string());
                        self.secret_engine.add_secret_filtered(
                            entity_id,
                            Some(&effective_class),
                            None,
                            (self.turn + 1) / 2,
                            standard_only,
                            card_db,
                        );
                        self.last_event = "对手挂上了一个奥秘".to_string();
                    }
                }
            }

            // Opponent secret left SECRET zone (triggered or destroyed)
            if controller != local_pid && prev_zone == "SECRET" && new_zone != "SECRET" {
                self.secret_engine.remove_secret(entity_id);
                for frame in &mut self.block_stack {
                    frame.secret_triggered = true;
                }
                if let Some(info) = card_db.get_by_id(&card_id) {
                    self.last_event = format!("对手奥秘触发：{}", info.name);
                }
            }

            // Opponent minion died
            if controller != local_pid
                && prev_zone == "PLAY"
                && new_zone == "GRAVEYARD"
                && card_type == "MINION"
            {
                let triggered = self.block_stack.iter().any(|f| f.secret_triggered);
                if !triggered {
                    self.secret_engine.on_opponent_minion_died();
                }
            }

            // Deck order tracking on ZONE transitions
            if prev_zone == "DECK" && new_zone != "DECK" {
                self.remove_from_deck_orders(entity_id);
            } else if new_zone == "DECK" && !prev_zone.is_empty() && controller > 0 {
                // Card moved into DECK from HAND/PLAY/SETASIDE/GRAVEYARD
                let placement = self.infer_block_deck_placement(card_db);
                if placement == DeckPlacement::Top {
                    self.push_deck_top(controller, entity_id);
                } else if placement == DeckPlacement::Bottom {
                    self.push_deck_bottom(controller, entity_id);
                }
            }
        }

        // Handle DISCARDED=1 arriving right after ZONE=GRAVEYARD inside the same tag stream
        if tag == "DISCARDED" && value == "1" && controller > 0 && !card_id.is_empty() {
            let gy = self.graveyards.entry(controller).or_default();
            gy.cast_spells.retain(|(eid, _)| *eid != entity_id);
            self.player_played_entities.remove(&entity_id);
            self.opponent_played_entities.remove(&entity_id);
            if !gy.discarded_cards.iter().any(|(eid, _)| *eid == entity_id) {
                gy.discarded_cards.push((entity_id, card_id.clone()));
            }
        }

        // Refine active opponent secret if CLASS or CREATOR (e.g. Fyrakk) arrives after ZONE=SECRET
        if controller != local_pid && controller > 0 && new_zone == "SECRET" {
            if tag == "CLASS" {
                if let Some(cls) = parse_class_tag_value(value) {
                    let standard_only = self.is_standard_card_pool();
                    self.secret_engine.refine_secret(
                        entity_id,
                        Some(&cls),
                        None,
                        standard_only,
                        card_db,
                    );
                }
            } else if matches!(tag, "CREATOR" | "DISPLAYED_CREATOR" | "CREATOR_DBID") {
                if self.is_entity_or_block_from_fyrakk(entity_id, card_db) {
                    let secret_class_tag = self
                        .entities
                        .get(&entity_id)
                        .and_then(|e| e.tags.get("CLASS"))
                        .and_then(|v| parse_class_tag_value(v));
                    let standard_only = self.is_standard_card_pool();
                    self.secret_engine.refine_secret(
                        entity_id,
                        secret_class_tag.as_deref(),
                        Some("FIRE"),
                        standard_only,
                        card_db,
                    );
                }
            }
        }

        // Deck order tracking on ZONE_POSITION updates while already inside DECK (e.g. Dredge put-on-top or sink-to-bottom)
        if tag == "ZONE_POSITION" && new_zone == "DECK" && controller > 0 {
            let new_pos = value.parse::<i32>().unwrap_or(0);
            if new_pos > 0 && new_pos != prev_zone_pos {
                let deck_size = self
                    .entities
                    .values()
                    .filter(|e| e.controller == controller && e.zone == "DECK")
                    .count() as i32;
                let placement = self.infer_block_deck_placement(card_db);
                let was_dredge_option = self
                    .deck_orders
                    .get(&controller)
                    .map(|o| o.known_bottom.contains(&entity_id))
                    .unwrap_or(false)
                    || self
                        .pending_choice
                        .as_ref()
                        .map(|pc| pc.is_dredge && pc.options.iter().any(|(_, eid, _)| *eid == entity_id))
                        .unwrap_or(false);
                if (placement == DeckPlacement::Top || was_dredge_option)
                    && deck_size >= 2
                    && new_pos >= deck_size
                {
                    self.push_deck_top(controller, entity_id);
                } else if placement == DeckPlacement::Bottom
                    && (new_pos == 1 || (deck_size > 2 && new_pos <= 2))
                {
                    self.push_deck_bottom(controller, entity_id);
                }
            }
        }

        None
    }

    fn record_unselected_choice_to_deck_bottom(
        &mut self,
        player_id: i32,
        unselected: &[(i32, String)],
    ) {
        if player_id <= 0 || unselected.is_empty() {
            return;
        }
        for (opt_eid, opt_cid) in unselected {
            let (in_deck, copied_from_in_deck, resolved_cid) = {
                let ent = self.entities.get(opt_eid);
                let cid = if !opt_cid.is_empty() {
                    opt_cid.clone()
                } else {
                    ent.map(|e| {
                        if !e.card_id.is_empty() {
                            e.card_id.clone()
                        } else {
                            e.remembered_card_id.clone()
                        }
                    })
                    .unwrap_or_default()
                };
                let direct_deck = ent
                    .map(|e| e.zone == "DECK" && (e.controller == player_id || e.controller == 0))
                    .unwrap_or(false);
                let copied_id = ent
                    .and_then(|e| e.tags.get("COPIED_FROM_ENTITY_ID"))
                    .and_then(|v| v.parse::<i32>().ok())
                    .filter(|&id| id > 0)
                    .filter(|id| {
                        self.entities
                            .get(id)
                            .map(|re| {
                                re.zone == "DECK"
                                    && (re.controller == player_id || re.controller == 0)
                            })
                            .unwrap_or(false)
                    });
                (direct_deck, copied_id, cid)
            };

            if in_deck {
                if !resolved_cid.is_empty() {
                    if let Some(ent) = self.entities.get_mut(opt_eid) {
                        ent.remembered_card_id = resolved_cid;
                    }
                }
                self.push_deck_bottom(player_id, *opt_eid);
            } else if let Some(real_eid) = copied_from_in_deck {
                if !resolved_cid.is_empty() {
                    if let Some(ent) = self.entities.get_mut(&real_eid) {
                        ent.remembered_card_id = resolved_cid;
                    }
                }
                self.push_deck_bottom(player_id, real_eid);
            } else if !resolved_cid.is_empty() {
                let order = self.deck_orders.entry(player_id).or_default();
                order.known_bottom_cards.insert(0, resolved_cid);
            }
        }
    }

    fn is_entity_or_block_from_fyrakk(&self, entity_id: i32, card_db: &CardDb) -> bool {
        // 1. Check active block stack (Fyrakk casts Fire spells inside its Battlecry POWER/TRIGGER block)
        for frame in self.block_stack.iter().rev() {
            if is_fyrakk_card_id(&frame.effect_card_id, card_db) {
                return true;
            }
            if let Some(eid) = frame.entity_id {
                if let Some(ent) = self.entities.get(&eid) {
                    if is_fyrakk_card_id(&ent.card_id, card_db)
                        || is_fyrakk_card_id(&ent.remembered_card_id, card_db)
                    {
                        return true;
                    }
                }
            }
        }
        // 2. Check explicit creator references on the secret entity itself
        if let Some(ent) = self.entities.get(&entity_id) {
            for creator_eid in [ent.displayed_creator_id, ent.creator_id].into_iter().flatten() {
                if let Some(ce) = self.entities.get(&creator_eid) {
                    if is_fyrakk_card_id(&ce.card_id, card_db)
                        || is_fyrakk_card_id(&ce.remembered_card_id, card_db)
                    {
                        return true;
                    }
                }
            }
            if let Some(dbf) = ent.creator_dbf_id {
                if let Some(info) = card_db.get_by_dbf(dbf) {
                    if is_fyrakk_card_id(&info.card_id, card_db) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn remove_from_deck_orders(&mut self, entity_id: i32) {
        for order in self.deck_orders.values_mut() {
            order.known_top.retain(|&id| id != entity_id);
            order.known_bottom.retain(|&id| id != entity_id);
        }
    }

    fn push_deck_top(&mut self, player_id: i32, entity_id: i32) {
        self.remove_from_deck_orders(entity_id);
        let order = self.deck_orders.entry(player_id).or_default();
        order.known_top.insert(0, entity_id);
    }

    fn push_deck_bottom(&mut self, player_id: i32, entity_id: i32) {
        self.remove_from_deck_orders(entity_id);
        let order = self.deck_orders.entry(player_id).or_default();
        order.known_bottom.insert(0, entity_id);
    }

    fn infer_block_deck_placement(&self, card_db: &CardDb) -> DeckPlacement {
        for frame in self.block_stack.iter().rev() {
            if let Some(eid) = frame.entity_id {
                if let Some(ent) = self.entities.get(&eid) {
                    if let Some(info) = card_db.get_by_id(&ent.card_id) {
                        if is_dredge_info(info)
                            || info.text.contains("牌库顶")
                            || info.text.to_lowercase().contains("top of your deck")
                            || info.text.to_lowercase().contains("top of their deck")
                        {
                            return DeckPlacement::Top;
                        }
                        if info.text.contains("牌库底")
                            || info.text.contains("沉底")
                            || info.text.to_lowercase().contains("bottom of your deck")
                            || info.text.to_lowercase().contains("bottom of their deck")
                        {
                            return DeckPlacement::Bottom;
                        }
                    }
                }
            }
        }
        DeckPlacement::Unknown
    }

    fn handle_block_end(&mut self, frame: BlockFrame, card_db: &CardDb) {
        if frame.secret_triggered || self.secret_engine.active.is_empty() {
            return;
        }
        // C5: If opponent hero suffered confirmed non-lethal damage inside this block and no secret
        // triggered before block end, exclude hero-damage secrets (e.g. Evasion).
        if frame.opp_hero_damaged_non_lethal {
            self.secret_engine.on_opponent_hero_damaged();
        }
        let Some(eid) = frame.entity_id else {
            return;
        };
        let Some(actor) = self.entities.get(&eid) else {
            return;
        };
        if actor.controller != self.local_player_id {
            return;
        }

        match frame.block_type.as_str() {
            "PLAY" => {
                let ctype = if !actor.card_type.is_empty() {
                    actor.card_type.as_str()
                } else if let Some(info) = card_db.get_by_id(&actor.card_id) {
                    info.card_type.as_str()
                } else {
                    ""
                };
                if ctype == "SPELL" {
                    self.secret_engine.on_player_played_spell();
                } else if ctype == "MINION" {
                    self.secret_engine.on_player_played_minion();
                }
            }
            "ATTACK" => {
                let attacker_is_minion = actor.card_type == "MINION";
                if let Some(tid) = frame.target_id {
                    if let Some(target) = self.entities.get(&tid) {
                        if target.card_type == "HERO" || hero_card_id_to_class(&target.card_id).is_some()
                        {
                            self.secret_engine.on_player_attacked_hero(attacker_is_minion);
                        } else if target.card_type == "MINION" {
                            self.secret_engine
                                .on_player_attacked_minion(attacker_is_minion);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn try_auto_suggest_deck(&mut self, card_db: &CardDb, saved_decks: &[Deck]) {
        if self.active_deck.is_some() || saved_decks.is_empty() {
            return;
        }
        let observed_dbfs: HashSet<u32> = self
            .entities
            .values()
            .filter(|e| {
                e.controller == self.local_player_id
                    && e.creator_id.is_none()
                    && !e.card_id.is_empty()
                    && !is_coin_card(&e.card_id, card_db)
            })
            .filter_map(|e| card_db.get_by_id(&e.card_id).map(|c| c.dbf_id))
            .collect();

        if observed_dbfs.len() < 3 {
            return;
        }

        let mut best: Option<(&Deck, usize)> = None;
        for deck in saved_decks {
            let deck_dbfs: HashSet<u32> = deck
                .cards
                .iter()
                .filter(|c| c.sideboard_owner.is_none())
                .map(|c| c.dbf_id)
                .collect();
            let overlap = observed_dbfs.intersection(&deck_dbfs).count();
            if overlap >= 3 && best.map(|(_, b)| overlap > b).unwrap_or(true) {
                best = Some((deck, overlap));
            }
        }
        if let Some((deck, _)) = best {
            self.suggested_deck = Some((deck.id.clone(), deck.name.clone()));
        }
    }

    fn current_match_key(&self) -> Option<String> {
        let cg_ts = self.current_create_game_ts.as_deref()?;
        let mut players: Vec<(i32, i32)> = self
            .player_entity_ids
            .iter()
            .map(|(&pid, &eid)| (pid, eid))
            .collect();
        players.sort_unstable();
        let players_sig = players
            .into_iter()
            .map(|(pid, eid)| format!("{}:{}", pid, eid))
            .collect::<Vec<_>>()
            .join(",");
        let session = self.log_session_id.as_deref().unwrap_or("");
        Some(format!(
            "s={}|cg={}|ge={}|pe={}",
            session, cg_ts, self.game_entity_id, players_sig
        ))
    }

    fn deterministic_match_id(match_key: &str) -> String {
        fn fnv1a_64(seed: u64, bytes: &[u8]) -> u64 {
            let mut h = seed;
            for &b in bytes {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01B3);
            }
            h
        }
        let h1 = fnv1a_64(0xcbf2_9ce4_8422_2325, match_key.as_bytes());
        let h2 = fnv1a_64(0x8422_2325_cbf2_9ce4, match_key.as_bytes());
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&h1.to_be_bytes());
        bytes[8..].copy_from_slice(&h2.to_be_bytes());
        // RFC 4122 v5/variant bit markers for clean UUID formatting
        bytes[6] = (bytes[6] & 0x0f) | 0x50;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Uuid::from_bytes(bytes).to_string()
    }

    fn finalize_match_record(&mut self, result: String) -> Option<MatchRecord> {
        self.match_recorded = true;
        let match_key = self.current_match_key();
        if let Some(ref key) = match_key {
            if !self.recorded_match_keys.insert(key.clone()) {
                return None;
            }
        }
        let id = match_key
            .as_deref()
            .map(Self::deterministic_match_id)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        Some(self.build_match_record(result, id))
    }

    fn build_match_record(&self, result: String, id: String) -> MatchRecord {
        let opp_pid = if self.local_player_id == 1 { 2 } else { 1 };
        let wall_dur = self
            .started_at
            .map(|s| s.elapsed().as_secs() as i32)
            .unwrap_or(0);
        let duration_sec = match (self.log_clock_secs, self.match_started_log_secs) {
            (Some(now_log), Some(start_log)) if now_log >= start_log => {
                ((now_log - start_log).round() as i32).max(wall_dur)
            }
            _ => wall_dur,
        };
        let played_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        MatchRecord {
            id,
            deck_id: self.active_deck.as_ref().map(|d| d.id.clone()),
            deck_name: self.active_deck.as_ref().map(|d| d.name.clone()),
            player_class: self
                .player_classes
                .get(&self.local_player_id)
                .cloned()
                .or_else(|| self.active_deck.as_ref().map(|d| d.hero_class.clone()))
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            opponent_class: self
                .player_classes
                .get(&opp_pid)
                .cloned()
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            opponent_name: self.player_names.get(&opp_pid).cloned(),
            game_format: self.game_format.clone(),
            result,
            went_first: self
                .first_player_id
                .map(|fpid| fpid == self.local_player_id)
                .unwrap_or(self.went_first),
            turns: (self.turn + 1) / 2,
            duration_sec,
            played_at,
            recording: None,
        }
    }

}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeckPlacement {
    Top,
    Bottom,
    Unknown,
}

fn is_dredge_info(info: &crate::models::CardInfo) -> bool {
    info.mechanics.iter().any(|m| m.eq_ignore_ascii_case("DREDGE"))
        || info
            .referenced_tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case("DREDGE"))
        || info.text.contains("探底")
        || info.text.to_lowercase().contains("dredge")
}

fn is_dredge_source(card_id: &str, card_db: &CardDb) -> bool {
    if card_id.is_empty() {
        return false;
    }
    card_db
        .get_by_id(card_id)
        .map(is_dredge_info)
        .unwrap_or(false)
}

/// Detect cards that let you Discover from your deck and place the unselected options
/// on the bottom of your deck (e.g. Waveshaping / 波涛形塑 `TIME_701`).
fn is_put_others_on_bottom_source(card_id: &str, card_db: &CardDb) -> bool {
    if card_id.is_empty() {
        return false;
    }
    if card_id.eq_ignore_ascii_case("TIME_701") {
        return true;
    }
    if let Some(info) = card_db.get_by_id(card_id) {
        if is_dredge_info(info) {
            return false;
        }
        let lower_name = info.name.to_lowercase();
        if info.name.contains("波涛形塑")
            || info.name.contains("波动形塑")
            || lower_name.contains("waveshaping")
        {
            return true;
        }
        let lower_text = info.text.to_lowercase();
        let zh_match = (info.text.contains("其余")
            || info.text.contains("其他")
            || info.text.contains("剩下"))
            && info.text.contains("牌库底");
        let en_match = (lower_text.contains("the others")
            || lower_text.contains("the rest")
            || lower_text.contains("other cards"))
            && lower_text.contains("bottom");
        return zh_match || en_match;
    }
    false
}

/// Detect Fyrakk the Blazing (火光之龙菲莱克 `FIR_959`), which exclusively casts Fire spells.
fn is_fyrakk_card_id(card_id: &str, card_db: &CardDb) -> bool {
    if card_id.is_empty() {
        return false;
    }
    if card_id.eq_ignore_ascii_case("FIR_959") {
        return true;
    }
    if let Some(info) = card_db.get_by_id(card_id) {
        return info.name.contains("火光之龙菲莱克")
            || info.name.to_lowercase().contains("fyrakk");
    }
    false
}

/// Detect Start-of-Game effect cards (对战开始时 / Start of Game) so opponent reveals during
/// Start-of-Game triggers are tracked inside `opponent_known_deck` rather than leaked in `opponent_hand`.
fn is_start_of_game_card(info: &crate::models::CardInfo) -> bool {
    if crate::models::is_coin_card(&info.card_id, Some(info))
        || matches!(
            info.card_type.to_ascii_uppercase().as_str(),
            "HERO" | "HERO_POWER" | "ENCHANTMENT"
        )
    {
        return false;
    }
    if info.mechanics.iter().any(|m| {
        let u = m.to_ascii_uppercase();
        u == "START_OF_GAME" || u == "START_OF_GAME_KEYWORD"
    }) {
        return true;
    }
    let lower = info.text.to_ascii_lowercase();
    info.text.contains("对战开始时")
        || info.text.contains("对局开始时")
        || lower.contains("start of game")
}

fn is_coin_card(card_id: &str, card_db: &CardDb) -> bool {
    crate::models::is_coin_card(card_id, card_db.get_by_id(card_id))
}

fn resolve_hero_class(card_id: &str, card_db: &CardDb) -> Option<String> {
    if card_id.is_empty() {
        return None;
    }
    let low = card_id.to_ascii_lowercase();
    if !low.ends_with("hp") && !low.ends_with("bp") {
        if let Some(cls) = hero_card_id_to_class(card_id) {
            return Some(cls.to_string());
        }
    }
    if let Some(info) = card_db.get_by_id(card_id) {
        if info.card_type.eq_ignore_ascii_case("HERO")
            && !info.card_class.is_empty()
            && !info.card_class.eq_ignore_ascii_case("NEUTRAL")
        {
            return Some(info.card_class.to_uppercase());
        }
    }
    None
}

fn parse_class_tag_value(val: &str) -> Option<String> {
    let up = val.trim().to_uppercase();
    match up.as_str() {
        "1" | "DEATHKNIGHT" => Some("DEATHKNIGHT".to_string()),
        "2" | "DRUID" => Some("DRUID".to_string()),
        "3" | "HUNTER" => Some("HUNTER".to_string()),
        "4" | "MAGE" => Some("MAGE".to_string()),
        "5" | "PALADIN" => Some("PALADIN".to_string()),
        "6" | "PRIEST" => Some("PRIEST".to_string()),
        "7" | "ROGUE" => Some("ROGUE".to_string()),
        "8" | "SHAMAN" => Some("SHAMAN".to_string()),
        "9" | "WARLOCK" => Some("WARLOCK".to_string()),
        "10" | "WARRIOR" => Some("WARRIOR".to_string()),
        "14" | "DEMONHUNTER" => Some("DEMONHUNTER".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DeckCardEntry;
    use crate::parser::parse_power_line;
    use std::path::PathBuf;

    // Reduced GameState events from three real GAME_RESET blocks. Player names, original
    // timestamps and unrelated entities are deliberately omitted.
    fn replay_events(gs: &mut GameState, db: &CardDb, events: &[&str]) {
        for payload in events {
            let line = format!("D 12:00:00.000 GameState.DebugPrintPower() - {payload}");
            let event = parse_power_line(&line).unwrap_or_else(|| panic!("unparsed {payload}"));
            assert!(gs.apply_event(event, db, &[]).is_none());
        }
    }

    #[test]
    fn rewind_restores_hand_and_history_without_a_bounce_or_new_match() {
        let db = CardDb::new(PathBuf::new(), "zhCN");
        let mut gs = GameState::default();
        replay_events(
            &mut gs,
            &db,
            &[
                "CREATE_GAME",
                "GameEntity EntityID=1",
                "tag=STEP value=MAIN_READY",
                "tag=TURN value=5",
                "FULL_ENTITY - Creating ID=60 CardID=",
                "tag=CONTROLLER value=2",
                "tag=ZONE value=DECK",
                "TAG_CHANGE Entity=60 tag=ZONE value=HAND",
                "TAG_CHANGE Entity=GameEntity tag=TURN value=11",
                "BLOCK_START BlockType=PLAY Entity=60 EffectCardId= EffectIndex=0 Target=0",
                "SHOW_ENTITY - Updating Entity=60 CardID=CORE_EDR_004_2026",
                "tag=CARDTYPE value=MINION",
                "tag=ZONE value=PLAY",
                "tag=REWIND value=1",
                "FULL_ENTITY - Creating ID=160 CardID=",
                "tag=CONTROLLER value=2",
                "tag=CREATOR value=60",
                "tag=ZONE value=HAND",
                "BLOCK_END",
            ],
        );
        let start = gs.started_at;
        assert_eq!(gs.snapshot(&db).opponent_played.len(), 1);
        replay_events(&mut gs, &db, &[
            "BLOCK_START BlockType=GAME_RESET Entity=60 EffectCardId= EffectIndex=-1 Target=0",
            "RESET_GAME",
            "tag=CONTROLLER value=1",
            "tag=TURN value=5",
            "FULL_ENTITY - Updating [entityName=Card id=60 zone=PLAY zonePos=6 cardId=CORE_EDR_004_2026 player=2] CardID=",
            "tag=ZONE value=HAND",
            "tag=CONTROLLER value=2",
            "tag=ZONE_POSITION value=3",
        ]);
        // A poll in the middle of a dump must still see the previous complete state.
        assert_eq!(gs.snapshot(&db).opponent_hand[0].entity_id, 160);
        replay_events(&mut gs, &db, &["BLOCK_END"]);
        let snap = gs.snapshot(&db);
        assert_eq!((gs.turn, gs.started_at), (11, start));
        assert!(!gs.reconnected_match && gs.in_game);
        assert_eq!(snap.opponent_hand.len(), 1);
        let hand = &snap.opponent_hand[0];
        assert_eq!(
            (hand.entity_id, hand.turn_acquired, hand.zone_position),
            (60, 3, 3)
        );
        assert_eq!(hand.origin_kind, "DRAW");
        assert!(hand.revealed_card_id.is_none());
        assert!(snap.opponent_played.is_empty());
        assert!(!gs.entities.contains_key(&160));
        replay_events(
            &mut gs,
            &db,
            &[
                "BLOCK_START BlockType=PLAY Entity=60 EffectCardId= EffectIndex=0 Target=0",
                "SHOW_ENTITY - Updating Entity=60 CardID=CORE_EDR_004_2026",
                "tag=ZONE value=PLAY",
                "tag=USED_REWIND value=1",
                "BLOCK_END",
            ],
        );
        let snap = gs.snapshot(&db);
        assert_eq!(snap.opponent_played[0].count, 1);
        assert!(snap.opponent_hand.is_empty());
    }

    #[test]
    fn cthun_activation_tags_count_skills_once_and_do_not_grant_face_attacks() {
        let db = CardDb::new(PathBuf::new(), "zhCN");
        let mut gs = GameState::default();
        replay_events(
            &mut gs,
            &db,
            &[
                "CREATE_GAME",
                "GameEntity EntityID=1",
                "tag=TURN value=16",
                "FULL_ENTITY - Creating ID=18 CardID=BE_013",
                "tag=CONTROLLER value=1",
                "tag=CARDTYPE value=MINION",
                "tag=ZONE value=PLAY",
                "tag=ATK value=12",
                "tag=ACTIVATABLE_MINION value=1",
                "TAG_CHANGE Entity=18 tag=ACTIVATABLE_MINION_ABILITY_USED_2 value=1",
                "TAG_CHANGE Entity=18 tag=ACTIVATABLE_MINION_ABILITY_USED_2 value=1",
                "TAG_CHANGE Entity=18 tag=EXTRA_ATTACKS_THIS_TURN value=1",
                "TAG_CHANGE Entity=18 tag=ACTIVATABLE_MINION_ABILITY_USED_1 value=1",
                "TAG_CHANGE Entity=GameEntity tag=TURN value=18",
                "TAG_CHANGE Entity=18 tag=EXHAUSTED value=0",
            ],
        );
        let snap = gs.snapshot(&db);
        assert_eq!(snap.player_ready_attack, 0);
        assert_eq!(gs.mechanic_states[&1].cthun_trigger_count, 2);
        replay_events(
            &mut gs,
            &db,
            &[
                "TAG_CHANGE Entity=18 tag=ACTIVATABLE_MINION_ABILITY_USED_4 value=1",
                "BLOCK_START BlockType=PLAY Entity=18 EffectCardId= EffectIndex=0 Target=0",
                "BLOCK_START BlockType=POWER Entity=18 EffectCardId= EffectIndex=0 Target=0",
                "FULL_ENTITY - Creating ID=274 CardID=BE_013t6",
                "tag=CONTROLLER value=1",
                "tag=ZONE value=SETASIDE",
                "TAG_CHANGE Entity=274 tag=ZONE value=PLAY",
                "BLOCK_END",
                "TAG_CHANGE Entity=18 tag=ACTIVATABLE_MINION_ABILITY_USED_3 value=1",
                "BLOCK_END",
            ],
        );
        let snap = gs.snapshot(&db);
        assert_eq!(gs.mechanic_states[&1].cthun_trigger_count, 4);
        assert_eq!(
            snap.player_counters
                .iter()
                .find(|c| c.id == "cthun")
                .unwrap()
                .value,
            "4/4"
        );
        assert_eq!(snap.player_ready_attack, 12);
        assert!(!gs.mechanic_states.contains_key(&2));
    }

    #[test]
    fn redraw_after_mulligan_and_later_bounce_do_not_keep_the_opening_badge() {
        let db = CardDb::new(PathBuf::new(), "zhCN");
        for returned in [
            "TAG_CHANGE Entity=60 tag=ZONE value=DECK",
            "HIDE_ENTITY - Entity=60 tag=ZONE value=DECK",
        ] {
            let mut gs = GameState::default();
            replay_events(
                &mut gs,
                &db,
                &[
                    "CREATE_GAME",
                    "FULL_ENTITY - Creating ID=60 CardID=",
                    "tag=CONTROLLER value=2",
                    "tag=ZONE value=DECK",
                    "TAG_CHANGE Entity=60 tag=ZONE value=HAND",
                ],
            );
            assert!(gs.snapshot(&db).opponent_hand[0].is_mulligan);
            replay_events(
                &mut gs,
                &db,
                &[
                    returned,
                    "TAG_CHANGE Entity=1 tag=TURN value=11",
                    "TAG_CHANGE Entity=60 tag=ZONE value=HAND",
                ],
            );
            let card = &gs.snapshot(&db).opponent_hand[0];
            assert_eq!(card.turn_acquired, 6);
            assert_eq!(card.origin_kind, "DRAW");
            assert!(!card.is_mulligan);
            replay_events(
                &mut gs,
                &db,
                &[
                    "TAG_CHANGE Entity=60 tag=ZONE value=PLAY",
                    "HIDE_ENTITY - Entity=60 tag=ZONE value=HAND",
                    "TAG_CHANGE Entity=60 tag=ZONE value=HAND",
                ],
            );
            let card = &gs.snapshot(&db).opponent_hand[0];
            assert_eq!(card.origin_kind, "BOUNCED");
            assert!(!card.is_mulligan);
        }
    }

    #[test]
    fn interrupted_or_unrelated_reset_cannot_replace_the_live_board() {
        let db = CardDb::new(PathBuf::new(), "zhCN");
        let mut gs = GameState::default();
        replay_events(
            &mut gs,
            &db,
            &[
                "CREATE_GAME",
                "FULL_ENTITY - Creating ID=10 CardID=CORE_EDR_004_2026",
                "tag=CONTROLLER value=1",
                "tag=ZONE value=HAND",
                "BLOCK_START BlockType=PLAY Entity=10 EffectCardId= EffectIndex=0 Target=0",
                "TAG_CHANGE Entity=10 tag=ZONE value=PLAY",
                "BLOCK_END",
                "BLOCK_START BlockType=GAME_RESET Entity=11 EffectCardId= EffectIndex=-1 Target=0",
                "RESET_GAME",
                "FULL_ENTITY - Creating ID=10 CardID=",
                "tag=ZONE value=HAND",
                "BLOCK_END",
            ],
        );
        assert_eq!(gs.entities[&10].zone, "PLAY");
        replay_events(
            &mut gs,
            &db,
            &[
                "BLOCK_START BlockType=GAME_RESET Entity=10 EffectCardId= EffectIndex=-1 Target=0",
                "RESET_GAME",
                "FULL_ENTITY - Creating ID=99 CardID=",
                "tag=ZONE value=HAND",
            ],
        );
        gs.note_power_log_reset();
        replay_events(
            &mut gs,
            &db,
            &["TAG_CHANGE Entity=10 tag=ZONE value=GRAVEYARD"],
        );
        assert_eq!(gs.entities[&10].zone, "GRAVEYARD");
        assert!(!gs.entities.contains_key(&99));
        assert!(gs.before_play.is_none() && gs.reset_dump.is_none());
        assert!(
            parse_power_line("D 12:00:00.000 PowerTaskList.DebugPrintPower() - RESET_GAME")
                .is_none()
        );
    }

    #[test]
    fn activation_is_scoped_to_the_visible_owner_and_cleared_by_transform() {
        let db = CardDb::new(PathBuf::new(), "zhCN");
        let mut gs = GameState::default();
        replay_events(
            &mut gs,
            &db,
            &[
                "CREATE_GAME",
                "FULL_ENTITY - Creating ID=51 CardID=BE_013",
                "tag=CONTROLLER value=2",
                "tag=CARDTYPE value=MINION",
                "tag=ZONE value=PLAY",
                "tag=ATK value=12",
                "tag=ACTIVATABLE_MINION value=1",
                "tag=ACTIVATABLE_MINION_ABILITY_USED_1 value=0",
                "TAG_CHANGE Entity=51 tag=ACTIVATABLE_MINION_ABILITY_USED_3 value=1",
                "TAG_CHANGE Entity=51 tag=EXTRA_ATTACKS_THIS_TURN value=1",
                "FULL_ENTITY - Creating ID=52 CardID=OTHER",
                "tag=CONTROLLER value=1",
                "tag=ACTIVATABLE_MINION_ABILITY_USED_2 value=1",
            ],
        );
        let snap = gs.snapshot(&db);
        assert_eq!(snap.opponent_board_attack, 0);
        assert_eq!(
            snap.opponent_counters
                .iter()
                .find(|c| c.id == "cthun")
                .unwrap()
                .value,
            "1/4"
        );
        assert!(snap.player_counters.iter().all(|c| c.id != "cthun"));
        replay_events(
            &mut gs,
            &db,
            &[
                "CHANGE_ENTITY - Updating Entity=51 CardID=CS2_tk1",
                "tag=ATK value=1",
            ],
        );
        assert_eq!(gs.snapshot(&db).opponent_ready_attack, 1);
        assert!(!gs.entities[&51]
            .tags
            .keys()
            .any(|key| key.starts_with("ACTIVATABLE_MINION")));
    }

    #[test]
    fn test_full_game_state_reconciliation_and_secrets() {
        let db = CardDb::new(PathBuf::from("target/test_cache_gs"), "zhCN");
        let mut gs = GameState::default();
        gs.set_active_deck(Some(Deck {
            id: "mage-1".to_string(),
            name: "测试节奏法".to_string(),
            hero_class: "MAGE".to_string(),
            format: 2,
            deck_code: "AAECtest".to_string(),
            cards: vec![
                DeckCardEntry { dbf_id: 315, count: 2, sideboard_owner: None }, // Fireball
                DeckCardEntry { dbf_id: 662, count: 2, sideboard_owner: None }, // Frostbolt
            ],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));

        let lines = vec![
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 20:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 20:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 20:00:00.004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=HeroMage",
            "D 20:00:00.005 GameState.DebugPrintGame() - PlayerID=2, PlayerName=RexxarBot",
            "D 20:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=4 CardID=HERO_08",
            "D 20:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.0115 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 20:00:00.012 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 20:00:00.013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=5 CardID=HERO_05",
            "D 20:00:00.014 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 20:00:00.0145 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 20:00:00.015 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 20:00:00.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 20:00:00.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.022 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 20:00:00.030 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=10 CardID=CORE_CS2_029",
            "D 20:00:00.031 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 20:00:00.040 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=20 CardID=",
            "D 20:00:00.041 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 20:00:00.042 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 20:00:00.043 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
            "D 20:00:00.050 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=ZONE value=SECRET",
            "D 20:00:00.060 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=PLAYSTATE value=WON",
        ];

        let mut finished_record = None;
        for line in lines {
            if let Some(ev) = parse_power_line(line) {
                if let Some(rec) = gs.apply_event(ev, &db, &[]) {
                    finished_record = Some(rec);
                }
            }
        }

        let snap = gs.snapshot(&db);
        let fireball = snap
            .player_deck
            .iter()
            .find(|c| c.card_id == "CORE_CS2_029")
            .unwrap();
        assert_eq!(fireball.remaining, 1); // 2 initial - 1 drawn
        assert_eq!(snap.active_secrets.len(), 1);
        assert_eq!(snap.active_secrets[0].hero_class, "HUNTER");

        let rec = finished_record.expect("match record should be produced on WON");
        assert_eq!(rec.result, "WIN");
        assert_eq!(rec.player_class, "MAGE");
        assert_eq!(rec.opponent_class, "HUNTER");
    }

    #[test]
    fn test_player2_local_detection_mulligan_and_dynamic_timeouts() {
        let db = CardDb::new(PathBuf::from("target/test_cache_p2"), "zhCN");
        let mut gs = GameState::default();

        let lines = vec![
            "D 21:54:45.341 GameState.DebugPrintPower() - CREATE_GAME",
            "D 21:54:45.341 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 21:54:45.341 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 21:54:45.341 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 21:54:45.341 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=42 CardID=",
            "D 21:54:45.341 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 21:54:45.341 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 21:54:45.341 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=1",
            "D 21:54:45.341 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=42 CardID=CORE_CS2_029",
            "D 21:54:45.341 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 21:54:45.341 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=TIMEOUT value=45",
            "D 21:54:45.341 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=TIMEOUT value=45",
            "D 21:54:45.341 GameState.DebugPrintGame() - PlayerID=1, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 21:54:45.341 GameState.DebugPrintGame() - PlayerID=2, PlayerName=花与剑#51637",
            "D 21:54:45.511 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
            "D 21:54:45.511 GameState.DebugPrintPower() - TAG_CHANGE Entity=csd#51822 tag=MULLIGAN_STATE value=INPUT",
        ];

        for line in lines {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap_mulligan = gs.snapshot(&db);
        assert_eq!(snap_mulligan.player_name, "花与剑#51637");
        assert_eq!(snap_mulligan.opponent_name, "csd#51822");
        assert_eq!(snap_mulligan.phase, "MULLIGAN");
        assert_eq!(snap_mulligan.turn_duration, 75);

        // Transition to Turn 1 MAIN_READY -> 45s
        for line in [
            "D 21:55:17.389 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            "D 21:55:17.389 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=CURRENT_PLAYER value=1",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap_t1 = gs.snapshot(&db);
        assert_eq!(snap_t1.phase, "PLAYING");
        assert_eq!(snap_t1.turn_duration, 45);

        // Turn 2 -> TIMEOUT 55s
        if let Some(ev) = parse_power_line(
            "D 21:55:35.511 GameState.DebugPrintPower() - TAG_CHANGE Entity=花与剑#51637 tag=TIMEOUT value=55",
        ) {
            gs.apply_event(ev, &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).turn_duration, 55);

        // Turn 3 -> TIMEOUT 75s
        if let Some(ev) = parse_power_line(
            "D 21:55:54.465 GameState.DebugPrintPower() - TAG_CHANGE Entity=花与剑#51637 tag=TIMEOUT value=75",
        ) {
            gs.apply_event(ev, &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).turn_duration, 75);
    }

    #[test]
    fn test_start_of_game_reveal_and_mulligan_return_stay_in_deck() {
        let db = CardDb::new(PathBuf::from("target/test_cache_sog"), "zhCN");
        let mut gs = GameState::default();
        gs.set_active_deck(Some(Deck {
            id: "sog-deck".to_string(),
            name: "测试起手效果".to_string(),
            hero_class: "MAGE".to_string(),
            format: 2,
            deck_code: "AAECtest".to_string(),
            cards: vec![
                DeckCardEntry { dbf_id: 315, count: 1, sideboard_owner: None }, // Fireball (Start of Game revealed in DECK)
                DeckCardEntry { dbf_id: 662, count: 1, sideboard_owner: None }, // Frostbolt (Mulliganed back to DECK)
            ],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));

        let lines = vec![
            "D 22:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 22:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 22:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 22:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 22:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 22:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 22:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 22:00:00.013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 22:00:00.014 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 22:00:00.015 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            // Start-of-Game reveal: SHOW_ENTITY while staying in DECK
            "D 22:00:00.020 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=10 CardID=CORE_CS2_029",
            // Drawn into HAND then mulliganed back to DECK
            "D 22:00:00.030 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=11 CardID=CORE_CS2_024",
            "D 22:00:00.031 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 22:00:00.040 GameState.DebugPrintPower() - HIDE_ENTITY - Entity=11 tag=ZONE value=DECK",
        ];

        for line in lines {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap = gs.snapshot(&db);
        let fireball = snap.player_deck.iter().find(|c| c.card_id == "CORE_CS2_029").unwrap();
        let frostbolt = snap.player_deck.iter().find(|c| c.card_id == "CORE_CS2_024").unwrap();
        assert_eq!(fireball.remaining, 1, "Start-of-Game revealed card must remain in deck");
        assert_eq!(frostbolt.remaining, 1, "Mulligan-returned card must be restored to deck");
    }

    #[test]
    fn test_board_attack_calculator_with_windfury_frozen_and_exhausted() {
        let db = CardDb::new(PathBuf::from("target/test_cache_atk"), "zhCN");
        let mut gs = GameState::default();
        let lines = vec![
            "D 23:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 23:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 23:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            // Player 1: 3-atk Windfury minion (ready -> 6), 4-atk Exhausted minion (total +4, ready +0), 5-atk Frozen minion (0)
            "D 23:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=TEST_WF",
            "D 23:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 23:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:00:00.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 23:00:00.014 GameState.DebugPrintPower() -     tag=ATK value=3",
            "D 23:00:00.015 GameState.DebugPrintPower() -     tag=WINDFURY value=1",
            "D 23:00:00.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=TEST_EXH",
            "D 23:00:00.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 23:00:00.022 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:00:00.023 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 23:00:00.024 GameState.DebugPrintPower() -     tag=ATK value=4",
            "D 23:00:00.025 GameState.DebugPrintPower() -     tag=EXHAUSTED value=1",
            "D 23:00:00.030 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=12 CardID=TEST_FRZ",
            "D 23:00:00.031 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 23:00:00.032 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:00:00.033 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 23:00:00.034 GameState.DebugPrintPower() -     tag=ATK value=5",
            "D 23:00:00.035 GameState.DebugPrintPower() -     tag=FROZEN value=1",
            // Player 2: 6-atk minion + 2-atk hero weapon -> 8
            "D 23:00:00.040 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=20 CardID=TEST_OPP",
            "D 23:00:00.041 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:00:00.042 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:00:00.043 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 23:00:00.044 GameState.DebugPrintPower() -     tag=ATK value=6",
            "D 23:00:00.050 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=21 CardID=HERO_05",
            "D 23:00:00.051 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:00:00.052 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:00:00.053 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:00:00.054 GameState.DebugPrintPower() -     tag=ATK value=2",
        ];

        for line in lines {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap = gs.snapshot(&db);
        assert_eq!(snap.player_board_attack, 10);
        assert_eq!(snap.player_ready_attack, 6);
        assert_eq!(snap.opponent_board_attack, 8);
    }

    #[test]
    fn test_game_format_detection_standard_wild_casual() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();

        // Ranked Wild
        for line in [
            "D 23:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:00:00.002 GameState.DebugPrintGame() - GameType=GT_RANKED",
            "D 23:00:00.003 GameState.DebugPrintGame() - FormatType=FT_WILD",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.game_format, "WILD");

        // Casual takes precedence even when FormatType=FT_WILD is present
        for line in [
            "D 23:10:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:10:00.002 GameState.DebugPrintGame() - GameType=GT_CASUAL",
            "D 23:10:00.003 GameState.DebugPrintGame() - FormatType=FT_WILD",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.game_format, "CASUAL");

        // Ranked Standard
        for line in [
            "D 23:20:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:20:00.002 GameState.DebugPrintGame() - GameType=GT_RANKED",
            "D 23:20:00.003 GameState.DebugPrintGame() - FormatType=FT_STANDARD",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.game_format, "STANDARD");
    }

    #[test]
    fn test_opponent_hand_deep_info_and_memory() {
        let db = CardDb::new(PathBuf::from("target/test_cache_oh"), "zhCN");
        let mut gs = GameState::default();
        let lines = vec![
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 20:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 20:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 20:00:00.004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=LocalPlayer",
            "D 20:00:00.005 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 20:00:00.010 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=3",
            // Creator entity: Fire Fly (UNG_020)
            "D 20:00:00.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=30 CardID=UNG_020",
            "D 20:00:00.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 20:00:00.022 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            // Generated opponent hand card with DISPLAYED_CREATOR=30 and revealed then hidden (remembered)
            "D 20:00:00.030 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=31 CardID=UNG_020t1",
            "D 20:00:00.031 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 20:00:00.032 GameState.DebugPrintPower() -     tag=DISPLAYED_CREATOR value=30",
            "D 20:00:00.033 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 20:00:00.034 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
            "D 20:00:00.035 GameState.DebugPrintPower() -     tag=COST value=0",
            "D 20:00:00.036 GameState.DebugPrintPower() -     tag=ATK value=3",
            "D 20:00:00.037 GameState.DebugPrintPower() -     tag=HEALTH value=4",
            // Handbuff enchantment attached to entity 31
            "D 20:00:00.040 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=99 CardID=CORE_CS2_029",
            "D 20:00:00.041 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 20:00:00.042 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 20:00:00.043 GameState.DebugPrintPower() -     tag=CARDTYPE value=ENCHANTMENT",
            "D 20:00:00.044 GameState.DebugPrintPower() -     tag=ATTACHED value=31",
            // Hide entity while keeping it in HAND -> memory must survive
            "D 20:00:00.050 GameState.DebugPrintPower() - HIDE_ENTITY - Entity=31 tag=ZONE value=HAND",
            // Bounced minion from PLAY -> HAND
            "D 20:00:00.060 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=32 CardID=CORE_NEW1_012",
            "D 20:00:00.061 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 20:00:00.062 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 20:00:00.063 GameState.DebugPrintPower() - TAG_CHANGE Entity=32 tag=ZONE value=HAND",
            "D 20:00:00.064 GameState.DebugPrintPower() - TAG_CHANGE Entity=32 tag=ZONE_POSITION value=2",
        ];

        for line in lines {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap = gs.snapshot(&db);
        assert_eq!(snap.opponent_hand.len(), 2);

        let gen = &snap.opponent_hand[0];
        assert_eq!(gen.entity_id, 31);
        assert_eq!(gen.creator_name.as_deref(), Some("火羽精灵"));
        assert_eq!(gen.creator_card_id.as_deref(), Some("UNG_020"));
        assert_eq!(gen.revealed_card_id.as_deref(), Some("UNG_020t1"));
        assert_eq!(gen.base_cost, Some(1));
        assert_eq!(gen.current_cost, Some(0));
        assert_eq!(gen.buff_attack, 2);
        assert_eq!(gen.buff_health, 2);
        assert!(gen.is_buffed);
        assert_eq!(gen.enchantment_names.len(), 1);

        let bounced = &snap.opponent_hand[1];
        assert_eq!(bounced.entity_id, 32);
        assert_eq!(bounced.origin_kind, "BOUNCED");
        assert_eq!(bounced.revealed_card_id.as_deref(), Some("CORE_NEW1_012"));
    }

    #[test]
    fn test_dredge_deck_order_and_shuffle_reset() {
        let db = CardDb::new(PathBuf::from("target/test_cache_dredge"), "zhCN");
        let mut gs = GameState::default();
        let lines = vec![
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 20:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 20:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 20:00:00.004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=HeroMage",
            "D 20:00:00.005 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            // 3 cards in deck
            "D 20:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 20:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 20:00:00.013 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
            "D 20:00:00.014 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 20:00:00.015 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.016 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 20:00:00.017 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
            "D 20:00:00.018 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=12 CardID=",
            "D 20:00:00.019 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.020 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 20:00:00.021 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=3",
            // Dredge choice reveals IDs 10 and 11 at bottom of deck
            "D 20:00:01.000 GameState.DebugPrintEntityChoices() - id=1 Player=HeroMage TaskList=5 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 20:00:01.001 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=火球术 id=10 zone=DECK zonePos=1 cardId=CORE_CS2_029 player=1]",
            "D 20:00:01.002 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=寒冰箭 id=11 zone=DECK zonePos=2 cardId=CORE_CS2_024 player=1]",
            // Player picks 10 -> moved to top (ZONE_POSITION=3 == deck_size)
            "D 20:00:02.000 GameState.DebugPrintEntitiesChosen() - id=1 Player=HeroMage EntitiesCount=1",
            "D 20:00:02.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=10 tag=ZONE_POSITION value=3",
        ];

        for line in lines {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap1 = gs.snapshot(&db);
        assert_eq!(snap1.player_deck_top.len(), 1);
        assert_eq!(snap1.player_deck_top[0].card_id, "CORE_CS2_029");
        assert_eq!(snap1.player_deck_bottom.len(), 1);
        assert_eq!(snap1.player_deck_bottom[0].card_id, "CORE_CS2_024");

        // Drawing entity 10 removes it from known_top
        if let Some(ev) = parse_power_line(
            "D 20:00:03.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=10 tag=ZONE value=HAND",
        ) {
            gs.apply_event(ev, &db, &[]);
        }
        let snap2 = gs.snapshot(&db);
        assert!(snap2.player_deck_top.is_empty());
        assert_eq!(snap2.player_deck_bottom.len(), 1);

        // SHUFFLE_DECK clears known_bottom as well
        if let Some(ev) = parse_power_line(
            "D 20:00:04.000 GameState.DebugPrintPower() - SHUFFLE_DECK PlayerID=1",
        ) {
            gs.apply_event(ev, &db, &[]);
        }
        let snap3 = gs.snapshot(&db);
        assert!(snap3.player_deck_top.is_empty());
        assert!(snap3.player_deck_bottom.is_empty());
    }

    #[test]
    fn test_highlander_plagues_graveyard_sideboard_and_e2e_deep_stream() {
        let db = CardDb::new(PathBuf::from("target/test_cache_e2e"), "zhCN");
        let mut gs = GameState::default();
        // Singleton Highlander deck with Reno (WW_0700, 100253) + E.T.C. (90749) with Fireball (315) sideboard
        gs.set_active_deck(Some(Deck {
            id: "hl-mage".to_string(),
            name: "宇宙法".to_string(),
            hero_class: "MAGE".to_string(),
            format: 2,
            deck_code: "AAEC".to_string(),
            cards: vec![
                DeckCardEntry { dbf_id: 100253, count: 1, sideboard_owner: None },
                DeckCardEntry { dbf_id: 90749, count: 1, sideboard_owner: None },
                DeckCardEntry { dbf_id: 662, count: 1, sideboard_owner: None },
                DeckCardEntry { dbf_id: 315, count: 1, sideboard_owner: Some(90749) },
            ],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));

        // Step 1: Game starts in Casual Standard (GT_CASUAL + FT_STANDARD -> Standard card pool!)
        for line in [
            "D 21:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 21:00:00.001 GameState.DebugPrintGame() - GameType=GT_CASUAL",
            "D 21:00:00.002 GameState.DebugPrintGame() - FormatType=FT_STANDARD",
            "D 21:00:00.003 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 21:00:00.004 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 21:00:00.005 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 21:00:00.006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Alice#1234",
            "D 21:00:00.007 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 21:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=4 CardID=HERO_08",
            "D 21:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:00:00.012 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 21:00:00.013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=5 CardID=HERO_11",
            "D 21:00:00.014 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 21:00:00.015 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.game_format, "CASUAL");
        assert!(gs.is_standard_card_pool());

        let snap_init = gs.snapshot(&db);
        assert!(snap_init.deck_status.is_highlander_deck);
        assert!(!snap_init.deck_status.has_duplicates);
        assert_eq!(snap_init.player_sideboards.len(), 1);
        assert_eq!(snap_init.player_sideboards[0].cards[0].remaining, 1);

        // Step 2: Opponent shuffles 2 Frost Plagues (TTN_454t) into Player 1's deck -> Highlander breaks!
        for line in [
            "D 21:01:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=TTN_454t",
            "D 21:01:00.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:01:00.003 GameState.DebugPrintPower() -     tag=CREATOR value=5",
            "D 21:01:00.004 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 21:01:00.005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=51 CardID=TTN_454t",
            "D 21:01:00.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:01:00.007 GameState.DebugPrintPower() -     tag=CREATOR value=5",
            "D 21:01:00.008 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap_plague = gs.snapshot(&db);
        assert!(snap_plague.deck_status.has_duplicates);
        assert_eq!(snap_plague.deck_status.duplicates[0].card_id, "TTN_454t");
        assert_eq!(snap_plague.deck_status.duplicates[0].count, 2);

        // Step 3: Player takes Fireball from E.T.C. sideboard -> sideboard remaining becomes 0
        for line in [
            "D 21:01:30.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=60 CardID=ETC_080",
            "D 21:01:30.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:01:30.003 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 21:01:30.004 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=61 CardID=CORE_CS2_029",
            "D 21:01:30.005 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:01:30.006 GameState.DebugPrintPower() -     tag=CREATOR value=60",
            "D 21:01:30.007 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.snapshot(&db).player_sideboards[0].cards[0].remaining, 0);

        // Step 4: Four distinct Graveyard categories (no cross-contamination)
        for line in [
            // 4a. Dead minion (PLAY -> GRAVEYARD)
            "D 21:02:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=70 CardID=CORE_EX1_012",
            "D 21:02:00.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:02:00.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 21:02:00.004 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 21:02:00.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=70 tag=ZONE value=GRAVEYARD",
            // 4b. Cast spell (HAND -> GRAVEYARD inside PLAY block)
            "D 21:02:01.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=71 CardID=CORE_CS2_024",
            "D 21:02:01.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:02:01.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 21:02:01.004 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 21:02:01.005 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=71 EffectCardId=0 EffectIndex=0 Target=0",
            "D 21:02:01.006 GameState.DebugPrintPower() - TAG_CHANGE Entity=71 tag=ZONE value=GRAVEYARD",
            "D 21:02:01.007 GameState.DebugPrintPower() - BLOCK_END",
            // 4c. Discarded card (HAND -> GRAVEYARD with DISCARDED=1)
            "D 21:02:02.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=72 CardID=CORE_CS2_023",
            "D 21:02:02.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:02:02.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 21:02:02.004 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 21:02:02.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=72 tag=DISCARDED value=1",
            "D 21:02:02.006 GameState.DebugPrintPower() - TAG_CHANGE Entity=72 tag=ZONE value=GRAVEYARD",
            // 4d. Burned card (DECK -> GRAVEYARD)
            "D 21:02:03.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=73 CardID=CORE_CS2_032",
            "D 21:02:03.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:02:03.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 21:02:03.004 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 21:02:03.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=73 tag=ZONE value=GRAVEYARD",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let gy = gs.snapshot(&db).player_graveyard;
        assert_eq!(gy.dead_minions.len(), 1);
        assert_eq!(gy.dead_minions[0].card_id, "CORE_EX1_012");
        assert_eq!(gy.cast_spells.len(), 1);
        assert_eq!(gy.cast_spells[0].card_id, "CORE_CS2_024");
        assert_eq!(gy.discarded_cards.len(), 1);
        assert_eq!(gy.discarded_cards[0].card_id, "CORE_CS2_023");
        assert_eq!(gy.burned_cards.len(), 1);
        assert_eq!(gy.burned_cards[0].card_id, "CORE_CS2_032");

        // Step 5: Live Discover choice does NOT auto-pop active_discover_pool (player is already
        // locked into 3 choices); on-demand hover preview uses query_discover_pool directly.
        for line in [
            "D 21:03:00.001 GameState.DebugPrintEntityChoices() - id=9 Player=Alice#1234 TaskList=99 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 21:03:00.002 GameState.DebugPrintEntityChoices() -   Source=[entityName=魔杖窃贼 id=80 zone=PLAY zonePos=1 cardId=SCH_350 player=1]",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert!(
            gs.snapshot(&db).active_discover_pool.is_none(),
            "local 3-choice screen must not auto-pop active_discover_pool"
        );
        let pool = crate::discover_pool::query_discover_pool(
            "SCH_350",
            "ROGUE",
            gs.is_standard_card_pool(),
            &db,
        )
        .expect("on-demand discover pool query should succeed");
        assert!(pool.is_standard_pool, "Casual + FT_STANDARD must use Standard discover pool");
        assert!(!pool.candidates.iter().any(|c| c.card_id == "EX1_295"));

        if let Some(ev) = parse_power_line(
            "D 21:03:03.000 GameState.DebugPrintEntitiesChosen() - id=9 Player=Alice#1234 EntitiesCount=1",
        ) {
            gs.apply_event(ev, &db, &[]);
        }
        assert!(gs.snapshot(&db).active_discover_pool.is_none());

        // Step 6: Game completes -> MatchRecord emitted
        let rec = gs
            .apply_event(
                parse_power_line(
                    "D 21:04:00.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=PLAYSTATE value=WON",
                )
                .unwrap(),
                &db,
                &[],
            )
            .expect("match record should be emitted");
        assert_eq!(rec.result, "WIN");
        assert_eq!(rec.game_format, "CASUAL");
    }

    #[test]
    fn test_in_game_reconnect_preserves_identity_and_records_match() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();

        // 1. Initial match start where local player is Player 2 ("MyTag#8888")
        for line in [
            "D 13:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 13:00:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 13:00:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 13:00:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 13:00:00.005 GameState.DebugPrintGame() - GameType=GT_RANKED",
            "D 13:00:00.006 GameState.DebugPrintGame() - FormatType=FT_WILD",
            "D 13:00:00.007 GameState.DebugPrintGame() - PlayerID=1, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 13:00:00.008 GameState.DebugPrintGame() - PlayerID=2, PlayerName=MyTag#8888",
            "D 13:00:05.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=Opponent#9999 tag=MULLIGAN_STATE value=INPUT",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.local_player_id, 2);
        assert_eq!(gs.game_format, "WILD");
        assert!(!gs.match_recorded);

        // 2. Transient reconnect LoadingScreen scene (RESET / LOGIN) must NOT wipe in_game
        gs.set_scene("RESET".to_string());
        assert!(gs.in_game);
        gs.set_scene("LOGIN".to_string());
        assert!(gs.in_game);

        // 3. Reconnect emits a SECOND CREATE_GAME mid-match WITHOUT re-sending PlayerNameMapping or FormatType
        for line in [
            "D 13:05:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 13:05:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 13:05:00.003 GameState.DebugPrintPower() -         tag=TURN value=12",
            "D 13:05:00.004 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 13:05:00.005 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert_eq!(gs.local_player_id, 2);
        assert_eq!(gs.game_format, "WILD");
        assert!(gs.in_game);

        // 4. Match ends with BattleTag PLAYSTATE -> must resolve via preserved names and emit MatchRecord!
        let rec = gs
            .apply_event(
                parse_power_line(
                    "D 13:08:00.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=MyTag#8888 tag=PLAYSTATE value=WON",
                )
                .unwrap(),
                &db,
                &[],
            )
            .expect("match record MUST be emitted after reconnect");
        assert_eq!(rec.result, "WIN");
        assert_eq!(rec.game_format, "WILD");
        assert_eq!(rec.opponent_name.as_deref(), Some("Opponent#9999"));
        assert!(gs.match_recorded);
    }

    #[test]
    fn test_state_complete_fallback_records_match_from_opponent_playstate() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 13:10:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 13:10:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 13:10:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 13:10:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 13:10:00.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Me#1111",
            "D 13:10:00.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            // Suppose only opponent's PLAYSTATE=LOST was resolved, local player's was missed:
            "D 13:12:00.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=PLAYSTATE value=LOST",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        assert!(!gs.match_recorded);

        // STATE=COMPLETE must still emit WIN via opponent playstate fallback!
        let rec = gs
            .apply_event(
                parse_power_line(
                    "D 13:12:00.500 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE",
                )
                .unwrap(),
                &db,
                &[],
            )
            .expect("STATE=COMPLETE fallback must emit match record");
        assert_eq!(rec.result, "WIN");
        assert!(gs.match_recorded);
    }

    #[test]
    fn test_arcane_seal_cthun_choice_and_no_turn0_opponent_herald_false_positive() {
        let mut db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        // Inject mock cards matching real zhCN names for Arcane Seal & 4 C'Thun abilities
        let make = |dbf: u32, cid: &str, name: &str, cost: i32, ctype: &str, text: &str| {
            crate::models::CardInfo {
                dbf_id: dbf,
                card_id: cid.to_string(),
                name: name.to_string(),
                cost,
                card_class: "NEUTRAL".to_string(),
                rarity: "EPIC".to_string(),
                card_type: ctype.to_string(),
                text: text.to_string(),
                attack: None,
                health: None,
                set: "BLACK_EMPIRE".to_string(),
                mechanics: Vec::new(),
                collectible: true,
                spell_school: None,
                races: Vec::new(),
                classes: Vec::new(),
                referenced_tags: Vec::new(),
                ..Default::default()
            }
        };
        db.insert_card_for_test(make(
            50001,
            "RBE_ARCANE_SEAL",
            "奥术封印",
            4,
            "SPELL",
            "获得一个空的法力水晶。如果你的套牌中有克苏恩，选择并触发一项它的技能。",
        ));
        db.insert_card_for_test(make(50002, "RBE_CTHUN_1", "克苏恩的愤怒", 0, "SPELL", "造成6点伤害"));
        db.insert_card_for_test(make(50003, "RBE_CTHUN_2", "克苏恩的领域", 0, "SPELL", "获得+2/+2"));
        db.insert_card_for_test(make(50004, "RBE_CTHUN_3", "克苏恩的凝视", 0, "SPELL", "吸血"));
        db.insert_card_for_test(make(50005, "RBE_CTHUN_4", "克苏恩的仆从", 0, "SPELL", "嘲讽"));

        let mut gs = GameState::default();
        for line in [
            "D 14:50:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 14:50:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 14:50:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 14:50:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            // Turn-0 internal Hearthstone tag containing HERALD with enum value 8 -> MUST NOT trigger Herald counter!
            "D 14:50:00.005 GameState.DebugPrintPower() -         tag=HERALD_COLOSSAL_TYPE value=8",
            "D 14:50:00.006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 14:50:00.007 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        // At Turn 0, opponent must have ZERO counters!
        let snap0 = gs.snapshot(&db);
        assert!(
            snap0.opponent_counters.is_empty(),
            "opponent counters must be empty at Turn 0, got: {:?}",
            snap0.opponent_counters
        );

        // Enter main gameplay phase, then player plays Arcane Seal: Hearthstone creates all 4 C'Thun abilities in SETASIDE, then player picks ONLY 101!
        for line in [
            "D 14:50:30.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            "D 14:51:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=55 CardID=RBE_ARCANE_SEAL",
            "D 14:51:00.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 14:51:00.003 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 14:51:00.004 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 14:51:00.010 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=奥术封印 id=55 zone=HAND zonePos=1 cardId=RBE_ARCANE_SEAL player=1] EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=0 Target=0 SubOption=-1",
            "D 14:51:00.011 GameState.DebugPrintPower() - TAG_CHANGE Entity=55 tag=ZONE value=PLAY",
            "D 14:51:00.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=101 CardID=RBE_CTHUN_1",
            "D 14:51:00.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 14:51:00.022 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 14:51:00.023 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=102 CardID=RBE_CTHUN_2",
            "D 14:51:00.024 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 14:51:00.025 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 14:51:00.026 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=103 CardID=RBE_CTHUN_3",
            "D 14:51:00.027 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 14:51:00.028 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 14:51:00.029 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=104 CardID=RBE_CTHUN_4",
            "D 14:51:00.030 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 14:51:00.031 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            // Player picks ONLY entity 101 (Wrath of C'Thun), logged by both SendChoices & DebugPrintEntitiesChosen,
            // plus a spawned 5th entity (105) in PLAY representing the resolved effect -> MUST count ONCE!
            "D 14:51:02.001 GameState.SendChoices() - id=5 ChoiceType=GENERAL",
            "D 14:51:02.002 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=克苏恩的愤怒 id=101 zone=SETASIDE zonePos=0 cardId=RBE_CTHUN_1 player=1]",
            "D 14:51:02.010 GameState.DebugPrintEntitiesChosen() - id=5 Player=Local#1111 EntitiesCount=1",
            "D 14:51:02.011 GameState.DebugPrintEntitiesChosen() -   Entities[0]=[entityName=克苏恩的愤怒 id=101 zone=SETASIDE zonePos=0 cardId=RBE_CTHUN_1 player=1]",
            "D 14:51:02.015 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=105 CardID=RBE_CTHUN_1",
            "D 14:51:02.016 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 14:51:02.017 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 14:51:02.020 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap1 = gs.snapshot(&db);
        let cthun = snap1
            .player_counters
            .iter()
            .find(|c| c.id == "cthun")
            .expect("C'Thun counter should appear after playing Arcane Seal");
        assert_eq!(cthun.value, "1/4", "Only 1 of 4 abilities was chosen!");
        assert_eq!(cthun.sub_text.as_deref(), Some("怒"));
        assert!(
            cthun.details.iter().any(|d| d.contains("累计触发：1 次")),
            "Must count exactly 1 trigger (deduplicated across SendChoices, DebugPrintEntitiesChosen & spawned PLAY entity): {:?}",
            cthun.details
        );

        // Opponent plays hidden choice, then chosen Domain of C'Thun resolves into PLAY -> opponent counter appears as 1/4
        for line in [
            "D 14:52:00.001 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=70 EffectCardId=RBE_ARCANE_SEAL EffectIndex=0 Target=0 SubOption=-1",
            "D 14:52:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=205 CardID=RBE_CTHUN_2",
            "D 14:52:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 14:52:00.012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 14:52:00.020 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap2 = gs.snapshot(&db);
        let opp_cthun = snap2
            .opponent_counters
            .iter()
            .find(|c| c.id == "cthun")
            .expect("Opponent C'Thun counter should appear after opponent triggers an ability");
        assert_eq!(opp_cthun.value, "1/4");
        assert_eq!(opp_cthun.sub_text.as_deref(), Some("域"));
    }

    #[test]
    fn test_ultraxion_double_battlecry_herald_and_deathwing_discount() {
        let mut db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let make = |dbf: u32, cid: &str, name: &str, cost: i32, ctype: &str, text: &str| {
            crate::models::CardInfo {
                dbf_id: dbf,
                card_id: cid.to_string(),
                name: name.to_string(),
                cost,
                card_class: "NEUTRAL".to_string(),
                rarity: "LEGENDARY".to_string(),
                card_type: ctype.to_string(),
                text: text.to_string(),
                attack: None,
                health: None,
                set: "CATACLYSM".to_string(),
                mechanics: vec!["BATTLECRY".to_string(), "HERALD".to_string()],
                collectible: true,
                spell_school: None,
                races: Vec::new(),
                classes: Vec::new(),
                referenced_tags: Vec::new(),
                ..Default::default()
            }
        };
        db.insert_card_for_test(make(
            60001,
            "CAT_HERALD_1",
            "末世特使",
            3,
            "MINION",
            "战吼：兆示你的巨型随从。",
        ));
        db.insert_card_for_test(make(
            60002,
            "CAT_ULTRAXION",
            "奥卓克希昂",
            6,
            "MINION",
            "战吼：兆示你的巨型随从。使死亡之翼的法力值消耗减少（1）点。（随兆示的次数提升！）",
        ));
        db.insert_card_for_test(make(
            60003,
            "CAT_DEATHWING",
            "灭世者死亡之翼",
            10,
            "HERO",
            "战吼：选择并施放灾变。",
        ));

        let mut gs = GameState::default();
        for line in [
            "D 15:40:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:40:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 15:40:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 15:40:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 15:40:00.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 15:40:00.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Opponent#2222",
            "D 15:40:10.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            // 1. Play 1 regular Herald minion (single Battlecry -> 1 POWER block -> must count ONCE!)
            "D 15:41:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=40 CardID=CAT_HERALD_1",
            "D 15:41:00.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 15:41:00.003 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 15:41:00.004 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 15:41:01.001 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=末世特使 id=40 zone=HAND zonePos=1 cardId=CAT_HERALD_1 player=1] EffectCardId= EffectIndex=0 Target=0 SubOption=-1",
            "D 15:41:01.002 GameState.DebugPrintPower() - TAG_CHANGE Entity=40 tag=ZONE value=PLAY",
            "D 15:41:01.003 GameState.DebugPrintPower() - BLOCK_START BlockType=POWER Entity=[entityName=末世特使 id=40 zone=PLAY zonePos=1 cardId=CAT_HERALD_1 player=1] EffectCardId= EffectIndex=0 Target=0 SubOption=-1",
            "D 15:41:01.004 GameState.DebugPrintPower() - BLOCK_END",
            "D 15:41:01.005 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap1 = gs.snapshot(&db);
        let h1 = snap1.player_counters.iter().find(|c| c.id == "herald").unwrap();
        assert_eq!(h1.value, "1次", "Single Battlecry Herald must count exactly once");

        // 2. Play Ultraxion with DOUBLE Battlecry (2 sibling POWER blocks -> +2 Heralds [total 3], -2 + -3 = -5 Deathwing discount!)
        for line in [
            "D 15:42:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=CAT_ULTRAXION",
            "D 15:42:00.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 15:42:00.003 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 15:42:00.004 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 15:42:01.001 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=奥卓克希昂 id=50 zone=HAND zonePos=1 cardId=CAT_ULTRAXION player=1] EffectCardId= EffectIndex=0 Target=0 SubOption=-1",
            "D 15:42:01.002 GameState.DebugPrintPower() - TAG_CHANGE Entity=50 tag=ZONE value=PLAY",
            "D 15:42:01.003 GameState.DebugPrintPower() - BLOCK_START BlockType=POWER Entity=[entityName=奥卓克希昂 id=50 zone=PLAY zonePos=1 cardId=CAT_ULTRAXION player=1] EffectCardId= EffectIndex=0 Target=0 SubOption=-1",
            "D 15:42:01.004 GameState.DebugPrintPower() - BLOCK_END",
            "D 15:42:01.005 GameState.DebugPrintPower() - BLOCK_START BlockType=POWER Entity=[entityName=奥卓克希昂 id=50 zone=PLAY zonePos=1 cardId=CAT_ULTRAXION player=1] EffectCardId= EffectIndex=0 Target=0 SubOption=-1",
            "D 15:42:01.006 GameState.DebugPrintPower() - BLOCK_END",
            "D 15:42:01.007 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap2 = gs.snapshot(&db);
        let h2 = snap2.player_counters.iter().find(|c| c.id == "herald").unwrap();
        let dw2 = snap2
            .player_counters
            .iter()
            .find(|c| c.id == "deathwing_discount")
            .unwrap();
        assert_eq!(h2.value, "3次", "Double Battlecry Ultraxion should add +2 Heralds (1 -> 3)");
        assert_eq!(dw2.value, "-5费", "Double Battlecry Ultraxion after 1 Herald should reduce Deathwing by 2 + 3 = 5");
        assert_eq!(dw2.sub_text.as_deref(), Some("现5费"));

        // 3. Drawing Deathwing with COST arriving BEFORE CONTROLLER must still sync exact live COST
        for line in [
            "D 15:43:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=60 CardID=CAT_DEATHWING",
            "D 15:43:00.002 GameState.DebugPrintPower() -     tag=COST value=4",
            "D 15:43:00.003 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 15:43:00.004 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap3 = gs.snapshot(&db);
        let dw3 = snap3
            .player_counters
            .iter()
            .find(|c| c.id == "deathwing_discount")
            .unwrap();
        assert_eq!(dw3.value, "-6费");
        assert_eq!(dw3.sub_text.as_deref(), Some("现4费"));
    }

    #[test]
    fn test_a1_transform_two_copies_into_other_deck_card_reshuffle_generated_and_stolen() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        gs.set_active_deck(Some(Deck {
            id: "deck-a1".into(),
            name: "Deck A1".into(),
            hero_class: "MAGE".into(),
            format: 2,
            deck_code: String::new(),
            cards: vec![
                crate::models::DeckCardEntry {
                    dbf_id: 315, // CORE_CS2_029 Fireball x2
                    count: 2,
                    sideboard_owner: None,
                },
                crate::models::DeckCardEntry {
                    dbf_id: 662, // CORE_CS2_024 Frostbolt x1
                    count: 1,
                    sideboard_owner: None,
                },
            ],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));

        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 12:00:00.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.007 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.008 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 12:00:00.009 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.010 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.011 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=12 CardID=",
            "D 12:00:00.012 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.013 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            // Draw Fireball #1 (ID=10)
            "D 12:00:01.001 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=10 CardID=CORE_CS2_029",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            // Transform ID=10 in hand into Frostbolt (which is also in our deck!)
            "D 12:00:02.001 GameState.DebugPrintPower() - CHANGE_ENTITY - Updating Entity=10 CardID=CORE_CS2_024",
            // Create a generated copy of Fireball in hand (must NOT deduct base Fireball #2!)
            "D 12:00:02.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=CORE_CS2_029",
            "D 12:00:02.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:02.012 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 12:00:02.013 GameState.DebugPrintPower() -     tag=CREATOR value=10",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }

        let snap1 = gs.snapshot(&db);
        let fb1 = snap1.player_deck.iter().find(|c| c.card_id == "CORE_CS2_029" && !c.generated).unwrap();
        let fr1 = snap1.player_deck.iter().find(|c| c.card_id == "CORE_CS2_024" && !c.generated).unwrap();
        assert_eq!(fb1.remaining, 1, "Fireball #1 transformed into Frostbolt must stay deducted");
        assert_eq!(fr1.remaining, 1, "Frostbolt in deck must NOT be deducted by transformed Fireball");
        assert_eq!(snap1.player_deck_count, 2);

        // Draw Fireball #2 (ID=11), reshuffle it back to DECK (untransformed), then draw again
        for line in [
            "D 12:00:03.001 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=11 CardID=CORE_CS2_029",
            "D 12:00:03.002 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(
            gs.snapshot(&db)
                .player_deck
                .iter()
                .find(|c| c.card_id == "CORE_CS2_029" && !c.generated)
                .unwrap()
                .remaining,
            0
        );

        // Reshuffle untransformed Fireball #2 back into DECK -> remaining returns to 1
        gs.apply_event(
            parse_power_line("D 12:00:04.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=11 tag=ZONE value=DECK").unwrap(),
            &db,
            &[],
        );
        assert_eq!(
            gs.snapshot(&db)
                .player_deck
                .iter()
                .find(|c| c.card_id == "CORE_CS2_029" && !c.generated)
                .unwrap()
                .remaining,
            1
        );

        // Opponent steals Fireball #2 from our deck -> controller becomes 2, must deduct again
        gs.apply_event(
            parse_power_line("D 12:00:05.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=11 tag=CONTROLLER value=2").unwrap(),
            &db,
            &[],
        );
        assert_eq!(
            gs.snapshot(&db)
                .player_deck
                .iter()
                .find(|c| c.card_id == "CORE_CS2_029" && !c.generated)
                .unwrap()
                .remaining,
            0
        );
    }

    #[test]
    fn test_a2_reconnect_reconciles_hand_and_ignores_generated_copy() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        gs.set_active_deck(Some(Deck {
            id: "deck-a2".into(),
            name: "Deck A2".into(),
            hero_class: "MAGE".into(),
            format: 2,
            deck_code: String::new(),
            cards: vec![crate::models::DeckCardEntry {
                dbf_id: 315, // CORE_CS2_029 Fireball x2
                count: 2,
                sideboard_owner: None,
            }],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));
        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 12:00:00.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.007 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.008 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 12:00:00.009 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.010 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:01.001 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=10 CardID=CORE_CS2_029",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).player_deck[0].remaining, 1);

        // Reconnect: ID=10 is in HAND (original), ID=11 is in DECK, ID=50 is generated copy in HAND
        gs.set_scene("RESET".into());
        for line in [
            "D 12:00:10.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:10.002 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=CORE_CS2_029",
            "D 12:00:10.003 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:10.004 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 12:00:10.005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 12:00:10.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:10.007 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:10.008 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=CORE_CS2_029",
            "D 12:00:10.009 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:10.010 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 12:00:10.011 GameState.DebugPrintPower() -     tag=CREATOR value=10",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let snap = gs.snapshot(&db);
        assert_eq!(snap.player_deck[0].remaining, 1);
        assert_eq!(snap.player_deck_count, 1);
    }

    #[test]
    fn test_c4_face_attack_rush_charge_cant_attack_heroes_windfury_and_taunt() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            "D 12:00:00.006 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3",
            // 1) Freshly played Rush minion (ATK=5, RUSH=1, JUST_PLAYED=1, EXHAUSTED=0) -> 0 ready face, +5 total
            "D 12:00:01.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=TEST_RUSH",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.003 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.004 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.005 GameState.DebugPrintPower() -     tag=ATK value=5",
            "D 12:00:01.006 GameState.DebugPrintPower() -     tag=RUSH value=1",
            "D 12:00:01.007 GameState.DebugPrintPower() -     tag=JUST_PLAYED value=1",
            // 2) Freshly played Charge minion (ATK=4, CHARGE=1, JUST_PLAYED=1) -> +4 ready face, +4 total
            "D 12:00:01.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=TEST_CHG",
            "D 12:00:01.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.014 GameState.DebugPrintPower() -     tag=ATK value=4",
            "D 12:00:01.015 GameState.DebugPrintPower() -     tag=CHARGE value=1",
            "D 12:00:01.016 GameState.DebugPrintPower() -     tag=JUST_PLAYED value=1",
            // 3) CANT_ATTACK_HEROES minion (ATK=10) -> 0 ready, 0 total
            "D 12:00:01.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=12 CardID=TEST_NOFACE",
            "D 12:00:01.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.022 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.023 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.024 GameState.DebugPrintPower() -     tag=ATK value=10",
            "D 12:00:01.025 GameState.DebugPrintPower() -     tag=CANT_ATTACK_HEROES value=1",
            // 4) Windfury minion that already attacked once (ATK=3, WINDFURY=1, NUM_ATTACKS_THIS_TURN=1) -> +3 ready, +6 total
            "D 12:00:01.030 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=13 CardID=TEST_WF1",
            "D 12:00:01.031 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.032 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.033 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.034 GameState.DebugPrintPower() -     tag=ATK value=3",
            "D 12:00:01.035 GameState.DebugPrintPower() -     tag=WINDFURY value=1",
            "D 12:00:01.036 GameState.DebugPrintPower() -     tag=NUM_ATTACKS_THIS_TURN value=1",
            // 5) Opponent Taunt minion
            "D 12:00:01.040 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=20 CardID=TEST_TAUNT",
            "D 12:00:01.041 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.042 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.043 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.044 GameState.DebugPrintPower() -     tag=ATK value=2",
            "D 12:00:01.045 GameState.DebugPrintPower() -     tag=TAUNT value=1",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let snap = gs.snapshot(&db);
        assert_eq!(snap.player_ready_attack, 7, "Charge(4) + Windfury remaining swing(3) = 7");
        assert_eq!(snap.player_board_attack, 15, "Rush(5) + Charge(4) + Windfury(6) = 15 (CANT_ATTACK_HEROES excluded)");
        let payload = serde_json::to_value(&snap).unwrap();
        assert!(payload.get("opponentHasTaunt").is_none());
        assert!(payload.get("playerHasTaunt").is_none());
    }

    #[test]
    fn test_c2_log_timestamp_recovery_across_midnight_and_c5_evasion_exclusion() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        let feed_ts = |g: &mut GameState, line: &str| -> Option<MatchRecord> {
            if let Some(tod) = crate::parser::parse_log_timestamp_secs(line) {
                g.observe_log_timestamp(tod);
            }
            let ev = parse_power_line(line).unwrap();
            g.apply_event(ev, &db, &[])
        };

        for line in [
            "D 23:55:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:55:00.001 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 23:55:00.002 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 23:55:00.003 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 23:55:00.004 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=64 CardID=HERO_03",
            "D 23:55:00.005 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:55:00.006 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:55:00.007 GameState.DebugPrintPower() -     tag=HEALTH value=30",
            "D 23:55:00.008 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=HERO_ENTITY value=64",
            "D 23:55:00.009 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            // Opponent Rogue plays a secret (Wild pool includes Evasion CORE_LOOT_214 / LOOT_214)
            "D 23:56:00.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=70 CardID=",
            "D 23:56:00.001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:56:00.002 GameState.DebugPrintPower() -     tag=ZONE value=SECRET",
            // Player deals non-lethal damage to opponent hero inside a PLAY block without triggering secret
            "D 23:57:00.000 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=10 EffectCardId= EffectIndex=0 Target=64 SubOption=-1",
            "D 23:57:00.100 GameState.DebugPrintPower() - TAG_CHANGE Entity=64 tag=DAMAGE value=3",
            "D 23:57:00.200 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            feed_ts(&mut gs, line);
        }

        // Evasion (LOOT_214 / CORE_LOOT_214) must be excluded if present in Rogue secret candidates
        let sec_snap = gs.snapshot(&db);
        if let Some(group) = sec_snap.active_secrets.first() {
            for cand in &group.candidates {
                if cand.card_id == "LOOT_214" || cand.card_id == "CORE_LOOT_214" {
                    assert!(cand.excluded, "Non-lethal hero damage must exclude Evasion");
                }
            }
        }

        // Game ends after midnight at 00:03:00 -> 8 minutes = 480 seconds elapsed!
        let rec = feed_ts(
            &mut gs,
            "D 00:03:00.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=PLAYSTATE value=WON",
        )
        .expect("Match record should be produced");
        assert_eq!(rec.duration_sec, 480, "Cross-midnight 8-minute replay must recover 480s duration");
    }

    #[test]
    fn board_attack_excludes_launchpad_and_dormant_and_updates_after_transform() {
        let db = CardDb::new(PathBuf::from("target/test_cache_taunt_edge"), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.001 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.002 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.010 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=5",
            "D 12:00:00.011 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            // An unlaunched starship contributes no attack.
            "D 12:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=21 CardID=GDB_905",
            "D 12:00:01.001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.004 GameState.DebugPrintPower() -     tag=ATK value=3",
            "D 12:00:01.005 GameState.DebugPrintPower() -     tag=HEALTH value=4",
            "D 12:00:01.006 GameState.DebugPrintPower() -     tag=TAUNT value=1",
            "D 12:00:01.007 GameState.DebugPrintPower() -     tag=LAUNCHPAD value=1",
            // CANT_BE_ATTACKED=1 + TAUNT=1 -> bypassed in Hearthstone rules
            "D 12:00:01.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=22 CardID=TEST_CBA",
            "D 12:00:01.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.014 GameState.DebugPrintPower() -     tag=TAUNT value=1",
            "D 12:00:01.015 GameState.DebugPrintPower() -     tag=CANT_BE_ATTACKED value=1",
            // Dormant minions contribute no attack.
            "D 12:00:01.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=23 CardID=TEST_DORM",
            "D 12:00:01.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.022 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.023 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.024 GameState.DebugPrintPower() -     tag=TAUNT value=1",
            "D 12:00:01.025 GameState.DebugPrintPower() -     tag=DORMANT value=2",
            "D 12:00:01.026 GameState.DebugPrintPower() -     tag=ATK value=8",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let snap1 = gs.snapshot(&db);
        assert_eq!(snap1.opponent_board_attack, 0, "Unlaunched Starship must not add face attack");

        // Taunt has no effect on the minion’s own attack.
        for line in [
            "D 12:00:02.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=24 CardID=TEST_REAL_TAUNT",
            "D 12:00:02.001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:02.002 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:02.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:02.004 GameState.DebugPrintPower() -     tag=ATK value=3",
            "D 12:00:02.005 GameState.DebugPrintPower() -     tag=HEALTH value=5",
            "D 12:00:02.006 GameState.DebugPrintPower() -     tag=TAUNT value=1",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_board_attack, 3);

        // Polymorph / CHANGE_ENTITY into 1/1 sheep (no TAUNT tag emitted!) -> stale TAUNT must clear!
        for line in [
            "D 12:00:03.000 GameState.DebugPrintPower() - CHANGE_ENTITY - Updating Entity=24 CardID=CS2_tk1",
            "D 12:00:03.001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:03.002 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:03.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:03.004 GameState.DebugPrintPower() -     tag=ATK value=1",
            "D 12:00:03.005 GameState.DebugPrintPower() -     tag=HEALTH value=1",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_board_attack, 1);
        assert!(!gs.entities[&24].tags.contains_key("TAUNT"));
    }

    #[test]
    fn test_waveshaping_places_unselected_two_cards_on_deck_bottom() {
        let db = CardDb::new(PathBuf::from("target/test_cache_waveshaping"), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.001 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.002 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Me#1234",
            "D 12:00:00.005 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            // Populate player 1's deck with 5 hidden cards + Waveshaping in hand
            "D 12:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 12:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 12:00:00.014 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.015 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.016 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=12 CardID=",
            "D 12:00:00.017 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.018 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.019 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=88 CardID=TIME_701",
            "D 12:00:00.020 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.021 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 12:00:00.022 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 12:00:00.025 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            // Case A: Waveshaping creates 3 SETASIDE proxy choice entities (no COPIED_FROM_ENTITY_ID)
            "D 12:00:01.000 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=波涛形塑 id=88 zone=HAND zonePos=1 cardId=TIME_701 player=1] EffectCardId=TIME_701 EffectIndex=0 Target=0 SubOption=-1",
            "D 12:00:01.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=101 CardID=CORE_CS2_029",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.003 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 12:00:01.004 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=102 CardID=CORE_CS2_024",
            "D 12:00:01.005 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.006 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 12:00:01.007 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=103 CardID=CORE_CS2_023",
            "D 12:00:01.008 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:01.009 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 12:00:01.010 GameState.DebugPrintEntityChoices() - id=5 Player=Me#1234 TaskList=12 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 12:00:01.011 GameState.DebugPrintEntityChoices() -   Source=[entityName=波涛形塑 id=88 zone=PLAY zonePos=0 cardId=TIME_701 player=1]",
            "D 12:00:01.012 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=火球术 id=101 zone=SETASIDE zonePos=0 cardId=CORE_CS2_029 player=1]",
            "D 12:00:01.013 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=寒冰箭 id=102 zone=SETASIDE zonePos=0 cardId=CORE_CS2_024 player=1]",
            "D 12:00:01.014 GameState.DebugPrintEntityChoices() -   Entities[2]=[entityName=奥术智慧 id=103 zone=SETASIDE zonePos=0 cardId=CORE_CS2_023 player=1]",
            // Player picks Fireball (101); SendChoices followed by duplicate DebugPrintEntitiesChosen
            "D 12:00:02.000 GameState.SendChoices() - id=5 ChoiceType=GENERAL",
            "D 12:00:02.001 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=火球术 id=101 zone=SETASIDE zonePos=0 cardId=CORE_CS2_029 player=1]",
            "D 12:00:02.010 GameState.DebugPrintEntitiesChosen() - id=5 Player=Me#1234 EntitiesCount=1",
            "D 12:00:02.011 GameState.DebugPrintEntitiesChosen() -   Entities[0]=[entityName=火球术 id=101 zone=SETASIDE zonePos=0 cardId=CORE_CS2_029 player=1]",
            "D 12:00:02.020 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let snap = gs.snapshot(&db);
        let bottom_ids: Vec<&str> = snap
            .player_deck_bottom
            .iter()
            .map(|c| c.card_id.as_str())
            .collect();
        assert_eq!(bottom_ids.len(), 2, "Unselected 2 Waveshaping cards must appear on deck bottom");
        assert!(bottom_ids.contains(&"CORE_CS2_024"), "Frostbolt must be on bottom");
        assert!(bottom_ids.contains(&"CORE_CS2_023"), "Arcane Intellect must be on bottom");
        assert!(!bottom_ids.contains(&"CORE_CS2_029"), "Chosen Fireball must NOT be on bottom");

        // SHUFFLE_DECK clears known bottom cards
        gs.apply_event(
            parse_power_line("D 12:00:03.000 GameState.DebugPrintPower() - SHUFFLE_DECK PlayerID=1")
                .unwrap(),
            &db,
            &[],
        );
        assert!(gs.snapshot(&db).player_deck_bottom.is_empty());
    }

    #[test]
    fn test_fyrakk_secret_narrows_to_fire_secrets_only() {
        let db = CardDb::new(PathBuf::from("target/test_cache_fyrakk"), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.001 GameState.DebugPrintGame() - FormatType=FT_STANDARD",
            "D 12:00:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            // Opponent is WARRIOR (has zero class secrets of its own!)
            "D 12:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=64 CardID=HERO_01",
            "D 12:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:00.012 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 12:00:00.013 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=HERO_ENTITY value=64",
            "D 12:00:00.015 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            // Opponent plays Fyrakk the Blazing (FIR_959)
            "D 12:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=90 CardID=FIR_959",
            "D 12:00:01.001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.010 GameState.DebugPrintPower() - BLOCK_START BlockType=POWER Entity=[entityName=火光之龙菲莱克 id=90 zone=PLAY zonePos=1 cardId=FIR_959 player=2] EffectCardId=FIR_959 EffectIndex=0 Target=0 SubOption=-1",
            // Fyrakk casts a hidden secret (ZONE=SECRET arrives BEFORE CLASS=HUNTER and CREATOR=90!)
            "D 12:00:01.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=105 CardID=",
            "D 12:00:01.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.022 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 12:00:01.023 GameState.DebugPrintPower() -     tag=ZONE value=SECRET",
            "D 12:00:01.024 GameState.DebugPrintPower() -     tag=CLASS value=HUNTER",
            "D 12:00:01.025 GameState.DebugPrintPower() -     tag=CREATOR value=90",
            "D 12:00:01.030 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }

        let snap = gs.snapshot(&db);
        assert_eq!(snap.active_secrets.len(), 1);
        let group = &snap.active_secrets[0];
        assert_eq!(group.hero_class, "HUNTER");
        assert_eq!(
            group.candidates.len(),
            1,
            "Standard Fyrakk secret must narrow strictly to Explosive Trap, got: {:?}",
            group.candidates
        );
        assert_eq!(group.candidates[0].card_id, "CORE_EX1_610");
        assert_eq!(group.candidates[0].name, "爆炸陷阱");
    }

    #[test]
    fn test_opponent_start_of_game_card_shows_in_deck_not_hand_and_clears_on_play() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_sog_opp"), "zhCN");
        db.insert_card_for_test(crate::models::CardInfo {
            dbf_id: 79767,
            card_id: "REV_018".to_string(),
            name: "雷纳索尔王子".to_string(),
            cost: 3,
            card_class: "NEUTRAL".to_string(),
            rarity: "LEGENDARY".to_string(),
            card_type: "MINION".to_string(),
            text: "对战开始时：你的套牌容量和初始生命值变为40。".to_string(),
            attack: Some(3),
            health: Some(4),
            set: "REVENDRETH".to_string(),
            mechanics: vec!["START_OF_GAME_KEYWORD".to_string()],
            collectible: true,
            spell_school: None,
            races: Vec::new(),
            classes: Vec::new(),
            referenced_tags: Vec::new(),
            ..Default::default()
        });
        db.insert_card_for_test(crate::models::CardInfo {
            dbf_id: 69702,
            card_id: "CS3_035".to_string(),
            name: "永恒之龙诺兹多姆".to_string(),
            cost: 7,
            card_class: "NEUTRAL".to_string(),
            rarity: "LEGENDARY".to_string(),
            card_type: "MINION".to_string(),
            text: "对战开始时：如果双方套牌中都有这张牌，每回合只有15秒！".to_string(),
            attack: Some(8),
            health: Some(8),
            set: "CORE".to_string(),
            mechanics: Vec::new(),
            collectible: true,
            spell_school: None,
            races: vec!["DRAGON".to_string()],
            classes: Vec::new(),
            referenced_tags: Vec::new(),
            ..Default::default()
        });

        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=LocalPlayer#1234",
            "D 12:00:00.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            // Case A: Opponent Start-of-Game card starts in opponent's opening HAND (entity 42)
            "D 12:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=42 CardID=",
            "D 12:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.013 GameState.DebugPrintPower() - TAG_CHANGE Entity=42 tag=ZONE value=HAND",
            // Case B: Second opponent Start-of-Game card stays in DECK (entity 43)
            "D 12:00:00.013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=43 CardID=",
            "D 12:00:00.013 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:00.013 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.014 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1",
            // Start-of-Game triggers reveal entities 42 (in HAND) and 43 (in DECK)
            "D 12:00:00.020 GameState.DebugPrintPower() - BLOCK_START BlockType=TRIGGER Entity=[entityName=雷纳索尔王子 id=42 zone=HAND zonePos=1 cardId=REV_018 player=2] EffectCardId=REV_018 EffectIndex=0 Target=0 SubOption=-1",
            "D 12:00:00.021 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=42 CardID=REV_018",
            "D 12:00:00.022 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:00.023 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 12:00:00.024 GameState.DebugPrintPower() - HIDE_ENTITY - Entity=42 tag=ZONE value=HAND",
            "D 12:00:00.025 GameState.DebugPrintPower() - BLOCK_END",
            "D 12:00:00.030 GameState.DebugPrintPower() - BLOCK_START BlockType=TRIGGER Entity=[entityName=永恒之龙诺兹多姆 id=43 zone=DECK zonePos=0 cardId=CS3_035 player=2] EffectCardId=CS3_035 EffectIndex=0 Target=0 SubOption=-1",
            "D 12:00:00.031 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=43 CardID=CS3_035",
            "D 12:00:00.032 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:00.033 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.034 GameState.DebugPrintPower() - HIDE_ENTITY - Entity=43 tag=ZONE value=DECK",
            "D 12:00:00.035 GameState.DebugPrintPower() - BLOCK_END",
            // Turn 2: Opponent draws entity 43 from DECK to HAND -> must STILL NOT leak in hand!
            "D 12:00:30.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=4",
            "D 12:00:30.010 GameState.DebugPrintPower() - TAG_CHANGE Entity=43 tag=ZONE value=HAND",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }

        let snap1 = gs.snapshot(&db);
        assert_eq!(snap1.opponent_hand.len(), 2);
        assert!(
            snap1.opponent_hand.iter().all(|h| h.revealed_card_id.is_none()),
            "Start-of-Game cards must NOT be revealed inside opponent_hand, got: {:?}",
            snap1.opponent_hand
        );
        assert_eq!(
            snap1.opponent_known_deck.len(),
            2,
            "Both Start-of-Game cards must appear inside opponent_known_deck"
        );
        assert_eq!(snap1.opponent_known_deck[0].card_id, "REV_018");
        assert_eq!(snap1.opponent_known_deck[1].card_id, "CS3_035");

        // Turn 3: Opponent plays Renathal from HAND -> PLAY
        for line in [
            "D 12:01:00.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=6",
            "D 12:01:00.010 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=雷纳索尔王子 id=42 zone=HAND zonePos=1 cardId=REV_018 player=2] EffectCardId= EffectIndex=0 Target=0 SubOption=-1",
            "D 12:01:00.011 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=42 CardID=REV_018",
            "D 12:01:00.012 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:01:00.013 GameState.DebugPrintPower() - TAG_CHANGE Entity=42 tag=ZONE value=PLAY",
            "D 12:01:00.014 GameState.DebugPrintPower() - BLOCK_END",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }

        let snap2 = gs.snapshot(&db);
        assert_eq!(
            snap2.opponent_known_deck.len(),
            1,
            "Played Start-of-Game card must be removed while unplayed one remains"
        );
        assert_eq!(snap2.opponent_known_deck[0].card_id, "CS3_035");
        assert_eq!(snap2.opponent_played.len(), 1);
        assert_eq!(snap2.opponent_played[0].card_id, "REV_018");
    }

    #[test]
    fn test_d1_replay_dedup_vs_two_consecutive_same_opponent_matches() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        gs.set_log_session_id(Some("Hearthstone_2026_12_14_12_00_00".into()));

        let run_match = |gs: &mut GameState, start_ts: &str, end_ts: &str| -> Option<MatchRecord> {
            let mut out = None;
            for line in [
                format!("D {} GameState.DebugPrintPower() - CREATE_GAME", start_ts),
                format!("D {} GameState.DebugPrintPower() - GameEntity EntityID=1", start_ts),
                format!("D {} GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1", start_ts),
                format!("D {} GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2", start_ts),
                format!("D {} GameState.DebugPrintGame() - PlayerID=1, PlayerName=Me#1111", start_ts),
                format!("D {} GameState.DebugPrintGame() - PlayerID=2, PlayerName=Rival#2222", start_ts),
                format!("D {} GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=PLAYSTATE value=WON", end_ts),
                format!("D {} GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE", end_ts),
            ] {
                if let Some(ev) = parse_power_line(&line) {
                    out = gs.apply_event(ev, &db, &[]).or(out);
                }
            }
            out
        };

        let first = run_match(&mut gs, "12:00:00.001", "12:04:00.001")
            .expect("first match must produce record");
        // Replaying the exact same match (e.g. truncated/rewritten Power.log) must produce None
        let replay = run_match(&mut gs, "12:00:00.001", "12:04:00.001");
        assert!(replay.is_none(), "Replayed completed match must NOT emit a second record");

        // Fresh GameState (simulating app restart) replaying the same log produces identical deterministic ID
        let mut gs_restarted = GameState::default();
        gs_restarted.set_log_session_id(Some("Hearthstone_2026_12_14_12_00_00".into()));
        let after_restart = run_match(&mut gs_restarted, "12:00:00.001", "12:04:00.001")
            .expect("restarted GameState emits record for DB upsert");
        assert_eq!(after_restart.id, first.id, "Deterministic ID prevents DB duplicates across restarts");

        // Consecutive second match vs the SAME opponent with the SAME result gets a distinct ID
        let second = run_match(&mut gs, "12:06:15.320", "12:11:02.001")
            .expect("second consecutive match vs same opponent must produce record");
        assert_ne!(second.id, first.id, "Distinct consecutive match must have distinct ID");
    }

    #[test]
    fn test_d2_scene_transitions_preserve_lobby_boundary_and_true_reconnect() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 12:00:00.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Me#1234",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert!(gs.local_player_detected);

        // Even if only prevMode=HUB currMode=GAMEPLAY is observed (or HUB + GAMEPLAY in same batch),
        // the lobby boundary is preserved and next CREATE_GAME starts fresh MULLIGAN.
        gs.apply_scene_transition(Some("GAMEPLAY"), "HUB".into());
        gs.apply_scene_transition(Some("HUB"), "GAMEPLAY".into());
        assert!(gs.left_match_for_lobby);
        gs.apply_event(
            parse_power_line("D 12:05:00.001 GameState.DebugPrintPower() - CREATE_GAME").unwrap(),
            &db,
            &[],
        );
        assert_eq!(gs.phase, "MULLIGAN");
        assert!(!gs.local_player_detected);
        assert!(gs.player_names.is_empty());

        // Now establish a match and test genuine RESET -> GAMEPLAY reconnect
        for line in [
            "D 12:05:00.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 12:05:00.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 12:05:00.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 12:05:00.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 12:05:00.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Me#1234",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        gs.apply_scene_transition(Some("GAMEPLAY"), "RESET".into());
        gs.apply_scene_transition(Some("RESET"), "GAMEPLAY".into());
        assert!(!gs.left_match_for_lobby);
        gs.apply_event(
            parse_power_line("D 12:07:00.001 GameState.DebugPrintPower() - CREATE_GAME").unwrap(),
            &db,
            &[],
        );
        assert_eq!(gs.phase, "PLAYING");
        assert!(gs.local_player_detected);
        assert_eq!(gs.local_player_id, 2);
    }

    #[test]
    fn test_d5_reconnect_partial_vs_confirmed_empty_deck() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        gs.set_active_deck(Some(Deck {
            id: "d5-deck".into(),
            name: "D5".into(),
            hero_class: "MAGE".into(),
            format: 2,
            deck_code: String::new(),
            cards: vec![crate::models::DeckCardEntry {
                dbf_id: 315,
                count: 2,
                sideboard_owner: None,
            }],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));
        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 12:00:00.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.007 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 12:00:00.008 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=10 CardID=CORE_CS2_029",
            "D 12:00:00.009 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 12:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "D 12:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).player_deck_count, 1);

        // Reconnect: only HAND entity 10 has arrived so far; deck entity 11 hasn't arrived yet
        gs.set_scene("RESET".into());
        for line in [
            "D 12:02:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:02:00.002 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=CORE_CS2_029",
            "D 12:02:00.003 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 12:02:00.004 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let partial_snap = gs.snapshot(&db);
        assert_eq!(partial_snap.player_deck_count, 1);
        assert_eq!(partial_snap.draw_prob_one, 100.0);

        // Once reconnect snapshot completes (post-dump TAG_CHANGE) with 0 DECK entities, deck is confirmed empty (0)
        gs.apply_event(
            parse_power_line("D 12:02:01.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION").unwrap(),
            &db,
            &[],
        );
        let done_snap = gs.snapshot(&db);
        assert_eq!(done_snap.player_deck_count, 0);
        assert_eq!(done_snap.draw_prob_one, 0.0);
    }

    #[test]
    fn coin_variants_in_opening_hand_do_not_change_identity_or_deck() {
        let cases: Vec<(String, String, i32, String, bool)> =
            serde_json::from_str(include_str!("../../tests/coin-cases.json")).unwrap();
        let mut db = CardDb::new(PathBuf::from("target/test_cache_coins"), "zhCN");
        for (index, (id, name, cost, card_type, expected)) in cases.into_iter().enumerate() {
            let mut info = db.get_by_id("GAME_005").unwrap().clone();
            info.card_id = id.clone();
            info.dbf_id = 900_000 + index as u32;
            info.name = name;
            info.cost = cost;
            info.card_type = card_type;
            db.insert_card_for_test(info);
            let mut gs = GameState::default();
            let mut feed = |event: &str| {
                let line = format!("D 12:00:00.001 GameState.DebugPrintPower() - {}", event);
                gs.apply_event(parse_power_line(&line).unwrap(), &db, &[]);
            };
            for event in [
                "CREATE_GAME",
                "GameEntity EntityID=1",
                "Player EntityID=2 PlayerID=1",
                "Player EntityID=3 PlayerID=2",
                "TAG_CHANGE Entity=2 tag=FIRST_PLAYER value=1",
                "TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
                "FULL_ENTITY - Creating ID=11 CardID=",
                "    tag=CONTROLLER value=2",
                "    tag=ZONE value=DECK",
                "FULL_ENTITY - Creating ID=12 CardID=CORE_CS2_029",
                "    tag=CONTROLLER value=2",
                "    tag=ZONE value=HAND",
            ] {
                feed(event);
            }
            feed(&format!("FULL_ENTITY - Creating ID=13 CardID={}", id));
            feed("    tag=CONTROLLER value=2");
            feed("    tag=ZONE value=HAND");
            let snap = gs.snapshot(&db);
            assert!(!snap.went_first);
            assert_eq!(snap.player_deck_count, 1);
            assert_eq!(snap.player_hand.len(), 2);
            let hand = serde_json::to_value(&snap.player_hand).unwrap();
            assert_eq!(hand[1]["isCoin"].as_bool().unwrap_or(false), expected, "{id}");
            assert_eq!(gs.entities[&13].origin_kind == "COIN", expected, "{id}");
        }
    }

    #[test]
    fn cosmetic_coin_cannot_complete_deck_match_or_consume_a_base_copy() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_coins"), "zhCN");
        let mut coin = db.get_by_id("GAME_005").unwrap().clone();
        coin.card_id = "VAC_COIN1".into();
        coin.dbf_id = 900_111;
        db.insert_card_for_test(coin);
        let mut gs = GameState::default();
        for event in [
            "CREATE_GAME",
            "FULL_ENTITY - Creating ID=21 CardID=CORE_CS2_189",
            "    tag=CONTROLLER value=1",
            "    tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=22 CardID=CORE_EX1_012",
            "    tag=CONTROLLER value=1",
            "    tag=ZONE value=DECK",
            "FULL_ENTITY - Creating ID=23 CardID=VAC_COIN1",
            "    tag=CONTROLLER value=1",
            "    tag=ZONE value=DECK",
            "TAG_CHANGE Entity=23 tag=ZONE value=HAND",
        ] {
            let line = format!("D 12:00:00.001 GameState.DebugPrintPower() - {}", event);
            gs.apply_event(parse_power_line(&line).unwrap(), &db, &[]);
        }
        // Deliberately include a coin in a synthetic deck so an accidental
        // third match or debit can be observed.
        let deck = Deck {
            id: "fixture".into(), name: "test".into(), format: 2,
            hero_class: "MAGE".into(), deck_code: String::new(),
            created_at: 0, updated_at: 0, hsguru_deck_id: None, hsguru_archetype: None,
            cards: [113, 69620, 900_111].into_iter()
                .map(|dbf_id| DeckCardEntry { dbf_id, count: 1, sideboard_owner: None })
                .collect(),
        };
        gs.try_auto_suggest_deck(&db, std::slice::from_ref(&deck));
        assert!(gs.suggested_deck.is_none());
        gs.set_active_deck(Some(deck));
        let snap = gs.snapshot(&db);
        let coin = snap.player_deck.iter().find(|card| card.is_coin).unwrap();
        assert_eq!(coin.remaining, 1);
        assert_eq!(snap.player_deck_count, 1);
    }

    #[test]
    fn early_and_late_coin_reveals_do_not_identify_the_opponent_as_local() {
        let db = CardDb::new(PathBuf::from("target/test_cache_coins"), "zhCN");
        let mut gs = GameState::default();
        for event in [
            "CREATE_GAME",
            "GameEntity EntityID=1",
            "Player EntityID=2 PlayerID=1",
            "Player EntityID=3 PlayerID=2",
            "TAG_CHANGE Entity=2 tag=FIRST_PLAYER value=1",
            "FULL_ENTITY - Creating ID=21 CardID=VAC_COIN1",
            "    tag=CONTROLLER value=2",
            "    tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=22 CardID=",
            "    tag=CONTROLLER value=2",
            "    tag=ZONE value=DECK",
            "TAG_CHANGE Entity=22 tag=ZONE value=HAND",
            "SHOW_ENTITY - Updating Entity=22 CardID=VAN_GAME_005",
            "FULL_ENTITY - Creating ID=12 CardID=CORE_CS2_029",
            "    tag=CONTROLLER value=1",
            "    tag=ZONE value=HAND",
        ] {
            let line = format!("D 12:00:00.001 GameState.DebugPrintPower() - {}", event);
            gs.apply_event(parse_power_line(&line).unwrap(), &db, &[]);
        }
        let snap = gs.snapshot(&db);
        assert!(snap.went_first);
        assert_eq!(gs.local_player_id, 1);
        assert_eq!(snap.opponent_hand.len(), 2);
        for card in snap.opponent_hand {
            assert!(card.is_coin && !card.is_mulligan);
            assert_eq!(card.origin_kind, "COIN");
        }
    }

    #[test]
    fn test_coin_detection_and_opponent_turn_dynamic_attack_indicator() {
        let db = CardDb::new(std::path::PathBuf::from("."), "zhCN");
        assert!(is_coin_card("GAME_005", &db));
        assert!(is_coin_card("VAN_GAME_005", &db));
        assert!(is_coin_card("VAC_COIN1", &db));
        assert!(is_coin_card("GDB_COIN2", &db));
        assert!(!is_coin_card("CORE_CS2_029", &db));
        assert!(!is_coin_card("LOE_005", &db));

        let mut gs = GameState::default();
        // Turn 2 (opponent): two minions enter play
        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            "D 12:00:00.006 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=2",
            "D 12:00:00.007 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=CURRENT_PLAYER value=1",
            "D 12:00:01.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=20 CardID=OPP_44",
            "D 12:00:01.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.003 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.004 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.005 GameState.DebugPrintPower() -     tag=ATK value=4",
            "D 12:00:01.006 GameState.DebugPrintPower() -     tag=EXHAUSTED value=1",
            "D 12:00:01.007 GameState.DebugPrintPower() -     tag=JUST_PLAYED value=1",
            "D 12:00:01.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=21 CardID=OPP_WF3",
            "D 12:00:01.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.014 GameState.DebugPrintPower() -     tag=ATK value=3",
            "D 12:00:01.015 GameState.DebugPrintPower() -     tag=WINDFURY value=1",
            "D 12:00:01.016 GameState.DebugPrintPower() -     tag=EXHAUSTED value=1",
            "D 12:00:01.017 GameState.DebugPrintPower() -     tag=JUST_PLAYED value=1",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let s_t2 = gs.snapshot(&db);
        assert!(!s_t2.is_player_turn);
        assert_eq!(s_t2.opponent_ready_attack, 0, "Freshly played sleeping minions must NOT count on opponent turn");
        assert_eq!(s_t2.opponent_board_attack, 10, "4 + 3*2 = 10 potential attack next turn");

        // Turn 4 (opponent's next turn): both minions wake up
        for line in [
            "D 12:01:00.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=4",
            "D 12:01:00.002 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=CURRENT_PLAYER value=1",
            "D 12:01:00.003 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=EXHAUSTED value=0",
            "D 12:01:00.004 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=JUST_PLAYED value=0",
            "D 12:01:00.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=21 tag=EXHAUSTED value=0",
            "D 12:01:00.006 GameState.DebugPrintPower() - TAG_CHANGE Entity=21 tag=JUST_PLAYED value=0",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_ready_attack, 10);

        // Opponent plays a new sleeping 5/5 (even without EXHAUSTED tag) -> must NOT increase opponent_ready_attack
        for line in [
            "D 12:01:05.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=22 CardID=OPP_SLEEP5",
            "D 12:01:05.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:01:05.003 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:01:05.004 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:01:05.005 GameState.DebugPrintPower() -     tag=ATK value=5",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_ready_attack, 10, "Newly summoned sleeping 5/5 excluded");
        assert_eq!(gs.snapshot(&db).opponent_board_attack, 15);

        // Opponent attacks with 4/4 -> opponent_ready_attack dynamically drops from 10 to 6
        for line in [
            "D 12:01:08.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=NUM_ATTACKS_THIS_TURN value=1",
            "D 12:01:08.002 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=EXHAUSTED value=1",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_ready_attack, 6);

        // Opponent attacks ONCE with 3-atk Windfury -> drops from 6 to 3
        gs.apply_event(
            parse_power_line("D 12:01:10.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=21 tag=NUM_ATTACKS_THIS_TURN value=1").unwrap(),
            &db,
            &[],
        );
        assert_eq!(gs.snapshot(&db).opponent_ready_attack, 3);

        // Opponent attacks SECOND time with 3-atk Windfury -> drops from 3 to 0
        for line in [
            "D 12:01:12.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=21 tag=NUM_ATTACKS_THIS_TURN value=2",
            "D 12:01:12.002 GameState.DebugPrintPower() - TAG_CHANGE Entity=21 tag=EXHAUSTED value=1",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_ready_attack, 0);
    }

    #[test]
    fn test_opponent_class_locked_from_opening_hero_against_generated_and_hero_cards() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_class_lock"), "zhCN");
        db.insert_card_for_test(crate::models::CardInfo {
            card_id: "BE_740".to_string(),
            dbf_id: 90001,
            name: "凿刻".to_string(),
            cost: 0,
            card_class: "WARRIOR".to_string(),
            card_type: "SPELL".to_string(),
            rarity: "RARE".to_string(),
            text: String::new(),
            attack: None,
            health: None,
            mechanics: vec![],
            races: vec![],
            spell_school: None,
            set: "TEST".to_string(),
            collectible: true,
            classes: vec![],
            referenced_tags: vec![],
            ..Default::default()
        });
        db.insert_card_for_test(crate::models::CardInfo {
            card_id: "BE_730".to_string(),
            dbf_id: 90002,
            name: "发条群猪".to_string(),
            cost: 2,
            card_class: "HUNTER".to_string(),
            card_type: "SPELL".to_string(),
            rarity: "COMMON".to_string(),
            text: String::new(),
            attack: None,
            health: None,
            mechanics: vec![],
            races: vec![],
            spell_school: None,
            set: "TEST".to_string(),
            collectible: true,
            classes: vec![],
            referenced_tags: vec![],
            ..Default::default()
        });
        db.insert_card_for_test(crate::models::CardInfo {
            card_id: "TEST_HERO_MAGE".to_string(),
            dbf_id: 90003,
            name: "变身法师".to_string(),
            cost: 7,
            card_class: "MAGE".to_string(),
            card_type: "HERO".to_string(),
            rarity: "LEGENDARY".to_string(),
            text: String::new(),
            attack: None,
            health: Some(30),
            mechanics: vec![],
            races: vec![],
            spell_school: None,
            set: "TEST".to_string(),
            collectible: true,
            classes: vec![],
            referenced_tags: vec![],
            ..Default::default()
        });

        let mut gs = GameState::default();
        for line in [
            "D 23:38:43.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:38:43.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 23:38:43.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 23:38:43.004 GameState.DebugPrintPower() -     tag=HERO_ENTITY value=69",
            "D 23:38:43.005 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 23:38:43.006 GameState.DebugPrintPower() -     tag=HERO_ENTITY value=71",
            "D 23:38:43.007 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=69 CardID=HERO_06bj",
            "D 23:38:43.008 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 23:38:43.009 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:38:43.010 GameState.DebugPrintPower() -     tag=CLASS value=DRUID",
            "D 23:38:43.011 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=71 CardID=HERO_02",
            "D 23:38:43.012 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:38:43.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:38:43.014 GameState.DebugPrintPower() -     tag=CLASS value=SHAMAN",
            "D 23:38:43.015 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 23:38:43.016 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_class, "SHAMAN");

        // Opponent discovers & plays cross-class Warrior and Hunter cards + even transforms into a Mage hero card
        for line in [
            "D 23:40:49.001 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=95 CardID=BE_740",
            "D 23:40:49.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:40:49.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 23:40:49.004 GameState.DebugPrintPower() -     tag=CLASS value=WARRIOR",
            "D 23:40:49.005 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:42:04.001 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=116 CardID=BE_730",
            "D 23:42:04.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:42:04.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=SPELL",
            "D 23:42:04.004 GameState.DebugPrintPower() -     tag=CLASS value=HUNTER",
            "D 23:42:04.005 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:43:00.001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=150 CardID=TEST_HERO_MAGE",
            "D 23:43:00.002 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:43:00.003 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:43:00.004 GameState.DebugPrintPower() -     tag=CLASS value=MAGE",
            "D 23:43:00.005 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=HERO_ENTITY value=150",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
            assert_eq!(
                gs.snapshot(&db).opponent_class,
                "SHAMAN",
                "Opening opponent class must remain locked after line: {}",
                line
            );
        }

        // Starting a fresh match unlocks and detects the new opponent's class cleanly
        gs.apply_scene_transition(Some("GAMEPLAY"), "HUB".to_string());
        for line in [
            "D 23:50:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:50:00.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 23:50:00.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 23:50:00.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 23:50:00.005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=69 CardID=HERO_06bj",
            "D 23:50:00.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 23:50:00.0065 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:50:00.007 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:50:00.008 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=71 CardID=HERO_08",
            "D 23:50:00.009 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:50:00.0095 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:50:00.010 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:50:00.011 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 23:50:00.012 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_class, "MAGE");
    }

    #[test]
    fn test_local_mulligan_done_locks_on_confirm_before_replacement_cards() {
        let db = CardDb::new(PathBuf::from("target/test_cache_mulligan_done"), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 12:00:00.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 12:00:00.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 12:00:00.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Opp#2",
            "D 12:00:01.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
            "D 12:00:01.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=Local#1 tag=MULLIGAN_STATE value=INPUT",
            "D 12:00:01.002 GameState.DebugPrintPower() - TAG_CHANGE Entity=Opp#2 tag=MULLIGAN_STATE value=INPUT",
            "D 12:00:01.003 GameState.DebugPrintEntityChoices() - id=1 Player=Local#1 TaskList=0 ChoiceType=MULLIGAN CountMin=0 CountMax=3",
            "D 12:00:01.004 GameState.DebugPrintEntityChoices() - id=2 Player=Opp#2 TaskList=0 ChoiceType=MULLIGAN CountMin=0 CountMax=4",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }

        // Still deciding mulligan
        let snap1 = gs.snapshot(&db);
        assert_eq!(snap1.phase, "MULLIGAN");
        assert!(!snap1.local_mulligan_done);

        // Opponent finishes first — local player is STILL deciding!
        for line in [
            "D 12:00:05.000 GameState.DebugPrintEntitiesChosen() - id=2 Player=Opp#2 EntitiesCount=2",
            "D 12:00:05.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=Opp#2 tag=MULLIGAN_STATE value=WAITING",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert!(!gs.snapshot(&db).local_mulligan_done);

        // Local player confirms mulligan -> immediately marks local_mulligan_done even while phase is still MULLIGAN
        gs.apply_event(
            parse_power_line(
                "D 12:00:08.000 GameState.SendChoices() - id=1 ChoiceType=MULLIGAN",
            )
            .or_else(|| {
                parse_power_line(
                    "D 12:00:08.000 GameState.DebugPrintEntitiesChosen() - id=1 Player=Local#1 EntitiesCount=2",
                )
            })
            .unwrap(),
            &db,
            &[],
        );
        let snap2 = gs.snapshot(&db);
        assert_eq!(snap2.phase, "MULLIGAN");
        assert!(snap2.local_mulligan_done);
    }

    #[test]
    fn test_herald_token_stays_on_board_and_bounce_via_hide_entity_marks_bounced() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_herald_bounce"), "zhCN");
        db.insert_card_for_test(crate::models::CardInfo {
            card_id: "CATA_565".to_string(),
            dbf_id: 122953,
            name: "天空之墙哨兵".to_string(),
            cost: 2,
            card_class: "SHAMAN".to_string(),
            card_type: "MINION".to_string(),
            rarity: "RARE".to_string(),
            text: "嘲讽。战吼：兆示。".to_string(),
            attack: Some(0),
            health: Some(2),
            mechanics: vec!["TAUNT".to_string(), "BATTLECRY".to_string()],
            races: vec!["ELEMENTAL".to_string()],
            spell_school: None,
            set: "CATA".to_string(),
            collectible: true,
            classes: vec![],
            referenced_tags: vec![],
            ..Default::default()
        });
        db.insert_card_for_test(crate::models::CardInfo {
            card_id: "CATA_565t".to_string(),
            dbf_id: 127071,
            name: "奥拉基尔的士兵".to_string(),
            cost: 1,
            card_class: "SHAMAN".to_string(),
            card_type: "MINION".to_string(),
            rarity: "FREE".to_string(),
            text: String::new(),
            attack: Some(1),
            health: Some(2),
            mechanics: vec![],
            races: vec!["ELEMENTAL".to_string()],
            spell_school: None,
            set: "CATA".to_string(),
            collectible: false,
            classes: vec![],
            referenced_tags: vec![],
            ..Default::default()
        });

        let mut gs = GameState::default();
        for line in [
            "D 23:38:43.001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 23:38:43.002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 23:38:43.003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 23:38:43.004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 23:38:43.005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 23:38:43.006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
            "D 23:47:15.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=15",
            "D 23:47:15.002 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=53 CardID=",
            "D 23:47:15.003 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:47:15.004 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 23:47:15.005 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=[entityName=UNKNOWN ENTITY [cardType=INVALID] id=53 zone=HAND zonePos=2 cardId= player=2] CardID=CATA_565",
            "D 23:47:15.006 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:47:15.007 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 23:47:15.008 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:47:15.009 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=205 CardID=",
            "D 23:47:15.010 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 23:47:15.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:47:15.012 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=205 CardID=CATA_565t",
            "D 23:47:15.013 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:47:15.014 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 23:47:15.015 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 23:47:15.016 GameState.DebugPrintPower() -     tag=CREATOR value=53",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert!(
            gs.snapshot(&db).opponent_hand.is_empty(),
            "Herald token summoned onto PLAY must not appear in opponent_hand"
        );

        // Local player bounces #205 with Dream on Turn 16 (player turn 8): HIDE_ENTITY arrives before TAG_CHANGE
        for line in [
            "D 23:47:42.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=16",
            "D 23:47:42.002 GameState.DebugPrintPower() - HIDE_ENTITY - Entity=[entityName=奥拉基尔的士兵 id=205 zone=PLAY zonePos=4 cardId=CATA_565t player=2] tag=ZONE value=HAND",
            "D 23:47:42.003 GameState.DebugPrintPower() - TAG_CHANGE Entity=[entityName=奥拉基尔的士兵 id=205 zone=PLAY zonePos=4 cardId=CATA_565t player=2] tag=ZONE value=HAND",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let snap = gs.snapshot(&db);
        assert_eq!(snap.opponent_hand.len(), 1);
        let bounced = &snap.opponent_hand[0];
        assert_eq!(bounced.entity_id, 205);
        assert_eq!(bounced.origin_kind, "BOUNCED");
        assert_eq!(bounced.turn_acquired, 8);
        assert_eq!(bounced.revealed_card_id.as_deref(), Some("CATA_565t"));
    }

    #[test]
    fn test_deck_hero_card_deducts_and_counts_as_played() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_deck_hero"), "zhCN");
        db.insert_card_for_test(crate::models::CardInfo {
            card_id: "TEST_DECK_HERO".to_string(),
            dbf_id: 90110,
            name: "牌库英雄".to_string(),
            cost: 8,
            card_class: "WARLOCK".to_string(),
            card_type: "HERO".to_string(),
            rarity: "LEGENDARY".to_string(),
            text: String::new(),
            attack: None,
            health: Some(30),
            mechanics: vec![],
            races: vec![],
            spell_school: None,
            set: "TEST".to_string(),
            collectible: true,
            classes: vec![],
            referenced_tags: vec![],
            ..Default::default()
        });
        let mut gs = GameState::default();
        gs.set_active_deck(Some(crate::models::Deck {
            id: "hero-deck".to_string(),
            name: "英雄牌组".to_string(),
            hero_class: "MAGE".to_string(),
            format: 2,
            deck_code: "AAECtest".to_string(),
            cards: vec![DeckCardEntry {
                dbf_id: 90110,
                count: 1,
                sideboard_owner: None,
            }],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        }));

        for line in [
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 20:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 20:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 20:00:00.004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 20:00:00.005 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Opp#2",
            "D 20:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=4 CardID=HERO_08",
            "D 20:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 20:00:00.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 20:00:00.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=TEST_DECK_HERO",
            "D 20:00:00.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.022 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 20:00:00.023 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let deck_before = gs.snapshot(&db);
        let hero_before = deck_before
            .player_deck
            .iter()
            .find(|c| c.card_id == "TEST_DECK_HERO")
            .expect("hero card in deck");
        assert_eq!(hero_before.remaining, 1);

        // Draw from deck into hand: the deck copy must be deducted.
        gs.apply_event(
            parse_power_line(
                "D 20:00:01.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=50 tag=ZONE value=HAND",
            )
            .unwrap(),
            &db,
            &[],
        );
        let after_draw = gs.snapshot(&db);
        let hero_after_draw = after_draw
            .player_deck
            .iter()
            .find(|c| c.card_id == "TEST_DECK_HERO")
            .expect("hero card entry remains with zero remaining");
        assert_eq!(hero_after_draw.remaining, 0);
        assert_eq!(after_draw.player_deck_count, 0);

        // Play the hero card: it must be counted as played and, after the
        // resulting transform updates HERO_ENTITY to this played entity, the
        // deck remaining count must stay 0 (never bounce back to 1).
        for line in [
            "D 20:00:02.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=50 tag=ZONE value=PLAY",
            "D 20:00:02.001 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=50",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let after_play = gs.snapshot(&db);
        let played = after_play
            .player_played
            .iter()
            .find(|c| c.card_id == "TEST_DECK_HERO")
            .expect("played hero card must appear in player_played");
        assert_eq!(played.count, 1);
        assert_eq!(
            after_play
                .player_deck
                .iter()
                .find(|c| c.card_id == "TEST_DECK_HERO")
                .map(|c| c.remaining),
            Some(0)
        );
        assert_eq!(
            after_play.player_deck_count, 0,
            "deck total must stay 0 after the played hero transforms"
        );
        assert_eq!(
            gs.hero_entity_ids.get(&1).copied(),
            Some(50),
            "current hero entity should follow HERO_ENTITY transform"
        );
        assert_eq!(
            gs.opening_hero_entity_ids.get(&1).copied(),
            Some(4),
            "opening hero entity must not be overwritten by transform"
        );
        assert_eq!(
            gs.player_classes.get(&1).map(String::as_str),
            Some("MAGE"),
            "opening class must remain locked after hero transform"
        );
    }

    #[test]
    fn test_deck_hero_before_opening_hero_does_not_lock_wrong_class() {
        let db = CardDb::new(PathBuf::from("target/test_cache_deck_hero_class"), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 20:00:00.002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 20:00:00.003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 20:00:00.004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 20:00:00.005 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Opp#2",
            // A Warlock hero card sitting in the deck arrives before the real opening Mage hero.
            "D 20:00:00.010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=HERO_07",
            "D 20:00:00.011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.012 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 20:00:00.013 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 20:00:00.014 GameState.DebugPrintPower() -     tag=CLASS value=WARLOCK",
            "D 20:00:00.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=4 CardID=HERO_08",
            "D 20:00:00.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 20:00:00.022 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 20:00:00.023 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(
            gs.player_classes.get(&1).map(String::as_str),
            Some("MAGE"),
            "deck hero card must not lock the opening class"
        );
        assert_eq!(
            gs.player_class_locked.get(&1).copied().unwrap_or(false),
            true
        );

        // Even if the deck hero later enters hand/play it must not overwrite the locked class.
        for line in [
            "D 20:00:05.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=50 tag=ZONE value=HAND",
            "D 20:00:06.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=50 tag=ZONE value=PLAY",
            "D 20:00:07.000 GameState.DebugPrintPower() - TAG_CHANGE Entity=4 tag=ZONE value=GRAVEYARD",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.player_classes.get(&1).map(String::as_str), Some("MAGE"));
    }

    #[test]
    fn test_battlegrounds_and_ft_unknown_are_not_standard() {
        let db = CardDb::new(PathBuf::from("."), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 20:00:00.002 GameState.DebugPrintGame() - FormatType=FT_UNKNOWN",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert!(gs.in_game);
        assert_ne!(gs.game_format, "STANDARD");
        assert_eq!(gs.game_format, "BATTLEGROUNDS");
        assert!(!gs.is_standard_constructed());
        assert!(!gs.is_standard_card_pool());

        let mut gs_unknown = GameState::default();
        for line in [
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintGame() - GameType=GT_RANKED",
            "D 20:00:00.002 GameState.DebugPrintGame() - FormatType=FT_UNKNOWN",
        ] {
            gs_unknown.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs_unknown.game_format, "UNKNOWN");
        assert!(!gs_unknown.is_standard_constructed());
        assert!(!gs_unknown.is_standard_card_pool());

        let mut gs_standard = GameState::default();
        for line in [
            "D 20:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:00:00.001 GameState.DebugPrintGame() - GameType=GT_RANKED",
            "D 20:00:00.002 GameState.DebugPrintGame() - FormatType=FT_STANDARD",
        ] {
            gs_standard.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs_standard.game_format, "STANDARD");
        assert!(gs_standard.is_standard_constructed());
    }

}
