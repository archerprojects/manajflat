// ManajFlat — commands/updates.rs
// Version 1.0.0 — Saturday 14 November 2026
// list_updates: flatpak remote-ls --updates — no root, fetches live from remote.
// Queries both --app and --runtime refs. Parses tab-separated columns.
// update_app and update_all: pkexec — polkit dialog per operation.

use crate::error::{AppError, Result};
use crate::validate;
use libflatpak::prelude::*;
use libflatpak::{Installation, RefKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Command;
use tauri::command;

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub app_id: String,
    pub name: String,
    pub current_version: String,
    pub available_version: String,
    pub installed_size: u64,
    pub download_size: u64,
    pub branch: String,
    pub arch: String,
}

/// Parses flatpak remote-ls --columns output into (app_id, version, download_size).
/// Column format: "application version download-size" — last two may be empty.
///
/// When stdout is not a terminal (always the case here) flatpak separates columns
/// with a single TAB, and empty columns stay as empty fields — verified against
/// `flatpak remote-ls ... | cat -A`. A terminal gets space-padded columns instead,
/// so a line with no TAB falls back to splitting on runs of 2+ spaces.
fn parse_remote_ls_line(line: &str) -> Option<(String, String, u64)> {
    let parts: Vec<&str> = if line.contains('\t') {
        line.split('\t').map(|s| s.trim()).collect()
    } else {
        line.split("  ")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect()
    };

    if parts.is_empty() || parts[0].is_empty() {
        return None;
    }

    // Skip info/warning lines flatpak emits to stdout
    if parts[0].starts_with("Info:") || parts[0].starts_with("Warning:") {
        return None;
    }

    let app_id = parts[0].to_string();
    let version = parts.get(1).unwrap_or(&"").trim().to_string();
    let dl_size = parts.get(2).map(|s| parse_size(s.trim())).unwrap_or(0);

    Some((app_id, version, dl_size))
}

/// Lists available updates by querying remotes directly — no root required.
/// Runs remote-ls twice: once for apps, once for runtimes. Merges results.
/// Cross-references with installed refs for current version and size metadata.
#[command]
pub async fn list_updates() -> Result<Vec<UpdateInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut available: HashMap<String, (String, u64)> = HashMap::new();

        // Query apps and runtimes separately — --app and --runtime are mutually exclusive flags
        for kind_flag in &["--app", "--runtime"] {
            let output = Command::new("flatpak")
                .args([
                    "remote-ls",
                    "--updates",
                    "--system",
                    kind_flag,
                    "--columns=application,version,download-size",
                ])
                .output()
                .map_err(|e| AppError::Io(e.to_string()))?;

            if output.status.success() {
                for line in String::from_utf8_lossy(&output.stdout).lines() {
                    if let Some((app_id, version, dl_size)) = parse_remote_ls_line(line) {
                        available.insert(app_id, (version, dl_size));
                    }
                }
            }
            // Non-success is not fatal — remote may be unreachable; continue with what we have
        }

        if available.is_empty() {
            return Ok(vec![]);
        }

        // Cross-reference with installed refs for current metadata
        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        // Collect both apps and runtimes from installed refs
        let mut installed_map: HashMap<String, libflatpak::InstalledRef> = HashMap::new();

        for kind in &[RefKind::App, RefKind::Runtime] {
            // list_installed_refs + manual kind filter — the by_kind variant
            // misses refs installed from disabled remotes (sideloads).
            let refs = installation
                .list_installed_refs(libflatpak::gio::Cancellable::NONE)
                .unwrap_or_default();

            for r in refs.into_iter().filter(|r| r.kind() == *kind) {
                // Key by full app_id (name) — matches what remote-ls returns in application column
                if let Some(name) = r.name() {
                    installed_map.insert(name.to_string(), r);
                }
            }
        }

        let updates = available
            .into_iter()
            .filter_map(|(app_id, (avail_ver, dl_size))| {
                let r = installed_map.get(&app_id)?;
                Some(UpdateInfo {
                    name: r
                        .appdata_name()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| app_id.clone()),
                    current_version: r
                        .appdata_version()
                        .map(|s| s.to_string())
                        .unwrap_or_default(),
                    available_version: avail_ver,
                    installed_size: r.installed_size(),
                    download_size: dl_size,
                    branch: r.branch().map(|s| s.to_string()).unwrap_or_default(),
                    arch: r.arch().map(|s| s.to_string()).unwrap_or_default(),
                    app_id,
                })
            })
            .collect();

        Ok(updates)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Parses flatpak size strings — "99.6 MB", "1.2 GB", "512 kB" — into bytes.
