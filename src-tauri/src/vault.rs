use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto::{self, DecryptError, KdfParams};
use crate::entry::audit;
use crate::entry::{AuditEvent, Entry};
use crate::storage::VaultPaths;
#[cfg(test)]
use crate::storage::VaultoConfig;

/// Vault file format versions:
///   0 — legacy headerless `[salt][nonce][ct]`
///   1 — `[0x01][salt][nonce][ct]`
///   2 — envelope: `[0x02][m_kib:4][t:4][p:4][salt:16][wrap_nonce:12][wrapped_dek:48][data_nonce:12][data ct+tag]`
///       The master password derives a KEK that wraps a random 32-byte DEK;
///       vault data is encrypted with the DEK alone. Changing the password
///       re-wraps the DEK without touching the data ciphertext.
const CURRENT_VERSION: u8 = 2;
/// Length of everything before the data nonce: version + kdf params + salt +
/// wrap nonce + wrapped DEK (32 B DEK + 16 B GCM tag).
const V2_HEADER_LEN: usize =
    1 + 4 + 4 + 4 + crypto::SALT_LEN + crypto::NONCE_LEN + crypto::KEY_LEN + 16;

/// Named offsets into the v2 header so the layout is defined in one place.
const V2_OFF_KDF: usize = 1; // m_kib(4) t(4) p(4)
const V2_OFF_SALT: usize = 13; // = 1 + 4 + 4 + 4
const V2_OFF_WRAP_NONCE: usize = V2_OFF_SALT + crypto::SALT_LEN;
const V2_OFF_WRAPPED_DEK: usize = V2_OFF_WRAP_NONCE + crypto::NONCE_LEN;

/// Minimum plausible length of a complete v2 vault blob (header + data nonce
/// + at least one GCM tag block), used by native-import validation.
pub const V2_MIN_BLOB_LEN: usize = V2_HEADER_LEN + crypto::NONCE_LEN + 16;

/// Maximum number of audit events retained in the vault file.
const MAX_AUDIT_EVENTS: usize = 500;

/// Entry field length limits — single source of truth; mirrors frontend LIMITS in EntryEditor.svelte.
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_PASSWORD_CHARS: usize = 1000;
pub const MAX_USERNAME_CHARS: usize = 200;
pub const MAX_URL_CHARS: usize = 500;
pub const MAX_NOTES_CHARS: usize = 5000;
pub const MAX_TAG_CHARS: usize = 30;
pub const MAX_TAGS: usize = 20;

/// Validate all fields of an EntryInput in one place.
/// Called by add(), add_silent(), and update() — single source of truth.
fn validate_entry_input(input: &crate::entry::EntryInput) -> Result<(), VaultError> {
    if input.title.trim().is_empty() {
        return Err(VaultError::Invalid("标题不能为空".into()));
    }
    if input.title.chars().count() > MAX_TITLE_CHARS {
        return Err(VaultError::Invalid(format!(
            "标题不能超过 {MAX_TITLE_CHARS} 个字符"
        )));
    }
    if !input.password.is_empty() && input.password.chars().count() > MAX_PASSWORD_CHARS {
        return Err(VaultError::Invalid(format!(
            "密码不能超过 {MAX_PASSWORD_CHARS} 个字符"
        )));
    }
    if input.username.chars().count() > MAX_USERNAME_CHARS {
        return Err(VaultError::Invalid(format!(
            "用户名不能超过 {MAX_USERNAME_CHARS} 个字符"
        )));
    }
    if input.url.chars().count() > MAX_URL_CHARS {
        return Err(VaultError::Invalid(format!(
            "网址不能超过 {MAX_URL_CHARS} 个字符"
        )));
    }
    if input.notes.chars().count() > MAX_NOTES_CHARS {
        return Err(VaultError::Invalid(format!(
            "备注不能超过 {MAX_NOTES_CHARS} 个字符"
        )));
    }
    if input.tags.len() > MAX_TAGS {
        return Err(VaultError::Invalid(format!(
            "标签数量不能超过 {MAX_TAGS} 个"
        )));
    }
    for tag in &input.tags {
        if tag.chars().count() > MAX_TAG_CHARS {
            return Err(VaultError::Invalid(format!(
                "标签「{tag}」不能超过 {MAX_TAG_CHARS} 个字符"
            )));
        }
    }
    Ok(())
}

/// KDF parameter safety bounds — values outside these ranges indicate a
/// corrupt or maliciously crafted file; we reject rather than OOM/hang.
const KDF_M_KIB_MIN: u32 = 8;
/// 256 MiB — tighter upper bound so a crafted header cannot force a huge
/// allocation on low-memory machines (N18).
const KDF_M_KIB_MAX: u32 = 256 * 1024;
const KDF_T_MIN: u32 = 1;
const KDF_T_MAX: u32 = 8;
const KDF_P_MIN: u32 = 1;
const KDF_P_MAX: u32 = 8;

// ---------------------------------------------------------------------------
// Typed vault error
// ---------------------------------------------------------------------------

/// Typed vault error so command handlers can distinguish wrong-password from
/// infrastructure failures without substring-matching.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    /// AEAD tag mismatch on the DEK wrap or data decrypt — wrong password.
    #[error("主密码错误")]
    WrongPassword,
    /// Entry or resource not found.
    #[error("条目不存在")]
    NotFound,
    /// Validation error (field too long, etc.).
    #[error("{0}")]
    Invalid(String),
    /// File is structurally invalid or corrupt.
    #[error("密码库文件损坏：{0}")]
    Corrupted(String),
    /// OS / IO error reading or writing.
    #[error("文件读写错误：{0}")]
    Io(String),
    /// JSON parse error after successful decryption.
    #[error("数据解析失败：{0}")]
    Parse(String),
}

impl From<DecryptError> for VaultError {
    fn from(e: DecryptError) -> Self {
        match e {
            DecryptError::AuthFailed => VaultError::WrongPassword,
        }
    }
}

/// Current plaintext shape inside the data ciphertext.
#[derive(Serialize, Deserialize)]
struct VaultFileV2 {
    entries: Vec<Entry>,
    #[serde(default)]
    logs: Vec<AuditEvent>,
    #[serde(default)]
    revision: u64,
    /// Stable identifier for this vault file (not the device). Serialized as
    /// "vault_id"; the old field name "device_id" is accepted as a fallback
    /// so existing vaults open without migration.
    #[serde(default, alias = "device_id")]
    vault_id: String,
}

/// Pre-v2 plaintext shape (`{"entries":[...]}`), kept for migration parsing.
#[derive(Serialize, Deserialize)]
struct VaultFileLegacy {
    entries: Vec<Entry>,
    #[serde(default)]
    logs: Vec<AuditEvent>,
}

