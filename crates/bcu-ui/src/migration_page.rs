//! Integrated Application Migration tab in Bulk-Uninstaller-RS:
//! Virtualized Analyze & Export (WinGet matching + parallel config backup)
//! and Silent Background Restore, sharing `bcu_core` discovery & cached icons,
//! with a bottom progress bar and full multi-language i18n support.

use crate::state::{BulkUninstallerApp, Message};
use bcu_core::migration::{
    export_migration_bundle_with_progress, load_manifest, run_silent_restore,
    scan_installed_apps_with_bcu, InstallMethod, InstalledApp, MigrationManifest, RestoreStage,
};
use bcu_core::{tr_fmt, tr_key};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_reactor::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationSubTab {
    AnalyzeExport,
    RestoreInstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationSortCol {
    App,
    Publisher,
    Version,
    Strategy,
    Configs,
}

#[derive(Debug, Clone)]
pub enum MigrationStatus {
    Ready,
    Scanning,
    Found {
        total: usize,
        winget: usize,
        configs: usize,
    },
    SelectedWinget(usize),
    SelectOneFirst,
    Exporting {
        done: usize,
        total: usize,
        current: String,
    },
    Exported {
        count: usize,
        path: String,
    },
    ExportFailed(String),
    Loaded {
        count: usize,
        path: String,
        machine: String,
    },
    LoadFailed(String),
    LoadFirst,
    Installing,
    RestoreFinished {
        done: usize,
        failed: usize,
    },
}

impl MigrationStatus {
    pub fn format(&self, lang: &str) -> String {
        match self {
            Self::Ready => tr_key(lang, "mig.status.ready").to_string(),
            Self::Scanning => tr_key(lang, "mig.status.scanning").to_string(),
            Self::Found {
                total,
                winget,
                configs,
            } => tr_fmt(
                lang,
                "mig.status.found",
                &[&total.to_string(), &winget.to_string(), &configs.to_string()],
            ),
            Self::SelectedWinget(n) => {
                tr_fmt(lang, "mig.status.selected_winget", &[&n.to_string()])
            }
            Self::SelectOneFirst => tr_key(lang, "mig.status.select_one").to_string(),
            Self::Exporting {
                done,
                total,
                current,
            } => tr_fmt(
                lang,
                "mig.status.exporting",
                &[&done.to_string(), &total.to_string(), current],
            ),
            Self::Exported { count, path } => {
                tr_fmt(lang, "mig.status.exported", &[&count.to_string(), path])
            }
            Self::ExportFailed(err) => tr_fmt(lang, "mig.status.export_err", &[err]),
            Self::Loaded {
                count,
                path,
                machine,
            } => tr_fmt(
                lang,
                "mig.status.loaded",
                &[&count.to_string(), path, machine],
            ),
            Self::LoadFailed(err) => tr_fmt(lang, "mig.status.load_err", &[err]),
            Self::LoadFirst => tr_key(lang, "mig.status.load_first").to_string(),
            Self::Installing => tr_key(lang, "mig.status.installing").to_string(),
            Self::RestoreFinished { done, failed } => tr_fmt(
                lang,
                "mig.status.restore_done",
                &[&done.to_string(), &failed.to_string()],
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub enum MigrationMsg {
    SetSubTab(MigrationSubTab),
    TriggerScan,
    PollScan,
    SearchChanged(String),
    SortBy(MigrationSortCol),
    ToggleSelectAll(bool),
    SelectWingetMatched,
    ToggleAppSelected(usize),
    SelectRow(String),
    SelectRestoreRow(usize),
    OpenApp(usize),
    OpenLocation(usize),
    OpenRestoreLocation(usize),
    ToggleRespectOriginalPath(bool),
    ToggleBackupConfigs(bool),
    ExportPathChanged(String),
    TriggerExport,
    PollExport,
    LoadPathChanged(String),
    LoadManifest,
    ToggleManifestAppSelected(usize),
    ToggleManifestRespectPath(usize),
    RemapFromChanged(String),
    RemapToChanged(String),
    StartSilentRestore,
    PollRestore,
}

type ExportSlot = Arc<Mutex<(usize, usize, String, Option<Result<(usize, String), String>>)>>;
type ScanSlot = Arc<Mutex<Option<(Vec<InstalledApp>, HashMap<String, Vec<u8>>)>>>;

pub struct MigrationState {
    pub sub_tab: MigrationSubTab,
    pub apps: Vec<InstalledApp>,
    pub scanning: bool,
    pub exporting: bool,
    pub search_query: String,
    pub respect_original_path_default: bool,
    pub backup_configs: bool,
    pub export_dir: String,
    pub status: MigrationStatus,

    pub restore_bundle_dir: String,
    pub loaded_manifest: Option<MigrationManifest>,
    pub restore_stages: Vec<RestoreStage>,
    pub restoring: bool,
    pub remap_from: String,
    pub remap_to: String,

    apps_snapshot: Rc<Vec<InstalledApp>>,
    filtered_snapshot: Rc<Vec<usize>>,
    search_haystacks: Vec<(String, String, String)>,
    extra_icons: Rc<HashMap<String, EncodedImage>>,
    pub sort_col: MigrationSortCol,
    pub sort_asc: bool,
    focused_row_id: Option<String>,
    focused_restore_idx: Option<usize>,
    selected_count: usize,
    list_rev: u64,

    manifest_snapshot: Option<Rc<MigrationManifest>>,
    restore_stages_snapshot: Rc<Vec<RestoreStage>>,
    restore_selected_count: usize,
    restore_rev: u64,

    scan_slot: ScanSlot,
    export_slot: ExportSlot,
    restore_slot: Arc<Mutex<Option<(Vec<RestoreStage>, bool)>>>,
    scan_timer: Option<ComponentTimer>,
    export_timer: Option<ComponentTimer>,
    restore_timer: Option<ComponentTimer>,
}

impl Default for MigrationState {
    fn default() -> Self {
        let default_bundle = std::env::var("USERPROFILE")
            .map(|p| format!(r"{p}\MigrationBundle"))
            .unwrap_or_else(|_| r"C:\MigrationBundle".to_string());

        Self {
            sub_tab: MigrationSubTab::AnalyzeExport,
            apps: Vec::new(),
            scanning: false,
            exporting: false,
            search_query: String::new(),
            respect_original_path_default: true,
            backup_configs: true,
            export_dir: default_bundle.clone(),
            status: MigrationStatus::Ready,
            restore_bundle_dir: default_bundle,
            loaded_manifest: None,
            restore_stages: Vec::new(),
            restoring: false,
            remap_from: String::new(),
            remap_to: String::new(),
            apps_snapshot: Rc::new(Vec::new()),
            filtered_snapshot: Rc::new(Vec::new()),
            search_haystacks: Vec::new(),
            extra_icons: Rc::new(HashMap::new()),
            sort_col: MigrationSortCol::App,
            sort_asc: true,
            focused_row_id: None,
            focused_restore_idx: None,
            selected_count: 0,
            list_rev: 1,
            manifest_snapshot: None,
            restore_stages_snapshot: Rc::new(Vec::new()),
            restore_selected_count: 0,
            restore_rev: 1,
            scan_slot: Arc::new(Mutex::new(None)),
            export_slot: Arc::new(Mutex::new((0, 0, String::new(), None))),
            restore_slot: Arc::new(Mutex::new(None)),
            scan_timer: None,
            export_timer: None,
            restore_timer: None,
        }
    }
}

impl MigrationState {
    fn rebuild_haystacks(&mut self) {
        self.search_haystacks = self
            .apps
            .iter()
            .map(|a| {
                (
                    a.display_name.to_ascii_lowercase(),
                    a.publisher.to_ascii_lowercase(),
                    a.winget_id
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase(),
                )
            })
            .collect();
    }

    fn refresh_apps_snapshot(&mut self) {
        self.selected_count = self.apps.iter().filter(|a| a.selected).count();
        self.apps_snapshot = Rc::new(self.apps.clone());
        self.list_rev = self.list_rev.wrapping_add(1);
    }

    fn recompute_filter(&mut self) {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut next: Vec<usize> = if q.is_empty() {
            (0..self.apps.len()).collect()
        } else {
            self.search_haystacks
                .iter()
                .enumerate()
                .filter(|(_, (name, pub_lc, wg_lc))| {
                    name.contains(&q) || pub_lc.contains(&q) || wg_lc.contains(&q)
                })
                .map(|(i, _)| i)
                .collect()
        };
        let sort_col = self.sort_col;
        let sort_asc = self.sort_asc;
        next.sort_by(|&ia, &ib| {
            let a = &self.apps[ia];
            let b = &self.apps[ib];
            let ord = match sort_col {
                MigrationSortCol::App => a
                    .display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase()),
                MigrationSortCol::Publisher => a
                    .publisher
                    .to_ascii_lowercase()
                    .cmp(&b.publisher.to_ascii_lowercase())
                    .then_with(|| {
                        a.display_name
                            .to_ascii_lowercase()
                            .cmp(&b.display_name.to_ascii_lowercase())
                    }),
                MigrationSortCol::Version => compare_version_str(&a.version, &b.version)
                    .then_with(|| {
                        a.display_name
                            .to_ascii_lowercase()
                            .cmp(&b.display_name.to_ascii_lowercase())
                    }),
                MigrationSortCol::Strategy => strategy_sort_key(&a.install_method)
                    .cmp(&strategy_sort_key(&b.install_method))
                    .then_with(|| {
                        a.display_name
                            .to_ascii_lowercase()
                            .cmp(&b.display_name.to_ascii_lowercase())
                    }),
                MigrationSortCol::Configs => a
                    .config_locations
                    .len()
                    .cmp(&b.config_locations.len())
                    .then_with(|| {
                        a.display_name
                            .to_ascii_lowercase()
                            .cmp(&b.display_name.to_ascii_lowercase())
                    }),
            };
            if sort_asc {
                ord
            } else {
                ord.reverse()
            }
        });
        self.filtered_snapshot = Rc::new(next);
        self.list_rev = self.list_rev.wrapping_add(1);
    }

    fn refresh_restore_snapshot(&mut self) {
        self.restore_selected_count = self
            .loaded_manifest
            .as_ref()
            .map(|m| m.apps.iter().filter(|a| a.selected).count())
            .unwrap_or(0);
        self.manifest_snapshot = self.loaded_manifest.as_ref().map(|m| Rc::new(m.clone()));
        self.restore_stages_snapshot = Rc::new(self.restore_stages.clone());
        self.restore_rev = self.restore_rev.wrapping_add(1);
    }

    pub fn handle_message(
        &mut self,
        msg: MigrationMsg,
        context: &ComponentContext<BulkUninstallerApp>,
    ) {
        match msg {
            MigrationMsg::SetSubTab(t) => self.sub_tab = t,
            MigrationMsg::TriggerScan => {
                self.start_scan(&[], &HashMap::new(), context);
            }
            MigrationMsg::PollScan => {
                let taken = self.scan_slot.lock().ok().and_then(|mut g| g.take());
                if let Some((apps, extra_raw)) = taken {
                    let wg = apps.iter().filter(|a| a.winget_id.is_some()).count();
                    let cfgs = apps.iter().filter(|a| !a.config_locations.is_empty()).count();
                    self.status = MigrationStatus::Found {
                        total: apps.len(),
                        winget: wg,
                        configs: cfgs,
                    };
                    let mut merged: HashMap<String, EncodedImage> = (*self.extra_icons).clone();
                    for (k, v) in extra_raw {
                        merged.insert(k, EncodedImage::new(Arc::<[u8]>::from(v)));
                    }
                    self.extra_icons = Rc::new(merged);
                    self.apps = apps;
                    self.scanning = false;
                    self.scan_timer = None;
                    self.rebuild_haystacks();
                    self.refresh_apps_snapshot();
                    self.recompute_filter();
                } else if self.scanning {
                    self.scan_timer = Some(context.set_timeout(
                        Duration::from_millis(150),
                        Message::Migration(MigrationMsg::PollScan),
                    ));
                }
            }
            MigrationMsg::SearchChanged(q) => {
                if self.search_query != q {
                    self.search_query = q;
                    self.recompute_filter();
                }
            }
            MigrationMsg::SortBy(col) => {
                if self.sort_col == col {
                    self.sort_asc = !self.sort_asc;
                } else {
                    self.sort_col = col;
                    self.sort_asc = true;
                }
                self.recompute_filter();
            }
            MigrationMsg::ToggleSelectAll(val) => {
                for &idx in self.filtered_snapshot.iter() {
                    if let Some(app) = self.apps.get_mut(idx) {
                        app.selected = val;
                    }
                }
                self.refresh_apps_snapshot();
            }
            MigrationMsg::SelectWingetMatched => {
                for app in &mut self.apps {
                    app.selected = app.winget_id.is_some();
                }
                self.refresh_apps_snapshot();
                self.status = MigrationStatus::SelectedWinget(self.selected_count);
            }
            MigrationMsg::ToggleAppSelected(idx) => {
                if let Some(app) = self.apps.get_mut(idx) {
                    app.selected = !app.selected;
                    self.refresh_apps_snapshot();
                }
            }
            MigrationMsg::SelectRow(id) => {
                if self.focused_row_id.as_deref() != Some(id.as_str()) {
                    self.focused_row_id = Some(id);
                    self.list_rev = self.list_rev.wrapping_add(1);
                }
            }
            MigrationMsg::SelectRestoreRow(idx) => {
                if self.focused_restore_idx != Some(idx) {
                    self.focused_restore_idx = Some(idx);
                    self.restore_rev = self.restore_rev.wrapping_add(1);
                }
            }
            MigrationMsg::OpenApp(_)
            | MigrationMsg::OpenLocation(_)
            | MigrationMsg::OpenRestoreLocation(_) => {}
            MigrationMsg::ToggleRespectOriginalPath(v) => {
                self.respect_original_path_default = v;
            }
            MigrationMsg::ToggleBackupConfigs(v) => self.backup_configs = v,
            MigrationMsg::ExportPathChanged(p) => self.export_dir = p,
            MigrationMsg::TriggerExport => {
                self.start_export(context);
            }
            MigrationMsg::PollExport => {
                let snapshot = self.export_slot.lock().ok().map(|mut g| {
                    let res = g.3.take();
                    (g.0, g.1, g.2.clone(), res)
                });
                if let Some((done, total, current, outcome)) = snapshot {
                    if let Some(res) = outcome {
                        self.exporting = false;
                        self.export_timer = None;
                        self.status = match res {
                            Ok((count, path)) => MigrationStatus::Exported { count, path },
                            Err(err) => MigrationStatus::ExportFailed(err),
                        };
                    } else if self.exporting {
                        self.status = MigrationStatus::Exporting {
                            done,
                            total,
                            current,
                        };
                        self.export_timer = Some(context.set_timeout(
                            Duration::from_millis(120),
                            Message::Migration(MigrationMsg::PollExport),
                        ));
                    }
                }
            }
            MigrationMsg::LoadPathChanged(p) => self.restore_bundle_dir = p,
            MigrationMsg::LoadManifest => {
                let dir = PathBuf::from(self.restore_bundle_dir.trim());
                let manifest_path = if dir.is_file() {
                    dir
                } else {
                    dir.join("migration-manifest.json")
                };
                match load_manifest(&manifest_path) {
                    Ok(m) => {
                        self.restore_stages = vec![RestoreStage::Pending; m.apps.len()];
                        self.remap_from = m.path_remap_from.clone().unwrap_or_default();
                        self.remap_to = m.path_remap_to.clone().unwrap_or_default();
                        self.status = MigrationStatus::Loaded {
                            count: m.apps.len(),
                            path: manifest_path.display().to_string(),
                            machine: m.source_machine.clone(),
                        };
                        self.loaded_manifest = Some(m);
                        self.refresh_restore_snapshot();
                    }
                    Err(err) => {
                        self.status = MigrationStatus::LoadFailed(err.to_string());
                    }
                }
            }
            MigrationMsg::ToggleManifestAppSelected(idx) => {
                if let Some(m) = &mut self.loaded_manifest {
                    if let Some(entry) = m.apps.get_mut(idx) {
                        entry.selected = !entry.selected;
                        self.refresh_restore_snapshot();
                    }
                }
            }
            MigrationMsg::ToggleManifestRespectPath(idx) => {
                if let Some(m) = &mut self.loaded_manifest {
                    if let Some(entry) = m.apps.get_mut(idx) {
                        entry.respect_original_path = !entry.respect_original_path;
                        self.refresh_restore_snapshot();
                    }
                }
            }
            MigrationMsg::RemapFromChanged(s) => self.remap_from = s,
            MigrationMsg::RemapToChanged(s) => self.remap_to = s,
            MigrationMsg::StartSilentRestore => {
                if self.restoring {
                    return;
                }
                let Some(mut manifest) = self.loaded_manifest.clone() else {
                    self.status = MigrationStatus::LoadFirst;
                    return;
                };
                manifest.path_remap_from = if self.remap_from.trim().is_empty() {
                    None
                } else {
                    Some(self.remap_from.trim().to_string())
                };
                manifest.path_remap_to = if self.remap_to.trim().is_empty() {
                    None
                } else {
                    Some(self.remap_to.trim().to_string())
                };

                let bundle_dir = {
                    let p = PathBuf::from(self.restore_bundle_dir.trim());
                    if p.is_file() {
                        p.parent().unwrap_or(&p).to_path_buf()
                    } else {
                        p
                    }
                };

                self.restoring = true;
                self.restore_stages = vec![RestoreStage::Pending; manifest.apps.len()];
                self.status = MigrationStatus::Installing;
                self.refresh_restore_snapshot();

                let stages_init = self.restore_stages.clone();
                if let Ok(mut g) = self.restore_slot.lock() {
                    *g = Some((stages_init, false));
                }

                let slot_bg = Arc::clone(&self.restore_slot);
                self.restore_timer = Some(context.set_timeout(
                    Duration::from_millis(200),
                    Message::Migration(MigrationMsg::PollRestore),
                ));
                context.spawn_background(move |_cancel| {
                    let mut local_stages = vec![RestoreStage::Pending; manifest.apps.len()];
                    run_silent_restore(&manifest, &bundle_dir, |idx, st| {
                        if let Some(slot) = local_stages.get_mut(idx) {
                            *slot = st;
                        }
                        if let Ok(mut g) = slot_bg.lock() {
                            *g = Some((local_stages.clone(), false));
                        }
                    });
                    if let Ok(mut g) = slot_bg.lock() {
                        *g = Some((local_stages, true));
                    }
                    Message::Migration(MigrationMsg::PollRestore)
                });
            }
            MigrationMsg::PollRestore => {
                let snapshot = self.restore_slot.lock().ok().and_then(|mut g| g.take());
                if let Some((stages, finished)) = snapshot {
                    self.restore_stages = stages;
                    self.refresh_restore_snapshot();
                    if finished {
                        self.restoring = false;
                        self.restore_timer = None;
                        let done = self
                            .restore_stages
                            .iter()
                            .filter(|s| matches!(s, RestoreStage::Done))
                            .count();
                        let failed = self
                            .restore_stages
                            .iter()
                            .filter(|s| matches!(s, RestoreStage::Failed(_)))
                            .count();
                        self.status = MigrationStatus::RestoreFinished { done, failed };
                    } else if self.restoring {
                        self.restore_timer = Some(context.set_timeout(
                            Duration::from_millis(200),
                            Message::Migration(MigrationMsg::PollRestore),
                        ));
                    }
                } else if self.restoring {
                    self.restore_timer = Some(context.set_timeout(
                        Duration::from_millis(200),
                        Message::Migration(MigrationMsg::PollRestore),
                    ));
                }
            }
        }
    }

    pub fn start_scan(
        &mut self,
        bcu_apps: &[bcu_core::AppEntry],
        icon_cache: &HashMap<String, EncodedImage>,
        context: &ComponentContext<BulkUninstallerApp>,
    ) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.status = MigrationStatus::Scanning;
        if let Ok(mut g) = self.scan_slot.lock() {
            *g = None;
        }
        let mut seeded_icons: HashMap<String, EncodedImage> = HashMap::new();
        for bcu_app in bcu_apps {
            if matches!(
                bcu_app.discovery_source,
                bcu_core::DiscoverySource::StoreApp
                    | bcu_core::DiscoverySource::WindowsFeature
                    | bcu_core::DiscoverySource::WindowsUpdate
            ) {
                continue;
            }
            if let Some(img) = icon_cache.get(&bcu_app.id) {
                seeded_icons.insert(bcu_app.id.clone(), img.clone());
                if let Some(reg_key) = bcu_app.registry_key_name.as_deref() {
                    if !reg_key.trim().is_empty() {
                        seeded_icons.insert(reg_key.to_string(), img.clone());
                    }
                }
            }
        }
        let known_ids: HashSet<String> = seeded_icons.keys().cloned().collect();
        self.extra_icons = Rc::new(seeded_icons);
        let bcu_snapshot: Vec<bcu_core::AppEntry> = bcu_apps.to_vec();
        let slot_bg = Arc::clone(&self.scan_slot);
        self.scan_timer = Some(context.set_timeout(
            Duration::from_millis(120),
            Message::Migration(MigrationMsg::PollScan),
        ));
        context.spawn_background(move |_cancel| {
            #[cfg(windows)]
            unsafe {
                windows_sys::Win32::System::Threading::SetThreadPriority(
                    windows_sys::Win32::System::Threading::GetCurrentThread(),
                    windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
                );
            }
            let discovered = scan_installed_apps_with_bcu(&bcu_snapshot);
            let extra_raw = extract_migration_icon_bytes(&discovered, &known_ids);
            if let Ok(mut g) = slot_bg.lock() {
                *g = Some((discovered, extra_raw));
            }
            Message::Migration(MigrationMsg::PollScan)
        });
    }

    pub fn existing_export_dir(&self) -> Option<PathBuf> {
        if self.selected_count == 0 {
            return None;
        }
        let out = PathBuf::from(self.export_dir.trim());
        let has_manifest = out.join("migration-manifest.json").is_file();
        let has_configs = out
            .join("configs")
            .read_dir()
            .ok()
            .is_some_and(|mut r| r.next().is_some());
        (has_manifest || has_configs).then_some(out)
    }

    pub fn start_export(&mut self, context: &ComponentContext<BulkUninstallerApp>) {
        if self.exporting {
            return;
        }
        let sel_count = self.selected_count;
        if sel_count == 0 {
            self.status = MigrationStatus::SelectOneFirst;
            return;
        }
        let out = PathBuf::from(self.export_dir.trim());
        let apps_clone = self.apps.clone();
        let respect_orig = self.respect_original_path_default;
        let backup_cfgs = self.backup_configs;

        self.exporting = true;
        self.status = MigrationStatus::Exporting {
            done: 0,
            total: sel_count,
            current: String::new(),
        };
        if let Ok(mut g) = self.export_slot.lock() {
            *g = (0, sel_count, String::new(), None);
        }

        let slot_bg = Arc::clone(&self.export_slot);
        self.export_timer = Some(context.set_timeout(
            Duration::from_millis(120),
            Message::Migration(MigrationMsg::PollExport),
        ));

        context.spawn_background(move |_cancel| {
            #[cfg(windows)]
            unsafe {
                windows_sys::Win32::System::Threading::SetThreadPriority(
                    windows_sys::Win32::System::Threading::GetCurrentThread(),
                    windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
                );
            }
            let res = export_migration_bundle_with_progress(
                &apps_clone,
                &out,
                respect_orig,
                backup_cfgs,
                |done, total, current| {
                    if let Ok(mut g) = slot_bg.lock() {
                        g.0 = done;
                        g.1 = total;
                        g.2 = current.to_string();
                    }
                },
            );
            let final_res = match res {
                Ok(manifest_path) => Ok((sel_count, manifest_path.display().to_string())),
                Err(err) => Err(err.to_string()),
            };
            if let Ok(mut g) = slot_bg.lock() {
                g.3 = Some(final_res);
            }
            Message::Migration(MigrationMsg::PollExport)
        });
    }
}

fn find_primary_exe_in_dir(dir: &std::path::Path, display_name: &str) -> Option<PathBuf> {
    let target = norm_alnum(&bcu_core::model::strip_version_from_name(display_name));
    let mut best: Option<(i32, PathBuf)> = None;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return None;
    };
    for ent in rd.flatten().take(96) {
        if !ent.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let p = ent.path();
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            continue;
        }
        let fname_lc = ent.file_name().to_string_lossy().to_ascii_lowercase();
        if fname_lc.starts_with("unins")
            || fname_lc.contains("uninstall")
            || fname_lc == "update.exe"
            || fname_lc == "updater.exe"
        {
            continue;
        }
        let stem_norm = norm_alnum(p.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
        let score = if !target.is_empty() && stem_norm == target {
            100
        } else if !target.is_empty() && (stem_norm.contains(&target) || target.contains(&stem_norm))
        {
            50
        } else {
            10
        };
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, p));
        }
    }
    best.map(|(_, p)| p)
}

