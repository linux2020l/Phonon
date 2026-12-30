//! The slow OFDM (PROTOCOL 20, experimental): room-qpsk-x3 .. -x23 (500-2500 Hz, for rooms) and
//! ultra-qpsk-x3 .. -x21 (17.5-19.5 kHz). Between the M-FSK modems and the OFDM ones: every bit of a codeword goes
//! out several times on other carriers and at other times, and the receiver, which knows the channel from
//! pilots, adds the copies up in phase. M-FSK cannot: an echo's notches cost it 5-7 dB (notes, 2026-12-24).
//!
//! **A block** is one codeword and carries what an M-FSK block does (mfsk::build_message: header C + packet, 127
//! bytes, ldpc12, 2040 bits), so files, repeats and events are stream_mfsk.rs's. No preamble and no header: the
//! block is found, and its rate told, by its pilots.
//!
//! **The signal**: symbols of 160 + 20 ms, 320 carriers in 2 kHz, QPSK (the audible ones had 320 + 20 ms and 640 carriers until
//! TX-31: a hand that moves the phone at 20 cm/s cost them up to half of the blocks, DECISIONS J12, B39). Cell (s, j) is a pilot when (s + j) % 4 == 0, worth
//! a[s] b[j]: b[j] = 1 - 2 (fmix32(j + 0x510) & 1), a[s] = 1 - 2 (fmix32(s + 64 sf + 0x5A000) & 1). As a product
//! the pilots can be looked for cheaply (Detector). The data cells in order (symbols, then carriers) take bit pairs
//! (I, Q); bit i of the block's stream is codeword bit P_q[i % 2040], q = i / 2040 the copy, P_q[i] = P[(i + 577 q) % 2040]
//! with P = mfsk::permutation(2040), so a bit's copies lie far apart in time and frequency; it goes out inverted
//! when fmix32(i + 65536 sf) & 1 (its own for every rate: the start of one rate's block is no block of another's).

use std::f64::consts::{FRAC_1_SQRT_2, TAU};
use std::sync::{Arc, OnceLock};

use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use crate::hash::fmix32;
use crate::mfsk::{Baseband, Block, Found, Hint, DECIM};
use crate::ofdm::{modulation, OfdmModem, Profile};
use crate::wiener::{estimate_with, Reach};

const ZERO: Complex64 = Complex64 { re: 0.0, im: 0.0 };
/// The pilots' spacing in the grid.
const PS: usize = 4;

/// One modem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub name: &'static str,
    /// its code in the places where M-FSK has a spreading factor (mfsk::MODEMS)
    pub sf: u32,
    pub ultra: bool,
    pub n_sym: usize,
    /// what it carries: a packet (Slow), or a record of 24 bytes (Short: its code and permutation), or a receipt
    pub block: Block,
}

/// The names (the author, 2026-12-25): x and how many times every bit goes out, rounded; x3 is ~400 bit/s net (108 bytes of
/// a file a block), x23 / x21 ~50.
pub const MODES: [Mode; 8] = [
    Mode { name: "room-qpsk-x23", sf: 101, ultra: false, n_sym: 96, block: Block::Slow },
    Mode { name: "room-qpsk-x11", sf: 102, ultra: false, n_sym: 48, block: Block::Slow },
    Mode { name: "room-qpsk-x6", sf: 103, ultra: false, n_sym: 24, block: Block::Slow },
    Mode { name: "room-qpsk-x3", sf: 104, ultra: false, n_sym: 12, block: Block::Slow },
    Mode { name: "ultra-qpsk-x21", sf: 111, ultra: true, n_sym: 90, block: Block::Slow },
    Mode { name: "ultra-qpsk-x11", sf: 112, ultra: true, n_sym: 45, block: Block::Slow },
    Mode { name: "ultra-qpsk-x5", sf: 113, ultra: true, n_sym: 22, block: Block::Slow },
    Mode { name: "ultra-qpsk-x3", sf: 114, ultra: true, n_sym: 11, block: Block::Slow },
];

/// The two-way link's frames (EXPERIMENT exp/two-way, link.rs): a record of 24 bytes in the short code, every bit 6.7 times,
/// as long as fsk16's short block. For an echo, where those are lost (run 53); not modems anybody chooses.
/// Then its receipts (LINK.md 3): 8 bytes and known zeros in 5 or 4 symbols (4 lose 0.7-1 dB; a live test is to say which stay).
pub const FRAMES: [Mode; 6] = [
    Mode { name: "room-qpsk-x7", sf: 105, ultra: false, n_sym: 8, block: Block::Short },
    Mode { name: "ultra-qpsk-x7", sf: 115, ultra: true, n_sym: 8, block: Block::Short },
    Mode { name: "room-qpsk-x7", sf: 106, ultra: false, n_sym: 5, block: Block::Receipt },
    Mode { name: "room-qpsk-x7", sf: 107, ultra: false, n_sym: 4, block: Block::Receipt },
    Mode { name: "ultra-qpsk-x7", sf: 116, ultra: true, n_sym: 5, block: Block::Receipt },
    Mode { name: "ultra-qpsk-x7", sf: 117, ultra: true, n_sym: 4, block: Block::Receipt },
];

pub fn mode(sf: u32) -> Option<&'static Mode> {
    MODES.iter().chain(&FRAMES).find(|m| m.sf == sf)
}

