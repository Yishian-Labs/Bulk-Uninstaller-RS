//! Bulk-Uninstaller-RS — Native WinUI 3 (`windows-reactor`) Desktop Application.

mod dialogs;
mod leftovers_page;
mod menus;
mod sidebar;
mod startup_page;
mod state;
mod table_view;
mod wheel_hook;

use bcu_core::format_kb;
use dialogs::attach_active_dialog;
use leftovers_page::build_leftovers_page;
use menus::{build_command_bar, build_menu_bar};
use sidebar::build_right_sidebar;
use startup_page::{build_services_page, build_startup_page};
use state::{BulkUninstallerApp, Message, NavSection};
use std::rc::Rc;
use table_view::build_table_and_treemap;
use windows_reactor::*;

impl Component for BulkUninstallerApp {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        wheel_hook::install_ctrl_wheel_hook(context.sender());
        let app = Self::new(true);
        app.trigger_scan(context);
        app
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        self.handle_message(message, context);
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        context.window_visuals(
            WindowVisuals::new()
                .backdrop(if self.use_mica {
                    SystemBackdrop::Mica
                } else {
                    SystemBackdrop::None
                })
                .client_size(1440.0, 860.0)
                .constraints(WindowConstraints {
                    min_width: Some(980.0),
                    min_height: Some(640.0),
                    max_width: None,
                    max_height: None,
                }),
        );
        context.on_window_size(context.callback(Message::WindowResized));

        let apps_view: View = if self.section == NavSection::Applications {
            let v = self.view_applications_page(context);
            *self.cached_page_apps.borrow_mut() = Some(v.clone());
            v
        } else {
            self.cached_page_apps
                .borrow()
                .clone()
                .unwrap_or_else(|| Border::new().into())
        };
        let startup_view: View = if self.section == NavSection::Startup {
            let v = build_startup_page(self, context);
            *self.cached_page_startup.borrow_mut() = Some(v.clone());
            v
        } else {
            self.cached_page_startup
                .borrow()
                .clone()
                .unwrap_or_else(|| Border::new().into())
        };
        let services_view: View = if self.section == NavSection::Services {
            let v = build_services_page(self, context);
            *self.cached_page_services.borrow_mut() = Some(v.clone());
            v
        } else {
            self.cached_page_services
                .borrow()
                .clone()
                .unwrap_or_else(|| Border::new().into())
        };
        let leftovers_view: View = if self.section == NavSection::Leftovers {
            let v = build_leftovers_page(self, context);
            *self.cached_page_leftovers.borrow_mut() = Some(v.clone());
            v
        } else {
            self.cached_page_leftovers
                .borrow()
                .clone()
                .unwrap_or_else(|| Border::new().into())
        };
        let settings_view: View = if self.section == NavSection::Settings {
            let v = self.view_placeholder_page(
                "Settings & Detection",
                "Phase 5: Full BCU 7-tab settings panel, portable mode, and optional ratings/telemetry preferences.",
            );
            *self.cached_page_settings.borrow_mut() = Some(v.clone());
            v
        } else {
            self.cached_page_settings
                .borrow()
                .clone()
                .unwrap_or_else(|| Border::new().into())
        };

        let page_content: View = Grid::new()
            .keyed_children([
                keyed(
                    "page_apps",
                    Border::new()
                        .opacity(if self.section == NavSection::Applications { 1.0 } else { 0.0 })
                        .is_hit_test_visible(self.section == NavSection::Applications)
                        .content(apps_view),
                ),
                keyed(
                    "page_startup",
                    Border::new()
                        .opacity(if self.section == NavSection::Startup { 1.0 } else { 0.0 })
                        .is_hit_test_visible(self.section == NavSection::Startup)
                        .content(startup_view),
                ),
                keyed(
                    "page_services",
                    Border::new()
                        .opacity(if self.section == NavSection::Services { 1.0 } else { 0.0 })
                        .is_hit_test_visible(self.section == NavSection::Services)
                        .content(services_view),
                ),
                keyed(
                    "page_leftovers",
                    Border::new()
                        .opacity(if self.section == NavSection::Leftovers { 1.0 } else { 0.0 })
                        .is_hit_test_visible(self.section == NavSection::Leftovers)
                        .content(leftovers_view),
                ),
                keyed(
                    "page_settings",
                    Border::new()
                        .opacity(if self.section == NavSection::Settings { 1.0 } else { 0.0 })
                        .is_hit_test_visible(self.section == NavSection::Settings)
                        .content(settings_view),
                ),
            ])
            .into();

        let nav = NavigationView::new()
            .pane_title("Bulk Uninstaller RS")
            .pane_display_mode(NavigationViewPaneDisplayMode::LeftCompact)
            .is_settings_visible(false)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .menu_items((
                NavigationViewItem::new()
                    .tag(NavSection::Applications.tag())
                    .content("Applications")
                    .icon(Icon::font("\u{E71D}"))
                    .is_selected(self.section == NavSection::Applications),
                NavigationViewItem::new()
                    .tag(NavSection::Startup.tag())
                    .content("Startup Manager")
                    .icon(Icon::font("\u{E7E8}"))
                    .is_selected(self.section == NavSection::Startup),
                NavigationViewItem::new()
                    .tag(NavSection::Services.tag())
                    .content("Windows Services")
                    .icon(Icon::font("\u{E90F}"))
                    .is_selected(self.section == NavSection::Services),
                NavigationViewItem::new()
                    .tag(NavSection::Leftovers.tag())
                    .content("Leftover Cleaner")
                    .icon(Icon::font("\u{EA99}"))
                    .is_selected(self.section == NavSection::Leftovers),
            ))
            .footer_menu_items((NavigationViewItem::new()
                .tag(NavSection::Settings.tag())
                .content("Settings")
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

        let framed = context.window_frame("Bulk Uninstaller RS", shell);
        attach_active_dialog(framed, self, context)
    }
}

impl BulkUninstallerApp {
    fn view_placeholder_page(&self, title: &str, subtitle: &str) -> View {
        Border::new()
            .margin(Thickness::new(20.0, 16.0, 20.0, 20.0))
            .padding(Thickness::new(20.0, 20.0, 20.0, 20.0))
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
            .corner_radius(CornerRadius::new(8.0, 8.0, 8.0, 8.0))
            .content(
                StackPanel::new().spacing(8.0).children((
                    TextBlock::new()
                        .text(title)
                        .font_size(20.0)
                        .font_weight(FontWeight::SEMI_BOLD),
                    TextBlock::new().text(subtitle).text_wrapping(TextWrapping::Wrap),
                )),
            )
            .into()
    }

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
                        .text(format!(
                            "{} / {} apps · {}",
                            self.filtered_indices.len(),
                            self.apps.len(),
                            format_kb(total_kb)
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

fn main() {
    let worker_threads = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 6))
        .unwrap_or(4);
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(worker_threads)
        .start_handler(|_| unsafe {
            windows_sys::Win32::System::Threading::SetThreadPriority(
                windows_sys::Win32::System::Threading::GetCurrentThread(),
                -1,
            );
        })
        .build_global();

    if let Err(err) = App::run_component::<BulkUninstallerApp>(()) {
        eprintln!("Failed to launch WinUI 3 shell: {err:?}");
        std::process::exit(1);
    }
}
