//! Segment header (EXPERIMENT, the next format; PROTOCOL 5 describes the old one): 152 bits of fields and a CRC-24 in a
//! polar code of 256 bits (polar.rs), sent in one of four kinds (robust 4-FSK with hopping, fast narrow BPSK, ultra: ultra-room BPSK, air: air
//! BPSK with 36 copies). This file: the fields, encode / decode with the receiver limits, the modem and FEC id tables,
//! and the TRANSMITTER of the kinds.
//!
//! The fields, most significant bit first: version 3, postamble 1, modem 7 (modem_id), fec 2 (FEC_SENT), rv 2, depth 4 (depths), n_blocks 8,
//! first_block 16, total_blocks 16, image_id 16, kind 4 (KINDS: layout and codec), width - 1 13, height - 1 13, grid 8,
//! round 3, first 13, rest 23: the objects' bytes (packet::Contents). A layout without a first object of its own has
//! rest's upper bits in `first`.

use crate::ofdm::OfdmModem;
use crate::packet::{Contents, CODEC_AV1, CODEC_BILEVEL, CODEC_FILE, CODEC_WEBP};
use crate::polar;
use crate::signals::{fsk_modulate, FskParams};

pub const VERSION: u8 = 2;
/// Bytes on air of a header; of analog's meta frame, in the same kinds (analog.rs).
pub const CODED_SIZE: usize = polar::N / 8;
/// The interleaving depths a header can say.
pub const DEPTHS: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 24, 32, 48, 64];
/// ... of an extreme modem, whose symbol holds 4 kB (129 fill 8 symbols of extreme-4096qam, 155 fill 9 of extreme-16384qam).
pub const EXTREME_DEPTHS: [u8; 16] = [1, 2, 4, 8, 16, 24, 32, 40, 48, 64, 80, 96, 112, 129, 155, 192];

/// The depths a header with this modem can say.
pub fn depths(modem: &str) -> &'static [u8; 16] {
    if crate::modems::is_extreme(modem) { &EXTREME_DEPTHS } else { &DEPTHS }
}
/// (layout, codec) by the header's kind (append only).
pub const KINDS: [(u8, u8); 10] = [(0, CODEC_WEBP), (1, CODEC_WEBP), (2, CODEC_WEBP), (3, CODEC_FILE), (4, CODEC_AV1), (4, CODEC_BILEVEL),
                                  (5, CODEC_AV1), (5, CODEC_BILEVEL), (0, CODEC_FILE), (6, CODEC_FILE)];
/// The most bytes of a preview, and of the other objects together (a picture; a file: MAX_REST).
pub const MAX_FIRST: u32 = (1 << 13) - 1;
pub const MAX_PICTURE: u32 = (1 << 23) - 1;
pub const MAX_SIDE: u32 = 8192;
pub const MAX_PIXELS: u64 = 1 << 25;

/// Modem ids (on air: append only; None = retired, PROTOCOL 5.1 / 16).
pub const MODEM_IDS: [Option<&str>; 60] = [
    Some("fsk4"),
    Some("narrow-bpsk"), Some("narrow-qpsk"), Some("narrow-16qam"),
    None, None, None, // acoustic-* (retired)
    None, None, None, // wide-* (retired)
    Some("room-bpsk"), Some("room-qpsk"), None, // room-16qam (retired 2026-12-24 with the denser ones: air has them)
    Some("air-bpsk"), None, None, // air-qpsk, air-16qam with the old shape (retired 2026-12-27, DECISIONS B41: 45-50 below)
    None, None, // air-64qam (the same)
    None, None, // narrow-analog, the DCT air-analog (retired; the name now = the line scan, 2026-11-29)
    None, None, // air-256qam, air-1024qam (the same)
    Some("air-4096qam"),
    Some("ultra-bpsk"), Some("ultra-qpsk"), Some("ultra-16qam"),
    Some("ultra-64qam"), Some("ultra-256qam"),
    Some("air-analog"),
    Some("air-1024qam-lo64"),
    Some("air-jscc-c16-ml"), Some("air-jscc-h16-ml"), // neural pictures (jscc.rs, E27, 2026-11-29)
    // every profile with every modulation (the author 2026-12-10, DECISIONS B15): narrow-16qam
    // passed every time through two FRS handhelds (HARDWARE_TESTS run 23)
    Some("narrow-64qam"), Some("narrow-256qam"), Some("narrow-1024qam"), Some("narrow-4096qam"),
    None, None, None, None, // room-64qam .. -4096qam (retired)
    Some("ultra-1024qam"), Some("ultra-4096qam"),
    // ultra for a room's long echo (DECISIONS B24, 2026-12-22)
    Some("ultra-room-bpsk"), Some("ultra-room-qpsk"), Some("ultra-room-16qam"),
    // room's symbol in air's band (2026-12-24, until 2026-12-27 named air-*)
    Some("air-qpsk"), Some("air-16qam"), Some("air-64qam"),
    Some("ultra-room-64qam"), // 2026-12-26
    Some("air-256qam"), Some("air-1024qam"), Some("ultra-room-256qam"), Some("ultra-room-1024qam"),
    // EXPERIMENT: for a phone that moves (DECISIONS B38, 2026-12-27)
    Some("room-move-qpsk"), Some("room-firm-qpsk"), Some("ultra-move-bpsk"),
    Some("ultra-room-4096qam"), Some("room-move-16qam"), // 2026-12-28 (DECISIONS B42, B43)
    Some("extreme-4096qam"), Some("extreme-16384qam"), // 2026-12-29 (DECISIONS B45)
];
/// FEC ids (on air: append only; None = retired). 0 was packet Reed-Solomon, removed
/// 2026-12-10 (DECISIONS D1, DESIGN E38: LDPC never worse at the same rate). 1-3: the
/// first, regular LDPC codes (received only since 2026-12-10, until the format freeze);
/// 4-6: the 5G NR codes (DECISIONS D1, DESIGN E39), what the transmitter sends.
pub const FEC_IDS: [Option<&str>; 7] = [None, Some("ldpc-reg"), Some("ldpc23-reg"), Some("ldpc12-reg"),
                                        Some("ldpc"), Some("ldpc23"), Some("ldpc12")];

