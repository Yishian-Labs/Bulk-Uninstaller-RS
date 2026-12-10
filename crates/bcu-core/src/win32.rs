//! Low-level Windows platform primitives:
//! Registry (32/64 views), UAC, `SHLoadIndirectString`, PE parser, NSIS signature scan,
//! `FileVersionInfo`, `WinVerifyTrust`, `HICON` -> BMP bytes, and parallel `FindFirstFileExW`.

use crate::model::{CertificateInfo, MachineType};
use memchr::memmem;
use memmap2::Mmap;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::Security::Cryptography::{
    CertCloseStore, CertEnumCertificatesInStore, CertFindCertificateInStore,
    CertFreeCertificateContext, CertGetNameStringW, CryptMsgClose, CryptMsgGetParam,
    CryptQueryObject, CERT_CONTEXT, CERT_FIND_SUBJECT_CERT, CERT_INFO, CERT_NAME_ISSUER_FLAG,
    CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED,
    CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_ALL,
    CERT_QUERY_FORMAT_FLAG_BINARY, CERT_QUERY_OBJECT_BLOB, CERT_QUERY_OBJECT_FILE,
    CMSG_SIGNER_INFO, CMSG_SIGNER_INFO_PARAM, CRYPT_INTEGER_BLOB, HCERTSTORE, PKCS_7_ASN_ENCODING,
    X509_ASN_ENCODING,
};
use windows_sys::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileExW, FindNextFileW, FindExInfoBasic, FindExSearchNameMatch,
    GetFileVersionInfoSizeW, GetFileVersionInfoW, GetLogicalDrives, GetDriveTypeW,
    GetVolumePathNamesForVolumeNameW, VerQueryValueW, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_READ, KEY_WRITE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, SHGetFileInfoW, SHGetFolderPathW, SHLoadIndirectString, CSIDL_APPDATA,
    CSIDL_COMMON_APPDATA, CSIDL_COMMON_DESKTOPDIRECTORY, CSIDL_COMMON_PROGRAMS,
    CSIDL_COMMON_STARTMENU, CSIDL_DESKTOPDIRECTORY, CSIDL_LOCAL_APPDATA, CSIDL_MYDOCUMENTS,
    CSIDL_PROGRAMS, CSIDL_PROGRAM_FILES, CSIDL_PROGRAM_FILESX86, CSIDL_STARTMENU, SHFILEINFOW,
    SHGFI_ICON, SHGFI_LARGEICON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetForegroundWindow, GetIconInfo, GetWindowThreadProcessId, HICON, ICONINFO,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegHive {
    LocalMachine,
    CurrentUser,
    Users,
    ClassesRoot,
}

impl RegHive {
    pub const fn as_hkey(self) -> HKEY {
        match self {
            Self::LocalMachine => HKEY_LOCAL_MACHINE,
            Self::CurrentUser => HKEY_CURRENT_USER,
            Self::Users => HKEY_USERS,
            Self::ClassesRoot => HKEY_CLASSES_ROOT,
        }
    }

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::LocalMachine => "HKEY_LOCAL_MACHINE",
            Self::CurrentUser => "HKEY_CURRENT_USER",
            Self::Users => "HKEY_USERS",
            Self::ClassesRoot => "HKEY_CLASSES_ROOT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegView {
    Default,
    Key64,
    Key32,
}

impl RegView {
    const fn sam_flags(self) -> u32 {
        match self {
            Self::Default => KEY_READ,
            Self::Key64 => KEY_READ | KEY_WOW64_64KEY,
            Self::Key32 => KEY_READ | KEY_WOW64_32KEY,
        }
    }
}

#[derive(Debug, Clone)]
pub enum RegValue {
    String(String),
    Dword(u32),
    Binary(Vec<u8>),
    Other,
}

impl RegValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) if !s.trim().is_empty() => Some(s.trim()),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Dword(v) => Some(*v),
            Self::String(s) => s.trim().parse::<u32>().ok(),
            Self::Binary(_) | Self::Other => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Binary(b) => Some(b.as_slice()),
            _ => None,
        }
    }
}

pub fn parse_reg_path(full_path: &str) -> Option<(RegHive, String)> {
    let trimmed = full_path.trim().trim_matches('\\');
    let (head, rest) = trimmed.split_once('\\')?;
    let hive = match head.to_ascii_uppercase().as_str() {
        "HKEY_LOCAL_MACHINE" | "HKLM" => RegHive::LocalMachine,
        "HKEY_CURRENT_USER" | "HKCU" => RegHive::CurrentUser,
        "HKEY_USERS" | "HKU" => RegHive::Users,
        "HKEY_CLASSES_ROOT" | "HKCR" => RegHive::ClassesRoot,
        _ => return None,
    };
    Some((hive, rest.to_string()))
}

pub fn reg_key_exists(hive: RegHive, subkey: &str, view: RegView) -> bool {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            view.sam_flags(),
            &mut hkey,
        )
    };
    if status == ERROR_SUCCESS {
        unsafe { RegCloseKey(hkey) };
        true
    } else {
        false
    }
}

pub fn reg_delete_tree(hive: RegHive, subkey: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let st = unsafe { RegDeleteTreeW(hive.as_hkey(), subkey_w.as_ptr()) };
    if st == ERROR_SUCCESS || st == 2 /* ERROR_FILE_NOT_FOUND */ {
        Ok(())
    } else {
        Err(format!(
            "RegDeleteTreeW failed on {}\\{} (error {st})",
            hive.prefix(),
            subkey
        ))
    }
}

pub fn reg_delete_value(hive: RegHive, subkey: &str, value_name: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let st = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            KEY_WRITE,
            &mut hkey,
        )
    };
    if st == 2 {
        return Ok(());
    }
    if st != ERROR_SUCCESS {
        return Err(format!(
            "RegOpenKeyExW(KEY_WRITE) failed on {}\\{} (error {st})",
            hive.prefix(),
            subkey
        ));
    }
    let val_w = to_wide(value_name);
    let dst = unsafe { RegDeleteValueW(hkey, val_w.as_ptr()) };
    unsafe { RegCloseKey(hkey) };
    if dst == ERROR_SUCCESS || dst == 2 {
        Ok(())
    } else {
        Err(format!(
            "RegDeleteValueW failed for '{}' in {}\\{} (error {dst})",
            value_name,
            hive.prefix(),
            subkey
        ))
    }
}

