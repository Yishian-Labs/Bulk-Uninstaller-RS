//! Independent windows shown during uninstallation execution (`small_progress`,
//! `uninstall_progress`, and `junk_review`) after the main window hides.

use crate::app_shell::{SharedExecutionData, ShellMsg, SmallProgressKind};
use bcu_core::junk::{
    delete_junk_nodes_with_progress, export_junk_reg_backup, JunkCleanupReport, JunkKind,
    JunkManager, JunkNode, JunkScanProgress,
};
use bcu_core::uninstaller::{
    find_running_processes_for_paths, run_bulk_uninstall_task_managed, run_shell_commands,
    sleep_computer, terminate_processes, BulkUninstallEntry, BulkUninstallEntryView,
    RestorePointGuard, RestorePointsMode, RunningAppProcess, ShutdownPreventer, TaskControl,
    UninstallProgressSnapshot, UninstallStatus, UninstallationSettings,
};
use bcu_core::{format_kb, tr_fmt, tr_key, win32, AppEntry, ConfidenceLevel, YesNoAsk};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_reactor::*;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSX};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FLASHWINFO, FLASHW_ALL, FLASHW_TIMERNOFG, FlashWindowEx, GetForegroundWindow,
    GetWindowThreadProcessId, SPI_GETWORKAREA, SystemParametersInfoW,
};

fn center_window_position(width_dip: f64, height_dip: f64) -> Option<ScreenPoint> {
    let mut work = RECT::default();
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) };
    if ok == 0 {
        return None;
    }
    let dpi = unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            96
        } else {
            let d = GetDeviceCaps(hdc, LOGPIXELSX as i32).max(96);
            ReleaseDC(std::ptr::null_mut(), hdc);
            d
        }
    };
    let scale = dpi as f64 / 96.0;
    let win_w = (width_dip * scale).round() as i32;
    let win_h = ((height_dip + 36.0) * scale).round() as i32;
    let work_w = work.right - work.left;
    let work_h = work.bottom - work.top;
    Some(ScreenPoint {
        x: work.left + ((work_w - win_w) / 2).max(0),
        y: work.top + ((work_h - win_h) / 2).max(0),
    })
}

fn current_process_hwnd() -> *mut std::ffi::c_void {
    unsafe {
        let hwnd = GetForegroundWindow();
        if !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &raw mut pid);
            if pid == std::process::id() {
                return hwnd;
            }
        }
        std::ptr::null_mut()
    }
}

fn flash_foreground_window() {
    let hwnd = current_process_hwnd();
    if hwnd.is_null() {
        return;
    }
    let mut info = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd,
        dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
        uCount: 4,
        dwTimeout: 0,
    };
    unsafe {
        FlashWindowEx(&raw mut info);
    }
}

fn top_right_workarea_pos(win_w: i32) -> Option<ScreenPoint> {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut rc).cast(), 0) };
    if ok != 0 && rc.right > rc.left {
        let x = (rc.right - win_w - 16).max(rc.left);
        let y = rc.top + 14;
        Some(ScreenPoint::new(x, y))
    } else {
        None
    }
}

// ============================================================================
// 1. SmallProgressWindow (`"small_progress"`)
// ============================================================================

#[derive(Clone)]
pub struct SmallProgressInput {
    pub kind: SmallProgressKind,
    pub exec: Rc<RefCell<SharedExecutionData>>,
    pub shell: LocalSender<ShellMsg>,
    pub rev: u64,
}

impl PartialEq for SmallProgressInput {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev && self.kind == other.kind
    }
}

#[derive(Clone)]
enum SmallPhase {
    AskRestorePoint,
    CreatingRestorePoint,
    RestorePointError(String),
    RunningPreCommands,
    AskLookForJunk,
    ScanningJunk {
        completed: usize,
        total: usize,
        current_item: String,
        sub_percent: u8,
    },
    NoJunkFound,
    DeletingJunk {
        completed: usize,
        total: usize,
        current_item: String,
    },
    RunningPostCommands,
}

#[derive(Clone)]
pub enum SmallProgressMsg {
    BeginDeferredWork,
    RestorePointChoice(Option<bool>),
    RestorePointDone(Result<(), String>),
    RestorePointErrorChoice(bool),
    PreCommandsDone,
    LookForJunkChoice(bool),
    PollJunkProgress,
    JunkScanDone(Vec<JunkNode>, String),
    NoJunkAck,
    PollDeleteProgress,
    DeleteDone(JunkCleanupReport),
    PostCommandsDone,
}

pub struct SmallProgressWindow {
    exec: Rc<RefCell<SharedExecutionData>>,
    shell: LocalSender<ShellMsg>,
    lang: &'static str,
    win_theme: WindowTheme,
    phase: SmallPhase,
    rp_guard_holder: Arc<Mutex<Option<RestorePointGuard>>>,
    scan_slot: Option<Arc<Mutex<JunkScanProgress>>>,
    delete_slot: Option<Arc<Mutex<(usize, usize, String)>>>,
    poll_timer: Option<ComponentTimer>,
    deferred_timer: Option<ComponentTimer>,
    transitioned: bool,
}

impl Drop for SmallProgressWindow {
    fn drop(&mut self) {
        if !self.transitioned {
            let _ = self.shell.send(ShellMsg::AbortToMain);
        }
    }
}

impl Component for SmallProgressWindow {
    type Input = SmallProgressInput;
    type Message = SmallProgressMsg;

    fn create(input: &Self::Input, context: &ComponentContext<Self>) -> Self {
        let (lang, win_theme, rp_mode, has_pre, has_post, remove_junk_mode) = {
            let g = input.exec.borrow();
            (
                g.plan.lang,
                g.plan.win_theme,
                g.plan.settings.restore_points_mode,
                !g.plan.settings.pre_commands.is_empty() && !g.plan.settings.simulate,
                !g.plan.settings.post_commands.is_empty() && !g.plan.settings.simulate,
                g.plan.app_settings.remove_junk_mode,
            )
        };
        let initial_phase = match input.kind {
            SmallProgressKind::PreUninstall => match rp_mode {
                RestorePointsMode::Ask => SmallPhase::AskRestorePoint,
                RestorePointsMode::Always => SmallPhase::CreatingRestorePoint,
                RestorePointsMode::Never => SmallPhase::RunningPreCommands,
            },
            SmallProgressKind::PostUninstallJunkScan => match remove_junk_mode {
                YesNoAsk::Ask => SmallPhase::AskLookForJunk,
                _ => {
                    let g = input.exec.borrow();
                    SmallPhase::ScanningJunk {
                        completed: 0,
                        total: g.junk_targets.len().max(1),
                        current_item: g
                            .junk_targets
                            .first()
                            .map(|a| a.display_name.clone())
                            .unwrap_or_default(),
                        sub_percent: 5,
                    }
                }
            },
            SmallProgressKind::CleanupAndPostCommands { delete_junk } => {
                if delete_junk {
                    let count = input.exec.borrow().junk_delete_nodes.len().max(1);
                    SmallPhase::DeletingJunk {
                        completed: 0,
                        total: count,
                        current_item: String::new(),
                    }
                } else {
                    SmallPhase::RunningPostCommands
                }
            }
        };

        let mut win = Self {
            exec: Rc::clone(&input.exec),
            shell: input.shell.clone(),
            lang,
            win_theme,
            phase: initial_phase.clone(),
            rp_guard_holder: Arc::new(Mutex::new(None)),
            scan_slot: None,
            delete_slot: None,
            poll_timer: None,
            deferred_timer: None,
            transitioned: false,
        };

        let _ = has_pre;
        let _ = has_post;
        match initial_phase {
            SmallPhase::CreatingRestorePoint
            | SmallPhase::RunningPreCommands
            | SmallPhase::ScanningJunk { .. }
            | SmallPhase::DeletingJunk { .. }
            | SmallPhase::RunningPostCommands => {
                // Allow WinUI / Mica to complete its first layout & paint tick before heavy I/O starts.
                win.deferred_timer = Some(context.set_timeout(
                    Duration::from_millis(60),
                    SmallProgressMsg::BeginDeferredWork,
                ));
            }
            _ => {}
        }

        win
    }

    fn update(&mut self, message: SmallProgressMsg, context: &ComponentContext<Self>) {
        match message {
            SmallProgressMsg::BeginDeferredWork => {
                self.deferred_timer = None;
                let (has_pre, has_post) = {
                    let g = self.exec.borrow();
                    (
                        !g.plan.settings.pre_commands.is_empty() && !g.plan.settings.simulate,
                        !g.plan.settings.post_commands.is_empty() && !g.plan.settings.simulate,
                    )
                };
                match self.phase {
                    SmallPhase::CreatingRestorePoint => self.spawn_create_restore_point(context),
                    SmallPhase::RunningPreCommands => {
                        if has_pre {
                            self.spawn_pre_commands(context);
                        } else {
                            self.transitioned = true;
                            let _ = self.shell.send(ShellMsg::PreCommandsFinished);
                        }
                    }
                    SmallPhase::ScanningJunk { .. } => self.spawn_junk_scan(context),
                    SmallPhase::DeletingJunk { .. } => self.spawn_junk_delete(context),
                    SmallPhase::RunningPostCommands => {
                        if has_post {
                            self.spawn_post_commands(context);
                        } else {
                            self.finish_post_commands();
                        }
                    }
                    _ => {}
                }
            }
            SmallProgressMsg::RestorePointChoice(choice) => match choice {
                Some(true) => {
                    self.phase = SmallPhase::CreatingRestorePoint;
                    self.spawn_create_restore_point(context);
                }
                Some(false) => self.after_restore_point(context),
                None => {
                    self.transitioned = true;
                    let _ = self.shell.send(ShellMsg::AbortToMain);
                }
            },
            SmallProgressMsg::RestorePointDone(res) => match res {
                Ok(()) => {
                    let guard = Arc::clone(&self.rp_guard_holder);
                    let _ = self.shell.send(ShellMsg::RestorePointCreated(guard));
                    self.after_restore_point(context);
                }
                Err(err) => {
                    self.phase = SmallPhase::RestorePointError(err);
                }
            },
            SmallProgressMsg::RestorePointErrorChoice(cont) => {
                if cont {
                    self.after_restore_point(context);
                } else {
                    self.transitioned = true;
                    let _ = self.shell.send(ShellMsg::AbortToMain);
                }
            }
            SmallProgressMsg::PreCommandsDone => {
                self.transitioned = true;
                let _ = self.shell.send(ShellMsg::PreCommandsFinished);
            }
            SmallProgressMsg::LookForJunkChoice(yes) => {
                if yes {
                    let first_name = self
                        .exec
                        .borrow()
                        .junk_targets
                        .first()
                        .map(|a| a.display_name.clone())
                        .unwrap_or_default();
                    self.phase = SmallPhase::ScanningJunk {
                        completed: 0,
                        total: self.exec.borrow().junk_targets.len().max(1),
                        current_item: first_name,
                        sub_percent: 5,
                    };
                    self.deferred_timer = Some(context.set_timeout(
                        Duration::from_millis(25),
                        SmallProgressMsg::BeginDeferredWork,
                    ));
                } else {
                    self.start_post_commands_or_exit(context);
                }
            }
            SmallProgressMsg::PollJunkProgress => {
                if let (Some(slot), SmallPhase::ScanningJunk { .. }) = (&self.scan_slot, &self.phase)
                {
                    if let Ok(p) = slot.lock() {
                        self.phase = SmallPhase::ScanningJunk {
                            completed: p.completed,
                            total: p.total.max(1),
                            current_item: p.current_item.clone(),
                            sub_percent: p.sub_percent,
                        };
                    }
                    self.poll_timer = Some(context.set_timeout(
                        Duration::from_millis(100),
                        SmallProgressMsg::PollJunkProgress,
                    ));
                }
            }
            SmallProgressMsg::JunkScanDone(nodes, title) => {
                self.poll_timer = None;
                self.scan_slot = None;
                if nodes.is_empty() {
                    self.phase = SmallPhase::NoJunkFound;
                } else {
                    self.transitioned = true;
                    let _ = self.shell.send(ShellMsg::JunkScanFinished { nodes, title });
                }
            }
            SmallProgressMsg::NoJunkAck => {
                self.start_post_commands_or_exit(context);
            }
            SmallProgressMsg::PollDeleteProgress => {
                if let (Some(slot), SmallPhase::DeletingJunk { .. }) =
                    (&self.delete_slot, &self.phase)
                {
                    if let Ok(p) = slot.lock() {
                        self.phase = SmallPhase::DeletingJunk {
                            completed: p.0,
                            total: p.1.max(1),
                            current_item: p.2.clone(),
                        };
                    }
                    self.poll_timer = Some(context.set_timeout(
                        Duration::from_millis(90),
                        SmallProgressMsg::PollDeleteProgress,
                    ));
                }
            }
            SmallProgressMsg::DeleteDone(_report) => {
                self.poll_timer = None;
                self.delete_slot = None;
                self.start_post_commands_or_exit(context);
            }
            SmallProgressMsg::PostCommandsDone => {
                self.finish_post_commands();
            }
        }
    }

