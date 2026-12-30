//! Preamble search (PROTOCOL 4): where each segment starts, its
//! frequency offset, and the header kind (the blip's direction).
//!
//! Stage 1, coarse: decimate to 6 kHz, 50 ms Hann windows every 5 ms, for every window
//! position and offset (5 Hz grid, +-300 Hz) the share of the band energy on the seven
//! Costas tones, averaged over the slots. Stage 2 per peak: joint lag / offset search by
//! correlation with the clean pattern, the offset refined from the phase turn within each
//! tone, the start from the blip's matched filter. A receiver algorithm: "equivalent",
//! not bit-exact (ARCHITECTURE 2).

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;
use rustfft::FftPlanner;

use crate::signals::{BLIP_GAP_SECONDS, BLIP_HZ, BLIP_SECONDS, COSTAS_TONES, FS, SLOT_SECONDS};
use crate::tables::{DECIM8_H, HANN_300};

/// Tone frequency by Costas value (the irregular grid of PROTOCOL 4).
pub const TONE_HZ: [f64; 7] = [775.0, 1010.0, 1245.0, 1425.0, 1595.0, 1745.0, 1960.0];
pub const MAX_OFFSET_HZ: f64 = 300.0;
pub const DETECT_THRESHOLD: f64 = 0.3;
const DECIM: usize = 8;
const HOP: usize = 30; // 5 ms at 6 kHz
const PAD: usize = 2;
const DF_STEP: f64 = 5.0;
const BLIP_SEARCH_S: f64 = 0.012;
const BLIP_MIN_CONTRAST: f64 = 2.5;

fn costas_seconds() -> f64 {
    7.0 * SLOT_SECONDS
}

pub fn preamble_seconds() -> f64 {
    costas_seconds() + BLIP_GAP_SECONDS + BLIP_SECONDS
}

/// One preamble found.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncResult {
    pub start: usize,
    pub score: f64,
    pub freq_offset_hz: f64,
    /// blip down = fast / air header; None = blip not clear
    pub fast_header: Option<bool>,
}

/// From this score on a start mark is one (DESIGN E100: 0.57 and more at the speaker, also in 20 dB more noise than there;
/// at most 0.30 in 213 minutes of recordings without one).
pub const MARK_THRESHOLD: f64 = 0.42;

/// A mark among dense echoes with no direct sound: no single arrival is like the mark, but all of them within ECHO_S together
/// are. The correlation's energy there over that of the sound: about 1.6 for a mark (its band is 1 / 1.6 of the spectrum),
/// 0.6 for any other sound of the band.
pub const ECHO_S: f64 = 0.012;
pub const ECHO_THRESHOLD: f64 = 0.85;
/// A weak mark in an echo is under both thresholds: some noises alone reach 0.75 of the echoes' share. But its strongest arrival still stands
/// out, and a noise's does not (at most 0.16 beside marks of 0.25-0.36, run 76): this share is enough with an arrival of this score.
pub const WEAK_ECHO_THRESHOLD: f64 = 0.4;
pub const WEAK_MARK_THRESHOLD: f64 = 0.2;
const ECHO_FULL: f64 = 1.6;

