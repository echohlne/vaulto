// src-tauri/src/lib.rs — Tauri application entry point.
mod commands;
mod crypto;
mod entry;
mod error;
mod events;
mod generator;
mod import_export;
mod storage;
mod vault;

use std::time::{Duration, Instant};
use tauri::{Manager, WindowEvent};

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Single instance only: a second launch focuses the existing window
        // instead of spawning another process.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        .manage(AppState::new())
        .setup(|app| {
            let handle = app.handle().clone();

            // Background thread: inactivity auto-lock and unfocus auto-lock.
            // Runs every 15 seconds; reads config each tick so changes take
            // effect without a restart.
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(15));
                    let state = handle.state::<AppState>();

                    // Read current thresholds from config (defaults: 300s / 120s).
                    let cfg = crate::storage::VaultPaths::resolve_default().read_config();
                    let idle_threshold = Duration::from_secs(
                        cfg.idle_lock_secs.filter(|&s| s > 0).unwrap_or(300),
                    );
                    // unfocus_lock_secs == 0 means disabled.
                    let unfocus_threshold = cfg.unfocus_lock_secs.map(|s| {
                        if s == 0 { None } else { Some(Duration::from_secs(s)) }
                    }).unwrap_or(Some(Duration::from_secs(120)));

                    // R9: check + clear in a single lock acquisition to
                    // eliminate TOCTOU between the two operations.
                    let had_session = {
                        let mut inner = commands::lock_inner(&state);

                        let idle = inner.last_active.elapsed() > idle_threshold;
                        let unfocus = unfocus_threshold
                            .and_then(|thresh| {
                                inner.unfocused_since.map(|t| t.elapsed() > thresh)
                            })
                            .unwrap_or(false);

                        if (idle || unfocus) && inner.session.is_some() {
                            // Best-effort audit log; persist failure is
                            // non-fatal for auto-lock.
                            if let Some(ref mut session) = inner.session {
                                let _ = session.log_event(
                                    entry::audit::AUTO_LOCKED,
                                    "自动锁定",
                                );
                            }
                            inner.session = None;
                            true
                        } else {
                            false
                        }
                    };

                    if had_session {
                        commands::clear_clipboard_guard(&state);
                        events::emit(&handle, events::VAULT_AUTO_LOCKED);
                    }
                }
            });

            // Background thread: scheduled backups (#6). Checks every 10
            // minutes whether the configured interval has elapsed; when due,
            // copies vault.enc to a timestamped sibling (retention: 7).
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(Duration::from_secs(600));
                    if !vault::backup_due() {
                        continue;
                    }
                    match vault::run_scheduled_backup() {
                        Ok(name) if !name.is_empty() => {
                            let state = handle.state::<AppState>();
                            let _ = commands::lock_inner(&state)
                                .session
                                .as_mut()
                                .map(|s| {
                                    let _ = s.log_event(
                                        entry::audit::BACKUP_CREATED,
                                        &format!("定时备份：{name}"),
                                    );
                                });
                        }
                        Ok(_) => {}
                        Err(e) => eprintln!("scheduled backup failed: {e}"),
                    }
                });
            }

            // System tray (#11): show/hide the window, lock the vault, quit.
            {
                use tauri::menu::{Menu, MenuItem};
                use tauri::tray::TrayIconBuilder;

                let app_handle = app.handle().clone();
                let show = MenuItem::with_id(&app_handle, "show", "显示主窗口", true, None::<&str>)?;
                let lock = MenuItem::with_id(&app_handle, "lock", "锁定密码库", true, None::<&str>)?;
                let quit = MenuItem::with_id(&app_handle, "quit", "退出 Vaulto", true, None::<&str>)?;
                let menu = Menu::with_items(&app_handle, &[&show, &lock, &quit])?;

                let tray_handle = app.handle().clone();
                TrayIconBuilder::with_id("main")
                    .icon(app.default_window_icon().unwrap().clone())
                    .tooltip("Vaulto")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    // Left-click on tray icon toggles window visibility.
                    .on_tray_icon_event(|tray, event| {
                        if let tauri::tray::TrayIconEvent::Click {
                            button: tauri::tray::MouseButton::Left,
                            button_state: tauri::tray::MouseButtonState::Up,
                            ..
                        } = event
                        {
                            if let Some(win) = tray.app_handle().get_webview_window("main") {
                                if win.is_visible().unwrap_or(false) {
                                    let _ = win.hide();
                                } else {
                                    let _ = win.show();
                                    let _ = win.set_focus();
                                }
                            }
                        }
                    })
                    .on_menu_event(move |tray_app, event| {
                        match event.id.as_ref() {
                            "show" => {
                                if let Some(win) = tray_app.get_webview_window("main") {
                                    let _ = win.show();
                                    let _ = win.set_focus();
                                }
                            }
                            "lock" => {
                                let state = tray_app.state::<AppState>();
                                {
                                    let mut inner = commands::lock_inner(&state);
                                    if let Some(ref mut session) = inner.session {
                                        let _ = session.log_event(
                                            entry::audit::LOCKED,
                                            "从托盘锁定",
                                        );
                                    }
                                    inner.session = None;
                                }
                                commands::clear_clipboard_guard(&state);
                                events::emit(&tray_handle, events::VAULT_LOCKED);
                            }
                            "quit" => {
                                tray_app.exit(0);
                            }
                            _ => {}
                        }
                    })
                    .build(&app_handle)?;
            }

            Ok(())
        })
        // Close button hides to tray instead of quitting.
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    // Prevent the default close; just hide to tray.
                    api.prevent_close();
                    let _ = window.hide();
                }
                WindowEvent::Focused(focused) => {
                    let state = window.state::<AppState>();
                    let mut inner = commands::lock_inner(&state);
                    if *focused {
                        inner.unfocused_since = None;
                    } else if inner.unfocused_since.is_none() {
                        inner.unfocused_since = Some(Instant::now());
                    }
                }
                _ => {}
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
            commands::entries::get_totp_secret,
            commands::entries::add_entry,
            commands::entries::update_entry,
            commands::entries::delete_entry,
            commands::entries::rename_tag,
            commands::entries::delete_tag,
            commands::clipboard::generate_password,
            commands::clipboard::copy_password,
            commands::clipboard::copy_username,
            commands::clipboard::copy_totp_secret,
            commands::io::list_audit_logs,
            commands::io::get_vault_location,
            commands::io::set_vault_location,
            commands::io::reset_vault_location,
            commands::io::default_export_path,
            commands::io::default_native_export_path,
            commands::io::export_vault,
            commands::io::import_vault,
            commands::io::export_vault_native,
            commands::io::import_vault_native,
            commands::io::get_backup_interval,
            commands::io::set_backup_interval,
            commands::io::run_backup_now,
            commands::io::get_auto_lock_options,
            commands::io::set_auto_lock_options,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
