// commands/io.rs — audit logs, vault location, and import/export commands.
use crate::entry::EntryInput;
use crate::entry::{audit, AuditEvent};
use crate::import_export::ImportResult;
use tauri::State;

use super::{lock_inner, with_session, with_session_ref, AppState};

/// Maximum accepted import file size (10 MiB).
const MAX_IMPORT_SIZE: u64 = 10 * 1024 * 1024;

#[tauri::command]
pub fn list_audit_logs(state: State<AppState>) -> Result<Vec<AuditEvent>, String> {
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
) -> Result<(), String> {
    let inner = lock_inner(&state);
    if inner.session.is_some() {
        return Err("请先锁定密码库，再更改存储目录".into());
    }
    drop(inner);
    crate::vault::set_vault_dir(&new_dir, delete_old)
}

#[tauri::command]
pub fn reset_vault_location(delete_custom: bool, state: State<AppState>) -> Result<(), String> {
    let inner = lock_inner(&state);
    if inner.session.is_some() {
        return Err("请先锁定密码库，再更改存储目录".into());
    }
    drop(inner);
    crate::vault::reset_vault_dir(delete_custom)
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
) -> Result<u32, String> {
    let entries = with_session_ref(&state, |s| Ok(s.all_entries()))?;
    let content = match format.as_str() {
        "bitwarden" => crate::import_export::export_bitwarden(&entries),
        "onepassword" => crate::import_export::export_onepassword(&entries),
        other => return Err(format!("未知格式：{other}")),
    };
    let count = entries.len() as u32;
    // R-export: refuse to silently overwrite an existing file unless the
    // frontend explicitly confirmed (overwrite=true).
    let out_path = std::path::PathBuf::from(&path);
    if !overwrite && out_path.exists() {
        return Err("__FILE_EXISTS__".into());
    }
    // BOM keeps Excel from garbling non-ASCII CSV content.
    let bytes = crate::import_export::with_bom(&content);
    std::fs::write(&out_path, bytes).map_err(|e| format!("写入文件失败：{e}"))?;
    // Log after the file is on disk; persist failure surfaces to the user.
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
) -> Result<ImportResult, String> {
    // Size guard before reading anything into memory.
    let meta = std::fs::metadata(&path).map_err(|e| format!("读取文件信息失败：{e}"))?;
    if meta.len() > MAX_IMPORT_SIZE {
        return Err(format!(
            "文件过大（{} 字节），最大支持 10 MiB",
            meta.len()
        ));
    }
    let content = std::fs::read_to_string(&path).map_err(|e| format!("读取文件失败：{e}"))?;
    let rows = match format.as_str() {
        "bitwarden" => crate::import_export::parse_bitwarden(&content),
        "onepassword" => crate::import_export::parse_onepassword(&content),
        other => return Err(format!("未知格式：{other}")),
    };
    let mut imported = 0u32;
    let mut skipped = 0u32;
    let mut errors: Vec<String> = Vec::new();
    with_session(&state, |session| {
        // Duplicate detection: skip rows whose (title, username) already
        // exists in the vault or earlier in this same import batch.
        let mut seen: std::collections::HashSet<(String, String)> = session
            .all_entries()
            .into_iter()
            .map(|e| (e.title, e.username))
            .collect();
        for row in rows {
            match row {
                Ok(r) => {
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
                        notes: r.notes,
                        tags: r.tags,
                    }) {
                        Ok(()) => {
                            seen.insert(key);
                            imported += 1;
                        }
                        Err(e) => {
                            errors.push(e);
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
