//! Right-side Properties & Filter sidebar (Basic Search/Comparison/Categories + Advanced .bcul Editor).

use crate::state::{BulkUninstallerApp, Message};
use bcu_core::{tr_key, AppField, ComparisonMethod};
use std::rc::Rc;
use windows_reactor::*;

pub fn build_right_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let body: View = if app.advanced_mode {
        build_advanced_bcul_sidebar(app, context)
    } else {
        build_basic_filter_sidebar(app, context)
    };

    Border::new()
        .width(295.0)
        .padding(Thickness::new(12.0, 12.0, 12.0, 12.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::new(8.0, 8.0, 8.0, 8.0))
        .content(ScrollViewer::new().content(body))
        .into()
}

fn build_basic_filter_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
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
            .placeholder_text(tr_key(lang, "sidebar.search_ph"))
            .text(&app.basic_filter.search.filter_text)
            .on_text_changed(
                context.callback(|s: Rc<str>| Message::SearchTextChanged(s.to_string())),
            ),
        TextBlock::new()
            .text(tr_key(lang, "sidebar.target_prop"))
            .font_size(12.0),
        ComboBox::new()
            .items_source(target_labels)
            .selected_index(target_idx)
            .on_selection_changed(context.callback(|idx: Option<usize>| {
                Message::TargetFieldChanged(idx.unwrap_or(0))
            })),
        TextBlock::new()
            .text(tr_key(lang, "sidebar.cmp_method"))
            .font_size(12.0),
        ComboBox::new()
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

    let adv_btn = Button::new()
        .content(tr_key(lang, "sidebar.adv_filters"))
        .style(ButtonStyle::Accent)
        .on_click(context.message(Message::EnterAdvancedFiltering));

    StackPanel::new()
        .spacing(14.0)
        .children((search_section, list_opts, category_opts, adv_btn))
        .into()
}

fn build_advanced_bcul_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let header = StackPanel::new().spacing(8.0).children((
        TextBlock::new()
            .text(tr_key(lang, "bcul.adv_title"))
            .font_size(15.0)
            .font_weight(FontWeight::SEMI_BOLD),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .content(tr_key(lang, "bcul.exit_adv"))
                    .on_click(context.message(Message::ExitAdvancedFiltering)),
                Button::new()
                    .content(tr_key(lang, "bcul.open"))
                    .on_click(context.message(Message::OpenBculFile)),
                Button::new()
                    .content(tr_key(lang, "bcul.save"))
                    .on_click(context.message(Message::SaveBculFile)),
            )),
        TextBox::new()
            .placeholder_text(tr_key(lang, "bcul.quick_ph"))
            .text(&app.quick_bcul_text)
            .on_text_changed(
                context.callback(|s: Rc<str>| Message::NewBculFilterText(s.to_string())),
            ),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .content(format!("+ {}", tr_key(lang, "bcul.include")))
                    .style(ButtonStyle::Accent)
                    .on_click(context.message(Message::AddQuickBculFilter { exclude: false })),
                Button::new()
                    .content(format!("+ {}", tr_key(lang, "bcul.exclude")))
                    .on_click(context.message(Message::AddQuickBculFilter { exclude: true })),
            )),
    ));

    let inc_lbl = tr_key(lang, "bcul.include");
    let exc_lbl = tr_key(lang, "bcul.exclude");
    let filter_rows: Vec<View> = app
        .advanced_list
        .filters
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            let badge = if f.exclude { exc_lbl } else { inc_lbl };
            Border::new()
                .padding(Thickness::new(8.0, 6.0, 8.0, 6.0))
                .background(ThemeBrush::SolidBackground)
                .border_brush(ThemeBrush::CardStroke)
                .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
                .corner_radius(CornerRadius::new(4.0, 4.0, 4.0, 4.0))
                .content(
                    Grid::new()
                        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                        .column_spacing(6.0)
                        .children((
                            CheckBox::new()
                                .grid_column(0)
                                .is_checked(f.enabled)
                                .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                                    Message::ToggleBculFilterEnabled(idx, v.unwrap_or(true))
                                })),
                            TextBlock::new()
                                .grid_column(1)
                                .text(format!("[{badge}] {}", f.name))
                                .text_trimming(TextTrimming::CharacterEllipsis),
                            Button::new()
                                .grid_column(2)
                                .content("✕")
                                .on_click(context.message(Message::RemoveBculFilter(idx))),
                        )),
                )
                .into()
        })
        .collect();

    StackPanel::new()
        .spacing(12.0)
        .children((header, StackPanel::new().spacing(6.0).children(filter_rows)))
        .into()
}
