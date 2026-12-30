//! The M-FSK family (EXPERIMENTAL, stage 2b of ROADMAP 4; DESIGN E59, E60): 16-, 64- and
//! 256-FSK tones in 500-2500 Hz, one ldpc12 codeword per block, Costas arrays in the
//! mode's own symbols for sync. This file: the frame, the modulator, the bit interleaver,
//! the receiver's baseband and soft bits (step 1), the sync search as a streaming detector
//! per mode, [`Live`] for all three (step 2), the modems by name and the block header C
//! (step 3, PROTOCOL 19.3); the short block and its text record (PROTOCOL 19.5), found by a
//! second template in the same detector. The transmitter is tx_stream.rs, the stream's
//! listener stream_mfsk.rs.
//!
//! The ultrasonic variant (ultra-fsk64 / -fsk256, PROTOCOL 19.6): the same signal
//! moved into the ultra band as the ultra-* OFDM modems are (PROTOCOL 13: shifted up by
//! 17 kHz, the 17.2 kHz Doppler pilot added; tones 17.5-19.5 kHz). Nothing in this file
//! changes for it: the transmitter shifts (tx_stream.rs), the receiver's ultra front end
//! (ultra.rs) shifts back and removes the Doppler, and a second listener hears the result.
//!
//! Measured (tests `measure`, by hand): with the real sync, ideal channel, clock 30 ppm,
//! offset +-200 Hz, 10 of 10 long blocks at -6 / -11 / -16 dB (E60's thresholds), 2-4 of 10
//! one dB lower; short blocks 7 / 10 at -7.5, 10 / 10 at -12 / -17 dB (E63's); listening to
//! all three modes, both templates, costs 3.4 ms of CPU per second of audio (PC).
//!
//! Normative (a port reproduces it bit-exactly, locked by the tests' vectors):
//! - SF in {4, 6, 8}, M = 2^SF tones, spacing B / M with B = 2000 Hz, symbol T = M / B
//!   (24 M samples at 48 kHz). Tone s (0..M) at FC + (s - M / 2) B / M, FC = 1500 Hz: a
//!   whole number of cycles per symbol (0.25 M + s), so every symbol starts at phase 0 and
//!   the phase is continuous. Peak 1.0; 1 ms raised-cosine fades at both ends.
//! - One block = one ldpc12 codeword (127 message bytes, 2040 bits in the code's air order,
//!   ldpc::Code::encode). Interleaved: air bit i = codeword bit perm[i] ([`permutation`]),
//!   padded with 0 to a multiple of SF, SF bits per symbol MSB first = a Gray label g; the
//!   tone is the s with gray(s) = g (gray(s) = s ^ (s >> 1)).
//! - The frame: 4 Costas arrays of 7 symbols, all different ([`COSTAS`]: A, B, E, F), each
//!   followed by a quarter of the N = ceil(2040 / SF) data symbols (cuts at N i / 4).
//!   A = (3, 1, 4, 0, 6, 5, 2) (FT8's), B = A reversed, E = (6, 4, 0, 1, 3, 2, 5),
//!   F = (1, 4, 5, 0, 2, 6, 3); pattern value c is tone floor((2 c + 1) M / 14): spread over
//!   the band. Four different arrays because A B A B repeats every half block: a template
//!   half a block off matched 14 cells of one block and all 28 over two blocks back to back,
//!   false candidates over the threshold near it in 234 of 240 trials; with four different
//!   ones 1 of 240 (DESIGN E65; FT4 has four different arrays too).
//! - The short block ([`Block::Short`], PROTOCOL 19.5): the same tones, Gray labels and
//!   frame rule, but one short192 codeword (ldpc::short_code: 24 message bytes, 576 bits
//!   sent), its own interleaver (the same rule over 0..576) and its own 4 arrays
//!   ([`COSTAS_SHORT`]), which name it to the receiver. Its 24 bytes are a compact text
//!   record ([`build_record`]): byte 0 = format (bits 7-6) | charset (bit 5, 0 UTF-8,
//!   1 KOI8-U as RFC 2319) | length (bits 4-0, text bytes, at most 21); the text; zeros to
//!   byte 21; CRC-16/CCITT-FALSE (start 0xFFFF) of bytes 0..22 big-endian in 22..24.
//!
//! Receiver behaviour (equivalent, not bit-exact): the audio mixed down by FC and low-passed
//! to complex 4 kHz ([`Baseband`]); each symbol's M tone powers from one FFT of its 2 M
//! samples; noncoherent ML soft bits with local signal and noise levels (E60: equal to the
//! block's within 1 dB, safer under fading), the noise level per tone (E71: a room's colour
//! and a carrier in band; white noise loses nothing).

use std::f64::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use crate::ldpc;
use crate::modems;
use crate::profile;

pub const FC: f64 = 1500.0;
pub const BAND_HZ: f64 = 2000.0;
pub const SR: f64 = 48000.0;
/// The complex baseband rate of the receiver (2 B: nothing at the band's edge is lost, E59).
pub const FS4: f64 = 4000.0;
pub const DECIM: usize = 12;
pub const FEC: &str = "ldpc12";
/// The long block's message bytes (one ldpc12 codeword).
pub const MESSAGE_BYTES: usize = 127;
/// The long block's 4 Costas arrays in frame order (A, B = A reversed, E, F: DESIGN E65,
/// chosen among the 200 arrays of order 7 for the fewest coinciding cells at any shift).
pub const COSTAS: [[u8; 7]; N_ARRAYS] = [
    [3, 1, 4, 0, 6, 5, 2],
    [2, 5, 6, 0, 4, 1, 3],
    [6, 4, 0, 1, 3, 2, 5],
    [1, 4, 5, 0, 2, 6, 3],
];
/// The short block's 4 arrays (DESIGN E65, coordinate descent over the 200 arrays: at most 5
/// of 28 cells coincide at any shift with two short blocks back to back or with a long
/// block, so neither block's template fits the other's frame).
pub const COSTAS_SHORT: [[u8; 7]; N_ARRAYS] = [
    [0, 6, 4, 5, 2, 1, 3],
    [6, 3, 1, 2, 4, 0, 5],
    [4, 6, 3, 2, 0, 5, 1],
    [1, 5, 0, 2, 3, 6, 4],
];
/// The room block's 4 arrays (DESIGN E74, E65's coordinate descent with the long and short
/// sets fixed: at most 4 of 28 cells coincide at any shift between a room template and a
/// long or short block, or a room block shifted against two room blocks back to back).
pub const COSTAS_ROOM: [[u8; 7]; N_ARRAYS] = [
    [2, 6, 0, 3, 5, 4, 1],
    [3, 0, 1, 6, 2, 5, 4],
    [6, 4, 1, 5, 0, 3, 2],
    [5, 3, 4, 0, 2, 1, 6],
];
/// The short room block's 4 arrays (EXPERIMENT, the two-way link's frames; the same descent with the three sets above fixed,
/// SF 6, and checked for SF 4: at most 4 of 28 cells coincide with any of them or with itself shifted).
pub const COSTAS_ROOM_SHORT: [[u8; 7]; N_ARRAYS] = [
    [2, 1, 6, 4, 5, 0, 3],
    [0, 1, 5, 3, 6, 2, 4],
    [2, 3, 0, 6, 5, 1, 4],
    [5, 0, 4, 2, 1, 3, 6],
];
/// ... of the link's receipt, plain and hopping (LINK.md 3): at most 4 and 5 of their 28 cells coincide with any other block's, at any shift.
pub const COSTAS_RECEIPT: [[u8; 7]; N_ARRAYS] = [[1, 4, 0, 5, 6, 3, 2], [4, 3, 6, 1, 2, 0, 5], [2, 3, 1, 5, 4, 6, 0], [6, 0, 3, 5, 4, 1, 2]];
pub const COSTAS_ROOM_RECEIPT: [[u8; 7]; N_ARRAYS] = [[6, 0, 2, 1, 4, 5, 3], [5, 2, 0, 6, 1, 4, 3], [1, 3, 6, 2, 0, 5, 4], [3, 5, 2, 6, 0, 1, 4]];
/// The bits of a receipt on air: the first of those its known zeros leave open ([`receipt_open`]).
pub const RECEIPT_BITS: usize = 232;
pub const K: usize = 7;
pub const N_ARRAYS: usize = 4;
pub const SFS: [u32; 3] = [4, 6, 8];
/// The room block's tone groups (PROTOCOL 19.7): frame symbol p sends in group p mod 4, a
/// contiguous quarter of the M tones, so the echo of the last 3 symbols lies on tones no
/// data symbol uses now, and the receiver adds it (DESIGN E74).
pub const ROOM_GROUPS: usize = 4;
/// The SFs that have a room block. At SF 4 by ultrasound only ([`Detector`], DECISIONS B40: up there the echo is short; the
/// audible one of 8 ms symbols outlasts 4 of them, E74).
pub const ROOM_SFS: [u32; 3] = [4, 6, 8];
/// ... and those of the short room block: the link's frame of 2.5 s, whose strong code bears what of the echo outlasts them
/// (E90), and the one of 5.5 s.
pub const ROOM_SHORT_SFS: [u32; 2] = [4, 6];

/// The blocks of PROTOCOL 19: the long one (any content, 19.2 / 19.3), the short one (a
/// compact text record, 19.5) and the room one (the long block's content, its data symbols
/// hopping over 4 tone groups for a room's echo, 19.7). The receiver tells them by their
/// Costas arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Block {
    Long,
    Short,
    Room,
    /// the short block's 24 bytes hopping as the room block does (EXPERIMENT: the frames of the two-way link that pass both
    /// an echo and a walk; SF 4, 2.5 s, and SF 6, 5.5 s)
    RoomShort,
    /// the two-way link's receipt "all of it is here" ([`receipt_message`]) in half the time: SF 4 plain, SF 4 and 6 hopping. Looked for
    /// only by a station that is linked ([`Live::only`])
    Receipt,
    RoomReceipt,
    /// the slow OFDM's block (EXPERIMENT, slow.rs): the long block's message and code, no tones
    Slow,
}

/// Every block kind, in Block-as-usize order.
pub const BLOCKS: [Block; N_BLOCKS] = [Block::Long, Block::Short, Block::Room, Block::RoomShort, Block::Receipt, Block::RoomReceipt];
const N_BLOCKS: usize = 6;

impl Block {
    /// The codeword's bits on air: 2040 (ldpc12), 576 (short192), a receipt's 232 of them.
    pub fn coded_bits(self) -> usize {
        match self {
            Block::Long | Block::Room | Block::Slow => ldpc::N,
            Block::Short | Block::RoomShort => crate::ldpc_nr::SHORT192.n_tx,
            Block::Receipt | Block::RoomReceipt => RECEIPT_BITS,
        }
    }

    /// The codeword's bits, sent or known.
    pub fn word_bits(self) -> usize {
        if self.is_receipt() { Block::Short.coded_bits() } else { self.coded_bits() }
    }

    /// Does this SF have this block (the room blocks: not all)?
    pub fn exists(self, sf: u32) -> bool {
        match self { Block::Room => ROOM_SFS.contains(&sf), Block::RoomShort | Block::RoomReceipt => ROOM_SHORT_SFS.contains(&sf), Block::Receipt => sf == 4, _ => true }
    }

    /// Do its data symbols hop over the ROOM_GROUPS groups?
    pub fn hops(self) -> bool {
        matches!(self, Block::Room | Block::RoomShort | Block::RoomReceipt)
    }

    /// The link's receipt: 8 bytes in the short code, the rest of its message known to be 0.
    pub fn is_receipt(self) -> bool {
        matches!(self, Block::Receipt | Block::RoomReceipt)
    }

    /// A record of 24 bytes in the short code?
    pub fn is_record(self) -> bool {
        matches!(self, Block::Short | Block::RoomShort) || self.is_receipt()
    }

    /// Message bytes in: 127 or 24.
    pub fn message_bytes(self) -> usize {
        self.code().message_bytes()
    }

    pub fn costas(self) -> &'static [[u8; 7]; N_ARRAYS] {
        match self {
            Block::Long => &COSTAS,
            Block::Short => &COSTAS_SHORT,
            Block::Room => &COSTAS_ROOM,
            Block::RoomShort => &COSTAS_ROOM_SHORT,
            Block::Receipt => &COSTAS_RECEIPT,
            Block::RoomReceipt => &COSTAS_ROOM_RECEIPT,
            Block::Slow => unreachable!("no tones: slow.rs"),
        }
    }

    pub fn code(self) -> &'static ldpc::Code {
        match self {
            Block::Long | Block::Room | Block::Slow => ldpc::code_of(FEC).expect("ldpc12 exists"),
            _ => ldpc::short_code(),
        }
    }

    /// The bit interleaver of this block's length ([`permutation`]), built once.
    pub fn permutation(self) -> &'static [usize] {
        static P: [std::sync::OnceLock<Vec<usize>>; N_BLOCKS + 1] = [const { std::sync::OnceLock::new() }; N_BLOCKS + 1];
        P[self as usize].get_or_init(|| {
            let p = permutation(self.coded_bits());
            if self.is_receipt() { p.into_iter().map(|i| receipt_open()[i]).collect() } else { p }
        })
    }
}

/// The bits of the short code's word that are not 0 whatever the receipt's 8 bytes are, in the word's order. The others are known: they are
/// not sent, and the receiver takes them for certain.
pub fn receipt_open() -> &'static [usize] {
    static O: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    O.get_or_init(|| {
        let mut any = vec![0u8; crate::ldpc_nr::SHORT192.n_tx / 8];
        for k in 0..8 * RECEIPT_BYTES {
            let mut m = [0u8; RECORD_BYTES];
            m[k / 8] = 0x80 >> (k % 8);
            // (a linear code: what one bit of the message touches, summed over them all)
            for (a, b) in any.iter_mut().zip(ldpc::short_code().encode(&m).expect("24 bytes")) { *a |= b; }
        }
        (0..8 * any.len()).filter(|i| any[i / 8] >> (7 - i % 8) & 1 == 1).collect()
    })
}

/// A receipt's bytes on air: 6 and their CRC-16/CCITT-FALSE.
pub const RECEIPT_BYTES: usize = 8;

/// The short code's message of a receipt: those, then zeros.
pub fn receipt_message(v: [u8; 6]) -> [u8; RECORD_BYTES] {
    let mut m = [0u8; RECORD_BYTES];
    m[..6].copy_from_slice(&v);
    m[6..8].copy_from_slice(&crate::crc::crc16_ccitt(&v, 0xFFFF).to_be_bytes());
    m
}

/// ... and back. None: no receipt.
pub fn receipt_of(m: &[u8]) -> Option<[u8; 6]> {
    let v: [u8; 6] = m.get(..6)?.try_into().ok()?;
    (m == receipt_message(v)).then_some(v)
}

/// The certain zeros of a receipt's word in its soft bits (`cw`: the short code's order).
pub(crate) fn know_zeros(cw: &mut [f64]) {
    let mut open = receipt_open().iter().peekable();
    for (i, v) in cw.iter_mut().enumerate() {
        if open.next_if(|&&o| o == i).is_none() { *v = 50.0; }
    }
}

pub fn tones(sf: u32) -> usize {
    1 << sf
}

/// Audio samples per symbol at 48 kHz (24 M).
pub fn samples_per_symbol(sf: u32) -> usize {
    if let Some(m) = crate::slow::mode(sf) { return m.symbol(); }
    tones(sf) * (SR / BAND_HZ) as usize
}

/// Bits a data symbol carries: SF, the room block SF - 2 (a tone of its group's M / 4).
pub fn bits_per_symbol(sf: u32, b: Block) -> usize {
    match b {
        Block::Room | Block::RoomShort | Block::RoomReceipt => sf as usize - 2,
        _ => sf as usize,
    }
}

/// Data symbols of a block: ceil(coded bits / bits a symbol).
pub fn n_data(sf: u32, b: Block) -> usize {
    b.coded_bits().div_ceil(bits_per_symbol(sf, b))
}

/// The first tone of frame symbol p's group: 0 for the long and short blocks (every tone),
/// (p mod 4) M / 4 for the room block.
pub fn group_base(sf: u32, b: Block, p: usize) -> usize {
    match b {
        Block::Room | Block::RoomShort | Block::RoomReceipt => (p % ROOM_GROUPS) * (tones(sf) / ROOM_GROUPS),
        _ => 0,
    }
}

/// Symbols of a block, the arrays included.
pub fn n_symbols(sf: u32, b: Block) -> usize {
    if let Some(m) = crate::slow::mode(sf) { return m.n_sym; }
    n_data(sf, b) + N_ARRAYS * K
}

/// Audio samples of one block at 48 kHz.
pub fn block_samples(sf: u32, b: Block) -> usize {
    n_symbols(sf, b) * samples_per_symbol(sf)
}

pub fn gray(v: usize) -> usize {
    v ^ (v >> 1)
}

/// The tone of a Costas pattern value c: floor((2 c + 1) M / 14).
pub fn costas_tone(c: u8, m: usize) -> usize {
    (2 * c as usize + 1) * m / 14
}

/// The frame: the arrays as (pattern, first symbol), and the frame position of every data
/// symbol in order.
pub fn layout(sf: u32, b: Block) -> (Vec<(&'static [u8; 7], usize)>, Vec<usize>) {
    let n = n_data(sf, b);
    let mut arrays = Vec::with_capacity(N_ARRAYS);
    let mut data = Vec::with_capacity(n);
    let mut p = 0;
    for (i, pat) in b.costas().iter().enumerate() {
        arrays.push((pat, p));
        p += K;
        let len = n * (i + 1) / N_ARRAYS - n * i / N_ARRAYS;
        data.extend(p..p + len);
        p += len;
    }
    (arrays, data)
}

/// The bit interleaver over 0..n (n = 2040 for the long block, 576 for the short one):
/// Fisher-Yates driven by xorshift32 seeded with (0xE60 * 2654435761 + n) mod 2^32 (as
/// jscc::permutation, its own key). A fade or a burst takes whole symbols (SF bits each):
/// spread, they land all over the codeword. Kept per block by [`Block::permutation`].
pub fn permutation(n: usize) -> Vec<usize> {
    let mut p: Vec<usize> = (0..n).collect();
    let mut x = ((0xE60u64 * 2654435761 + n as u64) & 0xFFFF_FFFF) as u32;
    for i in (1..n).rev() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        p.swap(i, (x as usize) % (i + 1));
    }
    p
}

/// The block's message bytes (127 or 24) -> its N data symbols (tone numbers). None: the
/// wrong length. The room block: each label is a tone of its symbol's group, added to the
/// group's first tone ([`group_base`] at the symbol's frame position).
pub fn data_symbols(message: &[u8], sf: u32, b: Block) -> Option<Vec<u16>> {
    let cw = b.code().encode(message)?;
    let bit = |i: usize| (cw[i / 8] >> (7 - i % 8)) & 1;
    let perm = b.permutation();
    let n_bits = b.coded_bits();
    let bits = bits_per_symbol(sf, b);
    let m = 1 << bits;
    // the inverse Gray label: the tone whose gray() is g
    let mut tone_of = vec![0u16; m];
    for s in 0..m {
        tone_of[gray(s)] = s as u16;
    }
    let (_, pos) = layout(sf, b);
    Some((0..n_data(sf, b)).map(|k| {
        let mut g = 0;
        for j in 0..bits {
            let i = k * bits + j;
            let v = if i < n_bits { bit(perm[i]) } else { 0 };
            g = (g << 1) | v as usize;
        }
        tone_of[g] + group_base(sf, b, pos[k]) as u16
    }).collect())
}

/// Data symbols -> the whole frame, the block's Costas arrays in place.
pub fn frame_symbols(data: &[u16], sf: u32, b: Block) -> Vec<u16> {
    let m = tones(sf);
    let (arrays, pos) = layout(sf, b);
    let mut out = vec![0u16; n_symbols(sf, b)];
    for (&p, &s) in pos.iter().zip(data) {
        out[p] = s;
    }
    for (pat, p0) in arrays {
        for (k, &c) in pat.iter().enumerate() {
            out[p0 + k] = costas_tone(c, m) as u16;
        }
    }
    out
}

/// The audio of symbols at 48 kHz, peak 1.0, 1 ms fades at both ends.
pub fn modulate(symbols: &[u16], sf: u32) -> Vec<f64> {
    let m = tones(sf);
    let ns = samples_per_symbol(sf);
    let mut out = Vec::with_capacity(symbols.len() * ns);
    for &s in symbols {
        let f = FC + (s as f64 - m as f64 / 2.0) * BAND_HZ / m as f64;
        let w = 2.0 * PI * f / SR;
        out.extend((0..ns).map(|n| (w * n as f64).cos()));
    }
    let r = (SR / 1000.0) as usize;
    let len = out.len();
    for i in 0..r.min(len / 2) {
        let g = 0.5 - 0.5 * (PI * i as f64 / r as f64).cos();
        out[i] *= g;
        out[len - 1 - i] *= g;
    }
    out
}

/// One block's audio: its message bytes (127 or 24) in.
pub fn modulate_block(message: &[u8], sf: u32, b: Block) -> Option<Vec<f64>> {
    if crate::slow::mode(sf).is_some() { return crate::slow::modulate_block(message, sf); }
    Some(modulate(&frame_symbols(&data_symbols(message, sf, b)?, sf, b), sf))
}

// ------------------------------------------------------------------ the modems by name

/// The experimental modems (PROTOCOL 19): name, SF, id. The id is NOT on air (the
/// preamble's symbols name the mode, E60, and the band says audible or ultrasonic): it only
/// names the modem to the apps, from the experimental range 200-254 (header::MODEM_IDS
/// stays as it is). The ultra-* ones: the ultrasonic variant (PROTOCOL 19.6).
/// The room-* ones (PROTOCOL 19.7): the room block, for a speaker and a microphone in a room
/// (its echo); ultra-room-fsk64, -fsk16: that block in the ultrasonic band (DECISIONS B24, B40; -fsk16 took the place of
/// ultra-fsk16, id 203, which the least movement destroyed).
pub const MODEMS: [(&str, u32, u8); 17] = [("fsk16", 4, 200), ("fsk64", 6, 201), ("fsk256", 8, 202),
                                          ("ultra-room-fsk16", 4, 217), ("ultra-fsk64", 6, 204), ("ultra-fsk256", 8, 205),
                                          ("room-fsk64", 6, 206), ("room-fsk256", 8, 207),
                                          ("ultra-room-fsk64", 6, 208),
                                          // (EXPERIMENT: the slow OFDM, slow.rs; its own codes for the SF)
                                          ("room-qpsk-x23", 101, 209), ("room-qpsk-x11", 102, 210), ("room-qpsk-x6", 103, 211), ("room-qpsk-x3", 104, 212),
                                          ("ultra-qpsk-x21", 111, 213), ("ultra-qpsk-x11", 112, 214), ("ultra-qpsk-x5", 113, 215), ("ultra-qpsk-x3", 114, 216)];

/// The SF of an M-FSK modem name; None for every other modem.
pub fn sf_of(modem: &str) -> Option<u32> {
    MODEMS.iter().find(|m| m.0 == modem).map(|m| m.1)
}

