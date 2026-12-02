//! Phase 4 Startup & Services Manager matching BCUninstaller's `StartupManager`:
//! Run/RunOnce registry keys, Startup folders (.lnk), Scheduled Tasks, BHOs,
//! Windows Services (SCM), StartupApproved Win8+ toggle, and app linking.

use crate::metadata::extract_command_executable;
use crate::model::{strip_version_from_name, AppEntry};
use crate::uninstaller::{resolve_lnk_target, simple_delete_directory};
use crate::win32::{
    enum_reg_subkeys, export_reg_key_v5, from_wide_nul, open_in_regedit, parse_reg_path,
    read_reg_values_map, reg_delete_tree, reg_delete_value, reg_set_binary, reveal_in_explorer,
    to_wide, RegHive, RegView,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, DeleteService, EnumServicesStatusExW,
    OpenSCManagerW, OpenServiceW, QueryServiceConfigW, StartServiceW, ENUM_SERVICE_STATUS_PROCESSW,
    QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_ENUMERATE_SERVICE,
    SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP, SERVICE_DEMAND_START,
    SERVICE_DISABLED, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_START,
    SERVICE_STATE_ALL, SERVICE_STOP, SERVICE_WIN32,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DELETE_ACCESS: u32 = 0x0001_0000;

const STARTUP_ENABLED_BYTES: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const STARTUP_DISABLED_BYTES: [u8; 12] = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupKind {
    RunRegistry,
    RunOnceRegistry,
    StartupFolder,
    ScheduledTask,
    BrowserHelper,
    WindowsService,
}

impl StartupKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::RunRegistry => "Registry (Run)",
            Self::RunOnceRegistry => "Registry (RunOnce)",
            Self::StartupFolder => "Startup Folder",
            Self::ScheduledTask => "Scheduled Task",
            Self::BrowserHelper => "Browser Helper (BHO)",
            Self::WindowsService => "Windows Service",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupEntryItem {
    pub id: String,
    pub program_name: String,
    pub program_name_trimmed: String,
    pub command: String,
    pub command_file_path: Option<PathBuf>,
    pub kind: StartupKind,
    pub location_display: String,
    pub all_users: bool,
    pub is_wow64: bool,
    pub disabled: bool,
    pub is_protected: bool,
    pub registry_path: Option<String>,
    pub registry_value_name: Option<String>,
    pub shortcut_path: Option<PathBuf>,
    pub task_full_name: Option<String>,
    pub service_name: Option<String>,
    pub service_running: bool,
    pub clsid: Option<String>,
    pub parent_app_id: Option<String>,
    pub parent_app_name: Option<String>,
}

pub fn discover_fast_startups() -> Vec<StartupEntryItem> {
    crate::win32::run_low_priority_rayon(|| {
        let mut normal = Vec::new();
        let mut bhos = Vec::new();
        let mut services = Vec::new();
        rayon::scope(|s| {
            s.spawn(|_| normal = discover_normal_startups());
            s.spawn(|_| bhos = discover_bho_entries());
            s.spawn(|_| services = discover_windows_services());
        });
        let mut all = Vec::with_capacity(normal.len() + bhos.len() + services.len());
        all.extend(normal);
        all.extend(bhos);
        all.extend(services);
        all
    })
}

pub fn discover_all_startups() -> Vec<StartupEntryItem> {
    crate::win32::run_low_priority_rayon(|| {
        let mut normal = Vec::new();
        let mut tasks = Vec::new();
        let mut bhos = Vec::new();
        let mut services = Vec::new();

        rayon::scope(|s| {
            s.spawn(|_| normal = discover_normal_startups());
            s.spawn(|_| tasks = discover_scheduled_tasks());
            s.spawn(|_| bhos = discover_bho_entries());
            s.spawn(|_| services = discover_windows_services());
        });

        let mut all = Vec::with_capacity(normal.len() + tasks.len() + bhos.len() + services.len());
        all.extend(normal);
        all.extend(tasks);
        all.extend(bhos);
        all.extend(services);

        all.sort_by(|a, b| {
            a.program_name
                .to_ascii_lowercase()
                .cmp(&b.program_name.to_ascii_lowercase())
        });
        all
    })
}

struct RunPoint {
    label: &'static str,
    hive: RegHive,
    subkey: &'static str,
    approved_subkey: &'static str,
    all_users: bool,
    is_run_once: bool,
    is_wow64: bool,
    view: RegView,
}

const RUN_POINTS: &[RunPoint] = &[
    RunPoint {
        label: r"HKLM\Wow\Run",
        hive: RegHive::LocalMachine,
        subkey: r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Run",
        approved_subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
        all_users: true,
        is_run_once: false,
        is_wow64: true,
        view: RegView::Key32,
    },
    RunPoint {
        label: r"HKLM\Wow\RunOnce",
        hive: RegHive::LocalMachine,
        subkey: r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\RunOnce",
        approved_subkey:
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\RunOnce32",
        all_users: true,
        is_run_once: true,
        is_wow64: true,
        view: RegView::Key32,
    },
    RunPoint {
        label: r"HKLM\Run",
        hive: RegHive::LocalMachine,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        approved_subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        all_users: true,
        is_run_once: false,
        is_wow64: false,
        view: RegView::Key64,
    },
    RunPoint {
        label: r"HKCU\Run",
        hive: RegHive::CurrentUser,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        approved_subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        all_users: false,
        is_run_once: false,
        is_wow64: false,
        view: RegView::Default,
    },
    RunPoint {
        label: r"HKLM\RunOnce",
        hive: RegHive::LocalMachine,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
        approved_subkey:
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\RunOnce",
        all_users: true,
        is_run_once: true,
        is_wow64: false,
        view: RegView::Key64,
    },
    RunPoint {
        label: r"HKCU\RunOnce",
        hive: RegHive::CurrentUser,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
        approved_subkey:
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\RunOnce",
        all_users: false,
        is_run_once: true,
        is_wow64: false,
        view: RegView::Default,
    },
];

fn is_approved_disabled(bytes: &[u8]) -> bool {
    // Win8+ StartupApproved: byte 0 is 0x02 (enabled) or 0x03 (disabled), or bit 0 == 1.
    !bytes.is_empty() && (bytes[0] & 0x01) == 1
}

fn discover_normal_startups() -> Vec<StartupEntryItem> {
    let mut out = Vec::new();
    for pt in RUN_POINTS {
        let Some(vals) = read_reg_values_map(pt.hive, pt.subkey, pt.view) else {
            continue;
        };
        let approved = read_reg_values_map(pt.hive, pt.approved_subkey, RegView::Key64);
        for (val_lc, (orig_name, val_data)) in vals {
            let Some(cmd) = val_data.as_str() else {
                continue;
            };
            let disabled = approved
                .as_ref()
                .and_then(|m| m.get(&val_lc))
                .and_then(|(_, v)| v.as_bytes())
                .is_some_and(is_approved_disabled);
            let cmd_exe = extract_command_executable(cmd).map(|(p, _)| p);
            let full_reg = format!("{}\\{}", pt.hive.prefix(), pt.subkey);
            out.push(StartupEntryItem {
                id: format!("reg::{}::{}", pt.label, orig_name),
                program_name: orig_name.clone(),
                program_name_trimmed: strip_version_from_name(&orig_name),
                command: cmd.to_string(),
                command_file_path: cmd_exe,
                kind: if pt.is_run_once {
                    StartupKind::RunOnceRegistry
                } else {
                    StartupKind::RunRegistry
                },
                location_display: pt.label.to_string(),
                all_users: pt.all_users,
                is_wow64: pt.is_wow64,
                disabled,
                is_protected: false,
                registry_path: Some(full_reg),
                registry_value_name: Some(orig_name),
                shortcut_path: None,
                task_full_name: None,
                service_name: None,
                service_running: false,
                clsid: None,
                parent_app_id: None,
                parent_app_name: None,
            });
        }
    }

    // User & Common Startup Folders (.lnk / .exe / .bat / .cmd)
    let mut folder_specs: Vec<(&'static str, bool, RegHive, PathBuf)> = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        folder_specs.push((
            r"User\Startup",
            false,
            RegHive::CurrentUser,
            PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
        ));
    }
    if let Some(progdata) = std::env::var_os("ProgramData") {
        folder_specs.push((
            r"Common\Startup",
            true,
            RegHive::LocalMachine,
            PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
        ));
    }

    for (label, all_users, hive, dir) in folder_specs {
        if !dir.is_dir() {
            continue;
        }
        let approved = read_reg_values_map(
            hive,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
            RegView::Key64,
        );
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if !p.is_file() {
                continue;
            }
            let Some(file_name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let resolved = resolve_lnk_target(&p).unwrap_or_else(|| p.clone());
            let disabled = approved
                .as_ref()
                .and_then(|m| m.get(&file_name.to_ascii_lowercase()))
                .and_then(|(_, v)| v.as_bytes())
                .is_some_and(is_approved_disabled);
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name);
            out.push(StartupEntryItem {
                id: format!("folder::{}::{}", label, file_name),
                program_name: file_name.to_string(),
                program_name_trimmed: strip_version_from_name(stem),
                command: resolved.to_string_lossy().to_string(),
                command_file_path: Some(resolved),
                kind: StartupKind::StartupFolder,
                location_display: label.to_string(),
                all_users,
                is_wow64: false,
                disabled,
                is_protected: false,
                registry_path: None,
                registry_value_name: Some(file_name.to_string()),
                shortcut_path: Some(p),
                task_full_name: None,
                service_name: None,
                service_running: false,
                clsid: None,
                parent_app_id: None,
                parent_app_name: None,
            });
        }
    }
    out
}

