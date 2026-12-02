//! Native WinUI 3 7-tab Settings panel aligned 1:1 with BCUninstaller's `SettingsWindow`:
//! 1. General  2. Appearance  3. Uninstallation  4. Detection
//! 5. External Commands  6. Folders  7. Advanced / Misc

use crate::state::{BulkUninstallerApp, Message, SettingOp};
use bcu_core::uninstaller::RestorePointsMode;
use bcu_core::{
    tr, AppSettings, ConfidenceLevel, DoubleClickAction, ThemePreference, YesNoAsk, BCU_LANGUAGES,
};
use std::rc::Rc;
use windows_reactor::*;

pub fn build_settings_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let tab_labels = [
        tr(lang, "1. General", "1. General"),
        tr(lang, "2. Appearance", "2. Apariencia"),
        tr(lang, "3. Uninstallation", "3. Desinstalación"),
        tr(lang, "4. Detection", "4. Detección"),
        tr(lang, "5. External Cmds", "5. Comandos Ext."),
        tr(lang, "6. Folders", "6. Carpetas"),
        tr(lang, "7. Advanced", "7. Avanzado"),
    ];

    let tab_buttons: Vec<View> = tab_labels
        .into_iter()
        .enumerate()
        .map(|(i, lbl)| {
            let active = app.settings_tab == i;
            let bg = if active {
                Color::argb(90, 31, 111, 235)
            } else {
                Color::argb(24, 255, 255, 255)
            };
            Border::new()
                .background(bg)
                .corner_radius(CornerRadius::uniform(6.0))
                .content(
                    Button::new()
                        .content(lbl)
                        .on_click(context.message(Message::SettingsTabChanged(i))),
                )
                .into()
        })
        .collect();

    let tab_content: View = match app.settings_tab {
        0 => build_tab_general(app, context),
        1 => build_tab_appearance(app, context),
        2 => build_tab_uninstallation(app, context),
        3 => build_tab_detection(app, context),
        4 => build_tab_external(app, context),
        5 => build_tab_folders(app, context),
        _ => build_tab_advanced(app, context),
    };

    let header = Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(10.0)
        .children((
            StackPanel::new().grid_column(0).spacing(2.0).children((
                TextBlock::new()
                    .text(tr(lang, "Settings & Preferences", "Configuración y Preferencias"))
                    .font_size(20.0)
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .text(format!(
                        "{}: {}",
                        if AppSettings::is_portable_mode() {
                            tr(lang, "Portable mode active", "Modo portable activo")
                        } else {
                            tr(lang, "Config path", "Ruta de configuración")
                        },
                        AppSettings::settings_path().display()
                    ))
                    .font_size(11.5)
                    .foreground(Color::argb(185, 205, 205, 210)),
            )),
            StackPanel::new()
                .grid_column(1)
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .vertical_alignment(VerticalAlignment::Center)
                .children((
                    Button::new()
                        .content(tr(lang, "Setup Wizard...", "Asistente Inicial..."))
                        .on_click(context.message(Message::OpenFirstStartWizard)),
                    Button::new()
                        .content(tr(lang, "Restore Defaults", "Restaurar"))
                        .on_click(context.message(Message::UpdateSetting(SettingOp::ResetDefaults))),
                )),
        ));

    Border::new()
        .margin(Thickness::new(14.0, 8.0, 14.0, 12.0))
        .padding(Thickness::xy(18.0, 16.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::uniform(8.0))
        .content(
            Grid::new()
                .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
                .row_spacing(12.0)
                .children((
                    Border::new().grid_row(0).content(header),
                    StackPanel::new()
                        .grid_row(1)
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .children(tab_buttons),
                    ScrollViewer::new()
                        .grid_row(2)
                        .content(
                            Border::new()
                                .padding(Thickness::new(0.0, 4.0, 12.0, 4.0))
                                .content(tab_content),
                        ),
                )),
        )
        .into()
}

fn chk(
    label: &str,
    checked: bool,
    on_toggle: impl Fn(bool) -> Message + 'static,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    CheckBox::new()
        .content(label)
        .is_checked(checked)
        .on_is_checked_changed(context.callback(move |v: Option<bool>| on_toggle(v.unwrap_or(false))))
        .into()
}

