//! Phase 3 bulk uninstallation queue, intelligent sorter, collision detector,
//! Job Object + Toolhelp32 process monitor, stall detector, and command runners.

use crate::metadata::extract_command_executable;
use crate::model::{AppEntry, UninstallerType};
use crate::uninstaller::config::{RestorePointsMode, UninstallationSettings};
use crate::uninstaller::restore::{RestorePointGuard, ShutdownPreventer};
use crate::uninstaller::simple_delete::{is_safe_delete_root, simple_delete_directory};
use crate::win32::from_wide_nul;
use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessIoCounters, GetProcessTimes, OpenProcess, WaitForSingleObject,
    IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
};

const SYNCHRONIZE: u32 = 0x0010_0000;

fn extract_msi_guid(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let rest = &raw[start..];
    let end = rest.find('}')?;
    let cand = &rest[..=end];
    if cand.len() == 38 && cand.chars().filter(|&c| c == '-').count() == 4 {
        Some(cand.to_ascii_uppercase())
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UninstallStatus {
    Waiting,
    Uninstalling,
    Completed,
    Failed,
    Skipped,
    Protected,
    Paused,
}

impl UninstallStatus {
    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Waiting => "prog.status.waiting",
            Self::Uninstalling => "prog.status.uninstalling",
            Self::Completed => "prog.status.completed",
            Self::Failed => "prog.status.failed",
            Self::Skipped => "prog.status.skipped",
            Self::Protected => "prog.status.protected",
            Self::Paused => "prog.status.paused",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Uninstalling => "Uninstalling...",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
            Self::Protected => "Protected",
            Self::Paused => "Paused",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Skipped | Self::Protected
        )
    }
}

#[derive(Debug, Clone)]
pub struct BulkUninstallEntry {
    pub app: AppEntry,
    pub is_quiet: bool,
    pub force_delete_only: bool,
    pub status: UninstallStatus,
    pub error_message: Option<String>,
    pub can_retry: bool,
    pub skip_waiting: bool,
    pub uninstall_possible: bool,
    pub quiet_possible: bool,
}

impl BulkUninstallEntry {
    pub fn from_app(app: AppEntry, prefer_quiet: bool, automatizer_available: bool) -> Self {
        let quiet_possible = is_quiet_capable(&app, automatizer_available);
        let uninstall_possible = app.uninstall_possible()
            || quiet_possible
            || app.uninstaller_kind == UninstallerType::SimpleDelete;
        let is_quiet = prefer_quiet && quiet_possible;
        let status = if !uninstall_possible {
            UninstallStatus::Failed
        } else {
            UninstallStatus::Waiting
        };
        let error_message = if !uninstall_possible {
            Some("No uninstaller command or target path available".to_string())
        } else {
            None
        };
        Self {
            app,
            is_quiet,
            force_delete_only: false,
            status,
            error_message,
            can_retry: false,
            skip_waiting: false,
            uninstall_possible,
            quiet_possible,
        }
    }