/// flatpak formats sizes with GLib g_format_size: SI units (kB = 1000) and a
/// NO-BREAK SPACE (U+00A0) between number and unit. Binary units (KiB = 1024)
/// are also accepted.
fn parse_size(s: &str) -> u64 {
    let s = s.trim().replace('\u{a0}', " ");
    if let Some((num, unit)) = s.split_once(' ') {
        let n: f64 = num.trim().parse().unwrap_or(0.0);
        let mult: f64 = match unit.trim().to_lowercase().as_str() {
            "kb" => 1e3,
            "mb" => 1e6,
            "gb" => 1e9,
            "tb" => 1e12,
            "kib" => 1_024.0,
            "mib" => 1_048_576.0,
            "gib" => 1_073_741_824.0,
            _ => 1.0, // "bytes", "byte"
        };
        (n * mult) as u64
    } else {
        s.parse().unwrap_or(0)
    }
}

/// Updates a single app via pkexec — triggers polkit auth dialog.
#[command]
pub async fn update_app(app_id: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&app_id)?;
        // "--" ends option parsing — the ID can never be read as a flag.
        let output = Command::new("pkexec")
            .args(["flatpak", "update", "--system", "-y", "--", &app_id])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            return Err(AppError::Flatpak(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Updates all apps and runtimes with available updates via pkexec — triggers polkit auth dialog.
#[command]
pub async fn update_all() -> Result<()> {
    tauri::async_runtime::spawn_blocking(|| {
        let output = Command::new("pkexec")
            .args(["flatpak", "update", "--system", "-y"])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            return Err(AppError::Flatpak(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tab_separated_line_with_nbsp_size() {
        // Real line captured from `flatpak remote-ls --updates ... | cat -A`
        let line = "org.kde.kate\t26.04.2\t10.2\u{a0}MB";
        let (id, ver, size) = parse_remote_ls_line(line).unwrap();
        assert_eq!(id, "org.kde.kate");
        assert_eq!(ver, "26.04.2");
        assert_eq!(size, 10_200_000);
    }

    #[test]
    fn parses_tab_line_with_empty_version() {
        let line = "org.freedesktop.Platform.GL.default\t\t150.3\u{a0}MB";
        let (id, ver, size) = parse_remote_ls_line(line).unwrap();
        assert_eq!(id, "org.freedesktop.Platform.GL.default");
        assert_eq!(ver, "");
        assert_eq!(size, 150_300_000);
    }

    #[test]
    fn parses_space_padded_terminal_line() {
        let line = "org.kde.kate    26.04.2    10.2 MB";
        let (id, ver, size) = parse_remote_ls_line(line).unwrap();
        assert_eq!(id, "org.kde.kate");
        assert_eq!(ver, "26.04.2");
        assert_eq!(size, 10_200_000);
    }

    #[test]
    fn skips_blank_and_info_lines() {
        assert!(parse_remote_ls_line("").is_none());
        assert!(parse_remote_ls_line("Info: something").is_none());
        assert!(parse_remote_ls_line("Warning: something").is_none());
    }

    #[test]
    fn parse_size_units() {
        assert_eq!(parse_size("512\u{a0}kB"), 512_000);
        assert_eq!(parse_size("1.5 GB"), 1_500_000_000);
        assert_eq!(parse_size("2 MiB"), 2_097_152);
        assert_eq!(parse_size("300 bytes"), 300);
        assert_eq!(parse_size("4096"), 4096);
        assert_eq!(parse_size(""), 0);
    }
}
