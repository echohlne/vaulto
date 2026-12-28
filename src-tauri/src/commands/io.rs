// commands/io.rs — audit logs, vault location, and import/export commands.
use crate::entry::{audit, AuditEvent, EntryInput};
use crate::error::AppError;
use crate::import_export::ImportResult;
use tauri::State;

use super::{lock_inner, lock_session_with_event, with_session, with_session_ref, AppState};
use crate::commands::lifecycle::{check_auth_gate, persist_auth_state, register_failed_auth};

/// Maximum accepted import file size (10 MiB) for CSV imports.
const MAX_IMPORT_SIZE: u64 = 10 * 1024 * 1024;
/// Maximum accepted file size for native vault imports (64 MiB).
const MAX_NATIVE_IMPORT_SIZE: u64 = 64 * 1024 * 1024;

/// Allowed backup interval values in seconds (0 = disabled).
const ALLOWED_BACKUP_SECS: [u64; 4] = [86400, 259200, 604800, 2592000];

/// Allowed auto-lock values in seconds — mirrors the frontend selects.
/// idle: no "0 = default" sentinel; default (300) is represented explicitly.
/// unfocus: 0 = disabled.
const ALLOWED_IDLE_LOCK_SECS: [u64; 4] = [60, 300, 900, 1800];
const ALLOWED_UNFOCUS_LOCK_SECS: [u64; 5] = [0, 30, 60, 120, 300];

/// Shared helper: write `bytes` to `path`, respecting `overwrite`.
fn write_export_file(
    path: &std::path::Path,
    bytes: &[u8],
    overwrite: bool,
) -> Result<(), AppError> {
    if !overwrite && path.exists() {
        return Err(AppError::FileExists);
    }
    std::fs::write(path, bytes).map_err(|e| AppError::Io(format!("写入文件失败：{e}")))
}

/// Shared config read-mutate-write helper.
/// Uses try_read_config to abort if config exists but cannot be read/parsed —
/// prevents silently clobbering vault_dir with defaults (Y5).
fn with_config_mut(f: impl FnOnce(&mut crate::storage::VaultoConfig)) -> Result<(), AppError> {
    let paths = crate::storage::VaultPaths::resolve_default();
    let mut cfg = paths
        .try_read_config()
        .map_err(|_| AppError::Io("配置文件读取失败，操作已中止以防覆盖设置".into()))?;
    f(&mut cfg);
    paths.write_config(&cfg).map_err(AppError::Io)
}

#[tauri::command]
pub fn list_audit_logs(state: State<AppState>) -> Result<Vec<AuditEvent>, AppError> {
    with_session_ref(&state, |s| Ok(s.logs()))
}

#[tauri::command]
pub fn get_vault_location(_state: State<AppState>) -> (String, bool) {
    crate::vault::get_vault_dir_info()
}

#[tauri::command]
pub fn set_vault_location(
    new_dir: String,
    delete_old: bool,
    state: State<AppState>,
    app: tauri::AppHandle,
) -> Result<(), AppError> {
    // Require an authenticated (unlocked) session — the user must have proved
    // identity before redirecting where the vault lives (security gate).
    // After migration the session is force-locked so the in-memory paths are
    // discarded; the user will re-unlock against the new location (X2).
    {
        let inner = lock_inner(&state);
        if inner.session.is_none() {
            return Err(AppError::Invalid("请先解锁密码库再迁移目录".into()));
        }
    }
    crate::vault::set_vault_dir(&new_dir, delete_old).map_err(AppError::Io)?;
    lock_session_with_event(
        &state,
        &app,
        audit::LOCKED,
        "目录迁移后自动锁定",
        crate::events::VAULT_LOCKED,
    );
    Ok(())
}

