//! Headless CLI matching `BCU-console` (`help`, `list`, `startups`, `junk`, `uninstall`).

use bcu_core::junk::{delete_junk_nodes, JunkManager, JunkNode};
use bcu_core::startup::{assign_startup_entries, discover_all_startups, discover_fast_startups};
use bcu_core::uninstaller::{
    run_bulk_uninstall_task, BulkUninstallEntry, RestorePointsMode, TaskControl, UninstallStatus,
    UninstallationSettings,
};
use bcu_core::{
    discover_installed_apps, format_kb, AppEntry, ConfidenceLevel, DiscoveryConfig, UninstallList,
};
use std::path::PathBuf;
use std::process::ExitCode;

fn print_help() {
    println!(
        "Bulk-Uninstaller-RS CLI (bcu-cli)\n\
         Usage:\n  \
           bcu-cli help\n  \
           bcu-cli list [/F=json]\n  \
           bcu-cli startups [/F=json]\n  \
           bcu-cli junk <file.bcul|--orphans> [/J=<Confidence>] [/N|--dry-run] [/P|--permanent]\n  \
           bcu-cli uninstall <file.bcul> [/Q] [/N|--dry-run] [/U] [/J[=<Confidence>]]"
    );
}

fn parse_confidence_flag(args: &[String], default_when_absent: Option<ConfidenceLevel>) -> Option<ConfidenceLevel> {
    for a in args {
        let low = a.to_ascii_lowercase();
        if low == "/j" || low == "--junk" {
            return Some(ConfidenceLevel::Good);
        }
        if let Some(val) = low.strip_prefix("/j=").or_else(|| low.strip_prefix("--junk=")) {
            return Some(match val {
                "verygood" | "very_good" | "12" => ConfidenceLevel::VeryGood,
                "questionable" | "7" => ConfidenceLevel::Questionable,
                "bad" | "5" => ConfidenceLevel::Bad,
                _ => ConfidenceLevel::Good,
            });
        }
    }
    default_when_absent
}

fn cli_backup_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Documents")
        .join("BCUninstaller_Backups")
}

