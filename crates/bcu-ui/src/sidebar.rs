//! Right-side Properties & Filter sidebar (Basic Search/Comparison/Categories + Advanced .bcul Editor).

use crate::state::{BulkUninstallerApp, Message};
use bcu_core::{AppField, ComparisonMethod};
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
        .content(
            ScrollViewer::new().content(
                StackPanel::new()
                    .children_transitions([ThemeTransition::Content, ThemeTransition::Reposition])
                    .children((body,)),
            ),
        )
        .into()
}

fn build_basic_filter_sidebar(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let target_labels: Vec<Rc<str>> = AppField::ALL_TARGETS
        .iter()
        .map(|f| Rc::from(f.label()))
        .collect();
    let target_idx = AppField::ALL_TARGETS
        .iter()
        .position(|&f| f == app.basic_filter.search.target_property)
        .unwrap_or(0);

    let method_labels: Vec<Rc<str>> = ComparisonMethod::ALL
        .iter()
        .map(|m| Rc::from(m.label()))
        .collect();
    let method_idx = ComparisonMethod::ALL
        .iter()
        .position(|&m| m == app.basic_filter.search.comparison_method)
        .unwrap_or(0);

    let search_section = StackPanel::new().spacing(8.0).children((
        TextBlock::new()
            .text("Search & Filter")
            .font_size(15.0)
            .font_weight(FontWeight::SEMI_BOLD),
        TextBox::new()
            .placeholder_text("Filter text / regex...")
            .text(&app.basic_filter.search.filter_text)
            .on_text_changed(
                context.callback(|s: Rc<str>| Message::SearchTextChanged(s.to_string())),
            ),
        TextBlock::new()
            .text("Target property")
            .font_size(12.0),
        ComboBox::new()
            .items_source(target_labels)
            .selected_index(target_idx)
            .on_selection_changed(context.callback(|idx: Option<usize>| {
                Message::TargetFieldChanged(idx.unwrap_or(0))
            })),
        TextBlock::new()
            .text("Comparison method")
            .font_size(12.0),
        ComboBox::new()
            .items_source(method_labels)
            .selected_index(method_idx)
            .on_selection_changed(context.callback(|idx: Option<usize>| {
                Message::ComparisonMethodChanged(idx.unwrap_or(0))
            })),
        CheckBox::new()
            .content("Invert results")
            .is_checked(app.basic_filter.search.invert_results)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleInvertFilter(v.unwrap_or(false))),
            ),
    ));

    let list_opts = StackPanel::new().spacing(4.0).children((
        TextBlock::new()
            .text("List & Highlighting")
            .font_size(14.0)
            .font_weight(FontWeight::SEMI_BOLD),
        CheckBox::new()
            .content("Use checkboxes")
            .is_checked(app.use_checkboxes)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleUseCheckboxes(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content("Test certificates")
            .is_checked(app.test_certificates)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleTestCertificates(v.unwrap_or(true))
                }),
            ),
        CheckBox::new()
            .content("Test invalid entries")
            .is_checked(app.test_invalid)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleTestInvalid(v.unwrap_or(true))),
            ),
        CheckBox::new()
            .content("Highlight special types")
            .is_checked(app.highlight_special)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleHighlightSpecial(v.unwrap_or(true))
                }),
            ),
    ));

    let category_opts = StackPanel::new().spacing(4.0).children((
        TextBlock::new()
            .text("Categories")
            .font_size(14.0)
            .font_weight(FontWeight::SEMI_BOLD),
        CheckBox::new()
            .content("Hide Microsoft items")
            .is_checked(app.basic_filter.hide_microsoft)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleHideMicrosoft(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content("Display unregistered / orphans")
            .is_checked(app.basic_filter.display_orphans)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleDisplayOrphans(v.unwrap_or(true))),
            ),
        CheckBox::new()
            .content("Show system components")
            .is_checked(app.basic_filter.show_system_components)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowSystem(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content("Show protected items")
            .is_checked(app.basic_filter.show_protected)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowProtected(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content("Show tweaks")
            .is_checked(app.basic_filter.show_tweaks)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowTweaks(v.unwrap_or(true))),
            ),
        CheckBox::new()
            .content("Show Windows Updates")
            .is_checked(app.basic_filter.show_updates)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowUpdates(v.unwrap_or(false))),
            ),
        CheckBox::new()
            .content("Show Windows Features")
            .is_checked(app.basic_filter.show_win_features)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleShowWinFeatures(v.unwrap_or(false))
                }),
            ),
        CheckBox::new()
            .content("Show Store Apps")
            .is_checked(app.basic_filter.show_store_apps)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| {
                    Message::ToggleShowStoreApps(v.unwrap_or(true))
                }),
            ),
        CheckBox::new()
            .content("Show WinGet packages")
            .is_checked(app.basic_filter.show_winget)
            .on_is_checked_changed(
                context.callback(|v: Option<bool>| Message::ToggleShowWinGet(v.unwrap_or(true))),
            ),
    ));

    let adv_btn = Button::new()
        .content("Advanced filtering (.bcul)...")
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
    let header = StackPanel::new().spacing(8.0).children((
        TextBlock::new()
            .text("Advanced Filtering (.bcul)")
            .font_size(15.0)
            .font_weight(FontWeight::SEMI_BOLD),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .content("Basic filtering")
                    .on_click(context.message(Message::ExitAdvancedFiltering)),
                Button::new()
                    .content("Open...")
                    .on_click(context.message(Message::OpenBculFile)),
                Button::new()
                    .content("Save...")
                    .on_click(context.message(Message::SaveBculFile)),
            )),
        TextBox::new()
            .placeholder_text("New rule text...")
            .text(&app.quick_bcul_text)
            .on_text_changed(
                context.callback(|s: Rc<str>| Message::NewBculFilterText(s.to_string())),
            ),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Button::new()
                    .content("+ Include")
                    .style(ButtonStyle::Accent)
                    .on_click(context.message(Message::AddQuickBculFilter { exclude: false })),
                Button::new()
                    .content("+ Exclude")
                    .on_click(context.message(Message::AddQuickBculFilter { exclude: true })),
            )),
    ));

    let filter_rows: Vec<View> = app
        .advanced_list
        .filters
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            let badge = if f.exclude { "[Exclude]" } else { "[Include]" };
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
                                .text(format!("{badge} {}", f.name))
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