#[tauri::command]
pub fn reset_vault_location(state: State<AppState>, app: tauri::AppHandle) -> Result<(), AppError> {
    // Same authenticated-then-lock pattern as set_vault_location.
    {
        let inner = lock_inner(&state);
        if inner.session.is_none() {
            return Err(AppError::Invalid("请先解锁密码库再恢复默认目录".into()));
        }
    }
    crate::vault::reset_vault_dir(false).map_err(AppError::Io)?;
    lock_session_with_event(
        &state,
        &app,
        audit::LOCKED,
        "目录恢复默认后自动锁定",
        crate::events::VAULT_LOCKED,
    );
    Ok(())
}

/// Build a desktop-relative timestamped export path.
fn timestamped_export_path(stem: &str, ext: &str) -> String {
    let base = dirs::desktop_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    base.join(format!("{stem}_{ts}.{ext}"))
        .to_string_lossy()
        .into_owned()
}

#[tauri::command]
pub fn default_export_path(format: String) -> Result<String, AppError> {
    // Unknown formats are rejected here exactly like export_vault/import_vault
    // (S4) — no silent fallback to bitwarden.
    let name = match format.as_str() {
        "bitwarden" => "bitwarden",
        "onepassword" => "1password",
        other => return Err(AppError::Invalid(format!("未知格式：{other}"))),
    };
    Ok(timestamped_export_path(&format!("vaulto_{name}"), "csv"))
}

#[tauri::command]
pub fn default_native_export_path() -> String {
    timestamped_export_path("vaulto-backup", "vaulto")
}

#[tauri::command(async)]
pub async fn export_vault(
    format: String,
    path: String,
    overwrite: bool,
    state: State<'_, AppState>,
) -> Result<u32, AppError> {
    let entries = with_session_ref(&state, |s| Ok(s.all_entries()))?;
    let content = match format.as_str() {
        "bitwarden" => crate::import_export::export_bitwarden(&entries),
        "onepassword" => crate::import_export::export_onepassword(&entries),
        other => return Err(AppError::Invalid(format!("未知格式：{other}"))),
    };
    let count = entries.len() as u32;
    let out_path = std::path::PathBuf::from(&path);
    let bytes = crate::import_export::with_bom(&content);
    write_export_file(&out_path, &bytes, overwrite)?;
    with_session(&state, |s| {
        s.log_event(
            audit::EXPORTED,
            &format!("导出 {count} 条条目（{format}）至 {path}"),
        )
    })?;
    Ok(count)
}

#[tauri::command(async)]
pub async fn import_vault(
    format: String,
    path: String,
    state: State<'_, AppState>,
) -> Result<ImportResult, AppError> {
    let meta =
        std::fs::metadata(&path).map_err(|e| AppError::Io(format!("读取文件信息失败：{e}")))?;
    if meta.len() > MAX_IMPORT_SIZE {
        return Err(AppError::Invalid(format!(
            "文件过大（{} 字节），最大支持 10 MiB",
            meta.len()
        )));
    }
    let content =
        std::fs::read_to_string(&path).map_err(|e| AppError::Io(format!("读取文件失败：{e}")))?;
    let rows = match format.as_str() {
        "bitwarden" => crate::import_export::parse_bitwarden(&content),
        "onepassword" => crate::import_export::parse_onepassword(&content),
        other => return Err(AppError::Invalid(format!("未知格式：{other}"))),
    };
    let mut imported = 0u32;
    let mut skipped = 0u32;
    let mut errors: Vec<String> = Vec::new();
    with_session(&state, |session| {
        let mut seen: std::collections::HashSet<(String, String)> = session
            .all_entries()
            .into_iter()
            .map(|e| (e.title, e.username))
            .collect();
        for row in rows {
            match row {
                Ok(r) => {
                    if let Some(w) = r.totp_warning {
                        errors.push(w);
                    }
                    let key = (r.title.clone(), r.username.clone());
                    if seen.contains(&key) {
                        errors.push(format!("跳过重复条目：{}", r.title));
                        skipped += 1;
                        continue;
                    }
                    match session.add_silent(EntryInput {
                        title: r.title,
                        kind: Default::default(),
                        username: r.username,
                        password: r.password,
                        url: r.url,
                        totp_secret: r.totp_secret,
                        clear_totp: false,
                        notes: r.notes,
                        tags: r.tags,
                    }) {
                        Ok(()) => {
                            seen.insert(key);
                            imported += 1;
                        }
                        Err(e) => {
                            errors.push(e.to_string());
                            skipped += 1;
                        }
                    }
                }
                Err(e) => {
                    errors.push(e);
                    skipped += 1;
                }
            }
        }
        session.log_event(
            audit::IMPORTED,
            &format!("从 {path} 导入 {imported} 条条目（{format}），跳过 {skipped} 条"),
        )
    })?;
    Ok(ImportResult {
        imported,
        skipped,
        errors,
    })
}