pub fn reg_set_binary(
    hive: RegHive,
    subkey: &str,
    value_name: &str,
    data: &[u8],
) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let st = unsafe {
        RegCreateKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if st != ERROR_SUCCESS {
        return Err(format!(
            "RegCreateKeyExW failed on {}\\{} (error {st})",
            hive.prefix(),
            subkey
        ));
    }
    let val_w = to_wide(value_name);
    let sst = unsafe {
        RegSetValueExW(
            hkey,
            val_w.as_ptr(),
            0,
            REG_BINARY,
            data.as_ptr(),
            data.len() as u32,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if sst == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("RegSetValueExW(REG_BINARY) failed (error {sst})"))
    }
}

pub fn reg_set_dword(
    hive: RegHive,
    subkey: &str,
    value_name: &str,
    val: u32,
) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let st = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            KEY_WRITE,
            &mut hkey,
        )
    };
    if st != ERROR_SUCCESS {
        return Err(format!(
            "RegOpenKeyExW failed on {}\\{} (error {st})",
            hive.prefix(),
            subkey
        ));
    }
    let val_w = to_wide(value_name);
    let bytes = val.to_le_bytes();
    let sst = unsafe {
        RegSetValueExW(
            hkey,
            val_w.as_ptr(),
            0,
            REG_DWORD,
            bytes.as_ptr(),
            bytes.len() as u32,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if sst == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("RegSetValueExW(REG_DWORD) failed (error {sst})"))
    }
}

pub fn reg_set_string(
    hive: RegHive,
    subkey: &str,
    value_name: &str,
    val: &str,
) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let st = unsafe {
        RegCreateKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if st != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW failed (error {st})"));
    }
    let val_w = to_wide(value_name);
    let data_w = to_wide(val);
    let sst = unsafe {
        RegSetValueExW(
            hkey,
            val_w.as_ptr(),
            0,
            REG_SZ,
            data_w.as_ptr().cast(),
            (data_w.len() * 2) as u32,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if sst == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("RegSetValueExW(REG_SZ) failed (error {sst})"))
    }
}

/// Exports registry keys/values in `.reg` (`Windows Registry Editor Version 5.00`) backup format.
pub fn export_reg_key_v5(hive: RegHive, subkey: &str, depth_limit: usize, out: &mut String) {
    if out.is_empty() {
        out.push_str("Windows Registry Editor Version 5.00\r\n\r\n");
    }
    if !reg_key_exists(hive, subkey, RegView::Default) {
        return;
    }
    out.push_str(&format!("[{}\\{}]\r\n", hive.prefix(), subkey));
    if let Some(vals) = read_reg_values_map(hive, subkey, RegView::Default) {
        let mut sorted: Vec<_> = vals.into_values().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, val) in sorted {
            let lhs = if name.is_empty() {
                "@".to_string()
            } else {
                format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
            };
            match val {
                RegValue::String(s) => {
                    let esc = s.replace('\\', "\\\\").replace('"', "\\\"");
                    out.push_str(&format!("{lhs}=\"{esc}\"\r\n"));
                }
                RegValue::Dword(d) => {
                    out.push_str(&format!("{lhs}=dword:{d:08x}\r\n"));
                }
                RegValue::Binary(bytes) => {
                    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
                    out.push_str(&format!("{lhs}=hex:{}\r\n", hex.join(",")));
                }
                RegValue::Other => {}
            }
        }
    }
    out.push_str("\r\n");
    if depth_limit > 0 {
        for child in enum_reg_subkeys(hive, subkey, RegView::Default) {
            let next = format!("{subkey}\\{child}");
            export_reg_key_v5(hive, &next, depth_limit - 1, out);
        }
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Resolves Windows indirect MUI/PRI strings such as `@C:\Windows\System32\mstsc.exe,-4000`
/// or `@{PkgFullName?ms-resource://...}`. Falls back to the input string on error.
pub fn resolve_indirect_string(input: &str) -> String {
    let trimmed = input.trim();
    if !trimmed.starts_with('@') {
        return trimmed.to_string();
    }
    let src_w = to_wide(trimmed);
    let mut out_buf = [0u16; 1024];
    let hr = unsafe {
        SHLoadIndirectString(
            src_w.as_ptr(),
            out_buf.as_mut_ptr(),
            out_buf.len() as u32,
            std::ptr::null(),
        )
    };
    if hr >= 0 {
        let resolved = from_wide_nul(&out_buf);
        if !resolved.trim().is_empty() {
            return resolved;
        }
    }
    trimmed.to_string()
}

/// Checks whether the current process has Administrator elevation.
pub fn is_process_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Enumerates immediate subkey names of a Windows Registry key.
pub fn enum_reg_subkeys(hive: RegHive, subkey: &str, view: RegView) -> Vec<String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            view.sam_flags(),
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }

    let mut results = Vec::new();
    let mut index = 0u32;
    let mut name_buf = [0u16; 512];
    loop {
        let mut name_len = name_buf.len() as u32;
        let st = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if st == ERROR_NO_MORE_ITEMS {
            break;
        }
        if st == ERROR_SUCCESS {
            results.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
        }
        index += 1;
    }
    unsafe {
        RegCloseKey(hkey);
    }
    results
}

