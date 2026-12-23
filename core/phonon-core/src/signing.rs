//! Digital signatures, Ed25519 (PROTOCOL 11.2). Legal on
//! amateur bands: the content stays readable, the signature proves who sent exactly
//! these bytes.
//!
//! Signed format (version 2):
//!   0 magic 0x83 | 1 time (4, Unix seconds, big-endian) | 5 N | 6 callsign (N, A-Z 0-9 / -)
//!   | 6+N public key (32) | 38+N the wrapped file | end-64 signature over every byte before
//!
//! Key file ("CALLSIGN\nbase64(seed)\n") and trusted keys ("CALLSIGN KEY" lines, #
//! comments) are text; reading and writing the files is the caller's job (the core has
//! no I/O): parse / format here. Ed25519 is deterministic, so the same seed signs the
//! same bytes to the same signature as libsodium (the signed vector checks it).

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use blake2::digest::{Update, VariableOutput};
use blake2::Blake2bVar;
use ed25519_dalek::{Signer as _, SigningKey, Verifier, VerifyingKey};
use std::collections::BTreeMap;

pub const MAGIC: u8 = 0x83;
pub const MAX_CALLSIGN: usize = 16;
pub const KEY_SIZE: usize = 32;
pub const SIG_SIZE: usize = 64;
const HEAD: usize = 5;

/// "callsign ...: 1-16 of A-Z 0-9 / -" or the upper-cased, trimmed callsign.
pub fn clean_callsign(callsign: &str) -> Result<String, String> {
    let c = callsign.trim().to_uppercase();
    let ok = (1..=MAX_CALLSIGN).contains(&c.len())
        && c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/' || b == b'-');
    if ok { Ok(c) } else { Err(format!("callsign {callsign:?}: 1-{MAX_CALLSIGN} of A-Z 0-9 / -")) }
}

/// 16 hex digits in 4 groups (BLAKE2b-64 of the key, unkeyed).
pub fn fingerprint(public_key: &[u8]) -> String {
    let mut h = Blake2bVar::new(8).expect("8 is a valid BLAKE2b size");
    h.update(public_key);
    let mut out = [0u8; 8];
    h.finalize_variable(&mut out).expect("buffer has the right size");
    let hex: String = out.iter().map(|b| format!("{b:02X}")).collect();
    (0..4).map(|i| &hex[4 * i..4 * i + 4]).collect::<Vec<_>>().join(" ")
}

pub fn key_text(public_key: &[u8]) -> String {
    B64.encode(public_key)
}

#[derive(Clone)]
pub struct Signer {
    pub callsign: String,
    key: SigningKey,
}

impl Signer {
    /// A new key pair (a random seed from the system).
    pub fn new(callsign: &str) -> Result<Signer, String> {
        let mut seed = [0u8; 32];
        getrandom::getrandom(&mut seed).expect("the system has a random source");
        Ok(Signer { callsign: clean_callsign(callsign)?, key: SigningKey::from_bytes(&seed) })
    }

    pub fn from_seed(callsign: &str, seed: &[u8; 32]) -> Result<Signer, String> {
        Ok(Signer { callsign: clean_callsign(callsign)?, key: SigningKey::from_bytes(seed) })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    /// "CALLSIGN KEY" for a receiver's trusted keys.
    pub fn line(&self) -> String {
        format!("{} {}", self.callsign, key_text(&self.public_key()))
    }

    /// The key file's text.
    pub fn file_text(&self) -> String {
        format!("{}\n{}\n", self.callsign, B64.encode(self.key.to_bytes()))
    }

    /// Signer.load: the key file's text -> Signer.
    pub fn parse(text: &str) -> Result<Signer, String> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        let [call, seed] = parts[..] else { return Err("not a key file".into()) };
        let seed = B64.decode(seed).map_err(|e| e.to_string())?;
        let seed: [u8; 32] = seed.try_into().map_err(|_| "a key seed is 32 bytes".to_string())?;
        Signer::from_seed(call, &seed)
    }
}

pub fn is_signed(blob: &[u8]) -> bool {
    blob.first() == Some(&MAGIC)
}

/// The signed blob of wrapped, signed at `when` (Unix seconds).
pub fn sign(wrapped: &[u8], signer: &Signer, when: u32) -> Vec<u8> {
    let call = signer.callsign.as_bytes();
    let mut body = vec![MAGIC];
    body.extend_from_slice(&when.to_be_bytes());
    body.push(call.len() as u8);
    body.extend_from_slice(call);
    body.extend_from_slice(&signer.public_key());
    body.extend_from_slice(wrapped);
    let sig = signer.key.sign(&body);
    body.extend_from_slice(&sig.to_bytes());
    body
}

