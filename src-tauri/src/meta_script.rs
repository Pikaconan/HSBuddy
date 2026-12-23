const META_INJECT_CSS: &str = include_str!("../assets/meta_inject.css");
const META_INJECT_JS_TEMPLATE: &str = include_str!("../assets/meta_inject.js");

/// Allocate the sequence while holding the settings lock, so an older snapshot
/// cannot be assigned a larger sequence by a delayed WebView callback.
pub fn config_json(settings: &crate::models::AppSettings) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    serde_json::json!({
        "seq": SEQ.fetch_add(1, Ordering::Relaxed),
        "enhancedStyle": settings.meta_enhanced_style,
        "translateZh": settings.meta_translate_zh,
    })
    .to_string()
}

pub fn build_initialization_script(cfg_json: &str, card_dict_json: &str) -> String {
    let css_json = serde_json::to_string(META_INJECT_CSS).unwrap_or_else(|_| "\"\"".to_string());
    let dict_literal = if card_dict_json.trim().starts_with('{') {
        card_dict_json
    } else {
        "{}"
    };

    META_INJECT_JS_TEMPLATE
        .replace("__HEARTHLENS_INITIAL_CONFIG__", cfg_json)
        .replace("__HEARTHLENS_INJECTED_CSS__", &css_json)
        .replace("__HEARTHLENS_CARD_DICT__", dict_literal)
}

pub fn build_set_config_eval(cfg_json: &str, card_dict_json: &str) -> String {
    let fallback_boot = build_initialization_script(cfg_json, card_dict_json);
    // Keep Cloudflare verification interstitials untouched: never re-run fallback_boot
    // (or trigger duplicate hearthlens-action:// navigations) while a challenge page is active.
    format!(
        "if (window.__HEARTHLENS_META__) {{ window.__HEARTHLENS_META__.setConfig({cfg_json}); }} else if (!(location.pathname || '').startsWith('/cdn-cgi/') && !document.querySelector('#challenge-running, #challenge-stage, #challenge-form, #cf-wrapper, #turnstile-wrapper') && typeof window._cf_chl_opt === 'undefined') {{ {fallback_boot} }}"
    )
}

pub fn build_set_card_dict_eval(card_dict_json: &str) -> String {
    let dict_literal = if card_dict_json.trim().starts_with('{') {
        card_dict_json
    } else {
        "{}"
    };
    format!(
        "if (window.__HEARTHLENS_META__) {{ window.__HEARTHLENS_META__.setCardDict({}); }}",
        dict_literal
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_and_fallback_use_the_same_versioned_config() {
        let mut settings = crate::models::AppSettings::default();
        let first: serde_json::Value = serde_json::from_str(&config_json(&settings)).unwrap();
        settings.meta_translate_zh = false;
        let json = config_json(&settings);
        let next: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(next["seq"].as_u64().unwrap() > first["seq"].as_u64().unwrap());
        assert_eq!(next["translateZh"], false);
        let script = build_set_config_eval(&json, "{}");
        assert!(script.contains(&format!("setConfig({json});")));
        assert!(script.contains(&format!("const INITIAL_CFG = {json};")));
        assert!(script.contains("#challenge-form"));
        assert!(script.contains("_cf_chl_opt"));
        assert!(!script.contains("__HEARTHLENS_INITIAL_CONFIG__"));
    }
}