fn discover_scheduled_tasks() -> Vec<StartupEntryItem> {
    let ps = concat!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; ",
        "Get-ScheduledTask | Where-Object { $_.TaskPath -notlike '\\Microsoft\\Windows\\*' } | ForEach-Object { ",
        "$a = ($_.Actions | Select-Object -First 1); ",
        "$exe = if ($a.Execute) { $a.Execute } else { '' }; ",
        "$args = if ($a.Arguments) { $a.Arguments } else { '' }; ",
        "$en = ($_.State -ne 'Disabled'); ",
        "$full = \"$($_.TaskPath)$($_.TaskName)\"; ",
        "Write-Output \"$full|$($_.TaskName)|$en|$exe $args\" }"
    );
    let Ok(output) = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(4, '|');
        let Some(full) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let name = parts.next().map(str::trim).unwrap_or(full);
        let enabled = parts
            .next()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"));
        let cmd = parts.next().map(str::trim).unwrap_or("");
        if cmd.is_empty() {
            continue;
        }
        let cmd_exe = extract_command_executable(cmd).map(|(p, _)| p);
        out.push(StartupEntryItem {
            id: format!("task::{full}"),
            program_name: name.to_string(),
            program_name_trimmed: strip_version_from_name(name),
            command: cmd.to_string(),
            command_file_path: cmd_exe,
            kind: StartupKind::ScheduledTask,
            location_display: full.to_string(),
            all_users: true,
            is_wow64: false,
            disabled: !enabled,
            is_protected: full.starts_with(r"\Microsoft\"),
            registry_path: None,
            registry_value_name: None,
            shortcut_path: None,
            task_full_name: Some(full.to_string()),
            service_name: None,
            service_running: false,
            clsid: None,
            parent_app_id: None,
            parent_app_name: None,
        });
    }
    out
}

