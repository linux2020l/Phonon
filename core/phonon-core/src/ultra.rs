//! The near-ultrasonic receiver's front end (PROTOCOL 13):
//! on-air audio (17.4-20.4 kHz) -> baseband (400-3400 Hz), in pieces, with the Doppler
//! of a moving phone removed by the 17.2 kHz pilot. The transmitter side
//! (`signals::ultra_shift_up`) is in signals.rs.
//!
//! Steps per piece:
//! 1. the pilot tracker follows the pilot (tone_track::ToneTracker);
//! 2. high-pass (ULTRA_HP, 261 taps): keeps speech / music below 16.6 kHz out;
//! 3. complex mix down by 17 kHz (a 48-entry table: 17 / 48 cycles per sample);
//! 4. low-pass (ULTRA_LP, 33 taps): removes the copy at 2 x 17 kHz;
//! 5. read the complex baseband at t = s + D(s) (cubic Lagrange), undo the rotation
//!    17 kHz x D that the shift down kept, output 2 Re(...).
//!
//! The high-pass runs as an FFT convolution over each piece plus the last taps - 1
//! input samples (overlap-save), as the reference: a direct 261-tap FIR was measured
//! slower than numpy's FFT version. The 33-tap low-pass is direct. Differences to the
//! reference: float rounding only (~1e-15).

use std::f64::consts::PI;

use std::collections::HashMap;
use std::sync::Arc;

use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use crate::doppler::interp;
use crate::signals::{FS, ULTRA_PILOT_HZ, ULTRA_SHIFT_HZ};
use crate::tables::{ULTRA_HP, ULTRA_LP};
use crate::tone_track::ToneTracker;

const PERIOD: usize = 48; // samples per mixer cycle
/// The FFT plans per length, and the high-pass's spectrum.
type Plans = HashMap<usize, (Arc<dyn Fft<f64>>, Arc<dyn Fft<f64>>, Vec<Complex64>)>;
/// Delay of the complex baseband behind the input (both linear-phase filters).
const DZ: i64 = ((ULTRA_HP.len() - 1) / 2 + (ULTRA_LP.len() - 1) / 2) as i64;

pub struct Downconverter {
    pub tracker: ToneTracker,
    /// without the tracker: no Doppler removed, nothing waited for ([`Downconverter::plain`])
    plain: bool,
    /// this end of the tone was asked about ([`Downconverter::ended`])
    told: bool,
    /// last HP_TAPS - 1 input samples (the high-pass's memory)
    hp_tail: Vec<f64>,
    /// last LP_TAPS - 1 mixed samples (the low-pass's memory)
    lp_tail: Vec<Complex64>,
    cmix: [Complex64; PERIOD],
    n: i64,
    /// complex baseband: z[i] is raw time i - DZ + zbase
    z: Vec<Complex64>,
    zbase: i64,
    /// next output sample (transmitter time)
    s: i64,
    planner: FftPlanner<f64>,
    /// per FFT length: the plans and the high-pass's spectrum
    hp_fft: Plans,
}

/// Smallest n >= `min` with no prime factor above 5 (fast FFT sizes).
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

impl Default for Downconverter {
    fn default() -> Self {
        Self::new()
    }
}

impl Downconverter {
    pub fn new() -> Downconverter {
        let mut cmix = [Complex64::new(0.0, 0.0); PERIOD];
        for (i, c) in cmix.iter_mut().enumerate() {
            let ph = -2.0 * PI * ULTRA_SHIFT_HZ * i as f64 / FS;
            *c = Complex64::new(ph.cos(), ph.sin());
        }
        Downconverter {
            tracker: ToneTracker::new(ULTRA_PILOT_HZ),
            plain: false,
            told: false,
            hp_tail: vec![0.0; ULTRA_HP.len() - 1],
            lp_tail: vec![Complex64::new(0.0, 0.0); ULTRA_LP.len() - 1],
            cmix,
            n: 0,
            z: vec![],
            zbase: 0,
            s: 0,
            planner: FftPlanner::new(),
            hp_fft: HashMap::new(),
        }
    }

