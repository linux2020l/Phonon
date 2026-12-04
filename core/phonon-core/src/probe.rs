//! The channel probe (roadmap snapshot 24; how it is used: HARDWARE_TESTS): a 12.8 s test signal that
//! measures a real audio path, and its analysis. Not part of the on-air protocol: a
//! measurement tool, now in the core so both apps can run the channel test.
//!
//! Probe layout (all at peak AMPLITUDE, seconds from the start of the file):
//!   0.0  1.0 s silence; 1.0 preamble A; 2.0 s silence (noise floor); exponential sweep
//!   100 -> 22000 Hz, 4 s; 1 s silence (the impulse response rings out); five 0.5 s
//!   1 kHz tones at -24 .. 0 dB; 0.5 s silence; preamble B; 1 s silence.
//! analyze() gives the frequency response, the noise floor, SNR and echo beyond the
//! prefix per profile band, the clock error, level linearity (AGC) and distortion.
//!
//! The analysis follows scipy's definitions (tukey / periodic hann windows, the Welch PSD,
//! FFT lengths of scipy.fft.next_fast_len: 11-smooth); the first Python version gave the
//! same numbers within float rounding on the saved probe recordings (until 2026-12-04, tag
//! python-reference-last).

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;
use rustfft::FftPlanner;

use crate::ofdm;
use crate::signals::{self, FS};
use crate::sync;
use crate::tx::AMPLITUDE;

pub const P_REF: f64 = AMPLITUDE * AMPLITUDE / 2.0;
pub const LEAD_S: f64 = 1.0;
pub const NOISE_S: f64 = 2.0;
pub const NOISE_SKIP_S: f64 = 0.5;
pub const SWEEP_S: f64 = 4.0;
pub const SWEEP_F: (f64, f64) = (100.0, 22000.0);
pub const LEGACY_SWEEP_F: (f64, f64) = (100.0, 16000.0);
pub const CANDIDATE_BANDS: [(&str, (f64, f64)); 4] = [
    ("15-18k", (15000.0, 18000.0)),
    ("18-20k", (18000.0, 20000.0)),
    ("20-21.3k", (20000.0, 21300.0)),
    ("wide20", (300.0, 20000.0)),
];
pub const RING_S: f64 = 1.0;
pub const STEP_S: f64 = 0.5;
pub const STEP_FREQ: f64 = 1000.0;
pub const STEPS_DB: [f64; 5] = [-24.0, -18.0, -12.0, -6.0, 0.0];
pub const GAP_S: f64 = 0.5;
pub const TAIL_S: f64 = 1.0;
pub const IR_S: f64 = 0.3;
pub const NFFT: usize = 9600;
const NOISE_REF_BW_HZ: f64 = 3000.0;
const ULTRA_ON_AIR_HZ: (f64, f64) = (400.0 + signals::ULTRA_SHIFT_HZ, 3400.0 + signals::ULTRA_SHIFT_HZ);
pub const PROFILE_NAMES: [&str; 4] = ["narrow", "room", "air", "ultra"];

/// (MODEM/FEC, probe band, lowest effective SNR it decoded at live, hardware run), fastest
/// first (probe.KNOWN_WORKING_DB). To be recalibrated from live results (ROADMAP 24.3).
pub const KNOWN_WORKING_DB: [(&str, &str, f64, u32); 6] = [
    ("room-16qam/ldpc", "room", 21.5, 7),
    ("room-16qam/ldpc23", "room", 21.5, 7),
    ("room-16qam/ldpc12", "room", 21.5, 6),
    ("room-qpsk", "room", 19.5, 5),
    ("narrow-qpsk/ldpc12", "narrow", 13.0, 6),
    ("fsk4", "narrow", 7.5, 2),
];

fn t_noise() -> f64 { sync::preamble_seconds() + NOISE_SKIP_S }
fn t_sweep() -> f64 { sync::preamble_seconds() + NOISE_S }
fn t_steps() -> f64 { t_sweep() + SWEEP_S + RING_S }
fn t_b() -> f64 { t_steps() + STEPS_DB.len() as f64 * STEP_S + GAP_S }

fn sec(t: f64) -> usize {
    (t * FS).round_ties_even() as usize
}

