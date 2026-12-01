//! Native WinUI 3 Modal Dialogs (`Properties`, `Edit Note`, `Advanced Clipboard`, `About`).

use crate::state::{ActiveDialog, BulkUninstallerApp, Message};
use bcu_core::format_clipboard_template;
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
    }
}
