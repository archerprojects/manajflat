// ManajFlat — commands/browse.rs
// Version 1.0.0 — Saturday 14 November 2026
// Flathub API v2 calls via reqwest in Rust backend — no CSP issues.
// Category browsing uses GET /collection/category/{slug}.
// Text search uses POST /search — no category filters in POST body.
// Branch listing uses GET /summary/{app_id}.
// Install operations use pkexec — polkit dialog per operation.

use crate::error::{AppError, Result};
use crate::validate;
use serde::{Deserialize, Serialize};
use std::process::Command;
use tauri::command;

const FLATHUB_API: &str = "https://flathub.org/api/v2";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FlathubApp {
    pub app_id: String,
    pub name: String,
    pub summary: String,
    pub icon: Option<String>, // full URL from API — preferred over constructed path
    pub verified: bool,
    pub verification_method: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AppDetail {
    pub app_id: String,
    pub name: String,
    pub summary: String,
    pub description: Option<String>,
    pub developer_name: Option<String>,
    pub version: Option<String>,
    pub categories: Vec<String>,
    pub screenshots: Vec<String>,
    pub homepage: Option<String>,
    pub icon: Option<String>,
    pub verified: bool,
    pub verification_method: String,
    pub verification_site: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BranchInfo {
    pub branch: String,
    pub download_size: u64,
    pub installed_size: u64,
}

/// Loads recently added apps from Flathub.
#[command]
pub async fn get_recently_added() -> Result<Vec<FlathubApp>> {
    let url = format!("{}/collection/recently-added", FLATHUB_API);
    let resp = reqwest::get(&url)
        .await
        .map_err(|e| AppError::Api(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::Api(format!(
            "Flathub API error: {}",
            resp.status()
        )));
    }
    let raw: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::Api(e.to_string()))?;
    Ok(parse_app_list(&raw))
}

/// Searches or browses Flathub.
/// - Category only (no query): GET /collection/category/{slug}
/// - Query present: POST /search — Flathub v2 does not support combined text+category.
#[command]
pub async fn search_flathub(query: String, category: String) -> Result<Vec<FlathubApp>> {
    let client = reqwest::Client::new();

    if query.is_empty() && !category.is_empty() {
        validate::token(&category)?;
        let url = format!("{}/collection/category/{}", FLATHUB_API, category);
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Api(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AppError::Api(format!(
                "Flathub category error: {}",
                resp.status()
            )));
        }
        let raw: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Api(e.to_string()))?;
        return Ok(parse_app_list(&raw));
    }

    if !query.is_empty() {
        let body = serde_json::json!({ "query": query });
        let resp = client
            .post(format!("{}/search", FLATHUB_API))
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::Api(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AppError::Api(format!(
                "Flathub search error: {}",
                resp.status()
            )));
        }
        let raw: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Api(e.to_string()))?;
        let apps = if let Some(hits) = raw.get("hits") {
            parse_app_list(hits)
        } else {
            parse_app_list(&raw)
        };
        return Ok(apps);
    }

    get_recently_added().await
}

