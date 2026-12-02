//! Native WinUI 3 Modal Dialogs (`Properties`, `Edit Note`, `Advanced Clipboard`, `About`).

use crate::state::{ActiveDialog, BulkUninstallerApp, Message};
use bcu_core::uninstaller::{RestorePointsMode, TargetMatchResult, UninstallStatus};
use bcu_core::{format_clipboard_template, format_kb};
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

            let cert_line = match &entry.certificate_info {
                Some(ci) => format!(
                    "{} — Subject: {} | Issuer: {}",
                    entry.certificate.label(),
                    ci.subject,
                    ci.issuer
                ),
                None => entry.certificate.label().to_string(),
            };

            let fields: &[(&str, String)] = &[
                ("Display Name", entry.display_name.clone()),
                ("Publisher", entry.publisher.clone()),
                ("Version", entry.display_version.clone()),
                ("Install Date", entry.install_date.clone().unwrap_or_default()),
                ("Size", entry.format_size()),
                ("Architecture", entry.is_64_bit.label().to_string()),
                (
                    "Uninstaller Kind",
                    entry.uninstaller_kind.display_name().to_string(),
                ),
                ("Discovery Source", format!("{:?}", entry.discovery_source)),
                ("Certificate", cert_line),
                ("Integrity", entry.integrity().label().to_string()),
                (
                    "Install Location",
                    entry
                        .install_location
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default(),
                ),
                (
                    "Uninstall String",
                    entry.uninstall_string.clone().unwrap_or_default(),
                ),
                (
                    "Quiet Uninstall String",
                    entry.quiet_uninstall_string.clone().unwrap_or_default(),
                ),
                (
                    "Registry Path",
                    entry.registry_path.clone().unwrap_or_default(),
                ),
                (
                    "Product Code (GUID)",
                    entry.bundle_provider_key.clone().unwrap_or_default(),
                ),
                ("About URL", entry.about_url.clone().unwrap_or_default()),
                ("Custom Note", entry.custom_note.clone().unwrap_or_default()),
            ];

            let rows: Vec<View> = fields
                .iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| {
                    Grid::new()
                        .columns([GridLength::Pixel(160.0), GridLength::STAR])
                        .column_spacing(10.0)
                        .children((
                            TextBlock::new()
                                .grid_column(0)
                                .text(*k)
                                .font_weight(FontWeight::SEMI_BOLD),
                            TextBlock::new()
                                .grid_column(1)
                                .text(v)
                                .is_text_selection_enabled(true)
                                .text_wrapping(TextWrapping::Wrap),
                        ))
                        .into()
                })
                .collect();

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(format!("Properties — {}", entry.display_name))
                .close_button_text("Close")
                .content(
                    ScrollViewer::new()
                        .max_height(460.0)
                        .min_width(540.0)
                        .content(StackPanel::new().spacing(6.0).children(rows)),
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
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        Button::new()
                            .content(cap_btn_label)
                            .is_enabled(app.target_state.countdown_secs == 0)
                            .on_click(context.message(Message::StartWindowCaptureCountdown)),
                        Button::new()
                            .content("Browse EXE / Shortcut...")
                            .on_click(context.message(Message::PickTargetExecutable)),
                        Button::new()
                            .content("Browse Folder...")
                            .on_click(context.message(Message::PickTargetFolder)),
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
                        .min_width(540.0)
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
                        .max_height(520.0)
                        .min_width(580.0)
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
                        .min_width(600.0)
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
    }
}
