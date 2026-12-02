//! Filtering, sorting across all 21 BCU columns, presets, `.bcul` XML list compatibility,
//! and export formatters (`.bat`, `.ps1`, `.json`, advanced clipboard templates).

use crate::model::{format_kb, AppEntry, CertificateStatus, UninstallerType};
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AppField {
    #[default]
    All,
    DisplayName,
    CustomNote,
    Publisher,
    Certificate,
    DisplayVersion,
    InstallDate,
    EstimatedSizeKb,
    HasStartups,
    Is64Bit,
    UninstallString,
    AboutUrl,
    InstallSource,
    InstallLocation,
    UninstallerKind,
    SystemComponent,
    Integrity,
    IsProtected,
    RegistryKeyName,
    BundleProviderKey,
    QuietUninstallString,
    IsOrphaned,
    IsUpdate,
    IsScriptTweak,
    IsValid,
    IsWebBrowser,
}

impl AppField {
    pub const ALL_TARGETS: &'static [Self] = &[
        Self::All,
        Self::DisplayName,
        Self::CustomNote,
        Self::Publisher,
        Self::Certificate,
        Self::DisplayVersion,
        Self::InstallDate,
        Self::EstimatedSizeKb,
        Self::HasStartups,
        Self::Is64Bit,
        Self::UninstallString,
        Self::AboutUrl,
        Self::InstallSource,
        Self::InstallLocation,
        Self::UninstallerKind,
        Self::SystemComponent,
        Self::Integrity,
        Self::IsProtected,
        Self::RegistryKeyName,
        Self::BundleProviderKey,
        Self::QuietUninstallString,
        Self::IsOrphaned,
        Self::IsUpdate,
        Self::IsScriptTweak,
        Self::IsValid,
        Self::IsWebBrowser,
    ];

    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::All => "col.all_props",
            Self::DisplayName => "col.name",
            Self::CustomNote => "col.note",
            Self::Publisher => "col.publisher",
            Self::Certificate => "col.certificate",
            Self::DisplayVersion => "col.version",
            Self::InstallDate => "col.install_date",
            Self::EstimatedSizeKb => "col.size",
            Self::HasStartups => "col.startup",
            Self::Is64Bit => "col.is64",
            Self::UninstallString => "col.uninstall_cmd",
            Self::AboutUrl => "col.about_url",
            Self::InstallSource => "col.install_src",
            Self::InstallLocation => "col.install_loc",
            Self::UninstallerKind => "col.kind",
            Self::SystemComponent => "col.syscomp",
            Self::Integrity => "col.integrity",
            Self::IsProtected => "col.protected",
            Self::RegistryKeyName => "col.reg_key",
            Self::BundleProviderKey => "col.guid",
            Self::QuietUninstallString => "col.quiet_cmd",
            Self::IsOrphaned => "col.unregistered",
            Self::IsUpdate => "col.update",
            Self::IsScriptTweak => "col.script_tweak",
            Self::IsValid => "col.valid",
            Self::IsWebBrowser => "col.web_browser",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All properties",
            Self::DisplayName => "Name",
            Self::CustomNote => "Custom Note",
            Self::Publisher => "Publisher",
            Self::Certificate => "Certificate",
            Self::DisplayVersion => "Version",
            Self::InstallDate => "Install Date",
            Self::EstimatedSizeKb => "Size",
            Self::HasStartups => "Startup",
            Self::Is64Bit => "64-bit / Arch",
            Self::UninstallString => "Uninstall command",
            Self::AboutUrl => "About URL",
            Self::InstallSource => "Install Source",
            Self::InstallLocation => "Install Location",
            Self::UninstallerKind => "Uninstaller Kind",
            Self::SystemComponent => "System Component",
            Self::Integrity => "Integrity",
            Self::IsProtected => "Protected",
            Self::RegistryKeyName => "Registry key",
            Self::BundleProviderKey => "Product code",
            Self::QuietUninstallString => "Quiet uninstall command",
            Self::IsOrphaned => "Unregistered / Orphaned",
            Self::IsUpdate => "Update",
            Self::IsScriptTweak => "Script Tweak",
            Self::IsValid => "Valid",
            Self::IsWebBrowser => "Web Browser",
        }
    }

    pub const fn bcul_id(self) -> &'static str {
        match self {
            Self::All => "",
            Self::DisplayName => "DisplayName",
            Self::CustomNote => "CustomNote",
            Self::Publisher => "Publisher",
            Self::Certificate => "Certificate",
            Self::DisplayVersion => "DisplayVersion",
            Self::InstallDate => "InstallDate",
            Self::EstimatedSizeKb => "EstimatedSize",
            Self::HasStartups => "HasStartups",
            Self::Is64Bit => "Is64Bit",
            Self::UninstallString => "UninstallString",
            Self::AboutUrl => "AboutUrl",
            Self::InstallSource => "InstallSource",
            Self::InstallLocation => "InstallLocation",
            Self::UninstallerKind => "UninstallerKind",
            Self::SystemComponent => "SystemComponent",
            Self::Integrity => "Integrity",
            Self::IsProtected => "IsProtected",
            Self::RegistryKeyName => "RegistryKeyName",
            Self::BundleProviderKey => "BundleProviderKey",
            Self::QuietUninstallString => "QuietUninstallString",
            Self::IsOrphaned => "IsOrphaned",
            Self::IsUpdate => "IsUpdate",
            Self::IsScriptTweak => "IsScriptTweak",
            Self::IsValid => "IsValid",
            Self::IsWebBrowser => "IsWebBrowser",
        }
    }

    pub fn from_bcul_id(id: &str) -> Self {
        match id.trim() {
            "DisplayName" | "RawDisplayName" => Self::DisplayName,
            "CustomNote" => Self::CustomNote,
            "Publisher" => Self::Publisher,
            "Certificate" => Self::Certificate,
            "DisplayVersion" => Self::DisplayVersion,
            "InstallDate" => Self::InstallDate,
            "EstimatedSize" => Self::EstimatedSizeKb,
            "HasStartups" => Self::HasStartups,
            "Is64Bit" => Self::Is64Bit,
            "UninstallString" => Self::UninstallString,
            "AboutUrl" => Self::AboutUrl,
            "InstallSource" => Self::InstallSource,
            "InstallLocation" => Self::InstallLocation,
            "UninstallerKind" => Self::UninstallerKind,
            "SystemComponent" => Self::SystemComponent,
            "Integrity" => Self::Integrity,
            "IsProtected" => Self::IsProtected,
            "RegistryKeyName" => Self::RegistryKeyName,
            "BundleProviderKey" => Self::BundleProviderKey,
            "QuietUninstallString" => Self::QuietUninstallString,
            "IsOrphaned" => Self::IsOrphaned,
            "IsUpdate" => Self::IsUpdate,
            "IsScriptTweak" => Self::IsScriptTweak,
            "IsValid" => Self::IsValid,
            "IsWebBrowser" => Self::IsWebBrowser,
            _ => Self::All,
        }
    }

    pub fn extract(self, app: &AppEntry) -> String {
        match self {
            Self::All => String::new(),
            Self::DisplayName => app.display_name.clone(),
            Self::CustomNote => app.custom_note.clone().unwrap_or_default(),
            Self::Publisher => app.publisher.clone(),
            Self::Certificate => app.certificate.label().to_string(),
            Self::DisplayVersion => app.display_version.clone(),
            Self::InstallDate => app.install_date.clone().unwrap_or_default(),
            Self::EstimatedSizeKb => app.format_size(),
            Self::HasStartups => yes_no(app.has_startups).to_string(),
            Self::Is64Bit => app.is_64_bit.label().to_string(),
            Self::UninstallString => app.uninstall_string.clone().unwrap_or_default(),
            Self::AboutUrl => app.about_url.clone().unwrap_or_default(),
            Self::InstallSource => app
                .install_source
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            Self::InstallLocation => app
                .install_location
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            Self::UninstallerKind => app.uninstaller_kind.display_name().to_string(),
            Self::SystemComponent => yes_no(app.system_component).to_string(),
            Self::Integrity => app.integrity().label().to_string(),
            Self::IsProtected => yes_no(app.is_protected).to_string(),
            Self::RegistryKeyName => app.registry_key_name.clone().unwrap_or_default(),
            Self::BundleProviderKey => app.bundle_provider_key.clone().unwrap_or_default(),
            Self::QuietUninstallString => app.quiet_uninstall_string.clone().unwrap_or_default(),
            Self::IsOrphaned => bool_str(app.is_orphaned).to_string(),
            Self::IsUpdate => bool_str(app.is_update).to_string(),
            Self::IsScriptTweak => bool_str(app.is_script_tweak).to_string(),
            Self::IsValid => bool_str(app.is_valid).to_string(),
            Self::IsWebBrowser => bool_str(app.is_web_browser).to_string(),
        }
    }
}

