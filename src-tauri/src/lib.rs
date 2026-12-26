// src-tauri/src/lib.rs — Tauri application entry point.
//
// Vault storage resolves via storage::VaultPaths (dirs::data_dir base):
//   Windows : %APPDATA%\Vaulto\vault.enc  (e.g. C:\Users\<user>\AppData\Roaming\Vaulto\vault.enc)
//   macOS   : ~/Library/Application Support/Vaulto/vault.enc
//   Linux   : ~/.local/share/Vaulto/vault.enc
// WindowEvent::Focused is part of the Tauri 2 cross-platform API and is
// supported on Windows, macOS, and Linux (X11/Wayland). Mobile platforms
// may not emit Focused events; the auto-lock there relies solely on the
// inactivity timer.
mod commands;
mod crypto;
mod entry;
mod events;
mod generator;
mod import_export;
mod storage;
mod vault;

use std::time::{Duration, Instant};
use tauri::{Manager, WindowEvent};

use commands::AppState;

/// How long the window must stay unfocused before the vault is locked.
const UNFOCUS_LOCK_AFTER: Duration = Duration::from_secs(120);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .setup(|app| {
            let handle = app.handle().clone();

            // Background thread: inactivity auto-lock (5 min) and
            // unfocus auto-lock (2 min). Runs every 15 seconds.
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(15));
                    let state = handle.state::<AppState>();

                    let should_lock = {
                        let inner = commands::lock_inner(&state);

                        // Inactivity check
                        let idle = inner.last_active.elapsed() > Duration::from_secs(300);

                        // Unfocus check
                        let unfocus = inner
                            .unfocused_since
                            .map(|t| t.elapsed() > UNFOCUS_LOCK_AFTER)
                            .unwrap_or(false);

                        idle || unfocus
                    };

                    if should_lock {
                        // Take the lock only to flip the session off.
                        let had_session = {
                            let mut inner = commands::lock_inner(&state);
                            let had = inner.session.is_some();
                            if let Some(ref mut session) = inner.session {
                                session.log_event(entry::audit::AUTO_LOCKED, "自动锁定");
                            }
                            inner.session = None;
                            had
                        };
                        if had_session {
                            commands::clear_clipboard_guard(&state);
                            events::emit(&handle, events::VAULT_AUTO_LOCKED);
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(focused) = event {
                let state = window.state::<AppState>();
                let mut inner = commands::lock_inner(&state);
                if *focused {
                    inner.unfocused_since = None;
                } else if inner.unfocused_since.is_none() {
                    inner.unfocused_since = Some(Instant::now());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::lifecycle::vault_status,
            commands::lifecycle::create_vault,
            commands::lifecycle::unlock,
            commands::lifecycle::unlock_cooldown,
            commands::lifecycle::lock,
            commands::lifecycle::change_master_password,
            commands::entries::list_entries,
            commands::entries::get_password,
            commands::entries::add_entry,
            commands::entries::update_entry,
            commands::entries::delete_entry,
            commands::entries::rename_tag,
            commands::entries::delete_tag,
            commands::clipboard::generate_password,
            commands::clipboard::copy_password,
            commands::clipboard::copy_username,
            commands::io::list_audit_logs,
            commands::io::get_vault_location,
            commands::io::set_vault_location,
            commands::io::reset_vault_location,
            commands::io::default_export_path,
            commands::io::export_vault,
            commands::io::import_vault,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
