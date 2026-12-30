//! The modems and what each of them can do: the one table that says it (DECISIONS H6).
//!
//! Until 2026-12-30 a property was read out of the modem's NAME (`starts_with("air-")`), in ~50 places of the core and the apps: a
//! new modem needed all of them, and one forgotten was no error. Now a name is only a name: a property is asked here, by [`of`] or
//! the short questions below it. The apps get the same rows (phonon-api `modems::properties`).
//!
//! Not here, for each has a table of its own: the ids on air (header::MODEM_IDS), the shapes (ofdm::profile, mfsk::MODEMS,
//! slow::MODES), the transmitter's defaults (tx.rs), the apps' words (phonon-api/make_modem_table.py). The tests below hold them
//! together: a modem in one and not in the other fails.
//!
//! A new modem: a row here, its id or its line in mfsk::MODEMS, its texts in make_modem_table.py.

use crate::header::Kind as Start;

/// How a modem is made, and with it what it can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// fsk4: the four tones, with packets and a header as OFDM
    Fsk4,
    Ofdm,
    /// one codeword a block and no segment header (mfsk.rs)
    Mfsk,
    /// QPSK with every bit sent N times, in M-FSK's frame (slow.rs)
    Repeated,
    /// the line scan: a picture only, no packets (analog.rs)
    Analog,
    /// a neural network's picture: the same (jscc.rs)
    Neural,
}

/// What a modem is made for: the apps' folder. Ultra is also a fact of the signal: 17 kHz up (PROTOCOL 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place { Radio, Close, Ultra }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modem {
    pub name: &'static str,
    pub kind: Kind,
    pub place: Place,
    /// the first part of the name: an OFDM modem's profile (ofdm::profile), of another kind its variant ("" = it has none)
    pub profile: &'static str,
    /// the second part: an uneven modem's main one; a neural modem's network
    pub modulation: &'static str,
    /// the header its segments begin with (PROTOCOL 5.2); narrow at a small width has the robust one (receiver::header_kind). An Mfsk
    /// or Repeated modem sends none of these: there it says only whose offset the receiver takes
    pub start: Start,
    /// a Doppler tone goes with it (PROTOCOL 13; rx_status::has_pilot)
    pub tone: bool,
}

const fn m(name: &'static str, kind: Kind, place: Place, profile: &'static str, modulation: &'static str, start: Start, tone: bool) -> Modem {
    Modem { name, kind, place, profile, modulation, start, tone }
}

use Kind::{Analog, Fsk4, Mfsk, Neural, Ofdm, Repeated};
use Place::{Close, Radio, Ultra};
const TONE: bool = true;
const NO_TONE: bool = false;

