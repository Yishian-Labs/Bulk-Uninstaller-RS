//! Native WinUI 3 Modal Dialogs (`Properties`, `Edit Note`, `RenameKey`, `Advanced Clipboard`,
//! `TargetWindow`, `UninstallWizard`, `UninstallProgress`, `JunkReview`, `FirstStart`, `About`).

use crate::leftovers_page::confidence_badge_style;
use crate::state::{ActiveDialog, BulkUninstallerApp, Message, SettingOp};
use bcu_core::uninstaller::{RestorePointsMode, TargetMatchResult};
use bcu_core::{
    format_clipboard_template, format_kb, tr_fmt, tr_key, ConfidenceLevel, ThemePreference,
    BCU_LANGUAGES,
};
use std::rc::Rc;
use windows_reactor::*;

pub fn attach_active_dialog(
    root: View,
    app: &BulkUninstallerApp,
    context: &mut ViewContext<BulkUninstallerApp>,
) -> View {
    let lang = app.lang();
    match &app.dialog {
        ActiveDialog::None => root,
        ActiveDialog::Properties {
            ids,
            active_idx,
            reg_values,
        } => {
            let Some(entry) = ids
                .get(*active_idx)
                .and_then(|id| app.apps.iter().find(|a| &a.id == id))
            else {
                return root;
            };

            let yn = |b: bool| {
                tr_key(lang, if b { "common.yes" } else { "common.no" }).to_string()
            };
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

            let render_kv_rows = |items: Vec<(String, String)>| -> View {
                let rows: Vec<View> = items
                    .into_iter()
                    .map(|(k, v)| {
                        Border::new()
                            .padding(Thickness::xy(4.0, 3.0))
                            .border_brush(ThemeBrush::CardStroke)
                            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                            .content(
                                Grid::new()
                                    .columns([GridLength::Pixel(176.0), GridLength::STAR])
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

            let prop_tabs = [
                tr_key(lang, "props.tab.overview"),
                tr_key(lang, "props.tab.fileinfo"),
                tr_key(lang, "props.tab.registry"),
                tr_key(lang, "props.tab.cert"),
            ];
            let prop_tab_buttons: Vec<KeyedView> = prop_tabs
                .iter()
                .enumerate()
                .map(|(i, lbl)| {
                    let active = app.properties_tab == i;
                    let btn = Button::new()
                        .style(if active {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Subtle
                        })
                        .padding(Thickness::xy(8.0, 5.0))
                        .content(TextBlock::new().text(*lbl).font_size(12.5))
                        .on_click(context.message(Message::PropertiesTabChanged(i)));
                    keyed(format!("prop_tab_{i}_{active}"), btn)
                })
                .collect();
            let tab_bar = ScrollViewer::new()
                .horizontal_scroll_bar_visibility(ScrollBarVisibility::Auto)
                .vertical_scroll_bar_visibility(ScrollBarVisibility::Disabled)
                .content(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(4.0)
                        .keyed_children(prop_tab_buttons),
                );

            let k_str = |key: &str| tr_key(lang, key).to_string();

            let tab_body: View = match app.properties_tab {
                1 => {
                    let file_size_str = entry
                        .uninstaller_full_filename
                        .as_ref()
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| format_kb((m.len() / 1024).max(1)))
                        .unwrap_or_else(|| "—".to_string());
                    let mut items = vec![
                        (
                            k_str("col.kind"),
                            entry.uninstaller_kind.display_name_i18n(lang).to_string(),
                        ),
                        (
                            k_str("settings.det.grp_sources"),
                            format!("{:?}", entry.discovery_source),
                        ),
                        (k_str("props.uninstall_possible"), yn(entry.uninstall_possible())),
                        (k_str("props.quiet_possible"), yn(entry.quiet_uninstall_possible())),
                        (k_str("col.uninstall_cmd"), opt_str(entry.uninstall_string.as_deref())),
                        (k_str("col.quiet_cmd"), opt_str(entry.quiet_uninstall_string.as_deref())),
                        (k_str("props.modify_path"), opt_str(entry.modify_path.as_deref())),
                        (k_str("props.uninst_file"), opt_path(entry.uninstaller_full_filename.as_ref())),
                        (k_str("props.file_size"), file_size_str),
                        (k_str("props.uninst_loc"), opt_path(entry.uninstaller_location.as_ref())),
                        (k_str("col.install_loc"), opt_path(entry.install_location.as_ref())),
                        (k_str("col.install_src"), opt_path(entry.install_source.as_ref())),
                        (k_str("props.display_icon"), opt_str(entry.display_icon.as_deref())),
                    ];
                    if !entry.sorted_executables.is_empty() {
                        let list = entry
                            .sorted_executables
                            .iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        items.push((k_str("props.execs"), list));
                    }
                    if !entry.additional_junk_paths.is_empty() {
                        let junk = entry
                            .additional_junk_paths
                            .iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        items.push((k_str("props.extra_paths"), junk));
                    }
                    render_kv_rows(items)
                }
                2 => {
                    let reg_items = vec![
                        (k_str("col.unregistered"), yn(entry.is_orphaned)),
                        (k_str("ctx.app.copy_reg"), opt_str(entry.registry_path.as_deref())),
                        (k_str("col.reg_key"), opt_str(entry.registry_key_name.as_deref())),
                        (k_str("props.parent_key"), opt_str(entry.parent_key_name.as_deref())),
                        (k_str("col.guid"), opt_str(entry.bundle_provider_key.as_deref())),
                        (k_str("props.rating_id"), opt_str(entry.rating_id.as_deref())),
                    ];
                    let mut parts: Vec<View> = vec![render_kv_rows(reg_items)];
                    if let Some(reg) = entry.registry_path.clone() {
                        let eid = entry.id.clone();
                        parts.push(
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .spacing(8.0)
                                .children((
                                    Button::new()
                                        .content(tr_key(lang, "props.open_regedit"))
                                        .on_click(context.message(Message::OpenAppRegedit(reg))),
                                    Button::new()
                                        .content(tr_key(lang, "ctx.app.rename_reg"))
                                        .on_click(context.message(Message::OpenRenameKey(Some(eid)))),
                                ))
                                .into(),
                        );
                    }
                    if !reg_values.is_empty() {
                        parts.push(
                            TextBlock::new()
                                .text(format!("{} ({})", tr_key(lang, "props.reg_values"), reg_values.len()))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .margin(Thickness::new(0.0, 6.0, 0.0, 2.0))
                                .into(),
                        );
                        parts.push(render_kv_rows(reg_values.clone()));
                    } else if !entry.is_registered {
                        parts.push(
                            TextBlock::new()
                                .text(tr_key(lang, "props.err.no_reg"))
                                .font_size(12.0)
                                .foreground(Color::argb(180, 200, 200, 200))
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
                        None => ("—".to_string(), "—".to_string(), yn(false)),
                    };
                    let mut cert_items = vec![
                        (k_str("col.certificate"), entry.certificate.label_i18n(lang).to_string()),
                        (k_str("props.chain_verified"), valid),
                        (k_str("props.subject"), subj),
                        (k_str("props.issuer"), iss),
                    ];
                    let tested: Vec<String> = entry
                        .sorted_executables
                        .iter()
                        .take(2)
                        .chain(entry.uninstaller_full_filename.iter())
                        .map(|p| p.to_string_lossy().to_string())
                        .collect();
                    if !tested.is_empty() {
                        cert_items.push((k_str("props.checked_bins"), tested.join("\n")));
                    }
                    render_kv_rows(cert_items)
                }
                _ => render_kv_rows(vec![
                    (k_str("col.name"), or_dash(&entry.display_name)),
                    (k_str("props.raw_name"), opt_str(entry.raw_display_name.as_deref())),
                    (k_str("props.trimmed_name"), or_dash(&entry.display_name_trimmed())),
                    (k_str("col.publisher"), or_dash(&entry.publisher)),
                    (k_str("props.trimmed_pub"), or_dash(&entry.publisher_trimmed())),
                    (k_str("col.version"), or_dash(&entry.display_version)),
                    (k_str("col.install_date"), opt_str(entry.install_date.as_deref())),
                    (k_str("col.size"), entry.format_size()),
                    (k_str("col.is64"), entry.is_64_bit.label_i18n(lang).to_string()),
                    (
                        k_str("col.kind"),
                        entry.uninstaller_kind.display_name_i18n(lang).to_string(),
                    ),
                    (k_str("col.certificate"), entry.certificate.label_i18n(lang).to_string()),
                    (k_str("col.integrity"), entry.integrity().label_i18n(lang).to_string()),
                    (k_str("props.uninstall_possible"), yn(entry.uninstall_possible())),
                    (k_str("props.quiet_possible"), yn(entry.quiet_uninstall_possible())),
                    (k_str("col.unregistered"), yn(entry.is_orphaned)),
                    (k_str("col.syscomp"), yn(entry.system_component)),
                    (k_str("col.protected"), yn(entry.is_protected)),
                    (k_str("col.update"), yn(entry.is_update)),
                    (k_str("col.script_tweak"), yn(entry.is_script_tweak)),
                    (k_str("col.web_browser"), yn(entry.is_web_browser)),
                    (k_str("col.startup"), yn(entry.has_startups)),
                    (k_str("col.valid"), yn(entry.is_valid)),
                    (k_str("col.guid"), opt_str(entry.bundle_provider_key.as_deref())),
                    (k_str("props.rating_id"), opt_str(entry.rating_id.as_deref())),
                    (k_str("col.install_loc"), opt_path(entry.install_location.as_ref())),
                    (k_str("col.install_src"), opt_path(entry.install_source.as_ref())),
                    (k_str("props.uninst_file"), opt_path(entry.uninstaller_full_filename.as_ref())),
                    (k_str("col.uninstall_cmd"), opt_str(entry.uninstall_string.as_deref())),
                    (k_str("col.quiet_cmd"), opt_str(entry.quiet_uninstall_string.as_deref())),
                    (k_str("props.modify_path"), opt_str(entry.modify_path.as_deref())),
                    (k_str("col.about_url"), opt_str(entry.about_url.as_deref())),
                    (k_str("props.comment"), opt_str(entry.comment.as_deref())),
                    (k_str("col.note"), opt_str(entry.custom_note.as_deref())),
                    (k_str("ctx.app.copy_reg"), opt_str(entry.registry_path.as_deref())),
                ]),
            };

            let mut header_children: Vec<View> = Vec::new();
            if ids.len() > 1 {
                let prev_i = active_idx.saturating_sub(1);
                let next_i = (*active_idx + 1).min(ids.len() - 1);
                header_children.push(
                    Grid::new()
                        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                        .column_spacing(8.0)
                        .children((
                            Button::new()
                                .grid_column(0)
                                .content(tr_key(lang, "props.prev"))
                                .is_enabled(*active_idx > 0)
                                .on_click(context.message(Message::PropertiesSwitchApp(prev_i))),
                            TextBlock::new()
                                .grid_column(1)
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .vertical_alignment(VerticalAlignment::Center)
                                .text(format!(
                                    "{} / {} — {}",
                                    active_idx + 1,
                                    ids.len(),
                                    entry.display_name
                                ))
                                .font_weight(FontWeight::SEMI_BOLD),
                            Button::new()
                                .grid_column(2)
                                .content(tr_key(lang, "props.next"))
                                .is_enabled(*active_idx + 1 < ids.len())
                                .on_click(context.message(Message::PropertiesSwitchApp(next_i))),
                        ))
                        .into(),
                );
            }
            header_children.push(tab_bar.into());
            header_children.push(
                ScrollViewer::new()
                    .max_height(420.0)
                    .content(tab_body)
                    .into(),
            );

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_fmt(lang, "props.title", &[&entry.display_name]))
                .primary_button_text(tr_key(lang, "props.save_file"))
                .close_button_text(tr_key(lang, "common.close"))
                .content(
                    StackPanel::new()
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .spacing(8.0)
                        .children(header_children),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::ExportPropertiesTxt
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::EditNote => {
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "dlg.note.title"))
                .primary_button_text(tr_key(lang, "common.save"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .default_button(ContentDialogButton::Primary)
                .content(
                    TextBox::new()
                        .min_width(400.0)
                        .placeholder_text(tr_key(lang, "dlg.note.ph"))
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
        ActiveDialog::RenameKey { reg_path, draft, .. } => {
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "dlg.rename.title"))
                .primary_button_text(tr_key(lang, "common.save"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new().min_width(420.0).spacing(8.0).children((
                        TextBlock::new()
                            .text(tr_fmt(lang, "dlg.rename.desc", &[reg_path]))
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap),
                        TextBox::new()
                            .text(draft)
                            .on_text_changed(context.callback(|s: Rc<str>| {
                                Message::RenameDraftChanged(s.to_string())
                            })),
                    )),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::ConfirmRenameKey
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
                .title(tr_key(lang, "dlg.clip.title"))
                .primary_button_text(tr_key(lang, "dlg.clip.copy"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new().min_width(480.0).spacing(8.0).children((
                        TextBlock::new()
                            .text("{DisplayName}, {Publisher}, {DisplayVersion}, {InstallDate}, {EstimatedSize}, {RegistryPath}, {UninstallerKind}, {UninstallString}, {QuietUninstallString}, {Comment}, {BundleProviderKey}, {InstallLocation}, {AboutUrl}, {CustomNote}")
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap),
                        TextBox::new()
                            .text(&app.clipboard_template_draft)
                            .on_text_changed(context.callback(|s: Rc<str>| {
                                Message::ClipboardTemplateDraftChanged(s.to_string())
                            })),
                        TextBlock::new()
                            .text(preview)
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
                .title(tr_key(lang, "dlg.about.title"))
                .close_button_text(tr_key(lang, "common.close"))
                .content(
                    StackPanel::new().spacing(8.0).min_width(420.0).children((
                        TextBlock::new()
                            .text(concat!("Bulk-Uninstaller-RS v", env!("CARGO_PKG_VERSION")))
                            .font_size(18.0)
                            .font_weight(FontWeight::SEMI_BOLD),
                        TextBlock::new()
                            .text(tr_key(lang, "dlg.about.desc"))
                            .text_wrapping(TextWrapping::Wrap),
                        TextBlock::new()
                            .text(tr_key(lang, "about.license"))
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
                        .map(|a| {
                            format!(
                                "{} ({})",
                                a.display_name,
                                a.uninstaller_kind.display_name_i18n(lang)
                            )
                        })
                        .unwrap_or_else(|| app_id.clone());
                    let sub = matched
                        .map(|a| {
                            format!(
                                "{}: {} • {}: {}",
                                tr_key(lang, "col.publisher"),
                                a.publisher,
                                tr_key(lang, "col.size"),
                                a.format_size()
                            )
                        })
                        .unwrap_or_default();
                    let sel_id = app_id.clone();
                    Border::new()
                        .padding(Thickness::uniform(10.0))
                        .corner_radius(CornerRadius::uniform(6.0))
                        .background(Color::argb(40, 46, 160, 67))
                        .content(
                            StackPanel::new().spacing(6.0).children((
                                TextBlock::new()
                                    .text(tr_fmt(lang, "target.matched", &[&title]))
                                    .font_weight(FontWeight::SEMI_BOLD)
                                    .text_wrapping(TextWrapping::Wrap),
                                TextBlock::new().text(sub).font_size(12.0),
                                TextBlock::new()
                                    .text(resolved_path.display().to_string())
                                    .font_size(12.0)
                                    .text_wrapping(TextWrapping::Wrap),
                                StackPanel::new()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(8.0)
                                    .children((
                                        Button::new()
                                            .content(tr_key(lang, "target.select_list"))
                                            .on_click(context.message(
                                                Message::SelectMatchedTargetApp(sel_id),
                                            )),
                                        Button::new()
                                            .content(tr_key(lang, "target.uninstall_btn"))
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
                                .text(tr_fmt(lang, "target.standalone", &[&syn.display_name]))
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(format!(
                                    "{}: {} • {}: {}",
                                    tr_key(lang, "col.size"),
                                    syn.format_size(),
                                    tr_key(lang, "props.execs"),
                                    syn.sorted_executables.len()
                                ))
                                .font_size(12.0),
                            TextBlock::new()
                                .text(resolved_path.display().to_string())
                                .font_size(12.0)
                                .text_wrapping(TextWrapping::Wrap),
                            Button::new()
                                .content(tr_key(lang, "target.force_dir"))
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
                    .text(tr_key(lang, "target.hint"))
                    .font_size(12.0)
                    .foreground(Color::argb(180, 200, 200, 200))
                    .into(),
            };

            let cap_btn_label = if app.target_state.countdown_secs > 0 {
                tr_fmt(
                    lang,
                    "target.capturing",
                    &[&app.target_state.countdown_secs.to_string()],
                )
            } else {
                tr_key(lang, "target.capture").to_string()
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
                                    .content(tr_key(lang, "target.browse_exe"))
                                    .on_click(context.message(Message::PickTargetExecutable)),
                                Button::new()
                                    .content(tr_key(lang, "target.browse_dir"))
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
                            .placeholder_text(tr_key(lang, "target.ph"))
                            .text(&app.target_state.path_draft)
                            .on_text_changed(context.callback(|s: Rc<str>| {
                                Message::TargetPathChanged(s.to_string())
                            })),
                        Button::new()
                            .grid_column(1)
                            .content(tr_key(lang, "target.inspect"))
                            .on_click(context.message(Message::ResolveTargetDraft)),
                    ))
                    .into(),
            );
            body_children.push(match_panel);

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "dlg.target.title"))
                .close_button_text(tr_key(lang, "common.close"))
                .content(
                    StackPanel::new()
                        .max_width(492.0)
                        .spacing(10.0)
                        .children(body_children),
                )
                .on_closed(context.callback(|_| Message::CloseDialog));

            root.content_dialog(dialog)
        }
        ActiveDialog::ProtectedWarning {
            protected_names,
            clean_apps,
            ..
        } => {
            let list_txt = protected_names.join("\n• ");
            let body = StackPanel::new().spacing(8.0).max_width(490.0).children((
                TextBlock::new()
                    .text(tr_key(lang, "wiz.prot.title"))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .text_wrapping(TextWrapping::Wrap),
                ScrollViewer::new().max_height(220.0).content(
                    TextBlock::new()
                        .text(tr_fmt(lang, "wiz.prot.desc", &[&format!("• {list_txt}")]))
                        .font_size(12.5)
                        .text_wrapping(TextWrapping::Wrap),
                ),
            ));
            let mut dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "wiz.title"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .content(body);
            if !clean_apps.is_empty() {
                dialog = dialog
                    .primary_button_text(tr_key(lang, "wiz.prot.continue_excl"))
                    .default_button(ContentDialogButton::Primary)
                    .on_closed(context.callback(|res: ContentDialogResult| {
                        if res == ContentDialogResult::Primary {
                            Message::WizardProceedWithoutProtected
                        } else {
                            Message::CloseDialog
                        }
                    }));
            } else {
                dialog = dialog.on_closed(context.callback(|_| Message::CloseDialog));
            }
            root.content_dialog(dialog)
        }
        ActiveDialog::UninstallWizard => {
            let wiz = &app.wizard;
            let step = wiz.step.min(4);
            let included_entries: Vec<&bcu_core::uninstaller::BulkUninstallEntry> = wiz
                .entries
                .iter()
                .filter(|(_, inc)| *inc)
                .map(|(e, _)| e)
                .collect();

            let page_body: View = match step {
                0 => {
                    // 1/5 Related apps
                    let rel_rows: Vec<View> = wiz
                        .related_candidates
                        .iter()
                        .enumerate()
                        .map(|(idx, (rel, checked))| {
                            CheckBox::new()
                                .content(format!(
                                    "{} ({})",
                                    rel.display_name,
                                    rel.uninstaller_kind.display_name_i18n(lang)
                                ))
                                .is_checked(*checked)
                                .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                                    Message::WizardToggleRelated(idx, v.unwrap_or(false))
                                }))
                                .into()
                        })
                        .collect();
                    StackPanel::new()
                        .spacing(8.0)
                        .children((
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p1.h"))
                                .font_size(15.0)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p1.desc"))
                                .font_size(12.0)
                                .foreground(Color::argb(200, 210, 210, 210))
                                .text_wrapping(TextWrapping::Wrap),
                            ScrollViewer::new()
                                .max_height(300.0)
                                .content(StackPanel::new().spacing(4.0).children(rel_rows)),
                        ))
                        .into()
                }
                1 => {
                    // 2/5 Confirmation table + reorder + Intelligent sort
                    let total_rows = wiz.entries.len();
                    let mut rows: Vec<View> = vec![
                        Border::new()
                            .padding(Thickness::xy(8.0, 5.0))
                            .background(Color::argb(26, 255, 255, 255))
                            .content(
                                Grid::new()
                                    .columns([
                                        GridLength::STAR,
                                        GridLength::Pixel(64.0),
                                        GridLength::Pixel(64.0),
                                        GridLength::Pixel(110.0),
                                        GridLength::Pixel(54.0),
                                    ])
                                    .column_spacing(6.0)
                                    .children((
                                        TextBlock::new()
                                            .grid_column(0)
                                            .text(tr_key(lang, "wiz.p2.col_name"))
                                            .font_size(11.5)
                                            .font_weight(FontWeight::SEMI_BOLD),
                                        TextBlock::new()
                                            .grid_column(1)
                                            .text(tr_key(lang, "wiz.p2.col_uninst"))
                                            .font_size(11.5)
                                            .font_weight(FontWeight::SEMI_BOLD),
                                        TextBlock::new()
                                            .grid_column(2)
                                            .text(tr_key(lang, "wiz.p2.col_quiet"))
                                            .font_size(11.5)
                                            .font_weight(FontWeight::SEMI_BOLD),
                                        TextBlock::new()
                                            .grid_column(3)
                                            .text(tr_key(lang, "wiz.p2.col_loc"))
                                            .font_size(11.5)
                                            .font_weight(FontWeight::SEMI_BOLD),
                                        TextBlock::new().grid_column(4).text(""),
                                    )),
                            )
                            .into(),
                    ];

                    for (idx, (entry, included)) in wiz.entries.iter().enumerate() {
                        let loc_txt = entry
                            .app
                            .install_location
                            .as_ref()
                            .or(entry.app.uninstaller_location.as_ref())
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_default();
                        let quiet_cell: View = if entry.quiet_possible {
                            CheckBox::new()
                                .grid_column(2)
                                .min_width(24.0)
                                .is_checked(entry.is_quiet)
                                .on_is_checked_changed(context.callback(move |v: Option<bool>| {
                                    Message::WizardToggleEntryQuiet(idx, v.unwrap_or(false))
                                }))
                                .into()
                        } else {
                            TextBlock::new()
                                .grid_column(2)
                                .text("—")
                                .font_size(12.0)
                                .foreground(Color::argb(140, 200, 200, 200))
                                .vertical_alignment(VerticalAlignment::Center)
                                .into()
                        };
                        rows.push(
                            Border::new()
                                .padding(Thickness::xy(8.0, 4.0))
                                .border_brush(ThemeBrush::CardStroke)
                                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                                .content(
                                    Grid::new()
                                        .columns([
                                            GridLength::STAR,
                                            GridLength::Pixel(64.0),
                                            GridLength::Pixel(64.0),
                                            GridLength::Pixel(110.0),
                                            GridLength::Pixel(54.0),
                                        ])
                                        .column_spacing(6.0)
                                        .children((
                                            TextBlock::new()
                                                .grid_column(0)
                                                .text(&entry.app.display_name)
                                                .font_size(12.0)
                                                .text_trimming(TextTrimming::CharacterEllipsis)
                                                .vertical_alignment(VerticalAlignment::Center)
                                                .tooltip(&entry.app.display_name),
                                            CheckBox::new()
                                                .grid_column(1)
                                                .min_width(24.0)
                                                .is_checked(*included)
                                                .on_is_checked_changed(context.callback(
                                                    move |v: Option<bool>| {
                                                        Message::WizardToggleEntryIncluded(
                                                            idx,
                                                            v.unwrap_or(false),
                                                        )
                                                    },
                                                )),
                                            quiet_cell,
                                            TextBlock::new()
                                                .grid_column(3)
                                                .text(&loc_txt)
                                                .font_size(11.5)
                                                .text_trimming(TextTrimming::CharacterEllipsis)
                                                .vertical_alignment(VerticalAlignment::Center)
                                                .tooltip(loc_txt),
                                            StackPanel::new()
                                                .grid_column(4)
                                                .orientation(Orientation::Horizontal)
                                                .spacing(2.0)
                                                .children((
                                                    Button::new()
                                                        .padding(Thickness::xy(5.0, 2.0))
                                                        .is_enabled(idx > 0)
                                                        .content(TextBlock::new().text("↑").font_size(11.0))
                                                        .on_click(context.message(
                                                            Message::WizardMoveEntry(idx, -1),
                                                        )),
                                                    Button::new()
                                                        .padding(Thickness::xy(5.0, 2.0))
                                                        .is_enabled(idx + 1 < total_rows)
                                                        .content(TextBlock::new().text("↓").font_size(11.0))
                                                        .on_click(context.message(
                                                            Message::WizardMoveEntry(idx, 1),
                                                        )),
                                                )),
                                        )),
                                )
                                .into(),
                        );
                    }

                    StackPanel::new()
                        .spacing(8.0)
                        .children((
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p2.h"))
                                .font_size(15.0)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p2.desc"))
                                .font_size(12.0)
                                .foreground(Color::argb(200, 210, 210, 210))
                                .text_wrapping(TextWrapping::Wrap),
                            Border::new()
                                .border_brush(ThemeBrush::CardStroke)
                                .border_thickness(Thickness::uniform(1.0))
                                .corner_radius(CornerRadius::uniform(5.0))
                                .content(
                                    ScrollViewer::new()
                                        .max_height(250.0)
                                        .content(StackPanel::new().children(rows)),
                                ),
                            Button::new()
                                .horizontal_alignment(HorizontalAlignment::Right)
                                .content(tr_key(lang, "wiz.p2.smart_sort"))
                                .on_click(context.message(Message::WizardSmartSortNow)),
                        ))
                        .into()
                }
                2 => {
                    // 3/5 Running / Locking Processes (auto-refreshed + Terminate / Terminate All)
                    let mut proc_rows: Vec<View> = Vec::new();
                    for p in &wiz.running_processes {
                        let path_txt = p
                            .exe_path
                            .as_ref()
                            .map(|x| x.to_string_lossy().to_string())
                            .unwrap_or_default();
                        proc_rows.push(
                            Border::new()
                                .padding(Thickness::xy(8.0, 5.0))
                                .border_brush(ThemeBrush::CardStroke)
                                .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
                                .content(
                                    Grid::new()
                                        .columns([
                                            GridLength::Pixel(130.0),
                                            GridLength::Pixel(56.0),
                                            GridLength::STAR,
                                            GridLength::Auto,
                                        ])
                                        .column_spacing(6.0)
                                        .children((
                                            TextBlock::new()
                                                .grid_column(0)
                                                .text(&p.exe_name)
                                                .font_weight(FontWeight::SEMI_BOLD)
                                                .font_size(12.0)
                                                .text_trimming(TextTrimming::CharacterEllipsis)
                                                .vertical_alignment(VerticalAlignment::Center),
                                            TextBlock::new()
                                                .grid_column(1)
                                                .text(format!("{}", p.pid))
                                                .font_size(12.0)
                                                .vertical_alignment(VerticalAlignment::Center),
                                            TextBlock::new()
                                                .grid_column(2)
                                                .text(&path_txt)
                                                .font_size(11.5)
                                                .text_trimming(TextTrimming::CharacterEllipsis)
                                                .vertical_alignment(VerticalAlignment::Center)
                                                .tooltip(path_txt),
                                            Button::new()
                                                .grid_column(3)
                                                .padding(Thickness::xy(8.0, 3.0))
                                                .content(tr_key(lang, "wiz.p3.terminate"))
                                                .on_click(context.message(
                                                    Message::WizardTerminateSingleProcess(p.pid),
                                                )),
                                        )),
                                )
                                .into(),
                        );
                    }
                    StackPanel::new()
                        .spacing(8.0)
                        .children((
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p3.h"))
                                .font_size(15.0)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p3.desc"))
                                .font_size(12.0)
                                .foreground(Color::argb(200, 210, 210, 210))
                                .text_wrapping(TextWrapping::Wrap),
                            Border::new()
                                .border_brush(ThemeBrush::CardStroke)
                                .border_thickness(Thickness::uniform(1.0))
                                .corner_radius(CornerRadius::uniform(5.0))
                                .content(
                                    ScrollViewer::new()
                                        .max_height(240.0)
                                        .content(StackPanel::new().children(proc_rows)),
                                ),
                            StackPanel::new()
                                .orientation(Orientation::Horizontal)
                                .horizontal_alignment(HorizontalAlignment::Right)
                                .spacing(8.0)
                                .children((
                                    Button::new()
                                        .content(tr_key(lang, "wiz.recheck"))
                                        .on_click(context.message(
                                            Message::WizardRefreshRunningProcesses,
                                        )),
                                    Button::new()
                                        .style(ButtonStyle::Accent)
                                        .is_enabled(!wiz.running_processes.is_empty())
                                        .content(tr_key(lang, "wiz.p3.terminate_all"))
                                        .on_click(context.message(
                                            Message::WizardKillRunningProcesses,
                                        )),
                                )),
                        ))
                        .into()
                }
                3 => {
                    // 4/5 Full 3-Group Uninstallation Settings
                    let ws = &wiz.settings;
                    let group_card = |title_key: &str, inner: View| -> View {
                        Border::new()
                            .padding(Thickness::uniform(10.0))
                            .corner_radius(CornerRadius::uniform(6.0))
                            .background(Color::argb(18, 255, 255, 255))
                            .border_brush(ThemeBrush::CardStroke)
                            .border_thickness(Thickness::uniform(1.0))
                            .content(
                                StackPanel::new().spacing(4.0).children((
                                    TextBlock::new()
                                        .text(tr_key(lang, title_key))
                                        .font_weight(FontWeight::SEMI_BOLD)
                                        .font_size(12.5),
                                    inner,
                                )),
                            )
                            .into()
                    };

                    let grp_general = group_card(
                        "wiz.p4.grp_gen",
                        StackPanel::new()
                            .spacing(2.0)
                            .children((
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.shutdown"))
                                    .is_checked(ws.prevent_shutdown)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardTogglePreventShutdown(v.unwrap_or(true))
                                    })),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.restore"))
                                    .is_checked(ws.restore_points_mode == RestorePointsMode::Always)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleRestorePoint(v.unwrap_or(false))
                                    })),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.sort"))
                                    .is_checked(ws.intelligent_sorting)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleIntelligentSort(v.unwrap_or(true))
                                    })),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.disable_prot"))
                                    .is_checked(ws.disable_protection)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleDisableProtection(v.unwrap_or(false))
                                    })),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.simulate"))
                                    .is_checked(ws.simulate)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleSimulate(v.unwrap_or(false))
                                    })),
                            ))
                            .into(),
                    );

                    let grp_quiet = group_card(
                        "wiz.p4.grp_quiet",
                        StackPanel::new()
                            .spacing(2.0)
                            .children((
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.autokill"))
                                    .is_checked(ws.auto_kill_stuck_quiet)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleAutoKillStuck(v.unwrap_or(true))
                                    })),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.retry"))
                                    .is_checked(ws.retry_failed_once)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleRetryFailed(v.unwrap_or(true))
                                    })),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.generate"))
                                    .is_checked(ws.quiet_automatization)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleGenerateQuiet(v.unwrap_or(true))
                                    })),
                                Border::new()
                                    .padding(Thickness::new(20.0, 0.0, 0.0, 0.0))
                                    .content(
                                        CheckBox::new()
                                            .content(tr_key(lang, "wiz.p4.gen_stuck"))
                                            .is_enabled(ws.quiet_automatization)
                                            .is_checked(ws.quiet_automatization_kill_stuck)
                                            .on_is_checked_changed(context.callback(
                                                |v: Option<bool>| {
                                                    Message::WizardToggleGenStuckKill(
                                                        v.unwrap_or(true),
                                                    )
                                                },
                                            )),
                                    ),
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.daemon"))
                                    .is_checked(ws.use_quiet_daemon)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleDaemon(v.unwrap_or(false))
                                    })),
                            ))
                            .into(),
                    );

                    let grp_conc = group_card(
                        "wiz.p4.grp_conc",
                        StackPanel::new()
                            .spacing(4.0)
                            .children((
                                CheckBox::new()
                                    .content(tr_key(lang, "wiz.p4.conc"))
                                    .is_checked(ws.concurrency_enabled)
                                    .on_is_checked_changed(context.callback(|v: Option<bool>| {
                                        Message::WizardToggleConcurrent(v.unwrap_or(true))
                                    })),
                                StackPanel::new()
                                    .orientation(Orientation::Horizontal)
                                    .spacing(8.0)
                                    .children((
                                        TextBlock::new()
                                            .text(tr_key(lang, "wiz.p4.max_conc"))
                                            .vertical_alignment(VerticalAlignment::Center),
                                        Button::new()
                                            .padding(Thickness::xy(8.0, 2.0))
                                            .is_enabled(ws.concurrency_enabled)
                                            .content("-")
                                            .on_click(context.message(
                                                Message::WizardChangeMaxConcurrent(-1),
                                            )),
                                        TextBlock::new()
                                            .text(format!("{}", ws.max_concurrent))
                                            .font_weight(FontWeight::SEMI_BOLD)
                                            .vertical_alignment(VerticalAlignment::Center),
                                        Button::new()
                                            .padding(Thickness::xy(8.0, 2.0))
                                            .is_enabled(ws.concurrency_enabled)
                                            .content("+")
                                            .on_click(context.message(
                                                Message::WizardChangeMaxConcurrent(1),
                                            )),
                                    )),
                                Border::new()
                                    .padding(Thickness::new(20.0, 0.0, 0.0, 0.0))
                                    .content(
                                        CheckBox::new()
                                            .content(tr_key(lang, "wiz.p4.one_loud"))
                                            .is_enabled(ws.concurrency_enabled)
                                            .is_checked(ws.one_loud_limit)
                                            .on_is_checked_changed(context.callback(
                                                |v: Option<bool>| {
                                                    Message::WizardToggleOneLoud(v.unwrap_or(true))
                                                },
                                            )),
                                    ),
                            ))
                            .into(),
                    );

                    StackPanel::new()
                        .spacing(8.0)
                        .children((
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p4.h"))
                                .font_size(15.0)
                                .font_weight(FontWeight::SEMI_BOLD),
                            ScrollViewer::new().max_height(330.0).content(
                                StackPanel::new().spacing(8.0).children((
                                    grp_general,
                                    grp_quiet,
                                    grp_conc,
                                )),
                            ),
                        ))
                        .into()
                }
                _ => {
                    // 5/5 Final Summary + BEGIN UNINSTALLATION
                    let app_count = included_entries.len();
                    let quiet_count = included_entries.iter().filter(|e| e.is_quiet).count();
                    let loud_count = app_count.saturating_sub(quiet_count);
                    let total_kb: u64 = included_entries
                        .iter()
                        .map(|e| e.app.estimated_size_kb)
                        .sum();
                    let rp_val = match wiz.settings.restore_points_mode {
                        RestorePointsMode::Always => tr_key(lang, "common.yes"),
                        RestorePointsMode::Ask => tr_key(lang, "common.ask"),
                        RestorePointsMode::Never => tr_key(lang, "common.no"),
                    };
                    let silent_val = if quiet_count == 0 {
                        tr_key(lang, "common.no").to_string()
                    } else if quiet_count == app_count {
                        tr_key(lang, "common.yes").to_string()
                    } else {
                        tr_fmt(
                            lang,
                            "wiz.p5.sum_some_silent",
                            &[&quiet_count.to_string(), &app_count.to_string()],
                        )
                    };
                    let conc_val = if wiz.settings.concurrency_enabled {
                        tr_fmt(
                            lang,
                            "wiz.p5.sum_conc",
                            &[&wiz.settings.max_concurrent.to_string()],
                        )
                    } else {
                        tr_key(lang, "common.no").to_string()
                    };
                    let other_val = if wiz.settings.simulate {
                        tr_key(lang, "wiz.p5.sum_sim_only").to_string()
                    } else if wiz.settings.disable_protection {
                        tr_key(lang, "wiz.p4.disable_prot").to_string()
                    } else {
                        "—".to_string()
                    };
                    let proc_val = if wiz.running_processes.is_empty() {
                        tr_key(lang, "common.no").to_string()
                    } else {
                        format!(
                            "{} ({})",
                            tr_key(lang, "common.yes"),
                            wiz.running_processes.len()
                        )
                    };

                    let sum_rows = [
                        (
                            tr_key(lang, "wiz.p5.apps"),
                            tr_fmt(
                                lang,
                                "wiz.p5.sum_apps",
                                &[
                                    &app_count.to_string(),
                                    &quiet_count.to_string(),
                                    &loud_count.to_string(),
                                ],
                            ),
                        ),
                        (tr_key(lang, "wiz.p5.size"), format_kb(total_kb)),
                        (tr_key(lang, "wiz.p5.procs"), proc_val),
                        (tr_key(lang, "wiz.p5.restore"), rp_val.to_string()),
                        (tr_key(lang, "wiz.p5.silent"), silent_val),
                        (tr_key(lang, "wiz.p5.conc"), conc_val),
                        (tr_key(lang, "wiz.p5.other"), other_val),
                    ];

                    let mut cards: Vec<View> = Vec::new();
                    for (k, v) in sum_rows {
                        cards.push(
                            Grid::new()
                                .columns([GridLength::STAR, GridLength::Auto])
                                .column_spacing(12.0)
                                .children((
                                    TextBlock::new()
                                        .grid_column(0)
                                        .text(k)
                                        .font_size(12.5)
                                        .text_wrapping(TextWrapping::Wrap),
                                    TextBlock::new()
                                        .grid_column(1)
                                        .text(v)
                                        .font_size(12.5)
                                        .font_weight(FontWeight::SEMI_BOLD),
                                ))
                                .into(),
                        );
                    }

                    let begin_lbl = if wiz.settings.simulate {
                        tr_key(lang, "wiz.simulate")
                    } else {
                        tr_key(lang, "wiz.p5.begin_big")
                    };

                    StackPanel::new()
                        .spacing(12.0)
                        .children((
                            TextBlock::new()
                                .text(tr_key(lang, "wiz.p5.h"))
                                .font_size(14.0)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .text_wrapping(TextWrapping::Wrap),
                            Border::new()
                                .padding(Thickness::uniform(12.0))
                                .corner_radius(CornerRadius::uniform(6.0))
                                .background(Color::argb(18, 255, 255, 255))
                                .border_brush(ThemeBrush::CardStroke)
                                .border_thickness(Thickness::uniform(1.0))
                                .content(StackPanel::new().spacing(8.0).children(cards)),
                            Button::new()
                                .style(ButtonStyle::Accent)
                                .horizontal_alignment(HorizontalAlignment::Stretch)
                                .padding(Thickness::xy(14.0, 10.0))
                                .is_enabled(app_count > 0)
                                .content(
                                    TextBlock::new()
                                        .text(begin_lbl)
                                        .font_weight(FontWeight::SEMI_BOLD),
                                )
                                .on_click(context.message(Message::StartBulkUninstall)),
                        ))
                        .into()
                }
            };

            let can_back = match step {
                0 => false,
                1 => !wiz.related_candidates.is_empty(),
                _ => true,
            };
            let can_next = match step {
                1 => !included_entries.is_empty(),
                _ => true,
            };
            let next_btn: View = if step < 4 {
                Button::new()
                    .style(ButtonStyle::Accent)
                    .is_enabled(can_next)
                    .content(tr_key(lang, "common.continue"))
                    .on_click(context.message(Message::WizardNextStep))
                    .into()
            } else {
                Border::new().width(1.0).into()
            };

            let footer_bar = Grid::new()
                .columns([
                    GridLength::Auto,
                    GridLength::STAR,
                    GridLength::Auto,
                    GridLength::Auto,
                ])
                .column_spacing(8.0)
                .children((
                    Button::new()
                        .grid_column(0)
                        .content(tr_key(lang, "common.cancel"))
                        .on_click(context.message(Message::CloseDialog)),
                    TextBlock::new()
                        .grid_column(1)
                        .text(format!("{} / 5", step + 1))
                        .font_weight(FontWeight::SEMI_BOLD)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center),
                    Button::new()
                        .grid_column(2)
                        .is_enabled(can_back)
                        .content(tr_key(lang, "common.back"))
                        .on_click(context.message(Message::WizardPrevStep)),
                    Border::new().grid_column(3).content(next_btn),
                ));

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "wiz.title"))
                .content(
                    Grid::new()
                        .min_width(492.0)
                        .max_width(512.0)
                        .row_spacing(12.0)
                        .rows([GridLength::STAR, GridLength::Auto])
                        .children((
                            Border::new().grid_row(0).content(page_body),
                            Border::new().grid_row(1).content(footer_bar),
                        )),
                )
                .on_closed(context.callback(|_| Message::CloseDialog));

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
                    let (conf_bg, conf_lbl) = confidence_badge_style(node.level(), lang);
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
                                        .content(tr_key(lang, "leftovers.why"))
                                        .on_click(context.message(Message::InspectJunkNode(idx))),
                                )),
                        )
                        .into()
                })
                .collect();

            let mut sections: Vec<View> = vec![
                TextBlock::new()
                    .text(tr_fmt(
                        lang,
                        "junk.found_sel",
                        &[
                            &app.junk_nodes.len().to_string(),
                            &sel_count.to_string(),
                            &format_kb(sel_kb),
                        ],
                    ))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .into(),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children((
                        Button::new()
                            .content(tr_key(lang, "leftovers.sel_verygood"))
                            .on_click(context.message(Message::SelectJunkMinConfidence(
                                ConfidenceLevel::VeryGood,
                            ))),
                        Button::new()
                            .content(tr_key(lang, "leftovers.sel_good"))
                            .on_click(context.message(Message::SelectJunkMinConfidence(
                                ConfidenceLevel::Good,
                            ))),
                        Button::new()
                            .content(tr_key(lang, "common.all"))
                            .on_click(context.message(Message::SelectAllJunk(true))),
                        Button::new()
                            .content(tr_key(lang, "common.none"))
                            .on_click(context.message(Message::SelectAllJunk(false))),
                    ))
                    .into(),
                CheckBox::new()
                    .content(tr_key(lang, "leftovers.recycle"))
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
                tr_key(lang, "junk.title_review").to_string()
            } else {
                app.junk_title_context.clone()
            };

            let dialog = ContentDialog::new()
                .is_open(true)
                .title(title)
                .primary_button_text(tr_fmt(lang, "leftovers.delete_sel", &[&sel_count.to_string()]))
                .secondary_button_text(tr_key(lang, "leftovers.export_reg"))
                .close_button_text(tr_key(lang, "junk.keep_close"))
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
            let step_titles = [
                tr_key(lang, "fs.step1"),
                tr_key(lang, "fs.step2"),
                tr_key(lang, "fs.step3"),
                tr_key(lang, "fs.step4"),
                tr_key(lang, "fs.step5"),
                tr_key(lang, "fs.step6"),
            ];
            let lang_items: Vec<Rc<str>> = BCU_LANGUAGES
                .iter()
                .map(|(code, label)| {
                    if code.is_empty() {
                        Rc::from(tr_key(lang, "common.system_default"))
                    } else {
                        Rc::from(*label)
                    }
                })
                .collect();
            let lang_idx = BCU_LANGUAGES
                .iter()
                .position(|(c, _)| c.eq_ignore_ascii_case(&app.settings.language_code))
                .unwrap_or(0);
            let theme_items: Vec<Rc<str>> = ThemePreference::ALL
                .iter()
                .map(|t| Rc::from(t.label_i18n(lang)))
                .collect();
            let theme_idx = ThemePreference::ALL
                .iter()
                .position(|&t| t == app.settings.theme)
                .unwrap_or(0);

            let body: View = match step {
                0 => StackPanel::new()
                    .spacing(10.0)
                    .children((
                        TextBlock::new()
                            .text(tr_key(lang, "fs.welcome_desc"))
                            .text_wrapping(TextWrapping::Wrap),
                        ComboBox::new()
                            .min_width(280.0)
                            .items_source(lang_items)
                            .selected_index(lang_idx)
                            .on_selection_changed(context.callback(|idx: Option<usize>| {
                                let code = idx
                                    .and_then(|i| BCU_LANGUAGES.get(i))
                                    .map(|(c, _)| (*c).to_string())
                                    .unwrap_or_default();
                                Message::UpdateSetting(SettingOp::SetLanguageCode(code))
                            })),
                    ))
                    .into(),
                1 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        TextBlock::new().text(tr_key(lang, "settings.theme_label")),
                        ComboBox::new()
                            .min_width(260.0)
                            .items_source(theme_items)
                            .selected_index(theme_idx)
                            .on_selection_changed(context.callback(|idx: Option<usize>| {
                                let chosen = idx
                                    .and_then(|i| ThemePreference::ALL.get(i).copied())
                                    .unwrap_or(ThemePreference::System);
                                Message::UpdateSetting(SettingOp::SetTheme(chosen))
                            })),
                        CheckBox::new()
                            .content(tr_key(lang, "menu.view.toggle_treemap"))
                            .is_checked(app.show_treemap)
                            .on_is_checked_changed(context.callback(|_| Message::RunMenuAction("toggle_treemap".to_string()))),
                        CheckBox::new()
                            .content(tr_key(lang, "sidebar.show_legend"))
                            .is_checked(app.show_legend)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::ToggleLegend(v.unwrap_or(true)))),
                        CheckBox::new()
                            .content(tr_key(lang, "settings.colorblind"))
                            .is_checked(app.colorblind)
                            .on_is_checked_changed(context.callback(|_| Message::RunMenuAction("toggle_colorblind".to_string()))),
                    ))
                    .into(),
                2 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        CheckBox::new()
                            .content(tr_key(lang, "settings.det.drives"))
                            .is_checked(app.settings.discovery.scan_drives)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::ScanDrives(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content(tr_key(lang, "settings.det.store"))
                            .is_checked(app.settings.discovery.scan_store_apps)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::ScanStoreApps(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content(tr_key(lang, "settings.det.winfeat"))
                            .is_checked(app.settings.discovery.scan_win_features)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::ScanWinFeatures(v.unwrap_or(true))))),
                    ))
                    .into(),
                3 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        CheckBox::new()
                            .content(tr_key(lang, "settings.det.verify_certs"))
                            .is_checked(app.test_certificates)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::ToggleTestCertificates(v.unwrap_or(true)))),
                        CheckBox::new()
                            .content(tr_key(lang, "fs.compute_sizes"))
                            .is_checked(app.settings.discovery.compute_sizes)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::ComputeSizes(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content(tr_key(lang, "settings.misc.cache_certs"))
                            .is_checked(app.settings.discovery.cache_certificates)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::CacheCerts(v.unwrap_or(true))))),
                    ))
                    .into(),
                4 => StackPanel::new()
                    .spacing(6.0)
                    .children((
                        CheckBox::new()
                            .content(tr_key(lang, "fs.reg_backups"))
                            .is_checked(app.settings.create_reg_backups)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::CreateRegBackups(v.unwrap_or(true))))),
                        CheckBox::new()
                            .content(tr_key(lang, "leftovers.recycle"))
                            .is_checked(app.junk_move_to_trash)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::ToggleJunkMoveToTrash(v.unwrap_or(true)))),
                        CheckBox::new()
                            .content(tr_key(lang, "fs.auto_quiet"))
                            .is_checked(app.settings.discovery.quiet_automatization)
                            .on_is_checked_changed(context.callback(|v: Option<bool>| Message::UpdateSetting(SettingOp::QuietAutomatization(v.unwrap_or(true))))),
                    ))
                    .into(),
                _ => TextBlock::new()
                    .text(tr_key(lang, "fs.done_desc"))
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
                .primary_button_text(if step < 5 {
                    tr_key(lang, "fs.next")
                } else {
                    tr_key(lang, "fs.finish")
                })
                .secondary_button_text(if step > 0 {
                    tr_key(lang, "fs.prev")
                } else {
                    ""
                })
                .close_button_text(tr_key(lang, "fs.skip"))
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
        ActiveDialog::RateApps { ids, score } => {
            let names: Vec<String> = ids
                .iter()
                .filter_map(|id| app.apps.iter().find(|a| &a.id == id))
                .map(|a| a.display_name.clone())
                .collect();
            let target_lbl = if names.len() == 1 {
                names[0].clone()
            } else {
                tr_fmt(lang, "wiz.queued", &[&names.len().to_string(), ""])
                    .trim()
                    .trim_end_matches(':')
                    .to_string()
            };
            let current = *score;
            let star_buttons: Vec<KeyedView> = (1u8..=5)
                .map(|s| {
                    let selected = s <= current;
                    let btn = Button::new()
                        .style(if selected {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Default
                        })
                        .content(if selected { format!("★ {s}") } else { format!("☆ {s}") })
                        .on_click(context.message(Message::RateScoreChanged(s)));
                    keyed(format!("rate_star_{s}_{selected}"), btn)
                })
                .collect();
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "dlg.rate.title"))
                .primary_button_text(tr_key(lang, "common.save"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .default_button(ContentDialogButton::Primary)
                .content(
                    StackPanel::new().min_width(360.0).spacing(10.0).children((
                        TextBlock::new()
                            .text(tr_fmt(lang, "dlg.rate.desc", &[&target_lbl]))
                            .text_wrapping(TextWrapping::Wrap),
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(6.0)
                            .keyed_children(star_buttons),
                    )),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::ConfirmRateApps
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::ConfirmDeleteReg { ids } => {
            let preview_names: String = ids
                .iter()
                .filter_map(|id| app.apps.iter().find(|a| &a.id == id))
                .map(|a| {
                    format!(
                        "• {} ({})",
                        a.display_name,
                        a.registry_path.as_deref().unwrap_or("—")
                    )
                })
                .take(8)
                .collect::<Vec<_>>()
                .join("\n");
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "dlg.delreg.title"))
                .primary_button_text(tr_key(lang, "dlg.delreg.confirm"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .default_button(ContentDialogButton::Close)
                .content(
                    StackPanel::new().min_width(420.0).spacing(8.0).children((
                        TextBlock::new()
                            .text(tr_fmt(lang, "dlg.delreg.desc", &[&ids.len().to_string()]))
                            .text_wrapping(TextWrapping::Wrap),
                        TextBlock::new()
                            .text(preview_names)
                            .font_size(12.0)
                            .text_wrapping(TextWrapping::Wrap),
                    )),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::ConfirmDeleteRegistryEntries
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
        ActiveDialog::ConfirmMigrationOverwrite { out_dir } => {
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(tr_key(lang, "mig.overwrite.title"))
                .primary_button_text(tr_key(lang, "mig.overwrite.confirm"))
                .close_button_text(tr_key(lang, "common.cancel"))
                .default_button(ContentDialogButton::Primary)
                .content(
                    TextBlock::new()
                        .text(tr_fmt(
                            lang,
                            "mig.overwrite.desc",
                            &[&out_dir.display().to_string()],
                        ))
                        .max_width(440.0)
                        .text_wrapping(TextWrapping::Wrap),
                )
                .on_closed(context.callback(|res: ContentDialogResult| {
                    if res == ContentDialogResult::Primary {
                        Message::ConfirmMigrationExportOverwrite
                    } else {
                        Message::CloseDialog
                    }
                }));

            root.content_dialog(dialog)
        }
    }
}
