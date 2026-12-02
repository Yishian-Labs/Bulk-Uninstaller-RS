//! Phase 5 native WinUI 3 7-tab Settings panel matching BCUninstaller's Settings dialog.

use crate::state::{BulkUninstallerApp, Message, SettingOp};
use bcu_core::uninstaller::RestorePointsMode;
use bcu_core::{tr, AppSettings, ConfidenceLevel, UiLang};
use windows_reactor::*;

pub fn build_settings_page(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
    let tab_labels = [
        tr(lang, "1. General", "1. General"),
        tr(lang, "2. Detection", "2. Detección"),
        tr(lang, "3. Appearance", "3. Apariencia"),
        tr(lang, "4. Verification", "4. Verificación"),
        tr(lang, "5. Uninstallation", "5. Desinstalación"),
        tr(lang, "6. Junk & Backups", "6. Remanentes"),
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
        1 => build_tab_detection(app, context),
        2 => build_tab_appearance(app, context),
        3 => build_tab_verification(app, context),
        4 => build_tab_uninstallation(app, context),
        5 => build_tab_junk_backups(app, context),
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
                            tr(lang, "Installed config path", "Ruta de configuración")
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
    let lang = app.settings.language;
    let lang_btns = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            Button::new()
                .content(if lang == UiLang::En {
                    "✓ English"
                } else {
                    "English"
                })
                .on_click(
                    context.message(Message::UpdateSetting(SettingOp::SetLanguage(UiLang::En))),
                ),
            Button::new()
                .content(if lang == UiLang::Es {
                    "✓ Español"
                } else {
                    "Español"
                })
                .on_click(
                    context.message(Message::UpdateSetting(SettingOp::SetLanguage(UiLang::Es))),
                ),
        ))
        .into();

    StackPanel::new()
        .spacing(12.0)
        .children(vec![
            section_card(
                tr(lang, "Language / Idioma", "Idioma / Language"),
                vec![lang_btns],
            ),
            section_card(
                tr(lang, "Startup & Safety", "Inicio y Seguridad"),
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

fn build_tab_detection(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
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
                    chk("Windows Optional Features (WMI / DISM)", d.scan_win_features, |v| Message::UpdateSetting(SettingOp::ScanWinFeatures(v)), context),
                    chk("Windows Updates (WUA COM)", d.scan_win_updates, |v| Message::UpdateSetting(SettingOp::ScanWinUpdates(v)), context),
                    chk("WinGet packages (CLI export)", d.scan_winget, |v| Message::UpdateSetting(SettingOp::ScanWinGet(v)), context),
                ],
            ),
            section_card(
                tr(lang, "Folder Scanning Options", "Opciones de Escaneo de Carpetas"),
                vec![
                    chk("Auto-detect Program Files / Games / Portable parent dirs", d.folders_auto_detect, |v| Message::UpdateSetting(SettingOp::FoldersAutoDetect(v)), context),
                    chk("Scan removable drives for portable apps", d.folders_scan_removable, |v| Message::UpdateSetting(SettingOp::FoldersRemovable(v)), context),
                    Button::new()
                        .content(tr(lang, "Apply & Rescan Now", "Aplicar y Re-escanear Ahora"))
                        .on_click(context.message(Message::StartScan))
                        .into(),
                ],
            ),
        ])
        .into()
}

fn build_tab_appearance(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "List, Treemap & Colors", "Lista, Treemap y Colores"),
            vec![
                chk("Show color legend", app.show_legend, Message::ToggleLegend, context),
                chk("Show command toolbar", app.show_toolbar, |_| Message::RunMenuAction("toggle_toolbar".to_string()), context),
                chk("Show Disk Footprint Treemap", app.show_treemap, |_| Message::RunMenuAction("toggle_treemap".to_string()), context),
                chk("Treemap logarithmic scaling", app.treemap_log_scale, Message::ToggleLogTreemap, context),
                chk("Show right Filter sidebar", app.show_sidebar, |_| Message::RunMenuAction("toggle_sidebar".to_string()), context),
                chk("Show bottom status bar", app.show_statusbar, |_| Message::RunMenuAction("toggle_statusbar".to_string()), context),
                chk("Display selection checkboxes on list rows", app.use_checkboxes, Message::ToggleUseCheckboxes, context),
                chk("Colorblind-friendly palette", app.colorblind, |_| Message::RunMenuAction("toggle_colorblind".to_string()), context),
                chk("Highlight Store Apps / Windows Features / Unregistered", app.highlight_special, Message::ToggleHighlightSpecial, context),
                chk("Show protected items in Startup / Services / Tasks / BHO", app.show_protected_startups, Message::ToggleShowProtectedStartups, context),
            ],
        )])
        .into()
}

