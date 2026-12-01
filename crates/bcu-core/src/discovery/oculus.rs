//! Native in-process Oculus / Meta Quest PC app discovery.
//! Replaces `OculusHelper.exe` and uses `GetVolumePathNamesForVolumeNameW` instead of WMI.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{
    enum_reg_subkeys, format_file_creation_date, read_reg_values_map, resolve_volume_guid_path,
    RegHive, RegValue, RegView,
};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OculusManifest {
    #[serde(default)]
    canonical_name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    is_core: bool,
    #[serde(default)]
    launch_file: String,
}

fn collect_oculus_library_roots() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_lib = |raw: &str| {
        if let Some(resolved) = resolve_volume_guid_path(raw) {
            if resolved.is_dir() && seen.insert(resolved.to_string_lossy().to_ascii_lowercase()) {
                libs.push(resolved);
            }
        }
    };

    for view in [RegView::Key64, RegView::Key32] {
        if let Some(vals) = read_reg_values_map(
            RegHive::LocalMachine,
            r"SOFTWARE\Oculus VR, LLC\Oculus",
            view,
        ) {
            if let Some((_, RegValue::String(base))) = vals.get("base") {
                let sw = PathBuf::from(base.trim()).join("Software");
                if sw.is_dir() {
                    push_lib(&sw.to_string_lossy());
                }
            }
        }
    }

    for sid in enum_reg_subkeys(RegHive::Users, "", RegView::Default) {
        let libs_key = format!(r"{sid}\Software\Oculus VR, LLC\Oculus\Libraries");
        for lib_guid in enum_reg_subkeys(RegHive::Users, &libs_key, RegView::Default) {
            let sub = format!(r"{libs_key}\{lib_guid}");
            if let Some(vals) = read_reg_values_map(RegHive::Users, &sub, RegView::Default) {
                if let Some((_, RegValue::String(p))) = vals.get("path") {
                    push_lib(p);
                }
            }
        }
    }
    libs
}

pub fn discover_oculus_apps() -> Vec<AppEntry> {
    let mut out = Vec::new();
    for lib_root in collect_oculus_library_roots() {
        let manifests_dir = lib_root.join("Manifests");
        let Ok(rd) = std::fs::read_dir(&manifests_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_str::<OculusManifest>(&text) else {
                continue;
            };
            if manifest.canonical_name.trim().is_empty() {
                continue;
            }
            let install_dir = lib_root.join("Software").join(&manifest.canonical_name);
            let launch_exe = if manifest.launch_file.is_empty() {
                None
            } else {
                let candidate = install_dir.join(manifest.launch_file.replace('/', "\\"));
                candidate.is_file().then_some(candidate)
            };

            out.push(AppEntry {
                id: format!("Oculus::{}", manifest.canonical_name),
                raw_display_name: Some(manifest.canonical_name.clone()),
                display_name: manifest.canonical_name.replace('-', " "),
                publisher: String::new(),
                display_version: manifest.version,
                install_date: format_file_creation_date(&install_dir),
                estimated_size_kb: 0,
                install_location: install_dir.is_dir().then_some(install_dir),
                install_source: Some(lib_root.clone()),
                uninstall_string: None,
                quiet_uninstall_string: None,
                uninstaller_full_filename: None,
                uninstaller_location: None,
                modify_path: None,
                display_icon: launch_exe
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string()),
                about_url: None,
                comment: None,
                custom_note: None,
                parent_key_name: None,
                registry_key_name: Some(manifest.canonical_name.clone()),
                registry_path: None,
                bundle_provider_key: None,
                rating_id: Some(manifest.canonical_name),
                uninstaller_kind: UninstallerType::Oculus,
                discovery_source: DiscoverySource::Oculus,
                is_64_bit: MachineType::Unknown,
                certificate: CertificateStatus::Unknown,
                certificate_info: None,
                system_component: manifest.is_core,
                is_protected: manifest.is_core,
                is_registered: false,
                is_orphaned: true,
                is_update: false,
                is_script_tweak: false,
                is_valid: true,
                is_web_browser: false,
                has_startups: false,
                sorted_executables: launch_exe.into_iter().collect(),
                additional_junk_paths: vec![path],
                icon_bytes: None,
            });
        }
    }
    out
}
