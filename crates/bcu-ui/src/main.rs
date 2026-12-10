#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Bulk-Uninstaller-RS — Native WinUI 3 (`windows-reactor`) Desktop Application.

mod app_shell;
mod dialogs;
mod leftovers_page;
mod menus;
mod migration_page;
mod settings_page;
mod sidebar;
mod startup_page;
mod state;
mod table_view;
mod uninstall_windows;
mod wheel_hook;

use app_shell::MainWindowInput;
use bcu_core::{format_kb, AppSettings, ThemePreference};
use dialogs::attach_active_dialog;
use leftovers_page::build_leftovers_page;
use menus::{build_command_bar, build_menu_bar};
use migration_page::build_migration_page;
use settings_page::build_settings_page;
use sidebar::build_right_sidebar;
use startup_page::{
    build_bho_page, build_services_page, build_startup_page, build_tasks_page,
    build_unified_manager_page,
};
use state::{BulkUninstallerApp, Message, NavSection};
use std::rc::Rc;
use table_view::build_table_and_treemap;
use windows_reactor::*;

impl Component for BulkUninstallerApp {
    type Input = MainWindowInput;
    type Message = Message;

    fn create(input: &MainWindowInput, context: &ComponentContext<Self>) -> Self {
        let bridge = &input.bridge;
        wheel_hook::install_ctrl_wheel_hook(context.sender());
        let mut app = bridge
            .saved_app
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Self::new(true));
        app.shell_bridge = Some(Rc::clone(bridge));
        if let Some(updated_uninst) = bridge.updated_uninst_settings.borrow_mut().take() {
            app.apply_uninst_settings_from_progress(updated_uninst);
        }
        if !app.initial_scan_started || bridge.refresh_on_reopen.replace(false) {
            app.initial_scan_started = true;
            app.trigger_scan(context);
        }
        app
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        self.handle_message(message, context);
    }

    fn view(&self, _input: &MainWindowInput, context: &mut ViewContext<Self>) -> View {
        let win_theme = match self.settings.theme {
            ThemePreference::System => WindowTheme::System,
            ThemePreference::Light => WindowTheme::Light,
            ThemePreference::Dark => WindowTheme::Dark,
        };
        let mut visuals = WindowVisuals::new()
            .backdrop(SystemBackdrop::Mica)
            .theme(win_theme)
            .constraints(WindowConstraints {
                min_width: Some(980.0),
                min_height: Some(640.0),
                max_width: None,
                max_height: None,
            });
        if let Some(wp) = self.initial_placement {
            visuals = visuals.initial_placement(wp);
        } else {
            visuals = visuals.client_size(1440.0, 860.0);
        }
        context.window_visuals(visuals);
        context.on_window_size(context.callback(Message::WindowResized));
        context.on_window_placement(context.callback(Message::WindowPlacementChanged));
        context.on_color_scheme(context.callback(Message::SystemColorSchemeChanged));

        let lang = self.lang();
        let page_content: View = match self.section {
            NavSection::Applications => self.view_applications_page(context),
            NavSection::Startup
            | NavSection::Services
            | NavSection::ScheduledTasks
            | NavSection::BrowserHelpers
                if !self.settings.separate_manager_tabs =>
            {
                build_unified_manager_page(self, context)
            }
            NavSection::Startup => build_startup_page(self, context),
            NavSection::Services => build_services_page(self, context),
            NavSection::ScheduledTasks => build_tasks_page(self, context),
            NavSection::BrowserHelpers => build_bho_page(self, context),
            NavSection::Leftovers => build_leftovers_page(self, context),
            NavSection::Migration => build_migration_page(self, context),
            NavSection::Settings => build_settings_page(self, context),
        };

        let mut nav_items: Vec<View> = vec![NavigationViewItem::new()
            .tag(NavSection::Applications.tag())
            .content(bcu_core::tr_key(lang, "nav.applications"))
            .icon(Icon::font("\u{E71D}"))
            .is_selected(self.section == NavSection::Applications)
            .into()];

        if self.settings.separate_manager_tabs {
            nav_items.extend([
                NavigationViewItem::new()
                    .tag(NavSection::Startup.tag())
                    .content(bcu_core::tr_key(lang, "nav.startup"))
                    .icon(Icon::font("\u{E7E8}"))
                    .is_selected(self.section == NavSection::Startup)
                    .into(),
                NavigationViewItem::new()
                    .tag(NavSection::Services.tag())
                    .content(bcu_core::tr_key(lang, "nav.services"))
                    .icon(Icon::font("\u{E90F}"))
                    .is_selected(self.section == NavSection::Services)
                    .into(),
                NavigationViewItem::new()
                    .tag(NavSection::ScheduledTasks.tag())
                    .content(bcu_core::tr_key(lang, "nav.tasks"))
                    .icon(Icon::font("\u{E823}"))
                    .is_selected(self.section == NavSection::ScheduledTasks)
                    .into(),
                NavigationViewItem::new()
                    .tag(NavSection::BrowserHelpers.tag())
                    .content(bcu_core::tr_key(lang, "nav.bho"))
                    .icon(Icon::font("\u{E774}"))
                    .is_selected(self.section == NavSection::BrowserHelpers)
                    .into(),
            ]);
        } else {
            let manager_active = matches!(
                self.section,
                NavSection::Startup
                    | NavSection::Services
                    | NavSection::ScheduledTasks
                    | NavSection::BrowserHelpers
            );
            nav_items.push(
                NavigationViewItem::new()
                    .tag(NavSection::Startup.tag())
                    .content(bcu_core::tr_key(lang, "nav.managers"))
                    .icon(Icon::font("\u{E7E8}"))
                    .is_selected(manager_active)
                    .into(),
            );
        }

        nav_items.push(
            NavigationViewItem::new()
                .tag(NavSection::Leftovers.tag())
                .content(bcu_core::tr_key(lang, "nav.leftovers"))
                .icon(Icon::font("\u{EA99}"))
                .is_selected(self.section == NavSection::Leftovers)
                .into(),
        );
        nav_items.push(
            NavigationViewItem::new()
                .tag(NavSection::Migration.tag())
                .content(bcu_core::tr_key(lang, "nav.migration"))
                .icon(Icon::font("\u{E896}"))
                .is_selected(self.section == NavSection::Migration)
                .into(),
        );

        let nav = NavigationView::new()
            .pane_title("Bulk Uninstaller RS")
            .pane_display_mode(NavigationViewPaneDisplayMode::LeftCompact)
            .is_settings_visible(false)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .menu_items(nav_items)
            .footer_menu_items((NavigationViewItem::new()
                .tag(NavSection::Settings.tag())
                .content(bcu_core::tr_key(lang, "nav.settings"))
                .icon(Icon::font("\u{E713}"))
                .is_selected(self.section == NavSection::Settings),))
            .on_selected_tag_changed(context.callback(|tag: Option<Rc<str>>| {
                let sec = tag
                    .as_deref()
                    .map(NavSection::from_tag)
                    .unwrap_or(NavSection::Applications);
                Message::Navigate(sec)
            }))
            .content(page_content);

        let shell = Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((
                Border::new()
                    .grid_row(0)
                    .content(build_menu_bar(self, context)),
                Border::new().grid_row(1).content(nav),
            ));

        context.window_title("Bulk Uninstaller RS");
        attach_active_dialog(shell.into(), self, context)
    }
}

