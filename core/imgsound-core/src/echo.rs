//! Late-echo canceller for OFDM (python/imgsound/echo.py; DESIGN E26, RX-9): the
//! transmitter's audio rebuilt from the receiver's own decisions, the room's impulse
//! response estimated from it, and the part of the echo later than the usable cyclic
//! prefix subtracted from a COPY of the recording. Used by the second pass only.
//!
//! The impulse response: the reference takes scipy's csd(x, y) / welch(x) (Hann
//! windows, 50 % overlap, each segment's mean removed). Both carry the same density
//! scaling and one-sided factor, which cancel in the ratio, so here it is
//! sum conj(X) Y / sum |X|^2 over the same segments: equal up to float rounding.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;
use rustfft::FftPlanner;

use crate::ofdm::OfdmModem;
use crate::ofdm_rx::DemodResult;
use crate::resample::read_sinc;
use crate::tables::SINC_WIN;

pub const ECHO_TAPS: usize = 9600;
pub const ECHO_PRE: usize = 256;
pub const ECHO_MARGIN: usize = 48;
const MIN_SEG: usize = 2 * (ECHO_TAPS + ECHO_PRE);
const FS: f64 = 48000.0;

fn nperseg(n: usize) -> Option<usize> {
    let third = (n / 3).max(1);
    let seg = (1usize << (usize::BITS - 1 - third.leading_zeros())).min(32768); // 2^floor(log2)
    (seg >= MIN_SEG).then_some(seg)
}

/// One block for the rebuild: where it starts in the recording, its clock ratio, its
/// demodulation (data and the measured timing).
pub struct EchoBlock<'a> {
    pub start: i64,
    pub ratio: Option<f64>,
    pub demod: &'a DemodResult,
}

/// scipy.signal.hilbert: the analytic signal by FFT of the whole length.
fn analytic(x: &[f64]) -> Vec<Complex64> {
    let n = x.len();
    let mut planner = FftPlanner::new();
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
pub fn rebuild(modem: &OfdmModem, blocks: &[EchoBlock], n_out: usize, offset: i64, df: f64) -> Vec<f64> {
    let mut x_hat = vec![0.0; n_out];
    for b in blocks {
        let x = modem.modulate_block(&b.demod.data);
        let r = b.ratio.unwrap_or(1.0);
        let c = x.len() as f64 / 2.0;
        // the measured timing is the block's centre; the clock stretches it around that
        let t0 = (b.start - offset) as f64 + b.demod.timing_offset;
        let lo = ((t0 + c - c * r).floor() as i64 - 16).max(0);
        let hi = ((t0 + c + c * r).ceil() as i64 + 16).min(n_out as i64);
        if hi <= lo {
            continue;
        }
        let pos: Vec<f64> = (lo..hi).map(|t| c + (t as f64 - t0 - c) / r).collect();
        let mut out = vec![0.0; pos.len()];
        read_sinc(&x, &pos, &SINC_WIN, &mut out);
        for (i, v) in out.into_iter().enumerate() {
            x_hat[lo as usize + i] += v;
        }
    }
    if df != 0.0 {
        // the recording still has the frequency offset the demodulator removes
        let a = analytic(&x_hat);
        for (i, v) in a.iter().enumerate() {
            let ph = 2.0 * PI * df * i as f64 / FS;
            x_hat[i] = (v * Complex64::new(ph.cos(), ph.sin())).re;
        }
    }
    x_hat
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
    // fftconvolve(x, late)[ECHO_PRE : ECHO_PRE + len(y)]
    let n_full = x.len() + late.len() - 1;
    let l = n_full.next_power_of_two();
    let mut planner = FftPlanner::new();
    let (fwd, inv) = (planner.plan_fft_forward(l), planner.plan_fft_inverse(l));
    let mut xa: Vec<Complex64> = (0..l).map(|i| Complex64::new(*x.get(i).unwrap_or(&0.0), 0.0)).collect();
    let mut ha: Vec<Complex64> = (0..l).map(|i| Complex64::new(*late.get(i).unwrap_or(&0.0), 0.0)).collect();
    fwd.process(&mut xa);
    fwd.process(&mut ha);
    for (u, v) in xa.iter_mut().zip(&ha) {
        *u *= v;
    }
    inv.process(&mut xa);
    let cleaned = (0..y.len()).map(|i| y[i] - xa[ECHO_PRE + i].re / l as f64).collect();
    Some((a, cleaned))
}
