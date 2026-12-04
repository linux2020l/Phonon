//! Optional passphrase encryption of a whole wrapped file (python/phonon/crypto.py,
//! PROTOCOL 11.2). NOT allowed on amateur bands; off by default.
//!
//! Sealed format (version 1):
//!   0 magic 0x81 | 1 kdf = 1 (Argon2id v1.3) | 2 ops | 3 mem_log2 | 4 salt (16) |
//!   20 nonce (24) | 44 XChaCha20-Poly1305 ciphertext + 16-byte tag (AAD = bytes 0..43)
//!
//! The Python reference runs libsodium (PyNaCl): crypto_pwhash (Argon2id, parallelism 1,
//! memory in bytes) and crypto_aead_xchacha20poly1305_ietf. The RustCrypto crates used
//! here implement the same standards (RFC 9106 Argon2id, the XChaCha20-Poly1305 draft),
//! so a blob sealed on one side opens on the other (python/tests/test_core_checks.py checks
//! both ways against libsodium through PyNaCl). No cryptography of our own.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use unicode_normalization::UnicodeNormalization;

pub const MAGIC: u8 = 0x81;
pub const KDF_ARGON2ID: u8 = 1;
pub const KDF_OPS: u8 = 3;
pub const KDF_MEM_LOG2: u8 = 26;
/// a receiver refuses costs above these: a forged or hostile blob must not make a phone
/// allocate more than the transmitter's own 64 MiB, or run Argon2 for long (C6b: the
/// caps were 16 / 2^28 = 256 MiB until 2026-12-02)
pub const MAX_OPS: u8 = 8;
pub const MAX_MEM_LOG2: u8 = 26;
pub const SALT_SIZE: usize = 16;
pub const NONCE_SIZE: usize = 24;
pub const TAG_SIZE: usize = 16;
pub const HEADER_SIZE: usize = 4 + SALT_SIZE + NONCE_SIZE;
pub const OVERHEAD: usize = HEADER_SIZE + TAG_SIZE;

#[derive(Debug, Clone, PartialEq)]
pub enum CryptoError {
    /// the passphrase is wrong, or the sealed bytes were changed (crypto.WrongPassphrase)
    WrongPassphrase,
    EmptyPassphrase,
    /// not sealed, unknown KDF, refused cost (Python: ValueError -> filedata.BadFile)
    Bad(String),
}

pub fn is_sealed(blob: &[u8]) -> bool {
    blob.first() == Some(&MAGIC)
}

/// Argon2id(NFC(passphrase) as UTF-8, salt): libsodium's crypto_pwhash_argon2id with
/// opslimit = ops, memlimit = 2^mem_log2 bytes (= 2^(mem_log2 - 10) KiB, one lane).
fn key(passphrase: &str, salt: &[u8], ops: u8, mem_log2: u8) -> [u8; 32] {
    let pw: String = passphrase.nfc().collect();
    let params = Params::new(1 << (mem_log2 - 10), ops as u32, 1, Some(32)).expect("cost checked by the caller");
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pw.as_bytes(), salt, &mut out)
        .expect("salt and output sizes are valid");
    out
}

/// A digest of the passphrase that tells two passphrases apart without keeping them
/// (BLAKE2b-256 of a domain label and the NFC form): the app's caches of sealed content (C6a) and of
/// passphrases that did not open something (C6c) hold this, never the passphrase.
pub fn passphrase_digest(passphrase: &str) -> [u8; 32] {
    use blake2::digest::{Update, VariableOutput};
    let pw: String = passphrase.nfc().collect();
    let mut h = blake2::Blake2bVar::new(32).expect("32 is a valid BLAKE2b size");
    h.update(b"phonon passphrase digest");
    h.update(pw.as_bytes());
    let mut out = [0u8; 32];
    h.finalize_variable(&mut out).expect("the output size matches");
    out
}

/// Encrypt with fresh random salt and nonce (seal_with: fixed ones, test vectors only).
pub fn seal(plain: &[u8], passphrase: &str) -> Result<Vec<u8>, CryptoError> {
    let mut salt = [0u8; SALT_SIZE];
    let mut nonce = [0u8; NONCE_SIZE];
    getrandom::getrandom(&mut salt).expect("the system has a random source");
    getrandom::getrandom(&mut nonce).expect("the system has a random source");
    seal_with(plain, passphrase, KDF_OPS, KDF_MEM_LOG2, &salt, &nonce)
}