    fn view(&self, _input: &SmallProgressInput, context: &mut ViewContext<Self>) -> View {
        let lang = self.lang;
        let client_h = match &self.phase {
            SmallPhase::CreatingRestorePoint
            | SmallPhase::RunningPreCommands
            | SmallPhase::RunningPostCommands => 116.0,
            SmallPhase::ScanningJunk { .. } | SmallPhase::DeletingJunk { .. } => 144.0,
            SmallPhase::AskRestorePoint
            | SmallPhase::RestorePointError(_)
            | SmallPhase::AskLookForJunk
            | SmallPhase::NoJunkFound => 160.0,
        };
        let mut visuals = WindowVisuals::new()
            .backdrop(SystemBackdrop::Mica)
            .theme(self.win_theme)
            .client_size(500.0, client_h)
            .minimizable(false)
            .maximizable(false)
            .always_on_top(true);
        if let Some(pos) = center_window_position(500.0, client_h) {
            visuals = visuals.initial_position(pos);
        }
        context.window_visuals(visuals);

        let prompt_layout = |heading: &str, desc: String, buttons: Vec<View>| -> View {
            Grid::new()
                .rows([GridLength::STAR, GridLength::Auto])
                .row_spacing(10.0)
                .children((
                    StackPanel::new()
                        .grid_row(0)
                        .spacing(6.0)
                        .vertical_alignment(VerticalAlignment::Top)
                        .children((
                            TextBlock::new()
                                .text(heading)
                                .font_size(14.5)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(desc)
                                .font_size(12.5)
                                .foreground(Color::argb(200, 210, 210, 210))
                                .text_wrapping(TextWrapping::Wrap),
                        )),
                    StackPanel::new()
                        .grid_row(1)
                        .orientation(Orientation::Horizontal)
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .vertical_alignment(VerticalAlignment::Bottom)
                        .spacing(8.0)
                        .children(buttons),
                ))
                .into()
        };

        let (title, body): (&str, View) = match &self.phase {
            SmallPhase::AskRestorePoint => (
                tr_key(lang, "small.creating_rp"),
                prompt_layout(
                    tr_key(lang, "small.restore_ask"),
                    tr_key(lang, "small.restore_ask_desc").to_string(),
                    vec![
                        Button::new()
                            .style(ButtonStyle::Accent)
                            .content(tr_key(lang, "common.yes"))
                            .on_click(
                                context.message(SmallProgressMsg::RestorePointChoice(Some(true))),
                            )
                            .into(),
                        Button::new()
                            .content(tr_key(lang, "common.no"))
                            .on_click(
                                context.message(SmallProgressMsg::RestorePointChoice(Some(false))),
                            )
                            .into(),
                        Button::new()
                            .content(tr_key(lang, "common.cancel"))
                            .on_click(context.message(SmallProgressMsg::RestorePointChoice(None)))
                            .into(),
                    ],
                ),
            ),
            SmallPhase::CreatingRestorePoint => (
                tr_key(lang, "small.creating_rp"),
                StackPanel::new()
                    .spacing(12.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "small.creating_rp"))
                            .font_size(14.5)
                            .font_weight(FontWeight::SEMI_BOLD),
                        ProgressBar::new().is_indeterminate(true),
                    ))
                    .into(),
            ),
            SmallPhase::RestorePointError(err) => (
                tr_key(lang, "small.restore_err"),
                prompt_layout(
                    tr_key(lang, "small.restore_err"),
                    format!("{}\n({err})", tr_key(lang, "small.restore_err_desc")),
                    vec![
                        Button::new()
                            .style(ButtonStyle::Accent)
                            .content(tr_key(lang, "common.yes"))
                            .on_click(
                                context.message(SmallProgressMsg::RestorePointErrorChoice(true)),
                            )
                            .into(),
                        Button::new()
                            .content(tr_key(lang, "common.cancel"))
                            .on_click(
                                context.message(SmallProgressMsg::RestorePointErrorChoice(false)),
                            )
                            .into(),
                    ],
                ),
            ),
            SmallPhase::RunningPreCommands => (
                tr_key(lang, "small.pre_cmds"),
                StackPanel::new()
                    .spacing(12.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "small.pre_cmds"))
                            .font_size(14.5)
                            .font_weight(FontWeight::SEMI_BOLD),
                        ProgressBar::new().is_indeterminate(true),
                    ))
                    .into(),
            ),
            SmallPhase::AskLookForJunk => (
                tr_key(lang, "small.ask_junk_title"),
                prompt_layout(
                    tr_key(lang, "small.ask_junk_msg"),
                    tr_key(lang, "small.ask_junk_desc").to_string(),
                    vec![
                        Button::new()
                            .style(ButtonStyle::Accent)
                            .content(tr_key(lang, "common.yes"))
                            .on_click(context.message(SmallProgressMsg::LookForJunkChoice(true)))
                            .into(),
                        Button::new()
                            .content(tr_key(lang, "common.no"))
                            .on_click(context.message(SmallProgressMsg::LookForJunkChoice(false)))
                            .into(),
                    ],
                ),
            ),
            SmallPhase::ScanningJunk {
                completed,
                total,
                current_item,
                sub_percent,
            } => (
                tr_key(lang, "small.looking_junk"),
                StackPanel::new()
                    .spacing(8.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "small.looking_junk"))
                            .font_size(14.5)
                            .font_weight(FontWeight::SEMI_BOLD),
                        TextBlock::new()
                            .text(if current_item.is_empty() {
                                format!("{completed} / {total}")
                            } else {
                                format!("{completed} / {total} — {current_item}")
                            })
                            .font_size(12.0),
                        ProgressBar::new()
                            .minimum(0.0)
                            .maximum((*total).max(1) as f64)
                            .value(*completed as f64),
                        ProgressBar::new()
                            .minimum(0.0)
                            .maximum(100.0)
                            .value(*sub_percent as f64),
                    ))
                    .into(),
            ),
            SmallPhase::NoJunkFound => (
                tr_key(lang, "small.ask_junk_title"),
                prompt_layout(
                    tr_key(lang, "small.no_junk_msg"),
                    tr_key(lang, "small.no_junk_desc").to_string(),
                    vec![
                        Button::new()
                            .style(ButtonStyle::Accent)
                            .content(tr_key(lang, "common.close"))
                            .on_click(context.message(SmallProgressMsg::NoJunkAck))
                            .into(),
                    ],
                ),
            ),
            SmallPhase::DeletingJunk {
                completed,
                total,
                current_item,
            } => (
                tr_key(lang, "small.removing_junk"),
                StackPanel::new()
                    .spacing(8.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "small.removing_junk"))
                            .font_size(14.5)
                            .font_weight(FontWeight::SEMI_BOLD),
                        TextBlock::new()
                            .text(format!("{completed} / {total} — {current_item}"))
                            .font_size(12.0)
                            .text_trimming(TextTrimming::CharacterEllipsis),
                        ProgressBar::new()
                            .minimum(0.0)
                            .maximum((*total).max(1) as f64)
                            .value(*completed as f64),
                    ))
                    .into(),
            ),
            SmallPhase::RunningPostCommands => (
                tr_key(lang, "small.post_cmds"),
                StackPanel::new()
                    .spacing(12.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "small.post_cmds"))
                            .font_size(14.5)
                            .font_weight(FontWeight::SEMI_BOLD),
                        ProgressBar::new().is_indeterminate(true),
                    ))
                    .into(),
            ),
        };
        context.window_title(title);
        Border::new().padding(Thickness::uniform(16.0)).content(body).into()
    }
}

impl SmallProgressWindow {
    fn after_restore_point(&mut self, context: &ComponentContext<Self>) {
        let has_pre = {
            let g = self.exec.borrow();
            !g.plan.settings.pre_commands.is_empty() && !g.plan.settings.simulate
        };
        if has_pre {
            self.phase = SmallPhase::RunningPreCommands;
            self.spawn_pre_commands(context);
        } else {
            self.transitioned = true;
            let _ = self.shell.send(ShellMsg::PreCommandsFinished);
        }
    }

    fn spawn_create_restore_point(&mut self, context: &ComponentContext<Self>) {
        let (app_names, sim) = {
            let g = self.exec.borrow();
            (g.plan.entries.len(), g.plan.settings.simulate)
        };
        let desc = tr_fmt(
            self.lang,
            "small.creating_rp",
            &[&app_names.to_string()],
        );
        let rp_desc = if desc.is_empty() {
            format!("BCUninstaller uninstalling {app_names} app(s)")
        } else {
            format!("BCUninstaller ({app_names} apps)")
        };
        let holder = Arc::clone(&self.rp_guard_holder);
        context.spawn_background(move |_cancel| {
            let res = if sim {
                std::thread::sleep(Duration::from_millis(600));
                Ok(())
            } else {
                RestorePointGuard::begin(&rp_desc).map(|g| {
                    if let Ok(mut lock) = holder.lock() {
                        *lock = Some(g);
                    }
                })
            };
            SmallProgressMsg::RestorePointDone(res)
        });
    }

    fn spawn_pre_commands(&mut self, context: &ComponentContext<Self>) {
        let (cmds, sim) = {
            let g = self.exec.borrow();
            (g.plan.settings.pre_commands.clone(), g.plan.settings.simulate)
        };
        context.spawn_background(move |_cancel| {
            run_shell_commands(&cmds, sim);
            SmallProgressMsg::PreCommandsDone
        });
    }

    fn spawn_junk_scan(&mut self, context: &ComponentContext<Self>) {
        let (targets, all_apps, startups, lang) = {
            let g = self.exec.borrow();
            (
                g.junk_targets.clone(),
                g.plan.all_apps.clone(),
                g.plan.startups.clone(),
                g.plan.lang,
            )
        };
        let title = if targets.len() == 1 {
            tr_fmt(lang, "leftovers.title_app", &[&targets[0].display_name])
        } else {
            tr_fmt(lang, "leftovers.title_apps", &[&targets.len().to_string()])
        };
        let slot = Arc::new(Mutex::new(JunkScanProgress {
            completed: 0,
            total: targets.len().max(1),
            current_item: targets.first().map(|a| a.display_name.clone()).unwrap_or_default(),
            sub_percent: 5,
        }));
        self.scan_slot = Some(Arc::clone(&slot));
        self.poll_timer = Some(context.set_timeout(
            Duration::from_millis(100),
            SmallProgressMsg::PollJunkProgress,
        ));
        context.spawn_background(move |_cancel| {
            #[cfg(windows)]
            unsafe {
                windows_sys::Win32::System::Threading::SetThreadPriority(
                    windows_sys::Win32::System::Threading::GetCurrentThread(),
                    windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
                );
            }
            let refs: Vec<&AppEntry> = targets.iter().collect();
            let nodes = JunkManager::scan_for_apps_with_progress(&refs, &all_apps, &startups, |p| {
                if let Ok(mut guard) = slot.lock() {
                    *guard = p;
                }
            });
            SmallProgressMsg::JunkScanDone(nodes, title)
        });
    }

    fn spawn_junk_delete(&mut self, context: &ComponentContext<Self>) {
        let (nodes, move_to_trash, backup_dir, sim) = {
            let g = self.exec.borrow();
            (
                g.junk_delete_nodes.clone(),
                g.junk_move_to_trash,
                g.junk_backup_dir.clone(),
                g.plan.settings.simulate,
            )
        };
        let slot = Arc::new(Mutex::new((0usize, nodes.len().max(1), String::new())));
        self.delete_slot = Some(Arc::clone(&slot));
        self.poll_timer = Some(context.set_timeout(
            Duration::from_millis(90),
            SmallProgressMsg::PollDeleteProgress,
        ));
        context.spawn_background(move |_cancel| {
            let report = if sim {
                let total = nodes.len();
                let mut rep = JunkCleanupReport::default();
                for (idx, node) in nodes.iter().enumerate() {
                    let lbl = node.kind.display_target();
                    if let Ok(mut g) = slot.lock() {
                        *g = (idx + 1, total.max(1), lbl);
                    }
                    rep.deleted_count += 1;
                    rep.freed_kb += node.size_kb();
                    std::thread::sleep(Duration::from_millis(75));
                }
                rep
            } else {
                let refs: Vec<&JunkNode> = nodes.iter().collect();
                delete_junk_nodes_with_progress(
                    &refs,
                    move_to_trash,
                    backup_dir.as_deref(),
                    |done, total, target| {
                        if let Ok(mut g) = slot.lock() {
                            *g = (done, total, target.to_string());
                        }
                    },
                )
            };
            SmallProgressMsg::DeleteDone(report)
        });
    }

