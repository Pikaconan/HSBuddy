const META_INJECT_CSS: &str = include_str!("../assets/meta_inject.css");
const META_INJECT_JS_TEMPLATE: &str = include_str!("../assets/meta_inject.js");

/// Compose the self-contained initialization script injected into the HSGuru child WebView.
/// Bundles CSS, initial config flags, and the local `enUS -> zhCN` official card-name JSON map.
pub fn build_initialization_script(
    enhanced_style: bool,
    translate_zh: bool,
    card_dict_json: &str,
) -> String {
    let cfg_json = serde_json::json!({
        "enhancedStyle": enhanced_style,
        "translateZh": translate_zh,
    })
    .to_string();
    let css_json = serde_json::to_string(META_INJECT_CSS).unwrap_or_else(|_| "\"\"".to_string());
    let dict_literal = if card_dict_json.trim().starts_with('{') {
        card_dict_json
    } else {
        "{}"
    };

    META_INJECT_JS_TEMPLATE
        .replace("__HSBUDDY_INITIAL_CONFIG__", &cfg_json)
        .replace("__HSBUDDY_INJECTED_CSS__", &css_json)
        .replace("__HSBUDDY_CARD_DICT__", dict_literal)
}

pub fn build_set_config_eval(enhanced_style: bool, translate_zh: bool) -> String {
    format!(
        "if (window.__HSBUDDY_META__) {{ window.__HSBUDDY_META__.setConfig({{ enhancedStyle: {}, translateZh: {} }}); }}",
        enhanced_style, translate_zh
    )
}

pub fn build_set_card_dict_eval(card_dict_json: &str) -> String {
    let dict_literal = if card_dict_json.trim().starts_with('{') {
        card_dict_json
    } else {
        "{}"
    };
    format!(
        "if (window.__HSBUDDY_META__) {{ window.__HSBUDDY_META__.setCardDict({}); }}",
        dict_literal
    )
}
