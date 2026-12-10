//! Core discovery, metadata, uninstaller orchestration, junk detection, startup management,
//! and treemap layout engine for Bulk-Uninstaller-RS.

pub mod cache;
pub mod config;
pub mod discovery;
pub mod i18n;
pub mod junk;
pub mod lists;
pub mod metadata;
pub mod migration;
pub mod model;
pub mod startup;
pub mod treemap;
pub mod uninstaller;
pub mod win32;

pub use cache::{AppInfoCache, CertificateCache};
pub use config::{
    system_prefers_dark_mode, tr, AppSettings, DoubleClickAction, SavedWindowPlacement,
    ThemePreference, UiLang, YesNoAsk, BCU_LANGUAGES,
};
pub use discovery::{
    discover_installed_apps, discover_installed_apps_progressive,
    discover_installed_apps_with_startups,
};
pub use i18n::{resolve_effective_language_code, resolve_system_language_code, tr_fmt, tr_key};
pub use lists::{
    export_apps_xml, export_batch_script, export_store_ps1, format_clipboard_template,
    sort_app_indices, sort_app_indices_with_groups, AppField, AppGroupKey, BasicFilterState,
    ComparisonMethod, Filter, FilterCondition, FilterPreset, RowCategoryColor, SortColumn,
    UninstallList,
};
pub use model::{
    format_kb, AppEntry, CertificateInfo, CertificateStatus, ConfidenceLevel, DiscoveryConfig,
    DiscoverySource, IntegrityStatus, MachineType, UninstallerType,
};
pub use treemap::{compute_squarified_layout, TreemapInput, TreemapRect};