/// scipy.signal.windows.tukey(m, alpha) (symmetric).
pub fn tukey(m: usize, alpha: f64) -> Vec<f64> {
    if m <= 1 {
        return vec![1.0; m];
    }
    if alpha <= 0.0 {
        return vec![1.0; m];
    }
    let mm = (m - 1) as f64;
    let width = (alpha * mm / 2.0).floor() as usize;
    (0..m)
        .map(|n| {
            let nf = n as f64;
            if n <= width {
                0.5 * (1.0 + (PI * (-1.0 + 2.0 * nf / alpha / mm)).cos())
            } else if n >= m - width - 1 {
                0.5 * (1.0 + (PI * (-2.0 / alpha + 1.0 + 2.0 * nf / alpha / mm)).cos())
            } else {
                1.0
            }
        })
        .collect()
}

fn sweep(band: (f64, f64)) -> Vec<f64> {
    let (f1, f2) = band;
    let n = sec(SWEEP_S);
    let rate = (f2 / f1).ln() / SWEEP_S;
    let w = tukey(n, 0.01);
    (0..n)
        .map(|i| {
            let t = i as f64 / FS;
            AMPLITUDE * (2.0 * PI * f1 / rate * ((rate * t).exp() - 1.0)).sin() * w[i]
        })
        .collect()
}

fn tone(amp: f64) -> Vec<f64> {
    let n = sec(STEP_S);
    let w = tukey(n, 0.04);
    (0..n).map(|i| amp * (2.0 * PI * STEP_FREQ * i as f64 / FS).sin() * w[i]).collect()
}

/// The probe signal (mono, 48 kHz, peak AMPLITUDE).
pub fn make_probe() -> Vec<f64> {
    probe_with_sweep(SWEEP_F)
}

/// The probe with this sweep band (LEGACY_SWEEP_F: as probes were made before 2026-11-25;
/// analyze still reads their recordings).
fn probe_with_sweep(band: (f64, f64)) -> Vec<f64> {
    let pre: Vec<f64> = signals::preamble(false).iter().map(|v| AMPLITUDE * v).collect();
    let mut x = vec![0.0; sec(LEAD_S)];
    x.extend(&pre);
    x.extend(vec![0.0; sec(NOISE_S)]);
    x.extend(sweep(band));
    x.extend(vec![0.0; sec(RING_S)]);
    for db in STEPS_DB {
        x.extend(tone(AMPLITUDE * 10f64.powf(db / 20.0)));
    }
    x.extend(vec![0.0; sec(GAP_S)]);
    x.extend(&pre);
    x.extend(vec![0.0; sec(TAIL_S)]);
    x
}

// ---------------------------------------------------------------- results

#[derive(Debug, Clone, PartialEq)]
pub struct BandResult {
    pub name: String,
    pub band_hz: (f64, f64),
    /// peak reference, in 3 kHz, from the response and the noise floor
    pub snr_db: f64,
    /// useful echo energy / energy outside the prefix window
    pub sir_db: f64,
    /// both combined (noise and inter-symbol interference add up)
    pub effective_db: f64,
}

#[derive(Debug, Clone)]
pub struct ProbeReport {
    pub start: usize,
    pub clock_ratio: f64,
    pub clock_ppm: f64,
    pub freq_offset_hz: f64,
    pub sync_scores: (f64, f64),
    pub rec_peak_dbfs: f64,
    pub clipped_samples: usize,
    pub noise_dbfs_3k: f64,
    pub freqs: Vec<f64>,
    pub response_db: Vec<f64>,
    pub noise_psd: Vec<f64>,
    pub snr_density_db: Vec<f64>,
    pub ir_t_ms: Vec<f64>,
    pub ir_db: Vec<f64>,
    pub bands: Vec<BandResult>,
    pub sweep_hz: (f64, f64),
    pub extra_bands: Vec<BandResult>,
    pub steps_rx_db: Vec<f64>,
    pub steps_thd_pct: Vec<f64>,
    pub warnings: Vec<String>,
    pub impulse_response: Vec<f64>,
}

// ---------------------------------------------------------------- helpers

