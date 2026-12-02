//! Portable & unregistered software scanner (`DirectoryFactory`, `AppExecutablesSearcher`,
//! and `ExecutableAttributeExtractor` 1:1 parity).

use crate::metadata::{
    is_binary_subdir, is_iso_lang_dir, pick_bcu_exe_display_name, search_sorted_executables,
};
use crate::model::{
    AppEntry, CertificateStatus, DiscoveryConfig, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{
    format_file_creation_date, get_file_version_info, is_system_directory, list_drive_roots,
    program_files_dirs,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const PORTABLE_ROOT_NAMES: &[&str] = &[
    "apps",
    "app",
    "applications",
    "application files",
    "programs",
    "program",
    "games",
    "game",
    "game files",
    "portable",
    "portableapplications",
    "portableprograms",
    "portablegames",
    "portableapps",
    "liberkey",
];

fn normalize_dir_key(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn known_folder_keys() -> Vec<String> {
    let mut keys = Vec::new();
    for var in [
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "USERPROFILE",
        "PUBLIC",
    ] {
        if let Some(val) = std::env::var_os(var) {
            let p = PathBuf::from(val);
            keys.push(normalize_dir_key(&p));
            for sub in ["Programs", "Desktop", "Documents", "Downloads", "Start Menu"] {
                keys.push(normalize_dir_key(&p.join(sub)));
            }
        }
    }
    keys
}

fn infer_pf_machine_type(path: &Path) -> MachineType {
    let lc = normalize_dir_key(path);
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        let p = normalize_dir_key(&PathBuf::from(pf86));
        if lc == p || lc.starts_with(&format!("{p}\\")) {
            return MachineType::X86;
        }
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(pf64) = std::env::var_os(var) {
            let p = normalize_dir_key(&PathBuf::from(pf64));
            if lc == p || lc.starts_with(&format!("{p}\\")) {
                return MachineType::X64;
            }
        }
    }
    MachineType::Unknown
}

fn collect_known_skip_dirs(existing: &[AppEntry], roots: &[PathBuf]) -> Vec<String> {
    let mut skip = HashSet::with_capacity(existing.len() * 3);
    for e in existing {
        if let Some(p) = e.install_location.as_deref() {
            skip.insert(normalize_dir_key(p));
        }
        if let Some(p) = e.uninstaller_location.as_deref() {
            skip.insert(normalize_dir_key(p));
        }
        if let Some(di) = e.display_icon.as_deref() {
            if let Some((icon_exe, _)) = crate::metadata::extract_command_executable(di) {
                if let Some(parent) = icon_exe.parent() {
                    skip.insert(normalize_dir_key(parent));
                }
            }
        }
    }
    let root_keys: Vec<String> = roots.iter().map(|r| normalize_dir_key(r)).collect();
    skip.into_iter()
        .filter(|s| {
            !s.is_empty()
                && s.len() > 3
                && !root_keys
                    .iter()
                    .any(|rk| rk == s || rk.starts_with(&format!("{s}\\")))
        })
        .collect()
}

fn gather_scan_roots(existing: &[AppEntry], cfg: &DiscoveryConfig) -> Vec<PathBuf> {
    let mut roots = program_files_dirs(true);
    let mut seen: HashSet<String> = roots.iter().map(|p| normalize_dir_key(p)).collect();

    for custom in &cfg.custom_program_dirs {
        if custom.is_dir() && seen.insert(normalize_dir_key(custom)) {
            roots.push(custom.clone());
        }
    }

    if cfg.folders_auto_detect {
        // Parent directories containing >= 2 existing app InstallLocations
        let mut parent_counts: HashMap<String, (PathBuf, usize)> = HashMap::new();
        for e in existing {
            if let Some(loc) = e.install_location.as_deref() {
                if let Some(parent) = loc.parent() {
                    if parent.parent().is_some()
                        && !is_system_directory(parent)
                        && !parent
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(r"\common files")
                    {
                        let key = normalize_dir_key(parent);
                        parent_counts
                            .entry(key)
                            .and_modify(|(_, c)| *c += 1)
                            .or_insert_with(|| (parent.to_path_buf(), 1));
                    }
                }
            }
        }
        for (key, (path, count)) in parent_counts {
            if count >= 2 && path.is_dir() && seen.insert(key) {
                roots.push(path);
            }
        }

        // Known portable folder names at root of fixed / removable drives
        for drive in list_drive_roots(cfg.folders_scan_removable) {
            if let Ok(rd) = std::fs::read_dir(&drive) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_dir() {
                        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                            if PORTABLE_ROOT_NAMES.contains(&name.to_ascii_lowercase().as_str())
                                && seen.insert(normalize_dir_key(&p))
                            {
                                roots.push(p);
                            }
                        }
                    }
                }
            }
        }
    }

    roots
}

fn is_valid_exe_file(p: &Path) -> bool {
    p.is_file()
        && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && !p
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("7z.exe"))
}

