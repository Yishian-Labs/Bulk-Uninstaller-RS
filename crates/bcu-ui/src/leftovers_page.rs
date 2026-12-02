//! Native WinUI 3 Leftover & Junk Cleaner Page (`NavSection::Leftovers`) + shared confidence styling.

use crate::state::{BulkUninstallerApp, Message};
use bcu_core::{format_kb, ConfidenceLevel};
use windows_reactor::*;

pub fn confidence_badge_style(level: ConfidenceLevel) -> (Color, &'static str) {
    match level {
        ConfidenceLevel::VeryGood => (Color::argb(75, 46, 160, 67), "Very Good"),
        ConfidenceLevel::Good => (Color::argb(75, 31, 111, 235), "Good"),
        ConfidenceLevel::Questionable => (Color::argb(75, 234, 179, 8), "Questionable"),
        ConfidenceLevel::Bad => (Color::argb(75, 220, 38, 38), "Bad"),
        ConfidenceLevel::Unknown => (Color::argb(45, 148, 163, 184), "Unknown"),
    }
}

pub fn build_leftovers_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let selected_count = app.junk_nodes.iter().filter(|n| n.selected).count();
    let selected_kb: u64 = app
        .junk_nodes
        .iter()
        .filter(|n| n.selected)
        .map(|n| n.size_kb())
        .sum();
    let app_sel_count = app.effective_selected_apps(None).len();

    let header = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(12.0)
        .children((
            StackPanel::new().grid_column(0).spacing(2.0).children((
                TextBlock::new()
                    .text(if app.junk_title_context.is_empty() {
                        "Leftover & Junk Cleaner"
                    } else {
                        &app.junk_title_context
                    })
                    .font_size(20.0)
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .text(format!(
                        "{} item(s) found  •  {} selected ({} estimated)",
                        app.junk_nodes.len(),
                        selected_count,
                        format_kb(selected_kb)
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
                        .is_active(app.junk_scanning),
                    Button::new()
                        .content("Scan Program Files Orphans")
                        .is_enabled(!app.junk_scanning)
                        .on_click(context.message(Message::ScanOrphanLeftovers)),
                    Button::new()
                        .content(format!("Scan Selected Apps ({app_sel_count})"))
                        .is_enabled(!app.junk_scanning && app_sel_count > 0)
                        .on_click(context.message(Message::ScanAppsJunk { open_modal: false })),
                )),
        ));

    let toolbar = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(10.0)
        .children((
            StackPanel::new()
                .grid_column(0)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .children((
                    Button::new()
                        .content("Good & VeryGood")
                        .on_click(context.message(Message::SelectJunkMinConfidence(
                            ConfidenceLevel::Good,
                        ))),
                    Button::new()
                        .content("VeryGood Only")
                        .on_click(context.message(Message::SelectJunkMinConfidence(
                            ConfidenceLevel::VeryGood,
                        ))),
                    Button::new()
                        .content("All")
                        .on_click(context.message(Message::SelectAllJunk(true))),
                    Button::new()
                        .content("None")
                        .on_click(context.message(Message::SelectAllJunk(false))),
                    CheckBox::new()
                        .content("Move files to Recycle Bin")
                        .is_checked(app.junk_move_to_trash)
                        .on_is_checked_changed(context.callback(|v: Option<bool>| {
                            Message::ToggleJunkMoveToTrash(v.unwrap_or(true))
                        })),
                )),
            StackPanel::new()
                .grid_column(1)
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .children((
                    Button::new()
                        .content("Export .reg Backup...")
                        .is_enabled(!app.junk_nodes.is_empty())
                        .on_click(context.message(Message::ExportJunkBackupFile)),
                    Button::new()
                        .content(format!("Delete Selected ({selected_count})"))
                        .is_enabled(selected_count > 0 && !app.junk_scanning)
                        .on_click(context.message(Message::CleanSelectedJunk)),
                )),
        ));

    let mut body_views: Vec<View> = Vec::new();
    if let Some(report) = app.junk_last_report.as_ref() {
        body_views.push(
            Border::new()
                .padding(Thickness::xy(10.0, 6.0))
                .corner_radius(CornerRadius::uniform(6.0))
                .background(if report.failed_count == 0 {
                    Color::argb(45, 46, 160, 67)
                } else {
                    Color::argb(55, 234, 179, 8)
                })
                .content(
                    TextBlock::new()
                        .text(format!(
                            "Cleanup summary: removed {} item(s) ({}), {} failed{}",
                            report.deleted_count,
                            format_kb(report.freed_kb),
                            report.failed_count,
                            report
                                .backup_reg_path
                                .as_ref()
                                .map(|p| format!("  •  .reg backup saved at {}", p.display()))
                                .unwrap_or_default()
                        ))
                        .text_wrapping(TextWrapping::Wrap),
                )
                .into(),
        );
    }

    let left_list: View = if app.junk_scanning {
        Border::new()
            .padding(Thickness::xy(16.0, 24.0))
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(10.0)
                    .children((
                        ProgressRing::new().width(20.0).height(20.0).is_active(true),
                        TextBlock::new()
                            .text("Running 22 leftover scanners (filesystem, registry, Prefetch, MUICache, COM, firewall)...")
                            .vertical_alignment(VerticalAlignment::Center),
                    )),
            )
            .into()
    } else if app.junk_nodes.is_empty() {
        Border::new()
            .padding(Thickness::xy(16.0, 24.0))
            .content(
                TextBlock::new()
                    .text("No leftover scan loaded yet. Click 'Scan Program Files Orphans' to inspect unregistered folders in Program Files, or select applications on the Applications tab and click 'Scan Selected Apps'.")
                    .foreground(Color::argb(185, 205, 205, 205))
                    .text_wrapping(TextWrapping::Wrap),
            )
            .into()
    } else {
        let nodes_rc = std::rc::Rc::new(app.junk_nodes.clone());
        let detail_idx = app.junk_selected_detail_idx;
        let sender = context.sender();

        let vsrc = VirtualSource::new(
            app.junk_list_revision,
            nodes_rc.len(),
            {
                let snap = std::rc::Rc::clone(&nodes_rc);
                move |idx| Key::from(snap[idx].id.as_str())
            },
            {
                let snap = std::rc::Rc::clone(&nodes_rc);
                move |idx| {
                    let node = &snap[idx];
                    let (conf_bg, conf_lbl) = confidence_badge_style(node.level());
                    let active_inspect = detail_idx == Some(idx);
                    let row_bg = if active_inspect {
                        Color::argb(42, 31, 111, 235)
                    } else {
                        Color::argb(20, 255, 255, 255)
                    };
                    let meta_line = if node.size_kb() > 0 {
                        format!(
                            "{}  •  {}  •  {}  •  {}",
                            node.app_name,
                            node.kind.type_label(),
                            node.category,
                            format_kb(node.size_kb())
                        )
                    } else {
                        format!(
                            "{}  •  {}  •  {}",
                            node.app_name,
                            node.kind.type_label(),
                            node.category
                        )
                    };
                    let target_txt = node.kind.display_target();
                    let s_cb = sender.clone();
                    let s_ins = sender.clone();
                    let s_open = sender.clone();

                    Border::new()
                        .height(56.0)
                        .margin(Thickness::new(0.0, 0.0, 0.0, 5.0))
                        .padding(Thickness::xy(10.0, 6.0))
                        .corner_radius(CornerRadius::uniform(6.0))
                        .background(row_bg)
                        .content(
                            Grid::new()
                                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                                .column_spacing(8.0)
                                .children((
                                    CheckBox::new()
                                        .grid_column(0)
                                        .is_checked(node.selected)
                                        .on_is_checked_changed(move |v: Option<bool>| {
                                            let _ = s_cb.send(Message::ToggleJunkSelected(
                                                idx,
                                                v.unwrap_or(false),
                                            ));
                                        }),
                                    StackPanel::new()
                                        .grid_column(1)
                                        .spacing(3.0)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .children((
                                            StackPanel::new()
                                                .orientation(Orientation::Horizontal)
                                                .spacing(8.0)
                                                .children((
                                                    Border::new()
                                                        .padding(Thickness::xy(7.0, 2.0))
                                                        .corner_radius(CornerRadius::uniform(4.0))
                                                        .background(conf_bg)
                                                        .content(
                                                            TextBlock::new()
                                                                .text(format!(
                                                                    "{conf_lbl} ({:+})",
                                                                    node.raw_score()
                                                                ))
                                                                .font_size(11.0),
                                                        ),
                                                    TextBlock::new()
                                                        .text(meta_line)
                                                        .font_size(12.0)
                                                        .font_weight(FontWeight::SEMI_BOLD)
                                                        .text_trimming(TextTrimming::CharacterEllipsis)
                                                        .vertical_alignment(VerticalAlignment::Center),
                                                )),
                                            TextBlock::new()
                                                .text(&target_txt)
                                                .font_size(12.0)
                                                .foreground(Color::argb(195, 220, 220, 220))
                                                .text_trimming(TextTrimming::CharacterEllipsis)
                                                .tooltip(target_txt),
                                        )),
                                    StackPanel::new()
                                        .grid_column(2)
                                        .orientation(Orientation::Horizontal)
                                        .spacing(6.0)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .children((
                                            Button::new().content("Inspect").on_click(move || {
                                                let _ = s_ins.send(Message::InspectJunkNode(idx));
                                            }),
                                            Button::new().content("Open").on_click(move || {
                                                let _ = s_open.send(Message::OpenJunkLocation(idx));
                                            }),
                                        )),
                                )),
                        )
                }
            },
        );

        ScrollView::new()
            .content_orientation(ScrollingContentOrientation::Vertical)
            .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
            .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Visible)
            .content(ItemsRepeater::new().virtual_source(vsrc))
            .into()
    };

    let inspector_content: View = match app
        .junk_selected_detail_idx
        .and_then(|i| app.junk_nodes.get(i))
    {
        Some(node) => {
            let (cbg, clbl) = confidence_badge_style(node.level());
            let parts: Vec<View> = node
                .confidence
                .parts
                .iter()
                .map(|part| {
                    let delta_bg = if part.points >= 0 {
                        Color::argb(65, 46, 160, 67)
                    } else {
                        Color::argb(65, 220, 38, 38)
                    };
                    Border::new()
                        .padding(Thickness::xy(8.0, 4.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(18, 255, 255, 255))
                        .content(
                            Grid::new()
                                .columns([GridLength::Auto, GridLength::STAR])
                                .column_spacing(8.0)
                                .children((
                                    Border::new()
                                        .grid_column(0)
                                        .padding(Thickness::xy(6.0, 2.0))
                                        .corner_radius(CornerRadius::uniform(4.0))
                                        .background(delta_bg)
                                        .content(
                                            TextBlock::new()
                                                .text(format!("{:+}", part.points))
                                                .font_size(11.0)
                                                .font_weight(FontWeight::SEMI_BOLD),
                                        ),
                                    TextBlock::new()
                                        .grid_column(1)
                                        .text(&part.reason)
                                        .font_size(12.0)
                                        .text_wrapping(TextWrapping::Wrap)
                                        .vertical_alignment(VerticalAlignment::Center),
                                )),
                        )
                        .into()
                })
                .collect();

            StackPanel::new()
                .spacing(8.0)
                .children((
                    TextBlock::new()
                        .text("Confidence Breakdown")
                        .font_size(15.0)
                        .font_weight(FontWeight::SEMI_BOLD),
                    Border::new()
                        .padding(Thickness::xy(8.0, 4.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(cbg)
                        .content(
                            TextBlock::new()
                                .text(format!("{clbl} (Total score {:+})", node.raw_score()))
                                .font_weight(FontWeight::SEMI_BOLD),
                        ),
                    TextBlock::new()
                        .text(format!("Scanner: {}", node.scanner))
                        .font_size(12.0),
                    TextBlock::new()
                        .text(node.kind.display_target())
                        .font_size(12.0)
                        .foreground(Color::argb(185, 210, 210, 210))
                        .text_wrapping(TextWrapping::Wrap),
                    StackPanel::new().spacing(4.0).children(parts),
                ))
                .into()
        }
        None => StackPanel::new()
            .spacing(6.0)
            .children((
                TextBlock::new()
                    .text("Confidence Breakdown")
                    .font_size(15.0)
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .text("Click 'Inspect' on any leftover item to see every confidence heuristic (+4/-2/+20/-10) evaluated by JunkManager.")
                    .font_size(12.0)
                    .foreground(Color::argb(180, 200, 200, 200))
                    .text_wrapping(TextWrapping::Wrap),
            ))
            .into(),
    };

    let split = Grid::new()
        .columns([GridLength::STAR, GridLength::Pixel(310.0)])
        .column_spacing(12.0)
        .children((
            Border::new().grid_column(0).content(left_list),
            Border::new()
                .grid_column(1)
                .padding(Thickness::xy(12.0, 10.0))
                .corner_radius(CornerRadius::uniform(6.0))
                .background(Color::argb(16, 255, 255, 255))
                .content(ScrollViewer::new().content(inspector_content)),
        ));

    let mut rows_spec = vec![GridLength::Auto, GridLength::Auto];
    let mut main_children: Vec<View> = vec![
        Border::new().grid_row(0).content(header).into(),
        Border::new().grid_row(1).content(toolbar).into(),
    ];
    for bv in body_views {
        let r = main_children.len() as i32;
        rows_spec.push(GridLength::Auto);
        main_children.push(
            Border::new()
                .grid_row(r)
                .content(bv)
                .into(),
        );
    }
    let split_row = main_children.len() as i32;
    rows_spec.push(GridLength::STAR);
    main_children.push(Border::new().grid_row(split_row).content(split).into());

    Border::new()
        .margin(Thickness::new(14.0, 8.0, 14.0, 12.0))
        .padding(Thickness::xy(16.0, 14.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::uniform(8.0))
        .content(
            Grid::new()
                .rows(rows_spec)
                .row_spacing(10.0)
                .children(main_children),
        )
        .into()
}
