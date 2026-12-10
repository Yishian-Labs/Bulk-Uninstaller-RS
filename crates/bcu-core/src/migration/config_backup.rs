//! Application configuration detection, backup, and restore.
//! Combines built-in recipes for popular apps with safe heuristic discovery
//! in `%APPDATA%`, `%LOCALAPPDATA%`, and `%USERPROFILE%`, excluding heavy caches.

use crate::migration::model::ConfigLocation;
use std::path::{Path, PathBuf};

const EXCLUDED_DIRS: &[&str] = &[
    "cache",
    "cachestorage",
    "gpucache",
    "code cache",
    "dawncache",
    "dawnwebgpucache",
    "grshadercache",
    "shadercache",
    "cacheddata",
    "cachedextensions",
    "cachedextensionvsixs",
    "indexeddb",
    "local storage",
    "session storage",
    "webstorage",
    "ebwebview",
    "webview",
    "crashpad",
    "crashdumps",
    "crashreports",
    "dumps",
    "logs",
    "temp",
    "tmp",
    "node_modules",
    ".git",
    "blob_storage",
    "service worker",
    "telemetry",
    "metrics",
    "thumbnails",
    "updates",
];

const MAX_CONFIG_FILE_BYTES: u64 = 25 * 1024 * 1024;

fn should_skip_file(path: &Path, len: u64) -> bool {
    if len > MAX_CONFIG_FILE_BYTES {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "dmp" | "hdmp" | "mdmp" | "etl" | "tmp" | "log"
            )
        })
}

struct BuiltinRecipe {
    name_keywords: &'static [&'static str],
    label: &'static str,
    portable_path: &'static str,
    bundle_rel: &'static str,
}

const BUILTIN_RECIPES: &[BuiltinRecipe] = &[
    BuiltinRecipe {
        name_keywords: &["visual studio code", "vscode"],
        label: "VS Code User Settings",
        portable_path: r"%APPDATA%\Code\User",
        bundle_rel: "vscode/User",
    },
    BuiltinRecipe {
        name_keywords: &["git"],
        label: "Git Config (.gitconfig)",
        portable_path: r"%USERPROFILE%\.gitconfig",
        bundle_rel: "git/.gitconfig",
    },
    BuiltinRecipe {
        name_keywords: &["windows terminal"],
        label: "Windows Terminal Settings",
        portable_path: r"%LOCALAPPDATA%\Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState",
        bundle_rel: "windows-terminal/LocalState",
    },
    BuiltinRecipe {
        name_keywords: &["obs studio"],
        label: "OBS Studio Profiles & Scenes",
        portable_path: r"%APPDATA%\obs-studio\basic",
        bundle_rel: "obs-studio/basic",
    },
    BuiltinRecipe {
        name_keywords: &["powershell"],
        label: "PowerShell Profile",
        portable_path: r"%USERPROFILE%\Documents\PowerShell",
        bundle_rel: "powershell/PowerShell",
    },
    BuiltinRecipe {
        name_keywords: &["notepad++"],
        label: "Notepad++ Config",
        portable_path: r"%APPDATA%\Notepad++",
        bundle_rel: "notepad++/config",
    },
    BuiltinRecipe {
        name_keywords: &["7-zip", "7zip"],
        label: "7-Zip",
        portable_path: r"%APPDATA%\7-Zip",
        bundle_rel: "7-zip",
    },
];

/// Expands `%APPDATA%`, `%LOCALAPPDATA%`, `%USERPROFILE%`, `%PROGRAMDATA%` tokens.
pub fn expand_portable_path(portable: &str) -> PathBuf {
    let mut out = portable.to_string();
    for var in ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "PROGRAMDATA"] {
        let token = format!("%{var}%");
        if out.contains(&token) {
            if let Ok(val) = std::env::var(var) {
                out = out.replace(&token, &val);
            }
        }
    }
    PathBuf::from(out)
}