fn discover_bho_entries() -> Vec<StartupEntryItem> {
    let bho_roots = [
        (
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Browser Helper Objects",
            false,
            RegView::Key64,
        ),
        (
            r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\Browser Helper Objects",
            true,
            RegView::Key32,
        ),
    ];
    let mut out = Vec::new();
    for (base_sub, is_wow64, view) in bho_roots {
        for guid in enum_reg_subkeys(RegHive::LocalMachine, base_sub, view) {
            if guid.eq_ignore_ascii_case("AutorunsDisabled") {
                continue;
            }
            let disabled_key = format!(r"{base_sub}\AutorunsDisabled\{guid}");
            let active_key = format!(r"{base_sub}\{guid}");
            let is_disabled =
                crate::win32::reg_key_exists(RegHive::LocalMachine, &disabled_key, view);

            let clsid_sub = format!(r"SOFTWARE\Classes\CLSID\{guid}");
            let inproc_sub = format!(r"{clsid_sub}\InprocServer32");
            let clsid_name = read_reg_values_map(RegHive::LocalMachine, &clsid_sub, view)
                .and_then(|m| m.get("").and_then(|(_, v)| v.as_str()).map(str::to_string))
                .unwrap_or_else(|| guid.clone());
            let dll_path = read_reg_values_map(RegHive::LocalMachine, &inproc_sub, view)
                .and_then(|m| m.get("").and_then(|(_, v)| v.as_str()).map(PathBuf::from));

            out.push(StartupEntryItem {
                id: format!("bho::{guid}::{is_wow64}"),
                program_name: clsid_name.clone(),
                program_name_trimmed: strip_version_from_name(&clsid_name),
                command: dll_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
                command_file_path: dll_path,
                kind: StartupKind::BrowserHelper,
                location_display: if is_wow64 { r"HKLM\Wow\BHO" } else { r"HKLM\BHO" }.to_string(),
                all_users: true,
                is_wow64,
                disabled: is_disabled,
                is_protected: false,
                registry_path: Some(format!(r"HKEY_LOCAL_MACHINE\{active_key}")),
                registry_value_name: Some(guid.clone()),
                shortcut_path: None,
                task_full_name: None,
                service_name: None,
                service_running: false,
                clsid: Some(guid),
                parent_app_id: None,
                parent_app_name: None,
            });
        }
    }
    out
}

