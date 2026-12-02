//! Virtualized native WinUI 3 pages for:
//! - Startup Manager (`NavSection::Startup` — Run/RunOnce, Startup Folders)
//! - Windows Services (`NavSection::Services` — SCM Services)
//! - Scheduled Tasks (`NavSection::ScheduledTasks` — Windows Task Scheduler)
//! - Browser Extensions (`NavSection::BrowserHelpers` — IE / Shell BHOs)

use crate::menus::key_to_str;
use crate::state::{
    BulkUninstallerApp, Message, ServiceFilter, StartupKindFilter, TaskStateFilter,
    UnifiedManagerScope,
};
use bcu_core::startup::{StartupEntryItem, StartupKind, StartupSortColumn};
use bcu_core::{tr_fmt, tr_key};
use std::rc::Rc;
use windows_reactor::*;

pub fn build_startup_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let (total, enabled_count, disabled_count, linked_count) = count_entries(&app.startups, |s| {
        matches!(
            s.kind,
            StartupKind::RunRegistry | StartupKind::RunOnceRegistry | StartupKind::StartupFolder
        )
    });

    let lang = app.lang();
    let chips: Vec<View> = [
        (StartupKindFilter::All, tr_key(lang, "startup.subtab.run")),
        (StartupKindFilter::RunKeys, tr_key(lang, "startup.kind.run")),
        (StartupKindFilter::Folders, tr_key(lang, "startup.kind.folder")),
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
        tr_key(lang, "nav.startup"),
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.startup_entries_snapshot),
        app.startup_snapshot_rev,
        app.startups_scanning,
        &app.startup_search,
        tr_key(lang, "startup.search.startup"),
        context.callback(|s: Rc<str>| Message::StartupSearchChanged(s.to_string())),
        chips,
        None,
        tr_key(lang, "startup.loading.startup"),
        tr_key(lang, "startup.empty"),
    )
}

pub fn build_services_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let (total, enabled_count, disabled_count, linked_count) =
        count_entries(&app.startups, |s| s.kind == StartupKind::WindowsService);

    let chips: Vec<View> = [
        (ServiceFilter::All, tr_key(lang, "common.all")),
        (ServiceFilter::Running, tr_key(lang, "startup.filter.running")),
        (ServiceFilter::Stopped, tr_key(lang, "startup.filter.stopped")),
        (ServiceFilter::Disabled, tr_key(lang, "startup.filter.disabled")),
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
        tr_key(lang, "nav.services"),
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.service_entries_snapshot),
        app.service_snapshot_rev,
        app.startups_scanning,
        &app.service_search,
        tr_key(lang, "startup.search.services"),
        context.callback(|s: Rc<str>| Message::ServiceSearchChanged(s.to_string())),
        chips,
        None,
        tr_key(lang, "startup.loading.services"),
        tr_key(lang, "startup.empty"),
    )
}

pub fn build_tasks_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let (total, enabled_count, disabled_count, linked_count) =
        count_entries(&app.startups, |s| s.kind == StartupKind::ScheduledTask);

    let chips: Vec<View> = [
        (TaskStateFilter::All, tr_key(lang, "common.all")),
        (TaskStateFilter::Enabled, tr_key(lang, "startup.filter.enabled")),
        (TaskStateFilter::Disabled, tr_key(lang, "startup.filter.disabled")),
    ]
    .into_iter()
    .map(|(tf, lbl)| {
        chip_button(
            lbl,
            app.task_filter == tf,
            context.message(Message::TaskFilterChanged(tf)),
        )
    })
    .collect();

    render_entries_page(
        app,
        context,
        tr_key(lang, "nav.tasks"),
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.task_entries_snapshot),
        app.task_snapshot_rev,
        app.startups_scanning || app.scheduled_tasks_scanning,
        &app.task_search,
        tr_key(lang, "startup.search.tasks"),
        context.callback(|s: Rc<str>| Message::TaskSearchChanged(s.to_string())),
        chips,
        None,
        tr_key(lang, "startup.loading.tasks"),
        tr_key(lang, "startup.empty"),
    )
}

