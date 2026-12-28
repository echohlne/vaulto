// commands/mod.rs — single-lock AppState and shared helpers.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::State;

use crate::error::AppError;
use crate::vault::{VaultError, VaultSession};

pub mod clipboard;
pub mod entries;
pub mod io;
pub mod lifecycle;

// Re-export all commands so lib.rs can use commands::xxx paths unchanged.
// (The invoke_handler references the canonical module paths, so these
// re-exports exist for API convenience; allow the unused-import lint.)
#[allow(unused_imports)]
pub use clipboard::{copy_password, copy_totp_secret, copy_username, generate_password};
#[allow(unused_imports)]
pub use entries::{
    add_entry, delete_entry, delete_tag, get_password, get_totp_secret, list_entries, rename_tag,
    update_entry,
};
#[allow(unused_imports)]
pub use io::{
    default_export_path, export_vault, export_vault_native, import_vault, import_vault_native,
    list_audit_logs, reset_vault_location, set_vault_location,
    get_backup_interval, set_backup_interval, run_backup_now,
    get_auto_lock_options, set_auto_lock_options,
};
#[allow(unused_imports)]
pub use lifecycle::{
    change_master_password, create_vault, lock, unlock, unlock_cooldown, vault_status,
};

// ---------------------------------------------------------------------------
// Single-lock AppState
// ---------------------------------------------------------------------------

pub struct AppStateInner {
    pub session: Option<VaultSession>,
    pub last_active: Instant,
    pub failed_unlocks: u32,
    pub unlock_locked_until: Option<Instant>,
    pub unfocused_since: Option<Instant>,
    pub clip_secret: Option<String>,
    /// Rate gate: last unlock / change-password attempt time.
    pub last_auth_attempt: Option<Instant>,
    /// Rate gate: last clipboard copy command time.
    pub last_copy_at: Option<Instant>,
}

pub struct AppState {
    pub inner: Mutex<AppStateInner>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(AppStateInner {
                session: None,
                last_active: Instant::now(),
                failed_unlocks: 0,
                unlock_locked_until: None,
                unfocused_since: None,
                clip_secret: None,
                last_auth_attempt: None,
                last_copy_at: None,
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Acquire the inner lock with poison recovery.
pub fn lock_inner(state: &AppState) -> std::sync::MutexGuard<'_, AppStateInner> {
    state.inner.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reset the inactivity timer. Called at the start of every authenticated command.
pub fn touch(state: &State<AppState>) {
    lock_inner(state).last_active = Instant::now();
}

/// Run `f` with mutable access to the VaultSession, touching the activity
/// timer beforehand and returning Err(AppError::Locked) if the vault is locked.
pub fn with_session<T>(
    state: &State<AppState>,
    f: impl FnOnce(&mut VaultSession) -> Result<T, VaultError>,
) -> Result<T, AppError> {
    let mut inner = lock_inner(state);
    inner.last_active = Instant::now();
    let session = inner.session.as_mut().ok_or(AppError::Locked)?;
    f(session).map_err(AppError::from)
}

/// Run `f` with read-only access to the VaultSession.
pub fn with_session_ref<T>(
    state: &State<AppState>,
    f: impl FnOnce(&VaultSession) -> Result<T, VaultError>,
) -> Result<T, AppError> {
    let mut inner = lock_inner(state);
    inner.last_active = Instant::now();
    let session = inner.session.as_ref().ok_or(AppError::Locked)?;
    f(session).map_err(AppError::from)
}

// ---------------------------------------------------------------------------
// Unlock throttle
// ---------------------------------------------------------------------------

pub const MAX_FAILED_UNLOCKS: u32 = 3;
/// First cooldown after MAX_FAILED_UNLOCKS failures: 5 minutes (user request).
pub const BACKOFF_BASE: Duration = Duration::from_secs(300);
pub const BACKOFF_CAP: Duration = Duration::from_secs(3600);

/// Minimum spacing between unlock / change-password attempts (rate gate).
pub const AUTH_RATE_LIMIT: Duration = Duration::from_secs(1);
/// Minimum spacing between clipboard-copy commands.
pub const COPY_RATE_LIMIT: Duration = Duration::from_millis(300);

/// Cooldown to enforce after the n-th consecutive failed unlock.
pub fn unlock_backoff(failed: u32) -> Option<Duration> {
    if failed < MAX_FAILED_UNLOCKS {
        return None;
    }
    let extra = (failed - MAX_FAILED_UNLOCKS).min(16);
    let base = BACKOFF_BASE.as_secs().saturating_mul(1u64 << extra);
    Some(Duration::from_secs(base).min(BACKOFF_CAP))
}

pub fn remaining_cooldown(inner: &AppStateInner) -> Option<u64> {
    let t = inner.unlock_locked_until?;
    let now = Instant::now();
    if now < t {
        Some((t - now).as_secs() + 1)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Clipboard guard (called from lib.rs auto-lock thread)
// ---------------------------------------------------------------------------

pub fn clear_clipboard_guard(state: &AppState) {
    use zeroize::Zeroize;
    let secret = lock_inner(state).clip_secret.take();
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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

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
        assert_eq!(unlock_backoff(MAX_FAILED_UNLOCKS + 100), Some(BACKOFF_CAP));
    }

    #[test]
    fn backoff_exact_cap() {
        assert_eq!(unlock_backoff(MAX_FAILED_UNLOCKS + 16), Some(BACKOFF_CAP));
    }

    #[test]
    fn backoff_one_before_cap() {
        let w = unlock_backoff(MAX_FAILED_UNLOCKS + 15).unwrap();
        assert!(w <= BACKOFF_CAP, "wait {w:?} exceeds cap {BACKOFF_CAP:?}");
    }
}
