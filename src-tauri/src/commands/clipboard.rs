// commands/clipboard.rs — clipboard and password-generator commands.
use crate::entry::audit;
use crate::error::AppError;
use crate::generator::GenerateOptions;
use tauri::State;
use zeroize::Zeroize;

use super::{lock_inner, with_session, with_session_ref, AppState, COPY_RATE_LIMIT};

fn set_clipboard(text: String) -> Result<(), AppError> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| AppError::Other(e.to_string()))?;
    clipboard
        .set_text(text)
        .map_err(|e| AppError::Other(e.to_string()))
}

/// Rate gate for clipboard copy commands.
fn check_copy_rate(state: &State<AppState>) -> Result<(), AppError> {
    let mut inner = lock_inner(state);
    if let Some(t) = inner.last_copy_at {
        if t.elapsed() < COPY_RATE_LIMIT {
            return Err(AppError::Throttled("操作过于频繁，请稍候再试".into()));
        }
    }
    inner.last_copy_at = Some(std::time::Instant::now());
    Ok(())
}

/// Write a secret to the clipboard through the guarded path:
/// record the guard value, zeroize the caller's copy, and spawn the
/// 30-second conditional cleanup thread.
fn set_guarded_clipboard(mut secret: String, state: &State<AppState>) -> Result<(), AppError> {
    set_clipboard(secret.clone())?;

    let clip_check = secret.clone();
    lock_inner(state).clip_secret = Some(secret.clone());
    secret.zeroize();

    std::thread::spawn({
        let mut clip_check = clip_check;
        move || {
            std::thread::sleep(std::time::Duration::from_secs(30));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(current) = cb.get_text() {
                    if current == clip_check {
                        let _ = cb.set_text("");
                    }
                }
            }
            clip_check.zeroize();
        }
    });

    Ok(())
}

/// Best-effort audit flush — log the event and persist; on failure only
/// print to stderr so clipboard cleanup is never blocked (N2).
fn log_copy_event(state: &State<AppState>, event: &'static str, detail: String) {
    if let Err(e) = with_session(state, |s| {
        s.log_event_deferred(event, &detail);
        s.flush_audit()
    }) {
        eprintln!("copy audit flush failed (non-fatal): {e}");
    }
}

#[tauri::command]
pub fn generate_password(opts: GenerateOptions) -> Result<String, AppError> {
    crate::generator::generate(&opts).map_err(AppError::Invalid)
}

/// Copy username through the same guarded clipboard path as password/TOTP
/// so usernames are treated as sensitive data consistently.
#[tauri::command]
pub fn copy_username(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    check_copy_rate(&state)?;
    let (username, title) = with_session_ref(&state, |s| {
        Ok((s.username_of(&entry_id)?, s.title_of(&entry_id)?))
    })?;
    set_guarded_clipboard(username, &state)?;
    log_copy_event(
        &state,
        audit::USERNAME_COPIED,
        format!("复制用户名：{title}"),
    );
    Ok(())
}

#[tauri::command]
pub fn copy_password(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    check_copy_rate(&state)?;
    let (password, title) = with_session_ref(&state, |s| {
        Ok((s.password_of(&entry_id)?, s.title_of(&entry_id)?))
    })?;
    set_guarded_clipboard(password, &state)?;
    log_copy_event(&state, audit::PASSWORD_COPIED, format!("复制密码：{title}"));
    Ok(())
}

/// Copy the TOTP secret through the same 30-second guarded clipboard path (R7).
#[tauri::command]
pub fn copy_totp_secret(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    check_copy_rate(&state)?;
    let (secret, title) = with_session_ref(&state, |s| {
        Ok((s.totp_secret_of(&entry_id)?, s.title_of(&entry_id)?))
    })?;
    if secret.is_empty() {
        return Err(AppError::Invalid("该条目没有 TOTP 密钥".into()));
    }
    set_guarded_clipboard(secret, &state)?;
    log_copy_event(
        &state,
        audit::TOTP_COPIED,
        format!("复制 TOTP 密钥：{title}"),
    );
    Ok(())
}