fn discover_windows_services() -> Vec<StartupEntryItem> {
    let mut out = Vec::new();
    let scm: SC_HANDLE =
        unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if scm.is_null() {
        return out;
    }

    let mut bytes_needed = 0u32;
    let mut count = 0u32;
    let mut resume = 0u32;
    unsafe {
        EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            std::ptr::null_mut(),
            0,
            &raw mut bytes_needed,
            &raw mut count,
            &raw mut resume,
            std::ptr::null(),
        );
    }
    if bytes_needed == 0 {
        unsafe { CloseServiceHandle(scm) };
        return out;
    }

    let mut buf = vec![0u8; bytes_needed as usize];
    resume = 0;
    let ok = unsafe {
        EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &raw mut bytes_needed,
            &raw mut count,
            &raw mut resume,
            std::ptr::null(),
        )
    };
    if ok == 0 {
        unsafe { CloseServiceHandle(scm) };
        return out;
    }

    let windir_lc = std::env::var("WINDIR")
        .unwrap_or_else(|_| r"C:\Windows".to_string())
        .to_ascii_lowercase();

    let slice = unsafe {
        std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize)
    };
    let mut cfg_buf = vec![0u8; 8192];
    for svc in slice {
        let svc_name = unsafe { read_pwstr_nul(svc.lpServiceName) };
        let disp_name = unsafe { read_pwstr_nul(svc.lpDisplayName) };
        if svc_name.is_empty() {
            continue;
        }
        let running = svc.ServiceStatusProcess.dwCurrentState == SERVICE_RUNNING;

        let svc_name_w = to_wide(&svc_name);
        let h_svc = unsafe { OpenServiceW(scm, svc_name_w.as_ptr(), SERVICE_QUERY_CONFIG) };
        let mut start_type = SERVICE_DEMAND_START;
        let mut bin_path = String::new();
        if !h_svc.is_null() {
            let mut needed = 0u32;
            let qok = unsafe {
                QueryServiceConfigW(
                    h_svc,
                    cfg_buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>(),
                    cfg_buf.len() as u32,
                    &raw mut needed,
                )
            };
            if qok != 0 {
                let qcfg = unsafe { &*(cfg_buf.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()) };
                start_type = qcfg.dwStartType;
                bin_path = unsafe { read_pwstr_nul(qcfg.lpBinaryPathName) };
            }
            unsafe { CloseServiceHandle(h_svc) };
        }

        let cmd_exe = extract_command_executable(&bin_path).map(|(p, _)| p);
        let is_core_windows = bin_path.to_ascii_lowercase().contains("svchost.exe")
            || cmd_exe
                .as_ref()
                .is_some_and(|p| p.to_string_lossy().to_ascii_lowercase().starts_with(&windir_lc));

        let name_shown = if disp_name.is_empty() {
            svc_name.clone()
        } else {
            disp_name
        };

        out.push(StartupEntryItem {
            id: format!("svc::{svc_name}"),
            program_name: name_shown.clone(),
            program_name_trimmed: strip_version_from_name(&name_shown),
            command: bin_path,
            command_file_path: cmd_exe,
            kind: StartupKind::WindowsService,
            location_display: format!(
                "Service ({})",
                match start_type {
                    SERVICE_AUTO_START => "Auto",
                    SERVICE_DISABLED => "Disabled",
                    _ => "Manual",
                }
            ),
            all_users: true,
            is_wow64: false,
            disabled: start_type == SERVICE_DISABLED,
            is_protected: is_core_windows,
            registry_path: Some(format!(
                r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\{svc_name}"
            )),
            registry_value_name: None,
            shortcut_path: None,
            task_full_name: None,
            service_name: Some(svc_name),
            service_running: running,
            clsid: None,
            parent_app_id: None,
            parent_app_name: None,
        });
    }

    unsafe { CloseServiceHandle(scm) };
    out
}

