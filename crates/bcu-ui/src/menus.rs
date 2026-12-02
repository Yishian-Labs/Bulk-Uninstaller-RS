//! Native WinUI 3 MenuBar, CommandBar toolbar, and row/treemap context Menu builders.

use crate::state::{BulkUninstallerApp, Message};
use std::time::Duration;
use windows_reactor::*;

pub fn build_menu_bar(app: &BulkUninstallerApp, context: &mut ViewContext<BulkUninstallerApp>) -> View {
    let has_sel = !app.selected_ids.is_empty();
    let single_sel = app.selected_apps().len() == 1;
    let has_modify = single_sel
        && app
            .selected_apps()
            .first()
            .is_some_and(|a| a.modify_path.is_some());
    let has_store = app
        .selected_apps()
        .iter()
        .any(|a| a.uninstaller_kind == bcu_core::UninstallerType::StoreApp);

    let make_menu = |items: Vec<MenuItem>| {
        let s = context.sender();
        Menu::new(items, move |key: Key| {
            if let Some(name) = key_to_str(&key) {
                let _ = s.send(Message::RunMenuAction(name.to_string()));
            }
        })
    };

    let file_menu = make_menu(vec![
        MenuItem::item("reload", "Reload uninstallers (F5)"),
        MenuItem::separator("f_sep1"),
        MenuItem::item("open_bcul", "Open Uninstall List (.bcul)..."),
        MenuItem::item("save_bcul", "Save Uninstall List (.bcul)..."),
        MenuItem::separator("f_sep2"),
        if has_sel {
            MenuItem::item("export_json", "Export selected apps (JSON)...")
        } else {
            MenuItem::disabled("export_json", "Export selected apps (JSON)...")
        },
        if has_sel {
            MenuItem::item("export_bat", "Export to batch uninstall script (.bat)...")
        } else {
            MenuItem::disabled("export_bat", "Export to batch uninstall script (.bat)...")
        },
        if has_store {
            MenuItem::item("export_ps1", "Create PowerShell remove script for Store Apps...")
        } else {
            MenuItem::disabled("export_ps1", "Create PowerShell remove script for Store Apps...")
        },
    ]);

    let view_menu = make_menu(vec![
        MenuItem::item(
            "toggle_legend",
            if app.show_legend { "✓ Show color legend" } else { "Show color legend" },
        ),
        MenuItem::item(
            "toggle_toolbar",
            if app.show_toolbar { "✓ Show toolbar" } else { "Show toolbar" },
        ),
        MenuItem::item(
            "toggle_treemap",
            if app.show_treemap { "✓ Show treemap" } else { "Show treemap" },
        ),
        MenuItem::item(
            "toggle_sidebar",
            if app.show_sidebar { "✓ Show settings & filter sidebar" } else { "Show settings & filter sidebar" },
        ),
        MenuItem::item(
            "toggle_statusbar",
            if app.show_statusbar { "✓ Show status bar" } else { "Show status bar" },
        ),
        MenuItem::separator("v_sep1"),
        MenuItem::item(
            "toggle_colorblind",
            if app.colorblind { "✓ Colorblind palette" } else { "Colorblind palette" },
        ),
    ]);

    let filters_menu = make_menu(vec![
        MenuItem::submenu(
            "presets",
            "Presets",
            [
                MenuItem::item("preset_default", "Default filters"),
                MenuItem::item("preset_basic", "Only basic applications"),
                MenuItem::item("preset_sys", "Only system components"),
                MenuItem::item("preset_all", "Everything"),
                MenuItem::item("preset_startup", "Only started automatically"),
                MenuItem::item("preset_browsers", "Only web browsers"),
            ],
        ),
        MenuItem::separator("qf_sep1"),
        MenuItem::item("cat_tweaks", "View Tweaks"),
        MenuItem::item("cat_orphans", "View Unregistered / Portable"),
        MenuItem::item("cat_updates", "View Updates"),
        MenuItem::item("cat_invalid", "View Invalid"),
        MenuItem::item("cat_winfeatures", "View Windows Features"),
        MenuItem::item("cat_store", "View Windows Store Apps"),
    ]);

    let basic_ops_menu = make_menu(vec![
        if has_sel {
            MenuItem::item("uninstall", "Uninstall (Del)")
        } else {
            MenuItem::disabled("uninstall", "Uninstall (Del)")
        },
        if has_sel {
            MenuItem::item("quiet", "Uninstall quietly (Shift+Del)")
        } else {
            MenuItem::disabled("quiet", "Uninstall quietly (Shift+Del)")
        },
        if has_modify {
            MenuItem::item("modify", "Modify")
        } else {
            MenuItem::disabled("modify", "Modify")
        },
        MenuItem::separator("b_sep1"),
        MenuItem::submenu(
            "copy_sub",
            "Copy to Clipboard",
            [
                MenuItem::item("copy_advanced", "Advanced template..."),
                MenuItem::item("copy_full", "Full information"),
                MenuItem::item("copy_name", "Program name"),
                MenuItem::item("copy_guid", "Product code / GUID"),
                MenuItem::item("copy_reg", "Full registry path"),
                MenuItem::item("copy_uninstall", "Uninstall string"),
            ],
        ),
        MenuItem::submenu(
            "explorer_sub",
            "Open in Explorer",
            [
                MenuItem::item("open_install_dir", "Install location"),
                MenuItem::item("open_uninstaller_dir", "Uninstaller location"),
                MenuItem::item("open_source_dir", "Source location"),
            ],
        ),
        MenuItem::item("open_web", "Open Web Page"),
        MenuItem::submenu(
            "search_sub",
            "Search online",
            [
                MenuItem::item("search_google", "Google"),
                MenuItem::item("search_alternativeto", "AlternativeTo.net"),
                MenuItem::item("search_github", "GitHub.com"),
                MenuItem::item("search_fosshub", "FossHub.com"),
            ],
        ),
        MenuItem::separator("b_sep2"),
        if has_sel {
            MenuItem::item("edit_note", "Edit custom note...")
        } else {
            MenuItem::disabled("edit_note", "Edit custom note...")
        },
        if has_sel {
            MenuItem::item("properties", "Properties (Alt+Enter)")
        } else {
            MenuItem::disabled("properties", "Properties (Alt+Enter)")
        },
    ]);

    let adv_ops_menu = make_menu(vec![
        if has_sel {
            MenuItem::item("manual", "Uninstall manually (Junk scan)")
        } else {
            MenuItem::disabled("manual", "Uninstall manually (Junk scan)")
        },
        if has_sel {
            MenuItem::item("force_uninstall", "Force uninstall (Delete folder)")
        } else {
            MenuItem::disabled("force_uninstall", "Force uninstall (Delete folder)")
        },
        if single_sel {
            MenuItem::item("open_regedit", "Open key in Regedit")
        } else {
            MenuItem::disabled("open_regedit", "Open key in Regedit")
        },
        MenuItem::separator("a_sep1"),
        if has_sel {
            MenuItem::item("bcul_include", "Add selected to .bcul (Include)")
        } else {
            MenuItem::disabled("bcul_include", "Add selected to .bcul (Include)")
        },
        if has_sel {
            MenuItem::item("bcul_exclude", "Add selected to .bcul (Exclude)")
        } else {
            MenuItem::disabled("bcul_exclude", "Add selected to .bcul (Exclude)")
        },
    ]);

    let tools_menu = make_menu(vec![
        MenuItem::item("target_window", "Uninstall by window, file, or folder..."),
        MenuItem::separator("t_sep0"),
        MenuItem::item("tool_startup", "Open Startup Manager"),
        MenuItem::item("tool_services", "Open Windows Services"),
        MenuItem::item("tool_leftovers", "Clean up \"Program Files\" folders..."),
        MenuItem::separator("t_sep1"),
        MenuItem::item("tool_cleanmgr", "Start Disk Cleanup (cleanmgr)"),
        MenuItem::item("tool_appwiz", "Open \"Programs and Features\""),
        MenuItem::item("tool_rstrui", "Open \"System Recovery\""),
        MenuItem::separator("t_sep2"),
        MenuItem::item("tool_settings", "Settings"),
    ]);

    let help_menu = make_menu(vec![MenuItem::item("about", "About Bulk-Uninstaller-RS")]);

    MenuBar::new()
        .items((
            MenuBarItem::new().title("File").menu(file_menu),
            MenuBarItem::new().title("View").menu(view_menu),
            MenuBarItem::new().title("Quick filters").menu(filters_menu),
            MenuBarItem::new().title("Basic operations").menu(basic_ops_menu),
            MenuBarItem::new().title("Advanced operations").menu(adv_ops_menu),
            MenuBarItem::new().title("Tools").menu(tools_menu),
            MenuBarItem::new().title("Help").menu(help_menu),
        ))
        .into()
}

