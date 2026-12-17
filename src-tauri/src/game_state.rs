use crate::card_db::CardDb;
use crate::counters::{
    build_mechanic_counters, detect_cthun_ability_bit, is_deathwing_card, is_imbue_hero_power_card,
    is_yshaarj_card, CounterContext, PlayerMechanicState,
};
use crate::discover_pool::query_discover_pool;
use crate::models::{
    hero_card_id_to_class, Deck, DeckStatusSummary, DuplicateCardEntry, GameStateSnapshot,
    GraveyardSnapshot, MatchRecord, OpponentHandCard, ResolvedDeckCard, SideboardGroup,
};
use crate::parser::PowerEvent;
use crate::secret_engine::SecretEngine;
use std::collections::{HashMap, HashSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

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
    pub hero_entity_ids: HashMap<i32, i32>,   // player_id -> hero_entity_id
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
                s if s.contains("BRAWL") => {
                    self.game_format = "BRAWL".to_string();
                    return;
                }
                _ => {}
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
                _ => {}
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

    /// Authoritative card-pool format check: Casual mode sets `game_format = "CASUAL"`,
    /// so we MUST inspect `raw_format_type` first (FT_STANDARD vs FT_WILD/FT_TWIST),
    /// then fall back to `active_deck.format == 2`, then `game_format == "STANDARD"`.
    pub fn is_standard_card_pool(&self) -> bool {
        if let Some(ref ft) = self.raw_format_type {
            match ft.as_str() {
                "FT_STANDARD" => return true,
                "FT_WILD" | "FT_TWIST" | "FT_CLASSIC" => return false,
                _ => {}
            }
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
        self.player_names = prev_names;
        self.player_classes = prev_classes;
        self.player_class_locked = prev_class_locked;
        self.player_fatigue.clear();
        self.player_timeouts.clear();
        self.player_playstates.clear();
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
        match event {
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
                    if let Some(cls) = hero_card_id_to_class(&card_id) {
                        let ctrl = ent.controller;
                        let is_hero_power = card_id.to_ascii_lowercase().ends_with("hp")
                            || card_id.to_ascii_lowercase().ends_with("bp");
                        if ctrl > 0 && !is_hero_power {
                            self.lock_player_class_from_hero(ctrl, cls.to_string());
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
                    && card_id != "GAME_005"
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
            PowerEvent::EntitiesChosen { choice_id, .. } => {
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
                        let hero_cls = self.entities.get(&hid).and_then(|hero_ent| {
                            resolve_hero_class(&hero_ent.card_id, card_db).or_else(|| {
                                hero_ent
                                    .tags
                                    .get("CLASS")
                                    .and_then(|v| parse_class_tag_value(v))
                            })
                        });
                        if let Some(cls) = hero_cls {
                            self.lock_player_class_from_hero(pid, cls);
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
                        if !self.local_player_detected
                            && prev_zone.is_empty()
                            && !is_generated_card
                            && !ent.card_id.is_empty()
                            && ent.card_id != "GAME_005"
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
                        if turn <= 1 && ent.card_id != "GAME_005" && prev_zone == "DECK" {
                            ent.is_mulligan_kept = true;
                        }
                        if ent.card_id == "GAME_005" {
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

        // Detect hero class from HERO card_id, HERO_ENTITY mapping, or CardDB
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
            let is_hero = card_type == "HERO" || owner_from_hero_map.is_some();
            if is_hero {
                if let Some(cls) = resolve_hero_class(&card_id, card_db) {
                    self.lock_player_class_from_hero(effective_controller, cls);
                } else if let Some(cls_tag) = self
                    .entities
                    .get(&entity_id)
                    .and_then(|e| e.tags.get("CLASS"))
                    .and_then(|v| parse_class_tag_value(v))
                {
                    self.lock_player_class_from_hero(effective_controller, cls_tag);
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
                && card_type != "HERO"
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
                && card_type != "HERO"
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
                    && e.card_id != "GAME_005"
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

    /// C4: Compute face-reachable lethal board damage (`total` potential face damage across
    /// non-blocked characters, `ready` immediately face-reachable damage this turn).
    /// Excludes DORMANT, LAUNCHPAD (unlaunched Starships), CANT_ATTACK, FROZEN,
    /// CANT_ATTACK_HEROES, UNTOUCHABLE, TO_BE_DESTROYED, dead minions, freshly-played
    /// Rush-only minions (cannot hit hero on the turn played), and Titans with unused abilities.
    fn compute_board_attack(&self, player_id: i32, card_db: &CardDb) -> (i32, i32) {
        let mut total = 0;
        let mut ready = 0;
        for ent in self.entities.values() {
            if ent.controller != player_id || ent.zone != "PLAY" {
                continue;
            }
            let effective_type = if !ent.card_type.is_empty() {
                ent.card_type.as_str()
            } else {
                card_db
                    .get_by_id(&ent.card_id)
                    .map(|c| c.card_type.as_str())
                    .unwrap_or("")
            };
            if !matches!(effective_type, "MINION" | "HERO") {
                continue;
            }
            let is_pos = |k: &str| {
                ent.tags
                    .get(k)
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(|n| n > 0)
                    .unwrap_or(false)
            };
            if is_pos("DORMANT")
                || is_pos("LAUNCHPAD")
                || is_pos("CANT_ATTACK")
                || is_pos("FROZEN")
                || is_pos("CANT_ATTACK_HEROES")
                || is_pos("UNTOUCHABLE")
                || is_pos("TO_BE_DESTROYED")
            {
                continue;
            }
            let health = ent
                .tags
                .get("HEALTH")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let damage = ent
                .tags
                .get("DAMAGE")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            if health > 0 && damage >= health {
                continue;
            }
            let base_atk = ent
                .tags
                .get("ATK")
                .and_then(|v| v.parse::<i32>().ok())
                .or_else(|| card_db.get_by_id(&ent.card_id).and_then(|c| c.attack))
                .unwrap_or(0);
            if base_atk <= 0 {
                continue;
            }
            let windfury_val = ent
                .tags
                .get("WINDFURY")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let attacks_per_turn = if is_pos("MEGA_WINDFURY") || windfury_val >= 3 {
                4
            } else if windfury_val >= 1 {
                2
            } else {
                1
            };
            let num_attacks_this_turn = ent
                .tags
                .get("NUM_ATTACKS_THIS_TURN")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);

            total += base_atk * attacks_per_turn;

            let exhausted = is_pos("EXHAUSTED");
            let has_charge = is_pos("CHARGE")
                || (!is_pos("SILENCED")
                    && card_db
                        .get_by_id(&ent.card_id)
                        .map(|c| c.mechanics.iter().any(|m| m.eq_ignore_ascii_case("CHARGE")))
                        .unwrap_or(false));
            let has_rush = is_pos("RUSH")
                || (!is_pos("SILENCED")
                    && card_db
                        .get_by_id(&ent.card_id)
                        .map(|c| c.mechanics.iter().any(|m| m.eq_ignore_ascii_case("RUSH")))
                        .unwrap_or(false));
            let entered_this_turn = is_pos("JUST_PLAYED")
                || ent
                    .tags
                    .get("NUM_TURNS_IN_PLAY")
                    .and_then(|v| v.parse::<i32>().ok())
                    == Some(0)
                || (self.turn > 0 && ent.turn_entered_play == self.turn);
            // Newly played/summoned minions without Charge suffer summoning sickness (still sleeping)
            // and cannot attack on the turn they enter play; Rush minions cannot hit face that turn.
            let summoning_sick = effective_type == "MINION"
                && !has_charge
                && (is_pos("JUST_PLAYED")
                    || ent
                        .tags
                        .get("NUM_TURNS_IN_PLAY")
                        .and_then(|v| v.parse::<i32>().ok())
                        == Some(0)
                    || (self.turn > 0
                        && ent.turn_entered_play == self.turn
                        && num_attacks_this_turn == 0));
            let rush_cant_hit_face =
                effective_type == "MINION" && has_rush && !has_charge && entered_this_turn;

            let titan_locked = is_pos("TITAN")
                && !(is_pos("TITAN_ABILITY_USED_1")
                    && is_pos("TITAN_ABILITY_USED_2")
                    && is_pos("TITAN_ABILITY_USED_3"));

            if !exhausted && !summoning_sick && !rush_cant_hit_face && !titan_locked {
                let remaining_swings = (attacks_per_turn - num_attacks_this_turn).max(0);
                ready += base_atk * remaining_swings;
            }
        }
        (total, ready)
    }

    fn has_active_taunt(&self, player_id: i32, card_db: &CardDb) -> bool {
        self.entities.values().any(|ent| {
            if ent.controller != player_id || ent.zone != "PLAY" {
                return false;
            }
            let is_minion = ent.card_type == "MINION"
                || (ent.card_type.is_empty()
                    && !ent.card_id.is_empty()
                    && card_db
                        .get_by_id(&ent.card_id)
                        .map(|c| c.card_type.eq_ignore_ascii_case("MINION"))
                        .unwrap_or(false));
            if !is_minion {
                return false;
            }
            let is_pos = |k: &str| {
                ent.tags
                    .get(k)
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(|n| n > 0)
                    .unwrap_or(false)
            };
            if is_pos("STEALTH")
                || is_pos("DORMANT")
                || is_pos("IMMUNE")
                || is_pos("UNTOUCHABLE")
                || is_pos("CANT_BE_ATTACKED")
                || is_pos("LAUNCHPAD")
                || is_pos("TO_BE_DESTROYED")
            {
                return false;
            }
            let health = ent
                .tags
                .get("HEALTH")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let damage = ent
                .tags
                .get("DAMAGE")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            if health > 0 && damage >= health {
                return false;
            }
            match ent.tags.get("TAUNT") {
                Some(v) => v.parse::<i32>().map(|n| n > 0).unwrap_or(false),
                None => {
                    !is_pos("SILENCED")
                        && !ent.card_id.is_empty()
                        && card_db
                            .get_by_id(&ent.card_id)
                            .map(|c| c.mechanics.iter().any(|m| m.eq_ignore_ascii_case("TAUNT")))
                            .unwrap_or(false)
                }
            }
        })
    }

    pub fn snapshot(&self, card_db: &CardDb) -> GameStateSnapshot {
        let local_pid = self.local_player_id;
        let opp_pid = if local_pid == 1 { 2 } else { 1 };

        // 1. Build player deck list (reconcile active deck code with drawn entities + generated cards in DECK)
        let mut player_deck_map: HashMap<(String, bool), ResolvedDeckCard> = HashMap::new();

        if let Some(deck) = &self.active_deck {
            for entry in &deck.cards {
                if entry.sideboard_owner.is_some() {
                    continue;
                }
                let info = card_db.get_by_dbf(entry.dbf_id);
                let card_id = info
                    .map(|c| c.card_id.clone())
                    .unwrap_or_else(|| format!("DBF_{}", entry.dbf_id));
                let item = player_deck_map
                    .entry((card_id.clone(), false))
                    .or_insert_with(|| {
                        ResolvedDeckCard::from_card_info(
                            entry.dbf_id,
                            card_id,
                            format!("卡牌 #{}", entry.dbf_id),
                            info,
                            0,
                            0,
                            false,
                        )
                    });
                item.count += entry.count;
                item.remaining += entry.count as i32;
            }

            // Subtract drawn base entities using their original pre-transform deck identity,
            // plus reconciled non-generated cards observed outside DECK after a reconnect snapshot.
            let mut deducted_entities: HashSet<i32> = HashSet::new();
            for (&eid, ent) in &self.entities {
                if ent.effective_initial_controller() != local_pid || ent.has_any_creator() {
                    continue;
                }
                if ent.card_id == "GAME_005"
                    || matches!(
                        ent.card_type.as_str(),
                        "HERO" | "HERO_POWER" | "ENCHANTMENT" | "GAME" | "PLAYER"
                    )
                {
                    continue;
                }
                let transformed_away = ent.transformed
                    && !ent.original_card_id.is_empty()
                    && !ent.card_id.is_empty()
                    && ent.card_id != ent.original_card_id;
                let left_local_deck =
                    ent.zone != "DECK" || ent.controller != local_pid || transformed_away;
                if !left_local_deck {
                    continue;
                }
                let is_confirmed_base = self.drawn_from_base_entities.contains(&eid)
                    || (ent.initial_in_deck && left_local_deck)
                    || (self.reconnected_match
                        && matches!(
                            ent.zone.as_str(),
                            "HAND" | "PLAY" | "GRAVEYARD" | "SECRET" | "REMOVEDFROMGAME"
                        ));
                if !is_confirmed_base {
                    continue;
                }
                if let Some(deduct_id) = ent.base_deck_card_id() {
                    if let Some(card) = player_deck_map.get_mut(&(deduct_id.to_string(), false)) {
                        card.remaining = (card.remaining - 1).max(0);
                        deducted_entities.insert(eid);
                    }
                }
            }
            // Account for base entities drawn before reconnect that have not yet reappeared in the reconnect dump
            for (&eid, origin) in &self.pre_reconnect_origins {
                if deducted_entities.contains(&eid)
                    || self.entities.contains_key(&eid)
                    || !origin.was_drawn
                    || !origin.initial_in_deck
                    || origin.initial_controller != local_pid
                    || origin.original_card_id.is_empty()
                {
                    continue;
                }
                if let Some(card) = player_deck_map.get_mut(&(origin.original_card_id.clone(), false))
                {
                    card.remaining = (card.remaining - 1).max(0);
                }
            }
        }

        // Add any shuffled / generated / transformed cards currently in local player's DECK
        for ent in self.entities.values() {
            let transformed_in_deck = ent.transformed
                && !ent.original_card_id.is_empty()
                && !ent.card_id.is_empty()
                && ent.card_id != ent.original_card_id;
            if ent.controller == local_pid
                && ent.zone == "DECK"
                && !ent.card_id.is_empty()
                && (ent.has_any_creator()
                    || !ent.initial_in_deck
                    || transformed_in_deck
                    || self.active_deck.is_none())
            {
                let info = card_db.get_by_id(&ent.card_id);
                let is_gen = ent.has_any_creator() || !ent.initial_in_deck || transformed_in_deck;
                let item = player_deck_map
                    .entry((ent.card_id.clone(), is_gen))
                    .or_insert_with(|| {
                        ResolvedDeckCard::from_card_info(
                            0,
                            ent.card_id.clone(),
                            ent.card_id.clone(),
                            info,
                            0,
                            0,
                            is_gen,
                        )
                    });
                item.count += 1;
                item.remaining += 1;
            }
        }

        let mut player_deck: Vec<ResolvedDeckCard> = player_deck_map.into_values().collect();
        player_deck.sort_by(|a, b| {
            a.cost
                .cmp(&b.cost)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.generated.cmp(&b.generated))
        });

        let player_deck_entities = self
            .entities
            .values()
            .filter(|e| e.controller == local_pid && e.zone == "DECK")
            .count() as i32;
        let ledger_remaining: i32 = player_deck.iter().map(|c| c.remaining).sum();
        let unrestored_local_deck = if self.reconnected_match {
            self.pre_reconnect_origins
                .values()
                .filter(|o| o.initial_controller == local_pid && !o.was_drawn)
                .count() as i32
        } else {
            0
        };
        let reconnect_partial = self.reconnected_match
            && !self.reconnect_snapshot_complete
            && (unrestored_local_deck > 0 || (player_deck_entities == 0 && ledger_remaining > 0));
        let local_deck_synced = !reconnect_partial
            && self.entities.values().any(|e| {
                (e.effective_initial_controller() == local_pid || e.controller == local_pid)
                    && (e.initial_in_deck || e.zone == "DECK")
            });
        let player_deck_count = if reconnect_partial {
            player_deck_entities
                .max(ledger_remaining)
                .max(unrestored_local_deck)
        } else if self.in_game && local_deck_synced {
            player_deck_entities
        } else if self.in_game && player_deck_entities > 0 {
            player_deck_entities
        } else {
            ledger_remaining
        };

        let mut player_hand_entities: Vec<&Entity> = self
            .entities
            .values()
            .filter(|e| e.controller == local_pid && e.zone == "HAND")
            .collect();
        player_hand_entities.sort_by_key(|e| (e.zone_position, e.id));
        let player_hand_count = player_hand_entities.len() as i32;
        let player_hand: Vec<ResolvedDeckCard> = player_hand_entities
            .into_iter()
            .map(|ent| {
                let info = card_db.get_by_id(&ent.card_id);
                let card_id = if ent.card_id.is_empty() {
                    format!("ENT_{}", ent.id)
                } else {
                    ent.card_id.clone()
                };
                let fallback_name = if ent.card_id.is_empty() {
                    "未知手牌".to_string()
                } else {
                    ent.card_id.clone()
                };
                ResolvedDeckCard::from_card_info(
                    0,
                    card_id,
                    fallback_name,
                    info,
                    1,
                    1,
                    ent.creator_id.is_some(),
                )
            })
            .collect();

        let draw_prob_one = if player_deck_count > 0 {
            (1.0 / player_deck_count as f64) * 100.0
        } else {
            0.0
        };
        let draw_prob_two = if player_deck_count > 0 {
            ((2.0 / player_deck_count as f64).min(1.0)) * 100.0
        } else {
            0.0
        };

        // 2a. Local player played cards
        let mut player_played_map: HashMap<String, ResolvedDeckCard> = HashMap::new();
        for &eid in &self.player_played_entities {
            if let Some(ent) = self.entities.get(&eid) {
                if ent.card_id.is_empty() || ent.controller != local_pid {
                    continue;
                }
                let info = card_db.get_by_id(&ent.card_id);
                let item = player_played_map
                    .entry(ent.card_id.clone())
                    .or_insert_with(|| {
                        ResolvedDeckCard::from_card_info(
                            0,
                            ent.card_id.clone(),
                            ent.card_id.clone(),
                            info,
                            0,
                            0,
                            ent.creator_id.is_some(),
                        )
                    });
                item.count += 1;
                item.remaining += 1;
            }
        }
        let mut player_played: Vec<ResolvedDeckCard> = player_played_map.into_values().collect();
        player_played.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));

        // 2b. Opponent played cards
        let mut opp_played_map: HashMap<String, ResolvedDeckCard> = HashMap::new();
        for &eid in &self.opponent_played_entities {
            if let Some(ent) = self.entities.get(&eid) {
                if ent.card_id.is_empty() || ent.controller == local_pid {
                    continue;
                }
                let info = card_db.get_by_id(&ent.card_id);
                let item = opp_played_map
                    .entry(ent.card_id.clone())
                    .or_insert_with(|| {
                        ResolvedDeckCard::from_card_info(
                            0,
                            ent.card_id.clone(),
                            ent.card_id.clone(),
                            info,
                            0,
                            0,
                            ent.creator_id.is_some(),
                        )
                    });
                item.count += 1;
                item.remaining += 1;
            }
        }
        let mut opponent_played: Vec<ResolvedDeckCard> = opp_played_map.into_values().collect();
        opponent_played.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));

        // 3. Opponent hand cards (deep metadata: DISPLAYED_CREATOR/CREATOR/CREATOR_DBID, remembered card, enchantments, buffs)
        let mut attachments_by_target: HashMap<i32, Vec<String>> = HashMap::new();
        for ent in self.entities.values() {
            if matches!(ent.zone.as_str(), "PLAY" | "HAND")
                && ent.card_type == "ENCHANTMENT"
                && !ent.card_id.is_empty()
            {
                if let Some(target_id) = ent
                    .tags
                    .get("ATTACHED")
                    .and_then(|v| v.parse::<i32>().ok())
                {
                    let ench_name = card_db
                        .get_by_id(&ent.card_id)
                        .map(|c| c.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| ent.card_id.clone());
                    attachments_by_target
                        .entry(target_id)
                        .or_default()
                        .push(ench_name);
                }
            }
        }

        let mut opponent_hand: Vec<OpponentHandCard> = self
            .entities
            .values()
            .filter(|e| e.controller == opp_pid && e.zone == "HAND")
            .map(|e| {
                let effective_cid = if e.hide_from_opponent_hand {
                    None
                } else if !e.card_id.is_empty() {
                    Some(e.card_id.as_str())
                } else if !e.remembered_card_id.is_empty() {
                    Some(e.remembered_card_id.as_str())
                } else {
                    None
                };

                // Creator resolution priority: DISPLAYED_CREATOR > CREATOR > CREATOR_DBID
                let creator_info = e
                    .displayed_creator_id
                    .and_then(|cid| self.entities.get(&cid))
                    .and_then(|ce| {
                        let cid = if !ce.card_id.is_empty() {
                            &ce.card_id
                        } else {
                            &ce.remembered_card_id
                        };
                        card_db.get_by_id(cid)
                    })
                    .or_else(|| {
                        e.creator_id
                            .and_then(|cid| self.entities.get(&cid))
                            .and_then(|ce| {
                                let cid = if !ce.card_id.is_empty() {
                                    &ce.card_id
                                } else {
                                    &ce.remembered_card_id
                                };
                                card_db.get_by_id(cid)
                            })
                    })
                    .or_else(|| e.creator_dbf_id.and_then(|dbf| card_db.get_by_dbf(dbf)));

                let creator_name = creator_info.map(|info| info.name.clone());
                let creator_card_id = creator_info.map(|info| info.card_id.clone());

                let revealed_info = effective_cid.and_then(|cid| card_db.get_by_id(cid));
                let base_cost = revealed_info.map(|c| c.cost);
                let tag_cost = e.tags.get("COST").and_then(|v| v.parse::<i32>().ok());
                let current_cost = tag_cost.or(base_cost);

                let buff_attack = match (
                    revealed_info.and_then(|c| c.attack),
                    e.tags.get("ATK").and_then(|v| v.parse::<i32>().ok()),
                ) {
                    (Some(base), Some(cur)) => cur - base,
                    _ => 0,
                };
                let buff_health = match (
                    revealed_info.and_then(|c| c.health),
                    e.tags.get("HEALTH").and_then(|v| v.parse::<i32>().ok()),
                ) {
                    (Some(base), Some(cur)) => cur - base,
                    _ => 0,
                };
                let enchantment_names = attachments_by_target
                    .get(&e.id)
                    .cloned()
                    .unwrap_or_default();
                let cost_changed = matches!((base_cost, current_cost), (Some(b), Some(c)) if b != c);
                let is_buffed = buff_attack > 0
                    || buff_health > 0
                    || !enchantment_names.is_empty()
                    || cost_changed;

                let is_coin = effective_cid
                    .map(|cid| is_coin_card(cid, card_db))
                    .unwrap_or(false);
                let is_generated = e.displayed_creator_id.is_some()
                    || e.creator_id.is_some()
                    || e.creator_dbf_id.is_some()
                    || e.origin_kind == "GENERATED";
                let origin_kind = if !e.origin_kind.is_empty() {
                    e.origin_kind.clone()
                } else if is_coin {
                    "COIN".to_string()
                } else if is_generated {
                    "GENERATED".to_string()
                } else if e.is_mulligan_kept {
                    "MULLIGAN".to_string()
                } else {
                    "DRAW".to_string()
                };

                OpponentHandCard {
                    entity_id: e.id,
                    zone_position: e.zone_position,
                    turn_acquired: e.turn_entered_hand.max(1),
                    is_mulligan: e.is_mulligan_kept,
                    is_coin,
                    is_generated,
                    creator_name,
                    creator_card_id,
                    origin_kind,
                    revealed_card_id: effective_cid.map(|s| s.to_string()),
                    revealed_name: revealed_info
                        .map(|c| c.name.clone())
                        .or_else(|| effective_cid.map(|s| s.to_string())),
                    cost: current_cost,
                    base_cost,
                    current_cost,
                    buff_attack,
                    buff_health,
                    enchantment_names,
                    is_buffed,
                }
            })
            .collect();
        opponent_hand.sort_by_key(|c| (c.zone_position, c.entity_id));

        // 3a. Highlander / Deck Duplicate Status
        let deck_status = self.compute_deck_status(&player_deck, local_pid, card_db);

        // 3ab. Known Deck Top / Bottom Order
        let player_remaining_by_cid: HashMap<String, i32> = {
            let mut m = HashMap::new();
            for c in &player_deck {
                if c.remaining > 0 {
                    *m.entry(c.card_id.clone()).or_insert(0) += c.remaining;
                }
            }
            m
        };
        let player_deck_top = self.resolve_deck_order_list(local_pid, true, None, card_db);
        let player_deck_bottom = self.resolve_deck_order_list(
            local_pid,
            false,
            if self.active_deck.is_some() || !player_remaining_by_cid.is_empty() {
                Some(&player_remaining_by_cid)
            } else {
                None
            },
            card_db,
        );
        let opponent_deck_top = self.resolve_deck_order_list(opp_pid, true, None, card_db);
        let opponent_known_deck = self.compute_opponent_known_deck(opp_pid, card_db);

        // 3ac. Graveyard Snapshots
        let player_graveyard = self
            .graveyards
            .get(&local_pid)
            .map(|g| build_graveyard_snapshot(g, card_db))
            .unwrap_or_default();
        let opponent_graveyard = self
            .graveyards
            .get(&opp_pid)
            .map(|g| build_graveyard_snapshot(g, card_db))
            .unwrap_or_default();

        // 3ad. Sideboard Groups (e.g. E.T.C., Zilliax Deluxe 3000) with live used-card deduction
        let player_sideboards = self.compute_player_sideboards(local_pid, card_db);

        let opponent_deck_count = self
            .entities
            .values()
            .filter(|e| e.controller == opp_pid && e.zone == "DECK")
            .count() as i32;

        // Check whether local player's live deck (or hand before play) contains Y'Shaarj
        let has_yshaarj_in_live_deck = self.entities.values().any(|e| {
            e.controller == local_pid
                && matches!(e.zone.as_str(), "DECK" | "HAND")
                && !e.card_id.is_empty()
                && card_db
                    .get_by_id(&e.card_id)
                    .map(is_yshaarj_card)
                    .unwrap_or(false)
        });

        let player_fatigue = *self.player_fatigue.get(&local_pid).unwrap_or(&0);
        let opponent_fatigue = *self.player_fatigue.get(&opp_pid).unwrap_or(&0);

        // 3ae. Standard Mechanic Counters (C'Thun, Herald, Deathwing, Imbue, Kindred, Y'Shaarj, Fatigue)
        let player_counter_ctx = CounterContext {
            is_local_player: true,
            in_game: self.in_game,
            turn: self.turn,
            deck_remaining: player_deck_count,
            fatigue: player_fatigue,
            active_deck: self.active_deck.as_ref(),
            has_yshaarj_in_live_deck,
        };
        let opponent_counter_ctx = CounterContext {
            is_local_player: false,
            in_game: self.in_game,
            turn: self.turn,
            deck_remaining: opponent_deck_count,
            fatigue: opponent_fatigue,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
        };
        let player_counters = build_mechanic_counters(
            self.mechanic_states
                .get(&local_pid)
                .unwrap_or(&PlayerMechanicState::default()),
            &player_counter_ctx,
            card_db,
        );
        let opponent_counters = build_mechanic_counters(
            self.mechanic_states
                .get(&opp_pid)
                .unwrap_or(&PlayerMechanicState::default()),
            &opponent_counter_ctx,
            card_db,
        );

        // 3af. Active Discover Pool (live EntityChoices trigger for local player, finite pool <= 80)
        let player_class_str = self
            .player_classes
            .get(&local_pid)
            .cloned()
            .or_else(|| self.active_deck.as_ref().map(|d| d.hero_class.clone()))
            .unwrap_or_else(|| "NEUTRAL".to_string());
        let active_discover_pool = self.pending_choice.as_ref().and_then(|pc| {
            if pc.player_id != local_pid
                || pc.choice_type != "GENERAL"
                || pc.is_dredge
                || pc.is_put_others_on_bottom
                || pc.source_card_id.is_empty()
            {
                return None;
            }
            let pool = query_discover_pool(
                &pc.source_card_id,
                &player_class_str,
                self.is_standard_card_pool(),
                card_db,
            )?;
            if pool.total_count <= 80 {
                Some(pool)
            } else {
                None
            }
        });

        // 3b. Face-reachable Board Attack Calculator (respects Windfury/Frozen/CantAttack/CantAttackHeroes/Rush/Charge/Dormant/Launchpad/Exhausted/Titan)
        let (player_board_attack, player_ready_attack) =
            self.compute_board_attack(local_pid, card_db);
        let (opponent_board_attack, opponent_ready_attack) =
            self.compute_board_attack(opp_pid, card_db);
        let opponent_has_taunt = self.has_active_taunt(opp_pid, card_db);
        let player_has_taunt = self.has_active_taunt(local_pid, card_db);

        // 4. Turn / Mulligan timer (driven by Power.log `tag=TIMEOUT`: T1=45s, T2=55s, T3+=75s; Mulligan=75s)
        let player_turn_num = (self.turn + 1) / 2;
        let turn_duration = if self.phase == "MULLIGAN" {
            75
        } else if let Some(&secs) = self.player_timeouts.get(&self.current_player_id) {
            secs
        } else {
            match player_turn_num {
                0 | 1 => 45,
                2 => 55,
                _ => 75,
            }
        };
        let wall_elapsed = self
            .turn_started_at
            .map(|t| t.elapsed().as_secs() as i32)
            .unwrap_or(0);
        let elapsed = match (self.log_clock_secs, self.turn_started_log_secs) {
            (Some(now_log), Some(turn_log)) if now_log >= turn_log => {
                let since_last_log = self
                    .last_log_wall
                    .map(|w| w.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                ((now_log - turn_log + since_last_log).floor() as i32).max(wall_elapsed)
            }
            _ => wall_elapsed,
        };
        let turn_seconds_remaining = if self.in_game {
            (turn_duration - elapsed).max(0)
        } else {
            turn_duration
        };

        GameStateSnapshot {
            in_game: self.in_game,
            scene: self.scene.clone(),
            phase: self.phase.clone(),
            game_format: self.game_format.clone(),
            turn: player_turn_num,
            is_player_turn: self.current_player_id == local_pid,
            went_first: self
                .first_player_id
                .map(|fpid| fpid == local_pid)
                .unwrap_or(self.went_first),
            turn_seconds_remaining,
            turn_duration,
            player_name: self
                .player_names
                .get(&local_pid)
                .cloned()
                .unwrap_or_else(|| "我方".to_string()),
            opponent_name: self
                .player_names
                .get(&opp_pid)
                .cloned()
                .unwrap_or_else(|| "对手".to_string()),
            player_class: self
                .player_classes
                .get(&local_pid)
                .cloned()
                .or_else(|| self.active_deck.as_ref().map(|d| d.hero_class.clone()))
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            opponent_class: self
                .player_classes
                .get(&opp_pid)
                .cloned()
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            active_deck_id: self.active_deck.as_ref().map(|d| d.id.clone()),
            active_deck_name: self.active_deck.as_ref().map(|d| d.name.clone()),
            suggested_deck_id: self.suggested_deck.as_ref().map(|(id, _)| id.clone()),
            suggested_deck_name: self.suggested_deck.as_ref().map(|(_, n)| n.clone()),
            player_deck,
            player_hand,
            player_played,
            player_deck_count,
            player_hand_count,
            player_fatigue: *self.player_fatigue.get(&local_pid).unwrap_or(&0),
            draw_prob_one,
            draw_prob_two,
            opponent_played,
            opponent_hand,
            opponent_known_deck,
            opponent_deck_count,
            opponent_fatigue: *self.player_fatigue.get(&opp_pid).unwrap_or(&0),
            player_board_attack,
            player_ready_attack,
            opponent_board_attack,
            opponent_ready_attack,
            opponent_has_taunt,
            player_has_taunt,
            active_secrets: self.secret_engine.active.clone(),
            last_event: self.last_event.clone(),
            deck_status,
            player_deck_top,
            player_deck_bottom,
            opponent_deck_top,
            player_graveyard,
            opponent_graveyard,
            player_sideboards,
            player_counters,
            opponent_counters,
            active_discover_pool,
        }
    }

    fn compute_opponent_known_deck(&self, opp_pid: i32, card_db: &CardDb) -> Vec<ResolvedDeckCard> {
        let mut real_entities_by_cid: HashMap<String, HashSet<i32>> = HashMap::new();
        let mut triggered_cids: HashSet<String> = HashSet::new();

        for e in self.entities.values() {
            if e.controller != opp_pid {
                continue;
            }
            let Some(ref cid) = e.sog_revealed_card_id else {
                continue;
            };
            if cid.is_empty() {
                continue;
            }
            // Cards that destroy/remove themselves at Start of Game (e.g. C'Thun the Shattered)
            // without ever being played are no longer inside the opponent's deck.
            if e.zone == "REMOVEDFROMGAME" && !self.opponent_played_entities.contains(&e.id) {
                continue;
            }
            if matches!(
                e.zone.as_str(),
                "DECK" | "HAND" | "PLAY" | "GRAVEYARD" | "SECRET"
            ) {
                real_entities_by_cid
                    .entry(cid.clone())
                    .or_default()
                    .insert(e.id);
            } else {
                triggered_cids.insert(cid.clone());
            }
        }

        for (pid, eid_opt, cid) in &self.sog_triggers {
            if *pid != opp_pid || cid.is_empty() {
                continue;
            }
            if let Some(eid) = eid_opt {
                if let Some(ent) = self.entities.get(eid) {
                    if ent.zone == "REMOVEDFROMGAME"
                        && !self.opponent_played_entities.contains(eid)
                    {
                        continue;
                    }
                }
            }
            triggered_cids.insert(cid.clone());
        }

        let mut all_cids: HashSet<String> = real_entities_by_cid.keys().cloned().collect();
        all_cids.extend(triggered_cids.iter().cloned());

        let mut out = Vec::new();
        for cid in all_cids {
            let info = card_db.get_by_id(&cid);
            let max_copies = if info
                .map(|i| i.rarity.eq_ignore_ascii_case("LEGENDARY"))
                .unwrap_or(false)
            {
                1usize
            } else {
                2usize
            };
            let detected = if let Some(set) = real_entities_by_cid.get(&cid) {
                set.len().min(max_copies)
            } else if triggered_cids.contains(&cid) {
                1
            } else {
                0
            };
            if detected == 0 {
                continue;
            }

            // Deduct copies the opponent has already played, put on board/secret, or discarded/burned.
            let mut used_ids: HashSet<i32> = HashSet::new();
            for e in self.entities.values() {
                if e.controller != opp_pid {
                    continue;
                }
                let matches_cid = e.card_id == cid
                    || e.remembered_card_id == cid
                    || e.original_card_id == cid;
                if !matches_cid {
                    continue;
                }
                let is_used = self.opponent_played_entities.contains(&e.id)
                    || matches!(
                        e.zone.as_str(),
                        "PLAY" | "GRAVEYARD" | "SECRET" | "REMOVEDFROMGAME"
                    );
                if is_used {
                    used_ids.insert(e.id);
                }
            }

            let remaining = (detected as i32 - used_ids.len() as i32).max(0);
            if remaining <= 0 {
                continue;
            }

            out.push(ResolvedDeckCard {
                dbf_id: info.map(|i| i.dbf_id).unwrap_or(0),
                card_id: cid.clone(),
                name: info.map(|i| i.name.clone()).unwrap_or_else(|| cid.clone()),
                cost: info.map(|i| i.cost).unwrap_or(0),
                rarity: info
                    .map(|i| i.rarity.clone())
                    .unwrap_or_else(|| "COMMON".to_string()),
                card_class: info
                    .map(|i| i.card_class.clone())
                    .unwrap_or_else(|| "NEUTRAL".to_string()),
                count: remaining as u32,
                remaining,
                generated: false,
                text: info.map(|i| i.text.clone()).unwrap_or_default(),
                attack: info.and_then(|i| i.attack),
                health: info.and_then(|i| i.health),
                spell_school: info.and_then(|i| i.spell_school.clone()),
                races: info.map(|i| i.races.clone()).unwrap_or_default(),
                mechanics: info.map(|i| i.mechanics.clone()).unwrap_or_default(),
            });
        }

        out.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
        out
    }

    fn compute_player_sideboards(&self, local_pid: i32, card_db: &CardDb) -> Vec<SideboardGroup> {
        let Some(deck) = &self.active_deck else {
            return Vec::new();
        };
        let mut by_owner: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for entry in &deck.cards {
            if let Some(owner_dbf) = entry.sideboard_owner {
                by_owner
                    .entry(owner_dbf)
                    .or_default()
                    .push((entry.dbf_id, entry.count));
            }
        }
        if by_owner.is_empty() {
            return Vec::new();
        }

        let mut groups = Vec::new();
        for (owner_dbf_id, items) in by_owner {
            let owner_info = card_db.get_by_dbf(owner_dbf_id);
            let owner_card_id = owner_info
                .map(|c| c.card_id.clone())
                .unwrap_or_else(|| format!("DBF_{}", owner_dbf_id));
            let owner_name = owner_info
                .map(|c| c.name.clone())
                .unwrap_or_else(|| format!("侧板 #{}", owner_dbf_id));

            // Count cards generated by this sideboard owner that have entered HAND/PLAY/GRAVEYARD/SECRET
            let mut used_counts: HashMap<String, i32> = HashMap::new();
            for ent in self.entities.values() {
                if ent.controller != local_pid || ent.card_id.is_empty() {
                    continue;
                }
                if !matches!(ent.zone.as_str(), "HAND" | "PLAY" | "GRAVEYARD" | "SECRET") {
                    continue;
                }
                let created_by_owner = ent.creator_dbf_id == Some(owner_dbf_id)
                    || ent
                        .displayed_creator_id
                        .or(ent.creator_id)
                        .and_then(|cid| self.entities.get(&cid))
                        .map(|ce| ce.card_id == owner_card_id)
                        .unwrap_or(false);
                if created_by_owner {
                    *used_counts.entry(ent.card_id.clone()).or_insert(0) += 1;
                }
            }

            let mut cards: Vec<ResolvedDeckCard> = items
                .into_iter()
                .map(|(dbf_id, count)| {
                    let info = card_db.get_by_dbf(dbf_id);
                    let card_id = info
                        .map(|c| c.card_id.clone())
                        .unwrap_or_else(|| format!("DBF_{}", dbf_id));
                    let used = *used_counts.get(&card_id).unwrap_or(&0);
                    let remaining = (count as i32 - used).max(0);
                    ResolvedDeckCard::from_card_info(
                        dbf_id,
                        card_id,
                        format!("卡牌 #{}", dbf_id),
                        info,
                        count,
                        remaining,
                        false,
                    )
                })
                .collect();
            cards.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
            groups.push(SideboardGroup {
                owner_dbf_id,
                owner_card_id,
                owner_name,
                cards,
            });
        }
        groups.sort_by(|a, b| a.owner_name.cmp(&b.owner_name));
        groups
    }

    fn compute_deck_status(
        &self,
        player_deck: &[ResolvedDeckCard],
        local_pid: i32,
        card_db: &CardDb,
    ) -> DeckStatusSummary {
        let mut is_highlander_deck = false;

        // Check active deck composition & highlander payoff cards
        if let Some(deck) = &self.active_deck {
            let main_cards: Vec<_> = deck
                .cards
                .iter()
                .filter(|c| c.sideboard_owner.is_none())
                .collect();
            let all_singletons = !main_cards.is_empty() && main_cards.iter().all(|c| c.count == 1);
            let has_payoff = main_cards.iter().any(|c| {
                card_db
                    .get_by_dbf(c.dbf_id)
                    .map(is_highlander_payoff_card)
                    .unwrap_or(false)
            });
            if all_singletons && has_payoff {
                is_highlander_deck = true;
            }
        }

        // Also detect Highlander payoff card seen in local player's entities during match
        if !is_highlander_deck {
            is_highlander_deck = self.entities.values().any(|e| {
                e.controller == local_pid
                    && !e.card_id.is_empty()
                    && card_db
                        .get_by_id(&e.card_id)
                        .map(is_highlander_payoff_card)
                        .unwrap_or(false)
            });
        }

        // Aggregate remaining count per card_id across base + generated deck cards
        let mut agg: HashMap<String, (String, i32, bool)> = HashMap::new();
        for card in player_deck {
            if card.remaining <= 0 {
                continue;
            }
            let entry = agg
                .entry(card.card_id.clone())
                .or_insert_with(|| (card.name.clone(), 0, false));
            entry.1 += card.remaining;
            entry.2 = entry.2 || card.generated;
        }

        let mut duplicates: Vec<DuplicateCardEntry> = agg
            .into_iter()
            .filter(|(_, (_, cnt, _))| *cnt >= 2)
            .map(|(card_id, (name, count, is_generated))| DuplicateCardEntry {
                card_id,
                name,
                count,
                is_generated,
            })
            .collect();
        duplicates.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

        let has_duplicates = !duplicates.is_empty();
        DeckStatusSummary {
            is_highlander_deck,
            has_duplicates,
            duplicates,
        }
    }

    fn resolve_deck_order_list(
        &self,
        player_id: i32,
        top: bool,
        remaining_by_cid: Option<&HashMap<String, i32>>,
        card_db: &CardDb,
    ) -> Vec<ResolvedDeckCard> {
        let Some(order) = self.deck_orders.get(&player_id) else {
            return Vec::new();
        };
        let ids = if top {
            &order.known_top
        } else {
            &order.known_bottom
        };
        let mut emitted_counts: HashMap<String, i32> = HashMap::new();
        let mut result: Vec<ResolvedDeckCard> = ids
            .iter()
            .filter_map(|eid| {
                let ent = self.entities.get(eid)?;
                if ent.zone != "DECK" {
                    return None;
                }
                let cid = if !ent.card_id.is_empty() {
                    &ent.card_id
                } else if !ent.remembered_card_id.is_empty() {
                    &ent.remembered_card_id
                } else {
                    return None;
                };
                *emitted_counts.entry(cid.clone()).or_insert(0) += 1;
                let info = card_db.get_by_id(cid);
                Some(ResolvedDeckCard::from_card_info(
                    0,
                    cid.clone(),
                    cid.clone(),
                    info,
                    1,
                    1,
                    ent.creator_id.is_some() || !ent.initial_in_deck,
                ))
            })
            .collect();

        if !top && !order.known_bottom_cards.is_empty() {
            let live_deck_count = self
                .entities
                .values()
                .filter(|e| e.controller == player_id && e.zone == "DECK")
                .count();
            if live_deck_count > 0 {
                for cid in &order.known_bottom_cards {
                    if result.len() >= live_deck_count {
                        break;
                    }
                    let already = *emitted_counts.get(cid).unwrap_or(&0);
                    if let Some(rem_map) = remaining_by_cid {
                        let rem = *rem_map.get(cid).unwrap_or(&0);
                        if already >= rem {
                            continue;
                        }
                    }
                    *emitted_counts.entry(cid.clone()).or_insert(0) += 1;
                    let info = card_db.get_by_id(cid);
                    result.push(ResolvedDeckCard::from_card_info(
                        0,
                        cid.clone(),
                        cid.clone(),
                        info,
                        1,
                        1,
                        false,
                    ));
                }
            }
        }
        result
    }
}

fn build_graveyard_snapshot(log: &PlayerGraveyardLog, card_db: &CardDb) -> GraveyardSnapshot {
    let aggregate = |items: &[(i32, String)]| -> Vec<ResolvedDeckCard> {
        let mut map: HashMap<String, ResolvedDeckCard> = HashMap::new();
        for (_, cid) in items {
            let info = card_db.get_by_id(cid);
            let entry = map.entry(cid.clone()).or_insert_with(|| {
                ResolvedDeckCard::from_card_info(0, cid.clone(), cid.clone(), info, 0, 0, false)
            });
            entry.count += 1;
            entry.remaining += 1;
        }
        let mut vec: Vec<ResolvedDeckCard> = map.into_values().collect();
        vec.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
        vec
    };

    GraveyardSnapshot {
        dead_minions: aggregate(&log.dead_minions),
        cast_spells: aggregate(&log.cast_spells),
        discarded_cards: aggregate(&log.discarded_cards),
        burned_cards: aggregate(&log.burned_cards),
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
    if info.card_id == "GAME_005"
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

fn is_highlander_payoff_card(info: &crate::models::CardInfo) -> bool {
    const KNOWN_HIGHLANDER_IDS: &[&str] = &[
        "WW_0700", "LOE_011", "ULD_238", "ULD_003", "ULD_152", "ULD_240", "ULD_726", "WW_336",
        "WW_381", "WW_429", "WW_391", "WW_827", "WW_367", "WW_379", "CFM_621", "CFM_020",
        "CFM_685", "CFM_606", "DRG_258",
    ];
    if KNOWN_HIGHLANDER_IDS.iter().any(|&id| id == info.card_id) {
        return true;
    }
    let lower = info.text.to_lowercase();
    info.text.contains("没有相同的牌")
        || info.text.contains("没有重复")
        || lower.contains("no duplicates")
}

/// Returns true if `card_id` represents The Coin or any Hearthstone Cosmetic Coin variant
/// (e.g. `GAME_005`, `VAN_GAME_005`, `REV_COIN1`, `VAC_COIN2`, `GDB_COIN1`, etc.).
pub(crate) fn is_coin_card(card_id: &str, card_db: &CardDb) -> bool {
    if card_id.is_empty() {
        return false;
    }
    let up = card_id.to_ascii_uppercase();
    if up == "GAME_005" || up.ends_with("_GAME_005") {
        return true;
    }
    // Cosmetic coin IDs follow `COIN`, `COIN_01`, or `<SET>_COIN<digits/suffix>` (e.g. `WW_COIN1`, `VAC_COIN2`)
    if let Some(rest) = up.strip_prefix("COIN") {
        if rest.is_empty()
            || rest.starts_with('_')
            || rest.chars().all(|c| c.is_ascii_digit() || c == 'A' || c == 'B')
        {
            return true;
        }
    }
    if let Some((_, suffix)) = up.rsplit_once("_COIN") {
        if suffix.is_empty()
            || suffix.starts_with('_')
            || suffix
                .chars()
                .all(|c| c.is_ascii_digit() || c == 'A' || c == 'B' || c == 'T')
        {
            return true;
        }
    }
    if let Some(info) = card_db.get_by_id(card_id) {
        if info.cost == 0
            && info.card_type.eq_ignore_ascii_case("SPELL")
            && matches!(info.name.trim(), "幸运币" | "幸運幣" | "The Coin")
        {
            return true;
        }
    }
    false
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
            "D 20:00:00.012 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 20:00:00.013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=5 CardID=HERO_05",
            "D 20:00:00.014 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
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

        // Step 5: Live Discover trigger via DebugPrintEntityChoices (Wand Thief SCH_350 -> Standard Mage Spells)
        for line in [
            "D 21:03:00.001 GameState.DebugPrintEntityChoices() - id=9 Player=Alice#1234 TaskList=99 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 21:03:00.002 GameState.DebugPrintEntityChoices() -   Source=[entityName=魔杖窃贼 id=80 zone=PLAY zonePos=1 cardId=SCH_350 player=1]",
        ] {
            if let Some(ev) = parse_power_line(line) {
                gs.apply_event(ev, &db, &[]);
            }
        }
        let pool = gs
            .snapshot(&db)
            .active_discover_pool
            .expect("live discover pool should trigger");
        assert!(pool.is_standard_pool, "Casual + FT_STANDARD must use Standard discover pool");
        assert!(!pool.candidates.iter().any(|c| c.card_id == "EX1_295"));

        // EntitiesChosen clears active_discover_pool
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
        assert!(snap.opponent_has_taunt);
        assert!(!snap.player_has_taunt);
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
    fn test_taunt_excludes_launchpad_cant_be_attacked_dormant_and_transformed() {
        let db = CardDb::new(PathBuf::from("target/test_cache_taunt_edge"), "zhCN");
        let mut gs = GameState::default();
        for line in [
            "D 12:00:00.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 12:00:00.001 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 12:00:00.002 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 12:00:00.003 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 12:00:00.010 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=5",
            "D 12:00:00.011 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
            // Unlaunched Starship (LAUNCHPAD=1) with TAUNT=1 and ATK=3 -> must NOT count as Taunt or face attack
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
            // DORMANT=2 + TAUNT=1 -> not active Taunt
            "D 12:00:01.020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=23 CardID=TEST_DORM",
            "D 12:00:01.021 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 12:00:01.022 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 12:00:01.023 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 12:00:01.024 GameState.DebugPrintPower() -     tag=TAUNT value=1",
            "D 12:00:01.025 GameState.DebugPrintPower() -     tag=DORMANT value=2",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        let snap1 = gs.snapshot(&db);
        assert!(!snap1.opponent_has_taunt, "Launchpad/CantBeAttacked/Dormant must not trigger Taunt");
        assert_eq!(snap1.opponent_board_attack, 0, "Unlaunched Starship must not add face attack");

        // Real Taunt minion enters PLAY -> opponent_has_taunt becomes true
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
        assert!(gs.snapshot(&db).opponent_has_taunt);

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
        assert!(!gs.snapshot(&db).opponent_has_taunt, "CHANGE_ENTITY must clear stale TAUNT tag");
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
            "D 23:50:00.007 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:50:00.008 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=71 CardID=HERO_08",
            "D 23:50:00.009 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 23:50:00.010 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 23:50:00.011 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1",
            "D 23:50:00.012 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER",
        ] {
            gs.apply_event(parse_power_line(line).unwrap(), &db, &[]);
        }
        assert_eq!(gs.snapshot(&db).opponent_class, "MAGE");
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
}
