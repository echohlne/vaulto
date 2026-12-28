// storage.rs — injectable path + IO layer for the vault file and its config.
//
// Every disk touch (config read/write, vault read/write/backup) goes through
// VaultPaths so tests can point both at temp directories, and so atomic-write
// semantics (tmp + fsync + bak + rename) live in exactly one place.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Serialises every vault-file write. `write_blob_atomic` acquires it
/// internally; callers doing a full read-modify-write (change_password_at)
/// acquire `vault_write_guard()` first and then call
/// `write_blob_atomic_locked` to avoid a re-entrant deadlock (X3).
static VAULT_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Acquire the vault IO write lock. Hold the guard across the whole
/// read-modify-write sequence when re-encrypting the vault (X3).
pub fn vault_write_guard() -> std::sync::MutexGuard<'static, ()> {
    VAULT_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Unencrypted sidecar config. Lives next to the DEFAULT vault directory —
/// never inside the custom directory — so the app can always find it.
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct VaultoConfig {
    pub vault_dir: Option<String>,
    /// Scheduled backup interval in seconds (None / 0 = off).
    /// Allowed values: 86400 (1d), 259200 (3d), 604800 (1w), 2592000 (30d).
    #[serde(default)]
    pub backup_every_secs: Option<u64>,
    /// Idle auto-lock delay in seconds (None = default 300s).
    #[serde(default)]
    pub idle_lock_secs: Option<u64>,
    /// Unfocus auto-lock delay in seconds (None = default 120s; 0 = disabled).
    #[serde(default)]
    pub unfocus_lock_secs: Option<u64>,
}

/// Persisted authentication state — survives restarts so lockout survives a
/// deliberate restart-to-bypass attack (X4). Also holds the pending-native-import
/// flag so a vault replacement is audited even when the app restarts between
/// import and next unlock (Y8).
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct AuthState {
    /// Consecutive failed unlock attempts.
    #[serde(default)]
    pub failed_unlocks: u32,
    /// Epoch-seconds at which the lockout expires (None = not locked out).
    #[serde(default)]
    pub locked_until_secs: Option<u64>,
    /// Set by import_vault_native; flushed as NATIVE_IMPORTED audit on next
    /// successful unlock (Y8). Survives restart.
    #[serde(default)]
    pub pending_native_import: bool,
    /// Set by restore_from_bak; flushed as BAK_RESTORED audit on next
    /// successful unlock (X14). Survives restart.
    #[serde(default)]
    pub pending_bak_restored: bool,
}

fn auth_state_path() -> PathBuf {
    base_dir().join("auth_state.json")
}

fn app_base() -> PathBuf {
    dirs::data_dir()
        .or_else(dirs::home_dir)
        .expect("cannot resolve appdata dir")
}

/// Single source of truth for the default Vaulto data directory.
/// Directory creation is best-effort: if it fails we continue with the path
/// anyway rather than panicking — the caller will get an IO error if the dir
/// is truly unreachable when it tries to use it.
fn base_dir() -> PathBuf {
    let dir = app_base().join("Vaulto");
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("vaulto: could not create data dir {}: {e}", dir.display());
    }
    dir
}

fn default_config_path() -> PathBuf {
    base_dir().join("config.json")
}

fn default_vault_dir() -> PathBuf {
    base_dir()
}

/// The default vault.enc location (used by reset_vault_dir to move a custom
/// vault back home).
pub fn default_vault_file() -> PathBuf {
    default_vault_dir().join("vault.enc")
}

fn read_config_at(path: &Path) -> VaultoConfig {
    if !path.exists() {
        return VaultoConfig::default();
    }
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("vaulto: could not read config ({}): {e}", path.display());
            return VaultoConfig::default();
        }
    };
    match serde_json::from_str(&raw) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("vaulto: config.json is corrupt ({e}), renaming and using defaults");
            // Best-effort: rename the corrupt file so the next write doesn't
            // overwrite it, giving the user a chance to inspect/recover it.
            let corrupt = path.with_extension("json.corrupt");
            if let Err(re) = fs::rename(path, &corrupt) {
                eprintln!("vaulto: could not rename corrupt config: {re}");
            }
            VaultoConfig::default()
        }
    }
}

