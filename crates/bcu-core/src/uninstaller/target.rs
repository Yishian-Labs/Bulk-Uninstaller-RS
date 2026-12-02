//! Uninstall by Window / File / Shortcut / Folder (`TargetWindow.cs` & `FileTargeter.cs` parity).

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::uninstaller::simple_delete::{is_safe_delete_root, query_process_image_path};
use crate::win32::{
    extract_icon_bmp, fast_dir_size_kb, from_wide_nul, get_file_version_info, read_pe_machine_type,
    verify_authenticode,
};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetWindowTextW, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
};

#[derive(Debug, Clone)]
pub struct WindowTargetInfo {
    pub pid: u32,
    pub window_title: String,
    pub exe_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum TargetMatchResult {
    MatchedExisting {
        app_id: String,
        resolved_path: PathBuf,
    },
    SyntheticEntry {
        app: AppEntry,
        resolved_path: PathBuf,
    },
    ProtectedSystemPath(String),
    NotFound(String),
}

/// Captures the top-level window currently under the mouse cursor (ignoring `ignore_pid`).
pub fn capture_window_under_cursor(ignore_pid: u32) -> Option<WindowTargetInfo> {
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&raw mut pt) } == 0 {
        return None;
    }
    let hwnd = unsafe { WindowFromPoint(pt) };
    if hwnd.is_null() {
        return None;
    }
    let root = unsafe {
        let a = GetAncestor(hwnd, GA_ROOT);
        if a.is_null() {
            hwnd
        } else {
            a
        }
    };
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(root, &raw mut pid);
    }
    if pid <= 4 || pid == ignore_pid {
        return None;
    }

    let mut title_buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(root, title_buf.as_mut_ptr(), title_buf.len() as i32) };
    let window_title = if len > 0 {
        from_wide_nul(&title_buf[..len as usize])
    } else {
        String::new()
    };
    let exe_path = query_process_image_path(pid);
    Some(WindowTargetInfo {
        pid,
        window_title,
        exe_path,
    })
}

