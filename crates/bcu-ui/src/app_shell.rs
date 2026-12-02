//! Multi-window root coordinator (`windows_reactor::Application`) managing `"main"`,
//! compact `"small_progress"`, top-right floating `"uninstall_progress"`, and `"junk_review"`.

use crate::state::BulkUninstallerApp;
use crate::uninstall_windows::{
    JunkReviewInput, JunkReviewWindow, SmallProgressInput, SmallProgressWindow,
    UninstallProgressInput, UninstallProgressWindow,
};
use bcu_core::junk::JunkNode;
use bcu_core::startup::StartupEntryItem;
use bcu_core::uninstaller::{
    BulkUninstallEntry, RestorePointGuard, RestorePointsMode, UninstallStatus,
    UninstallationSettings,
};
use bcu_core::{AppEntry, AppSettings, ThemePreference, YesNoAsk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use windows_reactor::*;

#[derive(Clone)]
pub struct MainWindowInput {
    pub bridge: Rc<MainShellBridge>,
    pub rev: u64,
}

impl PartialEq for MainWindowInput {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev && Rc::ptr_eq(&self.bridge, &other.bridge)
    }
}

#[derive(Clone)]
pub struct ExecutionPlan {
    pub entries: Vec<BulkUninstallEntry>,
    pub settings: UninstallationSettings,
    pub app_settings: AppSettings,
    pub all_apps: Vec<AppEntry>,
    pub startups: Vec<StartupEntryItem>,
    pub lang: &'static str,
    pub win_theme: WindowTheme,
}

