//! Headless CLI matching `BCU-console` (`help`, `list`, `startups`, `junk`, `uninstall`).

use bcu_core::junk::{delete_junk_nodes, JunkManager, JunkNode};
use bcu_core::startup::{assign_startup_entries, discover_all_startups, discover_fast_startups};
use bcu_core::uninstaller::{
    run_bulk_uninstall_task, BulkUninstallEntry, RestorePointsMode, TaskControl, UninstallStatus,
    UninstallationSettings,
};
use bcu_core::{
    discover_installed_apps, export_batch_script, export_store_ps1, format_kb, AppEntry,
    AppSettings, ConfidenceLevel, DiscoveryConfig, UninstallList,
};
use std::path::PathBuf;
use std::process::ExitCode;

fn print_help() {
    println!(
        "Bulk-Uninstaller-RS CLI (bcu-cli)\n\
         Usage:\n  \
           bcu-cli help\n  \
           bcu-cli list [/Q] [/U] [/V] [/F=json|xml]\n  \
           bcu-cli export <output.(xml|bcul|json|bat|ps1)> [<filter.bcul>] [/Q] [/U]\n  \
           bcu-cli startups [/F=json]\n  \
           bcu-cli junk <file.bcul|--orphans> [/J=<Confidence>] [/N|--dry-run] [/P|--permanent]\n  \
           bcu-cli uninstall <file.bcul> [/Q] [/N|--dry-run] [/U] [/V] [/J[=<Confidence>]]"
    );
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn apps_to_xml(apps: &[&AppEntry]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ArrayOfApplicationEntry>\n");
    for a in apps {
        out.push_str("  <ApplicationEntry>\n");
        out.push_str(&format!("    <DisplayName>{}</DisplayName>\n", xml_escape(&a.display_name)));
        out.push_str(&format!("    <Publisher>{}</Publisher>\n", xml_escape(&a.publisher)));
        out.push_str(&format!("    <DisplayVersion>{}</DisplayVersion>\n", xml_escape(&a.display_version)));
        out.push_str(&format!("    <EstimatedSizeKb>{}</EstimatedSizeKb>\n", a.estimated_size_kb));
        out.push_str(&format!("    <UninstallerKind>{}</UninstallerKind>\n", xml_escape(a.uninstaller_kind.display_name())));
        out.push_str(&format!("    <Certificate>{}</Certificate>\n", xml_escape(a.certificate.label())));
        if let Some(loc) = a.install_location.as_ref() {
            out.push_str(&format!("    <InstallLocation>{}</InstallLocation>\n", xml_escape(&loc.to_string_lossy())));
        }
        if let Some(us) = a.uninstall_string.as_deref() {
            out.push_str(&format!("    <UninstallString>{}</UninstallString>\n", xml_escape(us)));
        }
        if let Some(qs) = a.quiet_uninstall_string.as_deref() {
            out.push_str(&format!("    <QuietUninstallString>{}</QuietUninstallString>\n", xml_escape(qs)));
        }
        if let Some(rp) = a.registry_path.as_deref() {
            out.push_str(&format!("    <RegistryPath>{}</RegistryPath>\n", xml_escape(rp)));
        }
        out.push_str("  </ApplicationEntry>\n");
    }
    out.push_str("</ArrayOfApplicationEntry>\n");
    out
}

fn has_flag(args: &[String], short: &str, long: &str) -> bool {
    args.iter()
        .any(|a| a.eq_ignore_ascii_case(short) || a.eq_ignore_ascii_case(long))
}

fn parse_format_flag(args: &[String]) -> &'static str {
    for a in args {
        let low = a.to_ascii_lowercase();
        if low == "/f=json" || low == "--format=json" {
            return "json";
        }
        if low == "/f=xml" || low == "--format=xml" {
            return "xml";
        }
    }
    "text"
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
            let (settings, _) = AppSettings::load_or_default();
            let apps = discover_installed_apps(&settings.discovery);
            let only_quiet = has_flag(&args, "/Q", "--quiet");
            let unattended = has_flag(&args, "/U", "--unattended");
            let verbose = has_flag(&args, "/V", "--verbose");
            let fmt = parse_format_flag(&args);

            let filtered: Vec<&AppEntry> = apps
                .iter()
                .filter(|a| {
                    if unattended {
                        a.quiet_uninstall_possible() && !a.is_protected
                    } else if only_quiet {
                        a.quiet_uninstall_possible()
                    } else {
                        true
                    }
                })
                .collect();

            match fmt {
                "json" => match serde_json::to_string_pretty(&filtered) {
                    Ok(json) => println!("{json}"),
                    Err(err) => {
                        eprintln!("Failed to serialize JSON: {err}");
                        return ExitCode::from(13);
                    }
                },
                "xml" => print!("{}", apps_to_xml(&filtered)),
                _ => {
                    if verbose {
                        println!(
                            "{:<36} {:<24} {:<10} {:<16} {}",
                            "Display Name", "Publisher", "Size", "Kind", "Location"
                        );
                        println!("{}", "-".repeat(110));
                        for app in &filtered {
                            println!(
                                "{:<36} {:<24} {:<10} {:<16} {}",
                                app.display_name.chars().take(34).collect::<String>(),
                                app.publisher.chars().take(22).collect::<String>(),
                                app.format_size(),
                                app.uninstaller_kind.display_name().chars().take(14).collect::<String>(),
                                app.install_location
                                    .as_ref()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_default()
                            );
                        }
                    } else {
                        println!("{:<42} {:<18} {:<24}", "Display Name", "Version", "Kind");
                        println!("{}", "-".repeat(86));
                        for app in &filtered {
                            println!(
                                "{:<42} {:<18} {:<24}",
                                app.display_name.chars().take(40).collect::<String>(),
                                app.display_version.chars().take(16).collect::<String>(),
                                app.uninstaller_kind.display_name()
                            );
                        }
                    }
                    eprintln!("\nTotal discovered: {}", filtered.len());
                }
            }
            ExitCode::SUCCESS
        }
        "export" => {
            let Some(out_path) = args.get(1) else {
                eprintln!("Missing <output> path");
                return ExitCode::from(87);
            };
            let filter_path = args
                .get(2)
                .filter(|s| !s.starts_with('/') && !s.starts_with('-'));
            let (settings, _) = AppSettings::load_or_default();
            let apps = discover_installed_apps(&settings.discovery);
            let only_quiet = has_flag(&args, "/Q", "--quiet");
            let unattended = has_flag(&args, "/U", "--unattended");

            let filter_list = if let Some(fp) = filter_path {
                let Ok(xml) = std::fs::read_to_string(fp) else {
                    eprintln!("Failed reading filter {fp}");
                    return ExitCode::from(2);
                };
                let Some(parsed) = UninstallList::from_bcul_xml(&xml) else {
                    eprintln!("Invalid .bcul XML: {fp}");
                    return ExitCode::from(87);
                };
                Some(parsed)
            } else {
                None
            };

            let filtered: Vec<&AppEntry> = apps
                .iter()
                .filter(|a| {
                    let ok_f = filter_list
                        .as_ref()
                        .is_none_or(|l| l.test_entry(a) == Some(true));
                    let ok_q = if unattended {
                        a.quiet_uninstall_possible() && !a.is_protected
                    } else if only_quiet {
                        a.quiet_uninstall_possible()
                    } else {
                        true
                    };
                    ok_f && ok_q
                })
                .collect();

            let ext = PathBuf::from(out_path)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("xml")
                .to_ascii_lowercase();
            let payload = match ext.as_str() {
                "json" => match serde_json::to_string_pretty(&filtered) {
                    Ok(j) => j,
                    Err(e) => {
                        eprintln!("JSON error: {e}");
                        return ExitCode::from(13);
                    }
                },
                "bat" | "cmd" => export_batch_script(&filtered),
                "ps1" => export_store_ps1(&filtered),
                "bcul" => {
                    let filters = filtered
                        .iter()
                        .map(|a| bcu_core::Filter {
                            name: a.display_name.clone(),
                            exclude: false,
                            enabled: true,
                            conditions: vec![bcu_core::FilterCondition {
                                enabled: true,
                                invert_results: false,
                                comparison_method: bcu_core::ComparisonMethod::Equals,
                                filter_text: a.display_name.clone(),
                                target_property: bcu_core::AppField::DisplayName,
                            }],
                        })
                        .collect();
                    UninstallList {
                        enabled: true,
                        filters,
                    }
                    .to_bcul_xml()
                }
                _ => apps_to_xml(&filtered),
            };

            if let Err(e) = std::fs::write(out_path, payload) {
                eprintln!("Failed writing {out_path}: {e}");
                return ExitCode::from(13);
            }
            println!("Exported {} app(s) to {}", filtered.len(), out_path);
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