/// Export in Vaulto's native encrypted format: a plain copy of vault.enc.
#[tauri::command]
pub fn export_vault_native(
    path: String,
    overwrite: bool,
    state: State<AppState>,
) -> Result<(), AppError> {
    let src = crate::vault::vault_path();
    if !src.exists() {
        return Err(AppError::Invalid("密码库文件不存在".into()));
    }
    let blob = std::fs::read(&src).map_err(|e| AppError::Io(format!("读取密码库失败：{e}")))?;
    let dest = std::path::PathBuf::from(&path);
    write_export_file(&dest, &blob, overwrite)?;
    // Audit best-effort: only possible while a session is open (logs live in
    // the encrypted vault). A locked-vault export is not auditable by design.
    let _ = with_session(&state, |s| {
        s.log_event(audit::NATIVE_EXPORTED, &format!("导出加密备份至 {path}"))
    });
    Ok(())
}

/// Validate that `blob` looks like a Vaulto vault (known version byte,
/// minimum length). Accepts v0 (headerless salt+nonce+ct), v1 and v2.
fn validate_vault_blob(blob: &[u8]) -> bool {
    use crate::crypto::{NONCE_LEN, SALT_LEN};
    if blob.is_empty() {
        return false;
    }
    match blob[0] {
        0x02 => blob.len() >= crate::vault::V2_MIN_BLOB_LEN,
        0x01 | 0x00 => blob.len() >= 1 + SALT_LEN + NONCE_LEN + 16,
        // v0: headerless — first byte is a salt byte (any value); accept if
        // it's at least salt+nonce+tag long.
        _ => blob.len() >= SALT_LEN + NONCE_LEN + 16,
    }
}

/// Import a Vaulto native backup (.vaulto): atomically replace vault.enc and
/// restart to load the new vault. Requires the vault to be locked first.
#[tauri::command]
pub fn import_vault_native(path: String, state: State<AppState>) -> Result<(), AppError> {
    // Reject while unlocked — the running session holds the old DEK and would
    // silently diverge from the newly written file until restart.
    {
        let inner = lock_inner(&state);
        if inner.session.is_some() {
            return Err(AppError::Invalid(
                "请先锁定密码库再导入备份，重启后新文件将生效".into(),
            ));
        }
    }
    let meta =
        std::fs::metadata(&path).map_err(|e| AppError::Io(format!("读取文件信息失败：{e}")))?;
    if meta.len() > MAX_NATIVE_IMPORT_SIZE {
        return Err(AppError::Invalid(format!(
            "文件过大（{} 字节），最大支持 64 MiB",
            meta.len()
        )));
    }
    let blob = std::fs::read(&path).map_err(|e| AppError::Io(format!("读取备份文件失败：{e}")))?;
    if !validate_vault_blob(&blob) {
        return Err(AppError::Invalid("文件不是有效的 Vaulto 备份".into()));
    }
    // Use write_blob_atomic so the .bak chain is preserved.
    let paths = crate::storage::VaultPaths::resolve_default();
    paths.write_blob_atomic(&blob).map_err(AppError::Io)?;
    // The vault is locked here, so audit events (stored inside the encrypted
    // vault) cannot be appended yet. Record a pending marker; the unlock
    // command flushes it as a NATIVE_IMPORTED event once a session opens.
    // The marker is ALSO persisted to auth_state.json so it survives a restart
    // between import and the next unlock (Y8).
    {
        let mut inner = lock_inner(&state);
        inner.pending_native_import = true;
    }
    let mut auth = crate::storage::VaultPaths::read_auth_state();
    auth.pending_native_import = true;
    crate::storage::VaultPaths::write_auth_state(&auth);
    Ok(())
}

