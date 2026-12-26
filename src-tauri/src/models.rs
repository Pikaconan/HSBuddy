use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuneCost {
    #[serde(default)]
    pub blood: u32,
    #[serde(default)]
    pub frost: u32,
    #[serde(default)]
    pub unholy: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardInfo {
    pub dbf_id: u32,
    pub card_id: String,
    pub name: String,
    pub cost: i32,
    pub card_class: String,
    pub rarity: String,
    pub card_type: String,
    pub text: String,
    pub attack: Option<i32>,
    pub health: Option<i32>,
    #[serde(default)]
    pub durability: Option<i32>,
    #[serde(default)]
    pub armor: Option<i32>,
    pub set: String,
    pub mechanics: Vec<String>,
    pub collectible: bool,
    #[serde(default)]
    pub spell_school: Option<String>,
    #[serde(default)]
    pub races: Vec<String>,
    #[serde(default)]
    pub classes: Vec<String>,
    #[serde(default)]
    pub referenced_tags: Vec<String>,
    #[serde(default)]
    pub flavor: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub rune_cost: Option<RuneCost>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckCardEntry {
    pub dbf_id: u32,
    pub count: u32,
    #[serde(default)]
    pub sideboard_owner: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Deck {
    pub id: String,
    pub name: String,
    pub hero_class: String,
    pub format: u32, // 1: Wild, 2: Standard
    pub deck_code: String,
    pub cards: Vec<DeckCardEntry>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub hsguru_deck_id: Option<String>,
    #[serde(default)]
    pub hsguru_archetype: Option<String>,
}

/// Classify by canonical/cosmetic ID even before the card cache is loaded.
/// A translated name alone is insufficient for a non-spell or a paid card.
pub fn is_coin_card(card_id: &str, info: Option<&CardInfo>) -> bool {
    let normalized;
    let id = if card_id.bytes().any(|b| b.is_ascii_lowercase()) {
        normalized = card_id.to_ascii_uppercase();
        normalized.as_str()
    } else {
        card_id
    };
    id == "GAME_005"
        || id.ends_with("_GAME_005")
        || id.contains("_COIN")
        || id.strip_prefix("COIN").is_some_and(|suffix| {
            suffix.is_empty() || suffix.starts_with('_')
                || suffix.chars().all(|c| c.is_ascii_digit() || matches!(c, 'A' | 'B' | 'T'))
        })
        || info.is_some_and(|card| {
            let name = card.name.trim();
            card.cost == 0 && card.card_type.eq_ignore_ascii_case("SPELL")
                && (matches!(name, "幸运币" | "幸運幣") || name.eq_ignore_ascii_case("The Coin"))
        })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDeckCard {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_coin: bool,
    pub dbf_id: u32,
    pub card_id: String,
    pub name: String,
    pub cost: i32,
    pub rarity: String,
    pub card_class: String,
    pub count: u32,
    pub remaining: i32,
    pub generated: bool,
    pub text: String,
    pub attack: Option<i32>,
    pub health: Option<i32>,
    #[serde(default)]
    pub spell_school: Option<String>,
    #[serde(default)]
    pub races: Vec<String>,
    #[serde(default)]
    pub mechanics: Vec<String>,
}

impl ResolvedDeckCard {
    pub fn from_card_info(
        dbf_id: u32,
        card_id: String,
        fallback_name: String,
        info: Option<&CardInfo>,
        count: u32,
        remaining: i32,
        generated: bool,
    ) -> Self {
        Self {
            is_coin: is_coin_card(&card_id, info),
            dbf_id: info.map(|c| c.dbf_id).unwrap_or(dbf_id),
            card_id,
            name: info.map(|c| c.name.clone()).unwrap_or(fallback_name),
            cost: info.map(|c| c.cost).unwrap_or(0),
            rarity: info
                .map(|c| c.rarity.clone())
                .unwrap_or_else(|| "COMMON".to_string()),
            card_class: info
                .map(|c| c.card_class.clone())
                .unwrap_or_else(|| "NEUTRAL".to_string()),
            count,
            remaining,
            generated,
            text: info.map(|c| c.text.clone()).unwrap_or_default(),
            attack: info.and_then(|c| c.attack),
            health: info.and_then(|c| c.health),
            spell_school: info.and_then(|c| c.spell_school.clone()),
            races: info.map(|c| c.races.clone()).unwrap_or_default(),
            mechanics: info.map(|c| c.mechanics.clone()).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpponentHandCard {
    pub entity_id: i32,
    pub zone_position: i32,
    pub turn_acquired: i32,
    pub is_mulligan: bool,
    pub is_coin: bool,
    pub is_generated: bool,
    pub creator_name: Option<String>,
    #[serde(default)]
    pub creator_card_id: Option<String>,
    #[serde(default)]
    pub origin_kind: String, // "DRAW" | "MULLIGAN" | "COIN" | "GENERATED" | "BOUNCED" | "COPIED"
    pub revealed_card_id: Option<String>,
    pub revealed_name: Option<String>,
    pub cost: Option<i32>,
    #[serde(default)]
    pub base_cost: Option<i32>,
    #[serde(default)]
    pub current_cost: Option<i32>,
    #[serde(default)]
    pub buff_attack: i32,
    #[serde(default)]
    pub buff_health: i32,
    #[serde(default)]
    pub enchantment_names: Vec<String>,
    #[serde(default)]
    pub is_buffed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateCardEntry {
    pub card_id: String,
    pub name: String,
    pub count: i32,
    pub is_generated: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckStatusSummary {
    pub is_highlander_deck: bool,
    pub has_duplicates: bool,
    #[serde(default)]
    pub duplicates: Vec<DuplicateCardEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraveyardSnapshot {
    #[serde(default)]
    pub dead_minions: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub cast_spells: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub discarded_cards: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub burned_cards: Vec<ResolvedDeckCard>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideboardGroup {
    pub owner_dbf_id: u32,
    pub owner_card_id: String,
    pub owner_name: String,
    #[serde(default)]
    pub cards: Vec<ResolvedDeckCard>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MechanicCounter {
    pub id: String,
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub sub_text: Option<String>,
    pub tone: String, // "neutral" | "active" | "warning" | "emerald" | "purple"
    #[serde(default)]
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverPoolPreview {
    pub source_card_id: String,
    pub source_name: String,
    pub rule_label: String,
    pub total_count: usize,
    pub hit_rate_percent: f64,
    pub is_discover: bool, // true: 3-of-N, false: 1-of-N
    pub is_standard_pool: bool,
    #[serde(default)]
    pub candidates: Vec<CardInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretCandidate {
    pub card_id: String,
    pub dbf_id: u32,
    pub name: String,
    pub cost: i32,
    pub text: String,
    pub excluded: bool,
    pub exclude_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSecretGroup {
    pub entity_id: i32,
    pub hero_class: String,
    pub turn_played: i32,
    pub candidates: Vec<SecretCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStateSnapshot {
    pub in_game: bool,
    pub scene: String, // "UNKNOWN" | "HUB" | "TOURNAMENT" | "COLLECTIONMANAGER" | "DRAFT" | "FRIENDLY" | "GAMEPLAY"
    pub phase: String, // "IDLE" | "MULLIGAN" | "PLAYING"
    pub game_format: String,
    pub turn: i32,
    pub is_player_turn: bool,
    #[serde(default)]
    pub went_first: bool,
    pub turn_seconds_remaining: i32,
    pub turn_duration: i32,
    pub player_name: String,
    pub opponent_name: String,
    pub player_class: String,
    pub opponent_class: String,
    pub active_deck_id: Option<String>,
    pub active_deck_name: Option<String>,
    pub suggested_deck_id: Option<String>,
    pub suggested_deck_name: Option<String>,
    pub player_deck: Vec<ResolvedDeckCard>,
    pub player_hand: Vec<ResolvedDeckCard>,
    pub player_played: Vec<ResolvedDeckCard>,
    pub player_deck_count: i32,
    pub player_hand_count: i32,
    pub player_fatigue: i32,
    pub draw_prob_one: f64,
    pub draw_prob_two: f64,
    pub opponent_played: Vec<ResolvedDeckCard>,
    pub opponent_hand: Vec<OpponentHandCard>,
    #[serde(default)]
    pub opponent_known_deck: Vec<ResolvedDeckCard>,
    pub opponent_deck_count: i32,
    pub opponent_fatigue: i32,
    pub player_board_attack: i32,
    pub player_ready_attack: i32,
    pub opponent_board_attack: i32,
    #[serde(default)]
    pub opponent_ready_attack: i32,
    pub active_secrets: Vec<ActiveSecretGroup>,
    pub last_event: String,
    #[serde(default)]
    pub deck_status: DeckStatusSummary,
    #[serde(default)]
    pub player_deck_top: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub player_deck_bottom: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub opponent_deck_top: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub player_graveyard: GraveyardSnapshot,
    #[serde(default)]
    pub opponent_graveyard: GraveyardSnapshot,
    #[serde(default)]
    pub player_sideboards: Vec<SideboardGroup>,
    #[serde(default)]
    pub player_counters: Vec<MechanicCounter>,
    #[serde(default)]
    pub opponent_counters: Vec<MechanicCounter>,
    #[serde(default)]
    pub active_discover_pool: Option<DiscoverPoolPreview>,
    #[serde(default)]
    pub local_mulligan_done: bool,
}

impl Default for GameStateSnapshot {
    fn default() -> Self {
        Self {
            in_game: false,
            scene: "UNKNOWN".to_string(),
            phase: "IDLE".to_string(),
            game_format: "STANDARD".to_string(),
            turn: 0,
            is_player_turn: true,
            went_first: true,
            turn_seconds_remaining: 75,
            turn_duration: 75,
            player_name: "我方".to_string(),
            opponent_name: "对手".to_string(),
            player_class: "NEUTRAL".to_string(),
            opponent_class: "NEUTRAL".to_string(),
            active_deck_id: None,
            active_deck_name: None,
            suggested_deck_id: None,
            suggested_deck_name: None,
            player_deck: Vec::new(),
            player_hand: Vec::new(),
            player_played: Vec::new(),
            player_deck_count: 0,
            player_hand_count: 0,
            player_fatigue: 0,
            draw_prob_one: 0.0,
            draw_prob_two: 0.0,
            opponent_played: Vec::new(),
            opponent_hand: Vec::new(),
            opponent_known_deck: Vec::new(),
            opponent_deck_count: 30,
            opponent_fatigue: 0,
            player_board_attack: 0,
            player_ready_attack: 0,
            opponent_board_attack: 0,
            opponent_ready_attack: 0,
            active_secrets: Vec::new(),
            last_event: "等待对局开始...".to_string(),
            deck_status: DeckStatusSummary::default(),
            player_deck_top: Vec::new(),
            player_deck_bottom: Vec::new(),
            opponent_deck_top: Vec::new(),
            player_graveyard: GraveyardSnapshot::default(),
            opponent_graveyard: GraveyardSnapshot::default(),
            player_sideboards: Vec::new(),
            player_counters: Vec::new(),
            opponent_counters: Vec::new(),
            active_discover_pool: None,
            local_mulligan_done: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnMarker {
    pub turn: i32,
    pub phase: String, // "MULLIGAN" | "PLAYING"
    pub is_player_turn: bool,
    pub offset_sec: f64,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingInfo {
    pub id: String,
    pub match_id: Option<String>,
    pub file_path: String,
    pub file_size_bytes: u64,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub has_audio: bool,
    pub pinned: bool,
    pub compressed: bool,
    #[serde(default)]
    pub markers: Vec<TurnMarker>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecorderStatus {
    pub recording: bool,
    pub active_file: Option<String>,
    pub elapsed_sec: f64,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    #[serde(default)]
    pub codec: String, // "h264" | "hevc" | ""
    #[serde(default)]
    pub zero_copy: bool,
    pub last_error: Option<String>,
    pub compressing_id: Option<String>,
}

impl Default for RecorderStatus {
    fn default() -> Self {
        Self {
            recording: false,
            active_file: None,
            elapsed_sec: 0.0,
            has_audio: false,
            width: 0,
            height: 0,
            fps: 0,
            codec: String::new(),
            zero_copy: false,
            last_error: None,
            compressing_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FpsMetrics {
    pub monitoring: bool,
    pub recording: bool,
    pub game_fps: f64,
    pub low1_fps: f64,
    pub encode_fps: f64,
    pub dropped_frames: u64,
}

impl Default for FpsMetrics {
    fn default() -> Self {
        Self {
            monitoring: false,
            recording: false,
            game_fps: 0.0,
            low1_fps: 0.0,
            encode_fps: 0.0,
            dropped_frames: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStorageSummary {
    pub total_count: usize,
    pub pinned_count: usize,
    pub total_bytes: u64,
    pub effective_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegDetectResult {
    pub found: bool,
    pub resolved_path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchQueryFilter {
    pub game_format: Option<String>,
    pub deck_id: Option<String>,
    pub deck_name: Option<String>,
    pub result: Option<String>,
    pub since_ts: Option<i64>,
    pub opponent_class: Option<String>,
    pub went_first: Option<bool>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchDeckOption {
    pub key: String,
    pub deck_id: Option<String>,
    pub label: String,
    pub player_class: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchupBreakdown {
    pub opponent_class: String,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub first_games: usize,
    pub first_wins: usize,
    pub duration_sec: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchPageRow {
    #[serde(flatten)]
    pub record: MatchRecord,
    pub has_timeline: bool,
    pub has_review: bool,
}
impl std::ops::Deref for MatchPageRow {
    type Target = MatchRecord;
    fn deref(&self) -> &MatchRecord {
        &self.record
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchPageResult {
    /// Across all pages and all opponents, with the other filters applied.
    pub matchups: Vec<MatchupBreakdown>,
    pub items: Vec<MatchPageRow>,
    pub total_count: usize,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
    pub deck_options: Vec<MatchDeckOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingListItem {
    pub recording: RecordingInfo,
    pub match_result: Option<String>,
    pub game_format: Option<String>,
    pub deck_name: Option<String>,
    pub player_class: Option<String>,
    pub opponent_class: Option<String>,
    pub opponent_name: Option<String>,
    pub played_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchRecord {
    pub id: String,
    pub deck_id: Option<String>,
    pub deck_name: Option<String>,
    pub player_class: String,
    pub opponent_class: String,
    pub opponent_name: Option<String>,
    pub game_format: String,
    pub result: String, // WIN / LOSS / TIE
    pub went_first: bool,
    pub turns: i32,
    pub duration_sec: i32,
    pub played_at: i64,
    #[serde(default)]
    pub recording: Option<RecordingInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassMatchupStat {
    pub opponent_class: String,
    pub wins: i32,
    pub losses: i32,
    pub ties: i32,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckStatSummary {
    pub deck_id: Option<String>,
    pub deck_name: String,
    pub player_class: String,
    pub wins: i32,
    pub losses: i32,
    pub ties: i32,
    pub win_rate: f64,
    #[serde(default)]
    pub avg_duration_sec: i32,
    #[serde(default)]
    pub total_duration_sec: i32,
    #[serde(default)]
    pub avg_turns: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatStatSummary {
    pub game_format: String,
    pub wins: i32,
    pub losses: i32,
    pub ties: i32,
    pub win_rate: f64,
    #[serde(default)]
    pub avg_duration_sec: i32,
    #[serde(default)]
    pub total_duration_sec: i32,
    #[serde(default)]
    pub avg_turns: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DurationSummary {
    pub total_duration_sec: i64,
    pub avg_duration_sec: i32,
    pub avg_win_duration_sec: i32,
    pub avg_loss_duration_sec: i32,
    pub avg_turns: f64,
    pub avg_sec_per_turn: f64,
    pub fastest_match_sec: i32,
    pub longest_match_sec: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub today_games: i32,
    pub today_wins: i32,
    pub today_losses: i32,
    pub today_ties: i32,
    pub today_win_rate: f64,
    pub today_duration_sec: i64,
    pub today_avg_duration_sec: i32,
    pub today_top_deck_name: Option<String>,
    pub session_games: i32,
    pub session_wins: i32,
    pub session_losses: i32,
    pub session_ties: i32,
    pub session_win_rate: f64,
    pub session_duration_sec: i64,
    pub session_started_at: Option<i64>,
    pub current_streak: i32, // >0 win streak, <0 loss streak
    pub best_win_streak: i32,
    pub worst_loss_streak: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyReportItem {
    pub date: String, // YYYY-MM-DD (local timezone)
    pub total_games: i32,
    pub wins: i32,
    pub losses: i32,
    pub ties: i32,
    pub win_rate: f64,
    pub total_duration_sec: i64,
    pub avg_duration_sec: i32,
    pub top_deck_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HourlyStatItem {
    pub bucket: String,
    pub total_games: i32,
    pub wins: i32,
    pub losses: i32,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyReportOverview {
    pub days: u32,
    pub game_format: String,
    pub duration: DurationSummary,
    pub session: SessionSummary,
    pub daily: Vec<DailyReportItem>,
    pub by_time_bucket: Vec<HourlyStatItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchStatsOverview {
    pub total_games: i32,
    pub wins: i32,
    pub losses: i32,
    pub ties: i32,
    pub win_rate: f64,
    pub first_win_rate: f64,
    pub coin_win_rate: f64,
    pub by_deck: Vec<DeckStatSummary>,
    pub by_opponent_class: Vec<ClassMatchupStat>,
    #[serde(default)]
    pub by_format: Vec<FormatStatSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelPosition {
    pub x: f64,
    pub y: f64,
}

fn default_player_attack_pos() -> PanelPosition {
    PanelPosition { x: 860.0, y: 520.0 }
}

fn default_opponent_attack_pos() -> PanelPosition {
    PanelPosition { x: 860.0, y: 150.0 }
}

fn default_recording_indicator_pos() -> PanelPosition {
    PanelPosition { x: 350.0, y: 14.0 }
}

fn default_fps_monitor_pos() -> PanelPosition {
    PanelPosition { x: 16.0, y: 14.0 }
}

fn default_player_counters_pos() -> PanelPosition {
    PanelPosition { x: 280.0, y: 580.0 }
}

fn default_opponent_counters_pos() -> PanelPosition {
    PanelPosition { x: 280.0, y: 80.0 }
}

fn default_discover_pool_pos() -> PanelPosition {
    PanelPosition { x: 272.0, y: 180.0 }
}

fn default_mulligan_guide_pos() -> PanelPosition {
    PanelPosition { x: 340.0, y: 120.0 }
}

fn default_hearthpilot_panel_pos() -> PanelPosition {
    PanelPosition { x: 268.0, y: 180.0 }
}

fn default_ai_advisor_panel_pos() -> PanelPosition {
    PanelPosition { x: 620.0, y: 180.0 }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayLayout {
    pub player_deck: PanelPosition,
    pub opponent_panel: PanelPosition,
    pub secret_panel: PanelPosition,
    pub turn_timer: PanelPosition,
    #[serde(default = "default_player_attack_pos")]
    pub player_attack: PanelPosition,
    #[serde(default = "default_opponent_attack_pos")]
    pub opponent_attack: PanelPosition,
    #[serde(default = "default_recording_indicator_pos")]
    pub recording_indicator: PanelPosition,
    #[serde(default = "default_fps_monitor_pos")]
    pub fps_monitor: PanelPosition,
    #[serde(default = "default_player_counters_pos")]
    pub player_counters: PanelPosition,
    #[serde(default = "default_opponent_counters_pos")]
    pub opponent_counters: PanelPosition,
    #[serde(default = "default_discover_pool_pos")]
    pub discover_pool: PanelPosition,
    #[serde(default = "default_mulligan_guide_pos")]
    pub mulligan_guide: PanelPosition,
    #[serde(default = "default_hearthpilot_panel_pos")]
    pub hearthpilot_panel: PanelPosition,
    #[serde(default = "default_ai_advisor_panel_pos")]
    pub ai_advisor_panel: PanelPosition,
}

impl Default for OverlayLayout {
    fn default() -> Self {
        Self {
            player_deck: PanelPosition { x: 1020.0, y: 40.0 },
            opponent_panel: PanelPosition { x: 16.0, y: 40.0 },
            secret_panel: PanelPosition { x: 268.0, y: 40.0 },
            turn_timer: PanelPosition { x: 540.0, y: 14.0 },
            player_attack: default_player_attack_pos(),
            opponent_attack: default_opponent_attack_pos(),
            recording_indicator: default_recording_indicator_pos(),
            fps_monitor: default_fps_monitor_pos(),
            player_counters: default_player_counters_pos(),
            opponent_counters: default_opponent_counters_pos(),
            discover_pool: default_discover_pool_pos(),
            mulligan_guide: default_mulligan_guide_pos(),
            hearthpilot_panel: default_hearthpilot_panel_pos(),
            ai_advisor_panel: default_ai_advisor_panel_pos(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_recording_quality() -> String {
    "native60".to_string()
}

fn default_recording_codec() -> String {
    "h264".to_string()
}

fn default_recording_max_count() -> u32 {
    10
}

pub fn default_mulligan_rank() -> String {
    "diamond_to_legend".to_string()
}

fn default_theme_mode() -> String {
    "system".to_string()
}

fn default_overlay_theme() -> String {
    "dark".to_string()
}

fn default_hearthpilot_device() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub favorite_deck_ids: Vec<String>,
    #[serde(default)]
    pub layout_epoch: u64,
    #[serde(default)]
    pub overlay_profiles: Vec<crate::overlay_profiles::OverlayProfile>,
    #[serde(default)]
    pub revision: u64,
    pub locale: String,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String, // "system" | "light" | "dark"
    #[serde(default = "default_overlay_theme")]
    pub overlay_theme: String, // "dark" | "light" | "follow"
    pub overlay_scale: f64,
    pub overlay_opacity: f64,
    pub overlay_blur: f64,
    pub overlay_locked: bool,
    #[serde(default)]
    pub overlay_position_locked: bool,
    pub clipboard_watch: bool,
    pub auto_follow_hearthstone: bool,
    #[serde(default)]
    pub active_deck_id: Option<String>,
    #[serde(default)]
    pub starter_deck_seeded: bool,
    #[serde(default)]
    pub recording_enabled: bool,
    #[serde(default)]
    pub recording_prompted: bool,
    #[serde(default = "default_recording_quality")]
    pub recording_quality: String, // "ultra60" | "native60" | "1080p60"
    #[serde(default = "default_recording_codec")]
    pub recording_codec: String, // "h264" | "hevc"
    #[serde(default = "default_recording_max_count")]
    pub recording_max_count: u32,
    #[serde(default)]
    pub recording_dir: String, // Empty => default Videos/HearthLens
    #[serde(default)]
    pub ffmpeg_path: String, // Empty => auto-detect PATH on demand
    #[serde(default = "default_true")]
    pub fps_monitor_enabled: bool,
    #[serde(default)]
    pub fps_monitor_always_visible: bool,
    #[serde(default = "default_true")]
    pub show_opponent_hand_details: bool,
    #[serde(default = "default_true")]
    pub show_graveyard_tab: bool,
    #[serde(default = "default_true")]
    pub show_deck_order: bool,
    #[serde(default = "default_true")]
    pub show_highlander_alert: bool,
    #[serde(default = "default_true")]
    pub show_counters: bool,
    #[serde(default)]
    pub disabled_counters: Vec<String>,
    #[serde(default = "default_true")]
    pub show_discover_pool: bool,
    #[serde(default = "default_true")]
    pub show_related_cards: bool,
    #[serde(default = "default_true")]
    pub show_mulligan_guide: bool,
    #[serde(default = "default_mulligan_rank")]
    pub mulligan_rank: String,
    #[serde(default)]
    pub meta_api_base_url: String,
    #[serde(default)]
    pub bnet_exe_path: String,
    #[serde(default = "default_true")]
    pub bnet_sync_region: bool,
    #[serde(default = "default_true")]
    pub bnet_mask_email: bool,
    #[serde(default)]
    pub hearthpilot_enabled: bool,
    #[serde(default)]
    pub hearthpilot_root: String,
    #[serde(default)]
    pub hearthpilot_python_path: String,
    #[serde(default = "default_hearthpilot_device")]
    pub hearthpilot_device: String, // "auto" | "cuda" | "cpu"
    #[serde(default)]
    pub ai_advisor_enabled: bool,
    #[serde(default)]
    pub ai_advisor_base_url: String,
    #[serde(default)]
    pub ai_advisor_has_api_key: bool,
    #[serde(default, skip_serializing)]
    pub ai_advisor_api_key: String,
    #[serde(default)]
    pub ai_advisor_live_model: String,
    #[serde(default)]
    pub ai_advisor_review_model: String,
    #[serde(default)]
    pub ai_advisor_extra_prompt: String,
    #[serde(default = "default_true")]
    pub ai_advisor_include_meta: bool,
    pub layout: OverlayLayout,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            favorite_deck_ids: Vec::new(),
            layout_epoch: 0,
            overlay_profiles: Vec::new(),
            revision: 0,
            locale: "zhCN".to_string(),
            theme_mode: default_theme_mode(),
            overlay_theme: default_overlay_theme(),
            overlay_scale: 1.0,
            overlay_opacity: 0.78,
            overlay_blur: 14.0,
            overlay_locked: true,
            overlay_position_locked: false,
            clipboard_watch: true,
            auto_follow_hearthstone: true,
            active_deck_id: None,
            starter_deck_seeded: false,
            recording_enabled: false,
            recording_prompted: false,
            recording_quality: default_recording_quality(),
            recording_codec: default_recording_codec(),
            recording_max_count: default_recording_max_count(),
            recording_dir: String::new(),
            ffmpeg_path: String::new(),
            fps_monitor_enabled: true,
            fps_monitor_always_visible: false,
            show_opponent_hand_details: true,
            show_graveyard_tab: true,
            show_deck_order: true,
            show_highlander_alert: true,
            show_counters: true,
            disabled_counters: Vec::new(),
            show_discover_pool: true,
            show_related_cards: true,
            show_mulligan_guide: true,
            mulligan_rank: default_mulligan_rank(),
            meta_api_base_url: String::new(),
            bnet_exe_path: String::new(),
            bnet_sync_region: true,
            bnet_mask_email: true,
            hearthpilot_enabled: false,
            hearthpilot_root: String::new(),
            hearthpilot_python_path: String::new(),
            hearthpilot_device: default_hearthpilot_device(),
            ai_advisor_enabled: false,
            ai_advisor_base_url: String::new(),
            ai_advisor_api_key: String::new(),
            ai_advisor_has_api_key: false,
            ai_advisor_live_model: String::new(),
            ai_advisor_review_model: String::new(),
            ai_advisor_extra_prompt: String::new(),
            ai_advisor_include_meta: true,
            layout: OverlayLayout::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAdvisorConnectionResult {
    pub ok: bool,
    pub latency_ms: u64,
    #[serde(default)]
    pub model: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAdvisorLiveResponse {
    pub ok: bool,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub latency_ms: u64,
    #[serde(default)]
    pub prompt_tokens: Option<i64>,
    #[serde(default)]
    pub completion_tokens: Option<i64>,
    #[serde(default)]
    pub turn: i32,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchAiReview {
    pub match_id: String,
    pub model: String,
    pub review_markdown: String,
    #[serde(default)]
    pub prompt_tokens: Option<i64>,
    #[serde(default)]
    pub completion_tokens: Option<i64>,
    pub created_at: i64,
    #[serde(default)]
    pub cached: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewableMatchItem {
    pub match_id: String,
    pub result: String,
    pub player_class: String,
    pub opponent_class: String,
    pub game_format: String,
    pub turns: i32,
    pub played_at: i64,
    #[serde(default)]
    pub deck_name: Option<String>,
    #[serde(default)]
    pub went_first: bool,
    #[serde(default)]
    pub has_timeline: bool,
    #[serde(default)]
    pub has_review: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchTimelineRecord {
    pub match_id: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub player_class: String,
    #[serde(default)]
    pub opponent_class: String,
    pub timeline_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaActionToast {
    pub kind: String, // "copy" | "import" | "error"
    pub title: String,
    pub message: String,
    #[serde(default)]
    pub deck_id: Option<String>,
    #[serde(default)]
    pub deck_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaDeckItem {
    pub id: String,
    pub deck_code: String,
    pub name_zh: String,
    pub raw_name: String,
    pub hero_class: String,
    pub format: u32, // 1: Wild, 2: Standard
    pub winrate: Option<f64>,
    pub games: Option<u32>,
    pub avg_turns: Option<f64>,
    pub dust_cost: u32,
    pub deck_url: Option<String>,
    #[serde(default)]
    pub hsguru_deck_id: Option<String>,
    #[serde(default)]
    pub hsguru_archetype: Option<String>,
    pub total_cards: u32,
    pub mana_curve: [u32; 8], // 0, 1, 2, 3, 4, 5, 6, 7+
    pub cards: Vec<ResolvedDeckCard>,
    #[serde(default)]
    pub sideboards: Vec<SideboardGroup>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaDecksSnapshot {
    pub source_url: String,
    pub updated_at: i64,
    pub decks: Vec<MetaDeckItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaArchetypeItem {
    pub id: String,
    pub name_zh: String,
    pub raw_name: String,
    pub hero_class: String,
    pub format: u32, // 1: Wild, 2: Standard
    pub tier: String, // "T1" | "T2" | "T3" | "T4"
    pub winrate: Option<f64>,
    pub popularity: Option<f64>,
    pub games: Option<u32>,
    pub archetype_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaTierSnapshot {
    pub source_url: String,
    pub format: u32,
    pub updated_at: i64,
    pub archetypes: Vec<MetaArchetypeItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaCloudSlice {
    pub key: String,
    pub kind: String, // "decks" | "meta"
    pub format: u32,
    #[serde(default)]
    pub rank: String,
    #[serde(default)]
    pub period: String,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaCloudManifest {
    #[serde(default = "default_meta_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub day_key: String,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub slices: Vec<MetaCloudSlice>,
}

fn default_meta_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaManifestResponse {
    pub configured: bool,
    pub base_url: String,
    pub default_api_base_url: String,
    pub logical_day_key: String,
    pub manifest: Option<MetaCloudManifest>,
    pub from_cache: bool,
    pub stale: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaSliceResponse {
    pub slice_key: String,
    pub kind: String,
    pub format: u32,
    pub rank: String,
    pub period: String,
    pub configured: bool,
    pub base_url: String,
    pub logical_day_key: String,
    pub day_key: Option<String>,
    pub updated_at: Option<i64>,
    pub source_url: Option<String>,
    pub from_cache: bool,
    pub not_modified: bool,
    pub stale: bool,
    pub error: Option<String>,
    pub decks: Option<MetaDecksSnapshot>,
    pub tiers: Option<MetaTierSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MulliganCardStat {
    pub dbf_id: u32,
    pub card_id: String,
    pub name: String,
    pub cost: i32,
    pub mulligan_impact: Option<f64>,
    pub mulligan_samples: u32,
    pub drawn_impact: Option<f64>,
    pub drawn_samples: u32,
    pub not_drawn_impact: Option<f64>,
    pub not_drawn_samples: u32,
    pub kept_impact: Option<f64>,
    pub kept_samples: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MulliganGuide {
    pub source_key: String,          // "deck:43673340" | "arch:C'Thun Druid"
    pub deck_id_num: Option<String>, // "43673340"
    pub archetype: Option<String>,   // "C'Thun Druid"
    pub format: u32,                 // 2 = Standard, 1 = Wild
    #[serde(default = "default_mulligan_rank")]
    pub rank_bracket: String,        // "diamond_to_legend" | "top_legend" | "top_5k" | "legend" | "diamond_4to1" | "bronze_plat" | "all"
    pub coin_mode: String,           // "all" | "first" | "coin"
    pub opponent_class: String,      // "ALL" | "HUNTER" | ...
    pub source_url: String,
    pub cards: Vec<MulliganCardStat>,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MulliganLookupResult {
    pub guide: Option<MulliganGuide>,
    /// True when the returned guide exactly matches requested `(coin_mode, opponent_class)`.
    pub exact_match: bool,
    /// Kept for API compatibility; always false while cloud mulligan sync is degraded.
    pub refreshing_matchup: bool,
    pub linked_source_key: Option<String>,
    /// "idle" | "disabled" | "error"
    #[serde(default)]
    pub refresh_state: String,
    #[serde(default)]
    pub refresh_message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetRegionInfo {
    pub region: String, // e.g. "CN", "US", "EU", "KR", "TW"
    pub login_address: Option<String>,
    pub login_tassadar: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetAccount {
    pub id: String,
    pub account_email: String,
    pub display_name: String,
    pub remark: Option<String>,
    pub region: String,
    pub login_address: Option<String>,
    pub login_tassadar: Option<String>,
    pub sort_order: i32,
    pub last_switched_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetPathDetectResult {
    pub found: bool,
    pub resolved_path: Option<String>,
    pub source: String, // "custom" | "running" | "registry" | "config" | "default" | "not_found"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetLiveState {
    pub config_path: String,
    pub config_exists: bool,
    pub current_email: Option<String>,
    pub saved_account_names: Vec<String>,
    pub current_region: Option<BnetRegionInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetStatusSnapshot {
    pub path_detect: BnetPathDetectResult,
    pub live_state: BnetLiveState,
    pub bnet_running: bool,
    pub hearthstone_running: bool,
    pub in_game: bool,
    pub matched_account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnetSwitchResult {
    pub switched: bool,
    pub already_current: bool,
    pub launched: bool,
    pub message: String,
    pub cleared_cookie_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogConfigStatus {
    pub path: String,
    pub exists: bool,
    pub configured: bool,
    pub missing_sections: Vec<String>,
    pub logs_dir: String,
    pub latest_log_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorPosEvent {
    pub x: f64,
    pub y: f64,
    pub inside: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MouseWheelEvent {
    pub x: f64,
    pub y: f64,
    pub delta: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDbStatus {
    pub locale: String,
    pub card_count: usize,
    pub source: String,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodedDeckPreview {
    pub format: u32,
    pub hero_dbf_id: u32,
    pub hero_class: String,
    pub deck_code: String,
    pub cards: Vec<DeckCardEntry>,
    pub resolved_cards: Vec<ResolvedDeckCard>,
    pub total_cards: u32,
    pub suggested_name: String,
}

pub fn hero_dbf_to_class(dbf_id: u32) -> &'static str {
    match dbf_id {
        7 | 57751 | 813 => "WARRIOR",
        31 | 57755 => "HUNTER",
        274 | 57753 => "DRUID",
        637 | 57757 => "MAGE",
        671 | 57759 => "PALADIN",
        893 | 57761 => "WARLOCK",
        930 | 57763 => "ROGUE",
        1066 | 57765 => "SHAMAN",
        81300 | 78065 => "DEATHKNIGHT",
        56550 => "DEMONHUNTER",
        _ => "NEUTRAL",
    }
}

pub fn class_display_zh(class_id: &str) -> &'static str {
    match class_id.to_uppercase().as_str() {
        "MAGE" => "法师",
        "HUNTER" => "猎人",
        "WARRIOR" => "战士",
        "DRUID" => "德鲁伊",
        "PALADIN" => "圣骑士",
        "PRIEST" => "牧师",
        "ROGUE" => "潜行者",
        "SHAMAN" => "萨满祭司",
        "WARLOCK" => "术士",
        "DEMONHUNTER" => "恶魔猎手",
        "DEATHKNIGHT" => "死亡骑士",
        _ => "中立",
    }
}

pub fn hero_card_id_to_class(card_id: &str) -> Option<&'static str> {
    let up = card_id.to_uppercase();
    if up.contains("HERO_01") {
        Some("WARRIOR")
    } else if up.contains("HERO_02") {
        Some("SHAMAN")
    } else if up.contains("HERO_03") {
        Some("ROGUE")
    } else if up.contains("HERO_04") {
        Some("PALADIN")
    } else if up.contains("HERO_05") {
        Some("HUNTER")
    } else if up.contains("HERO_06") {
        Some("DRUID")
    } else if up.contains("HERO_07") {
        Some("WARLOCK")
    } else if up.contains("HERO_08") {
        Some("MAGE")
    } else if up.contains("HERO_09") {
        Some("PRIEST")
    } else if up.contains("HERO_10") {
        Some("DEMONHUNTER")
    } else if up.contains("HERO_11") {
        Some("DEATHKNIGHT")
    } else {
        None
    }
}

pub type CardLookupMap = HashMap<String, CardInfo>;