fn resolve_launch_exe(entry: &InstalledApp, bcu_apps: &[bcu_core::AppEntry]) -> Option<PathBuf> {
    if let Some((p, _)) = entry
        .display_icon
        .as_deref()
        .and_then(bcu_core::metadata::extract_command_executable)
    {
        if p.is_file()
            && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            && !p
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains("unins"))
        {
            return Some(p);
        }
    }
    let norm = norm_alnum(&bcu_core::model::strip_version_from_name(&entry.display_name));
    if norm.len() >= 2 {
        if let Some(found) = bcu_apps
            .iter()
            .find(|a| norm_alnum(&a.display_name_trimmed()) == norm)
        {
            if let Some(p) = found.sorted_executables.iter().find(|p| {
                p.is_file()
                    && !p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.to_ascii_lowercase().contains("unins"))
            }) {
                return Some(p.clone());
            }
        }
    }
    entry
        .install_location
        .as_deref()
        .and_then(|dir| find_primary_exe_in_dir(dir, &entry.display_name))
}

fn extract_migration_icon_bytes(
    apps: &[InstalledApp],
    known_ids: &HashSet<String>,
) -> HashMap<String, Vec<u8>> {
    use rayon::prelude::*;
    apps.par_iter()
        .filter_map(|app| {
            if known_ids.contains(&app.id) {
                return None;
            }
            let mut png = None;
            if let Some((p, idx)) = app
                .display_icon
                .as_deref()
                .and_then(bcu_core::metadata::extract_command_executable)
            {
                if p.is_file() {
                    png = bcu_core::win32::extract_icon_bmp(&p, idx);
                }
            }
            if png.is_none() {
                if let Some(dir) = app.install_location.as_deref() {
                    if let Some(exe) = find_primary_exe_in_dir(dir, &app.display_name) {
                        png = bcu_core::win32::extract_icon_bmp(&exe, 0);
                    }
                }
            }
            png.map(|bytes| (app.id.clone(), bytes))
        })
        .collect()
}

