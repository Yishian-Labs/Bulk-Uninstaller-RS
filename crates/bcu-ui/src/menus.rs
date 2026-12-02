//! Native WinUI 3 MenuBar, CommandBar toolbar, and row/treemap context Menu builders.

use crate::state::{BulkUninstallerApp, Message};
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
        MenuItem::item("tool_tasks", "Open Scheduled Tasks"),
        MenuItem::item("tool_bho", "Open Browser Extensions"),
        MenuItem::item("tool_leftovers", "Clean up \"Program Files\" folders..."),
        MenuItem::separator("t_sep1"),
        MenuItem::item("tool_cleanmgr", "Start Disk Cleanup (cleanmgr)"),
        MenuItem::item("tool_appwiz", "Open \"Programs and Features\""),
        MenuItem::item("tool_rstrui", "Open \"System Recovery\""),
        MenuItem::separator("t_sep2"),
        MenuItem::item("first_start", "Setup Wizard..."),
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

fn toolbar_btn(label: &str, glyph: &str, enabled: bool, on_click: Callback<()>) -> View {
    Button::new()
        .style(ButtonStyle::Subtle)
        .is_enabled(enabled)
        .padding(Thickness::xy(8.0, 5.0))
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .children((
                    FontIcon::new().glyph(glyph).font_size(14.0),
                    TextBlock::new()
                        .text(label)
                        .font_size(12.5)
                        .vertical_alignment(VerticalAlignment::Center),
                )),
        )
        .on_click(on_click)
        .tooltip(label)
        .into()
}

fn toolbar_sep() -> View {
    Border::new()
        .width(1.0)
        .height(20.0)
        .margin(Thickness::xy(4.0, 0.0))
        .background(ThemeBrush::CardStroke)
        .vertical_alignment(VerticalAlignment::Center)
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

    let left_buttons = StackPanel::new()
        .grid_column(0)
        .orientation(Orientation::Horizontal)
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Center)
        .spacing(2.0)
        .children((
            toolbar_btn("Reload", "\u{E72C}", true, context.message(Message::StartScan)),
            toolbar_sep(),
            toolbar_btn("Select all", "\u{E8B3}", true, context.message(Message::SelectAll)),
            toolbar_btn("Deselect", "\u{E8E6}", has_sel, context.message(Message::DeselectAll)),
            toolbar_btn("Invert", "\u{E8AB}", true, context.message(Message::InvertSelection)),
            toolbar_sep(),
            toolbar_btn(
                "Uninstall",
                "\u{E74D}",
                has_sel,
                context.message(Message::RunMenuAction("uninstall".to_string())),
            ),
            toolbar_btn(
                "Quiet",
                "\u{E768}",
                has_sel,
                context.message(Message::RunMenuAction("quiet".to_string())),
            ),
            toolbar_btn(
                "Modify",
                "\u{E70F}",
                has_modify,
                context.message(Message::RunMenuAction("modify".to_string())),
            ),
            toolbar_btn(
                "Target window",
                "\u{E71E}",
                true,
                context.message(Message::OpenTargetWindow),
            ),
            toolbar_sep(),
            toolbar_btn(
                "Properties",
                "\u{E946}",
                has_sel,
                context.message(Message::OpenProperties(None)),
            ),
            toolbar_btn(
                "Settings",
                "\u{E713}",
                true,
                context.message(Message::Navigate(crate::state::NavSection::Settings)),
            ),
        ));

    // Native CommandBar with only secondary_commands renders the `...` overflow button pinned right.
    let right_overflow = CommandBar::new()
        .grid_column(1)
        .horizontal_alignment(HorizontalAlignment::Right)
        .vertical_alignment(VerticalAlignment::Center)
        .secondary_commands((
            AppBarButton::new()
                .label("Uninstall manually (Junk scan)")
                .icon(Icon::font("\u{E74D}"))
                .is_enabled(has_sel)
                .on_click(context.message(Message::RunMenuAction("manual".to_string()))),
            AppBarButton::new()
                .label("Force uninstall (Delete folder)")
                .icon(Icon::font("\u{E74D}"))
                .is_enabled(has_sel)
                .on_click(context.message(Message::RunMenuAction("force_uninstall".to_string()))),
            AppBarSeparator::new(),
            AppBarButton::new()
                .label("Open Startup Manager")
                .icon(Icon::font("\u{E7E8}"))
                .on_click(context.message(Message::RunMenuAction("tool_startup".to_string()))),
            AppBarButton::new()
                .label("Open Windows Services")
                .icon(Icon::font("\u{E90F}"))
                .on_click(context.message(Message::RunMenuAction("tool_services".to_string()))),
            AppBarButton::new()
                .label("Open Scheduled Tasks")
                .icon(Icon::font("\u{E823}"))
                .on_click(context.message(Message::RunMenuAction("tool_tasks".to_string()))),
            AppBarButton::new()
                .label("Open Browser Extensions")
                .icon(Icon::font("\u{E774}"))
                .on_click(context.message(Message::RunMenuAction("tool_bho".to_string()))),
            AppBarButton::new()
                .label("Leftover Cleaner")
                .icon(Icon::font("\u{EA99}"))
                .on_click(context.message(Message::RunMenuAction("tool_leftovers".to_string()))),
        ));

    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(6.0)
        .children((left_buttons, right_overflow))
        .into()
}

fn build_context_menu_items(advanced_mode: bool) -> Vec<MenuItem> {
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
    items
}

pub fn build_table_context_menu(advanced_mode: bool, sender: LocalSender<Message>) -> Menu {
    Menu::new(build_context_menu_items(advanced_mode), move |key: Key| {
        if let Some(action) = key_to_str(&key) {
            let _ = sender.send(Message::RunMenuAction(action.to_string()));
        }
    })
}

pub fn build_row_context_menu(
    app_id: String,
    advanced_mode: bool,
    sender: LocalSender<Message>,
) -> Menu {
    Menu::new(build_context_menu_items(advanced_mode), move |key: Key| {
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
