//! Late-echo canceller for OFDM (DESIGN E26, RX-9): the
//! transmitter's audio rebuilt from the receiver's own decisions, the room's impulse
//! response estimated from it, and the part of the echo later than the usable cyclic
//! prefix subtracted from a COPY of the recording. Used by the second pass only.
//!
//! The impulse response: the reference takes scipy's csd(x, y) / welch(x) (Hann
//! windows, 50 % overlap, each segment's mean removed). Both carry the same density
//! scaling and one-sided factor, which cancel in the ratio, so here it is
//! sum conj(X) Y / sum |X|^2 over the same segments: equal up to float rounding.
//!
//! Memory (stability plan P7a, 2026-12-01): a segment is ~1.5 M samples. The reference
//! convolved it with one FFT of 2^21 and took the analytic signal (a frequency offset)
//! with one FFT of the whole, arbitrary length: ~215-416 MB at once for every dense-QAM
//! segment with a lost codeword. Now the convolution is overlap-add with FFTs of
//! CONV_FFT, and the analytic signal is taken block by block (a sum's analytic signal is
//! the sum of its parts'): a few MB. The numbers differ from the reference's in the last
//! digits (the convolution) and at the far tails of each block's analytic signal.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;
use rustfft::FftPlanner;

use crate::ofdm::OfdmModem;
use crate::resample::read_sinc;
use crate::tables::SINC_WIN;

pub const ECHO_TAPS: usize = 9600;
pub const ECHO_PRE: usize = 256;
pub const ECHO_MARGIN: usize = 48;
const MIN_SEG: usize = 2 * (ECHO_TAPS + ECHO_PRE);
const FS: f64 = 48000.0;
/// The convolution's FFT length (overlap-add): at least twice the impulse response.
const CONV_FFT: usize = 65536;
/// Zeros on both sides of a block before its analytic signal: the block's Hilbert tails
/// (a band far from 0 Hz: they fade within a few hundred samples).
const ANALYTIC_PAD: usize = 2048;

fn nperseg(n: usize) -> Option<usize> {
    let third = (n / 3).max(1);
    let seg = (1usize << (usize::BITS - 1 - third.leading_zeros())).min(32768); // 2^floor(log2)
    (seg >= MIN_SEG).then_some(seg)
}

/// One block for the rebuild: where it starts in the recording, its clock ratio, its
/// decisions (the demodulated bytes) and its measured timing. (Only these: the second
/// pass used to clone every block's whole demodulation, LLRs and all.)
pub struct EchoBlock<'a> {
    pub start: i64,
    pub ratio: Option<f64>,
    pub data: &'a [u8],
    pub timing_offset: f64,
}

/// scipy.signal.hilbert: the analytic signal by FFT of the whole length.
fn analytic(planner: &mut FftPlanner<f64>, x: &[f64]) -> Vec<Complex64> {
    let n = x.len();
    let mut a: Vec<Complex64> = x.iter().map(|&v| Complex64::new(v, 0.0)).collect();
    planner.plan_fft_forward(n).process(&mut a);
    // h: 1 at DC (and Nyquist for even n), 2 for positive frequencies, 0 for negative
    for (i, v) in a.iter_mut().enumerate() {
        let h = if i == 0 || (n % 2 == 0 && i == n / 2) {
            1.0
        } else if i < n.div_ceil(2) {
            2.0
        } else {
            0.0
        };
        *v *= h;
    }
    planner.plan_fft_inverse(n).process(&mut a);
    a.iter().map(|v| v / n as f64).collect()
}