pub fn build_command_bar(app: &BulkUninstallerApp, context: &mut ViewContext<BulkUninstallerApp>) -> View {
    let has_sel = !app.selected_ids.is_empty();
    let single_sel = app.selected_apps().len() == 1;
    let has_modify = single_sel
        && app
            .selected_apps()
            .first()
            .is_some_and(|a| a.modify_path.is_some());

    let bar_btn = |glyph: &'static str, label: &'static str, enabled: bool, msg: Message, ctx: &mut ViewContext<BulkUninstallerApp>| -> View {
        Button::new()
            .style(ButtonStyle::Subtle)
            .padding(Thickness::xy(9.0, 5.0))
            .is_enabled(enabled)
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        FontIcon::new().glyph(glyph).font_size(13.0),
                        TextBlock::new().text(label).font_size(12.5),
                    )),
            )
            .on_click(ctx.message(msg))
            .into()
    };

    let sep = || -> View {
        Border::new()
            .width(1.0)
            .height(20.0)
            .margin(Thickness::xy(4.0, 0.0))
            .vertical_alignment(VerticalAlignment::Center)
            .background(ThemeBrush::CardStroke)
            .into()
    };

    let t = app.sidebar_anim_eased();
    let info_label = if app.show_sidebar { "Show less" } else { "More info" };
    let info_glyph = if app.show_sidebar { "\u{E76C}" } else { "\u{E76B}" };
    let info_bg = Color::argb((t * 48.0).round() as u8, 31, 111, 235);
    let info_scale = 1.0 + 0.03 * (t * std::f64::consts::PI).sin();
    let info_toggle_btn: View = Border::new()
        .background(info_bg)
        .corner_radius(CornerRadius::uniform(5.0))
        .scale(info_scale, info_scale)
        .scale_transition(Duration::from_millis(180))
        .translation(if app.show_sidebar { 2.0 } else { -2.0 }, 0.0)
        .translation_transition(Duration::from_millis(200))
        .content(
            Button::new()
                .style(ButtonStyle::Subtle)
                .padding(Thickness::xy(9.0, 5.0))
                .content(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children_transitions([ThemeTransition::Content, ThemeTransition::Reposition])
                        .children((
                            Border::new()
                                .translation(if app.show_sidebar { 1.5 } else { -1.5 }, 0.0)
                                .translation_transition(Duration::from_millis(200))
                                .content(FontIcon::new().glyph(info_glyph).font_size(12.0)),
                            TextBlock::new().text(info_label).font_size(12.5),
                        )),
                )
                .on_click(context.message(Message::ToggleSidebarAnimated))
                .tooltip(if app.show_sidebar {
                    "Hide filter & properties panel"
                } else {
                    "Show filter & properties panel"
                }),
        )
        .into();

    let left_buttons = StackPanel::new()
        .grid_column(0)
        .orientation(Orientation::Horizontal)
        .spacing(2.0)
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Center)
        .children(vec![
            bar_btn("\u{E72C}", "Reload", true, Message::StartScan, context),
            sep(),
            bar_btn("\u{E8B3}", "Select all", true, Message::SelectAll, context),
            bar_btn("\u{E8E6}", "Deselect", has_sel, Message::DeselectAll, context),
            bar_btn("\u{E8AB}", "Invert", true, Message::InvertSelection, context),
            sep(),
            bar_btn(
                "\u{E74D}",
                "Uninstall",
                has_sel,
                Message::RunMenuAction("uninstall".to_string()),
                context,
            ),
            bar_btn(
                "\u{E768}",
                "Quiet",
                has_sel,
                Message::RunMenuAction("quiet".to_string()),
                context,
            ),
            bar_btn(
                "\u{EA99}",
                "Manual",
                has_sel,
                Message::RunMenuAction("manual".to_string()),
                context,
            ),
            bar_btn(
                "\u{E70F}",
                "Modify",
                has_modify,
                Message::RunMenuAction("modify".to_string()),
                context,
            ),
            bar_btn("\u{E71E}", "Target window", true, Message::OpenTargetWindow, context),
            sep(),
            bar_btn("\u{E946}", "Properties", has_sel, Message::OpenProperties(None), context),
            info_toggle_btn,
        ]);

    let s_overflow = context.sender();
    let overflow_menu = Menu::new(
        vec![
            if has_sel {
                MenuItem::item("force_uninstall", "Force uninstall (Delete folder)")
            } else {
                MenuItem::disabled("force_uninstall", "Force uninstall (Delete folder)")
            },
            if single_sel {
                MenuItem::item("open_regedit", "Open key in Regedit")
            } else {
                MenuItem::disabled("open_regedit", "Open key in Regedit")
            },
            MenuItem::separator("ov_sep1"),
            MenuItem::item("tool_startup", "Open Startup Manager"),
            MenuItem::item("tool_services", "Open Windows Services"),
            MenuItem::item("tool_leftovers", "Clean up leftovers..."),
            MenuItem::separator("ov_sep2"),
            if has_sel {
                MenuItem::item("export_json", "Export selected apps (JSON)...")
            } else {
                MenuItem::disabled("export_json", "Export selected apps (JSON)...")
            },
            if has_sel {
                MenuItem::item("export_bat", "Export to batch script (.bat)...")
            } else {
                MenuItem::disabled("export_bat", "Export to batch script (.bat)...")
            },
            MenuItem::separator("ov_sep3"),
            MenuItem::item("tool_settings", "Settings"),
        ],
        move |key: Key| {
            if let Some(act) = key_to_str(&key) {
                let _ = s_overflow.send(Message::RunMenuAction(act.to_string()));
            }
        },
    );

    let right_overflow: View = Button::new()
        .grid_column(1)
        .style(ButtonStyle::Subtle)
        .padding(Thickness::xy(10.0, 6.0))
        .horizontal_alignment(HorizontalAlignment::Right)
        .vertical_alignment(VerticalAlignment::Center)
        .content(FontIcon::new().glyph("\u{E712}").font_size(14.0))
        .tooltip("More commands")
        .menu(overflow_menu);

    Border::new()
        .padding(Thickness::xy(6.0, 3.0))
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(1.0, 1.0, 1.0, 1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .content(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .children((left_buttons, right_overflow)),
        )
        .into()
}

