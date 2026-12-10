//! Built-in Windows Registry tweak detection (equivalent to BCUninstaller's `ScriptHelper`).

use crate::model::{
    AppEntry, CertificateStatus, DiscoverySource, MachineType, UninstallerType,
};
use crate::win32::{enum_reg_subkeys, read_reg_values_map, RegHive, RegView};

#[derive(Clone, Copy)]
enum TweakKind {
    /// Any of `(hive, subkey, value_name, expected_dword)` matches.
    AnyDwordEq(&'static [(RegHive, &'static str, &'static str, u32)]),
    /// JPEG compression is enabled (< 100 or absent when checked, or explicit dword < 100).
    DwordLt {
        hive: RegHive,
        subkey: &'static str,
        value_name: &'static str,
        threshold: u32,
    },
    /// Any `NameSpace\{GUID}` subkey exists in 64-bit or 32-bit HKLM Explorer MyComputer NameSpace.
    ExplorerNamespace(&'static [&'static str]),
}

struct TweakDef {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    reg_path: &'static str,
    uninstall_cmd: &'static str,
    kind: TweakKind,
}

const TWEAKS: &[TweakDef] = &[
    TweakDef {
        id: "Tweak-EasyAccessKeyboardShortcuts",
        name: "Easy Access Keyboard Shortcuts",
        description: "StickyKeys / FilterKeys / ToggleKeys accessibility keyboard shortcuts",
        reg_path: r"HKEY_CURRENT_USER\Control Panel\Accessibility\StickyKeys",
        uninstall_cmd: r#"cmd.exe /c reg add "HKCU\Control Panel\Accessibility\StickyKeys" /v Flags /t REG_SZ /d 506 /f & reg add "HKCU\Control Panel\Accessibility\Keyboard Response" /v Flags /t REG_SZ /d 122 /f & reg add "HKCU\Control Panel\Accessibility\ToggleKeys" /v Flags /t REG_SZ /d 58 /f"#,
        kind: TweakKind::AnyDwordEq(&[
            (RegHive::CurrentUser, r"Control Panel\Accessibility\StickyKeys", "Flags", 510),
            (RegHive::CurrentUser, r"Control Panel\Accessibility\Keyboard Response", "Flags", 126),
            (RegHive::CurrentUser, r"Control Panel\Accessibility\ToggleKeys", "Flags", 62),
        ]),
    },
    TweakDef {
        id: "Tweak-SubscribedContentAutoInstallSuggestedApps",
        name: "Subscribed content (Auto-install suggested apps)",
        description: "Windows ContentDeliveryManager automatic suggested apps",
        reg_path: r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        uninstall_cmd: r#"cmd.exe /c reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager" /v SilentInstalledAppsEnabled /t REG_DWORD /d 0 /f & reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager" /v SubscribedContent-338388Enabled /t REG_DWORD /d 0 /f"#,
        kind: TweakKind::AnyDwordEq(&[
            (RegHive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager", "SilentInstalledAppsEnabled", 1),
            (RegHive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager", "SubscribedContent-338388Enabled", 1),
        ]),
    },
    TweakDef {
        id: "Tweak-DecreasedWallpaperQualityHighCompression",
        name: "Decreased Wallpaper quality (high compression)",
        description: "JPEGImportQuality < 100",
        reg_path: r"HKEY_CURRENT_USER\Control Panel\Desktop",
        uninstall_cmd: r#"cmd.exe /c reg add "HKCU\Control Panel\Desktop" /v JPEGImportQuality /t REG_DWORD /d 100 /f"#,
        kind: TweakKind::DwordLt {
            hive: RegHive::CurrentUser,
            subkey: r"Control Panel\Desktop",
            value_name: "JPEGImportQuality",
            threshold: 100,
        },
    },
    TweakDef {
        id: "Tweak-MouseAcceleration",
        name: "Mouse Acceleration",
        description: "Enhanced pointer precision (MouseSpeed = 1)",
        reg_path: r"HKEY_CURRENT_USER\Control Panel\Mouse",
        uninstall_cmd: r#"cmd.exe /c reg add "HKCU\Control Panel\Mouse" /v MouseSpeed /t REG_SZ /d 0 /f & reg add "HKCU\Control Panel\Mouse" /v MouseThreshold1 /t REG_SZ /d 0 /f & reg add "HKCU\Control Panel\Mouse" /v MouseThreshold2 /t REG_SZ /d 0 /f"#,
        kind: TweakKind::AnyDwordEq(&[(
            RegHive::CurrentUser,
            r"Control Panel\Mouse",
            "MouseSpeed",
            1,
        )]),
    },
    TweakDef {
        id: "Tweak-ShowingDesktopUnderThisPC",
        name: "Showing Desktop under This PC",
        description: "Explorer This PC Desktop namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}" /f"#,
        kind: TweakKind::ExplorerNamespace(&["{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}"]),
    },
    TweakDef {
        id: "Tweak-ShowingDocumentsUnderThisPC",
        name: "Showing Documents under This PC",
        description: "Explorer This PC Documents namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{d3162b92-9365-467a-956b-92703aca08af}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{d3162b92-9365-467a-956b-92703aca08af}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{d3162b92-9365-467a-956b-92703aca08af}" /f & reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{A8CDFF1C-4878-43be-B5FD-F8091C1C60D0}" /f"#,
        kind: TweakKind::ExplorerNamespace(&[
            "{d3162b92-9365-467a-956b-92703aca08af}",
            "{A8CDFF1C-4878-43be-B5FD-F8091C1C60D0}",
        ]),
    },
    TweakDef {
        id: "Tweak-ShowingDownloadsUnderThisPC",
        name: "Showing Downloads under This PC",
        description: "Explorer This PC Downloads namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{088e3905-0323-4b02-9826-5d99428e115f}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{088e3905-0323-4b02-9826-5d99428e115f}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{088e3905-0323-4b02-9826-5d99428e115f}" /f & reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{374DE290-123F-4565-9164-39C4925E467B}" /f"#,
        kind: TweakKind::ExplorerNamespace(&[
            "{088e3905-0323-4b02-9826-5d99428e115f}",
            "{374DE290-123F-4565-9164-39C4925E467B}",
        ]),
    },
    TweakDef {
        id: "Tweak-ShowingMusicUnderThisPC",
        name: "Showing Music under This PC",
        description: "Explorer This PC Music namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{3dfdf296-dbec-4fb4-81d1-6a3438bcf4de}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{3dfdf296-dbec-4fb4-81d1-6a3438bcf4de}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{3dfdf296-dbec-4fb4-81d1-6a3438bcf4de}" /f & reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{1CF1260C-4DD0-4ebb-811F-33C572699FDE}" /f"#,
        kind: TweakKind::ExplorerNamespace(&[
            "{3dfdf296-dbec-4fb4-81d1-6a3438bcf4de}",
            "{1CF1260C-4DD0-4ebb-811F-33C572699FDE}",
        ]),
    },
    TweakDef {
        id: "Tweak-ShowingPicturesUnderThisPC",
        name: "Showing Pictures under This PC",
        description: "Explorer This PC Pictures namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{24ad3ad4-a569-4530-98e1-ab02f9417aa8}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{24ad3ad4-a569-4530-98e1-ab02f9417aa8}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{24ad3ad4-a569-4530-98e1-ab02f9417aa8}" /f & reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{3ADD1653-EB32-4cb0-BBD7-DFA0ABB5ACCA}" /f"#,
        kind: TweakKind::ExplorerNamespace(&[
            "{24ad3ad4-a569-4530-98e1-ab02f9417aa8}",
            "{3ADD1653-EB32-4cb0-BBD7-DFA0ABB5ACCA}",
        ]),
    },
    TweakDef {
        id: "Tweak-ShowingVideosUnderThisPC",
        name: "Showing Videos under This PC",
        description: "Explorer This PC Videos namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{f86fa3ab-70d2-4fc7-9c99-fcbf05467f3a}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{f86fa3ab-70d2-4fc7-9c99-fcbf05467f3a}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{f86fa3ab-70d2-4fc7-9c99-fcbf05467f3a}" /f & reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{A0953C92-50DC-43bf-BE83-3742FED03C9C}" /f"#,
        kind: TweakKind::ExplorerNamespace(&[
            "{f86fa3ab-70d2-4fc7-9c99-fcbf05467f3a}",
            "{A0953C92-50DC-43bf-BE83-3742FED03C9C}",
        ]),
    },
    TweakDef {
        id: "Tweak-Showing3DObjectsUnderThisPC",
        name: "Showing 3D Objects under This PC",
        description: "Explorer This PC 3D Objects namespace key",
        reg_path: r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}",
        uninstall_cmd: r#"cmd.exe /c reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}" /f & reg delete "HKLM\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}" /f"#,
        kind: TweakKind::ExplorerNamespace(&["{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}"]),
    },
];

fn read_dword_or_sz_num(hive: RegHive, subkey: &str, value_name: &str) -> Option<u32> {
    let vals = read_reg_values_map(hive, subkey, RegView::Default)?;
    let (_, val) = vals.get(&value_name.to_ascii_lowercase())?;
    val.as_u32().or_else(|| {
        if let crate::win32::RegValue::String(s) = val {
            s.trim().parse::<u32>().ok()
        } else {
            None
        }
    })
}

pub fn discover_script_tweaks() -> Vec<AppEntry> {
    const NAMESPACE_ROOT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace";
    let ns64 = enum_reg_subkeys(RegHive::LocalMachine, NAMESPACE_ROOT, RegView::Key64);
    let ns32 = enum_reg_subkeys(RegHive::LocalMachine, NAMESPACE_ROOT, RegView::Key32);

    let mut out = Vec::new();
    for t in TWEAKS {
        let is_active = match t.kind {
            TweakKind::AnyDwordEq(checks) => checks.iter().any(|&(hive, subkey, vname, expected)| {
                read_dword_or_sz_num(hive, subkey, vname) == Some(expected)
            }),
            TweakKind::DwordLt {
                hive,
                subkey,
                value_name,
                threshold,
            } => read_dword_or_sz_num(hive, subkey, value_name).map_or(true, |v| v < threshold),
            TweakKind::ExplorerNamespace(guids) => guids.iter().any(|g| {
                ns64.iter().any(|s| s.eq_ignore_ascii_case(g))
                    || ns32.iter().any(|s| s.eq_ignore_ascii_case(g))
            }),
        };
        if !is_active {
            continue;
        }

        out.push(AppEntry {
            id: format!("Tweak::{}", t.id),
            raw_display_name: Some(t.name.to_string()),
            display_name: t.name.to_string(),
            publisher: "Microsoft Corporation".to_string(),
            display_version: String::new(),
            install_date: None,
            estimated_size_kb: 0,
            install_location: None,
            install_source: None,
            uninstall_string: Some(t.uninstall_cmd.to_string()),
            quiet_uninstall_string: Some(t.uninstall_cmd.to_string()),
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: Some(t.description.to_string()),
            custom_note: None,
            parent_key_name: None,
            registry_key_name: Some(t.id.to_string()),
            registry_path: Some(t.reg_path.to_string()),
            bundle_provider_key: None,
            rating_id: Some(t.id.to_string()),
            uninstaller_kind: UninstallerType::PowerShell,
            discovery_source: DiscoverySource::ScriptTweak,
            is_64_bit: MachineType::Unknown,
            certificate: CertificateStatus::Unknown,
            certificate_info: None,
            system_component: false,
            is_protected: false,
            is_registered: false,
            is_orphaned: false,
            is_update: false,
            is_script_tweak: true,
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