/// The start marks (signals::start_mark) in `samples`: (first sample, score), the score = the correlation with the mark over
/// the powers of both, 0..1; a mark found by its echoes together: at the strongest one, the score their share of a whole
/// mark's energy. In pieces, each with one FFT there and one back.
pub fn find_marks(samples: &[f64]) -> Vec<(usize, f64)> {
    const N: usize = 1 << 14;
    struct Finder { fwd: std::sync::Arc<dyn rustfft::Fft<f64>>, inv: std::sync::Arc<dyn rustfft::Fft<f64>>, mark: Vec<Complex64>, len: usize, power: f64 }
    static FINDER: std::sync::OnceLock<Finder> = std::sync::OnceLock::new();
    let f = FINDER.get_or_init(|| {
        let (mut p, m) = (FftPlanner::new(), crate::signals::start_mark());
        let mut mark: Vec<Complex64> = m.iter().map(|&v| Complex64::new(v, 0.0)).collect();
        mark.resize(N, Complex64::new(0.0, 0.0));
        let (fwd, inv) = (p.plan_fft_forward(N), p.plan_fft_inverse(N));
        fwd.process(&mut mark);
        Finder { fwd, inv, mark, len: m.len(), power: m.iter().map(|v| v * v).sum() }
    });
    let echo = (ECHO_S * FS) as usize;
    // (`out`: one arrival; `spread`: (window's first sample, strongest arrival in it, share))
    let (mut out, mut spread): (Vec<(usize, f64)>, Vec<(usize, usize, f64)>) = (vec![], vec![]);
    let mut at = 0;
    while at + f.len <= samples.len() {
        let x = &samples[at..samples.len().min(at + N)];
        let mut b: Vec<Complex64> = x.iter().map(|&v| Complex64::new(v, 0.0)).collect();
        b.resize(N, Complex64::new(0.0, 0.0));
        f.fwd.process(&mut b);
        b.iter_mut().zip(&f.mark).for_each(|(y, m)| *y *= m.conj());
        f.inv.process(&mut b);
        let r = |k: usize| b[k].re / N as f64;
        let mut power: f64 = x[..f.len].iter().map(|v| v * v).sum();
        // (where an arrival is strong enough for a weak mark)
        let mut stands = vec![false; x.len() - f.len + 1];
        for k in 0..=x.len() - f.len {
            // (digital silence: no score)
            let score = r(k).abs() / (power.max(1e-9 * f.len as f64) * f.power).sqrt();
            stands[k] = score >= WEAK_MARK_THRESHOLD;
            if score >= MARK_THRESHOLD {
                match out.last_mut() {
                    Some(o) if at + k < o.0 + f.len => if score > o.1 { *o = (at + k, score) },
                    _ => out.push((at + k, score)),
                }
            }
            if k + f.len < x.len() {
                power = (power + x[k + f.len] * x[k + f.len] - x[k] * x[k]).max(0.0);
            }
        }
        let whole = f.len + echo;
        if x.len() >= whole {
            let mut power: f64 = x[..whole].iter().map(|v| v * v).sum();
            let mut energy: f64 = (0..echo).map(|k| r(k) * r(k)).sum();
            // (the last arrival that stands out before the window's end: in the window when it is not before its start)
            let mut last = (0..echo - 1).rev().find(|&i| stands[i]);
            for k in 0..=x.len() - whole {
                if stands[k + echo - 1] { last = Some(k + echo - 1); }
                let share = energy / (power.max(1e-9 * whole as f64) * f.power);
                let enough = if last.is_some_and(|i| i >= k) { WEAK_ECHO_THRESHOLD } else { ECHO_THRESHOLD };
                if share >= enough && spread.last().is_none_or(|s| at + k >= s.0 + whole || share > s.2) {
                    if spread.last().is_some_and(|s| at + k < s.0 + whole) { spread.pop(); }
                    spread.push((at + k, 0, share));
                }
                if k + whole < x.len() {
                    power = (power + x[k + whole] * x[k + whole] - x[k] * x[k]).max(0.0);
                    energy = (energy + r(k + echo) * r(k + echo) - r(k) * r(k)).max(0.0);
                }
            }
            for s in spread.iter_mut().filter(|s| s.0 >= at) {
                s.1 = (s.0..s.0 + echo).max_by(|&i, &j| r(i - at).abs().total_cmp(&r(j - at).abs())).expect("not empty");
            }
        }
        at += N - whole + 1;
    }
    // (the pieces overlap by the echoes' length: the same mark twice there)
    out.dedup_by(|b, a| b.0 < a.0 + f.len && { if b.1 > a.1 { *a = *b; } true });
    let alone: Vec<(usize, f64)> = spread.iter().filter(|s| out.iter().all(|o| o.0.abs_diff(s.1) >= f.len + echo))
        .map(|s| (s.1, (s.2 / ECHO_FULL).min(1.0))).collect();
    out.extend(alone);
    out.sort_by_key(|o| o.0);
    out
}

/// How like the start mark the sound from sample `at` on is: 0..1, 0 where it is not all there.
pub fn arrival(samples: &[f64], at: usize) -> f64 {
    static MARK: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    let m = MARK.get_or_init(crate::signals::start_mark);
    let Some(x) = samples.get(at..at + m.len()) else { return 0.0 };
    let power = |v: &[f64]| v.iter().map(|a| a * a).sum::<f64>();
    let both: f64 = x.iter().zip(m).map(|(a, b)| a * b).sum();
    both.abs() / (power(x) * power(m)).sqrt().max(1e-12)
}