unsafe fn read_pwstr_nul(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 && len < 4096 {
            len += 1;
        }
        from_wide_nul(std::slice::from_raw_parts(ptr, len + 1))
    }
}

fn is_matchable_app_dir(p: &Path) -> Option<String> {
    let norm = p
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    if norm.len() <= 3 || norm.ends_with(':') {
        return None;
    }
    if let Ok(windir) = std::env::var("WINDIR") {
        let wd = windir.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if !wd.is_empty() && (norm == wd || norm.starts_with(&format!("{wd}\\"))) {
            return None;
        }
    }
    for key in [
        "SYSTEMROOT",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "PROGRAMDATA",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PUBLIC",
    ] {
        if let Ok(val) = std::env::var(key) {
            let v = val.trim_end_matches(['\\', '/']).to_ascii_lowercase();
            if norm == v {
                return None;
            }
        }
    }
    if norm.ends_with(r"\common files") {
        return None;
    }
    Some(norm)
}

fn path_within_dir(file_lc: &str, dir_lc: &str) -> bool {
    file_lc == dir_lc
        || (file_lc.starts_with(dir_lc)
            && matches!(file_lc.as_bytes().get(dir_lc.len()), Some(b'\\' | b'/')))
}

/// Links startup items with installed applications (`AppEntry::has_startups`),
/// matching BCU `StartupManager.AssignStartupEntries`.
pub fn assign_startup_entries(apps: &mut [AppEntry], startups: &mut [StartupEntryItem]) {
    if startups.is_empty() || apps.is_empty() {
        return;
    }

    let valid_inst_locs: Vec<String> = apps
        .iter()
        .filter_map(|e| e.install_location.as_deref().and_then(is_matchable_app_dir))
        .collect();
    let valid_unin_locs: Vec<String> = apps
        .iter()
        .filter_map(|e| e.uninstaller_location.as_deref().and_then(is_matchable_app_dir))
        .collect();

    for app in apps.iter_mut() {
        app.has_startups = false;
        let app_name_t = app.display_name_trimmed();
        let inst_lc = app.install_location.as_deref().and_then(is_matchable_app_dir);
        let unin_lc = app
            .uninstaller_location
            .as_deref()
            .and_then(is_matchable_app_dir);

        for st in startups.iter_mut() {
            let mut matched = !app_name_t.is_empty()
                && !st.program_name_trimmed.is_empty()
                && st.program_name_trimmed.eq_ignore_ascii_case(&app_name_t);

            if !matched {
                if let Some(cmd_p) = st.command_file_path.as_ref() {
                    let cmd_lc = cmd_p.to_string_lossy().to_ascii_lowercase();
                    if let Some(il) = inst_lc.as_ref() {
                        if path_within_dir(&cmd_lc, il)
                            && !valid_inst_locs
                                .iter()
                                .any(|other| path_within_dir(&cmd_lc, other) && other.len() > il.len())
                        {
                            matched = true;
                        }
                    }
                    if !matched {
                        if let Some(ul) = unin_lc.as_ref() {
                            if path_within_dir(&cmd_lc, ul)
                                && !valid_unin_locs
                                    .iter()
                                    .any(|other| path_within_dir(&cmd_lc, other) && other.len() > ul.len())
                            {
                                matched = true;
                            }
                        }
                    }
                }
            }

            if matched {
                app.has_startups = true;
                if st.parent_app_id.is_none() {
                    st.parent_app_id = Some(app.id.clone());
                    st.parent_app_name = Some(app.display_name.clone());
                }
            }
        }
    }
}

