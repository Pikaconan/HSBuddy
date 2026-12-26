//! RESET_GAME is a replacement entity dump within the same turn. It contains
//! neither the previous played-card history nor the original hand acquisition time.
use super::{
    DeckOrderState, Entity, GameState, NzothEntryRecord, PendingDiscardPlay, PlayedCard,
    PlayerGraveyardLog, PlayerMechanicState, SecretEngine,
};
use crate::parser::PowerEvent;
use std::collections::{HashMap, HashSet};

// Keep only the last hand play. An opponent's REWIND tag can first appear *after*
// ZONE=PLAY, so waiting for that tag would checkpoint an already mutated history.
pub(super) struct BeforePlay {
    pub(super) timeline: crate::ai_advisor::TimelineCollector,
    actor: Entity,
    player_played: HashMap<i32, PlayedCard>,
    opponent_played: HashMap<i32, PlayedCard>,
    battlecries: HashSet<i32>,
    powers: HashMap<i32, i32>,
    drawn: HashSet<i32>,
    orders: HashMap<i32, DeckOrderState>,
    graveyards: HashMap<i32, PlayerGraveyardLog>,
    mechanics: HashMap<i32, PlayerMechanicState>,
    secrets: SecretEngine,
    fatigue: HashMap<i32, i32>,
    nzoth_entries: HashMap<i32, NzothEntryRecord>,
    pending_discard_plays: HashMap<i32, PendingDiscardPlay>,
    hero_damage_counted_heroes: HashSet<i32>,
    pending_damage_signal: bool,
    pending_damage_target: Option<i32>,
    last_counter_turn: i32,
    last_counter_player: i32,
    turn_changed_awaiting_player: bool,
    player_changed_awaiting_turn: bool,
    hogger_triggered_players: HashSet<i32>,
    hogger_created_entities: HashMap<i32, HashSet<i32>>,
    hogger_revealed_copies: HashMap<i32, String>,
}

#[derive(Default)]
pub(super) struct ResetDump {
    current: Option<i32>,
    entities: HashMap<i32, Entity>,
}

impl GameState {
    pub(super) fn remember_play(&mut self, id: Option<i32>) {
        self.before_play = id
            .and_then(|id| self.entities.get(&id))
            .filter(|actor| actor.zone == "HAND")
            .map(|actor| {
                Box::new(BeforePlay {
                    actor: actor.clone(),
                    player_played: self.player_played_entities.clone(),
                    opponent_played: self.opponent_played_entities.clone(),
                    battlecries: self.battlecry_played_entities.clone(),
                    powers: self.battlecry_power_counts.clone(),
                    drawn: self.drawn_from_base_entities.clone(),
                    orders: self.deck_orders.clone(),
                    graveyards: self.graveyards.clone(),
                    timeline: self.timeline.clone(),
                    mechanics: self.mechanic_states.clone(),
                    secrets: self.secret_engine.clone(),
                    fatigue: self.player_fatigue.clone(),
                    nzoth_entries: self.nzoth_entries.clone(),
                    pending_discard_plays: self.pending_discard_plays.clone(),
                    hero_damage_counted_heroes: self.hero_damage_counted_heroes.clone(),
                    pending_damage_signal: self.pending_damage_signal,
                    pending_damage_target: self.pending_damage_target,
                    last_counter_turn: self.last_counter_turn,
                    last_counter_player: self.last_counter_player,
                    turn_changed_awaiting_player: self.turn_changed_awaiting_player,
                    player_changed_awaiting_turn: self.player_changed_awaiting_turn,
                    hogger_triggered_players: self.hogger_triggered_players.clone(),
                    hogger_created_entities: self.hogger_created_entities.clone(),
                    hogger_revealed_copies: self.hogger_revealed_copies.clone(),
                })
            });
    }

    pub(super) fn begin_reset(&mut self) {
        self.current_entity_id = None;
        if self
            .block_stack
            .last()
            .is_some_and(|frame| frame.block_type == "GAME_RESET")
        {
            self.reset_dump = Some(ResetDump::default());
        }
    }

    // The first two FULL_ENTITY lines use player names instead of bracketed
    // entity IDs. Their tags must not be applied to the last card or GameEntity.
    pub(super) fn read_reset(&mut self, event: &PowerEvent) -> bool {
        let Some(dump) = self.reset_dump.as_mut() else {
            return false;
        };
        match event {
            PowerEvent::FullEntity { entity_id, card_id } => {
                dump.current = Some(*entity_id);
                dump.entities.insert(
                    *entity_id,
                    Entity {
                        id: *entity_id,
                        card_id: card_id.clone(),
                        ..Entity::default()
                    },
                );
                true
            }
            PowerEvent::EntityTag { tag, value } => {
                if let Some(ent) = dump.current.and_then(|id| dump.entities.get_mut(&id)) {
                    ent.tags.insert(tag.clone(), value.clone());
                }
                true
            }
            PowerEvent::BlockEnd => {
                self.finish_reset();
                false
            }
            // A truncated block must not swallow the next real event.
            _ => {
                self.reset_dump = None;
                false
            }
        }
    }

