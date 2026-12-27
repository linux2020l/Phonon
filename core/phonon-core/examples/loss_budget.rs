//! DESIGN E37: where the OFDM modems lose against the BICM bound (an implementation-loss
//! budget). Diagnostics only: the library is not changed, nothing on air changes.
//!
//! E36 found the measured thresholds (B15) 4-8 dB above the uniform BICM bound for the dense
//! modems (air up to 11). This splits that gap, one source at a time, on an AWGN channel:
//!
//! - part B, the code and the demapper alone: ideal constellation points + Gaussian noise
//!   -> the core's max-log demapper (demap.rs) -> the core's LDPC decoder through
//!   rx::fec_decode_block (the receiver's own path, with its byte interleaving across the
//!   block's codewords). Its threshold against the BICM bound (computed here too, exact
//!   LLRs, Monte Carlo) = the loss of the finite LDPC + min-sum + max-log + the layout.
//! - part A, the whole OFDM block: modulate_block (pilots, PAPR reduction, clipping)
//!   -> core channel (noise, clock error) -> demodulate_block (channel estimate, timing,
//!   common phase) -> the same FEC. Per configuration: the coded threshold (FER), and the
//!   MER of the equalised points against the points actually SENT (not hard decisions, so
//!   it is right near the threshold too). Configurations, one source at a time:
//!     real   - the modem as it is, 30 ppm clock (the exact ratio given to the receiver)
//!     ppm0   - no clock error
//!     genie  - no clock error, and the per-carrier channel taken from a noiseless run
//!              (channel_prior with a huge weight: the estimate's noise gone; the common
//!              phase per symbol is still estimated)
//!     nopapr - no clock error, no PAPR reduction (the plain level, OUTPUT_RMS; the final
//!              clamp at full scale stays: it is in modulate_grid)
//!   and the noiseless MER of each (the floor that clipping and the receiver leave).
//!
//! SNR: per data cell, Es/N0 over the FFT body (the cyclic prefix's energy counted as a
//! loss, not as signal); the 3 kHz "average" SNR the sweeps quote is Es/N0 minus
//! 10 log10(3000 n / (48000 nc)) (n FFT size, nc carriers; B15 used the whole symbol).
//!
//! Run from core/ (~5 min for part B, part A depends on the modems; all cores):
//!
//!   cargo run --release -p phonon-core --example loss_budget -- b
//!   cargo run --release -p phonon-core --example loss_budget -- a narrow-16qam air-1024qam ...
//!   cargo run --release -p phonon-core --example loss_budget -- check
//!   cargo run --release -p phonon-core --example loss_budget -- chase narrow-qpsk ... [--genie]
//!
//! `chase` (DECISIONS D5, 2026-12-11): identical repeats of a block, combined (Chase) or
//! not, against new repair symbols at the same airtime; see fn chase.
//!
//! Results: out/e37/part_b.csv, out/e37/part_a.csv (appended per modem), and a table on
//! stdout. Seeds are fixed: the same run gives the same numbers.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use phonon_core::channel::{active_power, Channel, ChannelParams, Rng};
use phonon_core::demap::{soft_demap, Pam};
use phonon_core::ldpc;
use phonon_core::ofdm::{modulation, profile, Modulation, OfdmModem, OUTPUT_RMS};
use phonon_core::ofdm_rx::{set_block_dump, BlockDump};
use phonon_core::rx::{fec_decode_block, BlockParams};
use phonon_core::tx::TxParams;
use rustfft::num_complex::Complex64;

const MODULATIONS: [&str; 7] = ["bpsk", "qpsk", "16qam", "64qam", "256qam", "1024qam", "4096qam"];
/// The coded threshold: the SNR where this share of codewords fails (the fountain's 10 %
/// repair covers a few per cent lost; between 1 % and 10 % the curves are ~0.2 dB apart).
const FER_TARGET: f64 = 0.05;
/// Silence around a block (the channel's resampler and the clock's drift need some).
const PAD: usize = 2000;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn db(x: f64) -> f64 { 10.0 * x.log10() }
fn lin(d: f64) -> f64 { 10f64.powf(d / 10.0) }

fn threads() -> usize { std::thread::available_parallelism().map_or(4, |n| n.get()) }

/// Run `f(i)` for i in 0..n on all cores; results in order.
fn par_map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<T>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads().min(n.max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n { break; }
                let r = f(i);
                out.lock().unwrap()[i] = Some(r);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|r| r.unwrap()).collect()
}

// ---------- the constellation (the same Gray mapping as ofdm.rs: PROTOCOL 6.3) ----------

/// One axis's PAM: levels (in the unscaled units the demapper takes) and Gray bits; BPSK is
/// the axis (+1, -1) with bit 0 -> +1, as demap_points has it.
struct Axis { levels: Vec<f64>, gray: Vec<u8>, nbits: usize, scale: f64, axes: usize }

fn axis_of(m: &Modulation) -> Axis {
    match &m.pam {
        None => Axis { levels: vec![1.0, -1.0], gray: vec![0, 1], nbits: 1, scale: 1.0, axes: 1 },
        Some((l, g)) => Axis { levels: l.clone(), gray: g.clone(), nbits: m.bpc / 2, scale: m.scale, axes: 2 },
    }
}

impl Axis {
    fn pam(&self) -> Pam<'_> { Pam { levels: &self.levels, gray: &self.gray, nbits: self.nbits } }
    /// The level (unscaled) whose Gray bits are `b`.
    fn level(&self, b: &[u8]) -> f64 {
        let li = (0..self.levels.len())
            .find(|&li| &self.gray[li * self.nbits..(li + 1) * self.nbits] == b)
            .expect("the Gray table covers every value");
        self.levels[li]
    }
    /// `bpc` bits -> one point (scaled to unit energy, as on air).
    fn point(&self, bits: &[u8]) -> Complex64 {
        if self.axes == 1 {
            return Complex64::new(self.level(bits), 0.0);
        }
        Complex64::new(self.level(&bits[..self.nbits]) * self.scale, self.level(&bits[self.nbits..]) * self.scale)
    }
    /// Max-log LLRs of points z (scaled units), as ofdm_rx's demap_points: per point the
    /// I bits then the Q bits.
    fn llr(&self, z: &[Complex64], w: &[f64]) -> Vec<f64> {
        let re: Vec<f64> = z.iter().map(|c| c.re / self.scale).collect();
        let mut out = vec![0.0; z.len() * self.nbits * self.axes];
        if self.axes == 1 {
            soft_demap(&[&re], w, &self.pam(), &mut out);
        } else {
            let im: Vec<f64> = z.iter().map(|c| c.im / self.scale).collect();
            soft_demap(&[&re, &im], w, &self.pam(), &mut out);
        }
        out
    }
}