    fn start_post_commands_or_exit(&mut self, context: &ComponentContext<Self>) {
        let has_post = {
            let g = self.exec.borrow();
            !g.plan.settings.post_commands.is_empty() && !g.plan.settings.simulate && !g.aborted
        };
        if has_post {
            self.phase = SmallPhase::RunningPostCommands;
            self.spawn_post_commands(context);
        } else {
            self.finish_post_commands();
        }
    }

    fn spawn_post_commands(&mut self, context: &ComponentContext<Self>) {
        let (cmds, sim) = {
            let g = self.exec.borrow();
            (g.plan.settings.post_commands.clone(), g.plan.settings.simulate)
        };
        context.spawn_background(move |_cancel| {
            run_shell_commands(&cmds, sim);
            SmallProgressMsg::PostCommandsDone
        });
    }

    fn finish_post_commands(&mut self) {
        self.transitioned = true;
        let (aborted, any_ok) = {
            let g = self.exec.borrow();
            let ok = g
                .final_entries
                .iter()
                .any(|x| x.status == UninstallStatus::Completed)
                && !g.plan.settings.simulate;
            (g.aborted, ok)
        };
        let _ = self.shell.send(ShellMsg::PostCommandsFinished {
            aborted,
            any_uninstalled: any_ok,
        });
    }
}

// ============================================================================
// 2. UninstallProgressWindow (`"uninstall_progress"`)
// ============================================================================

#[derive(Clone)]
pub struct UninstallProgressInput {
    pub exec: Rc<RefCell<SharedExecutionData>>,
    pub shell: LocalSender<ShellMsg>,
    pub rev: u64,
}

impl PartialEq for UninstallProgressInput {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgSortCol {
    Id,
    Status,
    Quiet,
    Name,
}

#[derive(Clone)]
pub enum ProgMsg {
    PollProgress,
    WorkerDone(Vec<BulkUninstallEntry>),
    SelectItem(String),
    SortBy(ProgSortCol),
    RunNow,
    SkipSelected,
    TerminateSelected,
    ManualUninstallSelected,
    OpenInstallDirSelected,
    OpenPropertiesSelected,
    OpenLiveSettings,
    CloseSubDialog,
    ToggleLiveConcurrency(bool),
    ChangeLiveMaxConcurrent(i32),
    ToggleLiveOneLoud(bool),
    ToggleLiveAutoKill(bool),
    ToggleHelp,
    ToggleSleep(bool),
    SleepTick,
    RetryFailedLoud,
    DismissRetryAsk,
    TogglePause,
    AbortOrFinish,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ProgDialog {
    None,
    Properties(String),
    Settings,
    Help,
    AskRetryLoud(Vec<String>),
}

pub struct UninstallProgressWindow {
    shell: LocalSender<ShellMsg>,
    lang: &'static str,
    win_theme: WindowTheme,
    control: Arc<TaskControl>,
    snapshot: UninstallProgressSnapshot,
    entries_store: Vec<BulkUninstallEntry>,
    live_settings: UninstallationSettings,
    selected_id: Option<String>,
    sort_col: ProgSortCol,
    sort_asc: bool,
    sleep_when_done: bool,
    sleep_countdown_secs: Option<u8>,
    sub_dialog: ProgDialog,
    prompted_retry_loud: bool,
    notified_done: bool,
    worker_running: bool,
    _shutdown_guard: Option<ShutdownPreventer>,
    poll_timer: Option<ComponentTimer>,
    sleep_timer: Option<ComponentTimer>,
    transitioned: bool,
}

impl Drop for UninstallProgressWindow {
    fn drop(&mut self) {
        if !self.transitioned {
            self.control.abort();
            let _ = self.shell.send(ShellMsg::UninstallFinished {
                final_entries: self.entries_store.clone(),
                aborted: true,
            });
        }
    }
}

impl Component for UninstallProgressWindow {
    type Input = UninstallProgressInput;
    type Message = ProgMsg;

    fn create(input: &Self::Input, context: &ComponentContext<Self>) -> Self {
        let (plan, lang, win_theme) = {
            let g = input.exec.borrow();
            (g.plan.clone(), g.plan.lang, g.plan.win_theme)
        };
        let entries = plan.entries.clone();
        let ctrl = TaskControl::new(&entries);
        ctrl.update_live_settings(plan.settings.clone());
        let snapshot = ctrl.snapshot();
        let selected_id = snapshot.entries.first().map(|e| e.id.clone());

        let shutdown_guard = if plan.settings.prevent_shutdown && !plan.settings.simulate {
            let hwnd = current_process_hwnd();
            if hwnd.is_null() {
                Some(ShutdownPreventer::acquire(
                    "Bulk-Uninstaller-RS is uninstalling applications",
                ))
            } else {
                Some(ShutdownPreventer::acquire_for_hwnd(
                    hwnd,
                    "Bulk-Uninstaller-RS is uninstalling applications",
                ))
            }
        } else {
            None
        };

        let mut win = Self {
            shell: input.shell.clone(),
            lang,
            win_theme,
            control: ctrl,
            snapshot,
            entries_store: entries.clone(),
            live_settings: plan.settings.clone(),
            selected_id,
            sort_col: ProgSortCol::Status,
            sort_asc: true,
            sleep_when_done: plan.app_settings.sleep_when_finished,
            sleep_countdown_secs: None,
            sub_dialog: ProgDialog::None,
            prompted_retry_loud: false,
            notified_done: false,
            worker_running: true,
            _shutdown_guard: shutdown_guard,
            poll_timer: None,
            sleep_timer: None,
            transitioned: false,
        };
        win.spawn_worker(entries, plan.settings, context);
        win
    }

    fn update(&mut self, message: ProgMsg, context: &ComponentContext<Self>) {
        match message {
            ProgMsg::PollProgress => {
                self.snapshot = self.control.snapshot();
                if self.worker_running {
                    self.poll_timer = Some(context.set_timeout(
                        Duration::from_millis(160),
                        ProgMsg::PollProgress,
                    ));
                } else {
                    self.poll_timer = None;
                }
            }
            ProgMsg::WorkerDone(final_entries) => {
                self.worker_running = false;
                self.poll_timer = None;
                self.entries_store = final_entries;
                self.snapshot = self.control.snapshot();
                if !self.notified_done {
                    self.notified_done = true;
                    flash_foreground_window();
                }
                if !self.prompted_retry_loud
                    && !self.snapshot.aborted
                    && self.snapshot.failed_silent_count > 0
                {
                    self.prompted_retry_loud = true;
                    let names: Vec<String> = self
                        .snapshot
                        .entries
                        .iter()
                        .filter(|e| e.status == UninstallStatus::Failed && e.is_quiet)
                        .map(|e| e.display_name.clone())
                        .collect();
                    if !names.is_empty() {
                        self.sub_dialog = ProgDialog::AskRetryLoud(names);
                    }
                }
                if self.sleep_when_done
                    && !self.snapshot.aborted
                    && !self.live_settings.simulate
                    && self.sub_dialog == ProgDialog::None
                {
                    self.start_sleep_countdown(context);
                }
            }
            ProgMsg::SelectItem(id) => self.selected_id = Some(id),
            ProgMsg::SortBy(col) => {
                if self.sort_col == col {
                    self.sort_asc = !self.sort_asc;
                } else {
                    self.sort_col = col;
                    self.sort_asc = true;
                }
            }
            ProgMsg::RunNow => {
                let Some(sel_id) = self.selected_id.clone() else {
                    return;
                };
                if self.worker_running {
                    self.control.request_force_run(&sel_id);
                } else if let Some(pos) = self.entries_store.iter().position(|e| e.app.id == sel_id) {
                    if !matches!(self.entries_store[pos].status, UninstallStatus::Completed) {
                        self.entries_store[pos].status = UninstallStatus::Waiting;
                        self.entries_store[pos].error_message = None;
                        self.restart_remaining_queue(context);
                    }
                }
            }
            ProgMsg::SkipSelected => {
                if let Some(id) = self.selected_id.as_deref() {
                    self.control.request_skip(id);
                }
            }
            ProgMsg::TerminateSelected => {
                if let Some(id) = self.selected_id.as_deref() {
                    self.control.request_terminate(id);
                }
            }
            ProgMsg::ManualUninstallSelected => {
                let Some(sel_id) = self.selected_id.clone() else {
                    return;
                };
                if let Some(view) = self.snapshot.entries.iter().find(|e| e.id == sel_id) {
                    if view.status == UninstallStatus::Uninstalling {
                        self.control.request_force_finish(&sel_id);
                    } else if let Some(entry) =
                        self.entries_store.iter_mut().find(|e| e.app.id == sel_id)
                    {
                        entry.is_quiet = false;
                        entry.status = UninstallStatus::Waiting;
                        entry.error_message = None;
                        if !self.worker_running {
                            self.restart_remaining_queue(context);
                        } else {
                            self.control.request_force_run(&sel_id);
                        }
                    }
                }
            }
            ProgMsg::OpenInstallDirSelected => {
                if let Some(id) = self.selected_id.as_deref() {
                    if let Some(e) = self.snapshot.entries.iter().find(|v| v.id == id) {
                        if let Some(p) = e.install_location.as_deref().or(e.uninstaller_location.as_deref()) {
                            win32::reveal_in_explorer(p);
                        }
                    }
                }
            }
            ProgMsg::OpenPropertiesSelected => {
                if let Some(id) = self.selected_id.clone() {
                    self.sub_dialog = ProgDialog::Properties(id);
                }
            }
            ProgMsg::OpenLiveSettings => self.sub_dialog = ProgDialog::Settings,
            ProgMsg::CloseSubDialog => {
                self.sub_dialog = ProgDialog::None;
                if !self.worker_running
                    && self.sleep_when_done
                    && !self.snapshot.aborted
                    && !self.live_settings.simulate
                    && self.sleep_countdown_secs.is_none()
                {
                    self.start_sleep_countdown(context);
                }
            }
            ProgMsg::ToggleLiveConcurrency(v) => {
                self.live_settings.concurrency_enabled = v;
                self.apply_live_settings();
            }
            ProgMsg::ChangeLiveMaxConcurrent(delta) => {
                let next = (self.live_settings.max_concurrent as i32 + delta).clamp(1, 10) as usize;
                self.live_settings.max_concurrent = next;
                self.apply_live_settings();
            }
            ProgMsg::ToggleLiveOneLoud(v) => {
                self.live_settings.one_loud_limit = v;
                self.apply_live_settings();
            }
            ProgMsg::ToggleLiveAutoKill(v) => {
                self.live_settings.auto_kill_stuck_quiet = v;
                self.apply_live_settings();
            }
            ProgMsg::ToggleHelp => self.sub_dialog = ProgDialog::Help,
            ProgMsg::ToggleSleep(v) => {
                self.sleep_when_done = v;
                if !v {
                    self.sleep_countdown_secs = None;
                    self.sleep_timer = None;
                } else if !self.worker_running && !self.snapshot.aborted && !self.live_settings.simulate
                {
                    self.start_sleep_countdown(context);
                }
            }
            ProgMsg::SleepTick => {
                if let Some(secs) = self.sleep_countdown_secs {
                    if !self.sleep_when_done || self.snapshot.aborted {
                        self.sleep_countdown_secs = None;
                        self.sleep_timer = None;
                    } else if secs <= 1 {
                        self.sleep_countdown_secs = None;
                        self.sleep_timer = None;
                        let _ = sleep_computer();
                        self.finish_and_exit(false);
                    } else {
                        self.sleep_countdown_secs = Some(secs - 1);
                        self.sleep_timer =
                            Some(context.set_timeout(Duration::from_secs(1), ProgMsg::SleepTick));
                    }
                }
            }
            ProgMsg::RetryFailedLoud => {
                self.sub_dialog = ProgDialog::None;
                self.sleep_countdown_secs = None;
                self.sleep_timer = None;
                let mut changed = false;
                for e in &mut self.entries_store {
                    if e.status == UninstallStatus::Failed && e.is_quiet {
                        e.is_quiet = false;
                        e.status = UninstallStatus::Waiting;
                        e.error_message = None;
                        e.can_retry = false;
                        changed = true;
                    }
                }
                if changed {
                    self.restart_remaining_queue(context);
                }
            }
            ProgMsg::DismissRetryAsk => {
                self.sub_dialog = ProgDialog::None;
                if !self.worker_running
                    && self.sleep_when_done
                    && !self.snapshot.aborted
                    && !self.live_settings.simulate
                {
                    self.start_sleep_countdown(context);
                }
            }
            ProgMsg::TogglePause => {
                let p = !self.control.paused.load(std::sync::atomic::Ordering::Acquire);
                self.control.set_paused(p);
                self.snapshot = self.control.snapshot();
            }
            ProgMsg::AbortOrFinish => {
                if self.worker_running {
                    self.control.abort();
                    self.finish_and_exit(true);
                } else {
                    self.finish_and_exit(self.snapshot.aborted);
                }
            }
        }
    }

