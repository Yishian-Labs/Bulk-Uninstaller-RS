//! Windows Optional Features discovery via `Dism.exe /online /get-features /format:table`
//! (faster and avoids WMI `Win32_OptionalFeature` DCOM overhead).

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn discover_windows_features() -> Vec<AppEntry> {
    let Ok(output) = Command::new("Dism.exe")
        .args(["/online", "/get-features", "/format:table"])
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

        let loud = format!(
            "Dism.exe /norestart /online /disable-feature /featurename=\"{feature_name}\""
        );
        let quiet = format!(
            "Dism.exe /norestart /quiet /online /disable-feature /featurename=\"{feature_name}\""
        );

        out.push(AppEntry {
            id: format!("WinFeature::{feature_name}"),
            raw_display_name: Some(feature_name.to_string()),
            display_name: feature_name.to_string(),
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
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some(feature_name.to_string()),
            registry_path: None,
            bundle_provider_key: None,
            rating_id: Some(format!("WindowsFeature_{feature_name}")),
            uninstaller_kind: UninstallerType::WindowsFeature,
            discovery_source: DiscoverySource::WindowsFeature,
            is_64_bit: MachineType::Unknown,
            certificate: CertificateStatus::Verified,
            certificate_info: None,
            system_component: true,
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
        });
    }
    out
}