/// scipy.fft.next_fast_len(target): the smallest 11-smooth number >= target.
pub fn next_fast_len(target: usize) -> usize {
    let mut n = target.max(1);
    loop {
        let mut m = n;
        for p in [2, 3, 5, 7, 11] {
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

struct Ffts {
    planner: FftPlanner<f64>,
}

impl Ffts {
    /// numpy rfft(x, n): x zero-padded / cut to n, the n/2 + 1 positive bins.
    fn rfft(&mut self, x: &[f64], n: usize) -> Vec<Complex64> {
        let mut buf: Vec<Complex64> = (0..n).map(|i| Complex64::new(if i < x.len() { x[i] } else { 0.0 }, 0.0)).collect();
        self.planner.plan_fft_forward(n).process(&mut buf);
        buf.truncate(n / 2 + 1);
        buf
    }

    /// numpy irfft(X, n).
    fn irfft(&mut self, half: &[Complex64], n: usize) -> Vec<f64> {
        // the full Hermitian spectrum; the DC and (even n) Nyquist bins count as real, as
        // pocketfft's c2r does
        let mut buf = vec![Complex64::new(0.0, 0.0); n];
        let m = half.len().min(n / 2 + 1);
        buf[..m].copy_from_slice(&half[..m]);
        buf[0].im = 0.0;
        if n % 2 == 0 && m == n / 2 + 1 {
            buf[n / 2].im = 0.0;
        }
        for k in 1..m {
            if k < n - k {
                buf[n - k] = half[k].conj();
            }
        }
        self.planner.plan_fft_inverse(n).process(&mut buf);
        buf.iter().map(|c| c.re / n as f64).collect()
    }

    /// scipy.signal.welch(x, FS, nperseg) with the defaults: periodic hann window, half
    /// overlap, constant detrend, density scaling, one-sided, mean over the segments.
    fn welch(&mut self, x: &[f64], nperseg: usize) -> (Vec<f64>, Vec<f64>) {
        let win: Vec<f64> = (0..nperseg).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / nperseg as f64).cos()).collect();
        let scale = 1.0 / (FS * win.iter().map(|w| w * w).sum::<f64>());
        let step = nperseg - nperseg / 2;
        let nseg = (x.len() - nperseg / 2) / step;
        let nb = nperseg / 2 + 1;
        let mut acc = vec![0.0; nb];
        for s in 0..nseg {
            let seg = &x[s * step..s * step + nperseg];
            let mean = seg.iter().sum::<f64>() / nperseg as f64;
            let w: Vec<f64> = seg.iter().zip(&win).map(|(v, w)| (v - mean) * w).collect();
            let spec = self.rfft(&w, nperseg);
            for (a, c) in acc.iter_mut().zip(&spec) {
                *a += c.norm_sqr() * scale;
            }
        }
        let last = if nperseg % 2 == 0 { nb - 1 } else { nb };
        let psd: Vec<f64> = acc
            .iter()
            .enumerate()
            .map(|(i, v)| v / nseg as f64 * if i >= 1 && i < last { 2.0 } else { 1.0 })
            .collect();
        let freqs = (0..nb).map(|i| i as f64 * FS / nperseg as f64).collect();
        (freqs, psd)
    }

    /// |scipy.signal.hilbert(x)|^2: the analytic signal's envelope, squared.
    fn hilbert_env2(&mut self, x: &[f64]) -> Vec<f64> {
        let n = x.len();
        let mut buf: Vec<Complex64> = x.iter().map(|&v| Complex64::new(v, 0.0)).collect();
        self.planner.plan_fft_forward(n).process(&mut buf);
        for (k, c) in buf.iter_mut().enumerate() {
            let h = if k == 0 || (n % 2 == 0 && k == n / 2) { 1.0 } else if k < n.div_ceil(2) { 2.0 } else { 0.0 };
            *c *= h;
        }
        self.planner.plan_fft_inverse(n).process(&mut buf);
        buf.iter().map(|c| (c / n as f64).norm_sqr()).collect()
    }
}

/// Amplitude of a sine at `freq` in x (least squares on cos + sin, probe._tone_amplitude).
fn tone_amplitude(x: &[f64], freq: f64) -> f64 {
    let (mut cc, mut cs, mut ss, mut xc, mut xs) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, &v) in x.iter().enumerate() {
        let ph = 2.0 * PI * freq * i as f64 / FS;
        let (c, s) = (ph.cos(), ph.sin());
        cc += c * c;
        cs += c * s;
        ss += s * s;
        xc += v * c;
        xs += v * s;
    }
    let det = cc * ss - cs * cs;
    let a = (xc * ss - xs * cs) / det;
    let b = (xs * cc - xc * cs) / det;
    a.hypot(b)
}

