//! BCUninstaller confidence scoring system (`ConfidenceRecords` & `ConfidenceGenerators` 1:1 parity).

use crate::metadata::sift4_distance;
use crate::model::{AppEntry, ConfidenceLevel};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ConfidencePart {
    pub points: i32,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct ConfidenceScore {
    pub parts: Vec<ConfidencePart>,
}

impl ConfidenceScore {
    pub fn add(&mut self, points: i32, reason: impl Into<String>) {
        self.parts.push(ConfidencePart {
            points,
            reason: reason.into(),
        });
    }

    pub fn extend(&mut self, other: &ConfidenceScore) {
        self.parts.extend(other.parts.iter().cloned());
    }

    pub fn raw_score(&self) -> i32 {
        self.parts.iter().map(|p| p.points).sum()
    }

    pub fn level(&self) -> ConfidenceLevel {
        ConfidenceLevel::from_score(self.raw_score(), !self.parts.is_empty())
    }
}

pub fn rec_company_match() -> ConfidencePart {
    ConfidencePart {
        points: 4,
        reason: "Publisher / company name matched".to_string(),
    }
}
pub fn rec_company_mismatch() -> ConfidencePart {
    ConfidencePart {
        points: -2,
        reason: "Publisher / company name did not match".to_string(),
    }
}
pub fn rec_all_subdirs_matched() -> ConfidencePart {
    ConfidencePart {
        points: 4,
        reason: "All subdirectories matched".to_string(),
    }
}
pub fn rec_dir_still_used() -> ConfidencePart {
    ConfidencePart {
        points: -7,
        reason: "Directory is still used by another installed application".to_string(),
    }
}
pub fn rec_explicit_connection() -> ConfidencePart {
    ConfidencePart {
        points: 4,
        reason: "Explicit executable or install path connection".to_string(),
    }
}
pub fn rec_item_equals_company() -> ConfidencePart {
    ConfidencePart {
        points: -2,
        reason: "Item name matches publisher/company name".to_string(),
    }
}
pub fn rec_product_perfect_match() -> ConfidencePart {
    ConfidencePart {
        points: 2,
        reason: "Product name matched closely".to_string(),
    }
}
pub fn rec_product_dodgy_match() -> ConfidencePart {
    ConfidencePart {
        points: -2,
        reason: "Product name matched loosely".to_string(),
    }
}
pub fn rec_questionable_dir_name() -> ConfidencePart {
    ConfidencePart {
        points: -3,
        reason: "Generic folder name (install/settings/config/users/data)".to_string(),
    }
}
pub fn rec_uninstaller_reg_key() -> ConfidencePart {
    ConfidencePart {
        points: 20,
        reason: "Direct uninstaller registry key".to_string(),
    }
}
pub fn rec_is_store_app() -> ConfidencePart {
    ConfidencePart {
        points: -10,
        reason: "Windows Store / MSIX package".to_string(),
    }
}
pub fn rec_empty_folder() -> ConfidencePart {
    ConfidencePart {
        points: 4,
        reason: "Folder is empty".to_string(),
    }
}
pub fn rec_executables_present() -> ConfidencePart {
    ConfidencePart {
        points: -4,
        reason: "Executable files present inside folder".to_string(),
    }
}
pub fn rec_files_present() -> ConfidencePart {
    ConfidencePart {
        points: 0,
        reason: "Non-executable files present".to_string(),
    }
}
pub fn rec_many_files_present() -> ConfidencePart {
    ConfidencePart {
        points: -2,
        reason: "More than 100 files inside folder".to_string(),
    }
}
pub fn rec_name_still_used() -> ConfidencePart {
    ConfidencePart {
        points: -4,
        reason: "Program name matches another installed entry".to_string(),
    }
}
pub fn rec_no_subdirs() -> ConfidencePart {
    ConfidencePart {
        points: 2,
        reason: "No subdirectories present".to_string(),
    }
}
pub fn rec_publisher_still_used() -> ConfidencePart {
    ConfidencePart {
        points: -4,
        reason: "Publisher matches another installed entry".to_string(),
    }
}
pub fn rec_similar_named_app() -> ConfidencePart {
    ConfidencePart {
        points: -2,
        reason: "Similar-named installed application exists".to_string(),
    }
}
pub fn rec_directly_inside_known() -> ConfidencePart {
    ConfidencePart {
        points: -1,
        reason: "Directly inside a Windows known folder".to_string(),
    }
}

pub fn is_questionable_dir_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "install" | "settings" | "config" | "configuration" | "users" | "data"
    )
}

pub fn is_known_user_folder(path: &Path) -> bool {
    static KNOWN_SHELL_LCS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let lc = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    let shell_lcs = KNOWN_SHELL_LCS.get_or_init(|| {
        let mut list: Vec<String> = crate::win32::known_user_shell_dirs()
            .into_iter()
            .map(|p| {
                p.to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_ascii_lowercase()
            })
            .collect();
        for var in [
            "APPDATA",
            "LOCALAPPDATA",
            "PROGRAMDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "USERPROFILE",
            "WINDIR",
        ] {
            if let Ok(val) = std::env::var(var) {
                let v = val.trim_end_matches(['\\', '/']).to_ascii_lowercase();
                list.push(v.clone());
                for sub in ["Programs", "Desktop", "Documents", "Downloads", "Start Menu"] {
                    list.push(format!("{v}\\{}", sub.to_ascii_lowercase()));
                }
            }
        }
        list.sort();
        list.dedup();
        list
    });
    shell_lcs.iter().any(|k| k == &lc)
}

