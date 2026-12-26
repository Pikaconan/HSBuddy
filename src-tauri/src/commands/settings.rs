use crate::models::AppSettings;
use crate::AppState;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub(crate) async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    Ok(state.settings.lock().unwrap().clone())
}

pub(crate) fn apply_main_window_theme(app: &AppHandle, theme_mode: &str) {
    if let Some(main_win) = app.get_webview_window("main") {
        let target = match theme_mode {
            "light" => Some(tauri::Theme::Light),
            "dark" => Some(tauri::Theme::Dark),
            _ => None, // Follow OS system theme
        };
        let _ = main_win.set_theme(target);
    }
}

/// B3: Deep-merge a partial JSON settings patch into the authoritative `AppSettings`.
/// Merges nested `layout` keys individually and strictly ignores `activeDeckId`
/// (exclusively owned by deck-selection commands) so concurrent window updates never clobber each other.
fn apply_settings_patch(
    current: &AppSettings,
    patch: &serde_json::Value,
) -> Result<AppSettings, String> {
    let mut base_val = serde_json::to_value(current).map_err(|e| e.to_string())?;
    let Some(base_obj) = base_val.as_object_mut() else {
        return Err("内部设置序列化异常".to_string());
    };
    let Some(patch_obj) = patch.as_object() else {
        return Err("设置更新必须是 JSON 对象".to_string());
    };
    let layout_epoch = patch_obj
        .get("layoutEpoch")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    for (k, v) in patch_obj {
        if matches!(
            k.as_str(),
            "activeDeckId" | "active_deck_id" | "revision" | "overlayProfiles" | "layoutEpoch"
        ) {
            continue;
        }
        if k == "layout" {
            if layout_epoch != current.layout_epoch {
                continue;
            }
            if let Some(patch_layout) = v.as_object() {
                let base_layout = base_obj
                    .entry("layout".to_string())
                    .or_insert_with(|| serde_json::json!({}));
                if let Some(base_layout_obj) = base_layout.as_object_mut() {
                    for (lk, lv) in patch_layout {
                        base_layout_obj.insert(lk.clone(), lv.clone());
                    }
                } else {
                    *base_layout = v.clone();
                }
            }
            continue;
        }
        // Process secrets separately so malformed key values cannot be
        // interpolated into serde diagnostics.
        if k != "aiAdvisorApiKey" && k != "aiAdvisorHasApiKey" {
            base_obj.insert(k.clone(), v.clone());
        }
    }
    let mut parsed =
        serde_json::from_value::<AppSettings>(base_val).map_err(|e| format!("无效的设置字段: {}", e))?;
    normalize_ai_settings(&mut parsed)?;
    parsed.ai_advisor_api_key = match patch_obj.get("aiAdvisorApiKey") {
        Some(v) => {
            let key = v.as_str().ok_or("Key 必须为字符串")?;
            if !key.is_empty() && !patch_obj.contains_key("aiAdvisorBaseUrl") {
                return Err("请同时指定 Key 对应的服务地址".into());
            }
            crate::secret::seal(&parsed.ai_advisor_base_url, key)?
        }
        None if parsed.ai_advisor_base_url == current.ai_advisor_base_url => {
            current.ai_advisor_api_key.clone()
        }
        None => String::new(),
    };
    parsed.ai_advisor_has_api_key = !parsed.ai_advisor_api_key.is_empty();
    normalize_counter_settings(&mut parsed);
    Ok(parsed)
}

/// Normalize disabled counter ids against the authoritative catalog.
pub(crate) fn normalize_counter_settings(settings: &mut AppSettings) {
    settings.disabled_counters =
        crate::counters::normalize_disabled_counters(&settings.disabled_counters);
}