fn ir_window() -> Vec<f64> {
    let mut w = vec![1.0; NFFT];
    let (up, down) = (sec(0.002), sec(0.02));
    for i in 0..up {
        w[i] = (PI / 2.0 * i as f64 / up as f64).sin().powi(2);
    }
    for i in 0..down {
        w[NFFT - down + i] = (PI / 2.0 * i as f64 / down as f64).cos().powi(2);
    }
    w
}

fn band_taper(f: f64, lo: f64, hi: f64) -> f64 {
    let edge = 200.0;
    let w = (((f - (lo - edge / 2.0)).min((hi + edge / 2.0) - f)) / edge).clamp(0.0, 1.0);
    (PI / 2.0 * w).sin().powi(2)
}

fn db10(v: f64) -> f64 {
    10.0 * v.log10()
}

/// Preambles A and B: the EARLIEST pair whose distance matches the layout (+-1000 ppm);
/// only one heard: (the strongest, None).
fn find_ab(x: &[f64]) -> Result<(sync::SyncResult, Option<sync::SyncResult>), String> {
    let found = sync::find_all_preambles(x, sync::DETECT_THRESHOLD);
    let nominal = sec(t_b()) as f64;
    for (i, a) in found.iter().enumerate() {
        for b in &found[i + 1..] {
            if ((b.start as f64 - a.start as f64) / nominal - 1.0).abs() < 1e-3 {
                return Ok((a.clone(), Some(b.clone())));
            }
        }
    }
    found
        .iter()
        .cloned()
        .fold(None::<sync::SyncResult>, |best, s| match best {
            Some(b) if b.score >= s.score => Some(b),
            _ => Some(s),
        })
        .map(|a| (a, None))
        .ok_or_else(|| "no preamble found: is this a recording of the probe? Check the volume and that the whole probe was recorded.".to_string())
}

// ---------------------------------------------------------------- analysis