/// The modem name of an SF, in the audible band or the ultrasonic one.
pub fn name_of(sf: u32, ultra: bool) -> &'static str {
    MODEMS.iter().find(|m| m.1 == sf && modems::is_ultra(m.0) == ultra && !is_room(m.0)).expect("an SF of SFS").0
}

/// The modem name of a block received: the room block's room-fsk*, the others' as name_of.
pub fn modem_name(sf: u32, b: Block, ultra: bool) -> &'static str {
    match b {
        // (no modem of its own: a frame of the link alone)
        Block::RoomShort | Block::RoomReceipt if sf == 4 && !ultra => "room-fsk16",
        Block::Room | Block::RoomShort | Block::RoomReceipt => MODEMS.iter().find(|m| m.1 == sf && is_room(m.0) && modems::is_ultra(m.0) == ultra).map_or_else(|| name_of(sf, ultra), |m| m.0),
        _ => name_of(sf, ultra),
    }
}

/// A room-fsk* or ultra-room-fsk* modem (PROTOCOL 19.7; the slow OFDM's room-qpsk-x* is none): its transmitter sends room blocks only.
pub fn is_room(modem: &str) -> bool {
    modems::of(modem).is_some_and(|m| m.kind == modems::Kind::Mfsk && matches!(m.profile, "room" | "ultra-room"))
}

/// The block a modem sends its content in (a text that fits a record: the short block, if this is Long).
pub fn block_of(modem: &str) -> Block {
    if is_room(modem) { Block::Room } else if crate::slow::is_slow(modem) { Block::Slow } else { Block::Long }
}

/// ... and the block a short text goes in, as a record; None: in the modem's own block. Of the room modems ultra-room-fsk16 alone has one
/// (the link's frame of 2.5 s): -fsk64's of 5.5 s has no text of its own, its modem was made for the long block (E74).
pub fn record_block_of(modem: &str) -> Option<Block> {
    match block_of(modem) { Block::Long if is_mfsk(modem) => Some(Block::Short), Block::Room if sf_of(modem) == Some(4) => Some(Block::RoomShort), _ => None }
}

pub fn is_mfsk(modem: &str) -> bool {
    sf_of(modem).is_some()
}

/// The band on air: the tones' centres +- half a spacing (500-2500 Hz for every SF; the
/// ultrasonic variant 17 kHz higher, PROTOCOL 13).
pub fn band_hz(ultra: bool) -> (f64, f64) {
    let shift = if ultra { crate::signals::ULTRA_SHIFT_HZ } else { 0.0 };
    (FC - BAND_HZ / 2.0 + shift, FC + BAND_HZ / 2.0 + shift)
}

// ------------------------------------------------------------------ the block header (C)

/// The block header: bytes 0..5 of every block's 127 message bytes, a packet behind it.
pub const HEADER_BYTES: usize = 5;
/// The packet behind it (packet.rs, its CRC-32 over the whole message): 122 bytes.
pub const PACKET_BYTES: usize = MESSAGE_BYTES - HEADER_BYTES;
/// Fountain symbol bytes per block: 108.
pub const SYMBOL_BYTES: usize = PACKET_BYTES - crate::packet::WHOLE_OVERHEAD;
/// The only format of the header this receiver reads (flags bits 1-0).
pub const FORMAT: u8 = 0;
/// Rounds 0..7 on air (flags bits 6-4): the transmitter writes round mod 8.
pub const ROUND_MOD: usize = 8;
/// A file object of at most this many bytes is the whole file: a file cut into n >= 2
/// objects (PROTOCOL 11.1, 2048-symbol objects) has more than 1024 symbols in each.
pub const ONE_OBJECT_MAX_LEN: u32 = 1024 * SYMBOL_BYTES as u32;

/// The 2-byte part of the description a block carries: block_no mod 4.
pub const N_PARTS: usize = 4;

/// The block header's fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockHeader {
    /// the block's number in its round, from 0
    pub block_no: u16,
    /// the round's last block
    pub last: bool,
    /// the "send more" round mod 8 (0 = the transmission itself)
    pub round: u8,
    /// bytes 2 (block_no mod 4) .. +2 of the description ([`description`])
    pub part: [u8; 2],
}

impl BlockHeader {
    pub fn to_bytes(&self) -> [u8; HEADER_BYTES] {
        let b = self.block_no.to_be_bytes();
        let flags = ((self.last as u8) << 7) | ((self.round & 7) << 4) | FORMAT;
        [b[0], b[1], flags, self.part[0], self.part[1]]
    }
}

/// The transmission's 8-byte description, sent 2 bytes a block: mode, grid, width (2),
/// height (2), total_blocks (2), big-endian. For a file: grid 0x11, width = objects,
/// height 0 (as the segment header, PROTOCOL 5.1 / 10).
pub fn description(l: &crate::header::Layout, total_blocks: u16) -> [u8; 8] {
    let (w, h, t) = (l.width.to_be_bytes(), l.height.to_be_bytes(), total_blocks.to_be_bytes());
    [l.mode, (l.cols << 4) | l.rows, w[0], w[1], h[0], h[1], t[0], t[1]]
}

/// The 127 message bytes of one block.
pub fn build_message(h: &BlockHeader, codec: u8, image_id: u16, obj: u8, obj_len: u32, esi: u32, data: &[u8])
                     -> Result<Vec<u8>, crate::packet::BuildError> {
    debug_assert_eq!(data.len(), SYMBOL_BYTES);
    crate::packet::build_packet_after(&h.to_bytes(), codec, image_id, obj, obj_len, esi, data)
}

/// The message of the two-way link's `session` (header::link_mask); with the same session again: the message itself.
pub fn sealed(mut msg: Vec<u8>, session: u16) -> Vec<u8> {
    let at = msg.len() - crate::packet::CRC_SIZE;
    msg[at..].iter_mut().zip(crate::header::link_mask(session).to_be_bytes()).for_each(|(b, m)| *b ^= m);
    msg
}

/// A block's message as it was built, and the session of the link it came by: read as anybody's, then as `link`'s.
pub fn unsealed(msg: Vec<u8>, link: Option<u16>) -> Option<(Vec<u8>, Option<u16>)> {
    if parse_message(&msg).is_some() { return Some((msg, None)); }
    let own = sealed(msg, link?);
    parse_message(&own).is_some().then_some((own, link))
}

/// What a decoded block's message holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Block(BlockHeader, crate::packet::Packet),
    /// a sound message (CRC good) in a header format this receiver does not know:
    /// "a newer format: update"
    Newer(u8),
}

/// The message read back. None: not 127 bytes, the CRC-32 is wrong, or the packet's
/// version is unknown.
pub fn parse_message(msg: &[u8]) -> Option<Message> {
    if msg.len() != MESSAGE_BYTES {
        return None;
    }
    // the CRC first: the format bits of a damaged message mean nothing
    let pkt = crate::packet::parse_packet_after(msg, HEADER_BYTES);
    let crc_ok = pkt.is_some() || {
        let (all, crc) = msg.split_at(MESSAGE_BYTES - crate::packet::CRC_SIZE);
        u32::from_be_bytes(crc.try_into().unwrap()) == crate::crc::crc32(all)
    };
    if !crc_ok {
        return None;
    }
    let format = msg[2] & 3;
    if format != FORMAT {
        return Some(Message::Newer(format));
    }
    let h = BlockHeader { block_no: u16::from_be_bytes([msg[0], msg[1]]), last: msg[2] & 0x80 != 0,
                          round: (msg[2] >> 4) & 7, part: [msg[3], msg[4]] };
    Some(Message::Block(h, pkt?))
}

/// The description collected from the blocks of one transmission (a receiver that began
/// in the middle has it after at most 4 blocks).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Description {
    parts: [Option<[u8; 2]>; N_PARTS],
}

impl Description {
    /// A block's part. false: it differs from the one already heard (not the same
    /// transmission's: the caller decides).
    pub fn add(&mut self, block_no: u16, part: [u8; 2]) -> bool {
        let slot = &mut self.parts[block_no as usize % N_PARTS];
        match slot {
            Some(p) => *p == part,
            None => {
                *slot = Some(part);
                true
            }
        }
    }

    /// The layout once parts 0..2 are heard, checked as a header's (header::check_layout); a
    /// file's (codec 2) as soon as its first object tells it ([`file_layout`]).
    pub fn layout(&self) -> Option<Result<crate::header::Layout, crate::header::LayoutError>> {
        let (a, w, h) = (self.parts[0]?, self.parts[1]?, self.parts[2]?);
        Some(crate::header::check_layout(a[0], u16::from_be_bytes(w), u16::from_be_bytes(h), a[1]).and_then(|l| {
            // (a piece of 2 s of video would take minutes)
            if crate::receiver::is_live(&l) { Err(crate::header::LayoutError::Bad("live video on M-FSK".into())) } else { Ok(l) }
        }))
    }

    /// total_blocks (0 = unknown on the sender's side too).
    pub fn total_blocks(&self) -> Option<u16> {
        self.parts[3].map(u16::from_be_bytes)
    }

    /// The number of objects of a file as part 1 (width) tells it.
    pub fn file_objects(&self) -> Option<u16> {
        self.parts[1].map(u16::from_be_bytes)
    }
}

/// A file's layout (layout 3) without the description: from the objects' count when part 1
/// was heard, else 1 object when object 0 is short enough to be the whole file
/// ([`ONE_OBJECT_MAX_LEN`]). None: not known yet.
pub fn file_layout(d: &Description, obj0_len: Option<u32>) -> Option<crate::header::Layout> {
    let n = match (d.file_objects(), obj0_len) {
        (Some(n), _) if (1..=255).contains(&n) => n, // (PROTOCOL 16.3)
        (None, Some(len)) if len <= ONE_OBJECT_MAX_LEN => 1,
        _ => return None,
    };
    Some(crate::header::Layout { mode: crate::picture::LAYOUT_FILE, width: n, height: 0, cols: 1, rows: 1 })
}

// ------------------------------------------------------------------ the short block's record (19.5)

/// The short block's message, the compact text record: 24 bytes (short192's K / 8).
pub const RECORD_BYTES: usize = 24;
/// Text bytes a record holds at most (24 less byte 0 and the CRC-16).
pub const RECORD_TEXT_MAX: usize = 21;
/// The only record format this receiver reads (byte 0 bits 7-6).
pub const RECORD_FORMAT: u8 = 0;

/// The text's charset (byte 0 bit 5). KOI8-U makes a Cyrillic letter one byte, so a
/// Ukrainian text of 21 letters fits where UTF-8 would hold 10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Utf8 = 0,
    Koi8u = 1,
}

/// KOI8-U (RFC 2319) bytes 0x80..0xFF as Unicode; below 0x80 it is ASCII. Generated from
/// Python's koi8_u codec (RFC 2319: 0xAE and 0xBE are box drawing; WHATWG's "KOI8-U",
/// encoding_rs's, puts Belarusian letters there, so it is not used); test_spec checks it.
const KOI8U_HIGH: [u16; 128] = [
    0x2500, 0x2502, 0x250C, 0x2510, 0x2514, 0x2518, 0x251C, 0x2524, 0x252C, 0x2534, 0x253C,
    0x2580, 0x2584, 0x2588, 0x258C, 0x2590, 0x2591, 0x2592, 0x2593, 0x2320, 0x25A0, 0x2219,
    0x221A, 0x2248, 0x2264, 0x2265, 0x00A0, 0x2321, 0x00B0, 0x00B2, 0x00B7, 0x00F7, 0x2550,
    0x2551, 0x2552, 0x0451, 0x0454, 0x2554, 0x0456, 0x0457, 0x2557, 0x2558, 0x2559, 0x255A,
    0x255B, 0x0491, 0x255D, 0x255E, 0x255F, 0x2560, 0x2561, 0x0401, 0x0404, 0x2563, 0x0406,
    0x0407, 0x2566, 0x2567, 0x2568, 0x2569, 0x256A, 0x0490, 0x256C, 0x00A9, 0x044E, 0x0430,
    0x0431, 0x0446, 0x0434, 0x0435, 0x0444, 0x0433, 0x0445, 0x0438, 0x0439, 0x043A, 0x043B,
    0x043C, 0x043D, 0x043E, 0x043F, 0x044F, 0x0440, 0x0441, 0x0442, 0x0443, 0x0436, 0x0432,
    0x044C, 0x044B, 0x0437, 0x0448, 0x044D, 0x0449, 0x0447, 0x044A, 0x042E, 0x0410, 0x0411,
    0x0426, 0x0414, 0x0415, 0x0424, 0x0413, 0x0425, 0x0418, 0x0419, 0x041A, 0x041B, 0x041C,
    0x041D, 0x041E, 0x041F, 0x042F, 0x0420, 0x0421, 0x0422, 0x0423, 0x0416, 0x0412, 0x042C,
    0x042B, 0x0417, 0x0428, 0x042D, 0x0429, 0x0427, 0x042A
];

/// Text -> KOI8-U bytes. None: a character KOI8-U does not have.
pub fn koi8u_encode(text: &str) -> Option<Vec<u8>> {
    text.chars().map(|c| {
        if (c as u32) < 0x80 {
            return Some(c as u8);
        }
        KOI8U_HIGH.iter().position(|&u| u as u32 == c as u32).map(|i| 0x80 + i as u8)
    }).collect()
}

/// KOI8-U bytes -> text (every byte is a character).
pub fn koi8u_decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| {
        if b < 0x80 { b as char } else { char::from_u32(KOI8U_HIGH[b as usize - 0x80] as u32).expect("a char") }
    }).collect()
}

/// The record of text bytes already in their charset: byte 0 = format (bits 7-6) |
/// charset (bit 5) | length (bits 4-0); the text; zeros to byte 21; CRC-16/CCITT-FALSE
/// (start 0xFFFF: an all-zero message, what silence decodes to, fails it) of bytes 0..22,
/// big-endian in 22..24. None: more than 21 bytes.
pub fn record(text: &[u8], charset: Charset) -> Option<[u8; RECORD_BYTES]> {
    if text.len() > RECORD_TEXT_MAX {
        return None;
    }
    let mut r = [0u8; RECORD_BYTES];
    r[0] = (RECORD_FORMAT << 6) | ((charset as u8) << 5) | text.len() as u8;
    r[1..1 + text.len()].copy_from_slice(text);
    let crc = crate::crc::crc16_ccitt(&r[..RECORD_BYTES - 2], 0xFFFF);
    r[RECORD_BYTES - 2..].copy_from_slice(&crc.to_be_bytes());
    Some(r)
}

/// The record of a text (transmitter policy, PROTOCOL 19.5): UTF-8 if it fits in 21
/// bytes, else KOI8-U if every character has a byte there and it fits. None: neither
/// (the text goes out in long blocks).
pub fn build_record(text: &str) -> Option<[u8; RECORD_BYTES]> {
    record(text.as_bytes(), Charset::Utf8)
        .or_else(|| record(&koi8u_encode(text)?, Charset::Koi8u))
}

/// What a decoded short block holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Record {
    Text(String),
    /// a sound record (CRC good) in a format this receiver does not know: "a newer
    /// format: update"
    Newer(u8),
}

/// The record read back. None: not 24 bytes, the CRC-16 is wrong, or a length over 21.
/// UTF-8 that is not valid (no transmitter of ours sends it) comes with U+FFFD in place
/// of the bad bytes rather than lost: the CRC says the bytes are the ones sent.
pub fn parse_record(msg: &[u8]) -> Option<Record> {
    if msg.len() != RECORD_BYTES {
        return None;
    }
    let crc = u16::from_be_bytes([msg[RECORD_BYTES - 2], msg[RECORD_BYTES - 1]]);
    if crc != crate::crc::crc16_ccitt(&msg[..RECORD_BYTES - 2], 0xFFFF) {
        return None;
    }
    let format = msg[0] >> 6;
    if format != RECORD_FORMAT {
        return Some(Record::Newer(format));
    }
    let len = (msg[0] & 0x1F) as usize;
    if len > RECORD_TEXT_MAX {
        return None;
    }
    let text = &msg[1..1 + len];
    Some(Record::Text(if msg[0] & 0x20 == 0 { String::from_utf8_lossy(text).into_owned() } else { koi8u_decode(text) }))
}

// ------------------------------------------------------------------ receiver

/// Taps of the baseband low-pass (odd; delay (TAPS - 1) / 2 = 96 = 8 samples at 4 kHz).
const TAPS: usize = 193;
/// Its cutoff: the band +-1000 Hz plus the +-300 Hz search pass; aliases from beyond 2.7 kHz
/// fold onto +-1.3 kHz and are ~80 dB down there (Kaiser beta 8).
const CUTOFF_HZ: f64 = 2000.0;

/// 48 kHz real audio -> complex 4 kHz around FC, as it comes. Output sample j is the
/// filter's output at input sample 12 j + (TAPS - 1) / 2: i.e. sample j stands for input
/// time 12 j (the filter's delay taken out).
#[derive(Clone)]
pub struct Baseband {
    taps: Vec<f64>,
    hist: Vec<Complex64>,
    n_in: usize,
}

impl Default for Baseband {
    fn default() -> Self {
        Self::new()
    }
}

impl Baseband {
    pub fn new() -> Baseband {
        let half = (TAPS - 1) as f64 / 2.0;
        let fc = CUTOFF_HZ / SR;
        let i0 = |x: f64| -> f64 {
            // the modified Bessel function I0 by its series (enough for the window)
            let (mut s, mut t) = (1.0, 1.0);
            for k in 1..50 {
                t *= (x / 2.0) * (x / 2.0) / (k * k) as f64;
                s += t;
            }
            s
        };
        let beta = 8.0;
        let mut taps: Vec<f64> = (0..TAPS).map(|i| {
            let t = i as f64 - half;
            let sinc = if t == 0.0 { 2.0 * fc } else { (2.0 * PI * fc * t).sin() / (PI * t) };
            let r = t / half;
            sinc * i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0(beta)
        }).collect();
        let g: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|v| *v /= g);
        Baseband { taps, hist: Vec::new(), n_in: 0 }
    }

    /// Feed audio; returns the new baseband samples.
    pub fn process(&mut self, x: &[f64]) -> Vec<Complex64> {
        let mut out = Vec::with_capacity(x.len() / DECIM + 1);
        for &v in x {
            // FC / SR = 1 / 32: the mixer's phase repeats every 32 samples
            let ph = -2.0 * PI * ((self.n_in % 32) as f64) / 32.0;
            self.hist.push(Complex64::new(v * ph.cos(), v * ph.sin()));
            self.n_in += 1;
            // an output for input n_in - 1 - half = 12 j, when the whole window is in
            let centre = self.n_in as i64 - 1 - (TAPS as i64 - 1) / 2;
            if centre >= 0 && centre % DECIM as i64 == 0 {
                let w = &self.hist[self.hist.len() - TAPS.min(self.hist.len())..];
                let mut acc = Complex64::new(0.0, 0.0);
                // the first outputs: the window reaches before the audio (zeros there)
                let off = TAPS - w.len();
                for (k, z) in w.iter().enumerate() {
                    acc += z * self.taps[off + k];
                }
                // x2: the mixer halves a real tone's amplitude (the other half is at -2 FC)
                out.push(acc * 2.0);
            }
            if self.hist.len() > 4 * TAPS {
                self.hist.drain(..self.hist.len() - TAPS);
            }
        }
        out
    }

    /// Everything at once (tests, files): the audio followed by the filter's delay in zeros.
    pub fn all(x: &[f64]) -> Vec<Complex64> {
        let mut b = Baseband::new();
        let mut z = b.process(x);
        z.extend(b.process(&[0.0; TAPS]));
        z.truncate(x.len().div_ceil(DECIM));
        z
    }
}

/// The FFTs of one mode's symbols at 4 kHz (2 M points).
pub struct SymbolFft {
    sf: u32,
    fft: Arc<dyn Fft<f64>>,
    buf: Vec<Complex64>,
}

impl SymbolFft {
    pub fn new(sf: u32) -> SymbolFft {
        let l = 2 * tones(sf);
        SymbolFft { sf, fft: FftPlanner::new().plan_fft_forward(l), buf: vec![Complex64::new(0.0, 0.0); l] }
    }

    /// The M tone powers of the symbol starting at baseband sample `start` (fractional:
    /// rounded), shifted by `offset_hz`; zeros where the audio is missing.
    pub fn powers(&mut self, z4: &[Complex64], start: f64, offset_hz: f64, out: &mut [f64]) {
        let m = tones(self.sf);
        let l = 2 * m;
        let s0 = start.round() as i64;
        let w = -2.0 * PI * offset_hz / FS4;
        for (n, b) in self.buf.iter_mut().enumerate() {
            let i = s0 + n as i64;
            let v = if i >= 0 && (i as usize) < z4.len() { z4[i as usize] } else { Complex64::new(0.0, 0.0) };
            *b = v * Complex64::from_polar(1.0, w * n as f64);
        }
        self.fft.process(&mut self.buf);
        // tone s sits at (s - M / 2) B / M = (s - M / 2) bins of 2 M points at 4 kHz
        for (s, o) in out.iter_mut().enumerate().take(m) {
            let k = (s as i64 - m as i64 / 2).rem_euclid(l as i64) as usize;
            *o = self.buf[k].norm_sqr();
        }
    }
}

/// ln I0(x) for x >= 0 (Abramowitz & Stegun 9.8.1 / 9.8.2, relative error < 2e-7).
pub fn ln_i0(x: f64) -> f64 {
    if x < 3.75 {
        let t = (x / 3.75) * (x / 3.75);
        (1.0 + t * (3.5156229 + t * (3.0899424 + t * (1.2067492 + t * (0.2659732 + t * (0.0360768 + t * 0.0045813))))))
            .ln()
    } else {
        let t = 3.75 / x;
        let p = 0.39894228 + t * (0.01328592 + t * (0.00225319 + t * (-0.00157565 + t * (0.00916281
            + t * (-0.02057706 + t * (0.02635537 + t * (-0.01647633 + t * 0.00392377)))))));
        x - 0.5 * x.ln() + p.ln()
    }
}

/// The median (the mean of the two middle values of an even count). The middle is selected,
/// not the whole list sorted: the same value, and the noise levels take medians of up to
/// ~8000 values for every tone of every candidate (they were half the M-FSK receiver).
fn median(v: &mut [f64]) -> f64 {
    let n = v.len();
    let (below, &mut mid, _) = v.select_nth_unstable_by(n / 2, |a, b| a.total_cmp(b));
    if n % 2 == 1 {
        mid
    } else {
        // the lower middle value: the largest of those before the upper one
        let low = below.iter().copied().max_by(|a, b| a.total_cmp(b)).expect("n >= 2");
        0.5 * (low + mid)
    }
}

/// A window of values kept sorted while it slides: one value out, one in, instead of a new
/// sort at every step. `w` values, odd: the median is the middle one.
struct SortedWindow(Vec<f64>);

impl SortedWindow {
    fn new(values: impl Iterator<Item = f64>) -> SortedWindow {
        let mut v: Vec<f64> = values.collect();
        v.sort_unstable_by(|a, b| a.total_cmp(b));
        SortedWindow(v)
    }

