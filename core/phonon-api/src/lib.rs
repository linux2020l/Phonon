//! Phonon's API for the shells (DECISIONS I2): what the phone app, the PC app, the Python
//! CLI or a mod do with the core, as typed Rust calls, with no process-wide state.
//!
//! - [`Station`]: one user's place: the home folder (signing key, trusted keys) and the
//!   memory of unfinished pictures that every receiver of the station shares.
//! - [`Transmitter`]: what is being sent (a picture, a file, ...), its build, the signal
//!   read in pieces. A shell may have several (the transmit screen, a queue).
//! - [`Receiver`]: one listening (or file reading) session: audio in, events out.
//! - free functions: the modem table ([`modems`]), picture sizes ([`pictures`]), the
//!   channel test ([`probe`]).
//!
//! [`json`] is the same API by name with JSON arguments and results: what the JNI layer
//! (Kotlin) and phonon-py (the CLI) call. Its result types are the ones here, serialized
//! with serde, so a Kotlin class can be checked against them (DECISIONS I2, option A).
//!
//! What stays out: the platform (file dialogs, the PC's loopback recording, the window
//! caption: phonon-jni), the pixels (decoding photos, WebP: the shells), audio devices.
//!
//! One exception to "no process-wide state": the neural networks ([`nets`]): the core
//! calls the decoder through a process-wide hook (phonon_core::jscc::set_decoder), so the
//! networks loaded are the process's. They are data that does not change once loaded.

pub mod json;
pub mod link;
pub mod modems;
pub mod nets;
pub mod pictures;
pub mod probe;
pub mod receiver;
pub mod spool;
pub mod station;
pub mod transmitter;

mod serde_bytes;

pub use receiver::{Receiver, RxEvent};
pub use station::Station;
pub use transmitter::Transmitter;

/// The audio rate of everything here (PROTOCOL 1).
pub const FS: f64 = 48000.0;
/// "Send more": each round adds this x K new repair symbols per object.
pub const MORE_FRACTION: f64 = 0.3;

/// Why a call failed. The message is for the user as it is ("build first", "unknown modem
/// \"x\""); the kind is for the caller's code.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// the caller's input cannot be used: an unknown modem, a size that does not match,
    /// a malformed key line
    Invalid(String),
    /// the call came in the wrong order or state: "build first", "signal_open first",
    /// the content changed while building
    State(String),
    /// a file could not be read or written
    Io(String),
    /// the core refused: a protocol limit (too large, ...), a failed decode
    Core(String),
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Error::Invalid(m) | Error::State(m) | Error::Io(m) | Error::Core(m) => m,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

/// The core's own errors are text: they are the core refusing.
impl From<String> for Error {
    fn from(m: String) -> Self {
        Error::Core(m)
    }
}

impl From<&str> for Error {
    fn from(m: &str) -> Self {
        Error::Core(m.to_string())
    }
}

impl From<Error> for String {
    fn from(e: Error) -> Self {
        e.message().to_string()
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn invalid(m: impl Into<String>) -> Error {
    Error::Invalid(m.into())
}

fn state(m: impl Into<String>) -> Error {
    Error::State(m.into())
}

fn io(e: impl std::fmt::Display) -> Error {
    Error::Io(e.to_string())
}

/// A file written so that it is never there by halves: under a hidden name beside it (the
/// apps' lists skip a dot in front), then renamed over it. A full disk or a power loss
/// leaves the old file, or none, not a cut one.
fn write_whole(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let part = path.with_file_name(format!(".{name}.part"));
    let written = std::fs::File::create(&part)
        .and_then(|mut f| f.write_all(data).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part); // (the error that matters is the write's)
    }
    written
}

/// 16-bit mono little-endian PCM -> samples.
pub fn pcm16(data: &[u8]) -> Vec<f64> {
    data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0).collect()
}

/// 16-bit stereo PCM, little endian, L R interleaved; "left" / "right" silences the other side.
pub fn pcm16_stereo(x: &[f64], speaker: &str) -> Vec<u8> {
    let (l, r) = (speaker == "both" || speaker == "left", speaker == "both" || speaker == "right");
    let mut out = Vec::with_capacity(x.len() * 4);
    for &v in x {
        let p = phonon_core::wav::pcm16(v).to_le_bytes();
        out.extend_from_slice(if l { &p } else { &[0, 0] });
        out.extend_from_slice(if r { &p } else { &[0, 0] });
    }
    out
}
