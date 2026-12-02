//! Right-side Properties & Filter sidebar (Basic Search/Comparison/Categories + Advanced .bcul Editor).

use crate::state::{BulkUninstallerApp, Message, SettingOp};
use bcu_core::{tr_key, AppField, ComparisonMethod};
use std::rc::Rc;
use windows_reactor::*;

pub fn build_right_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let width = if app.advanced_mode { 450.0 } else { 326.0 };
    let body: View = if app.advanced_mode {
        build_advanced_bcul_sidebar(app, context)
    } else {
        build_basic_filter_sidebar(app, context)
    };

    Border::new()
        .width(width)
        .padding(Thickness::new(0.0, 2.0, 2.0, 2.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(8.0, 8.0, 8.0, 8.0))
        .content(
            ScrollView::new()
                .content_orientation(ScrollingContentOrientation::Vertical)
                .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
                .vertical_scroll_bar_visibility(ScrollingScrollBarVisibility::Auto)
                .content(
                    Border::new()
                        .padding(Thickness::new(12.0, 10.0, 20.0, 12.0))
                        .content(body),
                ),
        )
        .into()
}

fn h_sep(is_dark: bool) -> Border {
    let color = if is_dark {
        Color::argb(65, 255, 255, 255)
    } else {
        Color::argb(55, 0, 0, 0)
    };
    Border::new()
        .height(1.0)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .background(color)
}

fn build_basic_filter_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let is_dark = app.is_dark_theme();

    let target_labels: Vec<Rc<str>> = AppField::ALL_TARGETS
        .iter()
        .map(|f| Rc::from(f.label_i18n(lang)))
        .collect();
    let target_idx = AppField::ALL_TARGETS
        .iter()
        .position(|&f| f == app.basic_filter.search.target_property)
        .unwrap_or(0);

    let method_labels: Vec<Rc<str>> = ComparisonMethod::ALL
        .iter()
        .map(|m| Rc::from(m.label_i18n(lang)))
        .collect();
    let method_idx = ComparisonMethod::ALL
        .iter()
        .position(|&m| m == app.basic_filter.search.comparison_method)
        .unwrap_or(0);

    let search_section = StackPanel::new().spacing(8.0).children((
        TextBlock::new()
            .text(tr_key(lang, "sidebar.search"))
            .font_size(15.0)
            .font_weight(FontWeight::SEMI_BOLD),
        TextBox::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .placeholder_text(tr_key(lang, "sidebar.search_ph"))
            .text(&app.basic_filter.search.filter_text)
            .on_text_changed(
                context.callback(|s: Rc<str>| Message::SearchTextChanged(s.to_string())),
            ),
        TextBlock::new()
            .text(tr_key(lang, "sidebar.target_prop"))
            .font_size(12.0),
        ComboBox::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .items_source(target_labels)
            .selected_index(target_idx)
            .on_selection_changed(context.callback(|idx: Option<usize>| {
                Message::TargetFieldChanged(idx.unwrap_or(0))
            })),
        TextBlock::new()
            .text(tr_key(lang, "sidebar.cmp_method"))
            .font_size(12.0),
        ComboBox::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .items_source(method_labels)
            .selected_index(method_idx)
            .on_selection_changed(context.callback(|idx: Option<usize>| {
                Message::ComparisonMethodChanged(idx.unwrap_or(0))
            })),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.invert_search"))
            .is_checked(app.basic_filter.search.invert_results)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleInvertFilter(v.unwrap_or(false))),
            ),
        Button::new()
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .content(tr_key(lang, "sidebar.adv_filters"))
            .style(ButtonStyle::Accent)
            .on_click(context.message(Message::EnterAdvancedFiltering)),
    ));

    let category_opts = StackPanel::new().spacing(4.0).children((
        TextBlock::new()
            .text(tr_key(lang, "sidebar.filtering"))
            .font_size(14.0)
            .font_weight(FontWeight::SEMI_BOLD),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.hide_ms"))
            .is_checked(app.basic_filter.hide_microsoft)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleHideMicrosoft(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_orphans"))
            .is_checked(app.basic_filter.display_orphans)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleDisplayOrphans(v.unwrap_or(true))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_syscomp"))
            .is_checked(app.basic_filter.show_system_components)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowSystem(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_protected"))
            .is_checked(app.basic_filter.show_protected)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowProtected(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_tweaks"))
            .is_checked(app.basic_filter.show_tweaks)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowTweaks(v.unwrap_or(true))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_updates"))
            .is_checked(app.basic_filter.show_updates)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowUpdates(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_winfeat"))
            .is_checked(app.basic_filter.show_win_features)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleShowWinFeatures(v.unwrap_or(false))
                }),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.show_store"))
            .is_checked(app.basic_filter.show_store_apps)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleShowStoreApps(v.unwrap_or(true))
                }),
            ),
        CheckBox::new()
            .content(tr_key(lang, "settings.det.winget"))
            .is_checked(app.basic_filter.show_winget)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowWinGet(v.unwrap_or(true))),
            ),
    ));

    let list_opts = StackPanel::new().spacing(4.0).children((
        TextBlock::new()
            .text(tr_key(lang, "sidebar.list_settings"))
            .font_size(14.0)
            .font_weight(FontWeight::SEMI_BOLD),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.check_checkboxes"))
            .is_checked(app.use_checkboxes)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleUseCheckboxes(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.check_groups"))
            .is_checked(app.settings.use_groups)
            .on_is_checked_changed(context.callback(|v: Option<bool>| {
                Message::UpdateSetting(SettingOp::UseGroups(v.unwrap_or(true)))
            })),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.check_cert"))
            .is_checked(app.test_certificates)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleTestCertificates(v.unwrap_or(true))
                }),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.check_invalid"))
            .is_checked(app.test_invalid)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleTestInvalid(v.unwrap_or(true))),
            ),
        CheckBox::new()
            .content(tr_key(lang, "sidebar.check_special"))
            .is_checked(app.highlight_special)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleHighlightSpecial(v.unwrap_or(true))
                }),
            ),
    ));

    StackPanel::new()
        .spacing(12.0)
        .children((
            search_section,
            h_sep(is_dark),
            category_opts,
            h_sep(is_dark),
            list_opts,
        ))
        .into()
}