    fn replace(&mut self, old: f64, new: f64) {
        let v = &mut self.0;
        // total_cmp orders every value (a NaN too), so `old`, put in before, is found
        let i = v.partition_point(|x| x.total_cmp(&old).is_lt());
        let j = v.partition_point(|x| x.total_cmp(&new).is_lt());
        if j > i {
            // the values between move one place down; `new` goes after them
            v.copy_within(i + 1..j, i);
            v[j - 1] = new;
        } else {
            v.copy_within(j..i, j + 1);
            v[j] = new;
        }
    }

    fn median(&self) -> f64 {
        self.0[self.0.len() / 2]
    }
}

/// [`rolling`] with the median.
fn rolling_median(x: &[f64], w: usize) -> Vec<f64> {
    let n = x.len();
    let w = (w.min(n).max(1)) | 1;
    let at = |i: usize, k: usize| x[(i + k).saturating_sub(w / 2).min(n - 1)];
    let mut win = SortedWindow::new((0..w).map(|k| at(0, k)));
    (0..n).map(|i| {
        if i > 0 {
            win.replace(at(i - 1, 0), at(i, w - 1));
        }
        win.median()
    }).collect()
}

/// A centred running statistic of window w (odd, at most the length), edges padded with
/// the end values (numpy's mode="edge").
fn rolling(x: &[f64], w: usize, f: impl Fn(&mut [f64]) -> f64) -> Vec<f64> {
    let n = x.len();
    let w = (w.min(n).max(1)) | 1;
    let h = w / 2;
    let mut win = vec![0.0; w];
    (0..n).map(|i| {
        for (k, v) in win.iter_mut().enumerate() {
            let j = (i + k).saturating_sub(h).min(n - 1);
            *v = x[j];
        }
        f(&mut win)
    }).collect()
}

/// A tone's local level counts as a narrow line (a carrier) when it is this many times its
/// block's level: white noise's median of >= 9 exponential bins passes 4x its mean with
/// probability ~2e-7 (5 of 9 over 4x: C(9, 5) e^-20), so white noise never sees it.
const LINE_RATIO: f64 = 4.0;

/// The noise level of every symbol and tone (E71): s2(p) as E60 "local" (each symbol's
/// median bin / ln 2, a median over ~2 s) times the tone's own level, the larger of
/// (a) the colour: the median of y / s2 over the block and the tones within +-125 Hz,
///     normalised to a median of 1 over the tones (the signal sits in a tone 1 / M of the
///     time and shifts every tone alike, so normalising cancels it: white noise gets ~1
///     everywhere, as before E71);
/// (b) a narrow line: the tone's median of y / s2 over ~0.5 s (at least 9 symbols) / ln 2,
///     used where it is LINE_RATIO times (a): a carrier drifting through the bins (E69's
///     +-15 Hz cross fsk256's 7.8 Hz bins within one block, so (a) misses it).
/// (`m_full`: the mode's M, which sets the symbol time and the tone spacing; a row may hold
/// fewer tones: the room block's group, M / 4.)
fn noise_levels(power: &[Vec<f64>], m_full: usize) -> Vec<Vec<f64>> {
    let m = power.first().map_or(1, |r| r.len());
    let t = m_full as f64 / BAND_HZ;
    let med: Vec<f64> = power.iter().map(|p| median(&mut p.clone()) / std::f64::consts::LN_2).collect();
    let s2: Vec<f64> = rolling_median(&med, (2.0 / t).round() as usize | 9).iter().map(|v| v.max(1e-30)).collect();
    let w = ((0.5 / t).round() as usize).max(9) | 1;
    let mut level = vec![vec![0.0; m]; power.len()];
    let ratio: Vec<Vec<f64>> = (0..m).map(|s| power.iter().zip(&s2).map(|(p, &n)| p[s] / n).collect()).collect();
    // the colour pooled over the tones within +-125 Hz: one tone's 72 symbols (a short
    // fsk256 block) leave its median ~17 % off, which cost white noise up to 0.4 dB (E71);
    // a room's colour changes slowly over the band, and a narrow line is (b)'s
    let h = (125.0 / (BAND_HZ / m_full as f64)).round() as usize;
    let shape: Vec<f64> = (0..m).map(|s| {
        let mut v: Vec<f64> = ratio[s.saturating_sub(h)..(s + h + 1).min(m)].concat();
        median(&mut v)
    }).collect();
    // the local level: a median of w real symbols, the window held inside the block at
    // its ends (rolling()'s edge padding repeats the first symbol h + 1 times of w, so a
    // signal tone there was its own median: a "line" that hid it, E71)
    let local: Vec<Vec<f64>> = ratio.iter().map(|r| {
        let w = w.min(r.len());
        if w % 2 == 0 {
            // (only a block shorter than the window: the window is the whole block)
            return vec![median(&mut r.clone()); r.len()];
        }
        let mut win = SortedWindow::new(r[..w].iter().copied());
        let mut a = 0;
        (0..r.len()).map(|i| {
            if i.saturating_sub(w / 2).min(r.len() - w) > a {
                win.replace(r[a], r[a + w]);
                a += 1;
            }
            win.median()
        }).collect()
    }).collect();
    let c = median(&mut shape.clone()).max(1e-30);
    for (s, loc) in local.iter().enumerate() {
        let a = (shape[s] / c).max(1e-6);
        for (p, row) in level.iter_mut().enumerate() {
            let b = loc[p] / std::f64::consts::LN_2;
            row[s] = s2[p] * if b > LINE_RATIO * a { b } else { a };
        }
    }
    level
}

/// The most a symbol's signal counts over its noise level in the soft bits (20 dB): what is
/// not noise but not in the model either (a room's echo, a tone's leakage under a steep
/// response, a device's ringing) sits ~20-35 dB under a strong signal, where the noise level
/// says nothing of it, and a symbol it beats became a CONFIDENT wrong decision (LLR at the
/// clamp) that the LDPC could not undo: blocks decoded at 10 dB and failed at 20-30 dB
/// (DESIGN E74: fsk64 / fsk256 on measured rooms and on the touching path). Near any
/// threshold a symbol has ~9 dB (fsk64 at -11 dB in 3 kHz), far under it: unchanged there.
pub const MAX_SYMBOL_SNR: f64 = 100.0;

/// Bit LLRs (positive = 0) of symbols' tone powers (rows of M), noncoherent ML per symbol
/// (E59) with a noise level n_s per tone (E71, [`noise_levels`]): log p(Y | s) =
/// ln I0(2 A |Y_s| / n_s) - A^2 / n_s + const (the second term was a constant while every
/// tone had the same noise). The signal A^2 (E60 "local"): in each symbol the tone with the
/// largest y / n, less its noise, averaged over ~0.25 s (fading changes the signal, not the
/// noise); the strongest y alone would take a carrier for the signal.
pub fn soft_bits(power: &[Vec<f64>], sf: u32) -> Vec<f64> {
    soft_bits_of(power, sf as usize, tones(sf))
}

/// soft_bits for rows of 2^bits tones of a mode of M = m_full tones (the room block: its
/// group's M / 4 tones, SF - 2 bits).
pub fn soft_bits_of(power: &[Vec<f64>], bits: usize, m_full: usize) -> Vec<f64> {
    soft_bits_over(power, &noise_levels(power, m_full), bits, m_full)
}

/// [`soft_bits_of`] with the noise level of every row and tone given.
fn soft_bits_over(power: &[Vec<f64>], level: &[Vec<f64>], bits: usize, m_full: usize) -> Vec<f64> {
    let _p = profile::span(profile::Stage::MfskSoft);
    let m = 1 << bits;
    let t = m_full as f64 / BAND_HZ;
    let sig: Vec<f64> = power.iter().zip(level).map(|(p, n)| {
        let s = (0..m).max_by(|&a, &b| (p[a] / n[a]).total_cmp(&(p[b] / n[b]))).unwrap_or(0);
        (p[s] - n[s]).max(0.01 * n[s])
    }).collect();
    let a2 = rolling(&sig, (0.25 / t).round() as usize, |w| w.iter().sum::<f64>() / w.len() as f64);
    let sfu = bits;
    let mut llr = Vec::with_capacity(power.len() * sfu);
    let mut ll = vec![0.0; m];
    let mut ex = vec![0.0; m];
    let labels: Vec<usize> = (0..m).map(gray).collect();
    for ((p, ns), &a) in power.iter().zip(level).zip(&a2) {
        for ((l, &y), &n) in ll.iter_mut().zip(p).zip(ns) {
            let n = n.max(a / MAX_SYMBOL_SNR);
            *l = ln_i0(2.0 * (a * y).sqrt() / n) - a / n;
        }
        // for every bit one of the two halves holds the symbol's largest tone, so its
        // exponentials are the same for all bits: made once
        let top = ll.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        for (e, &l) in ex.iter_mut().zip(&ll) {
            *e = (l - top).exp();
        }
        for b in 0..sfu {
            // log-sum-exp over the tones whose label has bit b = 0, and = 1
            let mut mx = [f64::NEG_INFINITY; 2];
            for (&g, &l) in labels.iter().zip(&ll) {
                let h = (g >> (sfu - 1 - b)) & 1;
                mx[h] = mx[h].max(l);
            }
            let mut sum = [0.0; 2];
            for ((&g, &l), &e) in labels.iter().zip(&ll).zip(&ex) {
                let h = (g >> (sfu - 1 - b)) & 1;
                sum[h] += if mx[h] == top { e } else { (l - mx[h]).exp() };
            }
            llr.push((mx[0] + sum[0].ln()) - (mx[1] + sum[1].ln()));
        }
    }
    llr
}

/// The data symbols' tone powers -> the block's message bytes (127 or 24), or None (the
/// LDPC did not converge). Also the decoder's iterations. The room block: its rows are the
/// groups' M / 4 tones ([`room_powers`]).
pub fn decode_powers(power: &[Vec<f64>], sf: u32, b: Block) -> (Option<Vec<u8>>, u32) {
    decode_llr(&soft_bits_of(power, bits_per_symbol(sf, b), tones(sf)), b)
}

/// The data symbols' bit LLRs (on-air order, positive = 0) -> the block's message, or None;
/// and the decoder's iterations.
fn decode_llr(llr: &[f64], b: Block) -> (Option<Vec<u8>>, u32) {
    let _p = profile::span(profile::Stage::MfskLdpc);
    let perm = b.permutation();
    let mut cw = vec![0.0; b.word_bits()];
    if b.is_receipt() { know_zeros(&mut cw); }
    for (i, &p) in perm.iter().enumerate() {
        cw[p] = llr.get(i).copied().unwrap_or(0.0).clamp(-50.0, 50.0);
    }
    b.code().decode(&cw)
}

/// The Doppler tracker's reach either side of the sync's offset line, Hz: a moving phone
/// shifts 19 kHz by up to +-17 Hz (+-5 cm at 1 Hz), and the sync's line may sit on a peak.
const TRACK_HZ: f64 = 40.0;
/// The tracker's penalty on a change of the offset between symbols, per (Hz / symbol)^2
/// (E67 "dp": a 14 Hz jump, the most a 128 ms symbol sees moving, costs ~1 noise level).
const TRACK_COST: f64 = 0.005;

/// The data symbols' powers with a per-symbol Doppler offset (E67): every symbol's
/// spectrum 4x zero-padded (quarter-bin steps) over +-TRACK_HZ around f(p); the offset path
/// chosen by dynamic programming over all symbols of the block, each scored by its known
/// tone (Costas symbols) or its strongest tone (data), divided by the local noise, less
/// TRACK_COST (change in Hz)^2 between neighbours. Then each data symbol's tones at its
/// symbol's offset. For a block that did not decode with the sync's line alone (a moving
/// phone: the offset swings faster than the line follows): fsk64 on a moving phone
/// -7.5 -> -10.2 dB in E67's prototype. A still signal decodes without it (the tracker
/// follows some noise: 1-2 dB worse there).
pub fn block_powers_tracked(z4: &[Complex64], sf: u32, b: Block, t: impl Fn(f64) -> f64, f: impl Fn(f64) -> f64)
                            -> Vec<Vec<f64>> {
    let _p = profile::span(profile::Stage::MfskTrack);
    let m = tones(sf);
    let l = 2 * m;                                   // one symbol at 4 kHz, bins of 1 / T
    let pad = 4;
    let lp = pad * l;
    let fft = FftPlanner::new().plan_fft_forward(lp);
    let (arrays, data) = layout(sf, b);
    let n = n_symbols(sf, b);
    let mut known = vec![usize::MAX; n];            // the Costas symbols' tones
    for &(pat, p0) in &arrays {
        for (k, &c) in pat.iter().enumerate() {
            known[p0 + k] = costas_tone(c, m);
        }
    }
    let df = FS4 / lp as f64;                        // Hz per quarter bin
    let dmax = (TRACK_HZ / df).ceil() as i64;
    let nd = (2 * dmax + 1) as usize;
    // index of tone s at offset d in a spectrum (negative frequencies wrap)
    let idx = |s: usize, d: i64| ((s as i64 - m as i64 / 2) * pad as i64 + d).rem_euclid(lp as i64) as usize;
    let mut buf = vec![Complex64::new(0.0, 0.0); lp];
    let mut spec: Vec<Vec<f64>> = Vec::with_capacity(n);
    let mut med = Vec::with_capacity(n);
    for p in 0..n {
        let s0 = t(p as f64).round() as i64;
        let w = -2.0 * PI * f(p as f64) / FS4;
        for (k, v) in buf.iter_mut().enumerate() {
            let i = s0 + k as i64;
            *v = if k < l && i >= 0 && (i as usize) < z4.len() {
                z4[i as usize] * Complex64::from_polar(1.0, w * k as f64)
            } else {
                Complex64::new(0.0, 0.0)
            };
        }
        fft.process(&mut buf);
        let row: Vec<f64> = buf.iter().map(|c| c.norm_sqr()).collect();
        // the noise: the median of the band's independent bins (every pad-th) / ln 2
        let mut v: Vec<f64> = (0..m).map(|s| row[idx(s, 0)]).collect();
        med.push(median(&mut v) / std::f64::consts::LN_2);
        spec.push(row);
    }
    let t_sym = m as f64 / BAND_HZ;
    let noise = rolling_median(&med, (2.0 / t_sym).round() as usize | 9);
    // dynamic programming over (symbol, offset)
    let score = |p: usize, d: i64| -> f64 {
        let r = &spec[p];
        let v = if known[p] != usize::MAX { r[idx(known[p], d)] } else { (0..m).map(|s| r[idx(s, d)]).fold(0.0, f64::max) };
        v / noise[p].max(1e-30)
    };
    let cost: Vec<f64> = (0..nd).map(|k| TRACK_COST * (k as f64 * df).powi(2)).collect();
    let mut acc: Vec<f64> = (0..nd).map(|j| score(0, j as i64 - dmax)).collect();
    let mut back = vec![vec![0u16; nd]; n];
    for p in 1..n {
        let mut next = vec![0.0; nd];
        for j in 0..nd {
            let (mut best, mut arg) = (f64::NEG_INFINITY, 0);
            for (i, &a) in acc.iter().enumerate() {
                let v = a - cost[j.abs_diff(i)];
                if v > best {
                    (best, arg) = (v, i);
                }
            }
            back[p][j] = arg as u16;
            next[j] = best + score(p, j as i64 - dmax);
        }
        acc = next;
    }
    let mut path = vec![0usize; n];
    path[n - 1] = (0..nd).max_by(|&a, &b| acc[a].total_cmp(&acc[b])).unwrap_or(0);
    for p in (1..n).rev() {
        path[p - 1] = back[p][path[p]] as usize;
    }
    data.iter().map(|&p| (0..m).map(|s| spec[p][idx(s, path[p] as i64 - dmax)]).collect()).collect()
}

/// The data symbols' powers of a block whose symbol p starts at baseband sample t(p) with
/// offset f(p) Hz.
pub fn block_powers(z4: &[Complex64], sf: u32, b: Block, t: impl Fn(f64) -> f64, f: impl Fn(f64) -> f64)
                    -> Vec<Vec<f64>> {
    let (_, pos) = layout(sf, b);
    let mut fft = SymbolFft::new(sf);
    let m = tones(sf);
    pos.iter().map(|&p| {
        let mut row = vec![0.0; m];
        fft.powers(z4, t(p as f64), f(p as f64), &mut row);
        row
    }).collect()
}

/// Every frame symbol's M tone powers, and ROOM_GROUPS - 1 symbols after the block (its
/// last symbols' echo; zeros where the audio is missing), symbol p at baseband sample t(p)
/// with offset f(p) Hz: the room block's input to [`room_powers`].
pub fn frame_powers(z4: &[Complex64], sf: u32, b: Block, t: impl Fn(f64) -> f64, f: impl Fn(f64) -> f64)
                    -> Vec<Vec<f64>> {
    let mut fft = SymbolFft::new(sf);
    let m = tones(sf);
    (0..n_symbols(sf, b) + ROOM_GROUPS - 1).map(|p| {
        let mut row = vec![0.0; m];
        fft.powers(z4, t(p as f64), f(p as f64), &mut row);
        row
    }).collect()
}

/// The room's echo in symbol steps, measured on the block's own Costas arrays (known tones,
/// all different within an array): w[d] = the power on a cell's tone d symbols after it, less
/// the noise, over the same at the cell, summed over the 28 cells; w[0] = 1, each clamped to
/// 0..1 (DESIGN E74: the echo profile, ~0.1-0.6 at d = 1 in a room, ~0 on a cable).
pub fn echo_profile(frame: &[Vec<f64>], sf: u32, b: Block) -> [f64; ROOM_GROUPS] {
    let m = tones(sf);
    let noise: Vec<f64> = frame.iter().map(|r| median(&mut r.clone()) / std::f64::consts::LN_2).collect();
    let (arrays, _) = layout(sf, b);
    let mut num = [0.0; ROOM_GROUPS];
    for &(pat, p0) in &arrays {
        for (k, &c) in pat.iter().enumerate() {
            let (p, tone) = (p0 + k, costas_tone(c, m));
            for (d, v) in num.iter_mut().enumerate() {
                if let Some(r) = frame.get(p + d) {
                    *v += r[tone] - noise[p + d];
                }
            }
        }
    }
    let mut w = [0.0; ROOM_GROUPS];
    w[0] = 1.0;
    if num[0] > 0.0 {
        for d in 1..ROOM_GROUPS {
            w[d] = (num[d] / num[0]).clamp(0.0, 1.0);
        }
    }
    w
}

/// The room block's data rows from its frame rows ([`frame_powers`]): for the data symbol at
/// frame position p (group g = p mod 4), tone s of the group: sum over d = 0..4 of
/// w[d] x frame[p + d][g M / 4 + s], w the echo profile ([`echo_profile`]). The symbols after
/// p send in other groups, so these bins hold p's own echo (and noise), which the sum
/// gathers: a noncoherent RAKE (DESIGN E74; on plain M-FSK it lost, E68, because the next
/// symbols' own tones sat there).
pub fn room_powers(frame: &[Vec<f64>], sf: u32, b: Block) -> Vec<Vec<f64>> {
    gathered(frame, &echo_profile(frame, sf, b), sf, b)
}

/// A hopping block's frame rows ([`frame_powers`]) -> its message bytes, or None; and the decoder's iterations.
/// The noise of a tone is measured on that tone over the whole frame, and gathered as its power is. Measured on the data
/// rows, as a plain block's, the same place in four groups, 500 Hz apart, was one tone: run 78 lost a room-fsk64 block
/// at -7.5 dB, 5 dB over its threshold, for the room's noise was all in the lowest group (DESIGN E114).
pub fn decode_room(frame: &[Vec<f64>], sf: u32, b: Block) -> (Option<Vec<u8>>, u32) {
    let w = echo_profile(frame, sf, b);
    let (power, level) = (gathered(frame, &w, sf, b), gathered(&noise_levels(frame, tones(sf)), &w, sf, b));
    decode_llr(&soft_bits_over(&power, &level, bits_per_symbol(sf, b), tones(sf)), b)
}

/// [`room_powers`]' sum with the echo profile `w`, of any values given for every symbol and tone of the frame.
fn gathered(frame: &[Vec<f64>], w: &[f64; ROOM_GROUPS], sf: u32, b: Block) -> Vec<Vec<f64>> {
    let q = tones(sf) / ROOM_GROUPS;
    let (_, pos) = layout(sf, b);
    pos.iter().map(|&p| {
        let base = group_base(sf, b, p);
        (0..q).map(|s| w.iter().enumerate().filter_map(|(d, &wd)| frame.get(p + d).map(|r| wd * r[base + s])).sum())
            .collect()
    }).collect()
}

/// The echo one symbol later (A w[1]) at least this times its tone's noise level for
/// [`decode_echo`] to run: under the noise the echo changes nothing a sequence could explain.
const ECHO_MIN: f64 = 1.0;
/// The candidates of a block (best first) that try [`decode_echo`] once all failed the other
/// ways: not SF 4, whose echo spans tens of 8 ms symbols and fills every tone (E75: no gain).
const ECHO_TRIES: usize = 2;
/// ... and only with a score of at least this (mean Costas cell over the noise, ~13.9 at
/// most): the echo (~8 dB under the signal) matters only over the noise of its tone, i.e. a
/// block ~9 dB over its white-noise threshold, scoring ~13 (fsk64 at -11 dB scores ~6, at -8
/// ~10; fsk256 at -15 ~8.5). Under it the plain path is already the right model. Live: the
/// rescued blocks scored 11.3-13.9, the candidates that are not blocks (the data mimic the
/// arrays) at most 6.0: 8 tries ~1 in 20 of them (E75).
const ECHO_MIN_SCORE: f64 = 8.0;
const MAX_LOG: bool = true;

/// ln f(y | lam) - ln f(y | 0) of a tone's power y with an expected signal power lam over a
/// noise level n (noncoherent: the Rician density over the Rayleigh one).
fn evidence(y: f64, lam: f64, n: f64) -> f64 {
    ln_i0(2.0 * (y.max(0.0) * lam).sqrt() / n) - lam / n
}

