//! Migration application discovery: shares `bcu-core`'s Registry & WinGet discovery
//! engines so `Bulk-Uninstaller-RS` avoids duplicate system scans when apps are already loaded.

use crate::discovery::registry::discover_registry;
use crate::discovery::winget::{export_winget_packages, WingetInstalledPkg};
use crate::metadata::extract_command_executable;
use crate::migration::config_backup::detect_config_locations;
use crate::migration::model::{AppSource, InstallMethod, InstalledApp};
use crate::migration::winget::{build_winget_lookup, norm_key};
use crate::model::{AppEntry, DiscoverySource};
use crate::win32::is_system_directory;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn is_safe_inferred_install_dir(dir: &Path) -> bool {
    let lc = dir
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    if lc.len() < 8 || !dir.is_dir() || is_system_directory(dir) {
        return false;
    }
    !matches!(
        lc.as_str(),
        "c:\\windows"
            | "c:\\windows\\system32"
            | "c:\\windows\\syswow64"
            | "c:\\program files"
            | "c:\\program files (x86)"
            | "c:\\programdata"
    ) && !lc.ends_with("\\appdata\\local\\programs")
        && !lc.ends_with("\\appdata\\local")
        && !lc.ends_with("\\appdata\\roaming")
}

fn resolve_install_location(app: &AppEntry) -> Option<PathBuf> {
    app.install_location
        .as_deref()
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .or_else(|| {
            app.display_icon
                .as_deref()
                .and_then(extract_command_executable)
                .and_then(|(p, _)| p.parent().map(Path::to_path_buf))
                .filter(|p| is_safe_inferred_install_dir(p))
        })
        .or_else(|| {
            app.uninstall_string
                .as_deref()
                .and_then(extract_command_executable)
                .and_then(|(p, _)| p.parent().map(Path::to_path_buf))
                .filter(|p| is_safe_inferred_install_dir(p))
        })
}

fn map_source(src: DiscoverySource, has_winget: bool) -> AppSource {
    if has_winget {
        return AppSource::WinGet;
    }
    match src {
        DiscoverySource::Registry | DiscoverySource::Msi | DiscoverySource::Steam | DiscoverySource::Oculus => {
            AppSource::Registry
        }
        DiscoverySource::StoreApp => AppSource::Store,
        DiscoverySource::Scoop => AppSource::Scoop,
        DiscoverySource::Chocolatey => AppSource::Chocolatey,
        DiscoverySource::WinGet => AppSource::WinGet,
        _ => AppSource::Unknown,
    }
}

fn is_migration_candidate(app: &AppEntry) -> bool {
    if app.system_component
        || app.is_update
        || app.parent_key_name.is_some()
        || app.is_script_tweak
        || app.display_name.trim().is_empty()
    {
        return false;
    }
    match app.discovery_source {
        DiscoverySource::Registry => app.raw_display_name.is_some(),
        DiscoverySource::Msi
        | DiscoverySource::Steam
        | DiscoverySource::Scoop
        | DiscoverySource::Chocolatey
        | DiscoverySource::Oculus => true,
        // Store / WindowsFeature / WindowsUpdate / Directory / WinGet are either not portable installers
        // or are matched cleanly via the WinGet package list below.
        _ => false,
    }
}

fn build_migration_apps(base_entries: &[AppEntry], winget_pkgs: &[WingetInstalledPkg]) -> Vec<InstalledApp> {
    let winget_lookup = build_winget_lookup(winget_pkgs);
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut matched_winget_ids: HashSet<String> = HashSet::new();

    // Filter + deduplicate candidates sequentially, then resolve install paths & config locations in parallel.
    let mut matched_candidates: Vec<(&AppEntry, Option<String>)> = Vec::new();
    for raw in base_entries {
        if !is_migration_candidate(raw) {
            continue;
        }
        let name_key = norm_key(&raw.display_name);
        if name_key.len() < 2 || !seen_names.insert(name_key.clone()) {
            continue;
        }

        let winget_id = winget_lookup
            .get(&name_key)
            .cloned()
            .or_else(|| {
                winget_pkgs
                    .iter()
                    .find(|p| {
                        let pk = norm_key(&p.package_id);
                        pk.ends_with(&name_key) || name_key.contains(&norm_key(&p.display_name))
                    })
                    .map(|p| p.package_id.clone())
            });

        if let Some(ref wid) = winget_id {
            matched_winget_ids.insert(wid.to_ascii_lowercase());
        }

        matched_candidates.push((raw, winget_id));
    }

    let mut apps: Vec<InstalledApp> = matched_candidates
        .par_iter()
        .map(|(raw, winget_id)| {
            let install_location = resolve_install_location(raw);
            let config_locations = detect_config_locations(&raw.display_name, &raw.publisher);
            let install_method = match winget_id {
                Some(wid) => InstallMethod::WinGet {
                    package_id: wid.clone(),
                },
                None => InstallMethod::Manual,
            };
            let id = raw
                .registry_key_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&raw.id)
                .to_string();

            InstalledApp {
                id,
                display_name: raw.display_name.clone(),
                publisher: raw.publisher.clone(),
                version: raw.display_version.clone(),
                source: map_source(raw.discovery_source, winget_id.is_some()),
                install_location,
                display_icon: raw.display_icon.clone(),
                uninstall_string: raw.uninstall_string.clone(),
                winget_id: winget_id.clone(),
                install_method,
                config_locations,
                selected: false,
            }
        })
        .collect();

    // Add unmatched WinGet packages in parallel
    let mut unmatched_wg: Vec<&WingetInstalledPkg> = Vec::new();
    for pkg in winget_pkgs {
        if matched_winget_ids.contains(&pkg.package_id.to_ascii_lowercase()) {
            continue;
        }
        let name_key = norm_key(&pkg.display_name);
        if !seen_names.insert(name_key) {
            continue;
        }
        unmatched_wg.push(pkg);
    }

    let extra_wg: Vec<InstalledApp> = unmatched_wg
        .par_iter()
        .map(|pkg| InstalledApp {
            id: pkg.package_id.clone(),
            display_name: pkg.display_name.clone(),
            publisher: pkg.publisher.clone(),
            version: pkg.version.clone(),
            source: AppSource::WinGet,
            install_location: None,
            display_icon: None,
            uninstall_string: None,
            winget_id: Some(pkg.package_id.clone()),
            install_method: InstallMethod::WinGet {
                package_id: pkg.package_id.clone(),
            },
            config_locations: detect_config_locations(&pkg.display_name, &pkg.publisher),
            selected: false,
        })
        .collect();
    apps.extend(extra_wg);

    apps.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });

    // Deduplicate by id just in case
    let mut seen_ids: HashSet<String> = HashSet::with_capacity(apps.len());
    apps.retain(|a| seen_ids.insert(a.id.to_ascii_lowercase()));
    apps
}