/// x_hat on the recording's timeline (echo.rebuild), from sample `offset`, n_out long.
/// With a frequency offset, each block is shifted on its own (its analytic signal, with
/// ANALYTIC_PAD on both sides, times the offset's phase on the timeline).
pub fn rebuild(modem: &OfdmModem, blocks: &[EchoBlock], n_out: usize, offset: i64, df: f64) -> Vec<f64> {
    // each block's share (its first sample, the samples), several blocks at a time; added in the blocks' order, so that
    // the rounding does not depend on the threads
    let all: Vec<usize> = (0..blocks.len()).collect();
    let shares = crate::segment::each_block(&all, |i, _| {
        let b = &blocks[i];
        let x = modem.modulate_block(b.data);
        let r = b.ratio.unwrap_or(1.0);
        let c = x.len() as f64 / 2.0;
        // the measured timing is the block's centre; the clock stretches it around that
        let t0 = (b.start - offset) as f64 + b.timing_offset;
        let lo = ((t0 + c - c * r).floor() as i64 - 16).max(0);
        let hi = ((t0 + c + c * r).ceil() as i64 + 16).min(n_out as i64);
        if hi <= lo {
            return (0, vec![]);
        }
        let pos: Vec<f64> = (lo..hi).map(|t| c + (t as f64 - t0 - c) / r).collect();
        let mut out = vec![0.0; pos.len()];
        read_sinc(&x, &pos, &SINC_WIN, &mut out);
        if df == 0.0 {
            return (lo as usize, out);
        }
        // the recording still has the frequency offset the demodulator removes: this
        // block shifted by it, its analytic signal with room for its tails
        let (lo_p, hi_p) = ((lo - ANALYTIC_PAD as i64).max(0), (hi + ANALYTIC_PAD as i64).min(n_out as i64));
        let mut padded = vec![0.0; (hi_p - lo_p) as usize];
        padded[(lo - lo_p) as usize..(hi - lo_p) as usize].copy_from_slice(&out);
        let n = padded.len().next_power_of_two();
        padded.resize(n, 0.0);
        let a = analytic(&mut FftPlanner::new(), &padded);
        (lo_p as usize, a.iter().take((hi_p - lo_p) as usize).enumerate().map(|(i, v)| {
            let ph = 2.0 * PI * df * (lo_p as usize + i) as f64 / FS;
            (v * Complex64::new(ph.cos(), ph.sin())).re
        }).collect())
    });
    let mut x_hat = vec![0.0; n_out];
    for (at, share) in shares {
        x_hat[at..].iter_mut().zip(&share).for_each(|(x, v)| *x += v);
    }
    x_hat
}

/// out[i] = (x * h)[from + i] for i in 0..n: the convolution by overlap-add with FFTs of
/// CONV_FFT (a few MB, whatever the length of x).
fn convolve_range(x: &[f64], h: &[f64], from: usize, n: usize) -> Vec<f64> {
    let l = CONV_FFT.max((2 * h.len()).next_power_of_two());
    let step = l - h.len() + 1;
    let mut planner = FftPlanner::<f64>::new();
    let (fwd, inv) = (planner.plan_fft_forward(l), planner.plan_fft_inverse(l));
    let mut hf: Vec<Complex64> = (0..l).map(|i| Complex64::new(*h.get(i).unwrap_or(&0.0), 0.0)).collect();
    fwd.process(&mut hf);
    let mut out = vec![0.0; n];
    let mut buf = vec![Complex64::new(0.0, 0.0); l];
    let mut k = 0;
    while k < x.len() {
        // this piece of x contributes to (x * h)[k .. k + l)
        let e = (k + step).min(x.len());
        if k + l > from && k < from + n {
            for (i, v) in buf.iter_mut().enumerate() {
                *v = Complex64::new(if k + i < e { x[k + i] } else { 0.0 }, 0.0);
            }
            fwd.process(&mut buf);
            for (u, v) in buf.iter_mut().zip(&hf) {
                *u *= v;
            }
            inv.process(&mut buf);
            for (i, v) in buf.iter().enumerate() {
                let j = k + i;
                if j >= from && j < from + n {
                    out[j - from] += v.re / l as f64;
                }
            }
        }
        k = e;
    }
    out
}

