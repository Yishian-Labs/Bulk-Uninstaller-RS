//! Single-pass parallel metadata enrichment engine replacing BCUninstaller's 25 `IMissingInfoAdder`s.

use crate::cache::CertificateCache;
use crate::model::{
    strip_version_from_name, AppEntry, CertificateInfo, CertificateStatus, DiscoveryConfig,
    MachineType, UninstallerType,
};
use crate::win32::{
    contains_nsis_signature, enum_reg_subkeys, expand_env_vars, extract_icon_bmp,
    fast_dir_size_kb, format_file_creation_date, get_file_version_info, is_system_directory,
    read_pe_machine_type, read_reg_values_map, verify_authenticode, RegHive, RegValue, RegView,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Sift4 string distance (ported from BCUninstaller's `Sift4.SimplestDistance`).
pub fn sift4_distance(s1: &str, s2: &str, max_offset: usize) -> usize {
    let a: Vec<char> = s1.chars().collect();
    let b: Vec<char> = s2.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }

    let mut c1 = 0usize;
    let mut c2 = 0usize;
    let mut lcss = 0usize;
    let mut local_cs = 0usize;

    while c1 < a.len() && c2 < b.len() {
        if a[c1] == b[c2] {
            local_cs += 1;
        } else {
            lcss += local_cs;
            local_cs = 0;
            if c1 != c2 {
                let min_c = c1.min(c2);
                c1 = min_c;
                c2 = min_c;
            }
            for i in 0..max_offset {
                if c1 + i < a.len() && a[c1 + i] == b[c2] {
                    c1 += i;
                    local_cs += 1;
                    break;
                }
                if c2 + i < b.len() && a[c1] == b[c2 + i] {
                    c2 += i;
                    local_cs += 1;
                    break;
                }
            }
        }
        c1 += 1;
        c2 += 1;
    }

    lcss += local_cs;
    a.len().max(b.len()) - lcss
}

/// Extracts the executable path from a Windows command line or `DisplayIcon` string.
pub fn extract_command_executable(raw: &str) -> Option<(PathBuf, i32)> {
    let expanded = expand_env_vars(raw);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let path_part = rest[..end].trim();
            let after = rest[end + 1..].trim();
            let icon_idx = after
                .strip_prefix(',')
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(0);
            if !path_part.is_empty() {
                return Some((PathBuf::from(path_part), icon_idx));
            }
        }
    }

    // Handle comma-separated DisplayIcon (`path.exe,0` or `path.ico,-1`)
    if let Some((left, right)) = trimmed.rsplit_once(',') {
        if let Ok(idx) = right.trim().parse::<i32>() {
            let p = left.trim().trim_matches('"');
            if !p.is_empty() {
                return Some((PathBuf::from(p), idx));
            }
        }
    }

    // Check if the whole string is directly an existing path (unquoted path with spaces)
    let direct = PathBuf::from(trimmed);
    if direct.exists() {
        return Some((direct, 0));
    }

    // Otherwise split before known executable extensions
    let lc = trimmed.to_ascii_lowercase();
    for ext in [".exe", ".msi", ".bat", ".cmd", ".ps1", ".ico"] {
        if let Some(pos) = lc.find(ext) {
            let end = pos + ext.len();
            let candidate = trimmed[..end].trim().trim_matches('"');
            if !candidate.is_empty() {
                return Some((PathBuf::from(candidate), 0));
            }
        }
    }

    trimmed
        .split_whitespace()
        .next()
        .map(|tok| (PathBuf::from(tok.trim_matches('"')), 0))
}

fn is_valid_install_location(path: &Path) -> bool {
    path.is_dir() && !is_system_directory(path) && path.parent().is_some()
}

