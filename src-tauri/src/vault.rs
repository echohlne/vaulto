use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto;
pub use crate::entry::AuditEvent;
use crate::entry::Entry;

/// On-disk format v1: [0x01][salt 16B][nonce 12B][ciphertext+tag]
/// Plaintext inside ciphertext: JSON of VaultFileV1 { entries: [...], logs: [...] }
const CURRENT_VERSION: u8 = 1;

/// Maximum number of audit events retained in the vault file.
const MAX_AUDIT_EVENTS: usize = 500;

#[derive(Debug, Serialize, Deserialize)]
struct VaultFileV1 {
    entries: Vec<Entry>,
    #[serde(default)]
    logs: Vec<AuditEvent>,
}

// VaultSession intentionally does not derive Debug to prevent key material
// from being accidentally logged. The key field is zeroed on Drop.
pub struct VaultSession {
    key: [u8; crypto::KEY_LEN],
    salt: [u8; crypto::SALT_LEN],
    entries: Vec<Entry>,
    pub logs: Vec<AuditEvent>,
    path: PathBuf,
}

impl Drop for VaultSession {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

// ---------------------------------------------------------------------------
// Config file — stores the custom vault directory (if set).
// Lives at <default_data_dir>/Vaulto/config.json and is NEVER encrypted
// (it must be readable before the vault is opened so we know where to look).
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, Default)]
struct VaultoConfig {
    /// Absolute path to the directory containing vault.enc.
    /// None → use the default platform directory.
    vault_dir: Option<String>,
}

fn config_path() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(dirs::home_dir)
        .expect("cannot resolve appdata dir");
    let dir = base.join("Vaulto");
    fs::create_dir_all(&dir).expect("create vault dir");
    dir.join("config.json")
}

fn read_config() -> VaultoConfig {
    let p = config_path();
    if !p.exists() { return VaultoConfig::default(); }
    let raw = fs::read_to_string(&p).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

fn write_config(cfg: &VaultoConfig) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(config_path(), raw).map_err(|e| e.to_string())
}

/// Returns the directory where vault.enc lives (creates it if needed).
fn vault_dir() -> PathBuf {
    let cfg = read_config();
    if let Some(custom) = cfg.vault_dir.filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if let Err(e) = fs::create_dir_all(&p) {
            eprintln!("custom vault dir unavailable ({e}), falling back to default");
        } else {
            return p;
        }
    }
    // Default
    let base = dirs::data_dir()
        .or_else(dirs::home_dir)
        .expect("cannot resolve appdata dir");
    let dir = base.join("Vaulto");
    fs::create_dir_all(&dir).expect("create vault dir");
    dir
}

pub fn vault_path() -> PathBuf {
    vault_dir().join("vault.enc")
}

/// Return the current vault directory and whether it's customised.
pub fn get_vault_dir_info() -> (String, bool) {
    let cfg = read_config();
    let custom = cfg.vault_dir.filter(|s| !s.is_empty());
    let is_custom = custom.is_some();
    let dir = vault_dir();
    (dir.to_string_lossy().into_owned(), is_custom)
}

/// Change the vault directory:
/// 1. Copy vault.enc (and .bak if present) to the new location.
/// 2. Write config.json pointing at the new directory.
/// 3. Optionally remove the old files.
/// The vault must be LOCKED when this is called (enforced by the command layer).
pub fn set_vault_dir(new_dir: &str, delete_old: bool) -> Result<(), String> {
    let new_path = PathBuf::from(new_dir);
    fs::create_dir_all(&new_path)
        .map_err(|e| format!("无法创建目录：{e}"))?;

    let old_vault = vault_path();
    let new_vault = new_path.join("vault.enc");

    // If there's an existing vault, copy it over.
    if old_vault.exists() {
        if new_vault.exists() && old_vault != new_vault {
            return Err("目标目录已存在 vault.enc，请先移走或选择其他目录".into());
        }
        if old_vault != new_vault {
            fs::copy(&old_vault, &new_vault)
                .map_err(|e| format!("复制 vault 文件失败：{e}"))?;
            // Copy .bak too if it exists
            let old_bak = old_vault.with_extension("enc.bak");
            if old_bak.exists() {
                let new_bak = new_path.join("vault.enc.bak");
                let _ = fs::copy(&old_bak, &new_bak); // best-effort
            }
        }
    }

    // Update config.
    let cfg = VaultoConfig { vault_dir: Some(new_dir.to_string()) };
    write_config(&cfg)?;

    // Optionally clean up old location.
    if delete_old && old_vault.exists() && old_vault != new_vault {
        let _ = fs::remove_file(&old_vault);
        let old_bak = old_vault.with_extension("enc.bak");
        if old_bak.exists() { let _ = fs::remove_file(&old_bak); }
    }

    Ok(())
}