/// Every modem a transmission can have.
pub const MODEMS: [Modem; 58] = [
    m("fsk4", Fsk4, Radio, "", "fsk4", Start::Robust, NO_TONE),
    m("narrow-bpsk", Ofdm, Radio, "narrow", "bpsk", Start::Robust, NO_TONE),
    m("narrow-qpsk", Ofdm, Radio, "narrow", "qpsk", Start::Robust, NO_TONE),
    m("narrow-16qam", Ofdm, Radio, "narrow", "16qam", Start::Fast, NO_TONE),
    m("narrow-64qam", Ofdm, Radio, "narrow", "64qam", Start::Fast, NO_TONE),
    m("narrow-256qam", Ofdm, Radio, "narrow", "256qam", Start::Fast, NO_TONE),
    m("narrow-1024qam", Ofdm, Radio, "narrow", "1024qam", Start::Fast, NO_TONE),
    m("narrow-4096qam", Ofdm, Radio, "narrow", "4096qam", Start::Fast, NO_TONE),
    // (room and its variants: the tone's place is left empty, among a room's echoes it leads astray: DECISIONS B36)
    m("room-bpsk", Ofdm, Close, "room", "bpsk", Start::Air, NO_TONE),
    m("room-qpsk", Ofdm, Close, "room", "qpsk", Start::Air, NO_TONE),
    m("room-move-qpsk", Ofdm, Close, "room-move", "qpsk", Start::Air, NO_TONE),
    m("room-move-16qam", Ofdm, Close, "room-move", "16qam", Start::Air, NO_TONE),
    m("room-firm-qpsk", Ofdm, Close, "room-firm", "qpsk", Start::Air, NO_TONE),
    // (its data passes where the short start is lost: DECISIONS B50)
    m("air-bpsk", Ofdm, Close, "air", "bpsk", Start::Air, TONE),
    m("air-qpsk", Ofdm, Close, "air", "qpsk", Start::Short, TONE),
    m("air-16qam", Ofdm, Close, "air", "16qam", Start::Short, TONE),
    m("air-64qam", Ofdm, Close, "air", "64qam", Start::Short, TONE),
    m("air-256qam", Ofdm, Close, "air", "256qam", Start::Short, TONE),
    m("air-1024qam", Ofdm, Close, "air", "1024qam", Start::Short, TONE),
    m("air-1024qam-lo64", Ofdm, Close, "air", "1024qam", Start::Short, TONE),
    m("air-4096qam", Ofdm, Close, "air", "4096qam", Start::Short, TONE),
    m("extreme-4096qam", Ofdm, Close, "extreme", "4096qam", Start::Short, TONE),
    m("extreme-16384qam", Ofdm, Close, "extreme", "16384qam", Start::Short, TONE),
    m("air-analog", Analog, Close, "air", "analog", Start::Air, TONE),
    m("air-jscc-h16-ml", Neural, Close, "air", "h16", Start::Air, TONE),
    m("air-jscc-c16-ml", Neural, Close, "air", "c16", Start::Air, TONE),
    m("ultra-bpsk", Ofdm, Ultra, "ultra", "bpsk", Start::Ultra, TONE),
    m("ultra-qpsk", Ofdm, Ultra, "ultra", "qpsk", Start::Ultra, TONE),
    m("ultra-16qam", Ofdm, Ultra, "ultra", "16qam", Start::Ultra, TONE),
    m("ultra-64qam", Ofdm, Ultra, "ultra", "64qam", Start::Ultra, TONE),
    m("ultra-256qam", Ofdm, Ultra, "ultra", "256qam", Start::Ultra, TONE),
    m("ultra-1024qam", Ofdm, Ultra, "ultra", "1024qam", Start::Ultra, TONE),
    m("ultra-4096qam", Ofdm, Ultra, "ultra", "4096qam", Start::Ultra, TONE),
    m("ultra-room-bpsk", Ofdm, Ultra, "ultra-room", "bpsk", Start::Ultra, TONE),
    m("ultra-room-qpsk", Ofdm, Ultra, "ultra-room", "qpsk", Start::Ultra, TONE),
    m("ultra-room-16qam", Ofdm, Ultra, "ultra-room", "16qam", Start::Ultra, TONE),
    m("ultra-room-64qam", Ofdm, Ultra, "ultra-room", "64qam", Start::Ultra, TONE),
    m("ultra-room-256qam", Ofdm, Ultra, "ultra-room", "256qam", Start::Ultra, TONE),
    m("ultra-room-1024qam", Ofdm, Ultra, "ultra-room", "1024qam", Start::Ultra, TONE),
    m("ultra-room-4096qam", Ofdm, Ultra, "ultra-room", "4096qam", Start::Ultra, TONE),
    m("ultra-move-bpsk", Ofdm, Ultra, "ultra-move", "bpsk", Start::Ultra, NO_TONE),
    m("fsk16", Mfsk, Radio, "", "fsk16", Start::Robust, NO_TONE),
    m("fsk64", Mfsk, Radio, "", "fsk64", Start::Robust, NO_TONE),
    m("fsk256", Mfsk, Radio, "", "fsk256", Start::Robust, NO_TONE),
    m("room-fsk64", Mfsk, Close, "room", "fsk64", Start::Air, NO_TONE),
    m("room-fsk256", Mfsk, Close, "room", "fsk256", Start::Air, NO_TONE),
    m("ultra-fsk64", Mfsk, Ultra, "ultra", "fsk64", Start::Robust, NO_TONE),
    m("ultra-fsk256", Mfsk, Ultra, "ultra", "fsk256", Start::Robust, NO_TONE),
    m("ultra-room-fsk16", Mfsk, Ultra, "ultra-room", "fsk16", Start::Robust, NO_TONE),
    m("ultra-room-fsk64", Mfsk, Ultra, "ultra-room", "fsk64", Start::Robust, NO_TONE),
    m("room-qpsk-x3", Repeated, Close, "room", "qpsk", Start::Robust, NO_TONE),
    m("room-qpsk-x6", Repeated, Close, "room", "qpsk", Start::Robust, NO_TONE),
    m("room-qpsk-x11", Repeated, Close, "room", "qpsk", Start::Robust, NO_TONE),
    m("room-qpsk-x23", Repeated, Close, "room", "qpsk", Start::Robust, NO_TONE),
    m("ultra-qpsk-x3", Repeated, Ultra, "ultra", "qpsk", Start::Robust, TONE),
    m("ultra-qpsk-x5", Repeated, Ultra, "ultra", "qpsk", Start::Robust, TONE),
    m("ultra-qpsk-x11", Repeated, Ultra, "ultra", "qpsk", Start::Robust, TONE),
    m("ultra-qpsk-x21", Repeated, Ultra, "ultra", "qpsk", Start::Robust, TONE),
];

