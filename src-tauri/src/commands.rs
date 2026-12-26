use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::State;
use zeroize::Zeroize;

use crate::entry::{EntryInput, EntryMeta};
use crate::generator::GenerateOptions;
use crate::import_export::ImportResult;
use crate::vault::{AuditEvent, VaultSession};

pub struct AppState {
    pub session: Mutex<Option<VaultSession>>,
    /// Last time any vault command ran; drives the 5-minute auto-lock.
    pub last_active: Mutex<Instant>,
    /// Unlock throttling: consecutive failed attempts and the enforced cooldown.
    pub failed_unlocks: Mutex<u32>,
    pub unlock_locked_until: Mutex<Option<Instant>>,
    /// Set when the main window loses focus; drives the unfocus auto-lock.
    pub unfocused_since: Mutex<Option<Instant>>,
    /// The password most recently placed on the clipboard, so lock can clear
    /// the clipboard only if the user hasn't copied something else since.
    pub clip_secret: Mutex<Option<String>>,
}

const MAX_FAILED_UNLOCKS: u32 = 5;
/// Base cooldown after MAX_FAILED_UNLOCKS failures; doubles per extra failure.
const BACKOFF_BASE: Duration = Duration::from_secs(5);
const BACKOFF_CAP: Duration = Duration::from_secs(300);

/// Cooldown to enforce after the n-th consecutive failed unlock.
/// None below the threshold; Some(wait) at and above it, doubling per extra
/// failure and capped at BACKOFF_CAP. Pure so it can be unit-tested.
fn unlock_backoff(failed: u32) -> Option<Duration> {
    if failed < MAX_FAILED_UNLOCKS {
        return None;
    }
    let extra = (failed - MAX_FAILED_UNLOCKS).min(16);
    let base = BACKOFF_BASE.as_secs().saturating_mul(1u64 << extra);
    Some(Duration::from_secs(base).min(BACKOFF_CAP))
}

/// Reset the inactivity timer. Call at the start of every authenticated command.
fn touch(state: &State<AppState>) {
    *state.last_active.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
}

#[tauri::command]
pub fn vault_status(state: State<AppState>) -> String {
    let path = crate::vault::vault_path();
    if !path.exists() {
        return "Uninitialized".into();
    }
    let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if lock.is_some() {
        "Unlocked".into()
    } else {
        "Locked".into()
    }
}

#[tauri::command]
pub fn create_vault(master_password: String, _state: State<AppState>) -> Result<(), String> {
    crate::vault::create(&master_password)
}

#[tauri::command]
pub fn unlock(master_password: String, state: State<AppState>) -> Result<(), String> {
    // Cooldown check first — wrong-password attempts are also throttled.
    if let Some(wait) = remaining_cooldown(&state) {
        return Err(format!("尝试次数过多，请 {wait} 秒后再试"));
    }

    match crate::vault::load(&master_password) {
        Ok(mut session) => {
            *state.failed_unlocks.lock().unwrap_or_else(|e| e.into_inner()) = 0;
            *state.unlock_locked_until.lock().unwrap_or_else(|e| e.into_inner()) = None;
            session.log_event("unlocked", "解锁密码库");
            let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
            *lock = Some(session);
            touch(&state);
            Ok(())
        }
        Err(e) => {
            // Distinguish auth failures from IO/corruption — only auth failures count.
            let is_auth_failure = !e.contains("os error")
                && !e.contains("corrupted")
                && !e.contains("too short")
                && !e.contains("parse error")
                && !e.contains("No such file");
            if !is_auth_failure {
                return Err(format!("无法读取密码库文件：{e}"));
            }
            let mut fails = state.failed_unlocks.lock().unwrap_or_else(|e| e.into_inner());
            *fails += 1;
            if let Some(wait) = unlock_backoff(*fails) {
                *state.unlock_locked_until.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(Instant::now() + wait);
                return Err(format!(
                    "主密码错误，且失败次数过多，请 {} 秒后再试",
                    wait.as_secs()
                ));
            }
            let remaining = MAX_FAILED_UNLOCKS - *fails;
            Err(format!("主密码错误（剩余尝试次数：{remaining}）"))
        }
    }
}

