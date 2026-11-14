// ManajFlat — commands/repair.rs
// Version 1.0.0 — Saturday 14 November 2026
// Flatpak installation repair via pkexec.
// Installation::repair() from libflatpak silently dry-runs without root.
// pkexec flatpak repair captures real output and requires polkit auth.

use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::process::Command;
use tauri::command;

#[derive(Debug, Serialize, Deserialize)]
pub struct RepairResult {
    pub success: bool,
    pub output: String,
}

/// Runs flatpak repair via pkexec — triggers polkit auth dialog.
/// Captures combined stdout/stderr and returns to frontend for display.
#[command]
pub async fn run_repair() -> Result<RepairResult> {
    tauri::async_runtime::spawn_blocking(|| {
        let output = Command::new("pkexec")
            .args(["flatpak", "repair"])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        // Combine stdout and stderr — flatpak repair writes progress to stderr
        let combined = if stderr.is_empty() {
            stdout
        } else if stdout.is_empty() {
            stderr
        } else {
            format!("{}\n{}", stdout, stderr)
        };

        let output_text = if combined.trim().is_empty() {
            "Repair complete. No issues found.".to_string()
        } else {
            combined.trim().to_string()
        };

        Ok(RepairResult {
            success: output.status.success(),
            output: output_text,
        })
    })
    .await
    .map_err(|e| AppError::Unknown(e.to_string()))?
}