/// A plain (long or short) block of SF 6 / 8 through a room's echo, decoded by a sequence
/// estimator instead of symbol by symbol (DESIGN E75). Symbol n's echo lies on its own tone
/// for the next symbols (w[d] of its power d symbols later, [`echo_profile`] from the block's
/// Costas cells): symbol by symbol, that echo rivals symbol n + 1's own tone (the far room,
/// live: 26-38 % symbol errors, the previous tone ~8 dB under the own one; no block decoded,
/// though the waterfall showed every symbol). Here every row is explained by a sequence:
/// a trellis over the previous symbol (M states), the echo of 2 and 3 symbols back from each
/// state's forward survivor (per-survivor processing); a tone's expected power the sum of
/// what lands on it (A w[d]), the evidence of a row the Rician terms of those tones. Forward-
/// backward (the backward pass on the same survivors) -> symbol posteriors -> Gray bit LLRs
/// -> the LDPC. The echo is then evidence for the symbol it belongs to. Live far room 9 / 9
/// blocks (were 0); E74's rooms: fsk64 from -2 dB at 1 m and 0 dB at 2-3 m (never before);
/// white noise and the touching path unchanged. Rows: [`frame_powers`] (the frame and 3 after).
pub fn decode_echo(frame: &[Vec<f64>], sf: u32, b: Block) -> (Option<Vec<u8>>, u32) {
    let _p = profile::span(profile::Stage::MfskEcho);
    let m = tones(sf);
    let n = n_symbols(sf, b);
    if frame.len() < n {
        return (None, 0);
    }
    let (arrays, pos) = layout(sf, b);
    let mut known = vec![usize::MAX; n];
    for &(pat, p0) in &arrays {
        for (k, &c) in pat.iter().enumerate() {
            known[p0 + k] = costas_tone(c, m);
        }
    }
    let w = echo_profile(frame, sf, b);
    let level = noise_levels(&frame[..n], m);
    // the signal: the Costas cells' power over their noise (a fade within the block is the
    // LDPC's: a local estimate would follow the echo too)
    let (mut sum, mut lev, mut cnt) = (0.0f64, 0.0f64, 0.0f64);
    for (p, &t) in known.iter().enumerate() {
        if t != usize::MAX {
            sum += frame[p][t] - level[p][t];
            lev += level[p][t];
            cnt += 1.0;
        }
    }
    let (a, lev) = (sum / cnt.max(1.0), lev / cnt.max(1.0));
    if a < lev {
        // the cells not over their noise: no block here (a detector's candidate in noise).
        // With A ~ 0 every LLR is ~0, and the all-zero codeword satisfies the parity: a
        // "decoded" block the CRC would reject later, after it had silenced the detector.
        return (None, 0);
    }
    if a * w[1] < ECHO_MIN * lev {
        // the echo under the noise of its tone: symbol by symbol was already the right model
        // (and failed for another reason); nothing for the sequence to explain
        return (None, 0);
    }
    let noise: Vec<Vec<f64>> = level.iter().map(|r| r.iter().map(|&v| v.max(a / MAX_SYMBOL_SNR)).collect()).collect();
    const NONE: u16 = u16::MAX;
    // surv[p][j] = (x[p-2], x[p-3]) of the survivor ending x[p-1] = ?, x[p] = j; pred[p][j] = x[p-1]
    let mut pred = vec![vec![NONE; m]; n];
    let mut surv = vec![vec![[NONE; 2]; m]; n];
    // the evidence of row p for (i = x[p-1], j = x[p]), i's survivor's earlier symbols e
    let row_gamma = |p: usize, e: &[[u16; 2]], out: &mut Vec<f64>| {
        let (y, nz) = (&frame[p], &noise[p]);
        let f1: Vec<f64> = (0..m).map(|j| evidence(y[j], a, nz[j])).collect();
        for i in 0..m {
            // the terms that do not depend on j: x[p-1] (w1), x[p-2] (w2), x[p-3] (w3), merged
            let mut terms: [(usize, f64); 3] = [(i, a * w[1]), (usize::MAX, 0.0), (usize::MAX, 0.0)];
            let mut k = 1;
            for (d, &s) in e[i].iter().enumerate() {
                if s != NONE && w[d + 2] > 0.0 {
                    let s = s as usize;
                    if let Some(t) = terms[..k].iter_mut().find(|t| t.0 == s) {
                        t.1 += a * w[d + 2];
                    } else {
                        terms[k] = (s, a * w[d + 2]);
                        k += 1;
                    }
                }
            }
            let base: f64 = terms[..k].iter().map(|&(s, l)| evidence(y[s], l, nz[s])).sum();
            for j in 0..m {
                out[i * m + j] = if known[p] != usize::MAX && j != known[p] {
                    f64::NEG_INFINITY
                } else if let Some(&(_, l)) = terms[..k].iter().find(|t| t.0 == j) {
                    // x[p] on a tone the echo also lands on: one bin, the powers add
                    base - evidence(y[j], l, nz[j]) + evidence(y[j], l + a, nz[j])
                } else {
                    base + f1[j]
                };
            }
        }
    };
    // log-sum-exp of a slice (the max first: no overflow; all -inf stays -inf)
    let lse = |v: &[f64]| -> f64 {
        let mx = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if mx == f64::NEG_INFINITY { mx } else { mx + v.iter().map(|x| (x - mx).exp()).sum::<f64>().ln() }
    };
    let mut col = vec![0.0; m];
    let mut alpha = vec![vec![f64::NEG_INFINITY; m]; n];
    for j in 0..m {
        if known[0] == usize::MAX || known[0] == j {
            alpha[0][j] = evidence(frame[0][j], a, noise[0][j]);
        }
    }
    let mut g = vec![0.0; m * m];
    for p in 1..n {
        let e: Vec<[u16; 2]> = (0..m).map(|i| if p >= 2 { [pred[p - 1][i], surv[p - 1][i][0]] } else { [NONE; 2] }).collect();
        row_gamma(p, &e, &mut g);
        for j in 0..m {
            let mut best = (f64::NEG_INFINITY, 0usize);
            for i in 0..m {
                col[i] = alpha[p - 1][i] + g[i * m + j];
                if col[i] > best.0 {
                    best = (col[i], i);
                }
            }
            alpha[p][j] = if MAX_LOG { best.0 } else { lse(&col) };
            pred[p][j] = best.1 as u16;
            surv[p][j] = e[best.1];
        }
        let mx = alpha[p].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if mx.is_finite() {
            alpha[p].iter_mut().for_each(|v| *v -= mx);
        }
    }
    let mut beta = vec![0.0; m];
    let mut post = vec![vec![0.0; m]; n];
    post[n - 1] = alpha[n - 1].clone();
    for p in (1..n).rev() {
        let e: Vec<[u16; 2]> = (0..m).map(|i| if p >= 2 { [pred[p - 1][i], surv[p - 1][i][0]] } else { [NONE; 2] }).collect();
        row_gamma(p, &e, &mut g);
        let mut nb: Vec<f64> = (0..m).map(|i| {
            for j in 0..m {
                col[j] = g[i * m + j] + beta[j];
            }
            if MAX_LOG { col.iter().copied().fold(f64::NEG_INFINITY, f64::max) } else { lse(&col) }
        }).collect();
        let mx = nb.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if mx.is_finite() {
            nb.iter_mut().for_each(|v| *v -= mx);
        }
        beta = nb;
        for i in 0..m {
            post[p - 1][i] = alpha[p - 1][i] + beta[i];
        }
    }
    // symbol posteriors -> Gray bit LLRs of the data symbols
    let bits = sf as usize;
    let mut llr = Vec::with_capacity(pos.len() * bits);
    let (mut v0, mut v1) = (Vec::with_capacity(m), Vec::with_capacity(m));
    for &p in &pos {
        for bt in 0..bits {
            v0.clear();
            v1.clear();
            for (s, &l) in post[p].iter().enumerate() {
                if (gray(s) >> (bits - 1 - bt)) & 1 == 1 { v1.push(l) } else { v0.push(l) }
            }
            llr.push(lse(&v0) - lse(&v1));
        }
    }
    decode_llr(&llr, b)
}

// ------------------------------------------------------------------ sync (step 2)

/// The detector's threshold: the mean Costas cell over the noise (noise alone ~1). E60: 1 h
/// of white noise never above 2.1; the true frame at the data's threshold >= 3.6; on the
/// live corpus 3-111 false starts an hour (one LDPC decode each).
pub const THRESHOLD: f64 = 3.5;
/// ... of room-fsk16's short block: its strong code decodes 2 dB below the level at which its arrays reach 3.5, so the search was its limit
/// (half heard at -7.9 dB, now -9.2: DESIGN E109). White noise never reached 2.5 in 3 h; on live recordings 4 times as many tries, each held to its CRC.
const THRESHOLD_ROOM16: f64 = 2.7;

fn threshold(sf: u32, b: Block) -> f64 {
    if sf == 4 && matches!(b, Block::RoomShort | Block::RoomReceipt) { THRESHOLD_ROOM16 } else { THRESHOLD }
}

/// Candidates tried per block, best first (E60: the data can mimic the arrays on a fading
/// channel; the true frame was always among 8).
pub const N_CANDIDATES: usize = 8;
/// Frames scored after the best candidate before it is tried alone (try_ripe): 2 symbols,
/// past its peak (a block's score is high over +-1 symbol around its start).
const EARLY_FRAMES: usize = 8;
/// [`Detector::look_ahead`]: whose short blocks, and every how many new frames (0.1 s).
const AHEAD_SF: u32 = 4;
const AHEAD_BLOCKS: [Block; 4] = [Block::Short, Block::RoomShort, Block::Receipt, Block::RoomReceipt];
const AHEAD_FRAMES: usize = 50;
/// The offsets searched, Hz (as today's preamble).
pub const SEARCH_HZ: f64 = 300.0;
/// A cell counts at most this many times the noise (13 dB): a few very strong cells (speech
/// harmonics, a click) cannot make a score alone (E60, live corpus).
const CELL_CAP: f32 = 20.0;
/// What radios do; a fit beyond is a noisy anchor, clamped (E60).
const MAX_PPM: f64 = 200.0;
const MAX_DRIFT_HZ_PER_S: f64 = 3.0 / 60.0;

/// A block found and decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub sf: u32,
    /// which block (its Costas arrays said so): the message is 127 or 24 bytes
    pub block: Block,
    /// where its first symbol starts, in samples of the 48 kHz audio fed (absolute)
    pub start: i64,
    pub offset_hz: f64,
    pub score: f64,
    /// the block's message bytes (127, or 24 for the short block)
    pub message: Vec<u8>,
    pub iterations: u32,
    /// the block's symbols for the apps' symbol map (display only; None: not decoded)
    pub map: Option<SymbolMap>,
    /// the slow OFDM's points, its copies added up (ofdm_rx::Constellation's; empty: M-FSK)
    pub points: Vec<i16>,
    /// a short block's and fsk16's SNR ([`frame_snr_db`]), for the two-way link; None: not measured
    pub snr_db: Option<f64>,
    /// the slow OFDM's: how fast its channel changed, radians a second (wiener::Cells::turns)
    pub turns: Option<f64>,
}

/// The SNR (3 kHz, mean power) of a decoded block: the tones sent against the median of the others (at most a neighbour
/// away from none of the symbols around: they leak). `frame`: its symbols' powers, `message` its bytes. In an echo or with
/// a clock error the leaks count as noise, so it saturates at 15-20 dB. None: the message is not a block's.
pub fn frame_snr_db(frame: &[Vec<f64>], message: &[u8], sf: u32, b: Block) -> Option<f64> {
    let (m, n) = (tones(sf), n_symbols(sf, b));
    if frame.len() < n || frame.iter().take(n).any(|r| r.len() != m) { return None; }
    let sent = frame_symbols(&data_symbols(message, sf, b)?, sf, b);
    let (mut signal, mut noise) = (0.0, vec![]);
    for (i, row) in frame[..n].iter().enumerate() {
        signal += row[sent[i] as usize] / n as f64;
        let near = |t: usize| sent[i.saturating_sub(1)..(i + 2).min(n)].iter().any(|&s| t.abs_diff(s as usize) <= 1);
        noise.extend((0..m).filter(|&t| !near(t)).map(|t| row[t]));
    }
    // (the median of noise powers is ln 2 of their mean)
    let mean = median(&mut noise) / std::f64::consts::LN_2;
    let cell_hz = SR / samples_per_symbol(sf) as f64;
    Some(10.0 * (((signal - mean) / mean.max(1e-30)).max(1e-3) * cell_hz / 3000.0).log10())
}

/// The cells of a [`SymbolMap`] span this many dB above the noise floor (0 .. 255).
pub const MAP_RANGE_DB: f64 = 30.0;

/// A decoded block's symbols, for the apps' symbol map (the author, 2026-12-20: which tones
/// the receiver picked wrong; DESIGN E75's marked spectrograms, live). Display only: nothing
/// in the receiver reads it. Fixed size for the block's mode (at most 288 x 256 cells).
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolMap {
    pub tones: usize,
    /// per frame symbol (the arrays included), its `tones` cells: the power in dB above the
    /// noise floor (the median cell) over [`MAP_RANGE_DB`], as 0 .. 255
    pub levels: Vec<u8>,
    /// the tone each symbol carried: the decoded message coded again (exact: its CRC passed)
    pub sent: Vec<u16>,
    /// the tone the hard decision picks: the strongest of the symbol's tones (a room
    /// block's: of its group's M / 4)
    pub picked: Vec<u16>,
    /// the first symbol of each Costas array (K symbols each): the known tones
    pub arrays: Vec<u16>,
}

/// The [`SymbolMap`] of a decoded block from its frame powers ([`frame_powers`]: one row a
/// symbol, extra rows past the block ignored). None: the message is not a block's.
pub fn symbol_map(frame: &[Vec<f64>], message: &[u8], sf: u32, b: Block) -> Option<SymbolMap> {
    let m = tones(sf);
    let n = n_symbols(sf, b);
    if frame.len() < n || frame.iter().take(n).any(|r| r.len() != m) {
        return None;
    }
    let sent = frame_symbols(&data_symbols(message, sf, b)?, sf, b);
    let db = |p: f64| 10.0 * p.max(1e-30).log10();
    let mut all: Vec<f64> = frame[..n].iter().flatten().map(|&p| db(p)).collect();
    let floor = {
        let mut s = all.clone();
        s.sort_by(f64::total_cmp);
        s[s.len() / 2]
    };
    let levels = all.iter_mut().map(|d| (((*d - floor) / MAP_RANGE_DB).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let (arr, pos) = layout(sf, b);
    let mut data_at = vec![false; n];
    for &p in &pos {
        data_at[p] = true;
    }
    let picked = (0..n).map(|p| {
        // a room block's data symbol: its group only (an array's tone may be any)
        let (lo, w) = if b.hops() && data_at[p] { (group_base(sf, b, p), m / ROOM_GROUPS) } else { (0, m) };
        let row = &frame[p][lo..lo + w];
        (lo + (0..w).max_by(|&x, &y| row[x].total_cmp(&row[y])).unwrap_or(0)) as u16
    }).collect();
    Some(SymbolMap { tones: m, levels, sent, picked, arrays: arr.iter().map(|a| a.1 as u16).collect() })
}

/// The early hint's threshold: the score of a block's first TWO arrays alone (ROADMAP 4), a
/// block's start reported before the block can decode, for the apps' zoom and progress.
/// DESIGN E72: never reached on 4 h of white noise (max 3.2), 4.9 h of live audio without
/// M-FSK (max 7.8) or inside simulated M-FSK transmissions (max 8.3); every block start at
/// 6 dB over the decode threshold above it. The second array sits a quarter block in: the
/// hint comes then (fsk64 ~3 s).
pub const HINT_THRESHOLD: f64 = 8.5;
/// The strong signal's earlier hint: the FIRST array alone (DESIGN E73), its score capped
/// at 13.86 (all 7 cells at CELL_CAP). Ordinary sounds score up to 11.4 on it (5.7 h of
/// live audio without M-FSK), white noise 4.5; every block start at 12 dB over the decode
/// threshold reaches it, fsk64 / fsk256 mostly already at 6 dB. It comes a symbol after
/// the array (fsk64 ~0.3 s from the start) instead of a quarter block.
pub const HINT1_THRESHOLD: f64 = 13.0;
/// The hint's tiers, each on its own: (the first arrays it scores, its threshold). Both
/// report; the stream says a block's first hint only (stream_mfsk).
/// The arrays the early end's probe scores (the next block's first two: Detector::probe).
const PROBE_ARRAYS: usize = 2;
pub const HINT_TIERS: [(usize, f64); 2] = [(1, HINT1_THRESHOLD), (2, HINT_THRESHOLD)];

/// One tier of the early hint (Detector::hint_frames), its own state per block kind.
#[derive(Debug, Clone)]
struct HintTier {
    arrays: usize,
    threshold: f64,
    /// per block (Block as usize): the next frame to score with the first `arrays` arrays
    /// alone (ahead of next_score: their cells end sooner)
    next: [usize; N_BLOCKS],
    /// the best frame above the threshold of the run going on, not reported yet
    best: [Option<(usize, f64, i64)>; N_BLOCKS],
    /// the last hint reported (frame, score): for an array's length after it, only a
    /// better frame makes a new one (a plateau of capped cells is one hint; a block's start
    /// right after a false hint in the data before it is not lost)
    quiet: [(usize, f64); N_BLOCKS],
}

impl HintTier {
    fn new(arrays: usize, threshold: f64) -> HintTier {
        HintTier { arrays: arrays.clamp(1, N_ARRAYS), threshold, next: [0; N_BLOCKS], best: [None; N_BLOCKS], quiet: [(0, 0.0); N_BLOCKS] }
    }
}

/// A block's start seen in its first arrays only (not decoded: a hint, never data).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hint {
    pub sf: u32,
    pub block: Block,
    /// where the block's first symbol starts, in samples of the 48 kHz audio fed (absolute)
    pub start: i64,
    pub offset_hz: f64,
    pub score: f64,
}

/// An expected block start scored with its first two arrays (Detector::probe): the early
/// end (ROADMAP 4). A score at the noise's level (~1) = no block there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    pub sf: u32,
    pub block: Block,
    /// the start asked about (samples of the 48 kHz audio fed, absolute)
    pub start: i64,
    /// the best over +-2 frames (half a symbol) and +-2 half bins of the offset asked
    pub score: f64,
}

/// A frame above the threshold, not tried yet: its frame, score (capped cells), energy
/// (the same cells uncapped: only a tie-break) and offset in half bins.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    t: usize,
    score: f64,
    energy: f64,
    o: i64,
}

impl Candidate {
    /// The score first, the energy on a tie.
    fn rank(&self, other: &Candidate) -> std::cmp::Ordering {
        self.score.total_cmp(&other.score).then(self.energy.total_cmp(&other.energy))
    }
}

/// One mode's detector, fed the baseband as it comes (E60's receiver made streaming):
/// 1. |FFT|^2 of one-symbol windows (2 M samples) every quarter symbol, at half-bin steps
///    (FFT 4 M), the bins of the band +- the search kept;
/// 2. each cell divided by its noise reference, the largest of: the frame's median over the
///    band, the bin's median over ~2 s (a steady tone lifts its own bin), and a floor 30 dB
///    under the typical frame (digital silence); then capped (CELL_CAP);
/// 3. the score of frame t, offset o = the mean of the 28 Costas cells (the 4
///    arrays at their places in the block), times ln 2 (a median-normalised exponential has mean
///    1 / ln 2): noise alone ~1. Each frame is scored twice, with the long block's arrays and
///    with the short block's (PROTOCOL 19.5): the same spectrogram, two templates. Frames
///    above THRESHOLD are candidates of that block;
/// 4. per block, half a block after the best pending candidate near the earliest one (within
///    half a block of it), the candidates within half a block of it, best first, at least a
///    symbol apart, up to N_CANDIDATES: each array refined alone (time T/32, frequency 1/32
///    bin), time and frequency as lines over the block, the block demodulated and decoded;
///    the first that decodes is the block. Before that: the best pending candidate alone,
///    as soon as its own block's audio is here, again when a better one is (RX-41 / RX-43,
///    try_ripe). A decoded
///    block's span makes no new candidates of either block (the next block starts where
///    it ends), and the other block's candidates inside it go (E65: a strong block lifts the other template to ~7, never to a decode).
pub struct Detector {
    sf: u32,
    /// it hears the ultrasonic band, moved down
    ultra: bool,
    m: usize,
    /// window = one symbol at 4 kHz (2 M), hop = l / 4
    l: usize,
    hop: usize,
    /// offsets searched, half bins either side
    nu: usize,
    /// bins kept: d = -(M + nu) ..= M + nu half bins around FC
    span: usize,
    fft: Arc<dyn Fft<f64>>,
    work: Vec<Complex64>,
    /// the baseband from absolute sample z_base on
    z: Vec<Complex64>,
    z_base: usize,
    /// the next frame to compute (absolute frame index; frame i starts at sample i hop)
    next_frame: usize,
    /// frames waiting for their ~2 s block's bin medians: power per kept bin
    raw: Vec<Vec<f32>>,
    /// the look ahead of that block ([`Detector::look_ahead`]): the block before it, how many frames were here at the last
    /// look, its best candidate that failed, and the frames of the blocks it decoded
    before: Vec<Vec<f32>>,
    looked: [usize; AHEAD_BLOCKS.len()],
    failed: [Option<Candidate>; AHEAD_BLOCKS.len()],
    ahead: Vec<(usize, usize)>,
    /// (a test compares with and without)
    looks_ahead: bool,
    /// the kinds of block looked for (Block as usize; [`Live::only`])
    wanted: [bool; N_BLOCKS],
    /// frames per normalisation block (~2 s, at least 16)
    blk: usize,
    /// the recent blocks' median frame level (the floor's reference)
    typical: std::collections::VecDeque<f64>,
    /// normalised frames from absolute frame pn_base on
    pn: std::collections::VecDeque<Vec<f32>>,
    pn_base: usize,
    /// the next frame to score, per template (Block as usize): the short one runs ahead,
    /// so a short block right after a long one may be reported first
    next_score: [usize; N_BLOCKS],
    /// the cells of each block's template (Block as usize): (frame, half bin from FC)
    cells: [Vec<(usize, i64)>; N_BLOCKS],
    /// per block (Block as usize): candidates above the threshold, not tried yet
    pending: [Vec<Candidate>; N_BLOCKS],
    /// no candidates before this frame (inside a decoded block)
    quiet_until: usize,
    /// per block (Block as usize): the candidates tried early that failed (frame, score,
    /// energy), each better than the one before, until their group is tried (try_ripe; at
    /// most N_CANDIDATES)
    early: [Vec<(usize, f64, f64)>; N_BLOCKS],
    /// the early hint's tiers (HINT_TIERS; a measurement sets its own; none: no hints)
    hint_tiers: Vec<HintTier>,
    hints: Vec<Hint>,
    /// expected block starts to score (probe): (frame, half bin of the offset, block, start)
    probes: Vec<(usize, i64, Block, i64)>,
    probed: Vec<Probe>,
    /// the block whose symbols are measured as they arrive (track): its kind, where its
    /// first symbol starts (baseband samples, absolute), the offset, its start as asked
    /// (48 kHz samples), the next symbol
    track: Option<(Block, f64, f64, i64, usize)>,
    rows: Vec<LiveRows>,
}

/// A tracked block's symbols that arrived since the last call ([`Live::take_rows`]): their
/// tone powers on the block's grid from its hint (or from the block before), for the apps'
/// symbol map while the block arrives. Raw: which tone was sent is known only once it
/// decodes ([`SymbolMap`]). Display only.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveRows {
    pub sf: u32,
    pub block: Block,
    /// the block's start (48 kHz samples, as tracked)
    pub start: i64,
    /// the first symbol of `rows`
    pub first: usize,
    /// per symbol its M tone powers
    pub rows: Vec<Vec<f64>>,
}

