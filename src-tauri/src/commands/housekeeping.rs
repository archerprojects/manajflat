// ManajFlat — commands/housekeeping.rs
// Version 1.0.3 — Tuesday 8 December 2026
// Read operations use libflatpak directly — no elevation needed.
// Unused runtimes: both installations. System removal uses pkexec (polkit dialog);
// per-user removal runs flatpak --user directly. flatpak 1.14's unused check on the
// system installation already counts runtimes used by per-user apps as used.
// Orphaned data removal operates on ~/.var/app — no elevation needed, user's home dir.
// ~/.var/app holds data for apps from BOTH the system-wide and the per-user
// installation, so a folder is an orphan only when its ID is installed in neither.

use crate::error::{AppError, Result};
use crate::validate;
use libflatpak::prelude::*;
use libflatpak::{Installation, RefKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::process::Command;
use tauri::command;

#[derive(Debug, Serialize, Deserialize)]
pub struct RuntimeInfo {
    pub id: String,
    pub name: String,
    pub arch: String,
    pub branch: String,
    pub size: u64,
    /// "system" or "user" — the installation this runtime belongs to.
    pub installation: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DiskUsageEntry {
    pub id: String,
    pub name: String,
    pub app_size: u64,
    pub data_size: u64,
    pub total_size: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CleanupResult {
    pub removed_count: usize,
    pub space_recovered: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OrphanedDataEntry {
    pub id: String, // app ID — directory name under ~/.var/app
    pub size: u64,
    pub path: String,
}

/// Unused runtimes in one installation ("system" or "user").
fn unused_runtimes_in(scope: &str) -> Result<Vec<RuntimeInfo>> {
    let cancel = libflatpak::gio::Cancellable::NONE;
    let installation = if scope == "user" {
        Installation::new_user(cancel)
    } else {
        Installation::new_system(cancel)
    }
    .map_err(|e| AppError::Flatpak(e.to_string()))?;

    let refs = installation
        .list_unused_refs(None, cancel)
        .map_err(|e| AppError::Flatpak(e.to_string()))?;

    Ok(refs
        .iter()
        .filter(|r| r.kind() == RefKind::Runtime)
        .map(|r| RuntimeInfo {
            id: r.name().map(|s| s.to_string()).unwrap_or_default(),
            name: format!(
                "{}/{}",
                r.name().map(|s| s.to_string()).unwrap_or_default(),
                r.branch().map(|s| s.to_string()).unwrap_or_default()
            ),
            arch: r.arch().map(|s| s.to_string()).unwrap_or_default(),
            branch: r.branch().map(|s| s.to_string()).unwrap_or_default(),
            size: r.installed_size(),
            installation: scope.to_string(),
        })
        .collect())
}

/// Returns installed runtimes not required by any installed app, from the
/// system-wide and per-user installations. Read-only — no elevation required.
/// Fails closed if either installation cannot be read.
#[command]
pub async fn list_unused_runtimes() -> Result<Vec<RuntimeInfo>> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut runtimes = unused_runtimes_in("system")?;
        runtimes.extend(unused_runtimes_in("user")?);
        Ok(runtimes)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Removes unused runtimes in each installation that has any: per-user first
/// (flatpak --user, no prompt), then system (pkexec — polkit auth dialog).
#[command]
pub async fn remove_unused_runtimes() -> Result<CleanupResult> {
    let runtimes = list_unused_runtimes().await?;
    let count = runtimes.len();
    let space: u64 = runtimes.iter().map(|r| r.size).sum();
    let has = |scope: &str| runtimes.iter().any(|r| r.installation == scope);
    let (has_user, has_system) = (has("user"), has("system"));

    if count == 0 {
        return Ok(CleanupResult {
            removed_count: 0,
            space_recovered: 0,
        });
    }

    tauri::async_runtime::spawn_blocking(move || {
        let mut runs: Vec<Command> = Vec::new();
        if has_user {
            let mut c = Command::new("flatpak");
            c.args(["uninstall", "--user", "--unused", "-y"]);
            runs.push(c);
        }
        if has_system {
            let mut c = Command::new("pkexec");
            c.args(["flatpak", "uninstall", "--system", "--unused", "-y"]);
            runs.push(c);
        }
        for mut cmd in runs {
            let output = cmd.output().map_err(|e| AppError::Io(e.to_string()))?;
            if !output.status.success() {
                return Err(AppError::Flatpak(
                    String::from_utf8_lossy(&output.stderr).to_string(),
                ));
            }
        }

        Ok(CleanupResult {
            removed_count: count,
            space_recovered: space,
        })
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Disk usage for all installed apps — app files and user data separated.
/// Read-only — no elevation required.
#[command]
pub async fn get_disk_usage() -> Result<Vec<DiskUsageEntry>> {
    tauri::async_runtime::spawn_blocking(|| {
        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        // list_installed_refs — catches sideloaded apps from disabled remotes.
        let refs: Vec<libflatpak::InstalledRef> = installation
            .list_installed_refs(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?
            .into_iter()
            .filter(|r| r.kind() == RefKind::App)
            .collect();

        let var_app = dirs_next::home_dir().map(|h| h.join(".var").join("app"));

        let mut entries: Vec<DiskUsageEntry> = refs
            .iter()
            .map(|r| {
                let id = r.name().map(|s| s.to_string()).unwrap_or_default();
                let app_size = r.installed_size();
                let data_size = var_app
                    .as_ref()
                    .map(|base| dir_size(&base.join(&id)))
                    .unwrap_or(0);

                DiskUsageEntry {
                    name: r
                        .appdata_name()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| id.clone()),
                    app_size,
                    data_size,
                    total_size: app_size + data_size,
                    id,
                }
            })
            .collect();

        entries.sort_by_key(|e| std::cmp::Reverse(e.total_size));
        Ok(entries)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Returns ~/.var/app directories that have no matching installed Flatpak app.
/// Read-only — no elevation required.
#[command]
pub async fn list_orphaned_data() -> Result<Vec<OrphanedDataEntry>> {
    tauri::async_runtime::spawn_blocking(|| {
        let var_app = dirs_next::home_dir()
            .map(|h| h.join(".var").join("app"))
            .ok_or_else(|| AppError::Io("Cannot determine home directory".to_string()))?;

        if !var_app.exists() {
            return Ok(vec![]);
        }

        // App IDs from both installations — fails closed if either can't be read.
        let installed = installed_app_ids_all()?;

        // Scan ~/.var/app — a dir is orphaned only if no installation has the app
        let mut orphans = Vec::new();
        if let Ok(entries) = fs::read_dir(&var_app) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let id = entry.file_name().to_string_lossy().to_string();
                if is_orphan(&id, &installed) {
                    let size = dir_size(&path);
                    orphans.push(OrphanedDataEntry {
                        path: path.to_string_lossy().to_string(),
                        id,
                        size,
                    });
                }
            }
        }

        orphans.sort_by_key(|o| std::cmp::Reverse(o.size));
        Ok(orphans)
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Removes orphaned user data directories from ~/.var/app.
/// No elevation needed — operates on user's home directory.
/// Returns total space recovered.
#[command]
pub async fn remove_orphaned_data(ids: Vec<String>) -> Result<CleanupResult> {
    tauri::async_runtime::spawn_blocking(move || {
        // Check every ID before deleting anything — no partial removal on bad input.
        for id in &ids {
            validate::app_id(id)?;
        }

        // Re-check against both installations at removal time — the list the
        // frontend sent may be stale or crafted. Refuse the whole request if any
        // ID is still installed: its data is live, not orphaned.
        let installed = installed_app_ids_all()?;
        let live = still_installed(&ids, &installed);
        if !live.is_empty() {
            return Err(AppError::Io(format!(
                "Not removed — still installed, data is in use: {}",
                live.join(", ")
            )));
        }

        let var_app = dirs_next::home_dir()
            .map(|h| h.join(".var").join("app"))
            .ok_or_else(|| AppError::Io("Cannot determine home directory".to_string()))?;

        let mut removed = 0usize;
        let mut space = 0u64;

        for id in &ids {
            let path = var_app.join(id);
            if path.exists() {
                space += dir_size(&path);
                fs::remove_dir_all(&path).map_err(|e| AppError::Io(e.to_string()))?;
                removed += 1;
            }
        }

        Ok(CleanupResult {
            removed_count: removed,
            space_recovered: space,
        })
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Checks whether a single app's user data directory exists in ~/.var/app.
/// Used by InstalledPage after "Application Only" uninstall to offer cleanup.
#[command]
pub async fn check_orphaned_data(app_id: String) -> Result<Option<OrphanedDataEntry>> {
    tauri::async_runtime::spawn_blocking(move || {
        validate::app_id(&app_id)?;

        // Still installed in the other installation (e.g. a per-user copy) —
        // the data is in use, so it is not offered for removal.
        if !is_orphan(&app_id, &installed_app_ids_all()?) {
            return Ok(None);
        }

        let path = dirs_next::home_dir()
            .map(|h| h.join(".var").join("app").join(&app_id))
            .ok_or_else(|| AppError::Io("Cannot determine home directory".to_string()))?;

        if path.exists() && path.is_dir() {
            let size = dir_size(&path);
            Ok(Some(OrphanedDataEntry {
                path: path.to_string_lossy().to_string(),
                id: app_id,
                size,
            }))
        } else {
            Ok(None)
        }
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// App IDs installed in the system-wide OR the per-user installation.
/// Uses list_installed_refs + manual kind filter (catches sideloads).
/// Fails closed: an installation that cannot be opened or listed is an error,
/// never an empty set — callers use this to decide what data is safe to delete.
pub(crate) fn installed_app_ids_all() -> Result<HashSet<String>> {
    let cancel = libflatpak::gio::Cancellable::NONE;
    let mut ids = HashSet::new();
    for installation in [
        Installation::new_system(cancel),
        Installation::new_user(cancel),
    ] {
        let installation = installation.map_err(|e| AppError::Flatpak(e.to_string()))?;
        let refs = installation
            .list_installed_refs(cancel)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;
        ids.extend(
            refs.iter()
                .filter(|r| r.kind() == RefKind::App)
                .filter_map(|r| r.name().map(|s| s.to_string())),
        );
    }
    Ok(ids)
}

/// Orphan rule: a ~/.var/app/<id> folder is orphaned only when no installation
/// (system-wide or per-user) has <id> installed as an app.
pub(crate) fn is_orphan(id: &str, installed: &HashSet<String>) -> bool {
    !installed.contains(id)
}

/// The IDs from `ids` that are still installed — their data must not be removed.
fn still_installed<'a>(ids: &'a [String], installed: &HashSet<String>) -> Vec<&'a str> {
    ids.iter()
        .map(|s| s.as_str())
        .filter(|id| !is_orphan(id, installed))
        .collect()
}

/// Recursively sum directory size in bytes. Returns 0 if path doesn't exist.
/// Symlinks are not followed: a link counts as its own size only, so links
/// pointing outside the directory are not counted and link loops cannot recurse.
pub(crate) fn dir_size(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            // DirEntry::file_type and DirEntry::metadata do not traverse symlinks.
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                total += dir_size(&entry.path());
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_size_does_not_follow_symlink_loop() {
        let base = std::env::temp_dir().join(format!("manajflat_ds_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("sub").join("f"), [0u8; 100]).unwrap();
        // Loop: sub/loop -> base
        std::os::unix::fs::symlink(&base, base.join("sub").join("loop")).unwrap();
        let size = dir_size(&base);
        fs::remove_dir_all(&base).unwrap();
        assert!((100..1000).contains(&size), "size {size}");
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn installed_in_either_installation_is_not_orphan() {
        // Union of a system set and a user set, as installed_app_ids_all builds it.
        let mut installed = set(&["org.kde.kate", "org.flatpak.Builder"]);
        installed.extend(set(&[
            "org.cosmicscout.app",
            "io.archerprojects.YiJingNavigatingChange",
        ]));
        assert!(!is_orphan("org.kde.kate", &installed));
        assert!(!is_orphan("org.cosmicscout.app", &installed));
        assert!(!is_orphan(
            "io.archerprojects.YiJingNavigatingChange",
            &installed
        ));
        assert!(is_orphan("org.freecad.FreeCAD", &installed));
    }

    #[test]
    fn still_installed_flags_live_ids_only() {
        let installed = set(&["org.cosmicscout.app"]);
        let ids = vec![
            "org.freecad.FreeCAD".to_string(),
            "org.cosmicscout.app".to_string(),
        ];
        assert_eq!(
            still_installed(&ids, &installed),
            vec!["org.cosmicscout.app"]
        );
        let ids = vec!["org.freecad.FreeCAD".to_string()];
        assert!(still_installed(&ids, &installed).is_empty());
    }

    #[test]
    fn dir_size_missing_path_is_zero() {
        assert_eq!(dir_size(std::path::Path::new("/nonexistent/manajflat")), 0);
    }
}
