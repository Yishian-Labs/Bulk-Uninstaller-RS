//! Native WinUI 3 Modal Dialogs (`Properties`, `Edit Note`, `Advanced Clipboard`, `About`).

use crate::leftovers_page::confidence_badge_style;
use crate::state::{ActiveDialog, BulkUninstallerApp, Message};
use bcu_core::uninstaller::{RestorePointsMode, TargetMatchResult, UninstallStatus};
use bcu_core::{format_clipboard_template, format_kb, ConfidenceLevel};
use std::rc::Rc;
use windows_reactor::*;

pub fn attach_active_dialog(
    root: View,
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    match &app.dialog {
        ActiveDialog::None => root,
        ActiveDialog::Properties(app_id) => {
            let Some(entry) = app.apps.iter().find(|a| &a.id == app_id) else {
                return root;
            };

            let yn = |b: bool| if b { "Yes" } else { "No" }.to_string();
            let or_dash = |s: &str| {
                if s.trim().is_empty() {
                    "—".to_string()
                } else {
                    s.to_string()
                }
            };
            let opt_str = |o: Option<&str>| or_dash(o.unwrap_or(""));
            let opt_path = |o: Option<&std::path::PathBuf>| {
                o.map(|p| p.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "—".to_string())
            };

            let render_kv_rows = |items: Vec<(&'static str, String)>| -> View {
                let rows: Vec<View> = items
                    .into_iter()
                    .map(|(k, v)| {
                        Border::new()
                            .padding(Thickness::xy(4.0, 3.0))
                            .border_brush(ThemeBrush::CardStroke)
                            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                            .content(
                                Grid::new()
                                    .columns([GridLength::Pixel(168.0), GridLength::STAR])
                                    .column_spacing(8.0)
                                    .children((
                                        TextBlock::new()
                                            .grid_column(0)
                                            .text(k)
                                            .font_size(12.0)
                                            .font_weight(FontWeight::SEMI_BOLD)
                                            .text_wrapping(TextWrapping::Wrap),
                                        TextBlock::new()
                                            .grid_column(1)
                                            .text(v)
                                            .font_size(12.0)
                                            .is_text_selection_enabled(true)
                                            .text_wrapping(TextWrapping::Wrap),
                                    )),
                            )
                            .into()
                    })
                    .collect();
                StackPanel::new().spacing(2.0).children(rows).into()
            };

            let tab_bar = StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .children((
                    Button::new()
                        .content(if app.properties_tab == 0 { "• Overview" } else { "Overview" })
                        .on_click(context.message(Message::PropertiesTabChanged(0))),
                    Button::new()
                        .content(if app.properties_tab == 1 { "• Uninstaller" } else { "Uninstaller" })
                        .on_click(context.message(Message::PropertiesTabChanged(1))),
                    Button::new()
                        .content(if app.properties_tab == 2 { "• Registry" } else { "Registry" })
                        .on_click(context.message(Message::PropertiesTabChanged(2))),
                    Button::new()
                        .content(if app.properties_tab == 3 { "• Certificates" } else { "Certificates" })
                        .on_click(context.message(Message::PropertiesTabChanged(3))),
                ));

            let tab_body: View = match app.properties_tab {
                1 => {
                    let mut items = vec![
                        ("Uninstaller Kind", entry.uninstaller_kind.display_name().to_string()),
                        ("Discovery Source", format!("{:?}", entry.discovery_source)),
                        ("Uninstall Possible", yn(entry.uninstall_possible())),
                        ("Quiet Uninstall Possible", yn(entry.quiet_uninstall_possible())),
                        ("Uninstall String", opt_str(entry.uninstall_string.as_deref())),
                        ("Quiet Uninstall String", opt_str(entry.quiet_uninstall_string.as_deref())),
                        ("Modify Path", opt_str(entry.modify_path.as_deref())),
                        ("Uninstaller File", opt_path(entry.uninstaller_full_filename.as_ref())),
                        ("Uninstaller Location", opt_path(entry.uninstaller_location.as_ref())),
                        ("Install Location", opt_path(entry.install_location.as_ref())),
                        ("Install Source", opt_path(entry.install_source.as_ref())),
                        ("Display Icon", opt_str(entry.display_icon.as_deref())),
                    ];
                    if !entry.sorted_executables.is_empty() {
                        let list = entry
                            .sorted_executables
                            .iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        items.push(("Detected Executables", list));
                    }
                    if !entry.additional_junk_paths.is_empty() {
                        let junk = entry
                            .additional_junk_paths
                            .iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        items.push(("Additional Paths", junk));
                    }
                    render_kv_rows(items)
                }
                2 => {
                    let reg_items = vec![
                        ("Is Registered", yn(entry.is_registered)),
                        ("Registry Path", opt_str(entry.registry_path.as_deref())),
                        ("Registry Key Name", opt_str(entry.registry_key_name.as_deref())),
                        ("Parent Key Name", opt_str(entry.parent_key_name.as_deref())),
                        ("Product Code / GUID", opt_str(entry.bundle_provider_key.as_deref())),
                        ("Rating ID", opt_str(entry.rating_id.as_deref())),
                    ];
                    let mut parts: Vec<View> = vec![render_kv_rows(reg_items)];
                    if let Some(reg) = entry.registry_path.clone() {
                        parts.push(
                            Button::new()
                                .content("Open key in Regedit")
                                .on_click(context.message(Message::OpenAppRegedit(reg)))
                                .into(),
                        );
                    }
                    StackPanel::new().spacing(8.0).children(parts).into()
                }
                3 => {
                    let (subj, iss, valid) = match &entry.certificate_info {
                        Some(ci) => (
                            or_dash(&ci.subject),
                            or_dash(&ci.issuer),
                            yn(ci.verified),
                        ),
                        None => ("—".to_string(), "—".to_string(), "No".to_string()),
                    };
                    let mut cert_items = vec![
                        ("Certificate Status", entry.certificate.label().to_string()),
                        ("Chain Verified", valid),
                        ("Subject", subj),
                        ("Issuer", iss),
                    ];
                    let tested: Vec<String> = entry
                        .sorted_executables
                        .iter()
                        .take(2)
                        .chain(entry.uninstaller_full_filename.iter())
                        .map(|p| p.to_string_lossy().to_string())
                        .collect();
                    if !tested.is_empty() {
                        cert_items.push(("Checked Binaries", tested.join("\n")));
                    }
                    render_kv_rows(cert_items)
                }
                _ => render_kv_rows(vec![
                    ("Display Name", or_dash(&entry.display_name)),
                    ("Raw Display Name", opt_str(entry.raw_display_name.as_deref())),
                    ("Display Name Trimmed", or_dash(&entry.display_name_trimmed())),
                    ("Publisher", or_dash(&entry.publisher)),
                    ("Publisher Trimmed", or_dash(&entry.publisher_trimmed())),
                    ("Version", or_dash(&entry.display_version)),
                    ("Install Date", opt_str(entry.install_date.as_deref())),
                    ("Estimated Size", entry.format_size()),
                    ("Architecture", entry.is_64_bit.label().to_string()),
                    ("Uninstaller Kind", entry.uninstaller_kind.display_name().to_string()),
                    ("Discovery Source", format!("{:?}", entry.discovery_source)),
                    ("Certificate", entry.certificate.label().to_string()),
                    ("Integrity", entry.integrity().label().to_string()),
                    ("Uninstall Possible", yn(entry.uninstall_possible())),
                    ("Quiet Uninstall Possible", yn(entry.quiet_uninstall_possible())),
                    ("Is Registered", yn(entry.is_registered)),
                    ("Is Unregistered / Orphan", yn(entry.is_orphaned)),
                    ("System Component", yn(entry.system_component)),
                    ("Protected", yn(entry.is_protected)),
                    ("Is Update", yn(entry.is_update)),
                    ("Script Tweak", yn(entry.is_script_tweak)),
                    ("Web Browser", yn(entry.is_web_browser)),
                    ("Startup Entries", yn(entry.has_startups)),
                    ("Is Valid", yn(entry.is_valid)),
                    ("Product Code (GUID)", opt_str(entry.bundle_provider_key.as_deref())),
                    ("Rating ID", opt_str(entry.rating_id.as_deref())),
                    ("Install Location", opt_path(entry.install_location.as_ref())),
                    ("Install Source", opt_path(entry.install_source.as_ref())),
                    ("Uninstaller File", opt_path(entry.uninstaller_full_filename.as_ref())),
                    ("Uninstall String", opt_str(entry.uninstall_string.as_deref())),
                    ("Quiet Uninstall String", opt_str(entry.quiet_uninstall_string.as_deref())),
                    ("Modify Path", opt_str(entry.modify_path.as_deref())),
                    ("Display Icon", opt_str(entry.display_icon.as_deref())),
                    ("About URL", opt_str(entry.about_url.as_deref())),
                    ("Comment", opt_str(entry.comment.as_deref())),
                    ("Custom Note", opt_str(entry.custom_note.as_deref())),
                    ("Registry Path", opt_str(entry.registry_path.as_deref())),
                ]),
            };

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(format!("Properties — {}", entry.display_name))
                .close_button_text("Close")
                .content(
                    StackPanel::new()
                        .max_width(492.0)
                        .spacing(8.0)
                        .children((
                            tab_bar,
                            ScrollViewer::new()
                                .max_height(430.0)
                                .content(tab_body),
                        )),
                )
                .on_closed(context.callback(|_| Message::CloseDialog));

            root.content_dialog(dialog)
        }
        ActiveDialog::EditNote => {
            let dialog = ContentDialog::new()
                .is_open(true)
                .title("Edit Custom Note")
                .primary_button_text("Save")
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Primary)
                .content(
                    TextBox::new()
                        .min_width(400.0)
                        .placeholder_text("Enter custom note for selected application(s)...")
                        .text(&app.note_draft)
                        .on_text_changed(
                            context.callback(|s: Rc<str>| Message::NoteDraftChanged(s.to_string())),
                        ),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::SaveNote
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::ClipboardTemplate => {
            let preview = app
                .effective_selected_apps(None)
                .first()
                .map(|a| format_clipboard_template(a, &app.clipboard_template_draft))
                .unwrap_or_default();

            let dialog = ContentDialog::new()
                .is_open(true)
                .title("Advanced Clipboard Copy")
                .primary_button_text("Copy to Clipboard")
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new().min_width(480.0).spacing(8.0).children((
                        TextBlock::new()
                            .text("Placeholders: {DisplayName}, {Publisher}, {DisplayVersion}, {BundleProviderKey}, {UninstallString}, {QuietUninstallString}, {RegistryPath}, {InstallLocation}, {EstimatedSize}, {AboutUrl}, {CustomNote}")
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap),
                        TextBox::new()
                            .text(&app.clipboard_template_draft)
                            .on_text_changed(context.callback(|s: Rc<str>| {
                                Message::ClipboardTemplateDraftChanged(s.to_string())
                            })),
                        TextBlock::new()
                            .text(format!("Preview: {preview}"))
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap),
                    )),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::CopyWithTemplate
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::About => {
            let dialog = ContentDialog::new()
                .is_open(true)
                .title("About Bulk-Uninstaller-RS")
                .close_button_text("Close")
                .content(
                    StackPanel::new().spacing(8.0).min_width(420.0).children((
                        TextBlock::new()
                            .text("Bulk-Uninstaller-RS v0.1.0")
                            .font_size(18.0)
                            .font_weight(FontWeight::SEMI_BOLD),
                        TextBlock::new()
                            .text("Native Rust + WinUI 3 (windows-reactor) port inspired by Bulk Crap Uninstaller (BCUninstaller).")
                            .text_wrapping(TextWrapping::Wrap),
                        TextBlock::new()
                            .text("Licensed under Apache License 2.0.\nAttribution: Copyright 2017 Marcin Szeniak (Klocman) and BCUninstaller contributors.")
                            .text_wrapping(TextWrapping::Wrap),
                    )),
                )
                .on_closed(context.callback(|_| Message::CloseDialog));

            root.content_dialog(dialog)
        }
        ActiveDialog::TargetWindow => {
            let match_panel: View = match &app.target_state.match_result {
                Some(TargetMatchResult::MatchedExisting {
                    app_id,
                    resolved_path,
                }) => {
                    let matched = app.apps.iter().find(|a| &a.id == app_id);
                    let title = matched
                        .map(|a| format!("{} ({})", a.display_name, a.uninstaller_kind.display_name()))
                        .unwrap_or_else(|| app_id.clone());
                    let sub = matched
                        .map(|a| format!("Publisher: {} • Size: {}", a.publisher, a.format_size()))
                        .unwrap_or_default();
                    let sel_id = app_id.clone();
                    Border::new()
                        .padding(Thickness::uniform(10.0))
                        .corner_radius(CornerRadius::uniform(6.0))
                        .background(Color::argb(40, 46, 160, 67))
                        .content(
                            StackPanel::new().spacing(6.0).children((
                                TextBlock::new()
                                    .text(format!("Matched Installed App: {title}"))
                                    .font_weight(FontWeight::SEMI_BOLD)
                                    .text_wrapping(TextWrapping::Wrap),
                                TextBlock::new().text(sub).font_size(12.0),
                                TextBlock::new()
                                    .text(format!("Target: {}", resolved_path.display()))
                                    .font_size(12.0)
                                    .text_wrapping(TextWrapping::Wrap),
                                StackPanel::new()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(8.0)
                                    .children((
                                        Button::new()
                                            .content("Select in List")
                                            .on_click(context.message(
                                                Message::SelectMatchedTargetApp(sel_id),
                                            )),
                                        Button::new()
                                            .content("Uninstall Application...")
                                            .on_click(context.message(Message::UninstallTargetResult)),
                                    )),
                            )),
                        )
                        .into()
                }
                Some(TargetMatchResult::SyntheticEntry {
                    app: syn,
                    resolved_path,
                }) => Border::new()
                    .padding(Thickness::uniform(10.0))
                    .corner_radius(CornerRadius::uniform(6.0))
                    .background(Color::argb(40, 31, 111, 235))
                    .content(
                        StackPanel::new().spacing(6.0).children((
                            TextBlock::new()
                                .text(format!("Folder / Standalone Target: {}", syn.display_name))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(format!(
                                    "No registry entry matched. Size: {} • Executables: {}",
                                    syn.format_size(),
                                    syn.sorted_executables.len()
                                ))
                                .font_size(12.0),
                            TextBlock::new()
                                .text(format!("Folder: {}", resolved_path.display()))
                                .font_size(12.0)
                                .text_wrapping(TextWrapping::Wrap),
                            Button::new()
                                .content("Force Uninstall Folder (SimpleDelete)...")
                                .on_click(context.message(Message::UninstallTargetResult)),
                        )),
                    )
                    .into(),
                Some(TargetMatchResult::ProtectedSystemPath(msg))
                | Some(TargetMatchResult::NotFound(msg)) => Border::new()
                    .padding(Thickness::uniform(10.0))
                    .corner_radius(CornerRadius::uniform(6.0))
                    .background(Color::argb(45, 220, 38, 38))
                    .content(
                        TextBlock::new()
                            .text(msg)
                            .text_wrapping(TextWrapping::Wrap),
                    )
                    .into(),
                None => TextBlock::new()
                    .text("Pick a running window, .exe, .lnk shortcut, or folder to locate its uninstaller.")
                    .font_size(12.0)
                    .foreground(Color::argb(180, 220, 220, 220))
                    .into(),
            };

            let cap_btn_label = if app.target_state.countdown_secs > 0 {
                format!("Capturing in {}s...", app.target_state.countdown_secs)
            } else {
                "Capture Window under Cursor (3s)".to_string()
            };

            let mut body_children: Vec<View> = vec![
                StackPanel::new()
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .content(cap_btn_label)
                            .is_enabled(app.target_state.countdown_secs == 0)
                            .on_click(context.message(Message::StartWindowCaptureCountdown)),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .children((
                                Button::new()
                                    .content("Browse EXE / Shortcut...")
                                    .on_click(context.message(Message::PickTargetExecutable)),
                                Button::new()
                                    .content("Browse Folder...")
                                    .on_click(context.message(Message::PickTargetFolder)),
                            )),
                    ))
                    .into(),
            ];
            if let Some(cap) = app.target_state.captured_window.as_ref() {
                body_children.push(
                    TextBlock::new()
                        .text(cap)
                        .font_size(12.0)
                        .text_wrapping(TextWrapping::Wrap)
                        .into(),
                );
            }
            body_children.push(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .column_spacing(8.0)
                    .children((
                        TextBox::new()
                            .grid_column(0)
                            .placeholder_text("Paste path to .exe, .lnk, or install folder...")
                            .text(&app.target_state.path_draft)
                            .on_text_changed(context.callback(|s: Rc<str>| {
                                Message::TargetPathChanged(s.to_string())
                            })),
                        Button::new()
                            .grid_column(1)
                            .content("Inspect")
                            .on_click(context.message(Message::ResolveTargetDraft)),
                    ))
                    .into(),
            );
            body_children.push(match_panel);

            let dialog = ContentDialog::new()
                .is_open(true)
                .title("Uninstall by Window, File, or Folder")
                .close_button_text("Close")
                .content(
                    StackPanel::new()
                        .max_width(492.0)
                        .spacing(10.0)
                        .children(body_children),
                )
                .on_closed(context.callback(|_| Message::CloseDialog));

            root.content_dialog(dialog)
        }
        ActiveDialog::UninstallWizard => {
            let wiz = &app.wizard;
            let has_protected = wiz.entries.iter().any(|e| e.app.is_protected);

            let mut queue_rows: Vec<View> = Vec::new();
            for (idx, entry) in wiz.entries.iter().enumerate() {
                let kind_txt = if entry.force_delete_only {
                    "Force Delete (SimpleDelete)".to_string()
                } else {
                    entry.app.uninstaller_kind.display_name().to_string()
                };
                let subtitle = if entry.app.is_protected && !wiz.settings.disable_protection {
                    format!("{kind_txt} • Protected (will be skipped unless protection is disabled)")
                } else if !entry.uninstall_possible {
                    format!("{kind_txt} • No uninstaller command found")
                } else {
                    format!(
                        "{kind_txt} • {}",
                        format_kb(entry.app.estimated_size_kb)
                    )
                };

                let quiet_ctrl: View = if entry.quiet_possible {
                    CheckBox::new()
                        .grid_column(1)
                        .content("Quiet")
                        .is_checked(entry.is_quiet)
                        .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                            Message::WizardToggleEntryQuiet(idx, v.unwrap_or(false))
                        }))
                        .into()
                } else {
                    TextBlock::new()
                        .grid_column(1)
                        .text("Loud only")
                        .font_size(12.0)
                        .foreground(Color::argb(170, 200, 200, 200))
                        .vertical_alignment(VerticalAlignment::Center)
                        .into()
                };

                queue_rows.push(
                    Border::new()
                        .padding(Thickness::xy(8.0, 6.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(18, 255, 255, 255))
                        .content(
                            Grid::new()
                                .columns([GridLength::STAR, GridLength::Auto])
                                .column_spacing(8.0)
                                .children((
                                    StackPanel::new().grid_column(0).children((
                                        TextBlock::new()
                                            .text(&entry.app.display_name)
                                            .font_weight(FontWeight::SEMI_BOLD),
                                        TextBlock::new()
                                            .text(subtitle)
                                            .font_size(12.0)
                                            .foreground(Color::argb(180, 210, 210, 210)),
                                    )),
                                    quiet_ctrl,
                                )),
                        )
                        .into(),
                );
            }

            let mut sections: Vec<View> = vec![
                TextBlock::new()
                    .text(format!(
                        "{} application(s) queued for uninstallation:",
                        wiz.entries.len()
                    ))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
                ScrollViewer::new()
                    .max_height(210.0)
                    .content(StackPanel::new().spacing(4.0).children(queue_rows))
                    .into(),
            ];

            if !wiz.related_candidates.is_empty() {
                let rel_checks: Vec<View> = wiz
                    .related_candidates
                    .iter()
                    .enumerate()
                    .map(|(idx, (rel, checked))| {
                        CheckBox::new()
                            .content(format!(
                                "{} ({})",
                                rel.display_name,
                                rel.uninstaller_kind.display_name()
                            ))
                            .is_checked(*checked)
                            .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                                Message::WizardToggleRelated(idx, v.unwrap_or(false))
                            }))
                            .into()
                    })
                    .collect();
                sections.push(
                    Border::new()
                        .padding(Thickness::uniform(8.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(30, 59, 130, 246))
                        .content(
                            StackPanel::new().spacing(4.0).children((
                                TextBlock::new()
                                    .text("Related programs sharing the same install folder:")
                                    .font_weight(FontWeight::SEMI_BOLD)
                                    .font_size(12.0),
                                StackPanel::new().spacing(2.0).children(rel_checks),
                            )),
                        )
                        .into(),
                );
            }

            if !wiz.running_processes.is_empty() {
                let proc_list: String = wiz
                    .running_processes
                    .iter()
                    .map(|p| format!("{} ({})", p.exe_name, p.pid))
                    .collect::<Vec<_>>()
                    .join(", ");
                sections.push(
                    Border::new()
                        .padding(Thickness::uniform(8.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(40, 234, 179, 8))
                        .content(
                            StackPanel::new().spacing(6.0).children((
                                TextBlock::new()
                                    .text(format!(
                                        "Running processes in target folders: {proc_list}"
                                    ))
                                    .font_size(12.0)
                                    .text_wrapping(TextWrapping::Wrap),
                                StackPanel::new()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(8.0)
                                    .children((
                                        Button::new()
                                            .content("Kill Running Processes")
                                            .on_click(context.message(
                                                Message::WizardKillRunningProcesses,
                                            )),
                                        Button::new()
                                            .content("Re-check")
                                            .on_click(context.message(
                                                Message::WizardRefreshRunningProcesses,
                                            )),
                                    )),
                            )),
                        )
                        .into(),
                );
            }

            let mut opts: Vec<View> = vec![
                CheckBox::new()
                    .content("Intelligent sort order (loud first, SimpleDelete last)")
                    .is_checked(wiz.settings.intelligent_sorting)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        Message::WizardToggleIntelligentSort(v.unwrap_or(true))
                    }))
                    .into(),
                CheckBox::new()
                    .content("Run compatible uninstallers concurrently (max 4)")
                    .is_checked(wiz.settings.concurrency_enabled)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        Message::WizardToggleConcurrent(v.unwrap_or(true))
                    }))
                    .into(),
                CheckBox::new()
                    .content("Create System Restore point before uninstalling")
                    .is_checked(wiz.settings.restore_points_mode == RestorePointsMode::Always)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        Message::WizardToggleRestorePoint(v.unwrap_or(false))
                    }))
                    .into(),
                CheckBox::new()
                    .content("Simulate / Dry-run (test queue & rules without deleting anything)")
                    .is_checked(wiz.settings.simulate)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        Message::WizardToggleSimulate(v.unwrap_or(false))
                    }))
                    .into(),
            ];
            if has_protected {
                opts.push(
                    CheckBox::new()
                        .content("Disable protection check (allow uninstalling Protected apps)")
                        .is_checked(wiz.settings.disable_protection)
                        .on_is_checked_changed(context.callback(|v: Option<bool>| {
                            Message::WizardToggleDisableProtection(v.unwrap_or(false))
                        }))
                        .into(),
                );
            }
            sections.push(StackPanel::new().spacing(2.0).children(opts).into());

            let primary_lbl = if wiz.settings.simulate {
                "Run Simulation"
            } else {
                "Begin Uninstall"
            };

            let dialog = ContentDialog::new()
                .is_open(true)
                .title("Uninstall Confirmation Wizard")
                .primary_button_text(primary_lbl)
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Primary)
                .content(
                    ScrollViewer::new()
                        .max_height(500.0)
                        .max_width(492.0)
                        .content(StackPanel::new().spacing(8.0).children(sections)),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::StartBulkUninstall
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::UninstallProgress => {
            let snap = &app.progress_snapshot;
            let max_val = snap.total_count.max(1) as f64;
            let done_val = snap.done_count as f64;

            let rows: Vec<View> = snap
                .entries
                .iter()
                .map(|item| {
                    let pill_bg = match item.status {
                        UninstallStatus::Completed => Color::argb(60, 46, 160, 67),
                        UninstallStatus::Failed | UninstallStatus::Protected => {
                            Color::argb(65, 220, 38, 38)
                        }
                        UninstallStatus::Skipped => Color::argb(55, 234, 179, 8),
                        UninstallStatus::Uninstalling => Color::argb(60, 31, 111, 235),
                        UninstallStatus::Waiting | UninstallStatus::Paused => {
                            Color::argb(30, 148, 163, 184)
                        }
                    };
                    let mode_tag = if item.is_quiet { "Quiet" } else { "Loud" };
                    let detail = item
                        .error_message
                        .as_deref()
                        .map(|m| format!("{} • {mode_tag} — {m}", item.kind_label))
                        .unwrap_or_else(|| format!("{} • {mode_tag}", item.kind_label));

                    let mut actions_col: Vec<View> = vec![
                        Border::new()
                            .padding(Thickness::xy(8.0, 2.0))
                            .corner_radius(CornerRadius::uniform(4.0))
                            .background(pill_bg)
                            .vertical_alignment(VerticalAlignment::Center)
                            .content(TextBlock::new().text(item.status.label()).font_size(12.0))
                            .into(),
                    ];
                    if item.status == UninstallStatus::Uninstalling {
                        actions_col.push(
                            Button::new()
                                .content("Skip")
                                .on_click(context.message(Message::SkipUninstallItem(
                                    item.id.clone(),
                                )))
                                .into(),
                        );
                        actions_col.push(
                            Button::new()
                                .content("Kill")
                                .on_click(context.message(Message::TerminateUninstallItem(
                                    item.id.clone(),
                                )))
                                .into(),
                        );
                    }

                    Border::new()
                        .padding(Thickness::xy(8.0, 6.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(18, 255, 255, 255))
                        .content(
                            Grid::new()
                                .columns([GridLength::STAR, GridLength::Auto])
                                .column_spacing(8.0)
                                .children((
                                    StackPanel::new().grid_column(0).children((
                                        TextBlock::new()
                                            .text(&item.display_name)
                                            .font_weight(FontWeight::SEMI_BOLD),
                                        TextBlock::new()
                                            .text(detail)
                                            .font_size(12.0)
                                            .foreground(Color::argb(185, 210, 210, 210))
                                            .text_wrapping(TextWrapping::Wrap),
                                    )),
                                    StackPanel::new()
                                        .grid_column(1)
                                        .orientation(Orientation::Horizontal)
                                        .spacing(6.0)
                                        .children(actions_col),
                                )),
                        )
                        .into()
                })
                .collect();

            let mut ctrl_bar: Vec<View> = Vec::new();
            if !snap.finished {
                ctrl_bar.push(
                    Button::new()
                        .content(if snap.paused { "Resume" } else { "Pause" })
                        .on_click(context.message(Message::TogglePauseUninstall))
                        .into(),
                );
                ctrl_bar.push(
                    Button::new()
                        .content("Abort Task")
                        .on_click(context.message(Message::AbortUninstall))
                        .into(),
                );
                ctrl_bar.push(
                    CheckBox::new()
                        .content("Sleep PC when finished")
                        .is_checked(app.sleep_when_finished)
                        .on_is_checked_changed(context.callback(|v: Option<bool>| {
                            Message::ToggleSleepWhenFinished(v.unwrap_or(false))
                        }))
                        .into(),
                );
            } else if snap.failed_count > 0 {
                ctrl_bar.push(
                    Button::new()
                        .content(format!(
                            "Retry {} Failed Item(s) as Loud",
                            snap.failed_count
                        ))
                        .on_click(context.message(Message::RetryFailedAsLoud))
                        .into(),
                );
            }

            let mut panel_children: Vec<View> = vec![
                TextBlock::new()
                    .text(&snap.status_line)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
                ProgressBar::new()
                    .minimum(0.0)
                    .maximum(max_val)
                    .value(done_val)
                    .into(),
            ];
            if let Some(rp) = snap.restore_point_status.as_ref() {
                panel_children.push(
                    TextBlock::new()
                        .text(rp)
                        .font_size(12.0)
                        .foreground(Color::argb(180, 200, 200, 200))
                        .into(),
                );
            }
            if !ctrl_bar.is_empty() {
                panel_children.push(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children(ctrl_bar)
                        .into(),
                );
            }
            panel_children.push(
                ScrollViewer::new()
                    .max_height(320.0)
                    .content(StackPanel::new().spacing(4.0).children(rows))
                    .into(),
            );

            let title = if app.last_run_was_simulated {
                "Bulk Uninstall Simulation Progress"
            } else {
                "Bulk Uninstall Progress"
            };

            let mut dialog = ContentDialog::new()
                .is_open(true)
                .title(title)
                .content(
                    StackPanel::new()
                        .max_width(492.0)
                        .spacing(8.0)
                        .children(panel_children),
                );
            if snap.finished {
                dialog = dialog
                    .primary_button_text("Close & Refresh")
                    .default_button(ContentDialogButton::Primary)
                    .on_closed(context.callback(|_| Message::CloseProgressDialog));
            } else {
                dialog = dialog
                    .close_button_text("Hide")
                    .on_closed(context.callback(|_| Message::CloseDialog));
            }

            root.content_dialog(dialog)
        }
        ActiveDialog::JunkReview => {
            let sel_count = app.junk_nodes.iter().filter(|n| n.selected).count();
            let sel_kb: u64 = app
                .junk_nodes
                .iter()
                .filter(|n| n.selected)
                .map(|n| n.size_kb())
                .sum();

            let rows: Vec<View> = app
                .junk_nodes
                .iter()
                .enumerate()
                .map(|(idx, node)| {
                    let (conf_bg, conf_lbl) = confidence_badge_style(node.level());
                    let detail = if node.size_kb() > 0 {
                        format!(
                            "{} • {} • {}",
                            node.kind.type_label(),
                            node.category,
                            format_kb(node.size_kb())
                        )
                    } else {
                        format!("{} • {}", node.kind.type_label(), node.category)
                    };

                    Border::new()
                        .padding(Thickness::xy(8.0, 5.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(20, 255, 255, 255))
                        .content(
                            Grid::new()
                                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                                .column_spacing(6.0)
                                .children((
                                    CheckBox::new()
                                        .grid_column(0)
                                        .is_checked(node.selected)
                                        .on_is_checked_changed(context.callback(
                                            move |v: Option<bool>| {
                                                Message::ToggleJunkSelected(idx, v.unwrap_or(false))
                                            },
                                        )),
                                    StackPanel::new().grid_column(1).spacing(2.0).children((
                                        StackPanel::new()
                                            .orientation(Orientation::Horizontal)
                                            .spacing(6.0)
                                            .children((
                                                Border::new()
                                                    .padding(Thickness::xy(6.0, 1.0))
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
                                                    .text(detail)
                                                    .font_size(12.0)
                                                    .font_weight(FontWeight::SEMI_BOLD),
                                            )),
                                        TextBlock::new()
                                            .text(node.kind.display_target())
                                            .font_size(11.0)
                                            .foreground(Color::argb(190, 210, 210, 210))
                                            .text_wrapping(TextWrapping::Wrap),
                                    )),
                                    Button::new()
                                        .grid_column(2)
                                        .content("Why?")
                                        .on_click(context.message(Message::InspectJunkNode(idx))),
                                )),
                        )
                        .into()
                })
                .collect();

            let mut sections: Vec<View> = vec![
                TextBlock::new()
                    .text(format!(
                        "{} leftover(s) found • {} selected ({})",
                        app.junk_nodes.len(),
                        sel_count,
                        format_kb(sel_kb)
                    ))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .content("VeryGood+")
                            .on_click(context.message(Message::SelectJunkMinConfidence(
                                ConfidenceLevel::VeryGood,
                            ))),
                        Button::new()
                            .content("Good+")
                            .on_click(context.message(Message::SelectJunkMinConfidence(
                                ConfidenceLevel::Good,
                            ))),
                        Button::new()
                            .content("All")
                            .on_click(context.message(Message::SelectAllJunk(true))),
                        Button::new()
                            .content("None")
                            .on_click(context.message(Message::SelectAllJunk(false))),
                    ))
                    .into(),
                CheckBox::new()
                    .content("Move deleted files to Recycle Bin (.reg backup saved automatically)")
                    .is_checked(app.junk_move_to_trash)
                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                        Message::ToggleJunkMoveToTrash(v.unwrap_or(true))
                    }))
                    .into(),
                ScrollViewer::new()
                    .max_height(260.0)
                    .content(StackPanel::new().spacing(4.0).children(rows))
                    .into(),
            ];

            if let Some(inspected) = app
                .junk_selected_detail_idx
                .and_then(|i| app.junk_nodes.get(i))
            {
                let reasons: Vec<String> = inspected
                    .confidence
                    .parts
                    .iter()
                    .map(|p| format!("{:+} {}", p.points, p.reason))
                    .collect();
                sections.push(
                    Border::new()
                        .padding(Thickness::xy(8.0, 6.0))
                        .corner_radius(CornerRadius::uniform(4.0))
                        .background(Color::argb(24, 31, 111, 235))
                        .content(
                            TextBlock::new()
                                .text(format!(
                                    "[{}] {}",
                                    inspected.scanner,
                                    reasons.join("  •  ")
                                ))
                                .font_size(11.0)
                                .text_wrapping(TextWrapping::Wrap),
                        )
                        .into(),
                );
            }

            let title = if app.junk_title_context.is_empty() {
                "Leftovers & Junk Review".to_string()
            } else {
                app.junk_title_context.clone()
            };

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(title)
                .primary_button_text(format!("Delete Selected ({sel_count})"))
                .secondary_button_text("Export .reg...")
                .close_button_text("Keep / Close")
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new()
                        .max_width(492.0)
                        .spacing(8.0)
                        .children(sections),
                )
                .on_closed(context.callback(|res: ContentDialogResult| match res {
                    ContentDialogResult::Primary => Message::CleanSelectedJunk,
                    ContentDialogResult::Secondary => Message::ExportJunkBackupFile,
                    _ => Message::CloseDialog,
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::FirstStart => {
            let step = app.first_start_step.min(5);
            let lang = app.settings.effective_lang();
            let step_titles = [
                bcu_core::tr(lang, "1/6 — Welcome & Language", "1/6 — Bienvenida e Idioma"),
                bcu_core::tr(lang, "2/6 — Appearance & Theme", "2/6 — Apariencia y Tema"),
                bcu_core::tr(lang, "3/6 — Detection Sources", "3/6 — Fuentes de Detección"),
                bcu_core::tr(lang, "4/6 — Verification & Performance", "4/6 — Verificación y Rendimiento"),
                bcu_core::tr(lang, "5/6 — Uninstallation & Restore Points", "5/6 — Desinstalación y Respaldos"),
                bcu_core::tr(lang, "6/6 — Ready to Go!", "6/6 — ¡Listo para usar!"),
            ];
            let lang_items: Vec<Rc<str>> = bcu_core::BCU_LANGUAGES
                .iter()
                .map(|(_, l)| Rc::from(*l))
                .collect();
            let lang_idx = bcu_core::BCU_LANGUAGES
                .iter()
                .position(|(c, _)| c.eq_ignore_ascii_case(&app.settings.language_code))
                .unwrap_or(0);
            let theme_items: Vec<Rc<str>> = bcu_core::ThemePreference::ALL
                .iter()
                .map(|t| Rc::from(t.label(lang)))
                .collect();
            let theme_idx = bcu_core::ThemePreference::ALL
                .iter()
                .position(|&t| t == app.settings.theme)
                .unwrap_or(0);

            let body: View = match step {
                0 => StackPanel::new()
                    .spacing(10.0)
                    .children((
                        TextBlock::new()
                            .text(bcu_core::tr(
                                lang,
                                "Welcome to Bulk-Uninstaller-RS! Choose your language (System or any of the 23 BCU locales).",
                                "¡Bienvenido a Bulk-Uninstaller-RS! Elige tu idioma (Sistema o cualquiera de los 23 idiomas de BCU).",
                            ))
                            .text_wrapping(TextWrapping::Wrap),
                        ComboBox::new()
                            .min_width(280.0)
                            .items_source(lang_items)
                            .selected_index(lang_idx)
                            .on_selection_changed(context.callback(|idx: Option<usize>| {
                                let code = bcu_core::BCU_LANGUAGES
                                    .get(idx.unwrap_or(0))
                                    .map(|(c, _)| (*c).to_string())
                                    .unwrap_or_default();
                                Message::UpdateSetting(crate::state::SettingOp::SetLanguageCode(code))
                            })),
                    ))
                    .into(),
                1 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        TextBlock::new().text(bcu_core::tr(lang, "Theme:", "Tema:")),
                        ComboBox::new()
                            .min_width(260.0)
                            .items_source(theme_items)
                            .selected_index(theme_idx)
                            .on_selection_changed(context.callback(|idx: Option<usize>| {
                                let chosen = bcu_core::ThemePreference::ALL
                                    .get(idx.unwrap_or(0))
                                    .copied()
                                    .unwrap_or(bcu_core::ThemePreference::System);
                                Message::UpdateSetting(crate::state::SettingOp::SetTheme(chosen))
                            })),
                        CheckBox::new()
                            .content("Show Disk Footprint Treemap")
                            .is_checked(app.show_treemap)
                            .on_is_checked_changed(context.callback(|_| Message::RunMenuAction("toggle_treemap".to_string()))),
                        CheckBox::new()
                            .content("Show Color Legend")
                            .is_checked(app.show_legend)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::ToggleLegend(v.unwrap_or(true)))),
                        CheckBox::new()
                            .content("Colorblind-friendly row & treemap palette")
                            .is_checked(app.colorblind)
                            .on_is_checked_changed(context.callback(|_| Message::RunMenuAction("toggle_colorblind".to_string()))),
                    ))
                    .into(),
                2 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        CheckBox::new()
                            .content("Scan Portable & Program Files directories")
                            .is_checked(app.settings.discovery.scan_drives)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::ScanDrives(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content("Scan Microsoft Store Apps, Steam, Scoop & Chocolatey")
                            .is_checked(app.settings.discovery.scan_store_apps)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::ScanStoreApps(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content("Include Windows Optional Features")
                            .is_checked(app.settings.discovery.scan_win_features)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::ScanWinFeatures(v.unwrap_or(true))))),
                    ))
                    .into(),
                3 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        CheckBox::new()
                            .content("Verify Authenticode digital signatures")
                            .is_checked(app.test_certificates)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::ToggleTestCertificates(v.unwrap_or(true)))),
                        CheckBox::new()
                            .content("Compute folder sizes when EstimatedSize is missing")
                            .is_checked(app.settings.discovery.compute_sizes)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::ComputeSizes(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content("Cache verified certificates locally")
                            .is_checked(app.settings.discovery.cache_certificates)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::CacheCerts(v.unwrap_or(true))))),
                    ))
                    .into(),
                4 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        CheckBox::new()
                            .content("Create Registry (.reg) backups before leftover removal")
                            .is_checked(app.settings.create_reg_backups)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::CreateRegBackups(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content("Move deleted leftovers to Recycle Bin")
                            .is_checked(app.junk_move_to_trash)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::ToggleJunkMoveToTrash(v.unwrap_or(true)))),
                        CheckBox::new()
                            .content("Enable automated quiet NSIS/Inno/MSI uninstalls")
                            .is_checked(app.settings.discovery.quiet_automatization)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(crate::state::SettingOp::QuietAutomatization(v.unwrap_or(true))))),
                    ))
                    .into(),
                _ => TextBlock::new()
                    .text(bcu_core::tr(
                        lang,
                        "All set! You can revisit these options anytime under Settings.",
                        "¡Todo listo! Puedes modificar estas opciones en cualquier momento desde Configuración.",
                    ))
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            };

            let prev_msg = Message::FirstStartStep(step.saturating_sub(1));
            let next_msg = if step < 5 {
                Message::FirstStartStep(step + 1)
            } else {
                Message::FinishFirstStart
            };

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(step_titles[step])
                .primary_button_text(if step < 5 { "Next >" } else { "Finish" })
                .secondary_button_text(if step > 0 { "< Back" } else { "" })
                .close_button_text("Skip")
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new()
                        .min_width(440.0)
                        .spacing(10.0)
                        .children((body,)),
                )
                .on_closed(context.callback(move |res: ContentDialogResult| match res {
                    ContentDialogResult::Primary => next_msg.clone(),
                    ContentDialogResult::Secondary => prev_msg.clone(),
                    _ => Message::FinishFirstStart,
                }));

            root.content_dialog(dialog)
        }
    }
}
