//! Segment header (PROTOCOL 5): 24 bytes, CRC-16, shortened
//! RS(40, 24), sent in one of three kinds (robust 4-FSK with hopping, fast narrow BPSK,
//! air: air BPSK with 29 copies). This file: the fields, encode / decode with the receiver
//! limits, the modem and FEC id tables, and the TRANSMITTER of the kinds.

use crate::crc::crc16_ccitt;
use crate::ofdm::OfdmModem;
use crate::rs;
use crate::signals::{fsk_modulate, FskParams};

pub const VERSION: u8 = 8;
pub const HEADER_PARITY: usize = 16;
pub const PAYLOAD_SIZE: usize = 24;
pub const CODED_SIZE: usize = PAYLOAD_SIZE + HEADER_PARITY; // 40 bytes on air
pub const MAX_SIDE: u32 = 8192;
pub const MAX_PIXELS: u64 = 1 << 25;

/// Modem ids (on air: append only; None = retired, PROTOCOL 5.1 / 16).
pub const MODEM_IDS: [Option<&str>; 45] = [
    Some("fsk4"),
    Some("narrow-bpsk"), Some("narrow-qpsk"), Some("narrow-16qam"),
    None, None, None, // acoustic-* (retired)
    None, None, None, // wide-* (retired)
    Some("room-bpsk"), Some("room-qpsk"), Some("room-16qam"),
    Some("air-bpsk"), Some("air-qpsk"), Some("air-16qam"),
    None, Some("air-64qam"),
    None, None, // narrow-analog, the DCT air-analog (retired; the name now = the line scan, 2026-11-29)
    Some("air-256qam"), Some("air-1024qam"),
    Some("air-4096qam"),
    Some("ultra-bpsk"), Some("ultra-qpsk"), Some("ultra-16qam"),
    Some("ultra-64qam"), Some("ultra-256qam"),
    Some("air-analog"),
    Some("air-1024qam-lo64"),
    Some("air-jscc-c16-ml"), Some("air-jscc-h16-ml"), // neural pictures (jscc.rs, E27, 2026-11-29)
    // every profile with every modulation (the author 2026-12-10, DECISIONS B15): narrow-16qam
    // passed every time through two FRS handhelds (HARDWARE_TESTS run 23)
    Some("narrow-64qam"), Some("narrow-256qam"), Some("narrow-1024qam"), Some("narrow-4096qam"),
    Some("room-64qam"), Some("room-256qam"), Some("room-1024qam"), Some("room-4096qam"),
    Some("ultra-1024qam"), Some("ultra-4096qam"),
    // ultra for a room's long echo (DECISIONS B24, 2026-12-22)
    Some("ultra-room-bpsk"), Some("ultra-room-qpsk"), Some("ultra-room-16qam"),
];
/// FEC ids (on air: append only; None = retired). 0 was packet Reed-Solomon, removed
/// 2026-12-10 (DECISIONS D1, DESIGN E38: LDPC never worse at the same rate). 1-3: the
/// first, regular LDPC codes (received only since 2026-12-10, until the format freeze);
/// 4-6: the 5G NR codes (DECISIONS D1, DESIGN E39), what the transmitter sends.
pub const FEC_IDS: [Option<&str>; 7] = [None, Some("ldpc-reg"), Some("ldpc23-reg"), Some("ldpc12-reg"),
                                        Some("ldpc"), Some("ldpc23"), Some("ldpc12")];

/// How the objects form the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Layout {
    pub mode: u8,
    pub width: u16,
    pub height: u16,
    pub cols: u8,
    pub rows: u8,
}

