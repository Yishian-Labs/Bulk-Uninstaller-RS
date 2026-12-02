//! Native Rust replacement for BCU's `UniversalUninstaller.exe` (`SimpleDelete`)
//! and running-process scanner/terminator for target installation folders.

use crate::model::AppEntry;
use crate::win32::{from_wide_nul, to_wide};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_READONLY, INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE,
};

#[derive(Debug, Clone)]
pub struct RunningAppProcess {
    pub pid: u32,
    pub exe_name: String,
    pub exe_path: Option<PathBuf>,
}

/// Checks if a directory is safe to recursively delete (blocks drive roots, Windows, Users, Program Files roots).
pub fn is_safe_delete_root(dir: &Path) -> bool {
    let norm = dir
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    if norm.len() <= 3 || !dir.is_dir() {
        return false;
    }
    if norm.ends_with(':') {
        return false;
    }
    for env_key in [
        "WINDIR",
        "SYSTEMROOT",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "PROGRAMDATA",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        if let Ok(val) = std::env::var(env_key) {
            if norm == val.trim_end_matches(['\\', '/']).to_ascii_lowercase() {
                return false;
            }
        }
    }
    true
}

/// Clears `FILE_ATTRIBUTE_READONLY` and recursively deletes a folder (native `SimpleDelete`).
pub fn simple_delete_directory(dir: &Path, simulate: bool) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    if !is_safe_delete_root(dir) {
        return Err(format!(
            "Refusing SimpleDelete on protected root directory: {}",
            dir.display()
        ));
    }
    if simulate {
        return Ok(1);
    }
    let mut removed = 0usize;
    delete_recursive(dir, &mut removed)?;
    Ok(removed)
}

fn clear_readonly(path: &Path) {
    let w = to_wide(&path.to_string_lossy());
    unsafe {
        let attrs = GetFileAttributesW(w.as_ptr());
        if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_READONLY) != 0 {
            SetFileAttributesW(w.as_ptr(), attrs & !FILE_ATTRIBUTE_READONLY);
        }
    }
}