    fn view(&self, _input: &UninstallProgressInput, context: &mut ViewContext<Self>) -> View {
        let lang = self.lang;
        let mut visuals = WindowVisuals::new()
            .backdrop(SystemBackdrop::Mica)
            .theme(self.win_theme)
            .client_size(640.0, 560.0)
            .constraints(WindowConstraints {
                min_width: Some(540.0),
                min_height: Some(420.0),
                max_width: None,
                max_height: None,
            })
            .maximizable(false);
        if let Some(pos) = top_right_workarea_pos(656) {
            visuals = visuals.initial_position(pos);
        }
        context.window_visuals(visuals);
        context.window_title(if self.live_settings.simulate {
            tr_key(lang, "prog.title_sim")
        } else {
            tr_key(lang, "prog.title")
        });

        let snap = &self.snapshot;
        let sel_entry = self
            .selected_id
            .as_deref()
            .and_then(|id| snap.entries.iter().find(|e| e.id == id));

        let icon_text_btn =
            |glyph: &str, label_key: &str, msg: ProgMsg, enabled: bool, show_text: bool| -> View {
                let content: View = if show_text {
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(5.0)
                        .children((
                            FontIcon::new().glyph(glyph).font_size(14.0),
                            TextBlock::new()
                                .text(tr_key(lang, label_key))
                                .font_size(12.0)
                                .vertical_alignment(VerticalAlignment::Center),
                        ))
                        .into()
                } else {
                    FontIcon::new().glyph(glyph).font_size(14.0).into()
                };
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .padding(if show_text {
                        Thickness::xy(8.0, 5.0)
                    } else {
                        Thickness::xy(9.0, 6.0)
                    })
                    .is_enabled(enabled)
                    .content(content)
                    .on_click(context.message(msg))
                    .tooltip(tr_key(lang, label_key))
                    .into()
            };

        let can_run = sel_entry.is_some_and(|e| {
            matches!(
                e.status,
                UninstallStatus::Waiting | UninstallStatus::Failed | UninstallStatus::Skipped
            )
        });
        let can_skip = sel_entry
            .is_some_and(|e| matches!(e.status, UninstallStatus::Waiting | UninstallStatus::Uninstalling));
        let can_kill = sel_entry.is_some_and(|e| e.status == UninstallStatus::Uninstalling);
        let can_dir = sel_entry.is_some_and(|e| {
            e.install_location.is_some() || e.uninstaller_location.is_some()
        });

        let is_dark = match self.win_theme {
            WindowTheme::Dark => true,
            WindowTheme::Light => false,
            WindowTheme::System => bcu_core::system_prefers_dark_mode(),
        };
        let toolbar_sep = || -> View {
            Border::new()
                .width(1.0)
                .height(18.0)
                .margin(Thickness::xy(4.0, 0.0))
                .background(if is_dark {
                    Color::argb(65, 255, 255, 255)
                } else {
                    Color::argb(55, 0, 0, 0)
                })
                .vertical_alignment(VerticalAlignment::Center)
                .into()
        };

        let toolbar = Border::new()
            .padding(Thickness::xy(6.0, 4.0))
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(6.0))
            .content(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .children((
                        StackPanel::new()
                            .grid_column(0)
                            .orientation(Orientation::Horizontal)
                            .spacing(2.0)
                            .children((
                                icon_text_btn("\u{E768}", "prog.run_now", ProgMsg::RunNow, can_run, false),
                                icon_text_btn("\u{E72A}", "prog.skip", ProgMsg::SkipSelected, can_skip, true),
                                icon_text_btn("\u{E71A}", "prog.kill", ProgMsg::TerminateSelected, can_kill, true),
                                icon_text_btn(
                                    "\u{E8FB}",
                                    "prog.manual",
                                    ProgMsg::ManualUninstallSelected,
                                    sel_entry.is_some(),
                                    false,
                                ),
                                toolbar_sep(),
                                icon_text_btn(
                                    "\u{E8B7}",
                                    "prog.open_dir",
                                    ProgMsg::OpenInstallDirSelected,
                                    can_dir,
                                    false,
                                ),
                                icon_text_btn(
                                    "\u{E946}",
                                    "prog.props",
                                    ProgMsg::OpenPropertiesSelected,
                                    sel_entry.is_some(),
                                    false,
                                ),
                            )),
                        StackPanel::new()
                            .grid_column(1)
                            .orientation(Orientation::Horizontal)
                            .spacing(2.0)
                            .children((
                                toolbar_sep(),
                                icon_text_btn(
                                    "\u{E713}",
                                    "prog.settings",
                                    ProgMsg::OpenLiveSettings,
                                    true,
                                    false,
                                ),
                                icon_text_btn("\u{E897}", "prog.help", ProgMsg::ToggleHelp, true, false),
                            )),
                    )),
            );

        let make_prog_sort_hdr = |label: &str, col: ProgSortCol, grid_col: i32| -> View {
            let active = self.sort_col == col;
            let content: View = if active {
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(5.0)
                    .children((
                        TextBlock::new()
                            .text(label)
                            .font_weight(FontWeight::SEMI_BOLD)
                            .font_size(12.0)
                            .vertical_alignment(VerticalAlignment::Center),
                        FontIcon::new()
                            .glyph(if self.sort_asc { "\u{E70E}" } else { "\u{E70D}" })
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center),
                    ))
                    .into()
            } else {
                TextBlock::new()
                    .text(label)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .font_size(12.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .into()
            };
            Button::new()
                .grid_column(grid_col)
                .style(ButtonStyle::Subtle)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .padding(Thickness::xy(4.0, 2.0))
                .content(content)
                .on_click(context.message(ProgMsg::SortBy(col)))
                .into()
        };

        let mut table_rows: Vec<View> = vec![
            Border::new()
                .padding(Thickness::xy(10.0, 4.0))
                .background(Color::argb(24, 255, 255, 255))
                .content(
                    Grid::new()
                        .columns([
                            GridLength::Pixel(46.0),
                            GridLength::Pixel(115.0),
                            GridLength::Pixel(92.0),
                            GridLength::STAR,
                        ])
                        .column_spacing(8.0)
                        .children((
                            make_prog_sort_hdr(tr_key(lang, "prog.col_id"), ProgSortCol::Id, 0),
                            make_prog_sort_hdr(tr_key(lang, "prog.col_status"), ProgSortCol::Status, 1),
                            make_prog_sort_hdr(tr_key(lang, "prog.col_quiet"), ProgSortCol::Quiet, 2),
                            make_prog_sort_hdr(tr_key(lang, "prog.col_name"), ProgSortCol::Name, 3),
                        )),
                )
                .into(),
        ];

        let push_prog_group_hdr = |rows: &mut Vec<View>, title: String| {
            rows.push(
                Border::new()
                    .padding(Thickness::xy(10.0, 4.0))
                    .background(Color::argb(18, 96, 165, 250))
                    .content(
                        TextBlock::new()
                            .text(title)
                            .font_size(12.0)
                            .font_weight(FontWeight::SEMI_BOLD),
                    )
                    .into(),
            );
        };

        let push_prog_item_row = |rows: &mut Vec<View>, idx: usize, item: &BulkUninstallEntryView| {
            let is_sel = self.selected_id.as_deref() == Some(item.id.as_str());
            let badge_bg = match item.status {
                UninstallStatus::Completed => Color::argb(65, 34, 197, 94),
                UninstallStatus::Failed | UninstallStatus::Protected => {
                    Color::argb(70, 239, 68, 68)
                }
                UninstallStatus::Skipped => Color::argb(60, 234, 179, 8),
                UninstallStatus::Uninstalling => Color::argb(70, 59, 130, 246),
                _ => Color::argb(36, 148, 163, 184),
            };
            let quiet_str = if item.is_quiet {
                tr_key(lang, "common.yes")
            } else {
                tr_key(lang, "common.no")
            };
            let ctx_menu = self.build_row_context_menu(context.sender());
            let mut name_col = vec![TextBlock::new()
                .text(&item.display_name)
                .font_size(13.0)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .into()];
            if let Some(err) = &item.error_message {
                name_col.push(
                    TextBlock::new()
                        .text(err)
                        .font_size(11.0)
                        .foreground(Color::argb(190, 210, 210, 210))
                        .text_wrapping(TextWrapping::Wrap)
                        .into(),
                );
            }

            rows.push(
                Border::new()
                    .padding(Thickness::xy(10.0, 6.0))
                    .background(if is_sel {
                        Color::argb(55, 59, 130, 246)
                    } else {
                        Color::argb(10, 255, 255, 255)
                    })
                    .border_brush(ThemeBrush::CardStroke)
                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                    .on_pointer_pressed({
                        let id = item.id.clone();
                        let s = context.sender();
                        move |_| {
                            let _ = s.send(ProgMsg::SelectItem(id.clone()));
                        }
                    })
                    .content(
                        Grid::new()
                            .columns([
                                GridLength::Pixel(46.0),
                                GridLength::Pixel(115.0),
                                GridLength::Pixel(92.0),
                                GridLength::STAR,
                            ])
                            .column_spacing(8.0)
                            .children((
                                TextBlock::new()
                                    .grid_column(0)
                                    .text(format!("{}", idx + 1))
                                    .font_size(12.0)
                                    .vertical_alignment(VerticalAlignment::Center),
                                Border::new()
                                    .grid_column(1)
                                    .padding(Thickness::xy(6.0, 2.0))
                                    .corner_radius(CornerRadius::uniform(4.0))
                                    .background(badge_bg)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .content(
                                        TextBlock::new()
                                            .text(item.status.label_i18n(lang))
                                            .font_size(11.5),
                                    ),
                                TextBlock::new()
                                    .grid_column(2)
                                    .text(quiet_str)
                                    .font_size(12.0)
                                    .vertical_alignment(VerticalAlignment::Center),
                                StackPanel::new()
                                    .grid_column(3)
                                    .spacing(2.0)
                                    .children(name_col),
                            )),
                    )
                    .menu(ctx_menu),
            );
        };

