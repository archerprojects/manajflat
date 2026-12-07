// ManajFlat — commands/updates.rs
// Version 1.0.3 — Tuesday 8 December 2026
// list_updates: flatpak remote-ls --updates — no root, fetches live from remote.
// Queries the system-wide and per-user installations, --app and --runtime each.
// Parses tab-separated columns; matches installed refs by full ref
// (kind/id/arch/branch), so two branches of one ID stay separate.
// update_app and update_all: system via pkexec (polkit dialog per operation),
// per-user via flatpak --user directly (no elevation).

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
    /// Full ref, e.g. runtime/org.freedesktop.Platform.GL.default/x86_64/25.08.
    pub full_ref: String,
    /// "system" or "user" — the installation this ref belongs to.
    pub installation: String,
}

/// Parses flatpak remote-ls --columns output into (first column, version, download_size).
/// Column format: "ref version download-size" — last two may be empty.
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

    let key = parts[0].to_string();
    let version = parts.get(1).unwrap_or(&"").trim().to_string();
    let dl_size = parts.get(2).map(|s| parse_size(s.trim())).unwrap_or(0);

    Some((key, version, dl_size))
}

/// Pairs each available update (keyed by full ref) with its installed copy.
/// Refs not installed in this installation are dropped. Sorted by ref.
fn pair_updates<T>(
    available: HashMap<String, (String, u64)>,
    installed: &HashMap<String, T>,
) -> Vec<(String, String, u64, &T)> {
    let mut out: Vec<_> = available
        .into_iter()
        .filter_map(|(full_ref, (ver, size))| {
            let inst = installed.get(&full_ref)?;
            Some((full_ref, ver, size, inst))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Available updates for one installation ("system" or "user").
fn updates_for(scope: &str) -> Result<Vec<UpdateInfo>> {
    let scope_flag = if scope == "user" {
        "--user"
    } else {
        "--system"
    };
    let mut available: HashMap<String, (String, u64)> = HashMap::new();

    // Query apps and runtimes separately — --app and --runtime are mutually exclusive flags
    for kind_flag in &["--app", "--runtime"] {
        let output = Command::new("flatpak")
            .args([
                "remote-ls",
                "--updates",
                scope_flag,
                kind_flag,
                "--columns=ref,version,download-size",
            ])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if output.status.success() {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if let Some((full_ref, version, dl_size)) = parse_remote_ls_line(line) {
                    available.insert(full_ref, (version, dl_size));
                }
            }
        }
        // Non-success is not fatal — remote may be unreachable; continue with what we have
    }

    if available.is_empty() {
        return Ok(vec![]);
    }

    let cancel = libflatpak::gio::Cancellable::NONE;
    let installation = if scope == "user" {
        Installation::new_user(cancel)
    } else {
        Installation::new_system(cancel)
    }
    .map_err(|e| AppError::Flatpak(e.to_string()))?;

    // list_installed_refs (all kinds) — the by_kind variant misses refs installed
    // from disabled remotes (sideloads). Keyed by full ref, as remote-ls prints it.
    let installed: HashMap<String, libflatpak::InstalledRef> = installation
        .list_installed_refs(cancel)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| matches!(r.kind(), RefKind::App | RefKind::Runtime))
        .filter_map(|r| Some((r.format_ref()?.to_string(), r)))
        .collect();

    Ok(pair_updates(available, &installed)
        .into_iter()
        .map(|(full_ref, avail_ver, dl_size, r)| {
            let app_id = r.name().map(|s| s.to_string()).unwrap_or_default();
            UpdateInfo {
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
                full_ref,
                installation: scope.to_string(),
            }
        })
        .collect())
}

/// Runs `flatpak update -y` for one installation — system via pkexec, user directly.
/// `ids` empty = update everything in that installation.
fn run_update(installation: &str, ids: &[String]) -> Result<()> {
    validate::installation(installation)?;
    for id in ids {
        validate::app_id(id)?;
    }
    let scope = if installation == "user" {
        "--user"
    } else {
        "--system"
    };
    let mut args = vec!["update", scope, "-y"];
    if !ids.is_empty() {
        // "--" ends option parsing — no ID can be read as a flag.
        args.push("--");
        args.extend(ids.iter().map(|s| s.as_str()));
    }
    let output = if installation == "user" {
        Command::new("flatpak").args(&args).output()
    } else {
        Command::new("pkexec").arg("flatpak").args(&args).output()
    }
    .map_err(|e| AppError::Io(e.to_string()))?;

    if !output.status.success() {
        return Err(AppError::Flatpak(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    Ok(())
}

/// Lists available updates in the system-wide and per-user installations by
/// querying remotes directly — no root required. Each entry carries its
/// installation. Fails closed if an installation cannot be opened.
#[command]
pub async fn list_updates() -> Result<Vec<UpdateInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut updates = updates_for("system")?;
        updates.extend(updates_for("user")?);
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

/// Updates a single app or runtime in `installation` ("system" via pkexec —
/// polkit prompt; "user" directly — no prompt).
#[command]
pub async fn update_app(app_id: String, installation: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&app_id)?;
        run_update(&installation, std::slice::from_ref(&app_id))
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Updates everything in `installation` ("system" via pkexec — polkit prompt;
/// "user" directly). flatpak also installs new related refs it needs (e.g. a GL
/// driver extension for a new GPU driver).
#[command]
pub async fn update_all(installation: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || run_update(&installation, &[]))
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
    fn parses_ref_column_as_key() {
        // Real line from `flatpak remote-ls --updates --user --columns=ref,...`
        let line = "runtime/org.freedesktop.Platform.GL.nvidia-595-99-02/x86_64/1.4\t\t";
        let (key, ver, size) = parse_remote_ls_line(line).unwrap();
        assert_eq!(
            key,
            "runtime/org.freedesktop.Platform.GL.nvidia-595-99-02/x86_64/1.4"
        );
        assert_eq!(ver, "");
        assert_eq!(size, 0);
    }

    #[test]
    fn pairs_by_full_ref_keeping_branches_apart() {
        let a = "runtime/org.freedesktop.Platform.GL.default/x86_64/24.08";
        let b = "runtime/org.freedesktop.Platform.GL.default/x86_64/25.08";
        let installed: HashMap<String, &str> =
            [(a.to_string(), "old"), (b.to_string(), "new")].into();
        let available: HashMap<String, (String, u64)> = [
            (a.to_string(), (String::new(), 10)),
            (b.to_string(), (String::new(), 20)),
            (
                "app/not.installed/x86_64/stable".to_string(),
                (String::new(), 5),
            ),
        ]
        .into();
        let paired = pair_updates(available, &installed);
        assert_eq!(paired.len(), 2);
        assert_eq!(
            (paired[0].0.as_str(), paired[0].2, *paired[0].3),
            (a, 10, "old")
        );
        assert_eq!(
            (paired[1].0.as_str(), paired[1].2, *paired[1].3),
            (b, 20, "new")
        );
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
