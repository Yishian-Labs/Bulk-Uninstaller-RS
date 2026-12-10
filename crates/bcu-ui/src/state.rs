//! Application state, messages, and view-model helpers for Bulk-Uninstaller-RS.

use crate::app_shell::{ExecutionPlan, MainShellBridge, ShellMsg, window_theme_from_pref};
use crate::migration_page::{MigrationMsg, MigrationState};
use crate::wheel_hook::TABLE_HOVERED;
use bcu_core::{
    discover_installed_apps_progressive, export_apps_xml, export_batch_script, export_store_ps1,
    format_clipboard_template, format_kb, sort_app_indices_with_groups,
    system_prefers_dark_mode, tr_fmt, tr_key, win32, AppEntry, AppField, AppSettings, BasicFilterState,
    ComparisonMethod, ConfidenceLevel, DiscoveryConfig, DoubleClickAction, Filter, FilterCondition,
    FilterPreset, RowCategoryColor, SavedWindowPlacement, SortColumn, ThemePreference,
    TreemapRect, UninstallList, UninstallerType, YesNoAsk,
};
use bcu_core::junk::{
    delete_junk_nodes, export_junk_reg_backup, JunkCleanupReport, JunkManager, JunkNode,
};
use bcu_core::startup::{
    assign_startup_entries, backup_startup_entry, delete_startup_entry, discover_all_startups,
    discover_fast_startups, discover_scheduled_tasks, move_startup_to_registry,
    open_startup_exe_location, open_startup_link_location, open_startup_location,
    run_startup_command, set_startup_all_users, set_startup_enabled, sort_startup_items,
    toggle_service_state, StartupEntryItem, StartupKind, StartupSortColumn,
};
use bcu_core::uninstaller::{
    capture_window_under_cursor, find_related_entries, find_running_processes_for_apps_ex,
    resolve_target_path, sort_intelligently, terminate_processes, terminate_single_process,
    BulkUninstallEntry, RestorePointsMode, RunningAppProcess, TargetMatchResult,
    UninstallationSettings,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_reactor::{
    Color, ColorScheme, ComponentTimer, ElementObservation, ElementRef, EncodedImage, ScrollView,
    ScrollViewMetrics, WindowPlacement, WindowSize,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Applications,
    Startup,
    Services,
    ScheduledTasks,
    BrowserHelpers,
    Leftovers,
    Migration,
    Settings,
}

impl NavSection {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Applications => "apps",
            Self::Startup => "startup",
            Self::Services => "services",
            Self::ScheduledTasks => "tasks",
            Self::BrowserHelpers => "bho",
            Self::Leftovers => "leftovers",
            Self::Migration => "migration",
            Self::Settings => "settings",
        }
    }

    pub fn from_tag(tag: &str) -> Self {
        match tag {
            "startup" => Self::Startup,
            "services" => Self::Services,
            "tasks" => Self::ScheduledTasks,
            "bho" => Self::BrowserHelpers,
            "leftovers" => Self::Leftovers,
            "migration" => Self::Migration,
            "settings" => Self::Settings,
            _ => Self::Applications,
        }
    }
}

#[derive(Clone)]
pub enum ActiveDialog {
    None,
    Properties {
        ids: Vec<String>,
        active_idx: usize,
        reg_values: Vec<(String, String)>,
    },
    EditNote,
    ClipboardTemplate,
    RenameKey {
        app_id: String,
        reg_path: String,
        draft: String,
    },
    About,
    TargetWindow,
    ProtectedWarning {
        protected_names: Vec<String>,
        clean_apps: Vec<AppEntry>,
        quiet: bool,
        force_delete: bool,
    },
    UninstallWizard,
    JunkReview,
    FirstStart,
    RateApps {
        ids: Vec<String>,
        score: u8,
    },
    ConfirmDeleteReg {
        ids: Vec<String>,
    },
    ConfirmMigrationOverwrite {
        out_dir: PathBuf,
    },
}

impl PartialEq for ActiveDialog {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None)
            | (Self::EditNote, Self::EditNote)
            | (Self::ClipboardTemplate, Self::ClipboardTemplate)
            | (Self::About, Self::About)
            | (Self::TargetWindow, Self::TargetWindow)
            | (Self::UninstallWizard, Self::UninstallWizard)
            | (Self::JunkReview, Self::JunkReview)
            | (Self::FirstStart, Self::FirstStart) => true,
            (
                Self::Properties {
                    ids: a,
                    active_idx: ai,
                    reg_values: ar,
                },
                Self::Properties {
                    ids: b,
                    active_idx: bi,
                    reg_values: br,
                },
            ) => a == b && ai == bi && ar == br,
            (
                Self::RenameKey {
                    app_id: a1,
                    reg_path: a2,
                    draft: a3,
                },
                Self::RenameKey {
                    app_id: b1,
                    reg_path: b2,
                    draft: b3,
                },
            ) => a1 == b1 && a2 == b2 && a3 == b3,
            (
                Self::ProtectedWarning {
                    protected_names: p1,
                    clean_apps: c1,
                    quiet: q1,
                    force_delete: f1,
                },
                Self::ProtectedWarning {
                    protected_names: p2,
                    clean_apps: c2,
                    quiet: q2,
                    force_delete: f2,
                },
            ) => p1 == p2 && c1.len() == c2.len() && q1 == q2 && f1 == f2,
            (
                Self::RateApps { ids: a, score: s1 },
                Self::RateApps { ids: b, score: s2 },
            ) => a == b && s1 == s2,
            (Self::ConfirmDeleteReg { ids: a }, Self::ConfirmDeleteReg { ids: b }) => a == b,
            (
                Self::ConfirmMigrationOverwrite { out_dir: a },
                Self::ConfirmMigrationOverwrite { out_dir: b },
            ) => a == b,
            _ => false,
        }
    }
}

