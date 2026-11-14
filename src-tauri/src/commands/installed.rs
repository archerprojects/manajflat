// ManajFlat — commands/installed.rs
// Version 1.0.0 — Saturday 14 November 2026
// Installed app management via libflatpak — system-wide installation.
// Read operations use libflatpak directly — no elevation needed.
// Write operations (uninstall) use pkexec — polkit dialog per operation.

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
}

fn ref_to_app_info(r: &libflatpak::InstalledRef) -> AppInfo {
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
    }
}

/// Returns all installed Flatpak apps. Read-only — no elevation required.
#[command]
pub async fn list_installed() -> Result<Vec<AppInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        // list_installed_refs + manual kind filter — the by_kind variant misses
        // apps installed from disabled remotes (sideloads).
        let refs = installation
            .list_installed_refs(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        Ok(refs
            .iter()
            .filter(|r| r.kind() == RefKind::App)
            .map(ref_to_app_info)
            .collect())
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

        Ok(ref_to_app_info(&installed_ref))
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Uninstalls a single app via pkexec — triggers polkit auth dialog.
/// If remove_data is true, also removes ~/.var/app/<app_id> after uninstall.
/// Returns the IDs whose data was kept because the app is still installed elsewhere.
#[command]
pub async fn uninstall_app(app_id: String, remove_data: bool) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&app_id)?;
        // "--" ends option parsing — the ID can never be read as a flag.
        let output = Command::new("pkexec")
            .args(["flatpak", "uninstall", "--system", "-y", "--", &app_id])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            return Err(AppError::Flatpak(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }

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

/// Uninstalls multiple apps in one pkexec call — single polkit prompt for the batch.
/// If remove_data is true, ~/.var/app/<id> is removed for each app after uninstall.
/// Returns the IDs whose data was kept because the app is still installed elsewhere.
#[command]
pub async fn uninstall_batch(app_ids: Vec<String>, remove_data: bool) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        if app_ids.is_empty() {
            return Ok(Vec::new());
        }
        for id in &app_ids {
            validate::app_id(id)?;
        }

        // Single pkexec call — one polkit prompt for the whole batch.
        // "--" ends option parsing — no ID can be read as a flag.
        let mut args = vec!["flatpak", "uninstall", "--system", "-y", "--"];
        let id_refs: Vec<&str> = app_ids.iter().map(|s| s.as_str()).collect();
        args.extend_from_slice(&id_refs);

        let output = Command::new("pkexec")
            .args(&args)
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        if !output.status.success() {
            return Err(AppError::Flatpak(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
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