/// Reads all string and DWORD values of an openable subkey into a lowercase-keyed map.
pub fn read_reg_values_map(
    hive: RegHive,
    subkey: &str,
    view: RegView,
) -> Option<HashMap<String, (String, RegValue)>> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            view.sam_flags(),
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let mut map = HashMap::new();
    let mut index = 0u32;
    let mut name_buf = [0u16; 512];
    let mut data_buf = vec![0u8; 4096];

    loop {
        let mut name_len = name_buf.len() as u32;
        let mut val_type = 0u32;
        let mut data_len = data_buf.len() as u32;
        let st = unsafe {
            RegEnumValueW(
                hkey,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                &mut val_type,
                data_buf.as_mut_ptr(),
                &mut data_len,
            )
        };
        if st == ERROR_NO_MORE_ITEMS {
            break;
        }
        if st == 234 /* ERROR_MORE_DATA */ && data_len > data_buf.len() as u32 {
            data_buf.resize(data_len as usize, 0);
            continue;
        }
        if st == ERROR_SUCCESS {
            let orig_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let val = match val_type {
                REG_SZ | REG_EXPAND_SZ => {
                    let slice = &data_buf[..data_len as usize];
                    let wide: Vec<u16> = slice
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    RegValue::String(from_wide_nul(&wide))
                }
                REG_DWORD if data_len >= 4 => {
                    let v = u32::from_le_bytes([
                        data_buf[0],
                        data_buf[1],
                        data_buf[2],
                        data_buf[3],
                    ]);
                    RegValue::Dword(v)
                }
                REG_BINARY => RegValue::Binary(data_buf[..data_len as usize].to_vec()),
                _ => RegValue::Other,
            };
            map.insert(orig_name.to_ascii_lowercase(), (orig_name, val));
        }
        index += 1;
    }

    unsafe {
        RegCloseKey(hkey);
    }
    Some(map)
}

fn read_open_reg_string(hkey: HKEY, value_name: &str) -> Option<String> {
    let name_w = to_wide(value_name);
    let mut val_type = 0u32;
    let mut buf = vec![0u8; 1024];
    let mut data_len = buf.len() as u32;
    let mut st = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            std::ptr::null(),
            &mut val_type,
            buf.as_mut_ptr(),
            &mut data_len,
        )
    };
    if st == 234 /* ERROR_MORE_DATA */ && data_len > buf.len() as u32 {
        buf.resize(data_len as usize, 0);
        st = unsafe {
            RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null(),
                &mut val_type,
                buf.as_mut_ptr(),
                &mut data_len,
            )
        };
    }
    if st != ERROR_SUCCESS || !matches!(val_type, REG_SZ | REG_EXPAND_SZ) {
        return None;
    }
    let slice = &buf[..data_len as usize];
    let wide: Vec<u16> = slice
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let s = from_wide_nul(&wide);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Reads a single string value (`""` for `(Default)`) from a registry key without enumerating other values.
pub fn read_reg_named_string(
    hive: RegHive,
    subkey: &str,
    view: RegView,
    value_name: &str,
) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            view.sam_flags(),
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let res = read_open_reg_string(hkey, value_name);
    unsafe {
        RegCloseKey(hkey);
    }
    res
}

/// Opens a registry key once and collects any non-empty string values matching `value_names`.
pub fn read_reg_matching_strings(
    hive: RegHive,
    subkey: &str,
    view: RegView,
    value_names: &[&str],
) -> Vec<String> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            hive.as_hkey(),
            subkey_w.as_ptr(),
            0,
            view.sam_flags(),
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &name in value_names {
        if let Some(val) = read_open_reg_string(hkey, name) {
            out.push(val);
        }
    }
    unsafe {
        RegCloseKey(hkey);
    }
    out
}