        match self.sort_col {
            ProgSortCol::Status => {
                let mut status_order = [
                    UninstallStatus::Uninstalling,
                    UninstallStatus::Paused,
                    UninstallStatus::Waiting,
                    UninstallStatus::Failed,
                    UninstallStatus::Protected,
                    UninstallStatus::Skipped,
                    UninstallStatus::Completed,
                ];
                if !self.sort_asc {
                    status_order.reverse();
                }
                for st in status_order {
                    let group_items: Vec<(usize, &BulkUninstallEntryView)> = snap
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.status == st)
                        .collect();
                    if group_items.is_empty() {
                        continue;
                    }
                    push_prog_group_hdr(
                        &mut table_rows,
                        format!("{} ({})", st.label_i18n(lang), group_items.len()),
                    );
                    for (idx, item) in group_items {
                        push_prog_item_row(&mut table_rows, idx, item);
                    }
                }
            }
            ProgSortCol::Id => {
                let mut items: Vec<(usize, &BulkUninstallEntryView)> =
                    snap.entries.iter().enumerate().collect();
                if !self.sort_asc {
                    items.reverse();
                }
                for (idx, item) in items {
                    push_prog_item_row(&mut table_rows, idx, item);
                }
            }
            ProgSortCol::Quiet => {
                let order = if self.sort_asc {
                    [true, false]
                } else {
                    [false, true]
                };
                for q_val in order {
                    let mut group_items: Vec<(usize, &BulkUninstallEntryView)> = snap
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.is_quiet == q_val)
                        .collect();
                    if group_items.is_empty() {
                        continue;
                    }
                    group_items.sort_by(|(ia, a), (ib, b)| {
                        a.display_name
                            .to_ascii_lowercase()
                            .cmp(&b.display_name.to_ascii_lowercase())
                            .then_with(|| ia.cmp(ib))
                    });
                    let q_lbl = if q_val {
                        tr_key(lang, "common.yes")
                    } else {
                        tr_key(lang, "common.no")
                    };
                    push_prog_group_hdr(
                        &mut table_rows,
                        format!("{}: {} ({})", tr_key(lang, "prog.col_quiet"), q_lbl, group_items.len()),
                    );
                    for (idx, item) in group_items {
                        push_prog_item_row(&mut table_rows, idx, item);
                    }
                }
            }
            ProgSortCol::Name => {
                let mut items: Vec<(usize, &BulkUninstallEntryView)> =
                    snap.entries.iter().enumerate().collect();
                items.sort_by(|(ia, a), (ib, b)| {
                    let ord = a
                        .display_name
                        .to_ascii_lowercase()
                        .cmp(&b.display_name.to_ascii_lowercase())
                        .then_with(|| ia.cmp(ib));
                    if self.sort_asc { ord } else { ord.reverse() }
                });
                let mut grouped: std::collections::BTreeMap<char, Vec<(usize, &BulkUninstallEntryView)>> =
                    std::collections::BTreeMap::new();
                for (idx, item) in items {
                    let ch = item
                        .display_name
                        .trim_start()
                        .chars()
                        .next()
                        .map(|c| {
                            let up = c.to_ascii_uppercase();
                            if up.is_ascii_alphanumeric() { up } else { '#' }
                        })
                        .unwrap_or('#');
                    grouped.entry(ch).or_default().push((idx, item));
                }
                let keys: Vec<char> = if self.sort_asc {
                    grouped.keys().copied().collect()
                } else {
                    grouped.keys().copied().rev().collect()
                };
                for k in keys {
                    if let Some(group_items) = grouped.remove(&k) {
                        push_prog_group_hdr(&mut table_rows, format!("{k} ({})", group_items.len()));
                        for (idx, item) in group_items {
                            push_prog_item_row(&mut table_rows, idx, item);
                        }
                    }
                }
            }
        }

        let list_box = Border::new()
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(6.0))
            .background(ThemeBrush::CardBackground)
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::STAR])
                    .children((
                        Border::new()
                            .grid_row(0)
                            .padding(Thickness::xy(10.0, 7.0))
                            .border_brush(ThemeBrush::CardStroke)
                            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                            .content(
                                StackPanel::new().spacing(2.0).children((
                                    TextBlock::new()
                                        .text(tr_key(lang, "prog.list_grp"))
                                        .font_weight(FontWeight::SEMI_BOLD),
                                    TextBlock::new()
                                        .text(tr_key(lang, "prog.list_sub"))
                                        .font_size(11.5)
                                        .foreground(Color::argb(180, 200, 200, 200)),
                                )),
                            ),
                        ScrollViewer::new()
                            .grid_row(1)
                            .content(StackPanel::new().children(table_rows)),
                    )),
            );

        let status_label = if let Some(secs) = self.sleep_countdown_secs {
            tr_fmt(lang, "prog.sleep_countdown", &[&secs.to_string()])
        } else if !self.worker_running {
            tr_key(lang, "prog.done_line").to_string()
        } else {
            snap.status_line.clone()
        };

        let mut footer_btns: Vec<View> = Vec::new();
        if self.worker_running {
            footer_btns.push(
                Button::new()
                    .content(tr_key(
                        lang,
                        if snap.paused { "prog.resume" } else { "prog.pause" },
                    ))
                    .on_click(context.message(ProgMsg::TogglePause))
                    .into(),
            );
            footer_btns.push(
                Button::new()
                    .content(tr_key(lang, "common.cancel"))
                    .on_click(context.message(ProgMsg::AbortOrFinish))
                    .into(),
            );
        } else {
            footer_btns.push(
                Button::new()
                    .style(ButtonStyle::Accent)
                    .content(tr_key(lang, "prog.continue_btn"))
                    .on_click(context.message(ProgMsg::AbortOrFinish))
                    .into(),
            );
        }

        let mut main_children: Vec<View> = vec![
            Border::new().grid_row(0).content(toolbar).into(),
        ];
        let mut rows_spec = vec![GridLength::Auto];

        if snap.can_walk_away {
            let r = main_children.len() as i32;
            rows_spec.push(GridLength::Auto);
            main_children.push(
                Border::new()
                    .grid_row(r)
                    .padding(Thickness::xy(10.0, 8.0))
                    .corner_radius(CornerRadius::uniform(6.0))
                    .background(Color::argb(45, 34, 197, 94))
                    .border_brush(Color::argb(120, 34, 197, 94))
                    .border_thickness(Thickness::uniform(1.0))
                    .content(
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(10.0)
                            .children((
                                FontIcon::new()
                                    .glyph("\u{E73E}")
                                    .font_size(16.0)
                                    .vertical_alignment(VerticalAlignment::Center),
                                StackPanel::new().spacing(2.0).children((
                                    TextBlock::new()
                                        .text(tr_key(lang, "prog.walk_away_title"))
                                        .font_weight(FontWeight::SEMI_BOLD)
                                        .font_size(12.5),
                                    TextBlock::new()
                                        .text(tr_key(lang, "prog.walk_away_desc"))
                                        .font_size(11.5)
                                        .text_wrapping(TextWrapping::Wrap),
                                )),
                            )),
                    )
                    .into(),
            );
        }

        let list_row = main_children.len() as i32;
        rows_spec.push(GridLength::STAR);
        main_children.push(list_box.grid_row(list_row).into());

        let prog_row = main_children.len() as i32;
        rows_spec.push(GridLength::Auto);
        main_children.push(
            StackPanel::new()
                .grid_row(prog_row)
                .spacing(6.0)
                .children((
                    TextBlock::new()
                        .text(status_label)
                        .font_size(12.5)
                        .text_wrapping(TextWrapping::Wrap),
                    ProgressBar::new()
                        .minimum(0.0)
                        .maximum(snap.total_count.max(1) as f64)
                        .value(snap.done_count as f64),
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .children((
                            CheckBox::new()
                                .grid_column(0)
                                .content(tr_key(lang, "prog.sleep"))
                                .is_checked(self.sleep_when_done)
                                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                    ProgMsg::ToggleSleep(v.unwrap_or(false))
                                })),
                            StackPanel::new()
                                .grid_column(1)
                                .orientation(Orientation::Horizontal)
                                .spacing(8.0)
                                .children(footer_btns),
                        )),
                ))
                .into(),
        );

        let root_view: View = Grid::new()
            .margin(Thickness::uniform(12.0))
            .row_spacing(8.0)
            .rows(rows_spec)
            .children(main_children)
            .into();

        self.attach_sub_dialog(root_view, context)
    }
}

impl UninstallProgressWindow {
    fn apply_live_settings(&self) {
        self.control.update_live_settings(self.live_settings.clone());
        let _ = self
            .shell
            .send(ShellMsg::UninstallSettingsUpdated(self.live_settings.clone()));
    }

    fn spawn_worker(
        &mut self,
        queue: Vec<BulkUninstallEntry>,
        settings: UninstallationSettings,
        context: &ComponentContext<Self>,
    ) {
        self.worker_running = true;
        let ctrl = Arc::clone(&self.control);
        context.spawn_background(move |_cancel| {
            let res = run_bulk_uninstall_task_managed(queue, settings, ctrl, false);
            ProgMsg::WorkerDone(res)
        });
        self.poll_timer = Some(context.set_timeout(
            Duration::from_millis(160),
            ProgMsg::PollProgress,
        ));
    }

    fn restart_remaining_queue(&mut self, context: &ComponentContext<Self>) {
        let entries = self.entries_store.clone();
        let ctrl = TaskControl::new(&entries);
        ctrl.update_live_settings(self.live_settings.clone());
        self.control = ctrl;
        self.snapshot = self.control.snapshot();
        self.notified_done = false;
        self.spawn_worker(entries, self.live_settings.clone(), context);
    }

    fn start_sleep_countdown(&mut self, context: &ComponentContext<Self>) {
        self.sleep_countdown_secs = Some(30);
        self.sleep_timer = Some(context.set_timeout(Duration::from_secs(1), ProgMsg::SleepTick));
    }

    fn finish_and_exit(&mut self, aborted: bool) {
        if self.transitioned {
            return;
        }
        self.transitioned = true;
        self.poll_timer = None;
        self.sleep_timer = None;
        let _ = self.shell.send(ShellMsg::UninstallFinished {
            final_entries: self.entries_store.clone(),
            aborted,
        });
    }

    fn build_row_context_menu(&self, sender: LocalSender<ProgMsg>) -> Menu {
        let lang = self.lang;
        Menu::new(
            [
                MenuItem::item_with_icon(
                    "run_now",
                    tr_key(lang, "prog.run_now"),
                    Icon::font("\u{E768}"),
                ),
                MenuItem::item_with_icon("skip", tr_key(lang, "prog.skip"), Icon::font("\u{E72A}")),
                MenuItem::item_with_icon("kill", tr_key(lang, "prog.kill"), Icon::font("\u{E71A}")),
                MenuItem::item_with_icon(
                    "manual",
                    tr_key(lang, "prog.manual"),
                    Icon::font("\u{E8FB}"),
                ),
                MenuItem::separator("sep1"),
                MenuItem::item_with_icon(
                    "open_dir",
                    tr_key(lang, "prog.open_dir"),
                    Icon::font("\u{E8B7}"),
                ),
                MenuItem::item_with_icon(
                    "props",
                    tr_key(lang, "prog.props"),
                    Icon::font("\u{E946}"),
                ),
            ],
            move |key: Key| {
                let msg = match key.as_str() {
                    Some("run_now") => ProgMsg::RunNow,
                    Some("skip") => ProgMsg::SkipSelected,
                    Some("kill") => ProgMsg::TerminateSelected,
                    Some("manual") => ProgMsg::ManualUninstallSelected,
                    Some("open_dir") => ProgMsg::OpenInstallDirSelected,
                    Some("props") => ProgMsg::OpenPropertiesSelected,
                    _ => return,
                };
                let _ = sender.send(msg);
            },
        )
    }

