//! The ultrasonic Doppler tone followed far below the level where its phase can be read step by step
//! (EXPERIMENT exp/slow-ofdm). `doppler::PilotTracker` reads the phase in a +-55 Hz filter: the tone is 11 dB
//! under the signal, so it slips below ~+12 dB of signal and every ultra modem fails there on a moving phone.
//!
//! A phone in a hand changes the tone's frequency smoothly. So: (1) the tone's band at 200 samples a second;
//! (2) the likeliest curve of its frequency through 75 ms spectra (Viterbi: strong bins, small steps), decided
//! LAG steps late; (3) the tone turned back by that curve stands nearly still: +-100 ms of it are averaged and the
//! angle left over is added; (4) where the curve is no stronger than noise makes it, the delay stands still.
//!
//! The delay comes ~1.1 s late: the receiver shows the ultrasonic band that much later. A tone that ends is seen at once
//! ([`ToneTracker::gone`]), and what needs no tone does not wait for it (ultra.rs).

use std::collections::VecDeque;
use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

use crate::signals::FS;
use crate::tables::{PILOT_H1, PILOT_H2_ULTRA};

/// 48 kHz -> 2 kHz -> 200 Hz
const D1: usize = 24;
const D2: usize = 10;
const RATE: f64 = FS / (D1 * D2) as f64;
/// a spectrum: WIN samples (75 ms), one every HOP (25 ms)
const WIN: usize = 15;
const HOP: usize = 5;
/// the frequencies tried: +-HALF_F steps of DF Hz (+-55 Hz = 1.1 m/s)
const HALF_F: i64 = 22;
const NF: usize = 2 * HALF_F as usize + 1;
const DF: f64 = 2.5;
/// a step of the curve: at most REACH bins; its cost per (Hz)^2 (a swing of 5 cm at 1 Hz: up to 2.7 Hz a step)
const REACH: i64 = 4;
const STEP_COST: f64 = 0.5 / (3.0 * 3.0);
/// a weak wish for a phone that stands still
const FAR_COST: f64 = 0.5 / (30.0 * 30.0) / 3.0;
/// the curve is decided this many steps late (0.5 s)
const LAG: usize = 20;
/// the tone's strength over the noise, averaged over +-GATE steps, to be believed
const GATE: usize = 10;
const GATE_ON: f64 = 4.5;
/// the angle left over: a Hann window of +-SMOOTH samples (100 ms)
const SMOOTH: usize = 20;
/// ... and of +-WIDE (300 ms) while the two agree within their noise: a phone that stands still is not shaken by
/// the tone's noise (0.25-0.35 dB of ultra-room-qpsk)
const WIDE: usize = 60;
/// The tone is gone: the likeliest frequency's strength over the last GONE spectra (150 ms) against the BEFORE ones before
/// them (0.6 s): it was a tone (over WAS times the noise; noise alone is 1 to 3), and is under STILL of that and near the noise.
const GONE: usize = 6;
const BEFORE: usize = 24;
const WAS: f64 = 5.0;
const STILL: f64 = 0.3;
const NOISE: f64 = 3.5;

#[derive(Clone)]
struct Fir {
    h: &'static [f64],
    /// the last len(h) - 1 inputs, then the new ones
    z: Vec<Complex64>,
    /// inputs taken so far
    n: usize,
    every: usize,
}

impl Fir {
    fn new(h: &'static [f64], every: usize) -> Fir {
        Fir { h, z: vec![Complex64::new(0.0, 0.0); h.len() - 1], n: 0, every }
    }

    /// The outputs at every `every`-th input (the filter is symmetric: no turning round).
    fn run(&mut self, x: impl Iterator<Item = Complex64>) -> Vec<Complex64> {
        self.z.extend(x);
        let l = self.h.len();
        let new = self.z.len() + 1 - l;
        let first = (self.every - self.n % self.every) % self.every;
        let out = (first..new).step_by(self.every)
            .map(|i| self.h.iter().zip(&self.z[i..i + l]).map(|(&h, &z)| z * h).sum()).collect();
        self.n += new;
        self.z.drain(..new);
        out
    }

    fn delay(&self) -> usize {
        (self.h.len() - 1) / 2
    }
}

