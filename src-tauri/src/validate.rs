// ManajFlat — validate.rs
// Version 1.0.3 — Tuesday 8 December 2026
// Input checks for values that arrive from the frontend and reach the
// filesystem, a pkexec argument list, or a Flathub URL path.

use crate::error::{AppError, Result};

/// True for a name made only of ASCII letters, digits, '.', '_' and '-',
/// that is non-empty, at most 255 bytes, and does not start with '.' or '-'.
/// Rules out '/', '..', absolute paths and option-like values.
fn is_safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('.')
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Flatpak application ID, or the special "global" override name.
pub fn app_id(id: &str) -> Result<()> {
    if is_safe_name(id) {
        Ok(())
    } else {
        Err(AppError::Io(format!("Invalid application ID: {id}")))
    }
}

/// Flatpak remote name.
pub fn remote_name(name: &str) -> Result<()> {
    if is_safe_name(name) {
        Ok(())
    } else {
        Err(AppError::Flatpak(format!("Invalid remote name: {name}")))
    }
}

/// Branch name or Flathub category slug — same character rules.
pub fn token(value: &str) -> Result<()> {
    if is_safe_name(value) {
        Ok(())
    } else {
        Err(AppError::Api(format!("Invalid value: {value}")))
    }
}

/// Installation scope from the frontend: "system" or "user" only.
/// String action rather than a bool (see notes: Tauri bool params are unreliable).
pub fn installation(value: &str) -> Result<()> {
    match value {
        "system" | "user" => Ok(()),
        _ => Err(AppError::Flatpak(format!("Invalid installation: {value}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_accepts_only_system_or_user() {
        assert!(installation("system").is_ok());
        assert!(installation("user").is_ok());
        for v in ["", "System", "both", "--user", "system "] {
            assert!(installation(v).is_err(), "{v:?}");
        }
    }

    #[test]
    fn accepts_real_ids() {
        for id in [
            "org.kde.kate",
            "com.archerprojects.manajflat",
            "io.github.some_user.App-Name",
            "global",
        ] {
            assert!(app_id(id).is_ok(), "{id}");
        }
    }

    #[test]
    fn rejects_path_and_option_values() {
        for id in [
            "",
            ".",
            "..",
            "../..",
            "/",
            "/home/user",
            "a/b",
            "-y",
            "--force",
            ".hidden",
            "a b",
            "a;b",
            "a\nb",
        ] {
            assert!(app_id(id).is_err(), "{id:?}");
        }
    }

    #[test]
    fn rejects_overlong() {
        assert!(app_id(&"a".repeat(256)).is_err());
        assert!(app_id(&"a".repeat(255)).is_ok());
    }
}
