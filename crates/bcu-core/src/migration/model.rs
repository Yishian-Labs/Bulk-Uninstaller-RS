//! Core data models for application migration and restore bundles.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How an application was discovered on the source PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppSource {
    Registry,
    WinGet,
    Store,
    Scoop,
    Chocolatey,
    Unknown,
}

impl AppSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Registry => "Registry",
            Self::WinGet => "WinGet",
            Self::Store => "Store",
            Self::Scoop => "Scoop",
            Self::Chocolatey => "Chocolatey",
            Self::Unknown => "Unknown",
        }
    }
}

/// Strategy used to silently install an app on the target PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallMethod {
    /// Install latest version via `winget install --id <id> --silent ...`
    WinGet { package_id: String },
    /// Install via custom local/UNC/URL installer with silent flags.
    CustomInstaller {
        installer_path: String,
        silent_args: Vec<String>,
    },
    /// No automatic installer mapped; user must install manually or assign a WinGet ID.
    Manual,
}

impl InstallMethod {
    pub fn summary(&self) -> String {
        match self {
            Self::WinGet { package_id } => format!("winget: {package_id} (latest)"),
            Self::CustomInstaller { installer_path, .. } => format!("custom: {installer_path}"),
            Self::Manual => "Manual (no WinGet match)".to_string(),
        }
    }
}

/// Detected or configured application config location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigLocation {
    /// Human-readable label, e.g. "AppData Roaming" or "VS Code User Settings".
    pub label: String,
    /// Portable token path using `%APPDATA%`, `%LOCALAPPDATA%`, `%USERPROFILE%`, etc.
    pub portable_path: String,
    /// Relative folder name inside the exported `configs/` bundle.
    pub bundle_rel_path: String,
    /// Whether this config path is selected for backup/restore.
    pub enabled: bool,
}

/// An installed application discovered on the current PC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub display_name: String,
    pub publisher: String,
    pub version: String,
    pub source: AppSource,
    pub install_location: Option<PathBuf>,
    #[serde(default)]
    pub display_icon: Option<String>,
    #[serde(default)]
    pub uninstall_string: Option<String>,
    pub winget_id: Option<String>,
    pub install_method: InstallMethod,
    pub config_locations: Vec<ConfigLocation>,
    pub selected: bool,
}

/// Exportable migration manifest (`migration-manifest.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationManifest {
    pub schema_version: u32,
    pub exported_at_epoch_secs: u64,
    pub source_machine: String,
    pub respect_original_path_default: bool,
    /// Optional drive/prefix remapping, e.g. `D:\Apps` -> `E:\Apps`.
    pub path_remap_from: Option<String>,
    pub path_remap_to: Option<String>,
    pub apps: Vec<ManifestAppEntry>,
}

impl MigrationManifest {
    pub const CURRENT_SCHEMA: u32 = 1;
}

/// Single app entry inside `MigrationManifest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestAppEntry {
    pub id: String,
    pub display_name: String,
    pub publisher: String,
    /// Informational only — restore always fetches the latest version unless pinned.
    pub source_version: String,
    pub always_latest: bool,
    pub install_method: InstallMethod,
    pub original_install_path: Option<String>,
    pub custom_install_path: Option<String>,
    pub respect_original_path: bool,
    pub include_configs: bool,
    pub config_locations: Vec<ConfigLocation>,
    pub selected: bool,
}

/// Live status for a single app during background restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreStage {
    Pending,
    Installing,
    RestoringConfig,
    Done,
    Skipped,
    Failed(String),
}

impl RestoreStage {
    pub fn label(&self) -> String {
        match self {
            Self::Pending => "Pending".to_string(),
            Self::Installing => "Installing (silent)...".to_string(),
            Self::RestoringConfig => "Restoring config...".to_string(),
            Self::Done => "Installed".to_string(),
            Self::Skipped => "Skipped".to_string(),
            Self::Failed(err) => format!("Failed: {err}"),
        }
    }
}