fn build_tab_verification(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
    let d = &app.settings.discovery;
    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "Certificates, Sizes & Icons", "Certificados, Tamaños e Iconos"),
            vec![
                chk("Verify Authenticode digital signatures (WinVerifyTrust)", app.test_certificates, Message::ToggleTestCertificates, context),
                chk("Cache digital certificate verification results", d.cache_certificates, |v| Message::UpdateSetting(SettingOp::CacheCerts(v)), context),
                chk("Test and highlight invalid / missing uninstallers", app.test_invalid, Message::ToggleTestInvalid, context),
                chk("Compute folder sizes for entries without EstimatedSize", d.compute_sizes, |v| Message::UpdateSetting(SettingOp::ComputeSizes(v)), context),
                chk("Extract executable / ARP icons", d.extract_icons, |v| Message::UpdateSetting(SettingOp::ExtractIcons(v)), context),
                Button::new()
                    .content(tr(lang, "Clear Certificate Cache", "Limpiar Caché de Certificados"))
                    .on_click(context.message(Message::UpdateSetting(SettingOp::ClearCertCache)))
                    .into(),
            ],
        )])
        .into()
}

fn build_tab_uninstallation(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
    let s = &app.settings;
    let concurrency_row = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children([1usize, 2, 4, 6, 8]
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

    StackPanel::new()
        .spacing(12.0)
        .children(vec![
            section_card(
                tr(lang, "Execution & Automatizer", "Ejecución y Automatizador"),
                vec![
                    chk("Default to quiet / unattended uninstall when available", s.prefer_quiet, |v| Message::UpdateSetting(SettingOp::PreferQuietDefault(v)), context),
                    chk("Enable quiet uninstaller command synthesis & UIA3 NSIS automatizer", s.discovery.quiet_automatization, |v| Message::UpdateSetting(SettingOp::QuietAutomatization(v)), context),
                    chk("Kill stalled UIA/NSIS child processes automatically", s.discovery.quiet_automatization_kill_stuck, |v| Message::UpdateSetting(SettingOp::QuietKillStuck(v)), context),
                    chk("Allow at most one visible (loud) uninstaller at once", s.one_loud_limit, |v| Message::UpdateSetting(SettingOp::OneLoudLimit(v)), context),
                    TextBlock::new().text("Max concurrent background uninstallers:").font_size(12.5).into(),
                    concurrency_row,
                ],
            ),
            section_card(
                tr(lang, "System Restore Points", "Puntos de Restauración"),
                vec![restore_row],
            ),
        ])
        .into()
}

fn build_tab_junk_backups(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
    let s = &app.settings;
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

    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "Leftover Scanner & Safety Backups", "Escáner de Remanentes y Respaldos"),
            vec![
                chk("Scan for leftover junk automatically after uninstall completes", s.auto_scan_junk_after_uninstall, |v| Message::UpdateSetting(SettingOp::AutoJunkScan(v)), context),
                chk("Move deleted folders/files to Recycle Bin instead of permanent delete", app.junk_move_to_trash, Message::ToggleJunkMoveToTrash, context),
                chk("Create Windows Registry (.reg v5) backup before deleting registry keys", s.create_reg_backups, |v| Message::UpdateSetting(SettingOp::CreateRegBackups(v)), context),
                TextBlock::new().text("Default auto-selection confidence threshold:").font_size(12.5).into(),
                conf_row,
                TextBlock::new()
                    .text(format!("Backup directory: {}", s.effective_backup_dir().display()))
                    .font_size(12.0)
                    .foreground(Color::argb(185, 200, 205, 212))
                    .into(),
            ],
        )])
        .into()
}

fn build_tab_advanced(
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.settings.language;
    StackPanel::new()
        .spacing(12.0)
        .children(vec![section_card(
            tr(lang, "Advanced Filtering & Privacy", "Filtros Avanzados y Privacidad"),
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
                    .text("Bulk-Uninstaller-RS never sends telemetry or application inventories to external servers.")
                    .font_size(12.0)
                    .foreground(Color::argb(185, 200, 205, 212))
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            ],
        )])
        .into()
}
