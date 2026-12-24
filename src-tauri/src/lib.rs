// src-tauri/src/lib.rs — Tauri application entry point.
mod commands;
mod crypto;
mod entry;
mod generator;
mod vault;

use commands::AppState;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            session: Mutex::new(None),
            last_active: Mutex::new(Instant::now()),
            failed_unlocks: Mutex::new(0),
            unlock_locked_until: Mutex::new(None),
        })
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(30));
                    let state = handle.state::<AppState>();
                    let elapsed = state.last_active.lock().unwrap().elapsed();
                    if elapsed > Duration::from_secs(300) {
                        let mut session = state.session.lock().unwrap();
                        if session.is_some() {
                            *session = None;
                            let _ = handle.emit("vault-auto-locked", ());
                        }
                    }
                }
            });
            Ok(())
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
            commands::copy_username,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