    fn attach_sub_dialog(&self, root: View, context: &mut ViewContext<Self>) -> View {
        let lang = self.lang;
        match &self.sub_dialog {
            ProgDialog::None => root,
            ProgDialog::Help => {
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "prog.help"))
                    .close_button_text(tr_key(lang, "common.close"))
                    .content(
                        TextBlock::new()
                            .text(tr_key(lang, "prog.help_text"))
                            .text_wrapping(TextWrapping::Wrap)
                            .max_width(440.0),
                    )
                    .on_closed(context.callback(|_| ProgMsg::CloseSubDialog));
                root.content_dialog(dlg)
            }
            ProgDialog::Settings => {
                let ls = &self.live_settings;
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "prog.settings"))
                    .close_button_text(tr_key(lang, "common.close"))
                    .content(
                        StackPanel::new().spacing(8.0).max_width(450.0).children((
                            CheckBox::new()
                                .content(tr_key(lang, "wiz.p4.conc"))
                                .is_checked(ls.concurrency_enabled)
                                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                    ProgMsg::ToggleLiveConcurrency(v.unwrap_or(true))
                                })),
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .spacing(8.0)
                                .children((
                                    TextBlock::new()
                                        .text(tr_key(lang, "wiz.p4.max_conc"))
                                        .vertical_alignment(VerticalAlignment::Center),
                                    Button::new()
                                        .content("-")
                                        .on_click(context.message(ProgMsg::ChangeLiveMaxConcurrent(-1))),
                                    TextBlock::new()
                                        .text(format!("{}", ls.max_concurrent))
                                        .font_weight(FontWeight::SEMI_BOLD)
                                        .vertical_alignment(VerticalAlignment::Center),
                                    Button::new()
                                        .content("+")
                                        .on_click(context.message(ProgMsg::ChangeLiveMaxConcurrent(1))),
                                )),
                            CheckBox::new()
                                .content(tr_key(lang, "wiz.p4.one_loud"))
                                .is_checked(ls.one_loud_limit)
                                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                    ProgMsg::ToggleLiveOneLoud(v.unwrap_or(true))
                                })),
                            CheckBox::new()
                                .content(tr_key(lang, "wiz.p4.autokill"))
                                .is_checked(ls.auto_kill_stuck_quiet)
                                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                    ProgMsg::ToggleLiveAutoKill(v.unwrap_or(true))
                                })),
                        )),
                    )
                    .on_closed(context.callback(|_| ProgMsg::CloseSubDialog));
                root.content_dialog(dlg)
            }
            ProgDialog::Properties(app_id) => {
                let app_opt = self
                    .entries_store
                    .iter()
                    .find(|e| &e.app.id == app_id)
                    .map(|e| &e.app);
                let mut rows: Vec<View> = Vec::new();
                if let Some(a) = app_opt {
                    let pairs = [
                        (tr_key(lang, "col.name"), a.display_name.clone()),
                        (tr_key(lang, "col.publisher"), a.publisher.clone()),
                        (tr_key(lang, "col.version"), a.display_version.clone()),
                        (tr_key(lang, "col.size"), format_kb(a.estimated_size_kb)),
                        (
                            tr_key(lang, "col.location"),
                            a.install_location
                                .as_ref()
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_default(),
                        ),
                        (
                            tr_key(lang, "col.uninstall_str"),
                            a.uninstall_string.clone().unwrap_or_default(),
                        ),
                        (
                            tr_key(lang, "col.quiet_str"),
                            a.quiet_uninstall_string.clone().unwrap_or_default(),
                        ),
                        (
                            tr_key(lang, "col.registry_key"),
                            a.registry_path.clone().unwrap_or_default(),
                        ),
                    ];
                    for (k, v) in pairs {
                        rows.push(
                            Grid::new()
                                .columns([GridLength::Pixel(140.0), GridLength::STAR])
                                .column_spacing(8.0)
                                .children((
                                    TextBlock::new()
                                        .grid_column(0)
                                        .text(k)
                                        .font_weight(FontWeight::SEMI_BOLD)
                                        .font_size(12.0),
                                    TextBlock::new()
                                        .grid_column(1)
                                        .text(v)
                                        .font_size(12.0)
                                        .is_text_selection_enabled(true)
                                        .text_wrapping(TextWrapping::Wrap),
                                ))
                                .into(),
                        );
                    }
                }
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "prog.props"))
                    .close_button_text(tr_key(lang, "common.close"))
                    .content(
                        ScrollViewer::new()
                            .max_height(340.0)
                            .max_width(470.0)
                            .content(StackPanel::new().spacing(6.0).children(rows)),
                    )
                    .on_closed(context.callback(|_| ProgMsg::CloseSubDialog));
                root.content_dialog(dlg)
            }
            ProgDialog::AskRetryLoud(names) => {
                let list_txt = names.join("\n");
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "prog.retry_ask_title"))
                    .primary_button_text(tr_key(lang, "prog.retry_ask_yes"))
                    .close_button_text(tr_key(lang, "common.cancel"))
                    .default_button(ContentDialogButton::Primary)
                    .content(
                        StackPanel::new().spacing(8.0).max_width(450.0).children((
                            TextBlock::new()
                                .text(tr_key(lang, "prog.retry_ask_msg"))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            ScrollViewer::new().max_height(180.0).content(
                                TextBlock::new()
                                    .text(list_txt)
                                    .font_size(12.0)
                                    .text_wrapping(TextWrapping::Wrap),
                            ),
                        )),
                    )
                    .on_closed(context.callback(|res: ContentDialogResult| {
                        if res == ContentDialogResult::Primary {
                            ProgMsg::RetryFailedLoud
                        } else {
                            ProgMsg::DismissRetryAsk
                        }
                    }));
                root.content_dialog(dlg)
            }
        }
    }
}

// ============================================================================
// 3. JunkReviewWindow (`"junk_review"`)
// ============================================================================

#[derive(Clone)]
pub struct JunkReviewInput {
    pub exec: Rc<RefCell<SharedExecutionData>>,
    pub shell: LocalSender<ShellMsg>,
    pub rev: u64,
}

impl PartialEq for JunkReviewInput {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JunkSortCol {
    Confidence,
    Path,
    AppName,
}

#[derive(Clone)]
pub enum JunkWinMsg {
    ToggleSelected(usize, bool),
    ToggleHideLowConf(bool),
    SelectDownTo(usize),
    SelectAll(bool),
    ToggleMoveToTrash(bool),
    SortBy(JunkSortCol),
    FocusRow(usize),
    OpenFocused(Option<usize>),
    CopyFocused(Option<usize>),
    ShowDetails(usize),
    ExportRegBackup,
    DeleteClicked,
    ConfirmLowConfidence,
    KillLockingProcsAndDelete,
    ContinueWithoutKillingProcs,
    BackupAskResult(Option<bool>), // Some(true)=Yes pick/auto, Some(false)=No backup, None=Cancel
    OpenBackupFolderPicker,
    CloseDialog,
    KeepAndClose,
}

#[derive(Clone)]
enum JunkSubDialog {
    None,
    Details(usize),
    ConfirmLowConfidence,
    ConfirmLockingProcs(Vec<RunningAppProcess>),
    ConfirmBackupReg,
}

pub struct JunkReviewWindow {
    shell: LocalSender<ShellMsg>,
    lang: &'static str,
    win_theme: WindowTheme,
    nodes: Vec<JunkNode>,
    hide_low_conf: bool,
    select_down_idx: usize,
    move_to_trash: bool,
    backup_mode: YesNoAsk,
    backup_dir: PathBuf,
    sort_col: JunkSortCol,
    sort_asc: bool,
    focused_idx: Option<usize>,
    sub_dialog: JunkSubDialog,
    picking_backup: bool,
    picker_timer: Option<ComponentTimer>,
    transitioned: bool,
}

impl Drop for JunkReviewWindow {
    fn drop(&mut self) {
        if !self.transitioned {
            let _ = self.shell.send(ShellMsg::AbortToMain);
        }
    }
}

impl Component for JunkReviewWindow {
    type Input = JunkReviewInput;
    type Message = JunkWinMsg;

    fn create(input: &Self::Input, _context: &ComponentContext<Self>) -> Self {
        let (nodes, plan) = {
            let g = input.exec.borrow();
            (g.junk_nodes.clone(), g.plan.clone())
        };
        let hide_low = !plan.app_settings.show_all_bad_junk;
        Self {
            shell: input.shell.clone(),
            lang: plan.lang,
            win_theme: plan.win_theme,
            nodes,
            hide_low_conf: hide_low,
            select_down_idx: 1, // Good
            move_to_trash: plan.app_settings.junk_move_to_trash,
            backup_mode: plan.app_settings.backup_leftovers_mode,
            backup_dir: plan.app_settings.effective_backup_dir(),
            sort_col: JunkSortCol::Confidence,
            sort_asc: false,
            focused_idx: None,
            sub_dialog: JunkSubDialog::None,
            picking_backup: false,
            picker_timer: None,
            transitioned: false,
        }
    }

    fn update(&mut self, message: JunkWinMsg, context: &ComponentContext<Self>) {
        match message {
            JunkWinMsg::ToggleSelected(idx, v) => {
                if let Some(n) = self.nodes.get_mut(idx) {
                    n.selected = v;
                }
            }
            JunkWinMsg::ToggleHideLowConf(v) => {
                self.hide_low_conf = v;
                if v {
                    for n in &mut self.nodes {
                        if n.level() < ConfidenceLevel::Good {
                            n.selected = false;
                        }
                    }
                }
            }
            JunkWinMsg::SelectDownTo(idx) => {
                self.select_down_idx = idx;
                let min_lvl = match idx {
                    0 => ConfidenceLevel::VeryGood,
                    1 => ConfidenceLevel::Good,
                    2 => ConfidenceLevel::Questionable,
                    _ => ConfidenceLevel::Bad,
                };
                for n in &mut self.nodes {
                    n.selected = n.level() >= min_lvl;
                }
            }
            JunkWinMsg::SelectAll(v) => {
                for n in &mut self.nodes {
                    if self.hide_low_conf && n.level() < ConfidenceLevel::Good {
                        n.selected = false;
                    } else {
                        n.selected = v;
                    }
                }
            }
            JunkWinMsg::ToggleMoveToTrash(v) => self.move_to_trash = v,
            JunkWinMsg::SortBy(col) => {
                if self.sort_col == col {
                    self.sort_asc = !self.sort_asc;
                } else {
                    self.sort_col = col;
                    self.sort_asc = col != JunkSortCol::Confidence;
                }
            }
            JunkWinMsg::FocusRow(idx) => self.focused_idx = Some(idx),
            JunkWinMsg::OpenFocused(explicit) => {
                let idx = explicit.or(self.focused_idx);
                if let Some(node) = idx.and_then(|i| self.nodes.get(i)) {
                    match &node.kind {
                        JunkKind::FileSystem { path, .. } => win32::reveal_in_explorer(path),
                        JunkKind::RegistryKey { full_path }
                        | JunkKind::RegistryValue { full_path, .. } => {
                            win32::open_in_regedit(full_path);
                        }
                        JunkKind::Startup { entry } => {
                            if let Some(rp) = entry.registry_path.as_deref() {
                                win32::open_in_regedit(rp);
                            } else if let Some(fp) = entry.command_file_path.as_deref() {
                                win32::reveal_in_explorer(fp);
                            }
                        }
                    }
                }
            }
            JunkWinMsg::CopyFocused(explicit) => {
                let idx = explicit.or(self.focused_idx);
                if let Some(node) = idx.and_then(|i| self.nodes.get(i)) {
                    let _ = win32::copy_text_to_clipboard(&node.kind.display_target());
                }
            }
            JunkWinMsg::ShowDetails(idx) => {
                if idx < self.nodes.len() {
                    self.sub_dialog = JunkSubDialog::Details(idx);
                }
            }
            JunkWinMsg::ExportRegBackup => {
                let selected_refs: Vec<&JunkNode> =
                    self.nodes.iter().filter(|n| n.selected).collect();
                let reg_txt = export_junk_reg_backup(&selected_refs);
                if !reg_txt.is_empty() {
                    if let Some(path) = win32::pick_save_file(
                        tr_key(self.lang, "leftovers.export_reg_title"),
                        "reg",
                        "bcu_leftovers_backup.reg",
                        &[(tr_key(self.lang, "leftovers.reg_filter"), "*.reg")],
                    ) {
                        let _ = std::fs::write(&path, reg_txt);
                    }
                }
            }
            JunkWinMsg::DeleteClicked => {
                if !self.nodes.iter().any(|n| n.selected) {
                    return;
                }
                let has_low = self
                    .nodes
                    .iter()
                    .any(|n| n.selected && n.level() < ConfidenceLevel::Good);
                if has_low {
                    self.sub_dialog = JunkSubDialog::ConfirmLowConfidence;
                } else {
                    self.check_locking_procs_or_backup();
                }
            }
            JunkWinMsg::ConfirmLowConfidence => {
                self.sub_dialog = JunkSubDialog::None;
                self.check_locking_procs_or_backup();
            }
            JunkWinMsg::KillLockingProcsAndDelete => {
                if let JunkSubDialog::ConfirmLockingProcs(procs) = &self.sub_dialog {
                    let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
                    let _ = terminate_processes(&pids);
                }
                self.sub_dialog = JunkSubDialog::None;
                self.check_backup_then_launch();
            }
            JunkWinMsg::ContinueWithoutKillingProcs => {
                self.sub_dialog = JunkSubDialog::None;
                self.check_backup_then_launch();
            }
            JunkWinMsg::BackupAskResult(choice) => {
                self.sub_dialog = JunkSubDialog::None;
                match choice {
                    Some(true) => {
                        // Let WinUI finish closing ContentDialog before opening modal folder picker.
                        self.picking_backup = true;
                        self.picker_timer = Some(context.set_timeout(
                            std::time::Duration::from_millis(60),
                            JunkWinMsg::OpenBackupFolderPicker,
                        ));
                    }
                    Some(false) => self.launch_delete(None),
                    None => {}
                }
            }
            JunkWinMsg::OpenBackupFolderPicker => {
                self.picker_timer = None;
                self.picking_backup = false;
                if let Some(bdir) = win32::pick_folder(tr_key(self.lang, "junk.ask_backup_msg")) {
                    self.launch_delete(Some(bdir));
                }
            }
            JunkWinMsg::CloseDialog => self.sub_dialog = JunkSubDialog::None,
            JunkWinMsg::KeepAndClose => {
                self.transitioned = true;
                let _ = self.shell.send(ShellMsg::StartDeletingJunk {
                    selected_nodes: Vec::new(),
                    move_to_trash: self.move_to_trash,
                    backup_dir: None,
                });
            }
        }
    }