impl LiveRows {
    /// The rows as the map's cells and picks: each cell in dB above ITS symbol's median tone
    /// over [`MAP_RANGE_DB`] (0..255; the block's own floor is not known yet), and the
    /// strongest tone of each symbol (a room block's data symbol: of its group).
    pub fn cells(&self) -> (Vec<u8>, Vec<u16>) {
        let m = tones(self.sf);
        let (_, pos) = layout(self.sf, self.block);
        let mut levels = Vec::with_capacity(self.rows.len() * m);
        let mut picked = Vec::with_capacity(self.rows.len());
        for (i, row) in self.rows.iter().enumerate() {
            let p = self.first + i;
            let db: Vec<f64> = row.iter().map(|&v| 10.0 * v.max(1e-30).log10()).collect();
            let mut s = db.clone();
            s.sort_by(f64::total_cmp);
            let floor = s[s.len() / 2];
            levels.extend(db.iter().map(|d| (((d - floor) / MAP_RANGE_DB).clamp(0.0, 1.0) * 255.0).round() as u8));
            let (lo, w) = if self.block.hops() && pos.contains(&p) {
                (group_base(self.sf, self.block, p), m / ROOM_GROUPS)
            } else {
                (0, m)
            };
            picked.push((lo + (0..w).max_by(|&x, &y| row[lo + x].total_cmp(&row[lo + y])).unwrap_or(0)) as u16);
        }
        (levels, picked)
    }
}

impl Detector {
    pub fn new(sf: u32, ultra: bool) -> Detector {
        let m = tones(sf);
        let l = 2 * m;
        let nu = (SEARCH_HZ / (BAND_HZ / m as f64 / 2.0)).ceil() as usize;
        let t = m as f64 / BAND_HZ;
        let cells = BLOCKS.map(|b| {
            let (arrays, _) = layout(sf, b);
            arrays.iter().flat_map(|&(pat, p0)| {
                pat.iter().enumerate().map(move |(k, &c)| (4 * (p0 + k), 2 * (costas_tone(c, m) as i64 - m as i64 / 2)))
            }).collect::<Vec<_>>()
        });
        Detector {
            sf, ultra, m, l, hop: l / 4, nu, span: 2 * (m + nu) + 1, cells,
            fft: FftPlanner::new().plan_fft_forward(2 * l),
            work: vec![Complex64::new(0.0, 0.0); 2 * l],
            z: Vec::new(), z_base: 0, next_frame: 0, raw: Vec::new(), before: Vec::new(), looked: Default::default(), failed: Default::default(), ahead: Vec::new(), looks_ahead: true, wanted: BLOCKS.map(|b| Self::hears(sf, ultra, b)), track: None, rows: Vec::new(),
            blk: ((2.0 / t * 4.0).round() as usize).max(16),
            typical: Default::default(), pn: Default::default(), pn_base: 0, next_score: [0; N_BLOCKS],
            pending: Default::default(), quiet_until: 0, early: Default::default(),
            hint_tiers: HINT_TIERS.iter().map(|&(a, t)| HintTier::new(a, t)).collect(), hints: Vec::new(), probes: Vec::new(), probed: Vec::new(),
        }
    }

    /// The blocks heard at this SF by who knows nothing of the sender: those it has, at SF 4 by ultrasound only the hopping ones, in the audible band no long one of them.
    fn hears(sf: u32, ultra: bool, b: Block) -> bool {
        b.exists(sf) && !b.is_receipt() && (sf != 4 || if ultra { b.hops() } else { b != Block::Room })
    }

    fn blocks(&self) -> impl Iterator<Item = Block> + use<> {
        let w = self.wanted;
        BLOCKS.into_iter().filter(move |&b| w[b as usize])
    }

    /// Look for these kinds of block only (of those there are here). One that was not looked for is, from the audio still kept on; a
    /// detector that slept begins anew at baseband sample `at`.
    fn look_for(&mut self, wanted: [bool; N_BLOCKS], at: usize) {
        if self.sleeps() && wanted.contains(&true) {
            let mut d = Detector::new(self.sf, self.ultra);
            let frame = at.div_ceil(d.hop);
            (d.z_base, d.next_frame, d.pn_base, d.next_score) = (at, frame, frame, [frame; N_BLOCKS]);
            d.looks_ahead = self.looks_ahead;
            d.hint_tiers = self.hint_tiers.iter().map(|t| HintTier { next: [frame; N_BLOCKS], ..HintTier::new(t.arrays, t.threshold) }).collect();
            *self = d;
        }
        for b in BLOCKS.map(|b| b as usize) {
            if wanted[b] && !self.wanted[b] {
                self.next_score[b] = self.next_score[b].max(self.pn_base);
                self.hint_tiers.iter_mut().for_each(|t| t.next[b] = t.next[b].max(self.pn_base));
            } else if !wanted[b] {
                self.pending[b].clear();
                self.early[b].clear();
                self.hint_tiers.iter_mut().for_each(|t| t.best[b] = None);
            }
        }
        self.wanted = wanted;
        if self.sleeps() { (self.track, self.z, self.raw, self.before) = (None, vec![], vec![], vec![]); self.pn.clear(); self.probes.clear(); }
    }

    /// Nothing is looked for: it is not fed.
    fn sleeps(&self) -> bool {
        !self.wanted.contains(&true)
    }

    /// The order ripe groups are tried in: the short block first (its groups ripen sooner,
    /// half its length after it).
    fn try_order(&self) -> impl Iterator<Item = Block> + use<> {
        let w = self.wanted;
        [Block::Receipt, Block::Short, Block::RoomReceipt, Block::RoomShort, Block::Long, Block::Room].into_iter().filter(move |&b| w[b as usize])
    }

    /// Frames from the first Costas cell to the last of block b. Each template scores a
    /// frame once its own block's frames are here: the short block after 1.4-12.8 s, not
    /// after the long block's 4.3-36 s (a short text followed by silence would wait for
    /// audio that never comes).
    fn reach(&self, b: Block) -> usize {
        self.cells[b as usize].iter().map(|x| x.0).max().expect("cells")
    }

    /// The hints found since the last call, in time order per template.
    pub fn take_hints(&mut self) -> Vec<Hint> {
        std::mem::take(&mut self.hints)
    }

    /// Score block b's first two arrays where a block of it would start at `start` (audio
    /// samples, absolute) with this offset: the result (a Probe) once those frames are
    /// heard (take_probes). Asked after a decoded block, about the next one (the early
    /// end). A start whose frames are gone already gets an infinite score (no early end).
    pub fn probe(&mut self, start: i64, offset_hz: f64, b: Block) {
        let f = ((start.max(0) as usize / DECIM) as f64 / self.hop as f64).round() as usize;
        let o = (offset_hz / (BAND_HZ / self.m as f64 / 2.0)).round() as i64;
        if f < self.pn_base + 2 {
            self.probed.push(Probe { sf: self.sf, block: b, start, score: f64::INFINITY });
        } else {
            self.probes.push((f, o, b, start));
        }
    }

    /// The probes scored since the last call.
    pub fn take_probes(&mut self) -> Vec<Probe> {
        std::mem::take(&mut self.probed)
    }