    pub fn view(&self) -> BulkUninstallEntryView {
        BulkUninstallEntryView {
            id: self.app.id.clone(),
            display_name: self.app.display_name.clone(),
            publisher: self.app.publisher.clone(),
            kind_label: if self.force_delete_only {
                "Force Delete".to_string()
            } else {
                self.app.uninstaller_kind.display_name().to_string()
            },
            is_quiet: self.is_quiet,
            quiet_possible: self.quiet_possible,
            is_protected: self.app.is_protected,
            uninstall_possible: self.uninstall_possible,
            status: self.status,
            error_message: self.error_message.clone(),
            estimated_size_kb: self.app.estimated_size_kb,
            install_location: self.app.install_location.clone(),
            uninstaller_location: self.app.uninstaller_location.clone(),
            registry_path: self.app.registry_path.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BulkUninstallEntryView {
    pub id: String,
    pub display_name: String,
    pub publisher: String,
    pub kind_label: String,
    pub is_quiet: bool,
    pub quiet_possible: bool,
    pub is_protected: bool,
    pub uninstall_possible: bool,
    pub status: UninstallStatus,
    pub error_message: Option<String>,
    pub estimated_size_kb: u64,
    pub install_location: Option<PathBuf>,
    pub uninstaller_location: Option<PathBuf>,
    pub registry_path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UninstallProgressSnapshot {
    pub entries: Vec<BulkUninstallEntryView>,
    pub paused: bool,
    pub aborted: bool,
    pub finished: bool,
    pub can_walk_away: bool,
    pub total_count: usize,
    pub done_count: usize,
    pub completed_count: usize,
    pub failed_count: usize,
    pub failed_silent_count: usize,
    pub skipped_count: usize,
    pub status_line: String,
    pub restore_point_status: Option<String>,
}

pub struct TaskControl {
    pub paused: AtomicBool,
    pub aborted: AtomicBool,
    skip_ids: Mutex<HashSet<String>>,
    terminate_ids: Mutex<HashSet<String>>,
    force_run_ids: Mutex<HashSet<String>>,
    force_finish_ids: Mutex<HashSet<String>>,
    live_settings: Mutex<UninstallationSettings>,
    snapshot: Mutex<UninstallProgressSnapshot>,
}

impl TaskControl {
    pub fn new(initial_entries: &[BulkUninstallEntry]) -> Arc<Self> {
        let views: Vec<BulkUninstallEntryView> =
            initial_entries.iter().map(BulkUninstallEntry::view).collect();
        let total_count = views.len();
        let can_walk_away = compute_can_walk_away(&views);
        Arc::new(Self {
            paused: AtomicBool::new(false),
            aborted: AtomicBool::new(false),
            skip_ids: Mutex::new(HashSet::new()),
            terminate_ids: Mutex::new(HashSet::new()),
            force_run_ids: Mutex::new(HashSet::new()),
            force_finish_ids: Mutex::new(HashSet::new()),
            live_settings: Mutex::new(UninstallationSettings::default()),
            snapshot: Mutex::new(UninstallProgressSnapshot {
                entries: views,
                can_walk_away,
                total_count,
                status_line: "Initializing uninstallation queue...".to_string(),
                ..Default::default()
            }),
        })
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    pub fn abort(&self) {
        self.aborted.store(true, Ordering::Release);
    }

    pub fn request_skip(&self, app_id: &str) {
        if let Ok(mut guard) = self.skip_ids.lock() {
            guard.insert(app_id.to_string());
        }
    }

    pub fn request_terminate(&self, app_id: &str) {
        if let Ok(mut guard) = self.terminate_ids.lock() {
            guard.insert(app_id.to_string());
        }
    }

    pub fn request_force_run(&self, app_id: &str) {
        if let Ok(mut guard) = self.force_run_ids.lock() {
            guard.insert(app_id.to_string());
        }
    }

    pub fn request_force_finish(&self, app_id: &str) {
        if let Ok(mut guard) = self.force_finish_ids.lock() {
            guard.insert(app_id.to_string());
        }
    }

    pub fn update_live_settings(&self, settings: UninstallationSettings) {
        if let Ok(mut guard) = self.live_settings.lock() {
            *guard = settings;
        }
    }

    pub fn live_settings(&self) -> UninstallationSettings {
        self.live_settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn take_skip(&self, app_id: &str) -> bool {
        self.skip_ids
            .lock()
            .map(|mut g| g.remove(app_id))
            .unwrap_or(false)
    }

    fn take_terminate(&self, app_id: &str) -> bool {
        self.terminate_ids
            .lock()
            .map(|mut g| g.remove(app_id))
            .unwrap_or(false)
    }

    fn take_force_run(&self, app_id: &str) -> bool {
        self.force_run_ids
            .lock()
            .map(|mut g| g.remove(app_id))
            .unwrap_or(false)
    }

    fn take_force_finish(&self, app_id: &str) -> bool {
        self.force_finish_ids
            .lock()
            .map(|mut g| g.remove(app_id))
            .unwrap_or(false)
    }

    pub fn snapshot(&self) -> UninstallProgressSnapshot {
        self.snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn publish(
        &self,
        entries: &[BulkUninstallEntry],
        status_line: impl Into<String>,
        finished: bool,
        restore_point_status: Option<String>,
    ) {
        let views: Vec<BulkUninstallEntryView> = entries.iter().map(BulkUninstallEntry::view).collect();
        let total_count = views.len();
        let completed_count = views
            .iter()
            .filter(|v| v.status == UninstallStatus::Completed)
            .count();
        let failed_count = views
            .iter()
            .filter(|v| matches!(v.status, UninstallStatus::Failed | UninstallStatus::Protected))
            .count();
        let failed_silent_count = views
            .iter()
            .filter(|v| v.status == UninstallStatus::Failed && v.is_quiet)
            .count();
        let skipped_count = views
            .iter()
            .filter(|v| v.status == UninstallStatus::Skipped)
            .count();
        let done_count = completed_count + failed_count + skipped_count;
        let can_walk_away = !finished && compute_can_walk_away(&views);
        if let Ok(mut g) = self.snapshot.lock() {
            g.entries = views;
            g.paused = self.paused.load(Ordering::Acquire);
            g.aborted = self.aborted.load(Ordering::Acquire);
            g.finished = finished;
            g.can_walk_away = can_walk_away;
            g.total_count = total_count;
            g.done_count = done_count;
            g.completed_count = completed_count;
            g.failed_count = failed_count;
            g.failed_silent_count = failed_silent_count;
            g.skipped_count = skipped_count;
            g.status_line = status_line.into();
            if restore_point_status.is_some() {
                g.restore_point_status = restore_point_status;
            }
        }
    }
}

fn compute_can_walk_away(views: &[BulkUninstallEntryView]) -> bool {
    let mut any_pending = false;
    for v in views {
        if matches!(
            v.status,
            UninstallStatus::Waiting | UninstallStatus::Uninstalling | UninstallStatus::Paused
        ) {
            any_pending = true;
            if !v.is_quiet {
                return false;
            }
        }
    }
    any_pending
}

pub fn is_quiet_capable(app: &AppEntry, automatizer_available: bool) -> bool {
    if app
        .quiet_uninstall_string
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        return true;
    }
    match app.uninstaller_kind {
        UninstallerType::Msiexec => {
            app.bundle_provider_key.is_some()
                || app
                    .uninstall_string
                    .as_deref()
                    .and_then(extract_msi_guid)
                    .is_some()
        }
        UninstallerType::InnoSetup => app
            .uninstall_string
            .as_deref()
            .and_then(extract_command_executable)
            .is_some(),
        UninstallerType::Nsis => {
            automatizer_available
                && app
                    .uninstall_string
                    .as_deref()
                    .and_then(extract_command_executable)
                    .is_some()
        }
        UninstallerType::StoreApp
        | UninstallerType::Steam
        | UninstallerType::Chocolatey
        | UninstallerType::Scoop
        | UninstallerType::WinGet
        | UninstallerType::Oculus
        | UninstallerType::WindowsFeature
        | UninstallerType::WindowsUpdate
        | UninstallerType::SimpleDelete => true,
        UninstallerType::Unknown | UninstallerType::InstallShield | UninstallerType::SdbInst | UninstallerType::PowerShell => false,
    }
}

/// Finds non-selected discovered applications that share the same or nested `InstallLocation`
/// as any of the selected applications (`BeginUninstallTaskWizard` related apps step).
pub fn find_related_entries<'a>(
    selected_ids: &HashSet<String>,
    all_apps: &'a [AppEntry],
) -> Vec<&'a AppEntry> {
    let selected_locs: Vec<String> = all_apps
        .iter()
        .filter(|a| selected_ids.contains(&a.id))
        .filter_map(|a| a.install_location.as_ref())
        .map(|p| {
            p.to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase()
        })
        .filter(|s| s.len() > 3)
        .collect();

    if selected_locs.is_empty() {
        return Vec::new();
    }

    all_apps
        .iter()
        .filter(|cand| !selected_ids.contains(&cand.id))
        .filter(|cand| {
            let Some(loc) = cand.install_location.as_ref() else {
                return false;
            };
            let cs = loc
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase();
            if cs.len() <= 3 {
                return false;
            }
            selected_locs.iter().any(|sl| {
                cs == *sl
                    || cs.starts_with(&format!("{sl}\\"))
                    || sl.starts_with(&format!("{cs}\\"))
            })
        })
        .collect()
}

fn size_tier(size_kb: u64) -> u8 {
    if size_kb > 500 * 1024 {
        4
    } else if size_kb > 100 * 1024 {
        3
    } else if size_kb > 30 * 1024 {
        2
    } else if size_kb > 1024 {
        1
    } else {
        0
    }
}

/// Sorts uninstall queue entries using BCUninstaller's exact `SortIntelligently` precedence.
pub fn sort_intelligently(entries: &mut [BulkUninstallEntry]) {
    entries.sort_by(|a, b| {
        let a_simple =
            a.force_delete_only || a.app.uninstaller_kind == UninstallerType::SimpleDelete;
        let b_simple =
            b.force_delete_only || b.app.uninstaller_kind == UninstallerType::SimpleDelete;
        a_simple
            .cmp(&b_simple)
            // Loud (!is_quiet) before quiet (is_quiet)
            .then_with(|| a.is_quiet.cmp(&b.is_quiet))
            // Updates last
            .then_with(|| a.app.is_update.cmp(&b.app.is_update))
            // System components last
            .then_with(|| a.app.system_component.cmp(&b.app.system_component))
            // Protected last
            .then_with(|| a.app.is_protected.cmp(&b.app.is_protected))
            // Larger size tiers first
            .then_with(|| {
                size_tier(b.app.estimated_size_kb).cmp(&size_tier(a.app.estimated_size_kb))
            })
            // Msiexec first within same tier
            .then_with(|| {
                (b.app.uninstaller_kind == UninstallerType::Msiexec)
                    .cmp(&(a.app.uninstaller_kind == UninstallerType::Msiexec))
            })
            // Larger raw size first
            .then_with(|| b.app.estimated_size_kb.cmp(&a.app.estimated_size_kb))
            // Stable alphabetical tiebreak
            .then_with(|| {
                a.app
                    .display_name
                    .to_ascii_lowercase()
                    .cmp(&b.app.display_name.to_ascii_lowercase())
            })
    });
}

fn shares_global_type_lock(kind: UninstallerType) -> bool {
    matches!(
        kind,
        UninstallerType::Msiexec
            | UninstallerType::InstallShield
            | UninstallerType::SdbInst
            | UninstallerType::WindowsFeature
            | UninstallerType::WindowsUpdate
            | UninstallerType::Unknown
            | UninstallerType::Chocolatey
            | UninstallerType::PowerShell
            | UninstallerType::Oculus
            | UninstallerType::WinGet
            | UninstallerType::Scoop
    )
}

/// Checks BCU's installer-type collision matrix + `OneLoudLimit`.
pub fn check_type_collision(
    candidate_kind: UninstallerType,
    candidate_quiet: bool,
    running: &[(UninstallerType, bool)],
    one_loud_limit: bool,
) -> bool {
    if one_loud_limit && !candidate_quiet && running.iter().any(|&(_, q)| !q) {
        return true;
    }
    let cand_global = shares_global_type_lock(candidate_kind);
    for &(rk, _) in running {
        if cand_global && shares_global_type_lock(rk) {
            return true;
        }
        if !cand_global && rk == candidate_kind {
            return true;
        }
    }
    false
}

/// Checks BCU's publisher overlap, install-folder overlap, and external `msiexec.exe` guard.
pub fn check_advanced_collision(
    candidate: &AppEntry,
    running: &[&AppEntry],
    running_msiexec_procs: usize,
) -> bool {
    if candidate.uninstaller_kind == UninstallerType::Msiexec && running_msiexec_procs > 1 {
        return true;
    }
    let cand_pub = candidate.publisher_trimmed().to_ascii_lowercase();
    let cand_loc = candidate.install_location.as_ref().map(|p| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase()
    });
    for r in running {
        if !cand_pub.is_empty() && cand_pub == r.publisher_trimmed().to_ascii_lowercase() {
            return true;
        }
        if let (Some(cl), Some(rl_p)) = (&cand_loc, r.install_location.as_ref()) {
            let rl = rl_p
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase();
            if cl.len() > 3
                && rl.len() > 3
                && (cl == &rl || cl.starts_with(&format!("{rl}\\")) || rl.starts_with(&format!("{cl}\\")))
            {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone)]
pub enum ResolvedAction {
    Command {
        program: String,
        args: Vec<String>,
        use_cmd_shell: bool,
        raw_cmdline: Option<String>,
        working_dir: Option<PathBuf>,
        nsis_temp_copy: Option<(PathBuf, PathBuf)>,
    },
    StoreApp {
        package_full_name: String,
    },
    Steam {
        app_id: Option<String>,
        install_location: Option<PathBuf>,
        uninstall_url: Option<String>,
        is_quiet: bool,
    },
    SimpleDelete {
        install_location: PathBuf,
        additional_paths: Vec<PathBuf>,
    },
    Error(String),
}

pub fn build_uninstall_action(
    entry: &BulkUninstallEntry,
    settings: &UninstallationSettings,
) -> ResolvedAction {
    let app = &entry.app;
    if entry.force_delete_only || app.uninstaller_kind == UninstallerType::SimpleDelete {
        let Some(dir) = app.install_location.clone() else {
            return ResolvedAction::Error(
                "SimpleDelete requires a valid InstallLocation directory".to_string(),
            );
        };
        return ResolvedAction::SimpleDelete {
            install_location: dir,
            additional_paths: app.additional_junk_paths.clone(),
        };
    }

    match app.uninstaller_kind {
        UninstallerType::StoreApp => {
            let pkg = app
                .bundle_provider_key
                .clone()
                .or_else(|| app.registry_key_name.clone())
                .unwrap_or_default();
            if pkg.is_empty() {
                ResolvedAction::Error("Missing Store package FullName".to_string())
            } else {
                ResolvedAction::StoreApp {
                    package_full_name: pkg,
                }
            }
        }
        UninstallerType::Steam => {
            let app_id = app
                .registry_key_name
                .as_deref()
                .and_then(|s| s.strip_prefix("Steam App "))
                .map(str::to_string)
                .or_else(|| {
                    app.uninstall_string
                        .as_deref()
                        .and_then(|u| u.rsplit('/').next())
                        .map(str::to_string)
                });
            ResolvedAction::Steam {
                app_id,
                install_location: app.install_location.clone(),
                uninstall_url: app.uninstall_string.clone(),
                is_quiet: entry.is_quiet,
            }
        }
        UninstallerType::Msiexec => {
            if entry.is_quiet {
                if let Some(q) = app
                    .quiet_uninstall_string
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    return ResolvedAction::Command {
                        program: String::new(),
                        args: Vec::new(),
                        use_cmd_shell: true,
                        raw_cmdline: Some(q.to_string()),
                        working_dir: None,
                        nsis_temp_copy: None,
                    };
                }
            }
            let guid = app
                .bundle_provider_key
                .clone()
                .or_else(|| app.uninstall_string.as_deref().and_then(extract_msi_guid));
            if let Some(g) = guid {
                let mut args = vec![format!("/X{g}")];
                if entry.is_quiet {
                    args.push("/qb".to_string());
                    args.push("REBOOT=ReallySuppress".to_string());
                    args.push("/norestart".to_string());
                }
                ResolvedAction::Command {
                    program: "msiexec.exe".to_string(),
                    args,
                    use_cmd_shell: false,
                    raw_cmdline: None,
                    working_dir: None,
                    nsis_temp_copy: None,
                }
            } else if let Some(u) = app.uninstall_string.as_deref() {
                let adjusted = u.replace("/I{", "/X{").replace("/i{", "/X{");
                ResolvedAction::Command {
                    program: String::new(),
                    args: Vec::new(),
                    use_cmd_shell: true,
                    raw_cmdline: Some(if entry.is_quiet {
                        format!("{adjusted} /qb REBOOT=ReallySuppress /norestart")
                    } else {
                        adjusted
                    }),
                    working_dir: None,
                    nsis_temp_copy: None,
                }
            } else {
                ResolvedAction::Error("Missing MSI product code".to_string())
            }
        }
        UninstallerType::InnoSetup => {
            if entry.is_quiet {
                if let Some(q) = app
                    .quiet_uninstall_string
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    return ResolvedAction::Command {
                        program: String::new(),
                        args: Vec::new(),
                        use_cmd_shell: true,
                        raw_cmdline: Some(q.to_string()),
                        working_dir: None,
                        nsis_temp_copy: None,
                    };
                }
                if let Some((exe, _)) = app
                    .uninstall_string
                    .as_deref()
                    .and_then(extract_command_executable)
                {
                    return ResolvedAction::Command {
                        program: exe.to_string_lossy().to_string(),
                        args: vec![
                            "/VERYSILENT".to_string(),
                            "/SUPPRESSMSGBOXES".to_string(),
                            "/NORESTART".to_string(),
                        ],
                        use_cmd_shell: false,
                        raw_cmdline: None,
                        working_dir: app.uninstaller_location.clone(),
                        nsis_temp_copy: None,
                    };
                }
            }
            command_from_raw(app, entry.is_quiet)
        }
        UninstallerType::Nsis => {
            if entry.is_quiet {
                if let Some(q) = app
                    .quiet_uninstall_string
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    return ResolvedAction::Command {
                        program: String::new(),
                        args: Vec::new(),
                        use_cmd_shell: true,
                        raw_cmdline: Some(q.to_string()),
                        working_dir: None,
                        nsis_temp_copy: None,
                    };
                }
                if settings.quiet_automatization {
                    if let (Some(auto_exe), Some(unin_raw)) =
                        (settings.automatizer_exe.as_ref(), app.uninstall_string.as_deref())
                    {
                        let mut args = vec!["Nsis".to_string()];
                        if settings.quiet_automatization_kill_stuck {
                            args.push("/K".to_string());
                        }
                        args.push(unin_raw.to_string());
                        return ResolvedAction::Command {
                            program: auto_exe.to_string_lossy().to_string(),
                            args,
                            use_cmd_shell: false,
                            raw_cmdline: None,
                            working_dir: app.uninstaller_location.clone(),
                            nsis_temp_copy: None,
                        };
                    }
                }
            } else if let Some((exe, _)) = app
                .uninstall_string
                .as_deref()
                .and_then(extract_command_executable)
            {
                if exe.is_file() {
                    let temp_dir = std::env::temp_dir();
                    let safe_prefix: String = app
                        .display_name
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .take(8)
                        .collect();
                    let file_name = exe
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("uninstall.exe");
                    let copy_path = temp_dir.join(format!(
                        "{}_{}_{file_name}",
                        if safe_prefix.is_empty() {
                            "bcu"
                        } else {
                            &safe_prefix
                        },
                        std::process::id()
                    ));
                    let parent_dir = exe
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    return ResolvedAction::Command {
                        program: copy_path.to_string_lossy().to_string(),
                        args: vec![format!("_?={parent_dir}")],
                        use_cmd_shell: false,
                        raw_cmdline: None,
                        working_dir: exe.parent().map(Path::to_path_buf),
                        nsis_temp_copy: Some((exe, copy_path)),
                    };
                }
            }
            command_from_raw(app, entry.is_quiet)
        }
        UninstallerType::WinGet => {
            let pkg_id = app
                .bundle_provider_key
                .clone()
                .or_else(|| app.registry_key_name.clone())
                .unwrap_or_else(|| app.display_name.clone());
            let mut args = vec![
                "uninstall".to_string(),
                "--id".to_string(),
                pkg_id,
                "--exact".to_string(),
                "--accept-source-agreements".to_string(),
            ];
            if entry.is_quiet {
                args.push("--silent".to_string());
            }
            ResolvedAction::Command {
                program: "winget.exe".to_string(),
                args,
                use_cmd_shell: false,
                raw_cmdline: None,
                working_dir: None,
                nsis_temp_copy: None,
            }
        }
        UninstallerType::Chocolatey => {
            let pkg_id = app
                .registry_key_name
                .clone()
                .unwrap_or_else(|| app.display_name.clone());
            ResolvedAction::Command {
                program: "choco.exe".to_string(),
                args: vec!["uninstall".to_string(), pkg_id, "-y".to_string()],
                use_cmd_shell: false,
                raw_cmdline: None,
                working_dir: None,
                nsis_temp_copy: None,
            }
        }
        UninstallerType::Scoop => {
            let pkg_id = app
                .registry_key_name
                .clone()
                .unwrap_or_else(|| app.display_name.clone());
            ResolvedAction::Command {
                program: "scoop".to_string(),
                args: vec!["uninstall".to_string(), pkg_id.clone()],
                use_cmd_shell: true,
                raw_cmdline: Some(format!("scoop uninstall \"{pkg_id}\"")),
                working_dir: None,
                nsis_temp_copy: None,
            }
        }
        UninstallerType::WindowsFeature => {
            let feat = app
                .bundle_provider_key
                .clone()
                .or_else(|| app.registry_key_name.clone())
                .unwrap_or_else(|| app.display_name.clone());
            ResolvedAction::Command {
                program: "dism.exe".to_string(),
                args: vec![
                    "/Online".to_string(),
                    "/Disable-Feature".to_string(),
                    format!("/FeatureName:{feat}"),
                    "/NoRestart".to_string(),
                    "/Quiet".to_string(),
                ],
                use_cmd_shell: false,
                raw_cmdline: None,
                working_dir: None,
                nsis_temp_copy: None,
            }
        }
        UninstallerType::WindowsUpdate => {
            let kb = app
                .bundle_provider_key
                .clone()
                .unwrap_or_else(|| app.display_name.clone());
            ResolvedAction::Command {
                program: "wusa.exe".to_string(),
                args: vec![
                    "/uninstall".to_string(),
                    format!("/kb:{kb}"),
                    "/quiet".to_string(),
                    "/norestart".to_string(),
                ],
                use_cmd_shell: false,
                raw_cmdline: None,
                working_dir: None,
                nsis_temp_copy: None,
            }
        }
        _ => command_from_raw(app, entry.is_quiet),
    }
}

fn command_from_raw(app: &AppEntry, is_quiet: bool) -> ResolvedAction {
    if is_quiet {
        if let Some(q) = app
            .quiet_uninstall_string
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            return ResolvedAction::Command {
                program: String::new(),
                args: Vec::new(),
                use_cmd_shell: true,
                raw_cmdline: Some(q.to_string()),
                working_dir: app.uninstaller_location.clone(),
                nsis_temp_copy: None,
            };
        }
    }
    if let Some(u) = app
        .uninstall_string
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        ResolvedAction::Command {
            program: String::new(),
            args: Vec::new(),
            use_cmd_shell: true,
            raw_cmdline: Some(u.to_string()),
            working_dir: app.uninstaller_location.clone(),
            nsis_temp_copy: None,
        }
    } else if let Some(loc) = app.install_location.clone() {
        ResolvedAction::SimpleDelete {
            install_location: loc,
            additional_paths: app.additional_junk_paths.clone(),
        }
    } else {
        ResolvedAction::Error("No uninstall string or InstallLocation found".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitMapping {
    Completed,
    CompletedRebootRequired,
    Skipped,
    Failed(i32),
}

/// Maps process exit code to BCU's exact `UninstallStatus` rules.
pub fn map_exit_code(kind: UninstallerType, code: i32) -> ExitMapping {
    match code {
        0 => ExitMapping::Completed,
        1641 | 3010 => ExitMapping::CompletedRebootRequired,
        1602 if kind == UninstallerType::Msiexec => ExitMapping::Skipped,
        1 | 2 if kind == UninstallerType::Nsis => ExitMapping::Skipped,
        2 if kind == UninstallerType::InnoSetup => ExitMapping::Skipped,
        1627 if kind == UninstallerType::Nsis => ExitMapping::Completed,
        1 if kind == UninstallerType::SimpleDelete => ExitMapping::Skipped,
        -1073741510 => ExitMapping::Skipped, // 0xC000013A STATUS_CONTROL_C_EXIT
        other => ExitMapping::Failed(other),
    }
}

/// Splits a raw Windows command line into `(program, raw_tail_args)` when it invokes a direct
/// executable (preserving exact quotes/switches without `cmd.exe /C` escaping bugs).
fn split_direct_exe_cmdline(raw: &str) -> Option<(PathBuf, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains('|')
        || trimmed.contains('>')
    {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let exe = PathBuf::from(rest[..end].trim());
            let tail = rest[end + 1..].trim().to_string();
            if exe.is_file()
                && !exe
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"))
            {
                return Some((exe, tail));
            }
        }
        return None;
    }
    let lc = trimmed.to_ascii_lowercase();
    if let Some(pos) = lc.find(".exe") {
        let end = pos + 4;
        if end == lc.len() || lc.as_bytes()[end].is_ascii_whitespace() {
            let exe = PathBuf::from(trimmed[..end].trim());
            let tail = trimmed[end..].trim().to_string();
            if exe.is_file() {
                return Some((exe, tail));
            }
        }
    }
    None
}

fn build_raw_shell_or_direct_command(raw: &str) -> Command {
    if let Some((exe, tail)) = split_direct_exe_cmdline(raw) {
        let mut c = Command::new(exe);
        if !tail.is_empty() {
            c.raw_arg(tail);
        }
        c
    } else {
        // Use `/S /C "..."` with `raw_arg` so Rust does NOT backslash-escape inner quotes (`\"`).
        let mut c = Command::new("cmd.exe");
        c.raw_arg(format!("/S /C \"{raw}\""));
        c
    }
}

#[derive(Clone, Copy)]
struct ProcActivity {
    kernel_user_100ns: u64,
    io_bytes: u64,
}

fn snapshot_all_pids() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return out;
    }
    let mut pe: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    if unsafe { Process32FirstW(snap, &raw mut pe) } != 0 {
        loop {
            out.insert(
                pe.th32ProcessID,
                from_wide_nul(&pe.szExeFile).to_ascii_lowercase(),
            );
            if unsafe { Process32NextW(snap, &raw mut pe) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    out
}

fn read_proc_activity(pid: u32) -> Option<ProcActivity> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return None;
    }
    let mut c: FILETIME = unsafe { std::mem::zeroed() };
    let mut e: FILETIME = unsafe { std::mem::zeroed() };
    let mut k: FILETIME = unsafe { std::mem::zeroed() };
    let mut u: FILETIME = unsafe { std::mem::zeroed() };
    let times_ok = unsafe { GetProcessTimes(h, &raw mut c, &raw mut e, &raw mut k, &raw mut u) };
    let mut io: IO_COUNTERS = unsafe { std::mem::zeroed() };
    let io_ok = unsafe { GetProcessIoCounters(h, &raw mut io) };
    unsafe {
        CloseHandle(h);
    }
    if times_ok == 0 {
        return None;
    }
    let kt = ((k.dwHighDateTime as u64) << 32) | (k.dwLowDateTime as u64);
    let ut = ((u.dwHighDateTime as u64) << 32) | (u.dwLowDateTime as u64);
    let io_bytes = if io_ok != 0 {
        io.ReadTransferCount + io.WriteTransferCount + io.OtherTransferCount
    } else {
        0
    };
    Some(ProcActivity {
        kernel_user_100ns: kt + ut,
        io_bytes,
    })
}

fn is_ignored_spawn(exe_name_lower: &str) -> bool {
    matches!(
        exe_name_lower,
        "explorer.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "iexplore.exe"
            | "conhost.exe"
            | "dllhost.exe"
    )
}

/// Executes configured shell hook commands sequentially.
pub fn run_shell_commands(commands: &[String], simulate: bool) {
    run_shell_hooks(commands, simulate);
}

fn run_shell_hooks(commands: &[String], simulate: bool) {
    for raw in commands {
        let cmd = raw.trim();
        if cmd.is_empty() || simulate {
            continue;
        }
        let _ = build_raw_shell_or_direct_command(cmd)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn run_store_app_uninstall(package_full_name: &str, simulate: bool) -> Result<(), String> {
    if simulate {
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        use windows::core::HSTRING;
        use windows::Management::Deployment::PackageManager;
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Ok(pm) = PackageManager::new() {
            let full_h = HSTRING::from(package_full_name);
            if let Ok(op) = pm.RemovePackageAsync(&full_h) {
                for _ in 0..600 {
                    if let Ok(res) = op.GetResults() {
                        if res.IsRegistered().is_ok() || res.ErrorText().is_ok() {
                            let err = res.ErrorText().map(|s| s.to_string()).unwrap_or_default();
                            if err.is_empty() {
                                return Ok(());
                            }
                            return Err(err);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    let ps_cmd = format!(
        "Remove-AppxPackage -Package '{}'",
        package_full_name.replace('\'', "''")
    );
    let out = {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_cmd])
                .creation_flags(0x0800_0000)
                .output()
        }
        #[cfg(not(windows))]
        {
            Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_cmd])
                .output()
        }
    }
    .map_err(|e| format!("PowerShell Remove-AppxPackage failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn run_steam_uninstall(
    app_id: Option<&str>,
    install_location: Option<&Path>,
    uninstall_url: Option<&str>,
    is_quiet: bool,
    simulate: bool,
) -> Result<(), String> {
    if simulate {
        return Ok(());
    }
    if is_quiet {
        let snap = snapshot_all_pids();
        for (pid, exe) in snap {
            if exe == "steam.exe" {
                let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
                if !h.is_null() {
                    unsafe {
                        windows_sys::Win32::System::Threading::TerminateProcess(h, 1);
                        CloseHandle(h);
                    }
                }
            }
        }
        if let Some(dir) = install_location {
            if is_safe_delete_root(dir) {
                simple_delete_directory(dir, false)?;
            }
            if let Some(id) = app_id {
                if let Some(common_dir) = dir.parent() {
                    if let Some(steamapps) = common_dir.parent() {
                        let acf = steamapps.join(format!("appmanifest_{id}.acf"));
                        let _ = std::fs::remove_file(acf);
                        let dl = steamapps.join("downloading").join(id);
                        if dl.is_dir() {
                            let _ = simple_delete_directory(&dl, false);
                        }
                        let ws = steamapps.join("workshop").join("content").join(id);
                        if ws.is_dir() {
                            let _ = simple_delete_directory(&ws, false);
                        }
                    }
                }
            }
        }
        Ok(())
    } else if let Some(url) = uninstall_url {
        let mut child = Command::new("cmd.exe")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|e| format!("Failed launching Steam uninstall URL: {e}"))?;
        let _ = child.wait();
        Ok(())
    } else {
        Err("Missing Steam uninstall URL / path".to_string())
    }
}

fn execute_single_entry(
    entry: &mut BulkUninstallEntry,
    settings: &UninstallationSettings,
    control: &TaskControl,
    baseline_pids: &HashMap<u32, String>,
) {
    if entry.app.is_protected && !settings.disable_protection {
        entry.status = UninstallStatus::Protected;
        entry.error_message =
            Some("Protected application (enable Disable protection to uninstall)".to_string());
        return;
    }

    let action = build_uninstall_action(entry, settings);
    match action {
        ResolvedAction::Error(msg) => {
            entry.status = UninstallStatus::Failed;
            entry.error_message = Some(msg);
        }
        ResolvedAction::SimpleDelete {
            install_location,
            additional_paths,
        } => {
            if settings.simulate {
                std::thread::sleep(Duration::from_millis(350));
                entry.status = UninstallStatus::Completed;
                entry.error_message = Some(format!(
                    "[Simulated] Delete {}",
                    install_location.display()
                ));
                return;
            }
            match simple_delete_directory(&install_location, false) {
                Ok(_) => {
                    for extra in additional_paths {
                        if extra.exists() {
                            let _ = simple_delete_directory(&extra, false);
                        }
                    }
                    entry.status = UninstallStatus::Completed;
                }
                Err(err) => {
                    entry.status = UninstallStatus::Failed;
                    entry.error_message = Some(err);
                }
            }
        }
        ResolvedAction::StoreApp { package_full_name } => {
            match run_store_app_uninstall(&package_full_name, settings.simulate) {
                Ok(()) => entry.status = UninstallStatus::Completed,
                Err(e) => {
                    entry.status = UninstallStatus::Failed;
                    entry.error_message = Some(e);
                }
            }
        }
        ResolvedAction::Steam {
            app_id,
            install_location,
            uninstall_url,
            is_quiet,
        } => {
            match run_steam_uninstall(
                app_id.as_deref(),
                install_location.as_deref(),
                uninstall_url.as_deref(),
                is_quiet,
                settings.simulate,
            ) {
                Ok(()) => entry.status = UninstallStatus::Completed,
                Err(e) => {
                    entry.status = UninstallStatus::Failed;
                    entry.error_message = Some(e);
                }
            }
        }
        ResolvedAction::Command {
            program,
            args,
            use_cmd_shell,
            raw_cmdline,
            working_dir,
            nsis_temp_copy,
        } => {
            if settings.simulate {
                std::thread::sleep(Duration::from_millis(400));
                entry.status = UninstallStatus::Completed;
                let preview = raw_cmdline.unwrap_or_else(|| format!("{program} {}", args.join(" ")));
                entry.error_message = Some(format!("[Simulated] {preview}"));
                return;
            }

            if let Some((src, dst)) = &nsis_temp_copy {
                if let Err(err) = std::fs::copy(src, dst) {
                    entry.status = UninstallStatus::Failed;
                    entry.error_message = Some(format!(
                        "Failed preparing NSIS temp copy ({}): {err}",
                        dst.display()
                    ));
                    return;
                }
            }

            let mut cmd = if use_cmd_shell {
                let raw = raw_cmdline.unwrap_or_else(|| format!("{program} {}", args.join(" ")));
                build_raw_shell_or_direct_command(&raw)
            } else {
                let mut c = Command::new(&program);
                c.args(&args);
                c
            };
            if let Some(wd) = working_dir.as_ref().filter(|p| p.is_dir()) {
                cmd.current_dir(wd);
            }
            cmd.stdin(Stdio::null());

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    if let Some((_, dst)) = &nsis_temp_copy {
                        let _ = std::fs::remove_file(dst);
                    }
                    entry.status = UninstallStatus::Failed;
                    entry.error_message = Some(format!("Failed starting uninstaller: {e}"));
                    return;
                }
            };

            let root_pid = child.id();
            let job: HANDLE = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if !job.is_null() {
                let proc_h = unsafe {
                    OpenProcess(
                        PROCESS_SET_QUOTA | PROCESS_TERMINATE | SYNCHRONIZE,
                        0,
                        root_pid,
                    )
                };
                if !proc_h.is_null() {
                    unsafe {
                        AssignProcessToJobObject(job, proc_h);
                        CloseHandle(proc_h);
                    }
                }
            }

            let mut tracked_pids: Vec<u32> = vec![root_pid];
            let mut prev_activity: HashMap<u32, ProcActivity> = HashMap::new();
            let mut stall_ticks = 0u32;
            let mut last_sample = Instant::now();
            let mut aborted_or_skipped = false;
            let mut terminated_by_user = false;
            let mut force_finished = false;
            let mut timed_out_stuck = false;
            let mut root_exit: Option<i32> = None;

            loop {
                if control.aborted.load(Ordering::Acquire) || control.take_skip(&entry.app.id) {
                    aborted_or_skipped = true;
                    break;
                }
                if control.take_force_finish(&entry.app.id) {
                    force_finished = true;
                    break;
                }
                if control.take_terminate(&entry.app.id) {
                    if !job.is_null() {
                        unsafe {
                            TerminateJobObject(job, 1);
                        }
                    } else {
                        let _ = child.kill();
                    }
                    terminated_by_user = true;
                    break;
                }

                // Poll root child exit
                if root_exit.is_none() {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            root_exit = Some(status.code().unwrap_or(0));
                        }
                        Ok(None) => {}
                        Err(_) => {
                            root_exit = Some(0);
                        }
                    }
                }

                // Refresh Toolhelp32 PIDs that are alive & relevant if quiet automatization / tree wait
                let current_snap = snapshot_all_pids();
                let mut alive_tracked = Vec::new();
                for pid in &tracked_pids {
                    if current_snap.contains_key(pid) {
                        alive_tracked.push(*pid);
                    }
                }
                // Detect any newly spawned processes originating inside the app's InstallLocation or child uninstaller
                if let Some(dir) = entry.app.install_location.as_ref() {
                    let dir_lower = dir
                        .to_string_lossy()
                        .trim_end_matches(['\\', '/'])
                        .to_ascii_lowercase();
                    if dir_lower.len() > 3 {
                        for (pid, exe_name) in &current_snap {
                            if !baseline_pids.contains_key(pid)
                                && !alive_tracked.contains(pid)
                                && !is_ignored_spawn(exe_name)
                            {
                                if let Some(img) =
                                    crate::uninstaller::simple_delete::query_process_image_path(
                                        *pid,
                                    )
                                {
                                    if img
                                        .to_string_lossy()
                                        .to_ascii_lowercase()
                                        .starts_with(&dir_lower)
                                    {
                                        alive_tracked.push(*pid);
                                        if !job.is_null() {
                                            let h = unsafe {
                                                OpenProcess(
                                                    PROCESS_SET_QUOTA | PROCESS_TERMINATE,
                                                    0,
                                                    *pid,
                                                )
                                            };
                                            if !h.is_null() {
                                                unsafe {
                                                    AssignProcessToJobObject(job, h);
                                                    CloseHandle(h);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                tracked_pids = alive_tracked;

                if root_exit.is_some() && tracked_pids.is_empty() {
                    break;
                }

                if entry.is_quiet
                    && settings.auto_kill_stuck_quiet
                    && last_sample.elapsed() >= Duration::from_millis(1050)
                {
                    let elapsed_100ns = (last_sample.elapsed().as_nanos() / 100) as u64;
                    last_sample = Instant::now();
                    let mut all_idle = !tracked_pids.is_empty();
                    for &pid in &tracked_pids {
                        if let Some(cur) = read_proc_activity(pid) {
                            if let Some(prev) = prev_activity.insert(pid, cur) {
                                let d_cpu =
                                    cur.kernel_user_100ns.saturating_sub(prev.kernel_user_100ns);
                                let d_io = cur.io_bytes.saturating_sub(prev.io_bytes);
                                let cpu_pct = if elapsed_100ns > 0 {
                                    (d_cpu as f64 / elapsed_100ns as f64) * 100.0
                                } else {
                                    0.0
                                };
                                if cpu_pct > 1.0 || d_io > 10_240 {
                                    all_idle = false;
                                }
                            } else {
                                all_idle = false;
                            }
                        }
                    }
                    if all_idle {
                        stall_ticks += 1;
                        if stall_ticks >= 30 {
                            timed_out_stuck = true;
                            if !job.is_null() {
                                unsafe {
                                    TerminateJobObject(job, 1);
                                }
                            } else {
                                let _ = child.kill();
                            }
                            break;
                        }
                    } else {
                        stall_ticks = 0;
                    }
                }

                std::thread::sleep(Duration::from_millis(180));
            }

            if !job.is_null() {
                unsafe {
                    let h = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, root_pid);
                    if !h.is_null() {
                        WaitForSingleObject(h, 500);
                        let mut code_u32 = 0u32;
                        if root_exit.is_none() && GetExitCodeProcess(h, &raw mut code_u32) != 0 {
                            root_exit = Some(code_u32 as i32);
                        }
                        CloseHandle(h);
                    }
                    CloseHandle(job);
                }
            }
            if let Some((_, dst)) = &nsis_temp_copy {
                let _ = std::fs::remove_file(dst);
            }

            if timed_out_stuck {
                entry.status = UninstallStatus::Failed;
                entry.error_message =
                    Some("Quiet uninstaller timed out (idle CPU <= 1% & I/O <= 10 KB/s for ~30s)".to_string());
            } else if force_finished {
                entry.status = UninstallStatus::Completed;
                entry.error_message = None;
            } else if terminated_by_user {
                entry.status = UninstallStatus::Failed;
                entry.error_message = Some("Terminated by user".to_string());
            } else if aborted_or_skipped {
                entry.status = UninstallStatus::Skipped;
                entry.error_message = Some("Skipped or aborted by user".to_string());
            } else {
                let code = root_exit.unwrap_or(0);
                match map_exit_code(entry.app.uninstaller_kind, code) {
                    ExitMapping::Completed => {
                        entry.status = UninstallStatus::Completed;
                        entry.error_message = None;
                    }
                    ExitMapping::CompletedRebootRequired => {
                        entry.status = UninstallStatus::Completed;
                        entry.error_message = Some("Completed (system restart required)".to_string());
                    }
                    ExitMapping::Skipped => {
                        entry.status = UninstallStatus::Skipped;
                        entry.error_message = Some(format!("Cancelled in uninstaller (code {code})"));
                    }
                    ExitMapping::Failed(err_code) => {
                        entry.status = UninstallStatus::Failed;
                        entry.error_message =
                            Some(format!("Uninstaller exited with code {err_code}"));
                    }
                }
            }
        }
    }
}

fn count_running_msiexec() -> usize {
    snapshot_all_pids()
        .values()
        .filter(|name| name.as_str() == "msiexec.exe")
        .count()
}

/// Runs a full `BulkUninstallTask` sequentially or with BCU's concurrency + collision guards,
/// managing restore point and shell hooks internally (used by CLI & standalone runs).
pub fn run_bulk_uninstall_task(
    entries: Vec<BulkUninstallEntry>,
    settings: UninstallationSettings,
    control: Arc<TaskControl>,
) -> Vec<BulkUninstallEntry> {
    run_bulk_uninstall_task_managed(entries, settings, control, true)
}

/// Runs a `BulkUninstallTask` with optional external lifecycle management of System Restore
/// and pre/post shell hooks (used by the multi-window GUI flow).
pub fn run_bulk_uninstall_task_managed(
    mut entries: Vec<BulkUninstallEntry>,
    settings: UninstallationSettings,
    control: Arc<TaskControl>,
    manage_restore_and_hooks: bool,
) -> Vec<BulkUninstallEntry> {
    control.update_live_settings(settings.clone());
    if settings.intelligent_sorting {
        sort_intelligently(&mut entries);
    }
    control.publish(
        &entries,
        "Preparing uninstallation task...",
        false,
        None,
    );

    let _shutdown_guard = if manage_restore_and_hooks && settings.prevent_shutdown && !settings.simulate {
        Some(ShutdownPreventer::acquire(
            "Bulk-Uninstaller-RS is uninstalling applications",
        ))
    } else {
        None
    };

    let mut restore_guard: Option<RestorePointGuard> = None;
    let mut rp_status = None;
    if manage_restore_and_hooks && settings.restore_points_mode == RestorePointsMode::Always && !settings.simulate {
        match RestorePointGuard::begin("Bulk-Uninstaller-RS Batch Uninstall") {
            Ok(g) => {
                restore_guard = Some(g);
                rp_status = Some("System Restore point created".to_string());
            }
            Err(err) => {
                rp_status = Some(format!("Restore point unavailable: {err}"));
            }
        }
    }
    if manage_restore_and_hooks {
        control.publish(&entries, "Running pre-uninstall commands...", false, rp_status);
        run_shell_hooks(&settings.pre_commands, settings.simulate);
    } else {
        control.publish(&entries, "Uninstalling selected applications...", false, rp_status);
    }

    let baseline_pids = snapshot_all_pids();

    let state = Arc::new(Mutex::new(entries));
    let running_indices = Arc::new(Mutex::new(HashSet::<usize>::new()));
    let mut handles = Vec::new();

    loop {
        let cur_settings = control.live_settings();
        let max_conc = if cur_settings.concurrency_enabled {
            cur_settings.max_concurrent.clamp(1, 10)
        } else {
            1
        };

        if control.aborted.load(Ordering::Acquire) {
            let mut g = state.lock().unwrap();
            for item in g.iter_mut() {
                if item.status == UninstallStatus::Waiting {
                    item.status = UninstallStatus::Skipped;
                    item.error_message = Some("Aborted before start".to_string());
                }
            }
            control.publish(&g, "Aborted by user.", false, None);
            break;
        }

        if control.paused.load(Ordering::Acquire) {
            {
                let mut g = state.lock().unwrap();
                for item in g.iter_mut() {
                    if item.status == UninstallStatus::Waiting && control.take_skip(&item.app.id) {
                        item.status = UninstallStatus::Skipped;
                        item.error_message = Some("Skipped by user".to_string());
                    }
                }
                control.publish(&g, "Paused — waiting to resume...", false, None);
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }

        let launched_one = {
            let mut g = state.lock().unwrap();
            let mut changed_status = false;
            for item in g.iter_mut() {
                if item.status == UninstallStatus::Waiting && control.take_skip(&item.app.id) {
                    item.status = UninstallStatus::Skipped;
                    item.error_message = Some("Skipped by user".to_string());
                    changed_status = true;
                }
            }
            if changed_status {
                control.publish(&g, "Updated queue...", false, None);
            }

            let mut running = running_indices.lock().unwrap();
            let active_count = running.len();

            // Check explicit RunNow overrides first (bypasses concurrency/collision limits)
            let mut picked_idx = g
                .iter()
                .position(|e| e.status == UninstallStatus::Waiting && control.take_force_run(&e.app.id));

            if picked_idx.is_none() && active_count < max_conc {
                let running_meta: Vec<(UninstallerType, bool)> = running
                    .iter()
                    .map(|&idx| (g[idx].app.uninstaller_kind, g[idx].is_quiet))
                    .collect();
                let running_apps: Vec<&AppEntry> =
                    running.iter().map(|&idx| &g[idx].app).collect();
                let msi_procs = count_running_msiexec();

                for idx in 0..g.len() {
                    if g[idx].status != UninstallStatus::Waiting {
                        continue;
                    }
                    if !cur_settings.concurrency_enabled && active_count > 0 {
                        break;
                    }
                    if check_type_collision(
                        g[idx].app.uninstaller_kind,
                        g[idx].is_quiet,
                        &running_meta,
                        cur_settings.one_loud_limit,
                    ) {
                        continue;
                    }
                    if check_advanced_collision(&g[idx].app, &running_apps, msi_procs) {
                        continue;
                    }
                    picked_idx = Some(idx);
                    break;
                }

                // Fallback: if workers are completely idle (0 running) and something is still Waiting
                if picked_idx.is_none() && active_count == 0 {
                    picked_idx = g
                        .iter()
                        .position(|e| e.status == UninstallStatus::Waiting);
                }
            }

            if let Some(idx) = picked_idx {
                g[idx].status = UninstallStatus::Uninstalling;
                running.insert(idx);
                let mut entry_clone = g[idx].clone();
                let label = format!("Uninstalling {}...", entry_clone.app.display_name);
                control.publish(&g, label, false, None);

                let state_c = Arc::clone(&state);
                let running_c = Arc::clone(&running_indices);
                let control_c = Arc::clone(&control);
                let base_c = baseline_pids.clone();

                let h = std::thread::spawn(move || {
                    let s_now = control_c.live_settings();
                    execute_single_entry(&mut entry_clone, &s_now, &control_c, &base_c);
                    if entry_clone.status == UninstallStatus::Failed
                        && entry_clone.is_quiet
                        && s_now.retry_failed_once
                        && !entry_clone.can_retry
                        && !control_c.aborted.load(Ordering::Acquire)
                    {
                        entry_clone.can_retry = true;
                        entry_clone.status = UninstallStatus::Uninstalling;
                        execute_single_entry(&mut entry_clone, &s_now, &control_c, &base_c);
                    }
                    if let (Ok(mut st), Ok(mut rn)) = (state_c.lock(), running_c.lock()) {
                        st[idx] = entry_clone;
                        rn.remove(&idx);
                        control_c.publish(
                            &st,
                            format!("Updated: {}", st[idx].app.display_name),
                            false,
                            None,
                        );
                    }
                });
                handles.push(h);
                true
            } else {
                false
            }
        };

        let all_done = {
            let g = state.lock().unwrap();
            let running = running_indices.lock().unwrap();
            running.is_empty() && g.iter().all(|e| e.status != UninstallStatus::Waiting)
        };
        if all_done {
            break;
        }
        if !launched_one {
            std::thread::sleep(Duration::from_millis(160));
        }
    }

    for h in handles {
        let _ = h.join();
    }

    if manage_restore_and_hooks {
        run_shell_hooks(&settings.post_commands, settings.simulate);
        if let Some(guard) = restore_guard {
            if control.aborted.load(Ordering::Acquire) {
                let _ = guard.cancel();
            } else {
                let _ = guard.commit();
            }
        }
    }

    let final_entries = state.lock().unwrap().clone();
    let done_line = if control.aborted.load(Ordering::Acquire) {
        "Uninstallation aborted.".to_string()
    } else {
        let ok = final_entries
            .iter()
            .filter(|e| e.status == UninstallStatus::Completed)
            .count();
        let failed = final_entries
            .iter()
            .filter(|e| matches!(e.status, UninstallStatus::Failed | UninstallStatus::Protected))
            .count();
        let skipped = final_entries
            .iter()
            .filter(|e| e.status == UninstallStatus::Skipped)
            .count();
        format!(
            "Finished: {ok} completed, {skipped} skipped, {failed} failed"
        )
    };
    control.publish(&final_entries, done_line, true, None);
    final_entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        CertificateStatus, DiscoverySource, MachineType,
    };

    fn make_dummy_app(id: &str, kind: UninstallerType, size_kb: u64, quiet: bool) -> AppEntry {
        AppEntry {
            id: id.to_string(),
            raw_display_name: None,
            display_name: id.to_string(),
            publisher: "Acme".to_string(),
            display_version: "1.0".to_string(),
            install_date: None,
            estimated_size_kb: size_kb,
            install_location: Some(PathBuf::from(format!("C:\\Apps\\{id}"))),
            install_source: None,
            uninstall_string: Some(format!("C:\\Apps\\{id}\\uninst.exe")),
            quiet_uninstall_string: quiet.then(|| format!("C:\\Apps\\{id}\\uninst.exe /S")),
            uninstaller_full_filename: Some(PathBuf::from(format!("C:\\Apps\\{id}\\uninst.exe"))),
            uninstaller_location: Some(PathBuf::from(format!("C:\\Apps\\{id}"))),
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: None,
            registry_path: None,
            bundle_provider_key: (kind == UninstallerType::Msiexec)
                .then(|| "{11111111-1111-1111-1111-111111111111}".to_string()),
            rating_id: None,
            uninstaller_kind: kind,
            discovery_source: DiscoverySource::Registry,
            is_64_bit: MachineType::X64,
            certificate: CertificateStatus::Verified,
            certificate_info: None,
            system_component: false,
            is_protected: false,
            is_registered: true,
            is_orphaned: false,
            is_update: false,
            is_script_tweak: false,
            is_valid: true,
            is_web_browser: false,
            has_startups: false,
            sorted_executables: Vec::new(),
            additional_junk_paths: Vec::new(),
            icon_bytes: None,
        }
    }

    #[test]
    fn test_sort_intelligently_order() {
        let mut simple = BulkUninstallEntry::from_app(
            make_dummy_app("simple", UninstallerType::SimpleDelete, 50_000, true),
            true,
            true,
        );
        simple.is_quiet = true;
        let loud = BulkUninstallEntry::from_app(
            make_dummy_app("loud_small", UninstallerType::InnoSetup, 100, false),
            false,
            true,
        );
        let quiet_msi = BulkUninstallEntry::from_app(
            make_dummy_app("quiet_msi", UninstallerType::Msiexec, 200_000, true),
            true,
            true,
        );
        let quiet_inno = BulkUninstallEntry::from_app(
            make_dummy_app("quiet_inno", UninstallerType::InnoSetup, 200_000, true),
            true,
            true,
        );
        let mut queue = vec![simple, quiet_inno, loud, quiet_msi];
        sort_intelligently(&mut queue);
        let names: Vec<&str> = queue.iter().map(|e| e.app.id.as_str()).collect();
        assert_eq!(names, ["loud_small", "quiet_msi", "quiet_inno", "simple"]);
    }

    #[test]
    fn test_collision_matrix() {
        assert!(check_type_collision(
            UninstallerType::Msiexec,
            true,
            &[(UninstallerType::Chocolatey, true)],
            true
        ));
        assert!(check_type_collision(
            UninstallerType::InnoSetup,
            false,
            &[(UninstallerType::Nsis, false)],
            true
        ));
        assert!(!check_type_collision(
            UninstallerType::InnoSetup,
            true,
            &[(UninstallerType::Nsis, true)],
            true
        ));
        assert!(check_type_collision(
            UninstallerType::Nsis,
            true,
            &[(UninstallerType::Nsis, true)],
            true
        ));
    }

    #[test]
    fn test_exit_code_mapping() {
        assert_eq!(
            map_exit_code(UninstallerType::Msiexec, 0),
            ExitMapping::Completed
        );
        assert_eq!(
            map_exit_code(UninstallerType::Msiexec, 1602),
            ExitMapping::Skipped
        );
        assert_eq!(
            map_exit_code(UninstallerType::Msiexec, 3010),
            ExitMapping::CompletedRebootRequired
        );
        assert_eq!(
            map_exit_code(UninstallerType::Nsis, 1),
            ExitMapping::Skipped
        );
        assert_eq!(
            map_exit_code(UninstallerType::Nsis, 1627),
            ExitMapping::Completed
        );
    }

    #[test]
    fn test_simple_delete_sandbox() {
        let dir = std::env::temp_dir().join(format!("bcu_rs_sd_test_{}", std::process::id()));
        let sub = dir.join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("readonly.txt");
        std::fs::write(&file, b"hello").unwrap();
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();

        assert_eq!(simple_delete_directory(&dir, true).unwrap(), 1);
        assert!(file.exists());

        assert!(simple_delete_directory(&dir, false).unwrap() >= 3);
        assert!(!dir.exists());
    }

    #[test]
    fn test_protected_blocking_and_can_walk_away() {
        let mut prot_app = make_dummy_app("prot", UninstallerType::Nsis, 1000, true);
        prot_app.is_protected = true;
        let quiet_entry = BulkUninstallEntry::from_app(
            make_dummy_app("q1", UninstallerType::Nsis, 1000, true),
            true,
            true,
        );
        let prot_entry = BulkUninstallEntry::from_app(prot_app, true, true);
        let entries = vec![prot_entry, quiet_entry];
        let control = TaskControl::new(&entries);
        assert!(control.snapshot().can_walk_away);

        let mut settings = UninstallationSettings::default();
        settings.simulate = true;
        settings.disable_protection = false;
        let out = run_bulk_uninstall_task_managed(entries, settings, Arc::clone(&control), false);
        let prot_out = out.iter().find(|e| e.app.id == "prot").unwrap();
        let q1_out = out.iter().find(|e| e.app.id == "q1").unwrap();
        assert_eq!(prot_out.status, UninstallStatus::Protected);
        assert_eq!(q1_out.status, UninstallStatus::Completed);
        assert!(!control.snapshot().can_walk_away);
    }

    #[test]
    fn test_force_run_now_and_can_walk_away_loud() {
        let e1 = BulkUninstallEntry::from_app(
            make_dummy_app("loud1", UninstallerType::Nsis, 500, false),
            false,
            false,
        );
        let e2 = BulkUninstallEntry::from_app(
            make_dummy_app("quiet2", UninstallerType::SimpleDelete, 500, true),
            true,
            true,
        );
        let entries = vec![e1, e2];
        let control = TaskControl::new(&entries);
        assert!(!control.snapshot().can_walk_away);

        control.request_force_run("quiet2");
        let mut settings = UninstallationSettings::default();
        settings.simulate = true;
        settings.concurrency_enabled = false;
        settings.intelligent_sorting = false;
        let out = run_bulk_uninstall_task_managed(entries, settings, control, false);
        assert!(out.iter().all(|e| e.status == UninstallStatus::Completed));
    }

    #[test]
    fn test_direct_exe_split_and_inno_exit_code() {
        let cmd_exe = std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".to_string());
        let quoted = format!("\"{cmd_exe}\" /SILENT /NORESTART");
        let (exe, tail) = split_direct_exe_cmdline(&quoted).expect("splits quoted exe");
        assert_eq!(exe, PathBuf::from(&cmd_exe));
        assert_eq!(tail, "/SILENT /NORESTART");

        let unquoted = format!("{cmd_exe} /VERYSILENT");
        let (exe2, tail2) = split_direct_exe_cmdline(&unquoted).expect("splits unquoted exe");
        assert_eq!(exe2, PathBuf::from(&cmd_exe));
        assert_eq!(tail2, "/VERYSILENT");

        assert!(split_direct_exe_cmdline("echo hi && echo bye").is_none());
        assert_eq!(map_exit_code(UninstallerType::InnoSetup, 2), ExitMapping::Skipped);
    }
}