pub fn build_bho_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let (total, enabled_count, disabled_count, linked_count) =
        count_entries(&app.startups, |s| s.kind == StartupKind::BrowserHelper);

    let chips: Vec<View> = [
        (TaskStateFilter::All, tr_key(lang, "common.all")),
        (TaskStateFilter::Enabled, tr_key(lang, "startup.filter.enabled")),
        (TaskStateFilter::Disabled, tr_key(lang, "startup.filter.disabled")),
    ]
    .into_iter()
    .map(|(tf, lbl)| {
        chip_button(
            lbl,
            app.bho_filter == tf,
            context.message(Message::BhoFilterChanged(tf)),
        )
    })
    .collect();

    render_entries_page(
        app,
        context,
        tr_key(lang, "nav.bho"),
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.bho_entries_snapshot),
        app.bho_snapshot_rev,
        app.startups_scanning,
        &app.bho_search,
        tr_key(lang, "startup.search.bho"),
        context.callback(|s: Rc<str>| Message::BhoSearchChanged(s.to_string())),
        chips,
        None,
        tr_key(lang, "startup.loading.bho"),
        tr_key(lang, "startup.empty"),
    )
}

pub fn build_unified_manager_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let scope = app.unified_manager_scope;
    let (total, enabled_count, disabled_count, linked_count) =
        count_entries(&app.startups, |s| scope.matches(s.kind));

    let scope_labels: Vec<Rc<str>> = UnifiedManagerScope::ALL
        .iter()
        .map(|s| Rc::from(s.label_i18n(lang)))
        .collect();
    let scope_idx = UnifiedManagerScope::ALL
        .iter()
        .position(|&s| s == scope)
        .unwrap_or(0);
    let scope_combo: View = ComboBox::new()
        .min_width(210.0)
        .items_source(scope_labels)
        .selected_index(scope_idx)
        .on_selection_changed(context.callback(|idx: Option<usize>| {
            let chosen = idx
                .and_then(|i| UnifiedManagerScope::ALL.get(i).copied())
                .unwrap_or(UnifiedManagerScope::All);
            Message::UnifiedScopeChanged(chosen)
        }))
        .into();

    let chips: Vec<View> = match scope {
        UnifiedManagerScope::All => Vec::new(),
        UnifiedManagerScope::Startup => [
            (StartupKindFilter::All, tr_key(lang, "startup.subtab.run")),
            (StartupKindFilter::RunKeys, tr_key(lang, "startup.kind.run")),
            (StartupKindFilter::Folders, tr_key(lang, "startup.kind.folder")),
        ]
        .into_iter()
        .map(|(kf, lbl)| {
            chip_button(
                lbl,
                app.startup_kind_filter == kf,
                context.message(Message::StartupKindFilterChanged(kf)),
            )
        })
        .collect(),
        UnifiedManagerScope::Services => [
            (ServiceFilter::All, tr_key(lang, "common.all")),
            (ServiceFilter::Running, tr_key(lang, "startup.filter.running")),
            (ServiceFilter::Stopped, tr_key(lang, "startup.filter.stopped")),
            (ServiceFilter::Disabled, tr_key(lang, "startup.filter.disabled")),
        ]
        .into_iter()
        .map(|(sf, lbl)| {
            chip_button(
                lbl,
                app.service_filter == sf,
                context.message(Message::ServiceFilterChanged(sf)),
            )
        })
        .collect(),
        UnifiedManagerScope::Tasks => [
            (TaskStateFilter::All, tr_key(lang, "common.all")),
            (TaskStateFilter::Enabled, tr_key(lang, "startup.filter.enabled")),
            (TaskStateFilter::Disabled, tr_key(lang, "startup.filter.disabled")),
        ]
        .into_iter()
        .map(|(tf, lbl)| {
            chip_button(
                lbl,
                app.task_filter == tf,
                context.message(Message::TaskFilterChanged(tf)),
            )
        })
        .collect(),
        UnifiedManagerScope::BrowserHelpers => [
            (TaskStateFilter::All, tr_key(lang, "common.all")),
            (TaskStateFilter::Enabled, tr_key(lang, "startup.filter.enabled")),
            (TaskStateFilter::Disabled, tr_key(lang, "startup.filter.disabled")),
        ]
        .into_iter()
        .map(|(tf, lbl)| {
            chip_button(
                lbl,
                app.bho_filter == tf,
                context.message(Message::BhoFilterChanged(tf)),
            )
        })
        .collect(),
    };

    render_entries_page(
        app,
        context,
        tr_key(lang, "nav.managers"),
        total,
        enabled_count,
        disabled_count,
        linked_count,
        Rc::clone(&app.unified_entries_snapshot),
        app.unified_snapshot_rev,
        app.startups_scanning || app.scheduled_tasks_scanning,
        &app.unified_manager_search,
        tr_key(lang, "sidebar.search_ph"),
        context.callback(|s: Rc<str>| Message::UnifiedSearchChanged(s.to_string())),
        chips,
        Some(scope_combo),
        tr_key(lang, "startup.scanning_all"),
        tr_key(lang, "startup.empty"),
    )
}

