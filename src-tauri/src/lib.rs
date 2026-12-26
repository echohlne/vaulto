// src-tauri/src/lib.rs — Tauri application entry point.
//
// vault_path() uses dirs::data_dir() which resolves to:
//   Windows : %APPDATA%\Vaulto\vault.enc  (e.g. C:\Users\<user>\AppData\Roaming\Vaulto\vault.enc)
//   macOS   : ~/Library/Application Support/Vaulto/vault.enc
//   Linux   : ~/.local/share/Vaulto/vault.enc
//   Android : <app_data_dir>/Vaulto/vault.enc  (via dirs crate)
//
// WindowEvent::Focused is part of the Tauri 2 cross-platform API and is
// supported on Windows, macOS, and Linux (X11/Wayland). Mobile platforms
// (Android, iOS) may not emit Focused events; the auto-lock there relies
// solely on the inactivity timer.
mod commands;
mod crypto;
mod entry;
mod generator;
mod import_export;
mod vault;

use commands::AppState;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, WindowEvent};

/// How long the window must stay unfocused before the vault is locked.
const UNFOCUS_LOCK_AFTER: Duration = Duration::from_secs(120);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            session: Mutex::new(None),
            last_active: Mutex::new(Instant::now()),
            failed_unlocks: Mutex::new(0),
            unlock_locked_until: Mutex::new(None),
            unfocused_since: Mutex::new(None),
            clip_secret: Mutex::new(None),
        })
        .setup(|app| {
            let handle = app.handle().clone();

            // Background thread: inactivity auto-lock (5 min) and
            // unfocus auto-lock (2 min). Runs every 15 seconds.
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(15));
                    let state = handle.state::<AppState>();

                    let should_lock = {
                        // Inactivity check
                        let idle = state.last_active.lock().unwrap().elapsed()
                            > Duration::from_secs(300);

                        // Unfocus check
                        let unfocus = state
                            .unfocused_since
                            .lock()
                            .unwrap()
                            .map(|t| t.elapsed() > UNFOCUS_LOCK_AFTER)
                            .unwrap_or(false);

                        idle || unfocus
                    };

                    if should_lock {
                        let mut session = state.session.lock().unwrap();
                        if let Some(s) = session.as_mut() {
                            s.log_event("auto_locked", "自动锁定");
                        }
                        if session.is_some() {
                            *session = None;
                            drop(session);
                            commands::clear_clipboard_guard(&state);
                            let _ = handle.emit("vault-auto-locked", ());
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(focused) = event {
                let state = window.state::<AppState>();
                let mut unfocused_since = state.unfocused_since.lock().unwrap();
                if *focused {
                    *unfocused_since = None;
                } else {
                    // Record when focus was lost (only if not already tracking).
                    if unfocused_since.is_none() {
                        *unfocused_since = Some(Instant::now());
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::vault_status,
            commands::create_vault,
            commands::unlock,
            commands::unlock_cooldown,
            commands::lock,
            commands::list_entries,
            commands::list_audit_logs,
            commands::get_password,
            commands::add_entry,
            commands::update_entry,
            commands::delete_entry,
            commands::generate_password,
            commands::copy_password,
            commands::copy_username,
            commands::change_master_password,
            commands::rename_tag,
            commands::delete_tag,
            commands::get_vault_location,
            commands::set_vault_location,
            commands::reset_vault_location,
            commands::default_export_path,
            commands::export_vault,
            commands::import_vault,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
