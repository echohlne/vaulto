// commands/io.rs — audit logs, vault location, and import/export commands.
use crate::entry::EntryInput;
use crate::entry::{audit, AuditEvent};
use crate::import_export::ImportResult;
use tauri::State;

use super::{lock_inner, touch, with_session, with_session_ref, AppState};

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

#[tauri::command]
pub fn export_vault(format: String, path: String, state: State<AppState>) -> Result<u32, String> {
    let entries = with_session_ref(&state, |s| Ok(s.all_entries()))?;
    let content = match format.as_str() {
        "bitwarden" => crate::import_export::export_bitwarden(&entries),
        "onepassword" => crate::import_export::export_onepassword(&entries),
        other => return Err(format!("未知格式：{other}")),
    };
    let count = entries.len() as u32;
    std::fs::write(&path, content.as_bytes()).map_err(|e| format!("写入文件失败：{e}"))?;
    with_session(&state, |s| {
        s.log_event(
            audit::EXPORTED,
            &format!("导出 {count} 条条目（{format}）至 {path}"),
        );
        Ok(())
    })?;
    Ok(count)
}

#[tauri::command]
pub fn import_vault(
    format: String,
    path: String,
    state: State<AppState>,
) -> Result<ImportResult, String> {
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
        for row in rows {
            match row {
                Ok(r) => {
                    session.add_silent(EntryInput {
                        title: r.title,
                        kind: Default::default(),
                        username: r.username,
                        password: r.password,
                        url: r.url,
                        totp_secret: r.totp_secret,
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
        session.log_event(
            audit::IMPORTED,
            &format!("从 {path} 导入 {imported} 条条目（{format}），跳过 {skipped} 条"),
        );
        Ok(())
    })?;
    Ok(ImportResult {
        imported,
        skipped,
        errors,
    })
}
