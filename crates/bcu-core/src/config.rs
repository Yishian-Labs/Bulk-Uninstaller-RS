//! Phase 5 configuration persistence, portable mode detection, theme preference,
//! and original BCUninstaller 23-language selector.

use crate::lists::SortColumn;
use crate::model::{ConfidenceLevel, DiscoveryConfig};
use crate::uninstaller::RestorePointsMode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UiLang {
    #[default]
    En,
    Es,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::System => "theme.system",
            Self::Light => "theme.light",
            Self::Dark => "theme.dark",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self, lang: UiLang) -> &'static str {
        match (self, lang) {
            (Self::System, UiLang::Es) => "Sistema (predeterminado)",
            (Self::System, _) => "System (default)",
            (Self::Light, UiLang::Es) => "Claro (colores BCU clásicos)",
            (Self::Light, _) => "Light (classic BCU colors)",
            (Self::Dark, UiLang::Es) => "Oscuro (Mica acentuado)",
            (Self::Dark, _) => "Dark (Mica accents)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DoubleClickAction {
    #[default]
    OpenProperties,
    Uninstall,
    QuietUninstall,
    Modify,
    Nothing,
}

impl DoubleClickAction {
    pub const ALL: [Self; 5] = [
        Self::OpenProperties,
        Self::Uninstall,
        Self::QuietUninstall,
        Self::Modify,
        Self::Nothing,
    ];

    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::OpenProperties => "dclick.properties",
            Self::Uninstall => "dclick.uninstall",
            Self::QuietUninstall => "toolbar.quiet",
            Self::Modify => "toolbar.modify",
            Self::Nothing => "dclick.do_nothing",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self, lang: UiLang) -> &'static str {
        match (self, lang) {
            (Self::OpenProperties, UiLang::Es) => "Abrir propiedades",
            (Self::OpenProperties, _) => "Open properties",
            (Self::Uninstall, UiLang::Es) => "Desinstalar",
            (Self::Uninstall, _) => "Uninstall",
            (Self::QuietUninstall, UiLang::Es) => "Desinstalar silenciosamente",
            (Self::QuietUninstall, _) => "Uninstall quietly",
            (Self::Modify, UiLang::Es) => "Modificar",
            (Self::Modify, _) => "Modify",
            (Self::Nothing, UiLang::Es) => "No hacer nada",
            (Self::Nothing, _) => "Do nothing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum YesNoAsk {
    #[default]
    Ask,
    Yes,
    No,
}

impl YesNoAsk {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Yes, Self::No];

    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Ask => "common.ask",
            Self::Yes => "common.yes",
            Self::No => "common.no",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self, lang: UiLang) -> &'static str {
        match (self, lang) {
            (Self::Ask, UiLang::Es) => "Preguntar",
            (Self::Ask, _) => "Ask",
            (Self::Yes, UiLang::Es) => "Sí / Automático",
            (Self::Yes, _) => "Yes / Always",
            (Self::No, UiLang::Es) => "Nunca",
            (Self::No, _) => "Never",
        }
    }
}

/// System + all 23 cultures present in upstream `BCUninstaller/Properties/Localisable.*.resx`.
pub const BCU_LANGUAGES: &[(&str, &str)] = &[
    ("", "System (Default)"),
    ("en", "English"),
    ("es", "Español"),
    ("ar", "العربية (Arabic)"),
    ("cs", "Čeština (Czech)"),
    ("de", "Deutsch (German)"),
    ("el", "Ελληνικά (Greek)"),
    ("fr", "Français (French)"),
    ("hu", "Magyar (Hungarian)"),
    ("it", "Italiano (Italian)"),
    ("ja", "日本語 (Japanese)"),
    ("ko", "한국어 (Korean)"),
    ("nl", "Nederlands (Dutch)"),
    ("pl", "Polski (Polish)"),
    ("pt", "Português (Portuguese)"),
    ("pt-BR", "Português (Brasil)"),
    ("ru", "Русский (Russian)"),
    ("sl", "Slovenščina (Slovenian)"),
    ("sv", "Svenska (Swedish)"),
    ("tr", "Türkçe (Turkish)"),
    ("uk", "Українська (Ukrainian)"),
    ("vi", "Tiếng Việt (Vietnamese)"),
    ("zh-Hans", "中文(简体) (Chinese Simplified)"),
    ("zh-Hant", "中文(繁體) (Chinese Traditional)"),
];

pub fn resolve_system_ui_lang() -> UiLang {
    let lcid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    let primary = lcid & 0x03FF;
    if primary == 0x0A {
        // LANG_SPANISH
        UiLang::Es
    } else {
        UiLang::En
    }
}

