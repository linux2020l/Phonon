//! A station: one user's place. Its home folder holds the signing key (`signing_key`) and
//! the trusted keys (`trusted_keys.txt`, one "CALLSIGN KEY" per line); its receivers share
//! the memory of unfinished pictures (a later transmission completes them, even after the
//! receiver that heard the first one was closed).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use phonon_core as ic;
use ic::rx::Locked;
use serde::Serialize;

use crate::{invalid, io, state, Error, Receiver, Result};

/// A clone is the same station (one more owner, not a copy): its receivers hold one to
/// check a received signature against the station's trusted keys.
#[derive(Clone)]
pub struct Station {
    /// None until the shell sets it (an app learns its folder after starting)
    home: Arc<Mutex<Option<PathBuf>>>,
    memory: Locked<ic::rx::RxMemory>,
}

/// A signing key, ours or a trusted one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeyInfo {
    pub callsign: String,
    pub fingerprint: String,
    /// "CALLSIGN KEY": what another station pastes to trust it
    pub line: String,
}

/// A received signature, checked against the trusted keys.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SignatureInfo {
    /// signing::KeyRing::describe's status: "trusted", "unknown", ...
    pub status: String,
    pub text: String,
    pub callsign: String,
    pub time: String,
    pub line: String,
}

impl Default for Station {
    fn default() -> Self {
        Station::new()
    }
}

impl Station {
    /// A station with no home yet (keys need one: [`Station::set_home`]).
    pub fn new() -> Station {
        Station { home: Arc::new(Mutex::new(None)), memory: Locked::default() }
    }

    pub fn with_home(home: impl Into<PathBuf>) -> Station {
        let s = Station::new();
        s.set_home(home);
        s
    }

    pub fn set_home(&self, home: impl Into<PathBuf>) {
        *self.home.lock().unwrap_or_else(|e| e.into_inner()) = Some(home.into());
    }

    pub fn home(&self) -> Result<PathBuf> {
        self.home.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| state("set_home was not called"))
    }

    /// A new receiver of this station (it shares the station's memory of unfinished pictures).
    pub fn receiver(&self) -> Receiver {
        Receiver::new(self.clone(), self.memory.clone())
    }

    // --- keys -----------------------------------------------------------------------------

    /// Our signing key; None: none made yet (or no home).
    pub fn key(&self) -> Option<KeyInfo> {
        let h = self.home().ok()?;
        let s = std::fs::read_to_string(h.join("signing_key")).ok().and_then(|t| ic::signing::Signer::parse(&t).ok())?;
        Some(KeyInfo { callsign: s.callsign.clone(), fingerprint: ic::signing::fingerprint(&s.public_key()), line: s.line() })
    }

    /// Make our signing key (once: an existing key is never replaced).
    pub fn make_key(&self, callsign: &str) -> Result<KeyInfo> {
        if self.key().is_some() {
            return Err(state("there is a key already"));
        }
        let s = ic::signing::Signer::new(callsign).map_err(invalid)?;
        let h = self.home()?;
        std::fs::create_dir_all(&h).map_err(io)?;
        std::fs::write(h.join("signing_key"), s.file_text()).map_err(io)?;
        self.key().ok_or_else(|| Error::Io("the key file could not be read back".into()))
    }

    /// The signer of our key.
    pub fn signer(&self) -> Result<ic::signing::Signer> {
        let t = std::fs::read_to_string(self.home()?.join("signing_key"))
            .map_err(|_| state("no signing key yet: make one first"))?;
        ic::signing::Signer::parse(&t).map_err(Error::Core)
    }

    fn keyring(&self) -> ic::signing::KeyRing {
        self.home().ok().and_then(|h| std::fs::read_to_string(h.join("trusted_keys.txt")).ok())
            .and_then(|t| ic::signing::KeyRing::parse(&t).ok()).unwrap_or_default()
    }

    /// The trusted keys, by callsign.
    pub fn trusted_keys(&self) -> Vec<KeyInfo> {
        self.keyring().keys.iter().flat_map(|(call, keys)| keys.iter().map(move |k| KeyInfo {
            callsign: call.clone(), fingerprint: ic::signing::fingerprint(k),
            line: format!("{call} {}", ic::signing::key_text(k)) })).collect()
    }

    /// Trust a key ("CALLSIGN KEY"); one already trusted is not written twice. The callsign.
    pub fn trust_key(&self, line: &str) -> Result<String> {
        use std::io::Write;
        let mut ring = self.keyring();
        let before = ring.keys.values().map(|v| v.len()).sum::<usize>();
        let (call, text) = ring.add(line).map_err(invalid)?;
        if ring.keys.values().map(|v| v.len()).sum::<usize>() == before {
            return Ok(call); // already trusted
        }
        let h = self.home()?;
        std::fs::create_dir_all(&h).map_err(io)?;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(h.join("trusted_keys.txt")).map_err(io)?;
        f.write_all(text.as_bytes()).map_err(io)?;
        Ok(call)
    }

    /// Remove one trusted key ("CALLSIGN KEY", as trusted_keys gives it): the file's other
    /// lines (comments too) stay as they are. The callsign.
    pub fn untrust_key(&self, line: &str) -> Result<String> {
        let mut one = ic::signing::KeyRing::default();
        let (call, text) = one.add(line).map_err(invalid)?;
        let path = self.home()?.join("trusted_keys.txt");
        let old = std::fs::read_to_string(&path).map_err(io)?;
        let kept: Vec<&str> = old.lines().filter(|l| {
            let body = l.split('#').next().unwrap().trim();
            // the same key in any spelling of the line (case of the callsign, spaces)
            ic::signing::KeyRing::default().add(body).map_or(true, |(_, t)| t != text)
        }).collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        std::fs::write(&path, out).map_err(io)?;
        Ok(call)
    }

    /// A received signature against the trusted keys, for the receive screen.
    pub fn signature(&self, sig: &ic::signing::Signature) -> SignatureInfo {
        let (st, text) = self.keyring().describe(sig);
        SignatureInfo { status: st.to_string(), text, callsign: sig.callsign.clone(), time: sig.when(),
                        line: format!("{} {}", sig.callsign, ic::signing::key_text(&sig.public_key)) }
    }
}