const fn yes_no(b: bool) -> &'static str {
    if b {
        "Yes"
    } else {
        "No"
    }
}

const fn bool_str(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

/// All 21 table columns from BCUninstaller's main list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SortColumn {
    #[default]
    Name,
    CustomNote,
    Publisher,
    Certificate,
    Version,
    InstallDate,
    Size,
    Startup,
    Arch64,
    UninstallCommand,
    AboutUrl,
    InstallSource,
    InstallLocation,
    UninstallerKind,
    SystemComponent,
    Integrity,
    Protected,
    RegistryKey,
    ProductCode,
    QuietUninstallCommand,
    Source,
}

impl SortColumn {
    pub const ALL: &'static [Self] = &[
        Self::Name,
        Self::CustomNote,
        Self::Publisher,
        Self::Certificate,
        Self::Version,
        Self::InstallDate,
        Self::Size,
        Self::Startup,
        Self::Arch64,
        Self::UninstallCommand,
        Self::AboutUrl,
        Self::InstallSource,
        Self::InstallLocation,
        Self::UninstallerKind,
        Self::SystemComponent,
        Self::Integrity,
        Self::Protected,
        Self::RegistryKey,
        Self::ProductCode,
        Self::QuietUninstallCommand,
        Self::Source,
    ];

    pub fn header_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Name => "col.name",
            Self::CustomNote => "col.note",
            Self::Publisher => "col.publisher",
            Self::Certificate => "col.certificate",
            Self::Version => "col.version",
            Self::InstallDate => "col.install_date",
            Self::Size => "col.size",
            Self::Startup => "col.startup",
            Self::Arch64 => "col.is64",
            Self::UninstallCommand => "col.uninstall_cmd",
            Self::AboutUrl => "col.about_url",
            Self::InstallSource => "col.install_src",
            Self::InstallLocation => "col.install_loc",
            Self::UninstallerKind => "col.kind",
            Self::SystemComponent => "col.syscomp",
            Self::Integrity => "col.integrity",
            Self::Protected => "col.protected",
            Self::RegistryKey => "col.reg_key",
            Self::ProductCode => "col.guid",
            Self::QuietUninstallCommand => "col.quiet_cmd",
            Self::Source => "settings.det.grp_sources",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn header(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::CustomNote => "Custom Note",
            Self::Publisher => "Publisher",
            Self::Certificate => "Certificate",
            Self::Version => "Version",
            Self::InstallDate => "Install Date",
            Self::Size => "Size",
            Self::Startup => "Startup",
            Self::Arch64 => "64-bit",
            Self::UninstallCommand => "Uninstall command",
            Self::AboutUrl => "About URL",
            Self::InstallSource => "Install Source",
            Self::InstallLocation => "Install Location",
            Self::UninstallerKind => "Uninstaller Kind",
            Self::SystemComponent => "System Component",
            Self::Integrity => "Integrity",
            Self::Protected => "Protected",
            Self::RegistryKey => "Registry key",
            Self::ProductCode => "Product code",
            Self::QuietUninstallCommand => "Quiet uninstall command",
            Self::Source => "Source",
        }
    }

    pub const fn width(self) -> f64 {
        match self {
            Self::Name => 240.0,
            Self::CustomNote => 140.0,
            Self::Publisher => 170.0,
            Self::Certificate => 105.0,
            Self::Version => 105.0,
            Self::InstallDate => 100.0,
            Self::Size => 92.0,
            Self::Startup => 74.0,
            Self::Arch64 => 105.0,
            Self::UninstallCommand => 220.0,
            Self::AboutUrl => 180.0,
            Self::InstallSource => 180.0,
            Self::InstallLocation => 220.0,
            Self::UninstallerKind => 145.0,
            Self::SystemComponent => 115.0,
            Self::Integrity => 115.0,
            Self::Protected => 82.0,
            Self::RegistryKey => 190.0,
            Self::ProductCode => 240.0,
            Self::QuietUninstallCommand => 220.0,
            Self::Source => 95.0,
        }
    }

    pub fn cell_text_i18n(self, app: &AppEntry, lang: &str) -> String {
        let yn = |b: bool| {
            crate::i18n::tr_key(lang, if b { "common.yes" } else { "common.no" }).to_string()
        };
        match self {
            Self::Name => app.display_name.clone(),
            Self::CustomNote => app.custom_note.clone().unwrap_or_default(),
            Self::Publisher => app.publisher.clone(),
            Self::Certificate => app.certificate.label_i18n(lang).to_string(),
            Self::Version => app.display_version.clone(),
            Self::InstallDate => app.install_date.clone().unwrap_or_default(),
            Self::Size => app.format_size(),
            Self::Startup => yn(app.has_startups),
            Self::Arch64 => app.is_64_bit.label_i18n(lang).to_string(),
            Self::UninstallCommand => app.uninstall_string.clone().unwrap_or_default(),
            Self::AboutUrl => app.about_url.clone().unwrap_or_default(),
            Self::InstallSource => app
                .install_source
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            Self::InstallLocation => app
                .install_location
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            Self::UninstallerKind => app.uninstaller_kind.display_name_i18n(lang).to_string(),
            Self::SystemComponent => yn(app.system_component),
            Self::Integrity => app.integrity().label_i18n(lang).to_string(),
            Self::Protected => yn(app.is_protected),
            Self::RegistryKey => app.registry_key_name.clone().unwrap_or_default(),
            Self::ProductCode => app.bundle_provider_key.clone().unwrap_or_default(),
            Self::QuietUninstallCommand => app.quiet_uninstall_string.clone().unwrap_or_default(),
            Self::Source => format!("{:?}", app.discovery_source),
        }
    }

    pub fn cell_text(self, app: &AppEntry) -> String {
        match self {
            Self::Name => app.display_name.clone(),
            Self::CustomNote => app.custom_note.clone().unwrap_or_default(),
            Self::Publisher => app.publisher.clone(),
            Self::Certificate => app.certificate.label().to_string(),
            Self::Version => app.display_version.clone(),
            Self::InstallDate => app.install_date.clone().unwrap_or_default(),
            Self::Size => app.format_size(),
            Self::Startup => yes_no(app.has_startups).to_string(),
            Self::Arch64 => app.is_64_bit.label().to_string(),
            Self::UninstallCommand => app.uninstall_string.clone().unwrap_or_default(),
            Self::AboutUrl => app.about_url.clone().unwrap_or_default(),
            Self::InstallSource => app
                .install_source
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            Self::InstallLocation => app
                .install_location
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            Self::UninstallerKind => app.uninstaller_kind.display_name().to_string(),
            Self::SystemComponent => yes_no(app.system_component).to_string(),
            Self::Integrity => app.integrity().label().to_string(),
            Self::Protected => yes_no(app.is_protected).to_string(),
            Self::RegistryKey => app.registry_key_name.clone().unwrap_or_default(),
            Self::ProductCode => app.bundle_provider_key.clone().unwrap_or_default(),
            Self::QuietUninstallCommand => app.quiet_uninstall_string.clone().unwrap_or_default(),
            Self::Source => format!("{:?}", app.discovery_source),
        }
    }
}

