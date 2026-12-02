//! Native MSI (`msi.dll`) enumeration and metadata enrichment.

use crate::model::{AppEntry, UninstallerType};
use crate::win32::{
    enum_reg_subkeys, from_wide_nul, read_reg_values_map, to_wide, RegHive, RegValue, RegView,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    MsiEnumProductsW, MsiGetProductInfoW, MsiQueryProductStateW, INSTALLSTATE_ABSENT,
    INSTALLSTATE_DEFAULT,
};

pub fn enumerate_msi_products() -> HashSet<String> {
    let mut guids = HashSet::new();
    let mut index = 0u32;
    let mut buf = [0u16; 40];
    loop {
        let rc = unsafe { MsiEnumProductsW(index, buf.as_mut_ptr()) };
        if rc != 0 {
            break;
        }
        let g = from_wide_nul(&buf).to_ascii_uppercase();
        if !g.is_empty() {
            guids.insert(g);
        }
        index += 1;
    }
    guids
}

fn query_msi_info(product_code_w: &[u16], attr: &str) -> Option<String> {
    let attr_w = to_wide(attr);
    let mut len = 512u32;
    let mut buf = vec![0u16; len as usize];
    let rc = unsafe {
        MsiGetProductInfoW(
            product_code_w.as_ptr(),
            attr_w.as_ptr(),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if rc == 234 /* ERROR_MORE_DATA */ {
        len += 1;
        buf.resize(len as usize, 0);
        let rc2 = unsafe {
            MsiGetProductInfoW(
                product_code_w.as_ptr(),
                attr_w.as_ptr(),
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        if rc2 != 0 {
            return None;
        }
    } else if rc != 0 {
        return None;
    }
    let s = from_wide_nul(&buf).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Enriches MSI entries with `MsiGetProductInfoW` without running BCU's slow
/// system-wide `MsiEnumComponents` scan.
pub fn enrich_msi_entries(entries: &mut [AppEntry], msi_products: &HashSet<String>) {
    entries.par_iter_mut().for_each(|entry| {
        if entry.uninstaller_kind != UninstallerType::Msiexec {
            if let Some(guid) = entry.bundle_provider_key.as_deref() {
                if msi_products.contains(&guid.to_ascii_uppercase()) {
                    entry.uninstaller_kind = UninstallerType::Msiexec;
                }
            }
        }
        if entry.uninstaller_kind != UninstallerType::Msiexec {
            return;
        }
        let Some(guid) = entry.bundle_provider_key.as_deref() else {
            return;
        };
        let guid_w = to_wide(guid);
        let state = unsafe { MsiQueryProductStateW(guid_w.as_ptr()) };
        if state != INSTALLSTATE_DEFAULT && state != INSTALLSTATE_ABSENT {
            return;
        }

        if entry.display_name.trim().is_empty() {
            if let Some(name) = query_msi_info(&guid_w, "InstalledProductName")
                .or_else(|| query_msi_info(&guid_w, "ProductName"))
            {
                entry.display_name = name;
            }
        }
        if entry.display_version.trim().is_empty() {
            if let Some(v) = query_msi_info(&guid_w, "VersionString")
                .or_else(|| query_msi_info(&guid_w, "Version"))
            {
                entry.display_version = v;
            }
        }
        if entry.publisher.trim().is_empty() {
            if let Some(p) = query_msi_info(&guid_w, "Publisher") {
                entry.publisher = p;
            }
        }
        if entry.install_location.is_none() {
            if let Some(loc) = query_msi_info(&guid_w, "InstallLocation") {
                let p = PathBuf::from(loc);
                if p.is_dir() {
                    entry.install_location = Some(p);
                }
            }
        }
        if entry.install_source.is_none() {
            if let Some(src) = query_msi_info(&guid_w, "InstallSource") {
                entry.install_source = Some(PathBuf::from(src));
            }
        }
        if entry.uninstaller_full_filename.is_none() {
            if let Some(local_pkg) = query_msi_info(&guid_w, "LocalPackage") {
                let p = PathBuf::from(local_pkg);
                entry.uninstaller_location = p.parent().map(std::path::Path::to_path_buf);
                entry.uninstaller_full_filename = Some(p);
            }
        }
        if entry.display_icon.is_none() {
            entry.display_icon = query_msi_info(&guid_w, "ProductIcon");
        }
        if entry.about_url.is_none() {
            entry.about_url = query_msi_info(&guid_w, "HelpLink")
                .or_else(|| query_msi_info(&guid_w, "URLUpdateInfo"))
                .or_else(|| query_msi_info(&guid_w, "URLInfoAbout"));
        }
        if entry.install_date.is_none() {
            entry.install_date = query_msi_info(&guid_w, "InstallDate");
        }
    });

    // Fast registry fallback for MSI entries still missing InstallLocation:
    // resolves shared directory from Installer\UserData\S-1-5-18\Components (prevents
    // DirectoryFactory from flagging C:\Program Files\dotnet as an unregistered portable app).
    let need_info: HashMap<String, usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.uninstaller_kind == UninstallerType::Msiexec
                && (e.install_location.is_none() || e.sorted_executables.is_empty())
        })
        .filter_map(|(idx, e)| {
            e.bundle_provider_key
                .as_deref()
                .and_then(pack_msi_guid)
                .map(|packed| (packed, idx))
        })
        .collect();

    if !need_info.is_empty() {
        let userdata_root = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData";
        let sids = enum_reg_subkeys(RegHive::LocalMachine, userdata_root, RegView::Key64);
        let mut comp_paths: Vec<String> = Vec::new();
        for sid in sids {
            let comp_root = format!(r"{userdata_root}\{sid}\Components");
            for sub in enum_reg_subkeys(RegHive::LocalMachine, &comp_root, RegView::Key64) {
                comp_paths.push(format!(r"{comp_root}\{sub}"));
            }
        }
        let hits: Vec<(usize, Option<PathBuf>, Option<PathBuf>)> = comp_paths
            .par_iter()
            .flat_map_iter(|sub_path| {
                let mut local = Vec::new();
                if let Some(vals) =
                    read_reg_values_map(RegHive::LocalMachine, sub_path, RegView::Key64)
                {
                    for (_key_lc, (orig_name, val_data)) in vals {
                        let packed = orig_name.to_ascii_uppercase();
                        let Some(&idx) = need_info.get(&packed) else {
                            continue;
                        };
                        if let RegValue::String(raw_p) = val_data {
                            let clean = raw_p.trim().trim_start_matches(['?', '*']);
                            if clean.len() >= 4
                                && clean.as_bytes().get(1).is_some_and(|&b| b == b':')
                            {
                                let path = PathBuf::from(clean);
                                let exe_opt = (path
                                    .extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                                    && path.is_file())
                                .then(|| path.clone());
                                let root_dir = extract_program_root_dir(&path);
                                if root_dir.is_some() || exe_opt.is_some() {
                                    local.push((idx, root_dir, exe_opt));
                                }
                            }
                        }
                    }
                }
                local
            })
            .collect();

        let mut dir_votes: HashMap<usize, HashMap<String, (PathBuf, usize)>> = HashMap::new();
        let mut exe_map: HashMap<usize, Vec<PathBuf>> = HashMap::new();
        for (idx, root_opt, exe_opt) in hits {
            if let Some(root_dir) = root_opt {
                let key = root_dir.to_string_lossy().to_ascii_lowercase();
                let votes = dir_votes.entry(idx).or_default();
                let weight = if exe_opt.is_some() { 5 } else { 1 };
                votes
                    .entry(key)
                    .and_modify(|(_, c)| *c += weight)
                    .or_insert((root_dir, weight));
            }
            if let Some(exe) = exe_opt {
                exe_map.entry(idx).or_default().push(exe);
            }
        }
        for (idx, votes) in dir_votes {
            if entries[idx].install_location.is_none() {
                if let Some((best_dir, _)) = votes.into_values().max_by_key(|(_, c)| *c) {
                    if best_dir.is_dir() {
                        entries[idx].install_location = Some(best_dir);
                    }
                }
            }
        }
        for (idx, exes) in exe_map {
            if entries[idx].sorted_executables.is_empty() && !exes.is_empty() {
                entries[idx].sorted_executables = exes;
            }
        }
    }
}

/// Converts `{AABBCCDD-EEFF-GGHH-IIJJ-KKLLMMNNOOPP}` -> MSI packed 32-char hex string.
fn pack_msi_guid(guid: &str) -> Option<String> {
    const PATTERN: &[usize] = &[8, 4, 4, 2, 2, 2, 2, 2, 2, 2, 2];
    let hex: String = guid.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = String::with_capacity(32);
    let mut pos = 0usize;
    for &len in PATTERN {
        let seg = &hex[pos..pos + len];
        for c in seg.chars().rev() {
            out.push(c.to_ascii_uppercase());
        }
        pos += len;
    }
    Some(out)
}

/// Maps a component path like `C:\Program Files\dotnet\sdk\...\foo.dll` to its top app directory `C:\Program Files\dotnet`.
fn extract_program_root_dir(p: &Path) -> Option<PathBuf> {
    let comps: Vec<_> = p.components().collect();
    if comps.len() < 4 {
        return p.parent().map(Path::to_path_buf);
    }
    let s = p.to_string_lossy().to_ascii_lowercase();
    let base_depth = if s.contains(r"\program files (x86)\")
        || s.contains(r"\program files\")
        || s.contains(r"\application files\")
        || s.contains(r"\applications\")
        || s.contains(r"\games\")
        || s.contains(r"\apps\")
    {
        3
    } else {
        return p.parent().map(Path::to_path_buf);
    };
    if comps.len() > base_depth {
        let mut buf = PathBuf::new();
        for c in &comps[..=base_depth] {
            buf.push(c.as_os_str());
        }
        Some(buf)
    } else {
        p.parent().map(Path::to_path_buf)
    }
}