pub fn open_migration_app(
    st: &MigrationState,
    bcu_apps: &[bcu_core::AppEntry],
    idx: usize,
) {
    let Some(entry) = st.apps.get(idx) else {
        return;
    };
    if let Some(exe) = resolve_launch_exe(entry, bcu_apps) {
        bcu_core::win32::open_url_or_path(&exe.to_string_lossy());
    } else if let Some(loc) = entry.install_location.as_deref() {
        bcu_core::win32::open_url_or_path(&loc.to_string_lossy());
    }
}

pub fn open_migration_location(
    st: &MigrationState,
    bcu_apps: &[bcu_core::AppEntry],
    idx: usize,
) {
    let Some(entry) = st.apps.get(idx) else {
        return;
    };
    if let Some(exe) = resolve_launch_exe(entry, bcu_apps) {
        bcu_core::win32::reveal_in_explorer(&exe);
        return;
    }
    if let Some(loc) = entry.install_location.as_deref() {
        bcu_core::win32::open_url_or_path(&loc.to_string_lossy());
        return;
    }
    let norm = norm_alnum(&bcu_core::model::strip_version_from_name(&entry.display_name));
    if let Some(found) = bcu_apps
        .iter()
        .find(|a| norm_alnum(&a.display_name_trimmed()) == norm)
    {
        if let Some(loc) = found
            .install_location
            .as_deref()
            .or(found.uninstaller_location.as_deref())
        {
            bcu_core::win32::open_url_or_path(&loc.to_string_lossy());
        }
    }
}