/// Seconds remaining in the unlock cooldown (0 = none). The frontend polls
/// this once per second on the locked screen to render a countdown.
#[tauri::command]
pub fn unlock_cooldown(state: State<AppState>) -> u64 {
    remaining_cooldown(&state).unwrap_or(0)
}

fn remaining_cooldown(state: &State<AppState>) -> Option<u64> {
    let until = state.unlock_locked_until.lock().unwrap_or_else(|e| e.into_inner());
    let t = (*until)?;
    let now = Instant::now();
    if now < t {
        Some((t - now).as_secs() + 1)
    } else {
        None
    }
}

#[tauri::command]
pub fn lock(state: State<AppState>) -> Result<(), String> {
    {
        let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(session) = lock.as_mut() {
            session.log_event("locked", "手动锁定");
        }
        *lock = None; // Drop triggers zeroize on the key.
    }
    clear_clipboard_guard(&state);
    // Manual lock does not clear the failure counter: an attacker who fails
    // 4 times cannot reset the throttle by calling lock().
    Ok(())
}

/// On lock, wipe the clipboard only if it still holds the password we copied.
/// If the user has copied anything else in the meantime, leave it alone.
/// Called from both the manual `lock` command and the background auto-lock.
pub fn clear_clipboard_guard(state: &AppState) {
    let secret = state.clip_secret.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(mut secret) = secret else { return };
    std::thread::spawn(move || {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(current) = cb.get_text() {
                if current == secret {
                    let _ = cb.set_text("");
                }
            }
        }
        secret.zeroize();
    });
}

