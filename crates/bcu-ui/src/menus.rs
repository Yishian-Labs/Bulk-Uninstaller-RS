//! Native WinUI 3 MenuBar, CommandBar toolbar, and row/treemap context Menu builders.

use crate::state::{BulkUninstallerApp, Message};
use bcu_core::tr_key;
use windows_reactor::*;

fn opt_item(key: &str, label: &str, enabled: bool) -> MenuItem {
    if enabled {
        MenuItem::item(key, label)
    } else {
        MenuItem::disabled(key, label)
    }
}

fn toggle_item(key: &str, label: &str, checked: bool) -> MenuItem {
    MenuItem::item(
        key,
        if checked {
            format!("✓ {label}")
        } else {
            label.to_string()
        },
    )
}

pub fn build_menu_bar(app: &BulkUninstallerApp, context: &mut ViewContext<BulkUninstallerApp>) -> View {
    let lang = app.lang();
    let has_sel = !app.selected_ids.is_empty() || app.primary_selected_id.is_some();
    let sel_apps = app.effective_selected_apps(None);
    let one_sel = sel_apps.len() == 1;
    let first = sel_apps.first().copied();
    let has_install = first.is_some_and(|a| a.install_location.is_some());
    let has_uninst = first.is_some_and(|a| {
        a.uninstaller_full_filename.is_some() || a.uninstaller_location.is_some()
    });
    let has_source = first.is_some_and(|a| a.install_source.is_some());
    let has_reg = first.is_some_and(|a| a.registry_path.is_some());
    let has_url = first.is_some_and(|a| a.about_url.as_deref().is_some_and(|u| !u.is_empty()));
    let has_modify =
        first.is_some_and(|a| a.modify_path.as_deref().is_some_and(|s| !s.trim().is_empty()));
    let has_store = sel_apps
        .iter()
        .any(|a| a.uninstaller_kind == bcu_core::UninstallerType::StoreApp);

    let make_menu = |items: Vec<MenuItem>| -> Menu {
        let s = context.sender();
        Menu::new(items, move |key: Key| {
            if let Some(name) = key_to_str(&key) {
                let _ = s.send(Message::RunMenuAction(name.to_string()));
            }
        })
    };

    let file_menu = make_menu(vec![
        MenuItem::item("reload", format!("{} (F5)", tr_key(lang, "menu.view.reload"))),
        MenuItem::separator("f_sep1"),
        MenuItem::item("open_bcul", tr_key(lang, "menu.file.open_bcul")),
        MenuItem::item("save_bcul", tr_key(lang, "menu.file.save_bcul")),
        MenuItem::item("save_default_bcul", tr_key(lang, "menu.file.save_default_bcul")),
        MenuItem::separator("f_sep2"),
        opt_item(
            "export_json",
            &format!("{} (JSON)", tr_key(lang, "menu.file.export_selected")),
            has_sel,
        ),
        MenuItem::item("export_xml", tr_key(lang, "menu.file.export_xml")),
        opt_item("export_bat", tr_key(lang, "menu.file.export_batch"), has_sel),
        opt_item(
            "export_ps1",
            tr_key(lang, "menu.file.export_store_ps"),
            has_store,
        ),
        MenuItem::separator("f_sep3"),
        MenuItem::item("exit", tr_key(lang, "menu.file.exit")),
    ]);

    let view_menu = make_menu(vec![
        toggle_item("toggle_legend", tr_key(lang, "menu.view.toggle_legend"), app.show_legend),
        toggle_item("toggle_toolbar", tr_key(lang, "menu.view.toggle_toolbar"), app.show_toolbar),
        toggle_item("toggle_treemap", tr_key(lang, "menu.view.toggle_treemap"), app.show_treemap),
        toggle_item("toggle_sidebar", tr_key(lang, "menu.view.toggle_sidebar"), app.show_sidebar),
        toggle_item(
            "toggle_statusbar",
            tr_key(lang, "menu.view.toggle_statusbar"),
            app.show_statusbar,
        ),
        MenuItem::separator("v_sep1"),
        toggle_item("toggle_colorblind", tr_key(lang, "settings.colorblind"), app.colorblind),
    ]);

    let filters_menu = make_menu(vec![
        MenuItem::submenu(
            "presets",
            tr_key(lang, "menu.view.quick_filters"),
            [
                MenuItem::item("preset_default", tr_key(lang, "menu.view.filter_default")),
                MenuItem::item("preset_basic", tr_key(lang, "menu.view.filter_basic")),
                MenuItem::item("preset_sys", tr_key(lang, "menu.view.filter_syscomp")),
                MenuItem::item("preset_all", tr_key(lang, "menu.view.filter_everything")),
                MenuItem::item("preset_startup", tr_key(lang, "menu.view.filter_startup")),
                MenuItem::item("preset_browsers", tr_key(lang, "menu.view.filter_browsers")),
            ],
        ),
        MenuItem::separator("qf_sep1"),
        MenuItem::item("cat_tweaks", tr_key(lang, "menu.view.filter_tweaks")),
        MenuItem::item("cat_orphans", tr_key(lang, "menu.view.filter_unreg")),
        MenuItem::item("cat_updates", tr_key(lang, "menu.view.filter_updates")),
        MenuItem::item("cat_invalid", tr_key(lang, "legend.invalid")),
        MenuItem::item("cat_winfeatures", tr_key(lang, "menu.view.filter_features")),
        MenuItem::item("cat_store", tr_key(lang, "menu.view.filter_store")),
    ]);

    let basic_ops_menu = make_menu(vec![
        opt_item(
            "uninstall",
            &format!("{} (Del)", tr_key(lang, "menu.tools.uninstall")),
            has_sel,
        ),
        opt_item(
            "quiet",
            &format!("{} (Shift+Del)", tr_key(lang, "menu.tools.quiet_uninstall")),
            has_sel,
        ),
        opt_item("modify", tr_key(lang, "menu.tools.modify"), one_sel && has_modify),
        MenuItem::separator("b_sep1"),
        MenuItem::submenu(
            "copy_sub",
            tr_key(lang, "menu.edit.copy_clip"),
            [
                MenuItem::item("copy_advanced", tr_key(lang, "ctx.app.copy_adv")),
                MenuItem::item("copy_full", tr_key(lang, "ctx.app.copy_full")),
                MenuItem::item("copy_name", tr_key(lang, "ctx.app.copy_name")),
                MenuItem::item("copy_guid", tr_key(lang, "ctx.app.copy_guid")),
                MenuItem::item("copy_reg", tr_key(lang, "ctx.app.copy_reg")),
                MenuItem::item("copy_uninstall", tr_key(lang, "ctx.app.copy_uninst")),
            ],
        ),
        MenuItem::submenu(
            "open_sub",
            tr_key(lang, "ctx.app.open_sub"),
            [
                opt_item(
                    "open_install_dir",
                    tr_key(lang, "ctx.app.open_install"),
                    one_sel && has_install,
                ),
                opt_item(
                    "open_uninstaller_dir",
                    tr_key(lang, "ctx.app.open_uninst"),
                    one_sel && has_uninst,
                ),
                opt_item(
                    "open_source_dir",
                    tr_key(lang, "ctx.app.open_source"),
                    one_sel && has_source,
                ),
            ],
        ),
        opt_item("open_web", tr_key(lang, "ctx.app.open_web"), one_sel && has_url),
        MenuItem::submenu(
            "search_sub",
            tr_key(lang, "ctx.app.search_online"),
            [
                MenuItem::item("search_google", "Google"),
                MenuItem::item("search_alternativeto", "AlternativeTo.net"),
                MenuItem::item("search_github", "GitHub.com"),
                MenuItem::item("search_fosshub", "FossHub.com"),
            ],
        ),
        MenuItem::separator("b_sep2"),
        opt_item("edit_note", tr_key(lang, "menu.edit.edit_note"), has_sel),
        opt_item(
            "properties",
            &format!("{} (Alt+Enter)", tr_key(lang, "ctx.app.properties")),
            has_sel,
        ),
    ]);

    let adv_ops_menu = make_menu(vec![
        opt_item("manual", tr_key(lang, "menu.tools.scan_junk_selected"), has_sel),
        opt_item("force_uninstall", tr_key(lang, "menu.tools.force_delete"), has_sel),
        MenuItem::separator("a_sep1"),
        opt_item("open_regedit", tr_key(lang, "ctx.app.open_regedit"), one_sel && has_reg),
        opt_item("rename_key", tr_key(lang, "menu.tools.rename_reg"), one_sel && has_reg),
        opt_item(
            "take_ownership",
            tr_key(lang, "menu.tools.take_ownership"),
            one_sel && (has_install || has_uninst),
        ),
        MenuItem::separator("a_sep2"),
        opt_item("bcul_include", tr_key(lang, "menu.edit.include"), has_sel),
        opt_item("bcul_exclude", tr_key(lang, "menu.edit.exclude"), has_sel),
    ]);

    let tools_menu = make_menu(vec![
        MenuItem::item("target_window", tr_key(lang, "menu.tools.target")),
        MenuItem::separator("t_sep1"),
        MenuItem::item("tool_startup", tr_key(lang, "menu.tools.startup_mgr")),
        MenuItem::item("tool_services", tr_key(lang, "nav.services")),
        MenuItem::item("tool_tasks", tr_key(lang, "nav.tasks")),
        MenuItem::item("tool_bho", tr_key(lang, "nav.bho")),
        MenuItem::item("tool_leftovers", tr_key(lang, "menu.tools.clean_pf")),
        MenuItem::separator("t_sep2"),
        MenuItem::item("tool_cleanmgr", tr_key(lang, "menu.tools.disk_cleanup")),
        MenuItem::item("tool_appwiz", tr_key(lang, "menu.tools.programs_features")),
        MenuItem::item("tool_rstrui", tr_key(lang, "menu.tools.sys_restore")),
        MenuItem::separator("t_sep3"),
        MenuItem::item("first_start", tr_key(lang, "menu.help.wizard")),
        MenuItem::item("tool_settings", tr_key(lang, "menu.tools.settings")),
    ]);

    let help_menu = make_menu(vec![
        MenuItem::item("first_start", tr_key(lang, "menu.help.wizard")),
        MenuItem::item("about", tr_key(lang, "menu.help.about")),
    ]);

    MenuBar::new()
        .items((
            MenuBarItem::new().title(tr_key(lang, "menu.file")).menu(file_menu),
            MenuBarItem::new().title(tr_key(lang, "menu.view")).menu(view_menu),
            MenuBarItem::new().title(tr_key(lang, "menu.view.quick_filters")).menu(filters_menu),
            MenuBarItem::new().title(tr_key(lang, "menu.edit")).menu(basic_ops_menu),
            MenuBarItem::new().title(tr_key(lang, "ctx.app.uninstall")).menu(adv_ops_menu),
            MenuBarItem::new().title(tr_key(lang, "menu.tools")).menu(tools_menu),
            MenuBarItem::new().title(tr_key(lang, "menu.help")).menu(help_menu),
        ))
        .into()
}