#[derive(Clone)]
pub struct ToneTracker {
    hz: f64,
    mix: Vec<Complex64>,
    n: usize,
    f1: Fir,
    f2: Fir,
    /// the tone's band, 200 Hz; u[0] is sample `u0`
    u: VecDeque<Complex64>,
    u0: usize,
    /// spectra made
    steps: usize,
    noise: f64,
    /// the last spectra's own noise
    lately: VecDeque<f64>,
    score: Vec<f64>,
    /// the likeliest frequency's strength over the noise in the last spectra
    seen: VecDeque<f64>,
    /// per step not decided yet: where each bin came from, and its strength over the noise
    back: VecDeque<(Vec<u8>, Vec<f64>)>,
    /// decided: (Hz, strength) of steps from `path0` on
    path: VecDeque<(f64, f64)>,
    path0: usize,
    /// the turn of the curve at samples from `turn0` on, and the tone's strength there
    turn: VecDeque<(f64, f64)>,
    turn0: usize,
    turned: f64,
    left: f64,
    /// how far the two windows' angles are apart, squared, in units of noise, over ~0.3 s
    apart: f64,
    before: Option<f64>,
    delay: f64,
    pub active: bool,
    on: bool,
    pub dt: Vec<f64>,
    pub dd: Vec<f64>,
}

impl ToneTracker {
    pub fn new(hz: f64) -> ToneTracker {
        // (17.2 kHz: 43 turns in 120 samples)
        let period = (1..).find(|&p| (hz * p as f64 / FS).fract() == 0.0).unwrap();
        ToneTracker {
            hz,
            mix: (0..period).map(|i| Complex64::from_polar(1.0, -2.0 * PI * hz * i as f64 / FS)).collect(),
            n: 0, f1: Fir::new(&PILOT_H1, D1), f2: Fir::new(&PILOT_H2_ULTRA, D2),
            u: VecDeque::new(), u0: 0, steps: 0, noise: 0.0, lately: VecDeque::new(), score: vec![0.0; NF], seen: VecDeque::new(), back: VecDeque::new(),
            path: VecDeque::new(), path0: 0, turn: VecDeque::new(), turn0: 0, turned: 0.0, left: 0.0, apart: 9.0, before: None, delay: 0.0,
            active: false, on: false, dt: vec![-1e9], dd: vec![0.0],
        }
    }

    /// The tone is believed now.
    pub fn locked(&self) -> bool {
        self.on
    }

    /// The tone was there until now and is not any more. (Seen for signals from about -4 dB; a weaker one's end is not told
    /// from the noise.)
    pub fn gone(&self) -> bool {
        if self.seen.len() < GONE + BEFORE { return false; }
        let mean = |r: std::ops::Range<usize>| { let n = r.len() as f64; self.seen.range(r).sum::<f64>() / n };
        let (before, now) = (mean(0..BEFORE), mean(BEFORE..BEFORE + GONE));
        before > WAS && now < STILL * before && now < NOISE
    }

    /// Input samples from an input sample to the delay at it.
    pub fn latency(&self) -> usize {
        self.f1.delay() + self.f2.delay() * D1 + ((LAG + GATE + 2) * HOP + WIN + WIDE + 2) * D1 * D2
    }

    pub fn process(&mut self, x: &[f64]) {
        let (n0, p) = (self.n, self.mix.len());
        self.n += x.len();
        let mix = &self.mix;
        // (a damaged file's NaN, infinity or 1e300 would stay in the noise and in the delay for good: no sound instead)
        let y = self.f1.run(x.iter().enumerate().map(|(i, &v)| mix[(n0 + i) % p] * if v.abs() < 1e3 { v } else { 0.0 }));
        let v = self.f2.run(y.into_iter());
        self.u.extend(v);
        while self.u0 + self.u.len() >= self.steps * HOP + WIN {
            self.spectrum();
        }
        self.follow();
    }

