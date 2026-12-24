use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto;
pub use crate::entry::AuditEvent;
use crate::entry::Entry;

/// On-disk format v1: [0x01][salt 16B][nonce 12B][ciphertext+tag]
/// Plaintext inside ciphertext: JSON of VaultFileV1 { entries: [...], logs: [...] }
///
/// Version byte is always the first byte. Adding a new format means:
///   1. Bump CURRENT_VERSION.
///   2. Add a new VaultFileVN struct.
///   3. Add a migration arm in `migrate_plaintext`.
///   4. `persist` always writes CURRENT_VERSION.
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

pub fn vault_path() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(dirs::home_dir)
        .expect("cannot resolve appdata dir");
    let dir = base.join("Vaulto");
    fs::create_dir_all(&dir).expect("create vault dir");
    dir.join("vault.enc")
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
        detail: "创建金库".into(),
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
        self.persist();
    }

    pub fn add(&mut self, input: crate::entry::EntryInput) -> crate::entry::EntryMeta {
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
        meta
    }

    pub fn update(&mut self, id: &str, input: crate::entry::EntryInput) -> Result<(), String> {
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

    /// Atomically persist the vault and keep a rolling backup.
    /// Order: write tmp → copy current file to `.bak` → rename tmp over the file.
    /// A crash at any point leaves either the old file or the new one intact,
    /// and `.bak` always holds the previous ciphertext.
    fn persist(&self) {
        let file = VaultFileV1 { entries: self.entries.clone(), logs: self.logs.clone() };
        let plaintext = serde_json::to_vec(&file).expect("serialize entries");
        let blob = encode_blob(CURRENT_VERSION, &self.salt, &self.key, &plaintext);

        let tmp = self.path.with_extension("enc.tmp");
        let bak = self.path.with_extension("enc.bak");

        fs::write(&tmp, &blob).expect("write vault tmp file");
        if self.path.exists() {
            fs::copy(&self.path, &bak).expect("write vault backup");
        }
        fs::rename(&tmp, &self.path).expect("rename vault file");
    }
}

/// Human-readable UTC timestamp, `YYYY-MM-DD HH:MM`, from std-only math.
/// Callers on the frontend additionally accept legacy `unix:<secs>` values.
fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_timestamp(secs)
}

/// Convert UNIX seconds to `YYYY-MM-DD HH:MM` (UTC) using civil-date math.
/// Pure so it can be unit-tested against known epoch values.
fn format_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m) = (rem / 3600, (rem % 3600) / 60);

    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{d:02} {h:02}:{m:02}")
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
        });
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
        });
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
        });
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
        // 1970-01-01 00:00
        assert_eq!(format_timestamp(0), "1970-01-01 00:00");
    }

    #[test]
    fn format_timestamp_known_date() {
        // 2026-12-24 14:00 UTC = 1798120800
        assert_eq!(format_timestamp(1798120800), "2026-12-24 14:00");
        // Leap-year boundary: 2024-02-29 12:34 UTC = 1709210040
        assert_eq!(format_timestamp(1709210040), "2024-02-29 12:34");
    }

    #[test]
    fn change_password_roundtrip() {
        let path = tmp_path();
        create_at(&path, "old").unwrap();
        let mut s = load_at(&path, "old").unwrap();
        s.add(EntryInput {
            title: "X".into(), username: "u".into(), password: "p".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        });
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
        });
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
        });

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
        });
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
        });
        session.update(&meta.id, EntryInput {
            title: "T2".into(), username: "u".into(), password: "replaced".into(),
            url: String::new(), notes: String::new(), tags: vec![],
        }).unwrap();

        let session2 = load_at(&path, "pw").unwrap();
        assert_eq!(session2.password_of(&meta.id).unwrap(), "replaced");
    }

    #[test]
    fn timestamp_midnight() {
        // 1970-01-01 23:59 UTC
        assert_eq!(format_timestamp(86_399), "1970-01-01 23:59");
    }

    #[test]
    fn timestamp_just_after_midnight() {
        // 1970-01-02 00:00 UTC — day rollover boundary
        assert_eq!(format_timestamp(86_400), "1970-01-02 00:00");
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
        });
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
        });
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