fn toolbar_btn(label: &str, glyph: &str, enabled: bool, on_click: Callback<()>) -> View {
    Button::new()
        .style(ButtonStyle::Subtle)
        .is_enabled(enabled)
        .padding(Thickness::new(10.0, 5.0, 10.0, 5.0))
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
                .children((
                    FontIcon::new().glyph(glyph).font_size(14.0),
                    TextBlock::new()
                        .text(label)
                        .font_size(13.0)
                        .vertical_alignment(VerticalAlignment::Center),
                )),
        )
        .on_click(on_click)
        .tooltip(label)
        .into()
}

fn toolbar_sep(is_dark: bool) -> View {
    let sep_color = if is_dark {
        Color::argb(95, 255, 255, 255)
    } else {
        Color::argb(75, 0, 0, 0)
    };
    Border::new()
        .width(1.5)
        .height(22.0)
        .margin(Thickness::xy(6.0, 0.0))
        .background(sep_color)
        .vertical_alignment(VerticalAlignment::Center)
        .into()
}

pub fn build_command_bar(app: &BulkUninstallerApp, context: &mut ViewContext<BulkUninstallerApp>) -> View {
    let lang = app.lang();
    let is_dark = app.is_dark_theme();
    let has_sel = !app.selected_ids.is_empty() || app.primary_selected_id.is_some();
    let sel_apps = app.effective_selected_apps(None);
    let can_modify = sel_apps.len() == 1
        && sel_apps[0]
            .modify_path
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    let primary = StackPanel::new()
        .grid_column(0)
        .orientation(Orientation::Horizontal)
        .horizontal_alignment(HorizontalAlignment::Left)
        .vertical_alignment(VerticalAlignment::Center)
        .spacing(2.0)
        .children(vec![
            toolbar_btn(
                tr_key(lang, "toolbar.refresh"),
                "\u{E72C}",
                true,
                context.message(Message::StartScan),
            ),
            toolbar_sep(is_dark),
            toolbar_btn(
                tr_key(lang, "toolbar.sel_all"),
                "\u{E8B3}",
                true,
                context.message(Message::SelectAll),
            ),
            toolbar_btn(
                tr_key(lang, "toolbar.none"),
                "\u{E8E6}",
                has_sel,
                context.message(Message::DeselectAll),
            ),
            toolbar_btn(
                tr_key(lang, "toolbar.invert"),
                "\u{E8AB}",
                true,
                context.message(Message::InvertSelection),
            ),
            toolbar_sep(is_dark),
            toolbar_btn(
                tr_key(lang, "toolbar.uninstall"),
                "\u{E74D}",
                has_sel,
                context.message(Message::RunMenuAction("uninstall".to_string())),
            ),
            toolbar_btn(
                tr_key(lang, "toolbar.quiet"),
                "\u{E768}",
                has_sel,
                context.message(Message::RunMenuAction("quiet".to_string())),
            ),
            toolbar_btn(
                tr_key(lang, "toolbar.modify"),
                "\u{E70F}",
                can_modify,
                context.message(Message::RunMenuAction("modify".to_string())),
            ),
            toolbar_btn(
                tr_key(lang, "toolbar.target"),
                "\u{E71E}",
                true,
                context.message(Message::OpenTargetWindow),
            ),
            toolbar_sep(is_dark),
            toolbar_btn(
                tr_key(lang, "toolbar.properties"),
                "\u{E946}",
                has_sel,
                context.message(Message::OpenProperties(None)),
            ),
            toolbar_btn(
                tr_key(lang, "toolbar.settings"),
                "\u{E713}",
                true,
                context.message(Message::Navigate(crate::state::NavSection::Settings)),
            ),
        ]);

    let right_overflow = CommandBar::new()
        .grid_column(1)
        .horizontal_alignment(HorizontalAlignment::Right)
        .vertical_alignment(VerticalAlignment::Center)
        .secondary_commands((
            AppBarButton::new()
                .label(tr_key(lang, "menu.tools.scan_junk_selected"))
                .icon(Icon::font("\u{E74D}"))
                .is_enabled(has_sel)
                .on_click(context.message(Message::RunMenuAction("manual".to_string()))),
            AppBarButton::new()
                .label(tr_key(lang, "menu.tools.force_delete"))
                .icon(Icon::font("\u{E74D}"))
                .is_enabled(has_sel)
                .on_click(context.message(Message::RunMenuAction("force_uninstall".to_string()))),
            AppBarSeparator::new(),
            AppBarButton::new()
                .label(tr_key(lang, "menu.tools.startup_mgr"))
                .icon(Icon::font("\u{E7E8}"))
                .on_click(context.message(Message::RunMenuAction("tool_startup".to_string()))),
            AppBarButton::new()
                .label(tr_key(lang, "nav.services"))
                .icon(Icon::font("\u{E90F}"))
                .on_click(context.message(Message::RunMenuAction("tool_services".to_string()))),
            AppBarButton::new()
                .label(tr_key(lang, "nav.tasks"))
                .icon(Icon::font("\u{E823}"))
                .on_click(context.message(Message::RunMenuAction("tool_tasks".to_string()))),
            AppBarButton::new()
                .label(tr_key(lang, "nav.bho"))
                .icon(Icon::font("\u{E774}"))
                .on_click(context.message(Message::RunMenuAction("tool_bho".to_string()))),
            AppBarButton::new()
                .label(tr_key(lang, "nav.leftovers"))
                .icon(Icon::font("\u{EA99}"))
                .on_click(context.message(Message::RunMenuAction("tool_leftovers".to_string()))),
        ));

    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(6.0)
        .children((primary, right_overflow))
        .into()
}