pub fn is_slow(modem: &str) -> bool {
    MODES.iter().any(|m| m.name == modem)
}

/// The Doppler tone of the ultrasonic ones (signals::PILOT_AMPLITUDE is 0.12): in a walking hand it is what fails
/// first; 0.19 gave 1 dB there, 0.29 half of that, 0.42 lost it again (ultra-qpsk-x5, a room of 2-3 m).
pub const TONE: f64 = 0.19;

/// FFT, prefix and symbol at 48 kHz.
const FFT: usize = 7680;
const CP: usize = 960;
const SYMBOL: usize = FFT + CP;
/// These lie low (0.5-2.5 kHz), where one and the same movement turns the channel slower: told as a wide band would tell it.
const LOW: f64 = 1.5;

impl Mode {
    pub fn symbol(&self) -> usize {
        SYMBOL
    }

    pub fn block_samples(&self) -> usize {
        self.n_sym * self.symbol()
    }

    /// The symbol whose spectrum pairs must be in before the block is tried. A packet's: the last one. A frame's: the one
    /// before it (its pairs reach the last), for its partner waits for the reply: told 0.2 s after its end, not 0.9.
    fn last(&self) -> usize {
        self.n_sym - if self.block.is_record() { 2 } else { 1 }
    }
}

/// The modulator (its IFFT, PAPR reduction and symbol joints are ofdm.rs's).
fn modem() -> &'static OfdmModem {
    static M: OnceLock<OfdmModem> = OnceLock::new();
    M.get_or_init(|| modem_at(Some(4.0)))
}

fn modem_at(papr_db: Option<f64>) -> OfdmModem {
    let p = Profile { name: "slow", band_hz: (500.0, 2500.0), cp: CP, backoff: 480, early_backoff: None, wola: 48, freq_smooth: 1,
                      fft_size: FFT, pilot_spacing: PS, min_block_symbols: 0, default_depth: 1, time_smooth: 1,
                      timing_per_symbol: false, long_time_smooth: None, notch_hz: None, words_by_hz: false };
    OfdmModem::new(p, modulation("qpsk").expect("qpsk exists"), papr_db, &[])
}

fn sign(bit: u32) -> f64 {
    1.0 - 2.0 * (bit & 1) as f64
}

/// The pilots' signs by symbol (`sf` tells the rate) and by carrier.
fn by_symbol(sf: u32, s: usize) -> f64 {
    sign(fmix32(s as u32 + 64 * sf + 0x5A000))
}

fn by_carrier(j: usize) -> f64 {
    sign(fmix32(j as u32 + 0x510))
}

fn is_pilot(s: usize, j: usize) -> bool {
    (s + j) % PS == 0
}

/// The codeword bit the stream's bit i carries.
fn source(b: Block, i: usize) -> usize {
    if b.is_receipt() {
        // (all the bits that are open, for there is room for each three times and more)
        static P: OnceLock<Vec<usize>> = OnceLock::new();
        let p = P.get_or_init(|| { let open = crate::mfsk::receipt_open(); Block::Short.permutation().iter().copied().filter(|i| open.binary_search(i).is_ok()).collect() });
        return p[(i + 577 * (i / p.len())) % p.len()];
    }
    let n = b.coded_bits();
    b.permutation()[(i + 577 * (i / n)) % n]
}

/// Is the stream's bit i sent inverted (-1)?
fn turned(sf: u32, i: usize) -> f64 {
    sign(fmix32(i as u32 + 65536 * sf))
}

/// One block's audio at 48 kHz: its 127 (a frame: 24) message bytes in. None: the wrong length.
pub fn modulate_block(message: &[u8], sf: u32) -> Option<Vec<f64>> {
    modulate_by(message, sf, modem())
}

/// ... without the PAPR reduction, which is the transmitter's own affair: the test vectors (PROTOCOL 20).
pub fn modulate_block_plain(message: &[u8], sf: u32) -> Option<Vec<f64>> {
    modulate_by(message, sf, &modem_at(None))
}

fn modulate_by(message: &[u8], sf: u32, o: &OfdmModem) -> Option<Vec<f64>> {
    let m = mode(sf)?;
    let cw = m.block.code().encode(message)?;
    let bit = |i: usize| { let b = source(m.block, i); sign((cw[b / 8] >> (7 - b % 8)) as u32) * turned(sf, i) * FRAC_1_SQRT_2 };
    let nc = o.carriers.len();
    let mut i = 0;
    let grid: Vec<Complex64> = (0..m.n_sym * nc).map(|c| {
        let (s, j) = (c / nc, c % nc);
        if is_pilot(s, j) { return Complex64::new(by_symbol(sf, s) * by_carrier(j), 0.0); }
        i += 2;
        Complex64::new(bit(i - 2), bit(i - 1))
    }).collect();
    Some(o.modulate_grid(&grid, m.n_sym))
}

// ------------------------------------------------------------------ the receiver

