// ManajFlat — commands/remotes.rs
// Version 1.0.3 — Tuesday 8 December 2026
// Read operations use libflatpak directly — no elevation needed.
// Write operations use pkexec subprocess — polkit dialog per operation.

use crate::error::{AppError, Result};
use crate::validate;
use libflatpak::prelude::*;
use libflatpak::{Installation, RefKind};
use serde::{Deserialize, Serialize};
use std::process::Command;
use tauri::command;

#[derive(Debug, Serialize, Deserialize)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
    pub enabled: bool,
    /// Installed apps whose origin is this remote.
    pub app_count: usize,
    /// Installed runtimes (incl. extensions such as GL drivers) whose origin is this remote.
    pub runtime_count: usize,
    pub title: String,
    pub comment: String,
}

/// Counts installed (apps, runtimes) whose origin is `remote`.
/// A disabled origin remote means `flatpak update` silently skips all of them.
fn count_from_remote<'a>(
    refs: impl IntoIterator<Item = (RefKind, Option<&'a str>)>,
    remote: &str,
) -> (usize, usize) {
    refs.into_iter()
        .filter(|(_, origin)| *origin == Some(remote))
        .fold((0, 0), |(apps, runtimes), (kind, _)| match kind {
            RefKind::App => (apps + 1, runtimes),
            _ => (apps, runtimes + 1),
        })
}

/// Returns all configured remotes. Read-only — no elevation required.
#[command]
pub async fn list_remotes() -> Result<Vec<RemoteInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        let remotes = installation
            .list_remotes(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        let all_installed = installation
            .list_installed_refs(libflatpak::gio::Cancellable::NONE)
            .unwrap_or_default();
        let kinds_origins: Vec<(RefKind, Option<String>)> = all_installed
            .iter()
            .map(|i| (i.kind(), i.origin().map(|s| s.to_string())))
            .collect();

        let infos = remotes
            .iter()
            .map(|r| {
                let name = r.name().map(|s| s.to_string()).unwrap_or_default();
                let (app_count, runtime_count) =
                    count_from_remote(kinds_origins.iter().map(|(k, o)| (*k, o.as_deref())), &name);

                RemoteInfo {
                    url: r.url().map(|s| s.to_string()).unwrap_or_default(),
                    enabled: !r.is_disabled(),
                    title: r.title().map(|s| s.to_string()).unwrap_or_default(),
                    comment: r.comment().map(|s| s.to_string()).unwrap_or_default(),
                    app_count,
                    runtime_count,
                    name,
                }
            })
            .collect();

        Ok(infos)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Adds a remote via pkexec — triggers polkit auth dialog.
/// Accepts .flatpakrepo URL or bare repo URL.
#[command]
pub async fn add_remote(name: String, url: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::remote_name(&name)?;
        // "--" ends option parsing — name and URL can never be read as flags.
        let output = Command::new("pkexec")
            .args([
                "flatpak",
                "remote-add",
                "--system",
                "--if-not-exists",
                "--",
                &name,
                &url,
            ])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            return Err(AppError::Flatpak(err));
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Removes a remote via pkexec — triggers polkit auth dialog.
/// --force required: Flatpak blocks removal without it when installed refs
/// claim this remote as origin (e.g. sideloaded .flatpak bundles).
#[command]
pub async fn remove_remote(name: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::remote_name(&name)?;
        let output = Command::new("pkexec")
            .args([
                "flatpak",
                "remote-delete",
                "--system",
                "--force",
                "--",
                &name,
            ])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            return Err(AppError::Flatpak(err));
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Enables or disables a remote via pkexec — triggers polkit auth dialog.
#[command]
pub async fn set_remote_enabled(name: String, enabled: bool) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::remote_name(&name)?;
        let flag = if enabled { "--enable" } else { "--disable" };

        let output = Command::new("pkexec")
            .args(["flatpak", "remote-modify", "--system", flag, "--", &name])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            return Err(AppError::Flatpak(err));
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
    fn counts_apps_and_runtimes_separately_per_origin() {
        let refs = [
            (RefKind::App, Some("flathub")),
            (RefKind::Runtime, Some("flathub")),
            (RefKind::Runtime, Some("flathub")),
            (RefKind::App, Some("other-origin")),
            (RefKind::Runtime, None),
        ];
        assert_eq!(count_from_remote(refs, "flathub"), (1, 2));
        assert_eq!(count_from_remote(refs, "other-origin"), (1, 0));
        assert_eq!(count_from_remote(refs, "missing"), (0, 0));
    }
}