impl BulkUninstallerApp {
    fn view_applications_page(&self, context: &mut ViewContext<Self>) -> View {
        let mut main_rows = Vec::new();
        let mut main_children: Vec<View> = Vec::new();

        if self.show_toolbar {
            let r = main_children.len() as i32;
            main_rows.push(GridLength::Auto);
            main_children.push(
                Border::new()
                    .grid_row(r)
                    .content(build_command_bar(self, context))
                    .into(),
            );
        }

        // Center split: Left = 21-column Table + Legend + Treemap, Right = Filter/Properties Sidebar
        let center_view: View = if self.show_sidebar {
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(10.0)
                .children((
                    Border::new()
                        .grid_column(0)
                        .content(build_table_and_treemap(self, context)),
                    Border::new()
                        .grid_column(1)
                        .content(build_right_sidebar(self, context)),
                ))
                .into()
        } else {
            build_table_and_treemap(self, context)
        };

        let center_row = main_children.len() as i32;
        main_rows.push(GridLength::STAR);
        main_children.push(Border::new().grid_row(center_row).content(center_view).into());

        if self.show_statusbar {
            let lang = self.lang();
            let total_kb: u64 = self
                .filtered_indices
                .iter()
                .map(|&i| self.apps[i].estimated_size_kb)
                .sum();
            let status_bar = Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .children((
                    StackPanel::new()
                        .grid_column(0)
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children((
                            ProgressRing::new()
                                .width(16.0)
                                .height(16.0)
                                .is_active(self.is_scanning),
                            TextBlock::new().text(&self.status_note),
                        )),
                    TextBlock::new()
                        .grid_column(1)
                        .text(bcu_core::tr_fmt(
                            lang,
                            "status.shown_total",
                            &[
                                &self.filtered_indices.len().to_string(),
                                &self.apps.len().to_string(),
                                &self.selected_ids.len().to_string(),
                                &format_kb(total_kb),
                            ],
                        ))
                        .font_weight(FontWeight::SEMI_BOLD),
                ));

            let status_row = main_children.len() as i32;
            main_rows.push(GridLength::Auto);
            main_children.push(Border::new().grid_row(status_row).content(status_bar).into());
        }

        Grid::new()
            .margin(Thickness::new(14.0, 6.0, 14.0, 10.0))
            .rows(main_rows)
            .row_spacing(8.0)
            .children(main_children)
            .into()
    }
}

fn acquire_single_instance_guard() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    let (settings, _) = AppSettings::load_or_default();
    if !settings.single_instance {
        return None;
    }
    let name: Vec<u16> = "Local\\BCU-RS-singleinstance\0".encode_utf16().collect();
    let h = unsafe {
        windows_sys::Win32::System::Threading::CreateMutexW(
            std::ptr::null(),
            1,
            name.as_ptr(),
        )
    };
    if !h.is_null() {
        let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        if err == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(h);
            }
            eprintln!("Bulk-Uninstaller-RS is already running (single-instance lock active).");
            std::process::exit(0);
        }
    }
    Some(h)
}

fn main() {
    let _instance_guard = acquire_single_instance_guard();

    let worker_threads = std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(2).clamp(4, 12))
        .unwrap_or(6);
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(worker_threads)
        .start_handler(|_| unsafe {
            windows_sys::Win32::System::Threading::SetThreadPriority(
                windows_sys::Win32::System::Threading::GetCurrentThread(),
                -1,
            );
        })
        .build_global();

    if let Err(err) = App::run_application::<app_shell::BcuShell>(()) {
        eprintln!("Failed to launch WinUI 3 shell: {err:?}");
        std::process::exit(1);
    }
}