/// The spectra are taken every STEP samples of the 4 kHz baseband (5 ms).
const STEP: usize = 20;
const RATE: f64 = 48000.0 / DECIM as f64;
/// Pairs of pilots (symbols, carriers apart) that must agree wherever the block starts; the first
/// one lies in one symbol: it says when the sound comes, not which symbol this is.
const PAIRS: [(usize, i32); 5] = [(0, 4), (1, -1), (1, 3), (2, -2), (2, 2)];
/// Symbols whose pairs are added in phase: ~1 s (a clock error or a hand turns them over a longer time).
const CHUNK: usize = 6;
/// A block is tried from this score on, in standard deviations of noise. Blocks that can be read score 16 and more
/// even in a room with a moving hand; a phone knocked or rubbed makes scores to 8, twice a second, and each try costs
/// ~0.1 s of a core (a third of a core in a live recording with the bar at 5).
const THRESHOLD: f64 = 10.0;
/// ... a receipt, which has half the pilots and is looked for only during a link (10 would cost it 2 dB).
const RECEIPT_THRESHOLD: f64 = 7.0;
/// Where a slow OFDM signal is strong, pilots of a wrong start or rate agree by chance now and then, but only
/// partly: they are taken when they agree at least this well, against the pairs inside one symbol, which agree
/// at any start. (A moving phone lowers it for the right ones, hence no more.)
const ALIKE: f64 = 0.6;
const STRONG: f64 = 10.0;
/// The most one carrier counts for in a spectrum, the mean one being 1 (`Detector::step`).
const LIMIT: f64 = 2.0;
/// ... and said to the apps from its first part on, at this one
const HINT_THRESHOLD: f64 = 9.0;
const REACH: Reach = Reach { near_symbols: 8, near_carriers: 8, far_symbols: 24, far_carriers: 2, group: 4, weak: true };

/// The sums over one spectrum's pilots: [the row (s % 4)][pair].
type Pairs = [[Complex64; PAIRS.len()]; PS];

#[derive(Clone, Debug)]
struct Candidate {
    sf: u32,
    /// the first symbol's step
    at: usize,
    shift: usize,
    score: f64,
}

/// Finds and decodes the blocks of one band, the audio (audible, or the ultra band's baseband) in pieces.
#[derive(Clone)]
pub struct Detector {
    ultra: bool,
    /// the modes looked for, by their sf; None: all of the band
    only: Option<Vec<u32>>,
    /// the first step since it last slept
    began: usize,
    /// the two-way link whose blocks are read too (mfsk::unsealed)
    pub link: Option<u16>,
    shifts: Vec<i32>,
    baseband: Baseband,
    fft: Arc<dyn Fft<f64>>,
    /// 4 kHz samples; z[0] is sample `z0`
    z: Vec<Complex64>,
    z0: usize,
    /// spectra (each carrier's level taken out) of the last two symbols and a step; spectra[0] is step `sp0`
    spectra: Vec<Vec<Complex64>>,
    sp0: usize,
    /// the carriers' mean power, slowly
    level: Vec<f64>,
    steps: usize,
    /// pairs[shift][step - pairs0]
    pairs: Vec<Vec<Pairs>>,
    pairs0: usize,
    /// scores of the last steps, per mode, for the local maximum
    waiting: Vec<Candidate>,
    /// 4 kHz sample where the last decoded block ends
    done_to: usize,
    hints: Vec<Hint>,
    /// (symbols scored, the start): hints not said yet
    hint_waiting: Vec<(usize, Candidate)>,
    hinted_to: usize,
}

/// n values of mean 1 averaged: how many standard deviations above noise (Wilson-Hilferty: near
/// enough to a normal distribution far into the tail).
fn deviations(mean: f64, n: f64) -> f64 {
    let v = 1.0 / (9.0 * n);
    (mean.cbrt() - (1.0 - v)) / v.sqrt()
}

impl Detector {
    pub fn new(ultra: bool) -> Detector {
        // (a tone that is not followed, and the clocks: up to +-1.5 carriers of 6.25 Hz)
        let shifts = if ultra { vec![-1, 0, 1] } else { vec![0] };
        let n4 = FFT / DECIM;
        Detector {
            link: None, only: None, began: 0,
            ultra, baseband: Baseband::new(), fft: FftPlanner::new().plan_fft_forward(n4), z: vec![], z0: 0, spectra: vec![], sp0: 0,
            level: vec![], steps: 0, pairs: vec![vec![]; shifts.len()], pairs0: 0, shifts, waiting: vec![], done_to: 0, hints: vec![], hint_waiting: vec![], hinted_to: 0,
        }
    }

    fn n4(&self) -> usize { FFT / DECIM }
    /// steps in a symbol
    fn sym(&self) -> usize { SYMBOL / DECIM / STEP }
    fn modes(&self) -> impl Iterator<Item = &'static Mode> + use<> { let (u, only) = (self.ultra, self.only.clone()); MODES.iter().chain(&FRAMES).filter(move |m| m.ultra == u && only.as_ref().map_or(!m.block.is_receipt(), |o| o.contains(&m.sf))) }

    /// Look for these modes only; None: for all of the band. With none left it sleeps, and begins anew when it wakes.
    pub fn only(&mut self, what: Option<Vec<u32>>) {
        let slept = self.sleeps();
        self.only = what;
        if !slept || self.sleeps() { return; }
        let at = self.z0 + self.z.len();
        let step = at.div_ceil(STEP);
        (self.z, self.z0, self.steps, self.sp0, self.pairs0, self.began) = (vec![], at, step, step, step, step);
        self.level.clear();
        self.spectra.clear();
        self.pairs.iter_mut().for_each(|p| p.clear());
        self.waiting.clear();
        self.hint_waiting.clear();
    }

    fn sleeps(&self) -> bool { self.modes().next().is_none() }

