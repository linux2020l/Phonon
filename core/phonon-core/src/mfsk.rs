//! The M-FSK family (EXPERIMENTAL, stage 2b of ROADMAP 4; DESIGN E59, E60): 16-, 64- and
//! 256-FSK tones in 500-2500 Hz, one ldpc12 codeword per block, Costas arrays in the
//! mode's own symbols for sync. This file, step 1: the frame, the modulator, the bit
//! interleaver, the receiver's baseband and the soft bits with the timing and frequency
//! given (the sync search is step 2).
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
//! - The frame: 4 Costas arrays of 7 symbols, A B A B, each followed by a quarter of the
//!   N = ceil(2040 / SF) data symbols (cuts at N i / 4). A = (3, 1, 4, 0, 6, 5, 2) (FT8's),
//!   B = A reversed; pattern value c is tone floor((2 c + 1) M / 14): spread over the band.
//!
//! Receiver behaviour (equivalent, not bit-exact): the audio mixed down by FC and low-passed
//! to complex 4 kHz ([`Baseband`]); each symbol's M tone powers from one FFT of its 2 M
//! samples; noncoherent ML soft bits with local signal and noise levels (E60: equal to the
//! block's within 1 dB, safer under fading).

use std::f64::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use crate::ldpc;

pub const FC: f64 = 1500.0;
pub const BAND_HZ: f64 = 2000.0;
pub const SR: f64 = 48000.0;
/// The complex baseband rate of the receiver (2 B: nothing at the band's edge is lost, E59).
pub const FS4: f64 = 4000.0;
pub const DECIM: usize = 12;
pub const FEC: &str = "ldpc12";
pub const MESSAGE_BYTES: usize = 127;
pub const CODED_BITS: usize = ldpc::N;
pub const COSTAS_A: [u8; 7] = [3, 1, 4, 0, 6, 5, 2];
pub const COSTAS_B: [u8; 7] = [2, 5, 6, 0, 4, 1, 3];
pub const K: usize = 7;
pub const N_ARRAYS: usize = 4;
pub const SFS: [u32; 3] = [4, 6, 8];

pub fn tones(sf: u32) -> usize {
    1 << sf
}

/// Audio samples per symbol at 48 kHz (24 M).
pub fn samples_per_symbol(sf: u32) -> usize {
    tones(sf) * (SR / BAND_HZ) as usize
}

/// Data symbols of a block: ceil(2040 / SF).
pub fn n_data(sf: u32) -> usize {
    CODED_BITS.div_ceil(sf as usize)
}

/// Symbols of a block, the arrays included.
pub fn n_symbols(sf: u32) -> usize {
    n_data(sf) + N_ARRAYS * K
}

/// Audio samples of one block at 48 kHz.
pub fn block_samples(sf: u32) -> usize {
    n_symbols(sf) * samples_per_symbol(sf)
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
pub fn layout(sf: u32) -> (Vec<(&'static [u8; 7], usize)>, Vec<usize>) {
    let n = n_data(sf);
    let mut arrays = Vec::with_capacity(N_ARRAYS);
    let mut data = Vec::with_capacity(n);
    let mut p = 0;
    for i in 0..N_ARRAYS {
        arrays.push((if i % 2 == 0 { &COSTAS_A } else { &COSTAS_B }, p));
        p += K;
        let len = n * (i + 1) / N_ARRAYS - n * i / N_ARRAYS;
        data.extend(p..p + len);
        p += len;
    }
    (arrays, data)
}

/// The bit interleaver: Fisher-Yates over 0..2040 driven by xorshift32 seeded with
/// (0xE60 * 2654435761 + 2040) mod 2^32 (as jscc::permutation, its own key). A fade or a
/// burst takes whole symbols (SF bits each): spread, they land all over the codeword.
pub fn permutation() -> &'static [usize] {
    static P: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let n = CODED_BITS;
        let mut p: Vec<usize> = (0..n).collect();
        let mut x = ((0xE60u64 * 2654435761 + n as u64) & 0xFFFF_FFFF) as u32;
        for i in (1..n).rev() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            p.swap(i, (x as usize) % (i + 1));
        }
        p
    })
}