    /// The probes whose frames are normalised: the best of +-2 frames, +-2 half bins.
    fn probe_frames(&mut self, end: bool) {
        let avail = self.pn_base + self.pn.len();
        let nu = self.nu as i64;
        let n = K * PROBE_ARRAYS;
        let mut i = 0;
        while i < self.probes.len() {
            let (f, o, b, start) = self.probes[i];
            let reach = self.cells[b as usize][..n].iter().map(|x| x.0).max().expect("cells");
            if f + 2 + reach < avail {
                let (lo, hi) = ((o - 2).max(-nu), (o + 2).min(nu));
                let score = (f - 2..=f + 2).map(|t| self.score_range(t, &self.cells[b as usize][..n], lo, hi).0)
                    .fold(0.0, f64::max);
                self.probed.push(Probe { sf: self.sf, block: b, start, score });
                self.probes.swap_remove(i);
            } else if end {
                // the audio ended before them: nothing there
                self.probed.push(Probe { sf: self.sf, block: b, start, score: 0.0 });
                self.probes.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// The best offset of frame t for these cells: (score = capped mean x ln 2, the same
    /// uncapped, offset in half bins). Noise alone scores ~1.
    fn score_cells(&self, t: usize, cells: &[(usize, i64)]) -> (f64, f64, i64) {
        let nu = self.nu as i64;
        self.score_range(t, cells, -nu, nu)
    }

    /// As score_cells, the offsets lo..=hi half bins only.
    fn score_range(&self, t: usize, cells: &[(usize, i64)], lo: i64, hi: i64) -> (f64, f64, i64) {
        self.score_in(|f| &self.pn[f - self.pn_base], t, cells, lo, hi)
    }

    /// `row`: a normalised frame by its number.
    fn score_in<'a>(&self, row: impl Fn(usize) -> &'a Vec<f32>, t: usize, cells: &[(usize, i64)], lo: i64, hi: i64) -> (f64, f64, i64) {
        let m = self.m as i64;
        let nu = self.nu as i64;
        let norm = std::f64::consts::LN_2 / cells.len() as f64;
        // (capped sum, uncapped sum): the capped one decides (E60's threshold); the
        // uncapped one only breaks ties, where a strong signal fills every cell to the cap
        // also a quarter symbol off (step 3: blocks back to back were lost)
        let (mut best, mut best_o) = ((0.0, 0.0), 0);
        for o in lo..=hi {
            let (mut s, mut u) = (0.0f64, 0.0f64);
            for &(df, d) in cells {
                let v = row(t + df)[(d + o + m + nu) as usize];
                s += v.min(CELL_CAP) as f64;
                u += v as f64;
            }
            if (s, u) > best {
                (best, best_o) = ((s, u), o);
            }
        }
        (best.0 * norm, best.1 * norm, best_o)
    }

    /// The early hint, per tier: every frame whose first `arrays` arrays are normalised,
    /// scored with those arrays alone; the best frame of a run above the tier's threshold is
    /// reported once EARLY_FRAMES more are scored (or at the end); for an array's length
    /// after it, only a better one.
    fn hint_frames(&mut self, end: bool) {
        let avail = self.pn_base + self.pn.len();
        let bin = BAND_HZ / self.m as f64;
        for k in 0..self.hint_tiers.len() {
            let n = K * self.hint_tiers[k].arrays;
            for b in self.blocks() {
                let i = b as usize;
                let reach = self.cells[i][..n].iter().map(|x| x.0).max().expect("cells");
                loop {
                    let t = self.hint_tiers[k].next[i];
                    let ripe = t + reach < avail;
                    if ripe {
                        self.hint_tiers[k].next[i] += 1;
                        if t >= self.quiet_until {
                            let (score, _, o) = self.score_cells(t, &self.cells[i][..n]);
                            let tier = &mut self.hint_tiers[k];
                            let (qt, qs) = tier.quiet[i];
                            if score >= tier.threshold && (t >= qt + 4 * K || score > qs)
                                && tier.best[i].is_none_or(|(_, s, _)| score > s) {
                                tier.best[i] = Some((t, score, o));
                            }
                        }
                    }
                    let tier = &mut self.hint_tiers[k];
                    if let Some((tb, score, o)) = tier.best[i] {
                        if tier.next[i] >= tb + EARLY_FRAMES || (end && !ripe) {
                            self.hints.push(Hint { sf: self.sf, block: b, start: (tb * self.hop * DECIM) as i64,
                                                   offset_hz: o as f64 * bin / 2.0, score });
                            tier.best[i] = None;
                            tier.quiet[i] = (tb, score);
                        }
                    }
                    if !ripe {
                        break;
                    }
                }
            }
        }
    }

    /// New baseband in; the blocks decoded because of it.
    pub fn push(&mut self, z: &[Complex64]) -> Vec<Found> {
        self.z.extend_from_slice(z);
        self.frames();
        self.track_rows();
        self.normalise(false);
        self.hint_frames(false);
        self.probe_frames(false);
        let mut out = self.score_and_try(false);
        for which in 0..AHEAD_BLOCKS.len() { out.extend(self.look_ahead(which)); }
        self.trim();
        out.retain(|f| !f.message.is_empty());
        out
    }

    /// The end of the audio: the last frames normalised and every candidate tried.
    pub fn flush(&mut self) -> Vec<Found> {
        self.normalise(true);
        self.hint_frames(true);
        self.probe_frames(true);
        let mut out = self.score_and_try(true);
        out.retain(|f| !f.message.is_empty());
        out
    }

    /// |FFT|^2 of every complete window.
    fn frames(&mut self) {
        let (l, m) = (self.l, self.m);
        let half = (m + self.nu) as i64;
        while (self.next_frame * self.hop + l) <= self.z_base + self.z.len() {
            let s0 = self.next_frame * self.hop - self.z_base;
            for (n, w) in self.work.iter_mut().enumerate() {
                *w = if n < l { self.z[s0 + n] } else { Complex64::new(0.0, 0.0) };
            }
            self.fft.process(&mut self.work);
            let row: Vec<f32> = (-half..=half)
                .map(|d| self.work[d.rem_euclid(2 * l as i64) as usize].norm_sqr() as f32).collect();
            self.raw.push(row);
            self.next_frame += 1;
        }
    }

    /// Divide the waiting frames by their noise reference once their ~2 s block is complete
    /// (or at the end).
    fn normalise(&mut self, end: bool) {
        while self.raw.len() >= self.blk || (end && !self.raw.is_empty()) {
            let n = self.raw.len().min(self.blk);
            let block: Vec<Vec<f32>> = self.raw.drain(..n).collect();
            // each frame's median over the band (+-1.1 M half bins around FC)
            let c = (self.m + self.nu) as i64;
            let w = (1.1 * self.m as f64) as i64;
            let lo = (c - w) as usize;
            let hi = (c + w) as usize;
            let frame_med: Vec<f64> = block.iter().map(|r| {
                let mut v: Vec<f64> = r[lo..hi].iter().map(|&x| x as f64).collect();
                median(&mut v)
            }).collect();
            // each bin's median over the block
            let col: Vec<f64> = (0..self.span).map(|b| {
                let mut v: Vec<f64> = block.iter().map(|r| r[b] as f64).collect();
                median(&mut v)
            }).collect();
            let mut fm = frame_med.clone();
            self.typical.push_back(median(&mut fm));
            if self.typical.len() > 32 {
                self.typical.pop_front();
            }
            let mut t: Vec<f64> = self.typical.iter().copied().collect();
            let floor = 1e-3 * median(&mut t).max(1e-30);
            for (r, &f) in block.iter().zip(&frame_med) {
                let row: Vec<f32> = r.iter().zip(&col)
                    .map(|(&p, &cb)| (p as f64 / f.max(cb).max(floor)) as f32).collect();
                self.pn.push_back(row);
            }
            if self.sf == AHEAD_SF {
                // (as much as the longest of AHEAD_BLOCKS needs with none of the new frames)
                self.before.extend(block);
                let keep = self.blk.max(AHEAD_BLOCKS.iter().map(|&b| self.whole(b)).max().expect("blocks") + 2 * AHEAD_FRAMES);
                self.before.drain(..self.before.len().saturating_sub(keep));
            }
        }
    }

    /// Frames from a block's start until [`Self::look_ahead`] can try it: its symbols, the echo's of a hopping one, and
    /// EARLY_FRAMES of scores after them, as in try_ripe.
    fn whole(&self, b: Block) -> usize {
        4 * (n_symbols(self.sf, b) + if b.hops() { ROOM_GROUPS - 1 } else { 0 }) + EARLY_FRAMES
    }

    /// fsk16's short blocks told at once, not up to ~2 s later when its normalising block is full: the two-way link's
    /// frames, where every turn waits for one (run 50: 0.3-1.8 s each). The newest frames get the same references from the
    /// last ~2 s (the hopping one's 2.8) as they stand and are scored for these blocks alone. It only adds: what is not decoded here comes through
    /// the ordinary way as before, so no sensitivity is lost.
    fn look_ahead(&mut self, which: usize) -> Option<Found> {
        let b = AHEAD_BLOCKS[which];
        let avail = self.next_frame;
        if self.sf != AHEAD_SF || !self.wanted[b as usize] || !self.looks_ahead || self.before.is_empty() || self.raw.is_empty() || avail < self.looked[which] + AHEAD_FRAMES { return None; }
        // starts whose block has come since the last look
        let whole = self.whole(b);
        let (from, to) = ((self.looked[which].max(whole) - whole).max(self.quiet_until), avail.saturating_sub(whole));
        self.looked[which] = avail;
        let window: Vec<&Vec<f32>> = self.before.iter().chain(&self.raw).collect();
        let base = avail - window.len();
        let window = &window[window.len().saturating_sub(self.blk.max(whole + 2 * AHEAD_FRAMES))..];
        let base = base + (self.before.len() + self.raw.len() - window.len());
        let from = from.saturating_sub(EARLY_FRAMES).max(base);
        if from >= to { return None; }
        let c = (self.m + self.nu) as i64;
        let w = (1.1 * self.m as f64) as i64;
        let col: Vec<f64> = (0..self.span).map(|i| median(&mut window.iter().map(|r| r[i] as f64).collect::<Vec<f64>>())).collect();
        let mut t: Vec<f64> = self.typical.iter().copied().collect();
        let floor = 1e-3 * median(&mut t).max(1e-30);
        let pn: Vec<Vec<f32>> = window.iter().map(|r| {
            let f = median(&mut r[(c - w) as usize..(c + w) as usize].iter().map(|&x| x as f64).collect::<Vec<f64>>());
            r.iter().zip(&col).map(|(&p, &cb)| (p as f64 / f.max(cb).max(floor)) as f32).collect()
        }).collect();
        let best = (from..to).filter(|&t| !self.told_ahead(t)).filter_map(|t| {
            let (score, energy, o) = self.score_in(|f| &pn[f - base], t, &self.cells[b as usize], -(self.nu as i64), self.nu as i64);
            (score >= threshold(self.sf, b)).then_some(Candidate { t, score, energy, o })
        }).max_by(|x, y| x.rank(y))?;
        // (the same start again, a little better or worse with other references: one try is enough, the ordinary way goes on)
        if self.failed[which].as_ref().is_some_and(|f| f.t.abs_diff(best.t) < 4 && best.rank(f) != std::cmp::Ordering::Greater) { return None; }
        let found = self.try_frame(best.t, best.score, best.o, b, false);
        if found.is_none() { self.failed[which] = Some(best); return None; }
        let (first, end) = (best.t.saturating_sub(4), best.t + 4 * n_symbols(self.sf, b) - 4);
        for p in &mut self.pending { p.retain(|c| !(first..end).contains(&c.t)); }
        self.ahead.push((first, end));
        found
    }

    /// Inside a block told by [`Self::look_ahead`]: no candidate starts there.
    fn told_ahead(&self, t: usize) -> bool {
        self.ahead.iter().any(|&(a, b)| (a..b).contains(&t))
    }

    /// Score every frame whose block is normalised; try the candidates that are ripe.
    fn score_and_try(&mut self, end: bool) -> Vec<Found> {
        let mut out = Vec::new();
        loop {
            let avail = self.pn_base + self.pn.len();
            let mut scored = false;
            for b in self.blocks() {
                let t = self.next_score[b as usize];
                if t + self.reach(b) >= avail {
                    continue;
                }
                scored = true;
                self.next_score[b as usize] += 1;
                if t >= self.quiet_until && !self.told_ahead(t) {
                    let (score, energy, o) = self.score_cells(t, &self.cells[b as usize]);
                    if score >= threshold(self.sf, b) {
                        self.pending[b as usize].push(Candidate { t, score, energy, o });
                    }
                }
            }
            if !scored {
                break;
            }
            // the short block first: its groups ripen sooner (half its length after it)
            for b in self.try_order() {
                out.extend(self.try_ripe(b, false));
            }
        }
        if end {
            while self.pending.iter().any(|p| !p.is_empty()) {
                for b in self.try_order() {
                    out.extend(self.try_ripe(b, true));
                }
            }
        }
        out
    }

    /// Half a block after the best pending candidate of block b: its group, tried. Returns
    /// a Found with an empty message when nothing in the group decoded (dropped by push).
    ///
    /// Before that: the best pending candidate alone, as soon as its own block's audio is
    /// here and EARLY_FRAMES more frames are scored after it; again whenever a better one
    /// is ready, up to N_CANDIDATES a group. RX-43, live fsk256 texts shown only when the
    /// listener stopped: one try a group went to a candidate on the block's edge (12 Hz off),
    /// and the block's own start lay 3 frames past the window of a noise candidate half a
    /// block before it, so it waited for that group. A block is whole when its audio is: waiting half a block more for the
    /// group delayed every text by 1.5 blocks (fsk256's short block: 7.9 s after its end,
    /// so a listener stopped earlier showed it only then). A decode needs the LDPC and the
    /// CRC as in the group, so it adds no false block; if it fails, the group is tried as
    /// before, without that candidate.
    fn try_ripe(&mut self, b: Block, end: bool) -> Vec<Found> {
        let half = 2 * n_symbols(self.sf, b);               // frames in half a block
        // the best candidate within half a block of the EARLIEST one: blocks back to back
        // are tried in their order, each about half a block after its start (the best of
        // all waited for the strongest block and held the ones before it)
        let pending = &mut self.pending[b as usize];
        let Some(first) = pending.iter().map(|c| c.t).min() else { return vec![] };
        let best_t = pending.iter().filter(|c| c.t <= first + half).max_by(|x, y| x.rank(y)).map(|c| c.t)
            .expect("the earliest at least");
        // ripe: every frame of the group scored, and the audio of its last block here
        let need = (best_t + half + 4 * n_symbols(self.sf, b) + 8) * self.hop;
        if !end && (self.next_score[b as usize] < best_t + half || self.z_base + self.z.len() < need) {
            // the best of ALL pending candidates whose block is heard (not only near the
            // earliest: a noise candidate half a block before a block kept its start out)
            let (scored, heard) = (self.next_score[b as usize], self.z_base + self.z.len());
            let (n, hop) = (n_symbols(self.sf, b), self.hop);
            let ready = pending.iter().filter(|c| scored >= c.t + EARLY_FRAMES && heard >= (c.t + 4 * n + 8) * hop)
                .max_by(|x, y| x.rank(y)).copied();
            if let Some(c) = ready {
                let tried = &self.early[b as usize];
                let better = tried.last().is_none_or(|&(_, s, e)| c.rank(&Candidate { t: 0, score: s, energy: e, o: 0 })
                                                                       == std::cmp::Ordering::Greater);
                if better && tried.len() < N_CANDIDATES {
                    self.early[b as usize].push((c.t, c.score, c.energy));
                    if let Some(f) = self.try_frame(c.t, c.score, c.o, b, false) {
                        self.early[b as usize].clear();
                        self.accept(&c, b);
                        return vec![f];
                    }
                }
            }
            return vec![];
        }
        // (the candidates tried early and failed are not tried again)
        let early = std::mem::take(&mut self.early[b as usize]);
        let pending = &mut self.pending[b as usize];
        let mut group: Vec<Candidate> = pending.iter().copied()
            .filter(|c| c.t.abs_diff(best_t) <= half && !early.iter().any(|e| e.0 == c.t)).collect();
        pending.retain(|c| c.t.abs_diff(best_t) > half);
        group.sort_by(|x, y| y.rank(x));
        let mut picked: Vec<Candidate> = Vec::new();
        for c in group {
            if picked.iter().all(|p| p.t.abs_diff(c.t) >= 4) {
                picked.push(c);
                if picked.len() == N_CANDIDATES {
                    break;
                }
            }
        }
        for c in &picked {
            if let Some(f) = self.try_frame(c.t, c.score, c.o, b, false) {
                self.accept(c, b);
                return vec![f];
            }
        }
        // a room's echo (E75): the sequence estimator on the best ECHO_TRIES only (it costs
        // ~10-40 ms a try, and the data mimic the arrays: ~40 candidates a block in a room)
        for c in picked.iter().filter(|c| c.score >= ECHO_MIN_SCORE).take(ECHO_TRIES) {
            if let Some(f) = self.try_frame(c.t, c.score, c.o, b, true) {
                self.accept(c, b);
                return vec![f];
            }
        }
        vec![Found { sf: self.sf, block: b, start: 0, offset_hz: 0.0, score: 0.0, message: vec![], iterations: 0, map: None, points: vec![], snr_db: None, turns: None }]
    }

    /// Candidate c decoded as block b: the block's own frames make no more candidates of
    /// either block; an earlier block's stay (a block before it ends where this one starts,
    /// a symbol of slack).
    fn accept(&mut self, c: &Candidate, b: Block) {
        let end_frame = c.t + 4 * n_symbols(self.sf, b) - 4;
        self.quiet_until = self.quiet_until.max(end_frame);
        for k in self.blocks() {
            let frames = 4 * n_symbols(self.sf, k);
            self.pending[k as usize].retain(|p| p.t >= end_frame || p.t + frames <= c.t + 4);
        }
    }

    /// Refine, fit and decode the block b whose first array starts at frame t, offset o.
    /// echo: the sequence estimator alone ([`decode_echo`], a plain block of SF 6 / 8), for a
    /// candidate that failed the other ways.
    fn try_frame(&self, t: usize, score: f64, o: i64, b: Block, echo: bool) -> Option<Found> {
        let (arrays, _) = layout(self.sf, b);
        let bin = BAND_HZ / self.m as f64;
        let t0 = (t * self.hop) as f64;
        let f0 = o as f64 * bin / 2.0;
        let est: Vec<(f64, f64, f64)> = arrays.iter()
            .map(|&(pat, p0)| self.refine(t0 + (p0 * self.l) as f64, f0, pat)).collect();
        let (ta, tb, fa, fb) = fit_anchors(&est, &arrays, self.sf);
        let base = self.z_base as f64;
        // The LDPC code finds a word in noise or in another modem's data now and then (30 an hour of live recordings). Without its
        // CRC it is no block: taken for one, it kept this detector deaf for as long as a block lasts (RX-82)
        let whole = |m: Option<Vec<u8>>| m.filter(|v| if b.is_receipt() { receipt_of(v).is_some() } else { !b.is_record() || parse_record(v).is_some() });
        let frame = || frame_powers(&self.z, self.sf, b, |p| ta + tb * p - base, |p| fa + fb * p);
        // a decoded block with its symbol map (the frame's powers on the fitted line: once a
        // block, ~1 ms; a tracked decode's map is the line's, close to what it used)
        let found = |message: Vec<u8>, iterations: u32, frame: &[Vec<f64>]| {
            let map = symbol_map(frame, &message, self.sf, b);
            let snr_db = if b.is_record() || self.sf == 4 && b == Block::Long || self.sf == 6 && b == Block::Room { self.frame_snr(&message, ta + tb * p_mid(self.sf, b) - base, fa + fb * p_mid(self.sf, b), b) } else { None };
            Found { sf: self.sf, block: b, start: (ta * DECIM as f64).round() as i64, offset_hz: fa, score, message,
                    iterations, map, points: vec![], snr_db, turns: None }
        };
        if echo {
            if b.hops() || self.sf < 6 {
                return None;
            }
            let frame = frame();
            let (msg, it) = decode_echo(&frame, self.sf, b);
            return msg.map(|message| found(message, it, &frame));
        }
        if b.hops() {
            // (no Doppler tracker: the room block is audible only, a still device's)
            let frame = frame();
            let (msg, it) = decode_room(&frame, self.sf, b);
            return whole(msg).map(|message| found(message, it, &frame));
        }
        let power = block_powers(&self.z, self.sf, b, |p| ta + tb * p - base, |p| fa + fb * p);
        let (msg, mut it) = decode_powers(&power, self.sf, b);
        let mut msg = whole(msg);
        if msg.is_none() {
            // a moving phone: the offset per symbol (E67), only when the line alone failed
            let power = block_powers_tracked(&self.z, self.sf, b, |p| ta + tb * p - base, |p| fa + fb * p);
            (msg, it) = decode_powers(&power, self.sf, b);
        }
        whole(msg).map(|message| found(message, it, &frame()))
    }

    /// The SNR of a decoded block whose middle symbol starts near baseband sample t, offset f Hz. A strong block is
    /// decoded from its first candidate, up to half a symbol early, and what a wrong start lets leak counts as noise: so
    /// the best over the start and the offset, in turns, on a line of the nominal symbol length (a clock error of 100 ppm
    /// shifts the ends of a short block by a quarter of a sample, of fsk16's long one by one). ~40 frames of FFTs, once a
    /// decoded block.
    fn frame_snr(&self, message: &[u8], t: f64, f: f64, b: Block) -> Option<f64> {
        let (mid, l) = (p_mid(self.sf, b), self.l as f64);
        let snr = |t: f64, f: f64| {
            let frame = frame_powers(&self.z, self.sf, b, |p| t + l * (p - mid), |_| f);
            frame_snr_db(&frame, message, self.sf, b).unwrap_or(f64::NEG_INFINITY)
        };
        let (mut t, mut f, mut best) = (t, f, f64::NEG_INFINITY);
        // steps of 1/16 and 1/32 of a symbol and of a bin
        for (steps, part) in [(9, 16.0), (2, 32.0)] {
            let bin = BAND_HZ / self.m as f64;
            let (t0, f0) = (t, f);
            for i in -steps..=steps {
                let v = snr(t0 + i as f64 * l / part, f0);
                if v > best { (best, t) = (v, t0 + i as f64 * l / part); }
            }
            for i in -4..=4 {
                let v = snr(t, f0 + i as f64 * bin / part);
                if v > best { (best, f) = (v, f0 + i as f64 * bin / part); }
            }
        }
        best.is_finite().then_some(best)
    }

    /// Best (start sample, offset Hz, energy) of one Costas array near (t0, f0): time in
    /// L / 32 steps over +-L / 4, frequency in 1/32-bin steps over +-1 bin.
    ///
    /// Coarse to fine: the energy surface has one lobe about a bin by a symbol wide, so a
    /// grid 4 times coarser in both (L / 8, 1/8 bin: 5 x 17 points) finds it, and the fine
    /// grid is then searched only within one coarse step around the best coarse point
    /// (9 x 9). That is 166 energies instead of the brute force's 17 x 65 = 1105 (6.6x
    /// fewer; each is 7 x L complex multiply-adds, ~16 M a try for a SF 8 block, and a try
    /// is made for every candidate over the threshold, most of them false). The result is
    /// on the same fine grid; it differs from the brute force only where the fine maximum is
    /// outside the coarse maximum's neighbourhood: on 29 k arrays of real recordings 10 % of
    /// the (mostly false, flat-surfaced) candidates land a fine step or two away; the threshold
    /// curves and the regression decodes are identical (2026-12-21).
    fn refine(&self, t0: f64, f0: f64, pattern: &[u8; 7]) -> (f64, f64, f64) {
        let _p = profile::span(profile::Stage::MfskRefine);
        let (m, l) = (self.m, self.l);
        let bin = BAND_HZ / m as f64;
        let tones: Vec<f64> = pattern.iter().map(|&c| (costas_tone(c, m) as f64 - m as f64 / 2.0) * bin).collect();
        let step = (l / 32).max(1) as i64;
        let t0i = t0.round() as i64;
        // the energy at fine time step `kt` (-8 ..= 8) and frequency step `kg` (-32 ..= 32);
        // None where the audio of the 7 tones is not all here
        let energy = |kt: i64, kg: i64| -> Option<f64> {
            let s = t0i + kt * step - self.z_base as i64;
            if s < 0 || (s as usize) + K * l > self.z.len() {
                return None;
            }
            let fg = f0 + bin * kg as f64 / 32.0;
            let mut e = 0.0;
            for (k, &ft) in tones.iter().enumerate() {
                let w = -2.0 * PI * (ft + fg) / FS4;
                let rot = Complex64::from_polar(1.0, w);
                let mut ph = Complex64::new(1.0, 0.0);
                let mut acc = Complex64::new(0.0, 0.0);
                for v in &self.z[s as usize + k * l..s as usize + (k + 1) * l] {
                    acc += v * ph;
                    ph *= rot;
                }
                e += acc.norm_sqr();
            }
            Some(e)
        };
        // coarse: every 4th fine step in both (time -8, -4, 0, 4, 8; frequency -32, -28 .. 32)
        let mut coarse: Option<(f64, i64, i64)> = None;
        for kt in (-8..=8).step_by(4) {
            for kg in (-32..=32).step_by(4) {
                if let Some(e) = energy(kt, kg) {
                    if coarse.is_none_or(|c| e > c.0) {
                        coarse = Some((e, kt, kg));
                    }
                }
            }
        }
        let Some((_, ct, cg)) = coarse else { return (t0, f0, 0.0) };
        // fine: one coarse step (4 fine steps) each way around the best, inside the old range
        let mut best = (-1.0, t0i + ct * step, cg);
        for kt in (ct - 4).max(-8)..=(ct + 4).min(8) {
            for kg in (cg - 4).max(-32)..=(cg + 4).min(32) {
                if let Some(e) = energy(kt, kg) {
                    if e > best.0 {
                        best = (e, t0i + kt * step, kg);
                    }
                }
            }
        }
        (best.1 as f64, f0 + bin * best.2 as f64 / 32.0, best.0.max(0.0))
    }

    /// Measure the symbols of the block starting at `start` (48 kHz samples), offset
    /// `offset_hz`, as they arrive ([`LiveRows`]); None: stop. One block; another replaces it.
    pub fn track(&mut self, start: Option<(i64, f64, Block)>) {
        // the same block again (a later hint's finer start): what was measured stays
        if let (Some((s, _, b)), Some((tb, _, _, ts, _))) = (start, self.track) {
            if b == tb && s.abs_diff(ts) < block_samples(self.sf, b) as u64 / 2 {
                return;
            }
        }
        self.track = start.map(|(s, f, b)| {
            // a hint's start is coarse (live: 0.75 symbol early, a whole symbol's picks off):
            // its first array refined as a decode does, over +-1.25 symbols around it (5
            // refinements, once a block; fsk256 ~20 M operations)
            let (arrays, _) = layout(self.sf, b);
            let (pat, p0) = arrays[0];
            let t0 = s as f64 / DECIM as f64 + (p0 * self.l) as f64;
            let l = self.l as f64;
            let best = [-1.0, -0.5, 0.0, 0.5, 1.0].iter().map(|d| self.refine(t0 + d * l, f, pat))
                .max_by(|x, y| x.2.total_cmp(&y.2)).filter(|r| r.2 > 0.0);
            let (t, f) = best.map_or((t0, f), |r| (r.0, r.1));
            (b, t - (p0 * self.l) as f64, f, s, 0)
        });
    }

    /// The tracked block's symbols whose audio is here: one symbol FFT each (fsk256: ~8 a
    /// second), on the start's straight grid (a 30 ppm clock moves it 1 ms over fsk256's
    /// 37 s block, under 1 % of a symbol).
    fn track_rows(&mut self) {
        let Some((b, t0, f, start, mut p)) = self.track else { return };
        let n = n_symbols(self.sf, b);
        let heard = (self.z_base + self.z.len()) as f64;
        let mut fft = SymbolFft::new(self.sf);
        let first = p;
        let mut rows = Vec::new();
        while p < n && t0 + ((p + 1) * self.l) as f64 <= heard {
            let mut row = vec![0.0; self.m];
            fft.powers(&self.z, t0 + (p * self.l) as f64 - self.z_base as f64, f, &mut row);
            rows.push(row);
            p += 1;
        }
        self.track = if p < n { Some((b, t0, f, start, p)) } else { None };
        if !rows.is_empty() {
            self.rows.push(LiveRows { sf: self.sf, block: b, start, first, rows });
        }
    }

    /// The tracked symbols measured since the last call.
    pub fn take_rows(&mut self) -> Vec<LiveRows> {
        std::mem::take(&mut self.rows)
    }

    /// Drop what nothing can read any more: frames before the next score, baseband before
    /// the earliest frame a candidate (or a refinement) may start at.
    fn trim(&mut self) {
        // (a probe's frames from 2 before it are kept)
        let scored = self.blocks().map(|b| self.next_score[b as usize]).min().expect("a block")
            .min(self.probes.iter().map(|p| p.0.saturating_sub(2)).min().unwrap_or(usize::MAX));
        while self.pn_base < scored && !self.pn.is_empty() {
            self.pn.pop_front();
            self.pn_base += 1;
        }
        self.ahead.retain(|a| a.1 > scored);
        let first = self.pending.iter().flatten().map(|c| c.t).min().unwrap_or(scored).min(scored);
        let keep = (first * self.hop).saturating_sub(self.l).max(self.z_base);
        // (the frames not computed yet need their audio too)
        let keep = keep.min(self.next_frame * self.hop);
        // (and the tracked block's next symbol)
        let keep = match self.track {
            Some((_, t0, _, _, p)) => keep.min((t0.max(0.0) as usize + p * self.l).saturating_sub(self.l)),
            None => keep,
        };
        if keep > self.z_base + 4 * self.l {
            self.z.drain(..keep - self.z_base);
            self.z_base = keep;
        }
    }
}

/// The frame position of a block's middle symbol.
fn p_mid(sf: u32, b: Block) -> f64 {
    (n_symbols(sf, b) / 2) as f64
}

/// Time and offset of the frame as lines over the frame position p, from every array's
/// (start, offset, energy): weighted by energy (an array in a fade says little), slopes
/// clamped to what radios do (E60: a lone noisy anchor cannot tilt the line).
/// t(p) = ta + tb p (baseband samples), f(p) = fa + fb p (Hz).
fn fit_anchors(est: &[(f64, f64, f64)], arrays: &[(&[u8; 7], usize)], sf: u32) -> (f64, f64, f64, f64) {
    let l = 2.0 * tones(sf) as f64;
    let total: f64 = est.iter().map(|e| e.2).sum::<f64>().max(1e-300);
    let w: Vec<f64> = est.iter().map(|e| e.2 / total).collect();
    let line = |x: &[f64], y: &[f64], lo: f64, hi: f64| -> (f64, f64) {
        let xm: f64 = w.iter().zip(x).map(|(a, b)| a * b).sum();
        let ym: f64 = w.iter().zip(y).map(|(a, b)| a * b).sum();
        let sxy: f64 = (0..x.len()).map(|i| w[i] * (x[i] - xm) * (y[i] - ym)).sum();
        let sxx: f64 = (0..x.len()).map(|i| w[i] * (x[i] - xm).powi(2)).sum();
        let b = (sxy / sxx.max(1e-12)).clamp(lo, hi);
        (ym - b * xm, b)
    };
    let p: Vec<f64> = arrays.iter().map(|a| a.1 as f64).collect();
    let pc: Vec<f64> = p.iter().map(|v| v + (K as f64 - 1.0) / 2.0).collect();
    let t: Vec<f64> = est.iter().map(|e| e.0).collect();
    let f: Vec<f64> = est.iter().map(|e| e.1).collect();
    let (ta, tb) = line(&p, &t, l * (1.0 - MAX_PPM * 1e-6), l * (1.0 + MAX_PPM * 1e-6));
    let ts = tones(sf) as f64 / BAND_HZ;
    let (fa, fb) = line(&pc, &f, -MAX_DRIFT_HZ_PER_S * ts, MAX_DRIFT_HZ_PER_S * ts);
    (ta, tb, fa, fb)
}

/// Every mode's detector on one audio stream (48 kHz in pieces).
pub struct Live {
    baseband: Baseband,
    detectors: Vec<Detector>,
    /// the baseband's samples so far
    at: usize,
}

impl Default for Live {
    fn default() -> Self {
        Self::new()
    }
}

impl Live {
    pub fn new() -> Live {
        Live::of(false)
    }

    /// The listener of a band.
    pub fn of(ultra: bool) -> Live {
        Live { at: 0, baseband: Baseband::new(), detectors: SFS.iter().map(|&sf| Detector::new(sf, ultra)).collect() }
    }

    pub fn feed(&mut self, x: &[f64]) -> Vec<Found> {
        let z = self.baseband.process(x);
        self.at += z.len();
        self.detectors.iter_mut().filter(|d| !d.sleeps()).flat_map(|d| d.push(&z)).collect()
    }

    /// Look for these (sf, block) only; None: for all there are. The rest takes no work and gives no false starts.
    pub fn only(&mut self, what: Option<&[(u32, Block)]>) {
        for d in &mut self.detectors {
            let (sf, ultra) = (d.sf, d.ultra);
            d.look_for(BLOCKS.map(|b| what.map_or_else(|| Detector::hears(sf, ultra, b), |w| b.exists(sf) && w.contains(&(sf, b)))), self.at);
        }
    }

    /// The hints of every mode since the last call (Detector::take_hints).
    pub fn take_hints(&mut self) -> Vec<Hint> {
        self.detectors.iter_mut().flat_map(|d| d.take_hints()).collect()
    }

    /// Probe the detector of mode sf (Detector::probe).
    pub fn probe(&mut self, sf: u32, start: i64, offset_hz: f64, b: Block) {
        if let Some(d) = self.detectors.iter_mut().find(|d| d.sf == sf) {
            d.probe(start, offset_hz, b);
        }
    }

    /// The probes of every mode scored since the last call.
    pub fn take_probes(&mut self) -> Vec<Probe> {
        self.detectors.iter_mut().flat_map(|d| d.take_probes()).collect()
    }

    /// Track the block of mode sf starting at `start` (Detector::track); None: stop every
    /// mode's.
    pub fn track(&mut self, sf: u32, start: Option<(i64, f64, Block)>) {
        for d in self.detectors.iter_mut() {
            d.track(if d.sf == sf { start } else { None });
        }
    }

    /// The tracked symbols of every mode since the last call.
    pub fn take_rows(&mut self) -> Vec<LiveRows> {
        self.detectors.iter_mut().flat_map(|d| d.take_rows()).collect()
    }

    /// Every mode's hint tiers: (the first arrays scored, the threshold) each (HINT_TIERS;
    /// a measurement sets one tier at a low threshold, DESIGN E72 / E73; empty: no hints).
    pub fn set_hint_tiers(&mut self, tiers: &[(usize, f64)]) {
        for d in &mut self.detectors {
            d.hint_tiers = tiers.iter().map(|&(a, t)| HintTier::new(a, t)).collect();
        }
    }

    pub fn flush(&mut self) -> Vec<Found> {
        let z = self.baseband.process(&[0.0; TAPS]);
        let mut out: Vec<Found> = self.detectors.iter_mut().filter(|d| !d.sleeps()).flat_map(|d| d.push(&z)).collect();
        out.extend(self.detectors.iter_mut().filter(|d| !d.sleeps()).flat_map(|d| d.flush()));
        out.retain(|f| !f.message.is_empty());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;

    fn message(seed: u64) -> Vec<u8> {
        let mut r = Rng::new(seed);
        (0..MESSAGE_BYTES).map(|_| r.next_u64() as u8).collect()
    }

    /// Gaussian noise for an SNR in 3 kHz (average power; the tones have power 0.5).
    fn noisy(x: &[f64], snr_db: f64, seed: u64) -> Vec<f64> {
        let mut r = Rng::new(seed);
        let sigma = (0.5 / 10f64.powf(snr_db / 10.0) * (SR / 2.0) / 3000.0).sqrt();
        x.iter().map(|v| v + sigma * r.normal()).collect()
    }

    /// The soft bits written as their definition (every median by a full sort, every sum of
    /// exponentials on its own): what the fast form must equal, bit for bit.
    fn soft_bits_by_definition(power: &[Vec<f64>], bits: usize, m_full: usize) -> Vec<f64> {
        fn med(v: &[f64]) -> f64 {
            let mut v = v.to_vec();
            v.sort_by(|a, b| a.total_cmp(b));
            let n = v.len();
            if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) }
        }
        let (m, t) = (1usize << bits, m_full as f64 / BAND_HZ);
        let ln2 = std::f64::consts::LN_2;
        let row_med: Vec<f64> = power.iter().map(|p| med(p) / ln2).collect();
        let s2: Vec<f64> = rolling(&row_med, (2.0 / t).round() as usize | 9, |w| med(w)).iter().map(|v| v.max(1e-30)).collect();
        let ratio: Vec<Vec<f64>> = (0..m).map(|s| power.iter().zip(&s2).map(|(p, &n)| p[s] / n).collect()).collect();
        let h = (125.0 / (BAND_HZ / m_full as f64)).round() as usize;
        let shape: Vec<f64> = (0..m).map(|s| med(&ratio[s.saturating_sub(h)..(s + h + 1).min(m)].concat())).collect();
        let c = med(&shape).max(1e-30);
        let n = power.len();
        let w = (((0.5 / t).round() as usize).max(9) | 1).min(n);
        let level: Vec<Vec<f64>> = (0..n).map(|p| (0..m).map(|s| {
            let a = (shape[s] / c).max(1e-6);
            let i = p.saturating_sub(w / 2).min(n - w);
            let b = med(&ratio[s][i..i + w]) / ln2;
            s2[p] * if b > LINE_RATIO * a { b } else { a }
        }).collect()).collect();
        let sig: Vec<f64> = power.iter().zip(&level).map(|(p, n)| {
            let s = (0..m).max_by(|&a, &b| (p[a] / n[a]).total_cmp(&(p[b] / n[b]))).unwrap();
            (p[s] - n[s]).max(0.01 * n[s])
        }).collect();
        let a2 = rolling(&sig, (0.25 / t).round() as usize, |w| w.iter().sum::<f64>() / w.len() as f64);
        let mut llr = Vec::new();
        for p in 0..n {
            let ll: Vec<f64> = (0..m).map(|s| {
                let n = level[p][s].max(a2[p] / MAX_SYMBOL_SNR);
                ln_i0(2.0 * (a2[p] * power[p][s]).sqrt() / n) - a2[p] / n
            }).collect();
            for b in 0..bits {
                let lse = |bit: usize| {
                    let v: Vec<f64> = (0..m).filter(|&s| (gray(s) >> (bits - 1 - b)) & 1 == bit).map(|s| ll[s]).collect();
                    let top = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    top + v.iter().fold(0.0, |e, l| e + (l - top).exp()).ln()
                };
                llr.push(lse(0) - lse(1));
            }
        }
        llr
    }

    #[test]
    fn fast_soft_bits_equal_their_definition() {
        let mut r = Rng::new(77);
        for sf in SFS {
            for b in BLOCKS.into_iter().filter(|b| b.exists(sf)) {
                let (bits, n) = (bits_per_symbol(sf, b), n_data(sf, b));
                // noise, noise with the tones sent (weak, strong), a carrier, silence at the end
                for (amp, carrier) in [(0.0, 0.0), (9.0, 0.0), (3000.0, 0.0), (9.0, 200.0)] {
                    let mut power: Vec<Vec<f64>> = (0..n).map(|_| {
                        let mut row: Vec<f64> = (0..1 << bits).map(|_| -(1.0 - r.uniform()).ln()).collect();
                        row[(r.next_u64() % (1 << bits)) as usize] += amp;
                        row[1] += carrier;
                        row
                    }).collect();
                    if carrier > 0.0 {
                        power.iter_mut().rev().take(n / 5).for_each(|row| row.fill(0.0));
                    }
                    let fast = soft_bits_of(&power, bits, tones(sf));
                    let slow = soft_bits_by_definition(&power, bits, tones(sf));
                    assert_eq!(fast.len(), slow.len());
                    let differ = fast.iter().zip(&slow).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
                    assert_eq!(differ, 0, "SF {sf} {b:?} signal {amp} carrier {carrier}");
                }
            }
        }
    }

    /// 24 bytes of a short block with their CRC (PROTOCOL 19.5; of the link's format: any content).
    fn record(seed: u64) -> Vec<u8> {
        let mut m = message(seed)[..RECORD_BYTES].to_vec();
        m[0] = 0x40 | m[0] & 0x3F;
        let crc = crate::crc::crc16_ccitt(&m[..RECORD_BYTES - 2], 0xFFFF).to_be_bytes();
        m[RECORD_BYTES - 2..].copy_from_slice(&crc);
        m
    }

    /// A word of the short code without its CRC is no block: what begins under it is heard (it was lost until RX-81).
    #[test]
    fn a_word_without_its_crc_deafens_nobody() {
        let mut bad = record(300);
        bad[5] ^= 1;
        let good = record(301);
        let mut x = heard(&[bad], 4, 0.0, 2.1, 30.0, 5);
        let y = heard_as(&[good.clone()], Some(Block::RoomShort), 4, 0.0, 2.1 + 0.5, 30.0, 6);
        x.resize(x.len().max(y.len()), 0.0);
        y.iter().zip(&mut x).for_each(|(y, x)| *x += y);
        assert_eq!(listen(&x).into_iter().map(|f| f.message).collect::<Vec<_>>(), [good]);
    }

    /// Symbols as audio shifted by df Hz (a radio's tuning offset), phase running.
    fn modulate_shifted(symbols: &[u16], sf: u32, df: f64) -> Vec<f64> {
        let m = tones(sf);
        let ns = samples_per_symbol(sf);
        let mut ph = 0.0f64;
        let mut out = Vec::with_capacity(symbols.len() * ns);
        for &s in symbols {
            let f = FC + df + (s as f64 - m as f64 / 2.0) * BAND_HZ / m as f64;
            for _ in 0..ns {
                out.push(ph.cos());
                ph = (ph + 2.0 * PI * f / SR) % (2.0 * PI);
            }
        }
        out
    }

    /// The audio heard: `lead` s of silence, the blocks (24 bytes: a short block, else a
    /// long one), 2 s of silence, then the channel (noise for snr_db relative to the blocks'
    /// power, the receiver's clock 30 ppm off).
    fn heard(msgs: &[Vec<u8>], sf: u32, df: f64, lead: f64, snr_db: f64, seed: u64) -> Vec<f64> {
        heard_as(msgs, None, sf, df, lead, snr_db, seed)
    }

    /// heard, every block of kind b (None: by the message's length, as heard).
    fn heard_as(msgs: &[Vec<u8>], b: Option<Block>, sf: u32, df: f64, lead: f64, snr_db: f64, seed: u64) -> Vec<f64> {
        let mut x = vec![0.0; (lead * SR) as usize];
        for msg in msgs {
            let b = b.unwrap_or(if msg.len() == RECORD_BYTES { Block::Short } else { Block::Long });
            x.extend(modulate_shifted(&frame_symbols(&data_symbols(msg, sf, b).unwrap(), sf, b), sf, df));
        }
        let power = crate::channel::active_power(&x);
        x.extend(vec![0.0; (2.0 * SR) as usize]);
        crate::channel::Channel::run(crate::channel::ChannelParams {
            snr_db: Some(snr_db), signal_power: power, clock_ppm: 30.0, seed, ..Default::default() }, &x)
    }

    fn listen(x: &[f64]) -> Vec<Found> {
        let mut live = Live::new();
        let mut out = Vec::new();
        for piece in x.chunks(4800) {                   // 100 ms at a time, as the apps feed
            out.extend(live.feed(piece));
        }
        out.extend(live.flush());
        out
    }

    /// The two-way link's frames (fsk16's short block and room-fsk16's) are told right after their end, and looking ahead
    /// loses none that was found without it, near the threshold and with two back to back; nothing is told twice.
    #[test]
    fn a_frame_is_told_at_once() {
        let n = 8;
        for (block, snr, blocks) in [(Block::Short, -7.0, 1), (Block::Short, -5.0, 2), (Block::RoomShort, -7.0, 1), (Block::RoomShort, -5.0, 2)] {
            let per = block_samples(4, block) as f64;
            // (found, the seconds from a block's end until it was told)
            let run = |seed: u64, on: bool| {
                let msgs: Vec<Vec<u8>> = (0..blocks).map(|i| record(900 + 10 * seed + i)).collect();
                let x = heard_as(&msgs, Some(block), 4, 60.0, 2.6 + 0.13 * seed as f64, snr, seed);
                let mut live = Live::new();
                for d in &mut live.detectors { d.looks_ahead = on; }
                let mut out: Vec<(Vec<u8>, f64)> = vec![];
                for (i, piece) in x.chunks(4800).enumerate() {
                    for f in live.feed(piece) { assert_eq!(f.block, block); out.push((f.message, ((i + 1) as f64 * 4800.0 - f.start as f64 - per) / SR)); }
                }
                out.extend(live.flush().into_iter().map(|f| (f.message, 9.0)));
                assert!(out.iter().all(|f| msgs.contains(&f.0)) && out.len() <= msgs.len(), "seed {seed}: {} told of {}", out.len(), msgs.len());
                out
            };
            let (mut with, mut without, mut late_with, mut late_without) = (0, 0, vec![], vec![]);
            let both: Vec<_> = std::thread::scope(|s| {
                let run = &run;
                let h: Vec<_> = (0..n).map(|seed| s.spawn(move || (run(seed, true), run(seed, false)))).collect();
                h.into_iter().map(|h| h.join().expect("no panic")).collect()
            });
            for (seed, (a, b)) in both.into_iter().enumerate() {
                assert!(b.iter().all(|f| a.iter().any(|g| g.0 == f.0)), "SNR {snr}, seed {seed}: lost by looking ahead");
                (with, without) = (with + a.len(), without + b.len());
                late_with.extend(a.iter().map(|f| f.1));
                late_without.extend(b.iter().map(|f| f.1));
            }
            for l in [&mut late_with, &mut late_without] { l.sort_by(f64::total_cmp); }
            let mid = |l: &[f64]| (l[l.len() / 2], l[l.len() - 1]);
            println!("{block:?}, SNR {snr}, {blocks} blocks: {with} of {} ahead (told after {:.2?} s), {without} without ({:.2?} s)", n * blocks, mid(&late_with), mid(&late_without));
            assert!(with > 0 && mid(&late_with).0 < 0.25, "{:?}", mid(&late_with));
        }
    }

    /// The real sync (E60): a block at an unknown time, offset +137 Hz, clock 30 ppm, 1 dB
    /// above E60's threshold, fed in 100 ms pieces: found once, by its own mode, decoded.
    #[test]
    fn finds_and_decodes_a_block() {
        for (sf, thr) in [(4u32, -6.0), (6, -11.0), (8, -16.0)] {
            let msg = message(40 + sf as u64);
            let x = heard(&[msg.clone()], sf, 137.0, 3.3, thr + 1.0, sf as u64);
            let found = listen(&x);
            println!("SF{sf}: {:?}", found.iter().map(|f| (f.sf, f.start, f.offset_hz, f.score)).collect::<Vec<_>>());
            assert_eq!(found.len(), 1, "SF{sf}: {} blocks", found.len());
            let f = &found[0];
            assert_eq!((f.sf, &f.message), (sf, &msg));
            // the refinement's step is 1/32 of the tone spacing: within 1/16 of it
            let bin = BAND_HZ / tones(sf) as f64;
            assert!((f.offset_hz - 137.0).abs() < bin / 16.0, "offset {} (bin {bin} Hz)", f.offset_hz);
            let t = 3.3 * SR;
            assert!((f.start as f64 - t).abs() < samples_per_symbol(sf) as f64 / 4.0, "start {} vs {t}", f.start);
        }
    }

    /// The symbol map of a decoded block (the apps' view): its sent tones are the frame's
    /// as transmitted; near the threshold the hard decision misses some that the code put
    /// right (picked differs there), on a clean signal none; the levels fill the frame.
    #[test]
    fn symbol_map_of_a_block() {
        let sf = 6;
        let msg = message(77);
        let frame = frame_symbols(&data_symbols(&msg, sf, Block::Long).unwrap(), sf, Block::Long);
        for (snr, wrong) in [(-10.0, 10..200), (10.0, 0..1)] {
            let found = listen(&heard(&[msg.clone()], sf, 137.0, 1.0, snr, 5));
            let m = found[0].map.as_ref().expect("a decoded block has its map");
            assert_eq!(m.sent, frame);
            assert_eq!((m.tones, m.levels.len(), m.picked.len()), (64, frame.len() * 64, frame.len()));
            assert_eq!(m.arrays.len(), N_ARRAYS);
            let n = m.sent.iter().zip(&m.picked).filter(|(a, b)| a != b).count();
            println!("{snr} dB: {n} of {} symbols picked wrong", frame.len());
            assert!(wrong.contains(&n), "{snr} dB: {n} wrong");
        }
    }

    /// The live map: tracked from the block's hint, its symbols come as the audio does (every
    /// one once, in order, the last before the block decodes); on a clean signal each
    /// symbol's strongest tone is the one sent, the arrays' and the data's alike.
    #[test]
    fn tracked_symbols_come_with_the_audio() {
        for sf in [6u32, 8] {
            let msg = message(90 + sf as u64);
            let sent = frame_symbols(&data_symbols(&msg, sf, Block::Long).unwrap(), sf, Block::Long);
            let x = heard(&[msg], sf, 137.0, 1.0, 10.0, 3);
            let mut live = Live::new();
            let (mut picked, mut decoded_at) = (Vec::new(), None);
            for (i, piece) in x.chunks(4800).enumerate() {
                if !live.feed(piece).is_empty() {
                    decoded_at = Some(picked.len());
                }
                for h in live.take_hints() {
                    live.track(h.sf, Some((h.start, h.offset_hz, h.block)));
                }
                for r in live.take_rows() {
                    assert_eq!((r.sf, r.first), (sf, picked.len()), "piece {i}");
                    picked.extend(r.cells().1);
                }
            }
            let wrong = sent.iter().zip(&picked).filter(|(a, b)| a != b).count();
            println!("SF{sf}: {} of {} symbols live, {wrong} wrong, decoded after {decoded_at:?}", picked.len(), sent.len());
            assert_eq!(picked.len(), sent.len());
            assert_eq!(decoded_at, Some(sent.len()), "every symbol before the block decodes");
            assert!(wrong <= sent.len() / 50, "SF{sf}: {wrong} wrong");
        }
    }

    /// The short block with the real sync: unknown time, offset +137 Hz, clock 30 ppm, 1 dB
    /// above its threshold (E63): found once, as a short block, by its own mode.
    #[test]
    fn finds_a_short_block() {
        for (sf, thr) in [(4u32, -7.5), (6, -12.0), (8, -17.0)] {
            let msg = record(60 + sf as u64);
            let found = listen(&heard(&[msg.clone()], sf, 137.0, 2.1, thr + 1.0, 20 + sf as u64));
            println!("short SF{sf}: {:?}", found.iter().map(|f| (f.sf, f.block, f.start, f.score)).collect::<Vec<_>>());
            assert_eq!(found.len(), 1, "SF{sf}: {} blocks", found.len());
            assert_eq!((found[0].sf, found[0].block, &found[0].message), (sf, Block::Short, &msg));
            let t = 2.1 * SR;
            assert!((found[0].start as f64 - t).abs() < samples_per_symbol(sf) as f64 / 4.0);
        }
    }

    /// Short and long blocks back to back in any order, weak and strong: each found once,
    /// as its own block (a decoded block silences both templates over its span only).
    #[test]
    fn short_and_long_back_to_back() {
        let short = |i: u64| record(80 + i);
        let msgs = vec![short(0), message(90), short(1), short(2), message(91), short(3)];
        for snr in [-3.0, 10.0, 40.0] {
            let mut found = listen(&heard(&msgs, 4, 55.0, 1.0, snr, 4));
            // (each template reports in time order; the short one runs ahead of the long)
            found.sort_by_key(|f| f.start);
            assert_eq!(found.iter().map(|f| f.message.clone()).collect::<Vec<_>>(), msgs, "{snr} dB");
            assert!(found.iter().all(|f| (f.block == Block::Short) == (f.message.len() == RECORD_BYTES)));
        }
    }

    /// Blocks back to back are each found (the first one's span makes no candidates that
    /// hide the second).
    #[test]
    fn blocks_back_to_back() {
        let msgs: Vec<Vec<u8>> = (0..3).map(|i| message(70 + i)).collect();
        let found = listen(&heard(&msgs, 4, -80.0, 1.0, -4.0, 3));
        assert_eq!(found.iter().map(|f| f.message.clone()).collect::<Vec<_>>(), msgs);
    }

    /// Blocks back to back on a strong or clean signal: every cell of the true frame and
    /// of its neighbours a quarter symbol off reaches the cap, and the tie went to the
    /// wrong one (step 3 found only the last of 5 blocks above ~10 dB); the uncapped
    /// energy breaks the tie, and a block decoded later keeps an earlier one's candidates.
    #[test]
    fn strong_blocks_back_to_back() {
        let msgs: Vec<Vec<u8>> = (0..4).map(|i| message(70 + i)).collect();
        for snr in [10.0, 40.0, 200.0] {
            let found = listen(&heard(&msgs, 4, 0.0, 1.0, snr, 3));
            assert_eq!(found.iter().map(|f| f.message.clone()).collect::<Vec<_>>(), msgs, "{snr} dB");
        }
    }

    /// Measurement, by hand (cargo test --release -p phonon-core --lib mfsk::tests::measure
    /// -- --ignored --nocapture, ~3 min): blocks decoded with the real sync at E60's
    /// thresholds (ideal channel, clock 30 ppm, offset +-200 Hz), and the CPU time of
    /// listening (all three modes) per second of audio.
    #[test]
    #[ignore]
    fn measure() {
        for (sf, thr) in [(4u32, -6.0), (6, -11.0), (8, -16.0)] {
            for d in [-1.0, 0.0, 1.0] {
                let mut ok = 0;
                for seed in 0..10u64 {
                    let msg = message(500 + seed);
                    let df = (seed as f64 * 0.37).fract() * 400.0 - 200.0;
                    let found = listen(&heard(&[msg.clone()], sf, df, 1.7, thr + d, 900 + seed));
                    ok += found.iter().any(|f| f.message == msg) as usize;
                }
                println!("SF{sf} at {:+.0} dB: {ok} of 10", thr + d);
            }
        }
        for (sf, thr) in [(4u32, -7.5), (6, -12.0), (8, -17.0)] {
            for d in [-1.0, 0.0, 1.0] {
                let mut ok = 0;
                for seed in 0..10u64 {
                    let msg = record(700 + seed);
                    let df = (seed as f64 * 0.37).fract() * 400.0 - 200.0;
                    let found = listen(&heard(&[msg.clone()], sf, df, 1.7, thr + d, 950 + seed));
                    ok += found.iter().any(|f| f.message == msg) as usize;
                }
                println!("short SF{sf} at {:+.1} dB: {ok} of 10", thr + d);
            }
        }
        let mut r = Rng::new(5);
        let x: Vec<f64> = (0..(120.0 * SR) as usize).map(|_| 0.1 * r.normal()).collect();
        let t = std::time::Instant::now();
        listen(&x);
        println!("listening: {:.1} ms of CPU per second of audio", t.elapsed().as_secs_f64() * 1000.0 / 120.0);
    }

    /// The ceiling on a symbol's SNR (MAX_SYMBOL_SNR, DESIGN E74 4): a strong fsk64 / fsk256
    /// long block through a mild room (RT60 0.3 s, 25 % late) behind a steep response (two
    /// one-pole low-passes at 400 Hz: ~25 dB over the band), 10 and 30 dB SNR: decoded. Without
    /// the ceiling only fsk256 at 10 dB did (1 of 4): the echo under the strong low tones made
    /// confident wrong decisions.
    #[test]
    fn strong_signal_with_echo_decodes() {
        let h = room_ir(0.3, 0.25, 9);
        let a = (-2.0 * PI * 400.0 / SR).exp();
        for sf in [6u32, 8] {
            for snr in [10.0, 30.0] {
                let msg = message(80 + sf as u64);
                let mut x = vec![0.0; (1.1 * SR) as usize];
                x.extend(modulate_block(&msg, sf, Block::Long).unwrap());
                x.extend(vec![0.0; (2.0 * SR) as usize]);
                let mut y = convolve(&x, &h);
                for _ in 0..2 {
                    let mut prev = 0.0;
                    for v in y.iter_mut() {
                        prev = (1.0 - a) * *v + a * prev;
                        *v = prev;
                    }
                }
                let power = crate::channel::active_power(&y);
                let y = crate::channel::Channel::run(crate::channel::ChannelParams {
                    snr_db: Some(snr), signal_power: power, clock_ppm: 30.0, seed: 3, ..Default::default() }, &y);
                let found = listen(&y);
                assert!(found.iter().any(|f| f.message == msg), "SF{sf} at {snr} dB: {} found", found.len());
            }
        }
    }

    /// The sequence estimator (DESIGN E75): fsk64 / fsk256 long blocks in synthetic rooms
    /// (fsk64: RT60 0.6 s, 60 % late; fsk256, the slower, needs RT60 2 s, 90 % late to fail
    /// symbol by symbol), 10 dB, +23 Hz, 30 ppm, the real sync: decoded; symbol by symbol
    /// alone (decode_powers on the same rows) they fail. And a frame of noise alone
    /// "decodes" to nothing (with A ~ 0 the all-zero codeword would satisfy the parity).
    #[test]
    fn echo_sequence_estimator_in_a_room() {
        for (sf, h) in [(6u32, room_ir(0.6, 0.6, 74)), (8, room_ir(2.0, 0.9, 74))] {
            let msg = message(75 + sf as u64);
            let mut x = vec![0.0; (2.1 * SR) as usize];
            x.extend(modulate_shifted(&frame_symbols(&data_symbols(&msg, sf, Block::Long).unwrap(), sf, Block::Long), sf, 23.0));
            x.extend(vec![0.0; (2.0 * SR) as usize]);
            let y = convolve(&x, &h);
            let power = crate::channel::active_power(&y);
            let y = crate::channel::Channel::run(crate::channel::ChannelParams {
                snr_db: Some(10.0), signal_power: power, clock_ppm: 30.0, seed: 7, ..Default::default() }, &y);
            let found = listen(&y);
            assert!(found.iter().any(|f| f.block == Block::Long && f.message == msg), "SF{sf}: not decoded");
            // the same block symbol by symbol, at the sync the receiver found
            let f = found.iter().find(|f| f.message == msg).unwrap();
            let z = Baseband::all(&y);
            let l = 2.0 * tones(sf) as f64 * (1.0 + 30e-6);
            let t0 = f.start as f64 / DECIM as f64;
            let plain = (-4..=4).any(|k| {
                let t0 = t0 + k as f64;
                decode_powers(&block_powers(&z, sf, Block::Long, |p| t0 + p * l, |_| f.offset_hz), sf, Block::Long).0
                    .is_some_and(|m| m == msg)
            });
            assert!(!plain, "SF{sf}: symbol by symbol decoded too: not a test of the estimator");
        }
        let mut r = crate::channel::Rng::new(1);
        for sf in [6u32, 8] {
            let n = n_symbols(sf, Block::Long) + 3;
            let frame: Vec<Vec<f64>> = (0..n).map(|_| (0..tones(sf)).map(|_| r.normal().powi(2) + r.normal().powi(2)).collect()).collect();
            assert!(decode_echo(&frame, sf, Block::Long).0.is_none(), "SF{sf}: noise decoded");
        }
    }

    /// The room block's thresholds (DESIGN E74), by hand (cargo test --release -p phonon-core
    /// --lib measure_room -- --ignored --nocapture; ~15 min, one thread): white noise with the
    /// real sync (as measure), then the synthetic room of room_block_in_a_room at several SNRs
    /// for fsk64's long block and room-fsk64's (measured: white 10 / 10 from -12 dB room-fsk64,
    /// -17 room-fsk256; E74's measured rooms are the real comparison: e74_room_hop.py core).
    #[test]
    #[ignore]
    fn measure_room() {
        for (sf, thr) in [(6u32, -11.0), (8, -16.0)] {
            for d in [-3.0, -2.0, -1.0, 0.0, 1.0] {
                let mut ok = 0;
                for seed in 0..10u64 {
                    let msg = message(500 + seed);
                    let df = (seed as f64 * 0.37).fract() * 400.0 - 200.0;
                    let found = listen(&heard_as(&[msg.clone()], Some(Block::Room), sf, df, 1.7, thr + d, 900 + seed));
                    ok += found.iter().any(|f| f.message == msg && f.block == Block::Room) as usize;
                }
                println!("room SF{sf} white at {:+.0} dB: {ok} of 10", thr + d);
            }
        }
        for (rt60, late) in [(0.6, 0.6)] {
            for (sf, b) in [(6u32, Block::Long), (6, Block::Room)] {
                let mut line = String::new();
                for snr in [-12.0, -8.0, -4.0, 0.0, 4.0, 10.0, 20.0] {
                    let mut ok = 0;
                    for seed in 0..6u64 {
                        let h = room_ir(rt60, late, 300 + seed);
                        let msg = message(600 + seed);
                        let mut x = vec![0.0; (1.3 * SR) as usize];
                        x.extend(modulate_shifted(&frame_symbols(&data_symbols(&msg, sf, b).unwrap(), sf, b), sf, 31.0));
                        x.extend(vec![0.0; (2.0 * SR) as usize]);
                        let y = convolve(&x, &h);
                        let power = crate::channel::active_power(&y);
                        let y = crate::channel::Channel::run(crate::channel::ChannelParams {
                            snr_db: Some(snr), signal_power: power, clock_ppm: 30.0, seed: 40 + seed, ..Default::default() }, &y);
                        ok += listen(&y).iter().any(|f| f.message == msg) as usize;
                    }
                    line += &format!(" {snr:+.0}:{ok}");
                }
                println!("room RT60 {rt60} late {late}: SF{sf} {b:?} (of 6){line}");
            }
        }
    }

    /// One noise of E69's kinds, n samples, scaled to the in-band (400-2600 Hz) power that
    /// white noise of the given SNR (3 kHz, against signal power p) has there: "white";
    /// "carrier" (one tone drifting +-15 Hz, as e69 tones(), over white 30 dB below the
    /// signal: the recording's own floor); "colour" (white through a one-pole 500 Hz low
    /// pass: a room's power mostly low in the band).
    fn real_noise(kind: &str, n: usize, p: f64, snr_db: f64, seed: u64) -> Vec<f64> {
        let mut r = Rng::new(seed);
        let n0 = p / 10f64.powf(snr_db / 10.0) / 3000.0;         // density per Hz
        let in_band = n0 * 2200.0;
        let white = |r: &mut Rng, s2: f64| -> Vec<f64> { (0..n).map(|_| s2.sqrt() * r.normal()).collect() };
        match kind {
            "white" => white(&mut r, n0 * SR / 2.0),
            "carrier" => {
                let f0 = 500.0 + 2000.0 * r.uniform();
                let (fm, ph) = (0.02 + 0.08 * r.uniform(), 2.0 * PI * r.uniform());
                let a = (2.0 * in_band).sqrt();
                let mut x = white(&mut r, p / 1000.0 / 3000.0 * SR / 2.0);
                let mut phase = 0.0f64;
                for (i, v) in x.iter_mut().enumerate() {
                    let f = f0 + 15.0 * (2.0 * PI * fm * i as f64 / SR + ph).sin();
                    phase = (phase + 2.0 * PI * f / SR) % (2.0 * PI);
                    *v += a * phase.sin();
                }
                x
            }
            "colour" => {
                let w = white(&mut r, 1.0);
                let k = (-2.0 * PI * 500.0 / SR).exp();
                let mut y = 0.0;
                let x: Vec<f64> = w.iter().map(|v| { y = k * y + (1.0 - k) * v; y }).collect();
                // its in-band power, measured by an FFT-free sum: the one-pole's |H|^2
                // integrated over 400-2600 Hz in 1 Hz steps, times the white density
                let dens = 1.0 / (SR / 2.0);
                let band: f64 = (400..2600).map(|f| {
                    let z = Complex64::from_polar(1.0, -2.0 * PI * f as f64 / SR);
                    ((1.0 - k) / (Complex64::new(1.0, 0.0) - k * z)).norm_sqr()
                }).sum::<f64>() * dens;
                let g = (in_band / band).sqrt();
                x.iter().map(|v| g * v).collect()
            }
            _ => unreachable!(),
        }
    }

    /// Diagnosis for E71, by hand (cargo test --release -p phonon-core --lib
    /// mfsk::tests::noise_kinds -- --ignored --nocapture): short blocks in E69's noises;
    /// per SNR the blocks decoded with the real sync (Live) and with genie timing. Equal:
    /// the soft bits lose it, not the sync.
    #[test]
    #[ignore]
    fn noise_kinds() {
        let lead = 1.7;
        for kind in ["white", "carrier", "colour"] {
            for (sf, thr) in [(4u32, -7.5), (6, -12.0), (8, -17.0)] {
                let mut line = format!("{kind:8} SF{sf}:");
                for d in (0..=20).step_by(2) {
                    let snr = thr - 9.0 + d as f64;
                    let (mut live, mut genie) = (0, 0);
                    for seed in 0..10u64 {
                        let msg = record(800 + seed);
                        let b = Block::Short;
                        let mut x = vec![0.0; (lead * SR) as usize];
                        x.extend(modulate_block(&msg, sf, b).unwrap());
                        x.extend(vec![0.0; (2.0 * SR) as usize]);
                        let p = 0.5;
                        let nz = real_noise(kind, x.len(), p, snr, 3000 + seed);
                        let y: Vec<f64> = x.iter().zip(&nz).map(|(a, b)| a + b).collect();
                        live += listen(&y).iter().any(|f| f.message == msg) as usize;
                        let z = Baseband::all(&y);
                        let l = 2.0 * tones(sf) as f64;
                        let t0 = lead * FS4;
                        let pw = block_powers(&z, sf, b, |p| t0 + p * l, |_| 0.0);
                        genie += (decode_powers(&pw, sf, b).0.as_deref() == Some(msg.as_slice())) as usize;
                    }
                    line += &format!(" {snr:+.0}:{live}/{genie}");
                }
                println!("{line}");
            }
        }
    }

    /// Noise alone (60 s, white): nothing decoded.
    #[test]
    fn noise_alone_decodes_nothing() {
        let mut r = Rng::new(11);
        let x: Vec<f64> = (0..(60.0 * SR) as usize).map(|_| 0.1 * r.normal()).collect();
        assert!(listen(&x).is_empty());
    }

    #[test]
    fn frame_and_sizes() {
        let (l, s) = (Block::Long, Block::Short);
        assert_eq!((n_data(4, l), n_data(6, l), n_data(8, l)), (510, 340, 255));
        assert_eq!((n_data(4, s), n_data(6, s), n_data(8, s)), (144, 96, 72));
        assert_eq!((l.message_bytes(), s.message_bytes()), (MESSAGE_BYTES, RECORD_BYTES));
        assert_eq!((samples_per_symbol(4), samples_per_symbol(8)), (384, 6144));
        // long blocks: 4.30 s, 11.78 s, 36.22 s; short: 1.376 s, 3.968 s, 12.8 s
        assert_eq!(block_samples(4, l), 538 * 384);
        assert_eq!([4, 6, 8].map(|sf| block_samples(sf, s)), [172 * 384, 124 * 1536, 100 * 6144]);
        let (arrays, pos) = layout(6, l);
        assert_eq!(arrays.iter().map(|a| a.1).collect::<Vec<_>>(), vec![0, 92, 184, 276]);
        assert_eq!(pos.len(), 340);
        let (arrays, pos) = layout(6, s);
        assert_eq!(arrays.iter().map(|a| a.1).collect::<Vec<_>>(), vec![0, 31, 62, 93]);
        assert_eq!(pos.len(), 96);
        assert_eq!((0..7).map(|c| costas_tone(c, 16)).collect::<Vec<_>>(), vec![1, 3, 5, 8, 10, 12, 14]);
        // the 8 arrays: all different, each a Costas array (every displacement (dt, dv) once)
        let all: Vec<&[u8; 7]> = COSTAS.iter().chain(COSTAS_SHORT.iter()).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(all.iter().enumerate().all(|(j, b)| i == j || a != b), "array {i} repeated");
            let mut seen = std::collections::HashSet::new();
            for x in 0..K {
                for y in x + 1..K {
                    assert!(seen.insert((y - x, a[y] as i32 - a[x] as i32)), "array {i} is not a Costas array");
                }
            }
        }
        for b in [l, s] {
            let mut p = b.permutation().to_vec();
            assert_eq!(p.len(), b.coded_bits());
            p.sort();
            assert!(p.iter().enumerate().all(|(i, &v)| i == v), "a permutation");
        }
    }

