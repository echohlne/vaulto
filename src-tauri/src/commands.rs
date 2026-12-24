use std::sync::Mutex;
use tauri::State;

use crate::entry::{EntryInput, EntryMeta};
use crate::generator::GenerateOptions;
use crate::vault::VaultSession;

pub struct AppState {
    pub session: Mutex<Option<VaultSession>>,
}

#[tauri::command]
pub fn vault_status(state: State<AppState>) -> String {
    let path = crate::vault::vault_path();
    if !path.exists() {
        return "Uninitialized".into();
    }
    let lock = state.session.lock().unwrap();
    if lock.is_some() {
        "Unlocked".into()
    } else {
        "Locked".into()
    }
}

#[tauri::command]
pub fn create_vault(master_password: String, state: State<AppState>) -> Result<(), String> {
    crate::vault::create(&master_password)
}

#[tauri::command]
pub fn unlock(master_password: String, state: State<AppState>) -> Result<(), String> {
    let session = crate::vault::load(&master_password)?;
    let mut lock = state.session.lock().unwrap();
    *lock = Some(session);
    Ok(())
}

#[tauri::command]
pub fn lock(state: State<AppState>) -> Result<(), String> {
    let mut lock = state.session.lock().unwrap();
    *lock = None; // Drop triggers zeroize on the key.
    Ok(())
}

#[tauri::command]
pub fn list_entries(state: State<AppState>) -> Result<Vec<EntryMeta>, String> {
    let lock = state.session.lock().unwrap();
    let session = lock.as_ref().ok_or("vault is locked")?;
    Ok(session.metas())
}

#[tauri::command]
pub fn get_password(entry_id: String, state: State<AppState>) -> Result<String, String> {
    let lock = state.session.lock().unwrap();
    let session = lock.as_ref().ok_or("vault is locked")?;
    session.password_of(&entry_id)
}

#[tauri::command]
pub fn add_entry(entry: EntryInput, state: State<AppState>) -> Result<EntryMeta, String> {
    let mut lock = state.session.lock().unwrap();
    let session = lock.as_mut().ok_or("vault is locked")?;
    Ok(session.add(entry))
}

#[tauri::command]
pub fn update_entry(
    entry_id: String,
    entry: EntryInput,
    state: State<AppState>,
) -> Result<(), String> {
    let mut lock = state.session.lock().unwrap();
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.update(&entry_id, entry)
}

#[tauri::command]
pub fn delete_entry(entry_id: String, state: State<AppState>) -> Result<(), String> {
    let mut lock = state.session.lock().unwrap();
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.delete(&entry_id)
}

#[tauri::command]
pub fn generate_password(opts: GenerateOptions) -> Result<String, String> {
    crate::generator::generate(&opts)
}

#[tauri::command]
pub fn copy_password(entry_id: String, state: State<AppState>) -> Result<(), String> {
    let lock = state.session.lock().unwrap();
    let session = lock.as_ref().ok_or("vault is locked")?;
    let password = session.password_of(&entry_id)?;
    drop(lock); // release Mutex before spawning thread

    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard
        .set_text(password)
        .map_err(|e| e.to_string())?;

    // Clear clipboard after 30 seconds in a background thread.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text("");
        }
    });

    Ok(())
}