pub fn open_restore_location(
    st: &MigrationState,
    bcu_apps: &[bcu_core::AppEntry],
    idx: usize,
) {
    let Some(manifest) = st.loaded_manifest.as_ref() else {
        return;
    };
    let Some(entry) = manifest.apps.get(idx) else {
        return;
    };
    if let Some(loc) = entry
        .custom_install_path
        .as_deref()
        .or(entry.original_install_path.as_deref())
    {
        let p = PathBuf::from(loc);
        if p.exists() {
            bcu_core::win32::open_url_or_path(loc);
            return;
        }
    }
    let norm = norm_alnum(&bcu_core::model::strip_version_from_name(&entry.display_name));
    if let Some(found) = bcu_apps
        .iter()
        .find(|a| norm_alnum(&a.display_name_trimmed()) == norm)
    {
        if let Some(loc) = found.install_location.as_deref() {
            bcu_core::win32::open_url_or_path(&loc.to_string_lossy());
        }
    }
}

fn norm_alnum(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn lookup_cached_icon(
    extra: &HashMap<String, EncodedImage>,
    by_id: &HashMap<String, EncodedImage>,
    by_name: &HashMap<String, EncodedImage>,
    id: &str,
    display_name: &str,
) -> Option<EncodedImage> {
    if let Some(img) = extra.get(id) {
        return Some(img.clone());
    }
    if let Some(img) = by_id.get(id) {
        return Some(img.clone());
    }
    let norm = norm_alnum(display_name);
    if norm.len() >= 2 {
        if let Some(img) = by_name.get(&norm) {
            return Some(img.clone());
        }
    }
    let stripped = norm_alnum(&bcu_core::model::strip_version_from_name(display_name));
    if stripped.len() >= 2 {
        if let Some(img) = by_name.get(&stripped) {
            return Some(img.clone());
        }
    }
    None
}

fn build_icon_cell_from_maps(
    extra: &HashMap<String, EncodedImage>,
    by_id: &HashMap<String, EncodedImage>,
    by_name: &HashMap<String, EncodedImage>,
    id: &str,
    display_name: &str,
    col: i32,
) -> View {
    if let Some(encoded) = lookup_cached_icon(extra, by_id, by_name, id, display_name) {
        Image::new()
            .grid_column(col)
            .width(18.0)
            .height(18.0)
            .stretch(Stretch::Uniform)
            .source_data(encoded)
            .into()
    } else {
        FontIcon::new()
            .grid_column(col)
            .glyph("\u{E71D}")
            .font_size(14.0)
            .vertical_alignment(VerticalAlignment::Center)
            .into()
    }
}

fn format_install_method(lang: &str, method: &InstallMethod) -> String {
    match method {
        InstallMethod::WinGet { package_id } => tr_fmt(lang, "mig.method.winget", &[package_id]),
        InstallMethod::CustomInstaller { installer_path, .. } => {
            tr_fmt(lang, "mig.method.custom", &[installer_path])
        }
        InstallMethod::Manual => tr_key(lang, "mig.method.manual").to_string(),
    }
}

fn format_restore_stage(lang: &str, stage: &RestoreStage) -> String {
    match stage {
        RestoreStage::Pending => tr_key(lang, "mig.stage.pending").to_string(),
        RestoreStage::Installing => tr_key(lang, "mig.stage.installing").to_string(),
        RestoreStage::RestoringConfig => tr_key(lang, "mig.stage.restoring_cfg").to_string(),
        RestoreStage::Done => tr_key(lang, "mig.stage.done").to_string(),
        RestoreStage::Skipped => tr_key(lang, "mig.stage.skipped").to_string(),
        RestoreStage::Failed(err) => tr_fmt(lang, "mig.stage.failed", &[err]),
    }
}

fn compare_version_str(a: &str, b: &str) -> std::cmp::Ordering {
    let parse_nums = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let va = parse_nums(a);
    let vb = parse_nums(b);
    if !va.is_empty() && !vb.is_empty() {
        va.cmp(&vb)
            .then_with(|| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
    } else {
        a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
    }
}

fn strategy_sort_key(method: &InstallMethod) -> (u8, String) {
    match method {
        InstallMethod::WinGet { package_id } => (0, package_id.to_ascii_lowercase()),
        InstallMethod::CustomInstaller { installer_path, .. } => {
            (1, installer_path.to_ascii_lowercase())
        }
        InstallMethod::Manual => (2, String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migration_sort_helpers() {
        assert_eq!(
            compare_version_str("1.10.0", "1.2.0"),
            std::cmp::Ordering::Greater
        );
        assert!(
            strategy_sort_key(&InstallMethod::WinGet {
                package_id: "7zip.7zip".into()
            }) < strategy_sort_key(&InstallMethod::Manual)
        );
    }
}

pub fn build_migration_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let st = &app.migration;

    let sub_tabs = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            Button::new()
                .style(if st.sub_tab == MigrationSubTab::AnalyzeExport {
                    ButtonStyle::Accent
                } else {
                    ButtonStyle::Subtle
                })
                .content(tr_key(lang, "mig.subtab.analyze"))
                .on_click(context.message(Message::Migration(MigrationMsg::SetSubTab(
                    MigrationSubTab::AnalyzeExport,
                )))),
            Button::new()
                .style(if st.sub_tab == MigrationSubTab::RestoreInstall {
                    ButtonStyle::Accent
                } else {
                    ButtonStyle::Subtle
                })
                .content(tr_key(lang, "mig.subtab.restore"))
                .on_click(context.message(Message::Migration(MigrationMsg::SetSubTab(
                    MigrationSubTab::RestoreInstall,
                )))),
        ));

    let content = match st.sub_tab {
        MigrationSubTab::AnalyzeExport => build_analyze_subpage(app, lang, context),
        MigrationSubTab::RestoreInstall => build_restore_subpage(app, lang, context),
    };

    let right_summary = match st.sub_tab {
        MigrationSubTab::AnalyzeExport => tr_fmt(
            lang,
            "mig.status.shown_selected",
            &[
                &st.filtered_snapshot.len().to_string(),
                &st.apps.len().to_string(),
                &st.selected_count.to_string(),
            ],
        ),
        MigrationSubTab::RestoreInstall => {
            let total_pkg = st.loaded_manifest.as_ref().map(|m| m.apps.len()).unwrap_or(0);
            tr_fmt(
                lang,
                "mig.status.restore_selected",
                &[&st.restore_selected_count.to_string(), &total_pkg.to_string()],
            )
        }
    };

    let mut rows_spec = vec![GridLength::Auto, GridLength::STAR];
    let mut children: Vec<View> = vec![
        Border::new().grid_row(0).content(sub_tabs).into(),
        Border::new().grid_row(1).content(content).into(),
    ];

    if app.show_statusbar {
        let is_busy = st.scanning || st.exporting || st.restoring;
        let status_bar = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(12.0)
            .children((
                StackPanel::new()
                    .grid_column(0)
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        ProgressRing::new()
                            .width(16.0)
                            .height(16.0)
                            .is_active(is_busy),
                        TextBlock::new()
                            .text(st.status.format(lang))
                            .vertical_alignment(VerticalAlignment::Center)
                            .text_trimming(TextTrimming::CharacterEllipsis),
                    )),
                TextBlock::new()
                    .grid_column(1)
                    .text(right_summary)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .vertical_alignment(VerticalAlignment::Center),
            ));
        rows_spec.push(GridLength::Auto);
        children.push(Border::new().grid_row(2).content(status_bar).into());
    }

    Grid::new()
        .rows(rows_spec)
        .row_spacing(8.0)
        .margin(Thickness::new(14.0, 6.0, 14.0, 10.0))
        .children(children)
        .into()
}

