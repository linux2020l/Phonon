//! Doppler pilot tracking and dewarping (Python: `doppler.py`, PROTOCOL 14, DESIGN E16).
//!
//! PilotTracker follows the phase of a steady pilot tone (air: 7 kHz in the carrier notch)
//! and turns it into the path's delay track D(t); Dewarper reads the audio at t = s + D(s)
//! so the receiver sees a still phone. Both work on pieces of any size and give the same
//! samples as the whole recording at once.
//!
//! Same steps as the reference. One saving that does not change a number: the reference
//! filters every 48 kHz sample and then keeps every 24th; here only the kept ones are
//! computed (the same sums).

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

use crate::resample::{read_sinc, HALF};
use crate::tables::{PILOT_H1, PILOT_H2_AIR, PILOT_H2_ULTRA, PILOT_SMOOTH_W, SINC_WIN};

pub const FS: f64 = 48000.0;
const D1: usize = 24;
const D2: usize = 2;
const DEC: usize = D1 * D2;
const SMOOTH: usize = 40;
const GATE: f64 = 0.95;
const GATE_ALPHA: f64 = 0.05;
const STEADY: f64 = 0.08;
const CV_ALPHA: f64 = 0.03;
const CONFIRM: usize = 100;

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Follows a pilot at `hz`; `dt` / `dd` = the delay track (samples) at raw times.
pub struct PilotTracker {
    pub hz: f64,
    mix: Vec<Complex64>,
    h1: &'static [f64],
    h2: &'static [f64],
    /// the last len(h1) - 1 mixed input samples (the FIR's memory)
    t1: Vec<Complex64>,
    /// the last len(h2) - 1 samples at 2 kHz
    t2: Vec<Complex64>,
    n: usize,
    m: usize,
    last: Option<Complex64>,
    gate: Complex64,
    run: usize,
    pending: Vec<f64>,
    m1: f64,
    m2: f64,
    raw_t: Vec<f64>,
    raw_d: Vec<f64>,
    pub dt: Vec<f64>,
    pub dd: Vec<f64>,
    /// the gate has opened at least once
    pub active: bool,
}

impl PilotTracker {
    /// `ultra` = the ultra pilot's wider loop (pass 55 / stop 145 Hz), else air's (25 / 70).
    pub fn new(hz: f64, ultra: bool) -> PilotTracker {
        let period = FS as usize / gcd(hz as usize, FS as usize);
        let mix = (0..period).map(|i| {
            let ph = -2.0 * PI * hz * i as f64 / FS;
            Complex64::new(ph.cos(), ph.sin())
        }).collect();
        let h2: &'static [f64] = if ultra { &PILOT_H2_ULTRA } else { &PILOT_H2_AIR };
        PilotTracker {
            hz, mix, h1: &PILOT_H1, h2,
            t1: vec![Complex64::new(0.0, 0.0); PILOT_H1.len() - 1],
            t2: vec![Complex64::new(0.0, 0.0); h2.len() - 1],
            n: 0, m: 0, last: None, gate: Complex64::new(0.0, 0.0), run: 0, pending: vec![],
            m1: 0.0, m2: 0.0, raw_t: vec![], raw_d: vec![], dt: vec![-1e9], dd: vec![0.0], active: false,
        }
    }

    pub fn locked(&self) -> bool {
        self.run >= CONFIRM
    }

    /// Input samples from an input sample to the track value about it.
    pub fn latency(&self) -> usize {
        (self.h1.len() - 1) / 2 + ((self.h2.len() - 1) / 2 + 2) * D1 + (SMOOTH + 2) * DEC
    }

    /// "valid" FIR output number `i` of z = tail ++ x: sum_k h[k] z[i + L - 1 - k].
    fn fir_at(h: &[f64], tail: &[Complex64], x: &[Complex64], i: usize) -> Complex64 {
        let l = h.len();
        let mut acc = Complex64::new(0.0, 0.0);
        for (k, &hk) in h.iter().enumerate() {
            let zi = i + l - 1 - k;
            let z = if zi < tail.len() { tail[zi] } else { x[zi - tail.len()] };
            acc += z * hk;
        }
        acc
    }

    fn new_tail(tail: &[Complex64], x: &[Complex64]) -> Vec<Complex64> {
        let keep = tail.len();
        let mut z: Vec<Complex64> = tail.iter().chain(x.iter()).cloned().collect();
        z.drain(..z.len() - keep);
        z
    }