fn adv_card(is_dark: bool, title: &str, inner: Vec<View>) -> Border {
    let mut children = Vec::with_capacity(inner.len() + 1);
    children.push(
        TextBlock::new()
            .text(title)
            .font_size(12.5)
            .font_weight(FontWeight::SEMI_BOLD)
            .into(),
    );
    children.extend(inner);
    Border::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .padding(Thickness::new(10.0, 8.0, 10.0, 10.0))
        .background(if is_dark {
            Color::argb(26, 255, 255, 255)
        } else {
            Color::argb(20, 0, 0, 0)
        })
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .content(StackPanel::new().spacing(6.0).children(children))
}

fn icon_action_btn(
    col: i32,
    glyph: &str,
    label: Option<&str>,
    tooltip_txt: &str,
    height: f64,
    enabled: bool,
    on_click: Callback<()>,
) -> View {
    let content: View = match label {
        Some(lbl) => StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .horizontal_alignment(HorizontalAlignment::Center)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                FontIcon::new()
                    .glyph(glyph)
                    .font_size(12.0)
                    .vertical_alignment(VerticalAlignment::Center),
                TextBlock::new()
                    .text(lbl)
                    .font_size(12.0)
                    .vertical_alignment(VerticalAlignment::Center),
            ))
            .into(),
        None => FontIcon::new()
            .glyph(glyph)
            .font_size(13.0)
            .horizontal_alignment(HorizontalAlignment::Center)
            .vertical_alignment(VerticalAlignment::Center)
            .into(),
    };
    let mut btn = Button::new()
        .height(height)
        .horizontal_alignment(if label.is_some() {
            HorizontalAlignment::Stretch
        } else {
            HorizontalAlignment::Center
        })
        .padding(Thickness::xy(8.0, 0.0))
        .is_enabled(enabled)
        .content(content)
        .on_click(on_click);
    if label.is_none() {
        btn = btn.min_width(height + 2.0);
    }
    Border::new()
        .grid_column(col)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .content(btn.tooltip(tooltip_txt))
        .into()
}