impl Layout {
    /// Why a receiver would refuse this layout ([`check_layout`]), so nobody sends it (PROTOCOL
    /// 16.3); None: fine.
    pub fn problem(&self) -> Option<String> {
        // 4 bits each on air: 15 x 17 tiles went out as 15 x 1 without a word
        if self.cols > 15 || self.rows > 15 {
            return Some(format!("{} x {} tiles (at most 15 x 15)", self.cols, self.rows));
        }
        match check_layout(self.mode, self.width, self.height, (self.cols << 4) | self.rows) {
            Ok(_) => None,
            Err(LayoutError::Newer(m)) => Some(format!("unknown picture layout {m}")),
            Err(LayoutError::Bad(why)) => Some(why),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub modem: String,
    pub fec: String,
    pub depth: u8,
    pub n_blocks: u8,
    pub first_block: u16,
    pub image_id: u16,
    pub layout: Layout,
    pub total_blocks: u16,
    pub postamble: bool,
    pub round: u8,
    /// redundancy version 0..3 of the codewords (PROTOCOL 7.2, DECISIONS D5): 0 = the
    /// transmission itself; a repeat may send 1..3 (other bits of the same code)
    pub rv: u8,
}

/// Why a layout from a header is refused ("" = fine).
pub fn layout_problem(mode: u8, width: u32, height: u32) -> String {
    if mode == 1 || mode == 2 || mode == 4 || mode == 5 {
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return format!("picture size {width} x {height} outside 1..{MAX_SIDE}");
        }
        if width as u64 * height as u64 > MAX_PIXELS {
            return format!("picture of {} pixels (at most {MAX_PIXELS})", width as u64 * height as u64);
        }
    }
    if mode == 3 && !((1..=255).contains(&width) && height == 0) {
        return format!("file of {width} objects");
    }
    String::new()
}

/// Why the layout fields of a header or of an M-FSK description are refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// a layout added after this receiver ("update the app", PROTOCOL 16.2)
    Newer(u8),
    Bad(String),
}

/// The layout fields as they came -> the layout: the one check for a header (PROTOCOL 5.1) and
/// for an M-FSK description (19.3), so that nothing after it has to doubt a size, a number of
/// objects or strips. A grid half of 0 reads as 1 (layouts 0-3); a stream's halves are 1..15,
/// with strips that fit the height (10.1).
pub fn check_layout(mode: u8, width: u16, height: u16, grid: u8) -> Result<Layout, LayoutError> {
    if mode > MAX_LAYOUT {
        return Err(LayoutError::Newer(mode));
    }
    let problem = layout_problem(mode, width as u32, height as u32);
    if !problem.is_empty() {
        return Err(LayoutError::Bad(problem));
    }
    let (cols, rows) = (grid >> 4, grid & 15);
    if crate::picture::is_stream(mode) && (cols == 0 || !crate::av1_picture::strips_valid(height as usize, rows as usize)) {
        return Err(LayoutError::Bad(format!("{rows} strips in {cols} objects do not fit {height} rows")));
    }
    Ok(Layout { mode, width, height, cols: cols.max(1), rows: rows.max(1) })
}

/// 40 coded bytes. Err: a modem or FEC name not in the tables, or fields every receiver refuses
/// (PROTOCOL 5.1, 16.3): a transmitter does not send what nobody can read (audit a3-4).
pub fn encode(h: &Header) -> Result<Vec<u8>, String> {
    if let Some(why) = h.layout.problem() {
        return Err(why);
    }
    if crate::analog::is_analog(&h.modem) && h.layout.mode != crate::picture::LAYOUT_IMAGE {
        return Err(format!("{} carries one picture, not layout {}", h.modem, h.layout.mode));
    }
    // only the 5G NR codes have redundancy versions (the regular ones send rv 0)
    if h.rv > 3 || (h.rv != 0 && crate::ldpc::full_of(&h.fec).is_none()) {
        return Err(format!("redundancy version {} with {}", h.rv, h.fec));
    }
    let end = h.first_block as u32 + h.n_blocks as u32;
    if h.depth == 0 || (h.total_blocks != 0 && end > h.total_blocks as u32) {
        return Err(format!("blocks up to {end} of {}, depth {}", h.total_blocks, h.depth));
    }
    pack(h)
}

