// ManajFlat — main.rs
// Version 1.0.0 — Saturday 14 November 2026
// Tauri entry point. All application logic lives in lib.rs.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    manajflat_lib::run();
}