fn build_analyze_subpage(
    app: &BulkUninstallerApp,
    lang: &'static str,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let st = &app.migration;
    let selected_count = st.selected_count;
    let is_busy = st.scanning || st.exporting;

    let toolbar = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            Button::new()
                .style(ButtonStyle::Accent)
                .is_enabled(!is_busy)
                .content(if st.scanning {
                    tr_key(lang, "mig.btn.scanning")
                } else {
                    tr_key(lang, "mig.btn.scan")
                })
                .on_click(context.message(Message::Migration(MigrationMsg::TriggerScan))),
            Button::new()
                .is_enabled(!st.apps.is_empty() && !st.exporting)
                .content(tr_key(lang, "mig.btn.sel_winget"))
                .on_click(context.message(Message::Migration(MigrationMsg::SelectWingetMatched))),
            Button::new()
                .is_enabled(!st.apps.is_empty() && !st.exporting)
                .content(tr_key(lang, "mig.btn.sel_all"))
                .on_click(context.message(Message::Migration(MigrationMsg::ToggleSelectAll(true)))),
            Button::new()
                .is_enabled(!st.apps.is_empty() && !st.exporting)
                .content(tr_key(lang, "mig.btn.clear"))
                .on_click(
                    context.message(Message::Migration(MigrationMsg::ToggleSelectAll(false))),
                ),
            TextBox::new()
                .placeholder_text(tr_key(lang, "mig.ph.search"))
                .text(&st.search_query)
                .width(260.0)
                .on_text_changed(context.callback(|s: Rc<str>| {
                    Message::Migration(MigrationMsg::SearchChanged(s.to_string()))
                })),
        ));

    let export_bar = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(12.0)
        .children((
            CheckBox::new()
                .content(tr_key(lang, "mig.chk.respect_path"))
                .is_checked(st.respect_original_path_default)
                .is_enabled(!st.exporting)
                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                    Message::Migration(MigrationMsg::ToggleRespectOriginalPath(
                        v.unwrap_or(false),
                    ))
                })),
            CheckBox::new()
                .content(tr_key(lang, "mig.chk.backup_cfg"))
                .is_checked(st.backup_configs)
                .is_enabled(!st.exporting)
                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                    Message::Migration(MigrationMsg::ToggleBackupConfigs(v.unwrap_or(false)))
                })),
            TextBox::new()
                .placeholder_text(tr_key(lang, "mig.ph.export_dir"))
                .text(&st.export_dir)
                .width(280.0)
                .on_text_changed(context.callback(|s: Rc<str>| {
                    Message::Migration(MigrationMsg::ExportPathChanged(s.to_string()))
                })),
            Button::new()
                .style(ButtonStyle::Accent)
                .is_enabled(selected_count > 0 && !is_busy)
                .content(if st.exporting {
                    tr_key(lang, "mig.btn.exporting").to_string()
                } else {
                    tr_fmt(lang, "mig.btn.export", &[&selected_count.to_string()])
                })
                .on_click(context.message(Message::Migration(MigrationMsg::TriggerExport))),
        ));

    let col_defs = [
        GridLength::Pixel(34.0),
        GridLength::Pixel(28.0),
        GridLength::STAR,
        GridLength::Pixel(170.0),
        GridLength::Pixel(100.0),
        GridLength::Pixel(230.0),
        GridLength::Pixel(95.0),
    ];

    let make_mig_sort_hdr = |label: &str, col: MigrationSortCol, grid_col: i32| -> View {
        let active = st.sort_col == col;
        let content: View = if active {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(5.0)
                .children((
                    TextBlock::new()
                        .text(label)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .text_trimming(TextTrimming::CharacterEllipsis)
                        .vertical_alignment(VerticalAlignment::Center),
                    FontIcon::new()
                        .glyph(if st.sort_asc { "\u{E70E}" } else { "\u{E70D}" })
                        .font_size(10.0)
                        .vertical_alignment(VerticalAlignment::Center),
                ))
                .into()
        } else {
            TextBlock::new()
                .text(label)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .vertical_alignment(VerticalAlignment::Center)
                .into()
        };
        Button::new()
            .grid_column(grid_col)
            .style(ButtonStyle::Subtle)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .horizontal_content_alignment(HorizontalAlignment::Left)
            .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
            .content(content)
            .on_click(context.message(Message::Migration(MigrationMsg::SortBy(col))))
            .into()
    };

    let header_row = Border::new()
        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
        .content(Grid::new().columns(col_defs).children((
            TextBlock::new().grid_column(0).text(""),
            TextBlock::new().grid_column(1).text(""),
            make_mig_sort_hdr(tr_key(lang, "mig.col.app"), MigrationSortCol::App, 2),
            make_mig_sort_hdr(tr_key(lang, "mig.col.publisher"), MigrationSortCol::Publisher, 3),
            make_mig_sort_hdr(tr_key(lang, "mig.col.version"), MigrationSortCol::Version, 4),
            make_mig_sort_hdr(tr_key(lang, "mig.col.strategy"), MigrationSortCol::Strategy, 5),
            make_mig_sort_hdr(tr_key(lang, "mig.col.configs"), MigrationSortCol::Configs, 6),
        )));

    let apps_snap = Rc::clone(&st.apps_snapshot);
    let filtered_snap = Rc::clone(&st.filtered_snapshot);
    let extra_icons = Rc::clone(&st.extra_icons);
    let focused_row_id = st.focused_row_id.clone();
    let icon_by_id = Rc::clone(&app.icon_cache);
    let icon_by_name = Rc::clone(&app.icon_by_norm_name);
    let sender = context.sender();
    let lang_hash = lang
        .bytes()
        .fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));
    let v_rev = st.list_rev
        ^ (lang_hash << 40)
        ^ ((icon_by_id.len() as u64).wrapping_mul(0x9E37_79B9));

    let virtual_rows = VirtualSource::new(
        v_rev,
        filtered_snap.len(),
        {
            let f = Rc::clone(&filtered_snap);
            let a = Rc::clone(&apps_snap);
            move |pos| Key::from(a[f[pos]].id.as_str())
        },
        {
            let f = Rc::clone(&filtered_snap);
            let a = Rc::clone(&apps_snap);
            let extra = Rc::clone(&extra_icons);
            let by_id = Rc::clone(&icon_by_id);
            let by_name = Rc::clone(&icon_by_name);
            let s = sender.clone();
            move |pos| {
                let orig_idx = f[pos];
                let entry = &a[orig_idx];
                let is_focused = focused_row_id.as_deref() == Some(entry.id.as_str());
                let cfg_label = if entry.config_locations.is_empty() {
                    "-".to_string()
                } else {
                    tr_fmt(
                        lang,
                        "mig.lbl.configs_dirs",
                        &[&entry.config_locations.len().to_string()],
                    )
                };
                let icon_view = build_icon_cell_from_maps(
                    &extra,
                    &by_id,
                    &by_name,
                    &entry.id,
                    &entry.display_name,
                    1,
                );
                let s_cb = s.clone();
                let s_sel = s.clone();
                let s_dbl = s.clone();
                let s_menu = s.clone();
                let row_id = entry.id.clone();
                let (row_bg, border_brush, border_th) = if is_focused {
                    (
                        Color::argb(68, 59, 130, 246),
                        Color::argb(255, 59, 130, 246),
                        Thickness::new(3.0, 0.0, 0.0, 0.0),
                    )
                } else if entry.selected {
                    (
                        Color::argb(30, 30, 144, 255),
                        Color::argb(0, 0, 0, 0),
                        Thickness::new(3.0, 0.0, 0.0, 0.0),
                    )
                } else {
                    (
                        Color::argb(14, 255, 255, 255),
                        Color::argb(0, 0, 0, 0),
                        Thickness::new(3.0, 0.0, 0.0, 0.0),
                    )
                };

                let menu = Menu::new(
                    [
                        MenuItem::item_with_icon(
                            "open_app",
                            tr_key(lang, "mig.ctx.open_app"),
                            Icon::font("\u{E8A7}"),
                        ),
                        MenuItem::item_with_icon(
                            "open_loc",
                            tr_key(lang, "mig.ctx.open_location"),
                            Icon::font("\u{E838}"),
                        ),
                        MenuItem::separator("sep"),
                        MenuItem::item_with_icon(
                            "toggle",
                            tr_key(lang, "mig.ctx.toggle_mark"),
                            Icon::font("\u{E73E}"),
                        ),
                    ],
                    move |key: Key| {
                        let msg = match key.as_str() {
                            Some("open_app") => Message::Migration(MigrationMsg::OpenApp(orig_idx)),
                            Some("open_loc") => {
                                Message::Migration(MigrationMsg::OpenLocation(orig_idx))
                            }
                            Some("toggle") => {
                                Message::Migration(MigrationMsg::ToggleAppSelected(orig_idx))
                            }
                            _ => return,
                        };
                        let _ = s_menu.send(msg);
                    },
                );

                Border::new()
                    .height(32.0)
                    .margin(Thickness::new(0.0, 0.0, 0.0, 1.0))
                    .padding(Thickness::new(7.0, 2.0, 10.0, 2.0))
                    .background(row_bg)
                    .border_brush(border_brush)
                    .border_thickness(border_th)
                    .on_pointer_pressed(move |ev: PointerEventInfo| {
                        if ev.is_left_button_pressed || ev.is_right_button_pressed {
                            let _ = s_sel
                                .send(Message::Migration(MigrationMsg::SelectRow(row_id.clone())));
                        }
                    })
                    .on_double_tapped(move || {
                        let _ = s_dbl
                            .send(Message::Migration(MigrationMsg::ToggleAppSelected(orig_idx)));
                    })
                    .content(Grid::new().columns(col_defs).children((
                        CheckBox::new()
                            .grid_column(0)
                            .min_width(24.0)
                            .is_checked(entry.selected)
                            .on_click(move || {
                                let _ = s_cb
                                    .send(Message::Migration(MigrationMsg::ToggleAppSelected(orig_idx)));
                            }),
                        icon_view,
                        TextBlock::new()
                            .grid_column(2)
                            .text(&entry.display_name)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .vertical_alignment(VerticalAlignment::Center),
                        TextBlock::new()
                            .grid_column(3)
                            .text(&entry.publisher)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .vertical_alignment(VerticalAlignment::Center),
                        TextBlock::new()
                            .grid_column(4)
                            .text(&entry.version)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .vertical_alignment(VerticalAlignment::Center),
                        TextBlock::new()
                            .grid_column(5)
                            .text(format_install_method(lang, &entry.install_method))
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .vertical_alignment(VerticalAlignment::Center),
                        TextBlock::new()
                            .grid_column(6)
                            .text(cfg_label)
                            .vertical_alignment(VerticalAlignment::Center),
                    )))
                    .menu(menu)
            }
        },
    );

    let list_card = Border::new()
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .content(
            Grid::new()
                .rows([GridLength::Auto, GridLength::STAR])
                .children((
                    header_row.grid_row(0),
                    ScrollView::new()
                        .grid_row(1)
                        .content_orientation(ScrollingContentOrientation::Vertical)
                        .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Auto)
                        .content(ItemsRepeater::new().virtual_source(virtual_rows)),
                )),
        );

    Grid::new()
        .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
        .row_spacing(8.0)
        .children((
            Border::new().grid_row(0).content(toolbar),
            Border::new().grid_row(1).content(export_bar),
            list_card.grid_row(2),
        ))
        .into()
}

