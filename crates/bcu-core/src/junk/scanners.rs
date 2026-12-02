//! All 22 BCUninstaller Junk Scanners + `ProgramFilesOrphans` + `JunkManager` deduplication.

use crate::junk::confidence::{
    generate_confidence, is_known_user_folder, is_questionable_dir_name, rec_all_subdirs_matched,
    rec_company_match, rec_dir_still_used, rec_empty_folder, rec_executables_present,
    rec_explicit_connection, rec_files_present, rec_is_store_app, rec_many_files_present,
    rec_name_still_used, rec_no_subdirs, rec_product_perfect_match, rec_publisher_still_used,
    rec_questionable_dir_name, rec_uninstaller_reg_key, ConfidenceScore,
};
use crate::junk::containers::{JunkKind, JunkNode};
use crate::model::{AppEntry, UninstallerType};
use crate::startup::{find_startups_for_app, StartupEntryItem};
use crate::uninstaller::resolve_lnk_target;
use crate::win32::{
    enum_reg_subkeys, fast_dir_size_kb, is_system_directory, parse_reg_path, program_files_dirs,
    read_reg_values_map, reg_key_exists, RegHive, RegView,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn norm_path_str(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn self_exe_dir_lc() -> Option<String> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(norm_path_str))
}

fn other_install_locations(target: &AppEntry, all_apps: &[AppEntry]) -> Vec<String> {
    all_apps
        .iter()
        .filter(|a| a.id != target.id)
        .filter_map(|a| a.install_location.as_ref())
        .map(|p| norm_path_str(p))
        .filter(|s| s.len() > 3)
        .collect()
}

fn dir_is_still_used(cand: &Path, others: &[String]) -> bool {
    let cl = norm_path_str(cand);
    if cl.len() <= 3 {
        return false;
    }
    others.iter().any(|ol| {
        cl == *ol || ol.starts_with(&format!("{cl}\\")) || cl.starts_with(&format!("{ol}\\"))
    })
}

fn rot13(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'a'..='m' | 'A'..='M' => ((c as u8) + 13) as char,
            'n'..='z' | 'N'..='Z' => ((c as u8) - 13) as char,
            _ => c,
        })
        .collect()
}

fn is_generic_exe_name(exe_lc: &str) -> bool {
    matches!(
        exe_lc,
        "uninstall.exe"
            | "uninst.exe"
            | "unins000.exe"
            | "unins001.exe"
            | "setup.exe"
            | "install.exe"
            | "installer.exe"
            | "msiexec.exe"
            | "update.exe"
            | "updater.exe"
            | "launcher.exe"
            | "helper.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "explorer.exe"
            | "rundll32.exe"
            | "regsvr32.exe"
            | "svchost.exe"
            | "wscript.exe"
            | "cscript.exe"
            | "dism.exe"
    ) || exe_lc.starts_with("unins0")
}

fn collect_app_exe_names(app: &AppEntry) -> HashSet<String> {
    let mut out = HashSet::new();
    for p in &app.sorted_executables {
        if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
            let nl = n.to_ascii_lowercase();
            if nl.len() > 4 && !is_generic_exe_name(&nl) {
                out.insert(nl);
            }
        }
    }
    if let Some(u) = app.uninstaller_full_filename.as_ref() {
        if let Some(n) = u.file_name().and_then(|s| s.to_str()) {
            let nl = n.to_ascii_lowercase();
            if nl.len() > 4 && !is_generic_exe_name(&nl) {
                out.insert(nl);
            }
        }
    }
    out
}

fn path_matches_app(cand_path_lc: &str, app: &AppEntry, exe_names: &HashSet<String>) -> bool {
    if let Some(loc) = app.install_location.as_ref() {
        if !is_system_directory(loc) {
            let loc_lc = norm_path_str(loc);
            if loc_lc.len() > 5
                && (cand_path_lc == loc_lc
                    || cand_path_lc.starts_with(&format!("{loc_lc}\\"))
                    || cand_path_lc.contains(&format!("\\{}\\", loc_lc.trim_start_matches("c:\\"))))
            {
                return true;
            }
        }
    }
    if let Some(fname) = Path::new(cand_path_lc)
        .file_name()
        .and_then(|s| s.to_str())
    {
        if exe_names.contains(fname) {
            return true;
        }
    }
    false
}

fn common_drive_roots() -> Vec<PathBuf> {
    let mut roots = program_files_dirs(true);
    let mut seen: HashSet<String> = roots.iter().map(|p| norm_path_str(p)).collect();
    let mut push = |p: PathBuf| {
        if p.is_dir() && seen.insert(norm_path_str(&p)) {
            roots.push(p);
        }
    };
    if let Some(v) = std::env::var_os("APPDATA") {
        let p = PathBuf::from(&v);
        push(p.clone());
        push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(v) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(&v);
        push(p.clone());
        push(p.join("VirtualStore"));
        if let Some(parent) = p.parent() {
            push(parent.join("LocalLow"));
        }
    }
    if let Some(v) = std::env::var_os("ProgramData") {
        let p = PathBuf::from(&v);
        push(p.clone());
        push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    roots
}

struct PrefetchIndex {
    by_exe_lc: HashMap<String, Vec<PathBuf>>,
}

impl PrefetchIndex {
    fn build() -> Self {
        let mut by_exe_lc: HashMap<String, Vec<PathBuf>> = HashMap::new();
        if let Some(windir) = std::env::var_os("WINDIR") {
            let pf_dir = PathBuf::from(windir).join("Prefetch");
            if let Ok(rd) = std::fs::read_dir(pf_dir) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pf")) {
                        if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                            if let Some((exe_part, _hash)) = fname.rsplit_once('-') {
                                by_exe_lc
                                    .entry(exe_part.to_ascii_lowercase())
                                    .or_default()
                                    .push(p);
                            }
                        }
                    }
                }
            }
        }
        Self { by_exe_lc }
    }
}