#[tauri::command]
pub fn get_backup_interval() -> u64 {
    let cfg = crate::storage::VaultPaths::resolve_default().read_config();
    cfg.backup_every_secs.filter(|&s| s > 0).unwrap_or(0)
}

fn set_backup_interval_inner(secs: u64) -> Result<(), AppError> {
    if secs != 0 && !ALLOWED_BACKUP_SECS.contains(&secs) {
        return Err(AppError::Invalid(
            "备份间隔无效，请选择：每天、每3天、每周或每30天".into(),
        ));
    }
    with_config_mut(|cfg| {
        cfg.backup_every_secs = if secs == 0 { None } else { Some(secs) };
    })
}

#[tauri::command]
pub fn set_backup_interval(secs: u64, state: State<AppState>) -> Result<(), AppError> {
    set_backup_interval_inner(secs)?;
    super::update_config_cache(&state);
    Ok(())
}

/// Auto-lock options returned to the frontend.
#[derive(serde::Serialize)]
pub struct AutoLockOptions {
    pub idle_lock_secs: u64,
    pub unfocus_lock_secs: u64,
}

#[tauri::command]
pub fn get_auto_lock_options() -> AutoLockOptions {
    let cfg = crate::storage::VaultPaths::resolve_default().read_config();
    AutoLockOptions {
        idle_lock_secs: cfg.idle_lock_secs.unwrap_or(300),
        unfocus_lock_secs: cfg.unfocus_lock_secs.unwrap_or(120),
    }
}

fn set_auto_lock_options_inner(
    idle_lock_secs: u64,
    unfocus_lock_secs: u64,
) -> Result<(), AppError> {
    if !ALLOWED_IDLE_LOCK_SECS.contains(&idle_lock_secs) {
        return Err(AppError::Invalid(
            "无操作锁定时间无效，请从提供的选项中选择".into(),
        ));
    }
    if !ALLOWED_UNFOCUS_LOCK_SECS.contains(&unfocus_lock_secs) {
        return Err(AppError::Invalid(
            "失焦锁定时间无效，请从提供的选项中选择".into(),
        ));
    }
    with_config_mut(|cfg| {
        cfg.idle_lock_secs = Some(idle_lock_secs);
        cfg.unfocus_lock_secs = Some(unfocus_lock_secs);
    })
}

#[tauri::command]
pub fn set_auto_lock_options(
    idle_lock_secs: u64,
    unfocus_lock_secs: u64,
    state: State<AppState>,
) -> Result<(), AppError> {
    set_auto_lock_options_inner(idle_lock_secs, unfocus_lock_secs)?;
    super::update_config_cache(&state);
    Ok(())
}

#[tauri::command]
pub fn run_backup_now(state: State<AppState>) -> Result<String, AppError> {
    let name = crate::vault::run_scheduled_backup().map_err(AppError::Io)?;
    if !name.is_empty() {
        let _ = with_session(&state, |s| {
            s.log_event(audit::BACKUP_CREATED, &format!("手动备份：{name}"))
        });
    }
    Ok(name)
}

/// Returns true if a `.bak` auto-snapshot exists alongside the current vault (X14).
#[tauri::command]
pub fn bak_exists() -> bool {
    crate::storage::VaultPaths::resolve_default()
        .bak_path()
        .exists()
}