fn delete_recursive(path: &Path, removed: &mut usize) -> Result<(), String> {
    clear_readonly(path);
    if path.is_symlink() || !path.is_dir() {
        std::fs::remove_file(path)
            .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        *removed += 1;
        return Ok(());
    }
    let rd = std::fs::read_dir(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    for entry in rd.flatten() {
        delete_recursive(&entry.path(), removed)?;
    }
    clear_readonly(path);
    std::fs::remove_dir(path)
        .map_err(|e| format!("Failed to remove directory {}: {e}", path.display()))?;
    *removed += 1;
    Ok(())
}

fn is_system_process_dir(lower: &str) -> bool {
    let sys_roots = [
        std::env::var("WINDIR").ok(),
        std::env::var("SYSTEMROOT").ok(),
    ];
    for root in sys_roots.into_iter().flatten() {
        let r = root.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if !r.is_empty() && (lower == r || lower.starts_with(&format!("{r}\\"))) {
            return true;
        }
    }
    false
}

fn process_loads_target_module(pid: u32, dirs: &[String], exact_exes: &[String]) -> bool {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return false;
    }
    let mut me: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    me.dwSize = size_of::<MODULEENTRY32W>() as u32;
    let mut matched = false;
    if unsafe { Module32FirstW(snap, &raw mut me) } != 0 {
        loop {
            let mod_path = from_wide_nul(&me.szExePath).to_ascii_lowercase();
            if !mod_path.is_empty()
                && !is_system_process_dir(&mod_path)
                && (dirs.iter().any(|d| mod_path.starts_with(d))
                    || exact_exes.iter().any(|e| e == &mod_path))
            {
                matched = true;
                break;
            }
            if unsafe { Module32NextW(snap, &raw mut me) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    matched
}

/// Enumerates active processes running inside `apps`' installation/uninstaller directories,
/// executables, or loaded DLL modules (`AppUninstaller.GetRelatedProcessIds` parity).
pub fn find_running_processes_for_apps(apps: &[AppEntry]) -> Vec<RunningAppProcess> {
    find_running_processes_for_apps_ex(apps, false)
}

/// Same as `find_running_processes_for_apps`, with explicit `do_not_kill_steam` flag.
pub fn find_running_processes_for_apps_ex(
    apps: &[AppEntry],
    do_not_kill_steam: bool,
) -> Vec<RunningAppProcess> {
    let mut dirs: Vec<String> = Vec::new();
    let mut exact_exes: Vec<String> = Vec::new();
    for app in apps {
        for loc_opt in [&app.install_location, &app.uninstaller_location] {
            if let Some(loc) = loc_opt.as_ref() {
                let s = loc
                    .to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_ascii_lowercase();
                if s.len() > 3 && !is_system_process_dir(&s) && !dirs.iter().any(|d| d == &format!("{s}\\")) {
                    dirs.push(format!("{s}\\"));
                }
            }
        }
        for exe in &app.sorted_executables {
            let lower = exe.to_string_lossy().to_ascii_lowercase();
            if !is_system_process_dir(&lower) && !exact_exes.contains(&lower) {
                exact_exes.push(lower);
            }
        }
    }
    scan_processes_matching(&dirs, &exact_exes, do_not_kill_steam)
}

/// Enumerates running processes or loaded DLL modules under arbitrary filesystem paths
/// (used prior to junk cleanup in `JunkRemoveWindow`).
pub fn find_running_processes_for_paths(paths: &[PathBuf]) -> Vec<RunningAppProcess> {
    let mut dirs: Vec<String> = Vec::new();
    let mut exact_exes: Vec<String> = Vec::new();
    for p in paths {
        let s = p
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase();
        if s.len() <= 3 || is_system_process_dir(&s) {
            continue;
        }
        if p.is_dir() {
            let dir_s = format!("{s}\\");
            if !dirs.contains(&dir_s) {
                dirs.push(dir_s);
            }
        } else if s.ends_with(".exe") || s.ends_with(".dll") {
            if !exact_exes.contains(&s) {
                exact_exes.push(s);
            }
        }
    }
    scan_processes_matching(&dirs, &exact_exes, true)
}

fn scan_processes_matching(
    dirs: &[String],
    exact_exes: &[String],
    do_not_kill_steam: bool,
) -> Vec<RunningAppProcess> {
    if dirs.is_empty() && exact_exes.is_empty() {
        return Vec::new();
    }

    let current_pid = std::process::id();
    let mut out = Vec::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return out;
    }

    let mut pe: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    if unsafe { Process32FirstW(snap, &raw mut pe) } != 0 {
        loop {
            let pid = pe.th32ProcessID;
            if pid > 4 && pid != current_pid {
                let exe_name = from_wide_nul(&pe.szExeFile);
                if !(do_not_kill_steam && exe_name.eq_ignore_ascii_case("steam.exe")) {
                    let exe_path = query_process_image_path(pid);
                    let direct_hit = exe_path.as_ref().is_some_and(|p| {
                        let lower = p.to_string_lossy().to_ascii_lowercase();
                        !is_system_process_dir(&lower)
                            && (dirs.iter().any(|d| lower.starts_with(d))
                                || exact_exes.iter().any(|e| e == &lower))
                    });
                    if direct_hit || process_loads_target_module(pid, dirs, exact_exes) {
                        out.push(RunningAppProcess {
                            pid,
                            exe_name,
                            exe_path,
                        });
                    }
                }
            }
            if unsafe { Process32NextW(snap, &raw mut pe) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snap);
    }
    out
}

pub fn terminate_single_process(pid: u32) -> bool {
    terminate_processes(&[pid]) == 1
}

pub fn terminate_processes(pids: &[u32]) -> usize {
    let mut killed = 0usize;
    for &pid in pids {
        let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
        if !h.is_null() {
            if unsafe { TerminateProcess(h, 1) } != 0 {
                killed += 1;
            }
            unsafe {
                CloseHandle(h);
            }
        }
    }
    killed
}

pub fn query_process_image_path(pid: u32) -> Option<PathBuf> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) };
    unsafe {
        CloseHandle(h);
    }
    if ok == 0 || len == 0 {
        None
    } else {
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}
