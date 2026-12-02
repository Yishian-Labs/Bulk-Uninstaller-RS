//! Parallel discovery pipeline orchestrating Registry, MSI, Store, Steam, Scoop,
//! Chocolatey, Oculus, WinGet, Windows Features, Windows Updates, Tweaks, and Portable scans.

pub mod chocolatey;
pub mod directory;
pub mod msi;
pub mod oculus;
pub mod registry;
pub mod scoop;
pub mod steam;
pub mod store;
pub mod tweaks;
pub mod windows_features;
pub mod windows_updates;
pub mod winget;

use crate::metadata::{enrich_final, enrich_preliminary};
use crate::model::{AppEntry, DiscoveryConfig, UninstallerType};
use std::collections::{HashMap, HashSet};
use std::path::Path;

fn norm_path(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn norm_alnum_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn merge_entry_into(base: &mut AppEntry, other: AppEntry) {
    if base.display_name.trim().is_empty() && !other.display_name.trim().is_empty() {
        base.display_name = other.display_name;
    }
    if base.publisher.trim().is_empty() && !other.publisher.trim().is_empty() {
        base.publisher = other.publisher;
    }
    if base.display_version.trim().is_empty() && !other.display_version.trim().is_empty() {
        base.display_version = other.display_version;
    }
    if base.install_date.is_none() {
        base.install_date = other.install_date;
    }
    if base.estimated_size_kb == 0 {
        base.estimated_size_kb = other.estimated_size_kb;
    }
    if base.install_location.is_none() {
        base.install_location = other.install_location;
    }
    if base.install_source.is_none() {
        base.install_source = other.install_source;
    }
    if base.uninstall_string.is_none() {
        base.uninstall_string = other.uninstall_string;
    }
    if base.quiet_uninstall_string.is_none() {
        base.quiet_uninstall_string = other.quiet_uninstall_string;
    }
    if base.about_url.is_none() {
        base.about_url = other.about_url;
    }
    if base.comment.is_none() {
        base.comment = other.comment;
    }
    if base.display_icon.is_none() {
        base.display_icon = other.display_icon;
    }
    if base.icon_bytes.is_none() {
        base.icon_bytes = other.icon_bytes;
    }
    if base.sorted_executables.is_empty() {
        base.sorted_executables = other.sorted_executables;
    }
    base.additional_junk_paths.extend(other.additional_junk_paths);
    if base.uninstaller_kind == UninstallerType::Unknown
        && other.uninstaller_kind != UninstallerType::Unknown
    {
        base.uninstaller_kind = other.uninstaller_kind;
    }
}

/// Hash-indexed result merger replacing BCU's O(N×M) scan.
fn merge_results(base: &mut Vec<AppEntry>, incoming: Vec<AppEntry>) {
    let mut by_rating: HashMap<String, usize> = HashMap::with_capacity(base.len());
    let mut by_loc: HashMap<String, usize> = HashMap::with_capacity(base.len());
    let mut by_name: HashMap<String, usize> = HashMap::with_capacity(base.len());

    for (idx, item) in base.iter().enumerate() {
        if let Some(rid) = item.rating_id.as_deref() {
            by_rating.entry(rid.to_ascii_lowercase()).or_insert(idx);
        }
        if let Some(loc) = item.install_location.as_deref() {
            by_loc.entry(norm_path(loc)).or_insert(idx);
        }
        let name_key = norm_alnum_name(&item.display_name_trimmed());
        if name_key.len() >= 3 {
            by_name.entry(name_key).or_insert(idx);
        }
    }

    for item in incoming {
        let can_name_match = |candidate_idx: usize| -> bool {
            if let (Some(r1), Some(r2)) = (
                base[candidate_idx].rating_id.as_deref(),
                item.rating_id.as_deref(),
            ) {
                if !r1.eq_ignore_ascii_case(r2) {
                    return false;
                }
            }
            match (
                base[candidate_idx].install_location.as_deref(),
                item.install_location.as_deref(),
            ) {
                (Some(a), Some(b)) => {
                    let na = norm_path(a);
                    let nb = norm_path(b);
                    na == nb
                        || na.starts_with(&format!("{nb}\\"))
                        || nb.starts_with(&format!("{na}\\"))
                }
                _ => true,
            }
        };

        let match_idx = item
            .rating_id
            .as_deref()
            .and_then(|r| by_rating.get(&r.to_ascii_lowercase()).copied())
            .filter(|&idx| can_name_match(idx))
            .or_else(|| {
                item.install_location
                    .as_deref()
                    .and_then(|p| by_loc.get(&norm_path(p)).copied())
            })
            .or_else(|| {
                let k = norm_alnum_name(&item.display_name_trimmed());
                (k.len() >= 4)
                    .then(|| by_name.get(&k).copied())
                    .flatten()
                    .filter(|&idx| can_name_match(idx))
            })
            .or_else(|| {
                let k_full = norm_alnum_name(&item.display_name);
                (k_full.len() >= 4)
                    .then(|| by_name.get(&k_full).copied())
                    .flatten()
                    .filter(|&idx| can_name_match(idx))
            });

        if let Some(idx) = match_idx {
            merge_entry_into(&mut base[idx], item);
        } else {
            let new_idx = base.len();
            if let Some(rid) = item.rating_id.as_deref() {
                by_rating.entry(rid.to_ascii_lowercase()).or_insert(new_idx);
            }
            if let Some(loc) = item.install_location.as_deref() {
                by_loc.entry(norm_path(loc)).or_insert(new_idx);
            }
            let name_key = norm_alnum_name(&item.display_name_trimmed());
            if name_key.len() >= 3 {
                by_name.entry(name_key).or_insert(new_idx);
            }
            base.push(item);
        }
    }
}

/// Full parallel application discovery pipeline matching BCUninstaller + WinGet.
pub fn discover_installed_apps(cfg: &DiscoveryConfig) -> Vec<AppEntry> {
    discover_installed_apps_with_startups(cfg).0
}

/// Discovery pipeline returning both enriched `AppEntry` list and linked fast startup entries
/// (`Run`/`RunOnce`, `StartupFolder`, `BHO`, `WindowsService`) so UI tabs open immediately.
pub fn discover_installed_apps_with_startups(
    cfg: &DiscoveryConfig,
) -> (Vec<AppEntry>, Vec<crate::startup::StartupEntryItem>) {
    discover_installed_apps_progressive(cfg, |_, _| {})
}

/// Two-stage discovery:
/// - Stage 1 emits fast registry/MSI/Store/Steam/Features/Startups results (~300-500ms),
/// - Stage 2 scans portable folders + runs full icon/size/Authenticode enrichment.
pub fn discover_installed_apps_progressive(
    cfg: &DiscoveryConfig,
    mut on_stage1: impl FnMut(Vec<AppEntry>, Vec<crate::startup::StartupEntryItem>),
) -> (Vec<AppEntry>, Vec<crate::startup::StartupEntryItem>) {
    let mut registry_entries = Vec::new();
    let mut msi_products = HashSet::new();
    let (mut b0, mut b1, mut b2, mut b3, mut b4, mut b5, mut b6, mut b7, mut b8) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );

    rayon::scope(|s| {
        s.spawn(|_| {
            if cfg.scan_registry {
                registry_entries = registry::discover_registry();
            }
        });
        s.spawn(|_| {
            msi_products = msi::enumerate_msi_products();
        });
        s.spawn(|_| {
            if cfg.scan_store_apps {
                b0 = store::discover_store_apps();
            }
        });
        s.spawn(|_| {
            if cfg.scan_steam {
                b1 = steam::discover_steam_apps();
            }
        });
        s.spawn(|_| {
            if cfg.scan_scoop {
                b2 = scoop::discover_scoop_apps();
            }
        });
        s.spawn(|_| {
            if cfg.scan_chocolatey {
                b3 = chocolatey::discover_chocolatey_apps();
            }
        });
        s.spawn(|_| {
            if cfg.scan_oculus {
                b4 = oculus::discover_oculus_apps();
            }
        });
        s.spawn(|_| {
            if cfg.scan_winget {
                b5 = winget::discover_winget_apps();
            }
        });
        s.spawn(|_| {
            if cfg.scan_win_features {
                b6 = windows_features::discover_windows_features();
            }
        });
        s.spawn(|_| {
            if cfg.scan_win_updates {
                b7 = windows_updates::discover_windows_updates();
            }
        });
        s.spawn(|_| {
            if cfg.scan_predefined {
                b8 = tweaks::discover_script_tweaks();
            }
        });
    });

    // Enrich registry + MSI first so InstallLocations are ready before portable scan
    msi::enrich_msi_entries(&mut registry_entries, &msi_products);
    enrich_preliminary(&mut registry_entries);

    // Deduplicate identical registry IDs
    let mut seen_ids = HashSet::with_capacity(registry_entries.len());
    registry_entries.retain(|e| seen_ids.insert(e.id.clone()));

    // Merge independent discovery sources (Store, Steam, Scoop, Choco, Oculus, WinGet, Features, Updates, Tweaks)
    for batch in [b0, b1, b2, b3, b4, b5, b6, b7, b8] {
        if !batch.is_empty() {
            merge_results(&mut registry_entries, batch);
        }
    }

    let info_cache = if cfg.cache_app_info {
        let cache = crate::cache::AppInfoCache::load(&crate::cache::AppInfoCache::default_path());
        cache.apply_to(&mut registry_entries);
        Some(cache)
    } else {
        None
    };

    // Link fast startup entries now so Stage 1 emits ready-to-render apps + startups!
    let mut startups = crate::startup::discover_fast_startups();
    crate::startup::assign_startup_entries(&mut registry_entries, &mut startups);
    registry_entries.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });
    on_stage1(registry_entries.clone(), startups.clone());

    // Portable directory scan using full known-location skip list
    let portable = directory::discover_portable_apps(&registry_entries, cfg);
    if !portable.is_empty() {
        merge_results(&mut registry_entries, portable);
        if let Some(cache) = info_cache.as_ref() {
            cache.apply_to(&mut registry_entries);
        }
    }

    // Final parallel metadata enrichment (PE arch, FileVersionInfo, Quiet args, Size, Icons, Certs)
    enrich_final(&mut registry_entries, cfg);

    if let Some(mut cache) = info_cache {
        cache.update_from(&registry_entries);
        cache.save(&crate::cache::AppInfoCache::default_path());
    }

    // Refresh startup links if portable scan added new apps
    crate::startup::assign_startup_entries(&mut registry_entries, &mut startups);

    registry_entries.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });

    (registry_entries, startups)
}