pub fn set_startup_enabled(entry: &StartupEntryItem, enable: bool) -> Result<(), String> {
    match entry.kind {
        StartupKind::RunRegistry | StartupKind::RunOnceRegistry | StartupKind::StartupFolder => {
            let val_name = entry
                .registry_value_name
                .as_deref()
                .ok_or_else(|| "Missing startup entry name".to_string())?;
            let hive = if entry.all_users {
                RegHive::LocalMachine
            } else {
                RegHive::CurrentUser
            };
            let approved_sub = match entry.kind {
                StartupKind::StartupFolder => {
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
                }
                StartupKind::RunOnceRegistry if entry.all_users && entry.is_wow64 => {
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\RunOnce32"
                }
                StartupKind::RunOnceRegistry => {
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\RunOnce"
                }
                StartupKind::RunRegistry if entry.all_users && entry.is_wow64 => {
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
                }
                _ => r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            };
            let bytes = if enable {
                &STARTUP_ENABLED_BYTES
            } else {
                &STARTUP_DISABLED_BYTES
            };
            reg_set_binary(hive, approved_sub, val_name, bytes)
        }
        StartupKind::ScheduledTask => {
            let full = entry
                .task_full_name
                .as_deref()
                .ok_or_else(|| "Missing task name".to_string())?;
            let verb = if enable { "/ENABLE" } else { "/DISABLE" };
            let out = Command::new("schtasks.exe")
                .args(["/Change", "/TN", full, verb])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("Failed invoking schtasks: {e}"))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
            }
        }
        StartupKind::WindowsService => {
            let svc_name = entry
                .service_name
                .as_deref()
                .ok_or_else(|| "Missing service name".to_string())?;
            let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
            if scm.is_null() {
                return Err("OpenSCManagerW failed (Administrator rights may be required)".to_string());
            }
            let svc_w = to_wide(svc_name);
            let h_svc = unsafe { OpenServiceW(scm, svc_w.as_ptr(), SERVICE_CHANGE_CONFIG) };
            if h_svc.is_null() {
                unsafe { CloseServiceHandle(scm) };
                return Err("OpenServiceW(SERVICE_CHANGE_CONFIG) failed (run as Administrator)".to_string());
            }
            let new_start = if enable {
                SERVICE_AUTO_START
            } else {
                SERVICE_DISABLED
            };
            let ok = unsafe {
                ChangeServiceConfigW(
                    h_svc,
                    SERVICE_NO_CHANGE,
                    new_start,
                    SERVICE_NO_CHANGE,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                )
            };
            unsafe {
                CloseServiceHandle(h_svc);
                CloseServiceHandle(scm);
            }
            if ok != 0 {
                Ok(())
            } else {
                Err("ChangeServiceConfigW failed".to_string())
            }
        }
        StartupKind::BrowserHelper => {
            Err("Browser Helper Object enable/disable toggle requires IE AutorunsDisabled migration".to_string())
        }
    }
}

pub fn toggle_service_state(service_name: &str, start: bool) -> Result<(), String> {
    let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if scm.is_null() {
        return Err("OpenSCManagerW failed".to_string());
    }
    let svc_w = to_wide(service_name);
    let access = if start { SERVICE_START } else { SERVICE_STOP };
    let h_svc = unsafe { OpenServiceW(scm, svc_w.as_ptr(), access) };
    if h_svc.is_null() {
        unsafe { CloseServiceHandle(scm) };
        return Err("OpenServiceW failed (Administrator privileges required)".to_string());
    }
    let ok = if start {
        unsafe { StartServiceW(h_svc, 0, std::ptr::null()) != 0 }
    } else {
        let mut status = unsafe { std::mem::zeroed() };
        unsafe { ControlService(h_svc, SERVICE_CONTROL_STOP, &raw mut status) != 0 }
    };
    unsafe {
        CloseServiceHandle(h_svc);
        CloseServiceHandle(scm);
    }
    if ok {
        Ok(())
    } else {
        Err(format!(
            "Failed to {} service '{service_name}'",
            if start { "start" } else { "stop" }
        ))
    }
}