    pub fn process(&mut self, x: &[f64]) {
        let n0 = self.n;
        self.n += x.len();
        let pm: Vec<Complex64> = x.iter().enumerate().map(|(i, &v)| self.mix[(n0 + i) % self.mix.len()] * v).collect();
        // the 1 kHz-ish low-pass, only at the outputs kept (every D1-th input sample)
        let idx: Vec<usize> = (0..pm.len()).filter(|&j| (n0 + j) % D1 == 0).collect();
        let y: Vec<Complex64> = idx.iter().map(|&j| Self::fir_at(self.h1, &self.t1, &pm, j)).collect();
        self.t1 = Self::new_tail(&self.t1, &pm);
        if idx.is_empty() {
            return;
        }
        let m0 = self.m;
        self.m += y.len();
        let jj: Vec<usize> = (0..y.len()).filter(|&j| (m0 + j) % D2 == 0).collect();
        let v2: Vec<Complex64> = jj.iter().map(|&j| Self::fir_at(self.h2, &self.t2, &y, j)).collect();
        self.t2 = Self::new_tail(&self.t2, &y);
        let d1 = (self.h1.len() - 1) / 2;
        let d2 = (self.h2.len() - 1) / 2;
        for (&j, &v) in jj.iter().zip(&v2) {
            let t = ((m0 + j) as f64 - d2 as f64) * D1 as f64 - d1 as f64;
            let mut d = self.raw_d.last().cloned().unwrap_or(0.0);
            let a = v.norm();
            self.m1 += CV_ALPHA * (a - self.m1);
            self.m2 += CV_ALPHA * (a * a - self.m2);
            let strong = self.m2 > 1e-9 && self.m2 / (self.m1 * self.m1).max(1e-30) - 1.0 < STEADY;
            if let Some(last) = self.last {
                if v.norm() > 0.0 && last.norm() > 0.0 {
                    let step = v * last.conj();
                    self.gate += (step / step.norm() - self.gate) * GATE_ALPHA;
                    let ok = strong && self.gate.norm() > GATE;
                    self.run = if ok { self.run + 1 } else { 0 };
                    let inc = -step.im.atan2(step.re) / (2.0 * PI * self.hz) * FS;
                    if !ok {
                        self.pending.clear();
                    } else if self.run < CONFIRM {
                        self.pending.push(inc);
                    } else {
                        if !self.pending.is_empty() {
                            // the pilot's first ms, added afterwards to the values still
                            // in the smoothing window
                            let mut back = Vec::with_capacity(self.pending.len());
                            let mut acc = 0.0;
                            for &p in &self.pending {
                                acc += p;
                                back.push(acc);
                            }
                            let n = back.len().min(self.raw_d.len());
                            let (lr, lb) = (self.raw_d.len(), back.len());
                            for q in 0..n {
                                self.raw_d[lr - n + q] += back[lb - n + q];
                            }
                            d = self.raw_d.last().cloned().unwrap_or(0.0);
                            self.pending.clear();
                        }
                        self.active = true;
                        d += inc;
                    }
                }
            }
            self.last = Some(v);
            self.raw_t.push(t);
            self.raw_d.push(d);
            if self.raw_d.len() == 2 * SMOOTH + 1 {
                self.dt.push(self.raw_t[SMOOTH]);
                self.dd.push(PILOT_SMOOTH_W.iter().zip(&self.raw_d).map(|(w, d)| w * d).sum());
                self.raw_t.remove(0);
                self.raw_d.remove(0);
            }
        }
    }

    /// Drop track values the consumer no longer needs (it has read up to t).
    pub fn forget_before(&mut self, t: f64) {
        let k = self.dt.partition_point(|&v| v < t) as i64 - 2;
        if k > 100 {
            self.dt.drain(..k as usize);
            self.dd.drain(..k as usize);
        }
    }
}

/// np.interp(x, xp, fp), xp increasing, clamped at the ends.
pub fn interp(x: f64, xp: &[f64], fp: &[f64]) -> f64 {
    if x <= xp[0] {
        return fp[0];
    }
    if x >= xp[xp.len() - 1] {
        return fp[fp.len() - 1];
    }
    let i = xp.partition_point(|&v| v <= x) - 1;
    fp[i] + (fp[i + 1] - fp[i]) * (x - xp[i]) / (xp[i + 1] - xp[i])
}

/// Audio in pieces -> the same audio with the pilot's time warp undone (Python Dewarper).
pub struct Dewarper {
    pub tracker: PilotTracker,
    x: Vec<f64>,
    base: i64,
    s: i64,
}

impl Dewarper {
    pub fn new(hz: f64) -> Dewarper {
        Dewarper { tracker: PilotTracker::new(hz, false), x: vec![], base: 0, s: 0 }
    }

    pub fn process(&mut self, x: &[f64]) -> Vec<f64> {
        if x.is_empty() {
            return vec![];
        }
        self.tracker.process(x);
        self.x.extend_from_slice(x);
        let (dt, dd) = (&self.tracker.dt, &self.tracker.dd);
        let x_end = self.base + self.x.len() as i64 - 1;
        let tail_max = dd[dd.len().saturating_sub(200)..].iter().map(|v| v.abs()).fold(0.0, f64::max);
        let lim = (*dt.last().unwrap()).min(x_end as f64 - tail_max - HALF as f64 - 1.0);
        let s_end = lim.trunc() as i64; // Python int(): toward zero
        if s_end < self.s {
            return vec![];
        }
        let s: Vec<i64> = (self.s..=s_end).collect();
        let (out, d_min) = if !self.tracker.active {
            (s.iter().map(|&i| self.x[(i - self.base) as usize]).collect(), 0.0)
        } else {
            let d: Vec<f64> = s.iter().map(|&i| interp(i as f64, dt, dd)).collect();
            let pos: Vec<f64> = s.iter().zip(&d).map(|(&i, &dv)| i as f64 + dv - self.base as f64).collect();
            let mut out = vec![0.0; s.len()];
            read_sinc(&self.x, &pos, &SINC_WIN, &mut out);
            (out, d.iter().cloned().fold(f64::INFINITY, f64::min))
        };
        self.s = s_end + 1;
        self.tracker.forget_before((self.s - 1) as f64);
        let drop = (self.s as f64 + d_min).floor() as i64 - HALF - 8 - self.base;
        if drop > 0 {
            self.x.drain(..drop as usize);
            self.base += drop;
        }
        out
    }

    pub fn flush(&mut self) -> Vec<f64> {
        let n = 2 * self.tracker.latency() + 4 * HALF as usize + 256;
        self.process(&vec![0.0; n])
    }
}

/// A whole recording, dewarped (same length). Without a pilot: unchanged.
pub fn dewarp(samples: &[f64], hz: f64) -> Vec<f64> {
    let mut d = Dewarper::new(hz);
    let mut out = d.process(samples);
    out.extend(d.flush());
    out.resize(samples.len(), 0.0);
    out
}
