//! Portable & unregistered software scanner (`DirectoryFactory` equivalent).

use crate::metadata::search_sorted_executables;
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
    "programs",
    "games",
    "game",
    "portable",
    "portableapplications",
    "portableprograms",
    "portablegames",
    "portableapps",
    "liberkey",
];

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
        .filter(|s| !s.is_empty() && !root_keys.iter().any(|rk| rk.contains(s)))
        .collect()
}

fn normalize_dir_key(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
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
                    if parent.parent().is_some() && !is_system_directory(parent) {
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

fn scan_dir_level(
    dir: &Path,
    level: usize,
    skip_dirs: &[String],
    out: &mut Vec<AppEntry>,
) {
    if level > 2 || is_system_directory(dir) {
        return;
    }
    let dir_key = normalize_dir_key(dir);
    if skip_dirs.iter().any(|s| dir_key == *s || dir_key.starts_with(&format!("{s}\\"))) {
        return;
    }

    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut exes = Vec::new();
    let mut subdirs = Vec::new();

    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                exes.push(p);
                if exes.len() > 40 {
                    // Guard against Windows/SDK/driver dump directories (matches BCU's > 40 rule)
                    return;
                }
            }
        } else if p.is_dir() {
            subdirs.push(p);
        }
    }

    if !exes.is_empty() && level > 0 {
        let folder_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Portable App")
            .to_string();
        let parent_name = dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        let sorted = search_sorted_executables(dir, &folder_name);
        let primary = sorted.first().or(exes.first());
        let vi = primary.and_then(|p| get_file_version_info(p));

        let display_name = vi
            .as_ref()
            .and_then(|v| v.product_name.clone().or_else(|| v.file_description.clone()))
            .filter(|s| s.len() >= 2)
            .unwrap_or_else(|| folder_name.clone());

        let publisher = vi
            .as_ref()
            .and_then(|v| v.company_name.clone())
            .unwrap_or_else(|| {
                if level > 1 {
                    parent_name
                } else {
                    String::new()
                }
            });

        let version = vi
            .as_ref()
            .and_then(|v| v.product_version.clone().or_else(|| v.file_version.clone()))
            .unwrap_or_default();

        out.push(AppEntry {
            id: format!("Portable::{dir_key}"),
            raw_display_name: Some(display_name.clone()),
            display_name,
            publisher,
            display_version: version,
            install_date: format_file_creation_date(dir),
            estimated_size_kb: 0,
            install_location: Some(dir.to_path_buf()),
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
            rating_id: Some(folder_name),
            uninstaller_kind: UninstallerType::SimpleDelete,
            discovery_source: DiscoverySource::Directory,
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
            sorted_executables: if sorted.is_empty() { exes } else { sorted },
            additional_junk_paths: Vec::new(),
            icon_bytes: None,
        });
        return;
    }

    if level < 2 {
        for sub in subdirs {
            scan_dir_level(&sub, level + 1, skip_dirs, out);
        }
    }
}

pub fn discover_portable_apps(existing: &[AppEntry], cfg: &DiscoveryConfig) -> Vec<AppEntry> {
    if !cfg.scan_drives {
        return Vec::new();
    }
    let roots = gather_scan_roots(existing, cfg);
    let skip_dirs = collect_known_skip_dirs(existing, &roots);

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
                    scan_dir_level(&p, 1, &skip_dirs, &mut local);
                }
            }
            local
        })
        .collect()
}