pub fn resolve_effective_ui_lang(code: &str) -> UiLang {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        resolve_system_ui_lang()
    } else if trimmed.to_ascii_lowercase().starts_with("es") {
        UiLang::Es
    } else {
        UiLang::En
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // 1. General & Filtering
    /// Empty string `""` = System default, otherwise BCU culture code (`"en"`, `"es"`, `"de"`, etc.).
    #[serde(alias = "language")]
    pub language_code: String,
    pub confirm_before_uninstall: bool,
    pub ask_remove_loud_items: bool,
    pub auto_load_default_list: bool,
    pub first_start_completed: bool,
    pub single_instance: bool,
    pub show_tweaks: bool,

    // 2. Interface / Appearance
    pub theme: ThemePreference,
    pub colorblind: bool,
    pub dpi_aware: bool,
    pub feedback_nag_never_show: bool,
    pub send_statistics: bool,
    pub window_placement: Option<SavedWindowPlacement>,
    pub use_checkboxes: bool,
    pub use_groups: bool,
    pub double_click_action: DoubleClickAction,
    pub show_legend: bool,
    pub show_toolbar: bool,
    pub show_treemap: bool,
    pub show_sidebar: bool,
    pub show_statusbar: bool,
    pub treemap_log_scale: bool,
    pub highlight_special: bool,
    pub show_protected_startups: bool,
    pub separate_manager_tabs: bool,

    // 3. Verification & Detection
    pub discovery: DiscoveryConfig,
    pub test_invalid: bool,
    pub cache_app_info: bool,

    // 4. Uninstallation
    pub prefer_quiet: bool,
    pub uninstall_concurrency: bool,
    pub max_concurrent_uninstalls: usize,
    pub one_loud_limit: bool,
    pub disable_protection: bool,
    pub disable_manual_collision_protection: bool,
    pub intelligent_uninstaller_sorting: bool,
    pub quiet_retry_failed_once: bool,
    pub quiet_auto_kill_stuck: bool,
    pub use_quiet_daemon: bool,
    pub prevent_shutdown: bool,
    pub simulate_uninstall: bool,
    pub restore_points_mode: RestorePointsMode,
    pub sleep_when_finished: bool,

    // UI list/filter persistence
    pub hide_microsoft: bool,
    pub display_orphans: bool,
    pub show_system_components: bool,
    pub show_protected_apps: bool,
    pub show_store_apps: bool,
    pub sort_column: SortColumn,
    pub sort_ascending: bool,

    // 5. External Pre/Post Commands
    pub external_enable: bool,
    pub external_pre_commands: String,
    pub external_post_commands: String,

    // 6. Junk & Backups
    pub auto_scan_junk_after_uninstall: bool,
    pub remove_junk_mode: YesNoAsk,
    pub show_all_bad_junk: bool,
    pub junk_min_confidence: ConfidenceLevel,
    pub junk_move_to_trash: bool,
    pub backup_leftovers_mode: YesNoAsk,
    pub backup_dir: Option<PathBuf>,
    pub create_reg_backups: bool,

    // 7. Advanced & Privacy
    pub advanced_mode: bool,
    pub local_ratings_enabled: bool,
    pub app_ratings: std::collections::HashMap<String, u8>,
    pub check_for_updates: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language_code: String::new(),
            confirm_before_uninstall: true,
            ask_remove_loud_items: true,
            auto_load_default_list: true,
            first_start_completed: false,
            single_instance: true,
            show_tweaks: true,
            theme: ThemePreference::System,
            colorblind: false,
            dpi_aware: true,
            feedback_nag_never_show: false,
            send_statistics: false,
            window_placement: None,
            use_checkboxes: false,
            use_groups: true,
            double_click_action: DoubleClickAction::OpenProperties,
            show_legend: true,
            show_toolbar: true,
            show_treemap: true,
            show_sidebar: true,
            show_statusbar: true,
            treemap_log_scale: true,
            highlight_special: true,
            show_protected_startups: false,
            separate_manager_tabs: true,
            discovery: DiscoveryConfig::default(),
            test_invalid: true,
            cache_app_info: true,
            prefer_quiet: false,
            uninstall_concurrency: true,
            max_concurrent_uninstalls: 2,
            one_loud_limit: true,
            disable_protection: false,
            disable_manual_collision_protection: false,
            intelligent_uninstaller_sorting: true,
            quiet_retry_failed_once: true,
            quiet_auto_kill_stuck: true,
            use_quiet_daemon: false,
            prevent_shutdown: true,
            simulate_uninstall: false,
            restore_points_mode: RestorePointsMode::Ask,
            sleep_when_finished: false,
            hide_microsoft: false,
            display_orphans: true,
            show_system_components: false,
            show_protected_apps: false,
            show_store_apps: true,
            sort_column: SortColumn::Name,
            sort_ascending: true,
            external_enable: false,
            external_pre_commands: String::new(),
            external_post_commands: "../BleachBit/bleachbit_console.exe --clean system.tmp system.logs system.memory_dump system.muicache system.prefetch system.recycle_bin".to_string(),
            auto_scan_junk_after_uninstall: true,
            remove_junk_mode: YesNoAsk::Ask,
            show_all_bad_junk: false,
            junk_min_confidence: ConfidenceLevel::Good,
            junk_move_to_trash: true,
            backup_leftovers_mode: YesNoAsk::Ask,
            backup_dir: None,
            create_reg_backups: true,
            advanced_mode: false,
            local_ratings_enabled: false,
            app_ratings: std::collections::HashMap::new(),
            check_for_updates: false,
        }
    }
}