fn build_restore_subpage(
    app: &BulkUninstallerApp,
    lang: &'static str,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let st = &app.migration;
    let top_bar = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            TextBox::new()
                .placeholder_text(tr_key(lang, "mig.ph.load_dir"))
                .text(&st.restore_bundle_dir)
                .width(340.0)
                .on_text_changed(context.callback(|s: Rc<str>| {
                    Message::Migration(MigrationMsg::LoadPathChanged(s.to_string()))
                })),
            Button::new()
                .is_enabled(!st.restoring)
                .content(tr_key(lang, "mig.btn.load"))
                .on_click(context.message(Message::Migration(MigrationMsg::LoadManifest))),
            Button::new()
                .style(ButtonStyle::Accent)
                .is_enabled(st.loaded_manifest.is_some() && !st.restoring)
                .content(if st.restoring {
                    tr_key(lang, "mig.btn.installing")
                } else {
                    tr_key(lang, "mig.btn.install")
                })
                .on_click(context.message(Message::Migration(MigrationMsg::StartSilentRestore))),
        ));

    let remap_bar = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            TextBlock::new()
                .text(tr_key(lang, "mig.lbl.remap"))
                .vertical_alignment(VerticalAlignment::Center),
            TextBox::new()
                .placeholder_text(tr_key(lang, "mig.ph.remap_from"))
                .text(&st.remap_from)
                .width(180.0)
                .on_text_changed(context.callback(|s: Rc<str>| {
                    Message::Migration(MigrationMsg::RemapFromChanged(s.to_string()))
                })),
            TextBlock::new()
                .text("->")
                .vertical_alignment(VerticalAlignment::Center),
            TextBox::new()
                .placeholder_text(tr_key(lang, "mig.ph.remap_to"))
                .text(&st.remap_to)
                .width(180.0)
                .on_text_changed(context.callback(|s: Rc<str>| {
                    Message::Migration(MigrationMsg::RemapToChanged(s.to_string()))
                })),
        ));

    let body: View = if let Some(manifest_snap) = &st.manifest_snapshot {
        let col_defs = [
            GridLength::Pixel(34.0),
            GridLength::Pixel(28.0),
            GridLength::STAR,
            GridLength::Pixel(210.0),
            GridLength::Pixel(130.0),
            GridLength::Pixel(180.0),
            GridLength::Pixel(160.0),
        ];

        let header = Border::new()
            .padding(Thickness::new(10.0, 5.0, 10.0, 5.0))
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .content(Grid::new().columns(col_defs).children((
                TextBlock::new().grid_column(0).text(""),
                TextBlock::new().grid_column(1).text(""),
                TextBlock::new()
                    .grid_column(2)
                    .text(tr_key(lang, "mig.col.app"))
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .grid_column(3)
                    .text(tr_key(lang, "mig.col.strategy"))
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .grid_column(4)
                    .text(tr_key(lang, "mig.chk.same_path"))
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .grid_column(5)
                    .text(tr_key(lang, "mig.col.path"))
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .grid_column(6)
                    .text(tr_key(lang, "mig.col.status"))
                    .font_weight(FontWeight::SEMI_BOLD),
            )));

        let manifest_rc = Rc::clone(manifest_snap);
        let stages_rc = Rc::clone(&st.restore_stages_snapshot);
        let extra_icons = Rc::clone(&st.extra_icons);
        let focused_restore = st.focused_restore_idx;
        let icon_by_id = Rc::clone(&app.icon_cache);
        let icon_by_name = Rc::clone(&app.icon_by_norm_name);
        let restoring = st.restoring;
        let sender = context.sender();
        let lang_hash = lang
            .bytes()
            .fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));
        let v_rev = st.restore_rev
            ^ (lang_hash << 40)
            ^ ((icon_by_id.len() as u64).wrapping_mul(0x9E37_79B9));

        let virtual_rows = VirtualSource::new(
            v_rev,
            manifest_rc.apps.len(),
            {
                let m = Rc::clone(&manifest_rc);
                move |idx| Key::from(format!("{idx}:{}", m.apps[idx].id))
            },
            {
                let m = Rc::clone(&manifest_rc);
                let sr = Rc::clone(&stages_rc);
                let extra = Rc::clone(&extra_icons);
                let by_id = Rc::clone(&icon_by_id);
                let by_name = Rc::clone(&icon_by_name);
                let s = sender.clone();
                move |idx| {
                    let entry = &m.apps[idx];
                    let is_focused = focused_restore == Some(idx);
                    let stage = sr.get(idx).cloned().unwrap_or(RestoreStage::Pending);
                    let stage_label = format_restore_stage(lang, &stage);
                    let path_label = entry
                        .original_install_path
                        .as_deref()
                        .unwrap_or_else(|| tr_key(lang, "mig.lbl.default_path"));
                    let icon_view = build_icon_cell_from_maps(
                        &extra,
                        &by_id,
                        &by_name,
                        &entry.id,
                        &entry.display_name,
                        1,
                    );
                    let s_sel = s.clone();
                    let s_path = s.clone();
                    let s_focus = s.clone();
                    let s_dbl = s.clone();
                    let s_menu = s.clone();
                    let (row_bg, border_brush, border_th) = if is_focused {
                        (
                            Color::argb(68, 59, 130, 246),
                            Color::argb(255, 59, 130, 246),
                            Thickness::new(3.0, 0.0, 0.0, 0.0),
                        )
                    } else if entry.selected {
                        (
                            Color::argb(30, 30, 144, 255),
                            Color::argb(0, 0, 0, 0),
                            Thickness::new(3.0, 0.0, 0.0, 0.0),
                        )
                    } else {
                        (
                            Color::argb(14, 255, 255, 255),
                            Color::argb(0, 0, 0, 0),
                            Thickness::new(3.0, 0.0, 0.0, 0.0),
                        )
                    };

                    let menu = Menu::new(
                        [
                            MenuItem::item_with_icon(
                                "open_loc",
                                tr_key(lang, "mig.ctx.open_location"),
                                Icon::font("\u{E838}"),
                            ),
                            MenuItem::item_with_icon(
                                "toggle",
                                tr_key(lang, "mig.ctx.toggle_mark"),
                                Icon::font("\u{E73E}"),
                            ),
                        ],
                        move |key: Key| {
                            let msg = match key.as_str() {
                                Some("open_loc") => {
                                    Message::Migration(MigrationMsg::OpenRestoreLocation(idx))
                                }
                                Some("toggle") => {
                                    Message::Migration(MigrationMsg::ToggleManifestAppSelected(idx))
                                }
                                _ => return,
                            };
                            let _ = s_menu.send(msg);
                        },
                    );

                    Border::new()
                        .height(34.0)
                        .margin(Thickness::new(0.0, 0.0, 0.0, 1.0))
                        .padding(Thickness::new(7.0, 2.0, 10.0, 2.0))
                        .background(row_bg)
                        .border_brush(border_brush)
                        .border_thickness(border_th)
                        .on_pointer_pressed(move |ev: PointerEventInfo| {
                            if ev.is_left_button_pressed || ev.is_right_button_pressed {
                                let _ = s_focus
                                    .send(Message::Migration(MigrationMsg::SelectRestoreRow(idx)));
                            }
                        })
                        .on_double_tapped(move || {
                            if !restoring {
                                let _ = s_dbl.send(Message::Migration(
                                    MigrationMsg::ToggleManifestAppSelected(idx),
                                ));
                            }
                        })
                        .content(Grid::new().columns(col_defs).children((
                            CheckBox::new()
                                .grid_column(0)
                                .min_width(24.0)
                                .is_checked(entry.selected)
                                .is_enabled(!restoring)
                                .on_click(move || {
                                    let _ = s_sel.send(Message::Migration(
                                        MigrationMsg::ToggleManifestAppSelected(idx),
                                    ));
                                }),
                            icon_view,
                            TextBlock::new()
                                .grid_column(2)
                                .text(&entry.display_name)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .vertical_alignment(VerticalAlignment::Center),
                            TextBlock::new()
                                .grid_column(3)
                                .text(format_install_method(lang, &entry.install_method))
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .vertical_alignment(VerticalAlignment::Center),
                            CheckBox::new()
                                .grid_column(4)
                                .content(tr_key(lang, "mig.chk.same_path"))
                                .is_checked(entry.respect_original_path)
                                .is_enabled(!restoring)
                                .on_click(move || {
                                    let _ = s_path.send(Message::Migration(
                                        MigrationMsg::ToggleManifestRespectPath(idx),
                                    ));
                                }),
                            TextBlock::new()
                                .grid_column(5)
                                .text(path_label)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .vertical_alignment(VerticalAlignment::Center),
                            TextBlock::new()
                                .grid_column(6)
                                .text(stage_label)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .vertical_alignment(VerticalAlignment::Center),
                        )))
                        .menu(menu)
                }
            },
        );

        Border::new()
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(6.0))
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::STAR])
                    .children((
                        header.grid_row(0),
                        ScrollView::new()
                            .grid_row(1)
                            .content_orientation(ScrollingContentOrientation::Vertical)
                            .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Auto)
                            .content(ItemsRepeater::new().virtual_source(virtual_rows)),
                    )),
            )
            .into()
    } else {
        TextBlock::new()
            .text(tr_key(lang, "mig.lbl.empty_restore"))
            .margin(Thickness::new(8.0, 20.0, 8.0, 8.0))
            .into()
    };

    Grid::new()
        .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
        .row_spacing(10.0)
        .children((
            Border::new().grid_row(0).content(top_bar),
            Border::new().grid_row(1).content(remap_bar),
            Border::new().grid_row(2).content(body),
        ))
        .into()
}