fn build_context_menu_items(advanced_mode: bool, lang: &str) -> Vec<MenuItem> {
    let mut items = vec![
        MenuItem::item("uninstall", tr_key(lang, "ctx.app.uninstall")),
        MenuItem::item("quiet", tr_key(lang, "ctx.app.quiet_uninstall")),
        MenuItem::item("force_uninstall", tr_key(lang, "ctx.app.force_delete")),
        MenuItem::item("manual", tr_key(lang, "ctx.app.scan_junk")),
        MenuItem::separator("c_sep1"),
    ];
    if advanced_mode {
        items.push(MenuItem::item("bcul_include", tr_key(lang, "ctx.app.include")));
        items.push(MenuItem::item("bcul_exclude", tr_key(lang, "ctx.app.exclude")));
        items.push(MenuItem::separator("c_sep2"));
    }
    items.extend([
        MenuItem::submenu(
            "copy_sub",
            tr_key(lang, "ctx.app.copy_sub"),
            [
                MenuItem::item("copy_advanced", tr_key(lang, "ctx.app.copy_adv")),
                MenuItem::item("copy_full", tr_key(lang, "ctx.app.copy_full")),
                MenuItem::item("copy_name", tr_key(lang, "ctx.app.copy_name")),
                MenuItem::item("copy_guid", tr_key(lang, "ctx.app.copy_guid")),
                MenuItem::item("copy_reg", tr_key(lang, "ctx.app.copy_reg")),
                MenuItem::item("copy_uninstall", tr_key(lang, "ctx.app.copy_uninst")),
            ],
        ),
        MenuItem::separator("c_sep3"),
        MenuItem::submenu(
            "open_sub",
            tr_key(lang, "ctx.app.open_sub"),
            [
                MenuItem::item("open_install_dir", tr_key(lang, "ctx.app.open_install")),
                MenuItem::item("open_uninstaller_dir", tr_key(lang, "ctx.app.open_uninst")),
                MenuItem::item("open_source_dir", tr_key(lang, "ctx.app.open_source")),
            ],
        ),
        MenuItem::item("open_regedit", tr_key(lang, "ctx.app.open_regedit")),
        MenuItem::item("rename_key", tr_key(lang, "ctx.app.rename_reg")),
        MenuItem::item("take_ownership", tr_key(lang, "ctx.app.take_ownership")),
        MenuItem::item("open_web", tr_key(lang, "ctx.app.open_web")),
        MenuItem::separator("c_sep4"),
        MenuItem::item("edit_note", tr_key(lang, "ctx.app.edit_note")),
        MenuItem::item("properties", tr_key(lang, "ctx.app.properties")),
    ]);
    items
}

pub fn build_table_context_menu(
    advanced_mode: bool,
    lang: &str,
    sender: LocalSender<Message>,
) -> Menu {
    Menu::new(build_context_menu_items(advanced_mode, lang), move |key: Key| {
        if let Some(action) = key_to_str(&key) {
            let _ = sender.send(Message::RunMenuAction(action.to_string()));
        }
    })
}

pub fn build_row_context_menu(
    app_id: String,
    advanced_mode: bool,
    lang: &str,
    sender: LocalSender<Message>,
) -> Menu {
    Menu::new(build_context_menu_items(advanced_mode, lang), move |key: Key| {
        if let Some(action) = key_to_str(&key) {
            let _ = sender.send(Message::RunRowAction {
                app_id: app_id.clone(),
                action: action.to_string(),
            });
        }
    })
}

pub fn key_to_str(key: &Key) -> Option<&str> {
    key.as_str()
}
