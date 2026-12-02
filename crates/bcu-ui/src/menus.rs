//! Native WinUI 3 MenuBar, CommandBar toolbar, and row/treemap context Menu builders.

use crate::state::{BulkUninstallerApp, Message};
use bcu_core::{tr_key, AppEntry};
use windows_reactor::*;

static SEARCH_PNG_GOOGLE: &[u8] = include_bytes!("../assets/search/google.png");
static SEARCH_PNG_ALTERNATIVETO: &[u8] = include_bytes!("../assets/search/alternativeto.png");
static SEARCH_PNG_SLANT: &[u8] = include_bytes!("../assets/search/slant.png");
static SEARCH_PNG_FOSSHUB: &[u8] = include_bytes!("../assets/search/fosshub.png");
static SEARCH_PNG_SOURCEFORGE: &[u8] = include_bytes!("../assets/search/sourceforge.png");
static SEARCH_PNG_GITHUB: &[u8] = include_bytes!("../assets/search/github.png");
static SEARCH_PNG_FILEHIPPO: &[u8] = include_bytes!("../assets/search/filehippo.png");

fn brand_icon(bytes: &'static [u8]) -> Icon {
    Icon::image_data(EncodedImage::from_static(bytes))
}

fn opt_icon_item(key: &str, label: &str, glyph: &str, enabled: bool) -> MenuItem {
    MenuItem::item_with_icon(key, label, Icon::font(glyph)).enabled(enabled)
}

fn toggle_item(key: &str, label: &str, checked: bool) -> MenuItem {
    let item = MenuItem::item(key, label);
    if checked {
        item.icon(Icon::font("\u{E73E}"))
    } else {
        item
    }
}