fn code() -> &'static ldpc::Code {
    ldpc::code_of(FEC).expect("ldpc12 exists")
}

/// 127 message bytes -> the N data symbols (tone numbers). None: not 127 bytes.
pub fn data_symbols(message: &[u8], sf: u32) -> Option<Vec<u16>> {
    let cw = code().encode(message)?;
    let bit = |b: usize| (cw[b / 8] >> (7 - b % 8)) & 1;
    let perm = permutation();
    let m = tones(sf);
    // the inverse Gray label: the tone whose gray() is g
    let mut tone_of = vec![0u16; m];
    for s in 0..m {
        tone_of[gray(s)] = s as u16;
    }
    let sfu = sf as usize;
    Some((0..n_data(sf)).map(|k| {
        let mut g = 0;
        for j in 0..sfu {
            let i = k * sfu + j;
            let b = if i < CODED_BITS { bit(perm[i]) } else { 0 };
            g = (g << 1) | b as usize;
        }
        tone_of[g]
    }).collect())
}

/// Data symbols -> the whole frame, the Costas arrays in place.
pub fn frame_symbols(data: &[u16], sf: u32) -> Vec<u16> {
    let m = tones(sf);
    let (arrays, pos) = layout(sf);
    let mut out = vec![0u16; n_symbols(sf)];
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

/// One block's audio: 127 message bytes in.
pub fn modulate_block(message: &[u8], sf: u32) -> Option<Vec<f64>> {
    Some(modulate(&frame_symbols(&data_symbols(message, sf)?, sf), sf))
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

fn median(v: &mut [f64]) -> f64 {
    let n = v.len();
    v.sort_by(|a, b| a.total_cmp(b));
    if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) }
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

/// Bit LLRs (positive = 0) of symbols' tone powers (rows of M), noncoherent ML per symbol
/// (E59): log p(Y | s) = ln I0(2 A |Y_s| / s2) + const. Local levels (E60 "local"): the
/// noise s2 from each symbol's median bin (exponential bins: / ln 2) smoothed by a median
/// over ~2 s; the signal A^2 from the strongest bin less the noise, averaged over ~0.25 s
/// (fading changes the signal, not the noise).
pub fn soft_bits(power: &[Vec<f64>], sf: u32) -> Vec<f64> {
    let m = tones(sf);
    let t = m as f64 / BAND_HZ;
    let med: Vec<f64> = power.iter().map(|p| median(&mut p.clone()) / std::f64::consts::LN_2).collect();
    let s2 = rolling(&med, (2.0 / t).round() as usize | 9, |w| median(w));
    let sig: Vec<f64> = power.iter().zip(&s2)
        .map(|(p, &n)| (p.iter().cloned().fold(0.0, f64::max) - n).max(0.01 * n)).collect();
    let a2 = rolling(&sig, (0.25 / t).round() as usize, |w| w.iter().sum::<f64>() / w.len() as f64);
    let sfu = sf as usize;
    let mut llr = Vec::with_capacity(power.len() * sfu);
    let mut ll = vec![0.0; m];
    for ((p, &n), &a) in power.iter().zip(&s2).zip(&a2) {
        let n = n.max(1e-30);
        for (l, &y) in ll.iter_mut().zip(p) {
            *l = ln_i0(2.0 * (a * y).sqrt() / n);
        }
        for b in 0..sfu {
            // log-sum-exp over the tones whose label has bit b = 0, and = 1
            let (mut m0, mut m1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (s, &l) in ll.iter().enumerate() {
                if (gray(s) >> (sfu - 1 - b)) & 1 == 0 { m0 = m0.max(l) } else { m1 = m1.max(l) }
            }
            let (mut e0, mut e1) = (0.0, 0.0);
            for (s, &l) in ll.iter().enumerate() {
                if (gray(s) >> (sfu - 1 - b)) & 1 == 0 { e0 += (l - m0).exp() } else { e1 += (l - m1).exp() }
            }
            llr.push((m0 + e0.ln()) - (m1 + e1.ln()));
        }
    }
    llr
}

/// The data symbols' tone powers -> the 127 message bytes, or None (the LDPC did not
/// converge). Also the decoder's iterations.
pub fn decode_powers(power: &[Vec<f64>], sf: u32) -> (Option<Vec<u8>>, u32) {
    let llr = soft_bits(power, sf);
    let perm = permutation();
    let mut cw = vec![0.0; CODED_BITS];
    for (i, &p) in perm.iter().enumerate() {
        cw[p] = llr.get(i).copied().unwrap_or(0.0).clamp(-50.0, 50.0);
    }
    code().decode(&cw)
}

/// The data symbols' powers of a block whose symbol p starts at baseband sample t(p) with
/// offset f(p) Hz.
pub fn block_powers(z4: &[Complex64], sf: u32, t: impl Fn(f64) -> f64, f: impl Fn(f64) -> f64) -> Vec<Vec<f64>> {
    let (_, pos) = layout(sf);
    let mut fft = SymbolFft::new(sf);
    let m = tones(sf);
    pos.iter().map(|&p| {
        let mut row = vec![0.0; m];
        fft.powers(z4, t(p as f64), f(p as f64), &mut row);
        row
    }).collect()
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

    #[test]
    fn frame_and_sizes() {
        assert_eq!((n_data(4), n_data(6), n_data(8)), (510, 340, 255));
        assert_eq!((samples_per_symbol(4), samples_per_symbol(8)), (384, 6144));
        // blocks: 4.30 s, 11.78 s, 36.22 s
        assert_eq!(block_samples(4), 538 * 384);
        let (arrays, pos) = layout(6);
        assert_eq!(arrays.iter().map(|a| a.1).collect::<Vec<_>>(), vec![0, 92, 184, 276]);
        assert_eq!(pos.len(), 340);
        assert_eq!((0..7).map(|c| costas_tone(c, 16)).collect::<Vec<_>>(), vec![1, 3, 5, 8, 10, 12, 14]);
        let p = permutation();
        let mut s = p.to_vec();
        s.sort();
        assert!(s.iter().enumerate().all(|(i, &v)| i == v), "a permutation");
    }

    /// Clean audio, timing and frequency known: every mode gives the message back.
    #[test]
    fn round_trip_clean() {
        for sf in SFS {
            let msg = message(sf as u64);
            let x = modulate_block(&msg, sf).unwrap();
            let z = Baseband::all(&x);
            let l = 2.0 * tones(sf) as f64;
            let p = block_powers(&z, sf, |p| p * l, |_| 0.0);
            let (got, _) = decode_powers(&p, sf);
            assert_eq!(got.as_deref(), Some(msg.as_slice()), "SF{sf}");
        }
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
                let x = modulate_block(&msg, sf).unwrap();
                let l = 2.0 * tones(sf) as f64;
                for (i, snr) in [thr + 1.0, thr - 4.0].iter().enumerate() {
                    let z = Baseband::all(&noisy(&x, *snr, 100 + seed));
                    let p = block_powers(&z, sf, |p| p * l, |_| 0.0);
                    ok[i] += (decode_powers(&p, sf).0.as_deref() == Some(msg.as_slice())) as usize;
                }
            }
            println!("SF{sf}: {} of 6 at {} dB, {} of 6 at {} dB", ok[0], thr + 1.0, ok[1], thr - 4.0);
            assert!(ok[0] >= 5 && ok[1] <= 1, "SF{sf}: {ok:?}");
        }
    }
}