/// Ports `ConfidenceGenerators.MatchStringToProductName`:
/// returns `None` on mismatch, `Some(0|1)` on close match, `Some(>=2)` on loose match.
pub fn match_string_to_product_name(app: &AppEntry, candidate: &str) -> Option<usize> {
    let prod = app.display_name_trimmed().to_ascii_lowercase();
    let cand = candidate.replace('_', " ").to_ascii_lowercase();
    let cand = cand.trim();
    let min_len = prod.chars().count().min(cand.chars().count());
    if min_len <= 4 {
        return None;
    }

    let dist = sift4_distance(&prod, cand, 1);
    if dist <= 1 {
        return Some(dist);
    }

    let pub_lc = app.publisher_trimmed().to_ascii_lowercase();
    if pub_lc.chars().count() > 4 && prod.contains(&pub_lc) {
        let stripped = prod.replace(&pub_lc, "");
        let stripped = stripped.trim();
        if stripped.chars().count() <= 4 {
            return None;
        }
        let d2 = sift4_distance(stripped, cand, 1);
        if d2 <= 1 {
            return Some(d2);
        }
    }

    if cand.contains(&prod) || prod.contains(cand) {
        return Some(2);
    }

    if dist < min_len / 3 {
        return Some(dist);
    }
    None
}

pub fn item_name_equals_company(app: &AppEntry, item_name: &str) -> bool {
    let pub_lc = app.publisher_trimmed().to_ascii_lowercase();
    let prod_lc = app.display_name_trimmed().to_ascii_lowercase();
    let item_lc = item_name.to_ascii_lowercase();
    !pub_lc.is_empty() && pub_lc != prod_lc && pub_lc.contains(&item_lc)
}

/// Ports `ConfidenceGenerators.GenerateConfidence(itemName, itemParentPath, level, app)`.
pub fn generate_confidence(
    app: &AppEntry,
    item_name: &str,
    parent_path: Option<&Path>,
    level: i32,
) -> Option<ConfidenceScore> {
    let sim = match_string_to_product_name(app, item_name)?;
    let mut score = ConfidenceScore::default();
    score.parts.push(if sim < 2 {
        rec_product_perfect_match()
    } else {
        rec_product_dodgy_match()
    });
    score.add(2 - level.abs() * 2, format!("Path depth level {level}"));

    if item_name_equals_company(app, item_name) {
        score.parts.push(rec_item_equals_company());
    }
    if level > 0 {
        if let Some(pp) = parent_path.and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            let pp_lc = pp.replace('_', " ").to_ascii_lowercase();
            let pub_lc = app.publisher_trimmed().to_ascii_lowercase();
            if !pp_lc.is_empty() && pub_lc.contains(&pp_lc) {
                score.parts.push(rec_company_match());
            }
        }
    }
    if let Some(pp) = parent_path {
        if is_known_user_folder(pp) {
            score.parts.push(rec_directly_inside_known());
        }
    }
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CertificateStatus, DiscoverySource, MachineType, UninstallerType};
    use std::path::PathBuf;

    fn sample_app(name: &str, publisher: &str) -> AppEntry {
        AppEntry {
            id: name.to_string(),
            raw_display_name: Some(name.to_string()),
            display_name: name.to_string(),
            publisher: publisher.to_string(),
            display_version: "1.0".to_string(),
            install_date: None,
            estimated_size_kb: 0,
            install_location: Some(PathBuf::from(format!(r"C:\Program Files\{name}"))),
            install_source: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            uninstaller_full_filename: None,
            uninstaller_location: None,
            modify_path: None,
            display_icon: None,
            about_url: None,
            comment: None,
            custom_note: None,
            parent_key_name: None,
            registry_key_name: None,
            registry_path: None,
            bundle_provider_key: None,
            rating_id: None,
            uninstaller_kind: UninstallerType::InnoSetup,
            discovery_source: DiscoverySource::Registry,
            is_64_bit: MachineType::X64,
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
    }

    #[test]
    fn test_confidence_scoring_thresholds() {
        let app = sample_app("Bitwarden", "Bitwarden Inc.");
        let score = generate_confidence(&app, "Bitwarden", Some(Path::new(r"C:\Apps")), 0).unwrap();
        assert_eq!(score.raw_score(), 4); // +2 perfect match + +2 level 0
        assert_eq!(score.level(), ConfidenceLevel::Good);
        // When product == publisher_trimmed, loose substring matches are suppressed just like BCU.
        assert!(generate_confidence(&app, "Bitwarden-temp-cache", Some(Path::new(r"C:\Apps")), 2).is_none());

        let app2 = sample_app("Bitwarden Desktop", "Acme Software Ltd.");
        let dodgy =
            generate_confidence(&app2, "Bitwarden Desktop temp", Some(Path::new(r"C:\Apps")), 2)
                .unwrap();
        assert!(dodgy.raw_score() < 0); // -2 dodgy match + -2 (level 2) = -4
        assert_eq!(dodgy.level(), ConfidenceLevel::Bad);
    }
}