/// The codes a header can say, by its 2 bits (EXPERIMENT; the regular codes were received until the format changes).
pub const FEC_SENT: [&str; 3] = ["ldpc", "ldpc23", "ldpc12"];

/// The densities of narrow, in the order of their ids at the other widths.
const NARROW: [&str; 7] = ["narrow-bpsk", "narrow-qpsk", "narrow-16qam", "narrow-64qam", "narrow-256qam", "narrow-1024qam", "narrow-4096qam"];
/// The first id of a narrow modem at another width: 64 + 7 (place in ofdm::WIDTHS - 1) + place in NARROW.
const WIDE_IDS: usize = 64;

/// The header's modem number (7 bits): MODEM_IDS below 64, narrow at another width from 64 on.
pub fn modem_id(modem: &str) -> Option<usize> {
    match crate::ofdm::split_width(modem)? {
        (base, 0) => MODEM_IDS.iter().position(|m| *m == Some(base)),
        (base, w) => Some(WIDE_IDS + (w - 1) * NARROW.len() + NARROW.iter().position(|m| *m == base)?),
    }
}

pub fn modem_name(id: usize) -> Option<String> {
    if id < WIDE_IDS {
        return MODEM_IDS.get(id).copied().flatten().map(str::to_string);
    }
    let (w, m) = ((id - WIDE_IDS) / NARROW.len() + 1, (id - WIDE_IDS) % NARROW.len());
    Some(format!("{}{}", NARROW[m], crate::ofdm::WIDTHS.get(w)?.0))
}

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

/// The objects' codec and bytes (the header's kind, `first` and `rest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    pub codec: u8,
    /// the preview (layouts 2 and 5), else 0
    pub first: u32,
    /// all other objects together
    pub rest: u32,
}

/// Nothing: a header that carries no packets (analog).
impl Default for Carried {
    fn default() -> Carried { Carried { codec: CODEC_WEBP, first: 0, rest: 0 } }
}

/// Does the layout have a first object of its own length?
fn has_first(l: &Layout) -> bool {
    l.mode == crate::picture::LAYOUT_PREVIEW || l.mode == crate::picture::LAYOUT_STREAM_PREVIEW && !crate::picture::is_joined(l)
}

impl Carried {
    /// What a header says of these objects; Err when it could not (they must be one string cut evenly).
    pub fn of(l: &Layout, codec: u8, objects: &[&[u8]]) -> Result<Carried, String> {
        let own = usize::from(has_first(l)).min(objects.len());
        let bytes = |o: &[&[u8]]| u32::try_from(o.iter().map(|v| v.len()).sum::<usize>()).map_err(|_| "over 4 GB".to_string());
        let c = Carried { codec, first: bytes(&objects[..own])?, rest: bytes(&objects[own..])? };
        let says = c.contents(l);
        match (0..objects.len()).find(|&o| says.obj_len(o as u8) != Some(objects[o].len() as u32)) {
            Some(o) => Err(format!("object {o} of {}: {} bytes, the header would say {:?}", objects.len(), objects[o].len(), says.obj_len(o as u8))),
            None => Ok(c),
        }
    }

