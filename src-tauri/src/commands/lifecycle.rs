// commands/lifecycle.rs — vault lifecycle commands.
use crate::entry::audit;
use crate::error::AppError;
use crate::vault::VaultError;
use tauri::State;

use super::{lock_inner, remaining_cooldown, touch, unlock_backoff, AppState, MAX_FAILED_UNLOCKS, AUTH_RATE_LIMIT};
use crate::events;

/// Humanize a cooldown in seconds for error copy ("5 分钟" / "90 秒").
fn fmt_wait(secs: u64) -> String {
    if secs >= 60 {
        format!("{} 分钟", secs.div_ceil(60))
    } else {
        format!("{secs} 秒")
    }
}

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
pub fn create_vault(master_password: String, _state: State<AppState>) -> Result<(), AppError> {
    crate::vault::create(&master_password).map_err(AppError::Other)
}

#[tauri::command(async)]
pub async fn unlock(
    master_password: String,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<(), AppError> {
    {
        let mut inner = lock_inner(&state);
        if let Some(wait) = remaining_cooldown(&inner) {
            return Err(AppError::Throttled(format!(
                "失败次数过多，已临时锁定，请约 {} 后再试",
                fmt_wait(wait)
            )));
        }
        // Rate gate: spacing between consecutive auth attempts (anti-brute-force).
        if let Some(t) = inner.last_auth_attempt {
            if t.elapsed() < AUTH_RATE_LIMIT {
                return Err(AppError::Throttled("操作过于频繁，请稍候再试".into()));
            }
        }
        inner.last_auth_attempt = Some(std::time::Instant::now());
    }
    let mp = master_password.clone();
    let session_result = tauri::async_runtime::spawn_blocking(move || {
        crate::vault::load_typed(&mp)
    })
    .await
    .map_err(|e| AppError::Other(format!("内部错误：{e}")))?;

    match session_result {
        Ok(mut session) => {
            session
                .log_event(audit::UNLOCKED, "解锁密码库")
                .map_err(|e| AppError::Other(format!("解锁成功但持久化失败：{e}")))?;
            let mut inner = lock_inner(&state);
            inner.failed_unlocks = 0;
            inner.unlock_locked_until = None;
            inner.last_active = std::time::Instant::now();
            inner.session = Some(session);
            events::emit(&app, events::VAULT_UNLOCKED);
            Ok(())
        }
        Err(VaultError::WrongPassword) => {
            let mut inner = lock_inner(&state);
            inner.failed_unlocks += 1;
            if let Some(wait) = unlock_backoff(inner.failed_unlocks) {
                inner.unlock_locked_until =
                    Some(std::time::Instant::now() + wait);
                return Err(AppError::Throttled(format!(
                    "主密码连续错误，为防止暴力破解已临时锁定，请约 {} 后再试",
                    fmt_wait(wait.as_secs())
                )));
            }
            let remaining = MAX_FAILED_UNLOCKS.saturating_sub(inner.failed_unlocks);
            Err(AppError::WrongPassword(format!(
                "主密码不正确（还可尝试 {remaining} 次，连续错误将临时锁定）"
            )))
        }
        Err(e) => Err(AppError::from(e)),
    }
}

#[tauri::command]
pub fn unlock_cooldown(state: State<AppState>) -> u64 {
    remaining_cooldown(&lock_inner(&state)).unwrap_or(0)
}

#[tauri::command]
pub fn lock(state: State<AppState>, app: tauri::AppHandle) -> Result<(), AppError> {
    {
        let mut inner = lock_inner(&state);
        if let Some(ref mut session) = inner.session {
            let _ = session.log_event(audit::LOCKED, "手动锁定");
        }
        inner.session = None;
    }
    super::clear_clipboard_guard(&state);
    events::emit(&app, events::VAULT_LOCKED);
    Ok(())
}

#[tauri::command(async)]
pub async fn change_master_password(
    old_password: String,
    new_password: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    {
        let mut inner = lock_inner(&state);
        if inner.session.is_none() {
            return Err(AppError::Locked);
        }
        // N4: check throttle at entry — same gate as unlock.
        if let Some(wait) = remaining_cooldown(&inner) {
            return Err(AppError::Throttled(format!(
                "失败次数过多，已临时锁定，请约 {} 后再试",
                fmt_wait(wait)
            )));
        }
        if let Some(t) = inner.last_auth_attempt {
            if t.elapsed() < AUTH_RATE_LIMIT {
                return Err(AppError::Throttled("操作过于频繁，请稍候再试".into()));
            }
        }
        inner.last_auth_attempt = Some(std::time::Instant::now());
    }
    touch(&state);
    if new_password.chars().count() < 8 {
        return Err(AppError::Invalid("新密码至少 8 位".into()));
    }
    let old = old_password.clone();
    let new = new_password.clone();
    let header_result = tauri::async_runtime::spawn_blocking(move || {
        crate::vault::change_password_typed(&old, &new)
    })
    .await
    .map_err(|e| AppError::Other(format!("内部错误：{e}")))?;

    match header_result {
        Ok(new_header) => {
            let mut inner = lock_inner(&state);
            if let Some(ref mut session) = inner.session {
                session.set_header(new_header);
                session
                    .log_event(audit::MASTER_PASSWORD_CHANGED, "修改主密码")
                    .map_err(|e| AppError::Other(format!("密码已更改但持久化失败：{e}")))?;
            }
            Ok(())
        }
        Err(VaultError::WrongPassword) => {
            let mut inner = lock_inner(&state);
            inner.failed_unlocks += 1;
            if let Some(wait) = unlock_backoff(inner.failed_unlocks) {
                inner.unlock_locked_until =
                    Some(std::time::Instant::now() + wait);
                return Err(AppError::Throttled(format!(
                    "当前密码连续错误，已临时锁定，请约 {} 后再试",
                    fmt_wait(wait.as_secs())
                )));
            }
            Err(AppError::WrongPassword("当前主密码不正确，请核对后重试".into()))
        }
        Err(e) => Err(AppError::from(e)),
    }
}
