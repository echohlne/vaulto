// commands/lifecycle.rs — vault lifecycle commands.
use crate::entry::audit;
use tauri::State;

use super::{
    lock_inner, remaining_cooldown, touch, unlock_backoff, with_session, AppState,
    MAX_FAILED_UNLOCKS,
};
use crate::events;

#[tauri::command]
pub fn vault_status(state: State<AppState>) -> String {
    let path = crate::vault::vault_path();
    if !path.exists() {
        return "Uninitialized".into();
    }
    let inner = lock_inner(&state);
    if inner.session.is_some() {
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
pub fn unlock(
    master_password: String,
    state: State<AppState>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    {
        let inner = lock_inner(&state);
        if let Some(wait) = remaining_cooldown(&inner) {
            return Err(format!("尝试次数过多，请 {wait} 秒后再试"));
        }
    }
    match crate::vault::load(&master_password) {
        Ok(mut session) => {
            session.log_event(audit::UNLOCKED, "解锁密码库");
            let mut inner = lock_inner(&state);
            inner.failed_unlocks = 0;
            inner.unlock_locked_until = None;
            inner.last_active = std::time::Instant::now();
            inner.session = Some(session);
            events::emit(&app, events::VAULT_UNLOCKED);
            Ok(())
        }
        Err(e) => {
            let is_auth_failure = !e.contains("os error")
                && !e.contains("corrupted")
                && !e.contains("too short")
                && !e.contains("parse error")
                && !e.contains("No such file");
            if !is_auth_failure {
                return Err(format!("无法读取密码库文件：{e}"));
            }
            let mut inner = lock_inner(&state);
            inner.failed_unlocks += 1;
            if let Some(wait) = unlock_backoff(inner.failed_unlocks) {
                inner.unlock_locked_until = Some(std::time::Instant::now() + wait);
                return Err(format!(
                    "主密码错误，且失败次数过多，请 {} 秒后再试",
                    wait.as_secs()
                ));
            }
            let remaining = MAX_FAILED_UNLOCKS - inner.failed_unlocks;
            Err(format!("主密码错误（剩余尝试次数：{remaining}）"))
        }
    }
}

#[tauri::command]
pub fn unlock_cooldown(state: State<AppState>) -> u64 {
    remaining_cooldown(&lock_inner(&state)).unwrap_or(0)
}

#[tauri::command]
pub fn lock(state: State<AppState>, app: tauri::AppHandle) -> Result<(), String> {
    {
        let mut inner = lock_inner(&state);
        if let Some(ref mut session) = inner.session {
            session.log_event(audit::LOCKED, "手动锁定");
        }
        inner.session = None;
    }
    super::clear_clipboard_guard(&state);
    events::emit(&app, events::VAULT_LOCKED);
    Ok(())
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
    crate::vault::change_password(&old_password, &new_password)?;
    // With envelope encryption, change_password rewrites only the header;
    // the active session's DEK is still valid, but we reload for correctness.
    let mut new_session =
        crate::vault::load(&new_password).map_err(|e| format!("密码已更改但重新加载失败：{e}"))?;
    new_session.log_event(audit::MASTER_PASSWORD_CHANGED, "修改主密码");
    lock_inner(&state).session = Some(new_session);
    Ok(())
}