    /// The carriers' values of a window starting at 4 kHz sample `t` (absolute; whole, a part goes into the phase),
    /// turned back by `hz`, one more carrier at each side.
    fn spectrum(&self, t: f64, hz: f64) -> Vec<Complex64> {
        let n = self.n4();
        let a = t.floor() as i64 - self.z0 as i64;
        let part = t - t.floor();
        let mut b: Vec<Complex64> = (0..n as i64).map(|i| {
            let v = usize::try_from(a + i).ok().and_then(|k| self.z.get(k)).copied().unwrap_or(ZERO);
            if hz == 0.0 { v } else { v * Complex64::from_polar(1.0, -TAU * hz * ((t.floor() + i as f64) / RATE)) }
        }).collect();
        self.fft.process(&mut b);
        let half = (modem().carriers.len() / 2) as i64;
        let g = 1.0 / n as f64;
        (-half - 1..=half).map(|k| b[k.rem_euclid(n as i64) as usize] * Complex64::from_polar(g, TAU * k as f64 * part / n as f64)).collect()
    }

    pub fn feed(&mut self, x: &[f64]) -> Vec<Found> {
        let z = self.baseband.process(x);
        if self.sleeps() { self.z0 += self.z.len() + z.len(); self.z.clear(); return vec![]; }
        self.z.extend(z);
        let mut out = vec![];
        while self.z0 + self.z.len() >= self.steps * STEP + self.n4() {
            self.step(&mut out);
        }
        self.trim();
        out
    }

    /// The end of the audio: a block that ends with it is still tried.
    pub fn flush(&mut self) -> Vec<Found> {
        self.feed(&vec![0.0; 2 * SYMBOL])
    }

    pub fn take_hints(&mut self) -> Vec<Hint> {
        std::mem::take(&mut self.hints)
    }

    fn step(&mut self, out: &mut Vec<Found>) {
        let t = self.steps;
        let mut x = self.spectrum((t * STEP) as f64, 0.0);
        if self.level.is_empty() { self.level = vec![0.0; x.len()]; }
        // each carrier in units of its own level over ~3 s: a whistle or a hum counts as one carrier
        let w = 1.0 / ((t - self.began + 1) as f64).min(600.0);
        for (v, l) in x.iter_mut().zip(&mut self.level) {
            *l += (v.norm_sqr() - *l) * w;
            *v /= l.max(1e-30).sqrt();
        }
        // ... and each spectrum in units of its own: a click counts as one spectrum
        let p = (x.iter().map(|v| v.norm_sqr()).sum::<f64>() / x.len() as f64).max(1e-30).sqrt();
        // ... and no carrier for more than LIMIT of them: the tones of an M-FSK signal, a few carriers strong for a
        // symbol, agreed by chance hundreds of times in a recording, with scores to 40
        x.iter_mut().for_each(|v| { *v /= p; let a = v.norm(); if a > LIMIT { *v *= LIMIT / a; } });
        self.spectra.push(x);
        self.steps += 1;
        let sym = self.sym();
        // the pairs of step t - 1 symbol, but for those that reach two symbols on: these come a symbol later
        if t >= self.began + sym {
            for h in 0..self.shifts.len() {
                let mut p = [[ZERO; PAIRS.len()]; PS];
                self.add_pairs(t - sym, self.shifts[h], 0..=1, &mut p);
                self.pairs[h].push(p);
            }
        }
        if t >= self.began + 2 * sym {
            let a = t - 2 * sym;
            for h in 0..self.shifts.len() {
                let mut p = self.pairs[h][a - self.pairs0];
                self.add_pairs(a, self.shifts[h], 2..=2, &mut p);
                self.pairs[h][a - self.pairs0] = p;
            }
            self.score(t, out);
        }
        while self.sp0 + 2 * sym < self.steps { self.spectra.remove(0); self.sp0 += 1; }
    }

    /// Step a's sums of the pairs that lie `apart` symbols from each other.
    fn add_pairs(&self, a: usize, shift: i32, apart: std::ops::RangeInclusive<usize>, out: &mut Pairs) {
        let nc = modem().carriers.len() as i32;
        static B: OnceLock<Vec<f64>> = OnceLock::new();
        let b = B.get_or_init(|| (0..1024).map(by_carrier).collect());
        for (k, &(ds, dj)) in PAIRS.iter().enumerate().filter(|(_, p)| apart.contains(&p.0)) {
            let x = &self.spectra[a - self.sp0];
            let y = &self.spectra[a + ds * self.sym() - self.sp0];
            for j in (-dj).max(0)..nc - dj.max(0) {
                // (index + 1: one more carrier at the side; the shift moves both)
                let (u, v) = ((j + 1 + shift) as usize, (j + dj + 1 + shift) as usize);
                if u >= x.len() || v >= x.len() { continue; }
                out[((PS as i32 - j % PS as i32) % PS as i32) as usize][k] += x[u].conj() * y[v] * b[j as usize] * b[(j + dj) as usize];
            }
        }
    }