/// The 40 coded bytes of any fields, also of a header [`encode`] refuses: what anybody can send
/// (the receiver's tests). Our own transmitters call `encode`.
pub fn pack(h: &Header) -> Result<Vec<u8>, String> {
    let base = h.modem.as_str();
    let modem_id = MODEM_IDS.iter().position(|m| *m == Some(base)).ok_or(format!("unknown modem {base:?}"))?;
    let fec_id = FEC_IDS.iter().position(|f| *f == Some(h.fec.as_str())).ok_or(format!("unknown FEC {:?}", h.fec))?;
    let l = &h.layout;
    let mut f = Vec::with_capacity(PAYLOAD_SIZE);
    // byte 3: the redundancy version (since 2026-12-12; the RS parity until 2026-12-10)
    f.extend_from_slice(&[VERSION, modem_id as u8, fec_id as u8, h.rv, h.depth, h.n_blocks]);
    f.extend_from_slice(&h.first_block.to_be_bytes());
    f.extend_from_slice(&h.image_id.to_be_bytes());
    f.push(l.mode);
    f.extend_from_slice(&l.width.to_be_bytes());
    f.extend_from_slice(&l.height.to_be_bytes());
    f.push((l.cols << 4) | l.rows);
    // bytes 16, 17: the custom band until 2026-12-10 (DECISIONS B8, superseded), now 0
    f.extend_from_slice(&[0, 0]);
    f.extend_from_slice(&h.total_blocks.to_be_bytes());
    f.extend_from_slice(&[h.postamble as u8, h.round]);
    let crc = crc16_ccitt(&f, 0xFFFF);
    f.extend_from_slice(&crc.to_be_bytes());
    Ok(rs::encode(&f, HEADER_PARITY).expect("40 bytes fit"))
}

/// What decoding found besides the header: a sound header of a NEWER version, or one
/// with an unknown modem id or picture layout ("update the program" instead of "not
/// decoded", PROTOCOL 16.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Newer {
    Version(u8),
    ModemId(u8),
    Layout(u8),
}

/// The highest layout mode this receiver knows (0..=5, PROTOCOL 10).
const MAX_LAYOUT: u8 = 5;

fn decode_with(coded: &[u8], erasures: Option<&[usize]>, newer: &mut Vec<Newer>) -> Option<Header> {
    let (payload, _) = rs::decode(coded, HEADER_PARITY, erasures)?;
    let (fields, crc) = payload.split_at(PAYLOAD_SIZE - 2);
    if u16::from_be_bytes([crc[0], crc[1]]) != crc16_ccitt(fields, 0xFFFF) {
        return None;
    }
    let u16_at = |i: usize| u16::from_be_bytes([fields[i], fields[i + 1]]);
    let (version, modem_id, fec_id, rv, depth, n_blocks) =
        (fields[0], fields[1], fields[2], fields[3], fields[4], fields[5]);
    let (first_block, image_id) = (u16_at(6), u16_at(8));
    let (mode, width, height, grid) = (fields[10], u16_at(11), u16_at(13), fields[15]);
    let (lo, hi, total, flags, rnd) = (fields[16], fields[17], u16_at(18), fields[20], fields[21]);
    if version > VERSION {
        newer.push(Newer::Version(version));
    }
    let fec = FEC_IDS.get(fec_id as usize).copied().flatten();
    if version == VERSION && modem_id as usize >= MODEM_IDS.len() && fec.is_some()
        && depth != 0 && rv <= 3 && mode <= MAX_LAYOUT {
        newer.push(Newer::ModemId(modem_id));
    }
    // the same for a layout added after this receiver (RX-29 was silent on layout 5): all
    // else in the header is right, only the mode is unknown. (The reserved bytes must be 0
    // too, so random bytes that passed RS and CRC are not taken for a newer sender.)
    if version == VERSION && (modem_id as usize) < MODEM_IDS.len() && fec.is_some()
        && depth != 0 && rv <= 3 && lo == 0 && hi == 0 && mode > MAX_LAYOUT {
        newer.push(Newer::Layout(mode));
    }
    // a retired FEC id (0, packet RS), rv > 3 or rv != 0 with a code that has no
    // redundancy versions (the regular ones), a reserved byte other than 0: garbage (PROTOCOL 5.1)
    let has_rv = fec.is_some_and(|f| crate::ldpc::full_of(f).is_some());
    if version != VERSION || modem_id as usize >= MODEM_IDS.len() || fec.is_none()
        || depth == 0 || rv > 3 || (rv != 0 && !has_rv)
        // the old custom-band bytes must be 0: anything else is garbage (PROTOCOL 5.2)
        || lo != 0 || hi != 0 {
        return None;
    }
    if total != 0 && first_block as u32 + n_blocks as u32 > total as u32 {
        return None;
    }
    let modem = MODEM_IDS[modem_id as usize]?.to_string();
    let layout = check_layout(mode, width, height, grid).ok()?;
    // an analog or neural body is one picture (PROTOCOL 12); as another layout its size would not
    // have been checked: 0 x 0 stopped the receiver (audit a2-2)
    if crate::analog::is_analog(&modem) && mode != crate::picture::LAYOUT_IMAGE {
        return None;
    }
    Some(Header { modem, fec: fec?.to_string(), depth, n_blocks,
                  first_block, image_id, layout, total_blocks: total, postamble: flags & 1 == 1,
                  round: rnd, rv })
}

