//! Native in-process Steam library & `appmanifest_*.acf` discovery.
//! Replaces BCUninstaller's out-of-process `SteamHelper.exe`.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{
    format_file_creation_date, read_reg_values_map, RegHive, RegValue, RegView,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

fn locate_steam_root() -> Option<PathBuf> {
    for view in [RegView::Key32, RegView::Key64] {
        if let Some(vals) = read_reg_values_map(RegHive::LocalMachine, r"SOFTWARE\Valve\Steam", view)
        {
            if let Some((_, RegValue::String(p))) = vals.get("installpath") {
                let pb = PathBuf::from(p.trim());
                if pb.is_dir() {
                    return Some(pb);
                }
            }
        }
    }
    if let Some(vals) = read_reg_values_map(RegHive::CurrentUser, r"SOFTWARE\Valve\Steam", RegView::Default)
    {
        if let Some((_, RegValue::String(p))) = vals.get("steampath") {
            let pb = PathBuf::from(p.trim().replace('/', "\\"));
            if pb.is_dir() {
                return Some(pb);
            }
        }
    }
    None
}

/// Parses key-value pairs at section depth `1` (the direct children of `"AppState"` or top section)
/// or all pairs when `only_top_level` is false.
fn parse_vdf_kv_scoped(text: &str, max_depth: Option<usize>) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut depth = 0usize;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line == "{" {
            depth += 1;
            continue;
        }
        if line == "}" {
            depth = depth.saturating_sub(1);
            continue;
        }
        if max_depth.is_some_and(|md| depth > md) {
            continue;
        }
        let mut quotes = Vec::new();
        let mut in_q = false;
        let mut start = 0usize;
        let mut escaped = false;
        for (idx, ch) in line.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' && in_q {
                escaped = true;
                continue;
            }
            if ch == '"' {
                if !in_q {
                    in_q = true;
                    start = idx + 1;
                } else {
                    in_q = false;
                    quotes.push(line[start..idx].replace("\\\\", "\\"));
                }
            }
        }
        if quotes.len() >= 2 {
            pairs.push((quotes[0].to_ascii_lowercase(), quotes[1].clone()));
        }
    }
    pairs
}

fn collect_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_lib = |p: PathBuf| {
        let steamapps = if p.join("steamapps").is_dir() {
            p.join("steamapps")
        } else if p.join("SteamApps").is_dir() {
            p.join("SteamApps")
        } else {
            return;
        };
        if seen.insert(steamapps.to_string_lossy().to_ascii_lowercase()) {
            libs.push(steamapps);
        }
    };

    push_lib(steam_root.to_path_buf());

    for rel in [r"config\libraryfolders.vdf", r"steamapps\libraryfolders.vdf"] {
        let vdf_path = steam_root.join(rel);
        if let Ok(content) = std::fs::read_to_string(&vdf_path) {
            for (k, v) in parse_vdf_kv_scoped(&content, None) {
                if k == "path" || k.chars().all(|c| c.is_ascii_digit()) {
                    let candidate = PathBuf::from(v.trim());
                    if candidate.is_dir() {
                        push_lib(candidate);
                    }
                }
            }
        }
    }
    libs
}