    fn view(&self, _input: &JunkReviewInput, context: &mut ViewContext<Self>) -> View {
        let lang = self.lang;
        let mut visuals = WindowVisuals::new()
            .backdrop(SystemBackdrop::Mica)
            .theme(self.win_theme)
            .client_size(940.0, 620.0)
            .constraints(WindowConstraints {
                min_width: Some(740.0),
                min_height: Some(500.0),
                max_width: None,
                max_height: None,
            });
        if let Some(pos) = center_window_position(940.0, 620.0) {
            visuals = visuals.initial_position(pos);
        }
        context.window_visuals(visuals);
        context.window_title(tr_key(lang, "junk.title_review"));

        let sel_count = self.nodes.iter().filter(|n| n.selected).count();
        let sel_kb: u64 = self
            .nodes
            .iter()
            .filter(|n| n.selected)
            .map(|n| n.size_kb())
            .sum();

        let visible_indices: Vec<usize> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| !self.hide_low_conf || n.level() >= ConfidenceLevel::Good)
            .map(|(i, _)| i)
            .collect();

        let make_sort_hdr = |label: &str, col: JunkSortCol, grid_col: i32| -> View {
            let active = self.sort_col == col;
            let content: View = if active {
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(5.0)
                    .children((
                        TextBlock::new()
                            .text(label)
                            .font_weight(FontWeight::SEMI_BOLD)
                            .font_size(12.0)
                            .vertical_alignment(VerticalAlignment::Center),
                        FontIcon::new()
                            .glyph(if self.sort_asc {
                                "\u{E70E}"
                            } else {
                                "\u{E70D}"
                            })
                            .font_size(10.0)
                            .vertical_alignment(VerticalAlignment::Center),
                    ))
                    .into()
            } else {
                TextBlock::new()
                    .text(label)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .font_size(12.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .into()
            };
            Button::new()
                .grid_column(grid_col)
                .style(ButtonStyle::Subtle)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .padding(Thickness::xy(4.0, 2.0))
                .content(content)
                .on_click(context.message(JunkWinMsg::SortBy(col)))
                .into()
        };

        let mut table_rows: Vec<View> = vec![
            Border::new()
                .padding(Thickness::xy(10.0, 4.0))
                .background(Color::argb(24, 255, 255, 255))
                .content(
                    Grid::new()
                        .columns([
                            GridLength::Pixel(30.0),
                            GridLength::Pixel(150.0),
                            GridLength::STAR,
                            GridLength::Pixel(220.0),
                            GridLength::Pixel(74.0),
                        ])
                        .column_spacing(8.0)
                        .children((
                            TextBlock::new().grid_column(0).text(""),
                            make_sort_hdr(tr_key(lang, "junk.col_safety"), JunkSortCol::Confidence, 1),
                            make_sort_hdr(tr_key(lang, "junk.col_path"), JunkSortCol::Path, 2),
                            make_sort_hdr(tr_key(lang, "junk.col_app"), JunkSortCol::AppName, 3),
                            TextBlock::new().grid_column(4).text(""),
                        )),
                )
                .into(),
        ];

        let build_junk_row = |idx: usize| -> View {
            let node = &self.nodes[idx];
            let (bg, lbl) = confidence_badge(node.level(), lang);
            let is_focused = self.focused_idx == Some(idx);
            let was_selected = node.selected;
            let row_sender = context.sender();
            let menu = Menu::new(
                [
                    MenuItem::item_with_icon(
                        "open",
                        tr_key(lang, "common.open"),
                        Icon::font("\u{E8E5}"),
                    ),
                    MenuItem::item_with_icon(
                        "copy",
                        tr_key(lang, "dlg.clip.copy"),
                        Icon::font("\u{E8C8}"),
                    ),
                    MenuItem::item_with_icon(
                        "details",
                        tr_key(lang, "junk.details"),
                        Icon::font("\u{E946}"),
                    ),
                ],
                move |key: Key| {
                    let msg = match key.as_str() {
                        Some("open") => JunkWinMsg::OpenFocused(Some(idx)),
                        Some("copy") => JunkWinMsg::CopyFocused(Some(idx)),
                        Some("details") => JunkWinMsg::ShowDetails(idx),
                        _ => return,
                    };
                    let _ = row_sender.send(msg);
                },
            );
            let full_target = node.kind.display_target();
            let target_txt = if node.size_kb() > 0 {
                format!(
                    "{full_target} ({} • {})",
                    node.category,
                    format_kb(node.size_kb())
                )
            } else {
                format!("{full_target} ({})", node.category)
            };
            let full_tip = Tooltip::rich(
                TextBlock::new()
                    .text(&full_target)
                    .text_wrapping(TextWrapping::Wrap)
                    .max_width(680.0),
            );
            let (row_bg, left_accent) = if is_focused {
                (Color::argb(65, 59, 130, 246), Color::argb(255, 59, 130, 246))
            } else if was_selected {
                (Color::argb(22, 30, 144, 255), Color::argb(0, 0, 0, 0))
            } else {
                (Color::argb(0, 0, 0, 0), Color::argb(0, 0, 0, 0))
            };

            Border::new()
                .padding(Thickness::xy(8.0, 5.0))
                .background(row_bg)
                .border_brush(left_accent)
                .border_thickness(Thickness::new(3.0, 0.0, 0.0, 0.0))
                .on_pointer_pressed({
                    let s = context.sender();
                    move |_| {
                        let _ = s.send(JunkWinMsg::FocusRow(idx));
                    }
                })
                .on_double_tapped({
                    let s = context.sender();
                    move || {
                        let _ = s.send(JunkWinMsg::ToggleSelected(idx, !was_selected));
                    }
                })
                .content(
                    Grid::new()
                        .columns([
                            GridLength::Pixel(30.0),
                            GridLength::Pixel(150.0),
                            GridLength::STAR,
                            GridLength::Pixel(220.0),
                            GridLength::Pixel(74.0),
                        ])
                        .column_spacing(8.0)
                        .children((
                            CheckBox::new()
                                .grid_column(0)
                                .is_checked(was_selected)
                                .min_width(24.0)
                                .on_click(context.message(JunkWinMsg::ToggleSelected(
                                    idx,
                                    !was_selected,
                                ))),
                            Border::new()
                                .grid_column(1)
                                .padding(Thickness::xy(6.0, 2.0))
                                .corner_radius(CornerRadius::uniform(4.0))
                                .background(bg)
                                .vertical_alignment(VerticalAlignment::Center)
                                .content(
                                    TextBlock::new()
                                        .text(format!("{lbl} ({:+})", node.raw_score()))
                                        .font_size(11.5),
                                ),
                            TextBlock::new()
                                .grid_column(2)
                                .text(target_txt)
                                .font_size(12.0)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .vertical_alignment(VerticalAlignment::Center)
                                .tooltip_with(full_tip.clone()),
                            TextBlock::new()
                                .grid_column(3)
                                .text(&node.app_name)
                                .font_size(12.0)
                                .text_trimming(TextTrimming::CharacterEllipsis)
                                .vertical_alignment(VerticalAlignment::Center),
                            Button::new()
                                .grid_column(4)
                                .padding(Thickness::xy(6.0, 3.0))
                                .content(
                                    TextBlock::new()
                                        .text(tr_key(lang, "junk.details"))
                                        .font_size(11.5),
                                )
                                .on_click(context.message(JunkWinMsg::ShowDetails(idx))),
                        )),
                )
                .tooltip_with(full_tip)
                .menu(menu)
        };

        let push_junk_group_hdr = |rows: &mut Vec<View>, title: String| {
            rows.push(
                Border::new()
                    .padding(Thickness::xy(10.0, 4.0))
                    .background(Color::argb(18, 96, 165, 250))
                    .content(
                        TextBlock::new()
                            .text(title)
                            .font_size(12.0)
                            .font_weight(FontWeight::SEMI_BOLD),
                    )
                    .into(),
            );
        };

        match self.sort_col {
            JunkSortCol::Confidence => {
                let mut order = [
                    ConfidenceLevel::VeryGood,
                    ConfidenceLevel::Good,
                    ConfidenceLevel::Questionable,
                    ConfidenceLevel::Bad,
                ];
                if self.sort_asc {
                    order.reverse();
                }
                for lvl in order {
                    let mut group: Vec<usize> = visible_indices
                        .iter()
                        .copied()
                        .filter(|&i| self.nodes[i].level() == lvl)
                        .collect();
                    if group.is_empty() {
                        continue;
                    }
                    group.sort_by(|&a, &b| {
                        let score_cmp = if self.sort_asc {
                            self.nodes[a].raw_score().cmp(&self.nodes[b].raw_score())
                        } else {
                            self.nodes[b].raw_score().cmp(&self.nodes[a].raw_score())
                        };
                        score_cmp.then_with(|| {
                            self.nodes[a]
                                .kind
                                .display_target()
                                .to_ascii_lowercase()
                                .cmp(&self.nodes[b].kind.display_target().to_ascii_lowercase())
                        })
                    });
                    let (_, lbl) = confidence_badge(lvl, lang);
                    push_junk_group_hdr(&mut table_rows, format!("{lbl} ({})", group.len()));
                    for idx in group {
                        table_rows.push(build_junk_row(idx));
                    }
                }
            }
            JunkSortCol::Path => {
                let mut grouped: std::collections::BTreeMap<String, (String, Vec<usize>)> =
                    std::collections::BTreeMap::new();
                for idx in visible_indices {
                    let label = junk_path_group_key(&self.nodes[idx]);
                    let sort_key = label.to_ascii_lowercase();
                    grouped
                        .entry(sort_key)
                        .or_insert_with(|| (label, Vec::new()))
                        .1
                        .push(idx);
                }
                let keys: Vec<String> = if self.sort_asc {
                    grouped.keys().cloned().collect()
                } else {
                    grouped.keys().cloned().rev().collect()
                };
                for k in keys {
                    if let Some((label, mut group)) = grouped.remove(&k) {
                        group.sort_by(|&a, &b| {
                            let pa = self.nodes[a].kind.display_target().to_ascii_lowercase();
                            let pb = self.nodes[b].kind.display_target().to_ascii_lowercase();
                            if self.sort_asc { pa.cmp(&pb) } else { pb.cmp(&pa) }
                        });
                        push_junk_group_hdr(&mut table_rows, format!("{label} ({})", group.len()));
                        for idx in group {
                            table_rows.push(build_junk_row(idx));
                        }
                    }
                }
            }
            JunkSortCol::AppName => {
                let mut grouped: std::collections::BTreeMap<String, (String, Vec<usize>)> =
                    std::collections::BTreeMap::new();
                for idx in visible_indices {
                    let raw = self.nodes[idx].app_name.trim();
                    let label = if raw.is_empty() {
                        tr_key(lang, "common.unknown").to_string()
                    } else {
                        raw.to_string()
                    };
                    let sort_key = label.to_ascii_lowercase();
                    grouped
                        .entry(sort_key)
                        .or_insert_with(|| (label, Vec::new()))
                        .1
                        .push(idx);
                }
                let keys: Vec<String> = if self.sort_asc {
                    grouped.keys().cloned().collect()
                } else {
                    grouped.keys().cloned().rev().collect()
                };
                for k in keys {
                    if let Some((label, mut group)) = grouped.remove(&k) {
                        group.sort_by(|&a, &b| {
                            let pa = self.nodes[a].kind.display_target().to_ascii_lowercase();
                            let pb = self.nodes[b].kind.display_target().to_ascii_lowercase();
                            pa.cmp(&pb)
                        });
                        push_junk_group_hdr(&mut table_rows, format!("{label} ({})", group.len()));
                        for idx in group {
                            table_rows.push(build_junk_row(idx));
                        }
                    }
                }
            }
        }

        let conf_combo_items: Vec<Rc<str>> = vec![
            Rc::from(confidence_badge(ConfidenceLevel::VeryGood, lang).1),
            Rc::from(confidence_badge(ConfidenceLevel::Good, lang).1),
            Rc::from(confidence_badge(ConfidenceLevel::Questionable, lang).1),
            Rc::from(confidence_badge(ConfidenceLevel::Bad, lang).1),
        ];

        let top_info = Border::new()
            .padding(Thickness::uniform(10.0))
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(6.0))
            .content(
                StackPanel::new().spacing(4.0).children((
                    TextBlock::new()
                        .text(tr_key(lang, "junk.intro"))
                        .font_size(12.5)
                        .text_wrapping(TextWrapping::Wrap),
                    TextBlock::new()
                        .text(format!(
                            "{}: {}",
                            tr_key(lang, "junk.conf_title"),
                            tr_key(lang, "junk.conf_info")
                        ))
                        .font_size(12.0)
                        .foreground(Color::argb(190, 210, 210, 210))
                        .text_wrapping(TextWrapping::Wrap),
                )),
            );