    /// The mean of a chunk's sum of pair `k` squared, in units of noise's, over `n_sym` symbols from step `at`; and the
    /// number of chunks. (`m`: the symbols' signs; the pairs inside one symbol have none.)
    fn agreement(&self, m: &Mode, at: usize, h: usize, n_sym: usize, k: usize) -> (f64, f64) {
        let per = (modem().carriers.len() / PS) as f64;
        let (size, sym, ds) = (CHUNK, self.sym(), PAIRS[k].0);
        let (mut sum, mut chunks) = (0.0, 0.0);
        for a in (0..n_sym - ds).step_by(size) {
            let b = (a + size).min(n_sym - ds);
            let part: Complex64 = (a..b).map(|s| self.pairs[h][at + s * sym - self.pairs0][s % PS][k]
                                                 * if ds == 0 { 1.0 } else { by_symbol(m.sf, s) * by_symbol(m.sf, s + ds) }).sum();
            sum += part.norm_sqr() / ((b - a) as f64 * per);
            chunks += 1.0;
        }
        (sum / chunks, chunks)
    }

    /// Is this a chance agreement beside a strong block (ALIKE)?
    fn by_chance(&self, m: &Mode, at: usize, h: usize, n_sym: usize) -> bool {
        let half = self.sym() / 2;
        let (mut same, mut chunks) = (0.0f64, 1.0);
        for o in (at.saturating_sub(half).max(self.pairs0)..=at + half).step_by(4) {
            for h in 0..self.shifts.len() {
                let (v, n) = self.agreement(m, o, h, n_sym.min(m.last() + 1), 0);
                (same, chunks) = (same.max(v), n);
            }
        }
        let own = (1..PAIRS.len()).map(|k| self.agreement(m, at, h, n_sym, k).0).sum::<f64>() / (PAIRS.len() - 1) as f64;
        deviations(same, chunks) > STRONG && own - 1.0 < ALIKE * ALIKE * (same - 1.0)
    }

    /// How well the pilots of `m`'s first `n_sym` symbols fit a block starting at step `at`.
    fn fit(&self, m: &Mode, at: usize, h: usize, n_sym: usize) -> f64 {
        let per = (modem().carriers.len() / PS) as f64;
        let (size, sym) = (CHUNK, self.sym());
        let (mut whole, mut parts, mut n_parts) = (0.0, 0.0, 0.0);
        for (k, &(ds, _)) in PAIRS.iter().enumerate().skip(1) {
            let last = n_sym - ds;
            let (mut all, mut part, mut n) = (ZERO, ZERO, 0);
            for s in 0..last {
                let g = self.pairs[h][at + s * sym - self.pairs0][s % PS][k] * by_symbol(m.sf, s) * by_symbol(m.sf, s + ds);
                all += g;
                part += g;
                n += 1;
                if n == size || s + 1 == last {
                    parts += part.norm_sqr() / (n as f64 * per);
                    n_parts += 1.0;
                    (part, n) = (ZERO, 0);
                }
            }
            whole += all.norm_sqr() / (last as f64 * per);
        }
        let k = (PAIRS.len() - 1) as f64;
        deviations(whole / k, k).max(deviations(parts / n_parts, n_parts))
    }

    /// The blocks whose last pairs step `t`'s spectrum completed; the best start of each neighbourhood is decoded.
    fn score(&mut self, t: usize, out: &mut Vec<Found>) {
        let sym = self.sym();
        // (the last symbols need only the pairs one symbol apart, and these are in; those two apart lie before them)
        let a = t - sym;
        let (mut new, mut hints) = (vec![], vec![]);
        for m in self.modes() {
            let span = m.last() * sym;
            for h in 0..self.shifts.len() {
                if a >= self.pairs0 + span && (a - span) * STEP >= self.done_to {
                    let score = self.fit(m, a - span, h, m.n_sym);
                    if score > if m.block.is_receipt() { RECEIPT_THRESHOLD } else { THRESHOLD } { new.push(Candidate { sf: m.sf, at: a - span, shift: h, score }); }
                }
            }
            // its start said early: from the same first 2.7 s of the two long blocks, and from half of the longest
            for first in [15, m.n_sym / 2] {
                let span = (first - 1) * sym;
                if m.block_samples() > 7 * 48_000 && a >= self.pairs0 + span && (a - span) * STEP >= self.done_to.max(self.hinted_to) {
                    for h in 0..self.shifts.len() {
                        let score = self.fit(m, a - span, h, first);
                        if score > HINT_THRESHOLD { hints.push((first, Candidate { sf: m.sf, at: a - span, shift: h, score })); }
                    }
                }
            }
        }
        self.hint_waiting.extend(hints);
        self.hint(a);
        self.waiting.extend(new);
        // half a symbol later no better start of the same block can come. (Only what is ready competes: a weak one
        // must not wait behind a run of better ones until its spectra are gone.)
        let ready = |c: &Candidate| { let m = mode(c.sf).expect("a mode's sf"); c.at + m.last() * sym + sym / 2 <= a };
        while let Some(i) = (0..self.waiting.len()).filter(|&i| ready(&self.waiting[i]))
            .max_by(|&x, &y| self.waiting[x].score.total_cmp(&self.waiting[y].score)) {
            let c = self.waiting[i].clone();
            let m = mode(c.sf).expect("a mode's sf");
            // the same block's other starts and shifts go with it, decoded or not; a better one still to come goes first
            let same = |o: &Candidate| o.sf == c.sf && o.at.abs_diff(c.at) <= sym / 2;
            let better = self.waiting.iter().any(|o| same(o) && o.score > c.score);
            self.waiting.retain(|o| !same(o) || o.score > c.score);
            if better { continue; }
            if self.by_chance(m, c.at, c.shift, m.n_sym) { continue; }
            if let Some(f) = self.decode(m, &c) {
                self.done_to = (c.at + m.n_sym * sym - sym / 2) * STEP;
                let end = self.done_to;
                self.waiting.retain(|o| o.at * STEP >= end);
                out.push(f);
            }
        }
    }

