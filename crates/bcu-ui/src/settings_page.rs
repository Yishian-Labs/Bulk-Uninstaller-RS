//! Full 7-Tab BCUninstaller Settings View:
//! 0 General · 1 Interface · 2 Uninstallation · 3 Detection · 4 External tools · 5 Folders · 6 Miscellaneous

use crate::state::{BulkUninstallerApp, Message, SettingOp};
use bcu_core::uninstaller::RestorePointsMode;
use bcu_core::{
    tr_key, DoubleClickAction, ThemePreference, YesNoAsk, BCU_LANGUAGES,
};
use std::rc::Rc;
use windows_reactor::*;

fn card(is_dark: bool, children: Vec<View>) -> View {
    let (bg, border) = if is_dark {
        (Color::argb(24, 255, 255, 255), Color::argb(38, 255, 255, 255))
    } else {
        (Color::argb(190, 255, 255, 255), Color::argb(34, 0, 0, 0))
    };
    Border::new()
        .padding(Thickness::xy(16.0, 12.0))
        .corner_radius(CornerRadius::uniform(8.0))
        .background(bg)
        .border_brush(border)
        .border_thickness(Thickness::uniform(1.0))
        .content(StackPanel::new().spacing(8.0).children(children))
        .into()
}

fn section_heading(title: &str) -> View {
    TextBlock::new()
        .text(title)
        .font_size(14.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .into()
}

fn chk<F>(label: &str, checked: bool, op: F, ctx: &mut ViewContext<BulkUninstallerApp>) -> View
where
    F: Fn(bool) -> SettingOp + Clone + 'static,
{
    CheckBox::new()
        .content(label)
        .is_checked(checked)
        .on_is_checked_changed(ctx.callback(move |v: Option<bool>| {
            Message::UpdateSetting(op(v.unwrap_or(false)))
        }))
        .into()
}

fn chk_msg<F>(label: &str, checked: bool, mk: F, ctx: &mut ViewContext<BulkUninstallerApp>) -> View
where
    F: Fn(bool) -> Message + Clone + 'static,
{
    CheckBox::new()
        .content(label)
        .is_checked(checked)
        .on_is_checked_changed(ctx.callback(move |v: Option<bool>| mk(v.unwrap_or(false))))
        .into()
}

fn yes_no_ask_combo<F>(
    label: &str,
    current: YesNoAsk,
    lang: &str,
    op: F,
    ctx: &mut ViewContext<BulkUninstallerApp>,
) -> View
where
    F: Fn(YesNoAsk) -> SettingOp + Clone + 'static,
{
    let items: Vec<Rc<str>> = YesNoAsk::ALL
        .iter()
        .map(|m| Rc::from(m.label_i18n(lang)))
        .collect();
    let sel_idx = YesNoAsk::ALL.iter().position(|&m| m == current).unwrap_or(0);
    Grid::new()
        .columns([GridLength::STAR, GridLength::Pixel(220.0)])
        .column_spacing(12.0)
        .children((
            TextBlock::new()
                .grid_column(0)
                .text(label)
                .vertical_alignment(VerticalAlignment::Center),
            ComboBox::new()
                .grid_column(1)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .items_source(items)
                .selected_index(sel_idx)
                .on_selection_changed(ctx.callback(move |idx: Option<usize>| {
                    let chosen = idx
                        .and_then(|i| YesNoAsk::ALL.get(i).copied())
                        .unwrap_or(YesNoAsk::Ask);
                    Message::UpdateSetting(op(chosen))
                })),
        ))
        .into()
}

pub fn build_settings_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    let is_dark = app.is_dark_theme();
    let s = &app.settings;

    let tabs = [
        tr_key(lang, "settings.tab.general"),
        tr_key(lang, "settings.tab.interface"),
        tr_key(lang, "settings.tab.uninstallation"),
        tr_key(lang, "settings.tab.detection"),
        tr_key(lang, "settings.tab.external"),
        tr_key(lang, "settings.tab.folders"),
        tr_key(lang, "settings.tab.misc"),
    ];

    let tab_buttons: Vec<KeyedView> = tabs
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let active = app.settings_tab == i;
            let btn = Button::new()
                .content(*label)
                .style(if active {
                    ButtonStyle::Accent
                } else {
                    ButtonStyle::Default
                })
                .padding(Thickness::xy(12.0, 6.0))
                .on_click(context.message(Message::SettingsTabChanged(i)));
            keyed(format!("settings_tab_{i}_{active}"), btn)
        })
        .collect();

    let tabs_strip = ScrollViewer::new()
        .grid_row(1)
        .horizontal_scroll_bar_visibility(ScrollBarVisibility::Auto)
        .vertical_scroll_bar_visibility(ScrollBarVisibility::Disabled)
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .keyed_children(tab_buttons),
        );

    let header = Grid::new()
        .rows([GridLength::Auto, GridLength::Auto])
        .row_spacing(8.0)
        .children((
            Grid::new()
                .grid_row(0)
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(12.0)
                .children((
                    TextBlock::new()
                        .grid_column(0)
                        .text(tr_key(lang, "settings.title"))
                        .font_size(20.0)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .vertical_alignment(VerticalAlignment::Center)
                        .text_trimming(TextTrimming::CharacterEllipsis),
                    StackPanel::new()
                        .grid_column(1)
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            Button::new()
                                .content(tr_key(lang, "settings.misc.open_wizard"))
                                .on_click(context.message(Message::OpenFirstStartWizard)),
                            Button::new()
                                .content(tr_key(lang, "settings.misc.reset"))
                                .on_click(context.message(Message::UpdateSetting(SettingOp::ResetDefaults))),
                        )),
                )),
            tabs_strip,
        ));

    let body: View = match app.settings_tab {
        // ── Tab 0: General (PropertiesSidebar list view + filtering + app general behavior)
        0 => {
            let view_opts: Vec<View> = vec![
                section_heading(tr_key(lang, "sidebar.list_settings")),
                chk_msg(tr_key(lang, "sidebar.check_checkboxes"), app.use_checkboxes, Message::ToggleUseCheckboxes, context),
                chk(tr_key(lang, "sidebar.check_groups"), s.use_groups, SettingOp::UseGroups, context),
                chk_msg(tr_key(lang, "sidebar.check_cert"), app.test_certificates, Message::ToggleTestCertificates, context),
                chk_msg(tr_key(lang, "sidebar.check_invalid"), app.test_invalid, Message::ToggleTestInvalid, context),
                chk_msg(tr_key(lang, "sidebar.check_special"), app.highlight_special, Message::ToggleHighlightSpecial, context),
                chk_msg(tr_key(lang, "sidebar.show_legend"), app.show_legend, Message::ToggleLegend, context),
            ];
            let filter_opts: Vec<View> = vec![
                section_heading(tr_key(lang, "sidebar.filtering")),
                chk_msg(tr_key(lang, "sidebar.show_orphans"), app.basic_filter.display_orphans, Message::ToggleDisplayOrphans, context),
                chk_msg(tr_key(lang, "sidebar.hide_ms"), app.basic_filter.hide_microsoft, Message::ToggleHideMicrosoft, context),
                chk_msg(tr_key(lang, "sidebar.show_syscomp"), app.basic_filter.show_system_components, Message::ToggleShowSystem, context),
                chk_msg(tr_key(lang, "sidebar.show_protected"), app.basic_filter.show_protected, Message::ToggleShowProtected, context),
                chk_msg(tr_key(lang, "sidebar.show_updates"), app.basic_filter.show_updates, Message::ToggleShowUpdates, context),
                chk_msg(tr_key(lang, "sidebar.show_winfeat"), app.basic_filter.show_win_features, Message::ToggleShowWinFeatures, context),
                chk_msg(tr_key(lang, "sidebar.show_store"), app.basic_filter.show_store_apps, Message::ToggleShowStoreApps, context),
                chk(tr_key(lang, "sidebar.show_tweaks"), s.show_tweaks, SettingOp::ShowTweaks, context),
                chk_msg(tr_key(lang, "settings.gen.show_protected_startups"), app.show_protected_startups, Message::ToggleShowProtectedStartups, context),
                chk(tr_key(lang, "settings.gen.confirm_uninstall"), s.confirm_before_uninstall, SettingOp::ConfirmUninstall, context),
                chk(tr_key(lang, "settings.gen.single_instance"), s.single_instance, SettingOp::SingleInstance, context),
            ];
            StackPanel::new()
                .spacing(10.0)
                .children((card(is_dark, view_opts), card(is_dark, filter_opts)))
                .into()
        }

        // ── Tab 1: Interface (Matches BCU SettingsWindow -> tabPageInterface!)
        1 => {
            let lang_items: Vec<Rc<str>> = BCU_LANGUAGES
                .iter()
                .map(|(code, name)| {
                    if code.is_empty() {
                        Rc::from(tr_key(lang, "common.system_default"))
                    } else {
                        Rc::from(*name)
                    }
                })
                .collect();
            let lang_idx = BCU_LANGUAGES
                .iter()
                .position(|(code, _)| code.eq_ignore_ascii_case(&s.language_code))
                .unwrap_or(0);

            let theme_items: Vec<Rc<str>> = ThemePreference::ALL
                .iter()
                .map(|t| Rc::from(t.label_i18n(lang)))
                .collect();
            let theme_idx = ThemePreference::ALL
                .iter()
                .position(|&t| t == s.theme)
                .unwrap_or(0);

            let grp_lang = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.grp.lang")),
                    Grid::new()
                        .columns([GridLength::Pixel(200.0), GridLength::STAR])
                        .column_spacing(12.0)
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(tr_key(lang, "settings.lang_label"))
                                .vertical_alignment(VerticalAlignment::Center),
                            ComboBox::new()
                                .grid_column(1)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .items_source(lang_items)
                                .selected_index(lang_idx)
                                .on_selection_changed(context.callback(|idx: Option<usize>| {
                                    let code = idx
                                        .and_then(|i| BCU_LANGUAGES.get(i))
                                        .map(|(c, _)| *c)
                                        .unwrap_or("");
                                    Message::UpdateSetting(SettingOp::SetLanguageCode(
                                        code.to_string(),
                                    ))
                                })),
                        ))
                        .into(),
                    Grid::new()
                        .columns([GridLength::Pixel(200.0), GridLength::STAR])
                        .column_spacing(12.0)
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(tr_key(lang, "settings.theme_label"))
                                .vertical_alignment(VerticalAlignment::Center),
                            ComboBox::new()
                                .grid_column(1)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .items_source(theme_items)
                                .selected_index(theme_idx)
                                .on_selection_changed(context.callback(|idx: Option<usize>| {
                                    let chosen = idx
                                        .and_then(|i| ThemePreference::ALL.get(i).copied())
                                        .unwrap_or(ThemePreference::System);
                                    Message::UpdateSetting(SettingOp::SetTheme(chosen))
                                })),
                        ))
                        .into(),
                    TextBlock::new()
                        .text(tr_key(lang, "settings.lang_note"))
                        .font_size(11.0)
                        .foreground(Color::argb(170, 175, 175, 175))
                        .text_wrapping(TextWrapping::Wrap)
                        .into(),
                ],
            );

            let rp_yn = match s.restore_points_mode {
                RestorePointsMode::Ask => YesNoAsk::Ask,
                RestorePointsMode::Always => YesNoAsk::Yes,
                RestorePointsMode::Never => YesNoAsk::No,
            };

            let bmode = s.backup_leftovers_mode;
            let radio_btn = |label: &str, mode: YesNoAsk| -> KeyedView {
                let active = bmode == mode;
                let txt = if active {
                    format!("● {label}")
                } else {
                    format!("○ {label}")
                };
                let btn = Button::new()
                    .content(txt)
                    .style(if active {
                        ButtonStyle::Accent
                    } else {
                        ButtonStyle::Default
                    })
                    .on_click(context.message(Message::UpdateSetting(
                        SettingOp::BackupLeftoversMode(mode),
                    )));
                keyed(format!("bmode_{mode:?}_{active}"), btn)
            };

            let backup_sub = Border::new()
                .margin(Thickness::new(0.0, 6.0, 0.0, 0.0))
                .padding(Thickness::xy(12.0, 10.0))
                .corner_radius(CornerRadius::uniform(6.0))
                .border_brush(ThemeBrush::CardStroke)
                .border_thickness(Thickness::uniform(1.0))
                .content(
                    StackPanel::new().spacing(8.0).children((
                        TextBlock::new()
                            .text(tr_key(lang, "settings.grp.backup"))
                            .font_size(12.0)
                            .font_weight(FontWeight::SEMI_BOLD),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .keyed_children([
                                radio_btn(tr_key(lang, "settings.backup.ask"), YesNoAsk::Ask),
                                radio_btn(tr_key(lang, "settings.backup.never"), YesNoAsk::No),
                                radio_btn(tr_key(lang, "settings.backup.auto"), YesNoAsk::Yes),
                            ]),
                        Grid::new()
                            .columns([GridLength::STAR, GridLength::Auto])
                            .column_spacing(8.0)
                            .children((
                                TextBox::new()
                                    .grid_column(0)
                                    .is_read_only(true)
                                    .text(s.effective_backup_dir().to_string_lossy().as_ref()),
                                Button::new()
                                    .grid_column(1)
                                    .content(tr_key(lang, "common.browse"))
                                    .on_click(context.message(Message::UpdateSetting(
                                        SettingOp::BrowseBackupDir,
                                    ))),
                            )),
                    )),
                );

            let grp_messages = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.grp.messages")),
                    yes_no_ask_combo(
                        tr_key(lang, "settings.msg.restore"),
                        rp_yn,
                        lang,
                        |m| {
                            SettingOp::RestoreMode(match m {
                                YesNoAsk::Ask => RestorePointsMode::Ask,
                                YesNoAsk::Yes => RestorePointsMode::Always,
                                YesNoAsk::No => RestorePointsMode::Never,
                            })
                        },
                        context,
                    ),
                    yes_no_ask_combo(
                        tr_key(lang, "settings.msg.junk"),
                        s.remove_junk_mode,
                        lang,
                        SettingOp::RemoveJunkMode,
                        context,
                    ),
                    chk(tr_key(lang, "settings.msg.bad_junk"), s.show_all_bad_junk, SettingOp::ShowAllBadJunk, context),
                    chk(tr_key(lang, "settings.msg.loud"), s.ask_remove_loud_items, SettingOp::AskRemoveLoudItems, context),
                    chk(tr_key(lang, "settings.msg.never_feedback"), s.feedback_nag_never_show, SettingOp::FeedbackNagNeverShow, context),
                    backup_sub.into(),
                ],
            );

            let dbl_items: Vec<Rc<str>> = DoubleClickAction::ALL
                .iter()
                .map(|a| Rc::from(a.label_i18n(lang)))
                .collect();
            let dbl_idx = DoubleClickAction::ALL
                .iter()
                .position(|&a| a == s.double_click_action)
                .unwrap_or(0);

            let grp_misc = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.grp.misc")),
                    Grid::new()
                        .columns([GridLength::Pixel(250.0), GridLength::STAR])
                        .column_spacing(12.0)
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(tr_key(lang, "settings.double_click"))
                                .vertical_alignment(VerticalAlignment::Center),
                            ComboBox::new()
                                .grid_column(1)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .items_source(dbl_items)
                                .selected_index(dbl_idx)
                                .on_selection_changed(context.callback(|idx: Option<usize>| {
                                    let chosen = idx
                                        .and_then(|i| DoubleClickAction::ALL.get(i).copied())
                                        .unwrap_or(DoubleClickAction::OpenProperties);
                                    Message::UpdateSetting(SettingOp::DoubleClick(chosen))
                                })),
                        ))
                        .into(),
                    chk(
                        tr_key(lang, "settings.iface.separate_managers"),
                        s.separate_manager_tabs,
                        SettingOp::SeparateManagerTabs,
                        context,
                    ),
                    chk_msg(tr_key(lang, "settings.colorblind"), app.colorblind, |v| {
                        let _ = v;
                        Message::RunMenuAction("toggle_colorblind".to_string())
                    }, context),
                    chk(tr_key(lang, "settings.dpiaware"), s.dpi_aware, SettingOp::DpiAware, context),
                ],
            );

            StackPanel::new()
                .spacing(10.0)
                .children((grp_lang, grp_messages, grp_misc))
                .into()
        }

        // ── Tab 2: Uninstallation (UninstallationSettings.cs parity)
        2 => {
            let quiet_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.uninst.grp_quiet")),
                    chk(tr_key(lang, "settings.uninst.daemon"), s.discovery.quiet_automatization, SettingOp::QuietAutomatization, context),
                    chk(tr_key(lang, "settings.uninst.auto_kill_gen"), s.discovery.quiet_automatization_kill_stuck, SettingOp::QuietKillStuck, context),
                    chk(tr_key(lang, "settings.uninst.retry_quiet"), s.quiet_retry_failed_once, SettingOp::QuietRetryFailedOnce, context),
                    chk(tr_key(lang, "settings.uninst.auto_kill_quiet"), s.quiet_auto_kill_stuck, SettingOp::QuietAutoKillStuck, context),
                    chk(tr_key(lang, "settings.uninst.prefer_quiet"), s.prefer_quiet, SettingOp::PreferQuietDefault, context),
                ],
            );

            let general_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.uninst.grp_general")),
                    chk(tr_key(lang, "settings.uninst.smart_sort"), s.intelligent_uninstaller_sorting, SettingOp::IntelligentUninstallerSorting, context),
                    chk(tr_key(lang, "settings.uninst.manual_no_col"), s.disable_manual_collision_protection, SettingOp::DisableManualCollisionProtection, context),
                    chk(tr_key(lang, "settings.uninst.prevent_sleep"), s.prevent_shutdown, SettingOp::PreventShutdown, context),
                    chk(tr_key(lang, "settings.uninst.simulate"), s.simulate_uninstall, SettingOp::SimulateUninstall, context),
                ],
            );

            let conc_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.uninst.grp_conc")),
                    chk(tr_key(lang, "settings.uninst.conc_enable"), s.uninstall_concurrency, SettingOp::UninstallConcurrency, context),
                    chk(tr_key(lang, "settings.uninst.one_loud"), s.one_loud_limit, SettingOp::OneLoudLimit, context),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(10.0)
                        .children((
                            TextBlock::new()
                                .text(format!(
                                    "{} {}",
                                    tr_key(lang, "settings.uninst.max_conc"),
                                    s.max_concurrent_uninstalls
                                ))
                                .vertical_alignment(VerticalAlignment::Center),
                            Button::new()
                                .content("−")
                                .is_enabled(s.max_concurrent_uninstalls > 1)
                                .on_click(context.message(Message::UpdateSetting(
                                    SettingOp::MaxConcurrent(
                                        s.max_concurrent_uninstalls.saturating_sub(1),
                                    ),
                                ))),
                            Button::new()
                                .content("+")
                                .is_enabled(s.max_concurrent_uninstalls < 10)
                                .on_click(context.message(Message::UpdateSetting(
                                    SettingOp::MaxConcurrent(s.max_concurrent_uninstalls + 1),
                                ))),
                        ))
                        .into(),
                ],
            );

            StackPanel::new()
                .spacing(10.0)
                .children((quiet_card, general_card, conc_card))
                .into()
        }

        // ── Tab 3: Detection (SettingsWindow -> tabPageDetection)
        3 => {
            let sources_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.det.grp_sources")),
                    chk(tr_key(lang, "settings.det.registry"), s.discovery.scan_registry, SettingOp::ScanRegistry, context),
                    chk(tr_key(lang, "settings.det.drives"), s.discovery.scan_drives, SettingOp::ScanDrives, context),
                    chk(tr_key(lang, "settings.det.predefined"), s.discovery.scan_predefined, SettingOp::ScanPredefined, context),
                    chk_msg(tr_key(lang, "settings.det.verify_certs"), app.test_certificates, Message::ToggleTestCertificates, context),
                    chk_msg(tr_key(lang, "settings.det.test_invalid"), app.test_invalid, Message::ToggleTestInvalid, context),
                ],
            );

            let stores_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.det.grp_stores")),
                    chk(tr_key(lang, "settings.det.choco"), s.discovery.scan_chocolatey, SettingOp::ScanChocolatey, context),
                    chk(tr_key(lang, "settings.det.oculus"), s.discovery.scan_oculus, SettingOp::ScanOculus, context),
                    chk(tr_key(lang, "settings.det.scoop"), s.discovery.scan_scoop, SettingOp::ScanScoop, context),
                    chk(tr_key(lang, "settings.det.steam"), s.discovery.scan_steam, SettingOp::ScanSteam, context),
                    chk(tr_key(lang, "settings.det.winget"), s.discovery.scan_winget, SettingOp::ScanWinGet, context),
                    chk(tr_key(lang, "settings.det.store"), s.discovery.scan_store_apps, SettingOp::ScanStoreApps, context),
                    chk(tr_key(lang, "settings.det.winfeat"), s.discovery.scan_win_features, SettingOp::ScanWinFeatures, context),
                    TextBlock::new()
                        .text(tr_key(lang, "settings.det.winfeat_info"))
                        .font_size(11.0)
                        .foreground(Color::argb(170, 175, 175, 175))
                        .into(),
                    chk(tr_key(lang, "settings.det.winupd"), s.discovery.scan_win_updates, SettingOp::ScanWinUpdates, context),
                    TextBlock::new()
                        .text(tr_key(lang, "settings.det.winupd_info"))
                        .font_size(11.0)
                        .foreground(Color::argb(170, 175, 175, 175))
                        .into(),
                ],
            );

            StackPanel::new()
                .spacing(10.0)
                .children((sources_card, stores_card))
                .into()
        }

        // ── Tab 4: External tools (SettingsWindow -> tabPageExternal)
        4 => card(
            is_dark,
            vec![
                section_heading(tr_key(lang, "settings.ext.grp")),
                chk(tr_key(lang, "settings.ext.enable"), s.external_enable, SettingOp::ExternalEnable, context),
                TextBlock::new()
                    .text(tr_key(lang, "settings.ext.desc"))
                    .font_size(12.0)
                    .foreground(Color::argb(180, 180, 180, 180))
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
                TextBlock::new()
                    .text(tr_key(lang, "settings.ext.pre"))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
                TextBox::new()
                    .accepts_return(true)
                    .min_height(100.0)
                    .text(&s.external_pre_commands)
                    .on_text_changed(context.callback(|txt: Rc<str>| {
                        Message::UpdateSetting(SettingOp::ExternalPreCommands(txt.to_string()))
                    }))
                    .into(),
                TextBlock::new()
                    .text(tr_key(lang, "settings.ext.post"))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
                TextBox::new()
                    .accepts_return(true)
                    .min_height(100.0)
                    .text(&s.external_post_commands)
                    .on_text_changed(context.callback(|txt: Rc<str>| {
                        Message::UpdateSetting(SettingOp::ExternalPostCommands(txt.to_string()))
                    }))
                    .into(),
            ],
        ),

        // ── Tab 5: Folders (SettingsWindow -> tabPageFolders)
        5 => {
            let dirs_text = s
                .discovery
                .custom_program_dirs
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("\r\n");

            card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.fld.grp")),
                    TextBlock::new()
                        .text(tr_key(lang, "settings.fld.desc"))
                        .font_size(12.0)
                        .foreground(Color::argb(180, 180, 180, 180))
                        .text_wrapping(TextWrapping::Wrap)
                        .into(),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children((
                            chk(tr_key(lang, "settings.fld.auto"), s.discovery.folders_auto_detect, SettingOp::FoldersAutoDetect, context),
                            chk(tr_key(lang, "settings.fld.removable"), s.discovery.folders_scan_removable, SettingOp::FoldersRemovable, context),
                            Button::new()
                                .content(tr_key(lang, "settings.fld.add"))
                                .on_click(context.message(Message::UpdateSetting(
                                    SettingOp::AddProgramFolder,
                                ))),
                        ))
                        .into(),
                    TextBox::new()
                        .accepts_return(true)
                        .min_height(180.0)
                        .placeholder_text(r"D:\Games\nD:\PortableApps")
                        .text(dirs_text)
                        .on_text_changed(context.callback(|txt: Rc<str>| {
                            Message::UpdateSetting(SettingOp::CustomProgramDirs(txt.to_string()))
                        }))
                        .into(),
                ],
            )
        }

        // ── Tab 6: Miscellaneous (CacheSettings + Lists + Network)
        _ => {
            let cache_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.misc.grp_cache")),
                    chk(tr_key(lang, "settings.misc.cache_info"), s.cache_app_info, SettingOp::CacheAppInfo, context),
                    chk(tr_key(lang, "settings.misc.cache_certs"), s.discovery.cache_certificates, SettingOp::CacheCerts, context),
                    TextBlock::new()
                        .text(tr_key(lang, "settings.misc.cache_note"))
                        .font_size(11.0)
                        .foreground(Color::argb(170, 175, 175, 175))
                        .text_wrapping(TextWrapping::Wrap)
                        .into(),
                    Button::new()
                        .content(tr_key(lang, "settings.misc.clear_cache"))
                        .on_click(context.message(Message::UpdateSetting(
                            SettingOp::ClearAllCaches,
                        )))
                        .into(),
                ],
            );

            let lists_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.misc.grp_lists")),
                    chk(tr_key(lang, "settings.misc.autoload"), s.auto_load_default_list, SettingOp::AutoLoadDefaultList, context),
                    chk(tr_key(lang, "settings.gen.advanced_mode"), app.advanced_mode, SettingOp::AdvancedMode, context),
                ],
            );

            let net_card = card(
                is_dark,
                vec![
                    section_heading(tr_key(lang, "settings.misc.grp_net")),
                    chk(tr_key(lang, "settings.misc.updates"), s.check_for_updates, SettingOp::CheckForUpdates, context),
                    chk(tr_key(lang, "settings.misc.stats"), s.send_statistics, SettingOp::SendStatistics, context),
                    chk(tr_key(lang, "settings.misc.ratings"), s.local_ratings_enabled, SettingOp::LocalRatings, context),
                ],
            );

            StackPanel::new()
                .spacing(10.0)
                .children((cache_card, lists_card, net_card))
                .into()
        }
    };

    Grid::new()
        .margin(Thickness::new(14.0, 8.0, 14.0, 12.0))
        .rows([GridLength::Auto, GridLength::STAR])
        .row_spacing(12.0)
        .children((
            Border::new().grid_row(0).content(header),
            ScrollViewer::new()
                .grid_row(1)
                .content(StackPanel::new().margin(Thickness::new(0.0, 0.0, 0.0, 4.0)).children((body,))),
        ))
        .into()
}