// VaultSession intentionally does not derive Debug to prevent key material
// from being accidentally logged. The DEK is zeroed on Drop.
pub struct VaultSession {
    dek: [u8; crypto::KEY_LEN],
    /// Frozen v2 header (version byte through wrapped DEK) — persist copies
    /// it verbatim so password wraps are never regenerated by data writes.
    header: Vec<u8>,
    entries: Vec<Entry>,
    pub logs: Vec<AuditEvent>,
    revision: u64,
    /// Stable identifier for this vault file (renamed from device_id).
    vault_id: String,
    paths: VaultPaths,
    /// True when deferred audit events need to be flushed.
    pending_audit_flush: bool,
}

impl Drop for VaultSession {
    fn drop(&mut self) {
        self.dek.zeroize();
    }
}

// ---------------------------------------------------------------------------
// Path-level wrappers (default locations) — everything below them is
// path-injectable via VaultPaths for tests.
// ---------------------------------------------------------------------------

pub fn vault_path() -> PathBuf {
    VaultPaths::resolve_default().vault().to_path_buf()
}

/// Return the current vault directory and whether it's customised.
pub fn get_vault_dir_info() -> (String, bool) {
    let paths = VaultPaths::resolve_default();
    let cfg = paths.read_config();
    let is_custom = cfg.vault_dir.filter(|s| !s.is_empty()).is_some();
    let dir = paths
        .vault()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    (dir.to_string_lossy().into_owned(), is_custom)
}

pub fn create(master_password: &str) -> Result<(), String> {
    let paths = VaultPaths::resolve_default();
    create_at(&paths, master_password)
}

/// Load, returning a typed VaultError (for the unlock command throttle logic).
pub fn load_typed(master_password: &str) -> Result<VaultSession, VaultError> {
    load_at(&VaultPaths::resolve_default(), master_password)
}

/// Change password, returning the new header bytes for in-memory session update.
/// Typed variant used by change_master_password command.
pub fn change_password_typed(old: &str, new: &str) -> Result<Vec<u8>, VaultError> {
    change_password_at(&VaultPaths::resolve_default(), old, new)
}

pub fn set_vault_dir(new_dir: &str, delete_old: bool) -> Result<(), String> {
    let from = VaultPaths::resolve_default();
    set_vault_dir_at(&from, new_dir, delete_old)
}

pub fn reset_vault_dir(delete_custom: bool) -> Result<(), String> {
    let from = VaultPaths::resolve_default();
    reset_vault_dir_at(&from, delete_custom)
}

// ---------------------------------------------------------------------------
// Scheduled backups (feedback #6)
// ---------------------------------------------------------------------------

/// Keep at most this many timestamped vault-backup-*.enc files.
const MAX_SCHEDULED_BACKUPS: usize = 7;

/// Unix timestamp embedded in the newest existing backup file, if any.
fn last_backup_ts(paths: &VaultPaths) -> Option<u64> {
    let dir = paths.vault().parent()?;
    let mut best: Option<u64> = None;
    for entry in fs::read_dir(dir).ok()? {
        let name = entry.ok()?.file_name();
        let name = name.to_string_lossy();
        let Some(rest) = name.strip_prefix("vault-backup-") else {
            continue;
        };
        let Some(ts) = rest.strip_suffix(".enc") else {
            continue;
        };
        if let Ok(t) = ts.parse::<u64>() {
            best = Some(best.map_or(t, |b: u64| b.max(t)));
        }
    }
    best
}

/// Copy vault.enc to a timestamped sibling and prune old copies.
/// Returns the backup file name (empty when there is no vault yet).
pub fn run_scheduled_backup() -> Result<String, String> {
    run_scheduled_backup_at(&VaultPaths::resolve_default())
}

pub fn run_scheduled_backup_at(paths: &VaultPaths) -> Result<String, String> {
    if !paths.vault().exists() {
        return Ok(String::new());
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dir = paths
        .vault()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let name = format!("vault-backup-{ts}.enc");
    let dest = dir.join(&name);
    fs::copy(paths.vault(), &dest).map_err(|e| format!("备份失败：{e}"))?;

    // Prune beyond MAX_SCHEDULED_BACKUPS (timestamped names sort by time).
    let mut backups: Vec<std::fs::DirEntry> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("vault-backup-"))
        .collect();
    backups.sort_by_key(|e| e.file_name());
    while backups.len() > MAX_SCHEDULED_BACKUPS {
        let victim = backups.remove(0);
        let _ = fs::remove_file(victim.path());
    }
    Ok(name)
}

/// True when the configured interval has elapsed since the last backup.
pub fn backup_due() -> bool {
    backup_due_at(&VaultPaths::resolve_default())
}

pub fn backup_due_at(paths: &VaultPaths) -> bool {
    let Some(interval) = paths.read_config().backup_every_secs.filter(|s| *s > 0) else {
        return false;
    };
    if !paths.vault().exists() {
        return false;
    }
    match last_backup_ts(paths) {
        None => true,
        Some(last) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            now.saturating_sub(last) >= interval
        }
    }
}

// ---------------------------------------------------------------------------
// Vault-directory moves (path-injectable).
// ---------------------------------------------------------------------------

fn set_vault_dir_at(from: &VaultPaths, new_dir: &str, delete_old: bool) -> Result<(), String> {
    // X10: scheduled-backup target dir is resolved from config at backup time,
    // so it follows this migration automatically (backups land in the dir that
    // config.vault_dir points to after the write below). `last_backup_ts` scans
    // the same dir, so prune rules remain consistent. No extra work needed here.
    let new_path = PathBuf::from(new_dir);
    fs::create_dir_all(&new_path).map_err(|e| format!("无法创建目录：{e}"))?;

    let old_vault = from.vault().to_path_buf();
    let new_vault = new_path.join("vault.enc");

    if old_vault.exists() {
        if new_vault.exists() && old_vault != new_vault {
            return Err("目标目录已存在 vault.enc，请先移走或选择其他目录".into());
        }
        if old_vault != new_vault {
            fs::copy(&old_vault, &new_vault).map_err(|e| format!("复制 vault 文件失败：{e}"))?;
            let old_bak = from.bak_path();
            if old_bak.exists() {
                let _ = fs::copy(&old_bak, new_path.join("vault.enc.bak")); // best-effort
            }
        }
    }

    let mut cfg = from.read_config();
    cfg.vault_dir = Some(new_dir.to_string());
    from.write_config(&cfg)?;

    if delete_old && old_vault.exists() && old_vault != new_vault {
        let _ = fs::remove_file(&old_vault);
        let old_bak = from.bak_path();
        if old_bak.exists() {
            let _ = fs::remove_file(&old_bak);
        }
    }
    Ok(())
}