fn build_advanced_bcul_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let is_dark = app.is_dark_theme();
    let sel_f = app
        .adv_selected_filter_idx
        .filter(|&i| i < app.advanced_list.filters.len());
    let sel_c = sel_f.and_then(|fi| {
        app.adv_selected_cond_idx
            .filter(|&ci| ci < app.advanced_list.filters[fi].conditions.len())
    });

    // Top command strip (uniform heights + full-width stretched rows matching Lista del filtro card)
    let top_row1 = Grid::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .columns([
            GridLength::Star(1.25),
            GridLength::Auto,
            GridLength::STAR,
            GridLength::Star(1.15),
        ])
        .column_spacing(4.0)
        .children((
            icon_action_btn(
                0,
                "\u{E71C}",
                Some(tr_key(lang, "bcul.exit_adv")),
                tr_key(lang, "bcul.exit_adv"),
                32.0,
                true,
                context.message(Message::ExitAdvancedFiltering),
            ),
            icon_action_btn(
                1,
                "\u{E710}",
                None,
                tr_key(lang, "bcul.add_sel_filters"),
                32.0,
                true,
                context.message(Message::AddSelectedToBcul { exclude: false }),
            ),
            icon_action_btn(
                2,
                "\u{E838}",
                Some(tr_key(lang, "bcul.open")),
                tr_key(lang, "bcul.open"),
                32.0,
                true,
                context.message(Message::OpenBculFile),
            ),
            icon_action_btn(
                3,
                "\u{E74E}",
                Some(tr_key(lang, "bcul.save")),
                tr_key(lang, "bcul.save"),
                32.0,
                true,
                context.message(Message::SaveBculFile),
            ),
        ));

    let top_row2 = Grid::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .columns([GridLength::STAR, GridLength::STAR])
        .column_spacing(4.0)
        .children((
            icon_action_btn(
                0,
                "\u{E74E}",
                Some(tr_key(lang, "bcul.save_default")),
                tr_key(lang, "bcul.save_default"),
                30.0,
                true,
                context.message(Message::SaveDefaultBcul),
            ),
            icon_action_btn(
                1,
                "\u{E74D}",
                Some(tr_key(lang, "bcul.delete_default")),
                tr_key(lang, "bcul.delete_default"),
                30.0,
                app.adv_default_exists,
                context.message(Message::DeleteDefaultBcul),
            ),
        ));

    // Section 1: Filter list (Lista del filtro — full table-width toolbar)
    let filter_list_toolbar = Grid::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .columns([GridLength::STAR, GridLength::STAR, GridLength::Star(1.55)])
        .column_spacing(4.0)
        .children((
            icon_action_btn(
                0,
                "\u{E710}",
                Some(tr_key(lang, "bcul.add_filter")),
                tr_key(lang, "bcul.add_filter"),
                28.0,
                true,
                context.message(Message::AddEmptyBculFilter),
            ),
            icon_action_btn(
                1,
                "\u{E74D}",
                Some(tr_key(lang, "bcul.remove_filter")),
                tr_key(lang, "bcul.remove_filter"),
                28.0,
                sel_f.is_some(),
                context.callback(move |_: ()| Message::RemoveBculFilter(sel_f.unwrap_or(0))),
            ),
            icon_action_btn(
                2,
                "\u{E838}",
                Some(tr_key(lang, "bcul.add_from_list")),
                tr_key(lang, "bcul.add_from_list"),
                28.0,
                true,
                context.message(Message::AddFromBculFile),
            ),
        ));

    let col_hdrs = Border::new()
        .padding(Thickness::xy(6.0, 4.0))
        .background(if is_dark {
            Color::argb(35, 255, 255, 255)
        } else {
            Color::argb(25, 0, 0, 0)
        })
        .corner_radius(CornerRadius::new(4.0, 4.0, 0.0, 0.0))
        .content(
            Grid::new()
                .columns([
                    GridLength::Pixel(26.0),
                    GridLength::STAR,
                    GridLength::Pixel(68.0),
                    GridLength::Pixel(74.0),
                ])
                .column_spacing(4.0)
                .children((
                    TextBlock::new().grid_column(0).text(""),
                    TextBlock::new()
                        .grid_column(1)
                        .text(tr_key(lang, "bcul.col_name"))
                        .font_size(11.5)
                        .font_weight(FontWeight::SEMI_BOLD),
                    TextBlock::new()
                        .grid_column(2)
                        .text(tr_key(lang, "bcul.col_type"))
                        .font_size(11.5)
                        .font_weight(FontWeight::SEMI_BOLD),
                    TextBlock::new()
                        .grid_column(3)
                        .text(tr_key(lang, "bcul.col_conds"))
                        .font_size(11.5)
                        .font_weight(FontWeight::SEMI_BOLD),
                )),
        );

    let inc_lbl = tr_key(lang, "bcul.include");
    let exc_lbl = tr_key(lang, "bcul.exclude");
    let sender = context.sender();

    let filter_rows: Vec<View> = app
        .advanced_list
        .filters
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            let is_sel = sel_f == Some(idx);
            let s_row = sender.clone();
            let row_bg: Brush = if is_sel {
                Color::argb(95, 59, 130, 246).into()
            } else {
                ThemeBrush::SolidBackground.into()
            };
            Border::new()
                .padding(Thickness::xy(6.0, 3.0))
                .background(row_bg)
                .border_brush(ThemeBrush::CardStroke)
                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                .on_pointer_pressed(move |ev: PointerEventInfo| {
                    if ev.is_left_button_pressed {
                        let _ = s_row.send(Message::SelectBculFilter(idx));
                    }
                })
                .content(
                    Grid::new()
                        .columns([
                            GridLength::Pixel(26.0),
                            GridLength::STAR,
                            GridLength::Pixel(68.0),
                            GridLength::Pixel(74.0),
                        ])
                        .column_spacing(4.0)
                        .children((
                            CheckBox::new()
                                .grid_column(0)
                                .min_width(22.0)
                                .is_checked(f.enabled)
                                .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                                    Message::ToggleBculFilterEnabled(idx, v.unwrap_or(true))
                                })),
                            TextBlock::new()
                                .grid_column(1)
                                .text(&f.name)
                                .font_size(12.0)
                                .vertical_alignment(VerticalAlignment::Center)
                                .text_trimming(TextTrimming::CharacterEllipsis),
                            TextBlock::new()
                                .grid_column(2)
                                .text(if f.exclude { exc_lbl } else { inc_lbl })
                                .font_size(12.0)
                                .vertical_alignment(VerticalAlignment::Center),
                            TextBlock::new()
                                .grid_column(3)
                                .text(f.conditions.len().to_string())
                                .font_size(12.0)
                                .vertical_alignment(VerticalAlignment::Center),
                        )),
                )
                .into()
        })
        .collect();

    let list_table = Border::new()
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(4.0))
        .content(
            StackPanel::new().children((
                col_hdrs,
                ScrollViewer::new()
                    .max_height(155.0)
                    .content(StackPanel::new().children(filter_rows)),
            )),
        );

    let filter_list_card = adv_card(
        is_dark,
        tr_key(lang, "bcul.filter_list"),
        vec![filter_list_toolbar.into(), list_table.into()],
    );

    // Section 2: Filter settings (Ajustes del filtro)
    let type_items: Vec<Rc<str>> = vec![Rc::from(inc_lbl), Rc::from(exc_lbl)];
    let (f_name, f_exclude, f_enabled_edit, f_idx_safe) = if let Some(fi) = sel_f {
        let f = &app.advanced_list.filters[fi];
        (f.name.clone(), f.exclude, true, fi)
    } else {
        (String::new(), false, false, 0)
    };

    let filter_settings_card = adv_card(
        is_dark,
        tr_key(lang, "bcul.filter_settings"),
        vec![
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto, GridLength::Pixel(104.0)])
                .column_spacing(6.0)
                .children((
                    TextBlock::new()
                        .grid_column(0)
                        .text(tr_key(lang, "bcul.name_lbl"))
                        .font_size(12.0)
                        .vertical_alignment(VerticalAlignment::Center),
                    StackPanel::new()
                        .grid_column(1)
                        .keyed_children([keyed(
                            format!("flt_name_{f_idx_safe}_{f_enabled_edit}"),
                            TextBox::new()
                                .is_enabled(f_enabled_edit)
                                .text(&f_name)
                                .on_text_changed(context.callback(move |s: Rc<str>| {
                                    Message::UpdateBculFilterName(f_idx_safe, s.to_string())
                                })),
                        )]),
                    TextBlock::new()
                        .grid_column(2)
                        .text(tr_key(lang, "bcul.type_lbl"))
                        .font_size(12.0)
                        .vertical_alignment(VerticalAlignment::Center),
                    StackPanel::new()
                        .grid_column(3)
                        .keyed_children([keyed(
                            format!("flt_type_{f_idx_safe}_{f_enabled_edit}"),
                            ComboBox::new()
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .is_enabled(f_enabled_edit)
                                .items_source(type_items)
                                .selected_index(usize::from(f_exclude))
                                .on_selection_changed(context.callback(move |idx: Option<usize>| {
                                    Message::UpdateBculFilterExclude(f_idx_safe, idx == Some(1))
                                })),
                        )]),
                ))
                .into(),
        ],
    );

    // Section 3 Left: Filter conditions (Condiciones del filtro — full table-width toolbar)
    let cond_toolbar = Grid::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .columns([GridLength::STAR, GridLength::STAR])
        .column_spacing(4.0)
        .children((
            icon_action_btn(
                0,
                "\u{E710}",
                Some(tr_key(lang, "bcul.add_cond")),
                tr_key(lang, "bcul.add_cond"),
                28.0,
                f_enabled_edit,
                context.message(Message::AddBculCondition(f_idx_safe)),
            ),
            icon_action_btn(
                1,
                "\u{E74D}",
                Some(tr_key(lang, "bcul.remove_cond")),
                tr_key(lang, "bcul.remove_cond"),
                28.0,
                f_enabled_edit && sel_c.is_some(),
                context.callback(move |_: ()| {
                    Message::RemoveBculCondition(f_idx_safe, sel_c.unwrap_or(0))
                }),
            ),
        ));

    let cond_rows: Vec<View> = if let Some(fi) = sel_f {
        app.advanced_list.filters[fi]
            .conditions
            .iter()
            .enumerate()
            .map(|(ci, c)| {
                let is_csel = sel_c == Some(ci);
                let s_c = sender.clone();
                let summary = if c.filter_text.trim().is_empty() {
                    format!("#{} ({})", ci + 1, c.target_property.label_i18n(lang))
                } else {
                    format!(
                        "{}: {}",
                        c.target_property.label_i18n(lang),
                        c.filter_text
                    )
                };
                Border::new()
                    .padding(Thickness::xy(6.0, 4.0))
                    .background(if is_csel {
                        Color::argb(95, 59, 130, 246)
                    } else {
                        Color::argb(0, 0, 0, 0)
                    })
                    .border_brush(ThemeBrush::CardStroke)
                    .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                    .on_pointer_pressed(move |ev: PointerEventInfo| {
                        if ev.is_left_button_pressed {
                            let _ = s_c.send(Message::SelectBculCondition(ci));
                        }
                    })
                    .content(
                        Grid::new()
                            .columns([GridLength::Pixel(24.0), GridLength::STAR])
                            .column_spacing(4.0)
                            .children((
                                CheckBox::new()
                                    .grid_column(0)
                                    .min_width(20.0)
                                    .is_checked(c.enabled)
                                    .on_is_checked_changed(context.callback(
                                        move |v: Option<bool>| {
                                            Message::ToggleBculConditionEnabled(
                                                fi,
                                                ci,
                                                v.unwrap_or(true),
                                            )
                                        },
                                    )),
                                TextBlock::new()
                                    .grid_column(1)
                                    .text(summary)
                                    .font_size(11.5)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .text_trimming(TextTrimming::CharacterEllipsis),
                            )),
                    )
                    .into()
            })
            .collect()
    } else {
        Vec::new()
    };

    let conditions_card = adv_card(
        is_dark,
        tr_key(lang, "bcul.conditions_grp"),
        vec![
            cond_toolbar.into(),
            Border::new()
                .min_height(130.0)
                .border_brush(ThemeBrush::CardStroke)
                .border_thickness(Thickness::uniform(1.0))
                .corner_radius(CornerRadius::uniform(4.0))
                .content(
                    ScrollViewer::new()
                        .max_height(180.0)
                        .content(StackPanel::new().children(cond_rows)),
                )
                .into(),
        ],
    );

    // Section 3 Right: Condition editor (Editor de condición)
    let cond_edit = sel_f.and_then(|fi| sel_c.map(|ci| (fi, ci, &app.advanced_list.filters[fi].conditions[ci])));
    let (c_enabled, c_fi, c_ci, c_text, c_method_idx, c_target_idx, c_invert) =
        if let Some((fi, ci, c)) = cond_edit {
            let mi = ComparisonMethod::ALL
                .iter()
                .position(|&m| m == c.comparison_method)
                .unwrap_or(0);
            let ti = AppField::ALL_TARGETS
                .iter()
                .position(|&t| t == c.target_property)
                .unwrap_or(0);
            (true, fi, ci, c.filter_text.clone(), mi, ti, c.invert_results)
        } else {
            (false, 0, 0, String::new(), 0, 0, false)
        };

    let method_labels: Vec<Rc<str>> = ComparisonMethod::ALL
        .iter()
        .map(|m| Rc::from(m.label_i18n(lang)))
        .collect();
    let target_labels: Vec<Rc<str>> = AppField::ALL_TARGETS
        .iter()
        .map(|f| Rc::from(f.label_i18n(lang)))
        .collect();

    let cond_editor_card = adv_card(
        is_dark,
        tr_key(lang, "bcul.cond_editor"),
        vec![
            TextBlock::new()
                .text(tr_key(lang, "bcul.filter_text"))
                .font_size(11.5)
                .into(),
            StackPanel::new()
                .keyed_children([keyed(
                    format!("cond_txt_{c_fi}_{c_ci}_{c_enabled}"),
                    TextBox::new()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .is_enabled(c_enabled)
                        .text(&c_text)
                        .on_text_changed(context.callback(move |s: Rc<str>| {
                            Message::UpdateBculCondText(c_fi, c_ci, s.to_string())
                        })),
                )])
                .into(),
            TextBlock::new()
                .text(tr_key(lang, "sidebar.cmp_method"))
                .font_size(11.5)
                .into(),
            StackPanel::new()
                .keyed_children([keyed(
                    format!("cond_m_{c_fi}_{c_ci}_{c_enabled}"),
                    ComboBox::new()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .is_enabled(c_enabled)
                        .items_source(method_labels)
                        .selected_index(c_method_idx)
                        .on_selection_changed(context.callback(move |idx: Option<usize>| {
                            Message::UpdateBculCondMethod(c_fi, c_ci, idx.unwrap_or(0))
                        })),
                )])
                .into(),
            TextBlock::new()
                .text(tr_key(lang, "sidebar.target_prop"))
                .font_size(11.5)
                .into(),
            StackPanel::new()
                .keyed_children([keyed(
                    format!("cond_t_{c_fi}_{c_ci}_{c_enabled}"),
                    ComboBox::new()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .is_enabled(c_enabled)
                        .items_source(target_labels)
                        .selected_index(c_target_idx)
                        .on_selection_changed(context.callback(move |idx: Option<usize>| {
                            Message::UpdateBculCondTarget(c_fi, c_ci, idx.unwrap_or(0))
                        })),
                )])
                .into(),
            StackPanel::new()
                .keyed_children([keyed(
                    format!("cond_inv_{c_fi}_{c_ci}_{c_enabled}"),
                    CheckBox::new()
                        .is_enabled(c_enabled)
                        .content(tr_key(lang, "bcul.invert_results"))
                        .is_checked(c_invert)
                        .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                            Message::UpdateBculCondInvert(c_fi, c_ci, v.unwrap_or(false))
                        })),
                )])
                .into(),
        ],
    );

    let bottom_split = Grid::new()
        .columns([GridLength::STAR, GridLength::STAR])
        .column_spacing(8.0)
        .children((
            conditions_card.grid_column(0),
            cond_editor_card.grid_column(1),
        ));

    StackPanel::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .spacing(8.0)
        .children((
            top_row1,
            top_row2,
            filter_list_card,
            filter_settings_card,
            bottom_split,
        ))
        .into()
}