fn report_and_maybe_clean_junk(
    nodes: Vec<JunkNode>,
    min_level: ConfidenceLevel,
    simulate: bool,
    permanent: bool,
) {
    if nodes.is_empty() {
        println!("No leftover items found.");
        return;
    }
    println!("\nFound {} leftover item(s):", nodes.len());
    let mut selected_refs: Vec<&JunkNode> = Vec::new();
    for node in &nodes {
        let lvl = node.level();
        let will_clean = lvl >= min_level;
        if will_clean {
            selected_refs.push(node);
        }
        println!(
            "  [{:?} {:+}] [{} | {}] {}{}",
            lvl,
            node.raw_score(),
            node.kind.type_label(),
            node.category,
            node.kind.display_target(),
            if node.size_kb() > 0 {
                format!(" ({})", format_kb(node.size_kb()))
            } else {
                String::new()
            }
        );
    }

    if simulate {
        println!(
            "\n[DRY RUN] Would clean {} item(s) meeting confidence >= {:?}.",
            selected_refs.len(),
            min_level
        );
    } else if !selected_refs.is_empty() {
        let bdir = cli_backup_dir();
        let report = delete_junk_nodes(&selected_refs, !permanent, Some(&bdir));
        println!(
            "\nCleaned {} leftover(s) ({} freed, {} failed){}.",
            report.deleted_count,
            format_kb(report.freed_kb),
            report.failed_count,
            report
                .backup_reg_path
                .as_ref()
                .map(|p| format!(" | .reg backup: {}", p.display()))
                .unwrap_or_default()
        );
        for err in report.errors {
            eprintln!("  Error: {err}");
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_help();
        return ExitCode::SUCCESS;
    };

    match cmd.to_ascii_lowercase().as_str() {
        "help" | "/?" | "--help" | "-h" => {
            print_help();
            ExitCode::SUCCESS
        }
        "list" => {
            let apps = discover_installed_apps(&DiscoveryConfig::default());
            let wants_json = args
                .iter()
                .any(|a| a.eq_ignore_ascii_case("/F=json") || a.eq_ignore_ascii_case("--format=json"));

            if wants_json {
                match serde_json::to_string_pretty(&apps) {
                    Ok(json) => println!("{json}"),
                    Err(err) => {
                        eprintln!("Failed to serialize JSON: {err}");
                        return ExitCode::from(13);
                    }
                }
            } else {
                println!("{:<42} {:<18} {:<24}", "Display Name", "Version", "Kind");
                println!("{}", "-".repeat(86));
                for app in &apps {
                    println!(
                        "{:<42} {:<18} {:<24}",
                        app.display_name.chars().take(40).collect::<String>(),
                        app.display_version.chars().take(16).collect::<String>(),
                        app.uninstaller_kind.display_name()
                    );
                }
                eprintln!("\nTotal discovered (ARP): {}", apps.len());
            }
            ExitCode::SUCCESS
        }
        "startups" => {
            let mut apps = discover_installed_apps(&DiscoveryConfig::default());
            let mut startups = discover_all_startups();
            assign_startup_entries(&mut apps, &mut startups);
            let wants_json = args
                .iter()
                .any(|a| a.eq_ignore_ascii_case("/F=json") || a.eq_ignore_ascii_case("--format=json"));
            if wants_json {
                match serde_json::to_string_pretty(&startups) {
                    Ok(json) => println!("{json}"),
                    Err(err) => {
                        eprintln!("Failed to serialize JSON: {err}");
                        return ExitCode::from(13);
                    }
                }
            } else {
                println!(
                    "{:<30} {:<22} {:<10} {}",
                    "Program", "Kind", "State", "Parent App"
                );
                println!("{}", "-".repeat(86));
                for st in &startups {
                    println!(
                        "{:<30} {:<22} {:<10} {}",
                        st.program_name.chars().take(28).collect::<String>(),
                        st.kind.label().chars().take(20).collect::<String>(),
                        if st.disabled { "Disabled" } else { "Enabled" },
                        st.parent_app_name.as_deref().unwrap_or("-")
                    );
                }
                eprintln!("\nTotal startups/services: {}", startups.len());
            }
            ExitCode::SUCCESS
        }
        "junk" => {
            let Some(target_arg) = args.get(1) else {
                eprintln!("Missing <file.bcul> or --orphans");
                return ExitCode::from(87);
            };
            let min_level = parse_confidence_flag(&args, Some(ConfidenceLevel::Good))
                .unwrap_or(ConfidenceLevel::Good);
            let simulate = args
                .iter()
                .any(|a| a.eq_ignore_ascii_case("/N") || a.eq_ignore_ascii_case("--dry-run"));
            let permanent = args
                .iter()
                .any(|a| a.eq_ignore_ascii_case("/P") || a.eq_ignore_ascii_case("--permanent"));

            let apps = discover_installed_apps(&DiscoveryConfig::default());
            let nodes = if target_arg.eq_ignore_ascii_case("--orphans") {
                JunkManager::scan_program_files_orphans(&apps)
            } else {
                let xml = match std::fs::read_to_string(target_arg) {
                    Ok(x) => x,
                    Err(e) => {
                        eprintln!("Failed reading {target_arg}: {e}");
                        return ExitCode::from(2);
                    }
                };
                let Some(list) = UninstallList::from_bcul_xml(&xml) else {
                    eprintln!("Invalid .bcul XML: {target_arg}");
                    return ExitCode::from(87);
                };
                let targets: Vec<&AppEntry> = apps
                    .iter()
                    .filter(|a| list.test_entry(a) == Some(true))
                    .collect();
                if targets.is_empty() {
                    eprintln!("No installed apps matched {target_arg}");
                    return ExitCode::SUCCESS;
                }
                let startups = discover_fast_startups();
                JunkManager::scan_for_apps(&targets, &apps, &startups)
            };
            report_and_maybe_clean_junk(nodes, min_level, simulate, permanent);
            ExitCode::SUCCESS
        }
        "uninstall" => {
            let Some(bcul_path) = args.get(1) else {
                eprintln!("Missing .bcul path");
                return ExitCode::from(87);
            };
            let xml = match std::fs::read_to_string(bcul_path) {
                Ok(x) => x,
                Err(e) => {
                    eprintln!("Failed reading {bcul_path}: {e}");
                    return ExitCode::from(2);
                }
            };
            let Some(list) = UninstallList::from_bcul_xml(&xml) else {
                eprintln!("Invalid .bcul XML: {bcul_path}");
                return ExitCode::from(87);
            };
            let quiet = args.iter().any(|a| a.eq_ignore_ascii_case("/Q"));
            let simulate = args
                .iter()
                .any(|a| a.eq_ignore_ascii_case("/N") || a.eq_ignore_ascii_case("--dry-run"));
            let junk_min_level = parse_confidence_flag(&args, None);
            let apps = discover_installed_apps(&DiscoveryConfig::default());
            let mut settings = UninstallationSettings::default();
            settings.prefer_quiet = quiet;
            settings.simulate = simulate;
            settings.restore_points_mode = if args.iter().any(|a| a.eq_ignore_ascii_case("/U")) {
                RestorePointsMode::Never
            } else {
                RestorePointsMode::Ask
            };
            let auto_avail = settings.automatizer_exe.is_some();
            let matched: Vec<BulkUninstallEntry> = apps
                .iter()
                .filter(|a| list.test_entry(a) == Some(true))
                .cloned()
                .map(|a| BulkUninstallEntry::from_app(a, quiet, auto_avail))
                .collect();
            if matched.is_empty() {
                eprintln!("No installed apps matched {bcul_path}");
                return ExitCode::SUCCESS;
            }
            println!(
                "Matched {} app(s){}...",
                matched.len(),
                if simulate { " [DRY RUN]" } else { "" }
            );
            let ctrl = TaskControl::new(&matched);
            let done = run_bulk_uninstall_task(matched, settings, ctrl);
            let mut had_failure = false;
            let mut completed_apps: Vec<AppEntry> = Vec::new();
            for entry in done {
                println!(
                    " - {} => {:?}{}",
                    entry.app.display_name,
                    entry.status,
                    entry
                        .error_message
                        .as_deref()
                        .map(|m| format!(" ({m})"))
                        .unwrap_or_default()
                );
                if entry.status == UninstallStatus::Failed {
                    had_failure = true;
                } else if entry.status == UninstallStatus::Completed {
                    completed_apps.push(entry.app);
                }
            }
            if let Some(min_level) = junk_min_level {
                if !completed_apps.is_empty() {
                    let startups = discover_fast_startups();
                    let target_refs: Vec<&AppEntry> = completed_apps.iter().collect();
                    let nodes = JunkManager::scan_for_apps(&target_refs, &apps, &startups);
                    report_and_maybe_clean_junk(nodes, min_level, simulate, false);
                }
            }
            if had_failure {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        _ => {
            eprintln!("Unknown or not-yet-implemented command: {cmd}");
            ExitCode::from(1)
        }
    }
}