fn section_card(title: &str, children: Vec<View>) -> View {
    Border::new()
        .padding(Thickness::xy(14.0, 12.0))
        .background(Color::argb(20, 255, 255, 255))
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .content(
            StackPanel::new().spacing(8.0).children(
                std::iter::once(
                    TextBlock::new()
                        .text(title)
                        .font_size(14.0)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .into(),
                )
                .chain(children)
                .collect::<Vec<View>>(),
            ),
        )
        .into()
}

fn build_tab_general(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let lang_items: Vec<Rc<str>> = BCU_LANGUAGES
        .iter()
        .map(|(_, label)| Rc::from(*label))
        .collect();
    let selected_lang_idx = BCU_LANGUAGES
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(&app.settings.language_code))
        .unwrap_or(0);

    let lang_combo = ComboBox::new()
        .min_width(280.0)
        .items_source(lang_items)
        .selected_index(selected_lang_idx)
        .on_selection_changed(context.callback(|idx: Option<usize>| {
            let chosen = idx.unwrap_or(0);
            let code = BCU_LANGUAGES
                .get(chosen)
                .map(|(c, _)| (*c).to_string())
                .unwrap_or_default();
            Message::UpdateSetting(SettingOp::SetLanguageCode(code))
        }))
        .into();

    StackPanel::new()
        .spacing(12.0)
        .children(vec![
            section_card(
                tr(lang, "Language / Idioma (23 BCU Locales)", "Idioma / Language (23 idiomas BCU)"),
                vec![
                    lang_combo,
                    TextBlock::new()
                        .text(tr(
                            lang,
                            "System follows Windows UI language; UI copy currently translates EN/ES with remaining BCU locales listed for parity.",
                            "Sistema sigue el idioma de Windows; la interfaz traduce actualmente EN/ES y conserva los 23 idiomas de BCU.",
                        ))
                        .font_size(11.5)
                        .foreground(Color::argb(180, 200, 205, 212))
                        .text_wrapping(TextWrapping::Wrap)
                        .into(),
                ],
            ),
            section_card(
                tr(lang, "Startup, Prompts & Safety", "Inicio, Avisos y Seguridad"),
                vec![
                    chk(
                        tr(
                            lang,
                            "Ask confirmation before starting bulk uninstallations",
                            "Pedir confirmación antes de iniciar desinstalaciones masivas",
                        ),
                        app.settings.confirm_before_uninstall,
                        |v| Message::UpdateSetting(SettingOp::ConfirmUninstall(v)),
                        context,
                    ),
                    chk(
                        tr(
                            lang,
                            "Warn when attempting to remove loud (non-quiet) uninstallers",
                            "Avisar antes de desinstalar programas sin modo silencioso",
                        ),
                        app.settings.ask_remove_loud_items,
                        |v| Message::UpdateSetting(SettingOp::AskRemoveLoudItems(v)),
                        context,
                    ),
                    chk(
                        tr(
                            lang,
                            "Auto-load Default.bcul filter list on startup",
                            "Cargar lista Default.bcul automáticamente al iniciar",
                        ),
                        app.settings.auto_load_default_list,
                        |v| Message::UpdateSetting(SettingOp::AutoLoadDefaultList(v)),
                        context,
                    ),
                    chk(
                        tr(
                            lang,
                            "Single-instance lock (prevent duplicate app windows)",
                            "Instancia única (evitar ventanas duplicadas)",
                        ),
                        app.settings.single_instance,
                        |v| Message::UpdateSetting(SettingOp::SingleInstance(v)),
                        context,
                    ),
                ],
            ),
        ])
        .into()
}