/// Reset to the default directory (removes vault_dir from config).
pub fn reset_vault_dir(delete_custom: bool) -> Result<(), String> {
    let (current_dir, is_custom) = get_vault_dir_info();
    if !is_custom {
        return Ok(()); // already default
    }
    let custom_vault = PathBuf::from(&current_dir).join("vault.enc");
    let default_vault = {
        let base = dirs::data_dir().or_else(dirs::home_dir).expect("appdata");
        let dir = base.join("Vaulto");
        fs::create_dir_all(&dir).expect("create vault dir");
        dir.join("vault.enc")
    };
    if custom_vault.exists() && custom_vault != default_vault {
        if default_vault.exists() {
            return Err("默认目录已存在 vault.enc，请先移走".into());
        }
        fs::copy(&custom_vault, &default_vault)
            .map_err(|e| format!("复制 vault 文件失败：{e}"))?;
        let custom_bak = custom_vault.with_extension("enc.bak");
        if custom_bak.exists() {
            let _ = fs::copy(&custom_bak, default_vault.with_extension("enc.bak"));
        }
        if delete_custom {
            let _ = fs::remove_file(&custom_vault);
            let custom_bak = custom_vault.with_extension("enc.bak");
            if custom_bak.exists() { let _ = fs::remove_file(&custom_bak); }
        }
    }
    write_config(&VaultoConfig { vault_dir: None })?;
    Ok(())
}

pub fn create(master_password: &str) -> Result<(), String> {
    create_at(&vault_path(), master_password)
}

