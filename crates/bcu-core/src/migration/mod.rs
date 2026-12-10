//! Reusable application migration module: discovery, WinGet matching,
//! manifest export/import, config backup/restore, and silent background installation.

pub mod config_backup;
pub mod discovery;
pub mod installer;
pub mod model;
pub mod winget;

pub use config_backup::{backup_app_configs, detect_config_locations, restore_app_configs};
pub use discovery::{scan_installed_apps, scan_installed_apps_with_bcu};
pub use installer::{
    export_migration_bundle, export_migration_bundle_with_progress, load_manifest,
    resolve_target_install_path, run_silent_restore,
};
pub use model::{
    AppSource, ConfigLocation, InstallMethod, InstalledApp, ManifestAppEntry, MigrationManifest,
    RestoreStage,
};
pub use winget::{install_winget_silent, is_winget_available};