    /// The hint of the best start, half a symbol after it (as `score`).
    fn hint(&mut self, a: usize) {
        let sym = self.sym();
        let ready = |h: &(usize, Candidate)| h.1.at + (h.0 - 1) * sym + sym / 2 <= a;
        while let Some(i) = (0..self.hint_waiting.len()).filter(|&i| ready(&self.hint_waiting[i]))
            .max_by(|&x, &y| self.hint_waiting[x].1.score.total_cmp(&self.hint_waiting[y].1.score)) {
            let (first, c) = self.hint_waiting[i].clone();
            let m = mode(c.sf).expect("a mode's sf");
            let same = |o: &Candidate| o.sf == c.sf && o.at.abs_diff(c.at) <= sym / 2;
            if self.hint_waiting.iter().any(|o| same(&o.1) && o.1.score > c.score) || self.by_chance(m, c.at, c.shift, first) {
                self.hint_waiting.retain(|o| !same(&o.1) || o.1.score > c.score);
                continue;
            }
            self.hint_waiting.clear();
            self.hinted_to = c.at * STEP + m.block_samples() / DECIM - sym * STEP / 2;
            self.hints.push(Hint { sf: c.sf, block: Block::Slow, start: (c.at * STEP * DECIM) as i64, offset_hz: 0.0, score: c.score });
        }
    }

    fn decode(&self, m: &Mode, c: &Candidate) -> Option<Found> {
        let sym = self.sym();
        let (n4, cp4, sym4) = (self.n4() as f64, (CP / DECIM) as f64, (sym * STEP) as f64);
        // every pair's phase: -2 pi dj d / N of the arrival d (samples after the window's start), 2 pi ds T f of the offset
        let sum = |k: usize| -> Complex64 {
            let ds = PAIRS[k].0;
            (0..(m.n_sym - ds).min(m.last() + 1)).map(|s| self.pairs[c.shift][c.at + s * sym - self.pairs0][s % PS][k]
                                      * if ds == 0 { 1.0 } else { by_symbol(m.sf, s) * by_symbol(m.sf, s + ds) }).sum()
        };
        // (known up to n4 / 4; the pilots agree best from the prefix's start to its end: d = 0 .. cp4, so -cp4 / 2 .. 3 cp4 / 2 at least)
        let period = n4 / PAIRS[0].1 as f64;
        let d = (-sum(0).arg() / TAU * period - cp4 / 2.0).rem_euclid(period) + cp4 / 2.0;
        let d = if d > cp4 / 2.0 + period / 2.0 { d - period } else { d };
        let turn = d / n4; // turns a carrier
        let one: Complex64 = [1, 2].iter().map(|&k| sum(k) * Complex64::from_polar(1.0, TAU * PAIRS[k].1 as f64 * turn)).sum();
        let hz = one.arg() / TAU / (sym4 / RATE) + self.shifts[c.shift] as f64 * RATE / n4;
        // the window ends 8 ms before the mean arrival's symbol does: early paths and a late tail both fit in the prefix
        let first = (c.at * STEP) as f64 + d;
        let from = first - 0.4 * cp4;
        let bins = &modem().carriers;
        let nc = bins.len();
        let (mut y, mut x, mut seen) = (Vec::with_capacity(m.n_sym * nc), vec![ZERO; m.n_sym * nc], vec![false; m.n_sym * nc]);
        for s in 0..m.n_sym {
            y.extend_from_slice(&self.spectrum(from + s as f64 * sym4, hz)[1..=nc]);
            for j in (0..nc).filter(|&j| is_pilot(s, j)) {
                x[s * nc + j] = y[s * nc + j] * by_symbol(m.sf, s) * by_carrier(j);
                seen[s * nc + j] = true;
            }
        }
        let e = estimate_with(&x, &seen, m.n_sym, bins, FFT, &REACH);
        let mut llr = vec![0.0; m.block.word_bits()];
        let mut i = 0;
        for c in (0..y.len()).filter(|&c| !seen[c]) {
            let v = e.h[c].conj() * y[c] * (4.0 * FRAC_1_SQRT_2 / e.error[c]);
            llr[source(m.block, i)] += v.re * turned(m.sf, i);
            llr[source(m.block, i + 1)] += v.im * turned(m.sf, i + 1);
            i += 2;
        }
        if m.block.is_receipt() { crate::mfsk::know_zeros(&mut llr); }
        // for the apps' points: each bit pair with its copies added up, the mean point where QPSK's is
        let mean = llr.iter().map(|v| v.abs()).sum::<f64>() / llr.len() as f64;
        let points = llr.iter().map(|v| (v / mean.max(1e-9) * 1000.0) as i16).collect();
        llr.iter_mut().for_each(|v| *v = v.clamp(-50.0, 50.0));
        let (message, iterations) = m.block.code().decode(&llr);
        // the CRC is part of the message
        let message = message.filter(|v| if m.block.is_receipt() { crate::mfsk::receipt_of(v).is_some() } else if m.block == Block::Short { crate::mfsk::parse_record(v).is_some() } else { crate::mfsk::unsealed(v.clone(), self.link).is_some() })?;
        // the SNR in 3 kHz, by the pilots: every cell's power over what the estimate leaves
        let ratio = e.h.iter().zip(&e.error).map(|(h, n)| h.norm_sqr() / n.max(1e-30)).sum::<f64>() / e.h.len() as f64;
        let snr_db = Some(10.0 * (ratio * nc as f64 * 48000.0 / FFT as f64 / 3000.0).log10());
        let start = ((first - cp4) * DECIM as f64).round() as i64;
        Some(Found { sf: m.sf, block: m.block, start, offset_hz: hz, score: c.score, message, iterations, map: None, points, snr_db, turns: e.turns.map(|t| LOW * t * 48000.0 / SYMBOL as f64) })
    }