/// RS decode, CRC and field checks. Weak bytes (quality < 0.4) are tried as erasures
/// first, then only the HEADER_PARITY / 2 weakest, then none.
pub fn decode(coded: &[u8], quality: Option<&[f64]>, newer: &mut Vec<Newer>) -> Option<Header> {
    let mut tries: Vec<Option<Vec<usize>>> = vec![None];
    if let Some(q) = quality {
        let weak: Vec<usize> = (0..q.len()).filter(|&i| q[i] < 0.4).collect();
        let mut by_q = weak.clone();
        by_q.sort_by(|&a, &b| q[a].total_cmp(&q[b])); // weakest first (stable)
        let mut weakest: Vec<usize> = by_q.into_iter().take(HEADER_PARITY / 2).collect();
        weakest.sort();
        tries = vec![Some(weak), Some(weakest), None];
    }
    for e in &tries {
        if let Some(h) = decode_with(coded, e.as_deref(), newer) {
            return Some(h);
        }
    }
    None
}

/// The header's kind on air (the preamble's blip says which follows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 4-FSK, 62.5 baud, frequency hopping (2.56 s)
    Robust,
    /// narrow-bpsk, 5 OFDM symbols (0.24 s)
    Fast,
    /// air-bpsk, 8 symbols, the 40 bytes 29 times (0.8 s; header v8)
    Air,
}

pub const AIR_HEADER_SYMBOLS: usize = 8;

fn air_modem() -> OfdmModem {
    OfdmModem::by_name("air-bpsk").expect("air-bpsk").unturned()
}

/// (modem, block bytes, copies) of the air kind.
fn air() -> (OfdmModem, usize, usize) {
    let m = air_modem();
    let n_bytes = AIR_HEADER_SYMBOLS * m.row_bits[0] / 8;
    (m, n_bytes, n_bytes / CODED_SIZE)
}

/// 40 coded bytes (a header or analog's meta frame) in header kind `kind`.
pub fn modulate_coded(coded: &[u8], kind: Kind) -> Vec<f64> {
    match kind {
        Kind::Robust => fsk_modulate(coded, &FskParams::header()),
        Kind::Fast => OfdmModem::by_name("narrow-bpsk").expect("narrow-bpsk").unturned().modulate_block(coded),
        Kind::Air => {
            let (m, n_bytes, copies) = air();
            let mut block: Vec<u8> = coded.repeat(copies);
            block.resize(n_bytes, 0);
            m.modulate_block(&block)
        }
    }
}

/// The 40 bytes of the air kind's block, repeated, zero-padded (for the vector).
pub fn air_block(coded: &[u8]) -> Vec<u8> {
    let (_, n_bytes, copies) = air();
    let mut block = coded.repeat(copies);
    block.resize(n_bytes, 0);
    block
}

pub fn n_samples(kind: Kind) -> usize {
    match kind {
        Kind::Robust => FskParams::header().samples_for_bytes(CODED_SIZE),
        Kind::Fast => OfdmModem::by_name("narrow-bpsk").unwrap().unturned().samples_for_bytes(CODED_SIZE),
        Kind::Air => {
            let (m, n_bytes, _) = air();
            m.samples_for_bytes(n_bytes)
        }
    }
}