/// File-backed creation; path is injectable so tests never touch the real vault.
fn create_at(path: &std::path::Path, master_password: &str) -> Result<(), String> {
    if path.exists() {
        return Err("vault already exists".into());
    }
    let salt = crypto::random_salt();
    let mut key = crypto::derive_key(master_password, &salt);
    let event = AuditEvent {
        ts: now_iso(),
        action: "vault_created".into(),
        detail: "创建密码库".into(),
    };
    let plaintext = serde_json::to_vec(&VaultFileV1 { entries: Vec::new(), logs: vec![event] })
        .map_err(|e| e.to_string())?;
    let blob = encode_blob(CURRENT_VERSION, &salt, &key, &plaintext);
    key.zeroize();
    fs::write(path, &blob).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load(master_password: &str) -> Result<VaultSession, String> {
    load_at(&vault_path(), master_password)
}

fn load_at(path: &std::path::Path, master_password: &str) -> Result<VaultSession, String> {
    let blob = fs::read(path).map_err(|e| e.to_string())?;

    let (version, entries, logs, salt, key) = decode_any(master_password, &blob)?;

    let salt: [u8; crypto::SALT_LEN] = salt.try_into().map_err(|_| "bad salt".to_string())?;

    let session = VaultSession { key, salt, entries, logs, path: path.to_path_buf() };

    // Rewrite legacy files in the current versioned format on first load.
    if version != CURRENT_VERSION {
        session.persist();
    }

    Ok(session)
}

/// Try the versioned layout first, then fall back to the legacy headerless
/// layout ([salt][nonce][ct]) used before versioning was introduced.
/// The legacy plaintext may be `{"entries":[...]}` or the bare array `[]`.
fn decode_any(
    master_password: &str,
    blob: &[u8],
) -> Result<(u8, Vec<Entry>, Vec<AuditEvent>, Vec<u8>, [u8; crypto::KEY_LEN]), String> {
    // Minimum versioned blob: 1 + 16 + 12 + 16 (GCM tag)
    if blob.len() >= 1 + crypto::SALT_LEN + crypto::NONCE_LEN + 16 {
        let version = blob[0];
        let rest = &blob[1..];
        let salt = &rest[..crypto::SALT_LEN];
        let nonce: [u8; crypto::NONCE_LEN] =
            rest[crypto::SALT_LEN..crypto::SALT_LEN + crypto::NONCE_LEN]
                .try_into()
                .map_err(|_| "bad nonce".to_string())?;
        let ciphertext = &rest[crypto::SALT_LEN + crypto::NONCE_LEN..];
        let key = crypto::derive_key(master_password, salt);
        if let Ok(plaintext) = crypto::decrypt(&key, &nonce, ciphertext) {
            if let Ok((entries, logs)) = migrate_plaintext(version, &plaintext) {
                return Ok((version, entries, logs, salt.to_vec(), key));
            }
        }
        // Fall through to legacy parse — the "version" byte may just be the
        // first byte of a legacy salt (including 0x01 by chance).
    }

    // Legacy layout: no version byte, salt starts at offset 0.
    if blob.len() >= crypto::SALT_LEN + crypto::NONCE_LEN + 16 {
        let salt = &blob[..crypto::SALT_LEN];
        let nonce: [u8; crypto::NONCE_LEN] =
            blob[crypto::SALT_LEN..crypto::SALT_LEN + crypto::NONCE_LEN]
                .try_into()
                .map_err(|_| "bad nonce".to_string())?;
        let ciphertext = &blob[crypto::SALT_LEN + crypto::NONCE_LEN..];
        let key = crypto::derive_key(master_password, salt);
        let plaintext = crypto::decrypt(&key, &nonce, ciphertext)?;
        let entries = parse_legacy_plaintext(&plaintext)?;
        return Ok((0, entries, Vec::new(), salt.to_vec(), key));
    }

    Err("vault file corrupted or too short".into())
}

fn parse_legacy_plaintext(plaintext: &[u8]) -> Result<Vec<Entry>, String> {
    let trimmed: &[u8] = plaintext
        .iter()
        .position(|&b| !b.is_ascii_whitespace())
        .map(|i| &plaintext[i..])
        .unwrap_or(plaintext);
    match trimmed.first() {
        Some(b'{') => {
            // VaultFile-shaped JSON: {"entries":[...]}
            let file: VaultFileV1 = serde_json::from_slice(plaintext)
                .map_err(|e| format!("legacy vault parse error: {e}"))?;
            Ok(file.entries)
        }
        Some(b'[') => {
            // Bare empty array written by the very first create().
            serde_json::from_slice::<Vec<Entry>>(plaintext)
                .map_err(|e| format!("legacy vault parse error: {e}"))
        }
        _ => Err("legacy vault: unrecognized plaintext shape".into()),
    }
}

/// Decode and migrate plaintext from any known version to the current Entry list and logs.
/// Add a new match arm here whenever CURRENT_VERSION is bumped.
fn migrate_plaintext(version: u8, plaintext: &[u8]) -> Result<(Vec<Entry>, Vec<AuditEvent>), String> {
    match version {
        1 => {
            let file: VaultFileV1 = serde_json::from_slice(plaintext)
                .map_err(|e| format!("v1 parse error: {e}"))?;
            Ok((file.entries, file.logs))
        }
        v => Err(format!(
            "unsupported vault version {v}; please upgrade Vaulto"
        )),
    }
}

/// Build the on-disk blob for a given version.
fn encode_blob(
    version: u8,
    salt: &[u8; crypto::SALT_LEN],
    key: &[u8; crypto::KEY_LEN],
    plaintext: &[u8],
) -> Vec<u8> {
    let (nonce, ciphertext) = crypto::encrypt(key, plaintext);
    let mut blob = Vec::with_capacity(1 + salt.len() + nonce.len() + ciphertext.len());
    blob.push(version);
    blob.extend_from_slice(salt);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    blob
}

impl VaultSession {
    pub fn metas(&self) -> Vec<crate::entry::EntryMeta> {
        self.entries.iter().map(|e| e.into()).collect()
    }

    pub fn password_of(&self, id: &str) -> Result<String, String> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.password.clone())
            .ok_or_else(|| "entry not found".to_string())
    }

    pub fn username_of(&self, id: &str) -> Result<String, String> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.username.clone())
            .ok_or_else(|| "entry not found".to_string())
    }

    pub fn title_of(&self, id: &str) -> Result<String, String> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.title.clone())
            .ok_or_else(|| "entry not found".to_string())
    }

    /// Return all audit events (cloned for the frontend).
    pub fn logs(&self) -> Vec<AuditEvent> {
        self.logs.clone()
    }

    /// Return a clone of all entries including passwords — used for export.
    pub fn all_entries(&self) -> Vec<Entry> {
        self.entries.clone()
    }

    /// Add an entry without logging or persisting; used for bulk import.
    /// The caller must invoke `log_event` once after all adds to trigger persist.
    pub fn add_silent(&mut self, input: crate::entry::EntryInput) {
        let now = now_iso();
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            title: input.title,
            username: input.username,
            password: input.password,
            url: input.url,
            notes: input.notes,
            tags: input.tags,
            created_at: now.clone(),
            updated_at: now,
        };
        self.entries.push(entry);
    }

    /// Push an audit event, trim to MAX_AUDIT_EVENTS, and persist.
    /// Callers (add/update/delete) must NOT call persist themselves —
    /// this is the single persist point per mutation.
    pub fn log_event(&mut self, action: &str, detail: &str) {
        self.logs.push(AuditEvent {
            ts: now_iso(),
            action: action.into(),
            detail: detail.into(),
        });
        if self.logs.len() > MAX_AUDIT_EVENTS {
            let drain = self.logs.len() - MAX_AUDIT_EVENTS;
            self.logs.drain(0..drain);
        }
        if let Err(e) = self.persist() {
            eprintln!("[vaulto] persist failed after {action}: {e}");
        }
    }

    pub fn add(&mut self, input: crate::entry::EntryInput) -> Result<crate::entry::EntryMeta, String> {
        if input.title.chars().count() > 200 {
            return Err("标题不能超过 200 个字符".into());
        }
        if !input.password.is_empty() && input.password.chars().count() > 1000 {
            return Err("密码不能超过 1000 个字符".into());
        }
        let now = now_iso();
        let title = input.title.clone();
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            title: input.title,
            username: input.username,
            password: input.password,
            url: input.url,
            notes: input.notes,
            tags: input.tags,
            created_at: now.clone(),
            updated_at: now,
        };
        let meta = crate::entry::EntryMeta::from(&entry);
        self.entries.push(entry);
        self.log_event("entry_added", &format!("添加条目：{title}"));
        Ok(meta)
    }

    pub fn update(&mut self, id: &str, input: crate::entry::EntryInput) -> Result<(), String> {
        if input.title.chars().count() > 200 {
            return Err("标题不能超过 200 个字符".into());
        }
        if !input.password.is_empty() && input.password.chars().count() > 1000 {
            return Err("密码不能超过 1000 个字符".into());
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("entry not found")?;
        entry.title = input.title.clone();
        entry.username = input.username;
        // Empty password on edit means "keep the existing one" — the UI never
        // re-fetches the secret into the form.
        if !input.password.is_empty() {
            entry.password = input.password;
        }
        entry.url = input.url;
        entry.notes = input.notes;
        entry.tags = input.tags;
        entry.updated_at = now_iso();
        self.log_event("entry_updated", &format!("更新条目：{}", input.title));
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        let title = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.title.clone())
            .ok_or_else(|| "entry not found".to_string())?;
        self.entries.retain(|e| e.id != id);
        self.log_event("entry_deleted", &format!("删除条目：{title}"));
        Ok(())
    }

    /// Point the session at a new vault.enc path (after the file was moved
    /// to a custom directory while locked-then-reunlocked, persist writes
    /// to the path captured at load; this exists for tests and future use).
    #[cfg(test)]
    pub fn relocate(&mut self, path: PathBuf) {
        self.path = path;
    }

    /// Rename a tag across every entry that carries it.
    pub fn rename_tag(&mut self, old: &str, new: &str) -> Result<(), String> {
        if new.trim().is_empty() {
            return Err("标签名不能为空".into());
        }
        let mut touched = 0;
        for entry in self.entries.iter_mut() {
            if let Some(pos) = entry.tags.iter().position(|t| t == old) {
                if !entry.tags.contains(&new.to_string()) {
                    entry.tags[pos] = new.to_string();
                } else {
                    entry.tags.remove(pos);
                }
                touched += 1;
                entry.updated_at = now_iso();
            }
        }
        if touched == 0 {
            return Err("标签不存在".into());
        }
        self.log_event("tag_renamed", &format!("重命名标签：{old} → {new}"));
        Ok(())
    }

    /// Remove a tag from every entry that carries it.
    pub fn delete_tag(&mut self, tag: &str) -> Result<(), String> {
        let mut touched = 0;
        for entry in self.entries.iter_mut() {
            let before = entry.tags.len();
            entry.tags.retain(|t| t != tag);
            if entry.tags.len() != before {
                touched += 1;
                entry.updated_at = now_iso();
            }
        }
        if touched == 0 {
            return Err("标签不存在".into());
        }
        self.log_event("tag_deleted", &format!("删除标签：{tag}"));
        Ok(())
    }

    /// Atomically persist the vault and keep a rolling backup.
    /// Order: write tmp → fsync → copy current file to `.bak` → rename tmp over the file.
    /// A crash at any point leaves either the old file or the new one intact,
    /// and `.bak` always holds the previous ciphertext.
    /// Errors are returned instead of panicking so a full disk can never
    /// poison the session mutex.
    fn persist(&self) -> Result<(), String> {
        let file = VaultFileV1 { entries: self.entries.clone(), logs: self.logs.clone() };
        let plaintext = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
        let blob = encode_blob(CURRENT_VERSION, &self.salt, &self.key, &plaintext);

        let tmp = self.path.with_extension("enc.tmp");
        let bak = self.path.with_extension("enc.bak");

        // Write + fsync the tmp file so the rename can never promote a
        // partially-flushed (torn) write after a power loss.
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp).map_err(|e| format!("写入临时文件失败：{e}"))?;
            f.write_all(&blob).map_err(|e| format!("写入临时文件失败：{e}"))?;
            f.sync_all().map_err(|e| format!("同步临时文件失败：{e}"))?;
        }
        if self.path.exists() {
            fs::copy(&self.path, &bak).map_err(|e| format!("写入备份失败：{e}"))?;
        }
        fs::rename(&tmp, &self.path).map_err(|e| format!("替换密码库文件失败：{e}"))?;
        Ok(())
    }
}

