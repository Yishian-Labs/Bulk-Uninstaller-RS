//! Persistent caches matching BCUninstaller's `CertCache` and `InfoCache` (`AppInfoCache`),
//! stored under `%LOCALAPPDATA%\Bulk-Uninstaller-RS\` (or executable dir in portable mode).

use crate::model::{AppEntry, CertificateInfo, CertificateStatus, MachineType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub fn cache_dir() -> PathBuf {
    if crate::config::AppSettings::is_portable_mode() {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.to_path_buf();
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Bulk-Uninstaller-RS");
    }
    PathBuf::from(".")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedCertEntry {
    pub modified_secs: u64,
    pub info: Option<CertificateInfo>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct CertificateCache {
    pub entries: HashMap<String, CachedCertEntry>,
}

impl CertificateCache {
    pub fn default_path() -> PathBuf {
        cache_dir().join("cert_cache_v2.json")
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn file_mtime_secs(path: &Path) -> Option<u64> {
        std::fs::metadata(path)
            .ok()?
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs())
    }

    pub fn get(&self, path: &Path) -> Option<&Option<CertificateInfo>> {
        let key = path.to_string_lossy().to_ascii_lowercase();
        let mtime = Self::file_mtime_secs(path)?;
        let hit = self.entries.get(&key)?;
        (hit.modified_secs == mtime).then_some(&hit.info)
    }

    pub fn insert(&mut self, path: &Path, info: Option<CertificateInfo>) {
        if let Some(mtime) = Self::file_mtime_secs(path) {
            let key = path.to_string_lossy().to_ascii_lowercase();
            self.entries.insert(
                key,
                CachedCertEntry {
                    modified_secs: mtime,
                    info,
                },
            );
        }
    }
}

/// Cached discovered application metadata matching BCUninstaller's `InfoCache.xml`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CachedAppInfo {
    pub estimated_size_kb: u64,
    pub install_location: Option<PathBuf>,
    pub install_date: Option<String>,
    pub display_icon: Option<String>,
    pub uninstaller_full_filename: Option<PathBuf>,
    pub uninstaller_location: Option<PathBuf>,
    pub quiet_uninstall_string: Option<String>,
    pub about_url: Option<String>,
    pub is_64_bit: MachineType,
    pub sorted_executables: Vec<PathBuf>,
    pub certificate: CertificateStatus,
    pub certificate_info: Option<CertificateInfo>,
    pub cached_at_secs: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AppInfoCache {
    pub entries: HashMap<String, CachedAppInfo>,
}

impl AppInfoCache {
    pub fn default_path() -> PathBuf {
        cache_dir().join("app_cache_v2.json")
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(self) {
            let _ = std::fs::write(path, json);
        }
    }

    fn cache_key(entry: &AppEntry) -> String {
        if let Some(reg) = entry.registry_path.as_deref().filter(|s| !s.is_empty()) {
            reg.to_ascii_lowercase()
        } else if let Some(rid) = entry.rating_id.as_deref().filter(|s| !s.is_empty()) {
            rid.to_ascii_lowercase()
        } else {
            entry.id.to_ascii_lowercase()
        }
    }

    /// Fill only missing / unknown fields on discovered apps from persisted cache.
    pub fn apply_to(&self, apps: &mut [AppEntry]) {
        for app in apps {
            let Some(c) = self.entries.get(&Self::cache_key(app)) else {
                continue;
            };
            if app.estimated_size_kb == 0 && c.estimated_size_kb > 0 {
                app.estimated_size_kb = c.estimated_size_kb;
            }
            if app.install_location.is_none() {
                app.install_location = c.install_location.clone();
            }
            if app.install_date.is_none() {
                app.install_date = c.install_date.clone();
            }
            if app.display_icon.is_none() {
                app.display_icon = c.display_icon.clone();
            }
            if app.uninstaller_full_filename.is_none() {
                app.uninstaller_full_filename = c.uninstaller_full_filename.clone();
            }
            if app.uninstaller_location.is_none() {
                app.uninstaller_location = c.uninstaller_location.clone();
            }
            if app.quiet_uninstall_string.is_none() {
                app.quiet_uninstall_string = c.quiet_uninstall_string.clone();
            }
            if app.about_url.is_none() {
                app.about_url = c.about_url.clone();
            }
            if app.is_64_bit == MachineType::Unknown {
                app.is_64_bit = c.is_64_bit;
            }
            if app.sorted_executables.is_empty() && !c.sorted_executables.is_empty() {
                app.sorted_executables = c.sorted_executables.clone();
            }
            if app.certificate == CertificateStatus::Unknown && c.certificate != CertificateStatus::Unknown {
                app.certificate = c.certificate;
                app.certificate_info = c.certificate_info.clone();
            }
        }
    }

    /// Record resolved metadata back into cache for subsequent startups.
    pub fn update_from(&mut self, apps: &[AppEntry]) {
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        for app in apps {
            if !app.is_registered && app.estimated_size_kb == 0 {
                continue;
            }
            let key = Self::cache_key(app);
            self.entries.insert(
                key,
                CachedAppInfo {
                    estimated_size_kb: app.estimated_size_kb,
                    install_location: app.install_location.clone(),
                    install_date: app.install_date.clone(),
                    display_icon: app.display_icon.clone(),
                    uninstaller_full_filename: app.uninstaller_full_filename.clone(),
                    uninstaller_location: app.uninstaller_location.clone(),
                    quiet_uninstall_string: app.quiet_uninstall_string.clone(),
                    about_url: app.about_url.clone(),
                    is_64_bit: app.is_64_bit,
                    sorted_executables: app.sorted_executables.iter().take(4).cloned().collect(),
                    certificate: app.certificate,
                    certificate_info: app.certificate_info.clone(),
                    cached_at_secs: now,
                },
            );
        }
    }
}

/// Removes both persistent certificate and application metadata cache files.
pub fn clear_all_caches() {
    let _ = std::fs::remove_file(CertificateCache::default_path());
    let _ = std::fs::remove_file(AppInfoCache::default_path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_info_cache_roundtrip_and_apply() {
        let tmp = std::env::temp_dir().join("bcu_rs_app_cache_test.json");
        let _ = std::fs::remove_file(&tmp);

        let mut app = AppEntry {
            id: "Steam App 1222670".to_string(),
            display_name: "The Sims 4".to_string(),
            estimated_size_kb: 26_843_001,
            install_location: Some(PathBuf::from(r"D:\Games\The Sims 4")),
            ..Default::default()
        };
        let mut cache = AppInfoCache::default();
        cache.update_from(&[app.clone()]);
        cache.save(&tmp);

        let loaded = AppInfoCache::load(&tmp);
        app.estimated_size_kb = 0;
        app.install_location = None;
        loaded.apply_to(std::slice::from_mut(&mut app));

        assert_eq!(app.estimated_size_kb, 26_843_001);
        assert_eq!(app.install_location, Some(PathBuf::from(r"D:\Games\The Sims 4")));
        let _ = std::fs::remove_file(&tmp);
    }
}