pub fn sort_app_indices(indices: &mut [usize], apps: &[AppEntry], col: SortColumn, asc: bool) {
    indices.sort_by(|&ia, &ib| {
        let a = &apps[ia];
        let b = &apps[ib];
        let ord = match col {
            SortColumn::Size => a.estimated_size_kb.cmp(&b.estimated_size_kb),
            SortColumn::Certificate => a.certificate.cmp(&b.certificate),
            SortColumn::Startup => a.has_startups.cmp(&b.has_startups),
            SortColumn::SystemComponent => a.system_component.cmp(&b.system_component),
            SortColumn::Protected => a.is_protected.cmp(&b.is_protected),
            _ => col
                .cell_text(a)
                .to_ascii_lowercase()
                .cmp(&col.cell_text(b).to_ascii_lowercase()),
        };
        let tie = a
            .display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase());
        let final_ord = ord.then(tie);
        if asc {
            final_ord
        } else {
            final_ord.reverse()
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ComparisonMethod {
    Equals,
    Any,
    #[default]
    Contains,
    StartsWith,
    EndsWith,
    Regex,
}

impl ComparisonMethod {
    pub const ALL: &'static [Self] = &[
        Self::Contains,
        Self::Equals,
        Self::Any,
        Self::StartsWith,
        Self::EndsWith,
        Self::Regex,
    ];

    pub fn label_i18n(self, lang: &str) -> &'static str {
        let key = match self {
            Self::Equals => "cmp.equals",
            Self::Any => "cmp.any",
            Self::Contains => "cmp.contains",
            Self::StartsWith => "cmp.starts_with",
            Self::EndsWith => "cmp.ends_with",
            Self::Regex => "cmp.regex",
        };
        crate::i18n::tr_key(lang, key)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Equals => "Equals",
            Self::Any => "Any word",
            Self::Contains => "Contains",
            Self::StartsWith => "Starts with",
            Self::EndsWith => "Ends with",
            Self::Regex => "Regex",
        }
    }

    pub const fn bcul_name(self) -> &'static str {
        match self {
            Self::Equals => "Equals",
            Self::Any => "Any",
            Self::Contains => "Contains",
            Self::StartsWith => "StartsWith",
            Self::EndsWith => "EndsWith",
            Self::Regex => "Regex",
        }
    }

    pub fn from_bcul_name(s: &str) -> Self {
        match s.trim() {
            "Equals" => Self::Equals,
            "Any" => Self::Any,
            "StartsWith" => Self::StartsWith,
            "EndsWith" => Self::EndsWith,
            "Regex" => Self::Regex,
            _ => Self::Contains,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterCondition {
    pub enabled: bool,
    pub invert_results: bool,
    pub comparison_method: ComparisonMethod,
    pub filter_text: String,
    pub target_property: AppField,
}

impl Default for FilterCondition {
    fn default() -> Self {
        Self {
            enabled: true,
            invert_results: false,
            comparison_method: ComparisonMethod::Contains,
            filter_text: String::new(),
            target_property: AppField::All,
        }
    }
}

impl FilterCondition {
    pub fn test_entry(&self, app: &AppEntry) -> Option<bool> {
        let needle = self.filter_text.trim();
        if !self.enabled || needle.is_empty() {
            return None;
        }
        let matched = if self.target_property == AppField::All {
            const FREE_TEXT_FIELDS: &[AppField] = &[
                AppField::DisplayName,
                AppField::CustomNote,
                AppField::Publisher,
                AppField::DisplayVersion,
                AppField::UninstallString,
                AppField::AboutUrl,
                AppField::InstallSource,
                AppField::InstallLocation,
                AppField::RegistryKeyName,
                AppField::BundleProviderKey,
                AppField::QuietUninstallString,
            ];
            FREE_TEXT_FIELDS
                .iter()
                .any(|f| self.match_str(&f.extract(app), needle))
        } else {
            self.match_str(&self.target_property.extract(app), needle)
        };
        Some(if self.invert_results { !matched } else { matched })
    }

    fn match_str(&self, haystack: &str, needle: &str) -> bool {
        let h_lc = haystack.to_ascii_lowercase();
        let n_lc = needle.to_ascii_lowercase();
        match self.comparison_method {
            ComparisonMethod::Equals => h_lc == n_lc,
            ComparisonMethod::Contains => h_lc.contains(&n_lc),
            ComparisonMethod::StartsWith => h_lc.starts_with(&n_lc),
            ComparisonMethod::EndsWith => h_lc.ends_with(&n_lc),
            ComparisonMethod::Any => n_lc
                .split_whitespace()
                .any(|tok| !tok.is_empty() && h_lc.contains(tok)),
            ComparisonMethod::Regex => RegexBuilder::new(needle)
                .case_insensitive(true)
                .build()
                .is_ok_and(|re| re.is_match(haystack)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    pub exclude: bool,
    pub enabled: bool,
    pub conditions: Vec<FilterCondition>,
}

impl Filter {
    pub fn test_entry(&self, app: &AppEntry) -> Option<bool> {
        if !self.enabled {
            return None;
        }
        let mut any_applied = false;
        for cond in &self.conditions {
            if let Some(res) = cond.test_entry(app) {
                any_applied = true;
                if !res {
                    return Some(false);
                }
            }
        }
        any_applied.then_some(true)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallList {
    pub enabled: bool,
    pub filters: Vec<Filter>,
}

impl Default for UninstallList {
    fn default() -> Self {
        Self {
            enabled: true,
            filters: Vec::new(),
        }
    }
}

impl UninstallList {
    pub fn test_entry(&self, app: &AppEntry) -> Option<bool> {
        if !self.enabled || self.filters.is_empty() {
            return None;
        }
        let mut has_include = false;
        let mut include_matched = false;
        let mut has_exclude = false;

        for f in self.filters.iter().filter(|f| f.enabled) {
            if f.exclude {
                has_exclude = true;
                if f.test_entry(app) == Some(true) {
                    return Some(false);
                }
            } else {
                has_include = true;
                if f.test_entry(app) == Some(true) {
                    include_matched = true;
                }
            }
        }

        if has_include {
            Some(include_matched)
        } else if has_exclude {
            Some(true)
        } else {
            None
        }
    }

    /// Serializes to BCU-compatible `<UninstallList>` XML format.
    pub fn to_bcul_xml(&self) -> String {
        let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<UninstallList>\n");
        xml.push_str(&format!("  <Enabled>{}</Enabled>\n  <Filters>\n", self.enabled));
        for f in &self.filters {
            xml.push_str("    <Filter>\n");
            xml.push_str(&format!("      <Name>{}</Name>\n", xml_escape(&f.name)));
            xml.push_str(&format!("      <Exclude>{}</Exclude>\n", f.exclude));
            xml.push_str(&format!("      <Enabled>{}</Enabled>\n", f.enabled));
            xml.push_str("      <ComparisonEntries>\n");
            for c in &f.conditions {
                xml.push_str("        <FilterCondition>\n");
                xml.push_str(&format!("          <Enabled>{}</Enabled>\n", c.enabled));
                xml.push_str(&format!(
                    "          <InvertResults>{}</InvertResults>\n",
                    c.invert_results
                ));
                xml.push_str(&format!(
                    "          <ComparisonMethod>{}</ComparisonMethod>\n",
                    c.comparison_method.bcul_name()
                ));
                xml.push_str(&format!(
                    "          <FilterText>{}</FilterText>\n",
                    xml_escape(&c.filter_text)
                ));
                xml.push_str(&format!(
                    "          <TargetPropertyId>{}</TargetPropertyId>\n",
                    xml_escape(c.target_property.bcul_id())
                ));
                xml.push_str("        </FilterCondition>\n");
            }
            xml.push_str("      </ComparisonEntries>\n");
            xml.push_str("    </Filter>\n");
        }
        xml.push_str("  </Filters>\n</UninstallList>\n");
        xml
    }

    /// Parses a BCUninstaller `.bcul` XML file (handles UTF-8/UTF-16 BOM & whitespace).
    pub fn from_bcul_xml(raw: &str) -> Option<Self> {
        let trimmed = raw.trim_start_matches('\u{FEFF}').trim();
        if !trimmed.contains("<UninstallList") {
            return None;
        }
        let enabled = extract_tag(trimmed, "Enabled")
            .map(|s| !s.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let mut filters = Vec::new();

        for f_block in extract_blocks(trimmed, "Filter") {
            let name = extract_tag(f_block, "Name")
                .map(xml_unescape)
                .unwrap_or_default();
            let exclude = extract_tag(f_block, "Exclude")
                .is_some_and(|s| s.eq_ignore_ascii_case("true"));
            let f_enabled = extract_tag(f_block, "Enabled")
                .map(|s| !s.eq_ignore_ascii_case("false"))
                .unwrap_or(true);

            let mut conditions = Vec::new();
            for c_block in extract_blocks(f_block, "FilterCondition") {
                let c_enabled = extract_tag(c_block, "Enabled")
                    .map(|s| !s.eq_ignore_ascii_case("false"))
                    .unwrap_or(true);
                let invert = extract_tag(c_block, "InvertResults")
                    .is_some_and(|s| s.eq_ignore_ascii_case("true"));
                let method = extract_tag(c_block, "ComparisonMethod")
                    .map(ComparisonMethod::from_bcul_name)
                    .unwrap_or(ComparisonMethod::Contains);
                let text = extract_tag(c_block, "FilterText")
                    .map(xml_unescape)
                    .unwrap_or_default();
                let target = extract_tag(c_block, "TargetPropertyId")
                    .map(AppField::from_bcul_id)
                    .unwrap_or(AppField::All);
                conditions.push(FilterCondition {
                    enabled: c_enabled,
                    invert_results: invert,
                    comparison_method: method,
                    filter_text: text,
                    target_property: target,
                });
            }

            filters.push(Filter {
                name,
                exclude,
                enabled: f_enabled,
                conditions,
            });
        }

        Some(Self { enabled, filters })
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}

fn extract_tag<'a>(src: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = src.find(&open)? + open.len();
    let end = src[start..].find(&close)? + start;
    Some(src[start..end].trim())
}

fn extract_blocks<'a>(src: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut blocks = Vec::new();
    let mut pos = 0usize;
    while let Some(s) = src[pos..].find(&open) {
        let abs_s = pos + s + open.len();
        let Some(e) = src[abs_s..].find(&close) else {
            break;
        };
        let abs_e = abs_s + e;
        blocks.push(&src[abs_s..abs_e]);
        pos = abs_e + close.len();
    }
    blocks
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BasicFilterState {
    pub search: FilterCondition,
    pub hide_microsoft: bool,
    pub display_orphans: bool,
    pub show_system_components: bool,
    pub show_protected: bool,
    pub show_tweaks: bool,
    pub show_updates: bool,
    pub show_win_features: bool,
    pub show_store_apps: bool,
    pub show_winget: bool,
}

impl Default for BasicFilterState {
    fn default() -> Self {
        Self {
            search: FilterCondition::default(),
            hide_microsoft: false,
            display_orphans: true,
            show_system_components: false,
            show_protected: false,
            show_tweaks: true,
            show_updates: false,
            show_win_features: true,
            show_store_apps: true,
            show_winget: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPreset {
    Default,
    OnlyBasic,
    OnlySystemComponents,
    Everything,
    OnlyAutostart,
    OnlyWebBrowsers,
    CategoryTweaks,
    CategoryUnregistered,
    CategoryUpdates,
    CategoryInvalid,
    CategoryWindowsFeatures,
    CategoryStoreApps,
}

impl BasicFilterState {
    pub fn apply_preset(&mut self, preset: FilterPreset) {
        match preset {
            FilterPreset::Default => {
                self.search.filter_text.clear();
                self.search.target_property = AppField::All;
                self.search.invert_results = false;
                self.display_orphans = true;
                self.hide_microsoft = true;
                self.show_system_components = false;
                self.show_protected = false;
                self.show_updates = false;
                self.show_win_features = false;
                self.show_store_apps = true;
                self.show_tweaks = true;
                self.show_winget = true;
            }
            FilterPreset::OnlyBasic => {
                self.search.filter_text.clear();
                self.search.target_property = AppField::All;
                self.display_orphans = false;
                self.hide_microsoft = true;
                self.show_system_components = false;
                self.show_protected = false;
                self.show_updates = false;
                self.show_win_features = false;
                self.show_tweaks = false;
                self.show_store_apps = true;
                self.show_winget = true;
            }
            FilterPreset::OnlySystemComponents => {
                self.search.target_property = AppField::SystemComponent;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "Yes".to_string();
                self.search.invert_results = false;
                self.display_orphans = false;
                self.hide_microsoft = false;
                self.show_system_components = true;
                self.show_protected = false;
                self.show_updates = false;
                self.show_win_features = true;
                self.show_store_apps = true;
                self.show_tweaks = true;
                self.show_winget = true;
            }
            FilterPreset::Everything => {
                self.search.filter_text.clear();
                self.search.target_property = AppField::All;
                self.search.invert_results = false;
                self.display_orphans = true;
                self.hide_microsoft = false;
                self.show_system_components = true;
                self.show_protected = true;
                self.show_updates = true;
                self.show_win_features = true;
                self.show_store_apps = true;
                self.show_tweaks = true;
                self.show_winget = true;
            }
            FilterPreset::OnlyAutostart => {
                self.apply_preset(FilterPreset::Everything);
                self.search.target_property = AppField::HasStartups;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "Yes".to_string();
            }
            FilterPreset::OnlyWebBrowsers => {
                self.apply_preset(FilterPreset::Everything);
                self.search.target_property = AppField::IsWebBrowser;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "True".to_string();
            }
            FilterPreset::CategoryTweaks => {
                self.apply_preset(FilterPreset::Everything);
                self.search.target_property = AppField::IsScriptTweak;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "True".to_string();
            }
            FilterPreset::CategoryUnregistered => {
                self.apply_preset(FilterPreset::Everything);
                self.search.target_property = AppField::IsOrphaned;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "True".to_string();
            }
            FilterPreset::CategoryUpdates => {
                self.show_updates = true;
                self.search.target_property = AppField::IsUpdate;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "True".to_string();
            }
            FilterPreset::CategoryInvalid => {
                self.apply_preset(FilterPreset::Everything);
                self.search.target_property = AppField::IsValid;
                self.search.comparison_method = ComparisonMethod::Equals;
                self.search.filter_text = "False".to_string();
            }
            FilterPreset::CategoryWindowsFeatures => {
                self.show_win_features = true;
                self.search.target_property = AppField::UninstallerKind;
                self.search.comparison_method = ComparisonMethod::Contains;
                self.search.filter_text = "Windows Feature".to_string();
            }
            FilterPreset::CategoryStoreApps => {
                self.show_store_apps = true;
                self.search.target_property = AppField::UninstallerKind;
                self.search.comparison_method = ComparisonMethod::Contains;
                self.search.filter_text = "Store App".to_string();
            }
        }
    }

    pub fn matches(&self, app: &AppEntry) -> bool {
        if self.hide_microsoft && app.publisher.to_ascii_lowercase().contains("microsoft") {
            return false;
        }
        if !self.display_orphans && app.is_orphaned {
            return false;
        }
        if !self.show_system_components && app.system_component {
            return false;
        }
        if !self.show_protected && app.is_protected {
            return false;
        }
        if !self.show_tweaks && app.is_script_tweak {
            return false;
        }
        if !self.show_updates && app.is_update {
            return false;
        }
        if !self.show_win_features && app.uninstaller_kind == UninstallerType::WindowsFeature {
            return false;
        }
        if !self.show_store_apps && app.uninstaller_kind == UninstallerType::StoreApp {
            return false;
        }
        if !self.show_winget && app.uninstaller_kind == UninstallerType::WinGet {
            return false;
        }
        if let Some(passed) = self.search.test_entry(app) {
            return passed;
        }
        true
    }

    /// Converts current basic filter state into an equivalent `UninstallList` (`.bcul`).
    pub fn into_uninstall_list(&self) -> UninstallList {
        let mut filters = Vec::new();
        if !self.search.filter_text.trim().is_empty() {
            filters.push(Filter {
                name: format!("Search: {}", self.search.filter_text.trim()),
                exclude: false,
                enabled: true,
                conditions: vec![self.search.clone()],
            });
        }
        if self.hide_microsoft {
            filters.push(Filter {
                name: "Hide Microsoft".to_string(),
                exclude: true,
                enabled: true,
                conditions: vec![FilterCondition {
                    enabled: true,
                    invert_results: false,
                    comparison_method: ComparisonMethod::Contains,
                    filter_text: "Microsoft".to_string(),
                    target_property: AppField::Publisher,
                }],
            });
        }
        if !self.show_system_components {
            filters.push(Filter {
                name: "Hide System Components".to_string(),
                exclude: true,
                enabled: true,
                conditions: vec![FilterCondition {
                    enabled: true,
                    invert_results: false,
                    comparison_method: ComparisonMethod::Equals,
                    filter_text: "Yes".to_string(),
                    target_property: AppField::SystemComponent,
                }],
            });
        }
        if !self.show_protected {
            filters.push(Filter {
                name: "Hide Protected".to_string(),
                exclude: true,
                enabled: true,
                conditions: vec![FilterCondition {
                    enabled: true,
                    invert_results: false,
                    comparison_method: ComparisonMethod::Equals,
                    filter_text: "Yes".to_string(),
                    target_property: AppField::IsProtected,
                }],
            });
        }
        UninstallList {
            enabled: true,
            filters,
        }
    }
}

pub fn export_batch_script(apps: &[&AppEntry]) -> String {
    let mut out = String::from("@echo off\r\nREM Generated by Bulk-Uninstaller-RS\r\n");
    for app in apps {
        if let Some(cmd) = app
            .quiet_uninstall_string
            .as_deref()
            .or(app.uninstall_string.as_deref())
        {
            out.push_str(&format!("REM {}\r\n{cmd}\r\n", app.display_name));
        }
    }
    out.push_str("pause\r\nexit\r\n");
    out
}

pub fn export_store_ps1(apps: &[&AppEntry]) -> String {
    let mut out = String::from("# Generated by Bulk-Uninstaller-RS\r\n");
    for app in apps {
        if app.uninstaller_kind == UninstallerType::StoreApp {
            if let Some(full_name) = app.registry_key_name.as_deref() {
                out.push_str(&format!(
                    "Remove-AppxPackage -Package '{full_name}' -Confirm:$false\r\n"
                ));
            }
        }
    }
    out
}

/// Exports selected applications to BCUninstaller-compatible XML summary format.
pub fn export_apps_xml(apps: &[&AppEntry]) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ArrayOfApplicationUninstallerEntry>\n");
    for a in apps {
        xml.push_str("  <ApplicationUninstallerEntry>\n");
        xml.push_str(&format!("    <DisplayName>{}</DisplayName>\n", xml_escape(&a.display_name)));
        xml.push_str(&format!("    <Publisher>{}</Publisher>\n", xml_escape(&a.publisher)));
        xml.push_str(&format!("    <DisplayVersion>{}</DisplayVersion>\n", xml_escape(&a.display_version)));
        if let Some(d) = a.install_date.as_deref() {
            xml.push_str(&format!("    <InstallDate>{}</InstallDate>\n", xml_escape(d)));
        }
        xml.push_str(&format!("    <EstimatedSize>{}</EstimatedSize>\n", a.estimated_size_kb));
        xml.push_str(&format!("    <Is64Bit>{:?}</Is64Bit>\n", a.is_64_bit));
        xml.push_str(&format!("    <UninstallerKind>{:?}</UninstallerKind>\n", a.uninstaller_kind));
        xml.push_str(&format!("    <IsRegistered>{}</IsRegistered>\n", a.is_registered));
        xml.push_str(&format!("    <IsProtected>{}</IsProtected>\n", a.is_protected));
        xml.push_str(&format!("    <SystemComponent>{}</SystemComponent>\n", a.system_component));
        if let Some(p) = a.install_location.as_ref() {
            xml.push_str(&format!("    <InstallLocation>{}</InstallLocation>\n", xml_escape(&p.to_string_lossy())));
        }
        if let Some(s) = a.uninstall_string.as_deref() {
            xml.push_str(&format!("    <UninstallString>{}</UninstallString>\n", xml_escape(s)));
        }
        if let Some(q) = a.quiet_uninstall_string.as_deref() {
            xml.push_str(&format!("    <QuietUninstallString>{}</QuietUninstallString>\n", xml_escape(q)));
        }
        if let Some(r) = a.registry_path.as_deref() {
            xml.push_str(&format!("    <RegistryPath>{}</RegistryPath>\n", xml_escape(r)));
        }
        if let Some(g) = a.bundle_provider_key.as_deref() {
            xml.push_str(&format!("    <BundleProviderKey>{}</BundleProviderKey>\n", xml_escape(g)));
        }
        if let Some(u) = a.about_url.as_deref() {
            xml.push_str(&format!("    <AboutUrl>{}</AboutUrl>\n", xml_escape(u)));
        }
        xml.push_str("  </ApplicationUninstallerEntry>\n");
    }
    xml.push_str("</ArrayOfApplicationUninstallerEntry>\n");
    xml
}

pub fn format_clipboard_template(app: &AppEntry, pattern: &str) -> String {
    let mut s = pattern.to_string();
    let pairs: &[(&str, String)] = &[
        ("{DisplayName}", app.display_name.clone()),
        ("{Publisher}", app.publisher.clone()),
        ("{DisplayVersion}", app.display_version.clone()),
        ("{BundleProviderKey}", app.bundle_provider_key.clone().unwrap_or_default()),
        ("{UninstallString}", app.uninstall_string.clone().unwrap_or_default()),
        ("{QuietUninstallString}", app.quiet_uninstall_string.clone().unwrap_or_default()),
        ("{RegistryPath}", app.registry_path.clone().unwrap_or_default()),
        ("{RegistryKeyName}", app.registry_key_name.clone().unwrap_or_default()),
        (
            "{InstallLocation}",
            app.install_location
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
        ),
        ("{EstimatedSize}", format_kb(app.estimated_size_kb)),
        ("{AboutUrl}", app.about_url.clone().unwrap_or_default()),
        ("{CustomNote}", app.custom_note.clone().unwrap_or_default()),
    ];
    for (k, v) in pairs {
        s = s.replace(k, v);
    }
    s
}

/// Semantic row tint color matching BCUninstaller's row color legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowCategoryColor {
    VerifiedCert,
    UnverifiedCert,
    InvalidOrMissing,
    Orphaned,
    WindowsFeature,
    StoreApp,
    Default,
}

impl RowCategoryColor {
    pub fn classify(app: &AppEntry, highlight_special: bool, test_invalid: bool, test_certs: bool) -> Self {
        if highlight_special {
            match app.uninstaller_kind {
                UninstallerType::WindowsFeature => return Self::WindowsFeature,
                UninstallerType::StoreApp => return Self::StoreApp,
                _ => {}
            }
            if app.is_orphaned {
                return Self::Orphaned;
            }
        }
        if test_invalid && !app.is_valid {
            return Self::InvalidOrMissing;
        }
        if test_certs {
            match app.certificate {
                CertificateStatus::Verified => return Self::VerifiedCert,
                CertificateStatus::Unverified => return Self::UnverifiedCert,
                _ => {}
            }
        }
        Self::Default
    }

    pub const fn argb(self, colorblind: bool, alpha: u8) -> Option<(u8, u8, u8, u8)> {
        match (self, colorblind) {
            (Self::VerifiedCert, false) => Some((alpha, 204, 255, 204)),      // #CCFFCC
            (Self::VerifiedCert, true) => Some((alpha, 246, 56, 45)),         // #F6382D
            (Self::UnverifiedCert, false) => Some((alpha, 187, 221, 255)),    // #BBDDFF
            (Self::UnverifiedCert, true) => Some((alpha, 252, 141, 89)),      // #FC8D59
            (Self::InvalidOrMissing, false) => Some((alpha, 224, 224, 224)),  // #E0E0E0
            (Self::InvalidOrMissing, true) => Some((alpha, 81, 137, 211)),    // #5189D3
            (Self::Orphaned, false) => Some((alpha, 255, 219, 205)),          // #FFDBCD
            (Self::Orphaned, true) => Some((alpha, 145, 191, 219)),           // #91BFDB
            (Self::WindowsFeature, false) => Some((alpha, 231, 207, 255)),    // #E7CFFF
            (Self::WindowsFeature, true) => Some((alpha, 254, 224, 144)),     // #FEE090
            (Self::StoreApp, false) => Some((alpha, 163, 255, 255)),          // #A3FFFF
            (Self::StoreApp, true) => Some((alpha, 201, 218, 222)),           // #C9DADE
            (Self::Default, _) => None,
        }
    }

    /// Returns `(row_bg_argb, left_accent_argb)` calibrated for dark or light mode.
    /// Light mode preserves original BCUninstaller pastel row fills (`#CCFFCC`, `#BBDDFF`, etc.).
    pub const fn row_fill_and_accent(
        self,
        is_dark: bool,
        colorblind: bool,
    ) -> Option<((u8, u8, u8, u8), (u8, u8, u8, u8))> {
        if is_dark {
            self.dark_row_fill_and_accent(colorblind)
        } else if let Some((_, r, g, b)) = self.argb(colorblind, 230) {
            Some(((235, r, g, b), (255, r, g, b)))
        } else {
            None
        }
    }

    /// Returns the solid swatch / treemap fill color matching the active theme legend.
    pub const fn legend_and_treemap_argb(
        self,
        is_dark: bool,
        colorblind: bool,
        alpha: u8,
    ) -> Option<(u8, u8, u8, u8)> {
        if is_dark {
            match self.dark_row_fill_and_accent(colorblind) {
                Some((_, (_, r, g, b))) => Some((alpha, r, g, b)),
                None => None,
            }
        } else {
            self.argb(colorblind, alpha)
        }
    }

    /// Returns `(row_bg_argb, left_accent_argb)` calibrated for crisp legibility over dark Mica.
    pub const fn dark_row_fill_and_accent(
        self,
        colorblind: bool,
    ) -> Option<((u8, u8, u8, u8), (u8, u8, u8, u8))> {
        match (self, colorblind) {
            (Self::VerifiedCert, false) => {
                Some(((64, 34, 155, 84), (245, 74, 222, 128))) // Emerald
            }
            (Self::VerifiedCert, true) => {
                Some(((68, 210, 48, 40), (245, 246, 56, 45)))
            }
            (Self::UnverifiedCert, false) => {
                Some(((68, 45, 118, 215), (245, 96, 165, 250))) // Sky Blue
            }
            (Self::UnverifiedCert, true) => {
                Some(((68, 220, 118, 56), (245, 252, 141, 89)))
            }
            (Self::InvalidOrMissing, false) => {
                Some(((56, 110, 118, 129), (220, 156, 163, 175))) // Slate Gray
            }
            (Self::InvalidOrMissing, true) => {
                Some(((64, 65, 118, 190), (245, 81, 137, 211)))
            }
            (Self::Orphaned, false) => {
                Some(((72, 204, 96, 62), (245, 251, 146, 60))) // Coral / Unregistered
            }
            (Self::Orphaned, true) => {
                Some(((64, 112, 165, 200), (245, 145, 191, 219)))
            }
            (Self::WindowsFeature, false) => {
                Some(((68, 142, 82, 214), (245, 192, 132, 252))) // Violet
            }
            (Self::WindowsFeature, true) => {
                Some(((64, 218, 185, 96), (245, 254, 224, 144)))
            }
            (Self::StoreApp, false) => {
                Some(((64, 24, 172, 194), (245, 34, 211, 238))) // Cyan
            }
            (Self::StoreApp, true) => {
                Some(((58, 155, 182, 192), (235, 201, 218, 222)))
            }
            (Self::Default, _) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bcul_roundtrip() {
        let mut state = BasicFilterState::default();
        state.apply_preset(FilterPreset::Default);
        state.search.filter_text = "Steam".to_string();
        let list = state.into_uninstall_list();
        let xml = list.to_bcul_xml();
        let parsed = UninstallList::from_bcul_xml(&xml).expect("valid bcul xml");
        assert_eq!(parsed.filters.len(), list.filters.len());
        assert_eq!(parsed.filters[0].conditions[0].filter_text, "Steam");
    }
}
