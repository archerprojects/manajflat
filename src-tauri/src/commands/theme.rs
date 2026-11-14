// ManajFlat — commands/theme.rs
// Version 1.0.0 — Saturday 14 November 2026
// Detects active GTK theme via gsettings.
// Returns "dark" or "light". Frontend applies data-theme attribute.
// Per lean-app-theming-directive-v1.md — Tauri 2 / React stack.

use tauri::command;

#[command]
pub fn get_theme() -> String {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
        .output()
        .unwrap_or_else(|_| std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: vec![],
            stderr: vec![],
        });
    let theme = String::from_utf8_lossy(&output.stdout);
    if theme.contains("dark") {
        "dark".into()
    } else {
        "light".into()
    }
}