    /// What no block needs any more: the longest one, and two symbols.
    fn trim(&mut self) {
        let long = self.modes().map(|m| m.n_sym).max().unwrap() + 4;
        let keep = self.steps.saturating_sub(long * self.sym());
        if keep > self.pairs0 + 400 {
            let k = (keep - self.pairs0).min(self.pairs[0].len());
            self.pairs.iter_mut().for_each(|p| { p.drain(..k); });
            self.pairs0 += k;
            let from = self.pairs0;
            self.waiting.retain(|c| c.at >= from);
            self.hint_waiting.retain(|c| c.1.at >= from);
            let k = (keep * STEP).saturating_sub(self.z0).min(self.z.len());
            self.z.drain(..k);
            self.z0 += k;
        }
    }
}

/// The band's middle (the baseband's 0 Hz) must be the middle carrier.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;
    use crate::mfsk::FC;

    fn message(seed: u64) -> Vec<u8> {
        let mut r = Rng::new(seed);
        let h = crate::mfsk::BlockHeader { block_no: 0, last: true, round: 0, part: [0, 0] };
        let data: Vec<u8> = (0..crate::mfsk::SYMBOL_BYTES).map(|_| r.next_u64() as u8).collect();
        crate::mfsk::build_message(&h, 0, 7, 0, 100, 0, &data).unwrap()
    }

    fn noisy(x: &[f64], db: f64, seed: u64) -> Vec<f64> {
        let p = x.iter().map(|v| v * v).sum::<f64>() / x.iter().filter(|v| **v != 0.0).count() as f64;
        let s = crate::channel::noise_sigma(p, db);
        let mut r = Rng::new(seed);
        x.iter().map(|v| v + s * r.normal()).collect()
    }

    #[test]
    fn the_shapes_agree() {
        for m in &MODES {
            let o = modem();
            assert_eq!(o.carriers[o.carriers.len() / 2] as f64 * 48000.0 / FFT as f64, FC, "{}", m.name);
            assert_eq!(m.symbol() / DECIM % STEP, 0);
            let copies = (m.n_sym * o.carriers.len() * 3 / 4 * 2) as f64 / m.block.coded_bits() as f64;
            assert!(m.name.ends_with(&format!("-qpsk-x{}", copies.round())), "{}: {copies}", m.name);
            println!("{}: {:.2} s, {:.1} copies, {:.0} bit/s", m.name, m.block_samples() as f64 / 48000.0, copies, 864.0 * 48000.0 / m.block_samples() as f64);
            assert!(copies > 2.0);
            // (the names begin as the room FSK's and the air header's modems do: they are neither)
            assert_eq!((crate::mfsk::block_of(m.name), crate::mfsk::name_of(m.sf, m.ultra)), (Block::Slow, m.name));
            assert!(crate::receiver::header_kind(m.name) == crate::receiver::header_kind("fsk64") && crate::ofdm::OfdmModem::by_name(m.name).is_none());
        }
    }

    /// Every modem in the clear and near its limit, begun anywhere, in pieces.
    #[test]
    fn blocks_are_found_and_decoded() {
        for (m, db) in MODES.iter().zip([-11.5, -8.5, -5.0, -1.5, -11.5, -8.5, -5.0, -1.5]) {
            let msg = message(m.sf as u64);
            let block = modulate_block(&msg, m.sf).unwrap();
            assert_eq!(block.len(), m.block_samples());
            for snr in [30.0, db] {
                let lead = 20_011;
                let mut x = vec![0.0; lead];
                x.extend(&block);
                x.extend(&block);
                x.extend(vec![0.0; 9_000]);
                let mut d = Detector::new(m.ultra);
                let t = std::time::Instant::now();
                let mut got: Vec<Found> = noisy(&x, snr, 3).chunks(4_800).flat_map(|c| d.feed(c)).collect();
                got.extend(d.flush());
                println!("{} at {snr} dB: {} found, scores {:?}, offsets {:?} Hz, {:.2} s for {:.0} s, hints {:?}", m.name, got.len(),
                         got.iter().map(|f| f.score.round()).collect::<Vec<_>>(), got.iter().map(|f| (f.offset_hz * 100.0).round() / 100.0).collect::<Vec<_>>(),
                         t.elapsed().as_secs_f64(), x.len() as f64 / 48000.0, d.take_hints().iter().map(|h| (h.sf, h.start)).collect::<Vec<_>>());
                assert_eq!(got.len(), 2, "{} at {snr} dB", m.name);
                for (k, f) in got.iter().enumerate() {
                    assert_eq!((f.sf, &f.message), (m.sf, &msg));
                    assert!((f.start - (lead + k * block.len()) as i64).abs() < 200, "{}: start {} for {}", m.name, f.start, lead + k * block.len());
                }
            }
        }
    }

    /// The link's frames, likewise: told soon after their end, with the SNR the noise made.
    #[test]
    fn frames_are_found_and_decoded() {
        for m in &FRAMES {
            let short = m.block.is_receipt();
            let rec = if short { crate::mfsk::receipt_message([0x12, 0x34, 0x56, 0x78, 5, 0]) } else { crate::link::Frame::Ask { session: 0x1234, id: 0x5678, silent: 9 }.to_bytes() };
            let block = modulate_block(&rec, m.sf).unwrap();
            assert_eq!(block.len(), m.block_samples());
            let copies = (m.n_sym * modem().carriers.len() * 3 / 4 * 2) as f64 / m.block.coded_bits() as f64;
            // (a receipt bears the name of its frame)
            assert!(short || m.name.ends_with(&format!("-qpsk-x{}", copies.round())), "{}: {copies}", m.name);
            for snr in [60.0, 20.0, 10.0, 0.0, -4.5] {
                let lead = 20_011;
                let mut x = vec![0.0; lead];
                for _ in 0..2 { x.extend(&block); }
                x.extend(vec![0.0; 30_000]);
                let mut d = Detector::new(m.ultra);
                if short { d.only(Some(vec![m.sf])); }
                let mut got = vec![];
                for (k, c) in noisy(&x, snr, 3).chunks(480).enumerate() { got.extend(d.feed(c).into_iter().map(|f| ((k + 1) * 480, f))); }
                println!("{} at {snr} dB: {:?}", m.name, got.iter().map(|(_, f)| (f.score.round(), f.snr_db)).collect::<Vec<_>>());
                assert_eq!(got.len(), 2, "{} at {snr} dB", m.name);
                for (k, (at, f)) in got.iter().enumerate() {
                    assert_eq!((f.sf, f.block, &f.message[..]), (m.sf, m.block, &rec[..]));
                    assert!((f.start - (lead + k * block.len()) as i64).abs() < 200);
                    // its partner waits for the reply
                    let late = *at as f64 / 48000.0 - (lead + (k + 1) * block.len()) as f64 / 48000.0;
                    assert!(late < 0.25, "{} told {late:.2} s after its end", m.name);
                    // (on the scale of fsk16's frames, whose mean at this peak is 3 / 5.3 dB higher)
                    let told = crate::link::Way::Qpsk.on_frames_scale(f.snr_db.unwrap(), m.ultra);
                    let own = snr + if m.ultra { 5.3 } else { 3.0 };
                    assert!(if snr < 15.0 { (told - own).abs() < 1.7 } else { told > 18.0 }, "{} at {snr}: {told:.1}, not {own:.1}", m.name);
                }
            }
        }
    }

    /// What the detector costs: seconds of work for a minute of noise and of speech-like bursts.
    #[test]
    #[ignore = "a measurement"]
    fn cost() {
        for ultra in [false, true] {
            for (name, snr) in [("noise", None), ("a block of the longest mode at -20 dB", Some(-20.0)), ("... at -10 dB", Some(-10.0)), ("... at 20 dB", Some(20.0))] {
                let mut x = vec![0.0; 48_000];
                let m = MODES.iter().find(|m| m.ultra == ultra).unwrap();
                for k in 0..3 { x.extend(modulate_block(&message(k), m.sf).unwrap()); }
                let y = noisy(&x, snr.unwrap_or(-60.0), 5);
                let mut d = Detector::new(ultra);
                let t = std::time::Instant::now();
                let n: usize = y.chunks(9_600).map(|c| d.feed(c).len()).sum();
                println!("ultra {ultra}, {name}: {:.2} s for {:.0} s, {n} found", t.elapsed().as_secs_f64(), y.len() as f64 / 48000.0);
            }
        }
    }

    /// Sound with a rhythm of its own (tone bursts, clicks, the modems' own blocks cut off): weak and strong
    /// candidates in any order. Nothing may stop the receiver (live recordings did, 2026-12-24).
    #[test]
    fn broken_sound_is_survived() {
        for ultra in [false, true] {
            let mut r = Rng::new(21);
            let mut x: Vec<f64> = vec![];
            for k in 0..60 {
                let m = MODES.iter().filter(|m| m.ultra == ultra).nth(k % 4).unwrap();
                let b = modulate_block(&message(k as u64), m.sf).unwrap();
                let from = (r.uniform() * b.len() as f64 / 2.0) as usize;
                let n = (r.uniform() * 48_000.0) as usize;
                let g = r.uniform();
                x.extend(b[from..(from + n).min(b.len())].iter().map(|v| g * v));
                x.extend((0..(r.uniform() * 9_000.0) as usize).map(|_| 0.05 * r.normal()));
            }
            let mut d = Detector::new(ultra);
            for c in x.chunks(4_800) { d.feed(c); }
            d.flush();
        }
    }

    #[test]
    fn noise_is_no_block() {
        for ultra in [false, true] {
            let mut r = Rng::new(11);
            let x: Vec<f64> = (0..60 * 48_000).map(|_| 0.1 * r.normal()).collect();
            let mut d = Detector::new(ultra);
            assert!(d.feed(&x).is_empty());
            assert!(d.take_hints().is_empty());
        }
    }
}