    /// One more spectrum: the best way to every frequency.
    fn spectrum(&mut self) {
        let a = self.steps * HOP - self.u0;
        let p: Vec<f64> = (0..NF).map(|i| {
            let w = Complex64::from_polar(1.0, -2.0 * PI * (i as i64 - HALF_F) as f64 * DF / RATE);
            let mut t = Complex64::new(1.0, 0.0);
            let mut s = Complex64::new(0.0, 0.0);
            for v in self.u.range(a..a + WIN) {
                s += v * t;
                t *= w;
            }
            s.norm_sqr()
        }).collect();
        // the noise: the middle one of the bins (ln 2 of its mean), over ~1 s
        let mut q = p.clone();
        q.sort_by(f64::total_cmp);
        let now = q[NF / 2] / std::f64::consts::LN_2;
        self.noise = if self.steps == 0 || self.noise == 0.0 { now } else { self.noise + (now - self.noise) / 40.0_f64.min(self.steps as f64 + 1.0) };
        // a noise that jumps up (silence, then any sound: +60 dB) is no tone: no bin counts for more than against
        // half of its own spectrum's noise, and the average follows once 4 spectra (150 ms) agree
        self.lately.push_back(now);
        if self.lately.len() > 4 { self.lately.pop_front(); }
        let least = self.lately.iter().cloned().fold(f64::INFINITY, f64::min);
        if self.lately.len() == 4 && least > 2.0 * self.noise { self.noise = least; }
        let level = self.noise.max(now / 2.0).max(1e-30);
        let z: Vec<f64> = p.iter().map(|v| v / level).collect();
        let mut from = vec![0u8; NF];
        let mut score = vec![0.0; NF];
        for i in 0..NF as i64 {
            let (mut best, mut b) = (f64::NEG_INFINITY, 0);
            for j in (i - REACH).max(0)..=(i + REACH).min(NF as i64 - 1) {
                let s = self.score[j as usize] - STEP_COST * ((i - j) as f64 * DF).powi(2);
                if s > best {
                    (best, b) = (s, j);
                }
            }
            from[i as usize] = b as u8;
            // (three spectra share each sample: a third of the logarithm's worth each)
            score[i as usize] = best + z[i as usize] / 3.0 - FAR_COST * ((i - HALF_F) as f64 * DF).powi(2);
        }
        let top = score.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        self.score = score.iter().map(|s| s - top).collect();
        let i = (0..NF).max_by(|&a, &b| self.score[a].total_cmp(&self.score[b])).unwrap();
        self.seen.push_back(z[i]);
        if self.seen.len() > GONE + BEFORE { self.seen.pop_front(); }
        self.back.push_back((from, z));
        self.steps += 1;
        if self.back.len() > LAG {
            let mut i = (0..NF).max_by(|&a, &b| self.score[a].total_cmp(&self.score[b])).unwrap();
            for (from, _) in self.back.range(1..).rev() {
                i = from[i] as usize;
            }
            let (_, z) = self.back.pop_front().unwrap();
            // between the bins: the top of a parabola through three
            let mut f = i as f64;
            if i > 0 && i < NF - 1 {
                let (l, m, r) = (z[i - 1].sqrt(), z[i].sqrt(), z[i + 1].sqrt());
                let c = l - 2.0 * m + r;
                if c < 0.0 { f += (0.5 * (l - r) / c).clamp(-0.5, 0.5); }
            }
            self.path.push_back(((f - HALF_F as f64) * DF, z[i]));
        }
    }

