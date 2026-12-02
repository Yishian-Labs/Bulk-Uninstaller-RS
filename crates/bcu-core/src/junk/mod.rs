//! Phase 4 Junk & Leftovers Engine (`JunkManager`, 22 scanners, confidence scoring,
//! `.reg` backup export, and Recycle Bin / direct cleanup).

pub mod confidence;
pub mod containers;
pub mod scanners;

pub use confidence::{
    generate_confidence, match_string_to_product_name, ConfidencePart, ConfidenceScore,
};
pub use containers::{
    delete_junk_nodes, delete_junk_nodes_with_progress, export_junk_reg_backup, JunkCleanupReport,
    JunkKind, JunkNode,
};
pub use scanners::{JunkManager, JunkScanProgress};
