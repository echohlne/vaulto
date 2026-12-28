// commands/lifecycle.rs — vault lifecycle commands.
use crate::entry::audit;
use crate::error::AppError;
use crate::vault::VaultError;
use tauri::{Manager, State};

use super::{
    lock_inner, remaining_cooldown, touch, unlock_backoff, AppState, AppStateInner,
    AUTH_RATE_LIMIT, MAX_FAILED_UNLOCKS,
};
use crate::events;

/// Humanize a cooldown in seconds for error copy ("5 分钟" / "90 秒").
fn fmt_wait(secs: u64) -> String {
    if secs >= 60 {
        format!("{} 分钟", secs.div_ceil(60))
    } else {
        format!("{secs} 秒")
    }
}

/// Auth throttle gate — shared by unlock and change_master_password.
/// Checks cooldown + rate limit, then records the attempt timestamp.
fn check_auth_gate(inner: &mut AppStateInner) -> Result<(), AppError> {
    if let Some(wait) = remaining_cooldown(inner) {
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
    Ok(())
}

/// Persist auth throttle state to disk so lockout survives restart (X4).
fn persist_auth_state(inner: &AppStateInner) {
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let locked_until_secs = inner.unlock_locked_until.map(|t| {
        let remaining = t
            .checked_duration_since(std::time::Instant::now())
            .unwrap_or_default();
        now_secs.saturating_add(remaining.as_secs())
    });
    crate::storage::VaultPaths::write_auth_state(&crate::storage::AuthState {
        failed_unlocks: inner.failed_unlocks,
        locked_until_secs,
        pending_native_import: inner.pending_native_import,
        pending_bak_restored: inner.pending_bak_restored,
    });
}

/// Handle a WrongPassword result: increment failure counter, apply backoff if
/// needed. The two message parameters let unlock and change_password give
/// context-specific copy while sharing the same counter logic.
fn register_failed_auth(
    inner: &mut AppStateInner,
    throttle_msg: &str,
    wrong_pw_msg: String,
) -> AppError {
    inner.failed_unlocks += 1;
    if let Some(wait) = unlock_backoff(inner.failed_unlocks) {
        inner.unlock_locked_until = Some(std::time::Instant::now() + wait);
        persist_auth_state(inner);
        return AppError::Throttled(format!(
            "{throttle_msg}，请约 {} 后再试",
            fmt_wait(wait.as_secs())
        ));
    }
    persist_auth_state(inner);
    let remaining = MAX_FAILED_UNLOCKS.saturating_sub(inner.failed_unlocks);
    if remaining == 0 {
        AppError::WrongPassword(wrong_pw_msg)
    } else {
        AppError::WrongPassword(format!(
            "{wrong_pw_msg}（还可尝试 {remaining} 次，连续错误将临时锁定）"
        ))
    }
}

/// Validate master password strength — length >= 12, >= 2 character classes.
/// Mirrors the frontend `checkPasswordStrength` logic so both gates are consistent.
/// Called by both create_vault and change_master_password.
fn validate_master_password(pw: &str) -> Result<(), AppError> {
    if pw.chars().count() < 12 {
        return Err(AppError::Invalid("主密码至少 12 位".into()));
    }
    let has_upper = pw.chars().any(|c| c.is_ascii_uppercase());
    let has_lower = pw.chars().any(|c| c.is_ascii_lowercase());
    let has_digit = pw.chars().any(|c| c.is_ascii_digit());
    let has_symbol = pw
        .chars()
        .any(|c| !c.is_ascii_alphanumeric() && c.is_ascii());
    let variety = [has_upper, has_lower, has_digit, has_symbol]
        .iter()
        .filter(|&&b| b)
        .count();
    if variety < 2 {
        return Err(AppError::Invalid(
            "主密码需包含大小写字母、数字、符号中至少 2 种".into(),
        ));
    }
    Ok(())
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
    validate_master_password(&master_password)?;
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
        check_auth_gate(&mut inner)?;
    }
    let mp = master_password.clone();
    let session_result =
        tauri::async_runtime::spawn_blocking(move || crate::vault::load_typed(&mp))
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
            if inner.pending_native_import {
                inner.pending_native_import = false;
                if let Some(ref mut s) = inner.session {
                    let _ = s.log_event(audit::NATIVE_IMPORTED, "导入加密备份（已替换密码库文件）");
                }
            }
            if inner.pending_bak_restored {
                inner.pending_bak_restored = false;
                if let Some(ref mut s) = inner.session {
                    let _ = s.log_event(audit::BAK_RESTORED, "从 .bak 备份恢复");
                }
            }
            // Persist cleared auth state (failed_unlocks=0, no lockout, no pending import).
            persist_auth_state(&inner);
            drop(inner);
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_content_protected(true);
            }
            events::emit(&app, events::VAULT_UNLOCKED);
            Ok(())
        }
        Err(VaultError::WrongPassword) => {
            let mut inner = lock_inner(&state);
            Err(register_failed_auth(
                &mut inner,
                "主密码连续错误，为防止暴力破解已临时锁定",
                "主密码不正确".into(),
            ))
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
    super::lock_session(&state, &app, "手动锁定");
    Ok(())
}

#[tauri::command(async)]
pub async fn change_master_password(
    old_password: String,
    new_password: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    // Validate new password BEFORE consuming the rate-limit window.
    validate_master_password(&new_password)?;
    {
        let mut inner = lock_inner(&state);
        if inner.session.is_none() {
            return Err(AppError::Locked);
        }
        check_auth_gate(&mut inner)?;
    }
    touch(&state);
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
            Err(register_failed_auth(
                &mut inner,
                "当前密码连续错误，已临时锁定",
                "当前主密码不正确，请核对后重试".into(),
            ))
        }
        Err(e) => Err(AppError::from(e)),
    }
}