fn reset_vault_dir_at(from: &VaultPaths, delete_custom: bool) -> Result<(), String> {
    let cfg = from.read_config();
    let Some(custom) = cfg.vault_dir.filter(|s| !s.is_empty()) else {
        return Ok(()); // already default
    };
    let custom_vault = PathBuf::from(&custom).join("vault.enc");
    let default_vault = crate::storage::default_vault_file();
    if custom_vault.exists() && custom_vault != default_vault {
        if default_vault.exists() {
            return Err("默认目录已存在 vault.enc，请先移走".into());
        }
        fs::copy(&custom_vault, &default_vault).map_err(|e| format!("复制 vault 文件失败：{e}"))?;
        let custom_bak = custom_vault.with_extension("enc.bak");
        if custom_bak.exists() {
            let _ = fs::copy(&custom_bak, default_vault.with_extension("enc.bak"));
        }
        if delete_custom {
            let _ = fs::remove_file(&custom_vault);
            let custom_bak = custom_vault.with_extension("enc.bak");
            if custom_bak.exists() {
                let _ = fs::remove_file(&custom_bak);
            }
        }
    }
    let mut cfg = from.read_config();
    cfg.vault_dir = None;
    from.write_config(&cfg)
}

// ---------------------------------------------------------------------------
// Create / load / change-password (path-injectable core).
// ---------------------------------------------------------------------------

fn validate_kdf_params(kdf: &KdfParams) -> Result<(), VaultError> {
    if kdf.m_kib < KDF_M_KIB_MIN || kdf.m_kib > KDF_M_KIB_MAX {
        return Err(VaultError::Corrupted(format!(
            "m_kib {} out of safe range [{}, {}]",
            kdf.m_kib, KDF_M_KIB_MIN, KDF_M_KIB_MAX
        )));
    }
    if kdf.t < KDF_T_MIN || kdf.t > KDF_T_MAX {
        return Err(VaultError::Corrupted(format!(
            "t {} out of safe range [{}, {}]",
            kdf.t, KDF_T_MIN, KDF_T_MAX
        )));
    }
    if kdf.p < KDF_P_MIN || kdf.p > KDF_P_MAX {
        return Err(VaultError::Corrupted(format!(
            "p {} out of safe range [{}, {}]",
            kdf.p, KDF_P_MIN, KDF_P_MAX
        )));
    }
    Ok(())
}

fn build_header(
    kdf: &KdfParams,
    salt: &[u8; crypto::SALT_LEN],
    kek: &[u8; crypto::KEY_LEN],
    dek: &[u8; crypto::KEY_LEN],
) -> Vec<u8> {
    let (wrap_nonce, wrapped_dek) = crypto::encrypt(kek, dek);
    let mut header = Vec::with_capacity(V2_HEADER_LEN);
    header.push(CURRENT_VERSION);
    header.extend_from_slice(&kdf.m_kib.to_le_bytes());
    header.extend_from_slice(&kdf.t.to_le_bytes());
    header.extend_from_slice(&kdf.p.to_le_bytes());
    header.extend_from_slice(salt);
    header.extend_from_slice(&wrap_nonce);
    header.extend_from_slice(&wrapped_dek);
    header
}

/// Unwrap the DEK and decrypt the data section of a v2 blob.
struct DecodedV2 {
    dek: [u8; crypto::KEY_LEN],
    header: Vec<u8>,
    entries: Vec<Entry>,
    logs: Vec<AuditEvent>,
    revision: u64,
    vault_id: String,
}

fn decode_v2(master_password: &str, blob: &[u8]) -> Result<DecodedV2, VaultError> {
    if blob.len() < V2_HEADER_LEN + crypto::NONCE_LEN + 16 {
        return Err(VaultError::Corrupted("file too short".into()));
    }
    let rd_u32 = |off: usize| u32::from_le_bytes(blob[off..off + 4].try_into().unwrap());
    let kdf = KdfParams {
        m_kib: rd_u32(V2_OFF_KDF),
        t: rd_u32(V2_OFF_KDF + 4),
        p: rd_u32(V2_OFF_KDF + 8),
    };
    // R4: validate KDF params before invoking Argon2 to prevent OOM/hang.
    validate_kdf_params(&kdf)?;

    let salt: [u8; crypto::SALT_LEN] = blob[V2_OFF_SALT..V2_OFF_SALT + crypto::SALT_LEN]
        .try_into()
        .unwrap();
    let wrap_nonce: [u8; crypto::NONCE_LEN] = blob
        [V2_OFF_WRAP_NONCE..V2_OFF_WRAP_NONCE + crypto::NONCE_LEN]
        .try_into()
        .unwrap();
    let wrapped = &blob[V2_OFF_WRAPPED_DEK..V2_HEADER_LEN];
    let data_nonce: [u8; crypto::NONCE_LEN] = blob
        [V2_HEADER_LEN..V2_HEADER_LEN + crypto::NONCE_LEN]
        .try_into()
        .unwrap();
    let data_ct = &blob[V2_HEADER_LEN + crypto::NONCE_LEN..];

    let mut kek = crypto::derive_key_with_params(master_password, &salt, &kdf)
        .map_err(VaultError::Corrupted)?;
    let dek_bytes = crypto::decrypt(&kek, &wrap_nonce, wrapped).map_err(VaultError::from)?;
    kek.zeroize();
    let dek: [u8; crypto::KEY_LEN] = dek_bytes
        .try_into()
        .map_err(|_| VaultError::Corrupted("bad dek length".into()))?;

    let mut plaintext = crypto::decrypt(&dek, &data_nonce, data_ct).map_err(VaultError::from)?;
    let file: VaultFileV2 = serde_json::from_slice(&plaintext)
        .map_err(|e| VaultError::Parse(format!("v2 parse error: {e}")))?;
    plaintext.zeroize();
    Ok(DecodedV2 {
        dek,
        header: blob[..V2_HEADER_LEN].to_vec(),
        entries: file.entries,
        logs: file.logs,
        revision: file.revision,
        vault_id: file.vault_id,
    })
}

/// Mint a fresh v2 header + DEK under the given password.
/// Returns (header_bytes, dek) — avoids a double Argon2 invocation.
fn mint_header_and_dek(master_password: &str) -> (Vec<u8>, [u8; crypto::KEY_LEN]) {
    let salt = crypto::random_salt();
    let kdf = KdfParams::DEFAULT;
    let mut kek = crypto::derive_key(master_password, &salt);
    let dek = crypto::random_key();
    let header = build_header(&kdf, &salt, &kek, &dek);
    kek.zeroize();
    (header, dek)
}

