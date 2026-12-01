//! Native in-process Windows Update Agent (WUA COM) discovery.
//! Replaces BCUninstaller's out-of-process `WinUpdateHelper.exe`.

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use windows::core::BSTR;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};

pub fn discover_windows_updates() -> Vec<AppEntry> {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = com_hr.is_ok();
    let res = discover_windows_updates_inner();
    if should_uninit {
        unsafe {
            CoUninitialize();
        }
    }
    res
}

fn discover_windows_updates_inner() -> Vec<AppEntry> {
    let Ok(session): windows::core::Result<IUpdateSession> =
        (unsafe { CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER) })
    else {
        return Vec::new();
    };
    let Ok(searcher) = (unsafe { session.CreateUpdateSearcher() }) else {
        return Vec::new();
    };
    let criteria = BSTR::from("IsInstalled=1 and IsPresent=1 and Type='Software'");
    let Ok(result) = (unsafe { searcher.Search(&criteria) }) else {
        return Vec::new();
    };
    let Ok(updates) = (unsafe { result.Updates() }) else {
        return Vec::new();
    };
    let Ok(count) = (unsafe { updates.Count() }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for idx in 0..count {
        let Ok(update) = (unsafe { updates.get_Item(idx) }) else {
            continue;
        };
        let title = unsafe { update.Title() }
            .map(|b| b.to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let identity = unsafe { update.Identity() }.ok();
        let update_id = identity
            .as_ref()
            .and_then(|id| unsafe { id.UpdateID() }.ok())
            .map(|b| b.to_string())
            .unwrap_or_else(|| title.clone());
        let revision = identity
            .as_ref()
            .and_then(|id| unsafe { id.RevisionNumber() }.ok())
            .map(|r| r.to_string())
            .unwrap_or_default();
        let is_uninstallable = unsafe { update.IsUninstallable() }
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let support_url = unsafe { update.SupportUrl() }
            .ok()
            .map(|b| b.to_string())
            .filter(|s| !s.is_empty());
        let min_size_kb = unsafe { update.MinDownloadSize() }
            .ok()
            .map(|d| unsafe { d.Anonymous2.Lo64 } / 1024)
            .unwrap_or(0);

        out.push(AppEntry {
            id: format!("WinUpdate::{update_id}"),
            raw_display_name: Some(title.clone()),
            display_name: title,
            publisher: "Microsoft Corporation".to_string(),
            display_version: revision,
            install_date: None,
            estimated_size_kb: min_size_kb,
            install_location: None,
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: support_url,
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some(update_id.clone()),
            registry_path: None,
            bundle_provider_key: Some(update_id.clone()),
            rating_id: Some(update_id),
            uninstaller_kind: UninstallerType::WindowsUpdate,
            discovery_source: DiscoverySource::WindowsUpdate,
            is_64_bit: MachineType::Unknown,
            certificate: CertificateStatus::Verified,
            certificate_info: None,
            system_component: true,
            is_protected: !is_uninstallable,
            is_registered: true,
            is_orphaned: false,
            is_update: true,
            is_script_tweak: false,
            is_valid: true,
            is_web_browser: false,
            has_startups: false,
            sorted_executables: Vec::new(),
            additional_junk_paths: Vec::new(),
            icon_bytes: None,
        });
    }
    out
}