    pub fn contents(&self, l: &Layout) -> Contents {
        let own = has_first(l);
        let n = crate::receiver::n_objects(l) - usize::from(own);
        Contents { codec: self.codec, first: own.then_some(self.first), n: n.max(1) as u16, rest: self.rest }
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
    pub carried: Carried,
    /// the session of the two-way link it belongs to: told by the CRC alone ([`link_mask`])
    pub link: Option<u16>,
}

/// "Send more" round `more` in the header's 3 bits: 0 the transmission itself, then 1..7 again and again.
pub fn round_of(more: usize) -> u8 {
    if more == 0 { 0 } else { ((more - 1) % 7 + 1) as u8 }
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
    if mode == 6 && !((1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height)) {
        return format!("piece {width} of stream {height}");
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
/// objects or strips. A grid half of 0 reads as 1 (layouts 0-3); a stream's halves are 1..15
/// (EXPERIMENT: 0 objects in layout 5, picture::is_joined), with strips that fit the height (10.1).
pub fn check_layout(mode: u8, width: u16, height: u16, grid: u8) -> Result<Layout, LayoutError> {
    if mode > MAX_LAYOUT {
        return Err(LayoutError::Newer(mode));
    }
    let problem = layout_problem(mode, width as u32, height as u32);
    if !problem.is_empty() {
        return Err(LayoutError::Bad(problem));
    }
    let (cols, rows) = (grid >> 4, grid & 15);
    // (rows: the piece's blocks, each an object of its own)
    if mode == crate::picture::LAYOUT_LIVE && cols > 1 {
        return Err(LayoutError::Bad(format!("a live piece of {cols} x {rows} objects")));
    }
    if crate::picture::is_stream(mode) && (cols == 0 && mode != crate::picture::LAYOUT_STREAM_PREVIEW || !crate::av1_picture::strips_valid(height as usize, rows as usize)) {
        return Err(LayoutError::Bad(format!("{rows} strips in {cols} objects do not fit {height} rows")));
    }
    // (a stream's columns stand as they came: 0 in layout 5 is the link's one object, picture::is_joined)
    let cols = if crate::picture::is_stream(mode) { cols } else { cols.max(1) };
    Ok(Layout { mode, width, height, cols, rows: rows.max(1) })
}

/// The coded bytes. Err: a modem or FEC name not in the tables, or fields every receiver refuses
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

/// The coded bytes of any fields that fit their bits, also of a header [`encode`] refuses: what anybody can send (the
/// receiver's tests). Our own transmitters call `encode`.
pub fn pack(h: &Header) -> Result<Vec<u8>, String> {
    Ok(to_bytes(&polar::encode(&fields(h)?, h.link.map_or(0, link_mask))))
}

/// What the two-way link adds (XOR) to the CRC of its headers and of its M-FSK messages (run 58: a stranger's picture was taken
/// for the partner's and got a receipt from both). It costs no bit; who does not know the session reads neither. No encryption:
/// 65536 sessions are soon tried. (Bits 16-23 keep it from 0, nobody's.)
pub fn link_mask(session: u16) -> u32 {
    0x5A_0000 | session as u32
}

fn to_bytes(bits: &[u8]) -> Vec<u8> {
    bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | b)).collect()
}

fn fields(h: &Header) -> Result<Vec<u8>, String> {
    let base = h.modem.as_str();
    let modem_id = modem_id(base).ok_or(format!("unknown modem {base:?}"))?;
    let fec_id = FEC_SENT.iter().position(|f| *f == h.fec).ok_or(format!("unknown FEC {:?}", h.fec))?;
    let depth = depths(base).iter().position(|&d| d == h.depth).ok_or(format!("depth {}: the header can say {:?}", h.depth, depths(base)))?;
    let (l, c) = (&h.layout, &h.carried);
    let kind = KINDS.iter().position(|&k| k == (l.mode, c.codec)).ok_or(format!("layout {} with codec {}", l.mode, c.codec))?;
    // a raw object has no size, a file has only its number of objects
    let (w, h_) = match l.mode {
        0 => (1, 1),
        3 => (l.width, 1),
        _ => (l.width, l.height),
    };
    if w == 0 || h_ == 0 || (l.mode == 0 && (l.width, l.height) != (0, 0)) || (l.mode == 3 && l.height != 0) {
        return Err(format!("layout {} of {} x {}", l.mode, l.width, l.height));
    }
    let (first, rest) = if has_first(l) { (c.first, c.rest) } else { (c.rest >> 23, c.rest & MAX_PICTURE) };
    if !has_first(l) && c.first != 0 {
        return Err(format!("layout {} has no preview", l.mode));
    }
    let mut f = Vec::with_capacity(polar::FIELD_BITS);
    let mut put = |what: &str, v: u32, bits: u32| {
        if v >> bits != 0 { return Err(format!("{what} {v} does not fit the header")); }
        f.extend((0..bits).rev().map(|i| (v >> i) as u8 & 1));
        Ok(())
    };
    put("version", VERSION as u32, 3)?;
    put("postamble", h.postamble as u32, 1)?;
    put("modem", modem_id as u32, 7)?;
    put("FEC", fec_id as u32, 2)?;
    put("redundancy version", h.rv as u32, 2)?;
    put("depth", depth as u32, 4)?;
    put("blocks", h.n_blocks as u32, 8)?;
    put("first block", h.first_block as u32, 16)?;
    put("total blocks", h.total_blocks as u32, 16)?;
    put("id", h.image_id as u32, 16)?;
    put("kind", kind as u32, 4)?;
    put("width", w as u32 - 1, 13)?;
    put("height", h_ as u32 - 1, 13)?;
    put("columns", l.cols as u32, 4)?;
    put("rows", l.rows as u32, 4)?;
    put("round", h.round as u32, 3)?;
    put("preview's bytes", first, 13)?;
    put("bytes", rest, 23)?;
    Ok(f)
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

/// The highest layout mode this receiver knows (0..=6, PROTOCOL 10).
const MAX_LAYOUT: u8 = 6;

/// The header of soft bits in the order on air (positive: a 0): CRC and field checks. `link`: the two-way link whose headers
/// are read too.
pub fn decode_soft(llr: &[f64], link: Option<u16>, newer: &mut Vec<Newer>) -> Option<Header> {
    let masks = [0, link.map_or(0, link_mask)];
    let (bits, mask) = polar::decode(llr, &masks)?;
    let mut at = 0;
    let mut get = |n: usize| { at += n; bits[at - n..at].iter().fold(0u32, |a, &b| a << 1 | b as u32) };
    let (version, postamble, modem_id, fec_id, rv, depth) = (get(3) as u8, get(1) == 1, get(7) as usize, get(2) as usize, get(2) as u8, get(4));
    let (n_blocks, first_block, total, image_id) = (get(8) as u8, get(16) as u16, get(16) as u16, get(16) as u16);
    let (kind, w, h, grid, round) = (get(4) as usize, get(13) as u16 + 1, get(13) as u16 + 1, get(8) as u8, get(3) as u8);
    let (first, rest) = (get(13), get(23));
    if version > VERSION {
        newer.push(Newer::Version(version));
    }
    if version != VERSION {
        return None;
    }
    let fec = FEC_SENT.get(fec_id).copied();
    let modem = modem_name(modem_id);
    let known = modem_id < MODEM_IDS.len() || modem.is_some(); // (a retired id is known: garbage, not "newer")
    if !known && fec.is_some() && kind < KINDS.len() {
        newer.push(Newer::ModemId(modem_id as u8));
    }
    if known && fec.is_some() && kind >= KINDS.len() {
        newer.push(Newer::Layout(kind as u8));
    }
    // a retired FEC id (0, packet RS), or rv != 0 with a code that has no redundancy versions
    // (the regular ones): garbage (PROTOCOL 5.1)
    let fec = fec?;
    if rv != 0 && crate::ldpc::full_of(fec).is_none() {
        return None;
    }
    if total != 0 && first_block as u32 + n_blocks as u32 > total as u32 {
        return None;
    }
    let modem = modem?;
    let &(mode, codec) = KINDS.get(kind)?;
    let (width, height) = match mode { 0 => (0, 0), 3 => (w, 0), _ => (w, h) };
    let layout = check_layout(mode, width, height, grid).ok()?;
    // an analog or neural body is one picture (PROTOCOL 12); as another layout its size would not
    // have been checked: 0 x 0 stopped the receiver (audit a2-2)
    if crate::analog::is_analog(&modem) && mode != crate::picture::LAYOUT_IMAGE {
        return None;
    }
    let carried = if has_first(&layout) { Carried { codec, first, rest } } else { Carried { codec, first: 0, rest: rest | first.checked_mul(1 << 23)? } };
    let depth = depths(&modem)[depth as usize];
    Some(Header { modem, fec: fec.to_string(), depth, n_blocks,
                  first_block, image_id, layout, total_blocks: total, postamble, round, rv, carried, link: link.filter(|_| mask == 1) })
}

/// The header of the bytes [`pack`] gave (tests; from the air: [`decode_soft`]).
pub fn decode(coded: &[u8], newer: &mut Vec<Newer>) -> Option<Header> {
    let llr: Vec<f64> = coded.iter().flat_map(|b| (0..8).rev().map(move |i| 1.0 - 2.0 * (b >> i & 1) as f64)).collect();
    decode_soft(&llr, None, newer)
}

/// The header's kind on air (the preamble's blip says which follows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 4-FSK, 62.5 baud, frequency hopping (2.05 s)
    Robust,
    /// narrow-bpsk, 4 OFDM symbols (0.19 s)
    Fast,
    /// BPSK of the old air shape (ofdm::profile's "air80"), 8 symbols, the 32 bytes 36 times (0.8 s)
    Air,
    /// ultra-room-bpsk, 3 symbols, the 32 bytes as often as they fit (0.62 s): every ultrasonic OFDM modem. Run 58: the fast
    /// one, with its prefix of 8 ms, was lost in a room's echo 5 times of 6 where the data after it would have decoded; the
    /// robust one takes 2 s and dies in a longer echo sooner
    Ultra,
    /// one symbol of the air kind, the 32 bytes 4 times (0.1 s), right after a start mark and right before the blocks: the
    /// modems whose data needs more than it does, extreme and air from QPSK up (DECISIONS B46, B51)
    Short,
}

pub const AIR_HEADER_SYMBOLS: usize = 8;
pub const ULTRA_HEADER_SYMBOLS: usize = 3;

/// (modem, block bytes) of the air and the ultra kind; the frame goes as many times as it fits.
fn repeated(kind: Kind) -> (OfdmModem, usize) {
    let (name, symbols) = match kind {
        Kind::Ultra => ("ultra-room-bpsk", ULTRA_HEADER_SYMBOLS),
        Kind::Short => ("air80-bpsk", 1),
        _ => ("air80-bpsk", AIR_HEADER_SYMBOLS),
    };
    let m = OfdmModem::by_name(name).expect("a modem").unturned();
    let n_bytes = symbols * m.row_bits[0] / 8;
    (m, n_bytes)
}

/// The coded bytes of a header or of analog's meta frame in header kind `kind`.
pub fn modulate_coded(coded: &[u8], kind: Kind) -> Vec<f64> {
    match kind {
        Kind::Robust => fsk_modulate(coded, &FskParams::header()),
        Kind::Fast => OfdmModem::by_name("narrow-bpsk").expect("narrow-bpsk").unturned().modulate_block(coded),
        Kind::Air | Kind::Ultra | Kind::Short => {
            let (m, _) = repeated(kind);
            m.modulate_block(&repeated_block(coded, kind))
        }
    }
}

/// The air or the ultra kind's block: the frame repeated, zero-padded.
pub fn repeated_block(coded: &[u8], kind: Kind) -> Vec<u8> {
    let (_, n_bytes) = repeated(kind);
    let mut block = coded.repeat(n_bytes / coded.len());
    block.resize(n_bytes, 0);
    block
}

/// A header's sound, known once the header is read: the first look at the channel for the block behind it.
pub struct Lead {
    pub sound: Vec<f64>,
    /// the length of its symbol without the prefix
    pub fft: usize,
}

impl Lead {
    /// Only a [`Kind::Short`] header is right before its blocks and one symbol as wide as they.
    pub fn of(h: &Header, kind: Kind) -> Option<Lead> {
        (kind == Kind::Short && crate::modems::is_extreme(&h.modem)).then(|| Some(Lead { sound: modulate(h, kind).ok()?, fft: repeated(kind).0.profile.fft_size })).flatten()
    }
}

pub fn n_samples(kind: Kind) -> usize {
    n_samples_of(kind, CODED_SIZE)
}

/// Samples of a frame of `coded` bytes.
pub fn n_samples_of(kind: Kind, coded: usize) -> usize {
    match kind {
        Kind::Robust => FskParams::header().samples_for_bytes(coded),
        Kind::Fast => OfdmModem::by_name("narrow-bpsk").unwrap().unturned().samples_for_bytes(coded),
        Kind::Air | Kind::Ultra | Kind::Short => {
            let (m, n_bytes) = repeated(kind);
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
        Header { link: None, modem: "narrow-qpsk".into(), fec: "ldpc23".into(), depth: 24,
                 n_blocks: 7, first_block: 14, image_id: 0xBEEF,
                 layout: Layout { mode: 2, width: 320, height: 240, cols: 2, rows: 3 },
                 total_blocks: 30, postamble: true, round: 2, rv: 3, carried: Carried { codec: CODEC_WEBP, first: 900, rest: 70_000 } }
    }

    fn with(f: &dyn Fn(&mut Header)) -> Header { let mut h = sample(); f(&mut h); h }

    /// A header with a right CRC but impossible numbers (blocks after the end, a picture of no
    /// or too many pixels, strips that do not fit) is refused: they size the receiver's memory. The
    /// transmitter refuses to send exactly those (audit a3-4). What the bits cannot say is refused before.
    #[test]
    fn impossible_headers_refused() {
        let seen = |h: &Header| {
            let read = pack(h).ok().and_then(|c| decode(&c, &mut vec![])).is_some();
            assert_eq!(encode(h).is_ok(), read, "sent = received: {h:?}");
            read
        };
        assert!(seen(&sample()));
        assert!(seen(&with(&|h| (h.first_block, h.n_blocks, h.total_blocks) = (23, 7, 30))));
        assert!(!seen(&with(&|h| (h.first_block, h.n_blocks, h.total_blocks) = (24, 7, 30))), "blocks after the end");
        assert!(!seen(&with(&|h| (h.first_block, h.total_blocks) = (65535, 30))), "far after the end");
        for (w, h_) in [(0, 240), (320, 0), (8193, 240), (320, 65535), (8192, 8192)] {
            assert!(!seen(&with(&|h| (h.layout.width, h.layout.height) = (w, h_))), "{w} x {h_}");
        }
        let file = |w, h_| with(&|h| { h.layout = Layout { mode: 3, width: w, height: h_, cols: 1, rows: 1 }; h.carried = Carried { codec: CODEC_FILE, first: 0, rest: 5 } });
        assert!(seen(&file(1, 0)) && seen(&file(255, 0)));
        for (w, h_) in [(0, 0), (256, 0), (5, 1)] {
            assert!(!seen(&file(w, h_)), "file {w} {h_}");
        }
        let strips = |rows| with(&|h| { h.layout = Layout { mode: 4, rows, ..sample().layout }; h.carried = Carried { codec: CODEC_AV1, first: 0, rest: 5 } });
        assert!(seen(&strips(2)) && !seen(&strips(0)));
        assert!(!seen(&with(&|h| h.layout.mode = 6)));
        for f in [&(|h: &mut Header| h.depth = 0) as &dyn Fn(&mut Header), &|h| h.depth = 9, &|h| h.round = 8, &|h| h.carried.first = MAX_FIRST + 1,
                  &|h| h.carried.rest = MAX_PICTURE + 1, &|h| h.carried.codec = CODEC_AV1] {
            assert!(!seen(&with(f)));
        }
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
        assert!(ok(6, 8192, 1, 0) && ok(6, 1, 8192, 0x11));
        for (w, h, g) in [(0, 1, 0), (1, 8193, 0), (1, 1, 0x21)] {
            assert!(matches!(check_layout(6, w, h, g), Err(LayoutError::Bad(_))), "live, {w} x {h}, grid {g:#x}");
        }
        assert_eq!(check_layout(7, 64, 48, 0), Err(LayoutError::Newer(7)));
        for (modem, mode, want) in [("air-analog", 1, true), ("air-analog", 0, false), ("air-analog", 2, false), ("air-analog", 3, false),
                                    ("air-jscc-c16-ml", 1, true), ("air-jscc-c16-ml", 0, false), ("air-16qam", 0, true)] {
            let (width, height) = match mode { 0 => (0, 0), 3 => (64, 0), _ => (64, 48) };
            let layout = Layout { mode, width, height, cols: 1, rows: 1 };
            let carried = Carried { codec: if mode == 3 { CODEC_FILE } else { CODEC_WEBP }, first: 0, rest: 0 };
            let h = Header { modem: modem.into(), rv: 0, fec: "ldpc".into(), layout, carried, ..sample() };
            assert_eq!(decode(&pack(&h).unwrap(), &mut vec![]).is_some(), want, "{modem}, layout {mode}");
            assert_eq!(encode(&h).is_ok(), want, "{modem}, layout {mode}");
        }
    }

    /// More than 15 tiles either way does not fit the 4 bits: refused, not cut.
    #[test]
    fn too_many_tiles_refused() {
        for (c, r, ok) in [(15, 15, true), (1, 1, true), (15, 17, false), (16, 1, false), (1, 16, false)] {
            assert_eq!(encode(&with(&|h| (h.layout.cols, h.layout.rows) = (c, r))).is_ok(), ok, "{c} x {r}");
        }
    }

    /// Every field at its ends comes back, 12 wrong bits of the 256 do not matter.
    #[test]
    fn round_trip_with_errors() {
        let file = Header { link: None, modem: "ultra-room-16qam".into(), fec: "ldpc12".into(), depth: 64, n_blocks: 255, first_block: 65_000, image_id: 0,
                            layout: Layout { mode: 3, width: 255, height: 0, cols: 1, rows: 1 }, total_blocks: 65_535, postamble: false,
                            round: 7, rv: 0, carried: Carried { codec: CODEC_FILE, first: 0, rest: u32::MAX } };
        let picture = with(&|h| { h.layout = Layout { mode: 5, width: 8192, height: 4096, cols: 15, rows: 15 };
                                  h.carried = Carried { codec: CODEC_AV1, first: MAX_FIRST, rest: MAX_PICTURE } });
        for h in [sample(), file, picture] {
            let mut c = encode(&h).unwrap();
            assert_eq!(c.len(), CODED_SIZE);
            assert_eq!(decode(&c, &mut vec![]), Some(h.clone()));
            for i in 0..12 { c[(i * 21 + 5) / 8] ^= 0x80 >> ((i * 21 + 5) % 8); }
            assert_eq!(decode(&c, &mut vec![]), Some(h));
        }
    }

    /// The coded bytes of `h` with the bits from `at` on changed to the `n` low bits of `v`.
    fn changed(h: &Header, at: usize, n: usize, v: u32) -> Vec<u8> {
        let mut f = fields(h).unwrap();
        (0..n).for_each(|i| f[at + i] = (v >> (n - 1 - i)) as u8 & 1);
        to_bytes(&polar::encode(&f, 0))
    }

    /// The depth's 4 bits mean other numbers with an extreme modem (PROTOCOL 5.1); a depth of the other list is refused.
    #[test]
    fn depths_of_the_extreme_modems() {
        for modem in ["extreme-4096qam", "extreme-16384qam", "air-4096qam"] {
            for &d in depths(modem) {
                let h = with(&|h| (h.modem, h.depth) = (modem.into(), d));
                assert_eq!(decode(&encode(&h).unwrap(), &mut vec![]), Some(h), "{modem} {d}");
            }
        }
        assert!(encode(&with(&|h| (h.modem, h.depth) = ("extreme-4096qam".into(), 7))).is_err());
        assert!(encode(&with(&|h| (h.modem, h.depth) = ("air-4096qam".into(), 129))).is_err());
    }

    /// The fourth FEC value (no code has it) and retired modems: garbage, refused, and nothing newer.
    #[test]
    fn retired_fields_refused() {
        for (at, n, v) in [(11, 2, 3), (4, 7, 4)] {
            let mut newer = vec![];
            assert_eq!(decode(&changed(&sample(), at, n, v), &mut newer), None, "bits {at}");
            assert!(newer.is_empty(), "{newer:?}");
        }
    }

    /// A header right in all but an unknown version, modem or kind: not decoded, reported as newer.
    #[test]
    fn unknown_values_say_newer() {
        let modem = MODEM_IDS.len() as u32;
        let kind = KINDS.len() as u32;
        for (at, n, v, want) in [(0, 3, VERSION as u32 + 1, Newer::Version(VERSION + 1)), (4, 7, modem, Newer::ModemId(modem as u8)), (4, 7, 113, Newer::ModemId(113)), (75, 4, kind, Newer::Layout(kind as u8)), (75, 4, 15, Newer::Layout(15))] {
            let mut newer = vec![];
            assert_eq!(decode(&changed(&sample(), at, n, v), &mut newer), None);
            assert_eq!(newer, [want]);
        }
        let mut newer = vec![];
        assert!(decode(&changed(&sample(), 0, 3, VERSION as u32), &mut newer).is_some() && newer.is_empty());
    }

    /// rv 0..3 travels with the 5G NR codes; the regular codes (no redundancy versions) have no number in this header.
    #[test]
    fn redundancy_version_field() {
        for rv in 0..4 {
            let h = with(&|h| h.rv = rv);
            assert_eq!(decode(&encode(&h).unwrap(), &mut vec![]), Some(h), "rv {rv}");
        }
        assert!(encode(&with(&|h| h.rv = 4)).is_err());
        for rv in 0..2 {
            let old = with(&|h| (h.fec, h.rv) = ("ldpc23-reg".into(), rv));
            assert!(encode(&old).is_err() && pack(&old).is_err());
        }
    }

    /// What the header says of the objects gives back their lengths; objects not cut evenly cannot be said.
    /// The link's picture with its preview in one object: the zero of its columns comes back, and one length says it all.
    #[test]
    fn joined_preview() {
        let l = Layout { mode: 5, width: 160, height: 120, cols: 0, rows: 2 };
        assert!(crate::picture::is_joined(&l) && l.problem().is_none());
        let object = crate::picture::join_preview("Кіт", &[1; 40], &[2; 300]).unwrap();
        let carried = Carried::of(&l, CODEC_AV1, &[&object]).unwrap();
        assert_eq!((carried.first, carried.rest), (0, 349));
        let h = Header { link: None, modem: "room-qpsk".into(), fec: "ldpc12".into(), depth: 8, n_blocks: 1, first_block: 0, image_id: 7, layout: l, total_blocks: 1, postamble: false, round: 0, rv: 0, carried };
        let back = decode(&encode(&h).unwrap(), &mut vec![]).unwrap();
        assert_eq!((&back, crate::receiver::n_objects(&back.layout)), (&h, 1));
        let known = |n: usize| (0..object.len()).map(|i| i < n).collect::<Vec<_>>();
        assert_eq!([0, 8, 9, 349].map(|n| crate::picture::joined_at(&object, &known(n))), [None, None, Some((9, 49)), Some((9, 49))]);
        assert_eq!([0, 6, 7].map(|n| crate::picture::joined_caption(&object, &known(n))), [None, None, Some("Кіт".into())]);
        // (no words; too many; an object cut short, or one that lies about its lengths)
        let plain = crate::picture::join_preview("", &[1; 40], &[2; 300]).unwrap();
        assert_eq!((crate::picture::joined_at(&plain, &[true; 343]), crate::picture::joined_caption(&plain, &[true; 343])), (Some((3, 43)), Some(String::new())));
        assert_eq!(crate::picture::join_preview(&"ї".repeat(128), &[], &[]), None);
        for bad in [&[][..], &[200], &[2, 65], &[1, 65, 9]] {
            assert_eq!(crate::picture::joined_at(bad, &vec![true; bad.len()]), None);
        }
        assert_eq!(crate::picture::joined_at(&[0, 255, 255], &[true; 3]), Some((3, 65538)));
    }

    #[test]
    fn carried_objects() {
        let o = |n: usize| vec![7u8; n];
        let file = Layout { mode: 3, width: 3, height: 0, cols: 1, rows: 1 };
        let (a, b, c) = (o(500), o(500), o(499));
        assert_eq!(Carried::of(&file, CODEC_FILE, &[&a, &b, &c]), Ok(Carried { codec: CODEC_FILE, first: 0, rest: 1499 }));
        assert!(Carried::of(&file, CODEC_FILE, &[&c, &b, &a]).is_err());
        let picture = Layout { mode: 5, width: 640, height: 480, cols: 2, rows: 4 };
        let small = o(77);
        let got = Carried::of(&picture, CODEC_AV1, &[&small, &a, &c]).unwrap();
        assert_eq!(got, Carried { codec: CODEC_AV1, first: 77, rest: 999 });
        assert_eq!((0..4).map(|i| got.contents(&picture).obj_len(i)).collect::<Vec<_>>(), [Some(77), Some(500), Some(499), None]);
    }

    #[test]
    fn air_kind_sizes() {
        // 1564 carriers, 1173 data per symbol: 8 x 1173 / 8 = 1173 bytes, 36 copies of a header
        let (_, n) = repeated(Kind::Air);
        assert_eq!((n, n / CODED_SIZE), (1173, 36));
    }

    /// Every modem name a transmitter knows has its own number of 7 bits, and the number gives the name back; the numbers
    /// of narrow's widths are the ones written in modem_id's text.
    #[test]
    fn modem_numbers() {
        let mut names: Vec<String> = MODEM_IDS.iter().flatten().map(|m| m.to_string()).collect();
        for (w, _, _, _) in crate::ofdm::WIDTHS.iter().skip(1) {
            names.extend(NARROW.iter().map(|m| format!("{m}{w}")));
        }
        let ids: Vec<usize> = names.iter().map(|m| modem_id(m).unwrap()).collect();
        assert!(ids.iter().zip(&names).all(|(&i, m)| i < 128 && modem_name(i).as_deref() == Some(m)));
        assert_eq!(ids.iter().collect::<std::collections::BTreeSet<_>>().len(), names.len());
        assert_eq!([modem_id("narrow-bpsk@0.9"), modem_id("narrow-16qam@4.2"), modem_id("narrow-4096qam@6.0")], [Some(64), Some(94), Some(112)]);
        for m in ["narrow-qpsk@2.2", "narrow-qpsk@", "room-qpsk@4.2", "fsk4@4.2", "narrow-qpsk@4.2@4.2"] {
            assert_eq!((modem_id(m), OfdmModem::by_name(m).is_none()), (None, true), "{m}");
        }
        for m in &names[MODEM_IDS.iter().flatten().count()..] {
            let h = with(&|h| h.modem = m.clone());
            assert_eq!(decode(&encode(&h).unwrap(), &mut vec![]), Some(h));
        }
    }

    #[test]
    fn rounds_fit_their_bits() {
        assert_eq!([0, 1, 2, 7, 8, 14, 15].map(round_of), [0, 1, 2, 7, 1, 7, 1]);
    }
}

// --- receiver -------------------------------------------------------------------------

/// What demodulating the coded bytes of one frame gives.
#[derive(Debug, Clone)]
pub struct Coded {
    pub data: Vec<u8>,
    pub quality: Vec<f64>,
    pub timing_offset: f64,
    pub llr: Vec<f64>,
}

/// The frame of `n_coded` bytes at `start`; None past the end of the audio. Air kind: the copies'
/// soft bits added, quality = each byte's weakest |sum| over the median (clipped to 0..1).
pub fn demodulate_coded(samples: &[f64], start: usize, freq_offset_hz: f64, kind: Kind, n_coded: usize) -> Option<Coded> {
    coded(samples, start, freq_offset_hz, kind, n_coded, false)
}

/// `early`: the air kind read in the profile's other window (OfdmModem::other_window).
fn coded(samples: &[f64], start: usize, freq_offset_hz: f64, kind: Kind, n_coded: usize, early: bool) -> Option<Coded> {
    match kind {
        Kind::Robust => {
            let (mags, t) = crate::signals::fsk_block_magnitudes(samples, start, n_coded, &FskParams::header(), freq_offset_hz)?;
            let (data, quality, _) = crate::signals::fsk_decide(&mags);
            Some(Coded { data, quality, timing_offset: t, llr: crate::signals::fsk_soft(&mags) })
        }
        Kind::Fast => {
            let m = OfdmModem::by_name("narrow-bpsk").unwrap().unturned();
            let d = m.demodulate_block(samples, start, n_coded, freq_offset_hz, None, None).ok()?;
            Some(Coded { data: d.data, quality: d.quality, timing_offset: d.timing_offset, llr: d.llr })
        }
        Kind::Air | Kind::Ultra | Kind::Short => {
            let (mut m, n_bytes) = repeated(kind);
            let copies = n_bytes / n_coded;
            if early {
                m = m.other_window()?;
            }
            let d = m.demodulate_block(samples, start, n_bytes, freq_offset_hz, None, None).ok()?;
            let nb = n_coded * 8;
            let mut llr = vec![0.0f64; nb];
            for c in 0..copies {
                for (i, l) in llr.iter_mut().enumerate() {
                    *l += d.llr[c * nb + i];
                }
            }
            let mut data = vec![0u8; n_coded];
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

/// The header that should start at `start`: (header or None, timing offset). `link`: [`decode_soft`].
pub fn demodulate(samples: &[f64], start: usize, freq_offset_hz: f64, kind: Kind, link: Option<u16>,
                  newer: &mut Vec<Newer>) -> (Option<Header>, f64) {
    match demodulate_coded(samples, start, freq_offset_hz, kind, CODED_SIZE) {
        None => (None, 0.0),
        Some(c) => {
            let h = decode_soft(&c.llr, link, newer);
            if h.is_none() && matches!(kind, Kind::Air | Kind::Ultra | Kind::Short) {
                // a room whose first arrivals come well before the strongest (DECISIONS B23)
                if let Some(e) = coded(samples, start, freq_offset_hz, kind, CODED_SIZE, true) {
                    if let Some(h) = decode_soft(&e.llr, link, newer) {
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
        let h = Header { link: None, modem: "air-1024qam".into(), fec: "ldpc23".into(), depth: 24,
                         n_blocks: 3, first_block: 0, image_id: 77,
                         layout: Layout { mode: 1, width: 1920, height: 1080, cols: 1, rows: 1 },
                         total_blocks: 3, postamble: false, round: 0, rv: 0, carried: Carried { codec: CODEC_WEBP, first: 0, rest: 123_456 } };
        for kind in [Kind::Robust, Kind::Fast, Kind::Air, Kind::Ultra, Kind::Short] {
            let mut x = vec![0.0; 500];
            x.extend(modulate(&h, kind).unwrap());
            x.extend(vec![0.0; 2000]);
            let (got, _) = demodulate(&x, 500, 0.0, kind, None, &mut vec![]);
            assert_eq!(got.as_ref(), Some(&h), "{kind:?}");
            assert_eq!(n_samples(kind), modulate(&h, kind).unwrap().len());
        }
    }
}