pub fn seal_with(plain: &[u8], passphrase: &str, ops: u8, mem_log2: u8, salt: &[u8; SALT_SIZE],
                 nonce: &[u8; NONCE_SIZE]) -> Result<Vec<u8>, CryptoError> {
    if passphrase.is_empty() {
        return Err(CryptoError::EmptyPassphrase);
    }
    let mut head = vec![MAGIC, KDF_ARGON2ID, ops, mem_log2];
    head.extend_from_slice(salt);
    head.extend_from_slice(nonce);
    let cipher = XChaCha20Poly1305::new(&key(passphrase, salt, ops, mem_log2).into());
    let ct = cipher.encrypt(XNonce::from_slice(nonce), Payload { msg: plain, aad: &head })
        .expect("encryption of a buffer in memory cannot fail");
    head.extend_from_slice(&ct);
    Ok(head)
}

/// Decrypt a sealed blob (crypto.open_sealed).
pub fn open(blob: &[u8], passphrase: &str) -> Result<Vec<u8>, CryptoError> {
    if blob.len() < OVERHEAD || blob[0] != MAGIC {
        return Err(CryptoError::Bad("not a sealed object".into()));
    }
    let (kdf, ops, mem_log2) = (blob[1], blob[2], blob[3]);
    if kdf != KDF_ARGON2ID {
        return Err(CryptoError::Bad(format!("unknown key derivation {kdf} (update the program)")));
    }
    if !((1..=MAX_OPS).contains(&ops) && (13..=MAX_MEM_LOG2).contains(&mem_log2)) {
        return Err(CryptoError::Bad(format!("refused key derivation cost (ops {ops}, 2^{mem_log2} bytes)")));
    }
    let salt = &blob[4..4 + SALT_SIZE];
    let nonce = &blob[4 + SALT_SIZE..HEADER_SIZE];
    let cipher = XChaCha20Poly1305::new(&key(passphrase, salt, ops, mem_log2).into());
    cipher.decrypt(XNonce::from_slice(nonce), Payload { msg: &blob[HEADER_SIZE..], aad: &blob[..HEADER_SIZE] })
        .map_err(|_| CryptoError::WrongPassphrase)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/test_crypto.py's vector (libsodium via PyNaCl): the same bytes
    #[test]
    fn libsodium_vector() {
        let salt: [u8; 16] = core::array::from_fn(|i| i as u8);
        let nonce: [u8; 24] = core::array::from_fn(|i| 100 + i as u8);
        let s = seal_with(b"Phonon test vector", "Reyni", 1, 13, &salt, &nonce).unwrap();
        let hex: String = s.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "8101010d000102030405060708090a0b0c0d0e0f6465666768696a6b6c6d6e6f707172737475767778797a7b2748bbfc91bb230962704a5acd6a5a536bd24197e3541963005e8558619d4016898e");
    }

    #[test]
    fn round_trip_and_tamper() {
        // the cheapest cost the receiver accepts, so the test is quick
        let s = seal_with(b"hello", "pw", 1, 13, &[7; 16], &[9; 24]).unwrap();
        assert_eq!(s.len(), 5 + OVERHEAD);
        assert_eq!(open(&s, "pw").unwrap(), b"hello");
        assert_eq!(open(&s, "other"), Err(CryptoError::WrongPassphrase));
        let mut t = s.clone();
        t[2] = 2; // the cost is in the AAD
        assert_eq!(open(&t, "pw"), Err(CryptoError::WrongPassphrase));
        let mut t = s.clone();
        t[3] = 40;
        assert!(matches!(open(&t, "pw"), Err(CryptoError::Bad(_))));
        // the receiver's caps (C6b): refused before any key derivation
        for (ops, mem) in [(MAX_OPS + 1, 13), (1, MAX_MEM_LOG2 + 1), (0, 13), (1, 12)] {
            let mut t = s.clone();
            (t[2], t[3]) = (ops, mem);
            assert!(matches!(open(&t, "pw"), Err(CryptoError::Bad(_))), "ops {ops}, mem 2^{mem}");
        }
        // the transmitter's own cost is accepted
        assert!(KDF_OPS <= MAX_OPS && KDF_MEM_LOG2 <= MAX_MEM_LOG2);
    }
}