pub fn discover_steam_apps() -> Vec<AppEntry> {
    let Some(steam_root) = locate_steam_root() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let steam_exe = steam_root.join("steam.exe");

    // Emit Steam client entry itself (like BCU's SteamFactory)
    let client_uninst = steam_root.join("uninstall.exe");
    out.push(AppEntry {
        id: "Steam::Client".to_string(),
        raw_display_name: Some("Steam".to_string()),
        display_name: "Steam".to_string(),
        publisher: "Valve Corporation".to_string(),
        display_version: String::new(),
        install_date: format_file_creation_date(&steam_root),
        estimated_size_kb: 700 * 1024,
        install_location: Some(steam_root.clone()),
        install_source: None,
        uninstall_string: client_uninst
            .is_file()
            .then(|| format!("\"{}\"", client_uninst.to_string_lossy())),
        quiet_uninstall_string: None,
        uninstaller_full_filename: client_uninst.is_file().then_some(client_uninst),
        uninstaller_location: Some(steam_root.clone()),
        modify_path: None,
        display_icon: steam_exe
            .is_file()
            .then(|| steam_exe.to_string_lossy().to_string()),
        about_url: Some("https://store.steampowered.com/".to_string()),
        comment: None,
        custom_note: None,
        parent_key_name: None,
        registry_key_name: Some("Steam".to_string()),
        registry_path: None,
        bundle_provider_key: None,
        rating_id: Some("Steam".to_string()),
        uninstaller_kind: UninstallerType::Nsis,
        discovery_source: DiscoverySource::Steam,
        is_64_bit: MachineType::X86,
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
        sorted_executables: steam_exe.is_file().then(|| vec![steam_exe.clone()]).unwrap_or_default(),
        additional_junk_paths: Vec::new(),
        icon_bytes: None,
    });

    for steamapps in collect_library_folders(&steam_root) {
        let Ok(rd) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let kv: HashMap<String, String> =
                parse_vdf_kv_scoped(&text, Some(1)).into_iter().collect();
            let Some(appid) = kv.get("appid").filter(|s| !s.is_empty()) else {
                continue;
            };
            let name = kv
                .get("name")
                .cloned()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Steam App {appid}"));
            let install_dir = kv
                .get("installdir")
                .map(|d| steamapps.join("common").join(d))
                .filter(|p| p.is_dir());
            let size_kb = kv
                .get("sizeondisk")
                .and_then(|s| s.parse::<u64>().ok())
                .map(|b| b / 1024)
                .unwrap_or(0);

            let mut junk_paths = vec![path.clone()];
            let dl_dir = steamapps.join("downloading").join(appid);
            if dl_dir.exists() {
                junk_paths.push(dl_dir);
            }
            let ws_dir = steamapps.join("workshop").join("content").join(appid);
            if ws_dir.exists() {
                junk_paths.push(ws_dir);
            }
            let shader_dir = steamapps.join("shadercache").join(appid);
            if shader_dir.exists() {
                junk_paths.push(shader_dir);
            }

            let rating_id = format!("Steam App {appid}");
            let loud_cmd = format!("steam://uninstall/{appid}");

            out.push(AppEntry {
                id: format!("Steam::{appid}"),
                raw_display_name: Some(name.clone()),
                display_name: name,
                publisher: String::new(),
                display_version: String::new(),
                install_date: install_dir.as_deref().and_then(format_file_creation_date),
                estimated_size_kb: size_kb,
                install_location: install_dir,
                install_source: Some(steamapps.clone()),
                uninstall_string: Some(loud_cmd),
                quiet_uninstall_string: None, // Silent Steam removal handled natively in Phase 3
                uninstaller_full_filename: None,
                uninstaller_location: Some(steam_root.clone()),
                modify_path: None,
                display_icon: steam_exe
                    .is_file()
                    .then(|| steam_exe.to_string_lossy().to_string()),
                about_url: Some(format!("https://store.steampowered.com/app/{appid}/")),
                comment: None,
                custom_note: None,
                parent_key_name: None,
                registry_key_name: Some(rating_id.clone()),
                registry_path: None,
                bundle_provider_key: None,
                rating_id: Some(rating_id),
                uninstaller_kind: UninstallerType::Steam,
                discovery_source: DiscoverySource::Steam,
                is_64_bit: MachineType::Unknown,
                certificate: CertificateStatus::Unknown,
                certificate_info: None,
                system_component: false,
                is_protected: false,
                is_registered: false,
                is_orphaned: true,
                is_update: false,
                is_script_tweak: false,
                is_valid: true,
                is_web_browser: false,
                has_startups: false,
                sorted_executables: Vec::new(),
                additional_junk_paths: junk_paths,
                icon_bytes: None,
            });
        }
    }

    out
}