/// Resolves a Windows Shell folder path using `SHGetFolderPathW` (handles OneDrive redirection & localized folders).
pub fn get_known_folder_path(csidl: i32) -> Option<PathBuf> {
    let mut buf = [0u16; 320];
    let hr = unsafe { SHGetFolderPathW(std::ptr::null_mut(), csidl, std::ptr::null_mut(), 0, buf.as_mut_ptr()) };
    if hr != 0 {
        return None;
    }
    let s = from_wide_nul(&buf);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// Known user/system shell folder paths returned by `SHGetFolderPathW`.
pub fn known_user_shell_dirs() -> Vec<PathBuf> {
    let csidls = [
        CSIDL_DESKTOPDIRECTORY,
        CSIDL_COMMON_DESKTOPDIRECTORY,
        CSIDL_PROGRAMS,
        CSIDL_COMMON_PROGRAMS,
        CSIDL_STARTMENU,
        CSIDL_COMMON_STARTMENU,
        CSIDL_APPDATA,
        CSIDL_LOCAL_APPDATA,
        CSIDL_COMMON_APPDATA,
        CSIDL_PROGRAM_FILES,
        CSIDL_PROGRAM_FILESX86,
        CSIDL_MYDOCUMENTS,
    ];
    csidls
        .iter()
        .filter_map(|&c| get_known_folder_path(c as i32))
        .collect()
}

/// Shortcut & Start Menu / Desktop directories resolved via Windows Shell Known Folders.
pub fn shortcut_shell_dirs() -> Vec<PathBuf> {
    let csidls = [
        CSIDL_DESKTOPDIRECTORY,
        CSIDL_COMMON_DESKTOPDIRECTORY,
        CSIDL_PROGRAMS,
        CSIDL_COMMON_PROGRAMS,
        CSIDL_STARTMENU,
        CSIDL_COMMON_STARTMENU,
    ];
    csidls
        .iter()
        .filter_map(|&c| get_known_folder_path(c as i32))
        .collect()
}

/// Reads exact PE COFF `Machine` field via DOS `e_lfanew` at `0x3C`
/// (fixes BCU's 1024-byte heuristic bug).
pub fn read_pe_machine_type(path: &Path) -> MachineType {
    let Ok(mut file) = File::open(path) else {
        return MachineType::Unknown;
    };
    let mut header = [0u8; 64];
    if file.read_exact(&mut header).is_err() || &header[0..2] != b"MZ" {
        return MachineType::Unknown;
    }
    let e_lfanew = u32::from_le_bytes([header[0x3C], header[0x3D], header[0x3E], header[0x3F]]);
    if e_lfanew < 64 || e_lfanew > 16 * 1024 * 1024 {
        return MachineType::Unknown;
    }
    use std::io::{Seek, SeekFrom};
    if file.seek(SeekFrom::Start(u64::from(e_lfanew))).is_err() {
        return MachineType::Unknown;
    }
    let mut pe = [0u8; 6];
    if file.read_exact(&mut pe).is_err() || &pe[0..4] != b"PE\0\0" {
        return MachineType::Unknown;
    }
    let machine = u16::from_le_bytes([pe[4], pe[5]]);
    match machine {
        0x014C => MachineType::X86,
        0x8664 => MachineType::X64,
        0x0200 => MachineType::Ia64,
        0xAA64 => MachineType::Arm64,
        _ => MachineType::Unknown,
    }
}

/// Fast zero-allocation NSIS signature check using memory-mapped `memchr::memmem`.
/// Checks up to the first 16 MB of the file for `"Nullsoft"` / `"NullsoftInst"`.
pub fn contains_nsis_signature(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if meta.len() < 64 || meta.len() > 256 * 1024 * 1024 {
        return false;
    }
    let Ok(mmap) = (unsafe { Mmap::map(&file) }) else {
        return false;
    };
    let scan_len = mmap.len().min(16 * 1024 * 1024);
    memmem::find(&mmap[..scan_len], b"Nullsoft").is_some()
}

#[derive(Debug, Clone, Default)]
pub struct ExeVersionInfo {
    pub company_name: Option<String>,
    pub product_name: Option<String>,
    pub file_description: Option<String>,
    pub product_version: Option<String>,
    pub file_version: Option<String>,
    pub comments: Option<String>,
}

/// Extracts PE `VS_VERSION_INFO` strings via `version.dll`.
pub fn get_file_version_info(path: &Path) -> Option<ExeVersionInfo> {
    let path_w = to_wide(&path.to_string_lossy());
    let mut handle = 0u32;
    let size = unsafe { GetFileVersionInfoSizeW(path_w.as_ptr(), &mut handle) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ok = unsafe { GetFileVersionInfoW(path_w.as_ptr(), 0, size, buf.as_mut_ptr().cast()) };
    if ok == 0 {
        return None;
    }

    let trans_w = to_wide(r"\VarFileInfo\Translation");
    let mut trans_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut trans_len = 0u32;
    let (lang, codepage) = unsafe {
        if VerQueryValueW(
            buf.as_ptr().cast(),
            trans_w.as_ptr(),
            &mut trans_ptr,
            &mut trans_len,
        ) != 0
            && trans_len >= 4
            && !trans_ptr.is_null()
        {
            let pair = std::slice::from_raw_parts(trans_ptr.cast::<u16>(), 2);
            (pair[0], pair[1])
        } else {
            (0x0409u16, 0x04B0u16)
        }
    };

    let query_field = |field: &str| -> Option<String> {
        let sub = format!(r"\StringFileInfo\{lang:04x}{codepage:04x}\{field}");
        let sub_w = to_wide(&sub);
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let ok = unsafe {
            VerQueryValueW(buf.as_ptr().cast(), sub_w.as_ptr(), &mut ptr, &mut len)
        };
        if ok != 0 && len > 0 && !ptr.is_null() {
            let wide = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize) };
            let s = from_wide_nul(wide).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    };

    Some(ExeVersionInfo {
        company_name: query_field("CompanyName"),
        product_name: query_field("ProductName"),
        file_description: query_field("FileDescription"),
        product_version: query_field("ProductVersion"),
        file_version: query_field("FileVersion"),
        comments: query_field("Comments"),
    })
}

/// Expands `%VAR%` Windows environment variables inside a registry path or command string.
pub fn expand_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if var_name.is_empty() {
                out.push('%');
            } else if let Some(val) = std::env::var_os(var_name) {
                out.push_str(&val.to_string_lossy());
            } else {
                out.push('%');
                out.push_str(var_name);
                out.push('%');
            }
            rest = &after_start[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Verifies Authenticode signature via `WinVerifyTrust` (`.exe`/`.dll`/`.msi`)
/// or PKCS#7 inspection (`AppxSignature.p7x`) and extracts Subject/Issuer.
pub fn verify_authenticode(path: &Path) -> Option<CertificateInfo> {
    if !path.is_file() {
        return None;
    }
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("p7x"))
    {
        return verify_p7x_signature(path);
    }
    let path_w = to_wide(&path.to_string_lossy());
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("msi"))
    {
        if let Some(msi_cert) = verify_msi_authenticode(&path_w) {
            return Some(msi_cert);
        }
    }

    // Check if a signature is embedded via CryptQueryObject.
    let mut store: HCERTSTORE = std::ptr::null_mut();
    let mut msg: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut encoding = 0u32;
    let mut content_type = 0u32;
    let mut format_type = 0u32;
    let has_sig = unsafe {
        CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            path_w.as_ptr().cast(),
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
            CERT_QUERY_FORMAT_FLAG_BINARY,
            0,
            &mut encoding,
            &mut content_type,
            &mut format_type,
            &mut store,
            &mut msg,
            std::ptr::null_mut(),
        )
    };
    if has_sig == 0 {
        return None;
    }

    let (subject, issuer) = unsafe { extract_signer_names_from_store_msg(store, msg) };
    let verified = run_win_verify_trust(&path_w);
    Some(CertificateInfo {
        subject,
        issuer,
        verified,
    })
}

fn verify_p7x_signature(path: &Path) -> Option<CertificateInfo> {
    let bytes = std::fs::read(path).ok()?;
    // StoreApp AppxSignature.p7x starts with 4-byte "PKCX" magic before ASN.1 DER PKCS#7 SignedData.
    let pkcs7 = if bytes.len() > 4 && &bytes[..4] == b"PKCX" {
        &bytes[4..]
    } else if bytes.first() == Some(&0x30) {
        &bytes[..]
    } else {
        return None;
    };

    let blob = CRYPT_INTEGER_BLOB {
        cbData: pkcs7.len() as u32,
        pbData: pkcs7.as_ptr().cast_mut(),
    };
    let mut store: HCERTSTORE = std::ptr::null_mut();
    let mut msg: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut encoding = 0u32;
    let mut content_type = 0u32;
    let mut format_type = 0u32;
    let has_sig = unsafe {
        CryptQueryObject(
            CERT_QUERY_OBJECT_BLOB,
            (&raw const blob).cast(),
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED,
            CERT_QUERY_FORMAT_FLAG_ALL,
            0,
            &mut encoding,
            &mut content_type,
            &mut format_type,
            &mut store,
            &mut msg,
            std::ptr::null_mut(),
        )
    };
    if has_sig == 0 {
        return None;
    }

    let (subject, issuer) = unsafe { extract_signer_names_from_store_msg(store, msg) };
    if subject.is_empty() && issuer.is_empty() {
        return None;
    }
    let path_w = to_wide(&path.to_string_lossy());
    let verified = run_win_verify_trust(&path_w);
    Some(CertificateInfo {
        subject,
        issuer,
        verified,
    })
}