fn scan_dir_level(
    dir: &Path,
    level: usize,
    skip_dirs: &[String],
    known_folders: &[String],
    out: &mut Vec<AppEntry>,
) {
    // Matches BCU DirectoryFactory: level 0 is the direct subfolder of a Program Files root,
    // recursing up to level 2.
    if level > 2 || is_system_directory(dir) {
        return;
    }
    let dir_key = normalize_dir_key(dir);
    if skip_dirs
        .iter()
        .any(|s| dir_key == *s || dir_key.starts_with(&format!("{s}\\")))
    {
        return;
    }

    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut exes = Vec::new();
    let mut bin_subdirs = Vec::new();
    let mut other_subdirs = Vec::new();
    let mut maybe_subdirs = Vec::new();

    for entry in rd.flatten() {
        let p = entry.path();
        if is_valid_exe_file(&p) {
            exes.push(p);
            if exes.len() > 40 {
                return;
            }
        } else if p.is_dir() {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if is_binary_subdir(name) {
                bin_subdirs.push(p.clone());
                if let Ok(sub_rd) = std::fs::read_dir(&p) {
                    for sub_ent in sub_rd.flatten() {
                        let sp = sub_ent.path();
                        if is_valid_exe_file(&sp) {
                            exes.push(sp);
                            if exes.len() > 40 {
                                return;
                            }
                        }
                    }
                }
            } else if !is_iso_lang_dir(name) {
                if name.chars().count() > 3 {
                    other_subdirs.push(p);
                } else {
                    maybe_subdirs.push(p);
                }
            }
        }
    }

    if exes.is_empty() && bin_subdirs.is_empty() {
        other_subdirs.extend(maybe_subdirs);
    }

    let is_known = known_folders.iter().any(|k| k == &dir_key);
    if is_known || (exes.is_empty() && bin_subdirs.is_empty()) {
        if level < 2 {
            for sub in other_subdirs {
                scan_dir_level(&sub, level + 1, skip_dirs, known_folders, out);
            }
        }
        return;
    }

    if !exes.is_empty() {
        let dir_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Portable App")
            .to_string();

        // BCU DirectoryFactory lines 231-243: fold bin/x64/app subdirs up to parent when level > 0.
        let (install_dir, folder_raw_name, mut publisher) =
            if level > 0 && is_binary_subdir(&dir_name) {
                if let Some(parent) = dir.parent() {
                    let pname = parent
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&dir_name)
                        .to_string();
                    (parent.to_path_buf(), pname, String::new())
                } else {
                    (dir.to_path_buf(), dir_name.clone(), String::new())
                }
            } else {
                let pub_name = if level > 0 {
                    dir.parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string()
                } else {
                    String::new()
                };
                (dir.to_path_buf(), dir_name.clone(), pub_name)
            };

        let install_key = normalize_dir_key(&install_dir);
        if skip_dirs
            .iter()
            .any(|s| install_key == *s || install_key.starts_with(&format!("{s}\\")))
        {
            return;
        }

        let sorted = search_sorted_executables(&install_dir, &folder_raw_name);
        let sorted_final = if sorted.is_empty() { exes } else { sorted };
        let primary = sorted_final.first();
        let vi = primary.and_then(|p| get_file_version_info(p));

        let display_name = vi
            .as_ref()
            .and_then(|v| {
                pick_bcu_exe_display_name(
                    v.file_description.as_deref(),
                    v.product_name.as_deref(),
                )
            })
            .filter(|s| s.len() >= 2)
            .unwrap_or_else(|| folder_raw_name.clone());

        if let Some(company) = vi
            .as_ref()
            .and_then(|v| v.company_name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            publisher = company.to_string();
        }

        let version = vi
            .as_ref()
            .and_then(|v| v.product_version.clone().or_else(|| v.file_version.clone()))
            .unwrap_or_default();

        out.push(AppEntry {
            id: format!("Portable::{install_key}"),
            raw_display_name: Some(display_name.clone()),
            display_name,
            publisher,
            display_version: version,
            install_date: format_file_creation_date(&install_dir),
            estimated_size_kb: 0,
            install_location: Some(install_dir.clone()),
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon: primary.map(|p| p.to_string_lossy().to_string()),
            about_url: None,
            comment: vi.and_then(|v| v.comments),
            custom_note: None,
            parent_key_name: None,
            registry_key_name: None,
            registry_path: None,
            bundle_provider_key: None,
            rating_id: Some(folder_raw_name),
            uninstaller_kind: UninstallerType::SimpleDelete,
            discovery_source: DiscoverySource::Directory,
            is_64_bit: infer_pf_machine_type(&install_dir),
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
            sorted_executables: sorted_final,
            additional_junk_paths: Vec::new(),
            icon_bytes: None,
        });
    }
}

pub fn discover_portable_apps(existing: &[AppEntry], cfg: &DiscoveryConfig) -> Vec<AppEntry> {
    if !cfg.scan_drives {
        return Vec::new();
    }
    let roots = gather_scan_roots(existing, cfg);
    let skip_dirs = collect_known_skip_dirs(existing, &roots);
    let known_folders = known_folder_keys();

    roots
        .into_par_iter()
        .flat_map(|root| {
            let mut local = Vec::new();
            let Ok(rd) = std::fs::read_dir(&root) else {
                return local;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    scan_dir_level(&p, 0, &skip_dirs, &known_folders, &mut local);
                }
            }
            local
        })
        .collect()
}