/// Replace vault.enc with vault.enc.bak after verifying the master password
/// against the .bak file itself. Requires locked state (no live session).
/// Password verification uses the shared auth throttle (same backoff as unlock).
/// The .bak file is NOT overwritten — it stays as the recovery source.
/// The audit event is deferred and flushed on the next successful unlock (X14).
#[tauri::command(async)]
pub async fn restore_from_bak(
    master_password: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    // --- Auth gate (rate limiting / lockout) ---
    {
        let mut inner = lock_inner(&state);
        if inner.session.is_some() {
            return Err(AppError::Invalid("请先锁定密码库再从备份恢复".into()));
        }
        check_auth_gate(&mut inner)?;
    }

    let paths = crate::storage::VaultPaths::resolve_default();
    if !paths.bak_path().exists() {
        return Err(AppError::Invalid("备份文件不存在".into()));
    }

    // --- Verify password against .bak (Argon2: run off the mutex) ---
    let verify_result = crate::vault::verify_bak_password(&master_password);

    match verify_result {
        Ok(()) => {
            // Password correct — reset throttle, do the restore.
            {
                let mut inner = lock_inner(&state);
                inner.failed_unlocks = 0;
                inner.unlock_locked_until = None;
                persist_auth_state(&inner);
            }
            let bak = paths.bak_path();
            let blob =
                std::fs::read(&bak).map_err(|e| AppError::Io(format!("读取备份文件失败：{e}")))?;
            if !validate_vault_blob(&blob) {
                return Err(AppError::Invalid("备份文件不是有效的 Vaulto 密码库".into()));
            }
            // Use write_blob_atomic_keep_bak so the .bak snapshot is never
            // overwritten by the (possibly corrupt) current vault.enc.
            paths
                .write_blob_atomic_keep_bak(&blob)
                .map_err(AppError::Io)?;
            lock_inner(&state).pending_bak_restored = true;
            Ok(())
        }
        Err(crate::vault::VaultError::WrongPassword) => {
            let mut inner = lock_inner(&state);
            Err(register_failed_auth(
                &mut inner,
                "主密码错误次数过多，已临时锁定",
                "主密码不正确".into(),
            ))
        }
        Err(e) => Err(AppError::from(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_interval_zero_is_allowed() {
        // 0 means "off" — should not be rejected
        assert!(set_backup_interval_inner(0).is_ok());
    }

    #[test]
    fn backup_interval_allowed_values_accepted() {
        for &v in &ALLOWED_BACKUP_SECS {
            // We can't test the full persist without a real config file,
            // but we can verify the validation gate passes for each value
            // by ensuring it doesn't return Invalid.
            // The actual write may fail (no config dir in test), but the
            // validation portion (which is what we care about) is exercised.
            if let Err(AppError::Invalid(_)) = set_backup_interval_inner(v) {
                panic!("valid interval {v} was rejected");
            }
        }
    }

    #[test]
    fn backup_interval_arbitrary_value_rejected() {
        assert!(matches!(
            set_backup_interval_inner(12345),
            Err(AppError::Invalid(_))
        ));
    }

    #[test]
    fn idle_lock_zero_is_rejected() {
        // S6: 0 no longer means "default"; it must be rejected.
        assert!(matches!(
            set_auto_lock_options_inner(0, 120),
            Err(AppError::Invalid(_))
        ));
    }

    #[test]
    fn idle_lock_300_is_accepted() {
        // 300 is the explicit "default" value now — must be in the whitelist.
        if let Err(AppError::Invalid(_)) = set_auto_lock_options_inner(300, 120) {
            panic!("idle=300 was rejected — must be in ALLOWED_IDLE_LOCK_SECS");
        }
    }

    #[test]
    fn validate_vault_blob_rejects_empty() {
        assert!(!validate_vault_blob(&[]));
    }

    #[test]
    fn validate_vault_blob_rejects_too_short() {
        // A v2 header requires V2_MIN_BLOB_LEN bytes; a 10-byte blob must fail.
        assert!(!validate_vault_blob(&[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }
}
