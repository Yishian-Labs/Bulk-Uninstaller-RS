//! Native in-process WinRT `PackageManager` discovery for Microsoft Store / UWP apps.
//! Replaces BCUninstaller's out-of-process `StoreAppHelper.exe`.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{extract_icon_bmp, resolve_indirect_string, unix_secs_to_ymd};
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

fn extract_xml_attr(xml: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = xml.find(&needle)? + needle.len();
    let end = xml[start..].find('"')? + start;
    let val = xml[start..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

fn is_valid_icon_image(bytes: &[u8]) -> bool {
    if bytes.len() < 128 {
        return false;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w <= 2 || h <= 2 {
            return false;
        }
    }
    true
}

fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///")?;
    let mut decoded = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    decoded.push(val as char);
                    i += 3;
                    continue;
                }
            }
        }
        decoded.push(if bytes[i] == b'/' {
            '\\'
        } else {
            bytes[i] as char
        });
        i += 1;
    }
    let p = PathBuf::from(decoded);
    p.is_file().then_some(p)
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
        candidates.push(parent.join(format!("{stem}.scale-400.{ext}")));
        candidates.push(parent.join(format!("{stem}.targetsize-48.{ext}")));
        candidates.push(parent.join(format!("{stem}.targetsize-32.{ext}")));
        candidates.push(parent.join(format!("{stem}.targetsize-24.{ext}")));
        candidates.push(parent.join("en-us").join(format!("{stem}.{ext}")));
    }
    for cand in candidates {
        if cand.is_file() {
            if let Ok(bytes) = std::fs::read(&cand) {
                if is_valid_icon_image(&bytes) {
                    return Some((cand, bytes));
                }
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
        let is_developer = sig_kind == Some(PackageSignatureKind::Developer);
        let is_store_signed = sig_kind == Some(PackageSignatureKind::Store);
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

        let effective_path = pkg
            .EffectivePath()
            .ok()
            .map(|s| PathBuf::from(s.to_string()))
            .filter(|p| p.is_dir());
        let external_path = pkg
            .EffectiveExternalPath()
            .ok()
            .map(|s| PathBuf::from(s.to_string()))
            .filter(|p| p.is_dir());

        let logo_rel = manifest_xml
            .as_deref()
            .and_then(|x| extract_xml_tag(x, "Logo"));

        // 1. Check WinRT resolved Logo URI (handles split scale packages + external locations)
        let mut icon_hit: Option<(PathBuf, Vec<u8>)> = pkg
            .Logo()
            .ok()
            .and_then(|u| u.AbsoluteUri().ok())
            .and_then(|s| file_uri_to_path(&s.to_string()))
            .and_then(|p| {
                let bytes = std::fs::read(&p).ok()?;
                is_valid_icon_image(&bytes).then_some((p, bytes))
            });

        // 2. Probe external, effective, and installed paths with <Logo>
        if icon_hit.is_none() {
            if let Some(rel) = logo_rel.as_deref() {
                for dir in external_path
                    .iter()
                    .chain(effective_path.iter())
                    .chain(install_path.iter())
                {
                    if let Some(hit) = find_logo_bytes(dir, Some(rel)) {
                        icon_hit = Some(hit);
                        break;
                    }
                }
            }
        }

        // 3. Sparse MSIX fallback: check <Application Executable="..."> inside external/parent folder (e.g. Zed.exe)
        if icon_hit.is_none() {
            if let Some(exe_rel) = manifest_xml
                .as_deref()
                .and_then(|x| extract_xml_attr(x, "Executable"))
            {
                let mut exe_cands = Vec::new();
                for base in external_path.iter().chain(effective_path.iter()) {
                    exe_cands.push(base.join(&exe_rel));
                    if let Some(parent) = base.parent() {
                        exe_cands.push(parent.join(&exe_rel));
                    }
                }
                if pkg_name.starts_with("Microsoft.OneDrive") {
                    if let Some(pf) = std::env::var_os("ProgramFiles") {
                        let od = PathBuf::from(pf).join("Microsoft OneDrive");
                        exe_cands.push(od.join("OneDrive.exe"));
                        exe_cands.push(od.join("OneDrive.App.exe"));
                    }
                }
                for cand in exe_cands {
                    if cand.is_file() {
                        if let Some(bytes) = extract_icon_bmp(&cand, 0) {
                            icon_hit = Some((cand, bytes));
                            break;
                        }
                    }
                }
            }
        }

        let (display_icon, icon_bytes) = match icon_hit {
            Some((p, bytes)) => (Some(p.to_string_lossy().to_string()), Some(bytes)),
            None => (None, None),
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
            certificate: if is_protected || is_store_signed {
                CertificateStatus::Verified
            } else if is_developer {
                CertificateStatus::Unverified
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rejects_dummy_1x1_png_and_extracts_xml_attr() {
        let mut dummy_1x1 = vec![0u8; 140];
        dummy_1x1[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        dummy_1x1[16..20].copy_from_slice(&1u32.to_be_bytes());
        dummy_1x1[20..24].copy_from_slice(&1u32.to_be_bytes());
        assert!(!is_valid_icon_image(&dummy_1x1));

        let mut real_png = dummy_1x1.clone();
        real_png[16..20].copy_from_slice(&48u32.to_be_bytes());
        real_png[20..24].copy_from_slice(&48u32.to_be_bytes());
        assert!(is_valid_icon_image(&real_png));

        let xml = r#"<Application Id="Zed" Executable="Zed.exe" />"#;
        assert_eq!(extract_xml_attr(xml, "Executable").as_deref(), Some("Zed.exe"));
    }
}
