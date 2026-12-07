// ManajFlat — commands/installed.rs
// Version 1.0.3 — Tuesday 8 December 2026
// Installed app management via libflatpak — system-wide and per-user installations.
// Read operations use libflatpak directly — no elevation needed.
// System uninstall uses pkexec — polkit dialog per operation.
// Per-user uninstall runs flatpak --user directly — no elevation needed.

use crate::commands::housekeeping::{installed_app_ids_all, is_orphan};
use crate::error::{AppError, Result};
use crate::validate;
use libflatpak::prelude::*;
use libflatpak::{Installation, RefKind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::process::Command;
use tauri::command;

#[derive(Debug, Serialize, Deserialize)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub origin: String,
    pub install_size: u64,
    pub branch: String,
    pub arch: String,
    pub commit: String,
    pub is_current: bool,
    pub eol: Option<String>,
    /// "system" or "user" — the installation this copy belongs to.
    pub installation: String,
}

fn ref_to_app_info(r: &libflatpak::InstalledRef, installation: &str) -> AppInfo {
    AppInfo {
        id: r.name().map(|s| s.to_string()).unwrap_or_default(),
        name: r
            .appdata_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| r.name().map(|s| s.to_string()).unwrap_or_default()),
        version: r
            .appdata_version()
            .map(|s| s.to_string())
            .unwrap_or_default(),
        summary: r
            .appdata_summary()
            .map(|s| s.to_string())
            .unwrap_or_default(),
        origin: r.origin().map(|s| s.to_string()).unwrap_or_default(),
        install_size: r.installed_size(),
        branch: r.branch().map(|s| s.to_string()).unwrap_or_default(),
        arch: r.arch().map(|s| s.to_string()).unwrap_or_default(),
        commit: r.commit().map(|s| s.to_string()).unwrap_or_default(),
        is_current: r.is_current(),
        eol: r.eol().map(|s| s.to_string()),
        installation: installation.to_string(),
    }
}

/// Runs `flatpak uninstall` for one installation. System goes through pkexec
/// (polkit prompt); user runs directly. Empty `ids` does nothing.
fn run_uninstall(installation: &str, ids: &[String]) -> Result<()> {
    validate::installation(installation)?;
    if ids.is_empty() {
        return Ok(());
    }
    for id in ids {
        validate::app_id(id)?;
    }
    let scope = if installation == "user" {
        "--user"
    } else {
        "--system"
    };
    // "--" ends option parsing — no ID can be read as a flag.
    let mut args = vec!["uninstall", scope, "-y", "--"];
    args.extend(ids.iter().map(|s| s.as_str()));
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

/// Returns installed Flatpak apps from the system-wide AND per-user
/// installations, each tagged with its installation. Read-only — no elevation.
/// Fails closed: if either installation cannot be read, an error is returned
/// rather than a partial list.
#[command]
pub async fn list_installed() -> Result<Vec<AppInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        let cancel = libflatpak::gio::Cancellable::NONE;
        let mut apps = Vec::new();
        for (scope, installation) in [
            ("system", Installation::new_system(cancel)),
            ("user", Installation::new_user(cancel)),
        ] {
            let installation = installation.map_err(|e| AppError::Flatpak(e.to_string()))?;
            // list_installed_refs + manual kind filter — the by_kind variant misses
            // apps installed from disabled remotes (sideloads).
            let refs = installation
                .list_installed_refs(cancel)
                .map_err(|e| AppError::Flatpak(e.to_string()))?;
            apps.extend(
                refs.iter()
                    .filter(|r| r.kind() == RefKind::App)
                    .map(|r| ref_to_app_info(r, scope)),
            );
        }
        Ok(apps)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Returns detail for a single installed app. Read-only — no elevation required.
#[command]
pub async fn get_installed_app_detail(app_id: String) -> Result<AppInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        let installed_ref = installation
            .installed_ref(
                RefKind::App,
                &app_id,
                None,
                None,
                libflatpak::gio::Cancellable::NONE,
            )
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        Ok(ref_to_app_info(&installed_ref, "system"))
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Uninstalls a single app from `installation` ("system" via pkexec — polkit
/// prompt; "user" directly — no prompt).
/// If remove_data is true, also removes ~/.var/app/<app_id> after uninstall.
/// Returns the IDs whose data was kept because the app is still installed elsewhere.
#[command]
pub async fn uninstall_app(
    app_id: String,
    remove_data: bool,
    installation: String,
) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&app_id)?;
        run_uninstall(&installation, std::slice::from_ref(&app_id))?;

        // Data is removed only if no installation still has the app — a per-user
        // copy shares ~/.var/app/<id>. Fails closed: if the check can't run, the
        // data is kept and the error is reported.
        if !remove_data {
            return Ok(Vec::new());
        }
        if !is_orphan(&app_id, &installed_app_ids_all()?) {
            return Ok(vec![app_id]);
        }
        let data_dir = dirs_next::home_dir().map(|h| h.join(".var").join("app").join(&app_id));
        if let Some(path) = data_dir {
            if path.exists() {
                fs::remove_dir_all(&path).map_err(|e| AppError::Io(e.to_string()))?;
            }
        }
        Ok(Vec::new())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Uninstalls multiple apps: one pkexec call (single polkit prompt) for
/// `system_ids`, one direct `flatpak --user` call for `user_ids`.
/// If remove_data is true, ~/.var/app/<id> is removed for each app after uninstall.
/// Returns the IDs whose data was kept because the app is still installed elsewhere.
#[command]
pub async fn uninstall_batch(
    system_ids: Vec<String>,
    user_ids: Vec<String>,
    remove_data: bool,
) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        // Every ID is checked before anything is uninstalled.
        for id in system_ids.iter().chain(&user_ids) {
            validate::app_id(id)?;
        }
        run_uninstall("system", &system_ids)?;
        run_uninstall("user", &user_ids)?;

        let mut app_ids: Vec<String> = system_ids.into_iter().chain(user_ids).collect();
        app_ids.sort();
        app_ids.dedup();
        if app_ids.is_empty() {
            return Ok(Vec::new());
        }

        // Remove user data for each app if requested
        let mut kept = Vec::new();
        if remove_data {
            // Same rule as single uninstall: keep data for any app still
            // installed elsewhere (e.g. a per-user copy). Fails closed.
            let installed = installed_app_ids_all()?;
            kept = app_ids
                .iter()
                .filter(|id| !is_orphan(id, &installed))
                .cloned()
                .collect();
            for app_id in app_ids.iter().filter(|id| is_orphan(id, &installed)) {
                let data_dir =
                    dirs_next::home_dir().map(|h| h.join(".var").join("app").join(app_id));
                if let Some(path) = data_dir {
                    if path.exists() {
                        // Non-fatal — log and continue if one fails
                        let _ = fs::remove_dir_all(&path);
                    }
                }
            }
        }

        Ok(kept)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}