    /// The decided curve -> its turn at every sample -> the angle left over -> the delay.
    fn follow(&mut self) {
        // sample k lies between the middles of two spectra
        loop {
            let k = self.turn0 + self.turn.len();
            let at = (k as f64 - (WIN / 2) as f64) / HOP as f64;
            let j = at.floor().max(0.0) as usize;
            if j + 1 + GATE >= self.path0 + self.path.len() { break; }
            let get = |s: usize| self.path[s - self.path0];
            let u = (at - j as f64).clamp(0.0, 1.0);
            let hz = get(j).0 * (1.0 - u) + get(j + 1).0 * u;
            let (a, b) = (j.saturating_sub(GATE).max(self.path0), j + 1 + GATE);
            let strength = (a..b).map(|s| get(s).1).sum::<f64>() / (b - a) as f64;
            self.turned += 2.0 * PI * hz / RATE;
            self.turn.push_back((self.turned, strength));
            while self.path0 + GATE < j { self.path.pop_front(); self.path0 += 1; }
        }
        // the middle of the averaging windows
        while self.turn.len() > 2 * WIDE {
            let k = self.turn0 + WIDE;
            let sum = |half: usize, line: &dyn Fn(usize) -> f64| -> Complex64 {
                (0..=2 * half).map(|i| {
                    let w = 0.5 - 0.5 * (2.0 * PI * (i + 1) as f64 / (2 * half + 2) as f64).cos();
                    let a = WIDE - half + i;
                    self.u[self.turn0 + a - self.u0] * Complex64::from_polar(w, -line(a))
                }).sum()
            };
            let (turn, strength) = self.turn[WIDE];
            // the wide one along a straight line, not the curve: the curve shakes with the noise too
            let slope = self.turn.iter().take(2 * WIDE + 1).enumerate().map(|(i, v)| (i as f64 - WIDE as f64) * v.0).sum::<f64>()
                / (WIDE * (WIDE + 1) * (2 * WIDE + 1)) as f64 * 3.0;
            let short = sum(SMOOTH, &|i| self.turn[i].0);
            let wide = sum(WIDE, &|i| turn + slope * (i as f64 - WIDE as f64));
            let more = (wide * short.conj()).arg();
            // the short one's variance: 1 / (2 snr n), snr = strength / WIN a sample, n = 27 samples' worth in the window
            let far = more * more * 2.0 * 27.0 * strength / WIN as f64;
            self.apart += (far - self.apart) / 60.0;
            // (0.7 is noise alone; 4 is a single large step away)
            let share = (2.0 - self.apart.max(far / 4.0)).clamp(0.0, 1.0);
            let mut angle = short.arg() + more * share;
            angle += ((self.left - angle) / (2.0 * PI)).round() * 2.0 * PI;
            self.left = angle;
            let phase = turn + angle;
            self.on = strength > GATE_ON;
            if let (true, Some(b)) = (self.on, self.before) {
                self.active = true;
                self.delay -= (phase - b) / (2.0 * PI * self.hz) * FS;
            }
            self.before = Some(phase);
            // sample k of the tone's band is this input sample
            let t = ((k * D2) as f64 - self.f2.delay() as f64) * D1 as f64 - self.f1.delay() as f64;
            self.dt.push(t);
            self.dd.push(self.delay);
            self.turn.pop_front();
            self.turn0 += 1;
        }
        let keep = self.turn0.min(self.steps * HOP);
        while self.u0 < keep && self.u.len() > 1 { self.u.pop_front(); self.u0 += 1; }
    }