    /// Clean audio, timing and frequency known: every mode gives the message back.
    #[test]
    fn round_trip_clean() {
        for b in [Block::Long, Block::Short] {
            for sf in SFS {
                let msg = message(sf as u64)[..b.message_bytes()].to_vec();
                let x = modulate_block(&msg, sf, b).unwrap();
                assert_eq!(x.len(), block_samples(sf, b));
                let z = Baseband::all(&x);
                let l = 2.0 * tones(sf) as f64;
                let p = block_powers(&z, sf, b, |p| p * l, |_| 0.0);
                let (got, _) = decode_powers(&p, sf, b);
                assert_eq!(got.as_deref(), Some(msg.as_slice()), "{b:?} SF{sf}");
            }
        }
    }

    /// The room block (PROTOCOL 19.7) on a clean channel: every room SF, through the
    /// receiver's frame powers and RAKE; the echo profile of a clean channel ~0.
    #[test]
    fn room_round_trip_clean() {
        let b = Block::Room;
        for sf in ROOM_SFS {
            let msg = message(70 + sf as u64);
            let x = modulate_block(&msg, sf, b).unwrap();
            assert_eq!(x.len(), block_samples(sf, b));
            assert_eq!(n_data(sf, b), 2040usize.div_ceil(sf as usize - 2));
            // every data symbol in its frame position's group
            let (_, pos) = layout(sf, b);
            let q = tones(sf) / ROOM_GROUPS;
            for (&p, &t) in pos.iter().zip(&data_symbols(&msg, sf, b).unwrap()) {
                assert_eq!(t as usize / q, p % ROOM_GROUPS);
            }
            let z = Baseband::all(&x);
            let l = 2.0 * tones(sf) as f64;
            let frame = frame_powers(&z, sf, b, |p| p * l, |_| 0.0);
            let w = echo_profile(&frame, sf, b);
            // (of 16 tones a data symbol after an array has by chance the tone of a cell before it: 1/28 for each; here two)
            let most = if sf == 4 { 0.1 } else { 0.01 };
            assert!(w[1..].iter().all(|&v| v < most), "SF{sf}: {w:?}");
            let (got, _) = decode_powers(&room_powers(&frame, sf, b), sf, b);
            assert_eq!(got.as_deref(), Some(msg.as_slice()), "SF{sf}");
        }
    }