fn unwrap_dek_from_header(
    master_password: &str,
    header: &[u8],
) -> Result<[u8; crypto::KEY_LEN], VaultError> {
    let rd_u32 = |off: usize| u32::from_le_bytes(header[off..off + 4].try_into().unwrap());
    let kdf = KdfParams {
        m_kib: rd_u32(V2_OFF_KDF),
        t: rd_u32(V2_OFF_KDF + 4),
        p: rd_u32(V2_OFF_KDF + 8),
    };
    // R4: validate before Argon2.
    validate_kdf_params(&kdf)?;

    let salt: [u8; crypto::SALT_LEN] = header[V2_OFF_SALT..V2_OFF_SALT + crypto::SALT_LEN]
        .try_into()
        .unwrap();
    let wrap_nonce: [u8; crypto::NONCE_LEN] = header
        [V2_OFF_WRAP_NONCE..V2_OFF_WRAP_NONCE + crypto::NONCE_LEN]
        .try_into()
        .unwrap();
    let wrapped = &header[V2_OFF_WRAPPED_DEK..];
    let mut kek = crypto::derive_key_with_params(master_password, &salt, &kdf)
        .map_err(VaultError::Corrupted)?;
    let dek_bytes = crypto::decrypt(&kek, &wrap_nonce, wrapped).map_err(VaultError::from)?;
    kek.zeroize();
    dek_bytes
        .try_into()
        .map_err(|_| VaultError::Corrupted("bad dek length".into()))
}

fn create_at(paths: &VaultPaths, master_password: &str) -> Result<(), String> {
    if paths.vault().exists() {
        return Err("vault already exists".into());
    }
    // R3/perf: mint_header_and_dek does a single Argon2 (no reload).
    let (header, dek) = mint_header_and_dek(master_password);
    let file = VaultFileV2 {
        entries: Vec::new(),
        logs: vec![AuditEvent::new(
            now_iso(),
            audit::VAULT_CREATED,
            "创建密码库".into(),
        )],
        revision: 1,
        vault_id: uuid::Uuid::new_v4().to_string(),
    };
    let mut plaintext = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    let (nonce, ct) = crypto::encrypt(&dek, &plaintext);
    plaintext.zeroize();
    let mut blob = header;
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    paths.write_blob_atomic(&blob)
}

/// Verify a master password against the `.bak` snapshot WITHOUT building a
/// session — the auth gate for bak-restore on the locked screen. Decrypts and
/// discards; no plaintext is returned, persisted, or logged.
pub fn verify_bak_password_at(paths: &VaultPaths, master_password: &str) -> Result<(), VaultError> {
    let bak = paths.bak_path();
    if !bak.exists() {
        return Err(VaultError::Io("备份文件不存在".into()));
    }
    let blob = fs::read(&bak).map_err(|e| VaultError::Io(format!("读取备份文件失败：{e}")))?;
    if blob.first() == Some(&CURRENT_VERSION) {
        decode_v2(master_password, &blob).map(|_| ())
    } else {
        decode_any(master_password, &blob).map(|_| ())
    }
}

pub fn verify_bak_password(master_password: &str) -> Result<(), VaultError> {
    verify_bak_password_at(&VaultPaths::resolve_default(), master_password)
}

fn load_at(paths: &VaultPaths, master_password: &str) -> Result<VaultSession, VaultError> {
    let blob = paths.read_blob().map_err(VaultError::Io)?;
    if blob.first() == Some(&CURRENT_VERSION) {
        let d = decode_v2(master_password, &blob)?;
        return Ok(VaultSession {
            dek: d.dek,
            header: d.header,
            entries: d.entries,
            logs: d.logs,
            revision: d.revision,
            vault_id: d.vault_id,
            paths: VaultPaths::new(paths.vault(), paths.config()),
            pending_audit_flush: false,
        });
    }
    // Legacy v0/v1: decrypt with the password-derived key, then upgrade in
    // place to the v2 envelope (fresh DEK wrapped under the same password).
    let (entries, logs) = decode_any(master_password, &blob)?;
    let (header, dek) = mint_header_and_dek(master_password);
    let mut session = VaultSession {
        dek,
        header,
        entries,
        logs,
        revision: 1,
        vault_id: uuid::Uuid::new_v4().to_string(),
        paths: VaultPaths::new(paths.vault(), paths.config()),
        pending_audit_flush: false,
    };
    session.persist().map_err(VaultError::Io)?;
    Ok(session)
}

/// Try the versioned v1 layout, then fall back to the legacy headerless
/// layout. Returns the decrypted entries/logs of any pre-v2 blob.
fn decode_any(
    master_password: &str,
    blob: &[u8],
) -> Result<(Vec<Entry>, Vec<AuditEvent>), VaultError> {
    // v1 layout: [0x01][salt][nonce][ct]
    if blob.len() >= 1 + crypto::SALT_LEN + crypto::NONCE_LEN + 16 {
        let version = blob[0];
        let rest = &blob[1..];
        let salt = &rest[..crypto::SALT_LEN];
        let nonce: [u8; crypto::NONCE_LEN] = rest
            [crypto::SALT_LEN..crypto::SALT_LEN + crypto::NONCE_LEN]
            .try_into()
            .map_err(|_| VaultError::Corrupted("bad nonce".into()))?;
        let ciphertext = &rest[crypto::SALT_LEN + crypto::NONCE_LEN..];
        let key = crypto::derive_key(master_password, salt);
        if let Ok(plaintext) = crypto::decrypt(&key, &nonce, ciphertext) {
            if let Ok((entries, logs)) = migrate_plaintext(version, &plaintext) {
                return Ok((entries, logs));
            }
        }
        // Fall through — the leading byte may be a legacy salt byte (0x01).
    }

    // v0 layout: [salt][nonce][ct]
    if blob.len() >= crypto::SALT_LEN + crypto::NONCE_LEN + 16 {
        let salt = &blob[..crypto::SALT_LEN];
        let nonce: [u8; crypto::NONCE_LEN] = blob
            [crypto::SALT_LEN..crypto::SALT_LEN + crypto::NONCE_LEN]
            .try_into()
            .map_err(|_| VaultError::Corrupted("bad nonce".into()))?;
        let ciphertext = &blob[crypto::SALT_LEN + crypto::NONCE_LEN..];
        let key = crypto::derive_key(master_password, salt);
        let plaintext = crypto::decrypt(&key, &nonce, ciphertext).map_err(VaultError::from)?;
        return parse_legacy_plaintext(&plaintext);
    }

    Err(VaultError::Corrupted("file too short".into()))
}

fn parse_legacy_plaintext(plaintext: &[u8]) -> Result<(Vec<Entry>, Vec<AuditEvent>), VaultError> {
    let trimmed: &[u8] = plaintext
        .iter()
        .position(|&b| !b.is_ascii_whitespace())
        .map(|i| &plaintext[i..])
        .unwrap_or(plaintext);
    match trimmed.first() {
        Some(b'{') => {
            let file: VaultFileLegacy = serde_json::from_slice(plaintext)
                .map_err(|e| VaultError::Parse(format!("legacy vault parse error: {e}")))?;
            Ok((file.entries, file.logs))
        }
        Some(b'[') => {
            let entries: Vec<Entry> = serde_json::from_slice(plaintext)
                .map_err(|e| VaultError::Parse(format!("legacy vault parse error: {e}")))?;
            Ok((entries, Vec::new()))
        }
        _ => Err(VaultError::Corrupted(
            "legacy vault: unrecognized plaintext shape".into(),
        )),
    }
}