/// H1 estimate of x_hat -> y as taps -ECHO_PRE .. ECHO_TAPS - 1 (None: too short).
pub fn impulse_response(x_hat: &[f64], y: &[f64], band_hz: (f64, f64), notch_hz: Option<(f64, f64)>) -> Option<Vec<f64>> {
    let seg = nperseg(y.len())?;
    let step = seg - seg / 2;
    let n_seg = (y.len() - seg / 2) / step;
    // scipy's get_window("hann", seg): the periodic Hann window
    let win: Vec<f64> = (0..seg).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / seg as f64).cos()).collect();
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(seg);
    let nb = seg / 2 + 1;
    let mut sxy = vec![Complex64::new(0.0, 0.0); nb];
    let mut sxx = vec![0.0; nb];
    let spectrum = |v: &[f64]| -> Vec<Complex64> {
        let mean = v.iter().sum::<f64>() / v.len() as f64; // detrend="constant"
        let mut b: Vec<Complex64> = v.iter().zip(&win).map(|(&s, &w)| Complex64::new((s - mean) * w, 0.0)).collect();
        fft.process(&mut b);
        b.truncate(nb);
        b
    };
    for s in 0..n_seg {
        let (a, e) = (s * step, s * step + seg);
        let (xs, ys) = (spectrum(&x_hat[a..e]), spectrum(&y[a..e]));
        for k in 0..nb {
            sxy[k] += xs[k].conj() * ys[k];
            sxx[k] += xs[k].norm_sqr();
        }
    }
    let mut h_spec: Vec<Complex64> = (0..nb).map(|k| {
        let f = k as f64 * FS / seg as f64;
        let mut use_ = f >= band_hz.0 && f <= band_hz.1;
        if let Some((a, b)) = notch_hz {
            use_ &= f < a || f > b; // the Doppler pilot's tone: not ours
        }
        if use_ && sxx[k] > 0.0 { sxy[k] / sxx[k] } else { Complex64::new(0.0, 0.0) }
    }).collect();
    // irfft(H, n=seg): rebuild the full Hermitian spectrum, inverse FFT, real part
    let mut full = vec![Complex64::new(0.0, 0.0); seg];
    h_spec[0].im = 0.0;
    h_spec[nb - 1].im = 0.0; // seg is even (a power of two): the Nyquist bin is real
    for k in 0..nb {
        full[k] = h_spec[k];
        if k > 0 && k < seg - k {
            full[seg - k] = h_spec[k].conj();
        }
    }
    planner.plan_fft_inverse(seg).process(&mut full);
    let h: Vec<f64> = full.iter().map(|v| v.re / seg as f64).collect();
    // np.roll(h, ECHO_PRE)[:ECHO_PRE + ECHO_TAPS]
    Some((0..ECHO_PRE + ECHO_TAPS).map(|i| h[(i + seg - ECHO_PRE) % seg]).collect())
}