/// Put text on the system clipboard via arboard (WebView clipboard API is
/// unreliable inside Tauri on Windows). Non-secret utility shared by commands.
fn set_clipboard(text: String) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn copy_username(entry_id: String, state: State<AppState>) -> Result<(), String> {
    touch(&state);
    let (username, title) = {
        let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        let session = lock.as_ref().ok_or("vault is locked")?;
        let username = session.username_of(&entry_id)?;
        let title = session.title_of(&entry_id)?;
        (username, title)
    };
    set_clipboard(username)?;
    {
        let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(session) = lock.as_mut() {
            session.log_event("username_copied", &format!("复制用户名：{title}"));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn list_entries(state: State<AppState>) -> Result<Vec<EntryMeta>, String> {
    touch(&state);
    let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_ref().ok_or("vault is locked")?;
    Ok(session.metas())
}

/// Return the encrypted audit log (decrypted in-session, never persisted plaintext).
#[tauri::command]
pub fn list_audit_logs(state: State<AppState>) -> Result<Vec<AuditEvent>, String> {
    touch(&state);
    let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_ref().ok_or("vault is locked")?;
    Ok(session.logs())
}

#[tauri::command]
pub fn get_password(entry_id: String, state: State<AppState>) -> Result<String, String> {
    touch(&state);
    let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_ref().ok_or("vault is locked")?;
    session.password_of(&entry_id)
}

#[tauri::command]
pub fn add_entry(entry: EntryInput, state: State<AppState>) -> Result<EntryMeta, String> {
    touch(&state);
    let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.add(entry)
}

#[tauri::command]
pub fn update_entry(
    entry_id: String,
    entry: EntryInput,
    state: State<AppState>,
) -> Result<(), String> {
    touch(&state);
    let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.update(&entry_id, entry)
}

#[tauri::command]
pub fn change_master_password(
    old_password: String,
    new_password: String,
    state: State<AppState>,
) -> Result<(), String> {
    touch(&state);
    if new_password.len() < 8 {
        return Err("新密码至少 8 位".into());
    }
    // Rewrite vault file under new credentials.
    crate::vault::change_password(&old_password, &new_password)?;
    // Replace the active session so subsequent persists use the new key,
    // not the old one still held in memory.
    let mut new_session = crate::vault::load(&new_password)
        .map_err(|e| format!("密码已更改但重新加载失败：{e}"))?;
    new_session.log_event("master_password_changed", "修改主密码");
    let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    *lock = Some(new_session);
    Ok(())
}

/// Returns (current_vault_dir: String, is_custom: bool).
#[tauri::command]
pub fn get_vault_location(state: State<AppState>) -> (String, bool) {
    // Can be called at any time — does not require unlock.
    let _ = state;
    crate::vault::get_vault_dir_info()
}

/// Move the vault to a new directory. Vault must be locked first.
#[tauri::command]
pub fn set_vault_location(
    new_dir: String,
    delete_old: bool,
    state: State<AppState>,
) -> Result<(), String> {
    // Require the vault to be locked so we're not moving a file that's in use.
    let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if lock.is_some() {
        return Err("请先锁定密码库，再更改存储目录".into());
    }
    drop(lock);
    crate::vault::set_vault_dir(&new_dir, delete_old)
}

/// Reset vault location to the default directory. Vault must be locked.
#[tauri::command]
pub fn reset_vault_location(
    delete_custom: bool,
    state: State<AppState>,
) -> Result<(), String> {
    let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if lock.is_some() {
        return Err("请先锁定密码库，再更改存储目录".into());
    }
    drop(lock);
    crate::vault::reset_vault_dir(delete_custom)
}

/// Rename a tag across all entries.
#[tauri::command]
pub fn rename_tag(old: String, new: String, state: State<AppState>) -> Result<(), String> {
    touch(&state);
    let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.rename_tag(&old, &new)
}

/// Delete a tag from all entries.
#[tauri::command]
pub fn delete_tag(tag: String, state: State<AppState>) -> Result<(), String> {
    touch(&state);
    let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.delete_tag(&tag)
}

#[tauri::command]
pub fn delete_entry(entry_id: String, state: State<AppState>) -> Result<(), String> {
    touch(&state);
    let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let session = lock.as_mut().ok_or("vault is locked")?;
    session.delete(&entry_id)
}

/// Suggest a default export path (Desktop if available, else home dir).
#[tauri::command]
pub fn default_export_path(format: String) -> String {
    let name = if format == "onepassword" { "1password" } else { "bitwarden" };
    let base = dirs::desktop_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    base.join(format!("vaulto_{name}_{ts}.csv")).to_string_lossy().into_owned()
}

/// Export all entries (including passwords) as a plaintext CSV.
#[tauri::command]
pub fn export_vault(format: String, path: String, state: State<AppState>) -> Result<u32, String> {
    touch(&state);
    let entries = {
        let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        let session = lock.as_ref().ok_or("vault is locked")?;
        session.all_entries()
    };
    let content = match format.as_str() {
        "bitwarden" => crate::import_export::export_bitwarden(&entries),
        "onepassword" => crate::import_export::export_onepassword(&entries),
        other => return Err(format!("未知格式：{other}")),
    };
    let count = entries.len() as u32;
    std::fs::write(&path, content.as_bytes()).map_err(|e| format!("写入文件失败：{e}"))?;
    {
        let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = lock.as_mut() {
            s.log_event("exported", &format!("导出 {count} 条条目（{format}）至 {path}"));
        }
    }
    Ok(count)
}

/// Import entries from a CSV file. Existing data is never deleted.
#[tauri::command]
pub fn import_vault(format: String, path: String, state: State<AppState>) -> Result<ImportResult, String> {
    touch(&state);
    let content = std::fs::read_to_string(&path).map_err(|e| format!("读取文件失败：{e}"))?;
    let rows = match format.as_str() {
        "bitwarden" => crate::import_export::parse_bitwarden(&content),
        "onepassword" => crate::import_export::parse_onepassword(&content),
        other => return Err(format!("未知格式：{other}")),
    };
    let mut imported = 0u32;
    let mut skipped = 0u32;
    let mut errors: Vec<String> = Vec::new();
    {
        let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        let session = lock.as_mut().ok_or("vault is locked")?;
        for row in rows {
            match row {
                Ok(r) => {
                    session.add_silent(EntryInput {
                        title: r.title,
                        username: r.username,
                        password: r.password,
                        url: r.url,
                        notes: r.notes,
                        tags: r.tags,
                    });
                    imported += 1;
                }
                Err(e) => {
                    errors.push(e);
                    skipped += 1;
                }
            }
        }
        // Single log + persist for the whole batch.
        session.log_event("imported", &format!("从 {path} 导入 {imported} 条条目（{format}），跳过 {skipped} 条"));
    }
    Ok(ImportResult { imported, skipped, errors })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_none_below_threshold() {
        for i in 0..MAX_FAILED_UNLOCKS {
            assert!(unlock_backoff(i).is_none(), "expected None for fails={i}");
        }
    }

    #[test]
    fn backoff_starts_at_base() {
        assert_eq!(unlock_backoff(MAX_FAILED_UNLOCKS), Some(BACKOFF_BASE));
    }

    #[test]
    fn backoff_doubles() {
        let w1 = unlock_backoff(MAX_FAILED_UNLOCKS).unwrap();
        let w2 = unlock_backoff(MAX_FAILED_UNLOCKS + 1).unwrap();
        assert_eq!(w2, w1 * 2);
    }

    #[test]
    fn backoff_capped() {
        // Large failure count must never exceed BACKOFF_CAP.
        assert_eq!(unlock_backoff(MAX_FAILED_UNLOCKS + 100), Some(BACKOFF_CAP));
    }

    #[test]
    fn backoff_exact_cap() {
        // extra = 16 is the clamp boundary: 5s << 16 exceeds the cap, so the
        // result must clamp to exactly BACKOFF_CAP.
        assert_eq!(unlock_backoff(MAX_FAILED_UNLOCKS + 16), Some(BACKOFF_CAP));
    }

    #[test]
    fn backoff_one_before_cap() {
        // extra = 15 still below the clamp boundary; doubling stays within cap.
        let w = unlock_backoff(MAX_FAILED_UNLOCKS + 15).unwrap();
        assert!(w <= BACKOFF_CAP, "wait {w:?} exceeds cap {BACKOFF_CAP:?}");
    }
}

#[tauri::command]
pub fn generate_password(opts: GenerateOptions) -> Result<String, String> {
    crate::generator::generate(&opts)
}

#[tauri::command]
pub fn copy_password(entry_id: String, state: State<AppState>) -> Result<(), String> {
    touch(&state);
    let (password, title) = {
        let lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        let session = lock.as_ref().ok_or("vault is locked")?;
        let password = session.password_of(&entry_id)?;
        let title = session.title_of(&entry_id)?;
        (password, title)
    };

    set_clipboard(password.clone())?;

    // Snapshot for the guarded 30-second clear (borrowed before the move below).
    let clip_check = password.clone();

    // Remember what we placed so lock can conditionally clear it.
    *state.clip_secret.lock().unwrap_or_else(|e| e.into_inner()) = Some(password);

    {
        let mut lock = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(session) = lock.as_mut() {
            session.log_event("password_copied", &format!("复制密码：{title}"));
        }
    }

    // Clear clipboard after 30 seconds only if it still holds what we placed.
    std::thread::spawn(move || {
        use zeroize::Zeroize;
        let mut clip_check = clip_check;
        std::thread::sleep(std::time::Duration::from_secs(30));
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(current) = cb.get_text() {
                if current == clip_check {
                    let _ = cb.set_text("");
                }
            }
        }
        clip_check.zeroize();
    });

    Ok(())
}
