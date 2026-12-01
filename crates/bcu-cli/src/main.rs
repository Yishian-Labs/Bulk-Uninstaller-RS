//! Headless CLI matching `BCU-console` (`help`, `list`, `export`, `uninstall`).

use bcu_core::{discover_installed_apps, DiscoveryConfig};
use std::process::ExitCode;

fn print_help() {
    println!(
        "Bulk-Uninstaller-RS CLI (bcu-cli)\n\
         Usage:\n  \
           bcu-cli help\n  \
           bcu-cli list [/F=json]\n  \
           bcu-cli export <path> [/F=json]  (Phase 5)\n  \
           bcu-cli uninstall <file.bcul> [/Q] [/U] [/V] [/N|--dry-run] [/J[=<Level>]]  (Phase 5)"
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
        _ => {
            eprintln!("Unknown or not-yet-implemented command: {cmd}");
            ExitCode::from(1)
        }
    }
}