fn write_config_at(path: &Path, cfg: &VaultoConfig) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(raw.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Injectable bundle of every path the vault layer touches.
/// `vault` points at vault.enc; `config` points at the unencrypted sidecar
/// config.json (which always lives beside the DEFAULT directory, never inside
/// a custom vault directory, so it can always be found).
pub struct VaultPaths {
    vault: PathBuf,
    config: PathBuf,
}

impl VaultPaths {
    /// Read persisted auth state from the sidecar (defaults when absent or
    /// unreadable — throttle state is a protection, not a correctness path).
    pub fn read_auth_state() -> AuthState {
        let path = auth_state_path();
        if !path.exists() {
            return AuthState::default();
        }
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Best-effort persist of auth state (side-channel: lockout persistence).
    pub fn write_auth_state(state: &AuthState) {
        let path = auth_state_path();
        match serde_json::to_string(state) {
            Ok(s) => {
                if let Err(e) = fs::write(&path, s) {
                    eprintln!("vaulto: could not write auth state: {e}");
                }
            }
            Err(e) => eprintln!("vaulto: could not serialize auth state: {e}"),
        }
    }

    /// Paths for tests / explicit injection.
    pub fn new(vault: impl Into<PathBuf>, config: impl Into<PathBuf>) -> Self {
        Self {
            vault: vault.into(),
            config: config.into(),
        }
    }

    /// Resolve the real on-disk locations: read config.json from the default
    /// directory, honouring a custom vault_dir override when one is set and
    /// still reachable (falling back to the default directory otherwise,
    /// preserving the pre-existing behaviour).
    pub fn resolve_default() -> Self {
        let config = default_config_path();
        let cfg = read_config_at(&config);
        let dir = match cfg.vault_dir.filter(|s| !s.is_empty()) {
            Some(custom) if fs::create_dir_all(&custom).is_ok() => PathBuf::from(custom),
            _ => default_vault_dir(),
        };
        Self::new(dir.join("vault.enc"), config)
    }

    pub fn vault(&self) -> &Path {
        &self.vault
    }

    pub fn config(&self) -> &Path {
        &self.config
    }

    pub fn bak_path(&self) -> PathBuf {
        self.vault.with_extension("enc.bak")
    }

    /// Returns Ok(config) if the file is absent (returns defaults) or successfully parsed.
    /// Returns Err(()) if the file EXISTS but could not be read or parsed —
    /// callers MUST NOT proceed with a write that would clobber existing settings.
    pub fn try_read_config(&self) -> Result<VaultoConfig, ()> {
        let path = self.config();
        if !path.exists() {
            return Ok(VaultoConfig::default());
        }
        let text = fs::read_to_string(path).map_err(|e| {
            eprintln!("vaulto: could not read config ({}): {e}", path.display());
        })?;
        serde_json::from_str(&text).map_err(|e| {
            eprintln!("vaulto: config.json is corrupt ({e}), renaming to prevent overwrite");
            let corrupt = path.with_extension("json.corrupt");
            if let Err(re) = fs::rename(path, &corrupt) {
                eprintln!("vaulto: could not rename corrupt config: {re}");
            }
        })
    }

    pub fn read_config(&self) -> VaultoConfig {
        read_config_at(&self.config)
    }

    pub fn write_config(&self, cfg: &VaultoConfig) -> Result<(), String> {
        write_config_at(&self.config, cfg)
    }

    pub fn read_blob(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.vault).map_err(|e| e.to_string())
    }

    /// Atomic vault write without acquiring `VAULT_WRITE_LOCK`.
    /// Only call this when the caller already holds `vault_write_guard()`
    /// (re-entrant acquisition would deadlock).
    pub fn write_blob_atomic_locked(&self, blob: &[u8]) -> Result<(), String> {
        let tmp = self
            .vault
            .with_extension(format!("enc.{}.tmp", std::process::id()));
        let bak = self.bak_path();
        {
            let mut f = fs::File::create(&tmp).map_err(|e| format!("写入临时文件失败：{e}"))?;
            f.write_all(blob)
                .map_err(|e| format!("写入临时文件失败：{e}"))?;
            f.sync_all().map_err(|e| format!("同步临时文件失败：{e}"))?;
        }
        if self.vault.exists() {
            fs::copy(&self.vault, &bak).map_err(|e| format!("写入备份失败：{e}"))?;
        }
        fs::rename(&tmp, &self.vault).map_err(|e| format!("替换密码库文件失败：{e}"))
    }

    /// Atomic vault write, serialised with `VAULT_WRITE_LOCK`.
    pub fn write_blob_atomic(&self, blob: &[u8]) -> Result<(), String> {
        let _guard = vault_write_guard();
        self.write_blob_atomic_locked(blob)
    }

    /// Replace the vault file WITHOUT rolling the current vault into `.bak`.
    /// Used by bak-restore: the snapshot is the recovery source and the
    /// current (possibly corrupt) vault must never clobber it. Still atomic
    /// (tmp + fsync + rename) and serialised with `VAULT_WRITE_LOCK`.
    pub fn write_blob_atomic_keep_bak(&self, blob: &[u8]) -> Result<(), String> {
        let _guard = vault_write_guard();
        let tmp = self
            .vault
            .with_extension(format!("enc.{}.tmp", std::process::id()));
        {
            let mut f = fs::File::create(&tmp).map_err(|e| format!("写入临时文件失败：{e}"))?;
            f.write_all(blob)
                .map_err(|e| format!("写入临时文件失败：{e}"))?;
            f.sync_all().map_err(|e| format!("同步临时文件失败：{e}"))?;
        }
        fs::rename(&tmp, &self.vault).map_err(|e| format!("替换密码库文件失败：{e}"))
    }
}
