//! Phase 3 uninstallation settings and task configuration matching BCUninstaller.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RestorePointsMode {
    #[default]
    Ask,
    Always,
    Never,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallationSettings {
    pub prefer_quiet: bool,
    pub auto_kill_stuck_quiet: bool,
    pub retry_failed_once: bool,
    pub quiet_automatization: bool,
    pub quiet_automatization_kill_stuck: bool,
    pub use_quiet_daemon: bool,
    pub concurrency_enabled: bool,
    pub max_concurrent: usize,
    pub one_loud_limit: bool,
    pub intelligent_sorting: bool,
    pub disable_protection: bool,
    pub simulate: bool,
    pub prevent_shutdown: bool,
    pub restore_points_mode: RestorePointsMode,
    pub pre_commands: Vec<String>,
    pub post_commands: Vec<String>,
    pub automatizer_exe: Option<PathBuf>,
}

impl Default for UninstallationSettings {
    fn default() -> Self {
        Self {
            prefer_quiet: false,
            auto_kill_stuck_quiet: true,
            retry_failed_once: true,
            quiet_automatization: true,
            quiet_automatization_kill_stuck: true,
            use_quiet_daemon: false,
            concurrency_enabled: true,
            max_concurrent: 4,
            one_loud_limit: true,
            intelligent_sorting: true,
            disable_protection: false,
            simulate: false,
            prevent_shutdown: true,
            restore_points_mode: RestorePointsMode::Ask,
            pre_commands: Vec::new(),
            post_commands: Vec::new(),
            automatizer_exe: discover_automatizer_exe(),
        }
    }
}

pub fn discover_automatizer_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join("bcu-automatizer.exe");
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}