    /// The band as it comes, 3 ms late instead of 1.2 s: for what reads energies, not phases (the M-FSK modems: a walk of 1 m/s
    /// moves their tones by 50 Hz at most, and their own search finds it).
    pub fn plain() -> Downconverter {
        let mut d = Downconverter::new();
        d.plain = true;
        // (no delay at any time)
        (d.tracker.dt, d.tracker.dd) = (vec![-1e9, 1e15], vec![0.0, 0.0]);
        d
    }

    /// The tone has just ended, so nothing of its signal comes any more: the baseband still held back for the tracker, worked out
    /// now by a copy that is given silence. This one goes on as if nothing was: the tone may come back. Once for each end.
    pub fn ended(&mut self) -> Option<Vec<f64>> {
        let gone = self.tracker.gone();
        let new = gone && !self.told;
        self.told = gone;
        if !new { return None; }
        let mut copy = Downconverter { tracker: self.tracker.clone(), hp_tail: self.hp_tail.clone(), lp_tail: self.lp_tail.clone(), z: self.z.clone(),
                                       planner: FftPlanner::new(), hp_fft: HashMap::new(), ..*self };
        Some(copy.flush())
    }

    pub fn process(&mut self, x: &[f64]) -> Vec<f64> {
        if x.is_empty() {
            return vec![];
        }
        let n0 = self.n;
        self.n += x.len() as i64;
        if !self.plain { self.tracker.process(x); }

        // high-pass, "valid" over tail ++ x: out[j] = sum_k h[k] z[j + L - 1 - k]
        let mut zr = std::mem::take(&mut self.hp_tail);
        zr.extend_from_slice(x);
        let l = ULTRA_HP.len();
        let hp_delay = ((l - 1) / 2) as i64;
        let hp = self.high_pass(&zr);
        let mut y: Vec<Complex64> = Vec::with_capacity(x.len());
        for (j, &acc) in hp.iter().enumerate() {
            // the mixer's phase from the absolute sample count of the filter's output
            let idx = (n0 - hp_delay + j as i64).rem_euclid(PERIOD as i64) as usize;
            y.push(self.cmix[idx] * acc);
        }
        self.hp_tail = zr[zr.len() - (l - 1)..].to_vec();

        // low-pass on the complex mix
        let mut zc = std::mem::take(&mut self.lp_tail);
        zc.extend_from_slice(&y);
        let l = ULTRA_LP.len();
        for j in 0..y.len() {
            let mut acc = Complex64::new(0.0, 0.0);
            for (k, &h) in ULTRA_LP.iter().enumerate() {
                acc += zc[j + l - 1 - k] * h;
            }
            self.z.push(acc);
        }
        self.lp_tail = zc[zc.len() - (l - 1)..].to_vec();
        self.emit()
    }

    /// "valid" high-pass over z (len(z) - taps + 1 outputs) by FFT. A circular
    /// convolution of length >= len(z) is exact for the valid outputs: output j needs
    /// z[j ..= j + taps - 1], nothing wraps around.
    fn high_pass(&mut self, z: &[f64]) -> Vec<f64> {
        let taps = ULTRA_HP.len();
        let l = fast_len(z.len());
        let planner = &mut self.planner;
        let (fwd, inv, hs) = self.hp_fft.entry(l).or_insert_with(|| {
            let fwd = planner.plan_fft_forward(l);
            let inv = planner.plan_fft_inverse(l);
            let mut h: Vec<Complex64> = (0..l).map(|i| Complex64::new(if i < taps { ULTRA_HP[i] } else { 0.0 }, 0.0)).collect();
            fwd.process(&mut h);
            (fwd, inv, h)
        });
        let mut b: Vec<Complex64> = (0..l).map(|i| Complex64::new(if i < z.len() { z[i] } else { 0.0 }, 0.0)).collect();
        fwd.process(&mut b);
        for (v, h) in b.iter_mut().zip(hs.iter()) {
            *v *= h;
        }
        inv.process(&mut b);
        // circular output index taps - 1 + j = valid output j; rustfft does not scale
        (0..z.len() + 1 - taps).map(|j| b[taps - 1 + j].re / l as f64).collect()
    }

