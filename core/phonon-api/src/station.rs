//! A station: one user's place. Its home folder holds the signing key (`signing_key`) and
//! the trusted keys (`trusted_keys.txt`, one "CALLSIGN KEY" per line); its receivers share
//! the memory of unfinished pictures (a later transmission completes them, even after the
//! receiver that heard the first one was closed).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use phonon_core as ic;
use ic::rx::Locked;
use serde::Serialize;

use crate::{invalid, io, state, write_whole, Error, Receiver, Result};

const SIGNING_KEY: &str = "signing_key";
const TRUSTED_KEYS: &str = "trusted_keys.txt";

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

/// What is wrong with the key files, for the Keys screen (nothing: false, no lines, "").
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct KeyProblem {
    /// the file signing_key is there, but there is no key in it
    pub own_key: bool,
    /// the lines (from 1) of trusted_keys.txt that are not keys; the others count
    pub bad_lines: Vec<usize>,
    /// trusted_keys.txt cannot be read: why
    pub error: String,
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
        let s = std::fs::read_to_string(h.join(SIGNING_KEY)).ok().and_then(|t| ic::signing::Signer::parse(&t).ok())?;
        Some(KeyInfo { callsign: s.callsign.clone(), fingerprint: ic::signing::fingerprint(&s.public_key()), line: s.line() })
    }

    /// Make our signing key (once: an existing key file is never replaced, not even one that
    /// cannot be read: it may be mended, its secret exists nowhere else).
    pub fn make_key(&self, callsign: &str) -> Result<KeyInfo> {
        if self.key().is_some() {
            return Err(state("there is a key already"));
        }
        let s = ic::signing::Signer::new(callsign).map_err(invalid)?;
        let path = self.home()?.join(SIGNING_KEY);
        if path.exists() {
            return Err(state("the file signing_key is there, but it cannot be read as a key: move it away first"));
        }
        std::fs::create_dir_all(self.home()?).map_err(io)?;
        write_whole(&path, s.file_text().as_bytes()).map_err(io)?;
        self.key().ok_or_else(|| Error::Io("the key file could not be read back".into()))
    }

    /// The signer of our key.
    pub fn signer(&self) -> Result<ic::signing::Signer> {
        let t = std::fs::read_to_string(self.home()?.join(SIGNING_KEY))
            .map_err(|_| state("no signing key yet: make one first"))?;
        ic::signing::Signer::parse(&t).map_err(Error::Core)
    }

    /// The trusted keys' file: its bytes (none: no such file yet), the keys in it, the numbers
    /// of the lines that are not keys. (Bytes: a comment may be in any encoding.)
    fn ring_file(&self) -> Result<(Vec<u8>, ic::signing::KeyRing, Vec<usize>)> {
        let bytes = match std::fs::read(self.home()?.join(TRUSTED_KEYS)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            r => r.map_err(|e| io(format!("{TRUSTED_KEYS}: {e}")))?,
        };
        let (ring, bad) = ic::signing::KeyRing::read(&String::from_utf8_lossy(&bytes));
        Ok((bytes, ring, bad))
    }

    /// The keys to check a signature with; what cannot be read is told by [`Self::key_problem`].
    fn keyring(&self) -> ic::signing::KeyRing {
        self.ring_file().map(|(_, ring, _)| ring).unwrap_or_default()
    }

    /// What is wrong with the key files, for the Keys screen.
    pub fn key_problem(&self) -> KeyProblem {
        let own_key = self.key().is_none() && self.home().is_ok_and(|h| h.join(SIGNING_KEY).exists());
        match self.ring_file() {
            Ok((_, _, bad_lines)) => KeyProblem { own_key, bad_lines, error: String::new() },
            Err(Error::Io(error)) => KeyProblem { own_key, error, ..Default::default() },
            Err(_) => KeyProblem::default(), // (no home yet: nothing to read)
        }
    }

    /// The trusted keys, by callsign.
    pub fn trusted_keys(&self) -> Vec<KeyInfo> {
        self.keyring().keys.iter().flat_map(|(call, keys)| keys.iter().map(move |k| KeyInfo {
            callsign: call.clone(), fingerprint: ic::signing::fingerprint(k),
            line: format!("{call} {}", ic::signing::key_text(k)) })).collect()
    }

    /// The callsign of this key ("CALLSIGN KEY") when it already has another trusted key: the
    /// shell asks the user before [`Self::trust_another_key`]. None: nothing to ask.
    pub fn key_conflict(&self, line: &str) -> Option<String> {
        self.keyring().conflict(line)
    }

    /// Trust a key ("CALLSIGN KEY"); one already trusted is not written twice. The callsign.
    /// Refused when the callsign has another key: a second key is what someone who uses another
    /// person's callsign would offer (audit a2-3).
    pub fn trust_key(&self, line: &str) -> Result<String> {
        if let Some(call) = self.key_conflict(line) {
            return Err(Error::State(format!("{call} already has another key")));
        }
        self.trust_another_key(line)
    }

    /// The same, also when the callsign already has a key (its owner made a new one, or has two
    /// devices): both are then trusted. Only after the user said so.
    pub fn trust_another_key(&self, line: &str) -> Result<String> {
        use std::io::Write;
        let (bytes, mut ring, _) = self.ring_file()?;
        let before = ring.keys.values().map(|v| v.len()).sum::<usize>();
        let (call, text) = ring.add(line).map_err(invalid)?;
        if ring.keys.values().map(|v| v.len()).sum::<usize>() == before {
            return Ok(call); // already trusted
        }
        let h = self.home()?;
        std::fs::create_dir_all(&h).map_err(io)?;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(h.join(TRUSTED_KEYS)).map_err(io)?;
        // (a line of its own, whatever a person's editor left at the end of the file)
        let new_line = if bytes.last().is_some_and(|&b| b != b'\n') { "\n" } else { "" };
        f.write_all(format!("{new_line}{text}").as_bytes()).map_err(io)?;
        Ok(call)
    }

    /// Remove one trusted key ("CALLSIGN KEY", as trusted_keys gives it): the file's other
    /// lines (comments too) stay as they are. The callsign.
    pub fn untrust_key(&self, line: &str) -> Result<String> {
        let mut one = ic::signing::KeyRing::default();
        let (call, text) = one.add(line).map_err(invalid)?;
        let (old, _, _) = self.ring_file()?;
        let kept: Vec<u8> = old.split_inclusive(|&b| b == b'\n').filter(|l| {
            let l = String::from_utf8_lossy(l);
            let body = l.trim_start_matches('\u{feff}').split('#').next().unwrap().trim();
            // the same key in any spelling of the line (case of the callsign, spaces)
            ic::signing::KeyRing::default().add(body).map_or(true, |(_, t)| t != text)
        }).flatten().copied().collect();
        write_whole(&self.home()?.join(TRUSTED_KEYS), &kept).map_err(io)?;
        Ok(call)
    }

    /// A received signature against the trusted keys, for the receive screen.
    pub fn signature(&self, sig: &ic::signing::Signature) -> SignatureInfo {
        let (st, text) = self.keyring().describe(sig);
        SignatureInfo { status: st.to_string(), text, callsign: sig.callsign.clone(), time: sig.when(),
                        line: format!("{} {}", sig.callsign, ic::signing::key_text(&sig.public_key)) }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// A station in a temporary folder of its own (never the user's keys); the folder goes
    /// with the guard.
    struct Home(PathBuf, Station);

    impl Home {
        fn new(name: &str) -> Home {
            let dir = std::env::temp_dir().join(format!("phonon_keys_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Home(dir.clone(), Station::with_home(dir))
        }

        fn trusted(&self) -> Vec<String> {
            self.1.trusted_keys().into_iter().map(|k| k.callsign).collect()
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn line(call: &str) -> String {
        ic::signing::Signer::new(call).unwrap().line()
    }

    /// Audit a4-5: a trusted_keys.txt as people leave it: no new line at the end, a word
    /// without '#', a letter lost, a BOM, Windows line ends. The good keys still count, a new
    /// one is not glued to the last line, and the bad line is told.
    #[test]
    fn a_bad_line_does_not_lose_the_other_keys() {
        let h = Home::new("ring");
        let file = h.0.join(TRUSTED_KEYS);
        let (one, two, three) = (line("AA1AA"), line("BB2BB"), line("CC3CC"));
        for (text, bad) in [(format!("# my friends\r\n{one}\r\n{two}"), vec![]), (format!("\u{feff}{one}\n{two}"), vec![]),
                            (format!("my friends\n{one}\n{two}"), vec![1]),
                            (format!("{one}\n{}\n{two}", &line("DD4DD")[..30]), vec![2])] {
            std::fs::write(&file, &text).unwrap();
            assert_eq!(h.trusted(), ["AA1AA", "BB2BB"], "{text:?}");
            assert_eq!(h.1.key_problem(), KeyProblem { bad_lines: bad, ..Default::default() });
            assert_eq!(h.1.trust_key(&three).unwrap(), "CC3CC");
            assert_eq!(h.trusted(), ["AA1AA", "BB2BB", "CC3CC"], "{text:?}");
            // removing one leaves the other lines byte for byte
            h.1.untrust_key(&three).unwrap();
            let now = String::from_utf8(std::fs::read(&file).unwrap()).unwrap();
            assert_eq!(now, if text.ends_with('\n') { text } else { text + "\n" });
            h.1.untrust_key(&format!("aa1aa   {}", &one[6..])).unwrap(); // (another spelling of the line)
            assert_eq!(h.trusted(), ["BB2BB"]);
        }
    }

    /// A second key for a callsign is trusted only after the user was asked (audit a2-3).
    #[test]
    fn a_second_key_of_a_callsign_is_asked_about() {
        let h = Home::new("second");
        let (first, second) = (line("AA1AA"), line("AA1AA"));
        h.1.trust_key(&first).unwrap();
        assert_eq!(h.1.key_conflict(&second).as_deref(), Some("AA1AA"));
        assert!(matches!(h.1.trust_key(&second), Err(Error::State(_))));
        assert_eq!(h.trusted(), ["AA1AA"]);
        // the same key again, another callsign, not a key: nothing to ask
        for l in [&first, &line("BB2BB"), "a word"] {
            assert_eq!(h.1.key_conflict(l), None, "{l}");
        }
        assert_eq!(h.1.trust_key(&first).unwrap(), "AA1AA");
        assert_eq!(h.1.trust_another_key(&second).unwrap(), "AA1AA");
        assert_eq!(h.trusted(), ["AA1AA", "AA1AA"]);
    }

    /// Our key's file cut short: said, and never written over (its secret is nowhere else).
    #[test]
    fn a_key_is_never_made_over_an_old_file() {
        let h = Home::new("own");
        assert!(h.1.key_problem() == KeyProblem::default() && h.1.key().is_none());
        h.1.make_key("AA1AA").unwrap();
        assert!(h.1.make_key("BB2BB").is_err());
        let file = h.0.join(SIGNING_KEY);
        let whole = std::fs::read(&file).unwrap();
        for cut in [&whole[..whole.len() - 6], &[]] {
            std::fs::write(&file, cut).unwrap();
            assert!(h.1.key().is_none());
            assert!(h.1.key_problem().own_key);
            let e = h.1.make_key("AA1AA").unwrap_err().to_string();
            assert!(e.contains("signing_key"), "{e}");
            assert_eq!(std::fs::read(&file).unwrap(), cut);
        }
        assert!(std::fs::read_dir(&h.0).unwrap().count() == 1, "a half-written file stayed");
    }
}
