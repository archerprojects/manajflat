// ManajFlat — lib.rs
// Version 1.0.0 — Saturday 14 November 2026
// Application entry point. Registers all Tauri commands.
// Handles .flatpak bundle paths passed via argv (Open With / double-click):
//   - cold start: path stashed in managed state, frontend pulls it via take_pending_bundle
//   - running instance: single-instance plugin forwards argv, path emitted as "bundle-opened"

mod commands;
mod error;
mod validate;

use std::path::Path;
use std::sync::Mutex;

use tauri::{Emitter, Manager};

use commands::{
    browse, bundle, housekeeping, installed, permissions, remotes, repair, theme, updates,
};

/// Bundle path received on cold-start argv, awaiting frontend pickup.
struct PendingBundle(Mutex<Option<String>>);

/// Scans launch args (arg0 excluded) for an existing .flatpak file path.
fn bundle_arg(args: &[String]) -> Option<String> {
    args.iter()
        .skip(1)
        .find(|a| a.ends_with(".flatpak") && Path::new(a).is_file())
        .cloned()
}

/// Returns and clears the bundle path stashed at cold start, if any.
#[tauri::command]
fn take_pending_bundle(state: tauri::State<'_, PendingBundle>) -> Option<String> {
    state.0.lock().ok()?.take()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cold_start_bundle = bundle_arg(&std::env::args().collect::<Vec<_>>());

    tauri::Builder::default()
        // Must be the first plugin registered.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            if let Some(path) = bundle_arg(&argv) {
                let _ = app.emit("bundle-opened", path);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(PendingBundle(Mutex::new(cold_start_bundle)))
        .invoke_handler(tauri::generate_handler![
            take_pending_bundle,
            theme::get_theme,
            installed::list_installed,
            installed::get_installed_app_detail,
            installed::uninstall_app,
            installed::uninstall_batch,
            updates::list_updates,
            updates::update_app,
            updates::update_all,
            browse::get_recently_added,
            browse::search_flathub,
            browse::get_app_detail,
            browse::get_app_branches,
            browse::install_app,
            browse::install_from_file,
            bundle::inspect_bundle,
            bundle::install_runtime,
            bundle::open_flathub_page,
            bundle::runtime_advice,
            remotes::list_remotes,
            remotes::add_remote,
            remotes::remove_remote,
            remotes::set_remote_enabled,
            housekeeping::list_unused_runtimes,
            housekeeping::remove_unused_runtimes,
            housekeeping::get_disk_usage,
            housekeeping::list_orphaned_data,
            housekeeping::remove_orphaned_data,
            housekeeping::check_orphaned_data,
            repair::run_repair,
            permissions::get_app_permissions,
            permissions::get_global_permissions,
            permissions::set_permission,
            permissions::add_filesystem,
            permissions::remove_filesystem,
            permissions::set_bus_policy,
            permissions::set_env_var,
            permissions::reset_app_permissions,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ManajFlat");
}