pub(crate) fn is_binary_subdir(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "bin",
        "binaries",
        "program",
        "client",
        "app",
        "application",
        "win10",
        "win81",
        "win8",
        "win7",
        "win",
    ];
    const POSTFIXES: &[&str] = &[
        "arm64", "aarch64", "x86-64", "x86_64", "ia-64", "ia64", "ia-32", "ia32", "x64", "x86",
        "x32", "64", "32", "release", "runtime",
    ];
    let lc = name.to_ascii_lowercase();
    PREFIXES.iter().any(|p| lc.starts_with(p))
        || POSTFIXES.iter().any(|p| lc.starts_with(p))
        || lc.starts_with("app-")
}

pub(crate) fn is_iso_lang_dir(name: &str) -> bool {
    let bytes = name.as_bytes();
    (bytes.len() == 2 && bytes.iter().all(u8::is_ascii_alphabetic))
        || (bytes.len() == 5
            && bytes[2] == b'-'
            && bytes[..2].iter().all(u8::is_ascii_alphabetic)
            && bytes[3..].iter().all(u8::is_ascii_alphabetic))
}

/// Exact BCUninstaller `ExecutableAttributeExtractor.FillInformationFromFileAttribs` display name rule:
/// prefers `FileDescription` (stripped of trailing version) unless `ProductName` is longer and non-empty.
pub(crate) fn pick_bcu_exe_display_name(
    file_description: Option<&str>,
    product_name: Option<&str>,
) -> Option<String> {
    let fd = file_description
        .map(|s| strip_version_from_name(s.trim()))
        .unwrap_or_default();
    let pn = product_name.map(str::trim).unwrap_or_default();
    if !fd.is_empty() {
        if !pn.is_empty() && pn.chars().count() > fd.chars().count() {
            Some(pn.to_string())
        } else {
            Some(fd)
        }
    } else if !pn.is_empty() {
        Some(pn.to_string())
    } else {
        None
    }
}

/// Collects and sorts `.exe` candidates inside `install_location` using BCU's Sift4 ranking + penalties.
pub fn search_sorted_executables(install_dir: &Path, display_name_trimmed: &str) -> Vec<PathBuf> {
    if !is_valid_install_location(install_dir) {
        return Vec::new();
    }

    let mut exes = Vec::new();
    let Ok(entries) = std::fs::read_dir(install_dir) else {
        return exes;
    };

    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                && !p
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("7z.exe"))
            {
                exes.push(p);
            }
        } else if p.is_dir() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if !is_iso_lang_dir(name) && is_binary_subdir(name) {
                    subdirs.push(p);
                }
            }
        }
    }

    for sub in subdirs.into_iter().take(6) {
        if let Ok(sub_entries) = std::fs::read_dir(sub) {
            for entry in sub_entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    && !p
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("7z.exe"))
                {
                    exes.push(p);
                }
            }
        }
    }

    let target_lc = display_name_trimmed.to_ascii_lowercase();
    exes.sort_by_key(|p| {
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut score = sift4_distance(&stem, &target_lc, 4);
        if stem == "uninstall" || stem.starts_with("unins00") {
            score += 20;
        } else if stem.contains("report") || stem.contains("crash") {
            score += 10;
        } else if stem.contains("uninsta") {
            score += 4;
        } else if stem.contains("unins") {
            score += 2;
        }
        score
    });
    exes
}

fn is_inno_setup_exe(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let lc = stem.to_ascii_lowercase();
    if let Some(rest) = lc.strip_prefix("unins") {
        if rest.len() >= 3 && rest[..3].bytes().all(|b| b.is_ascii_digit()) {
            let dat = path.with_extension("dat");
            return dat.is_file();
        }
    }
    false
}