/// Where the wrapped file starts inside a signed blob (to peek at its name); None: the blob
/// ends before it says (its first object can be a few bytes).
pub fn inner_offset(blob: &[u8]) -> Option<usize> {
    Some(HEAD + 1 + *blob.get(HEAD)? as usize + KEY_SIZE)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signature {
    pub callsign: String,
    pub public_key: Vec<u8>,
    /// the bytes are exactly what this key signed, and the callsign is one (PROTOCOL 11.2)
    pub valid: bool,
    /// signing time, Unix seconds (sender's clock; signed)
    pub time: u32,
}

impl Signature {
    /// "%Y-%m-%d %H:%M UTC"
    pub fn when(&self) -> String {
        utc_text(self.time as i64)
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.public_key)
    }
}

/// (the wrapped file, its signature), or why it is not a signed blob.
pub fn verify(blob: &[u8]) -> Result<(Vec<u8>, Signature), String> {
    if !is_signed(blob) || blob.len() < HEAD + 2 + KEY_SIZE + SIG_SIZE {
        return Err("not a signed object".into());
    }
    let time = u32::from_be_bytes(blob[1..HEAD].try_into().unwrap());
    let n = blob[HEAD] as usize;
    let c0 = HEAD + 1;
    if !(1..=MAX_CALLSIGN).contains(&n) || blob.len() < c0 + n + KEY_SIZE + SIG_SIZE {
        return Err("damaged signed object".into());
    }
    // (what cannot be seen becomes U+FFFD: shown, never trusted)
    let callsign: String = blob[c0..c0 + n].iter().map(|&b| if b.is_ascii_graphic() { b as char } else { '\u{FFFD}' }).collect();
    // The transmitter signs only a clean callsign. "UR5ABC " with a space looked like UR5ABC on
    // the screen but read "unknown", with the button "Trust this key" (audit a2-3). Not cleaned
    // and accepted: whoever sends it another way is not a Phonon transmitter.
    let is_call = clean_callsign(&callsign).is_ok_and(|c| c == callsign);
    let pk = &blob[c0 + n..c0 + n + KEY_SIZE];
    let (body, sig) = blob.split_at(blob.len() - SIG_SIZE);
    let valid = match VerifyingKey::from_bytes(pk.try_into().unwrap()) {
        Ok(vk) => vk.verify(body, &ed25519_dalek::Signature::from_bytes(sig.try_into().unwrap())).is_ok(),
        Err(_) => false,
    };
    Ok((body[c0 + n + KEY_SIZE..].to_vec(), Signature { callsign, public_key: pk.to_vec(), valid: valid && is_call, time }))
}

/// Trusted keys: callsign -> public keys (KeyRing).
#[derive(Debug, Clone, Default)]
pub struct KeyRing {
    pub keys: BTreeMap<String, Vec<Vec<u8>>>,
}

impl KeyRing {
    /// The trusted keys file's text (a line that does not parse is an error).
    pub fn parse(text: &str) -> Result<KeyRing, String> {
        let mut r = KeyRing::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap().trim();
            if !line.is_empty() {
                r.add(line)?;
            }
        }
        Ok(r)
    }

    /// The same for a file a person may have edited: a line that is not a key is left out, its
    /// number (from 1) told; the other keys count. (One bad line used to lose them all, and
    /// a false key for a known callsign then read "unknown" instead of "mismatch".)
    pub fn read(text: &str) -> (KeyRing, Vec<usize>) {
        let (mut r, mut bad) = (KeyRing::default(), vec![]);
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if !line.is_empty() && r.add(line).is_err() {
                bad.push(i + 1);
            }
        }
        (r, bad)
    }

    /// The callsign of "CALLSIGN KEY" when it already has a key and this is another one: either
    /// its owner has a new key, or somebody else uses the callsign. The user decides.
    pub fn conflict(&self, line: &str) -> Option<String> {
        let mut one = KeyRing::default();
        let (call, _) = one.add(line).ok()?;
        let has = self.keys.get(&call)?;
        (!has.is_empty() && !has.contains(&one.keys[&call][0])).then_some(call)
    }

    /// Add "CALLSIGN KEY"; returns (callsign, the line to append to the file).
    pub fn add(&mut self, line: &str) -> Result<(String, String), String> {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [call, key] = parts[..] else { return Err("expected 'CALLSIGN KEY'".into()) };
        let pk = B64.decode(key).map_err(|e| e.to_string())?;
        if pk.len() != KEY_SIZE {
            return Err("a public key is 32 bytes".into());
        }
        let call = clean_callsign(call)?;
        let line = format!("{call} {}\n", key_text(&pk));
        let known = self.keys.entry(call.clone()).or_default();
        if !known.contains(&pk) {
            known.push(pk);
        }
        Ok((call, line))
    }

    /// "trusted" | "unknown" | "mismatch" | "invalid"
    pub fn status(&self, sig: &Signature) -> &'static str {
        if !sig.valid {
            return "invalid";
        }
        match self.keys.get(&sig.callsign.to_uppercase()) {
            None => "unknown",
            Some(k) if k.is_empty() => "unknown",
            Some(k) => if k.contains(&sig.public_key) { "trusted" } else { "mismatch" },
        }
    }

    /// (status, one line for the user): signing.describe.
    pub fn describe(&self, sig: &Signature) -> (&'static str, String) {
        let st = self.status(sig);
        let (call, fp, when) = (&sig.callsign, sig.fingerprint(), sig.when());
        let text = match st {
            "trusted" => format!("signed by {call} at {when}: valid, trusted key"),
            "unknown" => format!("signed by {call} at {when}: valid, but the key is not in your list (fingerprint {fp})"),
            "mismatch" => format!("signed as {call} at {when} with ANOTHER key than the one you trust: someone else may be using this callsign (fingerprint {fp})"),
            _ => format!("signature INVALID: the content was changed, or the signature is forged (claims {call})"),
        };
        (st, text)
    }
}

