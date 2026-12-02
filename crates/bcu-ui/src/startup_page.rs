//! Separated native WinUI 3 pages for:
//! - Startup Manager (`NavSection::Startup` — Run/RunOnce, Startup Folders, Scheduled Tasks, BHO)
//! - Windows Services (`NavSection::Services` — SCM Services)

use crate::state::{BulkUninstallerApp, Message, ServiceFilter, StartupKindFilter};
use bcu_core::startup::{StartupEntryItem, StartupKind};
use std::rc::Rc;
use windows_reactor::*;

pub fn build_startup_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let q = app.startup_search.trim().to_ascii_lowercase();
    let base: Vec<&StartupEntryItem> = app
        .startups
        .iter()
        .filter(|item| item.kind != StartupKind::WindowsService)
        .collect();
    let filtered: Vec<&StartupEntryItem> = base
        .iter()
        .copied()
        .filter(|item| app.startup_kind_filter.matches(item.kind) && matches_query(item, &q))
        .collect();

    let chips: Vec<View> = [
        (StartupKindFilter::All, "All Startup"),
        (StartupKindFilter::RunAndFolders, "Run & Folders"),
        (StartupKindFilter::ScheduledTasks, "Scheduled Tasks"),
        (StartupKindFilter::BrowserHelpers, "Browser Helpers (BHO)"),
    ]
    .into_iter()
    .map(|(kf, lbl)| {
        chip_button(
            lbl,
            app.startup_kind_filter == kf,
            context.message(Message::StartupKindFilterChanged(kf)),
        )
    })
    .collect();

    render_entries_page(
        app,
        context,
        "Startup Manager",
        &base,
        &filtered,
        &app.startup_search,
        "Search Run keys, Startup folders, Scheduled Tasks, BHOs, or linked apps...",
        context.callback(|s: Rc<str>| Message::StartupSearchChanged(s.to_string())),
        chips,
        "Enumerating Run/RunOnce, Startup folders, Scheduled Tasks & BHOs...",
        "No startup entries match the active filter.",
    )
}

pub fn build_services_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let q = app.service_search.trim().to_ascii_lowercase();
    let base: Vec<&StartupEntryItem> = app
        .startups
        .iter()
        .filter(|item| item.kind == StartupKind::WindowsService)
        .collect();
    let filtered: Vec<&StartupEntryItem> = base
        .iter()
        .copied()
        .filter(|item| app.service_filter.matches(item) && matches_query(item, &q))
        .collect();

    let chips: Vec<View> = [
        (ServiceFilter::All, "All Services"),
        (ServiceFilter::Running, "Running"),
        (ServiceFilter::Stopped, "Stopped"),
        (ServiceFilter::Disabled, "Disabled"),
    ]
    .into_iter()
    .map(|(sf, lbl)| {
        chip_button(
            lbl,
            app.service_filter == sf,
            context.message(Message::ServiceFilterChanged(sf)),
        )
    })
    .collect();

    render_entries_page(
        app,
        context,
        "Windows Services",
        &base,
        &filtered,
        &app.service_search,
        "Search Windows service names, executables, or linked apps...",
        context.callback(|s: Rc<str>| Message::ServiceSearchChanged(s.to_string())),
        chips,
        "Enumerating Windows Services (SCM)...",
        "No Windows services match the active filter.",
    )
}

fn matches_query(item: &StartupEntryItem, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    item.program_name.to_ascii_lowercase().contains(q)
        || item.command.to_ascii_lowercase().contains(q)
        || item.location_display.to_ascii_lowercase().contains(q)
        || item
            .service_name
            .as_deref()
            .is_some_and(|s| s.to_ascii_lowercase().contains(q))
        || item
            .parent_app_name
            .as_deref()
            .is_some_and(|p| p.to_ascii_lowercase().contains(q))
}