/// Preliminary enrichment run before portable directory scanning (`InstallLocation` & `UninstallerFullFilename`).
pub fn enrich_preliminary(entries: &mut [AppEntry]) {
    entries.par_iter_mut().for_each(|entry| {
        if entry.uninstaller_full_filename.is_none() {
            if let Some(cmd) = entry.uninstall_string.as_deref() {
                if let Some((exe, _)) = extract_command_executable(cmd) {
                    if entry.uninstaller_location.is_none() {
                        entry.uninstaller_location = exe.parent().map(Path::to_path_buf);
                    }
                    entry.uninstaller_full_filename = Some(exe);
                }
            }
        }

        // Detect UninstallerType refinements
        if entry.uninstaller_kind == UninstallerType::Unknown {
            if let Some(cmd) = entry.uninstall_string.as_deref() {
                let lc = cmd.to_ascii_lowercase();
                if lc.contains("msiexec")
                    || lc.ends_with(".msi")
                    || (lc.contains(r"\package cache\{") && lc.contains(".exe"))
                {
                    entry.uninstaller_kind = UninstallerType::Msiexec;
                } else if lc.contains(r"installshield installation information\{") {
                    entry.uninstaller_kind = UninstallerType::InstallShield;
                } else if lc.contains("sdbinst") && lc.contains(".sdb") {
                    entry.uninstaller_kind = UninstallerType::SdbInst;
                } else if lc.contains("powershell.exe") || lc.contains(".ps1") {
                    entry.uninstaller_kind = UninstallerType::PowerShell;
                }
            }
            if entry.uninstaller_kind == UninstallerType::Unknown {
                if let Some(exe) = entry.uninstaller_full_filename.as_deref() {
                    if exe.is_file() {
                        if is_inno_setup_exe(exe) {
                            entry.uninstaller_kind = UninstallerType::InnoSetup;
                        } else if contains_nsis_signature(exe) {
                            entry.uninstaller_kind = UninstallerType::Nsis;
                        }
                    }
                }
            }
        }

        // InstallLocationGenerator for Inno/NSIS when InstallLocation is empty
        if entry.install_location.is_none()
            && matches!(
                entry.uninstaller_kind,
                UninstallerType::InnoSetup | UninstallerType::Nsis
            )
        {
            if let Some(loc) = entry.uninstaller_location.as_ref() {
                if is_valid_install_location(loc) {
                    entry.install_location = Some(loc.clone());
                }
            }
        }

        // Search executables inside InstallLocation if not already populated
        if entry.sorted_executables.is_empty() {
            if let Some(loc) = entry.install_location.as_deref() {
                let trimmed = entry.display_name_trimmed();
                entry.sorted_executables = search_sorted_executables(loc, &trimmed);
            }
        }

        // Fallback uninstaller search in sorted executables
        if entry.uninstall_string.is_none() && !entry.sorted_executables.is_empty() {
            for exe in &entry.sorted_executables {
                let stem = exe
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if stem.starts_with("unins0")
                    || stem == "uninstall"
                    || stem == "uninst"
                    || stem == "uninstaller"
                {
                    let quoted = format!("\"{}\"", exe.to_string_lossy());
                    entry.uninstall_string = Some(quoted);
                    entry.uninstaller_location = exe.parent().map(Path::to_path_buf);
                    entry.uninstaller_full_filename = Some(exe.clone());
                    if is_inno_setup_exe(exe) {
                        entry.uninstaller_kind = UninstallerType::InnoSetup;
                    } else if contains_nsis_signature(exe) {
                        entry.uninstaller_kind = UninstallerType::Nsis;
                    }
                    break;
                }
            }
        }

        if entry.uninstall_string.is_none()
            && entry.quiet_uninstall_string.is_none()
            && entry.uninstaller_kind == UninstallerType::Unknown
            && entry.install_location.is_some()
        {
            entry.uninstaller_kind = UninstallerType::SimpleDelete;
        }
    });
}

