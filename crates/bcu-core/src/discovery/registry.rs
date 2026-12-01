//! ARP Registry discovery (`HKLM` 64/32 + `HKCU`) with indirect MUI resolution.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{
    enum_reg_subkeys, read_reg_values_map, resolve_indirect_string, RegHive, RegValue, RegView,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;

const UNINSTALL_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

fn get_fuzzy<'a>(map: &'a HashMap<String, (String, RegValue)>, key: &str) -> Option<&'a RegValue> {
    let key_lc = key.to_ascii_lowercase();
    if let Some((_, val)) = map.get(&key_lc) {
        return Some(val);
    }
    map.iter()
        .find(|(k, _)| k.starts_with(&key_lc))
        .map(|(_, (_, v))| v)
}

fn clean_path_str(raw: &str) -> Option<PathBuf> {
    let cleaned = raw.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(PathBuf::from(cleaned))
    }
}

fn looks_like_guid(s: &str) -> bool {
    let t = s.trim();
    t.len() == 38
        && t.starts_with('{')
        && t.ends_with('}')
        && t.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '-'))
}

fn extract_guid_from_str(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'{' && i + 38 <= bytes.len() && bytes[i + 37] == b'}' {
            let cand = &s[i..i + 38];
            if looks_like_guid(cand) {
                return Some(cand.to_ascii_uppercase());
            }
        }
    }
    None
}

fn detect_initial_kind(
    key_name: &str,
    map: &HashMap<String, (String, RegValue)>,
    uninstall_str: Option<&str>,
    bundle_guid: Option<&str>,
) -> UninstallerType {
    if get_fuzzy(map, "WindowsInstaller").and_then(RegValue::as_u32) == Some(1) {
        return UninstallerType::Msiexec;
    }
    if map.keys().any(|k| k.contains("inno setup:")) {
        return UninstallerType::InnoSetup;
    }
    if key_name.starts_with("Steam App ") {
        return UninstallerType::Steam;
    }
    if uninstall_str.is_none() && bundle_guid.is_some() {
        return UninstallerType::Msiexec;
    }
    UninstallerType::Unknown
}