/// Resolves a `.lnk` shortcut's local target path cleanly using Shell Link binary layout,
/// returning `None` if not a shortcut or no local path is embedded.
pub fn resolve_lnk_target(path: &Path) -> Option<PathBuf> {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if data.len() < 76 || u32::from_le_bytes(data[0..4].try_into().ok()?) != 0x4C {
        return None;
    }
    let link_flags = u32::from_le_bytes(data[20..24].try_into().ok()?);
    let mut pos = 76usize;
    if (link_flags & 0x01) != 0 {
        // HasLinkTargetIDList
        if pos + 2 > data.len() {
            return None;
        }
        let id_list_size = u16::from_le_bytes(data[pos..pos + 2].try_into().ok()?) as usize;
        pos += 2 + id_list_size;
    }
    if (link_flags & 0x02) != 0 {
        // HasLinkInfo
        if pos + 28 > data.len() {
            return None;
        }
        let link_info_size = u32::from_le_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let header_size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        let info_flags = u32::from_le_bytes(data[pos + 8..pos + 12].try_into().ok()?);
        if (info_flags & 0x01) != 0 {
            let read_ansi_cstr = |off: usize| -> Option<String> {
                let abs = pos + off;
                if off == 0 || abs >= pos + link_info_size || abs >= data.len() {
                    return None;
                }
                let end = data[abs..].iter().position(|&b| b == 0)?;
                if end == 0 {
                    None
                } else {
                    Some(String::from_utf8_lossy(&data[abs..abs + end]).to_string())
                }
            };
            let read_uni_cstr = |off: usize| -> Option<String> {
                let abs = pos + off;
                if off == 0 || abs >= pos + link_info_size || abs >= data.len() {
                    return None;
                }
                let mut u16s = Vec::new();
                for chunk in data[abs..].chunks_exact(2) {
                    let c = u16::from_le_bytes([chunk[0], chunk[1]]);
                    if c == 0 {
                        break;
                    }
                    u16s.push(c);
                }
                if u16s.is_empty() {
                    None
                } else {
                    Some(String::from_utf16_lossy(&u16s))
                }
            };
            let join_base_suffix = |base: String, suffix: Option<String>| -> PathBuf {
                match suffix {
                    Some(s) if !s.is_empty() => {
                        let base_trim = base.trim_end_matches(['\\', '/']);
                        let suf_trim = s.trim_start_matches(['\\', '/']);
                        if suf_trim.is_empty() {
                            PathBuf::from(base)
                        } else {
                            PathBuf::from(format!("{base_trim}\\{suf_trim}"))
                        }
                    }
                    _ => PathBuf::from(base),
                }
            };

            if header_size >= 0x24 && pos + 36 <= data.len() {
                let uni_off =
                    u32::from_le_bytes(data[pos + 28..pos + 32].try_into().ok()?) as usize;
                let uni_suf_off =
                    u32::from_le_bytes(data[pos + 32..pos + 36].try_into().ok()?) as usize;
                if let Some(base) = read_uni_cstr(uni_off) {
                    let suf = read_uni_cstr(uni_suf_off);
                    let candidate = join_base_suffix(base, suf);
                    if candidate.as_os_str().len() >= 3 {
                        return Some(candidate);
                    }
                }
            }
            let local_off = u32::from_le_bytes(data[pos + 16..pos + 20].try_into().ok()?) as usize;
            let suf_off = u32::from_le_bytes(data[pos + 24..pos + 28].try_into().ok()?) as usize;
            if let Some(base) = read_ansi_cstr(local_off) {
                let suf = read_ansi_cstr(suf_off);
                let candidate = join_base_suffix(base, suf);
                if candidate.as_os_str().len() >= 3 {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Resolves a window executable, file, `.lnk` shortcut, or folder to either a matching
/// discovered `AppEntry` or a synthetic folder `SimpleDelete` entry (`TryCreateFromDirectory`).
pub fn resolve_target_path(input: &Path, apps: &[AppEntry]) -> TargetMatchResult {
    if !input.exists() {
        return TargetMatchResult::NotFound(format!("Path does not exist: {}", input.display()));
    }
    let resolved = resolve_lnk_target(input).unwrap_or_else(|| input.to_path_buf());
    let norm = resolved.to_string_lossy().to_ascii_lowercase();

    // 1. Exact executable or uninstaller filename match first.
    for app in apps {
        if app
            .uninstaller_full_filename
            .as_ref()
            .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&norm))
            || app
                .sorted_executables
                .iter()
                .any(|p| p.to_string_lossy().eq_ignore_ascii_case(&norm))
        {
            return TargetMatchResult::MatchedExisting {
                app_id: app.id.clone(),
                resolved_path: resolved,
            };
        }
    }

    // 2. Deepest prefix match against InstallLocation / UninstallerLocation.
    let mut best_match: Option<(&AppEntry, usize)> = None;
    for app in apps {
        for loc in app
            .install_location
            .iter()
            .chain(app.uninstaller_location.iter())
        {
            let loc_s = loc
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase();
            if loc_s.len() <= 3 {
                continue;
            }
            if norm == loc_s || norm.starts_with(&format!("{loc_s}\\")) {
                let len = loc_s.len();
                if best_match.is_none_or(|(_, best_len)| len > best_len) {
                    best_match = Some((app, len));
                }
            }
        }
    }
    if let Some((app, _)) = best_match {
        return TargetMatchResult::MatchedExisting {
            app_id: app.id.clone(),
            resolved_path: resolved,
        };
    }

    // 3. Synthetic entry from folder (`TryCreateFromDirectory`).
    let target_dir = if resolved.is_dir() {
        resolved.clone()
    } else if let Some(parent) = resolved.parent() {
        parent.to_path_buf()
    } else {
        return TargetMatchResult::NotFound("Unable to determine parent directory".to_string());
    };

    if !is_safe_delete_root(&target_dir) {
        return TargetMatchResult::ProtectedSystemPath(format!(
            "Target belongs to a protected OS root directory ({}) and cannot be deleted directly.",
            target_dir.display()
        ));
    }

    // Avoid creating synthetic delete targets inside C:\Windows.
    let dir_lower = target_dir.to_string_lossy().to_ascii_lowercase();
    if let Ok(windir) = std::env::var("WINDIR") {
        let w = windir.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if dir_lower == w || dir_lower.starts_with(&format!("{w}\\")) {
            return TargetMatchResult::ProtectedSystemPath(format!(
                "Target is inside the Windows directory ({}) and cannot be force-deleted.",
                target_dir.display()
            ));
        }
    }

    let app = build_synthetic_folder_entry(&target_dir, (!resolved.is_dir()).then_some(&resolved));
    TargetMatchResult::SyntheticEntry {
        app,
        resolved_path: resolved,
    }
}

fn build_synthetic_folder_entry(dir: &Path, primary_file: Option<&Path>) -> AppEntry {
    let folder_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Targeted Application")
        .to_string();

    let mut exes: Vec<PathBuf> = Vec::new();
    if let Some(pf) = primary_file {
        if pf.is_file() {
            exes.push(pf.to_path_buf());
        }
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for item in rd.flatten() {
            let p = item.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                && !exes.contains(&p)
            {
                exes.push(p);
                if exes.len() >= 10 {
                    break;
                }
            }
        }
    }

    let primary = exes.first().cloned();
    let mut display_name = folder_name;
    let mut publisher = String::new();
    let mut version = String::new();
    let mut machine = MachineType::Unknown;
    let mut cert_status = CertificateStatus::NotFound;
    let mut cert_info = None;
    let mut icon_bytes = None;

    if let Some(exe) = primary.as_ref() {
        if let Some(vi) = get_file_version_info(exe) {
            if let Some(p) = vi.product_name.or(vi.file_description) {
                if !p.trim().is_empty() {
                    display_name = p;
                }
            }
            if let Some(c) = vi.company_name {
                publisher = c;
            }
            if let Some(v) = vi.product_version.or(vi.file_version) {
                version = v;
            }
        }
        machine = read_pe_machine_type(exe);
        if let Some(ci) = verify_authenticode(exe) {
            cert_status = if ci.verified {
                CertificateStatus::Verified
            } else {
                CertificateStatus::Unverified
            };
            cert_info = Some(ci);
        }
        icon_bytes = extract_icon_bmp(exe, 0);
    }

    let size_kb = fast_dir_size_kb(dir);
    AppEntry {
        id: format!("target::{}", dir.to_string_lossy().to_ascii_lowercase()),
        raw_display_name: None,
        display_name,
        publisher,
        display_version: version,
        install_date: None,
        estimated_size_kb: size_kb,
        install_location: Some(dir.to_path_buf()),
        install_source: None,
        uninstall_string: None,
        quiet_uninstall_string: None,
        uninstaller_full_filename: primary,
        uninstaller_location: Some(dir.to_path_buf()),
        modify_path: None,
        display_icon: None,
        about_url: None,
        comment: Some("Created by Target Window / File / Folder".to_string()),
        custom_note: None,
        parent_key_name: None,
        registry_key_name: None,
        registry_path: None,
        bundle_provider_key: None,
        rating_id: None,
        uninstaller_kind: UninstallerType::SimpleDelete,
        discovery_source: DiscoverySource::Directory,
        is_64_bit: machine,
        certificate: cert_status,
        certificate_info: cert_info,
        system_component: false,
        is_protected: false,
        is_registered: false,
        is_orphaned: true,
        is_update: false,
        is_script_tweak: false,
        is_valid: true,
        is_web_browser: false,
        has_startups: false,
        sorted_executables: exes,
        additional_junk_paths: Vec::new(),
        icon_bytes,
    }
}