fn collect_installed_web_browser_exes() -> HashSet<String> {
    let mut exes = HashSet::new();
    for known in [
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "brave.exe",
        "opera.exe",
        "vivaldi.exe",
        "iexplore.exe",
        "zen.exe",
        "waterfox.exe",
        "librewolf.exe",
    ] {
        exes.insert(known.to_string());
    }
    for hive in [RegHive::LocalMachine, RegHive::CurrentUser] {
        for view in [RegView::Key64, RegView::Key32] {
            let root = r"SOFTWARE\Clients\StartMenuInternet";
            for browser in enum_reg_subkeys(hive, root, view) {
                let cmd_key = format!(r"{root}\{browser}\shell\open\command");
                if let Some(vals) = read_reg_values_map(hive, &cmd_key, view) {
                    if let Some((_, RegValue::String(cmd))) = vals.get("") {
                        if let Some((exe, _)) = extract_command_executable(cmd) {
                            if let Some(fname) = exe.file_name().and_then(|n| n.to_str()) {
                                exes.insert(fname.to_ascii_lowercase());
                            }
                        }
                    }
                }
            }
        }
    }
    exes
}

fn normalize_install_date(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() == 8 {
        let y = &digits[0..4];
        let a: u32 = digits[4..6].parse().ok()?;
        let b: u32 = digits[6..8].parse().ok()?;
        let (m, d) = if a <= 12 && b <= 31 {
            (a, b)
        } else if b <= 12 && a <= 31 {
            (b, a)
        } else {
            return Some(raw.to_string());
        };
        return Some(format!("{y}-{m:02}-{d:02}"));
    }
    if raw.trim().is_empty() {
        None
    } else {
        Some(raw.trim().to_string())
    }
}