fn build_tab_appearance(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let theme_items: Vec<Rc<str>> = ThemePreference::ALL
        .iter()
        .map(|t| Rc::from(t.label(lang)))
        .collect();
    let theme_idx = ThemePreference::ALL
        .iter()
        .position(|&t| t == app.settings.theme)
        .unwrap_or(0);

    let theme_combo = ComboBox::new()
        .min_width(260.0)
        .items_source(theme_items)
        .selected_index(theme_idx)
        .on_selection_changed(context.callback(|idx: Option<usize>| {
            let chosen = ThemePreference::ALL
                .get(idx.unwrap_or(0))
                .copied()
                .unwrap_or(ThemePreference::System);
            Message::UpdateSetting(SettingOp::SetTheme(chosen))
        }))
        .into();

    let dbl_items: Vec<Rc<str>> = DoubleClickAction::ALL
        .iter()
        .map(|d| Rc::from(d.label(lang)))
        .collect();
    let dbl_idx = DoubleClickAction::ALL
        .iter()
        .position(|&d| d == app.settings.double_click_action)
        .unwrap_or(0);
    let dbl_combo = ComboBox::new()
        .min_width(260.0)
        .items_source(dbl_items)
        .selected_index(dbl_idx)
        .on_selection_changed(context.callback(|idx: Option<usize>| {
            let chosen = DoubleClickAction::ALL
                .get(idx.unwrap_or(0))
                .copied()
                .unwrap_or(DoubleClickAction::OpenProperties);
            Message::UpdateSetting(SettingOp::DoubleClick(chosen))
        }))
        .into();

    StackPanel::new()
        .spacing(12.0)
        .children(vec![
            section_card(
                tr(lang, "Theme & Color Palette", "Tema y Paleta de Colores"),
                vec![
                    TextBlock::new()
                        .text(tr(lang, "Window & list theme:", "Tema de ventana y lista:"))
                        .font_size(12.5)
                        .into(),
                    theme_combo,
                    chk(
                        tr(
                            lang,
                            "Colorblind-friendly row & treemap palette",
                            "Paleta adaptada para daltonismo (filas, leyenda y treemap)",
                        ),
                        app.colorblind,
                        |_| Message::RunMenuAction("toggle_colorblind".to_string()),
                        context,
                    ),
                    chk(
                        tr(
                            lang,
                            "Highlight Store Apps / Windows Features / Unregistered",
                            "Resaltar Apps Store / Características Windows / No registradas",
                        ),
                        app.highlight_special,
                        Message::ToggleHighlightSpecial,
                        context,
                    ),
                ],
            ),
            section_card(
                tr(lang, "List, Treemap & Toolbars", "Lista, Treemap y Barras"),
                vec![
                    TextBlock::new()
                        .text(tr(lang, "Row double-click action:", "Acción al hacer doble clic en una fila:"))
                        .font_size(12.5)
                        .into(),
                    dbl_combo,
                    chk("Show color legend", app.show_legend, Message::ToggleLegend, context),
                    chk("Show command toolbar", app.show_toolbar, |_| Message::RunMenuAction("toggle_toolbar".to_string()), context),
                    chk("Show Disk Footprint Treemap", app.show_treemap, |_| Message::RunMenuAction("toggle_treemap".to_string()), context),
                    chk("Treemap logarithmic scaling", app.treemap_log_scale, Message::ToggleLogTreemap, context),
                    chk("Show right Filter sidebar", app.show_sidebar, |_| Message::RunMenuAction("toggle_sidebar".to_string()), context),
                    chk("Show bottom status bar", app.show_statusbar, |_| Message::RunMenuAction("toggle_statusbar".to_string()), context),
                    chk("Display selection checkboxes on list rows", app.use_checkboxes, Message::ToggleUseCheckboxes, context),
                    chk("Use alphabetic groups when sorted by name", app.settings.use_groups, |v| Message::UpdateSetting(SettingOp::UseGroups(v)), context),
                    chk("Show protected items in Startup / Services / Tasks / BHO", app.show_protected_startups, Message::ToggleShowProtectedStartups, context),
                ],
            ),
        ])
        .into()
}

fn yes_no_ask_row(
    cur: YesNoAsk,
    lang: bcu_core::UiLang,
    make_op: fn(YesNoAsk) -> SettingOp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children(
            YesNoAsk::ALL
                .into_iter()
                .map(|val| {
                    let txt = if cur == val {
                        format!("✓ {}", val.label(lang))
                    } else {
                        val.label(lang).to_string()
                    };
                    Button::new()
                        .content(txt)
                        .on_click(context.message(Message::UpdateSetting(make_op(val))))
                        .into()
                })
                .collect::<Vec<View>>(),
        )
        .into()
}