    fn emit(&mut self) -> Vec<f64> {
        let (dt, dd) = (&self.tracker.dt, &self.tracker.dd);
        let z_end = self.zbase + self.z.len() as i64 - DZ - 3; // last raw time with 2 samples after it
        let tail_max = dd[dd.len().saturating_sub(200)..].iter().map(|v| v.abs()).fold(0.0, f64::max);
        let lim = (*dt.last().unwrap()).min(z_end as f64 - tail_max - 2.0);
        let s_end = lim.trunc() as i64; // toward zero
        if s_end < self.s {
            return vec![];
        }
        let mut out = Vec::with_capacity((s_end - self.s + 1) as usize);
        let mut d_min = f64::INFINITY;
        for s in self.s..=s_end {
            let d = interp(s as f64, dt, dd);
            d_min = d_min.min(d);
            let ph = 2.0 * PI * ULTRA_SHIFT_HZ * d / FS;
            let rot = Complex64::new(ph.cos(), ph.sin()); // undo the kept Doppler rotation
            out.push(2.0 * (self.read(s as f64 + d) * rot).re);
        }
        self.s = s_end + 1;
        if !self.plain { self.tracker.forget_before((self.s - 1) as f64); }
        let keep_from = (self.s as f64 + d_min - 8.0).floor() as i64 + DZ - self.zbase;
        if keep_from > 0 {
            self.z.drain(..keep_from as usize);
            self.zbase += keep_from;
        }
        out
    }

    /// Complex baseband at raw time t (cubic Lagrange through 4 samples; 0 outside).
    fn read(&self, t: f64) -> Complex64 {
        let f = t + (DZ - self.zbase) as f64;
        let i = f.floor() as i64;
        let u = f - i as f64;
        if i < 1 || i + 2 >= self.z.len() as i64 {
            return Complex64::new(0.0, 0.0);
        }
        let i = i as usize;
        let z = &self.z;
        z[i - 1] * (-u * (u - 1.0) * (u - 2.0) / 6.0)
            + z[i] * ((u + 1.0) * (u - 1.0) * (u - 2.0) / 2.0)
            + z[i + 1] * (-(u + 1.0) * u * (u - 2.0) / 2.0)
            + z[i + 2] * ((u + 1.0) * u * (u - 1.0) / 6.0)
    }

    /// The rest, at the end of a recording (zeros after it).
    pub fn flush(&mut self) -> Vec<f64> {
        let n = DZ as usize + 2 * self.tracker.latency() + 256;
        self.process(&vec![0.0; n])
    }
}

/// A whole recording -> baseband (same length), as ultra.to_baseband.
pub fn to_baseband(samples: &[f64]) -> Vec<f64> {
    let mut d = Downconverter::new();
    let mut out = d.process(samples);
    out.extend(d.flush());
    out.resize(samples.len(), 0.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals::ultra_shift_up;

    #[test]
    fn shift_up_then_down_gives_the_baseband_back() {
        // a 1.5 kHz tone in the baseband, up to 18.5 kHz and back down
        let x: Vec<f64> = (0..48000).map(|i| 0.3 * (2.0 * PI * 1500.0 * i as f64 / FS).sin()).collect();
        let y = to_baseband(&ultra_shift_up(&x));
        // away from the edges the tone is back; the pilot comes down at 200 Hz, which the
        // correlation with the 1.5 kHz tone ignores
        let (a, b) = (10000, 38000);
        let dot: f64 = (a..b).map(|i| x[i] * y[i]).sum();
        let nx: f64 = (a..b).map(|i| x[i] * x[i]).sum();
        assert!((dot / nx - 1.0).abs() < 0.02, "gain {}", dot / nx);
    }
}