unsafe fn extract_signer_names_from_store_msg(
    store: HCERTSTORE,
    msg: *mut core::ffi::c_void,
) -> (String, String) {
    let mut subject = String::new();
    let mut issuer = String::new();
    if !store.is_null() {
        let mut signer_ctx: *const CERT_CONTEXT = std::ptr::null();
        if !msg.is_null() {
            let mut signer_len = 0u32;
            let got_len = unsafe {
                CryptMsgGetParam(
                    msg,
                    CMSG_SIGNER_INFO_PARAM,
                    0,
                    std::ptr::null_mut(),
                    &mut signer_len,
                )
            };
            if got_len != 0 && signer_len as usize >= size_of::<CMSG_SIGNER_INFO>() {
                let mut signer_buf = vec![0u8; signer_len as usize];
                let ok = unsafe {
                    CryptMsgGetParam(
                        msg,
                        CMSG_SIGNER_INFO_PARAM,
                        0,
                        signer_buf.as_mut_ptr().cast(),
                        &mut signer_len,
                    )
                };
                if ok != 0 {
                    let signer_info = unsafe { &*signer_buf.as_ptr().cast::<CMSG_SIGNER_INFO>() };
                    let mut find_info: CERT_INFO = unsafe { std::mem::zeroed() };
                    find_info.Issuer = signer_info.Issuer;
                    find_info.SerialNumber = signer_info.SerialNumber;
                    signer_ctx = unsafe {
                        CertFindCertificateInStore(
                            store,
                            X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
                            0,
                            CERT_FIND_SUBJECT_CERT,
                            (&raw const find_info).cast(),
                            std::ptr::null(),
                        )
                    };
                }
            }
        }
        if signer_ctx.is_null() {
            signer_ctx = unsafe { CertEnumCertificatesInStore(store, std::ptr::null()) };
        }
        if !signer_ctx.is_null() {
            subject = read_cert_name(signer_ctx, 0);
            issuer = read_cert_name(signer_ctx, CERT_NAME_ISSUER_FLAG);
            unsafe {
                CertFreeCertificateContext(signer_ctx);
            }
        }
        unsafe {
            CertCloseStore(store, 0);
        }
    }
    if !msg.is_null() {
        unsafe {
            CryptMsgClose(msg);
        }
    }
    (subject, issuer)
}

fn verify_msi_authenticode(path_w: &[u16]) -> Option<CertificateInfo> {
    use windows_sys::Win32::System::ApplicationInstallationAndServicing::MsiGetFileSignatureInformationW;
    let mut cert_ctx: *mut CERT_CONTEXT = std::ptr::null_mut();
    let mut pcb = 0u32;
    let hr = unsafe {
        MsiGetFileSignatureInformationW(
            path_w.as_ptr(),
            0,
            &mut cert_ctx,
            std::ptr::null_mut(),
            &mut pcb,
        )
    };
    if cert_ctx.is_null() {
        return None;
    }
    let subject = read_cert_name(cert_ctx, 0);
    let issuer = read_cert_name(cert_ctx, CERT_NAME_ISSUER_FLAG);
    unsafe {
        CertFreeCertificateContext(cert_ctx);
    }
    let verified = hr == 0 && run_win_verify_trust(path_w);
    Some(CertificateInfo {
        subject,
        issuer,
        verified,
    })
}

fn run_win_verify_trust(path_w: &[u16]) -> bool {
    let mut action_guid = GUID {
        data1: 0x00AA_C56B,
        data2: 0xCD44,
        data3: 0x11D0,
        data4: [0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE],
    };
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path_w.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut wvt = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        pPolicyCallbackData: std::ptr::null_mut(),
        pSIPClientData: std::ptr::null_mut(),
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: &raw mut file_info,
        },
        dwStateAction: WTD_STATEACTION_VERIFY,
        hWVTStateData: std::ptr::null_mut(),
        pwszURLReference: std::ptr::null_mut(),
        dwProvFlags: 0x0000_1000, // WTD_CACHE_ONLY_URL_RETRIEVAL
        dwUIContext: 0,
        pSignatureSettings: std::ptr::null_mut(),
    };

    let status = unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &raw mut action_guid,
            (&raw mut wvt).cast(),
        )
    };
    wvt.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe {
        WinVerifyTrust(
            std::ptr::null_mut(),
            &raw mut action_guid,
            (&raw mut wvt).cast(),
        );
    }
    status == 0
}

fn read_cert_name(cert: *const CERT_CONTEXT, flags: u32) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe {
        CertGetNameStringW(
            cert,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            flags,
            std::ptr::null(),
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    };
    if len > 1 {
        from_wide_nul(&buf)
    } else {
        String::new()
    }
}

