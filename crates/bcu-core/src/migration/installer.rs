//! Silent background installer & manifest export/import orchestrator.

use crate::migration::config_backup::{backup_app_configs, restore_app_configs};
use crate::migration::model::{
    ConfigLocation, InstallMethod, InstalledApp, ManifestAppEntry, MigrationManifest, RestoreStage,
};
use crate::migration::winget::install_winget_silent;
use rayon::prelude::*;
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CREATE_NO_WINDOW: u32 = 0x0800_0000 | 0x0000_4000;

/// Builds a `MigrationManifest` from selected `InstalledApp`s and optionally
/// backs up their configurations into `<output_dir>/configs/`.
pub fn export_migration_bundle(
    apps: &[InstalledApp],
    output_dir: &Path,
    respect_original_path_default: bool,
    backup_configs: bool,
) -> anyhow::Result<PathBuf> {
    export_migration_bundle_with_progress(
        apps,
        output_dir,
        respect_original_path_default,
        backup_configs,
        |_, _, _| {},
    )
}

/// Same as `export_migration_bundle`, copying app configs in parallel and reporting progress.
pub fn export_migration_bundle_with_progress<F>(
    apps: &[InstalledApp],
    output_dir: &Path,
    respect_original_path_default: bool,
    backup_configs: bool,
    on_progress: F,
) -> anyhow::Result<PathBuf>
where
    F: Fn(usize, usize, &str) + Sync,
{
    std::fs::create_dir_all(output_dir)?;
    let configs_root = output_dir.join("configs");
    if backup_configs {
        std::fs::create_dir_all(&configs_root)?;
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let machine = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "UNKNOWN-PC".to_string());

    let selected: Vec<&InstalledApp> = apps.iter().filter(|a| a.selected).collect();
    let total = selected.len();

    let manifest_apps: Vec<ManifestAppEntry> = selected
        .iter()
        .map(|app| ManifestAppEntry {
            id: app.id.clone(),
            display_name: app.display_name.clone(),
            publisher: app.publisher.clone(),
            source_version: app.version.clone(),
            always_latest: true,
            install_method: app.install_method.clone(),
            original_install_path: app
                .install_location
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            custom_install_path: None,
            respect_original_path: respect_original_path_default,
            include_configs: backup_configs && !app.config_locations.is_empty(),
            config_locations: app.config_locations.clone(),
            selected: true,
        })
        .collect();

    if backup_configs && !selected.is_empty() {
        // Deduplicate config folders once before fanning out across rayon threads.
        let mut seen_rel: HashSet<String> = HashSet::new();
        let mut jobs: Vec<(String, Vec<ConfigLocation>)> = Vec::new();
        for app in &selected {
            let mut unique_cfgs = Vec::new();
            for cfg in &app.config_locations {
                if cfg.enabled && seen_rel.insert(cfg.bundle_rel_path.to_ascii_lowercase()) {
                    unique_cfgs.push(cfg.clone());
                }
            }
            jobs.push((app.display_name.clone(), unique_cfgs));
        }

        let done_ctr = AtomicUsize::new(0);
        jobs.par_iter().for_each(|(app_name, cfgs)| {
            if !cfgs.is_empty() {
                let _ = backup_app_configs(cfgs, &configs_root);
            }
            let done = done_ctr.fetch_add(1, Ordering::Relaxed) + 1;
            on_progress(done, total, app_name);
        });
    } else {
        on_progress(total, total, "");
    }

    let manifest = MigrationManifest {
        schema_version: MigrationManifest::CURRENT_SCHEMA,
        exported_at_epoch_secs: now,
        source_machine: machine,
        respect_original_path_default,
        path_remap_from: None,
        path_remap_to: None,
        apps: manifest_apps,
    };

    let manifest_path = output_dir.join("migration-manifest.json");
    let json = serde_json::to_string_pretty(&manifest)?;
    std::fs::write(&manifest_path, json)?;
    Ok(manifest_path)
}

/// Loads a `MigrationManifest` from disk.
pub fn load_manifest(path: &Path) -> anyhow::Result<MigrationManifest> {
    let txt = std::fs::read_to_string(path)?;
    let manifest: MigrationManifest = serde_json::from_str(&txt)?;
    Ok(manifest)
}

/// Computes the target install path for an entry, applying optional drive/prefix remapping.
pub fn resolve_target_install_path(
    entry: &ManifestAppEntry,
    manifest: &MigrationManifest,
) -> Option<PathBuf> {
    if let Some(custom) = entry.custom_install_path.as_deref() {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if !entry.respect_original_path {
        return None;
    }
    let orig = entry.original_install_path.as_deref()?.trim();
    if orig.is_empty() {
        return None;
    }
    if let (Some(from), Some(to)) = (
        manifest.path_remap_from.as_deref(),
        manifest.path_remap_to.as_deref(),
    ) {
        let from_t = from.trim();
        let to_t = to.trim();
        if !from_t.is_empty()
            && orig.len() >= from_t.len()
            && orig[..from_t.len()].eq_ignore_ascii_case(from_t)
        {
            let rest = &orig[from_t.len()..];
            return Some(PathBuf::from(format!("{to_t}{rest}")));
        }
    }
    Some(PathBuf::from(orig))
}

fn run_custom_silent_installer(installer_path: &str, silent_args: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(installer_path);
    cmd.args(silent_args).creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("exit code {:?}", out.status.code()))
    }
}

/// Executes silent installation + config restoration for all selected entries in `manifest`,
/// reporting live per-index `RestoreStage` updates via `on_progress`.
pub fn run_silent_restore<F>(
    manifest: &MigrationManifest,
    bundle_dir: &Path,
    mut on_progress: F,
) where
    F: FnMut(usize, RestoreStage),
{
    let configs_root = bundle_dir.join("configs");

    for (idx, entry) in manifest.apps.iter().enumerate() {
        if !entry.selected {
            on_progress(idx, RestoreStage::Skipped);
            continue;
        }

        on_progress(idx, RestoreStage::Installing);
        let target_loc = resolve_target_install_path(entry, manifest);

        let install_res = match &entry.install_method {
            InstallMethod::WinGet { package_id } => {
                install_winget_silent(package_id, target_loc.as_deref())
            }
            InstallMethod::CustomInstaller {
                installer_path,
                silent_args,
            } => run_custom_silent_installer(installer_path, silent_args),
            InstallMethod::Manual => {
                on_progress(idx, RestoreStage::Skipped);
                continue;
            }
        };

        if let Err(err) = install_res {
            on_progress(idx, RestoreStage::Failed(err));
            continue;
        }

        if entry.include_configs && !entry.config_locations.is_empty() && configs_root.is_dir() {
            on_progress(idx, RestoreStage::RestoringConfig);
            if let Err(err) = restore_app_configs(&entry.config_locations, &configs_root) {
                on_progress(
                    idx,
                    RestoreStage::Failed(format!("installed, config restore failed: {err}")),
                );
                continue;
            }
        }

        on_progress(idx, RestoreStage::Done);
    }
}
