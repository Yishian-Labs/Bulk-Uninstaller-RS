//! Virtualized native WinUI 3 pages for:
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
    let (total, enabled_count, disabled_count, linked_count) = count_entries(&app.startups, false);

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
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.startup_entries_snapshot),
        app.startup_snapshot_rev,
        app.startups_scanning || app.scheduled_tasks_scanning,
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
    let (total, enabled_count, disabled_count, linked_count) = count_entries(&app.startups, true);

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
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.service_entries_snapshot),
        app.service_snapshot_rev,
        app.startups_scanning,
        &app.service_search,
        "Search Windows service names, executables, or linked apps...",
        context.callback(|s: Rc<str>| Message::ServiceSearchChanged(s.to_string())),
        chips,
        "Enumerating Windows Services (SCM)...",
        "No Windows services match the active filter.",
    )
}

fn count_entries(all: &[StartupEntryItem], only_services: bool) -> (usize, usize, usize, usize) {
    let mut total = 0usize;
    let mut enabled = 0usize;
    let mut disabled = 0usize;
    let mut linked = 0usize;
    for s in all {
        let is_svc = s.kind == StartupKind::WindowsService;
        if is_svc != only_services {
            continue;
        }
        total += 1;
        if s.disabled {
            disabled += 1;
        } else {
            enabled += 1;
        }
        if s.parent_app_id.is_some() {
            linked += 1;
        }
    }
    (total, enabled, disabled, linked)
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
    total_count: usize,
    enabled_count: usize,
    disabled_count: usize,
    linked_count: usize,
    snapshot: Rc<Vec<StartupEntryItem>>,
    snapshot_rev: u64,
    is_scanning: bool,
    search_value: &str,
    search_placeholder: &str,
    on_search: Callback<Rc<str>>,
    filter_chips: Vec<View>,
    loading_msg: &str,
    empty_msg: &str,
) -> View {
    let shown_count = snapshot.len();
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
                        "{shown_count} shown / {total_count} total  •  {enabled_count} enabled  •  {disabled_count} disabled  •  {linked_count} linked to installed apps"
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
                        .is_active(is_scanning),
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

    let rows_content: View = if is_scanning && total_count == 0 {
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
    } else if shown_count == 0 {
        Border::new()
            .padding(Thickness::xy(16.0, 20.0))
            .content(
                TextBlock::new()
                    .text(empty_msg)
                    .foreground(Color::argb(180, 200, 200, 200)),
            )
            .into()
    } else {
        let sender = context.sender();
        let selected_id = app.startup_selected_id.clone();

        let virtual_rows = VirtualSource::new(
            snapshot_rev,
            shown_count,
            {
                let snap = Rc::clone(&snapshot);
                move |idx| Key::from(snap[idx].id.as_str())
            },
            {
                let snap = Rc::clone(&snapshot);
                move |idx| {
                    let entry = &snap[idx];
                    let is_selected = selected_id.as_deref() == Some(entry.id.as_str());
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
                        let id_tog = entry.id.clone();
                        let s_tog = sender.clone();
                        buttons.push(
                            Button::new()
                                .content(if entry.disabled { "Enable" } else { "Disable" })
                                .on_click(move || {
                                    let _ = s_tog.send(Message::ToggleStartupEnabled(id_tog.clone()));
                                })
                                .into(),
                        );
                    }
                    if entry.kind == StartupKind::WindowsService {
                        if let Some(svc_name) = entry.service_name.as_ref() {
                            let sn = svc_name.clone();
                            let start = !entry.service_running;
                            let s_svc = sender.clone();
                            buttons.push(
                                Button::new()
                                    .content(if entry.service_running { "Stop" } else { "Start" })
                                    .on_click(move || {
                                        let _ = s_svc.send(Message::ToggleServiceRunning {
                                            service_name: sn.clone(),
                                            start,
                                        });
                                    })
                                    .into(),
                            );
                        }
                    }
                    {
                        let id_loc = entry.id.clone();
                        let s_loc = sender.clone();
                        buttons.push(
                            Button::new()
                                .content("Locate")
                                .on_click(move || {
                                    let _ = s_loc.send(Message::OpenStartupLoc(id_loc.clone()));
                                })
                                .into(),
                        );
                    }
                    if !entry.is_protected {
                        let id_del = entry.id.clone();
                        let s_del = sender.clone();
                        buttons.push(
                            Button::new()
                                .content("Delete")
                                .on_click(move || {
                                    let _ = s_del.send(Message::DeleteStartupEntry(id_del.clone()));
                                })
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
                        .height(62.0)
                        .margin(Thickness::new(0.0, 0.0, 0.0, 6.0))
                        .padding(Thickness::xy(10.0, 7.0))
                        .corner_radius(CornerRadius::uniform(6.0))
                        .background(row_bg)
                        .content(
                            Grid::new()
                                .columns([GridLength::STAR, GridLength::Auto])
                                .column_spacing(10.0)
                                .children((
                                    StackPanel::new()
                                        .grid_column(0)
                                        .spacing(3.0)
                                        .children((
                                            title_row,
                                            TextBlock::new()
                                                .text(subtitle)
                                                .font_size(12.0)
                                                .foreground(Color::argb(185, 205, 205, 205))
                                                .text_trimming(TextTrimming::CharacterEllipsis),
                                        )),
                                    StackPanel::new()
                                        .grid_column(1)
                                        .orientation(Orientation::Horizontal)
                                        .spacing(6.0)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .children(buttons),
                                )),
                        )
                }
            },
        );

        ScrollView::new()
            .content_orientation(ScrollingContentOrientation::Vertical)
            .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
            .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Visible)
            .content(ItemsRepeater::new().virtual_source(virtual_rows))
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
