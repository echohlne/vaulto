use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use argon2::{password_hash::rand_core::RngCore, Argon2, Params};

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

/// Serialized Argon2id parameters — written into the v2 vault header so the
/// KDF cost can be tuned in the future without invalidating existing files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    pub const DEFAULT: KdfParams = KdfParams {
        m_kib: 65536,
        t: 3,
        p: 1,
    };
}

/// Typed decryption error so callers can distinguish wrong-password from
/// infrastructure failures without substring-matching error messages.
#[derive(Debug)]
pub enum DecryptError {
    /// AEAD tag verification failed — wrong key or tampered ciphertext.
    AuthFailed,
}

impl std::fmt::Display for DecryptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecryptError::AuthFailed => write!(f, "decryption failed — wrong key or tampered data"),
        }
    }
}

fn derive_with_params(
    master_password: &str,
    salt: &[u8],
    kdf: &KdfParams,
) -> Result<[u8; KEY_LEN], String> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(KEY_LEN))
        .map_err(|e| format!("invalid kdf params: {e}"))?;
    let argon2 = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = [0u8; KEY_LEN];
    argon2
        .hash_password_into(master_password.as_bytes(), salt, &mut key)
        .map_err(|e| format!("argon2 hash: {e}"))?;
    Ok(key)
}

/// Generate a random 256-bit data encryption key (DEK).
pub fn random_key() -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut key);
    key
}

/// Derive a 256-bit KEK from master_password + salt using the default params.
/// m=65536 KiB, t=3, p=1 — conservative but fast enough for desktop use.
pub fn derive_key(master_password: &str, salt: &[u8]) -> [u8; KEY_LEN] {
    derive_with_params(master_password, salt, &KdfParams::DEFAULT)
        .expect("default kdf params are valid")
}

/// Derive a 256-bit KEK using header-serialized params (vault format v2).
/// Returns Err if the params are out of safe range (R4 guard).
pub fn derive_key_with_params(
    master_password: &str,
    salt: &[u8],
    kdf: &KdfParams,
) -> Result<[u8; KEY_LEN], String> {
    derive_with_params(master_password, salt, kdf)
}

/// Generate a random salt (16 bytes).
pub fn random_salt() -> [u8; SALT_LEN] {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    salt
}

/// Encrypt plaintext with AES-256-GCM.
/// Returns (nonce [12 bytes], ciphertext+tag).
pub fn encrypt(key: &[u8; KEY_LEN], plaintext: &[u8]) -> ([u8; NONCE_LEN], Vec<u8>) {
    let cipher = Aes256Gcm::new_from_slice(key).expect("valid key size");
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher.encrypt(nonce, plaintext).expect("encrypt");
    (nonce_bytes, ciphertext)
}

/// Decrypt AES-256-GCM ciphertext. Returns typed error on wrong key or tampered data.
pub fn decrypt(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    ciphertext: &[u8],
) -> Result<Vec<u8>, DecryptError> {
    let cipher = Aes256Gcm::new_from_slice(key).expect("valid key size");
    let nonce = Nonce::from_slice(nonce);
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| DecryptError::AuthFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeroize::Zeroize;

    #[test]
    fn roundtrip() {
        let salt = random_salt();
        let mut key = derive_key("correct horse battery staple", &salt);
        let plaintext = b"hello vaulto";
        let (nonce, ct) = encrypt(&key, plaintext);
        let pt = decrypt(&key, &nonce, &ct).unwrap();
        assert_eq!(pt, plaintext);
        key.zeroize();
    }

    #[test]
    fn wrong_password_fails() {
        let salt = random_salt();
        let key_a = derive_key("password-a", &salt);
        let key_b = derive_key("password-b", &salt);
        let (nonce, ct) = encrypt(&key_a, b"secret");
        assert!(matches!(
            decrypt(&key_b, &nonce, &ct),
            Err(DecryptError::AuthFailed)
        ));
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let salt = random_salt();
        let key = derive_key("password", &salt);
        let (nonce, mut ct) = encrypt(&key, b"secret");
        ct[0] ^= 0xFF; // flip a byte
        assert!(matches!(
            decrypt(&key, &nonce, &ct),
            Err(DecryptError::AuthFailed)
        ));
    }

    #[test]
    fn derive_with_params_matches_default() {
        let salt = random_salt();
        let a = derive_key("pw", &salt);
        let b = derive_key_with_params("pw", &salt, &KdfParams::DEFAULT).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn dek_wrap_roundtrip() {
        let kek = random_key();
        let dek = random_key();
        let (nonce, wrapped) = encrypt(&kek, &dek);
        let unwrapped = decrypt(&kek, &nonce, &wrapped).unwrap();
        assert_eq!(unwrapped.as_slice(), &dek[..]);
        assert_eq!(wrapped.len(), KEY_LEN + 16);
    }

    #[test]
    fn invalid_kdf_params_error() {
        let salt = random_salt();
        // m_kib=0 is invalid for argon2
        let bad = KdfParams {
            m_kib: 0,
            t: 1,
            p: 1,
        };
        assert!(derive_key_with_params("pw", &salt, &bad).is_err());
    }
}