    fn finish_reset(&mut self) {
        let Some(mut dump) = self.reset_dump.take() else {
            return;
        };
        let Some(before) = self.before_play.take() else {
            return;
        };
        let actor_id = before.actor.id;
        if self.block_stack.last().and_then(|frame| frame.entity_id) != Some(actor_id)
            || !dump
                .entities
                .get(&actor_id)
                .is_some_and(|e| e.tags.get("ZONE").is_some_and(|z| z == "HAND"))
        {
            return;
        }

        // Use the dump for live attributes and membership, not zone transitions.
        // Otherwise a cancelled play looks like a bounce and cancelled tokens survive.
        for (&id, ent) in &mut dump.entities {
            let old = if id == actor_id {
                Some(&before.actor)
            } else {
                self.entities.get(&id)
            };
            ent.controller = ent
                .tags
                .get("CONTROLLER")
                .and_then(|s| s.parse().ok())
                .unwrap_or_default();
            ent.zone = ent.tags.get("ZONE").cloned().unwrap_or_default();
            ent.zone_position = ent
                .tags
                .get("ZONE_POSITION")
                .and_then(|s| s.parse().ok())
                .unwrap_or_default();
            ent.card_type = ent.tags.get("CARDTYPE").cloned().unwrap_or_default();
            ent.creator_id = ent
                .tags
                .get("CREATOR")
                .and_then(|s| s.parse().ok())
                .filter(|&n| n > 0);
            ent.displayed_creator_id = ent
                .tags
                .get("DISPLAYED_CREATOR")
                .and_then(|s| s.parse().ok())
                .filter(|&n| n > 0);
            ent.creator_dbf_id = ent
                .tags
                .get("CREATOR_DBID")
                .and_then(|s| s.parse().ok())
                .filter(|&n| n > 0);
            if let Some(old) = old {
                ent.initial_in_deck = old.initial_in_deck;
                ent.initial_controller = old.initial_controller;
                ent.original_card_id.clone_from(&old.original_card_id);
                ent.transformed = old.transformed;
                ent.turn_entered_hand = old.turn_entered_hand;
                ent.turn_entered_play = old.turn_entered_play;
                ent.is_mulligan_kept = old.is_mulligan_kept;
                ent.origin_kind.clone_from(&old.origin_kind);
                ent.sog_revealed_card_id
                    .clone_from(&old.sog_revealed_card_id);
                ent.hide_from_opponent_hand = old.hide_from_opponent_hand;
                ent.godfrey_returned = old.godfrey_returned;
                ent.created_in_trigger_entity_id = old.created_in_trigger_entity_id;
                ent.created_in_hogger_trigger = old.created_in_hogger_trigger;
                if ent.card_id.is_empty() && old.zone == ent.zone {
                    ent.remembered_card_id.clone_from(&old.remembered_card_id);
                }
            }
            if !ent.card_id.is_empty() {
                ent.remembered_card_id.clone_from(&ent.card_id);
            }
        }
        // The dump replaces cards, not the game and player identities.
        for id in std::iter::once(&self.game_entity_id).chain(self.player_entity_ids.values()) {
            if let Some(ent) = self.entities.remove(id) {
                dump.entities.insert(*id, ent);
            }
        }
        self.entities = dump.entities;
        self.player_played_entities = before.player_played;
        self.opponent_played_entities = before.opponent_played;
        self.battlecry_played_entities = before.battlecries;
        self.battlecry_power_counts = before.powers;
        self.drawn_from_base_entities = before.drawn;
        self.deck_orders = before.orders;
        self.graveyards = before.graveyards;
        self.timeline = before.timeline;
        self.mechanic_states = before.mechanics;
        self.secret_engine = before.secrets;
        self.player_fatigue = before.fatigue;
        self.nzoth_entries = before.nzoth_entries;
        self.pending_discard_plays = before.pending_discard_plays;
        self.hero_damage_counted_heroes = before.hero_damage_counted_heroes;
        self.pending_damage_signal = before.pending_damage_signal;
        self.pending_damage_target = before.pending_damage_target;
        self.last_counter_turn = before.last_counter_turn;
        self.last_counter_player = before.last_counter_player;
        self.turn_changed_awaiting_player = before.turn_changed_awaiting_player;
        self.player_changed_awaiting_turn = before.player_changed_awaiting_turn;
        self.hogger_triggered_players = before.hogger_triggered_players;
        self.hogger_created_entities = before.hogger_created_entities;
        self.hogger_revealed_copies = before.hogger_revealed_copies;
        self.pending_choice = None;
        self.resolving_choice = None;
        self.recent_chosen_cthun = None;
        self.last_event = "回溯已恢复出牌前状态".to_string();
    }
}