/// What only a frame of the two-way link is sent in (link.rs): names for the log and the lamps, not modems anybody chooses.
pub const FRAMES: [Modem; 3] = [
    m("room-fsk16", Mfsk, Close, "room", "fsk16", Start::Air, NO_TONE),
    m("room-qpsk-x7", Repeated, Close, "room", "qpsk", Start::Air, NO_TONE),
    m("ultra-qpsk-x7", Repeated, Ultra, "ultra", "qpsk", Start::Ultra, TONE),
];

/// A modem's row; narrow at another width ("narrow-16qam@4.2") has narrow's. None: a name this core does not know.
pub fn of(name: &str) -> Option<&'static Modem> {
    let name = name.split('@').next().unwrap_or(name);
    MODEMS.iter().chain(&FRAMES).find(|m| m.name == name)
}

/// The profile ("" = none, or an unknown modem).
pub fn profile(name: &str) -> &'static str {
    of(name).map_or("", |m| m.profile)
}

/// An OFDM modem's modulation; of any other the name itself, which is the name of no modulation.
pub fn modulation(name: &str) -> &str {
    of(name).filter(|m| m.kind == Ofdm).map_or(name, |m| m.modulation)
}

/// 16 points and more: the error correction that goes with them is 2/3, not 1/2.
pub fn is_dense(name: &str) -> bool {
    of(name).is_some_and(|m| m.kind == Ofdm && !matches!(m.modulation, "bpsk" | "qpsk"))
}

/// Near ultrasound: made low and sent 17 kHz up (PROTOCOL 13).
pub fn is_ultra(name: &str) -> bool {
    of(name).is_some_and(|m| m.place == Ultra)
}

/// The radio's profile, at any width.
pub fn is_narrow(name: &str) -> bool {
    profile(name) == "narrow"
}

/// The modems for a channel without an echo (PROTOCOL 3.2, 5.1, DECISIONS B45): one segment, deeper blocks.
pub fn is_extreme(name: &str) -> bool {
    profile(name) == "extreme"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The other tables name the same modems, each of the kind this one says.
    #[test]
    fn the_tables_agree() {
        let names = |of: &[Kind]| { let mut v: Vec<&str> = MODEMS.iter().filter(|m| of.contains(&m.kind)).map(|m| m.name).collect(); v.sort(); v };
        let sorted = |mut v: Vec<&'static str>| { v.sort(); v };
        assert_eq!(names(&[Fsk4, Ofdm, Analog, Neural]), sorted(crate::header::MODEM_IDS.iter().flatten().copied().collect()));
        assert_eq!(names(&[Mfsk, Repeated]), sorted(crate::mfsk::MODEMS.iter().map(|m| m.0).collect()));
        assert_eq!(names(&[Repeated]), sorted(crate::slow::MODES.iter().map(|m| m.name).collect()));
        assert_eq!(names(&[Neural]), sorted(crate::jscc::MODEMS.iter().map(|m| m.0).collect()));
        assert_eq!(names(&[Analog]), [crate::analog::MODEM]);
        for f in &crate::slow::FRAMES {
            assert!(FRAMES.iter().any(|m| m.name == f.name && m.kind == Repeated && (m.place == Ultra) == f.ultra), "{}", f.name);
        }
        let mut all: Vec<&str> = MODEMS.iter().chain(&FRAMES).map(|m| m.name).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), MODEMS.len() + FRAMES.len(), "a name twice");
    }

    /// A row says what its name does: the profile and the modulation the signal is made with.
    #[test]
    fn a_row_says_what_its_name_does() {
        for m in &MODEMS {
            assert_eq!(crate::ofdm::OfdmModem::by_name(m.name).is_some(), m.kind == Ofdm, "{}", m.name);
            if m.kind != Ofdm { continue; }
            let made = crate::ofdm::uneven(m.name).map(|(p, md, _)| (p, md)).or_else(|| crate::ofdm::split_name(m.name));
            assert_eq!(made, Some((m.profile, m.modulation)), "{}", m.name);
            assert_eq!(m.place == Ultra, m.profile.starts_with("ultra"), "{}", m.name);
            assert_eq!(m.place == Radio, m.profile == "narrow", "{}", m.name);
        }
        assert_eq!(of("narrow-16qam@4.2").map(|m| m.name), Some("narrow-16qam"));
        assert_eq!((of("nothing"), of("")), (None, None));
    }
}