    /// Drop delays the consumer no longer needs (it has read up to t).
    pub fn forget_before(&mut self, t: f64) {
        let k = self.dt.partition_point(|&v| v < t) as i64 - 2;
        if k > 100 {
            self.dt.drain(..k as usize);
            self.dd.drain(..k as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;
    use crate::doppler::interp;
    use crate::signals::{PILOT_AMPLITUDE, ULTRA_PILOT_HZ};

    /// The tone of a phone swinging +-5 cm at 1 Hz, the signal at `db` (3 kHz; the tone is 11 dB under it): the
    /// largest error of the delay after 2 s, in turns of the tone, its slow drift left out.
    fn worst(db: f64, piece: usize) -> f64 {
        let n = 8 * FS as usize;
        let d = |t: f64| 0.05 / 343.0 * FS * (2.0 * PI * t).sin();
        let power = PILOT_AMPLITUDE * PILOT_AMPLITUDE / 2.0 * 10f64.powf(1.1);
        let sigma = (power * FS / 2.0 / 3000.0 / 10f64.powf(db / 10.0)).sqrt();
        let mut r = Rng::new(5);
        let x: Vec<f64> = (0..n).map(|i| PILOT_AMPLITUDE * (2.0 * PI * ULTRA_PILOT_HZ * (i as f64 - d(i as f64 / FS)) / FS).cos() + sigma * r.normal()).collect();
        let mut tr = ToneTracker::new(ULTRA_PILOT_HZ);
        for c in x.chunks(piece) { tr.process(c); }
        let e: Vec<f64> = (0..400).map(|k| { let t = 2.0 + k as f64 * 0.01; interp(t * FS, &tr.dt, &tr.dd) - d(t) }).collect();
        let mean = e.iter().sum::<f64>() / e.len() as f64;
        e.iter().map(|v| (v - mean).abs()).fold(0.0, f64::max) * ULTRA_PILOT_HZ / FS
    }

    /// NaN, infinities and 1e300 among the samples (fuzz, "wild"): the tone is found again after them.
    #[test]
    fn samples_that_are_no_sound() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
            let mut x: Vec<f64> = (0..8 * FS as usize).map(|i| PILOT_AMPLITUDE * (2.0 * PI * ULTRA_PILOT_HZ * i as f64 / FS).cos()).collect();
            x[100_000..101_000].fill(bad);
            x[150_000] = bad;
            let mut t = ToneTracker::new(ULTRA_PILOT_HZ);
            for c in x.chunks(4_800) { t.process(c); }
            assert!(t.locked() && t.dd.iter().all(|d| d.abs() < 100.0), "{bad}: {:?}", t.dd.last());
        }
    }

    /// Silence, then noise 30-90 dB louder, then quieter again: never a tone.
    #[test]
    fn a_jump_of_the_noise_is_no_tone() {
        let mut r = Rng::new(17);
        for loud in [1e-3, 1e-1, 1.0] {
            let mut t = ToneTracker::new(crate::signals::ULTRA_PILOT_HZ);
            for level in [3e-5, loud, 3e-5, loud] {
                for _ in 0..40 {
                    let x: Vec<f64> = (0..4_800).map(|_| level * r.normal()).collect();
                    t.process(&x);
                    assert!(!t.locked(), "noise from 3e-5 to {loud}, at {level}");
                }
            }
        }
    }

    /// The error in turns after 3 s (rms, worst), its mean left out: a phone swinging `cm` at 1 Hz.
    #[test]
    #[ignore = "a measurement"]
    fn errors() {
        for cm in [0.0, 1.0, 5.0] {
            for db in [20.0, 5.0, 2.0, 0.0, -3.0] {
                let (mut sq, mut top, mut n) = (0.0f64, 0.0f64, 0);
                for seed in 0..6 {
                    let d = |t: f64| cm / 100.0 / 343.0 * FS * (2.0 * PI * t).sin();
                    let power = PILOT_AMPLITUDE * PILOT_AMPLITUDE / 2.0 * 10f64.powf(1.1);
                    let sigma = (power * FS / 2.0 / 3000.0 / 10f64.powf(db / 10.0)).sqrt();
                    let mut r = Rng::new(50 + seed);
                    let x: Vec<f64> = (0..10 * FS as usize).map(|i| PILOT_AMPLITUDE * (2.0 * PI * ULTRA_PILOT_HZ * (i as f64 - d(i as f64 / FS)) / FS).cos() + sigma * r.normal()).collect();
                    let mut tr = ToneTracker::new(ULTRA_PILOT_HZ);
                    for c in x.chunks(9600) { tr.process(c); }
                    let e: Vec<f64> = (0..500).map(|k| { let t = 3.0 + k as f64 * 0.01; (interp(t * FS, &tr.dt, &tr.dd) - d(t)) * ULTRA_PILOT_HZ / FS }).collect();
                    let mean = e.iter().sum::<f64>() / e.len() as f64;
                    sq += e.iter().map(|v| (v - mean).powi(2)).sum::<f64>();
                    top = e.iter().map(|v| (v - mean).abs()).fold(top, f64::max);
                    n += e.len();
                }
                println!("{cm} cm {db} dB: rms {:.3} worst {top:.3}", (sq / n as f64).sqrt());
            }
        }
    }

    #[test]
    fn a_swinging_phone_is_followed_below_zero_db() {
        for db in [20.0, 5.0, 0.0, -3.0] {
            let e = worst(db, 4800);
            println!("{db} dB: {e:.3} turns");
            assert!(e < 0.2, "{db} dB: {e:.2} turns of the tone");
        }
        assert_eq!(worst(5.0, 4800), worst(5.0, 777), "the pieces' size must not matter");
    }
}