pub fn delete_startup_entry(
    entry: &StartupEntryItem,
    backup_dir: Option<&Path>,
) -> Result<(), String> {
    if entry.is_protected {
        return Err("Refusing to delete a protected Windows core entry".to_string());
    }
    if let (Some(reg_path), Some(bdir)) = (entry.registry_path.as_deref(), backup_dir) {
        if let Some((hive, sub)) = parse_reg_path(reg_path) {
            let mut reg_txt = String::new();
            export_reg_key_v5(hive, &sub, 1, &mut reg_txt);
            if !reg_txt.is_empty() {
                let _ = std::fs::create_dir_all(bdir);
                let safe_name: String = entry
                    .program_name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                let _ = std::fs::write(bdir.join(format!("startup_{safe_name}.reg")), reg_txt);
            }
        }
    }

    match entry.kind {
        StartupKind::RunRegistry | StartupKind::RunOnceRegistry => {
            let (Some(rp), Some(vn)) = (
                entry.registry_path.as_deref(),
                entry.registry_value_name.as_deref(),
            ) else {
                return Err("Missing registry path or value name".to_string());
            };
            let (hive, sub) =
                parse_reg_path(rp).ok_or_else(|| format!("Invalid registry path: {rp}"))?;
            reg_delete_value(hive, &sub, vn)
        }
        StartupKind::StartupFolder => {
            let p = entry
                .shortcut_path
                .as_ref()
                .ok_or_else(|| "Missing startup file path".to_string())?;
            trash::delete(p).or_else(|_| {
                if p.is_dir() {
                    simple_delete_directory(p, false).map(|_| ())
                } else {
                    std::fs::remove_file(p).map_err(|e| format!("Delete failed: {e}"))
                }
            })
        }
        StartupKind::ScheduledTask => {
            let full = entry
                .task_full_name
                .as_deref()
                .ok_or_else(|| "Missing task name".to_string())?;
            let out = Command::new("schtasks.exe")
                .args(["/Delete", "/TN", full, "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("Failed invoking schtasks: {e}"))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
            }
        }
        StartupKind::BrowserHelper => {
            let rp = entry
                .registry_path
                .as_deref()
                .ok_or_else(|| "Missing BHO key path".to_string())?;
            let (hive, sub) =
                parse_reg_path(rp).ok_or_else(|| format!("Invalid BHO key path: {rp}"))?;
            reg_delete_tree(hive, &sub)
        }
        StartupKind::WindowsService => {
            let svc_name = entry
                .service_name
                .as_deref()
                .ok_or_else(|| "Missing service name".to_string())?;
            let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ENUMERATE_SERVICE) };
            if scm.is_null() {
                return Err("OpenSCManagerW failed".to_string());
            }
            let svc_w = to_wide(svc_name);
            let h_svc = unsafe { OpenServiceW(scm, svc_w.as_ptr(), DELETE_ACCESS) };
            if h_svc.is_null() {
                unsafe { CloseServiceHandle(scm) };
                return Err("OpenServiceW(DELETE) failed (Administrator rights required)".to_string());
            }
            let ok = unsafe { DeleteService(h_svc) != 0 };
            unsafe {
                CloseServiceHandle(h_svc);
                CloseServiceHandle(scm);
            }
            if ok {
                Ok(())
            } else {
                Err(format!("DeleteService failed for '{svc_name}'"))
            }
        }
    }
}

pub fn open_startup_location(entry: &StartupEntryItem) {
    if let Some(p) = entry.shortcut_path.as_ref().or(entry.command_file_path.as_ref()) {
        reveal_in_explorer(p);
    } else if let Some(rp) = entry.registry_path.as_deref() {
        open_in_regedit(rp);
    } else if entry.kind == StartupKind::ScheduledTask {
        let _ = Command::new("mmc.exe").arg("taskschd.msc").spawn();
    }
}

