// src-tauri/src/lib.rs — Tauri application entry point.
mod commands;
mod crypto;
mod entry;
mod generator;
mod vault;

use commands::AppState;
use std::sync::Mutex;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            session: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            commands::vault_status,
            commands::create_vault,
            commands::unlock,
            commands::lock,
            commands::list_entries,
            commands::get_password,
            commands::add_entry,
            commands::update_entry,
            commands::delete_entry,
            commands::generate_password,
            commands::copy_password,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
