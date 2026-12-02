//! Application state, messages, and view-model helpers for Bulk-Uninstaller-RS.

use bcu_core::{
    discover_installed_apps, export_batch_script, export_store_ps1, format_clipboard_template,
    format_kb, sort_app_indices, win32, AppEntry, AppField, BasicFilterState, ComparisonMethod,
    DiscoveryConfig, Filter, FilterCondition, FilterPreset, RowCategoryColor, SortColumn,
    UninstallList, UninstallerType,
};
use bcu_core::uninstaller::{
    capture_window_under_cursor, find_related_entries, find_running_processes_for_apps,
    resolve_target_path, run_bulk_uninstall_task, sleep_computer, sort_intelligently,
    terminate_processes, BulkUninstallEntry, RestorePointsMode, RunningAppProcess, TaskControl,
    TargetMatchResult, UninstallProgressSnapshot, UninstallStatus, UninstallationSettings,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use windows_reactor::{Color, ComponentTimer, EncodedImage, WindowSize};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Applications,
    Startup,
    Leftovers,
    Settings,
}

impl NavSection {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Applications => "apps",
            Self::Startup => "startup",
            Self::Leftovers => "leftovers",
            Self::Settings => "settings",
        }
    }

    pub fn from_tag(tag: &str) -> Self {
        match tag {
            "startup" => Self::Startup,
            "leftovers" => Self::Leftovers,
            "settings" => Self::Settings,
            _ => Self::Applications,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum ActiveDialog {
    None,
    Properties(String),
    EditNote,
    ClipboardTemplate,
    About,
    TargetWindow,
    UninstallWizard,
    UninstallProgress,
}

#[derive(Default)]
pub struct TargetWindowState {
    pub path_draft: String,
    pub countdown_secs: u8,
    pub captured_window: Option<String>,
    pub match_result: Option<TargetMatchResult>,
}

#[derive(Default)]
pub struct WizardState {
    pub entries: Vec<BulkUninstallEntry>,
    pub related_candidates: Vec<(AppEntry, bool)>,
    pub running_processes: Vec<RunningAppProcess>,
    pub settings: UninstallationSettings,
}

#[derive(Clone)]
pub enum Message {
    Navigate(NavSection),
    StartScan,
    ScanCompleted(Vec<AppEntry>),
    WindowResized(WindowSize),

    // Selection & sorting
    SelectApp { id: String, toggle: bool },
    SelectAll,
    DeselectAll,
    InvertSelection,
    SortBy(SortColumn),

    // Basic filter & sidebar controls
    SearchTextChanged(String),
    TargetFieldChanged(usize),
    ComparisonMethodChanged(usize),
    ToggleInvertFilter(bool),
    ToggleUseCheckboxes(bool),
    ToggleTestCertificates(bool),
    ToggleTestInvalid(bool),
    ToggleHighlightSpecial(bool),
    ToggleHideMicrosoft(bool),
    ToggleDisplayOrphans(bool),
    ToggleShowSystem(bool),
    ToggleShowProtected(bool),
    ToggleShowTweaks(bool),
    ToggleShowUpdates(bool),
    ToggleShowWinFeatures(bool),
    ToggleShowStoreApps(bool),
    ToggleShowWinGet(bool),
    ApplyPreset(FilterPreset),

    // Advanced .bcul filtering
    EnterAdvancedFiltering,
    ExitAdvancedFiltering,
    OpenBculFile,
    SaveBculFile,
    ToggleBculFilterEnabled(usize, bool),
    RemoveBculFilter(usize),
    AddSelectedToBcul { exclude: bool },
    NewBculFilterText(String),
    AddQuickBculFilter { exclude: bool },

    // View toggles
    ToggleLegend(bool),
    ToggleLogTreemap(bool),

    // Export / Clipboard / OS actions
    ExportSelectedJson,
    ExportSelectedBatch,
    ExportStorePs1,
    OpenProperties(Option<String>),
    PropertiesTabChanged(usize),
    OpenAppRegedit(String),
    OpenEditNote,
    NoteDraftChanged(String),
    SaveNote,
    OpenClipboardTemplate,
    ClipboardTemplateDraftChanged(String),
    CopyWithTemplate,
    OpenAbout,
    CloseDialog,
    RunMenuAction(String),
    RunRowAction { app_id: String, action: String },

    // Phase 3: Target Window / File / Folder
    OpenTargetWindow,
    TargetPathChanged(String),
    StartWindowCaptureCountdown,
    WindowCaptureTick,
    PickTargetExecutable,
    PickTargetFolder,
    ResolveTargetDraft,
    SelectMatchedTargetApp(String),
    UninstallTargetResult,

    // Phase 3: Uninstall Wizard & Progress
    WizardToggleRelated(usize, bool),
    WizardToggleEntryQuiet(usize, bool),
    WizardToggleSimulate(bool),
    WizardToggleIntelligentSort(bool),
    WizardToggleConcurrent(bool),
    WizardToggleRestorePoint(bool),
    WizardToggleDisableProtection(bool),
    WizardKillRunningProcesses,
    WizardRefreshRunningProcesses,
    StartBulkUninstall,
    PollUninstallProgress,
    UninstallTaskCompleted,
    TogglePauseUninstall,
    AbortUninstall,
    SkipUninstallItem(String),
    TerminateUninstallItem(String),
    ToggleSleepWhenFinished(bool),
    RetryFailedAsLoud,
    CloseProgressDialog,
}

pub struct BulkUninstallerApp {
    pub section: NavSection,
    pub apps: Vec<AppEntry>,
    pub icon_cache: HashMap<String, EncodedImage>,
    pub filtered_indices: Vec<usize>,
    pub list_revision: u64,
    pub is_scanning: bool,

    pub selected_ids: HashSet<String>,
    pub primary_selected_id: Option<String>,
    pub sort_col: SortColumn,
    pub sort_asc: bool,

    pub basic_filter: BasicFilterState,
    pub advanced_mode: bool,
    pub advanced_list: UninstallList,
    pub quick_bcul_text: String,

    // View toggles
    pub show_legend: bool,
    pub show_toolbar: bool,
    pub show_treemap: bool,
    pub show_sidebar: bool,
    pub show_statusbar: bool,
    pub treemap_log_scale: bool,
    pub use_checkboxes: bool,
    pub colorblind: bool,
    pub highlight_special: bool,
    pub test_certificates: bool,
    pub test_invalid: bool,

    // Dialog state
    pub dialog: ActiveDialog,
    pub properties_tab: usize,
    pub note_draft: String,
    pub clipboard_template_draft: String,

    // Phase 3 uninstaller & target state
    pub target_state: TargetWindowState,
    pub wizard: WizardState,
    pub progress_control: Option<Arc<TaskControl>>,
    pub progress_snapshot: UninstallProgressSnapshot,
    pub capture_timer: Option<ComponentTimer>,
    pub progress_timer: Option<ComponentTimer>,
    pub last_run_was_simulated: bool,
    pub sleep_when_finished: bool,

    pub status_note: String,
    pub window_size: WindowSize,
}

impl BulkUninstallerApp {
    pub fn new(apps_init: bool) -> Self {
        Self {
            section: NavSection::Applications,
            apps: Vec::new(),
            icon_cache: HashMap::new(),
            filtered_indices: Vec::new(),
            list_revision: 1,
            is_scanning: apps_init,
            selected_ids: HashSet::new(),
            primary_selected_id: None,
            sort_col: SortColumn::Name,
            sort_asc: true,
            basic_filter: BasicFilterState::default(),
            advanced_mode: false,
            advanced_list: UninstallList::default(),
            quick_bcul_text: String::new(),
            show_legend: true,
            show_toolbar: true,
            show_treemap: true,
            show_sidebar: true,
            show_statusbar: true,
            treemap_log_scale: true,
            use_checkboxes: false,
            colorblind: false,
            highlight_special: true,
            test_certificates: true,
            test_invalid: true,
            dialog: ActiveDialog::None,
            properties_tab: 0,
            note_draft: String::new(),
            clipboard_template_draft:
                "{DisplayName} | {DisplayVersion} | {Publisher} | {UninstallString}".to_string(),
            target_state: TargetWindowState::default(),
            wizard: WizardState::default(),
            progress_control: None,
            progress_snapshot: UninstallProgressSnapshot::default(),
            capture_timer: None,
            progress_timer: None,
            last_run_was_simulated: false,
            sleep_when_finished: false,
            status_note: "Scanning Windows applications...".to_string(),
            window_size: WindowSize {
                width: 1440.0,
                height: 860.0,
            },
        }
    }

    pub fn build_discovery_config(&self) -> DiscoveryConfig {
        DiscoveryConfig {
            test_certificates: self.test_certificates,
            scan_win_features: self.basic_filter.show_win_features,
            scan_win_updates: self.basic_filter.show_updates,
            scan_winget: self.basic_filter.show_winget,
            ..DiscoveryConfig::default()
        }
    }

    pub fn trigger_scan(&self, context: &windows_reactor::ComponentContext<Self>) {
        let cfg = self.build_discovery_config();
        context.spawn_background(move |_cancel| {
            let apps = discover_installed_apps(&cfg);
            Message::ScanCompleted(apps)
        });
    }

    pub fn rebuild_icon_cache(&mut self) {
        self.icon_cache.clear();
        for app in &self.apps {
            if let Some(bytes) = app.icon_bytes.as_ref() {
                if !bytes.is_empty() {
                    let arc: Arc<[u8]> = Arc::from(bytes.as_slice());
                    self.icon_cache.insert(app.id.clone(), EncodedImage::new(arc));
                }
            }
        }
    }

    pub fn recompute_filtered(&mut self) {
        self.filtered_indices = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| {
                if self.advanced_mode {
                    self.advanced_list.test_entry(app).unwrap_or(true)
                } else {
                    self.basic_filter.matches(app)
                }
            })
            .map(|(i, _)| i)
            .collect();

        sort_app_indices(&mut self.filtered_indices, &self.apps, self.sort_col, self.sort_asc);
        self.list_revision = self.list_revision.wrapping_add(1);
    }

    pub fn selected_apps(&self) -> Vec<&AppEntry> {
        self.apps
            .iter()
            .filter(|a| self.selected_ids.contains(&a.id))
            .collect()
    }

    pub fn effective_selected_apps(&self, fallback_id: Option<&str>) -> Vec<&AppEntry> {
        let sel = self.selected_apps();
        if !sel.is_empty() {
            return sel;
        }
        if let Some(id) = fallback_id.or(self.primary_selected_id.as_deref()) {
            return self.apps.iter().filter(|a| a.id == id).collect();
        }
        Vec::new()
    }

    pub fn treemap_fill(&self, app: &AppEntry, is_selected: bool) -> Color {
        if is_selected {
            return Color::argb(255, 30, 144, 255);
        }
        let cat = RowCategoryColor::classify(
            app,
            self.highlight_special,
            self.test_invalid,
            self.test_certificates,
        );
        match cat.argb(self.colorblind, 240) {
            Some((a, r, g, b)) => Color::argb(a, r, g, b),
            None => Color::argb(240, 118, 152, 198),
        }
    }

    pub fn handle_message(&mut self, msg: Message, context: &windows_reactor::ComponentContext<Self>) {
        match msg {
            Message::Navigate(sec) => self.section = sec,
            Message::StartScan => {
                self.is_scanning = true;
                self.status_note = "Refreshing application inventory...".to_string();
                self.trigger_scan(context);
            }
            Message::ScanCompleted(apps) => {
                let total = apps.len();
                self.apps = apps;
                self.rebuild_icon_cache();
                self.is_scanning = false;
                self.recompute_filtered();
                self.status_note = format!(
                    "Loaded {total} applications ({} shown)",
                    self.filtered_indices.len()
                );
            }
            Message::WindowResized(size) => self.window_size = size,
            Message::SelectApp { id, toggle } => {
                if toggle {
                    if !self.selected_ids.remove(&id) {
                        self.selected_ids.insert(id.clone());
                    }
                } else {
                    self.selected_ids.clear();
                    self.selected_ids.insert(id.clone());
                }
                self.primary_selected_id = Some(id.clone());
                self.list_revision = self.list_revision.wrapping_add(1);
                if let Some(app) = self.apps.iter().find(|a| a.id == id) {
                    let sel_kb: u64 = self.selected_apps().iter().map(|a| a.estimated_size_kb).sum();
                    self.status_note = format!(
                        "{} selected ({}) · {} [{}]",
                        self.selected_ids.len(),
                        format_kb(sel_kb),
                        app.display_name,
                        app.uninstaller_kind.display_name()
                    );
                }
            }
            Message::SelectAll => {
                self.selected_ids = self
                    .filtered_indices
                    .iter()
                    .map(|&i| self.apps[i].id.clone())
                    .collect();
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = format!("Selected all {} visible apps", self.selected_ids.len());
            }
            Message::DeselectAll => {
                self.selected_ids.clear();
                self.primary_selected_id = None;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = "Selection cleared".to_string();
            }
            Message::InvertSelection => {
                let visible: HashSet<String> = self
                    .filtered_indices
                    .iter()
                    .map(|&i| self.apps[i].id.clone())
                    .collect();
                let mut next = HashSet::new();
                for id in visible {
                    if !self.selected_ids.contains(&id) {
                        next.insert(id);
                    }
                }
                self.selected_ids = next;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = format!("Inverted selection ({} selected)", self.selected_ids.len());
            }
            Message::SortBy(col) => {
                if self.sort_col == col {
                    self.sort_asc = !self.sort_asc;
                } else {
                    self.sort_col = col;
                    self.sort_asc = true;
                }
                self.recompute_filtered();
            }
            Message::SearchTextChanged(text) => {
                self.basic_filter.search.filter_text = text;
                self.recompute_filtered();
            }
            Message::TargetFieldChanged(idx) => {
                if let Some(&field) = AppField::ALL_TARGETS.get(idx) {
                    self.basic_filter.search.target_property = field;
                    self.recompute_filtered();
                }
            }
            Message::ComparisonMethodChanged(idx) => {
                if let Some(&method) = ComparisonMethod::ALL.get(idx) {
                    self.basic_filter.search.comparison_method = method;
                    self.recompute_filtered();
                }
            }
            Message::ToggleInvertFilter(v) => {
                self.basic_filter.search.invert_results = v;
                self.recompute_filtered();
            }
            Message::ToggleUseCheckboxes(v) => {
                self.use_checkboxes = v;
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleTestCertificates(v) => {
                self.test_certificates = v;
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleTestInvalid(v) => {
                self.test_invalid = v;
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleHighlightSpecial(v) => {
                self.highlight_special = v;
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleHideMicrosoft(v) => {
                self.basic_filter.hide_microsoft = v;
                self.recompute_filtered();
            }
            Message::ToggleDisplayOrphans(v) => {
                self.basic_filter.display_orphans = v;
                self.recompute_filtered();
            }
            Message::ToggleShowSystem(v) => {
                self.basic_filter.show_system_components = v;
                self.recompute_filtered();
            }
            Message::ToggleShowProtected(v) => {
                self.basic_filter.show_protected = v;
                self.recompute_filtered();
            }
            Message::ToggleShowTweaks(v) => {
                self.basic_filter.show_tweaks = v;
                self.recompute_filtered();
            }
            Message::ToggleShowUpdates(v) => {
                self.basic_filter.show_updates = v;
                self.recompute_filtered();
                if v {
                    self.trigger_scan(context);
                }
            }
            Message::ToggleShowWinFeatures(v) => {
                self.basic_filter.show_win_features = v;
                self.recompute_filtered();
                if v {
                    self.trigger_scan(context);
                }
            }
            Message::ToggleShowStoreApps(v) => {
                self.basic_filter.show_store_apps = v;
                self.recompute_filtered();
            }
            Message::ToggleShowWinGet(v) => {
                self.basic_filter.show_winget = v;
                self.recompute_filtered();
                if v {
                    self.trigger_scan(context);
                }
            }
            Message::ApplyPreset(preset) => {
                self.advanced_mode = false;
                self.basic_filter.apply_preset(preset);
                self.recompute_filtered();
                if matches!(
                    preset,
                    FilterPreset::CategoryUpdates
                        | FilterPreset::CategoryWindowsFeatures
                        | FilterPreset::Everything
                ) {
                    self.trigger_scan(context);
                }
                self.status_note = format!(
                    "Preset applied ({} applications shown)",
                    self.filtered_indices.len()
                );
            }
            Message::EnterAdvancedFiltering => {
                self.advanced_list = self.basic_filter.into_uninstall_list();
                self.advanced_mode = true;
                self.show_sidebar = true;
                self.recompute_filtered();
            }
            Message::ExitAdvancedFiltering => {
                self.advanced_mode = false;
                self.recompute_filtered();
            }
            Message::OpenBculFile => {
                if let Some(path) = win32::pick_open_file(
                    "Open BCUninstaller Uninstall List (.bcul)",
                    &[("Uninstall Lists (*.bcul)", "*.bcul"), ("All Files", "*.*")],
                ) {
                    if let Ok(xml) = std::fs::read_to_string(&path) {
                        if let Some(list) = UninstallList::from_bcul_xml(&xml) {
                            self.advanced_list = list;
                            self.advanced_mode = true;
                            self.show_sidebar = true;
                            self.recompute_filtered();
                            self.status_note = format!("Loaded {}", path.display());
                        }
                    }
                }
            }
            Message::SaveBculFile => {
                if let Some(path) = win32::pick_save_file(
                    "Save Uninstall List (.bcul)",
                    "bcul",
                    "UninstallList.bcul",
                    &[("Uninstall Lists (*.bcul)", "*.bcul")],
                ) {
                    let xml = self.advanced_list.to_bcul_xml();
                    if std::fs::write(&path, xml).is_ok() {
                        self.status_note = format!("Saved {}", path.display());
                    }
                }
            }
            Message::ToggleBculFilterEnabled(idx, enabled) => {
                if let Some(f) = self.advanced_list.filters.get_mut(idx) {
                    f.enabled = enabled;
                    self.recompute_filtered();
                }
            }
            Message::RemoveBculFilter(idx) => {
                if idx < self.advanced_list.filters.len() {
                    self.advanced_list.filters.remove(idx);
                    self.recompute_filtered();
                }
            }
            Message::AddSelectedToBcul { exclude } => {
                let names: Vec<String> = self
                    .effective_selected_apps(None)
                    .into_iter()
                    .map(|a| a.display_name.clone())
                    .collect();
                for name in names {
                    self.advanced_list.filters.push(Filter {
                        name: name.clone(),
                        exclude,
                        enabled: true,
                        conditions: vec![FilterCondition {
                            enabled: true,
                            invert_results: false,
                            comparison_method: ComparisonMethod::Equals,
                            filter_text: name,
                            target_property: AppField::DisplayName,
                        }],
                    });
                }
                self.advanced_mode = true;
                self.recompute_filtered();
            }
            Message::NewBculFilterText(t) => self.quick_bcul_text = t,
            Message::AddQuickBculFilter { exclude } => {
                let text = self.quick_bcul_text.trim().to_string();
                if !text.is_empty() {
                    self.advanced_list.filters.push(Filter {
                        name: format!(
                            "{}: {text}",
                            if exclude { "Exclude" } else { "Include" }
                        ),
                        exclude,
                        enabled: true,
                        conditions: vec![FilterCondition {
                            enabled: true,
                            invert_results: false,
                            comparison_method: ComparisonMethod::Contains,
                            filter_text: text,
                            target_property: AppField::All,
                        }],
                    });
                    self.quick_bcul_text.clear();
                    self.recompute_filtered();
                }
            }
            Message::ToggleLegend(v) => self.show_legend = v,
            Message::ToggleLogTreemap(v) => self.treemap_log_scale = v,
            Message::ExportSelectedJson => {
                let sel = self.effective_selected_apps(None);
                if sel.is_empty() {
                    self.status_note = "Select at least one application to export".to_string();
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    "Export Selected Applications (JSON)",
                    "json",
                    "applications.json",
                    &[("JSON Files (*.json)", "*.json")],
                ) {
                    if let Ok(json) = serde_json::to_string_pretty(&sel) {
                        if std::fs::write(&path, json).is_ok() {
                            self.status_note = format!("Exported {} apps to {}", sel.len(), path.display());
                        }
                    }
                }
            }
            Message::ExportSelectedBatch => {
                let sel = self.effective_selected_apps(None);
                if sel.is_empty() {
                    self.status_note = "Select at least one application to export".to_string();
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    "Export Batch Uninstall Script (.bat)",
                    "bat",
                    "uninstall_batch.bat",
                    &[("Batch Scripts (*.bat)", "*.bat")],
                ) {
                    let bat = export_batch_script(&sel);
                    if std::fs::write(&path, bat).is_ok() {
                        self.status_note = format!("Saved batch script to {}", path.display());
                    }
                }
            }
            Message::ExportStorePs1 => {
                let sel: Vec<&AppEntry> = self
                    .effective_selected_apps(None)
                    .into_iter()
                    .filter(|a| a.uninstaller_kind == UninstallerType::StoreApp)
                    .collect();
                if sel.is_empty() {
                    self.status_note = "Select at least one Store App first".to_string();
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    "Create PowerShell Store App Removal Script (.ps1)",
                    "ps1",
                    "remove_store_apps.ps1",
                    &[("PowerShell Scripts (*.ps1)", "*.ps1")],
                ) {
                    let ps1 = export_store_ps1(&sel);
                    if std::fs::write(&path, ps1).is_ok() {
                        self.status_note = format!("Saved PowerShell script to {}", path.display());
                    }
                }
            }
            Message::OpenProperties(id_opt) => {
                if let Some(id) = id_opt.or_else(|| self.primary_selected_id.clone()) {
                    self.properties_tab = 0;
                    self.dialog = ActiveDialog::Properties(id);
                }
            }
            Message::PropertiesTabChanged(tab) => {
                self.properties_tab = tab;
            }
            Message::OpenAppRegedit(reg) => {
                win32::open_in_regedit(&reg);
            }
            Message::OpenEditNote => {
                let sel = self.effective_selected_apps(None);
                if !sel.is_empty() {
                    self.note_draft = sel[0].custom_note.clone().unwrap_or_default();
                    self.dialog = ActiveDialog::EditNote;
                }
            }
            Message::NoteDraftChanged(s) => self.note_draft = s,
            Message::SaveNote => {
                let note = self.note_draft.trim().to_string();
                let note_opt = (!note.is_empty()).then_some(note);
                let ids: HashSet<String> = self
                    .effective_selected_apps(None)
                    .into_iter()
                    .map(|a| a.id.clone())
                    .collect();
                for app in &mut self.apps {
                    if ids.contains(&app.id) {
                        app.custom_note = note_opt.clone();
                    }
                }
                self.dialog = ActiveDialog::None;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = format!("Updated custom note on {} app(s)", ids.len());
            }
            Message::OpenClipboardTemplate => {
                self.dialog = ActiveDialog::ClipboardTemplate;
            }
            Message::ClipboardTemplateDraftChanged(s) => self.clipboard_template_draft = s,
            Message::CopyWithTemplate => {
                let sel = self.effective_selected_apps(None);
                let lines: Vec<String> = sel
                    .iter()
                    .map(|a| format_clipboard_template(a, &self.clipboard_template_draft))
                    .collect();
                if !lines.is_empty() && win32::copy_text_to_clipboard(&lines.join("\r\n")) {
                    self.status_note = format!("Copied {} formatted row(s) to clipboard", lines.len());
                }
                self.dialog = ActiveDialog::None;
            }
            Message::OpenAbout => self.dialog = ActiveDialog::About,
            Message::CloseDialog => self.dialog = ActiveDialog::None,
            Message::RunMenuAction(act) => self.execute_action(None, &act, context),
            Message::RunRowAction { app_id, action } => {
                self.execute_action(Some(app_id), &action, context);
            }
            Message::OpenTargetWindow => {
                self.target_state = TargetWindowState::default();
                self.dialog = ActiveDialog::TargetWindow;
            }
            Message::TargetPathChanged(p) => {
                self.target_state.path_draft = p;
            }
            Message::StartWindowCaptureCountdown => {
                self.target_state.countdown_secs = 3;
                self.target_state.captured_window = Some("Move mouse over target window (3s)...".to_string());
                self.capture_timer =
                    Some(context.set_timeout(Duration::from_secs(1), Message::WindowCaptureTick));
            }
            Message::WindowCaptureTick => {
                if self.dialog != ActiveDialog::TargetWindow || self.target_state.countdown_secs == 0 {
                    self.capture_timer = None;
                    return;
                }
                self.target_state.countdown_secs -= 1;
                if self.target_state.countdown_secs > 0 {
                    let s = self.target_state.countdown_secs;
                    self.target_state.captured_window =
                        Some(format!("Move mouse over target window ({s}s)..."));
                    self.capture_timer =
                        Some(context.set_timeout(Duration::from_secs(1), Message::WindowCaptureTick));
                } else {
                    self.capture_timer = None;
                    if let Some(info) = capture_window_under_cursor(std::process::id()) {
                        let path_str = info
                            .exe_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_default();
                        self.target_state.captured_window = Some(format!(
                            "Captured: {} (PID {})",
                            if info.window_title.is_empty() {
                                "Untitled Window"
                            } else {
                                &info.window_title
                            },
                            info.pid
                        ));
                        self.target_state.path_draft = path_str.clone();
                        if !path_str.is_empty() {
                            self.target_state.match_result =
                                Some(resolve_target_path(&PathBuf::from(&path_str), &self.apps));
                        }
                    } else {
                        self.target_state.captured_window =
                            Some("Could not capture an external window under cursor.".to_string());
                    }
                }
            }
            Message::PickTargetExecutable => {
                if let Some(p) = win32::pick_open_file(
                    "Select Program Executable or Shortcut",
                    &[("Executables & Shortcuts (*.exe;*.lnk)", "*.exe;*.lnk"), ("All Files", "*.*")],
                ) {
                    let s = p.to_string_lossy().to_string();
                    self.target_state.path_draft = s;
                    self.target_state.match_result = Some(resolve_target_path(&p, &self.apps));
                }
            }
            Message::PickTargetFolder => {
                if let Some(p) = win32::pick_folder("Select Application Installation Folder") {
                    let s = p.to_string_lossy().to_string();
                    self.target_state.path_draft = s;
                    self.target_state.match_result = Some(resolve_target_path(&p, &self.apps));
                }
            }
            Message::ResolveTargetDraft => {
                let raw = self.target_state.path_draft.trim().trim_matches('"');
                if !raw.is_empty() {
                    self.target_state.match_result =
                        Some(resolve_target_path(&PathBuf::from(raw), &self.apps));
                }
            }
            Message::SelectMatchedTargetApp(app_id) => {
                self.selected_ids.clear();
                self.selected_ids.insert(app_id.clone());
                self.primary_selected_id = Some(app_id);
                self.dialog = ActiveDialog::None;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = "Selected targeted application in list.".to_string();
            }
            Message::UninstallTargetResult => {
                match self.target_state.match_result.clone() {
                    Some(TargetMatchResult::MatchedExisting { app_id, .. }) => {
                        if let Some(app) = self.apps.iter().find(|a| a.id == app_id).cloned() {
                            self.open_wizard_for_apps(vec![app], false, false);
                        }
                    }
                    Some(TargetMatchResult::SyntheticEntry { app, .. }) => {
                        self.open_wizard_for_apps(vec![app], false, true);
                    }
                    _ => {}
                }
            }
            Message::WizardToggleRelated(idx, checked) => {
                if let Some((app, flag)) = self.wizard.related_candidates.get_mut(idx) {
                    *flag = checked;
                    let id = app.id.clone();
                    if checked {
                        if !self.wizard.entries.iter().any(|e| e.app.id == id) {
                            let auto_avail = self.wizard.settings.automatizer_exe.is_some();
                            let entry = BulkUninstallEntry::from_app(
                                app.clone(),
                                self.wizard.settings.prefer_quiet,
                                auto_avail,
                            );
                            self.wizard.entries.push(entry);
                        }
                    } else {
                        self.wizard.entries.retain(|e| e.app.id != id);
                    }
                    self.refresh_wizard_running_processes();
                }
            }
            Message::WizardToggleEntryQuiet(idx, quiet) => {
                if let Some(e) = self.wizard.entries.get_mut(idx) {
                    if e.quiet_possible {
                        e.is_quiet = quiet;
                    }
                }
            }
            Message::WizardToggleSimulate(v) => self.wizard.settings.simulate = v,
            Message::WizardToggleIntelligentSort(v) => {
                self.wizard.settings.intelligent_sorting = v;
                if v {
                    sort_intelligently(&mut self.wizard.entries);
                }
            }
            Message::WizardToggleConcurrent(v) => self.wizard.settings.concurrency_enabled = v,
            Message::WizardToggleRestorePoint(v) => {
                self.wizard.settings.restore_points_mode = if v {
                    RestorePointsMode::Always
                } else {
                    RestorePointsMode::Never
                };
            }
            Message::WizardToggleDisableProtection(v) => {
                self.wizard.settings.disable_protection = v;
            }
            Message::WizardRefreshRunningProcesses => self.refresh_wizard_running_processes(),
            Message::WizardKillRunningProcesses => {
                let pids: Vec<u32> = self.wizard.running_processes.iter().map(|p| p.pid).collect();
                let killed = terminate_processes(&pids);
                self.refresh_wizard_running_processes();
                self.status_note = format!("Terminated {killed} running process(es).");
            }
            Message::StartBulkUninstall => {
                if self.wizard.entries.is_empty() {
                    self.dialog = ActiveDialog::None;
                    return;
                }
                let queue = std::mem::take(&mut self.wizard.entries);
                let settings = self.wizard.settings.clone();
                self.begin_uninstall_queue(queue, settings, context);
            }
            Message::PollUninstallProgress => {
                if let Some(ctrl) = &self.progress_control {
                    self.progress_snapshot = ctrl.snapshot();
                    if !self.progress_snapshot.finished {
                        self.progress_timer = Some(context.set_timeout(
                            Duration::from_millis(180),
                            Message::PollUninstallProgress,
                        ));
                    } else {
                        self.progress_timer = None;
                        self.status_note = self.progress_snapshot.status_line.clone();
                    }
                } else {
                    self.progress_timer = None;
                }
            }
            Message::UninstallTaskCompleted => {
                if let Some(ctrl) = &self.progress_control {
                    self.progress_snapshot = ctrl.snapshot();
                }
                self.status_note = self.progress_snapshot.status_line.clone();
                if self.sleep_when_finished
                    && !self.progress_snapshot.aborted
                    && !self.last_run_was_simulated
                {
                    let _ = sleep_computer();
                }
            }
            Message::TogglePauseUninstall => {
                if let Some(ctrl) = &self.progress_control {
                    let cur = ctrl.paused.load(std::sync::atomic::Ordering::Acquire);
                    ctrl.set_paused(!cur);
                    self.progress_snapshot = ctrl.snapshot();
                }
            }
            Message::AbortUninstall => {
                if let Some(ctrl) = &self.progress_control {
                    ctrl.abort();
                    self.progress_snapshot = ctrl.snapshot();
                }
            }
            Message::SkipUninstallItem(id) => {
                if let Some(ctrl) = &self.progress_control {
                    ctrl.request_skip(&id);
                }
            }
            Message::TerminateUninstallItem(id) => {
                if let Some(ctrl) = &self.progress_control {
                    ctrl.request_terminate(&id);
                }
            }
            Message::ToggleSleepWhenFinished(v) => self.sleep_when_finished = v,
            Message::RetryFailedAsLoud => {
                let failed_ids: HashSet<String> = self
                    .progress_snapshot
                    .entries
                    .iter()
                    .filter(|v| v.status == UninstallStatus::Failed)
                    .map(|v| v.id.clone())
                    .collect();
                let retry_apps: Vec<AppEntry> = self
                    .apps
                    .iter()
                    .filter(|a| failed_ids.contains(&a.id))
                    .cloned()
                    .collect();
                if !retry_apps.is_empty() {
                    let mut settings = self.wizard.settings.clone();
                    settings.prefer_quiet = false;
                    let queue: Vec<BulkUninstallEntry> = retry_apps
                        .into_iter()
                        .map(|a| BulkUninstallEntry::from_app(a, false, settings.automatizer_exe.is_some()))
                        .collect();
                    self.begin_uninstall_queue(queue, settings, context);
                }
            }
            Message::CloseProgressDialog => {
                let should_rescan =
                    !self.last_run_was_simulated && self.progress_snapshot.completed_count > 0;
                self.dialog = ActiveDialog::None;
                if should_rescan {
                    self.handle_message(Message::StartScan, context);
                }
            }
        }
    }

    fn open_wizard_for_apps(&mut self, selected: Vec<AppEntry>, quiet: bool, force_delete: bool) {
        if selected.is_empty() {
            self.status_note = "Select at least one application first.".to_string();
            return;
        }
        let mut settings = UninstallationSettings::default();
        settings.prefer_quiet = quiet;
        let auto_avail = settings.automatizer_exe.is_some();

        let sel_ids: HashSet<String> = selected.iter().map(|a| a.id.clone()).collect();
        let related_candidates: Vec<(AppEntry, bool)> = find_related_entries(&sel_ids, &self.apps)
            .into_iter()
            .cloned()
            .map(|a| (a, false))
            .collect();

        let mut entries: Vec<BulkUninstallEntry> = selected
            .into_iter()
            .map(|app| {
                let mut e = BulkUninstallEntry::from_app(app, quiet, auto_avail);
                if force_delete {
                    e.force_delete_only = true;
                    e.is_quiet = true;
                    e.quiet_possible = true;
                    e.uninstall_possible = e.app.install_location.is_some();
                }
                e
            })
            .collect();

        if settings.intelligent_sorting {
            sort_intelligently(&mut entries);
        }

        self.wizard = WizardState {
            entries,
            related_candidates,
            running_processes: Vec::new(),
            settings,
        };
        self.refresh_wizard_running_processes();
        self.dialog = ActiveDialog::UninstallWizard;
    }

    fn refresh_wizard_running_processes(&mut self) {
        let wizard_apps: Vec<AppEntry> = self
            .wizard
            .entries
            .iter()
            .map(|e| e.app.clone())
            .collect();
        self.wizard.running_processes = find_running_processes_for_apps(&wizard_apps);
    }

    fn begin_uninstall_queue(
        &mut self,
        queue: Vec<BulkUninstallEntry>,
        settings: UninstallationSettings,
        context: &windows_reactor::ComponentContext<Self>,
    ) {
        let ctrl = TaskControl::new(&queue);
        self.progress_snapshot = ctrl.snapshot();
        self.progress_control = Some(Arc::clone(&ctrl));
        self.last_run_was_simulated = settings.simulate;
        self.dialog = ActiveDialog::UninstallProgress;

        let ctrl_bg = Arc::clone(&ctrl);
        context.spawn_background(move |_cancel| {
            let _ = run_bulk_uninstall_task(queue, settings, ctrl_bg);
            Message::UninstallTaskCompleted
        });
        self.progress_timer = Some(context.set_timeout(
            Duration::from_millis(180),
            Message::PollUninstallProgress,
        ));
    }

    fn execute_action(
        &mut self,
        target_id: Option<String>,
        action: &str,
        context: &windows_reactor::ComponentContext<Self>,
    ) {
        match action {
            "reload" => self.handle_message(Message::StartScan, context),
            "open_bcul" => self.handle_message(Message::OpenBculFile, context),
            "save_bcul" => self.handle_message(Message::SaveBculFile, context),
            "export_json" => self.handle_message(Message::ExportSelectedJson, context),
            "export_bat" => self.handle_message(Message::ExportSelectedBatch, context),
            "export_ps1" => self.handle_message(Message::ExportStorePs1, context),
            "toggle_legend" => self.show_legend = !self.show_legend,
            "toggle_toolbar" => self.show_toolbar = !self.show_toolbar,
            "toggle_treemap" => self.show_treemap = !self.show_treemap,
            "toggle_sidebar" => self.show_sidebar = !self.show_sidebar,
            "toggle_statusbar" => self.show_statusbar = !self.show_statusbar,
            "toggle_colorblind" => {
                self.colorblind = !self.colorblind;
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            "preset_default" => self.handle_message(Message::ApplyPreset(FilterPreset::Default), context),
            "preset_basic" => self.handle_message(Message::ApplyPreset(FilterPreset::OnlyBasic), context),
            "preset_sys" => self.handle_message(Message::ApplyPreset(FilterPreset::OnlySystemComponents), context),
            "preset_all" => self.handle_message(Message::ApplyPreset(FilterPreset::Everything), context),
            "preset_startup" => self.handle_message(Message::ApplyPreset(FilterPreset::OnlyAutostart), context),
            "preset_browsers" => self.handle_message(Message::ApplyPreset(FilterPreset::OnlyWebBrowsers), context),
            "cat_tweaks" => self.handle_message(Message::ApplyPreset(FilterPreset::CategoryTweaks), context),
            "cat_orphans" => self.handle_message(Message::ApplyPreset(FilterPreset::CategoryUnregistered), context),
            "cat_updates" => self.handle_message(Message::ApplyPreset(FilterPreset::CategoryUpdates), context),
            "cat_invalid" => self.handle_message(Message::ApplyPreset(FilterPreset::CategoryInvalid), context),
            "cat_winfeatures" => self.handle_message(Message::ApplyPreset(FilterPreset::CategoryWindowsFeatures), context),
            "cat_store" => self.handle_message(Message::ApplyPreset(FilterPreset::CategoryStoreApps), context),
            "properties" => self.handle_message(Message::OpenProperties(target_id), context),
            "edit_note" => self.handle_message(Message::OpenEditNote, context),
            "copy_advanced" => self.handle_message(Message::OpenClipboardTemplate, context),
            "copy_name" | "copy_guid" | "copy_reg" | "copy_uninstall" | "copy_full" => {
                let sel = self.effective_selected_apps(target_id.as_deref());
                let text: Vec<String> = sel
                    .iter()
                    .map(|a| match action {
                        "copy_name" => a.display_name.clone(),
                        "copy_guid" => a.bundle_provider_key.clone().unwrap_or_default(),
                        "copy_reg" => a.registry_path.clone().unwrap_or_default(),
                        "copy_uninstall" => a.uninstall_string.clone().unwrap_or_default(),
                        _ => format_clipboard_template(
                            a,
                            "{DisplayName} | {DisplayVersion} | {Publisher} | {InstallLocation} | {UninstallString}",
                        ),
                    })
                    .filter(|s| !s.is_empty())
                    .collect();
                if !text.is_empty() && win32::copy_text_to_clipboard(&text.join("\r\n")) {
                    self.status_note = format!("Copied {} item(s) to clipboard", text.len());
                }
            }
            "open_install_dir" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(p) = app.install_location.as_deref() {
                        win32::reveal_in_explorer(p);
                    }
                }
            }
            "open_uninstaller_dir" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(p) = app
                        .uninstaller_full_filename
                        .as_deref()
                        .or(app.uninstaller_location.as_deref())
                    {
                        win32::reveal_in_explorer(p);
                    }
                }
            }
            "open_source_dir" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(p) = app.install_source.as_deref() {
                        win32::reveal_in_explorer(p);
                    }
                }
            }
            "open_web" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(url) = app.about_url.as_deref() {
                        win32::open_url_or_path(url);
                    }
                }
            }
            "open_regedit" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(reg) = app.registry_path.as_deref() {
                        win32::open_in_regedit(reg);
                    }
                }
            }
            "search_google" | "search_alternativeto" | "search_github" | "search_fosshub" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    let q = app.display_name.replace(' ', "+");
                    let url = match action {
                        "search_alternativeto" => format!("https://alternativeto.net/browse/search/?q={q}"),
                        "search_github" => format!("https://github.com/search?q={q}"),
                        "search_fosshub" => format!("https://www.fosshub.com/search/{q}/"),
                        _ => format!("https://www.google.com/search?q={q}"),
                    };
                    win32::open_url_or_path(&url);
                }
            }
            "bcul_exclude" => {
                self.handle_message(Message::AddSelectedToBcul { exclude: true }, context);
            }
            "bcul_include" => {
                self.handle_message(Message::AddSelectedToBcul { exclude: false }, context);
            }
            "tool_startup" => self.section = NavSection::Startup,
            "tool_leftovers" => self.section = NavSection::Leftovers,
            "tool_settings" => self.section = NavSection::Settings,
            "tool_appwiz" => win32::open_url_or_path("appwiz.cpl"),
            "tool_cleanmgr" => win32::open_url_or_path("cleanmgr.exe"),
            "tool_rstrui" => win32::open_url_or_path("rstrui.exe"),
            "about" => self.handle_message(Message::OpenAbout, context),
            "target_window" => self.handle_message(Message::OpenTargetWindow, context),
            "uninstall" => {
                let apps: Vec<AppEntry> = self
                    .effective_selected_apps(target_id.as_deref())
                    .into_iter()
                    .cloned()
                    .collect();
                self.open_wizard_for_apps(apps, false, false);
            }
            "quiet" => {
                let apps: Vec<AppEntry> = self
                    .effective_selected_apps(target_id.as_deref())
                    .into_iter()
                    .cloned()
                    .collect();
                self.open_wizard_for_apps(apps, true, false);
            }
            "force_uninstall" | "manual" => {
                let apps: Vec<AppEntry> = self
                    .effective_selected_apps(target_id.as_deref())
                    .into_iter()
                    .cloned()
                    .collect();
                self.open_wizard_for_apps(apps, false, action == "force_uninstall");
            }
            "modify" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(cmd) = app.modify_path.as_deref().filter(|s| !s.trim().is_empty()) {
                        let _ = std::process::Command::new("cmd.exe")
                            .args(["/C", cmd])
                            .spawn();
                        self.status_note = format!("Launched Modify for {}", app.display_name);
                    }
                }
            }
            _ => {}
        }
    }
}
