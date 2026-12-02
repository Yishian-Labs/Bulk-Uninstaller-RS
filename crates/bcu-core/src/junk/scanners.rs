//! All 22 BCUninstaller Junk Scanners + `ProgramFilesOrphans` + `JunkManager` deduplication.

use crate::junk::confidence::{
    generate_confidence, is_known_user_folder, is_questionable_dir_name, rec_all_subdirs_matched,
    rec_company_match, rec_dir_still_used, rec_empty_folder, rec_executables_present,
    rec_explicit_connection, rec_files_present, rec_is_store_app, rec_many_files_present,
    rec_name_still_used, rec_no_subdirs, rec_product_perfect_match, rec_publisher_still_used,
    rec_questionable_dir_name, rec_similar_named_app, rec_uninstaller_reg_key, ConfidenceScore,
};
use crate::junk::containers::{JunkKind, JunkNode};
use crate::metadata::sift4_distance;
use crate::model::{AppEntry, UninstallerType};
use crate::startup::{find_startups_for_app, StartupEntryItem};
use crate::uninstaller::resolve_lnk_target;
use crate::win32::{
    enum_reg_subkeys, fast_dir_size_kb, is_system_directory, parse_reg_path, program_files_dirs,
    read_reg_matching_strings, read_reg_named_string, read_reg_values_map, reg_key_exists,
    shortcut_shell_dirs, RegHive, RegView,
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
    let mut push_exe_path = |p: &Path| {
        if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
            let nl = n.to_ascii_lowercase();
            if nl.len() > 4 && !is_generic_exe_name(&nl) {
                out.insert(nl);
            }
        }
    };
    for p in &app.sorted_executables {
        push_exe_path(p);
    }
    if let Some(u) = app.uninstaller_full_filename.as_ref() {
        push_exe_path(u);
    }
    // Cached entries trim `sorted_executables` to 4 items; recover sibling executables from install dir.
    if let Some(loc) = app.install_location.as_ref() {
        if !is_system_directory(loc) && !is_known_user_folder(loc) {
            if let Ok(rd) = std::fs::read_dir(loc) {
                for ent in rd.flatten().take(128) {
                    if ent.file_type().is_ok_and(|t| t.is_file()) {
                        let p = ent.path();
                        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                            push_exe_path(&p);
                        }
                    }
                }
            }
        }
    }
    out
}