fn build_tab_uninstallation(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let s = &app.settings;
    let concurrency_row = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children([1usize, 2, 4, 6, 8, 10]
            .into_iter()
            .map(|n| {
                Button::new()
                    .content(if s.max_concurrent_uninstalls == n {
                        format!("✓ {n}x")
                    } else {
                        format!("{n}x")
                    })
                    .on_click(context.message(Message::UpdateSetting(SettingOp::MaxConcurrent(n))))
                    .into()
            })
            .collect::<Vec<View>>())
        .into();

    let restore_row = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children([
            (RestorePointsMode::Ask, "Ask before uninstall"),
            (RestorePointsMode::Always, "Always create"),
            (RestorePointsMode::Never, "Never"),
        ]
        .into_iter()
        .map(|(m, lbl)| {
            Button::new()
                .content(if s.restore_points_mode == m {
                    format!("✓ {lbl}")
                } else {
                    lbl.to_string()
                })
                .on_click(context.message(Message::UpdateSetting(SettingOp::RestoreMode(m))))
                .into()
        })
        .collect::<Vec<View>>())
        .into();

    let conf_row = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children([
            (ConfidenceLevel::Questionable, "Questionable+"),
            (ConfidenceLevel::Good, "Good+ (Default)"),
            (ConfidenceLevel::VeryGood, "Very Good"),
        ]
        .into_iter()
        .map(|(c, lbl)| {
            Button::new()
                .content(if s.junk_min_confidence == c {
                    format!("✓ {lbl}")
                } else {
                    lbl.to_string()
                })
                .on_click(context.message(Message::UpdateSetting(SettingOp::JunkMinConf(c))))
                .into()
        })
        .collect::<Vec<View>>())
        .into();

    let remove_junk_row = yes_no_ask_row(s.remove_junk_mode, lang, SettingOp::RemoveJunkMode, context);
    let backup_leftovers_row =
        yes_no_ask_row(s.backup_leftovers_mode, lang, SettingOp::BackupLeftoversMode, context);

    StackPanel::new()
        .spacing(12.0)
        .children(vec![
            section_card(
                tr(lang, "Execution, Concurrency & Automatizer", "Ejecución, Concurrencia y Automatizador"),
                vec![
                    chk("Default to quiet / unattended uninstall when available", s.prefer_quiet, |v| Message::UpdateSetting(SettingOp::PreferQuietDefault(v)), context),
                    chk("Sort uninstall queue intelligently (dependencies & size)", s.intelligent_uninstaller_sorting, |v| Message::UpdateSetting(SettingOp::IntelligentUninstallerSorting(v)), context),
                    chk("Enable concurrent bulk uninstallations", s.uninstall_concurrency, |v| Message::UpdateSetting(SettingOp::UninstallConcurrency(v)), context),
                    TextBlock::new().text("Max concurrent background uninstallers:").font_size(12.5).into(),
                    concurrency_row,
                    chk("Allow at most one visible (loud) uninstaller at once", s.one_loud_limit, |v| Message::UpdateSetting(SettingOp::OneLoudLimit(v)), context),
                    chk("Disable manual collision protection checks", s.disable_manual_collision_protection, |v| Message::UpdateSetting(SettingOp::DisableManualCollisionProtection(v)), context),
                    chk("Enable quiet uninstaller synthesis & UIA3 NSIS automatizer", s.discovery.quiet_automatization, |v| Message::UpdateSetting(SettingOp::QuietAutomatization(v)), context),
                    chk("Kill stalled UIA/NSIS child processes", s.discovery.quiet_automatization_kill_stuck, |v| Message::UpdateSetting(SettingOp::QuietKillStuck(v)), context),
                    chk("Retry failed quiet uninstall once interactively", s.quiet_retry_failed_once, |v| Message::UpdateSetting(SettingOp::QuietRetryFailedOnce(v)), context),
                    chk("Auto-kill stalled uninstaller processes", s.quiet_auto_kill_stuck, |v| Message::UpdateSetting(SettingOp::QuietAutoKillStuck(v)), context),
                    chk("Prevent system shutdown/sleep during active uninstallations", s.prevent_shutdown, |v| Message::UpdateSetting(SettingOp::PreventShutdown(v)), context),
                    chk("Default to Simulate (Dry-Run) mode in wizard", s.simulate_uninstall, |v| Message::UpdateSetting(SettingOp::SimulateUninstall(v)), context),
                ],
            ),
            section_card(
                tr(lang, "System Restore, Junk & Backups", "Restauración, Remanentes y Copias"),
                vec![
                    TextBlock::new().text("System Restore point behavior:").font_size(12.5).into(),
                    restore_row,
                    chk("Scan for leftover junk automatically after uninstall completes", s.auto_scan_junk_after_uninstall, |v| Message::UpdateSetting(SettingOp::AutoJunkScan(v)), context),
                    TextBlock::new().text("Remove leftovers prompt behavior:").font_size(12.5).into(),
                    remove_junk_row,
                    TextBlock::new().text("Backup registry/junk leftovers behavior:").font_size(12.5).into(),
                    backup_leftovers_row,
                    chk("Move deleted folders/files to Recycle Bin instead of permanent delete", app.junk_move_to_trash, Message::ToggleJunkMoveToTrash, context),
                    chk("Show low-confidence ('Bad') junk items in scan results", s.show_all_bad_junk, |v| Message::UpdateSetting(SettingOp::ShowAllBadJunk(v)), context),
                    chk("Create Windows Registry (.reg v5) backup before deleting registry keys", s.create_reg_backups, |v| Message::UpdateSetting(SettingOp::CreateRegBackups(v)), context),
                    TextBlock::new().text("Default auto-selection confidence threshold:").font_size(12.5).into(),
                    conf_row,
                    TextBlock::new()
                        .text(format!("Backup directory: {}", s.effective_backup_dir().display()))
                        .font_size(12.0)
                        .foreground(Color::argb(185, 200, 205, 212))
                        .into(),
                ],
            ),
        ])
        .into()
}

