//! Native in-process Scoop app discovery reading `apps/*/current/{install.json,manifest.json}`
//! directly without spawning `powershell.exe`.

use crate::metadata::search_sorted_executables;
use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::format_file_creation_date;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Default)]
struct ScoopConfig {
    root_path: Option<String>,
    global_path: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ScoopInstallJson {
    architecture: Option<String>,
    bucket: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ScoopManifest {
    version: Option<String>,
    description: Option<String>,
    homepage: Option<String>,
}

fn find_scoop_roots() -> Vec<(PathBuf, bool)> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    let mut push_root = |p: PathBuf, is_global: bool| {
        if p.join("apps").is_dir() && seen.insert(p.to_string_lossy().to_ascii_lowercase()) {
            roots.push((p, is_global));
        }
    };

    if let Some(cfg_home) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join(".config")))
    {
        let cfg_file = cfg_home.join("scoop").join("config.json");
        if let Ok(text) = std::fs::read_to_string(cfg_file) {
            if let Ok(cfg) = serde_json::from_str::<ScoopConfig>(&text) {
                if let Some(r) = cfg.root_path {
                    push_root(PathBuf::from(r), false);
                }
                if let Some(g) = cfg.global_path {
                    push_root(PathBuf::from(g), true);
                }
            }
        }
    }

    if let Some(v) = std::env::var_os("SCOOP") {
        push_root(PathBuf::from(v), false);
    }
    if let Some(v) = std::env::var_os("SCOOP_GLOBAL") {
        push_root(PathBuf::from(v), true);
    }
    if let Some(u) = std::env::var_os("USERPROFILE") {
        push_root(PathBuf::from(u).join("scoop"), false);
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        push_root(PathBuf::from(pd).join("scoop"), true);
    }

    roots
}

fn find_scoop_ps1(roots: &[(PathBuf, bool)]) -> Option<PathBuf> {
    for (root, _) in roots {
        let p = root.join("shims").join("scoop.ps1");
        if p.is_file() {
            return Some(p);
        }
        let alt = root.join("apps").join("scoop").join("current").join("bin").join("scoop.ps1");
        if alt.is_file() {
            return Some(alt);
        }
    }
    None
}

pub fn discover_scoop_apps() -> Vec<AppEntry> {
    let roots = find_scoop_roots();
    if roots.is_empty() {
        return Vec::new();
    }
    let scoop_ps1 = find_scoop_ps1(&roots);
    let mut out = Vec::new();

    for (root, is_global) in &roots {
        let apps_dir = root.join("apps");
        let Ok(rd) = std::fs::read_dir(&apps_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let app_dir = entry.path();
            if !app_dir.is_dir() {
                continue;
            }
            let Some(app_name) = app_dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let current = app_dir.join("current");
            let target_dir = if current.is_dir() {
                current
            } else {
                continue;
            };

            let manifest: ScoopManifest = std::fs::read_to_string(target_dir.join("manifest.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            let install_info: ScoopInstallJson =
                std::fs::read_to_string(target_dir.join("install.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();

            let machine = match install_info.architecture.as_deref() {
                Some("64bit") => MachineType::X64,
                Some("32bit") => MachineType::X86,
                Some("arm64") => MachineType::Arm64,
                _ => MachineType::Unknown,
            };

            let global_flag = if *is_global { " --global" } else { "" };
            let uninstall_cmd = scoop_ps1.as_ref().map(|ps1| {
                format!(
                    "powershell.exe -NoProfile -ex unrestricted \"{}\" uninstall {app_name}{global_flag}",
                    ps1.to_string_lossy()
                )
            });

            let executables = search_sorted_executables(&target_dir, app_name);
            let display_icon = executables
                .first()
                .map(|p| p.to_string_lossy().to_string());

            let publisher = install_info
                .bucket
                .map(|b| format!("Scoop ({b})"))
                .unwrap_or_else(|| "Scoop".to_string());

            let is_scoop_self = app_name.eq_ignore_ascii_case("scoop");

            out.push(AppEntry {
                id: format!("Scoop::{}::{app_name}", if *is_global { "global" } else { "user" }),
                raw_display_name: Some(app_name.to_string()),
                display_name: app_name.to_string(),
                publisher,
                display_version: manifest.version.unwrap_or_default(),
                install_date: format_file_creation_date(&target_dir),
                estimated_size_kb: 0,
                install_location: Some(app_dir.clone()),
                install_source: Some(apps_dir.clone()),
                uninstall_string: uninstall_cmd.clone(),
                quiet_uninstall_string: uninstall_cmd,
                uninstaller_full_filename: scoop_ps1.clone(),
                uninstaller_location: scoop_ps1
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf),
                modify_path: None,
                display_icon,
                about_url: manifest.homepage,
                comment: manifest.description,
                custom_note: None,
                parent_key_name: None,
                registry_key_name: Some(format!("Scoop {app_name}")),
                registry_path: None,
                bundle_provider_key: None,
                rating_id: Some(format!("Scoop {app_name}")),
                uninstaller_kind: if is_scoop_self {
                    UninstallerType::PowerShell
                } else {
                    UninstallerType::Scoop
                },
                discovery_source: DiscoverySource::Scoop,
                is_64_bit: machine,
                certificate: CertificateStatus::Unknown,
                certificate_info: None,
                system_component: false,
                is_protected: false,
                is_registered: false,
                is_orphaned: false,
                is_update: false,
                is_script_tweak: false,
                is_valid: true,
                is_web_browser: false,
                has_startups: false,
                sorted_executables: executables,
                additional_junk_paths: Vec::new(),
                icon_bytes: None,
            });
        }
    }

    out
}
