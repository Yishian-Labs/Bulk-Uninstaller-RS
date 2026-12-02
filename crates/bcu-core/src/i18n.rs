//! Multi-language runtime localization powered by extracted upstream BCUninstaller `.resx`
//! dictionaries across 23 cultures plus complete EN/ES coverage for native Rust UI panels.

use std::collections::HashMap;
use std::sync::OnceLock;

static LOCALES_JSON: &str = include_str!("locales.json");

static LOCALE_MAP: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();

fn locale_map() -> &'static HashMap<String, HashMap<String, String>> {
    LOCALE_MAP.get_or_init(|| serde_json::from_str(LOCALES_JSON).unwrap_or_default())
}

/// Detect active Windows UI culture matched to supported BCUninstaller language codes.
pub fn resolve_system_language_code() -> &'static str {
    let lcid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    let primary = lcid & 0x03FF;
    match (lcid, primary) {
        (0x0416, _) => "pt-BR",
        (0x0804 | 0x1004, _) => "zh-Hans",
        (0x0404 | 0x0C04 | 0x1404, _) => "zh-Hant",
        (_, 0x01) => "ar",
        (_, 0x05) => "cs",
        (_, 0x07) => "de",
        (_, 0x08) => "el",
        (_, 0x0A) => "es",
        (_, 0x0C) => "fr",
        (_, 0x0E) => "hu",
        (_, 0x10) => "it",
        (_, 0x11) => "ja",
        (_, 0x12) => "ko",
        (_, 0x13) => "nl",
        (_, 0x15) => "pl",
        (_, 0x16) => "pt",
        (_, 0x19) => "ru",
        (_, 0x24) => "sl",
        (_, 0x1D) => "sv",
        (_, 0x1F) => "tr",
        (_, 0x22) => "uk",
        (_, 0x2A) => "vi",
        _ => "en",
    }
}

/// Resolve user setting (`""` / `"system"` -> OS locale, `"es-MX"` -> `"es"`, etc.) to a loaded key.
pub fn resolve_effective_language_code(configured: &str) -> &'static str {
    let trimmed = configured.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return resolve_system_language_code();
    }
    let map = locale_map();
    for k in map.keys() {
        if k.eq_ignore_ascii_case(trimmed) {
            return k.as_str();
        }
    }
    if let Some((base, _)) = trimmed.split_once(['-', '_']) {
        for k in map.keys() {
            if k.eq_ignore_ascii_case(base) {
                return k.as_str();
            }
        }
    }
    "en"
}

/// Zero-allocation translated string lookup with fallback chain (`lang` -> base culture -> `"en"` -> `key`).
pub fn tr_key<'a>(lang: &str, key: &'a str) -> &'a str {
    let map = locale_map();
    let eff = resolve_effective_language_code(lang);
    if let Some(table) = map.get(eff) {
        if let Some(val) = table.get(key) {
            if !val.is_empty() {
                return val.as_str();
            }
        }
    }
    if let Some((base, _)) = eff.split_once('-') {
        if let Some(table) = map.get(base) {
            if let Some(val) = table.get(key) {
                if !val.is_empty() {
                    return val.as_str();
                }
            }
        }
    }
    if eff != "en" {
        if let Some(en_table) = map.get("en") {
            if let Some(val) = en_table.get(key) {
                if !val.is_empty() {
                    return val.as_str();
                }
            }
        }
    }
    key
}

/// Format a translated template containing `{0}`, `{1}`, `{2}`, `{3}`, `{4}` placeholders.
pub fn tr_fmt(lang: &str, key: &str, args: &[&str]) -> String {
    let mut out = tr_key(lang, key).to_string();
    for (idx, arg) in args.iter().enumerate() {
        let token = format!("{{{idx}}}");
        out = out.replace(&token, arg);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_i18n_en_es_parity_and_fallbacks() {
        let map = locale_map();
        let en = map.get("en").expect("en locale loaded");
        let es = map.get("es").expect("es locale loaded");
        assert!(en.len() > 300);
        for k in en.keys() {
            let v = es.get(k).unwrap_or_else(|| panic!("Missing Spanish key: {k}"));
            assert!(!v.trim().is_empty(), "Empty Spanish translation for {k}");
        }
        assert_eq!(tr_key("es", "nav.settings"), "Configuración");
        assert_eq!(tr_key("en", "nav.settings"), "Settings");
        assert_eq!(tr_key("es-MX", "nav.applications"), "Aplicaciones");
        // Verify German upstream .resx loaded as well
        assert_ne!(tr_key("de", "nav.settings"), "Settings");
    }
}
