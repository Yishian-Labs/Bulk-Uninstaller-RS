//! Phase 3 bulk uninstaller orchestration, restore points, SimpleDelete, and Target Window/File.

pub mod config;
pub mod engine;
pub mod restore;
pub mod simple_delete;
pub mod target;

pub use config::{discover_automatizer_exe, RestorePointsMode, UninstallationSettings};
pub use engine::{
    build_uninstall_action, check_advanced_collision, check_type_collision, find_related_entries,
    is_quiet_capable, map_exit_code, run_bulk_uninstall_task, run_bulk_uninstall_task_managed,
    run_shell_commands, sort_intelligently, BulkUninstallEntry, BulkUninstallEntryView,
    ExitMapping, ResolvedAction, TaskControl, UninstallProgressSnapshot, UninstallStatus,
};
pub use restore::{sleep_computer, RestorePointGuard, ShutdownPreventer};
pub use simple_delete::{
    find_running_processes_for_apps, find_running_processes_for_apps_ex,
    find_running_processes_for_paths, is_safe_delete_root, query_process_image_path,
    simple_delete_directory, terminate_processes, terminate_single_process, RunningAppProcess,
};
pub use target::{
    capture_window_under_cursor, resolve_lnk_target, resolve_target_path, TargetMatchResult,
    WindowTargetInfo,
};