        let controls_row = Grid::new()
            .columns([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .column_spacing(10.0)
            .children((
                CheckBox::new()
                    .grid_column(0)
                    .content(tr_key(lang, "junk.hide_low"))
                    .is_checked(self.hide_low_conf)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        JunkWinMsg::ToggleHideLowConf(v.unwrap_or(false))
                    })),
                StackPanel::new()
                    .grid_column(1)
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "junk.select_down"))
                            .vertical_alignment(VerticalAlignment::Center)
                            .font_size(12.0),
                        ComboBox::new()
                            .items_source(conf_combo_items)
                            .selected_index(self.select_down_idx)
                            .on_selection_changed(context.callback(|i: Option<usize>| {
                                JunkWinMsg::SelectDownTo(i.unwrap_or(1))
                            })),
                        Button::new()
                            .content(tr_key(lang, "common.all"))
                            .on_click(context.message(JunkWinMsg::SelectAll(true))),
                        Button::new()
                            .content(tr_key(lang, "common.none"))
                            .on_click(context.message(JunkWinMsg::SelectAll(false))),
                    )),
                TextBlock::new()
                    .grid_column(2)
                    .text(tr_fmt(
                        lang,
                        "junk.found_sel",
                        &[
                            &self.nodes.len().to_string(),
                            &sel_count.to_string(),
                            &format_kb(sel_kb),
                        ],
                    ))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .text_trimming(TextTrimming::CharacterEllipsis),
            ));

        let table_card = Border::new()
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(6.0))
            .background(ThemeBrush::CardBackground)
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::STAR])
                    .children((
                        Border::new()
                            .grid_row(0)
                            .padding(Thickness::xy(10.0, 6.0))
                            .border_brush(ThemeBrush::CardStroke)
                            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                            .content(
                                TextBlock::new()
                                    .text(tr_key(lang, "junk.list_grp"))
                                    .font_weight(FontWeight::SEMI_BOLD),
                            ),
                        ScrollViewer::new()
                            .grid_row(1)
                            .content(StackPanel::new().children(table_rows)),
                    )),
            );

        let footer = Grid::new()
            .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .column_spacing(12.0)
            .children((
                Button::new()
                    .grid_column(0)
                    .is_enabled(!self.picking_backup)
                    .content(tr_key(lang, "junk.export"))
                    .on_click(context.message(JunkWinMsg::ExportRegBackup)),
                CheckBox::new()
                    .grid_column(1)
                    .is_enabled(!self.picking_backup)
                    .content(tr_key(lang, "leftovers.recycle"))
                    .is_checked(self.move_to_trash)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        JunkWinMsg::ToggleMoveToTrash(v.unwrap_or(true))
                    })),
                StackPanel::new()
                    .grid_column(2)
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        Button::new()
                            .is_enabled(!self.picking_backup)
                            .content(tr_key(lang, "junk.keep_close"))
                            .on_click(context.message(JunkWinMsg::KeepAndClose)),
                        Button::new()
                            .style(ButtonStyle::Accent)
                            .is_enabled(sel_count > 0 && !self.picking_backup)
                            .content(tr_key(lang, "junk.delete_sel"))
                            .on_click(context.message(JunkWinMsg::DeleteClicked)),
                    )),
            ));

        let root_view: View = Grid::new()
            .margin(Thickness::uniform(14.0))
            .row_spacing(10.0)
            .rows([
                GridLength::Auto,
                GridLength::Auto,
                GridLength::STAR,
                GridLength::Auto,
            ])
            .children((
                Border::new().grid_row(0).content(top_info),
                Border::new().grid_row(1).content(controls_row),
                table_card.grid_row(2),
                Border::new().grid_row(3).content(footer),
            ))
            .into();

        self.attach_dialog(root_view, context)
    }
}

impl JunkReviewWindow {
    fn check_locking_procs_or_backup(&mut self) {
        let paths: Vec<PathBuf> = self
            .nodes
            .iter()
            .filter(|n| n.selected)
            .filter_map(|n| match &n.kind {
                JunkKind::FileSystem { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect();
        let procs = find_running_processes_for_paths(&paths);
        if !procs.is_empty() {
            self.sub_dialog = JunkSubDialog::ConfirmLockingProcs(procs);
        } else {
            self.check_backup_then_launch();
        }
    }

    fn check_backup_then_launch(&mut self) {
        let has_reg = self.nodes.iter().any(|n| {
            n.selected
                && matches!(
                    n.kind,
                    JunkKind::RegistryKey { .. }
                        | JunkKind::RegistryValue { .. }
                        | JunkKind::Startup { .. }
                )
        });
        if !has_reg {
            self.launch_delete(None);
            return;
        }
        match self.backup_mode {
            YesNoAsk::Ask => self.sub_dialog = JunkSubDialog::ConfirmBackupReg,
            YesNoAsk::Yes => self.launch_delete(Some(self.backup_dir.clone())),
            YesNoAsk::No => self.launch_delete(None),
        }
    }

    fn launch_delete(&mut self, backup_dir: Option<PathBuf>) {
        self.transitioned = true;
        let selected: Vec<JunkNode> = self
            .nodes
            .iter()
            .filter(|n| n.selected)
            .cloned()
            .collect();
        let _ = self.shell.send(ShellMsg::StartDeletingJunk {
            selected_nodes: selected,
            move_to_trash: self.move_to_trash,
            backup_dir,
        });
    }

    fn attach_dialog(&self, root: View, context: &mut ViewContext<Self>) -> View {
        let lang = self.lang;
        match &self.sub_dialog {
            JunkSubDialog::None => root,
            JunkSubDialog::Details(idx) => {
                let Some(node) = self.nodes.get(*idx) else {
                    return root;
                };
                let mut rows: Vec<View> = Vec::new();
                for part in &node.confidence.parts {
                    let prefix = if part.points >= 0 { "+" } else { "" };
                    rows.push(
                        TextBlock::new()
                            .text(format!("{prefix}{}: {}", part.points, part.reason))
                            .font_size(12.5)
                            .text_wrapping(TextWrapping::Wrap)
                            .into(),
                    );
                }
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "junk.details"))
                    .close_button_text(tr_key(lang, "common.close"))
                    .content(
                        StackPanel::new().spacing(8.0).max_width(460.0).children((
                            TextBlock::new()
                                .text(node.kind.display_target())
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            ScrollViewer::new()
                                .max_height(260.0)
                                .content(StackPanel::new().spacing(4.0).children(rows)),
                        )),
                    )
                    .on_closed(context.callback(|_| JunkWinMsg::CloseDialog));
                root.content_dialog(dlg)
            }
            JunkSubDialog::ConfirmLowConfidence => {
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "junk.title_review"))
                    .primary_button_text(tr_key(lang, "common.yes"))
                    .close_button_text(tr_key(lang, "common.cancel"))
                    .content(
                        StackPanel::new().spacing(8.0).max_width(450.0).children((
                            TextBlock::new()
                                .text(tr_key(lang, "junk.low_conf_msg"))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(tr_key(lang, "junk.low_conf_desc"))
                                .font_size(12.5)
                                .text_wrapping(TextWrapping::Wrap),
                        )),
                    )
                    .on_closed(context.callback(|res: ContentDialogResult| {
                        if res == ContentDialogResult::Primary {
                            JunkWinMsg::ConfirmLowConfidence
                        } else {
                            JunkWinMsg::CloseDialog
                        }
                    }));
                root.content_dialog(dlg)
            }
            JunkSubDialog::ConfirmLockingProcs(procs) => {
                let list_txt = procs
                    .iter()
                    .map(|p| format!("{} (PID {})", p.exe_name, p.pid))
                    .collect::<Vec<_>>()
                    .join("\n");
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "junk.title_review"))
                    .primary_button_text(tr_key(lang, "wiz.p3.terminate_all"))
                    .secondary_button_text(tr_key(lang, "prog.continue_btn"))
                    .close_button_text(tr_key(lang, "common.cancel"))
                    .content(
                        StackPanel::new().spacing(8.0).max_width(450.0).children((
                            TextBlock::new()
                                .text(tr_key(lang, "junk.locking_procs"))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            ScrollViewer::new()
                                .max_height(180.0)
                                .content(TextBlock::new().text(list_txt).font_size(12.0)),
                        )),
                    )
                    .on_closed(context.callback(|res: ContentDialogResult| match res {
                        ContentDialogResult::Primary => JunkWinMsg::KillLockingProcsAndDelete,
                        ContentDialogResult::Secondary => JunkWinMsg::ContinueWithoutKillingProcs,
                        _ => JunkWinMsg::CloseDialog,
                    }));
                root.content_dialog(dlg)
            }
            JunkSubDialog::ConfirmBackupReg => {
                let dlg = ContentDialog::new()
                    .is_open(true)
                    .title(tr_key(lang, "junk.title_review"))
                    .primary_button_text(tr_key(lang, "common.yes"))
                    .secondary_button_text(tr_key(lang, "common.no"))
                    .close_button_text(tr_key(lang, "common.cancel"))
                    .content(
                        StackPanel::new().spacing(8.0).max_width(450.0).children((
                            TextBlock::new()
                                .text(tr_key(lang, "junk.ask_backup_msg"))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(tr_key(lang, "junk.ask_backup_desc"))
                                .font_size(12.5)
                                .text_wrapping(TextWrapping::Wrap),
                        )),
                    )
                    .on_closed(context.callback(|res: ContentDialogResult| match res {
                        ContentDialogResult::Primary => JunkWinMsg::BackupAskResult(Some(true)),
                        ContentDialogResult::Secondary => JunkWinMsg::BackupAskResult(Some(false)),
                        _ => JunkWinMsg::BackupAskResult(None),
                    }));
                root.content_dialog(dlg)
            }
        }
    }
}

fn junk_path_group_key(node: &JunkNode) -> String {
    match &node.kind {
        JunkKind::RegistryKey { full_path } | JunkKind::RegistryValue { full_path, .. } => {
            let parts: Vec<&str> = full_path.split('\\').filter(|s| !s.is_empty()).collect();
            match (parts.first(), parts.get(1)) {
                (Some(h), Some(s)) => format!("{h}\\{s}"),
                (Some(h), None) => (*h).to_string(),
                _ => "Registry".to_string(),
            }
        }
        JunkKind::FileSystem { path, .. } => {
            let s = path.to_string_lossy();
            let lc = s.to_ascii_lowercase();
            if lc.contains(r"\appdata\local\") {
                r"AppData\Local".to_string()
            } else if lc.contains(r"\appdata\roaming\") {
                r"AppData\Roaming".to_string()
            } else if lc.contains(r"\appdata\locallow\") {
                r"AppData\LocalLow".to_string()
            } else if lc.contains(r"\start menu\") {
                "Start Menu".to_string()
            } else {
                let parts: Vec<&str> = s.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
                match (parts.first(), parts.get(1)) {
                    (Some(d), Some(sub)) => format!("{d}\\{sub}"),
                    (Some(d), None) => format!("{d}\\"),
                    _ => "File System".to_string(),
                }
            }
        }
        JunkKind::Startup { entry } => format!("Startup ({})", entry.kind.label()),
    }
}

fn confidence_badge(level: ConfidenceLevel, lang: &str) -> (Color, &'static str) {
    match level {
        ConfidenceLevel::VeryGood => (Color::argb(70, 34, 197, 94), level.label_i18n(lang)),
        ConfidenceLevel::Good => (Color::argb(65, 59, 130, 246), level.label_i18n(lang)),
        ConfidenceLevel::Questionable => (Color::argb(65, 234, 179, 8), level.label_i18n(lang)),
        ConfidenceLevel::Bad | ConfidenceLevel::Unknown => {
            (Color::argb(65, 239, 68, 68), level.label_i18n(lang))
        }
    }
}
