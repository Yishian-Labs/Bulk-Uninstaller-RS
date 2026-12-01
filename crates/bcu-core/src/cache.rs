//! Persistent certificate cache (`CertCache` equivalent) keyed by normalized executable path
//! and last-modified timestamp so unchanged binaries skip `WinVerifyTrust`.

use crate::model::CertificateInfo;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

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
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local)
                .join("Bulk-Uninstaller-RS")
                .join("cert_cache.json");
        }
        PathBuf::from("cert_cache.json")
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