impl AppSettings {
    pub fn effective_lang(&self) -> UiLang {
        resolve_effective_ui_lang(&self.language_code)
    }

    pub fn effective_lang_code(&self) -> &'static str {
        crate::i18n::resolve_effective_language_code(&self.language_code)
    }

    pub fn default_bcul_path() -> PathBuf {
        if Self::is_portable_mode() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    return dir.join("Default.bcul");
                }
            }
        }
        Self::settings_path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("Default.bcul")
    }

    pub fn is_portable_mode() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let Some(dir) = exe.parent() else {
            return false;
        };
        dir.join("portable.txt").is_file() || dir.join("BulkUninstaller.settings.json").is_file()
    }

    pub fn settings_path() -> PathBuf {
        if Self::is_portable_mode() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    return dir.join("BulkUninstaller.settings.json");
                }
            }
        }
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        local.join("Bulk-Uninstaller-RS").join("settings.json")
    }

    pub fn load_or_default() -> (Self, bool) {
        let path = Self::settings_path();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> (Self, bool) {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                return (parsed, true);
            }
        }
        (Self::default(), false)
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::settings_path();
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating settings dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing settings: {e}"))?;
        std::fs::write(path, json).map_err(|e| format!("Failed writing settings: {e}"))
    }

    pub fn effective_backup_dir(&self) -> PathBuf {
        if let Some(p) = self.backup_dir.as_ref().filter(|p| !p.as_os_str().is_empty()) {
            return p.clone();
        }
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Documents")
            .join("BCUninstaller_Backups")
    }
}

/// Checks Windows registry `AppsUseLightTheme == 0` for initial system theme fallback.
pub fn system_prefers_dark_mode() -> bool {
    crate::win32::read_reg_values_map(
        crate::win32::RegHive::CurrentUser,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        crate::win32::RegView::Default,
    )
    .and_then(|m| m.get("appsuselighttheme").and_then(|(_, v)| v.as_u32()))
    .is_none_or(|val| val == 0)
}

/// Returns bilingual `(English, Spanish)` copy selected by `lang`.
pub const fn tr(lang: UiLang, en: &'static str, es: &'static str) -> &'static str {
    match lang {
        UiLang::En => en,
        UiLang::Es => es,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_roundtrip() {
        let tmp = std::env::temp_dir().join("bcu_rs_settings_test.json");
        let _ = std::fs::remove_file(&tmp);

        let mut cfg = AppSettings::default();
        cfg.language_code = "pt-BR".to_string();
        cfg.theme = ThemePreference::Light;
        cfg.colorblind = true;
        cfg.max_concurrent_uninstalls = 4;
        cfg.first_start_completed = true;
        cfg.disable_protection = true;
        cfg.use_quiet_daemon = true;
        cfg.sort_column = SortColumn::Size;
        cfg.sort_ascending = false;
        cfg.save_to(&tmp).expect("save settings");

        let (loaded, existed) = AppSettings::load_from(&tmp);
        assert!(existed);
        assert_eq!(loaded.language_code, "pt-BR");
        assert_eq!(loaded.theme, ThemePreference::Light);
        assert!(loaded.colorblind);
        assert_eq!(loaded.max_concurrent_uninstalls, 4);
        assert!(loaded.first_start_completed);
        assert!(loaded.disable_protection);
        assert!(loaded.use_quiet_daemon);
        assert_eq!(loaded.sort_column, SortColumn::Size);
        assert!(!loaded.sort_ascending);

        let _ = std::fs::remove_file(&tmp);
    }
}