fn build_tab_detection(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let d = &app.settings.discovery;
    StackPanel::new()
        .spacing(12.0)
        .children(vec![
            section_card(
                tr(lang, "Application Discovery Sources", "Fuentes de Detección"),
                vec![
                    chk("Windows Registry (ARP HKLM/HKCU 32 & 64-bit)", d.scan_registry, |v| Message::UpdateSetting(SettingOp::ScanRegistry(v)), context),
                    chk("Portable & Program Files directory scan", d.scan_drives, |v| Message::UpdateSetting(SettingOp::ScanDrives(v)), context),
                    chk("Predefined tweaks / Script tweaks", d.scan_predefined, |v| Message::UpdateSetting(SettingOp::ScanPredefined(v)), context),
                    chk("Microsoft Store / UWP Apps (WinRT)", d.scan_store_apps, |v| Message::UpdateSetting(SettingOp::ScanStoreApps(v)), context),
                    chk("Steam Library games (VDF/ACF)", d.scan_steam, |v| Message::UpdateSetting(SettingOp::ScanSteam(v)), context),
                    chk("Scoop packages", d.scan_scoop, |v| Message::UpdateSetting(SettingOp::ScanScoop(v)), context),
                    chk("Chocolatey packages", d.scan_chocolatey, |v| Message::UpdateSetting(SettingOp::ScanChocolatey(v)), context),
                    chk("Oculus Library apps", d.scan_oculus, |v| Message::UpdateSetting(SettingOp::ScanOculus(v)), context),
                    chk("Windows Optional Features (WMI COM / DISM)", d.scan_win_features, |v| Message::UpdateSetting(SettingOp::ScanWinFeatures(v)), context),
                    chk("Windows Updates (WUA COM)", d.scan_win_updates, |v| Message::UpdateSetting(SettingOp::ScanWinUpdates(v)), context),
                    chk("WinGet packages (CLI export)", d.scan_winget, |v| Message::UpdateSetting(SettingOp::ScanWinGet(v)), context),
                ],
            ),
            section_card(
                tr(lang, "Verification, Sizes & Caching", "Verificación, Tamaños y Caché"),
                vec![
                    chk("Verify Authenticode digital signatures (WinVerifyTrust)", app.test_certificates, Message::ToggleTestCertificates, context),
                    chk("Cache digital certificate verification results", d.cache_certificates, |v| Message::UpdateSetting(SettingOp::CacheCerts(v)), context),
                    chk("Cache scanned application metadata (InfoCache)", app.settings.cache_app_info, |v| Message::UpdateSetting(SettingOp::CacheAppInfo(v)), context),
                    chk("Test and highlight invalid / missing uninstallers", app.test_invalid, Message::ToggleTestInvalid, context),
                    chk("Compute folder sizes for entries without EstimatedSize", d.compute_sizes, |v| Message::UpdateSetting(SettingOp::ComputeSizes(v)), context),
                    chk("Extract executable / ARP icons", d.extract_icons, |v| Message::UpdateSetting(SettingOp::ExtractIcons(v)), context),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children((
                            Button::new()
                                .content(tr(lang, "Clear Certificate Cache", "Limpiar Caché de Certificados"))
                                .on_click(context.message(Message::UpdateSetting(SettingOp::ClearCertCache))),
                            Button::new()
                                .content(tr(lang, "Apply & Rescan Now", "Aplicar y Re-escanear Ahora"))
                                .on_click(context.message(Message::StartScan)),
                        ))
                        .into(),
                ],
            ),
        ])
        .into()
}