fn scan_registry_root(hive: RegHive, view: RegView, machine: MachineType) -> Vec<AppEntry> {
    let subkeys = enum_reg_subkeys(hive, UNINSTALL_PATH, view);
    subkeys
        .into_par_iter()
        .filter_map(|key_name| {
            let full_subkey = format!(r"{UNINSTALL_PATH}\{key_name}");
            let map = read_reg_values_map(hive, &full_subkey, view)?;

            let raw_display_name = get_fuzzy(&map, "DisplayName")
                .and_then(RegValue::as_str)
                .map(resolve_indirect_string);
            let uninstall_string = get_fuzzy(&map, "UninstallString")
                .and_then(RegValue::as_str)
                .map(str::to_string);
            let quiet_uninstall_string = get_fuzzy(&map, "QuietUninstallString")
                .and_then(RegValue::as_str)
                .map(str::to_string);

            let display_name = match raw_display_name.as_ref() {
                Some(name) => name.clone(),
                None if uninstall_string.is_some() || quiet_uninstall_string.is_some() => {
                    key_name.clone()
                }
                None => return None,
            };

            let publisher = get_fuzzy(&map, "Publisher")
                .and_then(RegValue::as_str)
                .map(resolve_indirect_string)
                .unwrap_or_default();
            let display_version = get_fuzzy(&map, "DisplayVersion")
                .and_then(RegValue::as_str)
                .unwrap_or("")
                .to_string();
            let install_date = get_fuzzy(&map, "InstallDate")
                .and_then(RegValue::as_str)
                .map(str::to_string);
            let estimated_size_kb = get_fuzzy(&map, "EstimatedSize")
                .and_then(RegValue::as_u32)
                .map(u64::from)
                .unwrap_or(0);
            let install_location = get_fuzzy(&map, "InstallLocation")
                .and_then(RegValue::as_str)
                .and_then(clean_path_str);
            let install_source = get_fuzzy(&map, "InstallSource")
                .and_then(RegValue::as_str)
                .and_then(clean_path_str);
            let modify_path = get_fuzzy(&map, "ModifyPath")
                .and_then(RegValue::as_str)
                .map(str::to_string);
            let display_icon = get_fuzzy(&map, "DisplayIcon")
                .and_then(RegValue::as_str)
                .map(str::to_string);
            let about_url = get_fuzzy(&map, "URLInfoAbout")
                .or_else(|| get_fuzzy(&map, "URLUpdateInfo"))
                .or_else(|| get_fuzzy(&map, "HelpLink"))
                .and_then(RegValue::as_str)
                .map(str::to_string);
            let comment = get_fuzzy(&map, "Comments")
                .and_then(RegValue::as_str)
                .map(resolve_indirect_string);
            let parent_key_name = get_fuzzy(&map, "ParentKeyName")
                .and_then(RegValue::as_str)
                .map(str::to_string);
            let release_type = get_fuzzy(&map, "ReleaseType")
                .and_then(RegValue::as_str)
                .unwrap_or("");
            let default_val = map.get("").and_then(|(_, v)| v.as_str()).unwrap_or("");
            let system_component =
                get_fuzzy(&map, "SystemComponent").and_then(RegValue::as_u32) == Some(1);
            let is_protected = get_fuzzy(&map, "NoRemove").and_then(RegValue::as_u32) == Some(1);
            let is_update = parent_key_name.is_some()
                || release_type.to_ascii_lowercase().contains("update")
                || release_type.to_ascii_lowercase().contains("hotfix")
                || (default_val.starts_with("KB") && default_val.len() >= 6);

            let effective_uninstall = uninstall_string.or_else(|| quiet_uninstall_string.clone());

            let bundle_provider_key = get_fuzzy(&map, "BundleProviderKey")
                .and_then(RegValue::as_str)
                .and_then(extract_guid_from_str)
                .or_else(|| {
                    if looks_like_guid(&key_name) {
                        Some(key_name.to_ascii_uppercase())
                    } else {
                        effective_uninstall.as_deref().and_then(extract_guid_from_str)
                    }
                });

            let uninstaller_kind = detect_initial_kind(
                &key_name,
                &map,
                effective_uninstall.as_deref(),
                bundle_provider_key.as_deref(),
            );

            let full_reg_path = format!(r"{}\{}", hive.prefix(), full_subkey);

            Some(AppEntry {
                id: format!("{machine:?}::{full_reg_path}"),
                raw_display_name,
                display_name,
                publisher,
                display_version,
                install_date,
                estimated_size_kb,
                install_location,
                install_source,
                uninstall_string: effective_uninstall,
                quiet_uninstall_string,
                uninstaller_full_filename: None,
                uninstaller_location: None,
                modify_path,
                display_icon,
                about_url,
                comment,
                custom_note: None,
                parent_key_name,
                registry_key_name: Some(key_name.clone()),
                registry_path: Some(full_reg_path),
                bundle_provider_key,
                rating_id: Some(key_name),
                uninstaller_kind,
                discovery_source: DiscoverySource::Registry,
                is_64_bit: machine,
                certificate: CertificateStatus::Unknown,
                certificate_info: None,
                system_component,
                is_protected,
                is_registered: true,
                is_orphaned: false,
                is_update,
                is_script_tweak: false,
                is_valid: true,
                is_web_browser: false,
                has_startups: false,
                sorted_executables: Vec::new(),
                additional_junk_paths: Vec::new(),
                icon_bytes: None,
            })
        })
        .collect()
}

pub fn discover_registry() -> Vec<AppEntry> {
    let roots = [
        (RegHive::LocalMachine, RegView::Key64, MachineType::X64),
        (RegHive::LocalMachine, RegView::Key32, MachineType::X86),
        (RegHive::CurrentUser, RegView::Default, MachineType::Unknown),
    ];

    roots
        .par_iter()
        .flat_map(|&(hive, view, machine)| scan_registry_root(hive, view, machine))
        .collect()
}