fn chip_button(label: &str, active: bool, on_click: Callback<()>) -> View {
    let bg = if active {
        Color::argb(85, 31, 111, 235)
    } else {
        Color::argb(28, 255, 255, 255)
    };
    Border::new()
        .background(bg)
        .corner_radius(CornerRadius::uniform(6.0))
        .content(Button::new().content(label).on_click(on_click))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn render_entries_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
    title: &str,
    base: &[&StartupEntryItem],
    filtered: &[&StartupEntryItem],
    search_value: &str,
    search_placeholder: &str,
    on_search: Callback<Rc<str>>,
    filter_chips: Vec<View>,
    loading_msg: &str,
    empty_msg: &str,
) -> View {
    let enabled_count = base.iter().filter(|s| !s.disabled).count();
    let disabled_count = base.iter().filter(|s| s.disabled).count();
    let linked_count = base.iter().filter(|s| s.parent_app_id.is_some()).count();

    let header = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(12.0)
        .children((
            StackPanel::new().grid_column(0).spacing(2.0).children((
                TextBlock::new()
                    .text(title)
                    .font_size(20.0)
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .text(format!(
                        "{} shown / {} total  •  {} enabled  •  {} disabled  •  {} linked to installed apps",
                        filtered.len(),
                        base.len(),
                        enabled_count,
                        disabled_count,
                        linked_count
                    ))
                    .font_size(12.0)
                    .foreground(Color::argb(190, 210, 210, 210)),
            )),
            StackPanel::new()
                .grid_column(1)
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    ProgressRing::new()
                        .width(18.0)
                        .height(18.0)
                        .is_active(app.startups_scanning),
                    Button::new()
                        .content(if app.startups_scanning {
                            "Scanning..."
                        } else {
                            "Refresh"
                        })
                        .is_enabled(!app.startups_scanning)
                        .on_click(context.message(Message::RefreshStartups)),
                )),
        ));

    let filter_bar = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(10.0)
        .children((
            TextBox::new()
                .grid_column(0)
                .placeholder_text(search_placeholder)
                .text(search_value)
                .on_text_changed(on_search),
            StackPanel::new()
                .grid_column(1)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .children(filter_chips),
        ));

    let rows_content: View = if app.startups_scanning && base.is_empty() {
        Border::new()
            .padding(Thickness::xy(16.0, 24.0))
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(10.0)
                    .children((
                        ProgressRing::new().width(20.0).height(20.0).is_active(true),
                        TextBlock::new()
                            .text(loading_msg)
                            .vertical_alignment(VerticalAlignment::Center),
                    )),
            )
            .into()
    } else if filtered.is_empty() {
        Border::new()
            .padding(Thickness::xy(16.0, 20.0))
            .content(
                TextBlock::new()
                    .text(empty_msg)
                    .foreground(Color::argb(180, 200, 200, 200)),
            )
            .into()
    } else {
        let row_views: Vec<View> = filtered
            .iter()
            .copied()
            .take(350)
            .map(|entry| {
                let is_selected = app.startup_selected_id.as_deref() == Some(entry.id.as_str());
                let row_bg = if is_selected {
                    Color::argb(45, 31, 111, 235)
                } else if entry.disabled {
                    Color::argb(14, 148, 163, 184)
                } else if entry.is_protected {
                    Color::argb(24, 234, 179, 8)
                } else {
                    Color::argb(22, 255, 255, 255)
                };

                let mut pills: Vec<View> = vec![
                    Border::new()
                        .padding(Thickness::xy(7.0, 2.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(55, 31, 111, 235))
                        .content(TextBlock::new().text(entry.kind.label()).font_size(11.0))
                        .into(),
                ];

                if entry.all_users {
                    pills.push(
                        Border::new()
                            .padding(Thickness::xy(6.0, 2.0))
                            .corner_radius(CornerRadius::uniform(4.0))
                            .background(Color::argb(45, 139, 92, 246))
                            .content(TextBlock::new().text("All Users").font_size(11.0))
                            .into(),
                    );
                }
                if entry.disabled {
                    pills.push(
                        Border::new()
                            .padding(Thickness::xy(6.0, 2.0))
                            .corner_radius(CornerRadius::uniform(4.0))
                            .background(Color::argb(65, 148, 163, 184))
                            .content(TextBlock::new().text("Disabled").font_size(11.0))
                            .into(),
                    );
                }
                if entry.kind == StartupKind::WindowsService {
                    let (svc_bg, svc_txt) = if entry.service_running {
                        (Color::argb(70, 46, 160, 67), "Running")
                    } else {
                        (Color::argb(45, 148, 163, 184), "Stopped")
                    };
                    pills.push(
                        Border::new()
                            .padding(Thickness::xy(6.0, 2.0))
                            .corner_radius(CornerRadius::uniform(4.0))
                            .background(svc_bg)
                            .content(TextBlock::new().text(svc_txt).font_size(11.0))
                            .into(),
                    );
                }
                if entry.is_protected {
                    pills.push(
                        Border::new()
                            .padding(Thickness::xy(6.0, 2.0))
                            .corner_radius(CornerRadius::uniform(4.0))
                            .background(Color::argb(70, 234, 179, 8))
                            .content(TextBlock::new().text("Protected").font_size(11.0))
                            .into(),
                    );
                }
                if let Some(parent_name) = entry.parent_app_name.as_deref() {
                    pills.push(
                        Border::new()
                            .padding(Thickness::xy(6.0, 2.0))
                            .corner_radius(CornerRadius::uniform(4.0))
                            .background(Color::argb(65, 46, 160, 67))
                            .content(
                                TextBlock::new()
                                    .text(format!("App: {parent_name}"))
                                    .font_size(11.0),
                            )
                            .into(),
                    );
                }

                let mut buttons: Vec<View> = Vec::new();
                if entry.kind != StartupKind::BrowserHelper {
                    buttons.push(
                        Button::new()
                            .content(if entry.disabled { "Enable" } else { "Disable" })
                            .on_click(context.message(Message::ToggleStartupEnabled(entry.id.clone())))
                            .into(),
                    );
                }
                if entry.kind == StartupKind::WindowsService {
                    if let Some(svc_name) = entry.service_name.as_ref() {
                        buttons.push(
                            Button::new()
                                .content(if entry.service_running { "Stop" } else { "Start" })
                                .on_click(context.message(Message::ToggleServiceRunning {
                                    service_name: svc_name.clone(),
                                    start: !entry.service_running,
                                }))
                                .into(),
                        );
                    }
                }
                buttons.push(
                    Button::new()
                        .content("Locate")
                        .on_click(context.message(Message::OpenStartupLoc(entry.id.clone())))
                        .into(),
                );
                if !entry.is_protected {
                    buttons.push(
                        Button::new()
                            .content("Delete")
                            .on_click(context.message(Message::DeleteStartupEntry(entry.id.clone())))
                            .into(),
                    );
                }

                let title_row = StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children(
                        std::iter::once(
                            TextBlock::new()
                                .text(&entry.program_name)
                                .font_size(14.0)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .vertical_alignment(VerticalAlignment::Center)
                                .into(),
                        )
                        .chain(pills)
                        .collect::<Vec<View>>(),
                    );

                let subtitle = if entry.command.is_empty() {
                    entry.location_display.clone()
                } else {
                    format!("{}  •  {}", entry.location_display, entry.command)
                };

                Border::new()
                    .padding(Thickness::xy(10.0, 8.0))
                    .corner_radius(CornerRadius::uniform(6.0))
                    .background(row_bg)
                    .content(
                        Grid::new()
                            .columns([GridLength::STAR, GridLength::Auto])
                            .column_spacing(10.0)
                            .children((
                                StackPanel::new()
                                    .grid_column(0)
                                    .spacing(4.0)
                                    .children((
                                        title_row,
                                        TextBlock::new()
                                            .text(subtitle)
                                            .font_size(12.0)
                                            .foreground(Color::argb(185, 205, 205, 205))
                                            .text_wrapping(TextWrapping::Wrap),
                                    )),
                                StackPanel::new()
                                    .grid_column(1)
                                    .orientation(Orientation::Horizontal)
                                    .spacing(6.0)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .children(buttons),
                            )),
                    )
                    .into()
            })
            .collect();

        ScrollViewer::new()
            .content(StackPanel::new().spacing(6.0).children(row_views))
            .into()
    };

    Border::new()
        .margin(Thickness::new(14.0, 8.0, 14.0, 12.0))
        .padding(Thickness::xy(16.0, 14.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::uniform(8.0))
        .content(
            Grid::new()
                .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
                .row_spacing(10.0)
                .children((
                    Border::new().grid_row(0).content(header),
                    Border::new().grid_row(1).content(filter_bar),
                    Border::new().grid_row(2).content(rows_content),
                )),
        )
        .into()
}