fn round_half_even(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// scipy resample_poly(x, 1, 8): the centred 161-tap FIR, every 8th output.
pub fn decimate8(x: &[f64]) -> Vec<f64> {
    let n_out = x.len().div_ceil(DECIM);
    let half = (DECIM8_H.len() - 1) / 2; // 80
    (0..n_out)
        .map(|m| {
            let c = (DECIM * m + half) as i64; // y[m] = sum_j h[j] x[8m + 80 - j]
            let mut acc = 0.0;
            for (j, &h) in DECIM8_H.iter().enumerate() {
                let i = c - j as i64;
                if i >= 0 && (i as usize) < x.len() {
                    acc += h * x[i as usize];
                }
            }
            acc
        })
        .collect()
}

/// Coarse scores: (best score per window position, its offset, hop in input samples).
///
/// The score of position p needs the tone energies of windows p, p + step, ..., p + 6 step
/// (the preamble's 7 tones), so only the last 6 step + 1 windows are kept, in a ring:
/// 61 x 301 values whatever the length. (Before stability plan P4 every window of the
/// whole recording was kept: 200 windows x 301 bins x 8 bytes = 480 kB per second of
/// audio, more than the audio itself, 1.7 GB for an hour.) Same arithmetic in the same
/// order as before (`coarse_scores_reference` in the tests): the same scores, bit for bit.
fn coarse_scores(samples: &[f64]) -> Option<(Vec<f64>, Vec<f64>, usize)> {
    let fs = FS / DECIM as f64;
    let x = decimate8(samples);
    let slot = (SLOT_SECONDS * fs).round() as usize; // 300
    if x.len() < slot {
        return None;
    }
    let n_win = (x.len() - slot) / HOP + 1;
    if n_win < 7 * slot / HOP + 1 {
        return None;
    }
    let nfft = slot * PAD;
    let nb = nfft / 2 + 1;
    let bin_hz = fs / nfft as f64;
    let band = (TONE_HZ[0] - MAX_OFFSET_HZ - 50.0, TONE_HZ[6] + MAX_OFFSET_HZ + 50.0);
    let step = slot / HOP;
    let n_pos = n_win - 6 * step;
    let n_df = (2.0 * MAX_OFFSET_HZ / DF_STEP) as usize + 1;
    let dfs: Vec<f64> = (0..n_df).map(|i| -MAX_OFFSET_HZ + DF_STEP * i as f64).collect();
    let bins: Vec<Vec<usize>> = COSTAS_TONES.iter()
        .map(|&t| dfs.iter().map(|&df| round_half_even((t + df) / bin_hz) as usize).collect())
        .collect();
    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(nfft);
    // the ring: window w lives in row w % ring
    let ring = 6 * step + 1;
    let mut e_tone = vec![0.0f64; ring * nb];
    let mut e_band = vec![0.0f64; ring];
    let mut buf = vec![Complex64::new(0.0, 0.0); nfft];
    let mut spec = vec![0.0f64; nb];
    let mut best_score = vec![0.0f64; n_pos];
    let mut best_df = vec![0.0f64; n_pos];
    for w in 0..n_win {
        let row = w % ring;
        for (i, c) in buf.iter_mut().enumerate() {
            *c = if i < slot { Complex64::new(x[w * HOP + i] * HANN_300[i], 0.0) } else { Complex64::new(0.0, 0.0) };
        }
        fft.process(&mut buf);
        for k in 0..nb {
            spec[k] = buf[k].norm_sqr();
        }
        e_band[row] = (0..nb).filter(|&k| {
            let f = k as f64 * fs / nfft as f64;
            f >= band.0 && f <= band.1
        }).map(|k| spec[k]).sum();
        for k in 0..nb {
            // a tone's energy = its bin +-1 (np.roll wraps around)
            e_tone[row * nb + k] = spec[k] + spec[(k + nb - 1) % nb] + spec[(k + 1) % nb];
        }
        // window w is the last (7th) tone of position p = w - 6 step: score it now
        if w < 6 * step {
            continue;
        }
        let p = w - 6 * step;
        let mut best = f64::NEG_INFINITY;
        let mut bi = 0;
        for d in 0..n_df {
            let mut s = 0.0;
            for i in 0..7 {
                let r = (p + i * step) % ring;
                s += e_tone[r * nb + bins[i][d]] / e_band[r].max(1e-30);
            }
            let s = s / 7.0;
            if s > best {
                best = s;
                bi = d;
            }
        }
        best_score[p] = best;
        best_df[p] = dfs[bi];
    }
    Some((best_score, best_df, HOP * DECIM))
}

/// The coarse scores as before P4 (every window kept): the reference of the ring version.
#[cfg(test)]
fn coarse_scores_reference(samples: &[f64]) -> Option<(Vec<f64>, Vec<f64>, usize)> {
    let fs = FS / DECIM as f64;
    let x = decimate8(samples);
    let slot = (SLOT_SECONDS * fs).round() as usize; // 300
    if x.len() < slot {
        return None;
    }
    let n_win = (x.len() - slot) / HOP + 1;
    if n_win < 7 * slot / HOP + 1 {
        return None;
    }
    let nfft = slot * PAD;
    let nb = nfft / 2 + 1;
    let bin_hz = fs / nfft as f64;
    let band = (TONE_HZ[0] - MAX_OFFSET_HZ - 50.0, TONE_HZ[6] + MAX_OFFSET_HZ + 50.0);
    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(nfft);
    let mut e_tone = vec![0.0f64; n_win * nb];
    let mut e_band = vec![0.0f64; n_win];
    let mut buf = vec![Complex64::new(0.0, 0.0); nfft];
    let mut spec = vec![0.0f64; nb];
    for w in 0..n_win {
        for (i, c) in buf.iter_mut().enumerate() {
            *c = if i < slot { Complex64::new(x[w * HOP + i] * HANN_300[i], 0.0) } else { Complex64::new(0.0, 0.0) };
        }
        fft.process(&mut buf);
        for k in 0..nb {
            spec[k] = buf[k].norm_sqr();
        }
        e_band[w] = (0..nb).filter(|&k| {
            let f = k as f64 * fs / nfft as f64;
            f >= band.0 && f <= band.1
        }).map(|k| spec[k]).sum();
        for k in 0..nb {
            // a tone's energy = its bin +-1 (np.roll wraps around)
            e_tone[w * nb + k] = spec[k] + spec[(k + nb - 1) % nb] + spec[(k + 1) % nb];
        }
    }
    let step = slot / HOP;
    let n_pos = n_win - 6 * step;
    let n_df = (2.0 * MAX_OFFSET_HZ / DF_STEP) as usize + 1;
    let dfs: Vec<f64> = (0..n_df).map(|i| -MAX_OFFSET_HZ + DF_STEP * i as f64).collect();
    let mut best_score = vec![0.0f64; n_pos];
    let mut best_df = vec![0.0f64; n_pos];
    let bins: Vec<Vec<usize>> = COSTAS_TONES.iter()
        .map(|&t| dfs.iter().map(|&df| round_half_even((t + df) / bin_hz) as usize).collect())
        .collect();
    for p in 0..n_pos {
        let mut best = f64::NEG_INFINITY;
        let mut bi = 0;
        for d in 0..n_df {
            let mut s = 0.0;
            for i in 0..7 {
                let r = p + i * step;
                s += e_tone[r * nb + bins[i][d]] / e_band[r].max(1e-30);
            }
            let s = s / 7.0;
            if s > best {
                best = s;
                bi = d;
            }
        }
        best_score[p] = best;
        best_df[p] = dfs[bi];
    }
    Some((best_score, best_df, HOP * DECIM))
}

/// Local maxima above `threshold`, at least `min_distance` apart (strongest wins).
fn peaks(score: &[f64], threshold: f64, min_distance: usize) -> Vec<usize> {
    let mut cand: Vec<usize> = (0..score.len()).filter(|&i| score[i] > threshold).collect();
    cand.sort_by(|&a, &b| score[b].total_cmp(&score[a]));
    let mut chosen: Vec<usize> = Vec::new();
    for i in cand {
        if chosen.iter().all(|&c| i.abs_diff(c) >= min_distance) {
            chosen.push(i);
        }
    }
    chosen.sort();
    chosen
}

fn vertex(score: &[f64], i: usize) -> f64 {
    if i > 0 && i + 1 < score.len() {
        let d = score[i - 1] - 2.0 * score[i] + score[i + 1];
        if d < 0.0 {
            return 0.5 * (score[i - 1] - score[i + 1]) / d;
        }
    }
    0.0
}

fn fade_c(x: &mut [Complex64], r: usize) {
    let n = x.len();
    for i in 0..r.min(n) {
        let g = 0.5 - 0.5 * (PI * i as f64 / r as f64).cos();
        x[i] *= g;
        x[n - 1 - i] *= g;
    }
}

/// The Costas pattern as an analytic signal, shifted by `offset_hz`.
fn pattern_analytic(offset_hz: f64) -> Vec<Complex64> {
    let n = (SLOT_SECONDS * FS).round() as usize;
    let mut out = Vec::with_capacity(7 * n);
    let mut acc = 0.0f64;
    for &t in &COSTAS_TONES {
        // Within a tone the phase step is constant: rotate a phasor instead of a cos /
        // sin per sample (6x faster; after one tone of 2400 steps the product differs
        // from the direct value by ~1e-13). Each tone starts again from the exact value.
        let f = t + offset_hz;
        let step = Complex64::new((2.0 * PI * f / FS).cos(), (2.0 * PI * f / FS).sin());
        acc += f;
        let ph = 2.0 * PI * acc / FS;
        let mut z = Complex64::new(ph.cos(), ph.sin());
        out.push(z);
        for _ in 1..n {
            z *= step;
            out.push(z);
        }
        acc += f * (n - 1) as f64;
    }
    out
}

fn blip_analytic(offset_hz: f64, down: bool) -> Vec<Complex64> {
    let n = (BLIP_SECONDS * FS).round() as usize;
    let (f0, f1) = if down { (BLIP_HZ.1, BLIP_HZ.0) } else { BLIP_HZ };
    let rate = (f1 - f0) / BLIP_SECONDS;
    let mut x: Vec<Complex64> = (0..n).map(|i| {
        let t = i as f64 / FS;
        let ph = 2.0 * PI * ((f0 + offset_hz) * t + 0.5 * rate * t * t);
        Complex64::new(ph.cos(), ph.sin())
    }).collect();
    fade_c(&mut x, (0.002 * FS) as usize);
    x
}

/// Smallest n >= `min` with no prime factor above 5 (rustfft is fastest on those sizes).
fn fast_len(min: usize) -> usize {
    let mut n = min.max(1);
    loop {
        let mut m = n;
        for p in [2, 3, 5] {
            while m % p == 0 {
                m /= p;
            }
        }
        if m == 1 {
            return n;
        }
        n += 1;
    }
}

/// |scipy correlate(seg, pat, "valid")| for one segment and many patterns: the
/// segment's spectrum is computed once. Why a CIRCULAR correlation of length
/// L >= len(seg) is enough: output k = sum_n seg[k + n] conj(pat[n]) for k <=
/// len(seg) - len(pat) only reads seg up to index len(seg) - 1 < L, so nothing wraps
/// around (a linear one needs len(seg) + len(pat), about twice the FFT size).
struct SegCorrelator {
    spec: Vec<Complex64>,
    fwd: std::sync::Arc<dyn rustfft::Fft<f64>>,
    inv: std::sync::Arc<dyn rustfft::Fft<f64>>,
    seg_len: usize,
}

impl SegCorrelator {
    fn new(planner: &mut FftPlanner<f64>, seg: &[f64]) -> SegCorrelator {
        let l = fast_len(seg.len());
        let fwd = planner.plan_fft_forward(l);
        let inv = planner.plan_fft_inverse(l);
        let mut spec: Vec<Complex64> = (0..l).map(|i| Complex64::new(if i < seg.len() { seg[i] } else { 0.0 }, 0.0)).collect();
        fwd.process(&mut spec);
        SegCorrelator { spec, fwd, inv, seg_len: seg.len() }
    }

    fn abs_valid(&self, pat: &[Complex64]) -> Vec<f64> {
        let l = self.spec.len();
        let n_out = self.seg_len + 1 - pat.len();
        let mut b: Vec<Complex64> = (0..l).map(|i| if i < pat.len() { pat[i] } else { Complex64::new(0.0, 0.0) }).collect();
        self.fwd.process(&mut b);
        for (y, x) in b.iter_mut().zip(&self.spec) {
            *y = x * y.conj();
        }
        self.inv.process(&mut b);
        (0..n_out).map(|k| b[k].norm() / l as f64).collect()
    }
}

/// Residual offset (Hz) from the phase turn WITHIN each tone.
fn tone_turn(samples: &[f64], start: i64, df: f64) -> f64 {
    let slot = (SLOT_SECONDS * FS).round() as i64;
    let half = (0.45 * slot as f64) as i64;
    let mut turn = Complex64::new(0.0, 0.0);
    for (i, &tone) in COSTAS_TONES.iter().enumerate() {
        let a = start + i as i64 * slot + (slot - 2 * half) / 2;
        if a < 0 || (a + 2 * half) as usize > samples.len() {
            continue;
        }
        let (mut s1, mut s2) = (Complex64::new(0.0, 0.0), Complex64::new(0.0, 0.0));
        for n in 0..2 * half {
            let ph = -2.0 * PI * (tone + df) * n as f64 / FS;
            let z = Complex64::new(ph.cos(), ph.sin()) * samples[(a + n) as usize];
            if n < half { s1 += z } else { s2 += z }
        }
        turn += s2 * s1.conj();
    }
    if turn.norm() > 0.0 { turn.im.atan2(turn.re) / (2.0 * PI * half as f64 / FS) } else { 0.0 }
}

/// Start from the blip near the Costas estimate, and its direction.
fn blip_timing(planner: &mut FftPlanner<f64>, samples: &[f64], start: i64, df: f64) -> (i64, Option<bool>) {
    let at = start + ((costas_seconds() + BLIP_GAP_SECONDS) * FS).round() as i64;
    let reach = (BLIP_SEARCH_S * FS) as i64;
    let n = (BLIP_SECONDS * FS).round() as i64;
    let lo = (at - reach).max(0);
    let hi = (at + reach).min(samples.len() as i64 - n);
    if hi <= lo {
        return (start, None);
    }
    let seg = &samples[lo as usize..(hi + n) as usize];
    let mut best: Option<(f64, bool, usize, bool)> = None;
    let cor = SegCorrelator::new(planner, seg);
    for down in [false, true] {
        let corr = cor.abs_valid(&blip_analytic(df, down));
        let k = argmax(&corr);
        let rms = (corr.iter().map(|c| c * c).sum::<f64>() / corr.len() as f64).sqrt();
        let clear = corr[k] >= BLIP_MIN_CONTRAST * rms;
        if best.map_or(true, |b| corr[k] > b.0) {
            best = Some((corr[k], clear, k, down));
        }
    }
    let b = best.unwrap();
    if !b.1 {
        return (start, None);
    }
    (start + (lo + b.2 as i64 - at), Some(b.3))
}

fn argmax(v: &[f64]) -> usize {
    let mut b = 0;
    for i in 1..v.len() {
        if v[i] > v[b] {
            b = i;
        }
    }
    b
}

/// Exact start, offset and header kind near a coarse (t0, df0).
fn refine(planner: &mut FftPlanner<f64>, samples: &[f64], t0: f64, df0: f64) -> (i64, f64, Option<bool>) {
    let n = (costas_seconds() * FS).round() as i64;
    let reach = (0.010 * FS) as i64;
    let t0r = t0.round_ties_even() as i64;
    let lo = (t0r - reach).max(0);
    let hi = (t0r + reach).min(samples.len() as i64 - n);
    if hi <= lo {
        return (t0r, df0, None);
    }
    let seg = &samples[lo as usize..(hi + n) as usize];
    let weight: Vec<f64> = (lo..=hi).map(|lag| 1.0 - 0.3 * (lag as f64 - t0).abs() / reach as f64).collect();
    let mut best = (-1.0f64, lo, df0);
    let grids: [Vec<f64>; 2] = [(0..17).map(|i| -8.0 + i as f64).collect(),
                                (0..17).map(|i| -1.0 + 0.125 * i as f64).collect()];
    let cor = SegCorrelator::new(planner, seg);   // the same segment for all 34 offsets
    for grid in &grids {
        let centre = best.2;
        for &g in grid {
            let df = centre + g;
            let corr = cor.abs_valid(&pattern_analytic(df));
            let w: Vec<f64> = corr.iter().zip(&weight).map(|(c, w)| c * w).collect();
            let k = argmax(&w);
            if w[k] > best.0 {
                best = (w[k], lo + k as i64, df);
            }
        }
    }
    let (start, mut df) = (best.1, best.2);
    df += tone_turn(samples, start, df);
    let (start, fast) = blip_timing(planner, samples, start, df);
    (start, df, fast)
}

/// Every preamble in a recording (one per segment), in time order.
pub fn find_all_preambles(samples: &[f64], threshold: f64) -> Vec<SyncResult> {
    let _p = crate::profile::span(crate::profile::Stage::Search);
    let Some((score, dfs, hop)) = coarse_scores(samples) else { return vec![] };
    let min_dist = (preamble_seconds() * FS / hop as f64) as usize;
    let mut planner = FftPlanner::new();
    peaks(&score, threshold, min_dist)
        .into_iter()
        .map(|i| {
            let (start, df, fast) = refine(&mut planner, samples, (i as f64 + vertex(&score, i)) * hop as f64, dfs[i]);
            SyncResult { start: start.max(0) as usize, score: score[i], freq_offset_hz: df, fast_header: fast }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals::preamble;

    /// The start mark: found at its sample, across the joints of the pieces too, also 6 dB under a noise; none in noise alone.
    #[test]
    fn start_marks() {
        let mut r = crate::channel::Rng::new(3);
        let mut x: Vec<f64> = (0..100_000).map(|_| (r.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * 0.2 - 0.1).collect();
        assert!(find_marks(&x).is_empty());
        let places = [500usize, 15_000, 16_100, 60_001];
        for &p in &places {
            for (i, v) in crate::signals::start_mark().iter().enumerate() {
                x[p + i] += 0.12 * v;
            }
        }
        let found = find_marks(&x);
        assert_eq!(found.iter().map(|m| m.0).collect::<Vec<_>>(), places, "{found:?}");
        assert!(find_marks(&[0.0; 5000]).is_empty() && find_marks(&[0.1; 10]).is_empty());
    }

    /// A weak mark in a room (run 76): an echo of 10 ms around its first arrival, and noise. With the two thresholds for strong ones alone: 0 of 20.
    #[test]
    fn a_weak_mark_in_an_echo() {
        let mut r = crate::channel::Rng::new(5);
        let mark = crate::signals::start_mark();
        let places: Vec<usize> = (0..20).map(|i| 5_000 + 6_007 * i).collect();
        let mut x: Vec<f64> = (0..130_000).map(|_| 0.32 * r.normal()).collect();
        for &p in &places {
            for (tap, gain) in [(0, 0.22)].into_iter().chain((0..60).map(|i| (8 * i + 3, 0.0))) {
                let gain = if tap == 0 { gain } else { 0.06 * (-(tap as f64) / 240.0).exp() * r.normal() };
                mark.iter().enumerate().for_each(|(i, v)| x[p + tap + i] += gain * v);
            }
        }
        let found = find_marks(&x);
        let right = places.iter().filter(|&&p| found.iter().any(|m| m.0.abs_diff(p) <= 2)).count();
        assert!(right >= 18 && found.len() <= right + 1, "{right} of 20: {found:?}");
    }

    /// The ring version gives the very same scores and offsets as keeping every window:
    /// noise with preambles of both kinds at odd places, too short inputs, an exact fit.
    #[test]
    fn ring_scores_equal_the_full_table() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut noise = |n: usize| -> Vec<f64> {
            (0..n).map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
            }).collect()
        };
        let mut x = noise(30_011);
        x.extend(preamble(false).iter().map(|v| v * 0.3));
        x.extend(noise(77_777));
        x.extend(preamble(true).iter().map(|v| v * 0.1));
        x.extend(noise(12_345));
        for len in [0, 1000, 17_000, 23_000, x.len()] {
            let a = coarse_scores(&x[..len]);
            let b = coarse_scores_reference(&x[..len]);
            assert_eq!(a, b, "length {len}");
        }
        assert!(coarse_scores(&x).is_some());
    }

    #[test]
    fn finds_both_kinds_at_their_place() {
        let mut x = vec![0.0; 30000];
        x.extend(preamble(false));
        x.extend(vec![0.0; 50000]);
        x.extend(preamble(true));
        x.extend(vec![0.0; 30000]);
        let r = find_all_preambles(&x, DETECT_THRESHOLD);
        assert_eq!(r.len(), 2);
        let second = 30000 + preamble(false).len() + 50000;
        assert_eq!((r[0].start, r[0].fast_header), (30000, Some(false)));
        assert_eq!((r[1].start, r[1].fast_header), (second, Some(true)));
        assert!(r[0].freq_offset_hz.abs() < 0.1 && r[0].score > 0.7);
    }
}
