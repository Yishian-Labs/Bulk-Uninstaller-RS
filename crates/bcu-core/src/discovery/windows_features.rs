//! Windows Optional Features discovery matching BCU `WindowsFeatureFactory`
//! (`Win32_OptionalFeature` friendly Caption + Dism.exe fallback, with `system_component = false`).

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

fn query_wmi_features() -> Vec<(String, String, Option<String>)> {
    let ps = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-CimInstance Win32_OptionalFeature -Filter 'InstallState=1' | ForEach-Object { $c=if($_.Caption){$_.Caption}else{$_.Name}; $d=($_.Description -replace '[\\r\\n]+',' '); Write-Output \"$($_.Name)|$c|$d\" }";
    let Ok(output) = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut rows = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(3, '|');
        let Some(name) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let caption = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        let desc = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        rows.push((name.to_string(), caption.to_string(), desc));
    }
    rows
}

fn query_dism_fallback() -> Vec<(String, String, Option<String>)> {
    let Ok(output) = Command::new("Dism.exe")
        .args(["/online", "/get-features", "/format:table"])
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut rows = Vec::new();
    for line in stdout.lines() {
        let Some((left, right)) = line.split_once('|') else {
            continue;
        };
        let feature_name = left.trim();
        let state = right.trim();
        if feature_name.is_empty()
            || feature_name.eq_ignore_ascii_case("Feature Name")
            || feature_name.starts_with('-')
            || !state.eq_ignore_ascii_case("Enabled")
        {
            continue;
        }
        rows.push((feature_name.to_string(), feature_name.to_string(), None));
    }
    rows
}

pub fn discover_windows_features() -> Vec<AppEntry> {
    let rows = {
        let wmi = query_wmi_features();
        if wmi.is_empty() {
            query_dism_fallback()
        } else {
            wmi
        }
    };

    rows.into_iter()
        .map(|(feature_name, display_name, desc)| {
            let loud = format!(
                "Dism.exe /norestart /online /disable-feature /featurename:\"{feature_name}\""
            );
            let quiet = format!(
                "Dism.exe /norestart /quiet /online /disable-feature /featurename:\"{feature_name}\""
            );

            AppEntry {
                id: format!("WinFeature::{feature_name}"),
                raw_display_name: Some(display_name.clone()),
                display_name,
                publisher: "Microsoft Corporation".to_string(),
                display_version: String::new(),
                install_date: None,
                estimated_size_kb: 0,
                install_location: None,
                install_source: None,
                uninstall_string: Some(loud),
                quiet_uninstall_string: Some(quiet),
                uninstaller_full_filename: None,
                uninstaller_location: None,
                modify_path: None,
                display_icon: None,
                about_url: None,
                comment: desc,
                custom_note: None,
                parent_key_name: None,
                registry_key_name: Some(feature_name.clone()),
                registry_path: None,
                bundle_provider_key: None,
                rating_id: Some(format!("WindowsFeature_{feature_name}")),
                uninstaller_kind: UninstallerType::WindowsFeature,
                discovery_source: DiscoverySource::WindowsFeature,
                is_64_bit: MachineType::Unknown,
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
        })
        .collect()
}