fn contains_path_with_boundary(haystack_lc: &str, needle_lc: &str) -> bool {
    if needle_lc.is_empty() {
        return false;
    }
    let bytes = haystack_lc.as_bytes();
    let starts_sep = needle_lc.starts_with(['\\', '/']);
    let ends_sep = needle_lc.ends_with(['\\', '/']);
    let mut start = 0usize;
    while let Some(pos) = haystack_lc[start..].find(needle_lc) {
        let abs = start + pos;
        let end = abs + needle_lc.len();
        let left_ok = abs == 0
            || starts_sep
            || matches!(
                bytes[abs - 1],
                b'\\' | b'/' | b'"' | b'\'' | b'|' | b',' | b' ' | b'\t' | b'=' | b':'
            );
        let right_ok = end == bytes.len()
            || ends_sep
            || matches!(
                bytes[end],
                b'\\' | b'/' | b'"' | b'\'' | b'|' | b',' | b' ' | b'\t' | b'\0'
            );
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn expand_env_vars_simple(input: &str) -> String {
    let mut s = input.to_string();
    for var in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "CommonProgramFiles",
        "CommonProgramFiles(x86)",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramData",
        "USERPROFILE",
        "SystemRoot",
        "WINDIR",
    ] {
        let pat = format!("%{var}%");
        if s.to_ascii_lowercase().contains(&pat.to_ascii_lowercase()) {
            if let Ok(val) = std::env::var(var) {
                let re_lc = pat.to_ascii_lowercase();
                let mut rebuilt = String::with_capacity(s.len());
                let mut i = 0;
                let s_lc = s.to_ascii_lowercase();
                while let Some(pos) = s_lc[i..].find(&re_lc) {
                    rebuilt.push_str(&s[i..i + pos]);
                    rebuilt.push_str(&val);
                    i += pos + re_lc.len();
                }
                rebuilt.push_str(&s[i..]);
                s = rebuilt;
            }
        }
    }
    s
}

fn extract_clean_reg_path_lc(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.len() < 4 || !trimmed.contains('\\') {
        return None;
    }
    let expanded = expand_env_vars_simple(trimmed);
    let mut clean = expanded.trim().trim_matches('"').to_string();
    if let Some((before_comma, _)) = clean.rsplit_once(',') {
        let bc = before_comma.trim().trim_matches('"');
        if bc.contains('\\') {
            clean = bc.to_string();
        }
    }
    for ext in [".exe", ".dll", ".ocx", ".tlb", ".cpl", ".scr"] {
        let lc = clean.to_ascii_lowercase();
        if let Some(pos) = lc.find(ext) {
            let after = pos + ext.len();
            if after == lc.len() || matches!(lc.as_bytes()[after], b' ' | b'"' | b',' | b'/') {
                clean.truncate(after);
                break;
            }
        }
    }
    let clean_lc = clean.trim_end_matches(['\\', '/']).to_ascii_lowercase();
    if clean_lc.len() < 4 {
        None
    } else {
        Some(clean_lc)
    }
}

fn path_matches_app(cand_path_lc: &str, app: &AppEntry, exe_names: &HashSet<String>) -> bool {
    if let Some(loc) = app.install_location.as_ref() {
        if !is_system_directory(loc) && !is_known_user_folder(loc) {
            let loc_lc = norm_path_str(loc);
            if loc_lc.len() > 5 {
                let tail = loc_lc.trim_start_matches("c:");
                if cand_path_lc == loc_lc
                    || cand_path_lc.starts_with(&format!("{loc_lc}\\"))
                    || (tail.len() > 5 && contains_path_with_boundary(cand_path_lc, tail))
                {
                    return true;
                }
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
    for dir in shortcut_shell_dirs() {
        // CSIDL_PROGRAMS / CSIDL_COMMON_PROGRAMS cover Start Menu\Programs in localized shells.
        let lc = norm_path_str(&dir);
        if lc.contains("start menu\\programs") || lc.contains("menú inicio\\programas") {
            push(dir);
        }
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
    let mut dirs = shortcut_shell_dirs();
    for var in ["APPDATA", "ProgramData", "USERPROFILE", "PUBLIC"] {
        if let Some(base) = std::env::var_os(var) {
            let b = PathBuf::from(base);
            dirs.push(b.join(r"Microsoft\Windows\Start Menu\Programs"));
            dirs.push(b.join("Desktop"));
            dirs.push(b.join(r"Microsoft\Internet Explorer\Quick Launch"));
        }
    }
    let mut out = Vec::new();
    let mut visited_dirs = HashSet::new();
    let mut stack = dirs;
    let mut guard = 0usize;
    while let Some(d) = stack.pop() {
        if guard > 600 || !visited_dirs.insert(norm_path_str(&d)) || !d.is_dir() {
            continue;
        }
        guard += 1;
        if let Ok(rd) = std::fs::read_dir(&d) {
            for ent in rd.flatten() {
                let Ok(ft) = ent.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                let p = ent.path();
                if ft.is_dir() {
                    stack.push(p);
                } else if ft.is_file()
                    && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                {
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
        let first_name = targets[0].display_name.clone();
        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: first_name.clone(),
            sub_percent: 5,
        });

        // Shared system-wide indexes built once (matching BCU `IJunkCreator.Setup`).
        let drive_roots = common_drive_roots();
        let drive_index = DriveDirIndex::build(&drive_roots);
        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: first_name.clone(),
            sub_percent: 18,
        });

        let prefetch = PrefetchIndex::build();
        let shortcuts = collect_all_shortcuts();
        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: first_name.clone(),
            sub_percent: 30,
        });

        let software_index = SoftwareRegIndex::build();
        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: first_name.clone(),
            sub_percent: 45,
        });

        let need_com_scan = targets.iter().any(|app| {
            app.uninstaller_kind != UninstallerType::StoreApp
                && app
                    .install_location
                    .as_ref()
                    .is_some_and(|loc| norm_path_str(loc).len() > 6)
        });
        let com_index = if need_com_scan {
            ComIndex::build()
        } else {
            ComIndex::default()
        };
        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: first_name.clone(),
            sub_percent: 58,
        });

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

        let audio_entries: Vec<(String, String)> = enum_reg_subkeys(
            RegHive::CurrentUser,
            r"SOFTWARE\Microsoft\Internet Explorer\LowRegistry\Audio\PolicyConfig\PropertyStore",
            RegView::Default,
        )
        .into_iter()
        .filter_map(|sub| {
            let sk = format!(
                r"SOFTWARE\Microsoft\Internet Explorer\LowRegistry\Audio\PolicyConfig\PropertyStore\{sub}"
            );
            read_reg_named_string(RegHive::CurrentUser, &sk, RegView::Default, "")
                .map(|def| (sub, def.to_ascii_lowercase()))
        })
        .collect();

        let eventlog_entries: Vec<(String, String)> = enum_reg_subkeys(
            RegHive::LocalMachine,
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application",
            RegView::Key64,
        )
        .into_iter()
        .filter_map(|sub| {
            let sk = format!(r"SYSTEM\CurrentControlSet\Services\EventLog\Application\{sub}");
            read_reg_named_string(RegHive::LocalMachine, &sk, RegView::Key64, "EventMessageFile")
                .map(|msg| (sk, msg.to_ascii_lowercase()))
        })
        .collect();

        on_progress(JunkScanProgress {
            completed: 0,
            total,
            current_item: first_name,
            sub_percent: 65,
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

                // 3. CommonDriveJunkScanner (pre-indexed AppData, LocalLow, ProgramData, VirtualStore, Start Menu, Program Files)
                let drv_nodes = drive_index.match_app(app, all_apps, &others);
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

                // 10. AudioPolicyConfigScanner (pre-cached)
                if let Some(inst) = app.install_location.as_ref() {
                    if !is_system_directory(inst) && !is_known_user_folder(inst) {
                        let inst_unrooted = norm_path_str(inst);
                        let tail = inst_unrooted.strip_prefix("c:").unwrap_or(&inst_unrooted);
                        if tail.len() > 5 {
                            for (sub, def_lc) in &audio_entries {
                                if contains_path_with_boundary(def_lc, tail) {
                                    let sk = format!(
                                        r"SOFTWARE\Microsoft\Internet Explorer\LowRegistry\Audio\PolicyConfig\PropertyStore\{sub}"
                                    );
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

                // 13. EventLogScanner (pre-cached)
                for (sk, msg_lc) in &eventlog_entries {
                    if path_matches_app(msg_lc, app, &exe_names) {
                        let mut conf = ConfidenceScore::default();
                        conf.parts.push(rec_explicit_connection());
                        push_with_store_penalty(
                            &mut nodes,
                            JunkNode {
                                id: format!("evlog::{}::{}", app.id, sk),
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
                        let name_conf = generate_confidence(app, orig_name, None, 0);
                        let cap_seg_hit = name_conf.is_none()
                            && cap_path.split('\\').any(|seg| {
                                !matches!(
                                    seg.to_ascii_lowercase().as_str(),
                                    "software" | "clients" | "capabilities" | "wow6432node" | ""
                                ) && generate_confidence(app, seg, None, 0).is_some()
                            });
                        if name_conf.is_some() || cap_seg_hit {
                            let mut conf = name_conf.unwrap_or_default();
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

                // 18. SoftwareRegKeyScanner (pre-indexed HKCU/HKLM SOFTWARE + Wow6432Node + VirtualStore)
                for node in software_index.match_app(app, all_apps, &exe_names) {
                    push_with_store_penalty(&mut nodes, node);
                }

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

                // 11. ComScanner (pre-indexed CLSID + TypeLib entries pointing inside InstallLocation)
                if let Some(loc) = app.install_location.as_ref() {
                    if !is_system_directory(loc) && !is_known_user_folder(loc) {
                        let loc_lc = norm_path_str(loc);
                        if loc_lc.len() > 6 && app.uninstaller_kind != UninstallerType::StoreApp {
                            for node in com_index.match_app(app, &loc_lc) {
                                push_with_store_penalty(&mut nodes, node);
                            }
                        }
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

#[derive(Clone)]
struct IndexedDriveDir {
    path: PathBuf,
    name: String,
    parent_path: PathBuf,
    level: i32,
    parent_idx: Option<usize>,
}

struct DriveDirIndex {
    dirs: Vec<IndexedDriveDir>,
}

impl DriveDirIndex {
    fn build(roots: &[PathBuf]) -> Self {
        let root_set: HashSet<String> = roots.iter().map(|p| norm_path_str(p)).collect();
        let mut dirs = Vec::with_capacity(2048);
        for root in roots {
            if is_system_directory(root) || !root.is_dir() {
                continue;
            }
            Self::walk_dir(root, 0, None, &root_set, &mut dirs);
        }
        Self { dirs }
    }

    fn walk_dir(
        dir: &Path,
        level: i32,
        parent_idx: Option<usize>,
        root_set: &HashSet<String>,
        out: &mut Vec<IndexedDriveDir>,
    ) {
        if level > 2 || is_system_directory(dir) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for ent in rd.flatten() {
            let Ok(ft) = ent.file_type() else {
                continue;
            };
            if !ft.is_dir() || ft.is_symlink() {
                continue;
            }
            let p = ent.path();
            if is_system_directory(&p) || is_known_user_folder(&p) {
                continue;
            }
            if level > 0 && root_set.contains(&norm_path_str(&p)) {
                continue;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            let idx = out.len();
            out.push(IndexedDriveDir {
                path: p.clone(),
                name,
                parent_path: dir.to_path_buf(),
                level,
                parent_idx,
            });
            if level < 2 {
                Self::walk_dir(&p, level + 1, Some(idx), root_set, out);
            }
        }
    }

    fn match_app(&self, app: &AppEntry, all_apps: &[AppEntry], others: &[String]) -> Vec<JunkNode> {
        let mut matched: Vec<(usize, ConfidenceScore)> = Vec::new();
        let mut sub_hit_parents: HashMap<usize, usize> = HashMap::new();

        for (idx, entry) in self.dirs.iter().enumerate() {
            if let Some(mut conf) = generate_confidence(app, &entry.name, Some(&entry.parent_path), entry.level) {
                if is_questionable_dir_name(&entry.name) {
                    conf.parts.push(rec_questionable_dir_name());
                }
                if dir_is_still_used(&entry.path, others) {
                    conf.parts.push(rec_dir_still_used());
                }
                if let Some(pidx) = entry.parent_idx {
                    *sub_hit_parents.entry(pidx).or_insert(0) += 1;
                }
                matched.push((idx, conf));
            }
        }

        if matched.is_empty() {
            return Vec::new();
        }

        let mut names_and_scores: Vec<(String, ConfidenceScore)> = Vec::with_capacity(matched.len());
        let mut nodes = Vec::with_capacity(matched.len());
        for (idx, mut conf) in matched {
            let entry = &self.dirs[idx];
            if entry.level < 2 && sub_hit_parents.get(&idx).copied().unwrap_or(0) > 0 {
                let has_files = std::fs::read_dir(&entry.path)
                    .ok()
                    .is_some_and(|r| r.flatten().any(|x| x.file_type().is_ok_and(|t| t.is_file())));
                if !has_files {
                    conf.parts.push(rec_all_subdirs_matched());
                }
            }
            names_and_scores.push((entry.name.to_ascii_lowercase(), conf.clone()));
            let sz = fast_dir_size_kb(&entry.path);
            nodes.push(JunkNode {
                id: format!("drv::{}::{}", app.id, norm_path_str(&entry.path)),
                app_id: app.id.clone(),
                app_name: app.display_name.clone(),
                category: "Application Data & Files",
                scanner: "CommonDriveJunkScanner",
                kind: JunkKind::FileSystem {
                    path: entry.path.clone(),
                    is_dir: true,
                    size_kb: sz,
                },
                confidence: conf,
                selected: false,
            });
        }

        apply_similar_name_penalties(app, all_apps, &mut nodes, |i| &names_and_scores[i].0);
        nodes
    }
}

fn apply_similar_name_penalties<'a, F>(
    this_app: &AppEntry,
    all_apps: &[AppEntry],
    nodes: &mut [JunkNode],
    name_lc_of: F,
) where
    F: Fn(usize) -> &'a str,
{
    if nodes.is_empty() {
        return;
    }
    let this_dn = this_app.display_name_trimmed().to_ascii_lowercase();
    let other_dns: Vec<String> = all_apps
        .iter()
        .filter(|a| a.id != this_app.id)
        .map(|a| a.display_name_trimmed().to_ascii_lowercase())
        .filter(|n| n.len() > 3 && (this_dn.is_empty() || !n.contains(&this_dn)))
        .collect();

    let mut flagged = HashSet::new();
    for (idx, _) in nodes.iter().enumerate() {
        let cand = name_lc_of(idx);
        if cand.len() > 3 && other_dns.iter().any(|od| od.contains(cand)) {
            flagged.insert(idx);
        }
    }

    if nodes.len() >= 2 && !this_dn.is_empty() {
        let mut overlapping: Vec<(usize, usize, &str)> = (0..nodes.len())
            .filter_map(|idx| {
                let cand = name_lc_of(idx);
                if cand.contains(&this_dn) || this_dn.contains(cand) {
                    Some((idx, sift4_distance(cand, &this_dn, 100), cand))
                } else {
                    None
                }
            })
            .collect();
        overlapping.sort_by_key(|&(_, dist, _)| dist);
        if let Some(&(_, _, best_cand)) = overlapping.first() {
            for &(idx, _, cand) in overlapping.iter().skip(1) {
                // Never penalize identical-name sibling copies (e.g. HKCU vs HKLM, Roaming vs Local).
                if cand != best_cand {
                    flagged.insert(idx);
                }
            }
        }
    }

    for idx in flagged {
        nodes[idx].confidence.parts.push(rec_similar_named_app());
    }
}

struct SoftwareRegEntry {
    full_path: String,
    rel_path_lc: String,
    name: String,
    parent_name: Option<String>,
    level: i32,
    path_values_lc: Vec<String>,
}

struct SoftwareRegIndex {
    entries: Vec<SoftwareRegEntry>,
    by_rel_path_lc: HashMap<String, Vec<usize>>,
}

impl SoftwareRegIndex {
    fn build() -> Self {
        const BLACKLIST: &[&str] = &[
            "microsoft",
            "wow6432node",
            "windows",
            "classes",
            "clients",
            "registeredapplications",
        ];
        const PATH_VALUE_NAMES: &[&str] = &[
            "",
            "InstallDir",
            "InstallPath",
            "InstallLocation",
            "Install Directory",
            "Install Folder",
            "Installation Directory",
            "Installation Folder",
            "Install_Dir",
            "Directory",
            "Folder",
            "AppPath",
            "Path",
            "Location",
            "BaseDir",
            "Home",
            "ExePath",
            "Executable",
            "ProgramPath",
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

        let mut entries = Vec::with_capacity(2048);
        let mut by_rel_path_lc: HashMap<String, Vec<usize>> = HashMap::new();

        for (hive, root_sub, view) in roots {
            let mut stack: Vec<(String, String, Option<String>, String, i32)> = Vec::new();
            for l0 in enum_reg_subkeys(hive, root_sub, view) {
                if BLACKLIST.contains(&l0.to_ascii_lowercase().as_str()) {
                    continue;
                }
                stack.push((format!("{root_sub}\\{l0}"), l0.clone(), None, l0, 0));
            }
            while let Some((sub, rel_path, parent_name, name, level)) = stack.pop() {
                let raw_vals = read_reg_matching_strings(hive, &sub, view, PATH_VALUE_NAMES);
                let path_values_lc: Vec<String> = raw_vals
                    .into_iter()
                    .filter_map(|v| extract_clean_reg_path_lc(&v))
                    .collect();
                let rel_path_lc = rel_path.to_ascii_lowercase();
                let full_path = format!("{}\\{sub}", hive.prefix());
                let idx = entries.len();
                by_rel_path_lc.entry(rel_path_lc.clone()).or_default().push(idx);
                entries.push(SoftwareRegEntry {
                    full_path,
                    rel_path_lc,
                    name: name.clone(),
                    parent_name: parent_name.clone(),
                    level,
                    path_values_lc,
                });

                if level < 2 {
                    for child in enum_reg_subkeys(hive, &sub, view) {
                        if BLACKLIST.contains(&child.to_ascii_lowercase().as_str()) {
                            continue;
                        }
                        stack.push((
                            format!("{sub}\\{child}"),
                            format!("{rel_path}\\{child}"),
                            Some(name.clone()),
                            child,
                            level + 1,
                        ));
                    }
                }
            }
        }

        Self {
            entries,
            by_rel_path_lc,
        }
    }

    fn match_app(
        &self,
        app: &AppEntry,
        all_apps: &[AppEntry],
        exe_names: &HashSet<String>,
    ) -> Vec<JunkNode> {
        let mut scores_by_idx: HashMap<usize, ConfidenceScore> = HashMap::new();
        let pub_lc = app.publisher_trimmed().to_ascii_lowercase();

        for (idx, entry) in self.entries.iter().enumerate() {
            let mut conf = generate_confidence(
                app,
                &entry.name,
                entry.parent_name.as_deref().map(Path::new),
                entry.level,
            )
            .unwrap_or_default();

            if !conf.parts.is_empty() && entry.level > 0 {
                if let Some(pn) = entry.parent_name.as_deref() {
                    let pn_lc = pn.to_ascii_lowercase();
                    if !pub_lc.is_empty() && (pub_lc.contains(&pn_lc) || pn_lc.contains(&pub_lc)) {
                        conf.parts.push(rec_company_match());
                    }
                }
            }

            if entry
                .path_values_lc
                .iter()
                .any(|pv| path_matches_app(pv, app, exe_names))
            {
                conf.parts.push(rec_explicit_connection());
            }

            if !conf.parts.is_empty() {
                scores_by_idx.insert(idx, conf);
            }
        }

        // Upstream `SoftwareRegKeyScanner.ScanRelatedKeys` parity across HKCU/HKLM/Wow6432/VirtualStore.
        let matched_snapshot: Vec<(usize, ConfidenceScore)> =
            scores_by_idx.iter().map(|(&k, v)| (k, v.clone())).collect();
        for (idx, conf) in matched_snapshot {
            let rel_lc = &self.entries[idx].rel_path_lc;
            if let Some(siblings) = self.by_rel_path_lc.get(rel_lc) {
                for &sib_idx in siblings {
                    if sib_idx == idx {
                        continue;
                    }
                    let target_conf = scores_by_idx.entry(sib_idx).or_default();
                    for part in &conf.parts {
                        if !target_conf.parts.iter().any(|p| p.reason == part.reason) {
                            target_conf.parts.push(part.clone());
                        }
                    }
                }
            }
        }

        let mut matched_indices: Vec<(usize, ConfidenceScore)> = scores_by_idx.into_iter().collect();
        matched_indices.sort_by_key(|(idx, _)| *idx);
        let mut nodes: Vec<JunkNode> = matched_indices
            .iter()
            .map(|(idx, conf)| {
                let entry = &self.entries[*idx];
                JunkNode {
                    id: format!("sw{}::{}::{}", entry.level, app.id, entry.full_path),
                    app_id: app.id.clone(),
                    app_name: app.display_name.clone(),
                    category: "Software Registry Keys",
                    scanner: "SoftwareRegKeyScanner",
                    kind: JunkKind::RegistryKey {
                        full_path: entry.full_path.clone(),
                    },
                    confidence: conf.clone(),
                    selected: false,
                }
            })
            .collect();

        let lower_names: Vec<String> = matched_indices
            .iter()
            .map(|(idx, _)| self.entries[*idx].name.to_ascii_lowercase())
            .collect();
        apply_similar_name_penalties(app, all_apps, &mut nodes, |i| &lower_names[i]);
        nodes
    }
}

#[derive(Default)]
struct ComIndex {
    entries: Vec<(String, String)>,
}

impl ComIndex {
    fn build() -> Self {
        let mut entries = Vec::with_capacity(1024);
        let classes_roots = [
            (RegHive::LocalMachine, r"SOFTWARE\Classes", RegView::Key64),
            (RegHive::LocalMachine, r"SOFTWARE\Classes", RegView::Key32),
            (RegHive::CurrentUser, r"SOFTWARE\Classes", RegView::Default),
        ];

        for (hive, classes_base, view) in classes_roots {
            let clsid_base = format!(r"{classes_base}\CLSID");
            for guid in enum_reg_subkeys(hive, &clsid_base, view) {
                if !guid.starts_with('{') || guid.contains("-0000-") {
                    continue;
                }
                for srv in ["InprocServer32", "LocalServer32"] {
                    let srv_sub = format!(r"{clsid_base}\{guid}\{srv}");
                    if let Some(raw) = read_reg_named_string(hive, &srv_sub, view, "") {
                        if let Some(clean_lc) = extract_clean_reg_path_lc(&raw) {
                            if !is_system_directory(Path::new(&clean_lc)) {
                                entries.push((
                                    format!(r"{}\{clsid_base}\{guid}", hive.prefix()),
                                    clean_lc,
                                ));
                                break;
                            }
                        }
                    }
                }
            }

            let typelib_base = format!(r"{classes_base}\TypeLib");
            for guid in enum_reg_subkeys(hive, &typelib_base, view) {
                if !guid.starts_with('{') || guid.contains("-0000-") {
                    continue;
                }
                let guid_sub = format!(r"{typelib_base}\{guid}");
                if let Some(ver) = enum_reg_subkeys(hive, &guid_sub, view).into_iter().next() {
                    for plat in ["0\\win32", "0\\win64"] {
                        let file_sub = format!(r"{guid_sub}\{ver}\{plat}");
                        if let Some(raw) = read_reg_named_string(hive, &file_sub, view, "") {
                            if let Some(clean_lc) = extract_clean_reg_path_lc(&raw) {
                                if !is_system_directory(Path::new(&clean_lc)) {
                                    entries.push((
                                        format!(r"{}\{guid_sub}", hive.prefix()),
                                        clean_lc,
                                    ));
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        Self { entries }
    }

    fn match_app(&self, app: &AppEntry, loc_lc: &str) -> Vec<JunkNode> {
        let mut nodes = Vec::new();
        for (full_key, path_lc) in &self.entries {
            if path_lc == loc_lc || path_lc.starts_with(&format!("{loc_lc}\\")) {
                let mut conf = ConfidenceScore::default();
                conf.parts.push(rec_explicit_connection());
                conf.parts.push(rec_product_perfect_match());
                nodes.push(JunkNode {
                    id: format!("com::{}::{}", app.id, full_key),
                    app_id: app.id.clone(),
                    app_name: app.display_name.clone(),
                    category: "COM Objects (CLSID)",
                    scanner: "ComScanner",
                    kind: JunkKind::RegistryKey {
                        full_path: full_key.clone(),
                    },
                    confidence: conf,
                    selected: false,
                });
            }
        }
        nodes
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

    #[test]
    fn test_short_app_name_boundary_and_software_reg_value_match() {
        let mut cap = AppEntry {
            id: "cap".to_string(),
            raw_display_name: Some("Cap".to_string()),
            display_name: "Cap".to_string(),
            publisher: "cap".to_string(),
            display_version: "0.6.0".to_string(),
            install_date: None,
            estimated_size_kb: 0,
            install_location: Some(PathBuf::from(r"C:\Users\hecto\AppData\Local\Cap")),
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: Some(PathBuf::from(
                r"C:\Users\hecto\AppData\Local\Cap\uninstall.exe",
            )),
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some("Cap".to_string()),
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
            sorted_executables: vec![
                PathBuf::from(r"C:\Users\hecto\AppData\Local\Cap\Cap.exe"),
                PathBuf::from(r"C:\Users\hecto\AppData\Local\Cap\cap-exporter.exe"),
            ],
            additional_junk_paths: Vec::new(),
            icon_bytes: None,
        };
        let exes = collect_app_exe_names(&cap);
        // Must match Cap's own exe & install folder, NEVER CapCut's!
        assert!(path_matches_app(
            r"c:\users\hecto\appdata\local\cap\cap.exe",
            &cap,
            &exes
        ));
        assert!(!path_matches_app(
            r"c:\users\hecto\appdata\local\capcut\apps\capcut.exe",
            &cap,
            &exes
        ));
        assert!(contains_path_with_boundary(
            r"{2}.\device\harddiskvolume3\users\hecto\appdata\local\cap\cap.exe",
            r"\users\hecto\appdata\local\cap"
        ));
        assert!(!contains_path_with_boundary(
            r"{2}.\device\harddiskvolume3\users\hecto\appdata\local\capcut\apps\capcut.exe",
            r"\users\hecto\appdata\local\cap"
        ));

        // Synthetic SoftwareRegIndex check for HKCU\SOFTWARE\cap\Cap + Wow64 sibling propagation
        let idx = SoftwareRegIndex {
            entries: vec![
                SoftwareRegEntry {
                    full_path: r"HKEY_CURRENT_USER\SOFTWARE\cap\Cap".to_string(),
                    rel_path_lc: r"cap\cap".to_string(),
                    name: "Cap".to_string(),
                    parent_name: Some("cap".to_string()),
                    level: 1,
                    path_values_lc: vec![r"c:\users\hecto\appdata\local\cap".to_string()],
                },
                SoftwareRegEntry {
                    full_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\cap\Cap".to_string(),
                    rel_path_lc: r"cap\cap".to_string(),
                    name: "Cap".to_string(),
                    parent_name: Some("cap".to_string()),
                    level: 1,
                    path_values_lc: Vec::new(),
                },
            ],
            by_rel_path_lc: HashMap::from([(r"cap\cap".to_string(), vec![0, 1])]),
        };
        cap.id = "cap_test".to_string();
        let found = idx.match_app(&cap, std::slice::from_ref(&cap), &exes);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|n| n.raw_score() >= 4));
        assert_eq!(
            extract_clean_reg_path_lc(r#""C:\Program Files\Demo\App.dll",0"#).as_deref(),
            Some(r"c:\program files\demo\app.dll")
        );
    }
}
