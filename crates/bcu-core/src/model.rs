//! Core data models matching BCUninstaller's `ApplicationUninstallerEntry`,
//! `UninstallerType`, `MachineType`, and `ConfidenceLevel`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UninstallerType {
    #[default]
    Unknown,
    Msiexec,
    InnoSetup,
    Steam,
    Nsis,
    InstallShield,
    SdbInst,
    WindowsFeature,
    WindowsUpdate,
    StoreApp,
    SimpleDelete,
    Chocolatey,
    Oculus,
    PowerShell,
    /// Native Rust extension beyond upstream BCU.
    WinGet,
    /// Native Rust extension beyond upstream BCU.
    Scoop,
}

impl UninstallerType {
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::Unknown => "utype.unknown",
            Self::Msiexec => "utype.msiexec",
            Self::InnoSetup => "utype.inno",
            Self::Steam => "utype.steam",
            Self::Nsis => "utype.nsis",
            Self::InstallShield => "utype.installshield",
            Self::SdbInst => "utype.sdbinst",
            Self::WindowsFeature => "utype.winfeature",
            Self::WindowsUpdate => "utype.winupdate",
            Self::StoreApp => "utype.storeapp",
            Self::SimpleDelete => "utype.simpledelete",
            Self::Chocolatey => "utype.chocolatey",
            Self::Oculus => "utype.oculus",
            Self::PowerShell => "utype.powershell",
            Self::WinGet => "utype.winget",
            Self::Scoop => "utype.scoop",
        }
    }

    pub fn display_name_i18n(self, lang: &str) -> &'static str {
        crate::i18n::tr_key(lang, self.i18n_key())
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Msiexec => "Windows Installer (MSI)",
            Self::InnoSetup => "Inno Setup",
            Self::Steam => "Steam",
            Self::Nsis => "NSIS",
            Self::InstallShield => "InstallShield",
            Self::SdbInst => "Application Compatibility (SdbInst)",
            Self::WindowsFeature => "Windows Feature",
            Self::WindowsUpdate => "Windows Update",
            Self::StoreApp => "Microsoft Store App",
            Self::SimpleDelete => "Simple Delete",
            Self::Chocolatey => "Chocolatey",
            Self::Oculus => "Oculus",
            Self::PowerShell => "PowerShell",
            Self::WinGet => "WinGet",
            Self::Scoop => "Scoop",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MachineType {
    #[default]
    Unknown,
    X86,
    X64,
    Ia64,
    Arm64,
}

impl MachineType {
    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Unknown => "arch.unknown",
            Self::X86 => "arch.x86",
            Self::X64 => "arch.x64",
            Self::Ia64 => "arch.ia64",
            Self::Arm64 => "arch.arm64",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::X86 => "32-bit (x86)",
            Self::X64 => "64-bit (x64)",
            Self::Ia64 => "64-bit (IA-64)",
            Self::Arm64 => "64-bit (ARM64)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub enum CertificateStatus {
    #[default]
    Unknown,
    NotFound,
    Unverified,
    Verified,
}