fn probe_known_icons(dir: &Path) -> Option<PathBuf> {
    for name in [
        "DisplayIcon.ico",
        "Icon.ico",
        "app.ico",
        "appicon.ico",
        "application.ico",
        "logo.ico",
    ] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Final parallel enrichment pass: quiet synthesis, PE arch, FileVersionInfo,
/// browser marking, install date, sizes, icons, and Authenticode certificates.
pub fn enrich_final(entries: &mut [AppEntry], cfg: &DiscoveryConfig) {
    let browser_exes = collect_installed_web_browser_exes();
    let cert_cache_path = CertificateCache::default_path();
    let cert_cache = if cfg.test_certificates && cfg.cache_certificates {
        CertificateCache::load(&cert_cache_path)
    } else {
        CertificateCache::default()
    };
    let new_cert_entries: std::sync::Mutex<Vec<(PathBuf, Option<CertificateInfo>)>> =
        std::sync::Mutex::new(Vec::new());

    // Pre-compute unique InstallLocation folder sizes in parallel so multiple entries
    // sharing the same root directory (e.g. Battle.net/World of Warcraft editions) only scan disk once.
    let dir_size_cache: HashMap<String, u64> = if cfg.compute_sizes {
        let mut unique_locs: HashMap<String, PathBuf> = HashMap::new();
        for entry in entries.iter() {
            if entry.estimated_size_kb == 0 {
                if let Some(loc) = entry.install_location.as_deref() {
                    if is_valid_install_location(loc) {
                        let key = loc
                            .to_string_lossy()
                            .trim_end_matches(['\\', '/'])
                            .to_ascii_lowercase();
                        unique_locs.entry(key).or_insert_with(|| loc.to_path_buf());
                    }
                }
            }
        }
        unique_locs
            .into_par_iter()
            .map(|(k, path)| (k, fast_dir_size_kb(&path)))
            .collect()
    } else {
        HashMap::new()
    };

    entries.par_iter_mut().for_each(|entry| {
        // 0. Ensure sorted_executables is populated for non-registry sources (Store, Steam, Scoop, Choco, etc.)
        if entry.sorted_executables.is_empty() {
            if let Some(loc) = entry.install_location.as_deref() {
                let trimmed = entry.display_name_trimmed();
                entry.sorted_executables = search_sorted_executables(loc, &trimmed);
            }
        }

        // 1. Quiet command synthesis (matches BCU's quiet generators)
        if cfg.quiet_automatization {
            match entry.uninstaller_kind {
                UninstallerType::Msiexec => {
                    if let Some(guid) = entry.bundle_provider_key.as_deref() {
                        if entry.uninstall_string.is_none() {
                            entry.uninstall_string = Some(format!("MsiExec.exe /X{guid}"));
                        }
                        if entry.quiet_uninstall_string.is_none() {
                            entry.quiet_uninstall_string = Some(format!(
                                "MsiExec.exe /qb /X{guid} REBOOT=ReallySuppress /norestart"
                            ));
                        }
                    }
                }
                UninstallerType::InnoSetup => {
                    if let Some(exe) = entry.uninstaller_full_filename.as_deref() {
                        entry.quiet_uninstall_string = Some(format!(
                            "\"{}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART",
                            exe.to_string_lossy()
                        ));
                    }
                }
                UninstallerType::Nsis => {
                    if entry.quiet_uninstall_string.is_none() {
                        if let Some(cmd) = entry.uninstall_string.as_deref() {
                            let kill_flag = if cfg.quiet_automatization_kill_stuck {
                                "/K "
                            } else {
                                ""
                            };
                            entry.quiet_uninstall_string =
                                Some(format!("\"bcu-automatizer.exe\" Nsis {kill_flag}{cmd}"));
                        }
                    }
                }
                _ => {}
            }
            // MS Edge beta override
            if let Some(cmd) = entry.uninstall_string.as_deref() {
                if cmd.contains("--msedge-beta") && cmd.contains("--uninstall") {
                    entry.quiet_uninstall_string =
                        Some(cmd.replace("--uninstall", "--force-uninstall"));
                }
            }
        }

        // 2. Clean display_version commas/spaces (BCU VersionCleaner / CleanupDisplayVersion)
        if !entry.display_version.is_empty() {
            entry.display_version = entry
                .display_version
                .replace(", ", ".")
                .replace(". ", ".")
                .replace(',', ".")
                .trim()
                .to_string();
        }

        // 3. MachineType (PE header e_lfanew)
        if entry.is_64_bit == MachineType::Unknown {
            if let Some(primary) = entry
                .sorted_executables
                .first()
                .or(entry.uninstaller_full_filename.as_ref())
            {
                if primary.is_file() {
                    entry.is_64_bit = read_pe_machine_type(primary);
                }
            }
        }

        // 4. ExecutableAttributeExtractor (FileVersionInfo)
        // StoreApp manifests expose Appx bundle versions (e.g. 1000.29680.1000.0), whereas BCU's
        // StoreAppFactory leaves DisplayVersion unset so PE FileVersionInfo fills the binary version (10.0.29680.1000).
        let is_store_app = entry.uninstaller_kind == UninstallerType::StoreApp;
        let needs_vi = is_store_app
            || entry.publisher.trim().is_empty()
            || entry.display_version.trim().is_empty()
            || entry.comment.is_none()
            || (entry.raw_display_name.is_none() && entry.display_name.trim().is_empty());
        if needs_vi {
            if let Some(primary) = entry.sorted_executables.first() {
                if let Some(vi) = get_file_version_info(primary) {
                    if entry.publisher.trim().is_empty() {
                        if let Some(c) = vi.company_name {
                            entry.publisher = c;
                        }
                    }
                    if is_store_app || entry.display_version.trim().is_empty() {
                        if let Some(raw_v) = vi.product_version.or(vi.file_version) {
                            let clean_v = raw_v
                                .split(" (")
                                .next()
                                .unwrap_or(&raw_v)
                                .trim();
                            if !clean_v.is_empty() {
                                entry.display_version = clean_v.to_string();
                            }
                        }
                    }
                    if entry.comment.is_none() {
                        entry.comment = vi.comments;
                    }
                    if entry.raw_display_name.is_none() && entry.display_name.trim().is_empty() {
                        if let Some(name) = vi.product_name.or(vi.file_description) {
                            entry.display_name = name;
                        }
                    }
                }
            }
        }

        // 5. WebBrowserMarker
        if !entry.is_web_browser {
            entry.is_web_browser = entry.sorted_executables.iter().any(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| browser_exes.contains(&n.to_ascii_lowercase()))
            });
        }

        // 6. InstallDate normalization / fallback
        entry.install_date = entry
            .install_date
            .as_deref()
            .and_then(normalize_install_date)
            .or_else(|| {
                entry
                    .uninstaller_full_filename
                    .as_deref()
                    .and_then(format_file_creation_date)
            })
            .or_else(|| {
                entry
                    .install_location
                    .as_deref()
                    .and_then(format_file_creation_date)
            });

        // 7. Fast directory size calculation (shared per normalized InstallLocation)
        if cfg.compute_sizes && entry.estimated_size_kb == 0 {
            if let Some(loc) = entry.install_location.as_deref() {
                if is_valid_install_location(loc) {
                    let key = loc
                        .to_string_lossy()
                        .trim_end_matches(['\\', '/'])
                        .to_ascii_lowercase();
                    entry.estimated_size_kb = dir_size_cache
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| fast_dir_size_kb(loc));
                }
            }
        }

        // 8. Validity check
        entry.is_valid = entry.uninstall_possible()
            || entry.uninstaller_kind == UninstallerType::Msiexec
            || entry.uninstaller_kind == UninstallerType::StoreApp
            || entry.uninstaller_kind == UninstallerType::Steam
            || entry.uninstaller_kind == UninstallerType::Chocolatey
            || entry.uninstaller_kind == UninstallerType::Scoop
            || entry.uninstaller_kind == UninstallerType::WinGet
            || entry.uninstaller_kind == UninstallerType::Oculus
            || entry.uninstaller_kind == UninstallerType::WindowsFeature
            || entry.uninstaller_kind == UninstallerType::WindowsUpdate
            || entry
                .install_location
                .as_deref()
                .is_some_and(Path::is_dir);

        // 9. Icon extraction (BMP bytes)
        if cfg.extract_icons && entry.icon_bytes.is_none() {
            if let Some(di) = entry.display_icon.as_deref() {
                if let Some((icon_path, idx)) = extract_command_executable(di) {
                    if icon_path.exists()
                        && !icon_path
                            .file_name()
                            .is_some_and(|n| n.eq_ignore_ascii_case("msiexec.exe"))
                    {
                        entry.icon_bytes = extract_icon_bmp(&icon_path, idx);
                    }
                }
            }
            if entry.icon_bytes.is_none() {
                if let Some(loc) = entry.install_location.as_deref() {
                    if let Some(ico) = probe_known_icons(loc) {
                        entry.icon_bytes = extract_icon_bmp(&ico, 0);
                    }
                }
            }
            if entry.icon_bytes.is_none() {
                for cand in entry
                    .sorted_executables
                    .iter()
                    .take(2)
                    .chain(entry.uninstaller_full_filename.iter())
                {
                    if cand.is_file() {
                        if let Some(bytes) = extract_icon_bmp(cand, 0) {
                            entry.icon_bytes = Some(bytes);
                            break;
                        }
                    }
                }
            }
        }

        // 10. Authenticode verification (WinVerifyTrust + persistent cert cache)
        // Skip inheriting steam.exe's Valve signature onto individual Steam games (matches BCU SteamFactory/CertificateGetter).
        let is_steam_launcher = entry.uninstaller_kind == UninstallerType::Steam
            && entry
                .uninstaller_full_filename
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("steam.exe"));
        if cfg.test_certificates
            && entry.is_valid
            && (entry.certificate == CertificateStatus::Unknown
                || (entry.uninstaller_kind == UninstallerType::StoreApp
                    && entry.certificate_info.is_none()))
        {
            let preserve_unverified = entry.certificate == CertificateStatus::Unverified;
            let mut found: Option<CertificateInfo> = None;
            let mut batch_updates: Vec<(PathBuf, Option<CertificateInfo>)> = Vec::new();
            let fallback_uninst = (!is_steam_launcher)
                .then_some(entry.uninstaller_full_filename.as_ref())
                .flatten();
            let p7x_cand = (entry.uninstaller_kind == UninstallerType::StoreApp)
                .then(|| entry.install_location.as_ref().map(|d| d.join("AppxSignature.p7x")))
                .flatten();
            for cand in entry
                .sorted_executables
                .iter()
                .take(2)
                .chain(fallback_uninst.into_iter())
                .chain(p7x_cand.iter())
            {
                if !cand.is_file() {
                    continue;
                }
                if cfg.cache_certificates {
                    if let Some(cached) = cert_cache.get(cand) {
                        if let Some(info) = cached.clone() {
                            found = Some(info);
                            break;
                        }
                        continue;
                    }
                }
                let verified = verify_authenticode(cand);
                if cfg.cache_certificates {
                    batch_updates.push((cand.clone(), verified.clone()));
                }
                if let Some(info) = verified {
                    found = Some(info);
                    break;
                }
            }
            if !batch_updates.is_empty() {
                if let Ok(mut guard) = new_cert_entries.lock() {
                    guard.extend(batch_updates);
                }
            }
            match found {
                Some(mut info) => {
                    if preserve_unverified {
                        info.verified = false;
                        entry.certificate = CertificateStatus::Unverified;
                    } else if entry.certificate == CertificateStatus::Unknown {
                        entry.certificate = if info.verified {
                            CertificateStatus::Verified
                        } else {
                            CertificateStatus::Unverified
                        };
                    }
                    entry.certificate_info = Some(info);
                }
                None => {
                    if entry.certificate == CertificateStatus::Unknown {
                        entry.certificate = CertificateStatus::NotFound;
                    }
                }
            }
        }
    });

    if cfg.test_certificates && cfg.cache_certificates {
        if let Ok(updates) = new_cert_entries.into_inner() {
            if !updates.is_empty() {
                let mut updated = cert_cache;
                for (path, info) in updates {
                    updated.insert(&path, info);
                }
                updated.save(&cert_cache_path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{strip_version_from_name, trim_publisher};

    #[test]
    fn test_sift4_distance() {
        assert_eq!(sift4_distance("firefox", "firefox", 4), 0);
        assert!(sift4_distance("firefox", "firefox_installer", 4) <= 10);
    }

    #[test]
    fn test_extract_command_executable() {
        let (p1, i1) = extract_command_executable(r#""C:\Program Files\App\app.exe",0"#).unwrap();
        assert_eq!(p1, PathBuf::from(r"C:\Program Files\App\app.exe"));
        assert_eq!(i1, 0);

        let (p2, i2) = extract_command_executable(r"C:\Tools\tool.ico,-3").unwrap();
        assert_eq!(p2, PathBuf::from(r"C:\Tools\tool.ico"));
        assert_eq!(i2, -3);

        let (p3, i3) = extract_command_executable(
            r"C:\Program Files\Microsoft OneDrive\26.213.1101.0009\OneDriveSetup.exe,-101",
        )
        .unwrap();
        assert_eq!(
            p3,
            PathBuf::from(r"C:\Program Files\Microsoft OneDrive\26.213.1101.0009\OneDriveSetup.exe")
        );
        assert_eq!(i3, -101);

        let (p4, i4) = extract_command_executable(r"%WINDIR%\notepad.exe,0").unwrap();
        assert!(!p4.to_string_lossy().contains("%WINDIR%"));
        assert_eq!(i4, 0);
    }

    #[test]
    fn test_trim_helpers() {
        assert_eq!(strip_version_from_name("My App 2.4.1 (x64)"), "My App");
        assert_eq!(trim_publisher("Contoso Corporation, Inc."), "Contoso");
    }
}
