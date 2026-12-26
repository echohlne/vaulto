// commands/entries.rs — entry and tag commands.
use crate::entry::{EntryInput, EntryMeta};
use crate::error::AppError;
use tauri::State;

use super::{with_session, with_session_ref, AppState};

#[tauri::command]
pub fn list_entries(state: State<AppState>) -> Result<Vec<EntryMeta>, AppError> {
    with_session_ref(&state, |s| Ok(s.metas()))
}

#[tauri::command]
pub fn get_password(entry_id: String, state: State<AppState>) -> Result<String, AppError> {
    with_session_ref(&state, |s| s.password_of(&entry_id))
}

/// Return only the TOTP secret for one entry — keeps secret out of the list
/// data path (R6).
#[tauri::command]
pub fn get_totp_secret(entry_id: String, state: State<AppState>) -> Result<String, AppError> {
    with_session_ref(&state, |s| s.totp_secret_of(&entry_id))
}

#[tauri::command]
pub fn add_entry(entry: EntryInput, state: State<AppState>) -> Result<EntryMeta, AppError> {
    with_session(&state, |s| s.add(entry))
}

#[tauri::command]
pub fn update_entry(
    entry_id: String,
    entry: EntryInput,
    state: State<AppState>,
) -> Result<(), AppError> {
    with_session(&state, |s| s.update(&entry_id, entry))
}

#[tauri::command]
pub fn delete_entry(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    with_session(&state, |s| s.delete(&entry_id))
}

#[tauri::command]
pub fn rename_tag(old: String, new: String, state: State<AppState>) -> Result<(), AppError> {
    with_session(&state, |s| s.rename_tag(&old, &new))
}

#[tauri::command]
pub fn delete_tag(tag: String, state: State<AppState>) -> Result<(), AppError> {
    with_session(&state, |s| s.delete_tag(&tag))
}