    /// A room's impulse response, synthetic: the direct sound, then a diffuse tail of
    /// Gaussian taps decaying with `rt60` s, `late` = its share of the energy after 8 ms
    /// (E68: one room at 2-3 m ~0.5 in 0.5-2 kHz, three rooms ~0.6), unit energy.
    fn room_ir(rt60: f64, late: f64, seed: u64) -> Vec<f64> {
        let mut r = Rng::new(seed);
        let n = (rt60 * SR) as usize;
        let tau = rt60 / 6.9 / 2.0;                  // amplitude decay: energy -60 dB at rt60
        let mut h: Vec<f64> = (0..n).map(|i| {
            let t = i as f64 / SR;
            if t < 0.002 { 0.0 } else { r.normal() * (-t / tau).exp() }
        }).collect();
        let tail: f64 = h.iter().map(|v| v * v).sum();
        let d = (tail * (1.0 - late) / late).sqrt();
        h[0] = d;
        let e: f64 = h.iter().map(|v| v * v).sum::<f64>().sqrt();
        h.iter().map(|v| v / e).collect()
    }

    fn convolve(x: &[f64], h: &[f64]) -> Vec<f64> {
        let mut planner = FftPlanner::new();
        let n = (x.len() + h.len()).next_power_of_two();
        let (f, i) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
        let mut a: Vec<Complex64> = (0..n).map(|k| Complex64::new(x.get(k).copied().unwrap_or(0.0), 0.0)).collect();
        let mut b: Vec<Complex64> = (0..n).map(|k| Complex64::new(h.get(k).copied().unwrap_or(0.0), 0.0)).collect();
        f.process(&mut a);
        f.process(&mut b);
        for (u, v) in a.iter_mut().zip(&b) {
            *u *= v / n as f64;
        }
        i.process(&mut a);
        a[..x.len()].iter().map(|c| c.re).collect()
    }

    /// The room block's point (DESIGN E74): in a synthetic room (RT60 1.2 s, 80 % of the
    /// energy late), 10 dB SNR, offset +23 Hz, clock 30 ppm, the real sync: fsk64's long
    /// block fails (even through the sequence estimator: since E75 a milder room, RT60
    /// 0.6 s, no longer stops it), the room-fsk64 block decodes (found as a room block); the
    /// echo profile the receiver measures says there is an echo.
    #[test]
    fn room_block_in_a_room() {
        let h = room_ir(1.2, 0.8, 74);
        let sf = 6;
        let mut got = Vec::new();
        for b in [Block::Long, Block::Room] {
            let msg = message(74);
            let mut x = vec![0.0; (2.1 * SR) as usize];
            x.extend(modulate_shifted(&frame_symbols(&data_symbols(&msg, sf, b).unwrap(), sf, b), sf, 23.0));
            x.extend(vec![0.0; (2.0 * SR) as usize]);
            let y = convolve(&x, &h);
            let power = crate::channel::active_power(&y);
            let y = crate::channel::Channel::run(crate::channel::ChannelParams {
                snr_db: Some(10.0), signal_power: power, clock_ppm: 30.0, seed: 7, ..Default::default() }, &y);
            let found = listen(&y);
            println!("{b:?}: {:?}", found.iter().map(|f| (f.block, f.start, f.score, f.iterations)).collect::<Vec<_>>());
            got.push(found.iter().any(|f| f.block == b && f.message == msg));
            if b == Block::Room {
                assert!(found.iter().all(|f| f.block == Block::Room), "a room block taken for another");
                let z = Baseband::all(&y);
                let l = 2.0 * tones(sf) as f64 * (1.0 + 30e-6);
                let t0 = 2.1 * FS4;
                let w = (-4..=4).map(|k| {
                    let t0 = t0 + k as f64;
                    echo_profile(&frame_powers(&z, sf, b, |p| t0 + p * l, |_| 23.0), sf, b)
                }).max_by(|a, b| a[0].total_cmp(&b[0])).unwrap();
                println!("echo profile {w:?}");
                assert!(w[1] > 0.05, "{w:?}");
            }
        }
        assert_eq!(got, vec![false, true], "fsk64 long, room-fsk64");
    }

    /// Run 78: the noise of a room is all in its lowest tones. Measured tone by tone it takes the words of the lowest group alone; as one level
    /// for the four groups it took the block (DESIGN E114).
    #[test]
    fn noise_in_one_group_does_not_take_a_hopping_block() {
        let (sf, b) = (6, Block::Room);
        let l = 2.0 * tones(sf) as f64;
        let got = (0..12u64).map(|i| {
            let msg = message(900 + i);
            let mut x = modulate_block(&msg, sf, b).unwrap();
            let power = crate::channel::active_power(&x);
            let mut r = Rng::new(i);
            // (two one-pole low-passes: most of it under the second group)
            let (mut u, mut v) = (0.0, 0.0);
            let noise: Vec<f64> = x.iter().map(|_| { u += 0.06 * (r.normal() - u); v += 0.06 * (u - v); v }).collect();
            let g = (power / (noise.iter().map(|n| n * n).sum::<f64>() / noise.len() as f64) * 10f64.powf(21.0 / 10.0)).sqrt();
            for (x, n) in x.iter_mut().zip(&noise) { *x += g * n; }
            let frame = frame_powers(&Baseband::all(&x), sf, b, |p| p * l, |_| 0.0);
            let right = |m: Option<Vec<u8>>| (m.as_deref() == Some(msg.as_slice())) as usize;
            [right(decode_room(&frame, sf, b).0), right(decode_powers(&room_powers(&frame, sf, b), sf, b).0)]
        }).fold([0, 0], |a, g| [a[0] + g[0], a[1] + g[1]]);
        println!("tone by tone, one level: {got:?} of 12");
        assert!(got[0] >= 11 && got[1] <= 4, "{got:?}");
    }

    /// Theory (CLAUDE.md 6): 16-FSK's symbol error rate on AWGN = noncoherent orthogonal
    /// M-ary signalling, P = sum_k (-1)^(k+1) C(M-1, k) / (k+1) exp(-k / (k+1) Es/N0).
    /// E60: -4 dB gave 0.035 measured, 0.038 theory.
    #[test]
    fn symbol_errors_on_theory() {
        let sf = 4;
        let m = tones(sf);
        let snr_db = -4.0;
        let es_n0 = 10f64.powf(snr_db / 10.0) * 3000.0 * m as f64 / BAND_HZ;
        let mut theory = 0.0;
        let mut c = 1.0;                                     // C(M-1, k)
        for k in 1..m {
            c *= (m - k) as f64 / k as f64;
            let sign = if k % 2 == 1 { 1.0 } else { -1.0 };
            theory += sign * c / (k + 1) as f64 * (-(k as f64) / (k + 1) as f64 * es_n0).exp();
        }
        let mut r = Rng::new(7);
        let sym: Vec<u16> = (0..6000).map(|_| (r.next_u64() % m as u64) as u16).collect();
        let x = noisy(&modulate(&sym, sf), snr_db, 8);
        let z = Baseband::all(&x);
        let mut fft = SymbolFft::new(sf);
        let mut row = vec![0.0; m];
        let l = 2 * m;
        let mut errors = 0;
        for (i, &s) in sym.iter().enumerate().skip(1).take(sym.len() - 2) {
            fft.powers(&z, (i * l) as f64, 0.0, &mut row);
            let best = (0..m).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
            errors += (best != s as usize) as usize;
        }
        let ser = errors as f64 / (sym.len() - 2) as f64;
        println!("16-FSK at {snr_db} dB: SER {ser:.4}, theory {theory:.4}");
        assert!((ser / theory - 1.0).abs() < 0.25, "SER {ser:.4} vs theory {theory:.4}");
    }

    /// At E60's thresholds (ideal channel, genie timing) a block decodes; 4 dB under, not.
    #[test]
    fn decodes_at_the_e60_threshold() {
        for (sf, thr) in [(4u32, -6.0), (6, -11.0), (8, -16.0)] {
            let mut ok = [0, 0];
            for seed in 0..6u64 {
                let msg = message(seed);
                let x = modulate_block(&msg, sf, Block::Long).unwrap();
                let l = 2.0 * tones(sf) as f64;
                for (i, snr) in [thr + 1.0, thr - 4.0].iter().enumerate() {
                    let z = Baseband::all(&noisy(&x, *snr, 100 + seed));
                    let p = block_powers(&z, sf, Block::Long, |p| p * l, |_| 0.0);
                    ok[i] += (decode_powers(&p, sf, Block::Long).0.as_deref() == Some(msg.as_slice())) as usize;
                }
            }
            println!("SF{sf}: {} of 6 at {} dB, {} of 6 at {} dB", ok[0], thr + 1.0, ok[1], thr - 4.0);
            assert!(ok[0] >= 5 && ok[1] <= 1, "SF{sf}: {ok:?}");
        }
    }

    /// A carrier drifting in band (E71): with one noise level for all tones it took the
    /// signal's place (a short fsk64 block failed 10 dB over white noise's threshold); with
    /// a level per tone it is one lost tone: genie timing, its power that of white noise at
    /// 2 dB under the white threshold, the block decodes.
    #[test]
    fn carrier_in_band() {
        let (sf, b) = (6u32, Block::Short);
        let mut ok = 0;
        for seed in 0..6u64 {
            let msg = record(300 + seed);
            let x = modulate_block(&msg, sf, b).unwrap();
            let nz = real_noise("carrier", x.len(), 0.5, -14.0, 400 + seed);
            let y: Vec<f64> = x.iter().zip(&nz).map(|(a, b)| a + b).collect();
            let l = 2.0 * tones(sf) as f64;
            let p = block_powers(&Baseband::all(&y), sf, b, |p| p * l, |_| 0.0);
            ok += (decode_powers(&p, sf, b).0.as_deref() == Some(msg.as_slice())) as usize;
        }
        assert!(ok >= 5, "{ok} of 6");
    }

    /// The record (PROTOCOL 19.5): the charset the transmitter picks, round trips, and what
    /// the receiver refuses.
    #[test]
    fn short_record() {
        let text = |r: Option<Record>| match r {
            Some(Record::Text(t)) => t,
            other => panic!("{other:?}"),
        };
        // ASCII and short Cyrillic: UTF-8 (bit 5 clear)
        for t in ["", "CQ CQ de Phonon 73", "Привіт, 73!", "123456789012345678901"] {
            let r = build_record(t).unwrap();
            assert_eq!((r[0] & 0x20, (r[0] & 0x1F) as usize), (0, t.len()), "{t}");
            assert_eq!(text(parse_record(&r)), t);
        }
        // 28 bytes of UTF-8, 19 of KOI8-U: KOI8-U, every Ukrainian letter
        let t = "Їжак Ґава є: Phonon";
        let r = build_record(t).unwrap();
        assert_eq!((r[0] & 0x20, r[0] & 0x1F), (0x20, 19));
        assert_eq!(text(parse_record(&r)), t);
        let all = "АБВГҐДЕЄЖЗИІЇЙКЛМНОПРСТУФХЦЧШЩЬЮЯабвгґдеєжзиіїйклмнопрстуфхцчшщьюя";
        assert_eq!(koi8u_decode(&koi8u_encode(all).unwrap()), all);
        // neither fits, or a character KOI8-U lacks
        assert_eq!(build_record("1234567890123456789012"), None);
        assert_eq!(build_record("Їжак Ґава є: Phonon!!!"), None);
        assert_eq!(build_record("日本語 日本語 日本語"), None);
        // damaged, silence, a length over 21, a newer format
        let mut bad = build_record("hello").unwrap();
        bad[3] ^= 1;
        assert_eq!(parse_record(&bad), None);
        assert_eq!(parse_record(&[0u8; RECORD_BYTES]), None);
        let with_crc = |b0: u8| {
            let mut r = [0u8; RECORD_BYTES];
            r[0] = b0;
            let c = crate::crc::crc16_ccitt(&r[..22], 0xFFFF).to_be_bytes();
            r[22..].copy_from_slice(&c);
            r
        };
        assert_eq!(parse_record(&with_crc(22)), None);
        assert_eq!(parse_record(&with_crc(0x80 | 3)), Some(Record::Newer(2)));
        assert_eq!(parse_record(&build_record("hi").unwrap()[..23]), None);
    }

    /// The short block with genie timing on the ideal channel: decodes 1 dB over its
    /// threshold (E63, -7.5 / -12 / -17 dB: 1.5 / 1 / 1 dB under the long block's), not
    /// 4 dB under it.
    #[test]
    fn short_block_threshold() {
        for (sf, thr) in [(4u32, -7.5), (6, -12.0), (8, -17.0)] {
            let mut ok = [0, 0];
            for seed in 0..6u64 {
                let msg = record(seed);
                let x = modulate_block(&msg, sf, Block::Short).unwrap();
                let l = 2.0 * tones(sf) as f64;
                for (i, snr) in [thr + 1.0, thr - 4.0].iter().enumerate() {
                    let z = Baseband::all(&noisy(&x, *snr, 200 + seed));
                    let p = block_powers(&z, sf, Block::Short, |p| p * l, |_| 0.0);
                    ok[i] += (decode_powers(&p, sf, Block::Short).0.as_deref() == Some(msg.as_slice())) as usize;
                }
            }
            println!("short SF{sf}: {} of 6 at {} dB, {} of 6 at {} dB", ok[0], thr + 1.0, ok[1], thr - 4.0);
            assert!(ok[0] >= 5 && ok[1] <= 1, "SF{sf}: {ok:?}");
        }
    }
}