fn sanitize_slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if c == ' ' && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Discovers candidate configuration directories/files for a given app.
pub fn detect_config_locations(display_name: &str, publisher: &str) -> Vec<ConfigLocation> {
    let mut found = Vec::new();
    let lower_name = display_name.to_ascii_lowercase();

    // 1. Check built-in curated recipes first
    for recipe in BUILTIN_RECIPES {
        if recipe
            .name_keywords
            .iter()
            .any(|kw| lower_name.contains(kw))
        {
            let resolved = expand_portable_path(recipe.portable_path);
            if resolved.exists() {
                found.push(ConfigLocation {
                    label: recipe.label.to_string(),
                    portable_path: recipe.portable_path.to_string(),
                    bundle_rel_path: recipe.bundle_rel.to_string(),
                    enabled: true,
                });
            }
        }
    }

    if !found.is_empty() {
        return found;
    }

    // 2. Heuristic check in %APPDATA% and %LOCALAPPDATA%
    let slug = sanitize_slug(display_name);
    let clean_name = display_name.trim();
    let clean_pub = publisher.trim();

    for (env_var, label_prefix) in [("APPDATA", "AppData Roaming"), ("LOCALAPPDATA", "AppData Local")]
    {
        let Ok(base) = std::env::var(env_var) else {
            continue;
        };
        let base_path = Path::new(&base);
        let mut candidates = Vec::new();
        if !clean_name.is_empty() {
            candidates.push(clean_name.to_string());
        }
        if !clean_pub.is_empty() && !clean_name.is_empty() {
            candidates.push(format!(r"{clean_pub}\{clean_name}"));
        }

        for cand in candidates {
            let full = base_path.join(&cand);
            if full.is_dir() {
                let portable = format!("%{env_var}%\\{cand}");
                let rel = format!("{}/{}", env_var.to_ascii_lowercase(), slug);
                if !found
                    .iter()
                    .any(|x| x.portable_path.eq_ignore_ascii_case(&portable))
                {
                    found.push(ConfigLocation {
                        label: label_prefix.to_string(),
                        portable_path: portable,
                        bundle_rel_path: rel,
                        enabled: true,
                    });
                }
            }
        }
    }

    found
}

fn should_skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    EXCLUDED_DIRS.iter().any(|ex| lower == *ex)
}

/// Recursively copies a directory or file, skipping cache/log/symlink directories and huge dump blobs.
pub fn copy_filtered(src: &Path, dst: &Path) -> std::io::Result<usize> {
    if src.is_symlink() {
        return Ok(0);
    }
    if src.is_file() {
        let len = src.metadata().map(|m| m.len()).unwrap_or(0);
        if should_skip_file(src, len) {
            return Ok(0);
        }
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst)?;
        return Ok(1);
    }
    if !src.is_dir() {
        return Ok(0);
    }

    std::fs::create_dir_all(dst)?;
    let mut count = 0usize;
    for entry in std::fs::read_dir(src)? {
        let Ok(entry) = entry else { continue };
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        let src_path = entry.path();
        let dst_path = dst.join(&file_name);

        if ft.is_dir() {
            if should_skip_dir(&name_str) {
                continue;
            }
            count += copy_filtered(&src_path, &dst_path)?;
        } else if ft.is_file() {
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if should_skip_file(&src_path, len) {
                continue;
            }
            if std::fs::copy(&src_path, &dst_path).is_ok() {
                count += 1;
            }
        }
    }
    Ok(count)
}

/// Backs up all enabled `ConfigLocation`s into `<bundle_root>/<bundle_rel_path>`.
pub fn backup_app_configs(
    configs: &[ConfigLocation],
    bundle_root: &Path,
) -> std::io::Result<usize> {
    let mut total_files = 0usize;
    for cfg in configs {
        if !cfg.enabled {
            continue;
        }
        let src = expand_portable_path(&cfg.portable_path);
        if !src.exists() {
            continue;
        }
        let dst = bundle_root.join(&cfg.bundle_rel_path);
        total_files += copy_filtered(&src, &dst)?;
    }
    Ok(total_files)
}

/// Restores all enabled `ConfigLocation`s from `<bundle_root>/<bundle_rel_path>`.
pub fn restore_app_configs(
    configs: &[ConfigLocation],
    bundle_root: &Path,
) -> std::io::Result<usize> {
    let mut total_files = 0usize;
    for cfg in configs {
        if !cfg.enabled {
            continue;
        }
        let src = bundle_root.join(&cfg.bundle_rel_path);
        if !src.exists() {
            continue;
        }
        let dst = expand_portable_path(&cfg.portable_path);
        total_files += copy_filtered(&src, &dst)?;
    }
    Ok(total_files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copy_filtered_skips_caches_and_logs() {
        let base = std::env::temp_dir().join("bcu_migration_copy_test");
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("src");
        let dst = base.join("dst");
        std::fs::create_dir_all(src.join("CachedData")).unwrap();
        std::fs::create_dir_all(src.join("GPUCache")).unwrap();
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("settings.json"), b"{}").unwrap();
        std::fs::write(src.join("sub/prefs.ini"), b"[a]").unwrap();
        std::fs::write(src.join("debug.log"), b"ignored").unwrap();
        std::fs::write(src.join("crash.dmp"), b"ignored").unwrap();
        std::fs::write(src.join("CachedData/blob.bin"), b"ignored").unwrap();
        std::fs::write(src.join("GPUCache/data_0"), b"ignored").unwrap();

        let copied = copy_filtered(&src, &dst).unwrap();
        assert_eq!(copied, 2);
        assert!(dst.join("settings.json").is_file());
        assert!(dst.join("sub/prefs.ini").is_file());
        assert!(!dst.join("debug.log").exists());
        assert!(!dst.join("crash.dmp").exists());
        assert!(!dst.join("CachedData").exists());
        assert!(!dst.join("GPUCache").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