/// Extracts an executable or icon file's large icon as a 32-bit RGBA PNG byte vector
/// with preserved per-pixel transparency (and `hbmMask` fallback) for WinUI `EncodedImage`.
pub fn extract_icon_bmp(path: &Path, icon_index: i32) -> Option<Vec<u8>> {
    let path_w = to_wide(&path.to_string_lossy());
    let mut hicon: HICON = std::ptr::null_mut();

    let count = unsafe {
        ExtractIconExW(
            path_w.as_ptr(),
            icon_index,
            &mut hicon,
            std::ptr::null_mut(),
            1,
        )
    };
    if (count == 0 || hicon.is_null()) && icon_index != 0 {
        // Negative/missing resource IDs (e.g. `OneDriveSetup.exe,-101`) often yield count>0 + NULL hicon;
        // retry primary icon index 0 before falling back to SHGetFileInfoW.
        let _ = unsafe {
            ExtractIconExW(
                path_w.as_ptr(),
                0,
                &mut hicon,
                std::ptr::null_mut(),
                1,
            )
        };
    }
    if count == 0 || hicon.is_null() {
        let mut shfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
        let res = unsafe {
            SHGetFileInfoW(
                path_w.as_ptr(),
                0,
                &mut shfi,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if res != 0 {
            hicon = shfi.hIcon;
        }
    }
    if hicon.is_null() {
        return None;
    }

    let png = hicon_to_png(hicon);
    unsafe {
        DestroyIcon(hicon);
    }
    png
}

fn hicon_to_png(hicon: HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut info) == 0 {
            return None;
        }
        let has_color = !info.hbmColor.is_null();
        let hbm = if has_color {
            info.hbmColor
        } else {
            info.hbmMask
        };
        let mut bm: BITMAP = std::mem::zeroed();
        let got_obj = GetObjectW(
            hbm,
            size_of::<BITMAP>() as i32,
            (&raw mut bm).cast(),
        );
        if got_obj == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
            return None;
        }

        let w = bm.bmWidth as usize;
        let h = if has_color {
            bm.bmHeight as usize
        } else {
            (bm.bmHeight as usize / 2).max(1)
        };
        let pixel_bytes = w * h * 4;
        let mut pixels = vec![0u8; pixel_bytes];

        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: pixel_bytes as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let hdc = GetDC(std::ptr::null_mut());
        let lines = if has_color {
            GetDIBits(
                hdc,
                info.hbmColor,
                0,
                h as u32,
                pixels.as_mut_ptr().cast(),
                &mut bi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        // Check if color bitmap has real alpha channel; if all alpha bytes are 0 (or monochrome icon),
        // read hbmMask as 32-bpp top-down (white=transparent, black=opaque).
        let has_alpha = lines > 0 && pixels.chunks_exact(4).any(|px| px[3] != 0);
        if (!has_alpha || !has_color) && !info.hbmMask.is_null() {
            let mask_h = if has_color { h } else { h * 2 };
            let mut mask_pixels = vec![0u8; w * mask_h * 4];
            let mut mbi = bi;
            mbi.bmiHeader.biHeight = -(mask_h as i32);
            mbi.bmiHeader.biSizeImage = (w * mask_h * 4) as u32;
            let mask_lines = GetDIBits(
                hdc,
                info.hbmMask,
                0,
                mask_h as u32,
                mask_pixels.as_mut_ptr().cast(),
                &mut mbi,
                DIB_RGB_COLORS,
            );
            if mask_lines > 0 {
                if has_color && lines > 0 {
                    for (px, mpx) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                        // In Windows AND mask: 0 = opaque, 255 = transparent.
                        let is_transparent = mpx[0] > 128 && mpx[1] > 128 && mpx[2] > 128;
                        px[3] = if is_transparent { 0 } else { 255 };
                    }
                } else {
                    for i in 0..(w * h) {
                        let and_m = &mask_pixels[i * 4..i * 4 + 4];
                        let xor_m = &mask_pixels[(w * h + i) * 4..(w * h + i) * 4 + 4];
                        let is_transparent = and_m[0] > 128;
                        pixels[i * 4] = xor_m[0];
                        pixels[i * 4 + 1] = xor_m[1];
                        pixels[i * 4 + 2] = xor_m[2];
                        pixels[i * 4 + 3] = if is_transparent { 0 } else { 255 };
                    }
                }
            } else if has_color && lines > 0 {
                for px in pixels.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }

        ReleaseDC(std::ptr::null_mut(), hdc);
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        if has_color && lines == 0 {
            return None;
        }

        // Convert BGRA -> RGBA in place
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        Some(encode_rgba_png(w as u32, h as u32, &pixels))
    }
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row_len = (width as usize) * 4 + 1;
    let raw_len = row_len * (height as usize);
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..height as usize {
        raw.push(0u8); // filter type 0 (None)
        let start = y * (width as usize) * 4;
        raw.extend_from_slice(&rgba[start..start + (width as usize) * 4]);
    }

    // Wrap raw image in valid zlib stored DEFLATE blocks (max 65535 bytes per block).
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]); // zlib header (no compression / fast)
    let chunks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_final = u8::from(idx + 1 == chunks.len());
        let len = chunk.len() as u16;
        let nlen = !len;
        zlib.push(is_final);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    let adler = adler32(&raw);
    zlib.extend_from_slice(&adler.to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc_buf = Vec::with_capacity(4 + data.len());
    crc_buf.extend_from_slice(tag);
    crc_buf.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Fast directory size calculation (in KB) using `FindFirstFileExW` with
/// `FindExInfoBasic` and `FIND_FIRST_EX_LARGE_FETCH`, skipping reparse points.
pub fn fast_dir_size_kb(root: &Path) -> u64 {
    if !root.is_dir() {
        return 0;
    }
    let mut stack = vec![root.to_path_buf()];
    let mut total_bytes = 0u64;
    let mut visited_guard = 0usize;

    while let Some(dir) = stack.pop() {
        visited_guard += 1;
        if visited_guard > 250_000 {
            break;
        }
        let pattern = dir.join("*");
        let pattern_w = to_wide(&pattern.to_string_lossy());
        let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
        let handle = unsafe {
            FindFirstFileExW(
                pattern_w.as_ptr(),
                FindExInfoBasic,
                (&raw mut data).cast(),
                FindExSearchNameMatch,
                std::ptr::null(),
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            continue;
        }

        loop {
            let name = from_wide_nul(&data.cFileName);
            if name != "." && name != ".." {
                let attrs = data.dwFileAttributes;
                if (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
                        stack.push(dir.join(name));
                    }
                } else {
                    let size =
                        ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64);
                    total_bytes = total_bytes.saturating_add(size);
                }
            }
            if unsafe { FindNextFileW(handle, &mut data) } == 0 {
                break;
            }
        }
        unsafe {
            FindClose(handle);
        }
    }

    total_bytes / 1024
}

/// Resolves a Windows `\\?\Volume{GUID}\...` path to a mounted drive letter path without WMI.
pub fn resolve_volume_guid_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if !trimmed.starts_with(r"\\?\Volume{") {
        return Some(PathBuf::from(trimmed));
    }
    let idx = trimmed.find("}\\")?;
    let volume_name = format!("{}\\", &trimmed[..=idx]);
    let rest = &trimmed[idx + 2..];
    let vol_w = to_wide(&volume_name);
    let mut buf = [0u16; 512];
    let mut ret_len = 0u32;
    let ok = unsafe {
        GetVolumePathNamesForVolumeNameW(
            vol_w.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut ret_len,
        )
    };
    if ok == 0 {
        return None;
    }
    let mount = from_wide_nul(&buf);
    if mount.is_empty() {
        None
    } else {
        Some(PathBuf::from(mount).join(rest))
    }
}

