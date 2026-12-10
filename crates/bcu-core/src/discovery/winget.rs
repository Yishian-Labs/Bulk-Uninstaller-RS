//! WinGet package discovery (extension beyond upstream BCUninstaller).
//! Uses `winget export` into a temp JSON file (or skips cleanly if WinGet is absent)
//! so package IDs are parsed cleanly without fragile console column-width heuristics.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use serde::Deserialize;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000 | 0x0000_4000;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WingetExport {
    #[serde(default)]
    sources: Vec<WingetSource>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WingetSource {
    #[serde(default)]
    packages: Vec<WingetPackage>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WingetPackage {
    package_identifier: String,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WingetInstalledPkg {
    pub package_id: String,
    pub version: String,
    pub publisher: String,
    pub display_name: String,
}

pub fn format_winget_display_name(pkg_id: &str) -> (String, String) {
    let parts: Vec<&str> = pkg_id.split('.').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 1 {
        return (String::new(), pkg_id.to_string());
    }
    let publisher = parts[0].to_string();
    let rest = &parts[1..];
    // Keep non-numeric product segments together with trailing version segments
    // e.g. `Python.Python.3.13` -> `Python 3.13`, `Microsoft.DotNet.DesktopRuntime.10` -> `DotNet DesktopRuntime 10`
    let display = rest.join(" ");
    (publisher, display)
}

/// Runs `winget export` into a temporary JSON file and returns all WinGet-known packages.
pub fn export_winget_packages() -> Vec<WingetInstalledPkg> {
    let temp_json = std::env::temp_dir().join(format!(
        "bcu_rs_winget_{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&temp_json);

    let status = Command::new("winget.exe")
        .args([
            "export",
            "-o",
            &temp_json.to_string_lossy(),
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let Ok(output) = status else {
        return Vec::new();
    };
    if !output.status.success() || !temp_json.is_file() {
        let _ = std::fs::remove_file(&temp_json);
        return Vec::new();
    }

    let parsed = std::fs::read_to_string(&temp_json)
        .ok()
        .and_then(|txt| serde_json::from_str::<WingetExport>(&txt).ok());
    let _ = std::fs::remove_file(&temp_json);

    let Some(export) = parsed else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for src in export.sources {
        for pkg in src.packages {
            let pkg_id = pkg.package_identifier.trim().to_string();
            if pkg_id.is_empty() {
                continue;
            }
            let (publisher, display_name) = format_winget_display_name(&pkg_id);
            out.push(WingetInstalledPkg {
                package_id: pkg_id,
                version: pkg.version.unwrap_or_default(),
                publisher,
                display_name,
            });
        }
    }
    out
}

pub fn discover_winget_apps() -> Vec<AppEntry> {
    export_winget_packages()
        .into_iter()
        .map(|pkg| {
            let pkg_id = pkg.package_id;
            let loud_cmd = format!(
                "winget.exe uninstall --id \"{pkg_id}\" --exact --accept-source-agreements"
            );
            let quiet_cmd = format!("{loud_cmd} --silent");

            AppEntry {
                id: format!("WinGet::{pkg_id}"),
                raw_display_name: Some(pkg.display_name.clone()),
                display_name: pkg.display_name,
                publisher: pkg.publisher,
                display_version: pkg.version,
                install_date: None,
                estimated_size_kb: 0,
                install_location: None,
                install_source: None,
                uninstall_string: Some(loud_cmd),
                quiet_uninstall_string: Some(quiet_cmd),
                uninstaller_full_filename: None,
                uninstaller_location: None,
                modify_path: None,
                display_icon: None,
                about_url: None,
                comment: Some(format!("WinGet Package ID: {pkg_id}")),
                custom_note: None,
                parent_key_name: None,
                registry_key_name: Some(pkg_id.clone()),
                registry_path: None,
                bundle_provider_key: None,
                rating_id: Some(format!("WinGet {pkg_id}")),
                uninstaller_kind: UninstallerType::WinGet,
                discovery_source: DiscoverySource::WinGet,
                is_64_bit: MachineType::Unknown,
                certificate: CertificateStatus::Unknown,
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
        })
        .collect()
}