/// Measure the channel from a recording of make_probe() (mono, 48 kHz).
pub fn analyze(samples: &[f64]) -> Result<ProbeReport, String> {
    let mean = samples.iter().sum::<f64>() / samples.len().max(1) as f64;
    let x: Vec<f64> = samples.iter().map(|v| v - mean).collect();
    let mut warnings = Vec::new();
    let (a, b) = find_ab(&x)?;
    let (ratio, freq_offset, scores) = match &b {
        Some(b) => ((b.start as f64 - a.start as f64) / sec(t_b()) as f64,
                    (a.freq_offset_hz + b.freq_offset_hz) / 2.0, (a.score, b.score)),
        None => {
            warnings.push("only one preamble found: clock error not measured (assumed 0)".to_string());
            (1.0, a.freq_offset_hz, (a.score, 0.0))
        }
    };
    let clock_ppm = (1.0 / ratio - 1.0) * 1e6;
    let pos = |t: f64| -> i64 { a.start as i64 + (t * FS * ratio).round_ties_even() as i64 };
    let slice = |lo: i64, hi: i64| -> &[f64] {
        let lo = lo.clamp(0, x.len() as i64) as usize;
        let hi = (hi.max(0) as usize).min(x.len()).max(lo);
        &x[lo..hi]
    };

    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let clipped = if peak >= 0.95 { x.iter().filter(|v| v.abs() >= 0.98 * peak.max(1e-12)).count() } else { 0 };
    if peak >= 0.95 && clipped > 10 {
        warnings.push(format!("recording clips ({clipped} samples at full scale): turn the volume down"));
    }

    let mut ff = Ffts { planner: FftPlanner::new() };
    let noise = slice(pos(t_noise()), pos(t_noise() + NOISE_S - NOISE_SKIP_S));
    if noise.len() < NFFT {
        return Err("recording ends too early (noise section missing)".into());
    }
    let (freqs, psd) = ff.welch(noise, NFFT);
    let noise_psd: Vec<f64> = psd.iter().map(|v| v.max(1e-20)).collect();

    // impulse response by regularized deconvolution of the sweep
    let guard = sec(0.05) as i64;
    let s0 = pos(t_sweep()) - guard;
    let want = guard as usize + sec(SWEEP_S + RING_S);
    let seg = slice(s0, s0 + want as i64);
    if s0 < 0 || seg.len() < want {
        return Err("recording ends too early (sweep section missing)".into());
    }
    let n = next_fast_len(seg.len() + sec(SWEEP_S));
    let r = ff.rfft(seg, n);
    let fbin: Vec<f64> = (0..n / 2 + 1).map(|k| k as f64 * FS / n as f64).collect();
    let deconvolve = |ff: &mut Ffts, band: (f64, f64)| -> (Vec<Complex64>, Vec<f64>) {
        let s = ff.rfft(&sweep(band), n);
        let excited: Vec<bool> = fbin.iter().map(|&f| f >= band.0 * 1.2 && f <= band.1 / 1.03).collect();
        let min_s2 = s.iter().zip(&excited).filter(|(_, &e)| e).map(|(c, _)| c.norm_sqr()).fold(f64::INFINITY, f64::min);
        let eps = 1e-3 * min_s2;
        let h: Vec<Complex64> = r
            .iter()
            .zip(&s)
            .zip(&excited)
            .map(|((rv, sv), &e)| if e { rv * sv.conj() / (sv.norm_sqr() + eps) } else { Complex64::new(0.0, 0.0) })
            .collect();
        let t = ff.irfft(&h, n);
        (h, t)
    };
    let sharpness = |h: &[f64]| -> f64 {
        let mut a: Vec<f64> = h[..sec(1.0).min(h.len())].iter().map(|v| v.abs()).collect();
        let mx = a.iter().cloned().fold(0.0, f64::max);
        a.sort_by(|p, q| p.partial_cmp(q).unwrap());
        let med = if a.len() % 2 == 1 { a[a.len() / 2] } else { (a[a.len() / 2 - 1] + a[a.len() / 2]) / 2.0 };
        mx / med.max(1e-20)
    };
    let tried: Vec<((f64, f64), Vec<Complex64>, Vec<f64>)> = [SWEEP_F, LEGACY_SWEEP_F]
        .iter()
        .map(|&band| { let (h, t) = deconvolve(&mut ff, band); (band, h, t) })
        .collect();
    // the FIRST of equal keys wins
    let mut best = 0;
    for i in 1..tried.len() {
        if sharpness(&tried[i].2) > sharpness(&tried[best].2) {
            best = i;
        }
    }
    let (sweep_band, hh, h) = tried.into_iter().nth(best).unwrap();
    if sweep_band != SWEEP_F {
        warnings.push(format!("old probe (sweep to {:.0} Hz): nothing is measured above that; make a new probe for the high bands", sweep_band.1));
    }
    let argmax = |v: &[f64]| -> usize {
        let mut bi = 0;
        for (i, &e) in v.iter().enumerate() {
            if e > v[bi] {
                bi = i;
            }
        }
        bi
    };
    let p = argmax(&h[..sec(1.0)].iter().map(|v| v.abs()).collect::<Vec<_>>());

    // frequency response from a 200 ms window of the impulse response
    let lo = p.saturating_sub(sec(0.005));
    let iw = ir_window();
    let win: Vec<f64> = (0..NFFT).map(|i| if lo + i < h.len() { h[lo + i] * iw[i] } else { 0.0 }).collect();
    let hw2: Vec<f64> = ff.rfft(&win, NFFT).iter().map(|c| c.norm_sqr()).collect();
    let response_db: Vec<f64> = hw2.iter().map(|v| db10(v.max(1e-20))).collect();
    let snr_density_db: Vec<f64> = hw2
        .iter()
        .zip(&noise_psd)
        .map(|(h2, np)| db10((h2 * P_REF / (np * NOISE_REF_BW_HZ)).max(1e-20)))
        .collect();

    let band_result = |ff: &mut Ffts, name: &str, band: (f64, f64), cp: usize, backoff: usize| -> BandResult {
        let (f_lo, f_hi) = band;
        let (mut sh, mut sn, mut cnt) = (0.0, 0.0, 0usize);
        for i in 0..freqs.len() {
            if freqs[i] >= f_lo && freqs[i] <= f_hi {
                sh += hw2[i];
                sn += noise_psd[i];
                cnt += 1;
            }
        }
        let snr = db10((sh / cnt as f64) * P_REF / ((sn / cnt as f64) * NOISE_REF_BW_HZ));
        let tapered: Vec<Complex64> = hh.iter().zip(&fbin).map(|(c, &f)| c * band_taper(f, f_lo, f_hi)).collect();
        let hb = ff.irfft(&tapered, n);
        let e: Vec<f64> = hb.iter().map(|v| v * v).collect();
        let pb = argmax(&e[..sec(1.0)]);
        let fl = &e[(pb + sec(0.5)).min(e.len())..(pb + sec(0.9)).min(e.len())];
        let floor = fl.iter().sum::<f64>() / fl.len() as f64;
        let ok_lo = pb as i64 - backoff as i64;
        let ok_hi = pb as i64 + cp as i64 - backoff as i64;
        let sum = |a: i64, b: i64| -> f64 {
            let a = a.clamp(0, e.len() as i64) as usize;
            let b = (b.max(0) as usize).min(e.len()).max(a);
            e[a..b].iter().sum()
        };
        let useful = sum(ok_lo.max(0), ok_hi);
        let late = sum((pb as i64 - sec(0.02) as i64).max(0), ok_lo.max(0)) + sum(ok_hi, (pb + sec(0.4)) as i64)
            - floor * (sec(0.42) as f64 - cp as f64);
        let sir = db10(useful / late.max(useful * 1e-5));
        let eff = -db10(10f64.powf(-snr / 10.0) + 10f64.powf(-sir / 10.0));
        BandResult { name: name.to_string(), band_hz: band, snr_db: snr, sir_db: sir, effective_db: eff }
    };

    let mut bands = Vec::new();
    for name in PROFILE_NAMES {
        let prof = ofdm::profile(name).expect("profile");
        let band = if name == "ultra" { ULTRA_ON_AIR_HZ } else { prof.band_hz };
        bands.push(band_result(&mut ff, name, band, prof.cp, prof.backoff));
    }
    let air = ofdm::profile("air").expect("air");
    let mut extra = Vec::new();
    for (name, band) in CANDIDATE_BANDS {
        if band.1 <= sweep_band.1 / 1.03 {
            extra.push(band_result(&mut ff, name, band, air.cp, air.backoff));
        }
    }

    // the impulse response for the simulator: 5 ms before the main path, IR_S long
    let base = p as i64 - sec(0.005) as i64;
    let at = |i: i64| -> f64 { h[i.clamp(0, n as i64 - 1) as usize] };
    let mut ir: Vec<f64> = (0..sec(IR_S) as i64).map(|i| at(base + i)).collect();
    let fade = sec(0.02);
    let len = ir.len();
    for i in 0..fade {
        ir[len - fade + i] *= (PI / 2.0 * i as f64 / fade as f64).cos().powi(2);
    }
    // the envelope for the plot (analytic signal), dB re its peak
    let t_ir: Vec<i64> = (-(sec(0.005) as i64)..sec(0.1) as i64).collect();
    let seg_ir: Vec<f64> = t_ir.iter().map(|&t| at(p as i64 + t)).collect();
    let env = ff.hilbert_env2(&seg_ir);
    let emax = env.iter().cloned().fold(0.0, f64::max);
    let ir_db: Vec<f64> = env.iter().map(|v| db10((v / emax).max(1e-8))).collect();
    let ir_t_ms: Vec<f64> = t_ir.iter().map(|&t| t as f64 / FS * 1000.0).collect();

    // level steps: amplitude and harmonics of each 1 kHz step (middle 0.3 s)
    let (mut amps, mut thd) = (Vec::new(), Vec::new());
    for i in 0..STEPS_DB.len() {
        let t0 = t_steps() + i as f64 * STEP_S + 0.1;
        let s = slice(pos(t0), pos(t0 + 0.3));
        if s.len() < sec(0.29) {
            return Err("recording ends too early (level steps missing)".into());
        }
        let a1 = tone_amplitude(s, STEP_FREQ);
        let harm: f64 = (2..6).map(|k| tone_amplitude(s, k as f64 * STEP_FREQ).powi(2)).sum();
        amps.push(a1);
        thd.push(100.0 * harm.sqrt() / a1.max(1e-12));
    }
    let last = *amps.last().unwrap();
    let steps_rx_db: Vec<f64> = amps.iter().map(|v| 20.0 * (v.max(1e-12) / last).log10()).collect();
    let dev = steps_rx_db.iter().zip(STEPS_DB).map(|(rx, tx)| (rx - tx).abs()).fold(0.0, f64::max);
    if dev > 2.0 {
        warnings.push("level is not linear (AGC / compressor / limiter in the path): the noise measured in the silence may be pumped up by the AGC".to_string());
    }
    if *thd.last().unwrap() > 5.0 {
        warnings.push(format!("distortion {:.0} % at full level: the speaker or a limiter overloads, turn the volume down", thd.last().unwrap()));
    }
    let (mut sn, mut cnt) = (0.0, 0);
    for i in 0..freqs.len() {
        if freqs[i] >= 1000.0 && freqs[i] <= 4000.0 {
            sn += noise_psd[i];
            cnt += 1;
        }
    }
    let noise_dbfs = db10(sn / cnt as f64 * NOISE_REF_BW_HZ);

    Ok(ProbeReport {
        start: a.start,
        clock_ratio: ratio,
        clock_ppm,
        freq_offset_hz: freq_offset,
        sync_scores: scores,
        rec_peak_dbfs: 20.0 * peak.max(1e-12).log10(),
        clipped_samples: clipped,
        noise_dbfs_3k: noise_dbfs,
        freqs,
        response_db,
        noise_psd,
        snr_density_db,
        ir_t_ms,
        ir_db,
        bands,
        sweep_hz: sweep_band,
        extra_bands: extra,
        steps_rx_db,
        steps_thd_pct: thd,
        warnings,
        impulse_response: ir,
    })
}