/// Scans installed applications from shared BCU Registry discovery + WinGet in parallel,
/// matches them to WinGet package IDs, and detects candidate config paths.
pub fn scan_installed_apps() -> Vec<InstalledApp> {
    let (reg_apps, winget_pkgs) = rayon::join(discover_registry, export_winget_packages);
    build_migration_apps(&reg_apps, &winget_pkgs)
}

/// Reuses an already-discovered `AppEntry` slice from `bcu-core` so Registry/Scoop/Chocolatey
/// scans are not duplicated when switching to the Migration tab.
pub fn scan_installed_apps_with_bcu(bcu_apps: &[AppEntry]) -> Vec<InstalledApp> {
    if bcu_apps.is_empty() {
        return scan_installed_apps();
    }

    let cached_winget: Vec<WingetInstalledPkg> = bcu_apps
        .iter()
        .filter(|a| a.discovery_source == DiscoverySource::WinGet)
        .filter_map(|a| {
            let pkg_id = a
                .registry_key_name
                .clone()
                .or_else(|| a.id.strip_prefix("WinGet::").map(str::to_string))?;
            Some(WingetInstalledPkg {
                package_id: pkg_id,
                version: a.display_version.clone(),
                publisher: a.publisher.clone(),
                display_name: a.display_name.clone(),
            })
        })
        .collect();

    let winget_pkgs = if cached_winget.is_empty() {
        export_winget_packages()
    } else {
        cached_winget
    };

    build_migration_apps(bcu_apps, &winget_pkgs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(name: &str, src: DiscoverySource) -> AppEntry {
        AppEntry {
            id: format!("{src:?}::{name}"),
            raw_display_name: Some(name.to_string()),
            display_name: name.to_string(),
            publisher: "Acme".to_string(),
            display_version: "1.2.3".to_string(),
            discovery_source: src,
            ..Default::default()
        }
    }

    #[test]
    fn test_build_migration_apps_reuses_bcu_and_filters_updates() {
        let mut sys = sample_entry("Runtime Component", DiscoverySource::Registry);
        sys.system_component = true;

        let mut upd = sample_entry("Security Update KB123456", DiscoverySource::Registry);
        upd.is_update = true;

        let mut git_bcu = sample_entry("Git", DiscoverySource::Registry);
        git_bcu.registry_key_name = Some("Git_is1".to_string());

        let scoop_app = sample_entry("ripgrep", DiscoverySource::Scoop);
        let feat = sample_entry("TelnetClient", DiscoverySource::WindowsFeature);

        let winget_pkgs = vec![
            WingetInstalledPkg {
                package_id: "Git.Git".to_string(),
                version: "2.47.0".to_string(),
                publisher: "Git".to_string(),
                display_name: "Git".to_string(),
            },
            WingetInstalledPkg {
                package_id: "7zip.7zip".to_string(),
                version: "24.08".to_string(),
                publisher: "7zip".to_string(),
                display_name: "7zip".to_string(),
            },
        ];

        let out = build_migration_apps(&[sys, upd, git_bcu, scoop_app, feat], &winget_pkgs);
        let names: Vec<&str> = out.iter().map(|a| a.display_name.as_str()).collect();
        assert!(!names.contains(&"Runtime Component"));
        assert!(!names.contains(&"Security Update KB123456"));
        assert!(!names.contains(&"TelnetClient"));
        assert!(names.contains(&"Git"));
        assert!(names.contains(&"ripgrep"));
        assert!(names.contains(&"7zip"));

        let git = out.iter().find(|a| a.display_name == "Git").unwrap();
        assert_eq!(git.id, "Git_is1");
        assert_eq!(git.winget_id.as_deref(), Some("Git.Git"));
        assert_eq!(git.source, AppSource::WinGet);

        let rg = out.iter().find(|a| a.display_name == "ripgrep").unwrap();
        assert_eq!(rg.source, AppSource::Scoop);
        assert_eq!(rg.install_method, InstallMethod::Manual);
    }
}
