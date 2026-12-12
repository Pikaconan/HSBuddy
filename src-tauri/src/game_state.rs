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
    remembered_card_id: String,
    controller: i32,
    zone: String,
    zone_position: i32,
    card_type: String,
    creator_id: Option<i32>,
    displayed_creator_id: Option<i32>,
    creator_dbf_id: Option<u32>,
    turn_entered_hand: i32,
    is_mulligan_kept: bool,
    initial_in_deck: bool,
    origin_kind: String,
    tags: HashMap<String, String>,
}

#[derive(Debug, Clone, Default)]
struct DeckOrderState {
    known_top: Vec<i32>,    // index 0 is very top of deck
    known_bottom: Vec<i32>, // index 0 is very bottom of deck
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
    secret_triggered: bool,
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
    pub player_fatigue: HashMap<i32, i32>,
    pub player_timeouts: HashMap<i32, i32>,   // player_id -> seconds from tag=TIMEOUT
    pub went_first: bool,
    pub started_at: Option<Instant>,
    pub turn_started_at: Option<Instant>,
    pub active_deck: Option<Deck>,
    pub suggested_deck: Option<(String, String)>,
    pub last_event: String,

    entities: HashMap<i32, Entity>,
    current_entity_id: Option<i32>,
    block_stack: Vec<BlockFrame>,
    drawn_from_base_entities: HashSet<i32>,
    player_played_entities: HashSet<i32>,
    opponent_played_entities: HashSet<i32>,
    battlecry_played_entities: HashSet<i32>,
    battlecry_power_counts: HashMap<i32, i32>,
    deck_orders: HashMap<i32, DeckOrderState>,
    pending_choice: Option<PendingChoice>,
    recent_chosen_cthun: Option<(i32, u8)>,
    graveyards: HashMap<i32, PlayerGraveyardLog>,
    mechanic_states: HashMap<i32, PlayerMechanicState>,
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
            player_fatigue: HashMap::new(),
            player_timeouts: HashMap::new(),
            went_first: true,
            started_at: None,
            turn_started_at: None,
            active_deck: None,
            suggested_deck: None,
            last_event: "等待对局开始...".to_string(),
            entities: HashMap::new(),
            current_entity_id: None,
            block_stack: Vec::new(),
            drawn_from_base_entities: HashSet::new(),
            player_played_entities: HashSet::new(),
            opponent_played_entities: HashSet::new(),
            battlecry_played_entities: HashSet::new(),
            battlecry_power_counts: HashMap::new(),
            deck_orders: HashMap::new(),
            pending_choice: None,
            recent_chosen_cthun: None,
            graveyards: HashMap::new(),
            mechanic_states: HashMap::new(),
            player_playstates: HashMap::new(),
            known_local_player_name: None,
            match_recorded: false,
            secret_engine: SecretEngine::default(),
        }
    }
}

impl GameState {
    pub fn set_active_deck(&mut self, deck: Option<Deck>) {
        self.active_deck = deck;
        self.suggested_deck = None;
    }