fn search_online_submenu(lang: &str, enabled: bool) -> MenuItem {
    MenuItem::submenu(
        "search_sub",
        tr_key(lang, "ctx.app.search_online"),
        [
            MenuItem::item_with_icon("search_google", "Google", brand_icon(SEARCH_PNG_GOOGLE))
                .enabled(enabled),
            MenuItem::item_with_icon(
                "search_alternativeto",
                "AlternativeTo",
                brand_icon(SEARCH_PNG_ALTERNATIVETO),
            )
            .enabled(enabled),
            MenuItem::item_with_icon("search_slant", "Slant", brand_icon(SEARCH_PNG_SLANT))
                .enabled(enabled),
            MenuItem::separator("s_sep1"),
            MenuItem::item_with_icon("search_fosshub", "FossHub", brand_icon(SEARCH_PNG_FOSSHUB))
                .enabled(enabled),
            MenuItem::item_with_icon(
                "search_sourceforge",
                "SourceForge",
                brand_icon(SEARCH_PNG_SOURCEFORGE),
            )
            .enabled(enabled),
            MenuItem::item_with_icon("search_github", "GitHub", brand_icon(SEARCH_PNG_GITHUB))
                .enabled(enabled),
            MenuItem::item_with_icon(
                "search_filehippo",
                "FileHippo",
                brand_icon(SEARCH_PNG_FILEHIPPO),
            )
            .enabled(enabled),
        ],
    )
    .enabled(enabled)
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
    let has_guid = first.is_some_and(|a| a.bundle_provider_key.as_deref().is_some_and(|g| !g.trim().is_empty()));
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
        MenuItem::item_with_icon(
            "reload",
            format!("{} (F5)", tr_key(lang, "menu.view.reload")),
            Icon::font("\u{E72C}"),
        ),
        MenuItem::separator("f_sep1"),
        MenuItem::item_with_icon("open_bcul", tr_key(lang, "menu.file.open_bcul"), Icon::font("\u{E838}")),
        MenuItem::item_with_icon("save_bcul", tr_key(lang, "menu.file.save_bcul"), Icon::font("\u{E74E}")),
        MenuItem::item_with_icon("save_default_bcul", tr_key(lang, "menu.file.save_default_bcul"), Icon::font("\u{E74E}")),
        MenuItem::separator("f_sep2"),
        opt_icon_item(
            "export_json",
            &format!("{} (JSON)", tr_key(lang, "menu.file.export_selected")),
            "\u{EDE1}",
            has_sel,
        ),
        MenuItem::item_with_icon("export_xml", tr_key(lang, "menu.file.export_xml"), Icon::font("\u{EDE1}")),
        opt_icon_item("export_bat", tr_key(lang, "menu.file.export_batch"), "\u{E756}", has_sel),
        opt_icon_item(
            "export_ps1",
            tr_key(lang, "menu.file.export_store_ps"),
            "\u{E756}",
            has_store,
        ),
        MenuItem::separator("f_sep3"),
        MenuItem::item_with_icon("exit", tr_key(lang, "menu.file.exit"), Icon::font("\u{E7E8}")),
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
                MenuItem::item_with_icon("preset_default", tr_key(lang, "menu.view.filter_default"), Icon::font("\u{E71C}")),
                MenuItem::item_with_icon("preset_basic", tr_key(lang, "menu.view.filter_basic"), Icon::font("\u{E71D}")),
                MenuItem::item_with_icon("preset_sys", tr_key(lang, "menu.view.filter_syscomp"), Icon::font("\u{E90F}")),
                MenuItem::item_with_icon("preset_all", tr_key(lang, "menu.view.filter_everything"), Icon::font("\u{E8A9}")),
                MenuItem::item_with_icon("preset_startup", tr_key(lang, "menu.view.filter_startup"), Icon::font("\u{E7E8}")),
                MenuItem::item_with_icon("preset_browsers", tr_key(lang, "menu.view.filter_browsers"), Icon::font("\u{E774}")),
            ],
        ),
        MenuItem::separator("qf_sep1"),
        MenuItem::item_with_icon("cat_tweaks", tr_key(lang, "menu.view.filter_tweaks"), Icon::font("\u{E90F}")),
        MenuItem::item_with_icon("cat_orphans", tr_key(lang, "menu.view.filter_unreg"), Icon::font("\u{E7BA}")),
        MenuItem::item_with_icon("cat_updates", tr_key(lang, "menu.view.filter_updates"), Icon::font("\u{E895}")),
        MenuItem::item_with_icon("cat_invalid", tr_key(lang, "legend.invalid"), Icon::font("\u{E783}")),
        MenuItem::item_with_icon("cat_winfeatures", tr_key(lang, "menu.view.filter_features"), Icon::font("\u{E74C}")),
        MenuItem::item_with_icon("cat_store", tr_key(lang, "menu.view.filter_store"), Icon::font("\u{E719}")),
    ]);

    let basic_ops_menu = make_menu(vec![
        opt_icon_item(
            "uninstall",
            &format!("{} (Del)", tr_key(lang, "menu.tools.uninstall")),
            "\u{E74D}",
            has_sel,
        ),
        opt_icon_item(
            "quiet",
            &format!("{} (Shift+Del)", tr_key(lang, "menu.tools.quiet_uninstall")),
            "\u{E945}",
            has_sel,
        ),
        opt_icon_item("modify", tr_key(lang, "menu.tools.modify"), "\u{E70F}", one_sel && has_modify),
        MenuItem::separator("b_sep1"),
        MenuItem::submenu(
            "copy_sub",
            tr_key(lang, "menu.edit.copy_clip"),
            [
                MenuItem::item_with_icon("copy_advanced", tr_key(lang, "ctx.app.copy_adv"), Icon::font("\u{E8C8}")),
                MenuItem::separator("bc_sep1"),
                MenuItem::item_with_icon("copy_full", tr_key(lang, "ctx.app.copy_full"), Icon::font("\u{E8C8}")),
                MenuItem::item_with_icon("copy_name", tr_key(lang, "ctx.app.copy_name"), Icon::font("\u{E8A5}")),
                opt_icon_item("copy_guid", tr_key(lang, "ctx.app.copy_guid"), "\u{E8D7}", has_guid),
                opt_icon_item("copy_reg", tr_key(lang, "ctx.app.copy_reg"), "\u{E8AC}", has_reg),
                MenuItem::item_with_icon("copy_uninstall", tr_key(lang, "ctx.app.copy_uninst"), Icon::font("\u{E756}")),
            ],
        )
        .enabled(has_sel),
        MenuItem::submenu(
            "open_sub",
            tr_key(lang, "ctx.app.open_sub"),
            [
                opt_icon_item(
                    "open_install_dir",
                    tr_key(lang, "ctx.app.open_install"),
                    "\u{E8B7}",
                    one_sel && has_install,
                ),
                opt_icon_item(
                    "open_uninstaller_dir",
                    tr_key(lang, "ctx.app.open_uninst"),
                    "\u{E838}",
                    one_sel && has_uninst,
                ),
                opt_icon_item(
                    "open_source_dir",
                    tr_key(lang, "ctx.app.open_source"),
                    "\u{E8F4}",
                    one_sel && has_source,
                ),
            ],
        )
        .enabled(one_sel && (has_install || has_uninst || has_source)),
        opt_icon_item("open_web", tr_key(lang, "ctx.app.open_web"), "\u{E774}", one_sel && has_url),
        search_online_submenu(lang, has_sel),
        opt_icon_item("rate", tr_key(lang, "ctx.app.rate"), "\u{E734}", has_sel),
        MenuItem::separator("b_sep2"),
        opt_icon_item("edit_note", tr_key(lang, "menu.edit.edit_note"), "\u{E70F}", has_sel),
        opt_icon_item(
            "properties",
            &format!("{} (Alt+Enter)", tr_key(lang, "ctx.app.properties")),
            "\u{E946}",
            has_sel,
        ),
    ]);

    let adv_ops_menu = make_menu(vec![
        opt_icon_item("manual", tr_key(lang, "ctx.app.manual_uninstall"), "\u{EA99}", has_sel),
        opt_icon_item("force_uninstall", tr_key(lang, "menu.tools.force_delete"), "\u{E74D}", has_sel),
        MenuItem::separator("a_sep1"),
        opt_icon_item("open_regedit", tr_key(lang, "ctx.app.open_regedit"), "\u{E8D7}", one_sel && has_reg),
        opt_icon_item("rename_key", tr_key(lang, "menu.tools.rename_reg"), "\u{E8AC}", one_sel && has_reg),
        opt_icon_item("delete_reg", tr_key(lang, "ctx.app.delete_reg"), "\u{E74D}", has_sel && has_reg),
        opt_icon_item(
            "take_ownership",
            tr_key(lang, "menu.tools.take_ownership"),
            "\u{E72E}",
            one_sel && (has_install || has_uninst),
        ),
        MenuItem::separator("a_sep2"),
        opt_icon_item("bcul_include", tr_key(lang, "menu.edit.include"), "\u{E710}", has_sel),
        opt_icon_item("bcul_exclude", tr_key(lang, "menu.edit.exclude"), "\u{E711}", has_sel),
    ]);

    let tools_menu = make_menu(vec![
        MenuItem::item_with_icon("target_window", tr_key(lang, "menu.tools.target"), Icon::font("\u{F272}")),
        MenuItem::separator("t_sep1"),
        MenuItem::item_with_icon("tool_startup", tr_key(lang, "menu.tools.startup_mgr"), Icon::font("\u{E7E8}")),
        MenuItem::item_with_icon("tool_services", tr_key(lang, "nav.services"), Icon::font("\u{E90F}")),
        MenuItem::item_with_icon("tool_tasks", tr_key(lang, "nav.tasks"), Icon::font("\u{E823}")),
        MenuItem::item_with_icon("tool_bho", tr_key(lang, "nav.bho"), Icon::font("\u{E774}")),
        MenuItem::item_with_icon("tool_leftovers", tr_key(lang, "menu.tools.clean_pf"), Icon::font("\u{EA99}")),
        MenuItem::separator("t_sep2"),
        MenuItem::item_with_icon("tool_cleanmgr", tr_key(lang, "menu.tools.disk_cleanup"), Icon::font("\u{EDA2}")),
        MenuItem::item_with_icon("tool_appwiz", tr_key(lang, "menu.tools.programs_features"), Icon::font("\u{E71D}")),
        MenuItem::item_with_icon("tool_rstrui", tr_key(lang, "menu.tools.sys_restore"), Icon::font("\u{E777}")),
        MenuItem::separator("t_sep3"),
        MenuItem::item_with_icon("first_start", tr_key(lang, "menu.help.wizard"), Icon::font("\u{E8F1}")),
        MenuItem::item_with_icon("tool_settings", tr_key(lang, "menu.tools.settings"), Icon::font("\u{E713}")),
    ]);

    let help_menu = make_menu(vec![
        MenuItem::item_with_icon("first_start", tr_key(lang, "menu.help.wizard"), Icon::font("\u{E8F1}")),
        MenuItem::item_with_icon("about", tr_key(lang, "menu.help.about"), Icon::font("\u{E946}")),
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
        Color::argb(65, 255, 255, 255)
    } else {
        Color::argb(55, 0, 0, 0)
    };
    Border::new()
        .width(1.0)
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
                "\u{E945}",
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
                "\u{F272}",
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

struct ContextSelMeta {
    has_sel: bool,
    one_sel: bool,
    can_uninstall: bool,
    can_quiet: bool,
    can_manual: bool,
    has_guid: bool,
    has_reg: bool,
    has_uninstall_str: bool,
    has_install: bool,
    has_uninst: bool,
    has_source: bool,
    has_url: bool,
    executables: Vec<String>,
}

impl ContextSelMeta {
    fn from_apps(sel: &[&AppEntry]) -> Self {
        let has_sel = !sel.is_empty();
        let one_sel = sel.len() == 1;
        let first = sel.first().copied();
        let can_uninstall = sel.iter().any(|a| a.uninstall_possible());
        let can_quiet = sel.iter().any(|a| a.quiet_uninstall_possible());
        let can_manual = sel.iter().any(|a| {
            a.is_valid
                || a.is_registered
                || a.uninstall_possible()
                || a.install_location.is_some()
                || a.uninstaller_location.is_some()
        });
        let has_guid = sel
            .iter()
            .any(|a| a.bundle_provider_key.as_deref().is_some_and(|g| !g.trim().is_empty()));
        let has_reg = sel.iter().any(|a| a.registry_path.is_some());
        let has_uninstall_str = sel.iter().any(|a| a.uninstall_possible());
        let has_install = sel.iter().any(|a| a.install_location.is_some());
        let has_uninst = sel
            .iter()
            .any(|a| a.uninstaller_full_filename.is_some() || a.uninstaller_location.is_some());
        let has_source = sel.iter().any(|a| a.install_source.is_some());
        let has_url = sel
            .iter()
            .any(|a| a.about_url.as_deref().is_some_and(|u| !u.trim().is_empty()));
        let executables: Vec<String> = if one_sel {
            first
                .map(|a| {
                    a.sorted_executables
                        .iter()
                        .take(10)
                        .map(|p| p.to_string_lossy().to_string())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Self {
            has_sel,
            one_sel,
            can_uninstall,
            can_quiet,
            can_manual,
            has_guid,
            has_reg,
            has_uninstall_str,
            has_install,
            has_uninst,
            has_source,
            has_url,
            executables,
        }
    }
}

fn build_context_menu_items(meta: &ContextSelMeta, advanced_mode: bool, lang: &str) -> Vec<MenuItem> {
    let run_items: Vec<MenuItem> = meta
        .executables
        .iter()
        .enumerate()
        .map(|(idx, exe)| {
            MenuItem::item_with_icon(
                format!("run_exec::{idx}"),
                exe.as_str(),
                Icon::font("\u{E768}"),
            )
        })
        .collect();
    let has_run = !run_items.is_empty();

    let msi_enabled = meta.one_sel && meta.has_guid;
    let msi_sub = MenuItem::submenu(
        "msi_sub",
        tr_key(lang, "ctx.app.msi_sub"),
        [
            opt_icon_item("msi_i", tr_key(lang, "ctx.app.msi_i"), "\u{E896}", msi_enabled),
            opt_icon_item("msi_x", tr_key(lang, "ctx.app.msi_x"), "\u{E74D}", msi_enabled),
            opt_icon_item("msi_q", tr_key(lang, "ctx.app.msi_q"), "\u{E945}", msi_enabled),
        ],
    )
    .enabled(msi_enabled);

    let mut items = vec![
        opt_icon_item(
            "uninstall",
            tr_key(lang, "ctx.app.uninstall"),
            "\u{E74D}",
            meta.can_uninstall || meta.has_sel,
        ),
        opt_icon_item(
            "quiet",
            tr_key(lang, "ctx.app.quiet_uninstall"),
            "\u{E945}",
            meta.can_quiet,
        ),
        opt_icon_item(
            "manual",
            tr_key(lang, "ctx.app.manual_uninstall"),
            "\u{EA99}",
            meta.can_manual || meta.has_sel,
        ),
        msi_sub,
    ];
    if advanced_mode {
        items.push(MenuItem::separator("c_sep_adv"));
        items.push(opt_icon_item("bcul_exclude", tr_key(lang, "ctx.app.exclude"), "\u{E711}", meta.has_sel));
        items.push(opt_icon_item("bcul_include", tr_key(lang, "ctx.app.include"), "\u{E710}", meta.has_sel));
    }
    items.extend([
        MenuItem::separator("c_sep1"),
        MenuItem::submenu("run_sub", tr_key(lang, "ctx.app.run"), run_items).enabled(has_run),
        MenuItem::separator("c_sep2"),
        MenuItem::submenu(
            "copy_sub",
            tr_key(lang, "ctx.app.copy_sub"),
            [
                opt_icon_item("copy_advanced", tr_key(lang, "ctx.app.copy_adv"), "\u{E8C8}", meta.has_sel),
                MenuItem::separator("cp_sep1"),
                opt_icon_item("copy_full", tr_key(lang, "ctx.app.copy_full"), "\u{E8C8}", meta.has_sel),
                opt_icon_item("copy_name", tr_key(lang, "ctx.app.copy_name"), "\u{E8A5}", meta.has_sel),
                opt_icon_item("copy_guid", tr_key(lang, "ctx.app.copy_guid"), "\u{E8D7}", meta.has_guid),
                opt_icon_item("copy_reg", tr_key(lang, "ctx.app.copy_reg"), "\u{E8AC}", meta.has_reg),
                opt_icon_item(
                    "copy_uninstall",
                    tr_key(lang, "ctx.app.copy_uninst"),
                    "\u{E756}",
                    meta.has_uninstall_str,
                ),
            ],
        )
        .enabled(meta.has_sel),
        opt_icon_item("delete_reg", tr_key(lang, "ctx.app.delete_reg"), "\u{E74D}", meta.has_reg),
        opt_icon_item("rename_key", tr_key(lang, "ctx.app.rename_reg"), "\u{E8AC}", meta.one_sel && meta.has_reg),
        MenuItem::separator("c_sep3"),
        MenuItem::submenu(
            "open_sub",
            tr_key(lang, "ctx.app.open_sub"),
            [
                opt_icon_item("open_install_dir", tr_key(lang, "ctx.app.open_install"), "\u{E8B7}", meta.has_install),
                opt_icon_item("open_uninstaller_dir", tr_key(lang, "ctx.app.open_uninst"), "\u{E838}", meta.has_uninst),
                opt_icon_item("open_source_dir", tr_key(lang, "ctx.app.open_source"), "\u{E8F4}", meta.has_source),
            ],
        )
        .enabled(meta.has_install || meta.has_uninst || meta.has_source),
        opt_icon_item("open_web", tr_key(lang, "ctx.app.open_web"), "\u{E774}", meta.has_url),
        search_online_submenu(lang, meta.has_sel),
        opt_icon_item("rate", tr_key(lang, "ctx.app.rate"), "\u{E734}", meta.has_sel),
        MenuItem::separator("c_sep4"),
        opt_icon_item("edit_note", tr_key(lang, "ctx.app.edit_note"), "\u{E70F}", meta.has_sel),
        MenuItem::separator("c_sep5"),
        opt_icon_item("properties", tr_key(lang, "ctx.app.properties"), "\u{E946}", meta.has_sel),
    ]);
    items
}

pub fn build_table_context_menu(
    selected_apps: &[&AppEntry],
    advanced_mode: bool,
    lang: &str,
    sender: LocalSender<Message>,
) -> Menu {
    let meta = ContextSelMeta::from_apps(selected_apps);
    Menu::new(build_context_menu_items(&meta, advanced_mode, lang), move |key: Key| {
        if let Some(action) = key_to_str(&key) {
            let _ = sender.send(Message::RunMenuAction(action.to_string()));
        }
    })
}

pub fn build_row_context_menu(
    app: &AppEntry,
    advanced_mode: bool,
    lang: &str,
    sender: LocalSender<Message>,
) -> Menu {
    let app_id = app.id.clone();
    let meta = ContextSelMeta::from_apps(&[app]);
    Menu::new(build_context_menu_items(&meta, advanced_mode, lang), move |key: Key| {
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
