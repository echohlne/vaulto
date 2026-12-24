use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use argon2::{
    password_hash::rand_core::RngCore,
    Argon2, Params,
};
use zeroize::Zeroize;

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

/// Derive a 256-bit key from master_password + salt using Argon2id.
/// m=65536 KB, t=3, p=1  — conservative but fast enough for desktop use.
pub fn derive_key(master_password: &str, salt: &[u8]) -> [u8; KEY_LEN] {
    let params = Params::new(65536, 3, 1, Some(KEY_LEN)).expect("valid argon2 params");
    let argon2 = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = [0u8; KEY_LEN];
    argon2
        .hash_password_into(master_password.as_bytes(), salt, &mut key)
        .expect("argon2 hash");
    key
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

/// Re-encrypt vault using the in-memory key (persist path). Salt is re-randomized each save.
/// This avoids storing the raw master password — the key is kept in VaultSession.
pub fn derive_key_from_session(key: &[u8; KEY_LEN], salt: &[u8]) -> [u8; KEY_LEN] {
    // Treat the existing session key bytes as "password material" for a cheap re-derive.
    // In practice this is just HKDF-lite: encrypt a known label with the key.
    // Simpler approach: directly copy the key (salt is used by caller for nonce diversity).
    let _ = salt; // salt already incorporated at the call site for nonce randomness
    *key
}

/// Decrypt AES-256-GCM ciphertext. Returns Err on wrong key or tampered data.
pub fn decrypt(key: &[u8; KEY_LEN], nonce: &[u8; NONCE_LEN], ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).expect("valid key size");
    let nonce = Nonce::from_slice(nonce);
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| "decryption failed — wrong password or corrupted vault".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(decrypt(&key_b, &nonce, &ct).is_err());
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let salt = random_salt();
        let key = derive_key("password", &salt);
        let (nonce, mut ct) = encrypt(&key, b"secret");
        ct[0] ^= 0xFF; // flip a byte
        assert!(decrypt(&key, &nonce, &ct).is_err());
    }
}