struct ShortcutEntry {
    lnk_path: PathBuf,
    target_lc: String,
    dir_name_lc: String,
}

fn collect_all_shortcuts() -> Vec<ShortcutEntry> {
    let mut dirs = Vec::new();
    for var in ["APPDATA", "ProgramData", "USERPROFILE", "PUBLIC"] {
        if let Some(base) = std::env::var_os(var) {
            let b = PathBuf::from(base);
            dirs.push(b.join(r"Microsoft\Windows\Start Menu\Programs"));
            dirs.push(b.join("Desktop"));
            dirs.push(b.join(r"Microsoft\Internet Explorer\Quick Launch"));
        }
    }
    let mut out = Vec::new();
    let mut stack = dirs;
    let mut guard = 0usize;
    while let Some(d) = stack.pop() {
        if !d.is_dir() || guard > 500 {
            continue;
        }
        guard += 1;
        if let Ok(rd) = std::fs::read_dir(&d) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                    if let Some(t) = resolve_lnk_target(&p) {
                        out.push(ShortcutEntry {
                            lnk_path: p,
                            target_lc: norm_path_str(&t),
                            dir_name_lc: d
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase(),
                        });
                    }
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct JunkScanProgress {
    pub completed: usize,
    pub total: usize,
    pub current_item: String,
    pub sub_percent: u8,
}

pub struct JunkManager;

impl JunkManager {
    /// Runs all 22 BCUninstaller scanners for the selected `targets` against system state
    /// and `all_apps`, returning deduplicated, confidence-scored `JunkNode`s.
    pub fn scan_for_apps(
        targets: &[&AppEntry],
        all_apps: &[AppEntry],
        startups: &[StartupEntryItem],
    ) -> Vec<JunkNode> {
        Self::scan_for_apps_with_progress(targets, all_apps, startups, |_| {})
    }

    /// Same as `scan_for_apps`, reporting live dual progress for UI windows.
    pub fn scan_for_apps_with_progress<F>(
        targets: &[&AppEntry],
        all_apps: &[AppEntry],
        startups: &[StartupEntryItem],
        on_progress: F,
    ) -> Vec<JunkNode>
    where
        F: Fn(JunkScanProgress) + Sync,
    {
        if targets.is_empty() {
            return Vec::new();
        }
        let total = targets.len();
        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: targets[0].display_name.clone(),
            sub_percent: 10,
        });

        // Shared system-wide indexes built once
        let drive_roots = common_drive_roots();
        let prefetch = PrefetchIndex::build();
        let shortcuts = collect_all_shortcuts();

        let fw_vals = read_reg_values_map(
            RegHive::LocalMachine,
            r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules",
            RegView::Key64,
        )
        .unwrap_or_default();

        let installer_folders = read_reg_values_map(
            RegHive::LocalMachine,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders",
            RegView::Key64,
        )
        .unwrap_or_default();

        let radar_subs = enum_reg_subkeys(
            RegHive::LocalMachine,
            r"SOFTWARE\Microsoft\RADAR\HeapLeakDetection\DiagnosedApplications",
            RegView::Key64,
        );
        let tracing_subs = enum_reg_subkeys(
            RegHive::LocalMachine,
            r"SOFTWARE\Microsoft\Tracing",
            RegView::Key64,
        );

        let appcompat_keys = [
            (
                RegHive::LocalMachine,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
            ),
            (
                RegHive::CurrentUser,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
            ),
            (
                RegHive::CurrentUser,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
            ),
            (
                RegHive::CurrentUser,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Persisted",
            ),
        ];
        let appcompat_maps: Vec<_> = appcompat_keys
            .iter()
            .filter_map(|(h, sub)| {
                read_reg_values_map(*h, sub, RegView::Key64)
                    .map(|m| (format!("{}\\{}", h.prefix(), sub), m))
            })
            .collect();

        let ua_subs = enum_reg_subkeys(
            RegHive::CurrentUser,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\UserAssist",
            RegView::Default,
        );
        let mut userassist_entries: Vec<(String, String, String)> = Vec::new();
        for guid in ua_subs {
            let sub = format!(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{guid}\Count"
            );
            if let Some(m) = read_reg_values_map(RegHive::CurrentUser, &sub, RegView::Default) {
                let full_k = format!("HKEY_CURRENT_USER\\{sub}");
                for (_, (orig_name, _)) in m {
                    let decoded = rot13(&orig_name).to_ascii_lowercase();
                    userassist_entries.push((full_k.clone(), orig_name, decoded));
                }
            }
        }

        let reg_apps_maps: Vec<_> = [RegHive::CurrentUser, RegHive::LocalMachine]
            .iter()
            .filter_map(|&h| {
                read_reg_values_map(h, r"SOFTWARE\RegisteredApplications", RegView::Key64)
                    .map(|m| (h, m))
            })
            .collect();

        let audio_subs = enum_reg_subkeys(
            RegHive::CurrentUser,
            r"SOFTWARE\Microsoft\Internet Explorer\LowRegistry\Audio\PolicyConfig\PropertyStore",
            RegView::Default,
        );

        let eventlog_subs = enum_reg_subkeys(
            RegHive::LocalMachine,
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application",
            RegView::Key64,
        );

        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: targets[0].display_name.clone(),
            sub_percent: 45,
        });

        let done_counter = AtomicUsize::new(0);

        let raw_nodes: Vec<JunkNode> = targets
            .par_iter()
            .flat_map_iter(|&app| {
                let mut nodes = Vec::new();
                let others = other_install_locations(app, all_apps);
                let exe_names = collect_app_exe_names(app);
                let is_store = app.uninstaller_kind == UninstallerType::StoreApp;

                let push_with_store_penalty =
                    |list: &mut Vec<JunkNode>, mut node: JunkNode| {
                        if is_store {
                            node.confidence.parts.push(rec_is_store_app());
                        }
                        node.selected = node.level() >= crate::model::ConfidenceLevel::Good;
                        list.push(node);
                    };

                // 1. InstallLocationScanner
                if let Some(loc) = app.install_location.as_ref() {
                    if loc.is_dir() && !is_known_user_folder(loc) && !is_system_directory(loc) {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        conf.parts.push(rec_product_perfect_match());
                        if dir_is_still_used(loc, &others) {
                            conf.parts.push(rec_dir_still_used());
                        }
                        let sz = fast_dir_size_kb(loc);
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("inst::{}::{}", app.id, norm_path_str(loc)),
                                app_id: app.id.clone(),
                                app_name: app.display_name.clone(),
                                category: "Install Location",
                                scanner: "InstallLocationScanner",
                                kind: JunkKind::FileSystem {
                                    path: loc.clone(),
                                    is_dir: true,
                                    size_kb: sz,
                                },
                                confidence: conf,
                                selected: false,
                            },
                        );
                    }
                }

                // 2. UninstallerLocationScanner
                if let Some(uloc) = app.uninstaller_location.as_ref() {
                    let same_as_inst = app
                        .install_location
                        .as_ref()
                        .is_some_and(|i| norm_path_str(i) == norm_path_str(uloc));
                    if !same_as_inst
                        && uloc.is_dir()
                        && !is_known_user_folder(uloc)
                        && !is_system_directory(uloc)
                    {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        if dir_is_still_used(uloc, &others) {
                            conf.parts.push(rec_dir_still_used());
                        }
                        let sz = fast_dir_size_kb(uloc);
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("unin::{}::{}", app.id, norm_path_str(uloc)),
                                app_id: app.id.clone(),
                                app_name: app.display_name.clone(),
                                category: "Uninstaller Location",
                                scanner: "UninstallerLocationScanner",
                                kind: JunkKind::FileSystem {
                                    path: uloc.clone(),
                                    is_dir: true,
                                    size_kb: sz,
                                },
                                confidence: conf,
                                selected: false,
                            },
                        );
                    }
                }

                // 3. CommonDriveJunkScanner (AppData, LocalLow, ProgramData, VirtualStore, Start Menu, Program Files)
                let mut drv_nodes = Vec::new();
                for root in &drive_roots {
                    scan_common_drive_dir(root, 0, app, &others, &mut drv_nodes);
                }
                for node in drv_nodes {
                    push_with_store_penalty(&mut nodes, node);
                }

                // 4. PrefetchScanner
                for exe in &exe_names {
                    if let Some(pfs) = prefetch.by_exe_lc.get(exe) {
                        for pf in pfs {
                            let mut conf = ConfidenceScore::default();
                            conf.parts.push(rec_explicit_connection());
                            conf.parts.push(rec_product_perfect_match());
                            let sz = pf.metadata().map(|m| m.len().div_ceil(1024)).unwrap_or(1);
                            push_with_store_penalty(
                                &mut nodes,
                                JunkNode {
                                    id: format!("pf::{}::{}", app.id, norm_path_str(pf)),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "Windows Prefetch",
                                    scanner: "PrefetchScanner",
                                    kind: JunkKind::FileSystem {
                                        path: pf.clone(),
                                        is_dir: false,
                                        size_kb: sz,
                                    },
                                    confidence: conf,
                                    selected: false,
                                },
                            );
                        }
                    }
                }

                // 5. WerScanner
                for var in ["LOCALAPPDATA", "ProgramData"] {
                    if let Some(base) = std::env::var_os(var) {
                        for kind_dir in ["ReportArchive", "ReportQueue"] {
                            let wer_dir = PathBuf::from(&base)
                                .join(r"Microsoft\Windows\WER")
                                .join(kind_dir);
                            if let Ok(rd) = std::fs::read_dir(&wer_dir) {
                                for ent in rd.flatten() {
                                    let p = ent.path();
                                    let name = ent.file_name().to_string_lossy().to_string();
                                    let name_lc = name.to_ascii_lowercase();
                                    let matched = exe_names
                                        .iter()
                                        .any(|e| name_lc.contains(e.trim_end_matches(".exe")))
                                        || generate_confidence(app, &name, Some(&wer_dir), 1)
                                            .is_some();
                                    if matched && p.is_dir() {
                                        let mut conf = ConfidenceScore::default();
                                        conf.parts.push(rec_explicit_connection());
                                        let sz = fast_dir_size_kb(&p);
                                        push_with_store_penalty(
                                            &mut nodes,
                                            JunkNode {
                                                id: format!("wer::{}::{}", app.id, norm_path_str(&p)),
                                                app_id: app.id.clone(),
                                                app_name: app.display_name.clone(),
                                                category: "Error Reports (WER)",
                                                scanner: "WerScanner",
                                                kind: JunkKind::FileSystem {
                                                    path: p,
                                                    is_dir: true,
                                                    size_kb: sz,
                                                },
                                                confidence: conf,
                                                selected: false,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                // 6. SpecificUninstallerKindScanner (Steam manifests/workshop/downloading)
                if app.uninstaller_kind == UninstallerType::Steam {
                    if let (Some(loc), Some(rk)) = (
                        app.install_location.as_ref(),
                        app.registry_key_name.as_deref(),
                    ) {
                        if let Some(steam_id) = rk.strip_prefix("Steam App ") {
                            if let Some(steamapps) = loc.parent().and_then(|c| c.parent()) {
                                let acf = steamapps.join(format!("appmanifest_{steam_id}.acf"));
                                if acf.is_file() {
                                    let mut conf = ConfidenceScore::default();
                                    conf.parts.push(rec_explicit_connection());
                                    conf.parts.push(rec_product_perfect_match());
                                    push_with_store_penalty(
                                        &mut nodes,
                                        JunkNode {
                                            id: format!("steam_acf::{}::{}", app.id, steam_id),
                                            app_id: app.id.clone(),
                                            app_name: app.display_name.clone(),
                                            category: "Steam Manifest",
                                            scanner: "SpecificUninstallerKindScanner",
                                            kind: JunkKind::FileSystem {
                                                path: acf,
                                                is_dir: false,
                                                size_kb: 4,
                                            },
                                            confidence: conf,
                                            selected: false,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }

                // 7. ShortcutJunk
                for sc in &shortcuts {
                    if path_matches_app(&sc.target_lc, app, &exe_names) {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        conf.parts.push(rec_product_perfect_match());
                        let pub_lc = app.publisher_trimmed().to_ascii_lowercase();
                        if !pub_lc.is_empty() && sc.dir_name_lc.contains(&pub_lc) {
                            conf.parts.push(rec_company_match());
                        }
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("lnk::{}::{}", app.id, norm_path_str(&sc.lnk_path)),
                                app_id: app.id.clone(),
                                app_name: app.display_name.clone(),
                                category: "Shortcuts (.lnk)",
                                scanner: "ShortcutJunk",
                                kind: JunkKind::FileSystem {
                                    path: sc.lnk_path.clone(),
                                    is_dir: false,
                                    size_kb: 2,
                                },
                                confidence: conf,
                                selected: false,
                            },
                        );
                    }
                }

                // 8. StartupJunk
                for st in find_startups_for_app(app, startups) {
                    let mut conf = ConfidenceScore::default();
                    conf.parts.push(rec_explicit_connection());
                    conf.parts.push(rec_product_perfect_match());
                    push_with_store_penalty(
                        &mut nodes,
                        JunkNode {
                            id: format!("startup::{}::{}", app.id, st.id),
                            app_id: app.id.clone(),
                            app_name: app.display_name.clone(),
                            category: "Startup Entries",
                            scanner: "StartupJunk",
                            kind: JunkKind::Startup { entry: st.clone() },
                            confidence: conf,
                            selected: false,
                        },
                    );
                }

                // 9. AppCompatFlagScanner
                for (full_k, map) in &appcompat_maps {
                    for (val_lc, (orig_val, _)) in map {
                        if path_matches_app(val_lc, app, &exe_names) {
                            let mut conf = ConfidenceScore::default();
                            conf.parts.push(rec_explicit_connection());
                            conf.parts.push(rec_product_perfect_match());
                            push_with_store_penalty(
                                &mut nodes,
                                JunkNode {
                                    id: format!("compat::{}::{}::{}", app.id, full_k, val_lc),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "AppCompat Flags",
                                    scanner: "AppCompatFlagScanner",
                                    kind: JunkKind::RegistryValue {
                                        full_path: full_k.clone(),
                                        value_name: orig_val.clone(),
                                    },
                                    confidence: conf,
                                    selected: false,
                                },
                            );
                        }
                    }
                }

                // 10. AudioPolicyConfigScanner
                if let Some(inst) = app.install_location.as_ref() {
                    let inst_unrooted = norm_path_str(inst);
                    let tail = inst_unrooted.strip_prefix("c:").unwrap_or(&inst_unrooted);
                    if tail.len() > 5 {
                        for sub in &audio_subs {
                            let sk = format!(
                                r"SOFTWARE\Microsoft\Internet Explorer\LowRegistry\Audio\PolicyConfig\PropertyStore\{sub}"
                            );
                            if let Some(vals) = read_reg_values_map(RegHive::CurrentUser, &sk, RegView::Default) {
                                if let Some((_, def)) = vals.get("") {
                                    if def.as_str().is_some_and(|s| s.to_ascii_lowercase().contains(tail)) {
                                        let mut conf = ConfidenceScore::default();
                                        conf.parts.push(rec_explicit_connection());
                                        push_with_store_penalty(
                                            &mut nodes,
                                            JunkNode {
                                                id: format!("audio::{}::{}", app.id, sub),
                                                app_id: app.id.clone(),
                                                app_name: app.display_name.clone(),
                                                category: "Audio Policy Config",
                                                scanner: "AudioPolicyConfigScanner",
                                                kind: JunkKind::RegistryKey {
                                                    full_path: format!("HKEY_CURRENT_USER\\{sk}"),
                                                },
                                                confidence: conf,
                                                selected: false,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                // 11. ComScanner (targeted CLSID check via install_location match if small CLSID scan)
                // Also scanned via EventLog, FirewallRules, HeapLeak, InstallerFolders, RegisteredApps, SoftwareRegKey, Tracing, UninstallerKey, UserAssist:

                // 12 & 19. DebugTracingScanner & TracingScanner
                for sub in &tracing_subs {
                    let lc = sub.to_ascii_lowercase();
                    let exe_hit = exe_names
                        .iter()
                        .any(|e| lc.starts_with(e.trim_end_matches(".exe")));
                    if exe_hit {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        let is_ras = lc.contains("rasapi32") || lc.contains("rasmancs");
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("trace::{}::{}", app.id, lc),
                                app_id: app.id.clone(),
                                app_name: app.display_name.clone(),
                                category: "Windows Tracing",
                                scanner: if is_ras {
                                    "TracingScanner"
                                } else {
                                    "DebugTracingScanner"
                                },
                                kind: JunkKind::RegistryKey {
                                    full_path: format!(
                                        r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Tracing\{sub}"
                                    ),
                                },
                                confidence: conf,
                                selected: false,
                            },
                        );
                    }
                }

                // 13. EventLogScanner
                for sub in &eventlog_subs {
                    let sk = format!(r"SYSTEM\CurrentControlSet\Services\EventLog\Application\{sub}");
                    if let Some(vals) = read_reg_values_map(RegHive::LocalMachine, &sk, RegView::Key64) {
                        let hit = vals
                            .get("eventmessagefile")
                            .and_then(|(_, v)| v.as_str())
                            .is_some_and(|s| path_matches_app(&s.to_ascii_lowercase(), app, &exe_names));
                        if hit {
                            let mut conf = ConfidenceScore::default();
                            conf.parts.push(rec_explicit_connection());
                            push_with_store_penalty(
                                &mut nodes,
                                JunkNode {
                                    id: format!("evlog::{}::{}", app.id, sub),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "Event Log Sources",
                                    scanner: "EventLogScanner",
                                    kind: JunkKind::RegistryKey {
                                        full_path: format!("HKEY_LOCAL_MACHINE\\{sk}"),
                                    },
                                    confidence: conf,
                                    selected: false,
                                },
                            );
                        }
                    }
                }

                // 14. FirewallRuleScanner
                for (val_lc, (orig_val, val_data)) in &fw_vals {
                    if let Some(s) = val_data.as_str() {
                        if path_matches_app(&s.to_ascii_lowercase(), app, &exe_names) {
                            let mut conf = ConfidenceScore::default();
                            conf.parts.push(rec_explicit_connection());
                            conf.parts.push(rec_product_perfect_match());
                            push_with_store_penalty(
                                &mut nodes,
                                JunkNode {
                                    id: format!("fw::{}::{}", app.id, val_lc),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "Firewall Rules",
                                    scanner: "FirewallRuleScanner",
                                    kind: JunkKind::RegistryValue {
                                        full_path: r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules".to_string(),
                                        value_name: orig_val.clone(),
                                    },
                                    confidence: conf,
                                    selected: false,
                                },
                            );
                        }
                    }
                }

                // 15. HeapLeakDetectionScanner
                for sub in &radar_subs {
                    if exe_names.contains(&sub.to_ascii_lowercase()) {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        conf.parts.push(rec_product_perfect_match());
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("radar::{}::{}", app.id, sub),
                                app_id: app.id.clone(),
                                app_name: app.display_name.clone(),
                                category: "Heap Leak Detection",
                                scanner: "HeapLeakDetectionScanner",
                                kind: JunkKind::RegistryKey {
                                    full_path: format!(
                                        r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\RADAR\HeapLeakDetection\DiagnosedApplications\{sub}"
                                    ),
                                },
                                confidence: conf,
                                selected: false,
                            },
                        );
                    }
                }

                // 16. InstallerFoldersScanner
                if let Some(inst) = app.install_location.as_ref() {
                    let inst_lc = norm_path_str(inst);
                    if inst_lc.len() > 3 {
                        for (val_lc, (orig_val, _)) in &installer_folders {
                            let clean_v = val_lc.trim_end_matches('\\');
                            if clean_v == inst_lc || clean_v.starts_with(&format!("{inst_lc}\\")) {
                                let mut conf = ConfidenceScore::default();
                                conf.parts.push(rec_explicit_connection());
                                push_with_store_penalty(
                                    &mut nodes,
                                    JunkNode {
                                        id: format!("instf::{}::{}", app.id, clean_v),
                                        app_id: app.id.clone(),
                                        app_name: app.display_name.clone(),
                                        category: "MSI Installer Folders",
                                        scanner: "InstallerFoldersScanner",
                                        kind: JunkKind::RegistryValue {
                                            full_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders".to_string(),
                                            value_name: orig_val.clone(),
                                        },
                                        confidence: conf,
                                        selected: false,
                                    },
                                );
                            }
                        }
                    }
                }

                // 17. RegisteredApplicationsFinder
                for (hive, map) in &reg_apps_maps {
                    for (_, (orig_name, val_data)) in map {
                        let cap_path = val_data.as_str().unwrap_or("");
                        if generate_confidence(app, orig_name, None, 0).is_some()
                            || cap_path
                                .to_ascii_lowercase()
                                .contains(&app.display_name_trimmed().to_ascii_lowercase())
                        {
                            let mut conf = generate_confidence(app, orig_name, None, 0)
                                .unwrap_or_default();
                            if conf.parts.is_empty() {
                                conf.parts.push(rec_explicit_connection());
                            }
                            push_with_store_penalty(
                                &mut nodes,
                                JunkNode {
                                    id: format!("regapp::{}::{}::{}", app.id, hive.prefix(), orig_name),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "Registered Applications",
                                    scanner: "RegisteredApplicationsFinder",
                                    kind: JunkKind::RegistryValue {
                                        full_path: format!(
                                            r"{}\SOFTWARE\RegisteredApplications",
                                            hive.prefix()
                                        ),
                                        value_name: orig_name.clone(),
                                    },
                                    confidence: conf,
                                    selected: false,
                                },
                            );
                            if !cap_path.is_empty() {
                                let full_cap = format!("{}\\{}", hive.prefix(), cap_path);
                                if let Some((ch, cs)) = parse_reg_path(&full_cap) {
                                    if reg_key_exists(ch, &cs, RegView::Key64) {
                                        let mut c2 = ConfidenceScore::default();
                                        c2.parts.push(rec_explicit_connection());
                                        push_with_store_penalty(
                                            &mut nodes,
                                            JunkNode {
                                                id: format!("regcap::{}::{}", app.id, full_cap),
                                                app_id: app.id.clone(),
                                                app_name: app.display_name.clone(),
                                                category: "Registered Capabilities",
                                                scanner: "RegisteredApplicationsFinder",
                                                kind: JunkKind::RegistryKey { full_path: full_cap },
                                                confidence: c2,
                                                selected: false,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                // 18. SoftwareRegKeyScanner (HKCU/HKLM SOFTWARE + Wow6432Node + VirtualStore)
                scan_software_reg_keys(app, &mut |node| push_with_store_penalty(&mut nodes, node));

                // 20. UninstallerKeySearcher
                if let Some(rp) = app.registry_path.as_deref() {
                    if let Some((hive, sub)) = parse_reg_path(rp) {
                        if reg_key_exists(hive, &sub, RegView::Key64)
                            || reg_key_exists(hive, &sub, RegView::Key32)
                        {
                            let mut conf = ConfidenceScore::default();
                            conf.parts.push(rec_uninstaller_reg_key());
                            push_with_store_penalty(
                                &mut nodes,
                                JunkNode {
                                    id: format!("uninkey::{}::{}", app.id, rp),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "Uninstall Registry Key",
                                    scanner: "UninstallerKeySearcher",
                                    kind: JunkKind::RegistryKey {
                                        full_path: rp.to_string(),
                                    },
                                    confidence: conf,
                                    selected: false,
                                },
                            );
                        }
                    }
                }

                // 21. UserAssistScanner (ROT13 count keys)
                for (full_k, orig_val, decoded) in &userassist_entries {
                    if path_matches_app(decoded, app, &exe_names) {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        conf.parts.push(rec_product_perfect_match());
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("ua::{}::{}::{}", app.id, full_k, orig_val),
                                app_id: app.id.clone(),
                                app_name: app.display_name.clone(),
                                category: "UserAssist History",
                                scanner: "UserAssistScanner",
                                kind: JunkKind::RegistryValue {
                                    full_path: full_k.clone(),
                                    value_name: orig_val.clone(),
                                },
                                confidence: conf,
                                selected: false,
                            },
                        );
                    }
                }

                // 11 (COM CLSID InprocServer32/LocalServer32 pointing inside InstallLocation)
                if let Some(loc) = app.install_location.as_ref() {
                    let loc_lc = norm_path_str(loc);
                    if loc_lc.len() > 6 && app.uninstaller_kind != UninstallerType::StoreApp {
                        scan_com_for_install_loc(app, &loc_lc, &mut |node| {
                            push_with_store_penalty(&mut nodes, node);
                        });
                    }
                }

                let done = done_counter.fetch_add(1, Ordering::Relaxed) + 1;
                on_progress(JunkScanProgress {
                    completed: done,
                    total,
                    current_item: app.display_name.clone(),
                    sub_percent: 100,
                });

                nodes
            })
            .collect();

        clean_up_results(raw_nodes)
    }

    /// 22. ProgramFilesOrphans (`ProgramFilesOrphans.cs` parity):
    /// Scans all `Program Files` and user `Programs` folders for unregistered/orphan directories
    /// not owned by any discovered app, scoring each by executables, empty state, and name overlap.
    pub fn scan_program_files_orphans(all_apps: &[AppEntry]) -> Vec<JunkNode> {
        let pf_dirs = program_files_dirs(true);
        let other_locs: Vec<String> = all_apps
            .iter()
            .flat_map(|a| {
                a.install_location
                    .iter()
                    .chain(a.uninstaller_location.iter())
                    .map(|p| norm_path_str(p))
            })
            .filter(|s| s.len() > 3)
            .collect();
        let other_pubs: Vec<String> = all_apps
            .iter()
            .map(|a| a.publisher_trimmed().to_ascii_lowercase())
            .filter(|s| s.len() > 3)
            .collect();
        let other_names: Vec<String> = all_apps
            .iter()
            .map(|a| a.display_name_trimmed().to_ascii_lowercase())
            .filter(|s| s.len() > 3)
            .collect();

        let raw: Vec<JunkNode> = pf_dirs
            .par_iter()
            .flat_map(|pf| {
                let mut out = Vec::new();
                scan_orphan_dir(
                    pf,
                    0,
                    &other_locs,
                    &other_pubs,
                    &other_names,
                    &mut out,
                );
                out
            })
            .collect();

        clean_up_results(raw)
    }
}

fn clean_up_results(raw: Vec<JunkNode>) -> Vec<JunkNode> {
    let self_dir = self_exe_dir_lc();
    let mut by_key: HashMap<String, JunkNode> = HashMap::with_capacity(raw.len());
    for node in raw {
        if let JunkKind::FileSystem { path, .. } = &node.kind {
            if is_known_user_folder(path) || is_system_directory(path) {
                continue;
            }
            if let Some(sd) = self_dir.as_ref() {
                if norm_path_str(path).starts_with(sd) {
                    continue;
                }
            }
        }
        let dedup_key = format!(
            "{}::{}",
            node.app_id,
            node.kind.display_target().to_ascii_lowercase()
        );
        if let Some(existing) = by_key.get_mut(&dedup_key) {
            existing.confidence.extend(&node.confidence);
            existing.selected = existing.level() >= crate::model::ConfidenceLevel::Good;
        } else {
            by_key.insert(dedup_key, node);
        }
    }
    let mut list: Vec<JunkNode> = by_key.into_values().collect();
    list.sort_by(|a, b| {
        b.raw_score()
            .cmp(&a.raw_score())
            .then_with(|| a.kind.display_target().cmp(&b.kind.display_target()))
    });
    list
}

fn scan_common_drive_dir(
    dir: &Path,
    level: i32,
    app: &AppEntry,
    others: &[String],
    out: &mut Vec<JunkNode>,
) {
    if level > 2 || is_system_directory(dir) {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_dir() || is_system_directory(&p) || is_known_user_folder(&p) {
            continue;
        }
        let name = ent.file_name().to_string_lossy().to_string();
        let mut matched_node: Option<JunkNode> = None;
        if let Some(mut conf) = generate_confidence(app, &name, Some(dir), level) {
            if is_questionable_dir_name(&name) {
                conf.parts.push(rec_questionable_dir_name());
            }
            if dir_is_still_used(&p, others) {
                conf.parts.push(rec_dir_still_used());
            }
            let sz = fast_dir_size_kb(&p);
            matched_node = Some(JunkNode {
                id: format!("drv::{}::{}", app.id, norm_path_str(&p)),
                app_id: app.id.clone(),
                app_name: app.display_name.clone(),
                category: "Application Data & Files",
                scanner: "CommonDriveJunkScanner",
                kind: JunkKind::FileSystem {
                    path: p.clone(),
                    is_dir: true,
                    size_kb: sz,
                },
                confidence: conf,
                selected: false,
            });
        }

        if level < 2 {
            let before = out.len();
            scan_common_drive_dir(&p, level + 1, app, others, out);
            let sub_hits = out.len() - before;
            if let Some(mut parent_node) = matched_node {
                let has_files = std::fs::read_dir(&p)
                    .ok()
                    .is_some_and(|r| r.flatten().any(|x| x.path().is_file()));
                if !has_files && sub_hits > 0 {
                    parent_node.confidence.parts.push(rec_all_subdirs_matched());
                }
                out.push(parent_node);
            }
        } else if let Some(node) = matched_node {
            out.push(node);
        }
    }
}

fn scan_software_reg_keys(app: &AppEntry, emit: &mut impl FnMut(JunkNode)) {
    const BLACKLIST: &[&str] = &[
        "microsoft",
        "wow6432node",
        "windows",
        "classes",
        "clients",
        "registeredapplications",
    ];
    let roots = [
        (RegHive::CurrentUser, r"SOFTWARE", RegView::Default),
        (RegHive::LocalMachine, r"SOFTWARE", RegView::Key64),
        (RegHive::LocalMachine, r"SOFTWARE\Wow6432Node", RegView::Key32),
        (
            RegHive::CurrentUser,
            r"SOFTWARE\Classes\VirtualStore\MACHINE\SOFTWARE",
            RegView::Default,
        ),
    ];

    for (hive, root_sub, view) in roots {
        for level0 in enum_reg_subkeys(hive, root_sub, view) {
            if BLACKLIST.contains(&level0.to_ascii_lowercase().as_str()) {
                continue;
            }
            let sub0 = format!("{root_sub}\\{level0}");
            let full0 = format!("{}\\{sub0}", hive.prefix());
            if let Some(conf) = generate_confidence(app, &level0, None, 0) {
                emit(JunkNode {
                    id: format!("sw0::{}::{}", app.id, full0),
                    app_id: app.id.clone(),
                    app_name: app.display_name.clone(),
                    category: "Software Registry Keys",
                    scanner: "SoftwareRegKeyScanner",
                    kind: JunkKind::RegistryKey { full_path: full0 },
                    confidence: conf,
                    selected: false,
                });
            }

            // Check publisher -> product key at level 1 when level0 matches publisher closely
            let pub_lc = app.publisher_trimmed().to_ascii_lowercase();
            let l0_lc = level0.to_ascii_lowercase();
            let pub_matches = !pub_lc.is_empty() && (pub_lc.contains(&l0_lc) || l0_lc.contains(&pub_lc));
            if pub_matches {
                for level1 in enum_reg_subkeys(hive, &sub0, view) {
                    if let Some(mut conf1) = generate_confidence(app, &level1, Some(Path::new(&level0)), 1) {
                        conf1.parts.push(rec_company_match());
                        let full1 = format!("{}\\{sub0}\\{level1}", hive.prefix());
                        emit(JunkNode {
                            id: format!("sw1::{}::{}", app.id, full1),
                            app_id: app.id.clone(),
                            app_name: app.display_name.clone(),
                            category: "Software Registry Keys",
                            scanner: "SoftwareRegKeyScanner",
                            kind: JunkKind::RegistryKey { full_path: full1 },
                            confidence: conf1,
                            selected: false,
                        });
                    }
                }
            }
        }
    }
}

fn scan_com_for_install_loc(app: &AppEntry, loc_lc: &str, emit: &mut impl FnMut(JunkNode)) {
    let clsid_roots = [
        (RegHive::LocalMachine, r"SOFTWARE\Classes\CLSID", RegView::Key64),
        (RegHive::CurrentUser, r"SOFTWARE\Classes\CLSID", RegView::Default),
    ];
    for (hive, base, view) in clsid_roots {
        for guid in enum_reg_subkeys(hive, base, view) {
            if !guid.starts_with('{') {
                continue;
            }
            for srv in ["InprocServer32", "LocalServer32"] {
                let srv_sub = format!("{base}\\{guid}\\{srv}");
                if let Some(vals) = read_reg_values_map(hive, &srv_sub, view) {
                    if let Some((_, def)) = vals.get("") {
                        if let Some(p) = def.as_str() {
                            if p.to_ascii_lowercase().contains(loc_lc) {
                                let full = format!("{}\\{base}\\{guid}", hive.prefix());
                                let mut conf = ConfidenceScore::default();
                                conf.parts.push(rec_explicit_connection());
                                conf.parts.push(rec_product_perfect_match());
                                emit(JunkNode {
                                    id: format!("com::{}::{}", app.id, full),
                                    app_id: app.id.clone(),
                                    app_name: app.display_name.clone(),
                                    category: "COM Objects (CLSID)",
                                    scanner: "ComScanner",
                                    kind: JunkKind::RegistryKey { full_path: full },
                                    confidence: conf,
                                    selected: false,
                                });
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn scan_orphan_dir(
    parent: &Path,
    level: i32,
    other_locs: &[String],
    other_pubs: &[String],
    other_names: &[String],
    out: &mut Vec<JunkNode>,
) {
    if is_system_directory(parent) || !parent.is_dir() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(parent) else {
        return;
    };
    for ent in rd.flatten() {
        let sub = ent.path();
        if !sub.is_dir() || is_system_directory(&sub) || is_known_user_folder(&sub) {
            continue;
        }
        let sub_lc = norm_path_str(&sub);
        if other_locs
            .iter()
            .any(|ol| sub_lc == *ol || sub_lc.starts_with(&format!("{ol}\\")) || ol.starts_with(&format!("{sub_lc}\\")))
        {
            continue;
        }

        let dir_name = ent.file_name().to_string_lossy().to_string();
        let dir_lc = dir_name.to_ascii_lowercase();
        let questionable = is_questionable_dir_name(&dir_name);
        let name_used = other_names
            .iter()
            .any(|n| dir_lc.contains(n) || n.contains(&dir_lc));
        let pub_used = other_pubs.iter().any(|p| dir_lc.contains(p));

        let (file_count, has_exe, has_immediate_files, has_subdirs, size_kb) =
            summarize_folder_fast(&sub);

        let mut conf = ConfidenceScore::default();
        if file_count == 0 {
            conf.parts.push(rec_empty_folder());
        } else if has_exe {
            conf.parts.push(rec_executables_present());
        } else {
            conf.parts.push(rec_files_present());
        }

        if !has_immediate_files && file_count > 0 && level < 1 && !questionable && !name_used {
            scan_orphan_dir(&sub, level + 1, other_locs, other_pubs, other_names, out);
        }

        if pub_used {
            conf.parts.push(rec_publisher_still_used());
        }
        if name_used {
            conf.parts.push(rec_name_still_used());
        }
        if questionable {
            conf.parts.push(rec_questionable_dir_name());
        }
        if file_count > 100 {
            conf.parts.push(rec_many_files_present());
        }
        if level > 0 {
            conf.add(level * -2, format!("Subdirectory level {level}"));
        }
        if !has_subdirs {
            conf.parts.push(rec_no_subdirs());
        }

        let level_score = conf.level();
        out.push(JunkNode {
            id: format!("orphan::{sub_lc}"),
            app_id: "orphan".to_string(),
            app_name: dir_name,
            category: "Program Files Leftover",
            scanner: "ProgramFilesOrphans",
            kind: JunkKind::FileSystem {
                path: sub,
                is_dir: true,
                size_kb,
            },
            confidence: conf,
            selected: level_score >= crate::model::ConfidenceLevel::Good,
        });
    }
}

fn summarize_folder_fast(root: &Path) -> (usize, bool, bool, bool, u64) {
    let mut file_count = 0usize;
    let mut has_exe = false;
    let mut has_immediate_files = false;
    let mut has_subdirs = false;
    let mut total_bytes = 0u64;

    if let Ok(rd) = std::fs::read_dir(root) {
        let mut stack = Vec::new();
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_file() {
                has_immediate_files = true;
                file_count += 1;
                if let Ok(m) = ent.metadata() {
                    total_bytes += m.len();
                }
                if p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("msi"))
                {
                    has_exe = true;
                }
            } else if p.is_dir() {
                has_subdirs = true;
                stack.push(p);
            }
        }
        let mut guard = 0usize;
        while let Some(d) = stack.pop() {
            if guard > 5000 {
                break;
            }
            guard += 1;
            if let Ok(sub_rd) = std::fs::read_dir(d) {
                for ent in sub_rd.flatten() {
                    let p = ent.path();
                    if p.is_file() {
                        file_count += 1;
                        if let Ok(m) = ent.metadata() {
                            total_bytes += m.len();
                        }
                        if p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("msi"))
                        {
                            has_exe = true;
                        }
                    } else if p.is_dir() {
                        stack.push(p);
                    }
                }
            }
        }
    }

    (
        file_count,
        has_exe,
        has_immediate_files,
        has_subdirs,
        total_bytes.div_ceil(1024),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CertificateStatus, DiscoverySource, MachineType};

    #[test]
    fn test_generic_uninstaller_exe_never_cross_matches_shortcuts() {
        let app = AppEntry {
            id: "ab_dl".to_string(),
            raw_display_name: Some("AB Download Manager".to_string()),
            display_name: "AB Download Manager".to_string(),
            publisher: "abdownloadmanager.com".to_string(),
            display_version: "1.9.2".to_string(),
            install_date: None,
            estimated_size_kb: 150_000,
            install_location: Some(PathBuf::from(r"C:\Users\hecto\AppData\Local\ABDownloadManager")),
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: Some(PathBuf::from(
                r"C:\Users\hecto\AppData\Local\ABDownloadManager\uninstall.exe",
            )),
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: None,
            registry_path: None,
            bundle_provider_key: None,
            rating_id: None,
            uninstaller_kind: UninstallerType::Nsis,
            discovery_source: DiscoverySource::Registry,
            is_64_bit: MachineType::X64,
            certificate: CertificateStatus::NotFound,
            certificate_info: None,
            system_component: false,
            is_protected: false,
            is_registered: true,
            is_orphaned: false,
            is_update: false,
            is_script_tweak: false,
            is_valid: true,
            is_web_browser: false,
            has_startups: false,
            sorted_executables: vec![PathBuf::from(
                r"C:\Users\hecto\AppData\Local\ABDownloadManager\ABDownloadManager.exe",
            )],
            additional_junk_paths: Vec::new(),
            icon_bytes: None,
        };

        let exes = collect_app_exe_names(&app);
        assert!(!exes.contains("uninstall.exe"));
        assert!(exes.contains("abdownloadmanager.exe"));

        // Must NOT match other apps' uninstallers
        assert!(!path_matches_app(
            r"c:\program files\stremio\uninstall.exe",
            &app,
            &exes
        ));
        assert!(!path_matches_app(
            r"c:\users\hecto\appdata\local\abdownloadmanager2\foo.exe",
            &app,
            &exes
        ));
        // MUST match its own files
        assert!(path_matches_app(
            r"c:\users\hecto\appdata\local\abdownloadmanager\abdownloadmanager.exe",
            &app,
            &exes
        ));
    }
}
