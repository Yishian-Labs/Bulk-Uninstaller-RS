//! Junk containers (`FileSystemJunk`, `RegistryKeyJunk`, `RegistryValueJunk`, `StartupJunk`),
//! `.reg` v5 backup exporter, and safe Recycle Bin / permanent deleter.

use crate::junk::confidence::ConfidenceScore;
use crate::model::ConfidenceLevel;
use crate::startup::{delete_startup_entry, StartupEntryItem};
use crate::uninstaller::{is_safe_delete_root, simple_delete_directory};
use crate::win32::{
    export_reg_key_v5, parse_reg_path, reg_delete_tree, reg_delete_value,
};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum JunkKind {
    FileSystem {
        path: PathBuf,
        is_dir: bool,
        size_kb: u64,
    },
    RegistryKey {
        full_path: String,
    },
    RegistryValue {
        full_path: String,
        value_name: String,
    },
    Startup {
        entry: StartupEntryItem,
    },
}

impl JunkKind {
    pub fn display_target(&self) -> String {
        match self {
            Self::FileSystem { path, .. } => path.to_string_lossy().to_string(),
            Self::RegistryKey { full_path } => full_path.clone(),
            Self::RegistryValue {
                full_path,
                value_name,
            } => format!("{full_path} -> [{value_name}]"),
            Self::Startup { entry } => {
                format!("{} ({})", entry.program_name, entry.location_display)
            }
        }
    }

    pub const fn type_label(&self) -> &'static str {
        match self {
            Self::FileSystem { is_dir: true, .. } => "Folder",
            Self::FileSystem { is_dir: false, .. } => "File",
            Self::RegistryKey { .. } => "Registry Key",
            Self::RegistryValue { .. } => "Registry Value",
            Self::Startup { .. } => "Startup Entry",
        }
    }
}

#[derive(Debug, Clone)]
pub struct JunkNode {
    pub id: String,
    pub app_id: String,
    pub app_name: String,
    pub category: &'static str,
    pub scanner: &'static str,
    pub kind: JunkKind,
    pub confidence: ConfidenceScore,
    pub selected: bool,
}

impl JunkNode {
    pub fn level(&self) -> ConfidenceLevel {
        self.confidence.level()
    }

    pub fn raw_score(&self) -> i32 {
        self.confidence.raw_score()
    }

