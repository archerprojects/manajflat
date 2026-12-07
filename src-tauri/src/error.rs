// ManajFlat — error.rs
// Version 1.0.3 — Tuesday 8 December 2026
// Unified error type. All commands return Result<T, AppError>.
// AppError implements Serialize so Tauri can pass it to the frontend.

use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error, Serialize)]
pub enum AppError {
    #[error("Flatpak error: {0}")]
    Flatpak(String),

    #[error("Flathub API error: {0}")]
    Api(String),

    #[error("IO error: {0}")]
    Io(String),

    #[error("Unknown error: {0}")]
    Unknown(String),
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        AppError::Api(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