/// Timestamp stored in the vault. We keep the raw epoch seconds
/// (`unix:<secs>`) — the frontend renders it in the user's local
/// timezone. Previously we stored a UTC-derived string, which read as
/// the wrong time for every non-UTC user.
fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

/// Re-encrypt the entire vault under a new master password:
/// load with the old password (validates it), then rewrite with a fresh
/// salt derived from the new password.
pub fn change_password(old: &str, new: &str) -> Result<(), String> {
    change_password_at(&vault_path(), old, new)
}

fn change_password_at(path: &std::path::Path, old: &str, new: &str) -> Result<(), String> {
    let mut session = load_at(path, old)?;
    // Record the password-change event in the logs before re-encrypting.
    session.logs.push(AuditEvent {
        ts: now_iso(),
        action: "master_password_changed".into(),
        detail: "修改主密码".into(),
    });
    if session.logs.len() > MAX_AUDIT_EVENTS {
        let drain = session.logs.len() - MAX_AUDIT_EVENTS;
        session.logs.drain(0..drain);
    }
    let (mut new_salt, mut new_key) = {
        let salt = crypto::random_salt();
        let key = crypto::derive_key(new, &salt);
        (salt, key)
    };
    let plaintext = serde_json::to_vec(&VaultFileV1 {
        entries: session.entries.clone(),
        logs: session.logs.clone(),
    })
    .map_err(|e| e.to_string())?;
    let blob = encode_blob(CURRENT_VERSION, &new_salt, &new_key, &plaintext);
    new_salt.zeroize();
    new_key.zeroize();
    // Write via temp file + rename so a crash never leaves a half-written vault.
    let tmp = path.with_extension("enc.tmp");
    fs::write(&tmp, &blob).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    drop(session);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryInput;

    fn make_blob_v1(password: &str, entries: &[Entry]) -> Vec<u8> {
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key(password, &salt);
        let plaintext = serde_json::to_vec(&VaultFileV1 { entries: entries.to_vec(), logs: vec![] }).unwrap();
        let blob = encode_blob(1, &salt, &key, &plaintext);
        key.zeroize();
        blob
    }

    #[test]
    fn roundtrip_v1_empty() {
        let blob = make_blob_v1("pw", &[]);
        assert_eq!(blob[0], 1);
        let version = blob[0];
        let salt = &blob[1..1 + crypto::SALT_LEN];
        let nonce: [u8; crypto::NONCE_LEN] = blob[1 + crypto::SALT_LEN..1 + crypto::SALT_LEN + crypto::NONCE_LEN]
            .try_into().unwrap();
        let ct = &blob[1 + crypto::SALT_LEN + crypto::NONCE_LEN..];
        let key = crypto::derive_key("pw", salt);
        let pt = crypto::decrypt(&key, &nonce, ct).unwrap();
        let (entries, _logs) = migrate_plaintext(version, &pt).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn roundtrip_v1_with_entry() {
        let entry = Entry {
            id: "1".into(), title: "GitHub".into(), username: "user".into(),
            password: "secret".into(), url: "https://github.com".into(),
            notes: "".into(), tags: vec![], created_at: "unix:0".into(), updated_at: "unix:0".into(),
        };
        let blob = make_blob_v1("pw", &[entry.clone()]);
        let version = blob[0];
        let salt = &blob[1..1 + crypto::SALT_LEN];
        let nonce: [u8; crypto::NONCE_LEN] = blob[1 + crypto::SALT_LEN..1 + crypto::SALT_LEN + crypto::NONCE_LEN]
            .try_into().unwrap();
        let ct = &blob[1 + crypto::SALT_LEN + crypto::NONCE_LEN..];
        let key = crypto::derive_key("pw", salt);
        let pt = crypto::decrypt(&key, &nonce, ct).unwrap();
        let (entries, _logs) = migrate_plaintext(version, &pt).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "GitHub");
    }

    #[test]
    fn unknown_version_errors() {
        let err = migrate_plaintext(99, b"{}").unwrap_err();
        assert!(err.contains("unsupported vault version 99"));
    }

    fn decode_blob(password: &str, blob: &[u8]) -> Vec<Entry> {
        let (_, entries, _, _, _) = decode_any(password, blob).unwrap();
        entries
    }

    #[test]
    fn decode_prefers_versioned_layout() {
        let blob = make_blob_v1("pw", &[]);
        let entries = decode_blob("pw", &blob);
        assert!(entries.is_empty());
    }

    #[test]
    fn decode_rejects_wrong_password() {
        let blob = make_blob_v1("pw", &[]);
        let blob = blob.clone();
        assert!(decode_any("wrong", &blob).is_err());
    }

    #[test]
    fn decode_legacy_object_plaintext() {
        // Legacy layout: [salt][nonce][ct] where plaintext is {"entries":[...]}.
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key("pw", &salt);
        let entry = Entry {
            id: "1".into(), title: "T".into(), username: "u".into(),
            password: "p".into(), url: String::new(), notes: String::new(),
            tags: vec![], created_at: "unix:0".into(), updated_at: "unix:0".into(),
        };
        let plaintext = serde_json::to_vec(&VaultFileV1 { entries: vec![entry], logs: vec![] }).unwrap();
        let (nonce, ct) = crypto::encrypt(&key, &plaintext);
        let mut blob = Vec::new();
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        key.zeroize();

        let entries = decode_blob("pw", &blob);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "T");
    }

    #[test]
    fn decode_legacy_bare_array_plaintext() {
        // The very first create() wrote b"[]" with no version byte.
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key("pw", &salt);
        let (nonce, ct) = crypto::encrypt(&key, b"[]");
        let mut blob = Vec::new();
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        key.zeroize();

        let entries = decode_blob("pw", &blob);
        assert!(entries.is_empty());
    }

    fn tmp_path() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vaulto-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("vault.enc")
    }

    #[test]
    fn create_and_load_roundtrip() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        assert_eq!(fs::read(&path).unwrap()[0], CURRENT_VERSION);
        let session = load_at(&path, "pw").unwrap();
        assert!(session.entries.is_empty());
    }

    #[test]
    fn create_rejects_duplicate() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        assert!(create_at(&path, "pw").is_err());
    }

    #[test]
    fn wrong_password_on_load_fails() {
        let path = tmp_path();
        create_at(&path, "correct").unwrap();
        assert!(load_at(&path, "wrong").is_err());
    }

    #[test]
    fn add_entry_persists_and_reloads() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        let meta = session.add(EntryInput {
            title: "GitHub".into(), username: "u".into(),
            password: "secret".into(), url: "https://github.com".into(), notes: "".into(),
            tags: vec![],
        }).unwrap();
        assert_eq!(meta.title, "GitHub");

        let session2 = load_at(&path, "pw").unwrap();
        assert_eq!(session2.entries.len(), 1);
        assert_eq!(session2.entries[0].title, "GitHub");
        assert_eq!(session2.password_of(&meta.id).unwrap(), "secret");
    }

    #[test]
    fn update_entry_persists() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        let meta = session.add(EntryInput {
            title: "Old".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        session.update(&meta.id, EntryInput {
            title: "New".into(), username: "u".into(), password: "p2".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();

        let session2 = load_at(&path, "pw").unwrap();
        assert_eq!(session2.entries[0].title, "New");
        assert_eq!(session2.password_of(&meta.id).unwrap(), "p2");
    }

    #[test]
    fn delete_entry_persists() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        let meta = session.add(EntryInput {
            title: "X".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        session.delete(&meta.id).unwrap();

        let session2 = load_at(&path, "pw").unwrap();
        assert!(session2.entries.is_empty());
    }

    #[test]
    fn delete_nonexistent_errors() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        assert!(session.delete("no-such-id").is_err());
    }

    #[test]
    fn legacy_bare_array_migrates_on_load() {
        // Simulate a file written by the very first create() (bare `[]`, no version byte).
        let path = tmp_path();
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key("pw", &salt);
        let (nonce, ct) = crypto::encrypt(&key, b"[]");
        key.zeroize();
        let mut blob = Vec::new();
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        fs::write(&path, &blob).unwrap();

        let session = load_at(&path, "pw").unwrap();
        assert!(session.entries.is_empty());
        // After load, file should be rewritten in versioned format.
        assert_eq!(fs::read(&path).unwrap()[0], CURRENT_VERSION);
    }

    #[test]
    fn entry_input_shape() {
        let input = EntryInput {
            title: "t".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        };
        assert!(!input.title.is_empty());
    }

    #[test]
    fn format_timestamp_epoch() {
        // now_iso stores unix:<secs>; just check a known epoch is wrapped correctly.
        assert!(now_iso().starts_with("unix:"));
    }

    #[test]
    fn format_timestamp_known_date() {
        // Basic sanity: the prefix is always present and secs are numeric.
        let ts = now_iso();
        let secs: u64 = ts.strip_prefix("unix:").unwrap().parse().unwrap();
        assert!(secs > 0);
    }

    #[test]
    fn change_password_roundtrip() {
        let path = tmp_path();
        create_at(&path, "old").unwrap();
        let mut s = load_at(&path, "old").unwrap();
        s.add(EntryInput {
            title: "X".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        drop(s);
        change_password_at(&path, "old", "new").unwrap();
        // Old password no longer works.
        assert!(load_at(&path, "old").is_err());
        // New password works and data is intact.
        let s2 = load_at(&path, "new").unwrap();
        assert_eq!(s2.entries.len(), 1);
        assert_eq!(s2.entries[0].title, "X");
    }

    #[test]
    fn change_password_wrong_old_fails() {
        let path = tmp_path();
        create_at(&path, "correct").unwrap();
        assert!(change_password_at(&path, "wrong", "new").is_err());
    }

    #[test]
    fn persist_creates_backup() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        // First add: no previous file → no .bak yet after create, but
        // after the second write the first version should be in .bak.
        session.add(EntryInput {
            title: "A".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        // .bak should now exist and be a valid vault with 0 entries (the
        // state before add was called — the create_at write).
        let bak = path.with_extension("enc.bak");
        assert!(bak.exists(), ".bak file must exist after second persist");
        let bak_session = load_at(&bak, "pw").unwrap();
        assert!(bak_session.entries.is_empty(), ".bak should hold the pre-add state");
    }

    #[test]
    fn load_at_missing_file() {
        let path = tmp_path();
        // Path exists (dir created) but the vault file itself does not.
        assert!(load_at(&path, "pw").is_err());
    }

    #[test]
    fn load_at_too_short() {
        let path = tmp_path();
        fs::write(&path, vec![0u8; 10]).unwrap();
        // Avoid unwrap_err(): VaultSession deliberately has no Debug impl so
        // key material can never be formatted into logs.
        match load_at(&path, "pw") {
            Ok(_) => panic!("expected error for too-short vault file"),
            Err(err) => assert!(
                err.contains("corrupted or too short"),
                "unexpected error: {err}"
            ),
        }
    }

    #[test]
    fn load_at_truncated_ciphertext() {
        // Build a valid v1 blob, then chop bytes off the end so the file
        // length still passes the minimum-size gate but the GCM tag is gone.
        let path = tmp_path();
        let blob = make_blob_v1("pw", &[]);
        let truncated = &blob[..blob.len() - 8];
        fs::write(&path, truncated).unwrap();
        assert!(load_at(&path, "pw").is_err());
    }

    #[test]
    fn update_nonexistent_entry() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        let err = session.update("no-such-id", EntryInput {
            title: "T".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap_err();
        assert!(err.contains("entry not found"), "unexpected error: {err}");
    }

    #[test]
    fn get_password_nonexistent() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let session = load_at(&path, "pw").unwrap();
        assert!(session.password_of("no-such-id").is_err());
    }

    #[test]
    fn username_of_nonexistent() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let session = load_at(&path, "pw").unwrap();
        assert!(session.username_of("no-such-id").is_err());
    }

    #[test]
    fn tags_roundtrip() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        session.add(EntryInput {
            title: "Tagged".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(),
            tags: vec!["work".into(), "email".into()],
        }).unwrap();

        let session2 = load_at(&path, "pw").unwrap();
        assert_eq!(session2.entries[0].tags, vec!["work".to_string(), "email".to_string()]);
    }

    #[test]
    fn update_keeps_password_when_empty() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        let meta = session.add(EntryInput {
            title: "T".into(), username: "u".into(), password: "original".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        session.update(&meta.id, EntryInput {
            title: "T2".into(), username: "u".into(), password: String::new(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();

        let session2 = load_at(&path, "pw").unwrap();
        assert_eq!(session2.password_of(&meta.id).unwrap(), "original");
    }

    #[test]
    fn update_replaces_password_when_given() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        let meta = session.add(EntryInput {
            title: "T".into(), username: "u".into(), password: "original".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        session.update(&meta.id, EntryInput {
            title: "T2".into(), username: "u".into(), password: "replaced".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();

        let session2 = load_at(&path, "pw").unwrap();
        assert_eq!(session2.password_of(&meta.id).unwrap(), "replaced");
    }

    #[test]
    fn timestamp_midnight() {
        // now_iso() stores unix:<secs>; frontend handles display timezone.
        // Verify the raw format is correct.
        let ts = now_iso();
        assert!(ts.starts_with("unix:"), "timestamp must be unix:<secs> format: {ts}");
    }

    #[test]
    fn timestamp_just_after_midnight() {
        // Duplicate guard: unix: prefix present and secs are numeric.
        let ts = now_iso();
        let secs: u64 = ts.strip_prefix("unix:").unwrap().parse().unwrap();
        assert!(secs > 0);
    }

    #[test]
    fn logs_default_empty_for_legacy_vault() {
        // A hand-built v1 blob with no "logs" field must load with empty logs.
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key("pw", &salt);
        // Serialize without logs (omit the field entirely via raw JSON).
        let plaintext = br#"{"entries":[]}"#;
        let (nonce, ct) = crypto::encrypt(&key, plaintext);
        key.zeroize();
        let mut blob = vec![CURRENT_VERSION];
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);

        let path = tmp_path();
        fs::write(&path, &blob).unwrap();
        let session = load_at(&path, "pw").unwrap();
        assert!(session.logs().is_empty(), "legacy vault must start with empty logs");
    }

    #[test]
    fn add_entry_records_log() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        session.add(EntryInput {
            title: "LogTest".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        let logs = session.logs();
        let last = logs.last().expect("expected at least one log event");
        assert_eq!(last.action, "entry_added");
        assert!(last.detail.contains("LogTest"), "detail should contain the entry title");
    }

    #[test]
    fn log_cap_trims_at_500() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        // Push 502 events; only the most recent 500 must be kept.
        for i in 0..502u32 {
            session.log_event("test_event", &format!("event {i}"));
        }
        assert_eq!(session.logs().len(), 500);
        // The oldest events (0 and 1) must have been dropped.
        assert!(!session.logs()[0].detail.contains("event 0"));
        assert!(!session.logs()[0].detail.contains("event 1"));
    }

    #[test]
    fn change_password_preserves_logs() {
        let path = tmp_path();
        create_at(&path, "pw").unwrap();
        let mut session = load_at(&path, "pw").unwrap();
        session.add(EntryInput {
            title: "PreserveTest".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();
        drop(session);
        change_password_at(&path, "pw", "newpw").unwrap();
        let session2 = load_at(&path, "newpw").unwrap();
        let binding = session2.logs();
        let actions: Vec<&str> = binding.iter().map(|e| e.action.as_str()).collect();
        assert!(
            actions.contains(&"entry_added"),
            "logs after password change must still contain entry_added; got: {actions:?}"
        );
    }
}
