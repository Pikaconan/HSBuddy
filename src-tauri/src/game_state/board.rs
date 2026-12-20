use super::GameState;
use crate::card_db::CardDb;

impl GameState {
    /// Compute face-reachable lethal board damage (`total` potential face damage across
    /// non-blocked characters, `ready` immediately face-reachable damage this turn).
    /// Excludes DORMANT, LAUNCHPAD (unlaunched Starships), CANT_ATTACK, FROZEN,
    /// CANT_ATTACK_HEROES, UNTOUCHABLE, TO_BE_DESTROYED, dead minions, freshly-played
    /// Rush-only minions (cannot hit hero on the turn played), and Titans with unused abilities.
    pub(super) fn compute_board_attack(&self, player_id: i32, card_db: &CardDb) -> (i32, i32) {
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

            // The extra actions reported for Eye of the Empire are skill activations.
            // Its body cannot hit a hero while any of the four skills is unused.
            if ent.card_id == "BE_013"
                && is_pos("ACTIVATABLE_MINION")
                && !is_pos("SILENCED")
                && super::CTHUN_SKILLS.iter().any(|(tag, _)| !is_pos(tag))
            {
                continue;
            }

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
}
