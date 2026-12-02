//! Phase 5 configuration persistence, portable mode detection, and bilingual i18n helpers.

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

impl UiLang {
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Es => "Español",
        }
    }

    pub fn from_system_locale() -> Self {
        let lang_hint = std::env::var("LANG")
            .or_else(|_| std::env::var("LC_ALL"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if lang_hint.starts_with("es") {
            Self::Es
        } else {
            Self::En
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    // 1. General
    pub language: UiLang,
    pub confirm_before_uninstall: bool,
    pub first_start_completed: bool,
    pub single_instance: bool,

    // 2. Detection & Scanning
    pub discovery: DiscoveryConfig,

    // 3. Appearance & List
    pub colorblind: bool,
    pub use_checkboxes: bool,
    pub show_legend: bool,
    pub show_toolbar: bool,
    pub show_treemap: bool,
    pub show_sidebar: bool,
    pub show_statusbar: bool,
    pub treemap_log_scale: bool,
    pub highlight_special: bool,
    pub show_protected_startups: bool,

    // 4. Verification & Metadata
    pub test_invalid: bool,

    // 5. Uninstallation
    pub prefer_quiet: bool,
    pub max_concurrent_uninstalls: usize,
    pub one_loud_limit: bool,
    pub restore_points_mode: RestorePointsMode,
    pub sleep_when_finished: bool,

    // 6. Junk & Backups
    pub auto_scan_junk_after_uninstall: bool,
    pub junk_min_confidence: ConfidenceLevel,
    pub junk_move_to_trash: bool,
    pub backup_dir: Option<PathBuf>,
    pub create_reg_backups: bool,

    // 7. Advanced & Privacy
    pub advanced_mode: bool,
    pub local_ratings_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: UiLang::from_system_locale(),
            confirm_before_uninstall: true,
            first_start_completed: false,
            single_instance: true,
            discovery: DiscoveryConfig::default(),
            colorblind: false,
            use_checkboxes: false,
            show_legend: true,
            show_toolbar: true,
            show_treemap: true,
            show_sidebar: true,
            show_statusbar: true,
            treemap_log_scale: true,
            highlight_special: true,
            show_protected_startups: false,
            test_invalid: true,
            prefer_quiet: false,
            max_concurrent_uninstalls: 1,
            one_loud_limit: true,
            restore_points_mode: RestorePointsMode::Ask,
            sleep_when_finished: false,
            auto_scan_junk_after_uninstall: true,
            junk_min_confidence: ConfidenceLevel::Good,
            junk_move_to_trash: true,
            backup_dir: None,
            create_reg_backups: true,
            advanced_mode: false,
            local_ratings_enabled: true,
        }
    }
}

impl AppSettings {
    /// Checks if portable mode markers (`portable.txt` or `BulkUninstaller.settings.json`)
    /// sit next to the executable.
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
        cfg.language = UiLang::Es;
        cfg.colorblind = true;
        cfg.max_concurrent_uninstalls = 4;
        cfg.first_start_completed = true;
        cfg.save_to(&tmp).expect("save settings");

        let (loaded, existed) = AppSettings::load_from(&tmp);
        assert!(existed);
        assert_eq!(loaded.language, UiLang::Es);
        assert!(loaded.colorblind);
        assert_eq!(loaded.max_concurrent_uninstalls, 4);
        assert!(loaded.first_start_completed);

        let _ = std::fs::remove_file(&tmp);
    }
}