/// Unix seconds -> "YYYY-MM-DD HH:MM UTC" (days to a civil date: H. Hinnant's algorithm).
pub fn utc_text(t: i64) -> String {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", secs / 3600, secs % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_verify() {
        let s = Signer::from_seed("ab1cd", &[5; 32]).unwrap();
        let blob = sign(b"wrapped", &s, 1_700_000_000);
        let (inner, sig) = verify(&blob).unwrap();
        assert_eq!(inner, b"wrapped");
        assert!(sig.valid && sig.callsign == "AB1CD");
        let mut bad = blob.clone();
        bad[40] ^= 1;
        assert!(!verify(&bad).unwrap().1.valid);
        let mut ring = KeyRing::parse(&format!("# mine\n{}\n", s.line())).unwrap();
        assert_eq!(ring.status(&sig), "trusted");
        ring.keys.clear();
        assert_eq!(ring.status(&sig), "unknown");
        assert_eq!(Signer::parse(&s.file_text()).unwrap().line(), s.line());
        assert!(clean_callsign("ab cd").is_err());
    }

    /// Audit a2-3: a callsign that only looks like a trusted one ("UR5ABC " with a space) read
    /// "unknown", which offers to trust the key; its key was then stored under the real callsign.
    #[test]
    fn a_callsign_outside_the_alphabet_is_no_signature() {
        let me = Signer::from_seed("UR5ABC", &[5; 32]).unwrap();
        let ring = KeyRing::parse(&me.line()).unwrap();
        let forger = |call: &str| Signer { callsign: call.into(), key: SigningKey::from_bytes(&[6; 32]) };
        for call in ["UR5ABC ", " UR5ABC", "UR5ABC\t", "UR5ABC\n", "UR5ABC\0", "UR5 ABC", "ur5abc", "UR5ABC.", "UR5\u{410}BC"] {
            let (inner, sig) = verify(&sign(b"wrapped", &forger(call), 1)).unwrap();
            assert_eq!((inner.as_slice(), sig.valid, ring.status(&sig)), (&b"wrapped"[..], false, "invalid"), "{call:?}");
            assert!(sig.callsign.chars().all(|c| !c.is_whitespace() && !c.is_control()), "{call:?} not seen on the screen");
        }
        for (call, status) in [("UR5ABC", "mismatch"), ("UR5ABC/P", "unknown"), ("UR5ABC-1", "unknown")] {
            assert_eq!(ring.status(&verify(&sign(b"wrapped", &forger(call), 1)).unwrap().1), status, "{call:?}");
        }
        assert_eq!(ring.conflict(&forger("UR5ABC").line()).as_deref(), Some("UR5ABC"));
        assert!(ring.conflict(&me.line()).is_none() && ring.conflict(&forger("UR5ABD").line()).is_none());
    }

    /// A vector made with libsodium: the same bytes
    #[test]
    fn libsodium_vector() {
        let seed: [u8; 32] = core::array::from_fn(|i| i as u8);
        let s = Signer::from_seed("UR0TEST", &seed).unwrap();
        let blob = sign(b"Phonon signed vector", &s, 1764115200);
        let hex: String = blob.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "8369264300075552305445535403a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b850686f6e6f6e207369676e656420766563746f722ce78e974da035336166b2d162189f867b85bc7885facfdbf2da63eeed773da121e1de5868735f6485051f2936498c51f9f56288a60a9fb4c87dbe4b832b8703");
        assert_eq!(verify(&blob).unwrap().1.when(), "2025-11-26 00:00 UTC");
    }

    #[test]
    fn dates() {
        assert_eq!(utc_text(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_text(1_700_000_000), "2023-11-14 22:13 UTC");
        assert_eq!(utc_text(951_782_400), "2000-02-29 00:00 UTC");
    }
}
