//! Native in-process WinRT `PackageManager` discovery for Microsoft Store / UWP apps.
//! Replaces BCUninstaller's out-of-process `StoreAppHelper.exe`.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{resolve_indirect_string, unix_secs_to_ymd};
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::ApplicationModel::PackageSignatureKind;
use windows::Management::Deployment::{PackageManager, PackageTypes};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let val = xml[start..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn find_logo_bytes(install_dir: &Path, logo_rel: Option<&str>) -> Option<(PathBuf, Vec<u8>)> {
    let rel = logo_rel?;
    let clean_rel = rel.trim_start_matches(['/', '\\']).replace('/', "\\");
    let direct = install_dir.join(&clean_rel);
    let mut candidates = vec![direct.clone()];
    if let (Some(parent), Some(stem), Some(ext)) = (
        direct.parent(),
        direct.file_stem().and_then(|s| s.to_str()),
        direct.extension().and_then(|s| s.to_str()),
    ) {
        candidates.push(parent.join(format!("{stem}.scale-100.{ext}")));
        candidates.push(parent.join(format!("{stem}.scale-125.{ext}")));
        candidates.push(parent.join(format!("{stem}.scale-150.{ext}")));
        candidates.push(parent.join(format!("{stem}.scale-200.{ext}")));
        candidates.push(parent.join("en-us").join(format!("{stem}.{ext}")));
    }
    for cand in candidates {
        if cand.is_file() {
            if let Ok(bytes) = std::fs::read(&cand) {
                return Some((cand, bytes));
            }
        }
    }
    None
}

pub fn discover_store_apps() -> Vec<AppEntry> {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = com_hr.is_ok();

    let result = discover_store_apps_inner();

    if should_uninit {
        unsafe {
            CoUninitialize();
        }
    }
    result
}

fn discover_store_apps_inner() -> Vec<AppEntry> {
    let Ok(pm) = PackageManager::new() else {
        return Vec::new();
    };
    let Ok(packages) =
        pm.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)
    else {
        return Vec::new();
    };

    let windir_lc = std::env::var_os("WINDIR")
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| r"c:\windows".to_string());

    let mut out = Vec::new();
    for pkg in packages {
        if let Ok(status) = pkg.Status() {
            if status.Disabled().unwrap_or(false) || status.NotAvailable().unwrap_or(false) {
                continue;
            }
        }

        let Ok(id) = pkg.Id() else {
            continue;
        };
        let full_name = id.FullName().map(|s| s.to_string()).unwrap_or_default();
        if full_name.is_empty() {
            continue;
        }
        let pkg_name = id.Name().map(|s| s.to_string()).unwrap_or_default();
        let publisher_id = id.PublisherId().map(|s| s.to_string()).unwrap_or_default();
        let version = id
            .Version()
            .map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision))
            .unwrap_or_default();
        let fn_lc = full_name.to_ascii_lowercase();
        let arch = if fn_lc.contains("_x64_") {
            MachineType::X64
        } else if fn_lc.contains("_x86_") {
            MachineType::X86
        } else if fn_lc.contains("_arm64_") {
            MachineType::Arm64
        } else {
            MachineType::Unknown
        };

        let install_path = pkg
            .InstalledPath()
            .ok()
            .map(|s| PathBuf::from(s.to_string()))
            .filter(|p| p.is_dir());

        let manifest_xml = install_path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p.join("AppxManifest.xml")).ok());

        let mut display_name = pkg
            .DisplayName()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                manifest_xml
                    .as_deref()
                    .and_then(|x| extract_xml_tag(x, "DisplayName"))
            })
            .unwrap_or_else(|| pkg_name.clone());

        if display_name.starts_with("ms-resource:") {
            let indirect = format!("@{{{full_name}?{display_name}}}");
            let resolved = resolve_indirect_string(&indirect);
            if !resolved.starts_with('@') {
                display_name = resolved;
            } else {
                display_name = pkg_name.clone();
            }
        } else if display_name.starts_with('@') {
            display_name = resolve_indirect_string(&display_name);
        }

        let mut publisher = pkg
            .PublisherDisplayName()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                manifest_xml
                    .as_deref()
                    .and_then(|x| extract_xml_tag(x, "PublisherDisplayName"))
            })
            .unwrap_or_else(|| publisher_id.clone());

        if publisher.starts_with("ms-resource:") {
            let indirect = format!("@{{{full_name}?{publisher}}}");
            let resolved = resolve_indirect_string(&indirect);
            if !resolved.starts_with('@') {
                publisher = resolved;
            }
        }

        let sig_kind = pkg.SignatureKind().ok();
        let is_protected = sig_kind == Some(PackageSignatureKind::System);
        let in_windir = install_path
            .as_deref()
            .is_some_and(|p| p.to_string_lossy().to_ascii_lowercase().starts_with(&windir_lc));
        let system_component = is_protected || in_windir;

        let install_date = pkg.InstalledDate().ok().and_then(|dt| {
            // WinRT DateTime.UniversalTime is 100-ns intervals since 1601-01-01
            let unix = (dt.UniversalTime / 10_000_000) - 11_644_473_600;
            if unix > 0 {
                Some(unix_secs_to_ymd(unix))
            } else {
                None
            }
        });

        let logo_rel = manifest_xml
            .as_deref()
            .and_then(|x| extract_xml_tag(x, "Logo"));
        let (display_icon, icon_bytes) = match (install_path.as_deref(), logo_rel.as_deref()) {
            (Some(dir), Some(rel)) => match find_logo_bytes(dir, Some(rel)) {
                Some((p, bytes)) => (Some(p.to_string_lossy().to_string()), Some(bytes)),
                None => (None, None),
            },
            _ => (None, None),
        };

        let rating_id = full_name
            .split('_')
            .next()
            .unwrap_or(&full_name)
            .to_string();

        let uninstall_cmd = format!(
            "powershell.exe -NoProfile -Command \"Remove-AppxPackage -Package '{full_name}' -Confirm:$false\""
        );

        out.push(AppEntry {
            id: format!("StoreApp::{full_name}"),
            raw_display_name: Some(display_name.clone()),
            display_name,
            publisher,
            display_version: version,
            install_date,
            estimated_size_kb: 0,
            install_location: install_path,
            install_source: None,
            uninstall_string: Some(uninstall_cmd.clone()),
            quiet_uninstall_string: Some(uninstall_cmd),
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon,
            about_url: None,
            comment: Some(full_name.clone()),
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some(full_name),
            registry_path: None,
            bundle_provider_key: None,
            rating_id: Some(rating_id),
            uninstaller_kind: UninstallerType::StoreApp,
            discovery_source: DiscoverySource::StoreApp,
            is_64_bit: arch,
            certificate: if is_protected {
                CertificateStatus::Verified
            } else {
                CertificateStatus::Unknown
            },
            certificate_info: None,
            system_component,
            is_protected,
            is_registered: true,
            is_orphaned: false,
            is_update: false,
            is_script_tweak: false,
            is_valid: true,
            is_web_browser: false,
            has_startups: false,
            sorted_executables: Vec::new(),
            additional_junk_paths: Vec::new(),
            icon_bytes,
        });
    }

    out
}
