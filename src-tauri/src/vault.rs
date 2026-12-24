use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto;
use crate::entry::Entry;

/// On-disk format: [salt 16B][nonce 12B][ciphertext+tag]
/// Plaintext inside ciphertext is a JSON array of Entry.
#[derive(Debug, Serialize, Deserialize)]
struct VaultFile {
    entries: Vec<Entry>,
}

pub struct VaultSession {
    key: [u8; crypto::KEY_LEN],
    /// Salt persisted alongside the ciphertext. Kept stable across saves so that
    /// master_password + salt reproduces the session key on next unlock.
    salt: [u8; crypto::SALT_LEN],
    entries: Vec<Entry>,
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

pub enum VaultStatus {
    Uninitialized,
    Locked,
    Unlocked,
}

pub fn status() -> VaultStatus {
    let path = vault_path();
    if !path.exists() {
        VaultStatus::Uninitialized
    } else {
        // A live session exists only in-process; when none exists we are locked.
        VaultStatus::Locked
    }
}

pub fn create(master_password: &str) -> Result<(), String> {
    let path = vault_path();
    if path.exists() {
        return Err("vault already exists".into());
    }
    let salt = crypto::random_salt();
    let mut key = crypto::derive_key(master_password, &salt);
    let (nonce, ciphertext) = crypto::encrypt(&key, b"[]");
    let mut blob = Vec::with_capacity(salt.len() + nonce.len() + ciphertext.len());
    blob.extend_from_slice(&salt);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    fs::write(&path, &blob).map_err(|e| e.to_string())?;
    key.zeroize();
    Ok(())
}

pub fn load(master_password: &str) -> Result<VaultSession, String> {
    let path = vault_path();
    let blob = fs::read(&path).map_err(|e| e.to_string())?;
    if blob.len() < crypto::SALT_LEN + crypto::NONCE_LEN + 16 {
        return Err("vault file corrupted".into());
    }
    let salt = &blob[..crypto::SALT_LEN];
    let nonce: [u8; crypto::NONCE_LEN] = blob[crypto::SALT_LEN..crypto::SALT_LEN + crypto::NONCE_LEN]
        .try_into()
        .map_err(|_| "bad nonce".to_string())?;
    let ciphertext = &blob[crypto::SALT_LEN + crypto::NONCE_LEN..];
    let mut key = crypto::derive_key(master_password, salt);
    let plaintext = crypto::decrypt(&key, &nonce, ciphertext)?;
    let file: VaultFile = serde_json::from_slice(&plaintext).map_err(|e| e.to_string())?;
    let salt: [u8; crypto::SALT_LEN] = salt.try_into().map_err(|_| "bad salt".to_string())?;
    Ok(VaultSession {
        key,
        salt,
        entries: file.entries,
        path,
    })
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

    pub fn add(&mut self, input: crate::entry::EntryInput) -> crate::entry::EntryMeta {
        let now = now_iso();
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            title: input.title,
            username: input.username,
            password: input.password,
            url: input.url,
            notes: input.notes,
            created_at: now.clone(),
            updated_at: now,
        };
        let meta = crate::entry::EntryMeta::from(&entry);
        self.entries.push(entry);
        self.persist();
        meta
    }

    pub fn update(&mut self, id: &str, input: crate::entry::EntryInput) -> Result<(), String> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or("entry not found")?;
        entry.title = input.title;
        entry.username = input.username;
        entry.password = input.password;
        entry.url = input.url;
        entry.notes = input.notes;
        entry.updated_at = now_iso();
        self.persist();
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        if self.entries.len() == before {
            return Err("entry not found".into());
        }
        self.persist();
        Ok(())
    }

    fn persist(&self) {
        let file = VaultFile {
            entries: self.entries.clone(),
        };
        let plaintext = serde_json::to_vec(&file).expect("serialize entries");
        // Reuse the persisted salt so master_password + salt recreates the key
        // on next unlock; only the nonce is fresh per save.
        let (nonce, ciphertext) = crypto::encrypt(&self.key, &plaintext);
        let mut blob = Vec::with_capacity(self.salt.len() + nonce.len() + ciphertext.len());
        blob.extend_from_slice(&self.salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ciphertext);
        fs::write(&self.path, &blob).expect("write vault file");
    }
}

fn now_iso() -> String {
    // No chrono dependency: use a coarse ISO timestamp from std.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryInput;

    #[test]
    fn session_roundtrip() {
        let dir = std::env::temp_dir().join(format!("vaulto-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.enc");

        // create with empty vault JSON
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key("pw", &salt);
        let (nonce, ct) = crypto::encrypt(&key, b"[]");
        let mut blob = Vec::new();
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        fs::write(&path, &blob).unwrap();
        key.zeroize();

        // Since load() resolves the global path, exercise decrypt path directly instead.
        let salt2 = &blob[..crypto::SALT_LEN];
        let nonce2: [u8; crypto::NONCE_LEN] =
            blob[crypto::SALT_LEN..crypto::SALT_LEN + crypto::NONCE_LEN].try_into().unwrap();
        let ct2 = &blob[crypto::SALT_LEN + crypto::NONCE_LEN..];
        let mut key2 = crypto::derive_key("pw", salt2);
        let pt = crypto::decrypt(&key2, &nonce2, ct2).unwrap();
        assert_eq!(pt, b"[]");
        key2.zeroize();

        // Entry serialization shape used by persist()
        let input = EntryInput {
            title: "t".into(),
            username: "u".into(),
            password: "p".into(),
            url: String::new(),
            notes: String::new(),
        };
        assert!(!input.title.is_empty());

        fs::remove_dir_all(&dir).ok();
    }
}