fn count_entries(
    all: &[StartupEntryItem],
    predicate: impl Fn(&StartupEntryItem) -> bool,
) -> (usize, usize, usize, usize) {
    let mut total = 0usize;
    let mut enabled = 0usize;
    let mut disabled = 0usize;
    let mut linked = 0usize;
    for s in all {
        if !predicate(s) {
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

fn build_startup_context_menu(
    entry: &StartupEntryItem,
    lang: &'static str,
    sender: LocalSender<Message>,
) -> Menu {
    let id = entry.id.clone();
    let has_exe = entry.command_file_path.is_some();
    let has_link = entry.shortcut_path.is_some()
        || entry.registry_path.is_some()
        || entry.kind == StartupKind::ScheduledTask;
    let has_cmd = !entry.command.trim().is_empty();
    let can_move_reg = entry.kind == StartupKind::StartupFolder;
    let can_all_users = matches!(
        entry.kind,
        StartupKind::RunRegistry | StartupKind::RunOnceRegistry | StartupKind::StartupFolder
    );

    let items = vec![
        MenuItem::item_with_icon(
            "open_exe",
            tr_key(lang, "startup.ctx.open_exe"),
            Icon::font("\u{E8E5}"),
        )
        .enabled(has_exe),
        MenuItem::item_with_icon(
            "open_link",
            tr_key(lang, "startup.ctx.open_link"),
            Icon::font("\u{E838}"),
        )
        .enabled(has_link),
        MenuItem::item_with_icon(
            "run_cmd",
            tr_key(lang, "startup.ctx.run_cmd"),
            Icon::font("\u{E768}"),
        )
        .enabled(has_cmd),
        MenuItem::separator("sep1"),
        MenuItem::item_with_icon(
            "copy",
            tr_key(lang, "startup.ctx.copy"),
            Icon::font("\u{E8C8}"),
        ),
        MenuItem::item_with_icon(
            "backup",
            tr_key(lang, "startup.ctx.backup"),
            Icon::font("\u{E74E}"),
        ),
        MenuItem::separator("sep2"),
        MenuItem::item_with_icon(
            "move_reg",
            tr_key(lang, "startup.ctx.move_reg"),
            Icon::font("\u{E8DE}"),
        )
        .enabled(can_move_reg),
        MenuItem::item_with_icon(
            "toggle_all_users",
            if entry.all_users {
                format!("✓ {}", tr_key(lang, "startup.ctx.all_users"))
            } else {
                tr_key(lang, "startup.ctx.all_users").to_string()
            },
            Icon::font("\u{E716}"),
        )
        .enabled(can_all_users),
        MenuItem::separator("sep3"),
        MenuItem::item_with_icon(
            "toggle_enabled",
            if !entry.disabled {
                format!("✓ {}", tr_key(lang, "startup.ctx.enabled"))
            } else {
                tr_key(lang, "startup.ctx.enabled").to_string()
            },
            Icon::font("\u{E73E}"),
        ),
        MenuItem::item_with_icon(
            "delete",
            if !entry.is_protected {
                tr_key(lang, "startup.ctx.delete").to_string()
            } else {
                format!(
                    "{} ({})",
                    tr_key(lang, "startup.ctx.delete"),
                    tr_key(lang, "common.protected")
                )
            },
            Icon::font("\u{E74D}"),
        )
        .enabled(!entry.is_protected),
    ];

    Menu::new(items, move |key: Key| {
        if let Some(action) = key_to_str(&key) {
            let _ = sender.send(Message::StartupContextAction {
                id: id.clone(),
                action: action.to_string(),
            });
        }
    })
}

fn sort_header_btn_aligned(
    label: &str,
    col: StartupSortColumn,
    active_col: StartupSortColumn,
    asc: bool,
    align: HorizontalAlignment,
    on_click: Callback<()>,
) -> Button {
    let content: View = if active_col == col {
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(5.0)
            .children((
                TextBlock::new()
                    .text(label)
                    .font_size(12.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .vertical_alignment(VerticalAlignment::Center),
                FontIcon::new()
                    .glyph(if asc { "\u{E70E}" } else { "\u{E70D}" })
                    .font_size(10.0)
                    .vertical_alignment(VerticalAlignment::Center),
            ))
            .into()
    } else {
        TextBlock::new()
            .text(label)
            .font_size(12.0)
            .font_weight(FontWeight::SEMI_BOLD)
            .vertical_alignment(VerticalAlignment::Center)
            .into()
    };
    Button::new()
        .style(ButtonStyle::Subtle)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(align)
        .padding(Thickness::xy(6.0, 4.0))
        .content(content)
        .on_click(on_click)
}

fn sort_header_btn(
    label: &str,
    col: StartupSortColumn,
    active_col: StartupSortColumn,
    asc: bool,
    on_click: Callback<()>,
) -> Button {
    sort_header_btn_aligned(
        label,
        col,
        active_col,
        asc,
        HorizontalAlignment::Left,
        on_click,
    )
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
    scope_selector: Option<View>,
    loading_msg: &str,
    empty_msg: &str,
) -> View {
    let lang = app.lang();
    let shown_count = snapshot.len();
    let mut header_right: Vec<View> = Vec::new();
    header_right.push(
        ToggleSwitch::new()
            .off_content(tr_key(lang, "startup.show_protected"))
            .on_content(tr_key(lang, "startup.show_protected"))
            .is_on(app.show_protected_startups)
            .on_toggled(context.callback(Message::ToggleShowProtectedStartups))
            .into(),
    );
    if is_scanning {
        header_right.push(
            ProgressRing::new()
                .width(18.0)
                .height(18.0)
                .is_active(true)
                .into(),
        );
    }
    header_right.push(
        Button::new()
            .content(if app.startups_scanning {
                tr_key(lang, "common.scanning")
            } else {
                tr_key(lang, "startup.btn.refresh")
            })
            .is_enabled(!app.startups_scanning)
            .on_click(context.message(Message::RefreshStartups))
            .into(),
    );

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
                    .text(tr_fmt(
                        lang,
                        "startup.stats",
                        &[
                            &shown_count.to_string(),
                            &total_count.to_string(),
                            &enabled_count.to_string(),
                            &disabled_count.to_string(),
                            &linked_count.to_string(),
                        ],
                    ))
                    .font_size(12.0)
                    .foreground(Color::argb(190, 210, 210, 210)),
            )),
            StackPanel::new()
                .grid_column(1)
                .orientation(Orientation::Horizontal)
                .horizontal_alignment(HorizontalAlignment::Right)
                .spacing(12.0)
                .vertical_alignment(VerticalAlignment::Center)
                .children(header_right),
        ));

    let mut filter_right: Vec<View> = filter_chips;
    if let Some(sel) = scope_selector {
        filter_right.push(sel);
    }
    let filter_bar: View = if filter_right.is_empty() {
        TextBox::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .placeholder_text(search_placeholder)
            .text(search_value)
            .on_text_changed(on_search)
            .into()
    } else {
        Grid::new()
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
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .vertical_alignment(VerticalAlignment::Center)
                    .spacing(6.0)
                    .children(filter_right),
            ))
            .into()
    };

    let sort_header = Border::new()
        .padding(Thickness::xy(10.0, 2.0))
        .background(Color::argb(26, 255, 255, 255))
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(6.0, 6.0, 0.0, 0.0))
        .content(
            Grid::new()
                .columns([
                    GridLength::Star(2.2),
                    GridLength::Pixel(110.0),
                    GridLength::Star(1.3),
                    GridLength::Star(1.5),
                    GridLength::Pixel(160.0),
                ])
                .column_spacing(8.0)
                .children((
                    sort_header_btn(
                        tr_key(lang, "startup.col.name"),
                        StartupSortColumn::Name,
                        app.startup_sort_col,
                        app.startup_sort_asc,
                        context.message(Message::SortStartupBy(StartupSortColumn::Name)),
                    )
                    .grid_column(0),
                    sort_header_btn_aligned(
                        tr_key(lang, "startup.ctx.enabled"),
                        StartupSortColumn::Enabled,
                        app.startup_sort_col,
                        app.startup_sort_asc,
                        HorizontalAlignment::Center,
                        context.message(Message::SortStartupBy(StartupSortColumn::Enabled)),
                    )
                    .grid_column(1),
                    sort_header_btn(
                        tr_key(lang, "startup.col.publisher"),
                        StartupSortColumn::Publisher,
                        app.startup_sort_col,
                        app.startup_sort_asc,
                        context.message(Message::SortStartupBy(StartupSortColumn::Publisher)),
                    )
                    .grid_column(2),
                    sort_header_btn(
                        tr_key(lang, "startup.col.command"),
                        StartupSortColumn::Location,
                        app.startup_sort_col,
                        app.startup_sort_asc,
                        context.message(Message::SortStartupBy(StartupSortColumn::Location)),
                    )
                    .grid_column(3),
                    TextBlock::new()
                        .grid_column(4)
                        .text(tr_key(lang, "startup.col.status"))
                        .font_size(12.0)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .vertical_alignment(VerticalAlignment::Center),
                )),
        );

    let rows_content: View = if is_scanning && total_count == 0 {
        Grid::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch)
            .children((StackPanel::new()
                .orientation(Orientation::Horizontal)
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(12.0)
                .children((
                    ProgressRing::new().width(24.0).height(24.0).is_active(true),
                    TextBlock::new()
                        .text(loading_msg)
                        .font_size(14.0)
                        .vertical_alignment(VerticalAlignment::Center),
                )),))
            .into()
    } else if shown_count == 0 {
        Grid::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch)
            .children((TextBlock::new()
                .text(empty_msg)
                .font_size(13.5)
                .foreground(Color::argb(185, 210, 210, 210))
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center),))
            .into()
    } else {
        let sender = context.sender();
        let selected_id = app.startup_selected_id.clone();

        let lang_hash = lang
            .bytes()
            .fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));

        let virtual_rows = VirtualSource::new(
            snapshot_rev ^ (lang_hash << 48),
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
                        Color::argb(55, 31, 111, 235)
                    } else if entry.disabled {
                        Color::argb(14, 148, 163, 184)
                    } else if entry.is_protected {
                        Color::argb(26, 234, 179, 8)
                    } else {
                        Color::argb(22, 255, 255, 255)
                    };

                    let mut pills: Vec<View> = Vec::new();
                    if entry.all_users {
                        pills.push(
                            Border::new()
                                .padding(Thickness::xy(5.0, 1.0))
                                .corner_radius(CornerRadius::uniform(4.0))
                                .background(Color::argb(45, 139, 92, 246))
                                .content(
                                    TextBlock::new()
                                        .text(tr_key(lang, "startup.ctx.all_users"))
                                        .font_size(10.5),
                                )
                                .into(),
                        );
                    }
                    if entry.kind == StartupKind::WindowsService {
                        let (svc_bg, svc_txt) = if entry.service_running {
                            (Color::argb(70, 46, 160, 67), tr_key(lang, "startup.status.running"))
                        } else {
                            (Color::argb(45, 148, 163, 184), tr_key(lang, "startup.status.stopped"))
                        };
                        pills.push(
                            Border::new()
                                .padding(Thickness::xy(5.0, 1.0))
                                .corner_radius(CornerRadius::uniform(4.0))
                                .background(svc_bg)
                                .content(TextBlock::new().text(svc_txt).font_size(10.5))
                                .into(),
                        );
                    }
                    if entry.is_protected {
                        pills.push(
                            Border::new()
                                .padding(Thickness::xy(5.0, 1.0))
                                .corner_radius(CornerRadius::uniform(4.0))
                                .background(Color::argb(70, 234, 179, 8))
                                .content(
                                    TextBlock::new()
                                        .text(tr_key(lang, "common.protected"))
                                        .font_size(10.5),
                                )
                                .into(),
                        );
                    }
                    if let Some(parent_name) = entry.parent_app_name.as_deref() {
                        pills.push(
                            Border::new()
                                .padding(Thickness::xy(5.0, 1.0))
                                .corner_radius(CornerRadius::uniform(4.0))
                                .background(Color::argb(65, 46, 160, 67))
                                .content(
                                    TextBlock::new()
                                        .text(parent_name)
                                        .font_size(10.5),
                                )
                                .into(),
                        );
                    }

                    let mut buttons: Vec<View> = Vec::new();
                    {
                        let id_tog = entry.id.clone();
                        let s_tog = sender.clone();
                        let tip_tog = tr_key(
                            lang,
                            if entry.disabled {
                                "startup.ctx.enable"
                            } else {
                                "startup.ctx.disable"
                            },
                        );
                        buttons.push(
                            Button::new()
                                .width(32.0)
                                .height(30.0)
                                .padding(Thickness::uniform(4.0))
                                .content(
                                    FontIcon::new()
                                        .glyph(if entry.disabled { "\u{E73E}" } else { "\u{E7E8}" })
                                        .font_size(13.0),
                                )
                                .on_click(move || {
                                    let _ = s_tog.send(Message::ToggleStartupEnabled(id_tog.clone()));
                                })
                                .tooltip(tip_tog),
                        );
                    }
                    if entry.kind == StartupKind::WindowsService {
                        if let Some(svc_name) = entry.service_name.as_ref() {
                            let sn = svc_name.clone();
                            let start = !entry.service_running;
                            let s_svc = sender.clone();
                            let tip_svc = tr_key(
                                lang,
                                if entry.service_running {
                                    "startup.btn.stop"
                                } else {
                                    "startup.btn.start"
                                },
                            );
                            buttons.push(
                                Button::new()
                                    .width(32.0)
                                    .height(30.0)
                                    .padding(Thickness::uniform(4.0))
                                    .content(
                                        FontIcon::new()
                                            .glyph(if entry.service_running {
                                                "\u{E71A}"
                                            } else {
                                                "\u{E768}"
                                            })
                                            .font_size(12.5),
                                    )
                                    .on_click(move || {
                                        let _ = s_svc.send(Message::ToggleServiceRunning {
                                            service_name: sn.clone(),
                                            start,
                                        });
                                    })
                                    .tooltip(tip_svc),
                            );
                        }
                    }
                    {
                        let id_loc = entry.id.clone();
                        let s_loc = sender.clone();
                        buttons.push(
                            Button::new()
                                .width(32.0)
                                .height(30.0)
                                .padding(Thickness::uniform(4.0))
                                .content(FontIcon::new().glyph("\u{E838}").font_size(13.0))
                                .on_click(move || {
                                    let _ = s_loc.send(Message::OpenStartupLoc(id_loc.clone()));
                                })
                                .tooltip(tr_key(lang, "common.open")),
                        );
                    }
                    if !entry.is_protected {
                        let id_del = entry.id.clone();
                        let s_del = sender.clone();
                        buttons.push(
                            Button::new()
                                .width(32.0)
                                .height(30.0)
                                .padding(Thickness::uniform(4.0))
                                .content(FontIcon::new().glyph("\u{E74D}").font_size(13.0))
                                .on_click(move || {
                                    let _ = s_del.send(Message::DeleteStartupEntry(id_del.clone()));
                                })
                                .tooltip(tr_key(lang, "startup.ctx.delete")),
                        );
                    }

                    let status_pill = Border::new()
                        .padding(Thickness::xy(8.0, 2.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center)
                        .background(if entry.disabled {
                            Color::argb(55, 148, 163, 184)
                        } else {
                            Color::argb(65, 46, 160, 67)
                        })
                        .content(
                            TextBlock::new()
                                .text(tr_key(
                                    lang,
                                    if entry.disabled {
                                        "common.disabled"
                                    } else {
                                        "common.enabled"
                                    },
                                ))
                                .font_size(11.5)
                                .vertical_alignment(VerticalAlignment::Center),
                        );

                    let publisher_txt = if entry.publisher.trim().is_empty() {
                        "—"
                    } else {
                        entry.publisher.as_str()
                    };

                    let subtitle = if entry.command.is_empty() {
                        entry.location_display.clone()
                    } else {
                        format!("{}  •  {}", entry.location_display, entry.command)
                    };

                    let id_sel = entry.id.clone();
                    let s_sel = sender.clone();
                    let row_menu = build_startup_context_menu(entry, lang, sender.clone());

                    Border::new()
                        .height(58.0)
                        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
                        .padding(Thickness::xy(10.0, 6.0))
                        .corner_radius(CornerRadius::uniform(5.0))
                        .background(row_bg)
                        .on_pointer_pressed(move |ev: PointerEventInfo| {
                            if ev.is_left_button_pressed || ev.is_right_button_pressed {
                                let _ = s_sel.send(Message::SelectStartup(id_sel.clone()));
                            }
                        })
                        .content(
                            Grid::new()
                                .vertical_alignment(VerticalAlignment::Stretch)
                                .columns([
                                    GridLength::Star(2.2),
                                    GridLength::Pixel(110.0),
                                    GridLength::Star(1.3),
                                    GridLength::Star(1.5),
                                    GridLength::Pixel(160.0),
                                ])
                                .column_spacing(8.0)
                                .children((
                                    StackPanel::new()
                                        .grid_column(0)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .spacing(2.0)
                                        .children((
                                            TextBlock::new()
                                                .text(&entry.program_name)
                                                .font_size(13.5)
                                                .font_weight(FontWeight::SEMI_BOLD)
                                                .text_trimming(TextTrimming::CharacterEllipsis),
                                            StackPanel::new()
                                                .orientation(Orientation::Horizontal)
                                                .spacing(5.0)
                                                .children(pills),
                                        )),
                                    Border::new()
                                        .grid_column(1)
                                        .horizontal_alignment(HorizontalAlignment::Center)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .content(status_pill),
                                    TextBlock::new()
                                        .grid_column(2)
                                        .text(publisher_txt)
                                        .font_size(12.5)
                                        .foreground(Color::argb(215, 225, 225, 230))
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .text_trimming(TextTrimming::CharacterEllipsis),
                                    TextBlock::new()
                                        .grid_column(3)
                                        .text(subtitle)
                                        .font_size(12.0)
                                        .foreground(Color::argb(185, 200, 205, 212))
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .text_trimming(TextTrimming::CharacterEllipsis),
                                    StackPanel::new()
                                        .grid_column(4)
                                        .orientation(Orientation::Horizontal)
                                        .horizontal_alignment(HorizontalAlignment::Right)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .spacing(5.0)
                                        .children(buttons),
                                )),
                        )
                        .menu(row_menu)
                }
            },
        );

        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((
                Border::new().grid_row(0).content(sort_header),
                ScrollView::new()
                    .grid_row(1)
                    .content_orientation(ScrollingContentOrientation::Vertical)
                    .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
                    .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Visible)
                    .content(ItemsRepeater::new().virtual_source(virtual_rows)),
            ))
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
