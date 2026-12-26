//! The main window only needs the tracking controls and deck suggestion.
use crate::{
    game_state::GameState,
    models::{AppSettings, GameStateSnapshot},
    storage::Storage,
};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub in_game: bool,
    pub phase: String,
    pub turn: i32,
    pub active_deck_id: Option<String>,
    pub suggested_deck_id: Option<String>,
    pub suggested_deck_name: Option<String>,
}

impl GameState {
    pub fn summary(&self) -> GameSummary {
        GameSummary {
            in_game: self.in_game,
            phase: self.phase.clone(),
            turn: (self.turn + 1) / 2,
            active_deck_id: self.active_deck.as_ref().map(|deck| deck.id.clone()),
            suggested_deck_id: self.suggested_deck.as_ref().map(|(id, _)| id.clone()),
            suggested_deck_name: self.suggested_deck.as_ref().map(|(_, name)| name.clone()),
        }
    }
}

impl GameSummary {
    /// Do not allocate for repeated timer ticks or individual card changes.
    pub fn publish_change<E>(
        &mut self,
        snap: &GameStateSnapshot,
        send: impl FnOnce(&Self) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.in_game == snap.in_game
            && self.turn == snap.turn
            && self.phase == snap.phase
            && self.active_deck_id == snap.active_deck_id
            && self.suggested_deck_id == snap.suggested_deck_id
            && self.suggested_deck_name == snap.suggested_deck_name
        {
            return Ok(());
        }
        let next = Self {
            in_game: snap.in_game,
            phase: snap.phase.clone(),
            turn: snap.turn,
            active_deck_id: snap.active_deck_id.clone(),
            suggested_deck_id: snap.suggested_deck_id.clone(),
            suggested_deck_name: snap.suggested_deck_name.clone(),
        };
        send(&next)?;
        *self = next;
        Ok(())
    }
}

/// Called with the game lock held for both UI selection and log-driven imports.
pub(crate) fn switch_tracking(
    gs: &mut GameState,
    settings: &mut AppSettings,
    storage: &Storage,
    id: Option<&str>,
) -> Result<bool, String> {
    if gs.in_game {
        return Ok(false);
    }
    let deck = match id {
        Some(id) => Some(storage.get_deck(id)?.ok_or("卡组不存在")?),
        None => None,
    };
    let mut next = settings.clone();
    next.active_deck_id = id.map(str::to_owned);
    storage.commit_settings(settings, next)?;
    gs.set_active_deck(deck);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_db::CardDb;

    #[test]
    fn tracking_stays_locked_until_match_end() {
        let storage = Storage::open_in_memory().unwrap();
        let mut settings = AppSettings::default();
        let mut gs = GameState::default();
        let deck = crate::models::Deck {
            id: "fixture".into(),
            name: "Fixture".into(),
            hero_class: "MAGE".into(),
            format: 2,
            deck_code: "test".into(),
            cards: vec![],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };
        storage.upsert_deck(&deck).unwrap();
        let id = Some(deck.id.as_str());
        assert!(switch_tracking(&mut gs, &mut settings, &storage, id).unwrap());
        gs.in_game = true;
        assert!(!switch_tracking(&mut gs, &mut settings, &storage, None).unwrap());
        assert_eq!(gs.summary().active_deck_id.as_deref(), id);
        assert_eq!(storage.load_settings().active_deck_id.as_deref(), id);
        gs.in_game = false;
        assert!(switch_tracking(&mut gs, &mut settings, &storage, None).unwrap());
        assert_eq!(gs.summary().active_deck_id, None);
        assert_eq!(storage.load_settings().active_deck_id, None);
    }

    #[test]
    fn initial_summary_and_changes_only_include_main_window_fields() {
        let mut gs = GameState::default();
        let db = CardDb::new("target/test_summary".into(), "zhCN");
        let mut last = gs.summary();
        let mut sent = Vec::new();
        for (playing, name) in [
            (false, None),
            (true, None),
            (true, None),
            (true, Some("A")),
            (false, Some("A")),
            (false, Some("B")),
            (false, None),
        ] {
            gs.in_game = playing;
            gs.turn += 1;
            gs.suggested_deck = name.map(|n| ("d".into(), n.into()));
            let mut snap = gs.snapshot(&db);
            snap.opponent_name = "fixture".into();
            last.publish_change(&snap, |summary| {
                sent.push(summary.clone());
                Ok::<_, ()>(())
            })
            .unwrap();
            assert_eq!(last, gs.summary());
        }
        assert_eq!(sent.len(), 7);
        assert_eq!(
            serde_json::to_value(&sent[5]).unwrap(),
            serde_json::json!({
                "turn":3,"phase":"IDLE","inGame": false, "activeDeckId": null, "suggestedDeckId": "d", "suggestedDeckName": "B"
            })
        );
    }

    #[test]
    fn failed_delivery_retries_and_deck_removal_notifies() {
        let mut last = GameState::default().summary();
        let mut snap = GameStateSnapshot {
            active_deck_id: Some("d".into()),
            ..Default::default()
        };
        assert!(last.publish_change(&snap, |_| Err(())).is_err());
        assert_eq!(last.active_deck_id, None);
        last.publish_change(&snap, |_| Ok::<_, ()>(())).unwrap();
        assert_eq!(last.active_deck_id.as_deref(), Some("d"));
        snap.active_deck_id = None;
        last.publish_change(&snap, |_| Ok::<_, ()>(())).unwrap();
        assert_eq!(last.active_deck_id, None);
    }
}
