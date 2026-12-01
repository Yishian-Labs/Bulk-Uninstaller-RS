//! UI Automation 3 (`IUIAutomation`) helper for automating non-silent NSIS uninstallers.
//! Phase 3 will implement `/d` named-pipe daemon mode and localized NSIS button/radio rules.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("bcu-automatizer: Phase 0 stub (supports `/d` or `<UninstallerType> [/K] <Command>` in Phase 3).");
        std::process::exit(87);
    }
    eprintln!("bcu-automatizer: received args: {args:?}");
}