pub fn modulate(h: &Header, kind: Kind) -> Result<Vec<f64>, String> {
    Ok(modulate_coded(&encode(h)?, kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Header {
        Header { modem: "narrow-qpsk".into(), fec: "ldpc23".into(), depth: 24,
                 n_blocks: 7, first_block: 14, image_id: 0xBEEF,
                 layout: Layout { mode: 2, width: 320, height: 240, cols: 2, rows: 3 },
                 total_blocks: 30, postamble: true, round: 2, rv: 3 }
    }

    /// A header with a right CRC but impossible numbers (blocks after the end, a picture of no
    /// or too many pixels, a file of no parts) is refused: they size the receiver's memory. The
    /// transmitter refuses to send exactly those (audit a3-4).
    #[test]
    fn impossible_headers_refused() {
        let seen = |h: &Header| {
            let read = decode(&pack(h).unwrap(), None, &mut vec![]).is_some();
            assert_eq!(encode(h).is_ok(), read, "sent = received: {h:?}");
            read
        };
        let with = |f: &dyn Fn(&mut Header)| { let mut h = sample(); f(&mut h); h };
        assert!(seen(&sample()));
        assert!(seen(&with(&|h| (h.first_block, h.n_blocks, h.total_blocks) = (23, 7, 30))));
        assert!(!seen(&with(&|h| (h.first_block, h.n_blocks, h.total_blocks) = (24, 7, 30))), "blocks after the end");
        assert!(!seen(&with(&|h| (h.first_block, h.total_blocks) = (65535, 30))), "far after the end");
        for (w, h_) in [(0, 240), (320, 0), (8193, 240), (320, 65535), (8192, 8192)] {
            assert!(!seen(&with(&|h| (h.layout.width, h.layout.height) = (w, h_))), "{w} x {h_}");
        }
        for (w, h_) in [(0, 0), (256, 0), (5, 1)] {
            assert!(!seen(&with(&|h| h.layout = Layout { mode: 3, width: w, height: h_, cols: 1, rows: 1 })), "file {w} {h_}");
        }
        for l in [Layout { mode: 6, ..sample().layout }, Layout { mode: 4, rows: 0, ..sample().layout }] {
            assert!(!seen(&with(&|h| h.layout = l)), "{l:?}");
        }
        assert!(!seen(&with(&|h| h.depth = 0)));
    }

    /// The one check of the layout fields, for headers and M-FSK descriptions; an analog modem
    /// has only layout 1 (its body is one picture, and its size must have been checked).
    #[test]
    fn layouts_checked_in_one_place() {
        let ok = |m, w, h, g| check_layout(m, w, h, g).is_ok();
        assert!(ok(0, 0, 0, 0) && ok(1, 1, 1, 0) && ok(2, 8192, 4096, 0xFF) && ok(3, 255, 0, 0x11) && ok(4, 480, 480, 0xF8));
        assert_eq!(check_layout(1, 64, 48, 0).unwrap(), Layout { mode: 1, width: 64, height: 48, cols: 1, rows: 1 });
        for (m, w, h, g) in [(1, 0, 48, 0x11), (2, 64, 0, 0x11), (3, 0, 0, 0x11), (3, 256, 0, 0x11), (4, 64, 48, 0x01), (4, 64, 48, 0x10),
                             (5, 64, 48, 0x19), (5, 0, 48, 0x11)] {
            assert!(matches!(check_layout(m, w, h, g), Err(LayoutError::Bad(_))), "layout {m}, {w} x {h}, grid {g:#x}");
        }
        assert_eq!(check_layout(6, 64, 48, 0), Err(LayoutError::Newer(6)));
        for (modem, mode, want) in [("air-analog", 1, true), ("air-analog", 0, false), ("air-analog", 2, false), ("air-analog", 3, false),
                                    ("air-jscc-c16-ml", 1, true), ("air-jscc-c16-ml", 0, false), ("air-16qam", 0, true)] {
            let layout = Layout { mode, width: 64, height: if mode == 3 { 0 } else { 48 }, cols: 1, rows: 1 };
            let h = Header { modem: modem.into(), rv: 0, fec: "ldpc".into(), layout, ..sample() };
            assert_eq!(decode(&pack(&h).unwrap(), None, &mut vec![]).is_some(), want, "{modem}, layout {mode}");
            assert_eq!(encode(&h).is_ok(), want, "{modem}, layout {mode}");
        }
    }

    /// More than 15 tiles either way does not fit the 4 bits: refused, not cut.
    #[test]
    fn too_many_tiles_refused() {
        let mut h = sample();
        for (c, r) in [(15, 15), (1, 1)] {
            h.layout.cols = c;
            h.layout.rows = r;
            assert!(encode(&h).is_ok(), "{c} x {r}");
        }
        for (c, r) in [(15, 17), (16, 1), (1, 16)] {
            h.layout.cols = c;
            h.layout.rows = r;
            assert!(encode(&h).is_err(), "{c} x {r}");
        }
    }

    #[test]
    fn round_trip_with_errors() {
        let h = sample();
        let mut c = encode(&h).unwrap();
        assert_eq!(c.len(), CODED_SIZE);
        for i in 0..8 {
            c[i * 5] ^= 0x33;
        }
        let mut newer = vec![];
        assert_eq!(decode(&c, None, &mut newer), Some(h));
    }

    /// Bytes 16, 17 (the custom band until 2026-12-10) other than 0, byte 3 (rv) above 3,
    /// or fec_id 0 (packet RS, retired): garbage, refused.
    #[test]
    fn retired_fields_refused() {
        let (payload, _) = rs::decode(&encode(&sample()).unwrap(), HEADER_PARITY, None).unwrap();
        for (i, v) in [(16, 10u8), (17, 20u8), (3, 4u8), (3, 32u8), (2, 0u8)] {
            let mut f = payload[..PAYLOAD_SIZE - 2].to_vec();
            f[i] = v;
            let crc = crc16_ccitt(&f, 0xFFFF);
            f.extend_from_slice(&crc.to_be_bytes());
            let c = rs::encode(&f, HEADER_PARITY).unwrap();
            assert_eq!(decode(&c, None, &mut vec![]), None, "byte {i}");
        }
    }

    /// A header right in all but an unknown layout mode (6, 255): not decoded, reported as
    /// newer; a known mode reports nothing; garbage in a reserved byte is not "newer".
    #[test]
    fn unknown_layout_says_newer() {
        let (payload, _) = rs::decode(&encode(&sample()).unwrap(), HEADER_PARITY, None).unwrap();
        let coded = |edits: &[(usize, u8)]| {
            let mut f = payload[..PAYLOAD_SIZE - 2].to_vec();
            for &(i, v) in edits { f[i] = v; }
            let crc = crc16_ccitt(&f, 0xFFFF);
            f.extend_from_slice(&crc.to_be_bytes());
            rs::encode(&f, HEADER_PARITY).unwrap()
        };
        for mode in [6u8, 255] {
            let mut newer = vec![];
            assert_eq!(decode(&coded(&[(10, mode)]), None, &mut newer), None);
            assert!(newer.contains(&Newer::Layout(mode)), "{mode}: {newer:?}");
        }
        let mut newer = vec![];
        assert!(decode(&coded(&[]), None, &mut newer).is_some());
        assert!(newer.is_empty(), "{newer:?}");
        let mut newer = vec![];
        decode(&coded(&[(10, 6), (16, 1)]), None, &mut newer);
        assert!(newer.is_empty(), "a reserved byte set: garbage, {newer:?}");
    }

    /// rv 0..3 travels with the 5G NR codes; the regular codes have no redundancy
    /// versions: rv != 0 with them is refused by the transmitter and by the receiver.
    #[test]
    fn redundancy_version_field() {
        let mut h = sample();
        for rv in 0..4 {
            h.rv = rv;
            assert_eq!(decode(&encode(&h).unwrap(), None, &mut vec![]), Some(h.clone()), "rv {rv}");
        }
        h.rv = 4;
        assert!(encode(&h).is_err());
        h.fec = "ldpc23-reg".into();
        h.rv = 1;
        assert!(encode(&h).is_err());
        h.rv = 0;
        let (payload, _) = rs::decode(&encode(&h).unwrap(), HEADER_PARITY, None).unwrap();
        let mut f = payload[..PAYLOAD_SIZE - 2].to_vec();
        f[3] = 1;
        let crc = crc16_ccitt(&f, 0xFFFF);
        f.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(decode(&rs::encode(&f, HEADER_PARITY).unwrap(), None, &mut vec![]), None);
    }

    #[test]
    fn air_kind_sizes() {
        // 1564 carriers, 1173 data per symbol: 8 x 1173 / 8 = 1173 bytes, 29 copies
        let (_, n, copies) = air();
        assert_eq!((n, copies), (1173, 29));
    }
}

// --- receiver -------------------------------------------------------------------------

/// What demodulating the 40 coded bytes of one kind gives.
#[derive(Debug, Clone)]
pub struct Coded {
    pub data: Vec<u8>,
    pub quality: Vec<f64>,
    pub timing_offset: f64,
    pub llr: Vec<f64>,
}

/// The 40 coded bytes at `start`; None past the end of the audio. Air kind: the copies'
/// soft bits added, quality = each byte's weakest |sum| over the median (clipped to 0..1).
pub fn demodulate_coded(samples: &[f64], start: usize, freq_offset_hz: f64, kind: Kind) -> Option<Coded> {
    coded(samples, start, freq_offset_hz, kind, false)
}

/// `early`: the air kind read in the profile's other window (OfdmModem::other_window).
fn coded(samples: &[f64], start: usize, freq_offset_hz: f64, kind: Kind, early: bool) -> Option<Coded> {
    match kind {
        Kind::Robust => {
            let (data, quality, t, llr) = crate::signals::fsk_demodulate_block(
                samples, start, CODED_SIZE, &FskParams::header(), freq_offset_hz)?;
            Some(Coded { data, quality, timing_offset: t, llr })
        }
        Kind::Fast => {
            let m = OfdmModem::by_name("narrow-bpsk").unwrap().unturned();
            let d = m.demodulate_block(samples, start, CODED_SIZE, freq_offset_hz, None, None).ok()?;
            Some(Coded { data: d.data, quality: d.quality, timing_offset: d.timing_offset, llr: d.llr })
        }
        Kind::Air => {
            let (mut m, n_bytes, copies) = air();
            if early {
                m = m.other_window()?;
            }
            let d = m.demodulate_block(samples, start, n_bytes, freq_offset_hz, None, None).ok()?;
            let nb = CODED_SIZE * 8;
            let mut llr = vec![0.0f64; nb];
            for c in 0..copies {
                for (i, l) in llr.iter_mut().enumerate() {
                    *l += d.llr[c * nb + i];
                }
            }
            let mut data = vec![0u8; CODED_SIZE];
            for (i, &l) in llr.iter().enumerate() {
                if l < 0.0 {
                    data[i / 8] |= 0x80 >> (i % 8);
                }
            }
            let weakest: Vec<f64> = llr.chunks(8).map(|c| c.iter().map(|v| v.abs()).fold(f64::INFINITY, f64::min)).collect();
            let med = crate::ofdm_rx::median(&weakest).max(1e-12);
            let quality = weakest.iter().map(|w| (w / med).clamp(0.0, 1.0)).collect();
            Some(Coded { data, quality, timing_offset: d.timing_offset, llr })
        }
    }
}

/// The header that should start at `start`: (header or None, timing offset).
pub fn demodulate(samples: &[f64], start: usize, freq_offset_hz: f64, kind: Kind,
                  newer: &mut Vec<Newer>) -> (Option<Header>, f64) {
    match demodulate_coded(samples, start, freq_offset_hz, kind) {
        None => (None, 0.0),
        Some(c) => {
            let h = decode(&c.data, Some(&c.quality), newer);
            if h.is_none() && kind == Kind::Air {
                // a room whose first arrivals come well before the strongest (DECISIONS B23)
                if let Some(e) = coded(samples, start, freq_offset_hz, kind, true) {
                    if let Some(h) = decode(&e.data, Some(&e.quality), newer) {
                        return (Some(h), e.timing_offset);
                    }
                }
            }
            (h, c.timing_offset)
        }
    }
}

#[cfg(test)]
mod rx_tests {
    use super::*;

    #[test]
    fn every_kind_round_trip() {
        let h = Header { modem: "air-1024qam".into(), fec: "ldpc23".into(), depth: 24,
                         n_blocks: 3, first_block: 0, image_id: 77,
                         layout: Layout { mode: 1, width: 1920, height: 1080, cols: 1, rows: 1 },
                         total_blocks: 3, postamble: false, round: 0, rv: 0 };
        for kind in [Kind::Robust, Kind::Fast, Kind::Air] {
            let mut x = vec![0.0; 500];
            x.extend(modulate(&h, kind).unwrap());
            x.extend(vec![0.0; 2000]);
            let (got, _) = demodulate(&x, 500, 0.0, kind, &mut vec![]);
            assert_eq!(got.as_ref(), Some(&h), "{kind:?}");
            assert_eq!(n_samples(kind), modulate(&h, kind).unwrap().len());
        }
    }
}