/// Bits of bytes, MSB first.
fn bits_of(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().flat_map(|&b| (0..8).rev().map(move |i| (b >> i) & 1)).collect()
}

// ---------- the BICM bound (exact LLRs, Monte Carlo) ----------

/// BICM rate (bits per cell) of a modulation at Es/N0 `snr_db`: per axis, sum over bits
/// of 1 - E log2(1 + exp(-s L)), s = +1 for a sent 0; exact LLRs (log-sum-exp).
fn bicm_rate(m: &Modulation, snr_db: f64, samples: usize, seed: u64) -> f64 {
    let a = axis_of(m);
    // noise per axis in unscaled level units: Es = 1 -> N0 = 1/snr; per real axis N0/2;
    // BPSK: all energy on one axis, levels +-1 (energy 1)
    let n0 = 1.0 / lin(snr_db);
    let sigma = if a.axes == 1 { (n0 / 2.0).sqrt() } else { (n0 / 2.0).sqrt() / a.scale };
    let mut rng = Rng::new(seed);
    let nl = a.levels.len();
    let mut total = 0.0;
    for _ in 0..samples {
        let li = (rng.next_u64() % nl as u64) as usize;
        let x = a.levels[li] + sigma * rng.normal();
        let lp: Vec<f64> = a.levels.iter().map(|&l| -(x - l) * (x - l) / (2.0 * sigma * sigma)).collect();
        for j in 0..a.nbits {
            let (mut m0, mut m1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (k, &v) in lp.iter().enumerate() {
                if a.gray[k * a.nbits + j] == 0 { m0 = m0.max(v) } else { m1 = m1.max(v) }
            }
            let (mut s0, mut s1) = (0.0, 0.0);
            for (k, &v) in lp.iter().enumerate() {
                if a.gray[k * a.nbits + j] == 0 { s0 += (v - m0).exp() } else { s1 += (v - m1).exp() }
            }
            let llr = (m0 + s0.ln()) - (m1 + s1.ln());
            let s = if a.gray[li * a.nbits + j] == 0 { 1.0 } else { -1.0 };
            let t = -s * llr;
            // log2(1 + e^t), stable
            let l2 = if t > 30.0 { t / std::f64::consts::LN_2 } else { (1.0 + t.exp()).ln() / std::f64::consts::LN_2 };
            total += 1.0 - l2;
        }
    }
    total / samples as f64 * a.axes as f64
}

/// The Es/N0 where the BICM rate reaches `rate * bpc` (bisection, the same samples each time).
fn bicm_bound(m: &Modulation, rate: f64) -> f64 {
    let target = rate * m.bpc as f64;
    let (mut lo, mut hi) = (-10.0, 45.0);
    for _ in 0..30 {
        let mid = 0.5 * (lo + hi);
        if bicm_rate(m, mid, 100_000, 7) < target { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

// ---------- blocks: codewords, the receiver's layout ----------

/// The transmitted (5G NR) code with `k` message bits.
fn fec_of_k(k: usize) -> &'static str {
    ldpc::NAMES[..3].iter().copied().find(|&f| ldpc::k_of(f) == Some(k)).expect("one of our K")
}

/// A block of `depth` random codewords, laid out as the transmitter does (codeword c's byte
/// i at block byte i * depth + c): (the block's bytes, each codeword's message).
fn random_block(k: usize, depth: usize, rng: &mut Rng) -> (Vec<u8>, Vec<Vec<u8>>) {
    let code = ldpc::code_of(fec_of_k(k)).unwrap();
    let msgs: Vec<Vec<u8>> = (0..depth)
        .map(|_| (0..k / 8).map(|_| (rng.next_u64() & 0xFF) as u8).collect()).collect();
    let cws: Vec<Vec<u8>> = msgs.iter().map(|m| code.encode(m).unwrap()).collect();
    let mut block = vec![0u8; depth * ldpc::CODEWORD_BYTES];
    for (c, cw) in cws.iter().enumerate() {
        for (i, &b) in cw.iter().enumerate() {
            block[i * depth + c] = b;
        }
    }
    (block, msgs)
}

/// Codewords of a block that decoded to the message sent.
fn count_ok(llr: &[f64], msgs: &[Vec<u8>], k: usize, depth: usize) -> usize {
    let p = BlockParams { fec: fec_of_k(k), depth, rv: 0, contents: phonon_core::packet::Contents::NONE, row: 0 };
    let n = depth * ldpc::CODEWORD_BYTES;
    // (data and quality are used by RS only)
    let r = fec_decode_block(&llr[..n * 8], &p, 1);
    r.iter().zip(msgs).filter(|((m, _), sent)| m.as_deref() == Some(sent.as_slice())).count()
}

/// The SNR where FER crosses FER_TARGET, interpolated in log FER; None if not bracketed.
fn crossing(points: &[(f64, f64)]) -> Option<f64> {
    for w in points.windows(2) {
        let ((s0, f0), (s1, f1)) = (w[0], w[1]);
        if f0 >= FER_TARGET && f1 < FER_TARGET {
            let (l0, l1, lt) = (f0.max(1e-4).ln(), f1.max(1e-4).ln(), FER_TARGET.ln());
            return Some(s0 + (s1 - s0) * (l0 - lt) / (l0 - l1));
        }
    }
    None
}

// ---------- part B: the code and the demapper on ideal points ----------

/// FER of `n_blocks` blocks of ideal points of modulation `m` with code `k` at Es/N0 `snr`.
fn part_b_fer(m: &Modulation, k: usize, depth: usize, snr_db: f64, n_blocks: usize, seed: u64) -> f64 {
    part_b_var(m, k, depth, snr_db, n_blocks, seed, false, false)
}

/// Exact per-bit LLRs (log-sum-exp over the axis's levels, the true noise) instead of
/// max-log: what a receiver-only demapper change could win.
fn exact_llr(a: &Axis, z: &[Complex64], sigma: f64) -> Vec<f64> {
    let s = if a.axes == 1 { sigma } else { sigma / a.scale };   // noise in level units
    let mut out = Vec::with_capacity(z.len() * a.nbits * a.axes);
    for c in z {
        let xs = if a.axes == 1 { vec![c.re] } else { vec![c.re / a.scale, c.im / a.scale] };
        for x in xs {
            let lp: Vec<f64> = a.levels.iter().map(|&l| -(x - l) * (x - l) / (2.0 * s * s)).collect();
            for j in 0..a.nbits {
                let lse = |bit: u8| {
                    let v: Vec<f64> = lp.iter().enumerate().filter(|(k, _)| a.gray[k * a.nbits + j] == bit).map(|(_, &v)| v).collect();
                    let m = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                    m + v.iter().map(|x| (x - m).exp()).sum::<f64>().ln()
                };
                out.push(lse(0) - lse(1));
            }
        }
    }
    out
}

/// Part B with the two variants: `exact` LLRs (receiver only), `shuffle` = an ideal bit
/// interleaver over the whole block (a transmitter change: today a byte's 8 bits of one
/// codeword stay together in 1-2 cells, PROTOCOL's byte interleaving).
#[allow(clippy::too_many_arguments)]
fn part_b_var(m: &Modulation, k: usize, depth: usize, snr_db: f64, n_blocks: usize, seed: u64,
              exact: bool, shuffle: bool) -> f64 {
    let a = axis_of(m);
    let sigma = (1.0 / lin(snr_db) / 2.0).sqrt();   // per real axis, unit-energy points
    let mut rng = Rng::new(seed);
    let (mut ok, mut all) = (0, 0);
    for _ in 0..n_blocks {
        let (block, msgs) = random_block(k, depth, &mut rng);
        let plain = bits_of(&block);
        let nb = plain.len();
        // a fixed random permutation of the block's bits (Fisher-Yates, seeded)
        let perm: Vec<usize> = if shuffle {
            let mut p: Vec<usize> = (0..nb).collect();
            let mut r = Rng::new(0xB17);
            for i in (1..nb).rev() { p.swap(i, (r.next_u64() % (i as u64 + 1)) as usize); }
            p
        } else { (0..nb).collect() };
        let mut bits = vec![0u8; nb];
        for i in 0..nb { bits[perm[i]] = plain[i]; }
        bits.resize(nb.div_ceil(m.bpc) * m.bpc, 0);
        let z: Vec<Complex64> = bits.chunks(m.bpc).map(|b| {
            let p = a.point(b);
            let n = if a.axes == 1 { Complex64::new(sigma * rng.normal(), 0.0) }
                    else { Complex64::new(sigma * rng.normal(), sigma * rng.normal()) };
            p + n
        }).collect();
        let raw = if exact { exact_llr(&a, &z, sigma) } else { a.llr(&z, &vec![1.0; z.len()]) };
        let llr: Vec<f64> = (0..nb).map(|i| raw[perm[i]]).collect();
        ok += count_ok(&llr, &msgs, k, depth);
        all += depth;
    }
    1.0 - ok as f64 / all as f64
}

fn part_b() {
    let out_dir = root().join("out/e37");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut csv = std::fs::File::create(out_dir.join("part_b.csv")).unwrap();
    writeln!(csv, "modulation,fec,rate,snr_db,fer").unwrap();
    println!("part B: the code + max-log demapper on ideal points (AWGN, Es/N0 per cell)");
    println!("{:<9} {:<7} {:>6} {:>8} {:>8} {:>6}", "mod", "fec", "rate", "bound", "coded", "gap");
    let mut rows = vec![];
    for name in MODULATIONS {
        let m = modulation(name).unwrap();
        let fec = if matches!(name, "bpsk" | "qpsk") { "ldpc12" } else { "ldpc23" };
        let k = ldpc::k_of(fec).unwrap();
        let rate = k as f64 / ldpc::N as f64;
        let bound = bicm_bound(&m, rate);
        // FER from the bound up, 0.25 dB steps, until it is well under the target
        let grid: Vec<f64> = (0..33).map(|i| ((bound + 0.25 * i as f64) * 100.0).round() / 100.0).collect();
        let fers = par_map(grid.len(), |i| part_b_fer(&m, k, 4, grid[i], 60, 1000 + i as u64));
        let pts: Vec<(f64, f64)> = grid.iter().cloned().zip(fers.iter().cloned()).collect();
        for (s, f) in &pts {
            writeln!(csv, "{name},{fec},{rate:.4},{s:.2},{f:.4}").unwrap();
        }
        let thr = crossing(&pts);
        println!("{:<9} {:<7} {:>6.3} {:>8.2} {:>8} {:>6}", name, fec, rate, bound,
                 thr.map_or("-".into(), |t| format!("{t:.2}")), thr.map_or("-".into(), |t| format!("{:.2}", t - bound)));
        rows.push((name, bound, thr));
    }
    let _ = rows;
}

/// Part B's split of the code's loss: max-log vs exact LLRs, byte layout vs an ideal bit
/// interleaver (thresholds at FER_TARGET, Es/N0 per cell, minus the bound).
fn part_b_variants() {
    let out_dir = root().join("out/e37");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut csv = std::fs::File::create(out_dir.join("part_b_variants.csv")).unwrap();
    writeln!(csv, "modulation,variant,snr_db,fer").unwrap();
    println!("part B variants: dB above the BICM bound");
    println!("{:<9} {:>8} {:>8} {:>8} {:>8} {:>8}", "mod", "bound", "maxlog", "exact", "shuffle", "both");
    for name in MODULATIONS {
        let m = modulation(name).unwrap();
        let fec = if matches!(name, "bpsk" | "qpsk") { "ldpc12" } else { "ldpc23" };
        let k = ldpc::k_of(fec).unwrap();
        let bound = bicm_bound(&m, k as f64 / ldpc::N as f64);
        let grid: Vec<f64> = (0..25).map(|i| ((bound + 0.25 * i as f64) * 100.0).round() / 100.0).collect();
        let mut cells = vec![];
        for (vn, ex, sh) in [("maxlog", false, false), ("exact", true, false), ("shuffle", false, true), ("both", true, true)] {
            let fers = par_map(grid.len(), |i| part_b_var(&m, k, 4, grid[i], 60, 1000 + i as u64, ex, sh));
            let pts: Vec<(f64, f64)> = grid.iter().cloned().zip(fers).collect();
            for (s, f) in &pts { writeln!(csv, "{name},{vn},{s:.2},{f:.4}").unwrap(); }
            cells.push(crossing(&pts).map_or("-".into(), |t| format!("{:.2}", t - bound)));
        }
        println!("{:<9} {:>8.2} {:>8} {:>8} {:>8} {:>8}", name, bound, cells[0], cells[1], cells[2], cells[3]);
    }
}

// ---------- part A: the whole OFDM block ----------

thread_local! {
    /// The dump of the last block this thread demodulated: (z, weights).
    static LAST: std::cell::RefCell<Option<(Vec<Complex64>, Vec<f64>)>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Config { Real, Ppm0, Genie, NoPapr }

impl Config {
    fn name(self) -> &'static str {
        match self { Config::Real => "real", Config::Ppm0 => "ppm0", Config::Genie => "genie", Config::NoPapr => "nopapr" }
    }
}

/// The modem of a configuration (nopapr: the same profile and modulation, no PAPR target).
fn modem_for(name: &str, c: Config) -> OfdmModem {
    let m = OfdmModem::by_name(name).unwrap();
    if c != Config::NoPapr {
        return m;
    }
    let (p, md) = name.split_once('-').unwrap();
    OfdmModem::new(profile(p).unwrap(), modulation(md).unwrap(), None, None)
}

/// The data points a block sends (as modulate_block makes them: padded, scrambled, row by
/// row without the pilots).
fn sent_points(m: &OfdmModem, data: &[u8]) -> Vec<Complex64> {
    let a = axis_of(&m.classes[0]);
    let bpc = m.classes[0].bpc;
    let n_sym = m.n_symbols(data.len());
    let n_bits = m.bits_in(n_sym);
    let mut padded = data.to_vec();
    padded.resize(n_bits.div_ceil(8), 0);
    let scr = OfdmModem::scrambler(padded.len());
    let scrambled: Vec<u8> = padded.iter().zip(&scr).map(|(d, s)| d ^ s).collect();
    let bits = bits_of(&scrambled);
    bits[..n_bits].chunks(bpc).map(|b| a.point(b)).collect()
}

/// What one configuration gives at one Es/N0 (None: noiseless) over `n_blocks` blocks:
/// (FER, MER dB).
struct Shot { fer: f64, mer_db: f64 }

fn part_a_shot(name: &str, c: Config, snr_cell: Option<f64>, n_blocks: usize, seed: u64, ratio_sign: f64) -> Shot {
    let m = modem_for(name, c);
    let tp = TxParams::new(name, None, None, None).unwrap();
    let k = ldpc::k_of(&tp.fec).expect("an LDPC modem");
    let depth = tp.depth;
    let n_bytes = depth * ldpc::CODEWORD_BYTES;
    let p = &m.profile;
    let nc = m.carriers.len();
    // Es/N0 per cell -> the 3 kHz SNR the core channel takes
    let offset = db(3000.0 * p.fft_size as f64 / (48000.0 * nc as f64));
    let ppm = if c == Config::Real { 30.0 } else { 0.0 };
    let ratio = (ppm != 0.0).then(|| 1.0 + ratio_sign * ppm * 1e-6);
    let mut rng = Rng::new(seed);
    let (mut ok, mut all, mut sig, mut err) = (0usize, 0usize, 0.0, 0.0);
    for b in 0..n_blocks {
        let (block, msgs) = random_block(k, depth, &mut rng);
        let tx = m.modulate_block(&block);
        let mut x = vec![0.0; PAD];
        x.extend_from_slice(&tx);
        x.extend(std::iter::repeat_n(0.0, PAD));
        let power = active_power(&x);
        let run = |snr: Option<f64>, ppm: f64| Channel::run(ChannelParams {
            snr_db: snr.map(|s| s - offset), signal_power: power, clock_ppm: ppm,
            seed: seed * 1000 + b as u64, ..Default::default() }, &x);
        // the genie's channel: the same block through a noiseless channel
        let prior = if c == Config::Genie {
            let clean = run(None, 0.0);
            let r = m.demodulate_block(&clean, PAD, n_bytes, 0.0, None, None).unwrap();
            Some((r.channel.clone(), r.channel_looks.iter().map(|l| l * 1e6).collect::<Vec<f64>>()))
        } else { None };
        let y = run(snr_cell, ppm);
        LAST.with(|l| *l.borrow_mut() = None);
        let r = m.demodulate_block(&y, PAD, n_bytes, 0.0, ratio,
            prior.as_ref().map(|(h, w)| (h.as_slice(), w.as_slice()))).unwrap();
        ok += count_ok(&r.llr, &msgs, k, depth);
        all += depth;
        let sent = sent_points(&m, &block);
        LAST.with(|l| {
            let l = l.borrow();
            let (z, w) = l.as_ref().expect("the dump of this block");
            for ((zi, wi), si) in z.iter().zip(w).zip(&sent) {
                if *wi > 0.0 {
                    sig += si.norm_sqr();
                    err += (zi - si).norm_sqr();
                }
            }
        });
    }
    Shot { fer: 1.0 - ok as f64 / all as f64, mer_db: db(sig / err.max(1e-30)) }
}

fn install_dump() {
    set_block_dump(Some(Box::new(|b: &BlockDump| {
        LAST.with(|l| *l.borrow_mut() = Some((b.z.to_vec(), b.weights.to_vec())));
    })));
}

/// Blocks per point: about 40 codewords (8 for the long air blocks' sake at least).
fn blocks_for(name: &str) -> usize {
    let tp = TxParams::new(name, None, None, None).unwrap();
    (40 / tp.depth).clamp(4, 20)
}

fn part_a(modems: &[String], ratio_sign: f64) {
    install_dump();
    let out_dir = root().join("out/e37");
    std::fs::create_dir_all(&out_dir).unwrap();
    let path = out_dir.join("part_a.csv");
    let new = !path.exists();
    let mut csv = std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap();
    if new {
        writeln!(csv, "modem,config,snr_cell_db,snr_3k_db,fer,mer_db").unwrap();
    }
    println!("part A: the OFDM block (Es/N0 per cell; threshold at FER {FER_TARGET}; MER at that point)");
    println!("{:<15} {:<7} {:>9} {:>8} {:>9} {:>8}", "modem", "config", "MER_inf", "thr", "thr_3k", "MER@thr");
    for name in modems {
        let m0 = OfdmModem::by_name(name).unwrap();
        let p = &m0.profile;
        let offset = db(3000.0 * p.fft_size as f64 / (48000.0 * m0.carriers.len() as f64));
        let md = modulation(name.split_once('-').unwrap().1).unwrap();
        let fec = TxParams::new(name, None, None, None).unwrap().fec;
        let rate = ldpc::k_of(&fec).unwrap() as f64 / ldpc::N as f64;
        let bound = bicm_bound(&md, rate);
        let nb = blocks_for(name);
        for c in [Config::Real, Config::Ppm0, Config::Genie, Config::NoPapr] {
            let floor = part_a_shot(name, c, None, 2, 1, ratio_sign).mer_db;
            // from the bound up in 0.5 dB steps, 16 dB at most
            let grid: Vec<f64> = (0..33).map(|i| ((bound + 0.5 * i as f64) * 100.0).round() / 100.0).collect();
            let shots = par_map(grid.len(), |i| part_a_shot(name, c, Some(grid[i]), nb, 100 + i as u64, ratio_sign));
            let pts: Vec<(f64, f64)> = grid.iter().cloned().zip(shots.iter().map(|s| s.fer)).collect();
            for (s, sh) in grid.iter().zip(&shots) {
                writeln!(csv, "{name},{},{s:.2},{:.2},{:.4},{:.2}", c.name(), s - offset, sh.fer, sh.mer_db).unwrap();
            }
            let thr = crossing(&pts);
            let mer_at = thr.map(|t| {
                // MER at the threshold: interpolated between the grid's points
                let i = grid.iter().position(|&g| g > t).unwrap_or(grid.len() - 1).max(1);
                let f = (t - grid[i - 1]) / (grid[i] - grid[i - 1]);
                shots[i - 1].mer_db + f * (shots[i].mer_db - shots[i - 1].mer_db)
            });
            println!("{:<15} {:<7} {:>9.2} {:>8} {:>9} {:>8}", name, c.name(), floor,
                     thr.map_or("-".into(), |t| format!("{t:.2}")),
                     thr.map_or("-".into(), |t| format!("{:.2}", t - offset)),
                     mer_at.map_or("-".into(), |v| format!("{v:.2}")));
            writeln!(csv, "{name},{}_floor,,,,{floor:.2}", c.name()).unwrap();
        }
        println!("{:<15} bound {bound:.2} dB per cell (BICM, rate {rate:.3}); 3 kHz offset {offset:+.2} dB; CP {:.2} dB",
                 name, db(p.symbol() as f64 / p.fft_size as f64));
    }
    set_block_dump(None);
}

/// Self-checks: the BICM bound against E36 and theory; part B's BPSK uncoded BER against
/// Q(sqrt(2 Es/N0)); the clock ratio's sign (which way the receiver wants it).
fn check() {
    // BPSK at rate 1/2: Shannon-ish BI-AWGN limit Eb/N0 0.187 dB -> Es/N0 = -2.82 dB
    let b = bicm_bound(&modulation("bpsk").unwrap(), 0.5);
    println!("BPSK rate 1/2 bound {b:.2} dB (theory -2.82)");
    let q = bicm_bound(&modulation("16qam").unwrap(), 2.0 / 3.0);
    println!("16QAM rate 2/3 bound {q:.2} dB (E36: 7.95)");
    // uncoded BPSK hard BER at Es/N0 = 4 dB: theory Q(sqrt(2*2.512)) = 0.0125
    let m = modulation("bpsk").unwrap();
    let a = axis_of(&m);
    let sigma = (1.0 / lin(4.0) / 2.0).sqrt();
    let mut rng = Rng::new(3);
    let n = 400_000;
    let errs = (0..n).filter(|_| {
        let z = vec![a.point(&[0]) + Complex64::new(sigma * rng.normal(), 0.0)];
        a.llr(&z, &[1.0])[0] < 0.0
    }).count();
    println!("BPSK uncoded BER at 4 dB: {:.4} (theory 0.0125)", errs as f64 / n as f64);
    install_dump();
    for name in ["narrow-16qam", "air-64qam"] {
        for sign in [1.0, -1.0] {
            let s = part_a_shot(name, Config::Real, None, 2, 1, sign);
            println!("{name} 30 ppm, ratio sign {sign:+}: noiseless MER {:.2} dB, FER {:.3}", s.mer_db, s.fer);
        }
        let s = part_a_shot(name, Config::Ppm0, None, 2, 1, 1.0);
        println!("{name} no clock error: noiseless MER {:.2} dB", s.mer_db);
    }
    set_block_dump(None);
    let _ = OUTPUT_RMS;
}

/// FER of `name` with PAPR target `papr` (None: the plain level OUTPUT_RMS) at a PEAK-
/// referenced 3 kHz SNR: the noise is fixed against full scale (a sine of peak CLIP = 1,
/// power 0.5), as a peak-limited radio or sound card sees it; no clock error.
fn papr_fer(name: &str, papr: Option<f64>, snr_peak: f64, n_blocks: usize, seed: u64) -> f64 {
    let (pn, mn) = name.split_once('-').unwrap();
    let m = OfdmModem::new(profile(pn).unwrap(), modulation(mn).unwrap(), papr, None);
    let tp = TxParams::new(name, None, None, None).unwrap();
    let k = ldpc::k_of(&tp.fec).unwrap();
    let depth = tp.depth;
    let n_bytes = depth * ldpc::CODEWORD_BYTES;
    let mut rng = Rng::new(seed);
    let (mut ok, mut all) = (0, 0);
    for b in 0..n_blocks {
        let (block, msgs) = random_block(k, depth, &mut rng);
        let mut x = vec![0.0; PAD];
        x.extend_from_slice(&m.modulate_block(&block));
        x.extend(std::iter::repeat_n(0.0, PAD));
        let y = Channel::run(ChannelParams { snr_db: Some(snr_peak), signal_power: 0.5,
            seed: seed * 1000 + b as u64, ..Default::default() }, &x);
        let r = m.demodulate_block(&y, PAD, n_bytes, 0.0, None, None).unwrap();
        ok += count_ok(&r.llr, &msgs, k, depth);
        all += depth;
    }
    1.0 - ok as f64 / all as f64
}

/// The level / PAPR trade-off of dense modems on a peak-limited channel: the threshold in
/// peak-referenced 3 kHz SNR for each PAPR target (lower target = louder data, more
/// clipping noise). MODEM...
/// Share of a modem's samples the final hard clip (modulate_grid's clamp) cuts: the
/// out-of-band "stripes" on a waterfall (DESIGN E37 item 8).
fn clipped_share(name: &str, papr: Option<f64>) -> f64 {
    let (pn, mn) = name.split_once('-').unwrap();
    let m = OfdmModem::new(profile(pn).unwrap(), modulation(mn).unwrap(), papr, None);
    let tp = TxParams::new(name, None, None, None).unwrap();
    let mut rng = Rng::new(5);
    let (mut hit, mut all) = (0usize, 0usize);
    for _ in 0..8 {
        let (block, _) = random_block(ldpc::k_of(&tp.fec).unwrap(), tp.depth, &mut rng);
        let x = m.modulate_block(&block);
        hit += x.iter().filter(|v| v.abs() >= phonon_core::ofdm::CLIP).count();
        all += x.len();
    }
    hit as f64 / all as f64
}

fn papr_sweep(modems: &[String], only: Option<Vec<Option<f64>>>) {
    let out_dir = root().join("out/e37");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut csv = std::fs::File::create(out_dir.join("papr.csv")).unwrap();
    writeln!(csv, "modem,papr_db,snr_peak_db,fer").unwrap();
    // dense modems: 14 .. 7 dB; BPSK / QPSK (today 6): 9 .. 3 dB
    let low = |n: &str| n.ends_with("bpsk") || n.ends_with("qpsk");
    println!("threshold (FER {FER_TARGET}) in peak-referenced 3 kHz SNR, dB, by PAPR target ('none' = rms {OUTPUT_RMS}):");
    for name in modems {
        let (_, mn) = name.split_once('-').unwrap();
        let today = phonon_core::ofdm::default_papr_db(name.split_once('-').unwrap().0, mn);
        let nb = blocks_for(name);
        let mut line = format!("{name:<15} (today {:>4})", today.map_or("none".into(), |v| format!("{v}")));
        let targets: Vec<Option<f64>> = if low(name) {
            vec![None, Some(9.0), Some(8.0), Some(7.0), Some(6.0), Some(5.0), Some(4.0), Some(3.0)]
        } else {
            vec![None, Some(14.0), Some(13.0), Some(12.0), Some(11.0), Some(10.0), Some(9.0), Some(8.0), Some(7.0)]
        };
        let targets = only.clone().unwrap_or(targets);
        for t in targets {
            let grid: Vec<f64> = (0..140).map(|i| 0.5 * i as f64 - 6.0).collect();
            // only the part of the grid near the threshold: coarse first, then 0.5 dB
            let coarse = par_map(16, |i| papr_fer(name, t, 4.0 * i as f64 - 4.0, 2, 7 + i as u64));
            let lo = (0..16).rev().find(|&i| coarse[i] > 0.5).map_or(-4.0, |i| 4.0 * i as f64 - 4.0);
            let g: Vec<f64> = grid.iter().cloned().filter(|&s| s >= lo - 1.0 && s <= lo + 8.0).collect();
            let fers = par_map(g.len(), |i| papr_fer(name, t, g[i], nb, 100 + i as u64));
            let pts: Vec<(f64, f64)> = g.iter().cloned().zip(fers).collect();
            for (s, f) in &pts { writeln!(csv, "{name},{},{s:.2},{f:.4}", t.map_or("none".into(), |v| format!("{v}"))).unwrap(); }
            line += &format!(" {}:{} ({:.2}%)", t.map_or("none".into(), |v| format!("{v}")),
                             crossing(&pts).map_or("-".into(), |v| format!("{v:.1}")),
                             100.0 * clipped_share(name, t));
        }
        println!("{line}");
    }
}

// ---------- chase: identical repeats, combined or not (DECISIONS D5) ----------

/// Which codewords of a block decoded to the message sent.
fn ok_flags(llr: &[f64], msgs: &[Vec<u8>], k: usize, depth: usize) -> Vec<bool> {
    let p = BlockParams { fec: fec_of_k(k), depth, rv: 0, contents: phonon_core::packet::Contents::NONE, row: 0 };
    let n = depth * ldpc::CODEWORD_BYTES;
    fec_decode_block(&llr[..n * 8], &p, 1).iter().zip(msgs)
        .map(|((m, _), sent)| m.as_deref() == Some(sent.as_slice())).collect()
}

/// Up to this many receptions of the same block.
const REPEATS: usize = 3;

/// Failed codewords at one Es/N0 per cell over `n_blocks` blocks, each received REPEATS
/// times through independent noise (the same transmitted audio, 30 ppm, the exact ratio
/// given): [k-1] = (union of k receptions, chase of k receptions), and the codewords sent.
/// Union: a codeword counts if any one reception decodes it alone (today's receiver keeps
/// every packet it got). Chase: the k receptions' LLRs summed, then decoded once.
fn chase_shot(name: &str, c: Config, snr_cell: f64, n_blocks: usize, seed: u64, ratio_sign: f64)
    -> ([(usize, usize); REPEATS], usize) {
    let m = modem_for(name, c);
    let tp = TxParams::new(name, None, None, None).unwrap();
    let k = ldpc::k_of(&tp.fec).expect("an LDPC modem");
    let depth = tp.depth;
    let n_bytes = depth * ldpc::CODEWORD_BYTES;
    let offset = db(3000.0 * m.profile.fft_size as f64 / (48000.0 * m.carriers.len() as f64));
    let ppm = if c == Config::Real { 30.0 } else { 0.0 };
    let ratio = (ppm != 0.0).then(|| 1.0 + ratio_sign * ppm * 1e-6);
    let mut rng = Rng::new(seed);
    let mut failed = [(0usize, 0usize); REPEATS];
    for b in 0..n_blocks {
        let (block, msgs) = random_block(k, depth, &mut rng);
        let mut x = vec![0.0; PAD];
        x.extend_from_slice(&m.modulate_block(&block));
        x.extend(std::iter::repeat_n(0.0, PAD));
        let power = active_power(&x);
        let prior = (c == Config::Genie).then(|| {
            let clean = Channel::run(ChannelParams { snr_db: None, signal_power: power, ..Default::default() }, &x);
            let r = m.demodulate_block(&clean, PAD, n_bytes, 0.0, None, None).unwrap();
            (r.channel.clone(), r.channel_looks.iter().map(|l| l * 1e6).collect::<Vec<f64>>())
        });
        // REPEATS receptions: the same audio, a different noise seed each.
        // PHONON_CHASE_DELTA=d: receptions after the first are d dB stronger (d < 0: weaker),
        // as repeats through a fading channel are. PHONON_CHASE_W: how each reception's
        // LLRs are weighted before the sum: "none" (as demodulated: the demodulator scales
        // its LLRs per block to the channel's median, so every copy weighs the same),
        // "est" (times the block's SNR estimate, linear: snr_db of the demodulator),
        // "true" (times the true SNR, linear: the bound for "est").
        let delta: f64 = std::env::var("PHONON_CHASE_DELTA").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let wmode = std::env::var("PHONON_CHASE_W").unwrap_or_else(|_| "none".into());
        let llrs: Vec<Vec<f64>> = (0..REPEATS).map(|r| {
            let snr = snr_cell - offset + if r > 0 { delta } else { 0.0 };
            let y = Channel::run(ChannelParams {
                snr_db: Some(snr), signal_power: power, clock_ppm: ppm,
                seed: (seed * 1000 + b as u64) * 16 + r as u64, ..Default::default() }, &x);
            let d = m.demodulate_block(&y, PAD, n_bytes, 0.0, ratio,
                prior.as_ref().map(|(h, w)| (h.as_slice(), w.as_slice()))).unwrap();
            let w = match wmode.as_str() {
                "est" => 10f64.powf(d.snr_db.unwrap_or(0.0) / 10.0),
                "true" => 10f64.powf(snr / 10.0),
                _ => 1.0,
            };
            d.llr.iter().map(|v| v * w).collect()
        }).collect();
        let alone: Vec<Vec<bool>> = llrs.iter().map(|l| ok_flags(l, &msgs, k, depth)).collect();
        // PHONON_CHASE_Q=1: what the receiver would keep between transmissions is int8 (D5's
        // memory): the earlier receptions' sum is quantized (clip at 8 rms, 255 levels)
        // before the new reception is added, as a stored sum would be
        let quant = std::env::var("PHONON_CHASE_Q").is_ok_and(|v| v == "1");
        let q8 = |x: &[f64]| -> Vec<f64> {
            let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt().max(1e-12);
            let step = 8.0 * rms / 127.0;
            x.iter().map(|v| (v / step).round().clamp(-127.0, 127.0) * step).collect()
        };
        let mut sum = vec![0.0; llrs[0].len()];
        for (kk, l) in llrs.iter().enumerate() {
            if quant && kk > 0 { sum = q8(&sum); }
            for (s, v) in sum.iter_mut().zip(l) { *s += v; }
            let union = (0..depth).filter(|&i| alone[..=kk].iter().any(|a| a[i])).count();
            let chase = if kk == 0 { alone[0].iter().filter(|&&o| o).count() }
                        else { ok_flags(&sum, &msgs, k, depth).iter().filter(|&&o| o).count() };
            failed[kk].0 += depth - union;
            failed[kk].1 += depth - chase;
        }
    }
    (failed, n_blocks * depth)
}

/// The SNR where FER crosses `target`, as crossing() does for FER_TARGET.
fn crossing_at(points: &[(f64, f64)], target: f64) -> Option<f64> {
    for w in points.windows(2) {
        let ((s0, f0), (s1, f1)) = (w[0], w[1]);
        if f0 >= target && f1 < target {
            let (l0, l1, lt) = (f0.max(1e-4).ln(), f1.max(1e-4).ln(), target.ln());
            return Some(s0 + (s1 - s0) * (l0 - lt) / (l0 - l1));
        }
    }
    None
}

/// DECISIONS D5 measured: what k identical receptions of a block give, three ways, at the
/// same airtime (k transmissions):
///   union  - today: the codewords any single reception decodes (k = 1: one transmission);
///   chase  - the k receptions' LLRs summed (D5);
///   new    - k transmissions of NEW repair symbols instead (the fountain, D6's "send
///            more"): no combining, only more distinct codewords, from the k = 1 curve.
/// A picture of N codewords is sent as 1.1 N (10 % repair): it completes when the
/// codewords received reach N, so union / chase need FER <= 1 - 1/1.1 = 9.1 %, "new" with
/// k transmissions FER <= 1 - 1/(1.1 k) (54.5 % at 2, 69.7 % at 3; an ideal fountain, the
/// real one needs a few per cent more). Thresholds in Es/N0 per cell and 3 kHz SNR
/// (average reference), gains in dB against one transmission. Self-check: on AWGN with
/// the channel estimate's noise removed (--genie), chase of 2 / 3 must gain 3.0 / 4.8 dB.
/// Results: out/chase/chase.csv (appended) and a table.
fn chase(modems: &[String], c: Config, ratio_sign: f64) {
    let out_dir = root().join("out/chase");
    std::fs::create_dir_all(&out_dir).unwrap();
    let path = out_dir.join("chase.csv");
    let new = !path.exists();
    let mut csv = std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap();
    if new {
        writeln!(csv, "modem,config,snr_cell_db,snr_3k_db,codewords,k,fer_union,fer_chase").unwrap();
    }
    let pic = 1.0 - 1.0 / 1.1;
    println!("chase ({}): picture threshold, Es/N0 per cell [3 kHz]; gain vs one transmission", c.name());
    println!("{:<14} {:>15} {:>11} {:>11} {:>11} {:>11} {:>11} {:>11}", "modem", "1 tx",
             "union 2", "chase 2", "new 2", "union 3", "chase 3", "new 3");
    for name in modems {
        let m0 = OfdmModem::by_name(name).unwrap();
        let offset = db(3000.0 * m0.profile.fft_size as f64 / (48000.0 * m0.carriers.len() as f64));
        let md = modulation(name.split_once('-').unwrap().1).unwrap();
        let fec = TxParams::new(name, None, None, None).unwrap().fec;
        let bound = bicm_bound(&md, ldpc::k_of(&fec).unwrap() as f64 / ldpc::N as f64);
        let depth = TxParams::new(name, None, None, None).unwrap().depth;
        let nb = (200 / depth).max(10);   // ~200 codewords per point
        // chase of 3 reaches ~5 dB below one transmission, which sits ~1-3 dB above the bound
        let grid: Vec<f64> = (0..45).map(|i| ((bound - 5.0 + 0.25 * i as f64) * 100.0).round() / 100.0).collect();
        let shots = par_map(grid.len(), |i| chase_shot(name, c, grid[i], nb, 300 + i as u64, ratio_sign));
        let mut curves = vec![(vec![], vec![]); REPEATS];
        for (s, (failed, total)) in grid.iter().zip(&shots) {
            for kk in 0..REPEATS {
                let (fu, fc) = (failed[kk].0 as f64 / *total as f64, failed[kk].1 as f64 / *total as f64);
                writeln!(csv, "{name},{},{s:.2},{:.2},{total},{},{fu:.4},{fc:.4}", c.name(), s - offset, kk + 1).unwrap();
                curves[kk].0.push((*s, fu));
                curves[kk].1.push((*s, fc));
            }
        }
        let one = crossing_at(&curves[0].0, pic);
        let gain = |t: Option<f64>| match (one, t) {
            (Some(o), Some(t)) => format!("{:+.2}", o - t), _ => "-".into() };
        let mut cells = vec![];
        for kk in 1..REPEATS {
            cells.push(gain(crossing_at(&curves[kk].0, pic)));
            cells.push(gain(crossing_at(&curves[kk].1, pic)));
            cells.push(gain(crossing_at(&curves[0].0, 1.0 - 1.0 / (1.1 * (kk + 1) as f64))));
        }
        println!("{:<14} {:>15} {:>11} {:>11} {:>11} {:>11} {:>11} {:>11}", name,
                 one.map_or("-".into(), |t| format!("{t:.2} [{:.2}]", t - offset)),
                 cells[0], cells[1], cells[2], cells[3], cells[4], cells[5]);
    }
}

/// One block of a recording demodulated directly (no stream receiver): WAV MODEM START
/// DEPTH [FEC]; codewords that decode (any valid codeword: the messages are not known),
/// at the start given and a few samples around it.
fn file_block(args: &[String]) {
    let path = root().join(&args[0]);
    let bytes = std::fs::read(&path).unwrap();
    let (x, rate) = phonon_core::wav::read(&bytes).expect("a WAV"); assert_eq!(rate, 48000);
    let m = OfdmModem::by_name(&args[1]).unwrap();
    let start: i64 = args[2].parse().unwrap();
    let depth: usize = args[3].parse().unwrap();
    let k = ldpc::k_of(args.get(4).map_or("ldpc23", |s| s.as_str())).unwrap();
    let n_bytes = depth * ldpc::CODEWORD_BYTES;
    let p = BlockParams { fec: fec_of_k(k), depth, rv: 0, contents: phonon_core::packet::Contents::NONE, row: 0 };
    for d in [-48i64, -24, -12, -6, -3, 0, 3, 6, 12, 24, 48] {
        let r = m.demodulate_block(&x, (start + d) as usize, n_bytes, 0.0, None, None).unwrap();
        let ok = fec_decode_block(&r.llr, &p, 1).iter().filter(|(m, _)| m.is_some()).count();
        println!("start {:+4}: {ok}/{depth} codewords, snr {:.2} dB, timing {:.2}", d, r.snr_db.unwrap_or(f64::NAN), r.timing_offset);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // the clock ratio's sign the receiver wants: `check` prints both; the receiver takes
    // 1 - ppm 1e-6 for the core channel's clock_ppm (air-64qam: 23 dB MER against 2 dB)
    let sign = if args.iter().any(|a| a == "--ratio-plus") { 1.0 } else { -1.0 };
    let rest: Vec<String> = args.iter().skip(1).filter(|a| !a.starts_with("--")).cloned().collect();
    match args.first().map(|s| s.as_str()) {
        Some("b") => part_b(),
        Some("b2") => part_b_variants(),
        Some("a") => part_a(&rest, sign),
        Some("check") => check(),
        Some("file") => file_block(&rest),
        Some("chase") => {
            let c = if args.iter().any(|a| a == "--genie") { Config::Genie } else { Config::Real };
            chase(&rest, c, sign)
        }
        Some("papr") => {
            // --t=none,6,4: only these PAPR targets
            let only = args.iter().find_map(|a| a.strip_prefix("--t=")).map(|s| s.split(',')
                .map(|v| if v == "none" { None } else { Some(v.parse::<f64>().unwrap()) }).collect());
            papr_sweep(&rest, only)
        }
        _ => eprintln!("usage: loss_budget b | b2 | a MODEM... [--ratio-plus] | chase MODEM... [--genie] | check"),
    }
}
