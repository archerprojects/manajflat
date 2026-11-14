// ManajFlat — commands/permissions.rs
// Version 1.0.0 — Saturday 14 November 2026
// Reads app metadata via libflatpak InstalledRef::load_metadata().
// Reads/writes user override files at ~/.local/share/flatpak/overrides/<app_id>.
// No elevation needed — user override files are in user home directory.
// Global override uses the special "global" filename.

use crate::error::{AppError, Result};
use crate::validate;
use libflatpak::prelude::*;
use libflatpak::{Installation, RefKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tauri::command;

// ── Data structures ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PermSource {
    AppDefault,  // declared in app metadata, not overridden
    UserGranted, // added by user override (not in app metadata)
    UserRevoked, // app declared it, user override revokes it with !prefix
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionItem {
    pub key: String,
    pub source: PermSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesystemEntry {
    pub path: String,
    pub access: String, // "rw", "ro", "create"
    pub source: PermSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusPolicy {
    pub name: String,
    pub policy: String, // "talk", "own", "subscribe", "see"
    pub source: PermSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVar {
    pub key: String,
    pub value: String, // empty string = unset
    pub source: PermSource,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AppPermissions {
    pub app_id: String,
    pub name: String,
    pub shared: Vec<PermissionItem>,
    pub sockets: Vec<PermissionItem>,
    pub devices: Vec<PermissionItem>,
    pub features: Vec<PermissionItem>,
    pub filesystems: Vec<FilesystemEntry>,
    pub persistent: Vec<PermissionItem>,
    pub session_bus: Vec<BusPolicy>,
    pub system_bus: Vec<BusPolicy>,
    pub environment: Vec<EnvVar>,
    pub has_override: bool, // true if a user override file exists
}

// ── Override file path helpers ─────────────────────────────────────────────────

fn override_dir() -> Result<PathBuf> {
    dirs_next::home_dir()
        .map(|h| {
            h.join(".local")
                .join("share")
                .join("flatpak")
                .join("overrides")
        })
        .ok_or_else(|| AppError::Io("Cannot determine home directory".to_string()))
}

/// Path of an app's (or the "global") override file. The ID is checked first,
/// so a crafted value can never point outside the overrides directory.
fn override_path(app_id: &str) -> Result<PathBuf> {
    validate::app_id(app_id)?;
    Ok(override_dir()?.join(app_id))
}

// ── Keyfile parsing ────────────────────────────────────────────────────────────

/// Minimal keyfile parser — reads [Section] key=value pairs.
/// Returns HashMap<section, HashMap<key, value>>.
pub(crate) fn parse_keyfile(content: &str) -> HashMap<String, HashMap<String, String>> {
    let mut result: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_section = String::new();

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            current_section = line[1..line.len() - 1].to_string();
            result.entry(current_section.clone()).or_default();
        } else if let Some((key, val)) = line.split_once('=') {
            if !current_section.is_empty() {
                result
                    .entry(current_section.clone())
                    .or_default()
                    .insert(key.trim().to_string(), val.trim().to_string());
            }
        }
    }
    result
}

/// Writes a keyfile from section map. Sections ordered: Application, Context, then rest.
fn write_keyfile(sections: &HashMap<String, HashMap<String, String>>) -> String {
    let mut output = String::new();
    let order = [
        "Application",
        "Context",
        "Session Bus Policy",
        "System Bus Policy",
        "Environment",
    ];

    let mut written: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for section in &order {
        if let Some(kvs) = sections.get(*section) {
            if kvs.is_empty() {
                continue;
            }
            output.push_str(&format!("[{}]\n", section));
            for (k, v) in kvs {
                output.push_str(&format!("{}={}\n", k, v));
            }
            output.push('\n');
            written.insert(section);
        }
    }

    // Any remaining sections not in the ordered list
    for (section, kvs) in sections {
        if written.contains(section.as_str()) || kvs.is_empty() {
            continue;
        }
        output.push_str(&format!("[{}]\n", section));
        for (k, v) in kvs {
            output.push_str(&format!("{}={}\n", k, v));
        }
        output.push('\n');
    }

    output
}

// ── Semicolon-separated value parsing ─────────────────────────────────────────

fn parse_semis(val: &str) -> Vec<String> {
    val.split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn format_semis(items: &[String]) -> String {
    if items.is_empty() {
        String::new()
    } else {
        format!("{};", items.join(";"))
    }
}

// ── Filesystem entry parsing ───────────────────────────────────────────────────

fn parse_filesystem_entry(raw: &str) -> (String, String) {
    // raw can be: "path", "path:ro", "path:rw", "path:create"
    // revoked entries start with !
    let raw = raw.trim_start_matches('!');
    if let Some((path, access)) = raw.rsplit_once(':') {
        (path.to_string(), access.to_string())
    } else {
        (raw.to_string(), "rw".to_string())
    }
}

// ── Core read logic ────────────────────────────────────────────────────────────

/// Merges app metadata keyfile with user override keyfile into AppPermissions.
/// source = AppDefault if only in metadata, UserGranted if only in override (or added),
/// UserRevoked if in metadata but override has !key.
fn merge_permissions(
    app_id: &str,
    name: &str,
    metadata: &HashMap<String, HashMap<String, String>>,
    override_data: &HashMap<String, HashMap<String, String>>,
    has_override: bool,
) -> AppPermissions {
    let empty = HashMap::new();
    let is_global = app_id == "global";

    let meta_ctx = metadata.get("Context").unwrap_or(&empty);
    let over_ctx = override_data.get("Context").unwrap_or(&empty);
    let meta_sess = metadata.get("Session Bus Policy").unwrap_or(&empty);
    let over_sess = override_data.get("Session Bus Policy").unwrap_or(&empty);
    let meta_sys = metadata.get("System Bus Policy").unwrap_or(&empty);
    let over_sys = override_data.get("System Bus Policy").unwrap_or(&empty);
    let meta_env = metadata.get("Environment").unwrap_or(&empty);
    let over_env = override_data.get("Environment").unwrap_or(&empty);

    // Helper: merge a semicolon list key from Context section
    let merge_list = |key: &str| -> Vec<PermissionItem> {
        let meta_vals: std::collections::HashSet<String> = meta_ctx
            .get(key)
            .map(|v| parse_semis(v).into_iter().collect())
            .unwrap_or_default();
        let over_vals: Vec<String> = over_ctx
            .get(key)
            .map(|v| parse_semis(v))
            .unwrap_or_default();

        let mut items: Vec<PermissionItem> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        // Process override values first — they take precedence
        for val in &over_vals {
            if let Some(stripped) = val.strip_prefix('!') {
                let clean = stripped.to_string();
                // Global override has no app metadata — every revoke it holds is shown.
                if is_global || meta_vals.contains(&clean) {
                    items.push(PermissionItem {
                        key: clean.clone(),
                        source: PermSource::UserRevoked,
                    });
                    seen.insert(clean);
                }
            } else {
                let source = if meta_vals.contains(val) {
                    PermSource::AppDefault
                } else {
                    PermSource::UserGranted
                };
                items.push(PermissionItem {
                    key: val.clone(),
                    source,
                });
                seen.insert(val.clone());
            }
        }

        // Add app defaults not mentioned in override
        for val in &meta_vals {
            if !seen.contains(val) {
                items.push(PermissionItem {
                    key: val.clone(),
                    source: PermSource::AppDefault,
                });
            }
        }

        items.sort_by(|a, b| a.key.cmp(&b.key));
        items
    };

    // Filesystems — more complex due to path:access format
    let filesystems = {
        let meta_fs: HashMap<String, String> = meta_ctx
            .get("filesystems")
            .map(|v| {
                parse_semis(v)
                    .into_iter()
                    .map(|e| {
                        let (path, access) = parse_filesystem_entry(&e);
                        (path, access)
                    })
                    .collect()
            })
            .unwrap_or_default();

        let over_fs: Vec<String> = over_ctx
            .get("filesystems")
            .map(|v| parse_semis(v))
            .unwrap_or_default();

        let mut entries: Vec<FilesystemEntry> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        for raw in &over_fs {
            let revoked = raw.starts_with('!');
            let (path, access) = parse_filesystem_entry(raw);
            let source = if revoked {
                PermSource::UserRevoked
            } else if meta_fs.contains_key(&path) {
                PermSource::AppDefault
            } else {
                PermSource::UserGranted
            };
            entries.push(FilesystemEntry {
                path: path.clone(),
                access,
                source,
            });
            seen.insert(path);
        }

        for (path, access) in &meta_fs {
            if !seen.contains(path) {
                entries.push(FilesystemEntry {
                    path: path.clone(),
                    access: access.clone(),
                    source: PermSource::AppDefault,
                });
            }
        }

        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries
    };

    // Bus policies — merge session and system
    let merge_bus = |meta_bus: &HashMap<String, String>,
                     over_bus: &HashMap<String, String>|
     -> Vec<BusPolicy> {
        let mut policies: Vec<BusPolicy> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        for (name, policy) in over_bus {
            let source = if meta_bus.contains_key(name) {
                PermSource::AppDefault
            } else {
                PermSource::UserGranted
            };
            policies.push(BusPolicy {
                name: name.clone(),
                policy: policy.clone(),
                source,
            });
            seen.insert(name.clone());
        }

        for (name, policy) in meta_bus {
            if !seen.contains(name) {
                policies.push(BusPolicy {
                    name: name.clone(),
                    policy: policy.clone(),
                    source: PermSource::AppDefault,
                });
            }
        }

        policies.sort_by(|a, b| a.name.cmp(&b.name));
        policies
    };

    // Environment variables
    let environment = {
        let mut vars: Vec<EnvVar> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        for (key, val) in over_env {
            let source = if meta_env.contains_key(key) {
                PermSource::AppDefault
            } else {
                PermSource::UserGranted
            };
            vars.push(EnvVar {
                key: key.clone(),
                value: val.clone(),
                source,
            });
            seen.insert(key.clone());
        }

        for (key, val) in meta_env {
            if !seen.contains(key) {
                vars.push(EnvVar {
                    key: key.clone(),
                    value: val.clone(),
                    source: PermSource::AppDefault,
                });
            }
        }

        vars.sort_by(|a, b| a.key.cmp(&b.key));
        vars
    };

    AppPermissions {
        app_id: app_id.to_string(),
        name: name.to_string(),
        shared: merge_list("shared"),
        sockets: merge_list("sockets"),
        devices: merge_list("devices"),
        features: merge_list("features"),
        persistent: merge_list("persistent"),
        filesystems,
        session_bus: merge_bus(meta_sess, over_sess),
        system_bus: merge_bus(meta_sys, over_sys),
        environment,
        has_override,
    }
}

// ── Commands ───────────────────────────────────────────────────────────────────

/// Returns merged permissions for an installed app.
/// Reads app metadata from libflatpak, overlay with user override file if present.
#[command]
pub async fn get_app_permissions(app_id: String) -> Result<AppPermissions> {
    tauri::async_runtime::spawn_blocking(move || {
        let installation = Installation::new_system(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        // Find the installed ref — use list_installed_refs to catch sideloads
        let refs = installation
            .list_installed_refs(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;

        let installed_ref = refs
            .iter()
            .find(|r| r.kind() == RefKind::App && r.name().as_deref() == Some(app_id.as_str()))
            .ok_or_else(|| AppError::Flatpak(format!("App not found: {}", app_id)))?;

        let name = installed_ref
            .appdata_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| app_id.clone());

        // Load metadata keyfile from the installed ref
        let metadata_bytes = installed_ref
            .load_metadata(libflatpak::gio::Cancellable::NONE)
            .map_err(|e| AppError::Flatpak(e.to_string()))?;
        let metadata_str = String::from_utf8_lossy(&metadata_bytes).to_string();
        let metadata = parse_keyfile(&metadata_str);

        // Load user override file if present
        let override_file = override_path(&app_id)?;
        let (override_data, has_override) = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            (parse_keyfile(&content), true)
        } else {
            (HashMap::new(), false)
        };

        Ok(merge_permissions(
            &app_id,
            &name,
            &metadata,
            &override_data,
            has_override,
        ))
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Returns permissions for the global override (applies to all apps).
#[command]
pub async fn get_global_permissions() -> Result<AppPermissions> {
    tauri::async_runtime::spawn_blocking(|| {
        let override_file = override_path("global")?;
        let (override_data, has_override) = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            (parse_keyfile(&content), true)
        } else {
            (HashMap::new(), false)
        };

        // Global has no app metadata — everything is user-granted or user-revoked
        Ok(merge_permissions(
            "global",
            "Global Overrides",
            &HashMap::new(),
            &override_data,
            has_override,
        ))
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Toggles a simple permission item (shared, sockets, devices, features, persistent).
/// action: "grant" | "revoke" | "restore"
///   grant   — add to override (user-granted permission not in app metadata)
///   revoke  — add !value to override (block an app-declared permission)
///   restore — remove any override entry, restoring app default
#[command]
pub async fn set_permission(
    app_id: String,
    section: String,
    key: String,
    value: String,
    action: String, // "grant" | "revoke" | "restore"
) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let override_file = override_path(&app_id)?;
        let dir = override_dir()?;
        fs::create_dir_all(&dir).map_err(|e| AppError::Io(e.to_string()))?;

        let mut sections: HashMap<String, HashMap<String, String>> = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            parse_keyfile(&content)
        } else {
            HashMap::new()
        };

        let ctx = sections.entry(section.clone()).or_default();
        let current_raw = ctx.get(&key).cloned().unwrap_or_default();
        let mut items: Vec<String> = parse_semis(&current_raw);

        // Remove any existing entry for this value (with or without !)
        items.retain(|i| i.trim_start_matches('!') != value.as_str());

        match action.as_str() {
            "grant" => items.push(value.clone()),
            "revoke" => items.push(format!("!{}", value)),
            "restore" => { /* already removed above */ }
            _ => {}
        }

        if items.is_empty() {
            ctx.remove(&key);
        } else {
            ctx.insert(key, format_semis(&items));
        }

        sections.retain(|_, v| !v.is_empty());

        if sections.is_empty() {
            if override_file.exists() {
                fs::remove_file(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            }
        } else {
            fs::write(&override_file, write_keyfile(&sections))
                .map_err(|e| AppError::Io(e.to_string()))?;
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Adds a filesystem permission entry.
#[command]
pub async fn add_filesystem(app_id: String, path: String, access: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let override_file = override_path(&app_id)?;
        let dir = override_dir()?;
        fs::create_dir_all(&dir).map_err(|e| AppError::Io(e.to_string()))?;

        let mut sections: HashMap<String, HashMap<String, String>> = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            parse_keyfile(&content)
        } else {
            HashMap::new()
        };

        let ctx = sections.entry("Context".to_string()).or_default();
        let current_raw = ctx.get("filesystems").cloned().unwrap_or_default();
        let mut items: Vec<String> = parse_semis(&current_raw);

        // Remove any existing entry for this path
        items.retain(|i| {
            let (p, _) = parse_filesystem_entry(i);
            p != path
        });

        let entry = if access == "rw" {
            path.clone()
        } else {
            format!("{}:{}", path, access)
        };
        items.push(entry);

        ctx.insert("filesystems".to_string(), format_semis(&items));

        fs::write(&override_file, write_keyfile(&sections))
            .map_err(|e| AppError::Io(e.to_string()))?;

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Removes a filesystem entry from the override.
/// action: "revoke" (app default — add !path) | "remove" (user grant — just delete)
#[command]
pub async fn remove_filesystem(app_id: String, path: String, action: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let override_file = override_path(&app_id)?;
        let dir = override_dir()?;
        fs::create_dir_all(&dir).map_err(|e| AppError::Io(e.to_string()))?;

        let mut sections: HashMap<String, HashMap<String, String>> = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            parse_keyfile(&content)
        } else {
            HashMap::new()
        };

        let ctx = sections.entry("Context".to_string()).or_default();
        let current_raw = ctx.get("filesystems").cloned().unwrap_or_default();
        let mut items: Vec<String> = parse_semis(&current_raw);

        // Remove all entries for this path
        items.retain(|i| {
            let (p, _) = parse_filesystem_entry(i);
            p != path
        });

        if action == "revoke" {
            items.push(format!("!{}", path));
        }

        if items.is_empty() {
            ctx.remove("filesystems");
        } else {
            ctx.insert("filesystems".to_string(), format_semis(&items));
        }

        sections.retain(|_, v| !v.is_empty());

        if sections.is_empty() {
            if override_file.exists() {
                fs::remove_file(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            }
        } else {
            fs::write(&override_file, write_keyfile(&sections))
                .map_err(|e| AppError::Io(e.to_string()))?;
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}
/// Sets a bus policy entry (session or system bus).
#[command]
pub async fn set_bus_policy(
    app_id: String,
    bus: String, // "session" | "system"
    name: String,
    policy: String, // "talk" | "own" | "subscribe" | "see" | "none" (none = remove)
) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let override_file = override_path(&app_id)?;
        let dir = override_dir()?;
        fs::create_dir_all(&dir).map_err(|e| AppError::Io(e.to_string()))?;

        let section = if bus == "session" {
            "Session Bus Policy"
        } else {
            "System Bus Policy"
        };

        let mut sections: HashMap<String, HashMap<String, String>> = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            parse_keyfile(&content)
        } else {
            HashMap::new()
        };

        let bus_section = sections.entry(section.to_string()).or_default();

        if policy == "none" {
            bus_section.remove(&name);
        } else {
            bus_section.insert(name, policy);
        }

        sections.retain(|_, v| !v.is_empty());

        if sections.is_empty() {
            if override_file.exists() {
                fs::remove_file(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            }
        } else {
            fs::write(&override_file, write_keyfile(&sections))
                .map_err(|e| AppError::Io(e.to_string()))?;
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Sets or removes an environment variable override.
/// value=None removes the entry; value=Some("") sets KEY= (unsets in sandbox).
#[command]
pub async fn set_env_var(app_id: String, key: String, value: Option<String>) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let override_file = override_path(&app_id)?;
        let dir = override_dir()?;
        fs::create_dir_all(&dir).map_err(|e| AppError::Io(e.to_string()))?;

        let mut sections: HashMap<String, HashMap<String, String>> = if override_file.exists() {
            let content =
                fs::read_to_string(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            parse_keyfile(&content)
        } else {
            HashMap::new()
        };

        let env_section = sections.entry("Environment".to_string()).or_default();

        match value {
            Some(v) => {
                env_section.insert(key, v);
            }
            None => {
                env_section.remove(&key);
            }
        }

        sections.retain(|_, v| !v.is_empty());

        if sections.is_empty() {
            if override_file.exists() {
                fs::remove_file(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
            }
        } else {
            fs::write(&override_file, write_keyfile(&sections))
                .map_err(|e| AppError::Io(e.to_string()))?;
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

/// Resets all permissions for an app by deleting its override file.
#[command]
pub async fn reset_app_permissions(app_id: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let override_file = override_path(&app_id)?;
        if override_file.exists() {
            fs::remove_file(&override_file).map_err(|e| AppError::Io(e.to_string()))?;
        }
        Ok(())
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kf(content: &str) -> HashMap<String, HashMap<String, String>> {
        parse_keyfile(content)
    }

    #[test]
    fn keyfile_round_trip_keeps_values() {
        let src = "[Context]\nshared=network;ipc;\nsockets=!x11;\n\n[Environment]\nFOO=bar\n";
        let parsed = kf(src);
        let again = kf(&write_keyfile(&parsed));
        assert_eq!(parsed, again);
        assert_eq!(again["Context"]["sockets"], "!x11;");
        assert_eq!(again["Environment"]["FOO"], "bar");
    }

    #[test]
    fn filesystem_entry_access_modes() {
        assert_eq!(parse_filesystem_entry("home"), ("home".into(), "rw".into()));
        assert_eq!(
            parse_filesystem_entry("~/Music:ro"),
            ("~/Music".into(), "ro".into())
        );
        assert_eq!(
            parse_filesystem_entry("!xdg-download:create"),
            ("xdg-download".into(), "create".into())
        );
    }

    #[test]
    fn app_revoke_of_declared_permission_is_shown() {
        let meta = kf("[Context]\nsockets=x11;wayland;\n");
        let over = kf("[Context]\nsockets=!x11;\n");
        let p = merge_permissions("org.example.App", "App", &meta, &over, true);
        let x11 = p.sockets.iter().find(|i| i.key == "x11").unwrap();
        assert_eq!(x11.source, PermSource::UserRevoked);
        let wl = p.sockets.iter().find(|i| i.key == "wayland").unwrap();
        assert_eq!(wl.source, PermSource::AppDefault);
    }

    #[test]
    fn global_revokes_are_shown() {
        let over = kf("[Context]\nsockets=!x11;\nshared=network;\n");
        let p = merge_permissions("global", "Global Overrides", &HashMap::new(), &over, true);
        let x11 = p
            .sockets
            .iter()
            .find(|i| i.key == "x11")
            .expect("global revoke missing");
        assert_eq!(x11.source, PermSource::UserRevoked);
        assert_eq!(p.shared[0].source, PermSource::UserGranted);
    }

    #[test]
    fn override_path_rejects_traversal() {
        assert!(override_path("../../.bashrc").is_err());
        assert!(override_path("/etc/passwd").is_err());
        assert!(override_path("global").is_ok());
        assert!(override_path("org.kde.kate").is_ok());
    }
}