/// (modem, effective SNR of its band, SNR it worked at before, run) for every mode whose
/// band is at least as good as in the run where it worked, fastest first.
pub fn suggest_modems(report: &ProbeReport) -> Vec<(String, f64, f64, u32)> {
    KNOWN_WORKING_DB
        .iter()
        .filter_map(|&(m, band, db, run)| {
            let eff = report.bands.iter().find(|b| b.name == band)?.effective_db;
            (eff >= db).then(|| (m.to_string(), eff, db, run))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_fast_len_is_11_smooth() {
        assert_eq!(next_fast_len(288001), 288120);
        assert_eq!(next_fast_len(300017), 300125);
        assert_eq!(next_fast_len(523457), 523908);
    }

    #[test]
    fn a_clean_loopback_measures_a_clean_channel() {
        let mut x = vec![0.0; 24000];
        x.extend(make_probe());
        x.extend(vec![0.0; 24000]);
        // a little noise so the noise floor is finite
        let mut s = 1u64;
        for v in x.iter_mut() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *v += ((s >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 1e-4;
        }
        let r = analyze(&x).unwrap();
        assert!(r.clock_ppm.abs() < 1.0, "{}", r.clock_ppm);
        assert_eq!(r.sweep_hz, SWEEP_F);
        for b in &r.bands {
            assert!(b.snr_db > 40.0, "{b:?}");
        }
        assert!(r.steps_rx_db.iter().zip(STEPS_DB).all(|(a, b)| (a - b).abs() < 0.2));
    }

    fn with_noise(mut x: Vec<f64>, sigma: f64) -> Vec<f64> {
        let mut s = 7u64;
        for v in x.iter_mut() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *v += ((s >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * sigma * 12f64.sqrt();
        }
        x
    }

    /// A probe made before the sweep reached 22 kHz is recognised: no high bands, a warning
    /// (moved here from the Python tests with DECISIONS I4).
    #[test]
    fn an_old_probe_is_read_without_its_high_bands() {
        let mut x = vec![0.0; 20000];
        x.extend(probe_with_sweep(LEGACY_SWEEP_F));
        let r = analyze(&with_noise(x, 0.01)).unwrap();
        assert_eq!(r.sweep_hz, LEGACY_SWEEP_F);
        assert!(r.extra_bands.is_empty());
        assert!(r.warnings.iter().any(|w| w.contains("old probe")), "{:?}", r.warnings);
    }

    /// The hint lists every mode whose band is at least as good as in the live run where it
    /// worked, fastest first; nothing on a poor path.
    #[test]
    fn suggestions_come_from_live_runs() {
        let mut x = vec![0.0; 20000];
        x.extend(make_probe());
        let mut r = analyze(&with_noise(x, 1e-4)).unwrap();
        for b in r.bands.iter_mut() {
            b.effective_db = 30.0;
        }
        let all: Vec<String> = KNOWN_WORKING_DB.iter().map(|k| k.0.to_string()).collect();
        assert_eq!(suggest_modems(&r).into_iter().map(|s| s.0).collect::<Vec<_>>(), all);
        for b in r.bands.iter_mut() {
            b.effective_db = 5.0;
        }
        assert!(suggest_modems(&r).is_empty());
    }
}
