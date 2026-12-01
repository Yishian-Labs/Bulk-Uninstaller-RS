# Bulk-Uninstaller-RS

A native **Rust + WinUI 3** (`windows-reactor`) bulk application uninstaller, leftover cleaner, and startup manager for Windows — designed for **1:1 functional parity** with [Bulk Crap Uninstaller (BCUninstaller)](https://github.com/BCUninstaller/Bulk-Crap-Uninstaller) while replacing out-of-process .NET helpers with fast, parallel, in-process Win32/WinRT/COM execution.

## Attribution & License

This project is licensed under the **Apache License 2.0** ([LICENSE](LICENSE)) and gives explicit attribution ([NOTICE](NOTICE)) to **Marcin Szeniak (Klocman)** and the contributors of **Bulk Crap Uninstaller (BCUninstaller)**.

## Workspace Crates

- `crates/bcu-core`: Native discovery, metadata, Win32/WinRT/COM helpers, uninstaller orchestration, 22 junk scanners + confidence scoring, startup manager, `.bcul` XML filter lists, and settings.
- `crates/bcu-automatizer`: UI Automation 3 (`IUIAutomation`) helper for automating non-silent NSIS uninstallers.
- `crates/bcu-ui`: Native **WinUI 3** (`windows-reactor`) desktop UI with Mica backdrop, `NavigationView`, virtualized `ListView`/`ItemsRepeater`, and interactive squarified Treemap.
- `crates/bcu-cli`: Headless CLI (`list`, `export`, `uninstall`, `/Q`, `/U`, `/V`, `/N|--dry-run`, `/J`, `/F=json|xml`) matching `BCU-console`.

## Prerequisites

- Rust toolchain `1.95+` (`edition = "2024"`)
- Windows App Runtime `2.6.4+` (or self-contained build via `windows-reactor-setup`)

## Quick Start

```powershell
cargo run -p bcu-ui
```