impl CertificateStatus {
    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Unknown => "cert.unknown",
            Self::NotFound => "cert.not_found",
            Self::Unverified => "cert.unverified",
            Self::Verified => "cert.verified",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::NotFound => "Not found",
            Self::Unverified => "Unverified",
            Self::Verified => "Verified",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CertificateInfo {
    pub subject: String,
    pub issuer: String,
    pub verified: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiscoverySource {
    #[default]
    Registry,
    Msi,
    StoreApp,
    Steam,
    Scoop,
    Chocolatey,
    Oculus,
    WinGet,
    WindowsFeature,
    WindowsUpdate,
    Directory,
    ScriptTweak,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum IntegrityStatus {
    #[default]
    Good,
    NoUninstaller,
    NoRegistry,
    MissingBoth,
}

impl IntegrityStatus {
    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Good => "integ.good",
            Self::NoUninstaller => "integ.no_uninst",
            Self::NoRegistry => "integ.no_reg",
            Self::MissingBoth => "integ.missing_both",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Good => "Good",
            Self::NoUninstaller => "No uninstaller",
            Self::NoRegistry => "No registry",
            Self::MissingBoth => "Missing uninstaller & registry",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub enum ConfidenceLevel {
    #[default]
    Unknown = 0,
    Bad = 5,
    Questionable = 7,
    Good = 9,
    VeryGood = 12,
}

impl ConfidenceLevel {
    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::VeryGood => "conf.very_good",
            Self::Good => "conf.good",
            Self::Questionable => "conf.questionable",
            Self::Bad => "conf.bad",
            Self::Unknown => "conf.unknown",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn from_score(score: i32, has_records: bool) -> Self {
        if !has_records {
            Self::Unknown
        } else if score < 0 {
            Self::Bad
        } else if score < 2 {
            Self::Questionable
        } else if score < 5 {
            Self::Good
        } else {
            Self::VeryGood
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryConfig {
    pub scan_registry: bool,
    pub scan_drives: bool,
    pub scan_predefined: bool,
    pub scan_chocolatey: bool,
    pub scan_scoop: bool,
    pub scan_steam: bool,
    pub scan_store_apps: bool,
    pub scan_oculus: bool,
    pub scan_win_features: bool,
    pub scan_win_updates: bool,
    pub scan_winget: bool,
    pub folders_auto_detect: bool,
    pub folders_scan_removable: bool,
    pub custom_program_dirs: Vec<PathBuf>,
    pub test_certificates: bool,
    pub cache_certificates: bool,
    #[serde(default = "default_true_cfg")]
    pub cache_app_info: bool,
    pub compute_sizes: bool,
    pub extract_icons: bool,
    pub quiet_automatization: bool,
    pub quiet_automatization_kill_stuck: bool,
}

fn default_true_cfg() -> bool {
    true
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            scan_registry: true,
            scan_drives: true,
            scan_predefined: true,
            scan_chocolatey: true,
            scan_scoop: true,
            scan_steam: true,
            scan_store_apps: true,
            scan_oculus: true,
            scan_win_features: true,
            scan_win_updates: false,
            scan_winget: false,
            folders_auto_detect: true,
            folders_scan_removable: false,
            custom_program_dirs: Vec::new(),
            test_certificates: true,
            cache_certificates: true,
            cache_app_info: true,
            compute_sizes: true,
            extract_icons: true,
            quiet_automatization: true,
            quiet_automatization_kill_stuck: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub raw_display_name: Option<String>,
    pub display_name: String,
    pub publisher: String,
    pub display_version: String,
    pub install_date: Option<String>,
    pub estimated_size_kb: u64,
    pub install_location: Option<PathBuf>,
    pub install_source: Option<PathBuf>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub uninstaller_full_filename: Option<PathBuf>,
    pub uninstaller_location: Option<PathBuf>,
    pub modify_path: Option<String>,
    pub display_icon: Option<String>,
    pub about_url: Option<String>,
    pub comment: Option<String>,
    pub custom_note: Option<String>,
    pub parent_key_name: Option<String>,
    pub registry_key_name: Option<String>,
    pub registry_path: Option<String>,
    pub bundle_provider_key: Option<String>,
    pub rating_id: Option<String>,
    pub uninstaller_kind: UninstallerType,
    pub discovery_source: DiscoverySource,
    pub is_64_bit: MachineType,
    pub certificate: CertificateStatus,
    pub certificate_info: Option<CertificateInfo>,
    pub system_component: bool,
    pub is_protected: bool,
    pub is_registered: bool,
    pub is_orphaned: bool,
    pub is_update: bool,
    pub is_script_tweak: bool,
    pub is_valid: bool,
    pub is_web_browser: bool,
    pub has_startups: bool,
    pub sorted_executables: Vec<PathBuf>,
    pub additional_junk_paths: Vec<PathBuf>,
    #[serde(skip)]
    pub icon_bytes: Option<Vec<u8>>,
}

impl AppEntry {
    pub fn quiet_uninstall_possible(&self) -> bool {
        self.quiet_uninstall_string
            .as_deref()
            .is_some_and(|s| !s.is_empty())
            || (self.uninstaller_kind == UninstallerType::Msiexec
                && self.bundle_provider_key.is_some())
    }

    pub fn uninstall_possible(&self) -> bool {
        self.uninstall_string
            .as_deref()
            .is_some_and(|s| !s.is_empty())
    }

    pub fn display_name_trimmed(&self) -> String {
        strip_version_from_name(&self.display_name)
    }

    pub fn publisher_trimmed(&self) -> String {
        trim_publisher(&self.publisher)
    }

    pub fn integrity(&self) -> IntegrityStatus {
        let has_unin = self.uninstall_possible()
            || self.uninstaller_kind == UninstallerType::Msiexec
            || self.uninstaller_kind == UninstallerType::StoreApp
            || self.uninstaller_kind == UninstallerType::Steam
            || self.uninstaller_kind == UninstallerType::Chocolatey
            || self.uninstaller_kind == UninstallerType::Scoop
            || self.uninstaller_kind == UninstallerType::WinGet
            || self.uninstaller_kind == UninstallerType::Oculus
            || self.uninstaller_kind == UninstallerType::WindowsFeature
            || self.uninstaller_kind == UninstallerType::WindowsUpdate;
        match (has_unin, self.is_registered) {
            (true, true) => IntegrityStatus::Good,
            (false, true) => IntegrityStatus::NoUninstaller,
            (true, false) => IntegrityStatus::NoRegistry,
            (false, false) => IntegrityStatus::MissingBoth,
        }
    }

    pub fn format_size(&self) -> String {
        format_kb(self.estimated_size_kb)
    }
}

pub fn format_kb(kb: u64) -> String {
    if kb == 0 {
        return "—".to_string();
    }
    const MB: f64 = 1024.0;
    const GB: f64 = 1024.0 * 1024.0;
    let val = kb as f64;
    if val >= GB {
        format!("{:.2} GB", val / GB)
    } else if val >= MB {
        format!("{:.1} MB", val / MB)
    } else {
        format!("{kb} KB")
    }
}

pub fn strip_version_from_name(name: &str) -> String {
    let mut out = Vec::new();
    for tok in name.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | 'v' | 'V'));
        let looks_like_ver = !clean.is_empty()
            && clean.chars().next().is_some_and(|c| c.is_ascii_digit())
            && clean.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '_');
        if looks_like_ver && clean.contains('.') {
            break;
        }
        out.push(tok);
    }
    if out.is_empty() {
        name.trim().to_string()
    } else {
        out.join(" ")
    }
}

pub fn trim_publisher(publisher: &str) -> String {
    let mut s = publisher
        .replace("(R)", "")
        .replace("(r)", "")
        .replace("®", "")
        .replace("™", "")
        .trim()
        .trim_end_matches([',', '.', ' '])
        .to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        let mut trimmed_any = false;
        for suffix in [
            "incorporated",
            "corporation",
            "limited",
            "corp",
            "inc",
            "llc",
            "ltd",
            "gmbh",
        ] {
            if let Some(stripped) = lower.strip_suffix(suffix) {
                if stripped.ends_with(' ') || stripped.ends_with(',') || stripped.ends_with('.') {
                    s.truncate(stripped.len());
                    s = s.trim().trim_end_matches([',', '.', ' ']).to_string();
                    trimmed_any = true;
                    break;
                }
            }
        }
        if !trimmed_any {
            break;
        }
    }
    s
}