/// Filters startups matching a set of app IDs / install paths (used by `StartupJunk` scanner).
pub fn find_startups_for_app<'a>(
    app: &AppEntry,
    startups: &'a [StartupEntryItem],
) -> Vec<&'a StartupEntryItem> {
    let mut seen = HashSet::new();
    let app_name_t = app.display_name_trimmed();
    let inst_lc = app.install_location.as_deref().and_then(is_matchable_app_dir);

    startups
        .iter()
        .filter(|st| {
            let hit = st.parent_app_id.as_deref() == Some(app.id.as_str())
                || (!app_name_t.is_empty()
                    && st.program_name_trimmed.eq_ignore_ascii_case(&app_name_t))
                || match (inst_lc.as_ref(), st.command_file_path.as_ref()) {
                    (Some(il), Some(cp)) => {
                        path_within_dir(&cp.to_string_lossy().to_ascii_lowercase(), il)
                    }
                    _ => false,
                };
            hit && seen.insert(st.id.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CertificateStatus, DiscoverySource, MachineType, UninstallerType};

    #[test]
    fn test_assign_startup_entries_links_app_and_startup() {
        let mut apps = vec![AppEntry {
            id: "ab_dl".to_string(),
            raw_display_name: Some("AB Download Manager".to_string()),
            display_name: "AB Download Manager".to_string(),
            publisher: "abdownloadmanager.com".to_string(),
            display_version: "1.9.2".to_string(),
            install_date: None,
            estimated_size_kb: 1000,
            install_location: Some(PathBuf::from(r"C:\Users\demo\AppData\Local\ABDownloadManager")),
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: None,
            registry_path: None,
            bundle_provider_key: None,
            rating_id: None,
            uninstaller_kind: UninstallerType::Nsis,
            discovery_source: DiscoverySource::Registry,
            is_64_bit: MachineType::X64,
            certificate: CertificateStatus::NotFound,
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
        }];

        let mut startups = vec![StartupEntryItem {
            id: "run::ABDownloadManager".to_string(),
            program_name: "ABDownloadManager".to_string(),
            program_name_trimmed: "ABDownloadManager".to_string(),
            command: r#""C:\Users\demo\AppData\Local\ABDownloadManager\ABDownloadManager.exe" --background"#.to_string(),
            command_file_path: Some(PathBuf::from(
                r"C:\Users\demo\AppData\Local\ABDownloadManager\ABDownloadManager.exe",
            )),
            kind: StartupKind::RunRegistry,
            location_display: r"HKCU\...\Run".to_string(),
            all_users: false,
            is_wow64: false,
            disabled: false,
            is_protected: false,
            registry_path: None,
            registry_value_name: Some("ABDownloadManager".to_string()),
            shortcut_path: None,
            task_full_name: None,
            service_name: None,
            service_running: false,
            clsid: None,
            parent_app_id: None,
            parent_app_name: None,
        }];

        assign_startup_entries(&mut apps, &mut startups);
        assert!(apps[0].has_startups);
        assert_eq!(startups[0].parent_app_id.as_deref(), Some("ab_dl"));
        assert_eq!(startups[0].parent_app_name.as_deref(), Some("AB Download Manager"));

        // Ensure an entry in System32 never hijacks svchost.exe services via directory prefix matching
        let mut sys_app = apps[0].clone();
        sys_app.id = "rdp".to_string();
        sys_app.display_name = "Remote Desktop".to_string();
        sys_app.raw_display_name = Some("Remote Desktop".to_string());
        sys_app.install_location = Some(PathBuf::from(r"C:\Windows\System32"));
        let mut sys_apps = vec![sys_app];
        let mut svc_startup = vec![StartupEntryItem {
            id: "svc::svchost".to_string(),
            program_name: "AarSvc".to_string(),
            program_name_trimmed: "AarSvc".to_string(),
            command: r"C:\Windows\system32\svchost.exe -k netsvcs".to_string(),
            command_file_path: Some(PathBuf::from(r"C:\Windows\system32\svchost.exe")),
            kind: StartupKind::WindowsService,
            location_display: "SCM".to_string(),
            all_users: true,
            is_wow64: false,
            disabled: false,
            is_protected: true,
            registry_path: None,
            registry_value_name: None,
            shortcut_path: None,
            task_full_name: None,
            service_name: Some("AarSvc".to_string()),
            service_running: false,
            clsid: None,
            parent_app_id: None,
            parent_app_name: None,
        }];
        assign_startup_entries(&mut sys_apps, &mut svc_startup);
        assert!(!sys_apps[0].has_startups);
        assert!(svc_startup[0].parent_app_id.is_none());
    }
}
