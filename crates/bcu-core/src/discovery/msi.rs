//! Native MSI (`msi.dll`) enumeration and metadata enrichment.

use crate::model::{AppEntry, UninstallerType};
use crate::win32::{from_wide_nul, to_wide};
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::PathBuf;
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
}