pub struct MainShellBridge {
    pub shell_sender: LocalSender<ShellMsg>,
    pub saved_app: RefCell<Option<BulkUninstallerApp>>,
    pub handoff_for_execution: Cell<bool>,
    pub refresh_on_reopen: Cell<bool>,
    pub updated_uninst_settings: RefCell<Option<UninstallationSettings>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmallProgressKind {
    PreUninstall,
    PostUninstallJunkScan,
    CleanupAndPostCommands { delete_junk: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellStage {
    Main,
    SmallProgress,
    UninstallProgress,
    JunkReview,
}

#[derive(Clone)]
pub enum ShellMsg {
    BeginExecution(Box<ExecutionPlan>),
    RestorePointCreated(Arc<Mutex<Option<RestorePointGuard>>>),
    PreCommandsFinished,
    UninstallFinished {
        final_entries: Vec<BulkUninstallEntry>,
        aborted: bool,
    },
    UninstallSettingsUpdated(UninstallationSettings),
    JunkScanFinished {
        nodes: Vec<JunkNode>,
        title: String,
    },
    StartDeletingJunk {
        selected_nodes: Vec<JunkNode>,
        move_to_trash: bool,
        backup_dir: Option<std::path::PathBuf>,
    },
    PostCommandsFinished {
        aborted: bool,
        any_uninstalled: bool,
    },
    AbortToMain,
}

pub struct SharedExecutionData {
    pub plan: ExecutionPlan,
    pub restore_guard: Arc<Mutex<Option<RestorePointGuard>>>,
    pub final_entries: Vec<BulkUninstallEntry>,
    pub aborted: bool,
    pub junk_nodes: Vec<JunkNode>,
    pub junk_title: String,
    pub junk_targets: Vec<AppEntry>,
    pub junk_delete_nodes: Vec<JunkNode>,
    pub junk_move_to_trash: bool,
    pub junk_backup_dir: Option<std::path::PathBuf>,
}

pub struct BcuShell {
    bridge: Rc<MainShellBridge>,
    stage: ShellStage,
    small_kind: SmallProgressKind,
    exec: Option<Rc<RefCell<SharedExecutionData>>>,
    rev: u64,
}

impl Application for BcuShell {
    type Input = ();
    type Message = ShellMsg;

    fn create(_input: &(), context: &ApplicationContext<Self>) -> Self {
        let mut init_app = BulkUninstallerApp::new(true);
        if let Some(bcul_arg) = std::env::args()
            .skip(1)
            .find(|a| a.to_ascii_lowercase().ends_with(".bcul"))
        {
            if let Ok(xml) = std::fs::read_to_string(&bcul_arg) {
                if let Some(parsed) = bcu_core::UninstallList::from_bcul_xml(&xml) {
                    init_app.advanced_list = parsed;
                    init_app.advanced_mode = true;
                    init_app.status_note =
                        bcu_core::tr_fmt(init_app.lang(), "bcul.loaded_list", &[&bcul_arg]);
                }
            }
        }
        let bridge = Rc::new(MainShellBridge {
            shell_sender: context.sender(),
            saved_app: RefCell::new(Some(init_app)),
            handoff_for_execution: Cell::new(false),
            refresh_on_reopen: Cell::new(false),
            updated_uninst_settings: RefCell::new(None),
        });
        context.show_window("main");
        Self {
            bridge,
            stage: ShellStage::Main,
            small_kind: SmallProgressKind::PreUninstall,
            exec: None,
            rev: 1,
        }
    }

    fn update(&mut self, message: ShellMsg, context: &ApplicationContext<Self>) {
        self.rev = self.rev.wrapping_add(1);
        match message {
            ShellMsg::BeginExecution(plan_box) => {
                let plan = *plan_box;
                let needs_small = plan.settings.restore_points_mode != RestorePointsMode::Never
                    || !plan.settings.pre_commands.is_empty();
                let shared = Rc::new(RefCell::new(SharedExecutionData {
                    plan,
                    restore_guard: Arc::new(Mutex::new(None)),
                    final_entries: Vec::new(),
                    aborted: false,
                    junk_nodes: Vec::new(),
                    junk_title: String::new(),
                    junk_targets: Vec::new(),
                    junk_delete_nodes: Vec::new(),
                    junk_move_to_trash: false,
                    junk_backup_dir: None,
                }));
                self.exec = Some(shared);
                if needs_small {
                    self.stage = ShellStage::SmallProgress;
                    self.small_kind = SmallProgressKind::PreUninstall;
                    context.show_window("small_progress");
                } else {
                    self.stage = ShellStage::UninstallProgress;
                    context.show_window("uninstall_progress");
                }
            }
            ShellMsg::RestorePointCreated(guard) => {
                if let Some(ex) = &self.exec {
                    ex.borrow_mut().restore_guard = guard;
                }
            }
            ShellMsg::PreCommandsFinished => {
                self.stage = ShellStage::UninstallProgress;
                context.show_window("uninstall_progress");
            }
            ShellMsg::UninstallFinished {
                final_entries,
                aborted,
            } => {
                let mut enter_junk_scan = false;
                if let Some(ex) = &self.exec {
                    let mut g = ex.borrow_mut();
                    g.aborted = aborted;
                    let targets: Vec<AppEntry> = final_entries
                        .iter()
                        .filter(|e| e.status == UninstallStatus::Completed)
                        .map(|e| e.app.clone())
                        .collect();
                    g.junk_targets = targets.clone();
                    g.final_entries = final_entries;

                    if !aborted
                        && !targets.is_empty()
                        && g.plan.app_settings.auto_scan_junk_after_uninstall
                        && g.plan.app_settings.remove_junk_mode != YesNoAsk::No
                    {
                        enter_junk_scan = true;
                    }
                }
                if enter_junk_scan {
                    self.stage = ShellStage::SmallProgress;
                    self.small_kind = SmallProgressKind::PostUninstallJunkScan;
                    context.show_window("small_progress");
                } else {
                    self.enter_post_commands_or_finish(context);
                }
            }
            ShellMsg::UninstallSettingsUpdated(uninst) => {
                if let Some(ex) = &self.exec {
                    ex.borrow_mut().plan.settings = uninst.clone();
                }
                *self.bridge.updated_uninst_settings.borrow_mut() = Some(uninst);
            }
            ShellMsg::JunkScanFinished { nodes, title } => {
                if nodes.is_empty() {
                    self.enter_post_commands_or_finish(context);
                } else {
                    if let Some(ex) = &self.exec {
                        let mut g = ex.borrow_mut();
                        g.junk_nodes = nodes;
                        g.junk_title = title;
                    }
                    self.stage = ShellStage::JunkReview;
                    context.show_window("junk_review");
                }
            }
            ShellMsg::StartDeletingJunk {
                selected_nodes,
                move_to_trash,
                backup_dir,
            } => {
                let is_empty = selected_nodes.is_empty();
                if let Some(ex) = &self.exec {
                    let mut g = ex.borrow_mut();
                    g.junk_delete_nodes = selected_nodes;
                    g.junk_move_to_trash = move_to_trash;
                    g.junk_backup_dir = backup_dir;
                }
                if is_empty {
                    self.enter_post_commands_or_finish(context);
                } else {
                    self.stage = ShellStage::SmallProgress;
                    self.small_kind = SmallProgressKind::CleanupAndPostCommands { delete_junk: true };
                    context.show_window("small_progress");
                }
            }
            ShellMsg::PostCommandsFinished {
                aborted,
                any_uninstalled,
            } => {
                self.return_to_main(any_uninstalled, aborted, context);
            }
            ShellMsg::AbortToMain => {
                let any_uninstalled = self.exec.as_ref().is_some_and(|e| {
                    let g = e.borrow();
                    !g.plan.settings.simulate
                        && g.final_entries
                            .iter()
                            .any(|x| x.status == UninstallStatus::Completed)
                });
                self.return_to_main(any_uninstalled, false, context);
            }
        }
    }

    fn view(&self, _input: &(), _context: &ApplicationViewContext<Self>) -> ApplicationView {
        let mut view = ApplicationView::new();
        match self.stage {
            ShellStage::Main => {
                view = view.window::<BulkUninstallerApp>(
                    "main",
                    MainWindowInput {
                        bridge: Rc::clone(&self.bridge),
                        rev: self.rev,
                    },
                );
            }
            ShellStage::SmallProgress => {
                if let Some(exec) = &self.exec {
                    view = view.window::<SmallProgressWindow>(
                        "small_progress",
                        SmallProgressInput {
                            kind: self.small_kind,
                            exec: Rc::clone(exec),
                            shell: self.bridge.shell_sender.clone(),
                            rev: self.rev,
                        },
                    );
                }
            }
            ShellStage::UninstallProgress => {
                if let Some(exec) = &self.exec {
                    view = view.window::<UninstallProgressWindow>(
                        "uninstall_progress",
                        UninstallProgressInput {
                            exec: Rc::clone(exec),
                            shell: self.bridge.shell_sender.clone(),
                            rev: self.rev,
                        },
                    );
                }
            }
            ShellStage::JunkReview => {
                if let Some(exec) = &self.exec {
                    view = view.window::<JunkReviewWindow>(
                        "junk_review",
                        JunkReviewInput {
                            exec: Rc::clone(exec),
                            shell: self.bridge.shell_sender.clone(),
                            rev: self.rev,
                        },
                    );
                }
            }
        }
        view
    }
}

impl BcuShell {
    fn enter_post_commands_or_finish(&mut self, context: &ApplicationContext<Self>) {
        let (has_post, aborted, any_uninstalled) = self
            .exec
            .as_ref()
            .map(|e| {
                let g = e.borrow();
                let any_ok = g
                    .final_entries
                    .iter()
                    .any(|x| x.status == UninstallStatus::Completed)
                    && !g.plan.settings.simulate;
                (
                    !g.plan.settings.post_commands.is_empty() && !g.plan.settings.simulate,
                    g.aborted,
                    any_ok,
                )
            })
            .unwrap_or((false, true, false));

        if has_post && !aborted {
            self.stage = ShellStage::SmallProgress;
            self.small_kind = SmallProgressKind::CleanupAndPostCommands { delete_junk: false };
            context.show_window("small_progress");
        } else {
            self.return_to_main(any_uninstalled, aborted, context);
        }
    }

    fn return_to_main(
        &mut self,
        needs_refresh: bool,
        aborted: bool,
        context: &ApplicationContext<Self>,
    ) {
        if let Some(exec) = self.exec.take() {
            if let Ok(mut guard_opt) = exec.borrow().restore_guard.lock() {
                if let Some(guard) = guard_opt.take() {
                    if aborted {
                        let _ = guard.cancel();
                    } else {
                        let _ = guard.commit();
                    }
                }
            }
        }
        self.bridge.handoff_for_execution.set(false);
        self.bridge.refresh_on_reopen.set(needs_refresh);
        self.stage = ShellStage::Main;
        context.show_window("main");
    }
}

pub fn window_theme_from_pref(pref: ThemePreference) -> WindowTheme {
    match pref {
        ThemePreference::System => WindowTheme::System,
        ThemePreference::Light => WindowTheme::Light,
        ThemePreference::Dark => WindowTheme::Dark,
    }
}