fn build_tab_external(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let s = &app.settings;
    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "External Pre/Post-Uninstall Commands (BCU Hooks)", "Comandos Externos Pre/Post-Desinstalación"),
            vec![
                chk(
                    "Enable external commands before & after uninstallation",
                    s.external_enable,
                    |v| Message::UpdateSetting(SettingOp::ExternalEnable(v)),
                    context,
                ),
                TextBlock::new().text("Pre-uninstall commands:").font_size(12.5).into(),
                TextBox::new()
                    .accepts_return(true)
                    .min_height(70.0)
                    .is_enabled(s.external_enable)
                    .placeholder_text("Commands run before starting the uninstaller queue...")
                    .text(&s.external_pre_commands)
                    .on_text_changed(context.callback(|t: Rc<str>| {
                        Message::UpdateSetting(SettingOp::ExternalPreCommands(t.to_string()))
                    }))
                    .into(),
                TextBlock::new().text("Post-uninstall commands (e.g. BleachBit):").font_size(12.5).into(),
                TextBox::new()
                    .accepts_return(true)
                    .min_height(70.0)
                    .is_enabled(s.external_enable)
                    .placeholder_text("Commands run after uninstallation / junk cleanup...")
                    .text(&s.external_post_commands)
                    .on_text_changed(context.callback(|t: Rc<str>| {
                        Message::UpdateSetting(SettingOp::ExternalPostCommands(t.to_string()))
                    }))
                    .into(),
            ],
        )])
        .into()
}

fn build_tab_folders(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    let d = &app.settings.discovery;
    let custom_dirs_text = d
        .custom_program_dirs
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("\n");

    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "Custom & Portable Program Directories", "Carpetas de Programas y Portables"),
            vec![
                chk("Auto-detect Program Files / Games / Portable parent dirs", d.folders_auto_detect, |v| Message::UpdateSetting(SettingOp::FoldersAutoDetect(v)), context),
                chk("Scan removable drives for portable apps", d.folders_scan_removable, |v| Message::UpdateSetting(SettingOp::FoldersRemovable(v)), context),
                TextBlock::new()
                    .text("Custom program folders (one folder path per line):")
                    .font_size(12.5)
                    .into(),
                TextBox::new()
                    .accepts_return(true)
                    .min_height(110.0)
                    .placeholder_text(r"D:\PortableApps")
                    .text(custom_dirs_text)
                    .on_text_changed(context.callback(|t: Rc<str>| {
                        Message::UpdateSetting(SettingOp::CustomProgramDirs(t.to_string()))
                    }))
                    .into(),
                Button::new()
                    .content(tr(lang, "Rescan Directories Now", "Re-escanear Carpetas Ahora"))
                    .on_click(context.message(Message::StartScan))
                    .into(),
            ],
        )])
        .into()
}

fn build_tab_advanced(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.effective_lang();
    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "Advanced Filtering, Lists & Privacy", "Filtros Avanzados, Listas y Privacidad"),
            vec![
                chk("Start in Advanced .bcul rule filter mode", app.advanced_mode, |v| {
                    if v {
                        Message::EnterAdvancedFiltering
                    } else {
                        Message::ExitAdvancedFiltering
                    }
                }, context),
                chk("Enable local custom notes & tags (zero telemetry / offline-only)", app.settings.local_ratings_enabled, |v| Message::UpdateSetting(SettingOp::LocalRatings(v)), context),
                TextBlock::new()
                    .text("Bulk-Uninstaller-RS runs 100% locally with zero telemetry or external ratings server uploads.")
                    .font_size(12.0)
                    .foreground(Color::argb(185, 200, 205, 212))
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            ],
        )])
        .into()
}