    pub fn size_kb(&self) -> u64 {
        match &self.kind {
            JunkKind::FileSystem { size_kb, .. } => *size_kb,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct JunkCleanupReport {
    pub deleted_count: usize,
    pub failed_count: usize,
    pub freed_kb: u64,
    pub backup_reg_path: Option<PathBuf>,
    pub errors: Vec<String>,
}

/// Builds a combined `.reg` (`Windows Registry Editor Version 5.00`) backup string
/// for all selected Registry junk entries.
pub fn export_junk_reg_backup(nodes: &[&JunkNode]) -> String {
    let mut out = String::new();
    let mut seen_keys = std::collections::HashSet::new();
    for node in nodes {
        let reg_path = match &node.kind {
            JunkKind::RegistryKey { full_path }
            | JunkKind::RegistryValue { full_path, .. } => Some(full_path.as_str()),
            JunkKind::Startup { entry } => entry.registry_path.as_deref(),
            JunkKind::FileSystem { .. } => None,
        };
        if let Some(rp) = reg_path {
            if seen_keys.insert(rp.to_ascii_lowercase()) {
                if let Some((hive, sub)) = parse_reg_path(rp) {
                    export_reg_key_v5(hive, &sub, 4, &mut out);
                }
            }
        }
    }
    out
}

/// Safely removes selected junk items (`move_to_trash` uses Windows Recycle Bin),
/// automatically saving a `.reg` backup first whenever Registry keys/values are deleted.
pub fn delete_junk_nodes(
    nodes: &[&JunkNode],
    move_to_trash: bool,
    backup_dir: Option<&Path>,
) -> JunkCleanupReport {
    delete_junk_nodes_with_progress(nodes, move_to_trash, backup_dir, |_, _, _| {})
}

/// Same as `delete_junk_nodes`, ordering `Startup` entries first (matching BCUninstaller)
/// and invoking `on_progress(done, total, current_target)` as each node is processed.
pub fn delete_junk_nodes_with_progress<F>(
    nodes: &[&JunkNode],
    move_to_trash: bool,
    backup_dir: Option<&Path>,
    mut on_progress: F,
) -> JunkCleanupReport
where
    F: FnMut(usize, usize, &str),
{
    let mut report = JunkCleanupReport::default();

    let reg_backup = export_junk_reg_backup(nodes);
    if !reg_backup.is_empty() {
        if let Some(bdir) = backup_dir {
            if std::fs::create_dir_all(bdir).is_ok() {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let out_path = bdir.join(format!("bcu_junk_backup_{ts}.reg"));
                if std::fs::write(&out_path, reg_backup).is_ok() {
                    report.backup_reg_path = Some(out_path);
                }
            }
        }
    }

    // BCU executes Startup removals before FileSystem & Registry deletions.
    let mut ordered: Vec<&JunkNode> = nodes.to_vec();
    ordered.sort_by_key(|n| match n.kind {
        JunkKind::Startup { .. } => 0u8,
        JunkKind::FileSystem { .. } => 1u8,
        JunkKind::RegistryValue { .. } | JunkKind::RegistryKey { .. } => 2u8,
    });
    let total = ordered.len();

    for (idx, node) in ordered.iter().enumerate() {
        let target_label = node.kind.display_target();
        on_progress(idx, total, &target_label);
        let res = match &node.kind {
            JunkKind::FileSystem { path, is_dir, .. } => {
                if *is_dir && !is_safe_delete_root(path) {
                    Err(format!("Refusing to delete protected folder: {}", path.display()))
                } else if !path.exists() {
                    Ok(())
                } else if move_to_trash {
                    trash::delete(path).map_err(|e| format!("Recycle Bin failed: {e}"))
                } else if *is_dir {
                    simple_delete_directory(path, false).map(|_| ())
                } else {
                    std::fs::remove_file(path)
                        .map_err(|e| format!("Failed deleting {}: {e}", path.display()))
                }
            }
            JunkKind::RegistryKey { full_path } => {
                if let Some((hive, sub)) = parse_reg_path(full_path) {
                    reg_delete_tree(hive, &sub)
                } else {
                    Err(format!("Invalid registry key path: {full_path}"))
                }
            }
            JunkKind::RegistryValue {
                full_path,
                value_name,
            } => {
                if let Some((hive, sub)) = parse_reg_path(full_path) {
                    reg_delete_value(hive, &sub, value_name)
                } else {
                    Err(format!("Invalid registry key path: {full_path}"))
                }
            }
            JunkKind::Startup { entry } => delete_startup_entry(entry, None),
        };

        match res {
            Ok(()) => {
                report.deleted_count += 1;
                report.freed_kb += node.size_kb();
            }
            Err(err) => {
                report.failed_count += 1;
                report.errors.push(format!("{target_label}: {err}"));
            }
        }
        on_progress(idx + 1, total, &target_label);
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::junk::confidence::rec_explicit_connection;

    #[test]
    fn test_delete_junk_nodes_temp_dir_and_protected_guard() {
        let temp_root = std::env::temp_dir().join(format!(
            "bcu_junk_test_{}",
            std::process::id()
        ));
        let junk_dir = temp_root.join("AppLeftover");
        let _ = std::fs::create_dir_all(&junk_dir);
        let file_path = junk_dir.join("cache.dat");
        std::fs::write(&file_path, b"12345678").expect("write temp junk");

        let mut conf = ConfidenceScore::default();
        conf.parts.push(rec_explicit_connection());

        let node_fs = JunkNode {
            id: "test::fs".to_string(),
            app_id: "app".to_string(),
            app_name: "TestApp".to_string(),
            category: "AppData",
            scanner: "Test",
            kind: JunkKind::FileSystem {
                path: junk_dir.clone(),
                is_dir: true,
                size_kb: 12,
            },
            confidence: conf.clone(),
            selected: true,
        };
        let node_protected = JunkNode {
            id: "test::prot".to_string(),
            app_id: "app".to_string(),
            app_name: "TestApp".to_string(),
            category: "Protected",
            scanner: "Test",
            kind: JunkKind::FileSystem {
                path: PathBuf::from(r"C:\Windows"),
                is_dir: true,
                size_kb: 1,
            },
            confidence: conf,
            selected: true,
        };

        let report = delete_junk_nodes(&[&node_fs, &node_protected], false, None);
        assert_eq!(report.deleted_count, 1);
        assert_eq!(report.freed_kb, 12);
        assert_eq!(report.failed_count, 1);
        assert!(!junk_dir.exists());
        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
