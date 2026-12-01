//! Built-in Windows Registry tweak detection (equivalent to BCUninstaller's `ScriptHelper`).

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{read_reg_values_map, RegHive, RegView};

struct TweakDef {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    hive: RegHive,
    subkey: &'static str,
    value_name: &'static str,
    active_if_dword_eq: u32,
}

const TWEAKS: &[TweakDef] = &[
    TweakDef {
        id: "Tweak-StickyKeys",
        name: "Disable Sticky Keys Shortcut",
        description: "Accessibility keyboard shortcut prompt tweak",
        hive: RegHive::CurrentUser,
        subkey: r"Control Panel\Accessibility\StickyKeys",
        value_name: "Flags",
        active_if_dword_eq: 506,
    },
    TweakDef {
        id: "Tweak-MouseAcceleration",
        name: "Disable Enhanced Pointer Precision",
        description: "Mouse acceleration disabled in Control Panel",
        hive: RegHive::CurrentUser,
        subkey: r"Control Panel\Mouse",
        value_name: "MouseSpeed",
        active_if_dword_eq: 0,
    },
    TweakDef {
        id: "Tweak-StartBingSearch",
        name: "Disable Bing Web Search in Start Menu",
        description: "BingSearchEnabled = 0",
        hive: RegHive::CurrentUser,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Search",
        value_name: "BingSearchEnabled",
        active_if_dword_eq: 0,
    },
    TweakDef {
        id: "Tweak-ContentDeliverySilentApps",
        name: "Disable Silent Windows Store App Suggestions",
        description: "SilentInstalledAppsEnabled = 0",
        hive: RegHive::CurrentUser,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        value_name: "SilentInstalledAppsEnabled",
        active_if_dword_eq: 0,
    },
    TweakDef {
        id: "Tweak-GameDVR",
        name: "Disable Game Bar / GameDVR",
        description: "AppCaptureEnabled = 0",
        hive: RegHive::CurrentUser,
        subkey: r"SOFTWARE\Microsoft\Windows\CurrentVersion\GameDVR",
        value_name: "AppCaptureEnabled",
        active_if_dword_eq: 0,
    },
    TweakDef {
        id: "Tweak-WallpaperQuality",
        name: "Uncompressed JPEG Wallpaper Quality (100%)",
        description: "JPEGImportQuality = 100",
        hive: RegHive::CurrentUser,
        subkey: r"Control Panel\Desktop",
        value_name: "JPEGImportQuality",
        active_if_dword_eq: 100,
    },
];

pub fn discover_script_tweaks() -> Vec<AppEntry> {
    let mut out = Vec::new();
    for t in TWEAKS {
        let Some(vals) = read_reg_values_map(t.hive, t.subkey, RegView::Default) else {
            continue;
        };
        let is_active = vals
            .get(&t.value_name.to_ascii_lowercase())
            .and_then(|(_, v)| v.as_u32())
            == Some(t.active_if_dword_eq);
        if !is_active {
            continue;
        }

        let reg_path = format!(r"{}\{}", t.hive.prefix(), t.subkey);
        out.push(AppEntry {
            id: format!("Tweak::{}", t.id),
            raw_display_name: Some(t.name.to_string()),
            display_name: t.name.to_string(),
            publisher: "Windows Registry Tweak".to_string(),
            display_version: String::new(),
            install_date: None,
            estimated_size_kb: 0,
            install_location: None,
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: Some(t.description.to_string()),
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some(t.id.to_string()),
            registry_path: Some(reg_path),
            bundle_provider_key: None,
            rating_id: Some(t.id.to_string()),
            uninstaller_kind: UninstallerType::PowerShell,
            discovery_source: DiscoverySource::ScriptTweak,
            is_64_bit: MachineType::Unknown,
            certificate: CertificateStatus::Unknown,
            certificate_info: None,
            system_component: false,
            is_protected: false,
            is_registered: true,
            is_orphaned: false,
            is_update: false,
            is_script_tweak: true,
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
