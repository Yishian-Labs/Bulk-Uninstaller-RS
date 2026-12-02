//! Windows Optional Features discovery matching BCU `WindowsFeatureFactory`
//! (`Win32_OptionalFeature` friendly Caption + Dism.exe fallback, with `system_component = false`).

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::{BSTR, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_BSTR};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000 | 0x0000_4000;

fn wbem_prop_str(obj: &IWbemClassObject, prop: &str) -> Option<String> {
    let mut val = VARIANT::default();
    let prop_w = HSTRING::from(prop);
    if unsafe { obj.Get(&prop_w, 0, &mut val, None, None) }.is_err() {
        return None;
    }
    let out = unsafe {
        let raw = &val.Anonymous.Anonymous;
        if raw.vt == VT_BSTR {
            let s = raw.Anonymous.bstrVal.to_string();
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        } else {
            None
        }
    };
    unsafe {
        let _ = VariantClear(&mut val);
    }
    out
}

fn query_wmi_features() -> Vec<(String, String, Option<String>)> {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = com_hr.is_ok();

    let result = (|| -> windows::core::Result<Vec<(String, String, Option<String>)>> {
        let locator: IWbemLocator =
            unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)? };
        let services = unsafe {
            locator.ConnectServer(
                &BSTR::from(r"ROOT\CIMV2"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )?
        };
        unsafe {
            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
        }
        let enumerator = unsafe {
            services.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(
                    "SELECT Name, Caption, Description FROM Win32_OptionalFeature WHERE InstallState = 1",
                ),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?
        };

        let mut rows = Vec::new();
        loop {
            let mut objs: [Option<IWbemClassObject>; 16] = Default::default();
            let mut returned = 0u32;
            let _ = unsafe { enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned) };
            if returned == 0 {
                break;
            }
            for item in objs.into_iter().take(returned as usize).flatten() {
                let Some(name) = wbem_prop_str(&item, "Name") else {
                    continue;
                };
                let caption = wbem_prop_str(&item, "Caption").unwrap_or_else(|| name.clone());
                let desc = wbem_prop_str(&item, "Description")
                    .map(|d| d.replace(['\r', '\n'], " "));
                rows.push((name, caption, desc));
            }
        }
        Ok(rows)
    })();

    if should_uninit {
        unsafe {
            CoUninitialize();
        }
    }

    result.unwrap_or_default()
}

fn query_dism_fallback() -> Vec<(String, String, Option<String>)> {
    let Ok(output) = Command::new("Dism.exe")
        .args(["/online", "/get-features", "/format:table"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut rows = Vec::new();
    for line in stdout.lines() {
        let Some((left, right)) = line.split_once('|') else {
            continue;
        };
        let feature_name = left.trim();
        let state = right.trim();
        if feature_name.is_empty()
            || feature_name.eq_ignore_ascii_case("Feature Name")
            || feature_name.starts_with('-')
            || !state.eq_ignore_ascii_case("Enabled")
        {
            continue;
        }
        rows.push((feature_name.to_string(), feature_name.to_string(), None));
    }
    rows
}

pub fn discover_windows_features() -> Vec<AppEntry> {
    let rows = {
        let wmi = query_wmi_features();
        if wmi.is_empty() {
            query_dism_fallback()
        } else {
            wmi
        }
    };

    rows.into_iter()
        .map(|(feature_name, display_name, desc)| {
            let loud = format!(
                "Dism.exe /norestart /online /disable-feature /featurename:\"{feature_name}\""
            );
            let quiet = format!(
                "Dism.exe /norestart /quiet /online /disable-feature /featurename:\"{feature_name}\""
            );

            AppEntry {
                id: format!("WinFeature::{feature_name}"),
                raw_display_name: Some(display_name.clone()),
                display_name,
                publisher: "Microsoft Corporation".to_string(),
                display_version: String::new(),
                install_date: None,
                estimated_size_kb: 0,
                install_location: None,
                install_source: None,
                uninstall_string: Some(loud),
                quiet_uninstall_string: Some(quiet),
                uninstaller_full_filename: None,
                uninstaller_location: None,
                modify_path: None,
                display_icon: None,
                about_url: None,
                comment: desc,
                custom_note: None,
                parent_key_name: None,
                registry_key_name: Some(feature_name.clone()),
                registry_path: None,
                bundle_provider_key: None,
                rating_id: Some(format!("WindowsFeature_{feature_name}")),
                uninstaller_kind: UninstallerType::WindowsFeature,
                discovery_source: DiscoverySource::WindowsFeature,
                is_64_bit: MachineType::Unknown,
                certificate: CertificateStatus::Verified,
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
                sorted_executables: Vec::new(),
                additional_junk_paths: Vec::new(),
                icon_bytes: None,
            }
        })
        .collect()
}
