//! Headless CLI matching `BCU-console` (`help`, `list`, `export`, `uninstall`).

use bcu_core::uninstaller::{
    run_bulk_uninstall_task, BulkUninstallEntry, RestorePointsMode, TaskControl, UninstallStatus,
    UninstallationSettings,
};
use bcu_core::{discover_installed_apps, DiscoveryConfig, UninstallList};
use std::process::ExitCode;

fn print_help() {
    println!(
        "Bulk-Uninstaller-RS CLI (bcu-cli)\n\
         Usage:\n  \
           bcu-cli help\n  \
           bcu-cli list [/F=json]\n  \
           bcu-cli uninstall <file.bcul> [/Q] [/N|--dry-run] [/U] [/V]"
    );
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
                .into_iter()
                .filter(|a| list.test_entry(a) == Some(true))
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