/// Validate AI advisor settings at every persistence boundary (front + back).
pub(crate) fn normalize_ai_settings(settings: &mut AppSettings) -> Result<(), String> {
    let raw_url = settings.ai_advisor_base_url.trim().to_string();
    if raw_url.is_empty() {
        settings.ai_advisor_base_url.clear();
    } else {
        settings.ai_advisor_base_url = crate::ai_advisor::validate_ai_base_url(&raw_url)?;
    }
    settings.ai_advisor_extra_prompt =
        crate::ai_advisor::truncate_extra_prompt(settings.ai_advisor_extra_prompt.trim());
    Ok(())
}

#[tauri::command]
pub(crate) async fn patch_settings(
    patch: serde_json::Value,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    let (merged, theme_changed, lock_changed, hp_disabled, ai_disabled) = {
        let mut guard = state.settings.lock().unwrap();
        let next = apply_settings_patch(&guard, &patch)?;
        let theme_changed = next.theme_mode != guard.theme_mode;
        let lock_changed = next.overlay_locked != guard.overlay_locked;
        let hp_disabled = guard.hearthpilot_enabled && !next.hearthpilot_enabled;
        let ai_disabled = guard.ai_advisor_enabled && !next.ai_advisor_enabled;
        let next = state
            .storage
            .lock()
            .unwrap()
            .commit_settings(&mut guard, next)?;
        (next, theme_changed, lock_changed, hp_disabled, ai_disabled)
    };

    if hp_disabled {
        state.hearthpilot.lock().unwrap().stop(Some(&app));
    }
    if ai_disabled {
        let mut mgr = state.ai_advisor.lock().unwrap();
        mgr.cancel_live();
        mgr.cancel_review();
        drop(mgr);
        state.game_state.lock().unwrap().clear_timeline();
    }

    if theme_changed {
        apply_main_window_theme(&app, &merged.theme_mode);
    }
    if lock_changed {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let _ = overlay.set_ignore_cursor_events(merged.overlay_locked);
        }
    }
    let _ = app.emit("overlay-settings-updated", &merged);
    Ok(merged)
}

#[tauri::command]
pub(crate) async fn manage_overlay_profile(
    action: String,
    name: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    let saved = {
        let mut guard = state.settings.lock().unwrap();
        let mut next = guard.clone();
        crate::overlay_profiles::update(&mut next, &action, &name)?;
        state
            .storage
            .lock()
            .unwrap()
            .commit_settings(&mut guard, next)?
    };
    let _ = app.emit("overlay-settings-updated", &saved);
    Ok(saved)
}

#[tauri::command]
pub(crate) async fn save_settings(
    settings: AppSettings,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<AppSettings, String> {
    // B3: `active_deck_id` is exclusively owned by deck-selection commands (`set_active_deck`,
    // `delete_deck`, `Decks.log`, `meta_import_deck`). Never let a stale theme/layout settings
    // snapshot overwrite the authoritative `active_deck_id`.
    let (merged, ai_disabled) = {
        let mut guard = state.settings.lock().unwrap();
        let mut next = settings;
        next.active_deck_id = guard.active_deck_id.clone();
        next.overlay_profiles.clone_from(&guard.overlay_profiles);
        if next.layout_epoch != guard.layout_epoch {
            return Err("浮窗方案已切换，请使用最新设置".into());
        }
        normalize_ai_settings(&mut next)?;
        next.ai_advisor_api_key = if next.ai_advisor_base_url == guard.ai_advisor_base_url {
            guard.ai_advisor_api_key.clone()
        } else {
            String::new()
        };
        next.ai_advisor_has_api_key = !next.ai_advisor_api_key.is_empty();
        normalize_counter_settings(&mut next);
        let ai_disabled = guard.ai_advisor_enabled && !next.ai_advisor_enabled;
        let next = state
            .storage
            .lock()
            .unwrap()
            .commit_settings(&mut guard, next)?;
        (next, ai_disabled)
    };

    if ai_disabled {
        let mut mgr = state.ai_advisor.lock().unwrap();
        mgr.cancel_live();
        mgr.cancel_review();
        drop(mgr);
        state.game_state.lock().unwrap().clear_timeline();
    }
    apply_main_window_theme(&app, &merged.theme_mode);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(merged.overlay_locked);
    }
    let _ = app.emit("overlay-settings-updated", &merged);
    Ok(merged)
}

