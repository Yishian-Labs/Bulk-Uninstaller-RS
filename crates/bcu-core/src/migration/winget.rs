//! WinGet matching & silent installation helpers for migration bundles,
//! sharing `export_winget_packages` with `bcu_core::discovery::winget`.

pub use crate::discovery::winget::{export_winget_packages, WingetInstalledPkg};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000 | 0x0000_4000;

/// Checks if `winget.exe` is available on the system.
pub fn is_winget_available() -> bool {
    Command::new("winget.exe")
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Builds a normalized lookup table from WinGet package IDs to match Registry apps.
pub fn build_winget_lookup(pkgs: &[WingetInstalledPkg]) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(pkgs.len() * 2);
    for p in pkgs {
        let norm_disp = norm_key(&p.display_name);
        if norm_disp.len() >= 3 {
            map.entry(norm_disp).or_insert_with(|| p.package_id.clone());
        }
        let norm_id = norm_key(&p.package_id);
        if norm_id.len() >= 3 {
            map.entry(norm_id).or_insert_with(|| p.package_id.clone());
        }
    }
    map
}

pub fn norm_key(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Installs the latest version of a package silently via `winget install`.
/// If `location` is provided and the installer rejects `--location`, automatically
/// retries with the default path so the installation still succeeds.
pub fn install_winget_silent(package_id: &str, location: Option<&Path>) -> Result<(), String> {
    let run_winget = |loc: Option<&Path>| -> Result<(), (i32, String)> {
        let mut cmd = Command::new("winget.exe");
        cmd.args([
            "install",
            "--id",
            package_id,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ]);
        if let Some(dir) = loc {
            cmd.arg("--location").arg(dir);
        }
        cmd.creation_flags(CREATE_NO_WINDOW);
        let out = cmd.output().map_err(|e| (-1, e.to_string()))?;
        if out.status.success() {
            return Ok(());
        }
        let code = out.status.code().unwrap_or(-1);
        // WinGet exit code -1978335189 (0x8A15002B) = UPDATE_NOT_APPLICABLE / already installed newer
        // WinGet exit code -1978335135 (0x8A150061) = ALREADY_INSTALLED
        if code == -1978335189 || code == -1978335135 {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else {
            stdout
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("winget failed")
                .trim()
                .to_string()
        };
        Err((code, msg))
    };

    match run_winget(location) {
        Ok(()) => Ok(()),
        Err((_code, _msg)) if location.is_some() => {
            // Many installers reject --location; fall back to default path.
            run_winget(None).map_err(|(c, m)| format!("exit {c}: {m}"))
        }
        Err((c, m)) => Err(format!("exit {c}: {m}")),
    }
}