    pub fn set_scene(&mut self, scene: String) {
        self.scene = scene.clone();
        // Do NOT wipe in_game on transient reconnect scenes (LOGIN / RESET / STARTUP / INVALID);
        // only confirmed non-gameplay UI menus clear in_game.
        let is_transient_reconnect = matches!(
            scene.as_str(),
            "GAMEPLAY" | "LOGIN" | "RESET" | "STARTUP" | "INVALID" | "UNKNOWN"
        );
        if !is_transient_reconnect && self.in_game {
            self.in_game = false;
            self.phase = "IDLE".to_string();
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
        // If the previous game never recorded a result (i.e. in-game disconnect & reconnect),
        // preserve match identity/start time/format/player names as fallback defaults so
        // reconnect snapshots never lose BattleTags, local_player_id, or match duration.
        let is_reconnect = !self.match_recorded && self.started_at.is_some();
        let prev_started_at = if is_reconnect { self.started_at } else { None };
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
        let prev_local_pid = if is_reconnect && self.local_player_detected {
            Some(self.local_player_id)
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
        self.player_fatigue.clear();
        self.player_timeouts.clear();
        self.player_playstates.clear();
        self.went_first = prev_went_first;
        self.started_at = prev_started_at.or_else(|| Some(Instant::now()));
        self.turn_started_at = Some(Instant::now());
        self.suggested_deck = None;
        self.entities.clear();
        self.current_entity_id = None;
        self.block_stack.clear();
        self.drawn_from_base_entities.clear();
        self.player_played_entities.clear();
        self.opponent_played_entities.clear();
        self.battlecry_played_entities.clear();
        self.battlecry_power_counts.clear();
        self.deck_orders.clear();
        self.pending_choice = None;
        self.recent_chosen_cthun = None;
        self.graveyards.clear();
        self.mechanic_states.clear();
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
            PowerEvent::CreateGame => {
                self.reset_for_new_game();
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
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
                if !card_id.is_empty() {
                    ent.card_id = card_id.clone();
                    ent.remembered_card_id = card_id.clone();
                    if let Some(cls) = hero_card_id_to_class(&card_id) {
                        if ent.controller > 0 {
                            self.player_classes
                                .entry(ent.controller)
                                .or_insert_with(|| cls.to_string());
                        }
                    }
                }
            }
            PowerEvent::ShowEntity { entity_id, card_id } => {
                self.current_entity_id = Some(entity_id);
                let turn = self.turn;
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
                if !card_id.is_empty() {
                    ent.card_id = card_id.clone();
                    ent.remembered_card_id = card_id.clone();
                }
                let controller = ent.controller;
                // Detecting local player: during opening hand / mulligan (turn <= 1),
                // SHOW_ENTITY is ONLY emitted for the local player's cards (even while ZONE is still DECK).
                if !self.local_player_detected
                    && !card_id.is_empty()
                    && card_id != "GAME_005"
                    && controller > 0
                    && turn <= 1
                {
                    self.local_player_id = controller;
                    self.local_player_detected = true;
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
                if let Some(ent) = self.entities.get_mut(&entity_id) {
                    if tag == "ZONE" {
                        let prev = ent.zone.clone();
                        ent.zone = value.clone();
                        if prev == "DECK" && value != "DECK" {
                            left_deck = true;
                        }
                        if value == "DECK" {
                            // Card returned to deck (e.g. Mulligan swap or Tradeable)
                            self.drawn_from_base_entities.remove(&entity_id);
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
                }
                // Clear remembered card IDs for cards currently hidden inside the shuffled deck
                for ent in self.entities.values_mut() {
                    if ent.controller == player_id && ent.zone == "DECK" && ent.card_id.is_empty() {
                        ent.remembered_card_id.clear();
                    }
                }
            }
            PowerEvent::ChangeEntity { entity_id, card_id } => {
                self.current_entity_id = Some(entity_id);
                let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                    id: entity_id,
                    ..Default::default()
                });
                ent.card_id = card_id.clone();
                if card_id.is_empty() {
                    ent.remembered_card_id.clear();
                } else {
                    ent.remembered_card_id = card_id;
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
                        .unwrap_or_default()
                };
                let is_dredge = is_dredge_source(&src_cid, card_db);
                self.recent_chosen_cthun = None;
                self.pending_choice = Some(PendingChoice {
                    choice_id,
                    player_id: resolved_pid,
                    choice_type,
                    source_entity_id,
                    source_card_id: src_cid,
                    options: Vec::new(),
                    is_dredge,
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
                        pc.is_dredge = pc.is_dredge || is_dredge_source(&pc.source_card_id, card_db);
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
                    if in_deck && pc.choice_type == "GENERAL" {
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
                    self.pending_choice = None;
                }
            }
            PowerEvent::EntityChosenItem {
                entity_id,
                card_id,
                player_id,
            } => {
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
                    secret_triggered: false,
                    cthun_triggered_mask: 0,
                });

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
                        self.phase = "MULLIGAN".to_string();
                        self.turn_started_at = Some(Instant::now());
                        self.last_event = "换牌阶段开始".to_string();
                    }
                    "MAIN_READY" => {
                        if self.started_at.is_none() {
                            self.started_at = Some(Instant::now());
                        }
                        if self.phase != "PLAYING" {
                            self.phase = "PLAYING".to_string();
                            self.last_event = "对局正式开始".to_string();
                        }
                        self.turn_started_at = Some(Instant::now());
                    }
                    _ => {}
                },
                "TURN" => {
                    if self.started_at.is_none() {
                        self.started_at = Some(Instant::now());
                    }
                    if let Ok(t) = value.parse::<i32>() {
                        self.turn = t;
                        if self.phase == "PLAYING" {
                            self.turn_started_at = Some(Instant::now());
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
                            self.match_recorded = true;
                            self.last_event = format!("对局结束：{}", res);
                            return Some(self.build_match_record(res.to_string()));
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
                        if let Some(hero_ent) = self.entities.get(&hid) {
                            if let Some(cls) = resolve_hero_class(&hero_ent.card_id, card_db) {
                                self.player_classes.insert(pid, cls);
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
                    }
                }
                "FIRST_PLAYER" if value == "1" => {
                    if pid == self.local_player_id {
                        self.went_first = true;
                    } else {
                        self.went_first = false;
                    }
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
                        self.match_recorded = true;
                        self.in_game = false;
                        let result = match value {
                            "WON" => "WIN",
                            "LOST" => "LOSS",
                            _ => "TIE",
                        }
                        .to_string();
                        self.last_event = format!("对局结束：{}", result);
                        return Some(self.build_match_record(result));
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

        let (controller, card_id, new_zone, card_type, initial_in_deck, has_creator) = {
            let ent = self.entities.entry(entity_id).or_insert_with(|| Entity {
                id: entity_id,
                ..Default::default()
            });
            ent.tags.insert(tag.to_string(), value.to_string());

            match tag {
                "CONTROLLER" => {
                    if let Ok(c) = value.parse::<i32>() {
                        ent.controller = c;
                        if let Some(cls) = resolve_hero_class(&ent.card_id, card_db) {
                            self.player_classes.insert(c, cls);
                        }
                    }
                }
                "CLASS" => {
                    let is_hero = ent.card_type == "HERO"
                        || self.hero_entity_ids.values().any(|&hid| hid == entity_id);
                    if is_hero && ent.controller > 0 {
                        if let Some(cls) = parse_class_tag_value(value) {
                            self.player_classes.insert(ent.controller, cls);
                        }
                    }
                }
                "ZONE" => {
                    if prev_zone.is_empty() && value == "DECK" {
                        ent.initial_in_deck = true;
                    }
                    if value == "HAND" && prev_zone != "HAND" {
                        // On mid-game reconnect, Hearthstone dumps local player's hand via FULL_ENTITY with known CardID,
                        // while opponent's hand cards have empty CardID. Only use non-generated cards to avoid
                        // misidentifying face-up opponent tokens (e.g. Fire Fly Flame Elemental).
                        let is_generated_card = ent.displayed_creator_id.is_some()
                            || ent.creator_id.is_some()
                            || ent.creator_dbf_id.is_some();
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

            (
                ent.controller,
                ent.card_id.clone(),
                ent.zone.clone(),
                ent.card_type.clone(),
                ent.initial_in_deck,
                ent.creator_id.is_some(),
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
                    self.player_classes.insert(effective_controller, cls);
                } else if let Some(cls_tag) = self
                    .entities
                    .get(&entity_id)
                    .and_then(|e| e.tags.get("CLASS"))
                    .and_then(|v| parse_class_tag_value(v))
                {
                    self.player_classes.insert(effective_controller, cls_tag);
                }
            } else if !card_id.is_empty() && !self.player_classes.contains_key(&effective_controller)
            {
                // Fallback: infer player's class from any non-neutral class card they play/own
                if let Some(info) = card_db.get_by_id(&card_id) {
                    if !info.card_class.is_empty()
                        && !info.card_class.eq_ignore_ascii_case("NEUTRAL")
                    {
                        self.player_classes
                            .insert(effective_controller, info.card_class.to_uppercase());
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
            // Local player's deck card left DECK -> deduct; returned to DECK (mulligan/trade) -> restore
            if controller == local_pid && initial_in_deck && !has_creator {
                if prev_zone == "DECK" && new_zone != "DECK" {
                    self.drawn_from_base_entities.insert(entity_id);
                } else if new_zone == "DECK" {
                    self.drawn_from_base_entities.remove(&entity_id);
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
                    let opp_class = self
                        .player_classes
                        .get(&controller)
                        .cloned()
                        .unwrap_or_else(|| "MAGE".to_string());
                    let standard_only = self.is_standard_card_pool();
                    self.secret_engine.add_secret(
                        entity_id,
                        &opp_class,
                        (self.turn + 1) / 2,
                        standard_only,
                        card_db,
                    );
                    self.last_event = "对手挂上了一个奥秘".to_string();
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
                } else if placement == DeckPlacement::Bottom && new_pos == 1 {
                    self.push_deck_bottom(controller, entity_id);
                }
            }
        }

        None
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

    fn build_match_record(&self, result: String) -> MatchRecord {
        let opp_pid = if self.local_player_id == 1 { 2 } else { 1 };
        let duration_sec = self
            .started_at
            .map(|s| s.elapsed().as_secs() as i32)
            .unwrap_or(0);
        let played_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        MatchRecord {
            id: Uuid::new_v4().to_string(),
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
            went_first: self.went_first,
            turns: (self.turn + 1) / 2,
            duration_sec,
            played_at,
            recording: None,
        }
    }

    fn compute_board_attack(&self, player_id: i32, card_db: &CardDb) -> (i32, i32) {
        let mut total = 0;
        let mut ready = 0;
        for ent in self.entities.values() {
            if ent.controller != player_id || ent.zone != "PLAY" {
                continue;
            }
            if !matches!(ent.card_type.as_str(), "MINION" | "HERO") {
                continue;
            }
            let is_tag_one = |k: &str| ent.tags.get(k).map(|v| v == "1").unwrap_or(false);
            if is_tag_one("DORMANT") || is_tag_one("CANT_ATTACK") || is_tag_one("FROZEN") {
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
            let attacks_per_turn = if is_tag_one("MEGA_WINDFURY") {
                4
            } else if is_tag_one("WINDFURY") {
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

            let exhausted = is_tag_one("EXHAUSTED");
            if !exhausted {
                let remaining_swings = (attacks_per_turn - num_attacks_this_turn).max(0);
                ready += base_atk * remaining_swings;
            }
        }
        (total, ready)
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

            // Subtract drawn base entities (only those actually no longer in DECK)
            for &eid in &self.drawn_from_base_entities {
                if let Some(ent) = self.entities.get(&eid) {
                    if ent.zone != "DECK" {
                        if let Some(card) = player_deck_map.get_mut(&(ent.card_id.clone(), false)) {
                            card.remaining = (card.remaining - 1).max(0);
                        }
                    }
                }
            }
        }

        // Add any shuffled / generated cards currently in local player's DECK
        for ent in self.entities.values() {
            if ent.controller == local_pid
                && ent.zone == "DECK"
                && !ent.card_id.is_empty()
                && (ent.creator_id.is_some() || !ent.initial_in_deck || self.active_deck.is_none())
            {
                let info = card_db.get_by_id(&ent.card_id);
                let is_gen = ent.creator_id.is_some() || !ent.initial_in_deck;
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
        let player_deck_count = if self.in_game && player_deck_entities > 0 {
            player_deck_entities
        } else {
            player_deck.iter().map(|c| c.remaining).sum()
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
                let effective_cid = if !e.card_id.is_empty() {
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

                let is_coin = effective_cid == Some("GAME_005");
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
        let player_deck_top = self.resolve_deck_order_list(local_pid, true, card_db);
        let player_deck_bottom = self.resolve_deck_order_list(local_pid, false, card_db);
        let opponent_deck_top = self.resolve_deck_order_list(opp_pid, true, card_db);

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

        // 3b. Board Attack Calculator (minions + hero in PLAY, respecting Windfury/Frozen/CantAttack/Dormant/Exhausted)
        let (player_board_attack, player_ready_attack) =
            self.compute_board_attack(local_pid, card_db);
        let (opponent_board_attack, _) = self.compute_board_attack(opp_pid, card_db);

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
        let elapsed = self
            .turn_started_at
            .map(|t| t.elapsed().as_secs() as i32)
            .unwrap_or(0);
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
            opponent_deck_count,
            opponent_fatigue: *self.player_fatigue.get(&opp_pid).unwrap_or(&0),
            player_board_attack,
            player_ready_attack,
            opponent_board_attack,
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
        ids.iter()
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
            .collect()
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

fn resolve_hero_class(card_id: &str, card_db: &CardDb) -> Option<String> {
    if card_id.is_empty() {
        return None;
    }
    if let Some(cls) = hero_card_id_to_class(card_id) {
        return Some(cls.to_string());
    }
    if let Some(info) = card_db.get_by_id(card_id) {
        if !info.card_class.is_empty() && !info.card_class.eq_ignore_ascii_case("NEUTRAL") {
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
}
