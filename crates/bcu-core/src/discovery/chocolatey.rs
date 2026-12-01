//! Native in-process Chocolatey discovery reading `%ChocolateyInstall%\lib\*` `.nuspec` files
//! directly without spawning `choco.exe`.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::format_file_creation_date;
use std::path::PathBuf;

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

fn find_choco_root() -> Option<PathBuf> {
    if let Some(env_dir) = std::env::var_os("ChocolateyInstall") {
        let p = PathBuf::from(env_dir);
        if p.join("lib").is_dir() {
            return Some(p);
        }
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        let p = PathBuf::from(pd).join("chocolatey");
        if p.join("lib").is_dir() {
            return Some(p);
        }
    }
    None
}

pub fn discover_chocolatey_apps() -> Vec<AppEntry> {
    let Some(root) = find_choco_root() else {
        return Vec::new();
    };
    let lib_dir = root.join("lib");
    let choco_exe = root.join("bin").join("choco.exe");
    let Ok(rd) = std::fs::read_dir(&lib_dir) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for entry in rd.flatten() {
        let pkg_dir = entry.path();
        if !pkg_dir.is_dir() {
            continue;
        }
        let Some(folder_name) = pkg_dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if folder_name.starts_with('.') {
            continue;
        }

        let nuspec_path = std::fs::read_dir(&pkg_dir).ok().and_then(|it| {
            it.flatten().map(|e| e.path()).find(|p| {
                p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("nuspec"))
            })
        });

        let xml = nuspec_path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();

        let id = extract_xml_tag(&xml, "id").unwrap_or_else(|| folder_name.to_string());
        let title = extract_xml_tag(&xml, "title").unwrap_or_else(|| id.clone());
        let version = extract_xml_tag(&xml, "version").unwrap_or_default();
        let authors = extract_xml_tag(&xml, "authors").unwrap_or_default();
        let project_url = extract_xml_tag(&xml, "projectUrl");
        let summary = extract_xml_tag(&xml, "summary")
            .or_else(|| extract_xml_tag(&xml, "description"));

        let choco_cmd = choco_exe.is_file().then(|| {
            format!(
                "\"{}\" uninstall {id} -y -r",
                choco_exe.to_string_lossy()
            )
        });

        out.push(AppEntry {
            id: format!("Chocolatey::{id}"),
            raw_display_name: Some(title.clone()),
            display_name: title,
            publisher: authors,
            display_version: version,
            install_date: format_file_creation_date(&pkg_dir),
            estimated_size_kb: 0,
            install_location: Some(pkg_dir.clone()),
            install_source: Some(lib_dir.clone()),
            uninstall_string: choco_cmd.clone(),
            quiet_uninstall_string: choco_cmd,
            uninstaller_full_filename: choco_exe.is_file().then_some(choco_exe.clone()),
            uninstaller_location: Some(root.join("bin")),
            modify_path: None,
            display_icon: None,
            about_url: project_url,
            comment: summary,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some(format!("Choco {id}")),
            registry_path: None,
            bundle_provider_key: None,
            rating_id: Some(format!("Choco {id}")),
            uninstaller_kind: UninstallerType::Chocolatey,
            discovery_source: DiscoverySource::Chocolatey,
            is_64_bit: MachineType::Unknown,
            certificate: CertificateStatus::Unknown,
            certificate_info: None,
            system_component: false,
            is_protected: false,
            is_registered: false,
            is_orphaned: false,
            is_update: false,
            is_script_tweak: false,
            is_valid: true,
            is_web_browser: false,
            has_startups: false,
            sorted_executables: Vec::new(),
            additional_junk_paths: vec![pkg_dir],
            icon_bytes: None,
        });
    }

    out
}