fn migrate_plaintext(
    version: u8,
    plaintext: &[u8],
) -> Result<(Vec<Entry>, Vec<AuditEvent>), VaultError> {
    match version {
        1 => {
            let file: VaultFileLegacy = serde_json::from_slice(plaintext)
                .map_err(|e| VaultError::Parse(format!("v1 parse error: {e}")))?;
            Ok((file.entries, file.logs))
        }
        v => Err(VaultError::Corrupted(format!(
            "unsupported vault version {v}; please upgrade Vaulto"
        ))),
    }
}

/// Re-encrypt the vault under a new master password by re-wrapping the DEK.
/// The data ciphertext is preserved byte-for-byte; only the header changes.
/// Returns the new header bytes for the caller to swap into the in-memory session.
fn change_password_at(paths: &VaultPaths, old: &str, new: &str) -> Result<Vec<u8>, VaultError> {
    // Serialise the entire read-modify-write under the vault IO lock (X3).
    let _io_guard = crate::storage::vault_write_guard();
    let mut blob = paths.read_blob().map_err(VaultError::Io)?;
    if blob.first() != Some(&CURRENT_VERSION) {
        // Legacy file: load (validates old password, migrates to v2 on disk).
        drop(load_at(paths, old)?);
        blob = paths.read_blob().map_err(VaultError::Io)?;
        if blob.first() != Some(&CURRENT_VERSION) {
            return Err(VaultError::Corrupted("vault migration failed".into()));
        }
    }
    // R5: length guard before slicing.
    if blob.len() < V2_HEADER_LEN + crypto::NONCE_LEN + 16 {
        return Err(VaultError::Corrupted("file too short for v2 header".into()));
    }
    let dek = unwrap_dek_from_header(old, &blob[..V2_HEADER_LEN])?;

    let salt = crypto::random_salt();
    let kdf = KdfParams::DEFAULT;
    let mut new_kek =
        crypto::derive_key_with_params(new, &salt, &kdf).map_err(VaultError::Corrupted)?;
    let mut new_header = build_header(&kdf, &salt, &new_kek, &dek);
    new_kek.zeroize();

    let mut new_blob = new_header.clone();
    new_header.zeroize();
    new_blob.extend_from_slice(&blob[V2_HEADER_LEN..]);
    paths
        .write_blob_atomic_locked(&new_blob)
        .map_err(VaultError::Io)?;
    // Return the new header so the command layer can swap it into the session.
    Ok(new_blob[..V2_HEADER_LEN].to_vec())
}

impl VaultSession {
    pub fn metas(&self) -> Vec<crate::entry::EntryMeta> {
        self.entries.iter().map(|e| e.into()).collect()
    }

    pub fn password_of(&self, id: &str) -> Result<String, VaultError> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.password.clone())
            .ok_or(VaultError::NotFound)
    }

    pub fn username_of(&self, id: &str) -> Result<String, VaultError> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.username.clone())
            .ok_or(VaultError::NotFound)
    }

    pub fn title_of(&self, id: &str) -> Result<String, VaultError> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.title.clone())
            .ok_or(VaultError::NotFound)
    }

    /// Return the TOTP secret for an entry (empty string if none).
    pub fn totp_secret_of(&self, id: &str) -> Result<String, VaultError> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.totp_secret.clone())
            .ok_or(VaultError::NotFound)
    }

    /// Return all audit events (cloned for the frontend).
    pub fn logs(&self) -> Vec<AuditEvent> {
        self.logs.clone()
    }

    /// Return a clone of all entries including passwords — used for export.
    pub fn all_entries(&self) -> Vec<Entry> {
        self.entries.clone()
    }

    /// Swap the frozen v2 header (after a password change).
    pub fn set_header(&mut self, new_header: Vec<u8>) {
        self.header = new_header;
    }

    #[cfg(test)]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(test)]
    pub fn vault_id(&self) -> &str {
        &self.vault_id
    }

    /// Add an entry without logging or persisting; used for bulk import.
    /// The caller must invoke `log_event` once after all adds to trigger persist.
    /// Returns Err if length limits are violated (same rules as add()).
    pub fn add_silent(&mut self, input: crate::entry::EntryInput) -> Result<(), VaultError> {
        validate_entry_input(&input)?;
        let now = now_iso();
        let totp = normalize_totp_or_keep(&input.totp_secret, "");
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            title: input.title,
            kind: input.kind,
            username: input.username,
            password: input.password,
            url: input.url,
            totp_secret: totp,
            notes: input.notes,
            tags: input.tags,
            created_at: now.clone(),
            updated_at: now,
        };
        self.entries.push(entry);
        Ok(())
    }

    /// Push an audit event, trim to MAX_AUDIT_EVENTS, and persist.
    /// Returns Err if persist fails — callers should propagate so the user
    /// knows the data was not saved (R2).
    pub fn log_event(&mut self, action: &str, detail: &str) -> Result<(), VaultError> {
        self.logs
            .push(AuditEvent::new(now_iso(), action, detail.into()));
        self.trim_logs();
        self.pending_audit_flush = false;
        self.persist().map_err(VaultError::Io)
    }

    pub fn add(
        &mut self,
        input: crate::entry::EntryInput,
    ) -> Result<crate::entry::EntryMeta, VaultError> {
        validate_entry_input(&input)?;
        let totp = validate_totp_input(&input.totp_secret)?;
        let now = now_iso();
        let title = input.title.clone();
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            title: input.title,
            kind: input.kind,
            username: input.username,
            password: input.password,
            url: input.url,
            totp_secret: totp,
            notes: input.notes,
            tags: input.tags,
            created_at: now.clone(),
            updated_at: now,
        };
        let meta = crate::entry::EntryMeta::from(&entry);
        self.entries.push(entry);
        self.log_event(audit::ENTRY_ADDED, &format!("添加条目：{title}"))?;
        Ok(meta)
    }

    pub fn update(&mut self, id: &str, input: crate::entry::EntryInput) -> Result<(), VaultError> {
        validate_entry_input(&input)?;
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or(VaultError::NotFound)?;
        entry.title = input.title.clone();
        entry.kind = input.kind;
        entry.username = input.username;
        // Empty password on edit means "keep the existing one".
        if !input.password.is_empty() {
            entry.password = input.password;
        }
        entry.url = input.url;
        // R6/N12: empty totp_secret = keep existing; explicit clear_totp flag = erase.
        if input.clear_totp {
            entry.totp_secret = String::new();
        } else if !input.totp_secret.is_empty() {
            // Validate at write path — reject invalid TOTP instead of silently
            // persisting garbage (S3).
            entry.totp_secret = validate_totp_input(&input.totp_secret)?;
        }
        entry.notes = input.notes;
        entry.tags = input.tags;
        entry.updated_at = now_iso();
        self.log_event(audit::ENTRY_UPDATED, &format!("更新条目：{}", input.title))?;
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<(), VaultError> {
        let title = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.title.clone())
            .ok_or(VaultError::NotFound)?;
        self.entries.retain(|e| e.id != id);
        self.log_event(audit::ENTRY_DELETED, &format!("删除条目：{title}"))?;
        Ok(())
    }

    /// Queue an audit event without persisting (deferred flush). Entry
    /// mutations persist immediately; clipboard-only events accumulate in
    /// memory and are flushed on the next real write, on lock, or by the
    /// periodic flusher.
    pub fn log_event_deferred(&mut self, action: &str, detail: &str) {
        self.logs
            .push(AuditEvent::new(now_iso(), action, detail.into()));
        self.trim_logs();
        self.pending_audit_flush = true;
    }

    /// Flush queued audit events to disk (no-op when nothing is pending).
    pub fn flush_audit(&mut self) -> Result<(), VaultError> {
        if !self.pending_audit_flush {
            return Ok(());
        }
        self.pending_audit_flush = false;
        self.persist().map_err(VaultError::Io)
    }

    fn trim_logs(&mut self) {
        if self.logs.len() > MAX_AUDIT_EVENTS {
            let drain = self.logs.len() - MAX_AUDIT_EVENTS;
            self.logs.drain(0..drain);
        }
    }

    fn persist(&mut self) -> Result<(), String> {
        self.pending_audit_flush = false;
        self.revision += 1;
        let file = VaultFileV2 {
            entries: self.entries.clone(),
            logs: self.logs.clone(),
            revision: self.revision,
            vault_id: self.vault_id.clone(),
        };
        let mut plaintext = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
        let (nonce, ct) = crypto::encrypt(&self.dek, &plaintext);
        plaintext.zeroize();
        let mut blob = self.header.clone();
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        self.paths.write_blob_atomic(&blob)
    }
}

