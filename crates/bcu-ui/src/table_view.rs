//! 21-column sortable virtualized table with icons, row tinting, checkboxes,
//! interactive squarified Treemap, and Color Legend.

use crate::menus::{build_row_context_menu, build_table_context_menu};
use crate::state::{BulkUninstallerApp, Message, TableRowEntry, TreemapCache};
use crate::wheel_hook::TABLE_HOVERED;
use bcu_core::{
    compute_squarified_layout, format_kb, tr_key, AppEntry, RowCategoryColor, SortColumn,
    TreemapInput, TreemapRect, UninstallerType,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use windows_reactor::*;

pub fn build_table_and_treemap(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let sender = context.sender();

    // Column definitions: optional checkbox + icon + all 21 BCU columns
    let mut header_cols: Vec<GridLength> = Vec::with_capacity(23);
    let mut header_cells: Vec<View> = Vec::with_capacity(23);
    let mut col_idx = 0i32;

    if app.use_checkboxes {
        header_cols.push(GridLength::Pixel(34.0));
        header_cells.push(
            TextBlock::new()
                .grid_column(col_idx)
                .text("")
                .into(),
        );
        col_idx += 1;
    }

    // Program icon column
    header_cols.push(GridLength::Pixel(28.0));
    header_cells.push(TextBlock::new().grid_column(col_idx).text("").into());
    col_idx += 1;

    let mut total_table_w = if app.use_checkboxes { 34.0 } else { 0.0 } + 28.0 + 24.0;
    for &col in SortColumn::ALL {
        let w = col.width();
        total_table_w += w + 10.0;
        header_cols.push(GridLength::Pixel(w));
        let label_txt = col.header_i18n(lang);
        let header_content: View = if app.sort_col == col {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(5.0)
                .children((
                    TextBlock::new()
                        .text(label_txt)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .text_trimming(TextTrimming::CharacterEllipsis)
                        .vertical_alignment(VerticalAlignment::Center),
                    FontIcon::new()
                        .glyph(if app.sort_asc {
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
                .text(label_txt)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .vertical_alignment(VerticalAlignment::Center)
                .into()
        };
        header_cells.push(
            Button::new()
                .grid_column(col_idx)
                .style(ButtonStyle::Subtle)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Left)
                .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                .content(header_content)
                .on_click(context.message(Message::SortBy(col)))
                .into(),
        );
        col_idx += 1;
    }

    let table_header = Border::new()
        .width(total_table_w)
        .padding(Thickness::new(10.0, 4.0, 10.0, 4.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(6.0, 6.0, 0.0, 0.0))
        .content(Grid::new().columns(header_cols.clone()).column_spacing(10.0).children(header_cells));

    let apps_snapshot = Rc::clone(&app.filtered_apps_snapshot);
    let table_rows = Rc::clone(&app.table_rows_snapshot);
    let selected_ids = Rc::new(app.selected_ids.clone());
    let icon_cache = Rc::clone(&app.icon_cache);
    let use_checkboxes = app.use_checkboxes;
    let advanced_mode = app.advanced_mode;
    let colorblind = app.colorblind;
    let is_dark = app.is_dark_theme();
    let highlight_special = app.highlight_special;
    let test_invalid = app.test_invalid;
    let test_certificates = app.test_certificates;

    let virtual_rows = VirtualSource::new(
        app.list_revision,
        table_rows.len(),
        {
            let rows = Rc::clone(&table_rows);
            let snap = Rc::clone(&apps_snapshot);
            move |idx| match &rows[idx] {
                TableRowEntry::GroupHeader { key, .. } => Key::from(format!("grp:{key}")),
                TableRowEntry::App(app_idx) => Key::from(snap[*app_idx].id.as_str()),
            }
        },
        {
            let rows = Rc::clone(&table_rows);
            let snap = Rc::clone(&apps_snapshot);
            let selected_ids = Rc::clone(&selected_ids);
            let icon_cache = Rc::clone(&icon_cache);
            let header_cols = header_cols.clone();
            let sender = sender.clone();

            move |idx| match &rows[idx] {
                TableRowEntry::GroupHeader {
                    key,
                    title,
                    count,
                    collapsed,
                } => {
                    let hdr_bg = if is_dark {
                        Color::argb(26, 255, 255, 255)
                    } else {
                        Color::argb(22, 15, 23, 42)
                    };
                    let hdr_fg = if is_dark {
                        Color::argb(245, 147, 197, 253)
                    } else {
                        Color::argb(245, 29, 78, 216)
                    };
                    let count_fg = if is_dark {
                        Color::argb(175, 147, 197, 253)
                    } else {
                        Color::argb(175, 29, 78, 216)
                    };
                    let line_bg = if is_dark {
                        Color::argb(85, 147, 197, 253)
                    } else {
                        Color::argb(85, 29, 78, 216)
                    };
                    let chevron = if *collapsed { "\u{E76C}" } else { "\u{E70D}" };
                    let key_dbl = key.clone();
                    let s_grp = sender.clone();

                    Border::new()
                        .width(total_table_w)
                        .height(32.0)
                        .padding(Thickness::new(10.0, 2.0, 14.0, 2.0))
                        .background(hdr_bg)
                        .border_brush(ThemeBrush::CardStroke)
                        .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                        .on_double_tapped(move || {
                            let _ = s_grp.send(Message::ToggleGroupCollapsed(key_dbl.clone()));
                        })
                        .content(
                            Grid::new()
                                .columns([
                                    GridLength::Auto,
                                    GridLength::Auto,
                                    GridLength::Auto,
                                    GridLength::STAR,
                                ])
                                .column_spacing(8.0)
                                .children((
                                    FontIcon::new()
                                        .grid_column(0)
                                        .glyph(chevron)
                                        .font_size(10.0)
                                        .foreground(hdr_fg)
                                        .vertical_alignment(VerticalAlignment::Center),
                                    TextBlock::new()
                                        .grid_column(1)
                                        .text(title.as_str())
                                        .font_size(12.5)
                                        .font_weight(FontWeight::BOLD)
                                        .foreground(hdr_fg)
                                        .vertical_alignment(VerticalAlignment::Center),
                                    TextBlock::new()
                                        .grid_column(2)
                                        .text(format!("({count})"))
                                        .font_size(11.5)
                                        .foreground(count_fg)
                                        .vertical_alignment(VerticalAlignment::Center),
                                    Border::new()
                                        .grid_column(3)
                                        .height(1.0)
                                        .vertical_alignment(VerticalAlignment::Center)
                                        .background(line_bg),
                                )),
                        )
                }
                TableRowEntry::App(app_idx) => {
                    let item = &snap[*app_idx];
                let is_selected = selected_ids.contains(&item.id);
                let (bg, accent): (Brush, Brush) = if is_selected {
                    (
                        Color::argb(105, 30, 144, 255).into(),
                        Color::argb(255, 59, 130, 246).into(),
                    )
                } else {
                    let cat = RowCategoryColor::classify(
                        item,
                        highlight_special,
                        test_invalid,
                        test_certificates,
                    );
                    match cat.row_fill_and_accent(is_dark, colorblind) {
                        Some(((ba, br, bg_c, bb), (aa, ar, ag, ab))) => (
                            Color::argb(ba, br, bg_c, bb).into(),
                            Color::argb(aa, ar, ag, ab).into(),
                        ),
                        None => (
                            ThemeBrush::CardBackground.into(),
                            Color::argb(0, 0, 0, 0).into(),
                        ),
                    }
                };

                let mut row_cells: Vec<View> = Vec::with_capacity(23);
                let mut c_idx = 0i32;

                if use_checkboxes {
                    let id_cb = item.id.clone();
                    let s_cb = sender.clone();
                    row_cells.push(
                        CheckBox::new()
                            .grid_column(c_idx)
                            .is_checked(is_selected)
                            .min_width(24.0)
                            .on_click(move || {
                                let _ = s_cb.send(Message::SelectApp {
                                    id: id_cb.clone(),
                                    toggle: true,
                                });
                            })
                            .into(),
                    );
                    c_idx += 1;
                }

                // Program icon (`EncodedImage` BMP, StoreApp installer-bag fallback, or Fluent glyph)
                let icon_view: View = if let Some(encoded) = icon_cache.get(&item.id) {
                    Image::new()
                        .grid_column(c_idx)
                        .width(18.0)
                        .height(18.0)
                        .stretch(Stretch::Uniform)
                        .source_data(encoded.clone())
                        .into()
                } else if item.uninstaller_kind == UninstallerType::StoreApp {
                    Image::new()
                        .grid_column(c_idx)
                        .width(18.0)
                        .height(18.0)
                        .stretch(Stretch::Uniform)
                        .source_data(EncodedImage::from_static(include_bytes!(
                            "../assets/default_store_icon.png"
                        )))
                        .into()
                } else {
                    FontIcon::new()
                        .grid_column(c_idx)
                        .glyph("\u{E71D}")
                        .font_size(14.0)
                        .into()
                };
                row_cells.push(icon_view);
                c_idx += 1;

                for &col in SortColumn::ALL {
                    let text = col.cell_text_i18n(item, lang);
                    let align = if col == SortColumn::Size {
                        TextAlignment::Right
                    } else {
                        TextAlignment::Left
                    };
                    row_cells.push(
                        TextBlock::new()
                            .grid_column(c_idx)
                            .text(text)
                            .text_alignment(align)
                            .vertical_alignment(VerticalAlignment::Center)
                            .text_trimming(TextTrimming::CharacterEllipsis)
                            .into(),
                    );
                    c_idx += 1;
                }

                let id_click = item.id.clone();
                let id_dbl = item.id.clone();
                let s_click = sender.clone();
                let s_dbl = sender.clone();
                let was_selected = is_selected;

                Border::new()
                    .width(total_table_w)
                    .height(32.0)
                    .margin(Thickness::new(0.0, 0.0, 0.0, 1.0))
                    .padding(Thickness::new(8.0, 4.0, 10.0, 4.0))
                    .background(bg)
                    .border_brush(accent)
                    .border_thickness(Thickness::new(4.0, 0.0, 0.0, 0.0))
                    .on_pointer_pressed(move |ev: PointerEventInfo| {
                        if ev.is_left_button_pressed {
                            let _ = s_click.send(Message::SelectApp {
                                id: id_click.clone(),
                                toggle: ev.modifiers.contains(InputModifiers::CONTROL),
                            });
                        } else if ev.is_right_button_pressed && !was_selected {
                            let _ = s_click.send(Message::SelectApp {
                                id: id_click.clone(),
                                toggle: false,
                            });
                        }
                    })
                    .on_double_tapped(move || {
                        let _ = s_dbl.send(Message::RowDoubleTapped(id_dbl.clone()));
                    })
                    .content(
                        Grid::new()
                            .columns(header_cols.clone())
                            .column_spacing(10.0)
                            .children(row_cells),
                    )
                }
            }
        },
    );

    let list_card = Border::new()
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(6.0, 6.0, 6.0, 6.0))
        .on_pointer_entered(|_| TABLE_HOVERED.store(true, Ordering::Relaxed))
        .on_pointer_exited(|_| TABLE_HOVERED.store(false, Ordering::Relaxed))
        .content(
            Grid::new()
                .rows([GridLength::Auto, GridLength::STAR])
                .children((
                    ScrollView::new()
                        .grid_row(0)
                        .element_ref(&app.table_hdr_h_scroll_ref)
                        .content_orientation(ScrollingContentOrientation::Horizontal)
                        .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
                        .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
                        .content(table_header),
                    ScrollView::new()
                        .grid_row(1)
                        .element_ref(&app.table_scroll_ref)
                        .content_orientation(ScrollingContentOrientation::Both)
                        .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Visible)
                        .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Visible)
                        .content(
                            ItemsRepeater::new()
                                .virtual_source(virtual_rows)
                                .menu(build_table_context_menu(
                                    &app.effective_selected_apps(None),
                                    advanced_mode,
                                    lang,
                                    sender,
                                )),
                        ),
                )),
        );

    let mut rows_spec = vec![GridLength::STAR];
    let mut panes: Vec<View> = vec![list_card.grid_row(0).into()];

    if app.show_legend {
        rows_spec.push(GridLength::Auto);
        panes.push(build_color_legend(app, context).grid_row(1).into());
    }

    if app.show_treemap {
        let row_idx = panes.len() as i32;
        rows_spec.push(GridLength::Auto);
        panes.push(
            build_treemap_card(app, &apps_snapshot, context)
                .grid_row(row_idx)
                .into(),
        );
    }

    Grid::new()
        .rows(rows_spec)
        .row_spacing(8.0)
        .children(panes)
        .into()
}

fn build_color_legend(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> Border {
    let lang = app.lang();
    let items = [
        (tr_key(lang, "legend.verified"), RowCategoryColor::VerifiedCert),
        (tr_key(lang, "legend.unverified"), RowCategoryColor::UnverifiedCert),
        (tr_key(lang, "legend.invalid"), RowCategoryColor::InvalidOrMissing),
        (tr_key(lang, "legend.unregistered"), RowCategoryColor::Orphaned),
        (tr_key(lang, "legend.winfeature"), RowCategoryColor::WindowsFeature),
        (tr_key(lang, "legend.store"), RowCategoryColor::StoreApp),
    ];

    let is_dark = app.is_dark_theme();
    let swatches: Vec<View> = items
        .into_iter()
        .map(|(label, cat)| {
            let (a, r, g, b) = cat
                .legend_and_treemap_argb(is_dark, app.colorblind, 245)
                .unwrap_or((220, 128, 128, 128));
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(6.0)
                .children((
                    Border::new()
                        .width(12.0)
                        .height(12.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .corner_radius(CornerRadius::new(3.0, 3.0, 3.0, 3.0))
                        .background(Color::argb(a, r, g, b))
                        .border_brush(ThemeBrush::CardStroke)
                        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0)),
                    TextBlock::new()
                        .text(label)
                        .font_size(12.0)
                        .vertical_alignment(VerticalAlignment::Center),
                ))
                .into()
        })
        .collect();

    Border::new()
        .padding(Thickness::new(12.0, 7.0, 12.0, 7.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(6.0, 6.0, 6.0, 6.0))
        .content(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .children((
                    StackPanel::new()
                        .grid_column(0)
                        .orientation(Orientation::Horizontal)
                        .vertical_alignment(VerticalAlignment::Center)
                        .spacing(16.0)
                        .children(swatches),
                    Button::new()
                        .grid_column(1)
                        .style(ButtonStyle::Subtle)
                        .vertical_alignment(VerticalAlignment::Center)
                        .padding(Thickness::new(8.0, 3.0, 8.0, 3.0))
                        .content(TextBlock::new().text(tr_key(lang, "common.close")).font_size(12.0))
                        .on_click(context.message(Message::ToggleLegend(false))),
                )),
        )
}

fn build_treemap_card(
    app: &BulkUninstallerApp,
    apps_snapshot: &[AppEntry],
    context: &mut ViewContext<BulkUninstallerApp>,
) -> Border {
    let sidebar_w = if app.show_sidebar { 305.0 } else { 0.0 };
    let treemap_w = (app.window_size.width - sidebar_w - 94.0).max(360.0);
    let treemap_h = 120.0;
    let is_dark = app.is_dark_theme();
    let cache_key = (
        app.filter_revision,
        app.treemap_log_scale,
        is_dark,
        app.colorblind,
        treemap_w.round() as i32,
        treemap_h as i32,
    );

    let rects: Vec<TreemapRect> = {
        let mut cache_ref = app.treemap_cache.borrow_mut();
        if let Some(cached) = cache_ref.as_ref().filter(|c| c.key == cache_key) {
            cached.rects.clone()
        } else {
            let mut sized: Vec<&AppEntry> = apps_snapshot
                .iter()
                .filter(|item| item.estimated_size_kb > 0)
                .collect();
            sized.sort_by(|a, b| b.estimated_size_kb.cmp(&a.estimated_size_kb));

            let inputs: Vec<TreemapInput> = sized
                .into_iter()
                .map(|item| TreemapInput {
                    id: item.id.clone(),
                    label: item.display_name.clone(),
                    size_kb: item.estimated_size_kb,
                    uninstaller_kind: item.uninstaller_kind,
                    certificate: item.certificate,
                    is_orphaned: item.is_orphaned,
                    is_valid: item.is_valid,
                })
                .collect();

            let computed =
                compute_squarified_layout(treemap_w, treemap_h, &inputs, app.treemap_log_scale);
            *cache_ref = Some(TreemapCache {
                key: cache_key,
                rects: computed.clone(),
            });
            computed
        }
    };

    let by_id: HashMap<&str, &AppEntry> = apps_snapshot
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();
    let sender = context.sender();

    let blocks: Vec<View> = rects
        .into_iter()
        .filter(|r| r.width >= 5.0 && r.height >= 5.0)
        .map(|r| {
            let is_sel = app.selected_ids.contains(&r.item.id);
            let fill = by_id
                .get(r.item.id.as_str())
                .map(|a| app.treemap_fill(a, is_sel))
                .unwrap_or(Color::argb(240, 118, 152, 198));
            let tip = format!("{} — {}", r.item.label, format_kb(r.item.size_kb));
            let id_click = r.item.id.clone();
            let s_click = sender.clone();

            let inner: View = if r.width >= 56.0 && r.height >= 22.0 {
                TextBlock::new()
                    .text(&r.item.label)
                    .font_size(11.0)
                    .foreground(Color::argb(255, 20, 20, 24))
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .into()
            } else {
                Border::new().into()
            };

            let tile = Border::new()
                .canvas_left(r.x + 1.0)
                .canvas_top(r.y + 1.0)
                .width((r.width - 2.0).max(1.0))
                .height((r.height - 2.0).max(1.0))
                .padding(Thickness::new(4.0, 2.0, 4.0, 2.0))
                .background(fill)
                .border_brush(Color::argb(180, 18, 18, 22))
                .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
                .corner_radius(CornerRadius::new(2.0, 2.0, 2.0, 2.0))
                .content(inner)
                .on_pointer_pressed(move |ev: PointerEventInfo| {
                    if ev.is_left_button_pressed {
                        let _ = s_click.send(Message::SelectFromTreemap {
                            id: id_click.clone(),
                            toggle: ev.modifiers.contains(InputModifiers::CONTROL),
                        });
                    }
                });

            if is_sel {
                if let Some(&full_app) = by_id.get(r.item.id.as_str()) {
                    tile.tooltip(tip).menu(build_row_context_menu(
                        full_app,
                        app.advanced_mode,
                        app.lang(),
                        sender.clone(),
                    ))
                } else {
                    tile.tooltip(tip)
                }
            } else {
                tile.tooltip(tip)
            }
        })
        .collect();

    Border::new()
        .padding(Thickness::new(8.0, 5.0, 8.0, 6.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(8.0, 8.0, 8.0, 8.0))
        .content(
            Grid::new()
                .rows([GridLength::Auto, GridLength::Pixel(treemap_h)])
                .row_spacing(4.0)
                .children((
                    Grid::new()
                        .grid_row(0)
                        .columns([GridLength::STAR, GridLength::Auto])
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(tr_key(app.lang(), "treemap.title"))
                                .font_size(12.5)
                                .font_weight(FontWeight::SEMI_BOLD),
                            CheckBox::new()
                                .grid_column(1)
                                .content(tr_key(app.lang(), "treemap.log_scale"))
                                .is_checked(app.treemap_log_scale)
                                .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                    Message::ToggleLogTreemap(v.unwrap_or(true))
                                })),
                        )),
                    Canvas::new().grid_row(1).children(blocks),
                )),
        )
}