/// Fetches full app detail from appstream endpoint.
/// Verification fields are passed in from the browse result — appstream does not carry them.
#[command]
pub async fn get_app_detail(
    app_id: String,
    verified: bool,
    verification_method: String,
) -> Result<AppDetail> {
    validate::app_id(&app_id)?;
    let url = format!("{}/appstream/{}", FLATHUB_API, app_id);
    let resp = reqwest::get(&url)
        .await
        .map_err(|e| AppError::Api(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::Api(format!(
            "App detail error: {}",
            resp.status()
        )));
    }
    let raw: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::Api(e.to_string()))?;

    let screenshots = raw
        .get("screenshots")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|shot| {
                    let sizes = shot.get("sizes")?.as_array()?;
                    let preferred = sizes
                        .iter()
                        .find(|s| s.get("width").and_then(|w| w.as_str()) == Some("752"));
                    let chosen = preferred.or_else(|| sizes.last())?;
                    chosen.get("src")?.as_str().map(|s| s.to_string())
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let categories = raw
        .get("categories")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let version = raw
        .get("releases")
        .and_then(|r| r.as_array())
        .and_then(|r| r.first())
        .and_then(|r| r.get("version"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Icon from appstream icons array — prefer 128px cached URL
    let icon = raw
        .get("icons")
        .and_then(|i| i.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|i| i.get("width").and_then(|w| w.as_u64()) == Some(128))
                .or_else(|| arr.last())
        })
        .and_then(|i| i.get("url").and_then(|u| u.as_str()))
        .map(|s| s.to_string());

    let verification_site = raw
        .get("verification_website")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(AppDetail {
        app_id,
        name: raw
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        summary: raw
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        description: raw
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        developer_name: raw
            .get("developer_name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        homepage: raw
            .get("urls")
            .and_then(|u| u.get("homepage"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        version,
        categories,
        screenshots,
        icon,
        verified,
        verification_method,
        verification_site,
    })
}

/// Returns available branches for an app from Flathub summary endpoint.
/// Most apps only have 'stable'. Only show picker in UI when count > 1.
#[command]
pub async fn get_app_branches(app_id: String) -> Result<Vec<BranchInfo>> {
    validate::app_id(&app_id)?;
    let url = format!("{}/summary/{}", FLATHUB_API, app_id);
    let resp = reqwest::get(&url)
        .await
        .map_err(|e| AppError::Api(e.to_string()))?;
    if !resp.status().is_success() {
        // Not all apps have a summary entry — return stable as fallback
        return Ok(vec![BranchInfo {
            branch: "stable".to_string(),
            download_size: 0,
            installed_size: 0,
        }]);
    }
    let raw: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::Api(e.to_string()))?;

    let branches = raw
        .get("branches")
        .and_then(|b| b.as_object())
        .map(|obj| {
            obj.iter()
                .map(|(branch, info)| BranchInfo {
                    branch: branch.clone(),
                    download_size: info
                        .get("download_size")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    installed_size: info
                        .get("installed_size")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| {
            vec![BranchInfo {
                branch: "stable".to_string(),
                download_size: 0,
                installed_size: 0,
            }]
        });

    Ok(branches)
}

/// Installs a Flatpak from Flathub via pkexec — polkit dialog.
/// Branch defaults to "stable" if not specified.
#[command]
pub async fn install_app(app_id: String, branch: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        // Remote and ref are separate argv entries — flatpak rejects a ref name
        // containing ':'. Ref format: app_id//branch (empty arch = default).
        validate::app_id(&app_id)?;
        validate::token(&branch)?;
        let ref_str = format!("{}//{}", app_id, branch);
        // "--" ends option parsing — remote and ref can never be read as flags.
        let output = Command::new("pkexec")
            .args([
                "flatpak", "install", "--system", "-y", "--", "flathub", &ref_str,
            ])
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

/// Installs a local .flatpak bundle via pkexec — polkit dialog.
#[command]
pub async fn install_from_file(path: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let output = Command::new("pkexec")
            // "--" ends option parsing — the bundle path can never be read as a flag.
            .args([
                "flatpak", "install", "--system", "--bundle", "-y", "--", &path,
            ])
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

/// Parse app list from Flathub API response — handles search, collection, and recently-added shapes.
fn parse_app_list(raw: &serde_json::Value) -> Vec<FlathubApp> {
    let arr = if let Some(a) = raw.as_array() {
        a.clone()
    } else if let Some(a) = raw.get("hits").and_then(|v| v.as_array()) {
        a.clone()
    } else if let Some(a) = raw.get("apps").and_then(|v| v.as_array()) {
        a.clone()
    } else {
        return vec![];
    };

    arr.iter()
        .map(|app| FlathubApp {
            app_id: app
                .get("app_id")
                .or_else(|| app.get("id"))
                .or_else(|| app.get("flatpakAppId"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            name: app
                .get("name")
                .or_else(|| app.get("title"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            summary: app
                .get("summary")
                .or_else(|| app.get("subtitle"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            icon: app
                .get("icon")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            verified: app
                .get("verification_verified")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            verification_method: app
                .get("verification_method")
                .and_then(|v| v.as_str())
                .unwrap_or("none")
                .to_string(),
        })
        .filter(|a| !a.app_id.is_empty())
        .collect()
}