impl Eq for ActiveDialog {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableRowEntry {
    GroupHeader {
        key: String,
        title: String,
        count: usize,
        collapsed: bool,
    },
    App(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupKindFilter {
    #[default]
    All,
    RunKeys,
    Folders,
}

impl StartupKindFilter {
    pub fn matches(self, kind: StartupKind) -> bool {
        let is_normal = matches!(
            kind,
            StartupKind::RunRegistry | StartupKind::RunOnceRegistry | StartupKind::StartupFolder
        );
        if !is_normal {
            return false;
        }
        match self {
            Self::All => true,
            Self::RunKeys => matches!(
                kind,
                StartupKind::RunRegistry | StartupKind::RunOnceRegistry
            ),
            Self::Folders => kind == StartupKind::StartupFolder,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskStateFilter {
    #[default]
    All,
    Enabled,
    Disabled,
}

impl TaskStateFilter {
    pub fn matches(self, disabled: bool) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => !disabled,
            Self::Disabled => disabled,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum UnifiedManagerScope {
    #[default]
    All,
    Startup,
    Services,
    Tasks,
    BrowserHelpers,
}

impl UnifiedManagerScope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Startup,
        Self::Services,
        Self::Tasks,
        Self::BrowserHelpers,
    ];

    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::All => "mgr.scope.all",
            Self::Startup => "nav.startup",
            Self::Services => "nav.services",
            Self::Tasks => "nav.tasks",
            Self::BrowserHelpers => "nav.bho",
        };
        tr_key(lang, key)
    }

    pub fn matches(self, kind: StartupKind) -> bool {
        match self {
            Self::All => true,
            Self::Startup => matches!(
                kind,
                StartupKind::RunRegistry | StartupKind::RunOnceRegistry | StartupKind::StartupFolder
            ),
            Self::Services => kind == StartupKind::WindowsService,
            Self::Tasks => kind == StartupKind::ScheduledTask,
            Self::BrowserHelpers => kind == StartupKind::BrowserHelper,
        }
    }
}

#[derive(Clone, Debug)]
pub enum SettingOp {
    SetLanguageCode(String),
    SetTheme(ThemePreference),
    ConfirmUninstall(bool),
    AskRemoveLoudItems(bool),
    AutoLoadDefaultList(bool),
    SingleInstance(bool),
    UseGroups(bool),
    DoubleClick(DoubleClickAction),
    ScanRegistry(bool),
    ScanDrives(bool),
    ScanPredefined(bool),
    ScanChocolatey(bool),
    ScanScoop(bool),
    ScanSteam(bool),
    ScanStoreApps(bool),
    ScanOculus(bool),
    ScanWinFeatures(bool),
    ScanWinUpdates(bool),
    ScanWinGet(bool),
    FoldersAutoDetect(bool),
    FoldersRemovable(bool),
    CustomProgramDirs(String),
    ComputeSizes(bool),
    CacheCerts(bool),
    CacheAppInfo(bool),
    QuietAutomatization(bool),
    QuietKillStuck(bool),
    QuietRetryFailedOnce(bool),
    QuietAutoKillStuck(bool),
    PreferQuietDefault(bool),
    UninstallConcurrency(bool),
    MaxConcurrent(usize),
    OneLoudLimit(bool),
    DisableManualCollisionProtection(bool),
    IntelligentUninstallerSorting(bool),
    PreventShutdown(bool),
    SimulateUninstall(bool),
    RestoreMode(RestorePointsMode),
    ExternalEnable(bool),
    ExternalPreCommands(String),
    ExternalPostCommands(String),
    RemoveJunkMode(YesNoAsk),
    ShowAllBadJunk(bool),
    BackupLeftoversMode(YesNoAsk),
    BrowseBackupDir,
    AddProgramFolder,
    CreateRegBackups(bool),
    FeedbackNagNeverShow(bool),
    DpiAware(bool),
    SeparateManagerTabs(bool),
    ShowTweaks(bool),
    AdvancedMode(bool),
    SendStatistics(bool),
    LocalRatings(bool),
    CheckForUpdates(bool),
    ClearAllCaches,
    ResetDefaults,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceFilter {
    #[default]
    All,
    Running,
    Stopped,
    Disabled,
}

impl ServiceFilter {
    pub fn matches(self, item: &StartupEntryItem) -> bool {
        if item.kind != StartupKind::WindowsService {
            return false;
        }
        match self {
            Self::All => true,
            Self::Running => item.service_running,
            Self::Stopped => !item.service_running && !item.disabled,
            Self::Disabled => item.disabled,
        }
    }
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
    pub step: usize,
    pub entries: Vec<(BulkUninstallEntry, bool)>,
    pub related_candidates: Vec<(AppEntry, bool)>,
    pub running_processes: Vec<RunningAppProcess>,
    pub settings: UninstallationSettings,
    pub quiet_requested: bool,
}

#[derive(Clone)]
pub enum Message {
    Navigate(NavSection),
    StartScan,
    PollScanProgress,
    ScanCompleted(Vec<AppEntry>, Vec<StartupEntryItem>),
    WindowResized(WindowSize),
    WindowPlacementChanged(WindowPlacement),
    SavePlacementDebounced,

    // Selection & sorting
    SelectApp { id: String, toggle: bool },
    RowDoubleTapped(String),
    SelectFromTreemap { id: String, toggle: bool },
    HorizontalScrollWheel(i16),
    SelectAll,
    DeselectAll,
    InvertSelection,
    SortBy(SortColumn),
    ToggleGroupCollapsed(String),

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
    DeleteDefaultBcul,
    ToggleBculFilterEnabled(usize, bool),
    RemoveBculFilter(usize),
    AddEmptyBculFilter,
    AddFromBculFile,
    SelectBculFilter(usize),
    UpdateBculFilterName(usize, String),
    UpdateBculFilterExclude(usize, bool),
    AddBculCondition(usize),
    RemoveBculCondition(usize, usize),
    SelectBculCondition(usize),
    ToggleBculConditionEnabled(usize, usize, bool),
    UpdateBculCondText(usize, usize, String),
    UpdateBculCondMethod(usize, usize, usize),
    UpdateBculCondTarget(usize, usize, usize),
    UpdateBculCondInvert(usize, usize, bool),
    AddSelectedToBcul { exclude: bool },

    // View toggles
    ToggleLegend(bool),
    ToggleLogTreemap(bool),

    // Export / Clipboard / OS actions
    SaveDefaultBcul,
    ExportSelectedJson,
    ExportSelectedXml,
    ExportSelectedBatch,
    ExportStorePs1,
    OpenProperties(Option<String>),
    PropertiesSwitchApp(usize),
    PropertiesTabChanged(usize),
    ExportPropertiesTxt,
    OpenAppRegedit(String),
    OpenEditNote,
    NoteDraftChanged(String),
    SaveNote,
    OpenRenameKey(Option<String>),
    RenameDraftChanged(String),
    ConfirmRenameKey,
    OpenClipboardTemplate,
    ClipboardTemplateDraftChanged(String),
    CopyWithTemplate,
    OpenAbout,
    CloseDialog,
    RateScoreChanged(u8),
    ConfirmRateApps,
    ConfirmDeleteRegistryEntries,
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

    // Phase 3: Uninstall Wizard (5-step modal in front of main window)
    WizardProceedWithoutProtected,
    WizardNextStep,
    WizardPrevStep,
    WizardProcessPollTick,
    WizardToggleRelated(usize, bool),
    WizardToggleEntryIncluded(usize, bool),
    WizardToggleEntryQuiet(usize, bool),
    WizardMoveEntry(usize, isize),
    WizardSmartSortNow,
    WizardTerminateSingleProcess(u32),
    WizardKillRunningProcesses,
    WizardRefreshRunningProcesses,
    WizardTogglePreventShutdown(bool),
    WizardToggleRestorePoint(bool),
    WizardToggleIntelligentSort(bool),
    WizardToggleDisableProtection(bool),
    WizardToggleSimulate(bool),
    WizardToggleAutoKillStuck(bool),
    WizardToggleRetryFailed(bool),
    WizardToggleGenerateQuiet(bool),
    WizardToggleGenStuckKill(bool),
    WizardToggleDaemon(bool),
    WizardToggleConcurrent(bool),
    WizardChangeMaxConcurrent(i32),
    WizardToggleOneLoud(bool),
    StartBulkUninstall,

    // Phase 4: Startup Manager, Windows Services, Scheduled Tasks & BHOs
    RefreshStartups,
    StartupScanCompleted(Vec<StartupEntryItem>, Vec<(String, bool)>),
    ScheduledTasksCompleted(Vec<StartupEntryItem>, Vec<(String, bool)>),
    StartupSearchChanged(String),
    StartupKindFilterChanged(StartupKindFilter),
    ServiceSearchChanged(String),
    ServiceFilterChanged(ServiceFilter),
    TaskSearchChanged(String),
    TaskFilterChanged(TaskStateFilter),
    BhoSearchChanged(String),
    BhoFilterChanged(TaskStateFilter),
    UnifiedScopeChanged(UnifiedManagerScope),
    UnifiedSearchChanged(String),
    SortStartupBy(StartupSortColumn),
    ToggleShowProtectedStartups(bool),
    SelectStartup(String),
    StartupContextAction { id: String, action: String },
    ToggleStartupEnabled(String),
    ToggleServiceRunning { service_name: String, start: bool },
    OpenStartupLoc(String),
    DeleteStartupEntry(String),

    // Phase 5: Settings, Setup Wizard, Theme & i18n
    SystemColorSchemeChanged(ColorScheme),
    SettingsTabChanged(usize),
    UpdateSetting(SettingOp),
    OpenFirstStartWizard,
    FirstStartStep(usize),
    FinishFirstStart,

    // Phase 4: Junk & Leftover Cleaner
    ScanOrphanLeftovers,
    ScanAppsJunk { open_modal: bool },
    JunkScanCompleted {
        nodes: Vec<JunkNode>,
        open_modal: bool,
        title: String,
    },
    ToggleJunkSelected(usize, bool),
    SelectJunkMinConfidence(ConfidenceLevel),
    SelectAllJunk(bool),
    ToggleJunkMoveToTrash(bool),
    InspectJunkNode(usize),
    OpenJunkLocation(usize),
    ExportJunkBackupFile,
    CleanSelectedJunk,

    // Migration module
    Migration(MigrationMsg),
    ConfirmMigrationExportOverwrite,
}

pub struct TreemapCache {
    pub key: (u64, bool, bool, bool, i32, i32),
    pub rects: Vec<TreemapRect>,
}

pub struct BulkUninstallerApp {
    pub section: NavSection,
    pub apps: Vec<AppEntry>,
    pub icon_cache: Rc<HashMap<String, EncodedImage>>,
    pub icon_by_norm_name: Rc<HashMap<String, EncodedImage>>,
    pub filtered_indices: Vec<usize>,
    pub filtered_apps_snapshot: Rc<Vec<AppEntry>>,
    pub table_rows_snapshot: Rc<Vec<TableRowEntry>>,
    pub filter_revision: u64,
    pub list_revision: u64,
    pub is_scanning: bool,

    pub selected_ids: HashSet<String>,
    pub primary_selected_id: Option<String>,
    pub sort_col: SortColumn,
    pub sort_asc: bool,
    pub collapsed_groups: HashSet<String>,

    pub basic_filter: BasicFilterState,
    pub advanced_mode: bool,
    pub advanced_list: UninstallList,
    pub adv_selected_filter_idx: Option<usize>,
    pub adv_selected_cond_idx: Option<usize>,
    pub adv_default_exists: bool,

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
    pub capture_timer: Option<ComponentTimer>,
    pub wizard_proc_timer: Option<ComponentTimer>,
    pub shell_bridge: Option<Rc<MainShellBridge>>,
    pub initial_scan_started: bool,

    // Phase 4: Startup Manager & Junk Cleaner
    pub startups: Vec<StartupEntryItem>,
    pub startups_loaded: bool,
    pub startups_scanning: bool,
    pub scheduled_tasks_loaded: bool,
    pub scheduled_tasks_scanning: bool,
    pub startup_search: String,
    pub startup_kind_filter: StartupKindFilter,
    pub service_search: String,
    pub service_filter: ServiceFilter,
    pub task_search: String,
    pub task_filter: TaskStateFilter,
    pub bho_search: String,
    pub bho_filter: TaskStateFilter,
    pub unified_manager_scope: UnifiedManagerScope,
    pub unified_manager_search: String,
    pub startup_sort_col: StartupSortColumn,
    pub startup_sort_asc: bool,
    pub show_protected_startups: bool,
    pub startup_selected_id: Option<String>,
    pub startup_entries_snapshot: Rc<Vec<StartupEntryItem>>,
    pub startup_snapshot_rev: u64,
    pub service_entries_snapshot: Rc<Vec<StartupEntryItem>>,
    pub service_snapshot_rev: u64,
    pub task_entries_snapshot: Rc<Vec<StartupEntryItem>>,
    pub task_snapshot_rev: u64,
    pub bho_entries_snapshot: Rc<Vec<StartupEntryItem>>,
    pub bho_snapshot_rev: u64,
    pub unified_entries_snapshot: Rc<Vec<StartupEntryItem>>,
    pub unified_snapshot_rev: u64,

    pub junk_nodes: Vec<JunkNode>,
    pub junk_nodes_snapshot: Rc<Vec<(usize, JunkNode)>>,
    pub junk_snapshot_rev: u64,
    pub junk_scanning: bool,
    pub junk_move_to_trash: bool,
    pub junk_selected_detail_idx: Option<usize>,
    pub junk_last_report: Option<JunkCleanupReport>,
    pub junk_title_context: String,

    // Phase 5: Settings & Setup Wizard
    pub settings: AppSettings,
    pub settings_tab: usize,
    pub first_start_step: usize,
    pub system_is_dark: bool,

    pub status_note: String,
    pub initial_placement: Option<WindowPlacement>,
    pub placement_save_timer: Option<ComponentTimer>,
    pub window_size: WindowSize,
    pub table_scroll_ref: ElementRef<ScrollView>,
    pub table_hdr_h_scroll_ref: ElementRef<ScrollView>,
    pub table_scroll_metrics: Rc<Cell<ScrollViewMetrics>>,
    pub _table_scroll_obs: ElementObservation,
    pub pending_h_scroll_x: Option<f64>,
    pub last_h_wheel_at: Option<Instant>,
    pub treemap_cache: RefCell<Option<TreemapCache>>,
    pub scan_progress_slot: Option<Arc<Mutex<Option<(Vec<AppEntry>, Vec<StartupEntryItem>)>>>>,
    pub scan_poll_timer: Option<ComponentTimer>,
    pub migration: MigrationState,
}

impl BulkUninstallerApp {
    pub fn new(apps_init: bool) -> Self {
        let (settings, settings_existed) = AppSettings::load_or_default();
        let initial_placement = settings.window_placement.map(|wp| WindowPlacement {
            x: wp.x,
            y: wp.y,
            width: wp.width.max(760),
            height: wp.height.max(520),
            maximized: wp.maximized,
        });
        let init_lang = settings.effective_lang_code();
        let mut init_adv_list = UninstallList::default();
        let mut init_adv_mode = settings.advanced_mode;
        if settings.auto_load_default_list {
            let def_bcul = AppSettings::default_bcul_path();
            if let Ok(raw) = std::fs::read_to_string(&def_bcul) {
                if let Some(list) = UninstallList::from_bcul_xml(&raw) {
                    init_adv_list = list;
                    init_adv_mode = true;
                }
            }
        }
        let table_scroll_ref = ElementRef::<ScrollView>::new();
        let table_hdr_h_scroll_ref = ElementRef::<ScrollView>::new();
        let table_scroll_metrics = Rc::new(Cell::new(ScrollViewMetrics::default()));
        let metrics_cell = Rc::clone(&table_scroll_metrics);
        let hdr_sync_ref = table_hdr_h_scroll_ref.clone();
        let last_hdr_x = Rc::new(Cell::new(-1.0_f64));
        let _table_scroll_obs = table_scroll_ref.observe_view(move |m| {
            metrics_cell.set(m);
            if (m.horizontal_offset - last_hdr_x.get()).abs() > 0.25 {
                last_hdr_x.set(m.horizontal_offset);
                let _ = hdr_sync_ref.request_scroll_to(m.horizontal_offset, 0.0, false, |_| {});
            }
        });
        Self {
            section: NavSection::Applications,
            apps: Vec::new(),
            icon_cache: Rc::new(HashMap::new()),
            icon_by_norm_name: Rc::new(HashMap::new()),
            filtered_indices: Vec::new(),
            filtered_apps_snapshot: Rc::new(Vec::new()),
            table_rows_snapshot: Rc::new(Vec::new()),
            filter_revision: 1,
            list_revision: 1,
            is_scanning: apps_init,
            selected_ids: HashSet::new(),
            primary_selected_id: None,
            sort_col: settings.sort_column,
            sort_asc: settings.sort_ascending,
            collapsed_groups: HashSet::new(),
            basic_filter: BasicFilterState {
                hide_microsoft: settings.hide_microsoft,
                display_orphans: settings.display_orphans,
                show_system_components: settings.show_system_components,
                show_protected: settings.show_protected_apps,
                show_tweaks: settings.show_tweaks,
                show_updates: settings.discovery.scan_win_updates,
                show_win_features: settings.discovery.scan_win_features,
                show_store_apps: settings.show_store_apps,
                show_winget: settings.discovery.scan_winget,
                ..BasicFilterState::default()
            },
            advanced_mode: init_adv_mode,
            adv_selected_filter_idx: (!init_adv_list.filters.is_empty()).then_some(0),
            adv_selected_cond_idx: init_adv_list
                .filters
                .first()
                .and_then(|f| (!f.conditions.is_empty()).then_some(0)),
            adv_default_exists: AppSettings::default_bcul_path().is_file(),
            advanced_list: init_adv_list,
            show_legend: settings.show_legend,
            show_toolbar: settings.show_toolbar,
            show_treemap: settings.show_treemap,
            show_sidebar: settings.show_sidebar,
            show_statusbar: settings.show_statusbar,
            treemap_log_scale: settings.treemap_log_scale,
            use_checkboxes: settings.use_checkboxes,
            colorblind: settings.colorblind,
            highlight_special: settings.highlight_special,
            test_certificates: settings.discovery.test_certificates,
            test_invalid: settings.test_invalid,
            dialog: if apps_init && !settings_existed && !settings.first_start_completed {
                ActiveDialog::FirstStart
            } else {
                ActiveDialog::None
            },
            properties_tab: 0,
            note_draft: String::new(),
            clipboard_template_draft:
                "{DisplayName} | {DisplayVersion} | {Publisher} | {UninstallString}".to_string(),
            target_state: TargetWindowState::default(),
            wizard: WizardState::default(),
            capture_timer: None,
            wizard_proc_timer: None,
            shell_bridge: None,
            initial_scan_started: false,
            startups: Vec::new(),
            startups_loaded: false,
            startups_scanning: false,
            scheduled_tasks_loaded: false,
            scheduled_tasks_scanning: false,
            startup_search: String::new(),
            startup_kind_filter: StartupKindFilter::All,
            service_search: String::new(),
            service_filter: ServiceFilter::All,
            task_search: String::new(),
            task_filter: TaskStateFilter::All,
            bho_search: String::new(),
            bho_filter: TaskStateFilter::All,
            unified_manager_scope: UnifiedManagerScope::All,
            unified_manager_search: String::new(),
            startup_sort_col: StartupSortColumn::Name,
            startup_sort_asc: true,
            show_protected_startups: settings.show_protected_startups,
            startup_selected_id: None,
            startup_entries_snapshot: Rc::new(Vec::new()),
            startup_snapshot_rev: 1,
            service_entries_snapshot: Rc::new(Vec::new()),
            service_snapshot_rev: 1,
            task_entries_snapshot: Rc::new(Vec::new()),
            task_snapshot_rev: 1,
            bho_entries_snapshot: Rc::new(Vec::new()),
            bho_snapshot_rev: 1,
            unified_entries_snapshot: Rc::new(Vec::new()),
            unified_snapshot_rev: 1,
            junk_nodes: Vec::new(),
            junk_nodes_snapshot: Rc::new(Vec::new()),
            junk_snapshot_rev: 1,
            junk_scanning: false,
            junk_move_to_trash: settings.junk_move_to_trash,
            junk_selected_detail_idx: None,
            junk_last_report: None,
            junk_title_context: String::new(),
            settings,
            settings_tab: 0,
            first_start_step: 0,
            system_is_dark: system_prefers_dark_mode(),
            status_note: tr_key(init_lang, "common.scanning").to_string(),
            initial_placement,
            placement_save_timer: None,
            window_size: WindowSize {
                width: initial_placement.map(|p| p.width as f64).unwrap_or(1440.0),
                height: initial_placement.map(|p| p.height as f64).unwrap_or(860.0),
            },
            table_scroll_ref,
            table_hdr_h_scroll_ref,
            table_scroll_metrics,
            _table_scroll_obs,
            pending_h_scroll_x: None,
            last_h_wheel_at: None,
            treemap_cache: RefCell::new(None),
            scan_progress_slot: None,
            scan_poll_timer: None,
            migration: MigrationState::default(),
        }
    }

    pub fn apply_app_selection(&mut self, id: &str, toggle: bool) {
        if toggle {
            if !self.selected_ids.remove(id) {
                self.selected_ids.insert(id.to_string());
            }
        } else {
            self.selected_ids.clear();
            self.selected_ids.insert(id.to_string());
        }
        self.primary_selected_id = Some(id.to_string());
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

    pub fn scroll_to_app_in_table(&self, id: &str) {
        if let Some(row_pos) = self.table_rows_snapshot.iter().position(|r| match r {
            TableRowEntry::App(app_idx) => self.filtered_apps_snapshot[*app_idx].id == id,
            TableRowEntry::GroupHeader { .. } => false,
        }) {
            let metrics = self.table_scroll_metrics.get();
            let mut row_top = 0.0_f64;
            let mut total_h = 0.0_f64;
            for (i, r) in self.table_rows_snapshot.iter().enumerate() {
                let h = match r {
                    TableRowEntry::GroupHeader { .. } => 32.0,
                    TableRowEntry::App(_) => 33.0,
                };
                if i < row_pos {
                    row_top += h;
                }
                total_h += h;
            }
            let row_h = 33.0_f64;
            let vp_h = if metrics.viewport_height > 40.0 {
                metrics.viewport_height
            } else {
                (self.window_size.height - 380.0).max(200.0)
            };
            let max_y = if metrics.extent_height > vp_h {
                (metrics.extent_height - vp_h).max(0.0)
            } else {
                (total_h - vp_h).max(0.0)
            };
            let target_y = (row_top - (vp_h - row_h) * 0.5).clamp(0.0, max_y);
            let _ = self.table_scroll_ref.request_scroll_to(
                metrics.horizontal_offset,
                target_y,
                false,
                |_| {},
            );
        }
    }

    pub fn build_discovery_config(&self) -> DiscoveryConfig {
        let mut cfg = self.settings.discovery.clone();
        cfg.test_certificates = self.test_certificates;
        cfg.cache_app_info = self.settings.cache_app_info;
        cfg.scan_win_features = self.basic_filter.show_win_features;
        cfg.scan_win_updates = self.basic_filter.show_updates;
        cfg.scan_winget = self.basic_filter.show_winget;
        cfg
    }

    fn set_bg_thread_below_normal() {
        unsafe {
            windows_sys::Win32::System::Threading::SetThreadPriority(
                windows_sys::Win32::System::Threading::GetCurrentThread(),
                -1,
            );
        }
    }

    pub fn trigger_scan(&mut self, context: &windows_reactor::ComponentContext<Self>) {
        let cfg = self.build_discovery_config();
        let slot: Arc<Mutex<Option<(Vec<AppEntry>, Vec<StartupEntryItem>)>>> =
            Arc::new(Mutex::new(None));
        let slot_bg = Arc::clone(&slot);
        self.scan_progress_slot = Some(slot);
        self.scan_poll_timer = Some(context.set_timeout(
            Duration::from_millis(120),
            Message::PollScanProgress,
        ));
        context.spawn_background(move |_cancel| {
            Self::set_bg_thread_below_normal();
            let (apps, startups) = discover_installed_apps_progressive(&cfg, |s1_apps, s1_st| {
                if let Ok(mut guard) = slot_bg.lock() {
                    *guard = Some((s1_apps, s1_st));
                }
            });
            Message::ScanCompleted(apps, startups)
        });
    }

    fn apply_scan_batch(
        &mut self,
        apps: Vec<AppEntry>,
        fast_startups: Vec<StartupEntryItem>,
        is_final: bool,
    ) {
        let total = apps.len();
        self.apps = apps;
        self.rebuild_icon_cache();
        if is_final {
            self.is_scanning = false;
        }
        self.recompute_filtered();
        if !self.startups_scanning {
            let prev_tasks: Vec<StartupEntryItem> = if self.scheduled_tasks_loaded {
                self.startups
                    .iter()
                    .filter(|s| s.kind == StartupKind::ScheduledTask)
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            self.startups = fast_startups;
            self.startups.extend(prev_tasks);
            self.startups_loaded = true;
            self.recompute_startup_snapshots();
        }
        let lang = self.lang();
        self.status_note = if is_final {
            format!(
                "{} ({total} / {})",
                tr_key(lang, "common.ready"),
                self.filtered_indices.len()
            )
        } else {
            format!("{} ({total})", tr_key(lang, "status.scanning_stage1"))
        };
    }

    pub fn rebuild_icon_cache(&mut self) {
        let mut by_id = HashMap::with_capacity(self.apps.len());
        let mut by_name = HashMap::with_capacity(self.apps.len());
        for app in &mut self.apps {
            if let Some(bytes) = app.icon_bytes.take() {
                if !bytes.is_empty() {
                    let arc: Arc<[u8]> = Arc::from(bytes);
                    let img = EncodedImage::new(arc);
                    let norm_name: String = app
                        .display_name_trimmed()
                        .chars()
                        .filter(char::is_ascii_alphanumeric)
                        .map(|c| c.to_ascii_lowercase())
                        .collect();
                    if norm_name.len() >= 2 {
                        by_name.entry(norm_name).or_insert_with(|| img.clone());
                    }
                    by_id.insert(app.id.clone(), img);
                }
            }
        }
        self.icon_cache = Rc::new(by_id);
        self.icon_by_norm_name = Rc::new(by_name);
    }

    fn filter_and_sort_startups(
        &self,
        search: &str,
        predicate: impl Fn(&StartupEntryItem) -> bool,
    ) -> Rc<Vec<StartupEntryItem>> {
        let q = search.trim().to_ascii_lowercase();
        let mut vec: Vec<StartupEntryItem> = self
            .startups
            .iter()
            .filter(|item| {
                (self.show_protected_startups || !item.is_protected)
                    && predicate(item)
                    && (q.is_empty()
                        || item.program_name.to_ascii_lowercase().contains(&q)
                        || item.publisher.to_ascii_lowercase().contains(&q)
                        || item.command.to_ascii_lowercase().contains(&q)
                        || item.location_display.to_ascii_lowercase().contains(&q)
                        || item
                            .service_name
                            .as_deref()
                            .is_some_and(|s| s.to_ascii_lowercase().contains(&q))
                        || item
                            .parent_app_name
                            .as_deref()
                            .is_some_and(|p| p.to_ascii_lowercase().contains(&q)))
            })
            .cloned()
            .collect();
        sort_startup_items(&mut vec, self.startup_sort_col, self.startup_sort_asc);
        Rc::new(vec)
    }

    pub fn recompute_startup_snapshots(&mut self) {
        self.startup_entries_snapshot = self.filter_and_sort_startups(&self.startup_search, |item| {
            self.startup_kind_filter.matches(item.kind)
        });
        self.startup_snapshot_rev = self.startup_snapshot_rev.wrapping_add(1);

        self.service_entries_snapshot = self.filter_and_sort_startups(&self.service_search, |item| {
            self.service_filter.matches(item)
        });
        self.service_snapshot_rev = self.service_snapshot_rev.wrapping_add(1);

        self.task_entries_snapshot = self.filter_and_sort_startups(&self.task_search, |item| {
            item.kind == StartupKind::ScheduledTask && self.task_filter.matches(item.disabled)
        });
        self.task_snapshot_rev = self.task_snapshot_rev.wrapping_add(1);

        self.bho_entries_snapshot = self.filter_and_sort_startups(&self.bho_search, |item| {
            item.kind == StartupKind::BrowserHelper && self.bho_filter.matches(item.disabled)
        });
        self.bho_snapshot_rev = self.bho_snapshot_rev.wrapping_add(1);

        self.unified_entries_snapshot =
            self.filter_and_sort_startups(&self.unified_manager_search, |item| {
                match self.unified_manager_scope {
                    UnifiedManagerScope::All => true,
                    UnifiedManagerScope::Startup => self.startup_kind_filter.matches(item.kind),
                    UnifiedManagerScope::Services => self.service_filter.matches(item),
                    UnifiedManagerScope::Tasks => {
                        item.kind == StartupKind::ScheduledTask
                            && self.task_filter.matches(item.disabled)
                    }
                    UnifiedManagerScope::BrowserHelpers => {
                        item.kind == StartupKind::BrowserHelper
                            && self.bho_filter.matches(item.disabled)
                    }
                }
            });
        self.unified_snapshot_rev = self.unified_snapshot_rev.wrapping_add(1);
    }

    pub fn recompute_junk_snapshot(&mut self) {
        let snap: Vec<(usize, JunkNode)> = self.junk_nodes.iter().cloned().enumerate().collect();
        self.junk_nodes_snapshot = Rc::new(snap);
        self.junk_snapshot_rev = self.junk_snapshot_rev.wrapping_add(1);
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

        let lang = self.lang();
        sort_app_indices_with_groups(
            &mut self.filtered_indices,
            &self.apps,
            self.sort_col,
            self.sort_asc,
            self.settings.use_groups,
            lang,
        );
        let snap: Vec<AppEntry> = self
            .filtered_indices
            .iter()
            .map(|&idx| {
                let mut e = self.apps[idx].clone();
                e.icon_bytes = None;
                e
            })
            .collect();

        let mut rows = Vec::with_capacity(snap.len() + 32);
        if self.settings.use_groups && !snap.is_empty() {
            let mut run_start = 0usize;
            while run_start < snap.len() {
                let gk = self.sort_col.group_key(&snap[run_start], lang);
                let mut run_end = run_start + 1;
                while run_end < snap.len()
                    && self.sort_col.group_key(&snap[run_end], lang).key == gk.key
                {
                    run_end += 1;
                }
                let collapsed = self.collapsed_groups.contains(&gk.key);
                rows.push(TableRowEntry::GroupHeader {
                    key: gk.key,
                    title: gk.title,
                    count: run_end - run_start,
                    collapsed,
                });
                if !collapsed {
                    for i in run_start..run_end {
                        rows.push(TableRowEntry::App(i));
                    }
                }
                run_start = run_end;
            }
        } else {
            for i in 0..snap.len() {
                rows.push(TableRowEntry::App(i));
            }
        }

        self.filtered_apps_snapshot = Rc::new(snap);
        self.table_rows_snapshot = Rc::new(rows);
        self.filter_revision = self.filter_revision.wrapping_add(1);
        self.list_revision = self.list_revision.wrapping_add(1);
    }

    pub fn lang(&self) -> &'static str {
        self.settings.effective_lang_code()
    }

    pub fn load_reg_values_for_app(app: &AppEntry) -> Vec<(String, String)> {
        let Some(raw_path) = app.registry_path.as_deref() else {
            return Vec::new();
        };
        let normalized = raw_path.trim().trim_end_matches('\\');
        let (hive, subkey) = if let Some(s) = normalized
            .strip_prefix("HKEY_LOCAL_MACHINE\\")
            .or_else(|| normalized.strip_prefix("HKLM\\"))
        {
            (win32::RegHive::LocalMachine, s)
        } else if let Some(s) = normalized
            .strip_prefix("HKEY_CURRENT_USER\\")
            .or_else(|| normalized.strip_prefix("HKCU\\"))
        {
            (win32::RegHive::CurrentUser, s)
        } else {
            return Vec::new();
        };
        let Some(map) = win32::read_reg_values_map(hive, subkey, win32::RegView::Default) else {
            return Vec::new();
        };
        let mut pairs: Vec<(String, String)> = map
            .into_values()
            .map(|(k, v)| {
                let disp_k = if k.is_empty() { "(Default)".to_string() } else { k };
                let disp_v = match v {
                    win32::RegValue::String(s) => s,
                    win32::RegValue::Dword(d) => format!("{d} (0x{d:08X})"),
                    win32::RegValue::Binary(b) => format!("[{} bytes]", b.len()),
                    win32::RegValue::Other => "<binary/other>".to_string(),
                };
                (disp_k, disp_v)
            })
            .collect();
        pairs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
        pairs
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

    pub fn is_dark_theme(&self) -> bool {
        match self.settings.theme {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System => self.system_is_dark,
        }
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
        let is_dark = self.is_dark_theme();
        match cat.legend_and_treemap_argb(is_dark, self.colorblind, 240) {
            Some((a, r, g, b)) => Color::argb(a, r, g, b),
            None => Color::argb(240, 118, 152, 198),
        }
    }

    pub fn handle_message(&mut self, msg: Message, context: &windows_reactor::ComponentContext<Self>) {
        match msg {
            Message::Navigate(sec) => {
                self.section = sec;
                if sec != NavSection::Applications {
                    TABLE_HOVERED.store(false, Ordering::Relaxed);
                }
                match sec {
                    NavSection::Startup => {
                        if !self.startups_loaded && !self.startups_scanning {
                            self.trigger_startup_scan(context);
                        } else if !self.settings.separate_manager_tabs
                            && matches!(
                                self.unified_manager_scope,
                                UnifiedManagerScope::All | UnifiedManagerScope::Tasks
                            )
                            && !self.scheduled_tasks_loaded
                            && !self.scheduled_tasks_scanning
                        {
                            self.trigger_scheduled_tasks_scan(context);
                        }
                    }
                    NavSection::Services | NavSection::BrowserHelpers => {
                        if !self.startups_loaded && !self.startups_scanning {
                            self.trigger_startup_scan(context);
                        }
                    }
                    NavSection::ScheduledTasks => {
                        if !self.startups_loaded && !self.startups_scanning {
                            self.trigger_startup_scan(context);
                        } else if !self.scheduled_tasks_loaded && !self.scheduled_tasks_scanning {
                            self.trigger_scheduled_tasks_scan(context);
                        }
                    }
                    _ => {}
                }
            }
            Message::StartScan => {
                self.is_scanning = true;
                self.status_note = tr_key(self.lang(), "common.scanning").to_string();
                self.trigger_scan(context);
            }
            Message::PollScanProgress => {
                if !self.is_scanning {
                    self.scan_poll_timer = None;
                    self.scan_progress_slot = None;
                    return;
                }
                let batch = self
                    .scan_progress_slot
                    .as_ref()
                    .and_then(|s| s.lock().ok().and_then(|mut g| g.take()));
                if let Some((apps, startups)) = batch {
                    self.apply_scan_batch(apps, startups, false);
                }
                self.scan_poll_timer = Some(context.set_timeout(
                    Duration::from_millis(120),
                    Message::PollScanProgress,
                ));
            }
            Message::ScanCompleted(apps, fast_startups) => {
                self.scan_poll_timer = None;
                self.scan_progress_slot = None;
                self.apply_scan_batch(apps, fast_startups, true);
            }
            Message::WindowResized(size) => {
                if (size.width - self.window_size.width).abs() >= 1.0
                    || (size.height - self.window_size.height).abs() >= 1.0
                {
                    self.window_size = size;
                }
            }
            Message::WindowPlacementChanged(wp) => {
                let next = SavedWindowPlacement {
                    x: wp.x,
                    y: wp.y,
                    width: wp.width.max(760),
                    height: wp.height.max(520),
                    maximized: wp.maximized,
                };
                if self.settings.window_placement != Some(next) {
                    self.settings.window_placement = Some(next);
                    self.placement_save_timer = Some(context.set_timeout(
                        Duration::from_millis(800),
                        Message::SavePlacementDebounced,
                    ));
                }
            }
            Message::SavePlacementDebounced => {
                self.placement_save_timer = None;
                let _ = self.settings.save();
            }
            Message::SelectApp { id, toggle } => {
                self.apply_app_selection(&id, toggle);
            }
            Message::RowDoubleTapped(id) => {
                self.apply_app_selection(&id, false);
                match self.settings.double_click_action {
                    DoubleClickAction::Nothing => {}
                    DoubleClickAction::OpenProperties => {
                        self.handle_message(Message::OpenProperties(Some(id)), context);
                    }
                    DoubleClickAction::Uninstall => {
                        if let Some(app) = self.apps.iter().find(|a| a.id == id).cloned() {
                            self.open_wizard_for_apps(vec![app], false, false);
                        }
                    }
                    DoubleClickAction::QuietUninstall => {
                        if let Some(app) = self.apps.iter().find(|a| a.id == id).cloned() {
                            self.open_wizard_for_apps(vec![app], true, false);
                        }
                    }
                    DoubleClickAction::Modify => {
                        self.execute_action(Some(id), "modify", context);
                    }
                }
            }
            Message::SelectFromTreemap { id, toggle } => {
                self.apply_app_selection(&id, toggle);
                self.scroll_to_app_in_table(&id);
            }
            Message::HorizontalScrollWheel(delta) => {
                if self.section == NavSection::Applications && self.dialog == ActiveDialog::None {
                    let m = self.table_scroll_metrics.get();
                    let max_x = (m.extent_width - m.viewport_width).max(0.0);
                    let now = Instant::now();
                    let base_x = match (self.pending_h_scroll_x, self.last_h_wheel_at) {
                        (Some(px), Some(ts)) if now.duration_since(ts) < Duration::from_millis(220) => {
                            px
                        }
                        _ => m.horizontal_offset,
                    };
                    let step = -(delta as f64) * 0.9;
                    let target_x = if max_x > 0.0 {
                        (base_x + step).clamp(0.0, max_x)
                    } else {
                        (base_x + step).max(0.0)
                    };
                    self.pending_h_scroll_x = Some(target_x);
                    self.last_h_wheel_at = Some(now);
                    let _ = self.table_scroll_ref.request_scroll_to(
                        target_x,
                        m.vertical_offset,
                        false,
                        |_| {},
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
                self.status_note = tr_fmt(
                    self.lang(),
                    "status.sel_all",
                    &[&self.selected_ids.len().to_string()],
                );
            }
            Message::DeselectAll => {
                self.selected_ids.clear();
                self.primary_selected_id = None;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = tr_key(self.lang(), "status.sel_none").to_string();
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
                self.status_note = tr_fmt(
                    self.lang(),
                    "status.sel_inv",
                    &[&self.selected_ids.len().to_string()],
                );
            }
            Message::SortBy(col) => {
                if self.sort_col == col {
                    self.sort_asc = !self.sort_asc;
                } else {
                    self.sort_col = col;
                    self.sort_asc = true;
                    self.collapsed_groups.clear();
                }
                self.settings.sort_column = self.sort_col;
                self.settings.sort_ascending = self.sort_asc;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleGroupCollapsed(key) => {
                if !self.collapsed_groups.remove(&key) {
                    self.collapsed_groups.insert(key);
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
                self.settings.use_checkboxes = v;
                let _ = self.settings.save();
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleTestCertificates(v) => {
                self.test_certificates = v;
                self.settings.discovery.test_certificates = v;
                let _ = self.settings.save();
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleTestInvalid(v) => {
                self.test_invalid = v;
                self.settings.test_invalid = v;
                let _ = self.settings.save();
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleHighlightSpecial(v) => {
                self.highlight_special = v;
                self.settings.highlight_special = v;
                let _ = self.settings.save();
                self.list_revision = self.list_revision.wrapping_add(1);
            }
            Message::ToggleHideMicrosoft(v) => {
                self.basic_filter.hide_microsoft = v;
                self.settings.hide_microsoft = v;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleDisplayOrphans(v) => {
                self.basic_filter.display_orphans = v;
                self.settings.display_orphans = v;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleShowSystem(v) => {
                self.basic_filter.show_system_components = v;
                self.settings.show_system_components = v;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleShowProtected(v) => {
                self.basic_filter.show_protected = v;
                self.settings.show_protected_apps = v;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleShowTweaks(v) => {
                self.basic_filter.show_tweaks = v;
                self.settings.show_tweaks = v;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleShowUpdates(v) => {
                self.basic_filter.show_updates = v;
                self.settings.discovery.scan_win_updates = v;
                let _ = self.settings.save();
                self.recompute_filtered();
                if v {
                    self.trigger_scan(context);
                }
            }
            Message::ToggleShowWinFeatures(v) => {
                self.basic_filter.show_win_features = v;
                self.settings.discovery.scan_win_features = v;
                let _ = self.settings.save();
                self.recompute_filtered();
                if v {
                    self.trigger_scan(context);
                }
            }
            Message::ToggleShowStoreApps(v) => {
                self.basic_filter.show_store_apps = v;
                self.settings.show_store_apps = v;
                let _ = self.settings.save();
                self.recompute_filtered();
            }
            Message::ToggleShowWinGet(v) => {
                self.basic_filter.show_winget = v;
                self.settings.discovery.scan_winget = v;
                let _ = self.settings.save();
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
                self.status_note = tr_fmt(
                    self.lang(),
                    "status.preset_applied",
                    &[&self.filtered_indices.len().to_string()],
                );
            }
            Message::EnterAdvancedFiltering => {
                self.advanced_list = self.basic_filter.into_uninstall_list();
                self.advanced_mode = true;
                self.show_sidebar = true;
                self.adv_selected_filter_idx =
                    (!self.advanced_list.filters.is_empty()).then_some(0);
                self.adv_selected_cond_idx = self
                    .advanced_list
                    .filters
                    .first()
                    .and_then(|f| (!f.conditions.is_empty()).then_some(0));
                self.adv_default_exists = AppSettings::default_bcul_path().is_file();
                self.recompute_filtered();
            }
            Message::ExitAdvancedFiltering => {
                self.advanced_mode = false;
                self.recompute_filtered();
            }
            Message::OpenBculFile => {
                let lang = self.lang();
                if let Some(path) = win32::pick_open_file(
                    tr_key(lang, "bcul.open_title"),
                    &[
                        (tr_key(lang, "bcul.file_filter"), "*.bcul"),
                        (tr_key(lang, "dlg.all_files"), "*.*"),
                    ],
                ) {
                    if let Ok(xml) = std::fs::read_to_string(&path) {
                        if let Some(list) = UninstallList::from_bcul_xml(&xml) {
                            self.advanced_list = list;
                            self.advanced_mode = true;
                            self.show_sidebar = true;
                            self.adv_selected_filter_idx =
                                (!self.advanced_list.filters.is_empty()).then_some(0);
                            self.adv_selected_cond_idx = self
                                .advanced_list
                                .filters
                                .first()
                                .and_then(|f| (!f.conditions.is_empty()).then_some(0));
                            self.recompute_filtered();
                            self.status_note = tr_fmt(
                                self.lang(),
                                "bcul.loaded_file",
                                &[&path.display().to_string()],
                            );
                        }
                    }
                }
            }
            Message::SaveBculFile => {
                let lang = self.lang();
                if let Some(path) = win32::pick_save_file(
                    tr_key(lang, "bcul.save_title"),
                    "bcul",
                    "UninstallList.bcul",
                    &[(tr_key(lang, "bcul.file_filter"), "*.bcul")],
                ) {
                    let xml = self.advanced_list.to_bcul_xml();
                    if std::fs::write(&path, xml).is_ok() {
                        self.status_note = tr_fmt(
                            self.lang(),
                            "bcul.saved_file",
                            &[&path.display().to_string()],
                        );
                    }
                }
            }
            Message::DeleteDefaultBcul => {
                let p = AppSettings::default_bcul_path();
                if p.exists() && std::fs::remove_file(&p).is_ok() {
                    self.adv_default_exists = false;
                    self.status_note = tr_key(self.lang(), "bcul.default_deleted_msg").to_string();
                } else {
                    self.adv_default_exists = p.is_file();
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
                    self.adv_selected_filter_idx = if self.advanced_list.filters.is_empty() {
                        None
                    } else {
                        Some(idx.min(self.advanced_list.filters.len() - 1))
                    };
                    self.adv_selected_cond_idx = self
                        .adv_selected_filter_idx
                        .and_then(|fi| self.advanced_list.filters.get(fi))
                        .and_then(|f| (!f.conditions.is_empty()).then_some(0));
                    self.recompute_filtered();
                }
            }
            Message::AddEmptyBculFilter => {
                let n = self.advanced_list.filters.len() + 1;
                self.advanced_list.filters.push(Filter {
                    name: tr_fmt(self.lang(), "bcul.filter_prefix", &[&n.to_string()]),
                    exclude: false,
                    enabled: true,
                    conditions: vec![FilterCondition::default()],
                });
                let new_idx = self.advanced_list.filters.len() - 1;
                self.adv_selected_filter_idx = Some(new_idx);
                self.adv_selected_cond_idx = Some(0);
                self.recompute_filtered();
            }
            Message::AddFromBculFile => {
                let lang = self.lang();
                if let Some(path) = win32::pick_open_file(
                    tr_key(lang, "bcul.open"),
                    &[
                        (tr_key(lang, "bcul.file_filter"), "*.bcul"),
                        (tr_key(lang, "dlg.all_files"), "*.*"),
                    ],
                ) {
                    if let Ok(xml) = std::fs::read_to_string(&path) {
                        if let Some(list) = UninstallList::from_bcul_xml(&xml) {
                            let added = list.filters.len();
                            self.advanced_list.filters.extend(list.filters);
                            if self.adv_selected_filter_idx.is_none()
                                && !self.advanced_list.filters.is_empty()
                            {
                                self.adv_selected_filter_idx = Some(0);
                                self.adv_selected_cond_idx = self
                                    .advanced_list
                                    .filters
                                    .first()
                                    .and_then(|f| (!f.conditions.is_empty()).then_some(0));
                            }
                            self.recompute_filtered();
                            self.status_note = tr_fmt(
                                self.lang(),
                                "bcul.added_from_file",
                                &[&added.to_string(), &path.display().to_string()],
                            );
                        }
                    }
                }
            }
            Message::SelectBculFilter(idx) => {
                if idx < self.advanced_list.filters.len() {
                    self.adv_selected_filter_idx = Some(idx);
                    self.adv_selected_cond_idx = (!self.advanced_list.filters[idx]
                        .conditions
                        .is_empty())
                    .then_some(0);
                }
            }
            Message::UpdateBculFilterName(idx, name) => {
                if let Some(f) = self.advanced_list.filters.get_mut(idx) {
                    f.name = name;
                }
            }
            Message::UpdateBculFilterExclude(idx, exclude) => {
                if let Some(f) = self.advanced_list.filters.get_mut(idx) {
                    f.exclude = exclude;
                    self.recompute_filtered();
                }
            }
            Message::AddBculCondition(fidx) => {
                if let Some(f) = self.advanced_list.filters.get_mut(fidx) {
                    f.conditions.push(FilterCondition::default());
                    self.adv_selected_cond_idx = Some(f.conditions.len() - 1);
                    self.recompute_filtered();
                }
            }
            Message::RemoveBculCondition(fidx, cidx) => {
                if let Some(f) = self.advanced_list.filters.get_mut(fidx) {
                    if cidx < f.conditions.len() {
                        f.conditions.remove(cidx);
                        self.adv_selected_cond_idx = if f.conditions.is_empty() {
                            None
                        } else {
                            Some(cidx.min(f.conditions.len() - 1))
                        };
                        self.recompute_filtered();
                    }
                }
            }
            Message::SelectBculCondition(cidx) => {
                self.adv_selected_cond_idx = Some(cidx);
            }
            Message::ToggleBculConditionEnabled(fidx, cidx, enabled) => {
                if let Some(c) = self
                    .advanced_list
                    .filters
                    .get_mut(fidx)
                    .and_then(|f| f.conditions.get_mut(cidx))
                {
                    c.enabled = enabled;
                    self.recompute_filtered();
                }
            }
            Message::UpdateBculCondText(fidx, cidx, text) => {
                if let Some(c) = self
                    .advanced_list
                    .filters
                    .get_mut(fidx)
                    .and_then(|f| f.conditions.get_mut(cidx))
                {
                    c.filter_text = text;
                    self.recompute_filtered();
                }
            }
            Message::UpdateBculCondMethod(fidx, cidx, m_idx) => {
                if let (Some(c), Some(&m)) = (
                    self.advanced_list
                        .filters
                        .get_mut(fidx)
                        .and_then(|f| f.conditions.get_mut(cidx)),
                    ComparisonMethod::ALL.get(m_idx),
                ) {
                    c.comparison_method = m;
                    self.recompute_filtered();
                }
            }
            Message::UpdateBculCondTarget(fidx, cidx, t_idx) => {
                if let (Some(c), Some(&t)) = (
                    self.advanced_list
                        .filters
                        .get_mut(fidx)
                        .and_then(|f| f.conditions.get_mut(cidx)),
                    AppField::ALL_TARGETS.get(t_idx),
                ) {
                    c.target_property = t;
                    self.recompute_filtered();
                }
            }
            Message::UpdateBculCondInvert(fidx, cidx, invert) => {
                if let Some(c) = self
                    .advanced_list
                    .filters
                    .get_mut(fidx)
                    .and_then(|f| f.conditions.get_mut(cidx))
                {
                    c.invert_results = invert;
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
                if !self.advanced_list.filters.is_empty() {
                    let last = self.advanced_list.filters.len() - 1;
                    self.adv_selected_filter_idx = Some(last);
                    self.adv_selected_cond_idx = Some(0);
                }
                self.recompute_filtered();
            }
            Message::ToggleLegend(v) => {
                self.show_legend = v;
                self.settings.show_legend = v;
                let _ = self.settings.save();
            }
            Message::ToggleLogTreemap(v) => {
                self.treemap_log_scale = v;
                self.settings.treemap_log_scale = v;
                let _ = self.settings.save();
            }
            Message::SaveDefaultBcul => {
                let p = AppSettings::default_bcul_path();
                if let Some(parent) = p.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let list = if self.advanced_mode {
                    &self.advanced_list
                } else {
                    &self.basic_filter.into_uninstall_list()
                };
                if std::fs::write(&p, list.to_bcul_xml()).is_ok() {
                    self.adv_default_exists = true;
                    self.status_note = tr_key(self.lang(), "bcul.default_saved_msg").to_string();
                }
            }
            Message::ExportSelectedJson => {
                let sel = self.effective_selected_apps(None);
                if sel.is_empty() {
                    self.status_note = tr_key(self.lang(), "menu.file.export_selected").to_string();
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    tr_key(self.lang(), "menu.file.export_selected"),
                    "json",
                    "applications.json",
                    &[("JSON Files (*.json)", "*.json")],
                ) {
                    if let Ok(json) = serde_json::to_string_pretty(&sel) {
                        if std::fs::write(&path, json).is_ok() {
                            self.status_note = tr_fmt(
                                self.lang(),
                                "status.exported_to",
                                &[&sel.len().to_string(), &path.display().to_string()],
                            );
                        }
                    }
                }
            }
            Message::ExportSelectedXml => {
                let mut sel = self.effective_selected_apps(None);
                if sel.is_empty() {
                    sel = self.filtered_indices.iter().map(|&i| &self.apps[i]).collect();
                }
                if sel.is_empty() {
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    tr_key(self.lang(), "menu.file.export_xml"),
                    "xml",
                    "applications.xml",
                    &[("XML (*.xml)", "*.xml")],
                ) {
                    let xml = export_apps_xml(&sel);
                    if std::fs::write(&path, xml).is_ok() {
                        self.status_note = tr_fmt(
                            self.lang(),
                            "status.exported_to",
                            &[&sel.len().to_string(), &path.display().to_string()],
                        );
                    }
                }
            }
            Message::ExportSelectedBatch => {
                let sel = self.effective_selected_apps(None);
                if sel.is_empty() {
                    self.status_note = tr_key(self.lang(), "status.select_one_export").to_string();
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    tr_key(self.lang(), "menu.file.export_batch"),
                    "bat",
                    "uninstall_batch.bat",
                    &[("Batch (*.bat)", "*.bat")],
                ) {
                    let bat = export_batch_script(&sel);
                    if std::fs::write(&path, bat).is_ok() {
                        self.status_note = tr_fmt(
                            self.lang(),
                            "status.saved_batch",
                            &[&path.display().to_string()],
                        );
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
                    self.status_note = tr_key(self.lang(), "status.select_one_store").to_string();
                    return;
                }
                if let Some(path) = win32::pick_save_file(
                    tr_key(self.lang(), "menu.file.export_store_ps"),
                    "ps1",
                    "remove_store_apps.ps1",
                    &[("PowerShell (*.ps1)", "*.ps1")],
                ) {
                    let ps1 = export_store_ps1(&sel);
                    if std::fs::write(&path, ps1).is_ok() {
                        self.status_note = tr_fmt(
                            self.lang(),
                            "status.saved_ps1",
                            &[&path.display().to_string()],
                        );
                    }
                }
            }
            Message::OpenProperties(id_opt) => {
                let mut ids: Vec<String> = self
                    .effective_selected_apps(id_opt.as_deref())
                    .into_iter()
                    .map(|a| a.id.clone())
                    .collect();
                if ids.is_empty() {
                    if let Some(id) = id_opt.or_else(|| self.primary_selected_id.clone()) {
                        ids.push(id);
                    }
                }
                if let Some(first_id) = ids.first() {
                    let reg_values = self
                        .apps
                        .iter()
                        .find(|a| &a.id == first_id)
                        .map(Self::load_reg_values_for_app)
                        .unwrap_or_default();
                    self.properties_tab = 0;
                    self.dialog = ActiveDialog::Properties {
                        ids,
                        active_idx: 0,
                        reg_values,
                    };
                }
            }
            Message::PropertiesSwitchApp(idx) => {
                let target_id = if let ActiveDialog::Properties { ids, active_idx, .. } = &mut self.dialog {
                    if idx < ids.len() {
                        *active_idx = idx;
                        Some(ids[idx].clone())
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(id) = target_id {
                    let regs = self
                        .apps
                        .iter()
                        .find(|a| a.id == id)
                        .map(Self::load_reg_values_for_app)
                        .unwrap_or_default();
                    if let ActiveDialog::Properties { reg_values, .. } = &mut self.dialog {
                        *reg_values = regs;
                    }
                }
            }
            Message::PropertiesTabChanged(tab) => {
                self.properties_tab = tab;
            }
            Message::ExportPropertiesTxt => {
                if let ActiveDialog::Properties { ids, active_idx, reg_values } = &self.dialog {
                    if let Some(entry) = ids.get(*active_idx).and_then(|id| self.apps.iter().find(|a| &a.id == id)) {
                        let lang = self.lang();
                        let safe = entry.display_name.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
                        if let Some(path) = win32::pick_save_file(
                            tr_key(lang, "props.save_file"),
                            "txt",
                            &format!("{safe}_properties.txt"),
                            &[("Text Files (*.txt)", "*.txt")],
                        ) {
                            let mut txt = format!(
                                "{}\r\nPublisher: {}\r\nVersion: {}\r\nInstall Date: {}\r\nSize: {}\r\nArchitecture: {}\r\nUninstaller Kind: {}\r\nInstall Location: {}\r\nUninstall String: {}\r\nQuiet Uninstall String: {}\r\nRegistry Path: {}\r\nProduct Code: {}\r\nCertificate: {}\r\n",
                                entry.display_name,
                                entry.publisher,
                                entry.display_version,
                                entry.install_date.as_deref().unwrap_or("—"),
                                entry.format_size(),
                                entry.is_64_bit.label_i18n(lang),
                                entry.uninstaller_kind.display_name_i18n(lang),
                                entry.install_location.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "—".into()),
                                entry.uninstall_string.as_deref().unwrap_or("—"),
                                entry.quiet_uninstall_string.as_deref().unwrap_or("—"),
                                entry.registry_path.as_deref().unwrap_or("—"),
                                entry.bundle_provider_key.as_deref().unwrap_or("—"),
                                entry.certificate.label_i18n(lang),
                            );
                            if !reg_values.is_empty() {
                                txt.push_str(&format!(
                                    "\r\n--- {} ---\r\n",
                                    tr_key(lang, "props.reg_values")
                                ));
                                for (k, v) in reg_values {
                                    txt.push_str(&format!("{k}\t{v}\r\n"));
                                }
                            }
                            if std::fs::write(&path, txt).is_ok() {
                                self.status_note = tr_fmt(
                                    lang,
                                    "bcul.saved_file",
                                    &[&path.display().to_string()],
                                );
                            }
                        }
                    }
                }
            }
            Message::OpenAppRegedit(reg) => {
                win32::open_in_regedit(&reg);
            }
            Message::OpenRenameKey(id_opt) => {
                if let Some(app) = self.effective_selected_apps(id_opt.as_deref()).first() {
                    if let Some(reg) = app.registry_path.clone() {
                        let leaf = reg.rsplit('\\').next().unwrap_or("").to_string();
                        self.dialog = ActiveDialog::RenameKey {
                            app_id: app.id.clone(),
                            reg_path: reg,
                            draft: leaf,
                        };
                    } else {
                        self.status_note = tr_key(self.lang(), "props.err.no_reg").to_string();
                    }
                }
            }
            Message::RenameDraftChanged(s) => {
                if let ActiveDialog::RenameKey { draft, .. } = &mut self.dialog {
                    *draft = s;
                }
            }
            Message::ConfirmRenameKey => {
                let req = if let ActiveDialog::RenameKey { app_id, reg_path, draft } = &self.dialog {
                    Some((app_id.clone(), reg_path.clone(), draft.clone()))
                } else {
                    None
                };
                if let Some((app_id, reg_path, new_leaf)) = req {
                    match win32::rename_registry_key_full(&reg_path, &new_leaf) {
                        Ok(new_full) => {
                            if let Some(app) = self.apps.iter_mut().find(|a| a.id == app_id) {
                                app.registry_path = Some(new_full.clone());
                                app.registry_key_name = Some(new_leaf.trim().to_string());
                            }
                            self.recompute_filtered();
                            self.status_note = tr_fmt(
                                self.lang(),
                                "status.renamed_key",
                                &[&new_full],
                            );
                        }
                        Err(e) => {
                            self.status_note = tr_fmt(
                                self.lang(),
                                "status.rename_failed",
                                &[&e],
                            );
                        }
                    }
                    self.dialog = ActiveDialog::None;
                }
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
                self.status_note = tr_fmt(
                    self.lang(),
                    "status.updated_notes",
                    &[&ids.len().to_string()],
                );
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
                    self.status_note = tr_fmt(
                        self.lang(),
                        "status.copied_rows",
                        &[&lines.len().to_string()],
                    );
                }
                self.dialog = ActiveDialog::None;
            }
            Message::OpenAbout => self.dialog = ActiveDialog::About,
            Message::CloseDialog => self.dialog = ActiveDialog::None,
            Message::RateScoreChanged(score) => {
                if let ActiveDialog::RateApps { score: cur, .. } = &mut self.dialog {
                    *cur = score.clamp(1, 5);
                }
            }
            Message::ConfirmRateApps => {
                let req = if let ActiveDialog::RateApps { ids, score } = &self.dialog {
                    Some((ids.clone(), *score))
                } else {
                    None
                };
                if let Some((ids, score)) = req {
                    for id in &ids {
                        if let Some(app) = self.apps.iter().find(|a| &a.id == id) {
                            let key = app
                                .rating_id
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&app.display_name)
                                .to_string();
                            self.settings.app_ratings.insert(key, score);
                        }
                    }
                    let _ = self.settings.save();
                    self.dialog = ActiveDialog::None;
                    self.status_note = tr_fmt(
                        self.lang(),
                        "dlg.rate.saved",
                        &[&ids.len().to_string()],
                    );
                }
            }
            Message::ConfirmDeleteRegistryEntries => {
                let ids = if let ActiveDialog::ConfirmDeleteReg { ids } = &self.dialog {
                    ids.clone()
                } else {
                    Vec::new()
                };
                let bdir = self
                    .settings
                    .create_reg_backups
                    .then(|| self.settings.effective_backup_dir());
                let mut deleted = 0usize;
                let mut deleted_ids: HashSet<String> = HashSet::new();
                for id in &ids {
                    if let Some(app) = self.apps.iter().find(|a| &a.id == id) {
                        if let Some(reg) = app.registry_path.as_deref() {
                            if win32::delete_registry_key_full(reg, bdir.as_deref()).is_ok() {
                                deleted += 1;
                                deleted_ids.insert(id.clone());
                            }
                        }
                    }
                }
                if !deleted_ids.is_empty() {
                    self.apps.retain(|a| !deleted_ids.contains(&a.id));
                    for id in &deleted_ids {
                        self.selected_ids.remove(id);
                    }
                    self.recompute_filtered();
                }
                self.dialog = ActiveDialog::None;
                self.status_note = tr_fmt(
                    self.lang(),
                    "status.deleted_reg",
                    &[&deleted.to_string()],
                );
            }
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
                self.target_state.captured_window =
                    Some(tr_fmt(self.lang(), "target.move_mouse", &["3"]));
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
                        Some(tr_fmt(self.lang(), "target.move_mouse", &[&s.to_string()]));
                    self.capture_timer =
                        Some(context.set_timeout(Duration::from_secs(1), Message::WindowCaptureTick));
                } else {
                    self.capture_timer = None;
                    let lang = self.lang();
                    if let Some(info) = capture_window_under_cursor(std::process::id()) {
                        let path_str = info
                            .exe_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_default();
                        let win_title = if info.window_title.is_empty() {
                            tr_key(lang, "target.untitled")
                        } else {
                            &info.window_title
                        };
                        self.target_state.captured_window = Some(tr_fmt(
                            lang,
                            "target.captured",
                            &[win_title, &info.pid.to_string()],
                        ));
                        self.target_state.path_draft = path_str.clone();
                        if !path_str.is_empty() {
                            self.target_state.match_result =
                                Some(resolve_target_path(&PathBuf::from(&path_str), &self.apps));
                        }
                    } else {
                        self.target_state.captured_window =
                            Some(tr_key(lang, "target.capture_failed").to_string());
                    }
                }
            }
            Message::PickTargetExecutable => {
                let lang = self.lang();
                if let Some(p) = win32::pick_open_file(
                    tr_key(lang, "target.pick_exe_title"),
                    &[
                        (tr_key(lang, "target.pick_exe_filter"), "*.exe;*.lnk"),
                        (tr_key(lang, "dlg.all_files"), "*.*"),
                    ],
                ) {
                    let s = p.to_string_lossy().to_string();
                    self.target_state.path_draft = s;
                    self.target_state.match_result = Some(resolve_target_path(&p, &self.apps));
                }
            }
            Message::PickTargetFolder => {
                let lang = self.lang();
                if let Some(p) = win32::pick_folder(tr_key(lang, "target.pick_dir_title")) {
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
                self.apply_app_selection(&app_id, false);
                self.dialog = ActiveDialog::None;
                self.scroll_to_app_in_table(&app_id);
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
            Message::WizardProceedWithoutProtected => {
                if let ActiveDialog::ProtectedWarning {
                    clean_apps,
                    quiet,
                    force_delete,
                    ..
                } = std::mem::replace(&mut self.dialog, ActiveDialog::None)
                {
                    if !clean_apps.is_empty() {
                        self.build_and_open_wizard(clean_apps, quiet, force_delete);
                    }
                }
            }
            Message::WizardNextStep => {
                match self.wizard.step {
                    0 => self.wizard.step = 1,
                    1 => {
                        self.refresh_wizard_running_processes();
                        if self.wizard.running_processes.is_empty() {
                            self.wizard.step = 3;
                        } else {
                            self.wizard.step = 2;
                            self.wizard_proc_timer = Some(context.set_timeout(
                                Duration::from_millis(900),
                                Message::WizardProcessPollTick,
                            ));
                        }
                    }
                    2 => {
                        self.wizard_proc_timer = None;
                        self.wizard.step = 3;
                    }
                    3 => {
                        self.refresh_wizard_running_processes();
                        self.wizard.step = 4;
                    }
                    4 => self.handle_message(Message::StartBulkUninstall, context),
                    _ => {}
                }
            }
            Message::WizardPrevStep => {
                self.wizard_proc_timer = None;
                match self.wizard.step {
                    4 => self.wizard.step = 3,
                    3 => {
                        self.refresh_wizard_running_processes();
                        if self.wizard.running_processes.is_empty() {
                            self.wizard.step = 1;
                        } else {
                            self.wizard.step = 2;
                            self.wizard_proc_timer = Some(context.set_timeout(
                                Duration::from_millis(900),
                                Message::WizardProcessPollTick,
                            ));
                        }
                    }
                    2 => self.wizard.step = 1,
                    1 if !self.wizard.related_candidates.is_empty() => self.wizard.step = 0,
                    _ => {}
                }
            }
            Message::WizardProcessPollTick => {
                if self.dialog == ActiveDialog::UninstallWizard && self.wizard.step == 2 {
                    self.refresh_wizard_running_processes();
                    if self.wizard.running_processes.is_empty() {
                        self.wizard_proc_timer = None;
                        self.wizard.step = 3;
                    } else {
                        self.wizard_proc_timer = Some(context.set_timeout(
                            Duration::from_millis(900),
                            Message::WizardProcessPollTick,
                        ));
                    }
                } else {
                    self.wizard_proc_timer = None;
                }
            }
            Message::WizardToggleRelated(idx, checked) => {
                if let Some((app, flag)) = self.wizard.related_candidates.get_mut(idx) {
                    *flag = checked;
                    let id = app.id.clone();
                    if checked {
                        if !self.wizard.entries.iter().any(|(e, _)| e.app.id == id) {
                            let auto_avail = self.wizard.settings.automatizer_exe.is_some();
                            let entry = BulkUninstallEntry::from_app(
                                app.clone(),
                                self.wizard.settings.prefer_quiet,
                                auto_avail,
                            );
                            self.wizard.entries.push((entry, true));
                        }
                    } else {
                        self.wizard.entries.retain(|(e, _)| e.app.id != id);
                    }
                    self.refresh_wizard_running_processes();
                }
            }
            Message::WizardToggleEntryIncluded(idx, inc) => {
                if let Some((_, flag)) = self.wizard.entries.get_mut(idx) {
                    *flag = inc;
                }
            }
            Message::WizardToggleEntryQuiet(idx, quiet) => {
                if let Some((e, _)) = self.wizard.entries.get_mut(idx) {
                    if e.quiet_possible {
                        e.is_quiet = quiet;
                    }
                }
            }
            Message::WizardMoveEntry(idx, delta) => {
                let len = self.wizard.entries.len() as isize;
                let target = idx as isize + delta;
                if target >= 0 && target < len {
                    self.wizard.entries.swap(idx, target as usize);
                }
            }
            Message::WizardSmartSortNow => {
                let inc_map: HashMap<String, bool> = self
                    .wizard
                    .entries
                    .iter()
                    .map(|(e, inc)| (e.app.id.clone(), *inc))
                    .collect();
                let mut raw: Vec<BulkUninstallEntry> =
                    self.wizard.entries.drain(..).map(|(e, _)| e).collect();
                sort_intelligently(&mut raw);
                self.wizard.entries = raw
                    .into_iter()
                    .map(|e| {
                        let inc = inc_map.get(&e.app.id).copied().unwrap_or(true);
                        (e, inc)
                    })
                    .collect();
            }
            Message::WizardTerminateSingleProcess(pid) => {
                let _ = terminate_single_process(pid);
                self.refresh_wizard_running_processes();
                if self.wizard.running_processes.is_empty() && self.wizard.step == 2 {
                    self.wizard_proc_timer = None;
                    self.wizard.step = 3;
                }
            }
            Message::WizardKillRunningProcesses => {
                let pids: Vec<u32> = self.wizard.running_processes.iter().map(|p| p.pid).collect();
                let killed = terminate_processes(&pids);
                self.refresh_wizard_running_processes();
                self.status_note = tr_fmt(
                    self.lang(),
                    "status.killed_procs",
                    &[&killed.to_string()],
                );
                if self.wizard.running_processes.is_empty() && self.wizard.step == 2 {
                    self.wizard_proc_timer = None;
                    self.wizard.step = 3;
                }
            }
            Message::WizardRefreshRunningProcesses => {
                self.refresh_wizard_running_processes();
            }
            Message::WizardTogglePreventShutdown(v) => {
                self.wizard.settings.prevent_shutdown = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleRestorePoint(v) => {
                self.wizard.settings.restore_points_mode = if v {
                    RestorePointsMode::Always
                } else {
                    RestorePointsMode::Never
                };
                self.persist_wizard_settings();
            }
            Message::WizardToggleIntelligentSort(v) => {
                self.wizard.settings.intelligent_sorting = v;
                self.persist_wizard_settings();
                if v {
                    self.handle_message(Message::WizardSmartSortNow, context);
                }
            }
            Message::WizardToggleDisableProtection(v) => {
                self.wizard.settings.disable_protection = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleSimulate(v) => {
                self.wizard.settings.simulate = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleAutoKillStuck(v) => {
                self.wizard.settings.auto_kill_stuck_quiet = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleRetryFailed(v) => {
                self.wizard.settings.retry_failed_once = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleGenerateQuiet(v) => {
                self.wizard.settings.quiet_automatization = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleGenStuckKill(v) => {
                self.wizard.settings.quiet_automatization_kill_stuck = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleDaemon(v) => {
                self.wizard.settings.use_quiet_daemon = v;
                self.persist_wizard_settings();
            }
            Message::WizardToggleConcurrent(v) => {
                self.wizard.settings.concurrency_enabled = v;
                self.persist_wizard_settings();
            }
            Message::WizardChangeMaxConcurrent(delta) => {
                let next =
                    (self.wizard.settings.max_concurrent as i32 + delta).clamp(1, 10) as usize;
                self.wizard.settings.max_concurrent = next;
                self.persist_wizard_settings();
            }
            Message::WizardToggleOneLoud(v) => {
                self.wizard.settings.one_loud_limit = v;
                self.persist_wizard_settings();
            }
            Message::StartBulkUninstall => {
                self.wizard_proc_timer = None;
                let queue: Vec<BulkUninstallEntry> = self
                    .wizard
                    .entries
                    .drain(..)
                    .filter(|(_, inc)| *inc)
                    .map(|(e, _)| e)
                    .collect();
                if queue.is_empty() {
                    self.dialog = ActiveDialog::None;
                    return;
                }
                let settings = self.wizard.settings.clone();
                self.dialog = ActiveDialog::None;

                if let Some(bridge) = self.shell_bridge.as_ref() {
                    bridge.handoff_for_execution.set(true);
                    let plan = ExecutionPlan {
                        entries: queue,
                        settings,
                        app_settings: self.settings.clone(),
                        all_apps: self.apps.clone(),
                        startups: self.startups.clone(),
                        lang: self.lang(),
                        win_theme: window_theme_from_pref(self.settings.theme),
                    };
                    let _ = bridge.shell_sender.send(ShellMsg::BeginExecution(Box::new(plan)));
                }
            }

            // Phase 4: Startup Manager
            Message::RefreshStartups => self.trigger_startup_scan(context),
            Message::StartupScanCompleted(items, app_flags) => {
                self.startups_scanning = false;
                self.startups_loaded = true;
                self.scheduled_tasks_loaded = true;
                self.scheduled_tasks_scanning = false;
                let flag_map: HashMap<String, bool> = app_flags.into_iter().collect();
                for app in &mut self.apps {
                    if let Some(&v) = flag_map.get(&app.id) {
                        app.has_startups = v;
                    }
                }
                let total = items.len();
                self.startups = items;
                self.recompute_startup_snapshots();
                self.list_revision = self.list_revision.wrapping_add(1);
                self.status_note = tr_fmt(
                    self.lang(),
                    "startup.loaded_count",
                    &[&total.to_string()],
                );
            }
            Message::ScheduledTasksCompleted(mut tasks, app_flags) => {
                self.scheduled_tasks_scanning = false;
                self.scheduled_tasks_loaded = true;
                let flag_map: HashMap<String, bool> = app_flags.into_iter().collect();
                for app in &mut self.apps {
                    if let Some(&v) = flag_map.get(&app.id) {
                        if v {
                            app.has_startups = true;
                        }
                    }
                }
                self.startups.retain(|s| s.kind != StartupKind::ScheduledTask);
                let task_count = tasks.len();
                self.startups.append(&mut tasks);
                self.recompute_startup_snapshots();
                self.status_note = tr_fmt(
                    self.lang(),
                    "startup.added_tasks",
                    &[&task_count.to_string()],
                );
            }
            Message::StartupSearchChanged(s) => {
                self.startup_search = s;
                self.recompute_startup_snapshots();
            }
            Message::StartupKindFilterChanged(f) => {
                self.startup_kind_filter = f;
                self.recompute_startup_snapshots();
            }
            Message::ServiceSearchChanged(s) => {
                self.service_search = s;
                self.recompute_startup_snapshots();
            }
            Message::ServiceFilterChanged(f) => {
                self.service_filter = f;
                self.recompute_startup_snapshots();
            }
            Message::TaskSearchChanged(s) => {
                self.task_search = s;
                self.recompute_startup_snapshots();
            }
            Message::TaskFilterChanged(f) => {
                self.task_filter = f;
                self.recompute_startup_snapshots();
            }
            Message::BhoSearchChanged(s) => {
                self.bho_search = s;
                self.recompute_startup_snapshots();
            }
            Message::BhoFilterChanged(f) => {
                self.bho_filter = f;
                self.recompute_startup_snapshots();
            }
            Message::UnifiedScopeChanged(scope) => {
                self.unified_manager_scope = scope;
                if matches!(scope, UnifiedManagerScope::All | UnifiedManagerScope::Tasks)
                    && self.startups_loaded
                    && !self.scheduled_tasks_loaded
                    && !self.scheduled_tasks_scanning
                {
                    self.trigger_scheduled_tasks_scan(context);
                }
                self.recompute_startup_snapshots();
            }
            Message::UnifiedSearchChanged(s) => {
                self.unified_manager_search = s;
                self.recompute_startup_snapshots();
            }
            Message::SortStartupBy(col) => {
                if self.startup_sort_col == col {
                    self.startup_sort_asc = !self.startup_sort_asc;
                } else {
                    self.startup_sort_col = col;
                    self.startup_sort_asc = true;
                }
                self.recompute_startup_snapshots();
            }
            Message::ToggleShowProtectedStartups(v) => {
                self.show_protected_startups = v;
                self.settings.show_protected_startups = v;
                let _ = self.settings.save();
                self.recompute_startup_snapshots();
            }
            Message::SelectStartup(id) => {
                if self.startup_selected_id.as_deref() != Some(id.as_str()) {
                    self.startup_selected_id = Some(id);
                    self.startup_snapshot_rev = self.startup_snapshot_rev.wrapping_add(1);
                    self.service_snapshot_rev = self.service_snapshot_rev.wrapping_add(1);
                    self.task_snapshot_rev = self.task_snapshot_rev.wrapping_add(1);
                    self.bho_snapshot_rev = self.bho_snapshot_rev.wrapping_add(1);
                    self.unified_snapshot_rev = self.unified_snapshot_rev.wrapping_add(1);
                }
            }
            Message::StartupContextAction { id, action } => {
                self.startup_selected_id = Some(id.clone());
                let lang = self.lang();
                match action.as_str() {
                    "open_exe" => {
                        if let Some(entry) = self.startups.iter().find(|e| e.id == id) {
                            open_startup_exe_location(entry);
                        }
                    }
                    "open_link" => {
                        if let Some(entry) = self.startups.iter().find(|e| e.id == id) {
                            open_startup_link_location(entry);
                        }
                    }
                    "run_cmd" => {
                        if let Some(entry) = self.startups.iter().find(|e| e.id == id) {
                            match run_startup_command(entry) {
                                Ok(()) => {
                                    self.status_note = tr_fmt(
                                        lang,
                                        "status.launched_run",
                                        &[&entry.program_name],
                                    );
                                }
                                Err(e) => {
                                    self.status_note =
                                        tr_fmt(lang, "status.launch_failed", &[&e]);
                                }
                            }
                        }
                    }
                    "copy" => {
                        if let Some(entry) = self.startups.iter().find(|e| e.id == id) {
                            let line = format!(
                                "{} | {} | {}",
                                entry.program_name, entry.publisher, entry.command
                            );
                            win32::copy_text_to_clipboard(&line);
                            self.status_note = tr_key(lang, "startup.copied").to_string();
                        }
                    }
                    "backup" => {
                        let bdir = self.settings.effective_backup_dir();
                        if let Some(entry) = self.startups.iter().find(|e| e.id == id) {
                            match backup_startup_entry(entry, &bdir) {
                                Ok(path) => {
                                    win32::reveal_in_explorer(&path);
                                    self.status_note = tr_fmt(
                                        lang,
                                        "startup.backup_ok",
                                        &[&path.display().to_string()],
                                    );
                                }
                                Err(e) => {
                                    self.status_note =
                                        tr_fmt(lang, "startup.backup_err", &[&e]);
                                }
                            }
                        }
                    }
                    "move_reg" => {
                        if let Some(entry) = self.startups.iter_mut().find(|e| e.id == id) {
                            match move_startup_to_registry(entry) {
                                Ok(()) => {
                                    let name = entry.program_name.clone();
                                    self.recompute_startup_snapshots();
                                    self.status_note = tr_fmt(lang, "startup.moved_reg", &[&name]);
                                }
                                Err(e) => {
                                    self.status_note = tr_fmt(lang, "startup.move_err", &[&e]);
                                }
                            }
                        }
                    }
                    "toggle_all_users" => {
                        if let Some(entry) = self.startups.iter_mut().find(|e| e.id == id) {
                            let next = !entry.all_users;
                            match set_startup_all_users(entry, next) {
                                Ok(()) => {
                                    let name = entry.program_name.clone();
                                    self.recompute_startup_snapshots();
                                    let scope_lbl = tr_key(
                                        lang,
                                        if next {
                                            "startup.scope_all"
                                        } else {
                                            "startup.scope_user"
                                        },
                                    );
                                    self.status_note = tr_fmt(
                                        lang,
                                        "startup.scope_set",
                                        &[&name, scope_lbl],
                                    );
                                }
                                Err(e) => {
                                    self.status_note =
                                        tr_fmt(lang, "startup.scope_err", &[&e]);
                                }
                            }
                        }
                    }
                    "toggle_enabled" => {
                        self.handle_message(Message::ToggleStartupEnabled(id), context);
                    }
                    "delete" => {
                        self.handle_message(Message::DeleteStartupEntry(id), context);
                    }
                    _ => {}
                }
            }
            Message::ToggleStartupEnabled(id) => {
                self.startup_selected_id = Some(id.clone());
                let lang = self.lang();
                if let Some(entry) = self.startups.iter_mut().find(|e| e.id == id) {
                    let target_enable = entry.disabled;
                    match set_startup_enabled(entry, target_enable) {
                        Ok(()) => {
                            entry.disabled = !target_enable;
                            if entry.kind == StartupKind::BrowserHelper {
                                if let Some(guid) = entry.clsid.as_deref() {
                                    let base_sub = if entry.is_wow64 {
                                        r"HKEY_LOCAL_MACHINE\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\Browser Helper Objects"
                                    } else {
                                        r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Browser Helper Objects"
                                    };
                                    entry.registry_path = Some(if entry.disabled {
                                        format!(r"{base_sub}\AutorunsDisabled\{guid}")
                                    } else {
                                        format!(r"{base_sub}\{guid}")
                                    });
                                }
                            }
                            let msg_name = entry.program_name.clone();
                            self.recompute_startup_snapshots();
                            let state_lbl = tr_key(
                                lang,
                                if target_enable {
                                    "startup.filter.enabled"
                                } else {
                                    "startup.filter.disabled"
                                },
                            );
                            self.status_note =
                                tr_fmt(lang, "startup.toggled", &[state_lbl, &msg_name]);
                        }
                        Err(e) => {
                            self.status_note = tr_fmt(lang, "startup.toggle_err", &[&e]);
                        }
                    }
                }
            }
            Message::ToggleServiceRunning { service_name, start } => {
                let lang = self.lang();
                match toggle_service_state(&service_name, start) {
                    Ok(()) => {
                        for entry in &mut self.startups {
                            if entry.service_name.as_deref() == Some(service_name.as_str()) {
                                entry.service_running = start;
                            }
                        }
                        self.recompute_startup_snapshots();
                        let state_lbl = tr_key(
                            lang,
                            if start {
                                "startup.status.running"
                            } else {
                                "startup.status.stopped"
                            },
                        );
                        self.status_note = tr_fmt(
                            lang,
                            "startup.service_changed",
                            &[state_lbl, &service_name],
                        );
                    }
                    Err(e) => {
                        self.status_note = tr_fmt(lang, "startup.service_err", &[&e]);
                    }
                }
            }
            Message::OpenStartupLoc(id) => {
                if let Some(entry) = self.startups.iter().find(|e| e.id == id) {
                    open_startup_location(entry);
                }
            }
            Message::DeleteStartupEntry(id) => {
                let lang = self.lang();
                if let Some(idx) = self.startups.iter().position(|e| e.id == id) {
                    let bdir = self.settings.effective_backup_dir();
                    match delete_startup_entry(&self.startups[idx], Some(&bdir)) {
                        Ok(()) => {
                            let name = self.startups[idx].program_name.clone();
                            self.startups.remove(idx);
                            self.recompute_startup_snapshots();
                            self.status_note = tr_fmt(lang, "startup.deleted", &[&name]);
                        }
                        Err(e) => {
                            self.status_note = tr_fmt(lang, "startup.delete_err", &[&e]);
                        }
                    }
                }
            }

            // Phase 4: Junk & Leftover Cleaner
            Message::ScanOrphanLeftovers => {
                if self.junk_scanning {
                    return;
                }
                let lang = self.lang();
                self.junk_scanning = true;
                self.junk_last_report = None;
                self.junk_selected_detail_idx = None;
                self.status_note = tr_key(lang, "leftovers.scanning_pf").to_string();
                let orphan_title = tr_key(lang, "leftovers.orphan_pf_title").to_string();
                let raw_apps = self.apps.clone();
                context.spawn_background(move |_cancel| {
                    Self::set_bg_thread_below_normal();
                    let nodes = JunkManager::scan_program_files_orphans(&raw_apps);
                    Message::JunkScanCompleted {
                        nodes,
                        open_modal: false,
                        title: orphan_title,
                    }
                });
            }
            Message::ScanAppsJunk { open_modal } => {
                let targets: Vec<AppEntry> = self
                    .effective_selected_apps(None)
                    .into_iter()
                    .cloned()
                    .collect();
                if targets.is_empty() {
                    self.status_note =
                        tr_key(self.lang(), "status.select_one_first").to_string();
                    return;
                }
                let lang = self.lang();
                let title = if targets.len() == 1 {
                    tr_fmt(lang, "leftovers.title_app", &[&targets[0].display_name])
                } else {
                    tr_fmt(lang, "leftovers.title_apps", &[&targets.len().to_string()])
                };
                self.trigger_junk_scan_for(targets, open_modal, title, context);
            }
            Message::JunkScanCompleted {
                nodes,
                open_modal,
                title,
            } => {
                self.junk_scanning = false;
                let count = nodes.len();
                let pre_sel = nodes.iter().filter(|n| n.selected).count();
                self.junk_nodes = nodes;
                self.junk_selected_detail_idx = if count > 0 { Some(0) } else { None };
                self.junk_title_context = title;
                self.junk_last_report = None;
                self.recompute_junk_snapshot();
                if count == 0 {
                    self.status_note = tr_key(self.lang(), "leftovers.scan_none").to_string();
                } else {
                    self.status_note = tr_fmt(
                        self.lang(),
                        "leftovers.scan_found",
                        &[&count.to_string(), &pre_sel.to_string()],
                    );
                    if open_modal {
                        self.dialog = ActiveDialog::JunkReview;
                    }
                }
            }
            Message::ToggleJunkSelected(idx, val) => {
                if let Some(node) = self.junk_nodes.get_mut(idx) {
                    node.selected = val;
                    self.junk_selected_detail_idx = Some(idx);
                    self.recompute_junk_snapshot();
                }
            }
            Message::SelectJunkMinConfidence(min_level) => {
                for node in &mut self.junk_nodes {
                    node.selected = node.level() >= min_level;
                }
                self.recompute_junk_snapshot();
            }
            Message::SelectAllJunk(val) => {
                for node in &mut self.junk_nodes {
                    node.selected = val;
                }
                self.recompute_junk_snapshot();
            }
            Message::ToggleJunkMoveToTrash(val) => self.junk_move_to_trash = val,
            Message::InspectJunkNode(idx) => {
                if idx < self.junk_nodes.len() {
                    self.junk_selected_detail_idx = Some(idx);
                    self.recompute_junk_snapshot();
                }
            }
            Message::OpenJunkLocation(idx) => {
                if let Some(node) = self.junk_nodes.get(idx) {
                    match &node.kind {
                        bcu_core::junk::JunkKind::FileSystem { path, .. } => {
                            win32::reveal_in_explorer(path);
                        }
                        bcu_core::junk::JunkKind::RegistryKey { full_path }
                        | bcu_core::junk::JunkKind::RegistryValue { full_path, .. } => {
                            win32::open_in_regedit(full_path);
                        }
                        bcu_core::junk::JunkKind::Startup { entry } => open_startup_location(entry),
                    }
                }
            }
            Message::ExportJunkBackupFile => {
                let selected: Vec<&JunkNode> =
                    self.junk_nodes.iter().filter(|n| n.selected).collect();
                let targets: Vec<&JunkNode> = if selected.is_empty() {
                    self.junk_nodes.iter().collect()
                } else {
                    selected
                };
                let reg_text = export_junk_reg_backup(&targets);
                let lang = self.lang();
                if reg_text.is_empty() {
                    self.status_note = tr_key(lang, "leftovers.no_reg").to_string();
                } else if let Some(path) = win32::pick_save_file(
                    tr_key(lang, "leftovers.export_reg_title"),
                    "reg",
                    "bcu_junk_backup.reg",
                    &[(tr_key(lang, "leftovers.reg_filter"), "*.reg")],
                ) {
                    match std::fs::write(&path, reg_text) {
                        Ok(()) => {
                            self.status_note = tr_fmt(
                                lang,
                                "leftovers.export_reg_ok",
                                &[&path.display().to_string()],
                            );
                        }
                        Err(e) => {
                            self.status_note = tr_fmt(lang, "leftovers.export_reg_err", &[&e.to_string()]);
                        }
                    }
                }
            }
            Message::CleanSelectedJunk => {
                let refs: Vec<&JunkNode> =
                    self.junk_nodes.iter().filter(|n| n.selected).collect();
                let lang = self.lang();
                if refs.is_empty() {
                    self.status_note = tr_key(lang, "leftovers.no_sel").to_string();
                    return;
                }
                let bdir = Self::backup_dir();
                let report = delete_junk_nodes(&refs, self.junk_move_to_trash, Some(&bdir));
                self.junk_nodes.retain(|n| !n.selected);
                self.junk_selected_detail_idx = (!self.junk_nodes.is_empty()).then_some(0);
                self.recompute_junk_snapshot();
                self.status_note = tr_fmt(
                    lang,
                    "leftovers.cleaned",
                    &[
                        &report.deleted_count.to_string(),
                        &format_kb(report.freed_kb),
                        &report.failed_count.to_string(),
                    ],
                );
                self.junk_last_report = Some(report);
                if self.junk_nodes.is_empty() && self.dialog == ActiveDialog::JunkReview {
                    self.dialog = ActiveDialog::None;
                }
            }

            Message::Migration(MigrationMsg::TriggerScan) => {
                self.migration
                    .start_scan(&self.apps, &self.icon_cache, context);
            }
            Message::Migration(MigrationMsg::TriggerExport) => {
                if self.migration.exporting {
                    return;
                }
                if let Some(existing_dir) = self.migration.existing_export_dir() {
                    self.dialog = ActiveDialog::ConfirmMigrationOverwrite {
                        out_dir: existing_dir,
                    };
                } else {
                    self.migration.start_export(context);
                }
            }
            Message::Migration(MigrationMsg::OpenApp(idx)) => {
                crate::migration_page::open_migration_app(&self.migration, &self.apps, idx);
            }
            Message::Migration(MigrationMsg::OpenLocation(idx)) => {
                crate::migration_page::open_migration_location(&self.migration, &self.apps, idx);
            }
            Message::Migration(MigrationMsg::OpenRestoreLocation(idx)) => {
                crate::migration_page::open_restore_location(&self.migration, &self.apps, idx);
            }
            Message::Migration(m) => {
                self.migration.handle_message(m, context);
            }
            Message::ConfirmMigrationExportOverwrite => {
                self.dialog = ActiveDialog::None;
                self.migration.start_export(context);
            }

            // Phase 5: Settings, Setup Wizard, Theme & i18n
            Message::SystemColorSchemeChanged(scheme) => {
                self.system_is_dark = scheme == ColorScheme::Dark;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.filter_revision = self.filter_revision.wrapping_add(1);
            }
            Message::SettingsTabChanged(idx) => {
                self.settings_tab = idx.min(6);
            }
            Message::UpdateSetting(op) => {
                self.apply_setting_op(op);
            }
            Message::OpenFirstStartWizard => {
                self.first_start_step = 0;
                self.dialog = ActiveDialog::FirstStart;
            }
            Message::FirstStartStep(step) => {
                self.first_start_step = step.min(5);
            }
            Message::FinishFirstStart => {
                self.settings.first_start_completed = true;
                let _ = self.settings.save();
                self.dialog = ActiveDialog::None;
                self.status_note = tr_key(self.lang(), "fs.saved").to_string();
            }
        }
    }

    fn apply_setting_op(&mut self, op: SettingOp) {
        match op {
            SettingOp::SetLanguageCode(code) => {
                self.settings.language_code = code;
                self.recompute_filtered();
                self.recompute_startup_snapshots();
                self.recompute_junk_snapshot();
                self.status_note = tr_key(self.lang(), "common.ready").to_string();
            }
            SettingOp::SetTheme(t) => {
                self.settings.theme = t;
                self.list_revision = self.list_revision.wrapping_add(1);
                self.filter_revision = self.filter_revision.wrapping_add(1);
            }
            SettingOp::ConfirmUninstall(v) => self.settings.confirm_before_uninstall = v,
            SettingOp::AskRemoveLoudItems(v) => self.settings.ask_remove_loud_items = v,
            SettingOp::AutoLoadDefaultList(v) => self.settings.auto_load_default_list = v,
            SettingOp::SingleInstance(v) => self.settings.single_instance = v,
            SettingOp::UseGroups(v) => {
                self.settings.use_groups = v;
                if !v {
                    self.collapsed_groups.clear();
                }
                self.recompute_filtered();
            }
            SettingOp::DoubleClick(a) => self.settings.double_click_action = a,
            SettingOp::ScanRegistry(v) => self.settings.discovery.scan_registry = v,
            SettingOp::ScanDrives(v) => self.settings.discovery.scan_drives = v,
            SettingOp::ScanPredefined(v) => self.settings.discovery.scan_predefined = v,
            SettingOp::ScanChocolatey(v) => self.settings.discovery.scan_chocolatey = v,
            SettingOp::ScanScoop(v) => self.settings.discovery.scan_scoop = v,
            SettingOp::ScanSteam(v) => self.settings.discovery.scan_steam = v,
            SettingOp::ScanStoreApps(v) => self.settings.discovery.scan_store_apps = v,
            SettingOp::ScanOculus(v) => self.settings.discovery.scan_oculus = v,
            SettingOp::ScanWinFeatures(v) => {
                self.settings.discovery.scan_win_features = v;
                self.basic_filter.show_win_features = v;
            }
            SettingOp::ScanWinUpdates(v) => {
                self.settings.discovery.scan_win_updates = v;
                self.basic_filter.show_updates = v;
            }
            SettingOp::ScanWinGet(v) => {
                self.settings.discovery.scan_winget = v;
                self.basic_filter.show_winget = v;
            }
            SettingOp::FoldersAutoDetect(v) => self.settings.discovery.folders_auto_detect = v,
            SettingOp::FoldersRemovable(v) => self.settings.discovery.folders_scan_removable = v,
            SettingOp::CustomProgramDirs(raw) => {
                self.settings.discovery.custom_program_dirs = raw
                    .lines()
                    .map(|l| l.trim().trim_matches('"').trim())
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from)
                    .collect();
            }
            SettingOp::ComputeSizes(v) => self.settings.discovery.compute_sizes = v,
            SettingOp::CacheCerts(v) => self.settings.discovery.cache_certificates = v,
            SettingOp::CacheAppInfo(v) => self.settings.cache_app_info = v,
            SettingOp::QuietAutomatization(v) => self.settings.discovery.quiet_automatization = v,
            SettingOp::QuietKillStuck(v) => {
                self.settings.discovery.quiet_automatization_kill_stuck = v;
            }
            SettingOp::QuietRetryFailedOnce(v) => self.settings.quiet_retry_failed_once = v,
            SettingOp::QuietAutoKillStuck(v) => self.settings.quiet_auto_kill_stuck = v,
            SettingOp::PreferQuietDefault(v) => self.settings.prefer_quiet = v,
            SettingOp::UninstallConcurrency(v) => self.settings.uninstall_concurrency = v,
            SettingOp::MaxConcurrent(n) => self.settings.max_concurrent_uninstalls = n.clamp(1, 10),
            SettingOp::OneLoudLimit(v) => self.settings.one_loud_limit = v,
            SettingOp::DisableManualCollisionProtection(v) => {
                self.settings.disable_manual_collision_protection = v;
            }
            SettingOp::IntelligentUninstallerSorting(v) => {
                self.settings.intelligent_uninstaller_sorting = v;
            }
            SettingOp::PreventShutdown(v) => self.settings.prevent_shutdown = v,
            SettingOp::SimulateUninstall(v) => self.settings.simulate_uninstall = v,
            SettingOp::RestoreMode(m) => self.settings.restore_points_mode = m,
            SettingOp::ExternalEnable(v) => self.settings.external_enable = v,
            SettingOp::ExternalPreCommands(s) => self.settings.external_pre_commands = s,
            SettingOp::ExternalPostCommands(s) => self.settings.external_post_commands = s,
            SettingOp::RemoveJunkMode(m) => self.settings.remove_junk_mode = m,
            SettingOp::ShowAllBadJunk(v) => self.settings.show_all_bad_junk = v,
            SettingOp::BackupLeftoversMode(m) => self.settings.backup_leftovers_mode = m,
            SettingOp::BrowseBackupDir => {
                if let Some(dir) = win32::pick_folder(tr_key(self.lang(), "settings.grp.backup")) {
                    self.settings.backup_dir = Some(dir);
                    self.settings.backup_leftovers_mode = YesNoAsk::Yes;
                }
            }
            SettingOp::AddProgramFolder => {
                if let Some(dir) = win32::pick_folder(tr_key(self.lang(), "settings.fld.grp")) {
                    if !self
                        .settings
                        .discovery
                        .custom_program_dirs
                        .iter()
                        .any(|d| d == &dir)
                    {
                        self.settings.discovery.custom_program_dirs.push(dir);
                    }
                }
            }
            SettingOp::CreateRegBackups(v) => self.settings.create_reg_backups = v,
            SettingOp::FeedbackNagNeverShow(v) => self.settings.feedback_nag_never_show = v,
            SettingOp::DpiAware(v) => self.settings.dpi_aware = v,
            SettingOp::SeparateManagerTabs(v) => {
                self.settings.separate_manager_tabs = v;
                if !v
                    && matches!(
                        self.section,
                        NavSection::Services | NavSection::ScheduledTasks | NavSection::BrowserHelpers
                    )
                {
                    self.unified_manager_scope = match self.section {
                        NavSection::Services => UnifiedManagerScope::Services,
                        NavSection::ScheduledTasks => UnifiedManagerScope::Tasks,
                        NavSection::BrowserHelpers => UnifiedManagerScope::BrowserHelpers,
                        _ => UnifiedManagerScope::Startup,
                    };
                    self.section = NavSection::Startup;
                    self.recompute_startup_snapshots();
                }
            }
            SettingOp::ShowTweaks(v) => {
                self.settings.show_tweaks = v;
                self.basic_filter.show_tweaks = v;
                self.recompute_filtered();
            }
            SettingOp::AdvancedMode(v) => {
                self.settings.advanced_mode = v;
                self.advanced_mode = v;
                self.recompute_filtered();
            }
            SettingOp::SendStatistics(v) => self.settings.send_statistics = v,
            SettingOp::LocalRatings(v) => self.settings.local_ratings_enabled = v,
            SettingOp::CheckForUpdates(v) => self.settings.check_for_updates = v,
            SettingOp::ClearAllCaches => {
                bcu_core::cache::clear_all_caches();
                self.status_note = format!(
                    "{}: {}",
                    tr_key(self.lang(), "settings.misc.clear_cache"),
                    bcu_core::cache::cache_dir().display()
                );
            }
            SettingOp::ResetDefaults => {
                let mut def = AppSettings::default();
                def.first_start_completed = true;
                self.settings = def;
                self.sync_live_fields_from_settings();
                self.recompute_filtered();
                self.recompute_startup_snapshots();
                self.status_note = tr_key(self.lang(), "common.ready").to_string();
            }
        }
        let _ = self.settings.save();
    }

    pub fn sync_live_fields_from_settings(&mut self) {
        self.colorblind = self.settings.colorblind;
        self.use_checkboxes = self.settings.use_checkboxes;
        self.show_legend = self.settings.show_legend;
        self.show_toolbar = self.settings.show_toolbar;
        self.show_treemap = self.settings.show_treemap;
        self.show_sidebar = self.settings.show_sidebar;
        self.show_statusbar = self.settings.show_statusbar;
        self.treemap_log_scale = self.settings.treemap_log_scale;
        self.highlight_special = self.settings.highlight_special;
        self.show_protected_startups = self.settings.show_protected_startups;
        self.test_certificates = self.settings.discovery.test_certificates;
        self.test_invalid = self.settings.test_invalid;
        self.junk_move_to_trash = self.settings.junk_move_to_trash;
        self.advanced_mode = self.settings.advanced_mode;
        self.sort_col = self.settings.sort_column;
        self.sort_asc = self.settings.sort_ascending;
        self.basic_filter.hide_microsoft = self.settings.hide_microsoft;
        self.basic_filter.display_orphans = self.settings.display_orphans;
        self.basic_filter.show_system_components = self.settings.show_system_components;
        self.basic_filter.show_protected = self.settings.show_protected_apps;
        self.basic_filter.show_tweaks = self.settings.show_tweaks;
        self.basic_filter.show_updates = self.settings.discovery.scan_win_updates;
        self.basic_filter.show_win_features = self.settings.discovery.scan_win_features;
        self.basic_filter.show_store_apps = self.settings.show_store_apps;
        self.basic_filter.show_winget = self.settings.discovery.scan_winget;
    }

    pub fn persist_wizard_settings(&mut self) {
        let ws = &self.wizard.settings;
        self.settings.prevent_shutdown = ws.prevent_shutdown;
        self.settings.restore_points_mode = ws.restore_points_mode;
        self.settings.intelligent_uninstaller_sorting = ws.intelligent_sorting;
        self.settings.disable_protection = ws.disable_protection;
        self.settings.simulate_uninstall = ws.simulate;
        self.settings.quiet_auto_kill_stuck = ws.auto_kill_stuck_quiet;
        self.settings.quiet_retry_failed_once = ws.retry_failed_once;
        self.settings.discovery.quiet_automatization = ws.quiet_automatization;
        self.settings.discovery.quiet_automatization_kill_stuck = ws.quiet_automatization_kill_stuck;
        self.settings.use_quiet_daemon = ws.use_quiet_daemon;
        self.settings.uninstall_concurrency = ws.concurrency_enabled;
        self.settings.max_concurrent_uninstalls = ws.max_concurrent.clamp(1, 10);
        self.settings.one_loud_limit = ws.one_loud_limit;
        let _ = self.settings.save();
    }

    pub fn apply_uninst_settings_from_progress(&mut self, uninst: UninstallationSettings) {
        self.settings.uninstall_concurrency = uninst.concurrency_enabled;
        self.settings.max_concurrent_uninstalls = uninst.max_concurrent.clamp(1, 10);
        self.settings.one_loud_limit = uninst.one_loud_limit;
        self.settings.quiet_auto_kill_stuck = uninst.auto_kill_stuck_quiet;
        self.settings.quiet_retry_failed_once = uninst.retry_failed_once;
        self.settings.discovery.quiet_automatization = uninst.quiet_automatization;
        self.settings.discovery.quiet_automatization_kill_stuck =
            uninst.quiet_automatization_kill_stuck;
        self.settings.use_quiet_daemon = uninst.use_quiet_daemon;
        self.settings.prevent_shutdown = uninst.prevent_shutdown;
        self.settings.simulate_uninstall = uninst.simulate;
        self.settings.disable_protection = uninst.disable_protection;
        let _ = self.settings.save();
    }

    fn open_wizard_for_apps(&mut self, selected: Vec<AppEntry>, quiet: bool, force_delete: bool) {
        if selected.is_empty() {
            self.status_note = tr_key(self.lang(), "wiz.no_sel_msg").to_string();
            return;
        }
        let disable_prot = self.settings.disable_protection;
        let protected: Vec<String> = if disable_prot {
            Vec::new()
        } else {
            selected
                .iter()
                .filter(|a| a.is_protected)
                .map(|a| a.display_name.clone())
                .collect()
        };
        if !protected.is_empty() {
            let clean_apps: Vec<AppEntry> =
                selected.into_iter().filter(|a| !a.is_protected).collect();
            self.dialog = ActiveDialog::ProtectedWarning {
                protected_names: protected,
                clean_apps,
                quiet,
                force_delete,
            };
            return;
        }
        self.build_and_open_wizard(selected, quiet, force_delete);
    }

    fn build_and_open_wizard(
        &mut self,
        selected: Vec<AppEntry>,
        quiet: bool,
        force_delete: bool,
    ) {
        if selected.is_empty() {
            self.status_note = tr_key(self.lang(), "status.select_one_first").to_string();
            return;
        }
        let mut settings = UninstallationSettings::default();
        settings.prefer_quiet = quiet || self.settings.prefer_quiet;
        settings.simulate = self.settings.simulate_uninstall;
        settings.disable_protection = self.settings.disable_protection;
        settings.use_quiet_daemon = self.settings.use_quiet_daemon;
        settings.concurrency_enabled = self.settings.uninstall_concurrency;
        settings.max_concurrent = self.settings.max_concurrent_uninstalls.clamp(1, 10);
        settings.one_loud_limit = self.settings.one_loud_limit;
        settings.intelligent_sorting = self.settings.intelligent_uninstaller_sorting;
        settings.restore_points_mode = self.settings.restore_points_mode;
        settings.retry_failed_once = self.settings.quiet_retry_failed_once;
        settings.auto_kill_stuck_quiet = self.settings.quiet_auto_kill_stuck;
        settings.quiet_automatization = self.settings.discovery.quiet_automatization;
        settings.quiet_automatization_kill_stuck =
            self.settings.discovery.quiet_automatization_kill_stuck;
        settings.prevent_shutdown = self.settings.prevent_shutdown;
        if self.settings.external_enable {
            settings.pre_commands = self
                .settings
                .external_pre_commands
                .lines()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            settings.post_commands = self
                .settings
                .external_post_commands
                .lines()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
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

        let start_step = if related_candidates.is_empty() { 1 } else { 0 };
        self.wizard = WizardState {
            step: start_step,
            entries: entries.into_iter().map(|e| (e, true)).collect(),
            related_candidates,
            running_processes: Vec::new(),
            settings,
            quiet_requested: quiet,
        };
        self.refresh_wizard_running_processes();
        self.dialog = ActiveDialog::UninstallWizard;
    }

    fn refresh_wizard_running_processes(&mut self) {
        let wizard_apps: Vec<AppEntry> = self
            .wizard
            .entries
            .iter()
            .filter(|(_, inc)| *inc)
            .map(|(e, _)| e.app.clone())
            .collect();
        self.wizard.running_processes =
            find_running_processes_for_apps_ex(&wizard_apps, !self.wizard.quiet_requested);
    }

    pub fn backup_dir() -> PathBuf {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Documents")
            .join("BCUninstaller_Backups")
    }

    pub fn trigger_startup_scan(&mut self, context: &windows_reactor::ComponentContext<Self>) {
        if self.startups_scanning {
            return;
        }
        self.startups_scanning = true;
        self.status_note = tr_key(self.lang(), "startup.scanning_all").to_string();
        let mut apps_clone = self.apps.clone();
        context.spawn_background(move |_cancel| {
            Self::set_bg_thread_below_normal();
            let mut items = discover_all_startups();
            assign_startup_entries(&mut apps_clone, &mut items);
            let flags: Vec<(String, bool)> =
                apps_clone.into_iter().map(|a| (a.id, a.has_startups)).collect();
            Message::StartupScanCompleted(items, flags)
        });
    }

    pub fn trigger_scheduled_tasks_scan(
        &mut self,
        context: &windows_reactor::ComponentContext<Self>,
    ) {
        if self.scheduled_tasks_scanning {
            return;
        }
        self.scheduled_tasks_scanning = true;
        let mut apps_clone = self.apps.clone();
        context.spawn_background(move |_cancel| {
            Self::set_bg_thread_below_normal();
            let mut tasks = discover_scheduled_tasks();
            assign_startup_entries(&mut apps_clone, &mut tasks);
            let flags: Vec<(String, bool)> =
                apps_clone.into_iter().map(|a| (a.id, a.has_startups)).collect();
            Message::ScheduledTasksCompleted(tasks, flags)
        });
    }

    pub fn trigger_junk_scan_for(
        &mut self,
        targets: Vec<AppEntry>,
        open_modal: bool,
        title: String,
        context: &windows_reactor::ComponentContext<Self>,
    ) {
        if self.junk_scanning {
            return;
        }
        self.junk_scanning = true;
        self.status_note = tr_fmt(self.lang(), "leftovers.scanning_for", &[&title]);
        let all_apps = self.apps.clone();
        let startups_loaded = self.startups_loaded;
        let startups = self.startups.clone();
        context.spawn_background(move |_cancel| {
            Self::set_bg_thread_below_normal();
            let effective_startups = if !startups_loaded && startups.is_empty() {
                discover_fast_startups()
            } else {
                startups
            };
            let refs: Vec<&AppEntry> = targets.iter().collect();
            let nodes = JunkManager::scan_for_apps(&refs, &all_apps, &effective_startups);
            Message::JunkScanCompleted {
                nodes,
                open_modal,
                title,
            }
        });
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
            "save_default_bcul" => self.handle_message(Message::SaveDefaultBcul, context),
            "export_json" => self.handle_message(Message::ExportSelectedJson, context),
            "export_xml" => self.handle_message(Message::ExportSelectedXml, context),
            "export_bat" => self.handle_message(Message::ExportSelectedBatch, context),
            "export_ps1" => self.handle_message(Message::ExportStorePs1, context),
            "toggle_legend" => {
                self.show_legend = !self.show_legend;
                self.settings.show_legend = self.show_legend;
                let _ = self.settings.save();
            }
            "toggle_toolbar" => {
                self.show_toolbar = !self.show_toolbar;
                self.settings.show_toolbar = self.show_toolbar;
                let _ = self.settings.save();
            }
            "toggle_treemap" => {
                self.show_treemap = !self.show_treemap;
                self.settings.show_treemap = self.show_treemap;
                let _ = self.settings.save();
            }
            "toggle_sidebar" => {
                self.show_sidebar = !self.show_sidebar;
                self.settings.show_sidebar = self.show_sidebar;
                let _ = self.settings.save();
            }
            "toggle_statusbar" => {
                self.show_statusbar = !self.show_statusbar;
                self.settings.show_statusbar = self.show_statusbar;
                let _ = self.settings.save();
            }
            "toggle_colorblind" => {
                self.colorblind = !self.colorblind;
                self.settings.colorblind = self.colorblind;
                let _ = self.settings.save();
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
                            "{DisplayName} | {Publisher} | {DisplayVersion} | {InstallDate} | {EstimatedSize} | {RegistryPath} | {UninstallerKind} | {UninstallString} | {QuietUninstallString} | {Comment}",
                        ),
                    })
                    .filter(|s| !s.is_empty())
                    .collect();
                if !text.is_empty() && win32::copy_text_to_clipboard(&text.join("\r\n")) {
                    self.status_note = tr_fmt(
                        self.lang(),
                        "status.copied_rows",
                        &[&text.len().to_string()],
                    );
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
            "rename_key" => self.handle_message(Message::OpenRenameKey(target_id), context),
            "take_ownership" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    let target_path = app
                        .install_location
                        .as_deref()
                        .or(app.uninstaller_full_filename.as_deref());
                    if let Some(p) = target_path {
                        match win32::take_ownership(p) {
                            Ok(msg) | Err(msg) => self.status_note = msg,
                        }
                    }
                }
            }
            "msi_i" | "msi_x" | "msi_q" => {
                let target_info = self
                    .effective_selected_apps(target_id.as_deref())
                    .first()
                    .and_then(|app| {
                        app.bundle_provider_key
                            .as_deref()
                            .filter(|g| !g.trim().is_empty())
                            .map(|g| (g.to_string(), app.display_name.clone()))
                    });
                if let Some((guid, app_name)) = target_info {
                    let args: Vec<&str> = match action {
                        "msi_i" => vec!["/I", &guid],
                        "msi_q" => vec!["/X", &guid, "/qb"],
                        _ => vec!["/X", &guid],
                    };
                    let mode_flag = args[0];
                    let _ = std::process::Command::new("msiexec.exe")
                        .args(&args)
                        .spawn();
                    self.status_note = tr_fmt(
                        self.lang(),
                        "status.msi_started",
                        &[mode_flag, &app_name],
                    );
                }
            }
            act if act.starts_with("run_exec::") => {
                if let Ok(idx) = act.trim_start_matches("run_exec::").parse::<usize>() {
                    if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                        if let Some(exe) = app.sorted_executables.get(idx) {
                            win32::open_url_or_path(&exe.to_string_lossy());
                            self.status_note = tr_fmt(
                                self.lang(),
                                "status.launched_run",
                                &[&exe.to_string_lossy()],
                            );
                        }
                    }
                }
            }
            "delete_reg" => {
                let ids: Vec<String> = self
                    .effective_selected_apps(target_id.as_deref())
                    .into_iter()
                    .filter(|a| a.registry_path.is_some())
                    .map(|a| a.id.clone())
                    .collect();
                if !ids.is_empty() {
                    self.dialog = ActiveDialog::ConfirmDeleteReg { ids };
                }
            }
            "rate" => {
                let sel = self.effective_selected_apps(target_id.as_deref());
                let ids: Vec<String> = sel.iter().map(|a| a.id.clone()).collect();
                if !ids.is_empty() {
                    let initial = sel
                        .first()
                        .and_then(|a| {
                            let key = a
                                .rating_id
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&a.display_name);
                            self.settings.app_ratings.get(key).copied()
                        })
                        .unwrap_or(5);
                    self.dialog = ActiveDialog::RateApps {
                        ids,
                        score: initial,
                    };
                }
            }
            "search_google"
            | "search_alternativeto"
            | "search_slant"
            | "search_fosshub"
            | "search_sourceforge"
            | "search_github"
            | "search_filehippo" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    let trimmed = app.display_name_trimmed();
                    let term = if action == "search_google" || trimmed.len() <= 3 {
                        app.display_name.as_str()
                    } else {
                        trimmed.as_str()
                    };
                    let q_plus = term.replace(' ', "+");
                    let q_esc = term.replace(' ', "%20");
                    let url = match action {
                        "search_alternativeto" => {
                            format!("https://alternativeto.net/browse/search/?q={q_plus}")
                        }
                        "search_slant" => format!("https://www.slant.co/search?query={q_esc}"),
                        "search_fosshub" => format!("https://www.fosshub.com/search/{q_esc}"),
                        "search_sourceforge" => {
                            format!("https://sourceforge.net/directory/?q={q_esc}")
                        }
                        "search_github" => format!("https://github.com/search?q={q_plus}"),
                        "search_filehippo" => format!("http://filehippo.com/search?q={q_plus}"),
                        _ => format!("https://www.google.com/search?q={q_plus}"),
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
            "tool_startup" => {
                if !self.settings.separate_manager_tabs {
                    self.unified_manager_scope = UnifiedManagerScope::Startup;
                    self.recompute_startup_snapshots();
                }
                self.handle_message(Message::Navigate(NavSection::Startup), context);
            }
            "tool_services" => {
                if !self.settings.separate_manager_tabs {
                    self.unified_manager_scope = UnifiedManagerScope::Services;
                    self.recompute_startup_snapshots();
                    self.handle_message(Message::Navigate(NavSection::Startup), context);
                } else {
                    self.handle_message(Message::Navigate(NavSection::Services), context);
                }
            }
            "tool_tasks" => {
                if !self.settings.separate_manager_tabs {
                    self.unified_manager_scope = UnifiedManagerScope::Tasks;
                    self.recompute_startup_snapshots();
                    self.handle_message(Message::Navigate(NavSection::Startup), context);
                } else {
                    self.handle_message(Message::Navigate(NavSection::ScheduledTasks), context);
                }
            }
            "tool_bho" => {
                if !self.settings.separate_manager_tabs {
                    self.unified_manager_scope = UnifiedManagerScope::BrowserHelpers;
                    self.recompute_startup_snapshots();
                    self.handle_message(Message::Navigate(NavSection::Startup), context);
                } else {
                    self.handle_message(Message::Navigate(NavSection::BrowserHelpers), context);
                }
            }
            "tool_leftovers" => {
                self.section = NavSection::Leftovers;
                if !self.junk_scanning && self.junk_nodes.is_empty() {
                    self.handle_message(Message::ScanOrphanLeftovers, context);
                }
            }
            "tool_settings" => self.section = NavSection::Settings,
            "first_start" => {
                self.first_start_step = 0;
                self.dialog = ActiveDialog::FirstStart;
            }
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
            "force_uninstall" => {
                let apps: Vec<AppEntry> = self
                    .effective_selected_apps(target_id.as_deref())
                    .into_iter()
                    .cloned()
                    .collect();
                self.open_wizard_for_apps(apps, false, true);
            }
            "manual" => {
                let apps: Vec<AppEntry> = self
                    .effective_selected_apps(target_id.as_deref())
                    .into_iter()
                    .cloned()
                    .collect();
                if apps.is_empty() {
                    self.status_note =
                        tr_key(self.lang(), "status.select_one_first").to_string();
                } else {
                    let lang = self.lang();
                    let title = if apps.len() == 1 {
                        tr_fmt(lang, "leftovers.title_app", &[&apps[0].display_name])
                    } else {
                        tr_fmt(lang, "leftovers.title_apps", &[&apps.len().to_string()])
                    };
                    self.trigger_junk_scan_for(apps, true, title, context);
                }
            }
            "modify" => {
                if let Some(app) = self.effective_selected_apps(target_id.as_deref()).first() {
                    if let Some(cmd) = app.modify_path.as_deref().filter(|s| !s.trim().is_empty()) {
                        let _ = std::process::Command::new("cmd.exe")
                            .args(["/C", cmd])
                            .spawn();
                        self.status_note = tr_fmt(
                            self.lang(),
                            "status.launched_mod",
                            &[&app.display_name],
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

impl Drop for BulkUninstallerApp {
    fn drop(&mut self) {
        if let Some(bridge) = self.shell_bridge.take() {
            if bridge.handoff_for_execution.get() {
                let saved = std::mem::replace(self, Self::new(false));
                *bridge.saved_app.borrow_mut() = Some(saved);
            }
        }
    }
}
