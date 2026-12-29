//! Doppler pilot tracking and dewarping (PROTOCOL 14, DESIGN E16).
//!
//! PilotTracker follows the phase of a steady pilot tone (air: 7 kHz in the carrier notch)
//! and turns it into the path's delay track D(t); Dewarper reads the audio at t = s + D(s)
//! so the receiver sees a still phone. Both work on pieces of any size and give the same
//! samples as the whole recording at once.
//!
//! Same steps as the reference. One saving that does not change a number: the reference
//! filters every 48 kHz sample and then keeps every 24th; here only the kept ones are
//! computed (the same sums).

use std::collections::VecDeque;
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
/// Holes (DESIGN E31): while the pilot is followed, a drop below HOLE_IN x its level (into
/// a hole; out of it above HOLE_OUT x) is coasted on the mean step instead of measured
/// (its phase is noise), then bridged: the turn measured across the hole, taken nearest
/// to the predicted one. A hole longer than HOLE_MAX steps (1 ms) is a new level or a
/// fade: that level is taken, bridged if the pilot is above HOLE_FLOOR x the old level.
const HOLE_IN: f64 = 0.7;
const HOLE_OUT: f64 = 0.85;
const HOLE_MAX: usize = 50;
const HOLE_FLOOR: f64 = 0.3;
/// the level and the mean step: averaged over ~50 steps while the pilot is followed
const LEVEL_ALPHA: f64 = 0.02;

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
    /// the delay stands still: the tone followed is no transmission's pilot (Dewarper::stand_still)
    held: bool,
    /// when the delay last changed
    moved: f64,
    /// the gate has opened at least once
    pub active: bool,
    /// the pilot's level and the mean step (samples per step) while it is followed
    level: f64,
    mean_inc: f64,
    /// in a hole: the last value before it, the steps since, the delay coasted meanwhile
    hole: Option<(Complex64, usize, f64)>,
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
            m1: 0.0, m2: 0.0, raw_t: vec![], raw_d: vec![], dt: vec![-1e9], dd: vec![0.0], held: false, moved: -1e9, active: false,
            level: 0.0, mean_inc: 0.0, hole: None,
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
            if self.active && self.run >= CONFIRM {
                let low = a < if self.hole.is_some() { HOLE_OUT } else { HOLE_IN } * self.level;
                let too_long = self.hole.is_some_and(|h| h.1 >= HOLE_MAX);
                if low && !too_long {
                    let h = self.hole.get_or_insert((self.last.unwrap_or(v), 0, 0.0));
                    h.1 += 1;
                    h.2 += self.mean_inc;
                    d += self.mean_inc;
                    self.push(t, d);
                    continue;
                }
                if too_long {
                    if a < HOLE_FLOOR * self.level {
                        self.hole = None;       // no bridge: go on from here
                        self.last = Some(v);
                    }
                    self.level = a;
                }
                if let Some((before, steps, coasted)) = self.hole.take() {
                    // the turn across the hole, the nearest to steps + 1 mean steps
                    let pred = -self.mean_inc * (steps + 1) as f64 * 2.0 * PI * self.hz / FS;
                    let turn = v * before.conj();
                    let mut dphi = turn.im.atan2(turn.re) - pred;
                    dphi -= (dphi / (2.0 * PI)).round() * 2.0 * PI;
                    d += -(pred + dphi) / (2.0 * PI * self.hz) * FS - coasted;
                    self.last = Some(v);
                    self.push(t, d);
                    continue;
                }
            }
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
                        if self.held {
                            self.pending.clear();
                        }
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
                        self.mean_inc += LEVEL_ALPHA * (inc - self.mean_inc);
                        self.level += LEVEL_ALPHA * (a - self.level);
                    }
                }
            }
            self.last = Some(v);
            self.push(t, d);
        }
    }

    /// One raw track value; the smoothed one for the middle of the window.
    fn push(&mut self, t: f64, d: f64) {
        let before = self.raw_d.last().copied().unwrap_or(0.0);
        let d = if self.held { before } else { d };
        if d != before {
            self.moved = t;
        }
        self.raw_t.push(t);
        self.raw_d.push(d);
        if self.raw_d.len() == 2 * SMOOTH + 1 {
            self.dt.push(self.raw_t[SMOOTH]);
            self.dd.push(PILOT_SMOOTH_W.iter().zip(&self.raw_d).map(|(w, d)| w * d).sum());
            self.raw_t.remove(0);
            self.raw_d.remove(0);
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

/// Audio in pieces -> the same audio with the pilot's time warp undone.
pub struct Dewarper {
    pub tracker: PilotTracker,
    x: Vec<f64>,
    base: i64,
    s: i64,
    /// (output sample, its delay) every TRACK_STEP samples: what [`Dewarper::again`] needs. The
    /// owner drops what is behind the audio it keeps (`forget_track`).
    track: VecDeque<(i64, f64)>,
}

/// A point of the kept track every 10 ms: a hand moves a phone at a few Hz.
const TRACK_STEP: i64 = 480;
/// A track nearer than this to a straight line, in samples, is one: 1/7 of a turn at 18 kHz is 0.4, and
/// a phone lying still is within 0.1.
pub const STRAIGHT: f64 = 0.1;

/// The audio with the pilot tone at `hz` (whole periods in 1 ms) made as loud everywhere as it is in the middle: somebody
/// turned the volume while it played (DECISIONS B49). None: it changes by less than LEVEL_CHANGE, or there is no tone.
pub fn even_level(x: &[f64], hz: f64) -> Option<Vec<f64>> {
    const MS: usize = 48;
    // the tone's level each ms, over 100 ms (a Hann window): the nearest carriers are outside of its +-20 Hz
    let turn: Vec<Complex64> = (0..MS).map(|i| Complex64::from_polar(1.0, -2.0 * PI * hz * i as f64 / FS)).collect();
    let tone: Vec<Complex64> = x.chunks_exact(MS).map(|c| c.iter().zip(&turn).map(|(&v, t)| t * v).sum()).collect();
    let half = 50usize;
    if tone.len() < 4 * half {
        return None;
    }
    let win: Vec<f64> = (0..=2 * half).map(|i| 0.5 - 0.5 * (PI * i as f64 / half as f64).cos()).collect();
    let level: Vec<f64> = tone.windows(2 * half + 1)
        .map(|t| t.iter().zip(&win).map(|(t, w)| t * *w).sum::<Complex64>().norm()).collect();
    let mut sorted = level.clone();
    sorted.sort_by(f64::total_cmp);
    let (least, middle, most) = (sorted[0], sorted[sorted.len() / 2], sorted[sorted.len() - 1]);
    if middle <= 0.0 || most < LEVEL_CHANGE * least.max(1e-12) {
        return None;
    }
    let gain: Vec<f64> = level.iter().map(|l| (middle / l.max(1e-12)).clamp(0.25, 4.0)).collect();
    Some(x.iter().enumerate().map(|(i, v)| {
        let at = ((i as f64 / MS as f64) - 0.5 - half as f64).clamp(0.0, (gain.len() - 1) as f64);
        let k = (at as usize).min(gain.len() - 2);
        v * (gain[k] + (gain[k + 1] - gain[k]) * (at - k as f64))
    }).collect())
}

/// 0.5 dB: less than this between the loudest and the quietest is no change of volume.
const LEVEL_CHANGE: f64 = 1.06;

/// A stretch of a [`Dewarper`]'s output that can be read once more from the input, with another
/// delay (DECISIONS B36).
pub struct Again {
    /// the input there; output sample `s` with the delay d is x[s + d - base]
    x: Vec<f64>,
    base: i64,
    track: Vec<(i64, f64)>,
    /// a track nearer to a straight line than this is one (STRAIGHT)
    straight: f64,
}

impl Again {
    /// The output samples `from..to` with the delay a straight line, the nearest to the track there (a small
    /// movement is not followed), or with one delay, the line's middle (`still`: the line's slope is as
    /// wrong as the track where that slipped by whole turns). None: the track is straight itself (the
    /// samples would be nearly the same), or not known there.
    pub fn read(&self, from: i64, to: i64, still: bool) -> Option<Vec<f64>> {
        let (at, slope) = straight_line(&self.track, from, to, self.straight)?;
        let (at, slope) = if still { (at + slope * (to - from) as f64 / 2.0, 0.0) } else { (at, slope) };
        let pos: Vec<f64> = (from..to).map(|s| s as f64 + at + slope * (s - from) as f64 - self.base as f64).collect();
        if pos[0] < HALF as f64 || *pos.last()? > (self.x.len() as i64 - HALF - 1) as f64 {
            return None;
        }
        let mut out = vec![0.0; pos.len()];
        read_sinc(&self.x, &pos, &SINC_WIN, &mut out);
        Some(out)
    }

    /// Output samples counted from `zero` on from now on.
    pub fn count_from(&mut self, zero: i64) {
        self.base -= zero;
        self.track.iter_mut().for_each(|p| p.0 -= zero);
    }
}

/// The least-squares line through the track's points in `from..to`: (the delay at `from`, its slope); None:
/// fewer than 3 points, or none of them further than `straight` from the line.
fn straight_line(track: &[(i64, f64)], from: i64, to: i64, straight: f64) -> Option<(f64, f64)> {
    let p: Vec<(f64, f64)> = track.iter().filter(|p| (from..to).contains(&p.0)).map(|p| ((p.0 - from) as f64, p.1)).collect();
    if p.len() < 3 {
        return None;
    }
    let n = p.len() as f64;
    let (mx, my) = (p.iter().map(|p| p.0).sum::<f64>() / n, p.iter().map(|p| p.1).sum::<f64>() / n);
    let slope = p.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / p.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
    let at = my - slope * mx;
    p.iter().any(|p| (p.1 - at - slope * p.0).abs() > straight).then_some((at, slope))
}

impl Dewarper {
    pub fn new(hz: f64) -> Dewarper {
        Dewarper { tracker: PilotTracker::new(hz, false), x: vec![], base: 0, s: 0, track: VecDeque::new() }
    }

    /// The track before output sample `s` is no longer needed.
    pub fn forget_track(&mut self, s: i64) {
        while self.track.front().is_some_and(|p| p.0 < s) {
            self.track.pop_front();
        }
    }

    /// The output stretches `spans`, to be read again with a straight delay; None when it is straight in
    /// all of them (to within `straight` samples), or the input is not kept any more. `read(a, n)` = the n input samples from a on.
    pub fn again(&self, spans: &[(i64, i64)], straight: f64, read: impl FnOnce(i64, usize) -> Option<Vec<f64>>) -> Option<Again> {
        let (from, to) = (spans.iter().map(|s| s.0).min()?, spans.iter().map(|s| s.1).max()?);
        let track: Vec<(i64, f64)> = self.track.iter().copied().filter(|p| (from..to).contains(&p.0)).collect();
        if !spans.iter().any(|s| straight_line(&track, s.0, s.1, straight).is_some()) {
            return None;
        }
        let (low, high) = track.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        // (a straight line leaves the track's own range by less than that range)
        let room = (high - low).ceil() as i64 + 2 * HALF;
        let base = from + low.floor() as i64 - room;
        let x = read(base, usize::try_from(to + high.ceil() as i64 + room - base).ok()?)?;
        Some(Again { x, base, track, straight })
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
        let s_end = lim.trunc() as i64; // toward zero
        if s_end < self.s {
            return vec![];
        }
        let s: Vec<i64> = (self.s..=s_end).collect();
        let (out, d_min) = if !self.tracker.active {
            (s.iter().map(|&i| self.x[(i - self.base) as usize]).collect(), 0.0)
        } else {
            let d: Vec<f64> = s.iter().map(|&i| interp(i as f64, dt, dd)).collect();
            self.track.extend(s.iter().zip(&d).filter(|p| p.0 % TRACK_STEP == 0).map(|(&i, &d)| (i, d)));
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

    /// The delay stands still (`on`), or follows the tone again from where it stood. For a tone that is
    /// not the transmission's: a modem without a pilot is received (narrow, room, fsk4), and something
    /// steady sounds near 7 kHz. Its frequency is not exactly the pilot's, so following it stretches the
    /// whole band: 30 Hz off = 4300 ppm (DECISIONS B28).
    pub fn stand_still(&mut self, on: bool) {
        self.tracker.held = on;
    }

    pub fn stands_still(&self) -> bool {
        self.tracker.held
    }

    /// A tone is followed, and it has moved the delay after output sample `s`.
    pub fn moved_after(&self, s: i64) -> bool {
        self.tracker.locked() && self.tracker.moved > s as f64
    }

    /// The input sample of output sample `s`, by the delay now.
    pub fn input_of(&self, s: i64) -> i64 {
        s + self.tracker.raw_d.last().copied().unwrap_or(0.0).round() as i64
    }

    /// The output samples from `from` up to the last one given, once more, with the delay standing
    /// still at what it is now; it goes on standing. `read(a, n)` = the n input samples from a on; None
    /// (they are not kept any more): nothing changes.
    pub fn stand_still_from(&mut self, from: i64, read: impl FnOnce(i64, usize) -> Option<Vec<f64>>) -> Option<Vec<f64>> {
        let lead = HALF + 8; // (what `process` keeps before the sample it reads next)
        let base = self.input_of(from) - lead;
        let x = read(base, usize::try_from(self.tracker.n as i64 - base).ok()?)?;
        // (through the same interpolator as `process`: its gain at whole samples is 0.996, not 1)
        let pos: Vec<f64> = (0..self.s - from).map(|i| (lead + i) as f64).collect();
        let mut out = vec![0.0; pos.len()];
        read_sinc(&x, &pos, &SINC_WIN, &mut out);
        let d = (self.input_of(from) - from) as f64;
        let tr = &mut self.tracker;
        tr.held = true;
        tr.raw_d.fill(d);
        (tr.dt, tr.dd) = (vec![-1e9, *tr.dt.last().unwrap()], vec![d, d]);
        (self.base, self.x) = (base, x);
        while self.track.back().is_some_and(|p| p.0 >= from) {
            self.track.pop_back(); // (read with another delay now)
        }
        Some(out)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals::{AIR_PILOT_HZ, PILOT_AMPLITUDE};

    /// A tone 30 Hz beside the pilot stretches the band; made again from `from` on, the band is the
    /// input itself, shifted by a whole number of samples, and stays so in the next pieces.
    #[test]
    fn a_foreign_tone_no_longer_stretches() {
        let n = 4 * FS as usize;
        let x: Vec<f64> = (0..n).map(|i| 0.05 * (2.0 * PI * (AIR_PILOT_HZ + 30.0) * i as f64 / FS).cos()
                                        + 0.3 * (2.0 * PI * 440.0 * i as f64 / FS).sin()).collect();
        let (now, from) = (3 * FS as usize, 2 * FS as i64);
        let mut d = Dewarper::new(AIR_PILOT_HZ);
        let mut y: Vec<f64> = x[..now].chunks(4800).flat_map(|c| d.process(c)).collect();
        assert!(d.moved_after(from));
        assert!((d.input_of(0)).abs() > 300, "{} samples: the tone was not followed", d.input_of(0));
        // (not kept any more: nothing changes)
        assert!(d.stand_still_from(from, |_, _| None).is_none() && !d.stands_still());
        let again = d.stand_still_from(from, |a, n| Some(x[a as usize..a as usize + n].to_vec())).unwrap();
        assert_eq!(again.len(), y.len() - from as usize);
        y.truncate(from as usize);
        y.extend(again);
        y.extend(x[now..].chunks(4800).flat_map(|c| d.process(c)));
        let shift = d.input_of(0);
        assert!(y.len() > now + 24_000);
        for s in from as usize..y.len() {
            // (0.4 %: the interpolator's gain)
            assert!((y[s] - x[(s as i64 + shift) as usize]).abs() < 2e-3, "sample {s}");
        }
    }

    /// The pilot's phase swings, the band beside it does not (what echoes do to it): the band is made to swing. Read
    /// again it is the input itself; a pilot that stands is not read again.
    #[test]
    fn read_again_without_the_swing() {
        let secs = 4;
        let make = |swing: f64| -> Vec<f64> { (0..secs * FS as usize).map(|i| {
            let t = i as f64 / FS;
            PILOT_AMPLITUDE * (2.0 * PI * AIR_PILOT_HZ * t + swing * (2.0 * PI * 2.0 * t).sin()).cos() + 0.3 * (2.0 * PI * 3000.0 * t).sin()
        }).collect() };
        let (from, to) = (FS as i64, 3 * FS as i64);
        // how far `y`, that begins at the input's sample `from` + a constant, is from a pure 3 kHz tone
        let unlike = |y: &[f64]| {
            let turn = |i: usize| Complex64::from_polar(1.0, -2.0 * PI * 3000.0 * i as f64 / FS);
            let whole = y.iter().enumerate().map(|(i, v)| turn(i) * v).sum::<Complex64>() * 2.0 / y.len() as f64;
            1.0 - whole.norm() / 0.3
        };
        let x = make(1.5);
        let mut d = Dewarper::new(AIR_PILOT_HZ);
        let y: Vec<f64> = x.chunks(4800).flat_map(|c| d.process(c)).collect();
        assert!(unlike(&y[from as usize..to as usize]) > 0.02, "the band does not swing: {}", unlike(&y[from as usize..to as usize]));
        let read = |a: i64, n: usize| Some(x[a as usize..a as usize + n].to_vec());
        let mut again = d.again(&[(from, to)], STRAIGHT, read).unwrap();
        for still in [false, true] {
            let z = again.read(from, to, still).unwrap();
            assert_eq!(z.len() as i64, to - from);
            assert!(unlike(&z).abs() < 5e-3, "still {still}: {}", unlike(&z));
        }
        // counted from another sample it is the same audio
        let z = again.read(from, to, true).unwrap();
        again.count_from(1000);
        let shifted = again.read(from - 1000, to - 1000, true).unwrap();
        assert!(shifted.len() == z.len() && shifted.iter().zip(&z).all(|(a, b)| (a - b).abs() < 1e-9));
        // the audio is not kept any more, or the track is not
        assert!(d.again(&[(from, to)], STRAIGHT, |_, _| None).is_none());
        d.forget_track(to);
        assert!(d.again(&[(from, to)], STRAIGHT, read).is_none());
        // a pilot that stands: straight already
        let x = make(0.0);
        let mut d = Dewarper::new(AIR_PILOT_HZ);
        x.chunks(4800).for_each(|c| { d.process(c); });
        let read = |a: i64, n: usize| Some(x[a as usize..a as usize + n].to_vec());
        assert!(d.again(&[(from, to)], STRAIGHT, read).is_none());
        // ... but for the extreme modems never straight enough: the tracker's own tremble costs them codewords
        assert!(d.again(&[(from, to)], 0.0, read).unwrap().read(from, to, false).is_some());
    }

    /// The air pilot (15 dB in 3 kHz, the receiver's clock 30 ppm fast) muted for 20 ms
    /// once a second: the track stays on its straight line through the holes (HOLE_*:
    /// within 0.09 samples; without the hold it wandered up to 0.66 samples, DESIGN E31).
    #[test]
    fn the_track_holds_through_short_holes() {
        let secs = 12;
        let n = secs * FS as usize;
        let r = 1.0 + 30e-6;
        let noise_std = (PILOT_AMPLITUDE * PILOT_AMPLITUDE / 2.0 / 10f64.powf(1.5) * 8.0).sqrt();
        let mut rng: u64 = 12345;
        let mut u = move || { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; (rng >> 11) as f64 / (1u64 << 53) as f64 };
        let x: Vec<f64> = (0..n).map(|i| {
            let f = (i as f64 / FS).fract();
            let s = if f > 0.5 && f < 0.52 { 0.0 } else {
                PILOT_AMPLITUDE * (2.0 * PI * AIR_PILOT_HZ * i as f64 * r / FS).cos()
            };
            let (a, b) = (u().max(1e-300), u());
            s + noise_std * (-2.0 * a.ln()).sqrt() * (2.0 * PI * b).cos()
        }).collect();
        let mut tr = PilotTracker::new(AIR_PILOT_HZ, false);
        for c in x.chunks(4800) {
            tr.process(c);
        }
        let d_at = |t: f64| interp(t, &tr.dt, &tr.dd);
        let (t0, t1) = (0.2 * FS, 0.45 * FS);
        let slope = (d_at(t1) - d_at(t0)) / (t1 - t0);
        for k in 1..secs - 1 {
            let e0 = d_at((k as f64 + 0.45) * FS) - (d_at(t0) + slope * ((k as f64 + 0.45) * FS - t0));
            let mut q = (k as f64 + 0.3) * FS;
            while q < (k as f64 + 0.82) * FS {
                let e = d_at(q) - (d_at(t0) + slope * (q - t0)) - e0;
                assert!(e.abs() < 0.15, "hole {k}: the track {e:+.3} samples off its line");
                q += 24.0;
            }
        }
    }
}
