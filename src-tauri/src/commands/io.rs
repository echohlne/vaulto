// commands/io.rs — audit logs, vault location, and import/export commands.
use crate::entry::{audit, AuditEvent, EntryInput};
use crate::error::AppError;
use crate::import_export::ImportResult;
use tauri::State;

use super::{with_session, with_session_ref, AppState};

/// Maximum accepted import file size (10 MiB).
const MAX_IMPORT_SIZE: u64 = 10 * 1024 * 1024;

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
    _state: State<AppState>,
) -> Result<(), AppError> {
    // Directory migration is allowed in both locked and unlocked state.
    // The running session's path is frozen until the next launch; the new
    // path takes effect on restart. No lock required.
    crate::vault::set_vault_dir(&new_dir, delete_old).map_err(AppError::Io)
}

#[tauri::command]
pub fn reset_vault_location(_state: State<AppState>) -> Result<(), AppError> {
    crate::vault::reset_vault_dir(false).map_err(AppError::Io)
}

#[tauri::command]
pub fn default_export_path(format: String) -> String {
    let name = if format == "onepassword" {
        "1password"
    } else {
        "bitwarden"
    };
    let base = dirs::desktop_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    base.join(format!("vaulto_{name}_{ts}.csv"))
        .to_string_lossy()
        .into_owned()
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
    if !overwrite && out_path.exists() {
        return Err(AppError::FileExists);
    }
    let bytes = crate::import_export::with_bom(&content);
    std::fs::write(&out_path, bytes).map_err(|e| AppError::Io(format!("写入文件失败：{e}")))?;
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
    let meta = std::fs::metadata(&path)
        .map_err(|e| AppError::Io(format!("读取文件信息失败：{e}")))?;
    if meta.len() > MAX_IMPORT_SIZE {
        return Err(AppError::Invalid(format!(
            "文件过大（{} 字节），最大支持 10 MiB",
            meta.len()
        )));
    }
    let content = std::fs::read_to_string(&path)
        .map_err(|e| AppError::Io(format!("读取文件失败：{e}")))?;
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
                    // Surface TOTP warnings without counting as a skip (N10).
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
/// The exported file is itself encrypted (same keys) and can be imported
/// back with the original master password — no plaintext ever leaves.
#[tauri::command]
pub fn export_vault_native(path: String, overwrite: bool) -> Result<(), AppError> {
    let src = crate::vault::vault_path();
    if !src.exists() {
        return Err(AppError::Invalid("密码库文件不存在".into()));
    }
    let dest = std::path::PathBuf::from(&path);
    if !overwrite && dest.exists() {
        return Err(AppError::FileExists);
    }
    std::fs::copy(&src, &dest)
        .map(|_| ())
        .map_err(|e| AppError::Io(format!("导出失败：{e}")))
}

/// Import a Vaulto native backup (.vaulto): copy over vault.enc and reload
/// on the next launch.  The current session is preserved; the new file takes
/// effect after restart.
#[tauri::command]
pub fn import_vault_native(path: String) -> Result<(), AppError> {
    let meta = std::fs::metadata(&path)
        .map_err(|e| AppError::Io(format!("读取文件信息失败：{e}")))?;
    if meta.len() > 64 * 1024 * 1024 {
        return Err(AppError::Invalid("文件过大，最大支持 64 MiB".into()));
    }
    let dest = crate::vault::vault_path();
    // Atomic overwrite: write to tmp then rename.
    let tmp = dest.with_extension("enc.import.tmp");
    std::fs::copy(&path, &tmp)
        .map_err(|e| AppError::Io(format!("复制文件失败：{e}")))?;
    std::fs::rename(&tmp, &dest)
        .map_err(|e| AppError::Io(format!("替换密码库失败：{e}")))?;
    Ok(())
}

#[tauri::command]
pub fn get_backup_interval() -> u64 {
    crate::vault::get_backup_interval().unwrap_or(0)
}

#[tauri::command]
pub fn set_backup_interval(secs: u64) -> Result<(), AppError> {
    let v = if secs == 0 { None } else { Some(secs) };
    crate::vault::set_backup_interval(v).map_err(AppError::Io)
}

/// Auto-lock options returned to the frontend.
#[derive(serde::Serialize)]
pub struct AutoLockOptions {
    /// Idle auto-lock delay in seconds (0 = disabled / use default).
    pub idle_lock_secs: u64,
    /// Unfocus auto-lock delay in seconds (0 = disabled).
    pub unfocus_lock_secs: u64,
}

/// Return the current auto-lock config (None fields fall back to defaults).
#[tauri::command]
pub fn get_auto_lock_options() -> AutoLockOptions {
    let cfg = crate::storage::VaultPaths::resolve_default().read_config();
    AutoLockOptions {
        idle_lock_secs: cfg.idle_lock_secs.unwrap_or(300),
        unfocus_lock_secs: cfg.unfocus_lock_secs.unwrap_or(120),
    }
}

/// Persist auto-lock delays. 0 means "disabled" for unfocus; for idle, 0
/// is treated as "restore default" (300 s) since permanent idle-lock disable
/// is not a useful setting.
#[tauri::command]
pub fn set_auto_lock_options(idle_lock_secs: u64, unfocus_lock_secs: u64) -> Result<(), AppError> {
    let paths = crate::storage::VaultPaths::resolve_default();
    let mut cfg = paths.read_config();
    cfg.idle_lock_secs = if idle_lock_secs == 0 {
        None
    } else {
        Some(idle_lock_secs)
    };
    cfg.unfocus_lock_secs = Some(unfocus_lock_secs);
    paths.write_config(&cfg).map_err(AppError::Io)
}

#[tauri::command]
pub fn run_backup_now(state: State<AppState>) -> Result<String, AppError> {
    let name = crate::vault::run_scheduled_backup().map_err(AppError::Io)?;
    if !name.is_empty() {
        // Best-effort audit log — ignore persist errors for backup events.
        let _ = with_session(&state, |s| {
            s.log_event(crate::entry::audit::BACKUP_CREATED, &format!("手动备份：{name}"))
        });
    }
    Ok(name)
}