pub fn build_row_context_menu(
    app_id: String,
    advanced_mode: bool,
    sender: LocalSender<Message>,
) -> Menu {
    let mut items = vec![
        MenuItem::item("uninstall", "Uninstall"),
        MenuItem::item("quiet", "Uninstall quietly"),
        MenuItem::item("force_uninstall", "Force uninstall (Delete folder)"),
        MenuItem::item("manual", "Uninstall manually (Junk scan)"),
        MenuItem::separator("sep1"),
    ];
    if advanced_mode {
        items.push(MenuItem::item("bcul_include", "Include in .bcul list"));
        items.push(MenuItem::item("bcul_exclude", "Exclude in .bcul list"));
        items.push(MenuItem::separator("sep_bcul"));
    }
    items.extend([
        MenuItem::submenu(
            "copy",
            "Copy to Clipboard",
            [
                MenuItem::item("copy_advanced", "Advanced template..."),
                MenuItem::item("copy_full", "Full information"),
                MenuItem::item("copy_name", "Program name"),
                MenuItem::item("copy_guid", "Product code / GUID"),
                MenuItem::item("copy_reg", "Full registry path"),
                MenuItem::item("copy_uninstall", "Uninstall string"),
            ],
        ),
        MenuItem::submenu(
            "explorer",
            "Open in Explorer",
            [
                MenuItem::item("open_install_dir", "Install location"),
                MenuItem::item("open_uninstaller_dir", "Uninstaller location"),
                MenuItem::item("open_source_dir", "Source location"),
            ],
        ),
        MenuItem::item("open_regedit", "Open key in Regedit"),
        MenuItem::item("open_web", "Open Web Page"),
        MenuItem::separator("sep2"),
        MenuItem::item("edit_note", "Edit note..."),
        MenuItem::item("properties", "Properties"),
    ]);

    Menu::new(items, move |key: Key| {
        if let Some(action) = key_to_str(&key) {
            let _ = sender.send(Message::RunRowAction {
                app_id: app_id.clone(),
                action: action.to_string(),
            });
        }
    })
}

pub fn key_to_str(key: &Key) -> Option<&str> {
    // `windows_reactor::Key` variants: check Display/Debug or match
    // Let's inspect `Key` via `as_str` if available; fallback to Debug string trimming.
    key.as_str()
}