#[tauri::command]
pub(crate) async fn list_counter_definitions(
) -> Result<Vec<crate::counters::CounterDefinition>, String> {
    Ok(crate::counters::counter_definitions())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PanelPosition;

    #[test]
    fn legacy_news_settings_keys_are_silently_ignored() {
        let mut raw = serde_json::to_value(AppSettings::default()).unwrap();
        raw["newsDarkWeb"] = serde_json::json!(false);
        raw["newsReaderDarkMode"] = serde_json::json!(true);
        raw["newsAutoRefresh"] = serde_json::json!(true);
        raw["metaLastUrl"] = serde_json::json!("https://www.hsguru.com/decks?format=2");
        raw["metaEnhancedStyle"] = serde_json::json!(false);
        raw["metaTranslateZh"] = serde_json::json!(false);
        raw["metaApiBaseUrl"] = serde_json::json!("https://old-temp.example.com");
        raw["themeMode"] = serde_json::json!("dark");
        let parsed: AppSettings = serde_json::from_value(raw).unwrap();
        assert_eq!(parsed.theme_mode, "dark");
        assert_eq!(parsed.locale, "zhCN");
        assert_eq!(parsed.meta_api_base_url, "https://old-temp.example.com");

        let patched = apply_settings_patch(
            &parsed,
            &serde_json::json!({
                "themeMode": "light",
                "newsDarkWeb": true,
                "newsReaderDarkMode": false,
                "metaLastUrl": "https://www.hsguru.com/meta",
                "metaEnhancedStyle": true,
                "metaTranslateZh": true,
                "metaApiBaseUrl": "https://old-temp.example.com"
            }),
        )
        .unwrap();
        assert_eq!(patched.theme_mode, "light");
        assert_eq!(patched.locale, "zhCN");
        assert_eq!(patched.meta_api_base_url, "https://old-temp.example.com");
    }

    #[test]
    fn layout_patch_cannot_overwrite_a_new_profile_with_an_old_drag() {
        let mut prefs = AppSettings::default();
        crate::overlay_profiles::update(&mut prefs, "save", "A").unwrap();
        crate::overlay_profiles::update(&mut prefs, "apply", "A").unwrap();
        let drag = serde_json::json!({
            "layoutEpoch": 0, "layout": {"turnTimer": {"x": 22, "y": 30}},
            "overlayProfiles": [], "themeMode": "light"
        });
        let next = apply_settings_patch(&prefs, &drag).unwrap();
        assert_eq!(next.layout.turn_timer.x, prefs.layout.turn_timer.x);
        assert_eq!(next.overlay_profiles.len(), 1);
        assert_eq!(next.layout_epoch, 1);
        assert_eq!(next.theme_mode, "light");
        let mut current = drag;
        current["layoutEpoch"] = 1.into();
        assert_eq!(
            apply_settings_patch(&next, &current)
                .unwrap()
                .layout
                .turn_timer
                .x,
            22.0
        );
    }

    #[test]
    fn revision_is_authoritative_across_windows_and_restart() {
        let db = crate::storage::Storage::open_in_memory().unwrap();
        let mut current = AppSettings::default();
        let stale = current.clone();
        for (index, patch) in [
            serde_json::json!({"revision": 100, "themeMode": "dark"}),
            serde_json::json!({"layout":{"turnTimer":{"x":80,"y":40}}}),
            serde_json::json!({"overlayLocked":true}),
        ]
        .iter()
        .enumerate()
        {
            let candidate = apply_settings_patch(&current, patch).unwrap();
            let saved = db.commit_settings(&mut current, candidate).unwrap();
            assert_eq!(saved.revision, index as u64 + 1);
        }
        assert!(db.commit_settings(&mut current, stale).is_err());
        let loaded = db.load_settings();
        assert_eq!(loaded.theme_mode, "dark");
        assert_eq!(loaded.layout.turn_timer.x, 80.0);
        assert!(loaded.overlay_locked);
        assert_eq!(loaded.revision, current.revision);
    }

    #[test]
    fn test_b3_apply_settings_patch_merges_fields_and_layout_without_clobber() {
        let mut base = AppSettings::default();
        base.active_deck_id = Some("deck-authoritative".into());
        base.theme_mode = "light".into();
        base.overlay_opacity = 0.85;
        base.layout.player_deck = PanelPosition { x: 100.0, y: 200.0 };
        base.layout.opponent_panel = PanelPosition { x: 800.0, y: 120.0 };

        // Patch 1: Main window toggles theme & tries (maliciously/stalely) to overwrite activeDeckId
        let after_theme = apply_settings_patch(
            &base,
            &serde_json::json!({
                "themeMode": "dark",
                "activeDeckId": "stale-deck"
            }),
        )
        .unwrap();
        assert_eq!(after_theme.theme_mode, "dark");
        assert_eq!(
            after_theme.active_deck_id.as_deref(),
            Some("deck-authoritative"),
            "activeDeckId must NEVER be overwritten by settings patch"
        );
        assert_eq!(after_theme.overlay_opacity, 0.85);

        // Patch 2: Overlay drags ONLY playerDeck position -> preserves themeMode & opponentPanel
        let after_drag = apply_settings_patch(
            &after_theme,
            &serde_json::json!({
                "layout": {
                    "playerDeck": { "x": 350.0, "y": 420.0 }
                }
            }),
        )
        .unwrap();
        assert_eq!(after_drag.theme_mode, "dark");
        assert_eq!(after_drag.layout.player_deck.x, 350.0);
        assert_eq!(after_drag.layout.player_deck.y, 420.0);
        assert_eq!(after_drag.layout.opponent_panel.x, 800.0);
        assert_eq!(after_drag.layout.opponent_panel.y, 120.0);
    }

    #[test]
    #[cfg(windows)]
    fn key_patch_preserves_only_same_endpoint_and_supports_explicit_removal() {
        let first=apply_settings_patch(&AppSettings::default(),&serde_json::json!({"aiAdvisorBaseUrl":"https://example.com/v1","aiAdvisorApiKey":"secret"})).unwrap();
        let next = apply_settings_patch(&first, &serde_json::json!({"themeMode":"dark"})).unwrap();
        assert_eq!(
            crate::secret::bound(&next, &next.ai_advisor_base_url).unwrap(),
            "secret"
        );
        for patch in [
            serde_json::json!({"aiAdvisorApiKey":""}),
            serde_json::json!({"aiAdvisorBaseUrl":"http://localhost:1234"}),
        ] {
            let cleared = apply_settings_patch(&next, &patch).unwrap();
            assert!(!cleared.ai_advisor_has_api_key && cleared.ai_advisor_api_key.is_empty());
        }
    }

    #[test]
    fn legacy_settings_default_ai_advisor_fields_and_validate_url() {
        let mut raw = serde_json::to_value(AppSettings::default()).unwrap();
        let obj = raw.as_object_mut().unwrap();
        for key in [
            "aiAdvisorEnabled",
            "aiAdvisorBaseUrl",
            "aiAdvisorApiKey",
            "aiAdvisorLiveModel",
            "aiAdvisorReviewModel",
            "aiAdvisorExtraPrompt",
            "aiAdvisorIncludeMeta",
        ] {
            obj.remove(key);
        }
        if let Some(layout) = obj.get_mut("layout").and_then(|v| v.as_object_mut()) {
            layout.remove("aiAdvisorPanel");
            layout.remove("hearthpilotPanel");
        }
        let parsed: AppSettings = serde_json::from_value(raw).unwrap();
        assert!(!parsed.ai_advisor_enabled);
        assert_eq!(parsed.ai_advisor_base_url, "");
        assert_eq!(parsed.ai_advisor_api_key, "");
        assert_eq!(parsed.ai_advisor_live_model, "");
        assert_eq!(parsed.ai_advisor_review_model, "");
        assert_eq!(parsed.ai_advisor_extra_prompt, "");
        assert!(parsed.ai_advisor_include_meta);
        assert!(parsed.layout.ai_advisor_panel.x > 0.0);
        assert!(parsed.layout.hearthpilot_panel.x > 0.0);

        // Invalid URLs are rejected before persistence.
        for bad in [
            "http://api.example.com/v1",
            "https://user:pass@api.example.com/v1",
            "https://api.example.com/v1?x=1",
            "https://api.example.com/v1#frag",
            "https://api.example.com/v1/../x",
        ] {
            let err = apply_settings_patch(&parsed, &serde_json::json!({ "aiAdvisorBaseUrl": bad }))
                .unwrap_err();
            assert!(
                ["Base URL", "回环", "凭据", "查询参数", "片段", "路径穿越", "仅允许", "localhost"]
                    .iter()
                    .any(|needle| err.contains(needle)),
                "unexpected error: {err}"
            );
        }
        // Loopback http and https are accepted and normalized; extra prompt is capped at 600 chars.
        let ok = apply_settings_patch(
            &parsed,
            &serde_json::json!({
                "aiAdvisorBaseUrl": "https://api.deepseek.com/v1/",
                "aiAdvisorExtraPrompt": "字".repeat(800),
                "aiAdvisorEnabled": true,
            }),
        )
        .unwrap();
        assert_eq!(ok.ai_advisor_base_url, "https://api.deepseek.com/v1");
        assert_eq!(ok.ai_advisor_extra_prompt.chars().count(), 600);
        assert!(ok.ai_advisor_enabled);
        let local = apply_settings_patch(
            &ok,
            &serde_json::json!({ "aiAdvisorBaseUrl": "http://127.0.0.1:11434/v1" }),
        )
        .unwrap();
        assert_eq!(local.ai_advisor_base_url, "http://127.0.0.1:11434/v1");
    }


    #[test]
    fn disabled_counters_legacy_defaults_and_normalization() {
        // Old settings JSON without disabledCounters deserializes to empty (= all enabled).
        let mut raw = serde_json::to_value(AppSettings::default()).unwrap();
        raw.as_object_mut().unwrap().remove("disabledCounters");
        let parsed: AppSettings = serde_json::from_value(raw).unwrap();
        assert!(parsed.disabled_counters.is_empty());

        // Unknown keys remain ignored and legacy fields are still accepted.
        let mut with_legacy = serde_json::to_value(AppSettings::default()).unwrap();
        with_legacy.as_object_mut().unwrap().remove("disabledCounters");
        with_legacy["metaLastUrl"] = serde_json::json!("https://old.example");
        let parsed2: AppSettings = serde_json::from_value(with_legacy).unwrap();
        assert!(parsed2.disabled_counters.is_empty());

        // Patch normalization: trim, drop unknown/empty/duplicates, preserve order.
        let patched = apply_settings_patch(
            &parsed,
            &serde_json::json!({
                "disabledCounters": [
                    " cthun ",
                    "not_a_counter",
                    "corpses",
                    "",
                    "cthun",
                    "corpses",
                    "  ",
                    "jade_guardians"
                ]
            }),
        )
        .unwrap();
        assert_eq!(
            patched.disabled_counters,
            vec!["cthun", "corpses", "jade_guardians"]
        );

        // Every catalog id is accepted and stays in order.
        let all_ids: Vec<String> = crate::counters::COUNTER_CATALOG
            .iter()
            .map(|d| d.id.clone())
            .collect();
        let patched_all = apply_settings_patch(
            &parsed,
            &serde_json::json!({ "disabledCounters": all_ids }),
        )
        .unwrap();
        assert_eq!(patched_all.disabled_counters, all_ids);

        // Catalog has 41 unique ids and definitions command returns JSON-friendly camelCase.
        assert_eq!(all_ids.len(), 41);
        let defs = crate::counters::counter_definitions();
        let value = serde_json::to_value(&defs[0]).unwrap();
        assert!(value.get("categoryLabel").is_some());
        assert!(value.get("description").is_some());
    }

}