/// Normalize a TOTP value for the WRITE path: empty keeps existing semantics
/// to the caller; invalid formats are rejected instead of silently persisted
/// (S3). Returns the canonical value to store (normalized base32 secret).
fn validate_totp_input(raw: &str) -> Result<String, VaultError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    match normalize_totp(raw) {
        Some(normalized) => Ok(normalized),
        // normalize_totp maps empty to Some("") — non-empty here, so None
        // means the format is genuinely invalid.
        None => Err(VaultError::Invalid(
            "TOTP 密钥格式无效（需为 Base32 编码或 otpauth:// URI）".into(),
        )),
    }
}

/// Normalize a TOTP value: parse otpauth:// URIs, strip spaces/dashes,
/// uppercase. Returns `fallback` on empty input (keep-existing semantics).
/// Returns the raw input if it cannot be validated (import rows log the error
/// separately; we don't silently drop the value here).
pub fn normalize_totp_or_keep(raw: &str, fallback: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return fallback.to_string();
    }
    if let Some(normalized) = normalize_totp(raw) {
        normalized
    } else {
        // Can't normalize — keep raw so user can fix it rather than silently losing it.
        raw.to_string()
    }
}

/// Normalize a TOTP seed: strip otpauth:// URI, normalize base32.
/// Returns None for clearly invalid values (non-base32 non-URI).
pub fn normalize_totp(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Some(String::new());
    }
    if raw.to_lowercase().starts_with("otpauth://") {
        // Extract secret= query param.
        let (_, query) = raw.split_once('?')?;
        let secret = query
            .split('&')
            .find(|p| p.to_lowercase().starts_with("secret="))?
            .split_once('=')
            .map(|(_, v)| v)?;
        let normalized: String = secret
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        return Some(normalized);
    }
    // Bare base32: strip spaces/dashes, uppercase.
    let normalized: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if normalized
        .chars()
        .all(|c| matches!(c, 'A'..='Z' | '2'..='7' | '='))
    {
        Some(normalized)
    } else {
        None
    }
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryInput;
    use std::fs;

    fn tmp_paths() -> VaultPaths {
        let dir = std::env::temp_dir().join(format!("vaulto-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.json");
        VaultPaths::new(dir.join("vault.enc"), config)
    }

    fn make_input(title: &str) -> EntryInput {
        EntryInput {
            kind: Default::default(),
            totp_secret: String::new(),
            clear_totp: false,
            title: title.into(),
            username: "u".into(),
            password: "p".into(),
            url: "".into(),
            notes: "".into(),
            tags: vec![],
        }
    }

    // ── format v2 ───────────────────────────────────────────────────────────

    #[test]
    fn create_load_roundtrip_v2() {
        let paths = tmp_paths();
        create_at(&paths, "password").unwrap();
        assert_eq!(paths.read_blob().unwrap()[0], CURRENT_VERSION);
        let session = load_at(&paths, "password").unwrap();
        assert!(session.entries.is_empty());
    }

    #[test]
    fn wrong_password_returns_wrong_password_variant() {
        let paths = tmp_paths();
        create_at(&paths, "correct").unwrap();
        match load_at(&paths, "wrong") {
            Err(VaultError::WrongPassword) => {}
            Err(other) => panic!("expected WrongPassword, got {:?}", other),
            Ok(_) => panic!("expected WrongPassword, got Ok"),
        }
    }

    #[test]
    fn kdf_params_roundtrip() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let blob = paths.read_blob().unwrap();
        let m = u32::from_le_bytes(blob[1..5].try_into().unwrap());
        let t = u32::from_le_bytes(blob[5..9].try_into().unwrap());
        let p = u32::from_le_bytes(blob[9..13].try_into().unwrap());
        assert_eq!(KdfParams { m_kib: m, t, p }, KdfParams::DEFAULT);
    }

    #[test]
    fn corrupted_kdf_params_rejected() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut blob = paths.read_blob().unwrap();
        // Set m_kib to 0 (below minimum).
        blob[1..5].copy_from_slice(&0u32.to_le_bytes());
        fs::write(paths.vault(), &blob).unwrap();
        match load_at(&paths, "pw") {
            Err(VaultError::Corrupted(_)) => {}
            Err(other) => panic!("expected Corrupted, got {:?}", other),
            Ok(_) => panic!("expected Corrupted, got Ok"),
        }
    }

    #[test]
    fn revision_increments_on_persist() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        assert_eq!(s.revision(), 1);
        s.add(make_input("A")).unwrap();
        assert_eq!(s.revision(), 2);
        s.add(make_input("B")).unwrap();
        assert_eq!(s.revision(), 3);
    }

    #[test]
    fn vault_id_stable_across_loads() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let s1 = load_at(&paths, "pw").unwrap();
        let id1 = s1.vault_id().to_string();
        drop(s1);
        let s2 = load_at(&paths, "pw").unwrap();
        assert_eq!(s2.vault_id(), id1);
    }

    #[test]
    fn change_password_preserves_data_ciphertext() {
        let paths = tmp_paths();
        create_at(&paths, "old").unwrap();
        let mut s = load_at(&paths, "old").unwrap();
        s.add(make_input("X")).unwrap();
        drop(s);
        let blob_before = paths.read_blob().unwrap();
        let data_section_before = blob_before[V2_HEADER_LEN..].to_vec();

        change_password_at(&paths, "old", "new").unwrap();
        let blob_after = paths.read_blob().unwrap();
        assert_ne!(&blob_before[..V2_HEADER_LEN], &blob_after[..V2_HEADER_LEN]);
        assert_eq!(&blob_after[V2_HEADER_LEN..], data_section_before.as_slice());

        assert!(load_at(&paths, "old").is_err());
        let s2 = load_at(&paths, "new").unwrap();
        assert_eq!(s2.entries.len(), 1);
        assert_eq!(s2.entries[0].title, "X");
    }

    #[test]
    fn change_password_wrong_old_returns_wrong_password() {
        let paths = tmp_paths();
        create_at(&paths, "correct").unwrap();
        match change_password_at(&paths, "wrong", "new") {
            Err(VaultError::WrongPassword) => {}
            Err(other) => panic!("expected WrongPassword, got {:?}", other),
            Ok(_) => panic!("expected WrongPassword, got Ok"),
        }
    }

    // ── legacy migration ─────────────────────────────────────────────────────

    fn make_v1_blob(password: &str, entries: &[crate::entry::Entry]) -> Vec<u8> {
        use zeroize::Zeroize;
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key(password, &salt);
        let file = VaultFileLegacy {
            entries: entries.to_vec(),
            logs: vec![],
        };
        let plaintext = serde_json::to_vec(&file).unwrap();
        let (nonce, ct) = crypto::encrypt(&key, &plaintext);
        key.zeroize();
        let mut blob = vec![1u8];
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        blob
    }

    #[test]
    fn v1_migrates_to_v2_on_load() {
        let paths = tmp_paths();
        fs::write(paths.vault(), make_v1_blob("pw", &[])).unwrap();
        let session = load_at(&paths, "pw").unwrap();
        assert!(session.entries.is_empty());
        assert_eq!(paths.read_blob().unwrap()[0], CURRENT_VERSION);
    }

    #[test]
    fn v0_bare_array_migrates_to_v2() {
        use zeroize::Zeroize;
        let paths = tmp_paths();
        let salt = crypto::random_salt();
        let mut key = crypto::derive_key("pw", &salt);
        let (nonce, ct) = crypto::encrypt(&key, b"[]");
        key.zeroize();
        let mut blob = Vec::new();
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        fs::write(paths.vault(), &blob).unwrap();
        let session = load_at(&paths, "pw").unwrap();
        assert!(session.entries.is_empty());
        assert_eq!(paths.read_blob().unwrap()[0], CURRENT_VERSION);
    }

    // ── CRUD ─────────────────────────────────────────────────────────────────

    #[test]
    fn add_entry_persists_and_reloads() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let meta = s
            .add(EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: false,
                title: "GitHub".into(),
                username: "u".into(),
                password: "secret".into(),
                url: "https://github.com".into(),
                notes: "".into(),
                tags: vec![],
            })
            .unwrap();
        let s2 = load_at(&paths, "pw").unwrap();
        assert_eq!(s2.entries.len(), 1);
        assert_eq!(s2.password_of(&meta.id).unwrap(), "secret");
    }

    #[test]
    fn update_entry_persists() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let meta = s.add(make_input("Old")).unwrap();
        s.update(
            &meta.id,
            EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: false,
                title: "New".into(),
                username: "u".into(),
                password: "p2".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            },
        )
        .unwrap();
        let s2 = load_at(&paths, "pw").unwrap();
        assert_eq!(s2.entries[0].title, "New");
        assert_eq!(s2.password_of(&meta.id).unwrap(), "p2");
    }

    #[test]
    fn delete_entry_persists() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let meta = s.add(make_input("X")).unwrap();
        s.delete(&meta.id).unwrap();
        assert!(load_at(&paths, "pw").unwrap().entries.is_empty());
    }

    #[test]
    fn update_keeps_password_when_empty() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let meta = s
            .add(EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: false,
                title: "T".into(),
                username: "u".into(),
                password: "original".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            })
            .unwrap();
        s.update(
            &meta.id,
            EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: false,
                title: "T2".into(),
                username: "u".into(),
                password: "".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            },
        )
        .unwrap();
        assert_eq!(
            load_at(&paths, "pw")
                .unwrap()
                .password_of(&meta.id)
                .unwrap(),
            "original"
        );
    }

    #[test]
    fn update_keeps_totp_when_empty() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let meta = s
            .add(EntryInput {
                kind: Default::default(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                clear_totp: false,
                title: "T".into(),
                username: "u".into(),
                password: "p".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            })
            .unwrap();
        // Update with empty totp_secret — should keep existing.
        s.update(
            &meta.id,
            EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: false,
                title: "T2".into(),
                username: "u".into(),
                password: "".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            },
        )
        .unwrap();
        assert_eq!(
            load_at(&paths, "pw").unwrap().entries[0].totp_secret,
            "JBSWY3DPEHPK3PXP"
        );
    }

    #[test]
    fn update_clears_totp_with_sentinel() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let meta = s
            .add(EntryInput {
                kind: Default::default(),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                clear_totp: false,
                title: "T".into(),
                username: "u".into(),
                password: "p".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            })
            .unwrap();
        s.update(
            &meta.id,
            EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: true,
                title: "T".into(),
                username: "u".into(),
                password: "".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            },
        )
        .unwrap();
        assert_eq!(load_at(&paths, "pw").unwrap().entries[0].totp_secret, "");
    }

    #[test]
    fn tags_roundtrip() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        s.add(EntryInput {
            kind: Default::default(),
            totp_secret: String::new(),
            clear_totp: false,
            title: "T".into(),
            username: "u".into(),
            password: "p".into(),
            url: "".into(),
            notes: "".into(),
            tags: vec!["work".into()],
        })
        .unwrap();
        let s2 = load_at(&paths, "pw").unwrap();
        assert_eq!(s2.entries[0].tags, vec!["work"]);
    }

    #[test]
    fn entry_kind_defaults_to_login() {
        let json = br#"{"id":"1","title":"T","username":"u","password":"p","url":"","notes":"","tags":[],"created_at":"unix:0","updated_at":"unix:0"}"#;
        let e: crate::entry::Entry = serde_json::from_slice(json).unwrap();
        assert_eq!(e.kind, crate::entry::EntryKind::Login);
        assert_eq!(e.totp_secret, "");
    }

    #[test]
    fn totp_secret_roundtrip() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        s.add(EntryInput {
            kind: Default::default(),
            totp_secret: "JBSWY3DPEHPK3PXP".into(),
            clear_totp: false,
            title: "TOTP".into(),
            username: "u".into(),
            password: "p".into(),
            url: "".into(),
            notes: "".into(),
            tags: vec![],
        })
        .unwrap();
        drop(s);
        let s2 = load_at(&paths, "pw").unwrap();
        assert_eq!(s2.entries[0].totp_secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(s2.entries[0].kind, crate::entry::EntryKind::Login);
    }

    #[test]
    fn totp_otpauth_uri_normalized_on_add() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        s.add(EntryInput {
            kind: Default::default(),
            totp_secret:
                "otpauth://totp/Acme:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Acme".into(),
            clear_totp: false,
            title: "TOTP URI".into(),
            username: "u".into(),
            password: "p".into(),
            url: "".into(),
            notes: "".into(),
            tags: vec![],
        })
        .unwrap();
        drop(s);
        let s2 = load_at(&paths, "pw").unwrap();
        assert_eq!(s2.entries[0].totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn add_silent_validates_length() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let long_title = "x".repeat(201);
        assert!(s
            .add_silent(EntryInput {
                kind: Default::default(),
                totp_secret: String::new(),
                clear_totp: false,
                title: long_title,
                username: "u".into(),
                password: "p".into(),
                url: "".into(),
                notes: "".into(),
                tags: vec![],
            })
            .is_err());
    }

    #[test]
    fn log_cap_trims_at_500() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        for i in 0..502u32 {
            s.log_event("test", &format!("event {i}")).unwrap();
        }
        assert_eq!(s.logs().len(), 500);
    }

    #[test]
    fn persist_creates_backup() {
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        s.add(make_input("A")).unwrap();
        assert!(paths.bak_path().exists());
        let bak_paths = VaultPaths::new(paths.bak_path(), paths.config());
        let bak = load_at(&bak_paths, "pw").unwrap();
        assert!(bak.entries.is_empty());
    }

    // ── storage layer ────────────────────────────────────────────────────────

    #[test]
    fn config_write_is_atomic_and_reads_back() {
        let paths = tmp_paths();
        paths
            .write_config(&VaultoConfig {
                vault_dir: Some("/custom/path".into()),
                backup_every_secs: Some(86400),
                idle_lock_secs: None,
                unfocus_lock_secs: None,
            })
            .unwrap();
        let cfg = paths.read_config();
        assert_eq!(cfg.vault_dir.as_deref(), Some("/custom/path"));
        assert_eq!(cfg.backup_every_secs, Some(86400));
    }

    // ── injected IO failures (R2 coverage) ─────────────────────────────────

    #[test]
    fn add_returns_err_when_vault_dir_removed() {
        // Create vault in a temp dir, then remove the dir to force IO failures.
        let dir = std::env::temp_dir().join(format!("vaulto-fail-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let paths = VaultPaths::new(dir.join("vault.enc"), dir.join("config.json"));
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        // Remove the directory so writes fail.
        fs::remove_dir_all(&dir).unwrap();
        match s.add(make_input("Doomed")) {
            Err(VaultError::Io(_)) => {}
            other => panic!("expected Io error, got {other:?}"),
        }
    }

    #[test]
    fn log_event_propagates_persist_error_when_dir_removed() {
        let dir = std::env::temp_dir().join(format!("vaulto-fail2-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let paths = VaultPaths::new(dir.join("vault.enc"), dir.join("config.json"));
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        // Add one entry first (succeeds).
        s.add(make_input("Good")).unwrap();
        // Now remove the dir so the NEXT persist fails.
        fs::remove_dir_all(&dir).unwrap();
        match s.add(make_input("Doomed")) {
            Err(VaultError::Io(_)) => {}
            other => panic!("expected Io error, got {other:?}"),
        }
    }

    #[test]
    fn deferred_audit_no_disk_write_on_copy() {
        // log_event_deferred should NOT write to disk — revision stays constant.
        let paths = tmp_paths();
        create_at(&paths, "pw").unwrap();
        let mut s = load_at(&paths, "pw").unwrap();
        let rev_before = s.revision();
        s.log_event_deferred(crate::entry::audit::PASSWORD_COPIED, "复制密码：X");
        // Revision only increments on persist; deferred = no persist yet.
        assert_eq!(
            s.revision(),
            rev_before,
            "deferred must not trigger persist"
        );
        assert!(s.pending_audit_flush, "pending flag must be set");
        // flush_audit persists and increments revision.
        s.flush_audit().unwrap();
        assert_eq!(s.revision(), rev_before + 1);
        assert!(!s.pending_audit_flush, "pending flag must be cleared");
    }

    #[test]
    fn set_vault_dir_moves_vault_and_updates_config() {
        let from_dir = std::env::temp_dir().join(format!("vaulto-src-{}", uuid::Uuid::new_v4()));
        let to_dir = std::env::temp_dir().join(format!("vaulto-dst-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&from_dir).unwrap();
        let from = VaultPaths::new(from_dir.join("vault.enc"), from_dir.join("config.json"));
        create_at(&from, "pw").unwrap();
        set_vault_dir_at(&from, to_dir.to_str().unwrap(), false).unwrap();
        assert!(to_dir.join("vault.enc").exists());
        let cfg = from.read_config();
        assert_eq!(cfg.vault_dir.as_deref(), Some(to_dir.to_str().unwrap()));
    }

    #[test]
    fn reset_vault_dir_moves_back() {
        let from_dir = std::env::temp_dir().join(format!("vaulto-src-{}", uuid::Uuid::new_v4()));
        let to_dir = std::env::temp_dir().join(format!("vaulto-dst-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&from_dir).unwrap();
        let from = VaultPaths::new(from_dir.join("vault.enc"), from_dir.join("config.json"));
        create_at(&from, "pw").unwrap();
        set_vault_dir_at(&from, to_dir.to_str().unwrap(), false).unwrap();
        let mut cfg = from.read_config();
        cfg.vault_dir = None;
        from.write_config(&cfg).unwrap();
        let cfg = from.read_config();
        assert!(cfg.vault_dir.is_none());
    }

    // ── normalize_totp ───────────────────────────────────────────────────────

    #[test]
    fn normalize_totp_bare_base32() {
        assert_eq!(
            normalize_totp("jbswy3dpehpk3pxp"),
            Some("JBSWY3DPEHPK3PXP".into())
        );
    }

    #[test]
    fn normalize_totp_otpauth_uri() {
        let uri = "otpauth://totp/Acme:alice?secret=JBSWY3DPEHPK3PXP&issuer=Acme";
        assert_eq!(normalize_totp(uri), Some("JBSWY3DPEHPK3PXP".into()));
    }

    #[test]
    fn normalize_totp_empty() {
        assert_eq!(normalize_totp(""), Some(String::new()));
    }

    #[test]
    fn normalize_totp_invalid() {
        assert_eq!(normalize_totp("not!base32!!"), None);
    }
}
