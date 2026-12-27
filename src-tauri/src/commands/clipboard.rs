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

/// Rate gate for clipboard copy commands (feedback: 接口频率限制).
/// Pass `secret` = true for password/TOTP copies (guarded path).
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

#[tauri::command]
pub fn generate_password(opts: GenerateOptions) -> Result<String, AppError> {
    crate::generator::generate(&opts).map_err(AppError::Invalid)
}

#[tauri::command]
pub fn copy_username(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    check_copy_rate(&state)?;
    let (username, title) = with_session_ref(&state, |s| {
        Ok((s.username_of(&entry_id)?, s.title_of(&entry_id)?))
    })?;
    set_clipboard(username)?;
    with_session(&state, |s| {
        s.log_event_deferred(audit::USERNAME_COPIED, &format!("复制用户名：{title}"));
        Ok(())
    })
}

#[tauri::command]
pub fn copy_password(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    check_copy_rate(&state)?;
    let (mut password, title) = with_session_ref(&state, |s| {
        Ok((s.password_of(&entry_id)?, s.title_of(&entry_id)?))
    })?;

    set_clipboard(password.clone())?;

    let clip_check = password.clone();
    lock_inner(&state).clip_secret = Some(password.clone());
    password.zeroize();

    // Spawn 30-second cleanup immediately after writing to clipboard so the
    // secret is always cleared even when audit flush later fails (N2).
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

    // Audit flush is best-effort; a persist failure here must not prevent
    // clipboard cleanup (N2).
    if let Err(e) = with_session(&state, |s| {
        s.log_event_deferred(audit::PASSWORD_COPIED, &format!("复制密码：{title}"));
        s.flush_audit()
    }) {
        eprintln!("copy_password: audit flush failed (non-fatal): {e}");
    }

    Ok(())
}

/// Copy the TOTP secret for an entry through the same 30-second guarded
/// clipboard path as copy_password (R7).
#[tauri::command]
pub fn copy_totp_secret(entry_id: String, state: State<AppState>) -> Result<(), AppError> {
    check_copy_rate(&state)?;
    let (mut secret, title) = with_session_ref(&state, |s| {
        Ok((s.totp_secret_of(&entry_id)?, s.title_of(&entry_id)?))
    })?;
    if secret.is_empty() {
        return Err(AppError::Invalid("该条目没有 TOTP 密钥".into()));
    }

    set_clipboard(secret.clone())?;

    let clip_check = secret.clone();
    lock_inner(&state).clip_secret = Some(secret.clone());
    secret.zeroize();

    // Spawn cleanup thread immediately — before audit flush so the secret is
    // always cleared even when persist fails (N2).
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

    // Audit flush is best-effort; failure here must not leave the secret
    // unguarded (N2).
    if let Err(e) = with_session(&state, |s| {
        s.log_event_deferred(audit::TOTP_COPIED, &format!("复制 TOTP 密钥：{title}"));
        s.flush_audit()
    }) {
        eprintln!("copy_totp_secret: audit flush failed (non-fatal): {e}");
    }

    Ok(())
}