/// (offset, cleaned copy of samples[offset .. offset + len]) or None (echo.cancel, with
/// the same blocks for the fit and the subtraction, as the second pass calls it).
pub fn cancel(samples: &[f64], blocks: &[EchoBlock], modem: &OfdmModem, block_samples: usize,
              df: f64) -> Option<(i64, Vec<f64>)> {
    let _p = crate::profile::span(crate::profile::Stage::Echo);
    if blocks.is_empty() {
        return None;
    }
    let p = &modem.profile;
    let a = (blocks.iter().map(|b| b.start).min().unwrap() - ECHO_TAPS as i64).max(0);
    let b = (samples.len() as i64).min(blocks.iter().map(|b| b.start).max().unwrap()
                                        + (block_samples + ECHO_TAPS) as i64);
    if b - a < (3 * MIN_SEG) as i64 {
        return None;
    }
    let y = &samples[a as usize..b as usize];
    let x = rebuild(modem, blocks, y.len(), a, df);
    let sp = p.spacing_hz();
    let band = (modem.carriers[0] as f64 * sp - 50.0, *modem.carriers.last().unwrap() as f64 * sp + 50.0);
    let mut late = impulse_response(&x, y, band, p.notch_hz)?;
    let cut = (ECHO_PRE + p.cp - p.backoff).saturating_sub(ECHO_MARGIN);
    for v in late.iter_mut().take(cut) {
        *v = 0.0;
    }
    // fftconvolve(x, late)[ECHO_PRE : ECHO_PRE + len(y)], piece by piece
    let mut cleaned = convolve_range(&x, &late, ECHO_PRE, y.len());
    drop(x);
    for (c, &v) in cleaned.iter_mut().zip(y) {
        *c = v - *c;
    }
    Some((a, cleaned))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, seed: u64) -> Vec<f64> {
        let mut r = crate::channel::Rng::new(seed);
        (0..n).map(|_| (r.next_u64() >> 11) as f64 / (1u64 << 53) as f64 - 0.5).collect()
    }

    /// P7a: overlap-add = the whole-length FFT convolution of before (to float rounding),
    /// over a stretch longer than several FFTs, and = the direct sum on a short one.
    #[test]
    fn the_convolution_in_pieces_is_the_whole_one() {
        let (x, h) = (noise(300_000, 1), noise(ECHO_PRE + ECHO_TAPS, 2));
        let got = convolve_range(&x, &h, ECHO_PRE, x.len());
        // the reference's way: one FFT of the whole
        let l = (x.len() + h.len() - 1).next_power_of_two();
        let mut planner = FftPlanner::new();
        let mut xa: Vec<Complex64> = (0..l).map(|i| Complex64::new(*x.get(i).unwrap_or(&0.0), 0.0)).collect();
        let mut ha: Vec<Complex64> = (0..l).map(|i| Complex64::new(*h.get(i).unwrap_or(&0.0), 0.0)).collect();
        planner.plan_fft_forward(l).process(&mut xa);
        planner.plan_fft_forward(l).process(&mut ha);
        xa.iter_mut().zip(&ha).for_each(|(u, v)| *u *= v);
        planner.plan_fft_inverse(l).process(&mut xa);
        let worst = (0..x.len()).map(|i| (got[i] - xa[ECHO_PRE + i].re / l as f64).abs()).fold(0.0, f64::max);
        assert!(worst < 1e-9, "{worst}");
        // direct sums at a few places
        for &j in &[0usize, 1000, 65_000, 150_123, 299_999] {
            let t = j + ECHO_PRE;
            let want: f64 = (0..h.len()).filter(|&m| m <= t && t - m < x.len()).map(|m| h[m] * x[t - m]).sum();
            assert!((got[j] - want).abs() < 1e-9, "{j}: {} vs {want}", got[j]);
        }
    }

    /// P7a: x_hat with a frequency offset, block by block = the whole segment's analytic
    /// signal of before, but for the far tails (a small fraction of the signal).
    #[test]
    fn the_rebuild_shifted_block_by_block_matches_the_whole() {
        let m = OfdmModem::by_name("narrow-qpsk").unwrap();
        let bytes = 400;
        let datas: Vec<Vec<u8>> = (0..6u64).map(|s| noise(bytes, 10 + s).iter().map(|v| ((v + 0.5) * 255.0) as u8).collect()).collect();
        let len = m.modulate_block(&datas[0]).len();
        let blocks: Vec<EchoBlock> = datas.iter().enumerate()
            .map(|(i, d)| EchoBlock { start: 5000 + (i * len) as i64, ratio: Some(1.0 + 20e-6), data: d, timing_offset: 0.3 })
            .collect();
        let n_out = 10_000 + 6 * len;
        let df = 1.7;
        let got = rebuild(&m, &blocks, n_out, 0, df);
        // before: unshifted, then the whole length's analytic signal shifted
        let plain = rebuild(&m, &blocks, n_out, 0, 0.0);
        let mut planner = FftPlanner::new();
        let a = analytic(&mut planner, &plain);
        let want: Vec<f64> = a.iter().enumerate()
            .map(|(i, v)| (v * Complex64::new((2.0 * PI * df * i as f64 / FS).cos(), (2.0 * PI * df * i as f64 / FS).sin())).re)
            .collect();
        let rms = (want.iter().map(|v| v * v).sum::<f64>() / n_out as f64).sqrt();
        let err = (got.iter().zip(&want).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / n_out as f64).sqrt();
        assert!(err < 1e-3 * rms, "error {err:e} vs rms {rms:e}");
    }
}