/// Lists mounted drive roots (`C:\`, `D:\`, ...) filtered by fixed or removable types.
pub fn list_drive_roots(include_removable: bool) -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    let mut roots = Vec::new();
    for bit in 0..26u8 {
        if (mask & (1 << bit)) != 0 {
            let letter = (b'A' + bit) as char;
            let root = format!("{letter}:\\");
            let root_w = to_wide(&root);
            let dtype = unsafe { GetDriveTypeW(root_w.as_ptr()) };
            // DRIVE_FIXED = 3, DRIVE_REMOVABLE = 2
            if dtype == 3 || (include_removable && dtype == 2) {
                roots.push(PathBuf::from(root));
            }
        }
    }
    roots
}

/// Converts a Windows `FILETIME` (creation/modification time of file) to `YYYY-MM-DD`.
pub fn format_file_creation_date(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let created = meta.created().or_else(|_| meta.modified()).ok()?;
    let secs = created.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(unix_secs_to_ymd(secs))
}

pub fn unix_secs_to_ymd(secs: i64) -> String {
    // Civil date from Unix timestamp (Howard Hinnant algorithm)
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

pub fn filetime_to_unix_secs(ft: FILETIME) -> i64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    if ticks == 0 {
        return 0;
    }
    (ticks / 10_000_000) as i64 - 11_644_473_600
}

pub fn is_system_directory(path: &Path) -> bool {
    const BLACKLIST: &[&str] = &[
        "microsoft",
        "microsoft games",
        "temp",
        "programs",
        "common",
        "common files",
        "clients",
        "downloads",
        "desktop",
        "internet explorer",
        "windows",
        "windows nt",
        "windows photo viewer",
        "windows mail",
        "windows defender",
        "windows media player",
        "uninstall information",
        "reference assemblies",
        "installshield installation information",
        "installer",
        "winsxs",
        "windowsapps",
        "directx",
        "directxredist",
    ];
    let windir = std::env::var_os("WINDIR")
        .map(|s| PathBuf::from(s).to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| r"c:\windows".to_string());
    let p_lc = path.to_string_lossy().to_ascii_lowercase();
    if p_lc == windir || p_lc.starts_with(&format!("{windir}\\")) {
        return true;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if BLACKLIST.contains(&name.to_ascii_lowercase().as_str()) {
            return true;
        }
    }
    use std::os::windows::fs::MetadataExt;
    if let Ok(meta) = std::fs::metadata(path) {
        if (meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM) != 0 {
            return true;
        }
    }
    false
}

pub fn program_files_dirs(include_user_programs: bool) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && seen.insert(p.to_string_lossy().to_ascii_lowercase()) {
            dirs.push(p);
        }
    };
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(v) = std::env::var_os(var) {
            push(PathBuf::from(v));
        }
    }
    if include_user_programs {
        if let Some(v) = std::env::var_os("LOCALAPPDATA") {
            push(PathBuf::from(v).join("Programs"));
        }
        if let Some(v) = std::env::var_os("APPDATA") {
            push(PathBuf::from(v).join("Programs"));
        }
        if let Some(v) = std::env::var_os("ProgramData") {
            push(PathBuf::from(v).join("Programs"));
        }
    }
    dirs
}

/// Opens a URL, directory, or file using Windows Shell (`ShellExecuteW`).
pub fn open_url_or_path(target: &str) {
    let target_w = to_wide(target);
    let open_w = to_wide("open");
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            open_w.as_ptr(),
            target_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL as i32,
        );
    }
}

/// Reveals a file or opens a folder in Windows Explorer.
pub fn reveal_in_explorer(path: &Path) {
    if path.is_file() {
        let arg = format!("/select,\"{}\"", path.to_string_lossy());
        let exe_w = to_wide("explorer.exe");
        let arg_w = to_wide(&arg);
        let open_w = to_wide("open");
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                open_w.as_ptr(),
                exe_w.as_ptr(),
                arg_w.as_ptr(),
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL as i32,
            );
        }
    } else if path.is_dir() {
        open_url_or_path(&path.to_string_lossy());
    }
}

/// Opens Registry Editor navigated to `full_reg_path` (sets `LastKey` first).
pub fn open_in_regedit(full_reg_path: &str) {
    use windows_sys::Win32::System::Registry::{RegCreateKeyExW, RegSetValueExW, KEY_WRITE};
    let last_key_sub = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit");
    let mut hkey: HKEY = std::ptr::null_mut();
    let st = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            last_key_sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if st == ERROR_SUCCESS {
        let val_name = to_wide("LastKey");
        let reg_target = if full_reg_path.starts_with("Computer\\") {
            full_reg_path.to_string()
        } else {
            format!("Computer\\{full_reg_path}")
        };
        let val_w = to_wide(&reg_target);
        unsafe {
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                val_w.as_ptr().cast(),
                (val_w.len() * 2) as u32,
            );
            RegCloseKey(hkey);
        }
    }
    open_url_or_path("regedit.exe");
}

/// Copies UTF-16 text to the Windows clipboard (`CF_UNICODETEXT`).
pub fn copy_text_to_clipboard(text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
    };

    let wide = to_wide(text);
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let dst = GlobalLock(hmem);
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), dst.cast::<u8>(), byte_len);
            GlobalUnlock(hmem);
            // CF_UNICODETEXT = 13
            SetClipboardData(13, hmem);
        }
        CloseClipboard();
        true
    }
}

fn current_process_owner_hwnd() -> HWND {
    unsafe {
        let hwnd = GetForegroundWindow();
        if !hwnd.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &raw mut pid);
            if pid == std::process::id() {
                return hwnd;
            }
        }
        std::ptr::null_mut()
    }
}

/// Opens a native Win32 Open File dialog (`filter` pairs separated by `\0`, terminated by `\0\0`).
pub fn pick_open_file(title: &str, filter_pairs: &[(&str, &str)]) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut filter_w = Vec::new();
    for (desc, pat) in filter_pairs {
        filter_w.extend(desc.encode_utf16());
        filter_w.push(0);
        filter_w.extend(pat.encode_utf16());
        filter_w.push(0);
    }
    filter_w.push(0);

    let title_w = to_wide(title);
    let mut file_buf = vec![0u16; 4096];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = current_process_owner_hwnd();
    ofn.lpstrFilter = filter_w.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok != 0 {
        let s = from_wide_nul(&file_buf);
        (!s.is_empty()).then(|| PathBuf::from(s))
    } else {
        None
    }
}

