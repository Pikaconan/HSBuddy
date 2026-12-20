//! Only overlay presentation is portable between profiles. Never capture account,
//! recording, window interaction, or deck tracking settings here.
use crate::models::{AppSettings, OverlayLayout};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayProfile {
    name: String,
    overlay_theme: String,
    overlay_scale: f64,
    overlay_opacity: f64,
    overlay_blur: f64,
    layout: OverlayLayout,
    show_opponent_hand_details: bool,
    show_graveyard_tab: bool,
    show_deck_order: bool,
    show_highlander_alert: bool,
    show_counters: bool,
    show_discover_pool: bool,
    show_related_cards: bool,
    show_mulligan_guide: bool,
}

impl OverlayProfile {
    fn capture(name: String, settings: &AppSettings) -> Self {
        Self {
            name,
            overlay_theme: settings.overlay_theme.clone(),
            overlay_scale: settings.overlay_scale,
            overlay_opacity: settings.overlay_opacity,
            overlay_blur: settings.overlay_blur,
            layout: settings.layout.clone(),
            show_opponent_hand_details: settings.show_opponent_hand_details,
            show_graveyard_tab: settings.show_graveyard_tab,
            show_deck_order: settings.show_deck_order,
            show_highlander_alert: settings.show_highlander_alert,
            show_counters: settings.show_counters,
            show_discover_pool: settings.show_discover_pool,
            show_related_cards: settings.show_related_cards,
            show_mulligan_guide: settings.show_mulligan_guide,
        }
    }

    fn restore(self, settings: &mut AppSettings) {
        settings.overlay_theme = self.overlay_theme;
        settings.overlay_scale = self.overlay_scale;
        settings.overlay_opacity = self.overlay_opacity;
        settings.overlay_blur = self.overlay_blur;
        settings.layout = self.layout;
        settings.show_opponent_hand_details = self.show_opponent_hand_details;
        settings.show_graveyard_tab = self.show_graveyard_tab;
        settings.show_deck_order = self.show_deck_order;
        settings.show_highlander_alert = self.show_highlander_alert;
        settings.show_counters = self.show_counters;
        settings.show_discover_pool = self.show_discover_pool;
        settings.show_related_cards = self.show_related_cards;
        settings.show_mulligan_guide = self.show_mulligan_guide;
        // Invalidate pending drag writes from the previous layout, even across windows.
        settings.layout_epoch = settings.layout_epoch.saturating_add(1);
    }
}

pub(crate) fn update(settings: &mut AppSettings, action: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
        return Err("方案名称需为 1 到 32 个可见字符".into());
    }
    let index = settings
        .overlay_profiles
        .iter()
        .position(|p| p.name == name);
    match (action, index) {
        ("save", None) => {
            let profile = OverlayProfile::capture(name.into(), settings);
            settings.overlay_profiles.push(profile);
        }
        ("save", Some(_)) => return Err("方案已存在，请更换名称或选择覆盖".into()),
        ("replace", Some(i)) => {
            settings.overlay_profiles[i] = OverlayProfile::capture(name.into(), settings)
        }
        ("apply", Some(i)) => settings.overlay_profiles[i].clone().restore(settings),
        ("delete", Some(i)) => {
            settings.overlay_profiles.remove(i);
        }
        ("replace" | "apply" | "delete", None) => return Err("未找到该浮窗方案".into()),
        _ => return Err("未知的方案操作".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    #[test]
    fn persistent_profiles_only_restore_display_fields() {
        let db = Storage::open_in_memory().unwrap();
        let mut prefs = AppSettings::default();
        prefs.layout.turn_timer.x = 192.0;
        prefs.overlay_scale = 1.25;
        prefs.overlay_theme = "light".into();
        prefs.show_counters = false;
        update(&mut prefs, "save", "  双屏  ").unwrap();
        prefs.layout.turn_timer.x = 401.0;
        prefs.overlay_scale = 0.9;
        prefs.overlay_theme = "dark".into();
        prefs.show_counters = true;
        prefs.overlay_locked = false;
        prefs.recording_enabled = true;
        prefs.active_deck_id = Some("selected".into());
        prefs.favorite_deck_ids = vec!["selected".into()];
        db.save_settings(&prefs).unwrap();
        let mut reloaded = db.load_settings();
        update(&mut reloaded, "apply", "双屏").unwrap();
        assert_eq!(reloaded.layout_epoch, 1);
        assert_eq!(reloaded.layout.turn_timer.x, 192.0);
        assert_eq!(reloaded.overlay_scale, 1.25);
        assert_eq!(reloaded.overlay_theme, "light");
        assert!(!reloaded.show_counters && !reloaded.overlay_locked && reloaded.recording_enabled);
        assert_eq!(reloaded.active_deck_id.as_deref(), Some("selected"));
        assert_eq!(reloaded.favorite_deck_ids, ["selected"]);
    }

    #[test]
    fn overwrite_is_explicit_and_deletion_keeps_the_current_layout() {
        let mut prefs = AppSettings::default();
        for name in ["  ", "a\nb", &"字".repeat(33)] {
            assert!(update(&mut prefs, "save", name).is_err());
        }
        update(&mut prefs, "save", "A").unwrap();
        prefs.overlay_blur = 4.0;
        assert!(update(&mut prefs, "save", " A ").is_err());
        update(&mut prefs, "replace", "A").unwrap();
        prefs.overlay_blur = 0.0;
        update(&mut prefs, "apply", "A").unwrap();
        update(&mut prefs, "delete", "A").unwrap();
        assert!(prefs.overlay_profiles.is_empty());
        assert_eq!(prefs.overlay_blur, 4.0);
        assert!(update(&mut prefs, "apply", "A").is_err());
        assert_eq!(prefs.layout_epoch, 1);
    }
}