/// Opens a native Win32 Save File dialog.
pub fn pick_save_file(
    title: &str,
    default_ext: &str,
    default_name: &str,
    filter_pairs: &[(&str, &str)],
) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW,
    };
    let mut filter_w = Vec::new();
    for (desc, pat) in filter_pairs {
        filter_w.extend(desc.encode_utf16());
        filter_w.push(0);
        filter_w.extend(pat.encode_utf16());
        filter_w.push(0);
    }
    filter_w.push(0);

    let title_w = to_wide(title);
    let def_ext_w = to_wide(default_ext);
    let mut file_buf = vec![0u16; 4096];
    for (i, ch) in default_name.encode_utf16().take(file_buf.len() - 1).enumerate() {
        file_buf[i] = ch;
    }

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = current_process_owner_hwnd();
    ofn.lpstrFilter = filter_w.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.lpstrDefExt = def_ext_w.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok != 0 {
        let s = from_wide_nul(&file_buf);
        (!s.is_empty()).then(|| PathBuf::from(s))
    } else {
        None
    }
}

/// Opens a native Win32 folder picker dialog modally owned by the active app window.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
        BROWSEINFOW,
    };
    let title_w = to_wide(title);
    let mut bi: BROWSEINFOW = unsafe { std::mem::zeroed() };
    bi.hwndOwner = current_process_owner_hwnd();
    bi.lpszTitle = title_w.as_ptr();
    bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    let pidl = unsafe { SHBrowseForFolderW(&raw mut bi) };
    if pidl.is_null() {
        return None;
    }
    let mut buf = [0u16; 4096];
    let ok = unsafe { SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) };
    unsafe {
        CoTaskMemFree(pidl.cast());
    }
    if ok != 0 {
        let s = from_wide_nul(&buf);
        (!s.is_empty()).then(|| PathBuf::from(s))
    } else {
        None
    }
}

/// Renames an existing Windows registry key (`HKCU\...` or `HKLM\...`) to `new_key_name`
/// under the same parent key. Returns the new full registry path on success.
pub fn rename_registry_key_full(full_reg_path: &str, new_key_name: &str) -> Result<String, String> {
    let trimmed_new = new_key_name.trim();
    if trimmed_new.is_empty()
        || trimmed_new.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
    {
        return Err("New registry key name is empty or contains invalid characters.".to_string());
    }
    let normalized = full_reg_path.trim().trim_end_matches('\\');
    let Some((parent, old_leaf)) = normalized.rsplit_once('\\') else {
        return Err("Registry path has no parent key.".to_string());
    };
    if old_leaf.eq_ignore_ascii_case(trimmed_new) {
        return Ok(normalized.to_string());
    }
    let dst = format!("{parent}\\{trimmed_new}");
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let copy = std::process::Command::new("reg")
        .args(["copy", normalized, &dst, "/s", "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed launching reg.exe: {e}"))?;
    if !copy.status.success() {
        let stderr = String::from_utf8_lossy(&copy.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("reg copy exited with status {}", copy.status)
        } else {
            stderr
        });
    }

    let del = std::process::Command::new("reg")
        .args(["delete", normalized, "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Copied key to {dst}, but failed removing old key: {e}"))?;
    if !del.status.success() {
        let stderr = String::from_utf8_lossy(&del.stderr).trim().to_string();
        return Err(format!(
            "Copied key to {dst}, but failed deleting original key: {stderr}"
        ));
    }
    Ok(dst)
}

/// Deletes an existing Windows registry key (`HKCU\...` or `HKLM\...`), optionally
/// exporting a `.reg` backup into `backup_dir` first.
pub fn delete_registry_key_full(
    full_reg_path: &str,
    backup_dir: Option<&Path>,
) -> Result<(), String> {
    let normalized = full_reg_path.trim().trim_end_matches('\\');
    if normalized.is_empty() || parse_reg_path(normalized).is_none() {
        return Err("Invalid registry key path.".to_string());
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if let Some(dir) = backup_dir {
        let _ = std::fs::create_dir_all(dir);
        let leaf = normalized.rsplit('\\').next().unwrap_or("entry");
        let safe_leaf: String = leaf
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup_file = dir.join(format!("reg_del_{safe_leaf}_{ts}.reg"));
        let _ = std::process::Command::new("reg")
            .args(["export", normalized, &backup_file.to_string_lossy(), "/y"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }

    let del = std::process::Command::new("reg")
        .args(["delete", normalized, "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed launching reg.exe: {e}"))?;
    if !del.status.success() {
        let stderr = String::from_utf8_lossy(&del.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("reg delete exited with status {}", del.status)
        } else {
            stderr
        });
    }
    Ok(())
}

/// Takes NTFS ownership of a file or directory and grants Administrators full control.
pub fn take_ownership(path: &Path) -> Result<String, String> {
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let p_str = path.to_string_lossy().to_string();
    let is_dir = path.is_dir();

    let mut take_args = vec!["/F", &p_str];
    if is_dir {
        take_args.extend(["/R", "/D", "Y"]);
    }
    let take = std::process::Command::new("takeown")
        .args(&take_args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed launching takeown.exe: {e}"))?;

    let mut icacls_args = vec![p_str.as_str(), "/grant", "*S-1-5-32-544:F"];
    if is_dir {
        icacls_args.extend(["/T", "/C"]);
    }
    let acl = std::process::Command::new("icacls")
        .args(&icacls_args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed launching icacls.exe: {e}"))?;

    if take.status.success() && acl.status.success() {
        Ok(format!("Ownership & full control granted: {}", path.display()))
    } else {
        let err = format!(
            "{} {}",
            String::from_utf8_lossy(&take.stderr).trim(),
            String::from_utf8_lossy(&acl.stderr).trim()
        )
        .trim()
        .to_string();
        Err(if err.is_empty() {
            "Take ownership requires administrator privileges for protected system paths.".to_string()
        } else {
            err
        })
    }
}
