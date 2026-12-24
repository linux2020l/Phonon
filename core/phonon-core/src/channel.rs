//! Channel simulator (the core's small one; the lab's full simulator is
//! python/phonon/channel.py, DECISIONS I4): what a transmission goes through before the receiver hears it. For the
//! tests and the regression runs (examples/stream_regress.rs `sim`); not used by the apps.
//!
//! STREAMING: audio in pieces in, pieces out, so an hour-long transmission is simulated
//! without holding it (P7: memory must not grow with the length). Deterministic: the same
//! seed and the same audio give the same output, however the audio is cut into pieces.
//!
//! The order is the lab simulator's: propagation (dropouts), then the receiver's radio
//! (noise), then its sound card (clock error). Definitions as there:
//! - SNR in a 3 kHz bandwidth (NOISE_REF_BW_HZ), relative to the signal's mean power
//!   ("average" reference; the caller gives that power, measured before the dropouts);
//! - dropouts: the signal muted for `duration_s` at random moments, `rate_per_s` on
//!   average (a Poisson process: burst errors, a squelch closing, a fade);
//! - clock: the receiver's sound card off by `clock_ppm`: output sample j is the input at
//!   position j (1 + ppm 1e-6), band-limited: a 64-tap sinc with a Kaiser window
//!   evaluated at the exact fractional position, weights summed to 1 (the first version used an FFT
//!   resample; linear interpolation had made the high profiles look far worse than they
//!   are). The position is taken from the absolute index, so pieces do not matter.
//! - clock wander (simulation only; a WebSDR's or a cheap card's clock drifts): ppm(t) =
//!   clock_ppm + A sin(2 pi t / T), `clock_wander` = (A ppm, T s). The position is the
//!   integral of the rate, in closed form: j r + A 1e-6 (1 - cos(w j)) / w, w = 2 pi / (T fs),
//!   so it too depends on the absolute index only. None: exactly the steady clock above.

/// Taps on each side of the reading position.
const HALF: i64 = 32;
const KAISER_BETA: f64 = 9.0;

/// The modified Bessel function I0 (its series; converges fast for the window's range).
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..60 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// x read at absolute position i0 + frac (0 <= frac < 1); x[0] is absolute index `base`.
fn read_at(x: &[f64], base: i64, i0: i64, frac: f64) -> f64 {
    let norm = bessel_i0(KAISER_BETA);
    let (mut acc, mut wsum) = (0.0, 0.0);
    for tap in -HALF + 1..=HALF {
        let t = tap as f64 - frac; // distance from the reading position
        let r = t / HALF as f64;
        if r.abs() >= 1.0 {
            continue;
        }
        let w = bessel_i0(KAISER_BETA * (1.0 - r * r).sqrt()) / norm;
        let s = if t == 0.0 { 1.0 } else { (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t) };
        acc += x[(i0 + tap - base) as usize] * s * w;
        wsum += s * w;
    }
    acc / wsum
}

pub const NOISE_REF_BW_HZ: f64 = 3000.0;
const FS: f64 = 48000.0;

/// splitmix64: small, fast, good enough for noise; no rand crate in the core.
pub struct Rng {
    state: u64,
    spare: Option<f64>,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng { state: seed, spare: None }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in (0, 1]: never 0, so ln() of it is finite.
    pub fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) + 1) as f64 / (1u64 << 53) as f64
    }

    /// Standard normal (Box-Muller; the second value of a pair is kept for the next call).
    pub fn normal(&mut self) -> f64 {
        if let Some(v) = self.spare.take() {
            return v;
        }
        let r = (-2.0 * self.uniform().ln()).sqrt();
        let a = 2.0 * std::f64::consts::PI * self.uniform();
        self.spare = Some(r * a.sin());
        r * a.cos()
    }

    /// Exponential with this mean (the gap between Poisson events).
    pub fn exponential(&mut self, mean: f64) -> f64 {
        -mean * self.uniform().ln()
    }
}

/// Mean power over the part of x where the signal is present (between the first and
/// the last sample above 1 % of the peak), as channel.active_power.
pub fn active_power(x: &[f64]) -> f64 {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak == 0.0 {
        return 0.0;
    }
    let first = x.iter().position(|v| v.abs() > 0.01 * peak).unwrap();
    let last = x.iter().rposition(|v| v.abs() > 0.01 * peak).unwrap();
    x[first..=last].iter().map(|v| v * v).sum::<f64>() / (last - first + 1) as f64
}

/// The noise's standard deviation for `snr_db` in 3 kHz: N0 = P / (SNR * 3000 Hz), and
/// white noise over 0 .. fs/2 has total power N0 fs / 2.
pub fn noise_sigma(signal_power: f64, snr_db: f64) -> f64 {
    let n0 = signal_power / (10f64.powf(snr_db / 10.0) * NOISE_REF_BW_HZ);
    (n0 * FS / 2.0).sqrt()
}

/// A phone in a hand in a room (DESIGN E87), the whole signal at once: the direct path and
/// HAND_ECHOES echoes from all sides, HAND_ECHO_SHARE of the energy, falling with HAND_ECHO_S; the hand
/// swings +-`swing_m` once a second along one line, so every path's length changes by its own
/// share of that (its angle to the line). One delay for all paths, as a Doppler pilot can undo, is
/// too kind: live a hand cost 10-20 dB (HARDWARE_TESTS run 44, which these numbers and
/// HAND_SWING_M repeat). The mean power is kept; everything comes 60 samples later.
pub fn hand_in_a_room(x: &[f64], swing_m: f64, seed: u64) -> Vec<f64> {
    const SOUND_M_S: f64 = 343.0;
    let mut r = Rng::new(seed);
    // (delay s, gain, cosine of the angle)
    let mut paths = vec![(0.0, (1.0 - HAND_ECHO_SHARE).sqrt(), 2.0 * r.uniform() - 1.0)];
    let echoes: Vec<(f64, f64, f64)> = (0..HAND_ECHOES).map(|_| {
        let delay = r.exponential(HAND_ECHO_S) + 0.2e-3;
        let sign = if r.uniform() < 0.5 { -1.0 } else { 1.0 };
        (delay, sign * r.exponential(1.0).sqrt(), 2.0 * r.uniform() - 1.0)
    }).collect();
    let energy: f64 = echoes.iter().map(|e| e.1 * e.1).sum();
    paths.extend(echoes.iter().map(|&(d, g, c)| (d, g * (HAND_ECHO_SHARE / energy).sqrt(), c)));
    const TAPS: i64 = 16; // each side, as resample::read_sinc
    (0..x.len()).map(|n| {
        let swing = swing_m * (2.0 * std::f64::consts::PI * n as f64 / FS).sin();
        paths.iter().map(|&(delay, gain, cos)| {
            let pos = n as f64 - 60.0 - (delay + swing * cos / SOUND_M_S) * FS;
            let (i0, frac) = (pos.floor() as i64, pos - pos.floor());
            if i0 - TAPS + 1 < 0 || i0 + TAPS >= x.len() as i64 {
                return 0.0;
            }
            let around = &x[(i0 - TAPS + 1) as usize..=(i0 + TAPS) as usize];
            if !(1e-9..1.0 - 1e-9).contains(&frac) {
                return gain * around[TAPS as usize - 1 + (frac > 0.5) as usize];
            }
            // sin(pi (k - frac)) = -(-1)^k sin(pi frac): one sine for the 32 taps
            let sine = -(std::f64::consts::PI * frac).sin() / std::f64::consts::PI;
            let mut y = 0.0;
            for (t, (v, w)) in around.iter().zip(&crate::tables::SINC_WIN).enumerate() {
                let k = t as i64 - TAPS + 1;
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                y += v * w * sign / (k as f64 - frac);
            }
            gain * sine * y
        }).sum()
    }).collect()
}

/// [`hand_in_a_room`]'s numbers: 1.35 cm once a second = 0.06 m/s rms, as live.
pub const HAND_SWING_M: f64 = 0.0135;
const HAND_ECHOES: usize = 60;
const HAND_ECHO_SHARE: f64 = 0.2;
const HAND_ECHO_S: f64 = 0.008;

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelParams {
    /// None = no noise
    pub snr_db: Option<f64>,
    /// the signal's mean power the SNR refers to (active_power of the clean signal)
    pub signal_power: f64,
    /// (events per second on average, seconds each)
    pub dropouts: Option<(f64, f64)>,
    pub clock_ppm: f64,
    /// (amplitude ppm, period s) of a sine wander around clock_ppm; None: steady
    pub clock_wander: Option<(f64, f64)>,
    pub seed: u64,
}

impl Default for ChannelParams {
    fn default() -> Self {
        ChannelParams { snr_db: None, signal_power: 0.0, dropouts: None, clock_ppm: 0.0, clock_wander: None, seed: 1 }
    }
}

/// The channel, fed in pieces.
pub struct Channel {
    p: ChannelParams,
    noise: Rng,
    drops: Rng,
    sigma: f64,
    /// samples taken in so far (absolute index of the next input sample)
    n_in: u64,
    /// the next dropout: [start, end) in input samples
    next_drop: (u64, u64),
    // clock: the noisy input from absolute index `buf_base` on (HALF zeros before the
    // first sample, so the first outputs have their taps), and the next output's index
    buf: Vec<f64>,
    buf_base: i64,
    n_out: u64,
}

impl Channel {
    pub fn new(p: ChannelParams) -> Channel {
        let sigma = p.snr_db.map_or(0.0, |s| noise_sigma(p.signal_power, s));
        let mut ch = Channel {
            noise: Rng::new(p.seed),
            drops: Rng::new(p.seed ^ 0xD0D0_D0D0_D0D0_D0D0),
            sigma,
            n_in: 0,
            next_drop: (u64::MAX, u64::MAX),
            buf: vec![0.0; HALF as usize],
            buf_base: -HALF,
            n_out: 0,
            p,
        };
        ch.next_drop = ch.draw_drop(0);
        ch
    }

    fn draw_drop(&mut self, after: u64) -> (u64, u64) {
        match self.p.dropouts {
            Some((rate, dur)) if rate > 0.0 => {
                let start = after + (self.drops.exponential(1.0 / rate) * FS) as u64;
                (start, start + (dur * FS) as u64)
            }
            _ => (u64::MAX, u64::MAX),
        }
    }

    fn ratio(&self) -> f64 {
        1.0 + self.p.clock_ppm * 1e-6
    }

    /// The input position output sample j is read at.
    fn position(&self, j: u64) -> f64 {
        let steady = j as f64 * self.ratio();
        match self.p.clock_wander {
            None => steady,
            Some((a_ppm, period_s)) => {
                let w = 2.0 * std::f64::consts::PI / (period_s * FS);
                steady + a_ppm * 1e-6 * (1.0 - (w * j as f64).cos()) / w
            }
        }
    }

    /// The next piece of the channel's output for this piece of input.
    pub fn process(&mut self, x: &[f64]) -> Vec<f64> {
        for &v in x {
            let i = self.n_in;
            // dropouts (events may overlap: the next one is drawn from this one's start)
            let mut y = v;
            while i >= self.next_drop.1 {
                self.next_drop = self.draw_drop(self.next_drop.0);
            }
            if i >= self.next_drop.0 {
                y = 0.0;
            }
            if self.sigma > 0.0 {
                y += self.sigma * self.noise.normal();
            }
            self.buf.push(y);
            self.n_in += 1;
        }
        self.resample(false)
    }

    /// The rest of the output once the input has ended.
    pub fn flush(&mut self) -> Vec<f64> {
        self.buf.extend(std::iter::repeat_n(0.0, HALF as usize + 1));
        self.resample(true)
    }

    /// Output samples whose taps are all in the buffer; then the input no output needs is dropped.
    fn resample(&mut self, last: bool) -> Vec<f64> {
        let ratio = self.ratio();
        // as channel.clock_offset: int(len / ratio) samples in all
        // (with a wander: until the taps run out, i.e. the input's end)
        let total = if last && self.p.clock_wander.is_none() { (self.n_in as f64 / ratio) as u64 } else { u64::MAX };
        let buf_end = self.buf_base + self.buf.len() as i64;
        let mut out = Vec::new();
        let mut j = self.n_out;
        while j < total {
            let p = self.position(j);
            let i0 = p.floor() as i64;
            if i0 + HALF >= buf_end {
                break;
            }
            let frac = p - i0 as f64;
            // no clock error, or an exact sample: the input itself, not through the sinc
            out.push(if frac == 0.0 { self.buf[(i0 - self.buf_base) as usize] }
                     else { read_at(&self.buf, self.buf_base, i0, frac) });
            j += 1;
        }
        self.n_out = j;
        // keep HALF samples before the next output's position
        let keep_from = self.position(j).floor() as i64 - HALF;
        let drop = (keep_from - self.buf_base).clamp(0, self.buf.len() as i64) as usize;
        if drop > 0 {
            self.buf.drain(..drop);
            self.buf_base += drop as i64;
        }
        out
    }

    /// The whole signal at once (tests).
    pub fn run(p: ChannelParams, x: &[f64]) -> Vec<f64> {
        let mut ch = Channel::new(p);
        let mut y = ch.process(x);
        y.extend(ch.flush());
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(n: usize, hz: f64) -> Vec<f64> {
        (0..n).map(|i| 0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / FS).sin()).collect()
    }

    #[test]
    fn the_noise_has_the_power_the_snr_asks() {
        let x = sine(480_000, 1000.0);
        let p = active_power(&x); // 0.125
        let snr = 10.0;
        let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: p, ..Default::default() }, &x);
        let noise: f64 = y.iter().zip(&x).map(|(a, b)| (a - b) * (a - b)).sum::<f64>() / x.len() as f64;
        let want = noise_sigma(p, snr).powi(2);
        assert!((noise / want - 1.0).abs() < 0.01, "noise power {noise} vs {want}");
        // in 3 kHz: P / (noise * 3000 / 24000) = 10 dB
        let snr_3k = 10.0 * (p / (noise * NOISE_REF_BW_HZ / (FS / 2.0))).log10();
        assert!((snr_3k - snr).abs() < 0.05, "{snr_3k}");
    }

    #[test]
    fn pieces_do_not_matter() {
        let x = sine(200_000, 1500.0);
        let p = ChannelParams { snr_db: Some(5.0), signal_power: 0.125, dropouts: Some((2.0, 0.05)), clock_ppm: 75.0, clock_wander: None, seed: 7 };
        let whole = Channel::run(p.clone(), &x);
        let mut ch = Channel::new(p);
        let mut parts = Vec::new();
        for piece in x.chunks(3001) {
            parts.extend(ch.process(piece));
        }
        parts.extend(ch.flush());
        assert_eq!(whole.len(), parts.len());
        let (i, d) = whole.iter().zip(&parts).map(|(a, b)| (a - b).abs()).enumerate()
            .fold((0, 0.0f64), |m, (i, d)| if d > m.1 { (i, d) } else { m });
        assert!(d == 0.0, "largest difference {d} at {i} of {}", whole.len());
        assert_eq!(whole.len(), (x.len() as f64 / (1.0 + 75e-6)) as usize);
    }

    #[test]
    fn a_clock_error_stretches_time() {
        // 1 kHz through +100 ppm: the receiver's samples are at j (1 + 1e-4): the tone
        // reads as 1000.1 Hz; the sinc reading is close to the exact value
        // (amplitude 0.5; measured 5e-6 at every frequency, ~-100 dB: the limit has room)
        for (hz, limit) in [(1000.0, 2e-5), (7000.0, 2e-5), (18000.0, 2e-5)] {
            let x = sine(96_000, hz);
            let ppm = 100.0;
            let y = Channel::run(ChannelParams { clock_ppm: ppm, ..Default::default() }, &x);
            let r = 1.0 + ppm * 1e-6;
            let worst = (100..y.len() - 100).map(|j| {
                let exact = 0.5 * (2.0 * std::f64::consts::PI * hz * j as f64 * r / FS).sin();
                (y[j] - exact).abs()
            }).fold(0.0f64, f64::max);
            println!("{hz} Hz: worst error {worst:.2e}");
            assert!(worst < limit, "{hz} Hz: worst error {worst}");
        }
        let x = sine(96_000, 1000.0);
        // no clock error: the input itself
        let same = Channel::run(ChannelParams::default(), &x);
        assert_eq!(same, x);
    }

    #[test]
    fn a_wandering_clock_follows_its_sine_in_any_pieces() {
        // 1 kHz through 0 +- 1500 ppm over a 4 s period: sample j reads the input at
        // position(j) (the closed form); the same in pieces
        let x = sine(48000 * 6, 1000.0);
        let (a, t) = (1500.0, 4.0);
        let p = ChannelParams { clock_wander: Some((a, t)), ..Default::default() };
        let y = Channel::run(p.clone(), &x);
        let w = 2.0 * std::f64::consts::PI / (t * FS);
        let worst = (100..y.len() - 100).map(|j| {
            let pos = j as f64 + a * 1e-6 * (1.0 - (w * j as f64).cos()) / w;
            (y[j] - 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * pos / FS).sin()).abs()
        }).fold(0.0f64, f64::max);
        assert!(worst < 2e-5, "worst error {worst}");
        // the largest shift is 2 A 1e-6 / w samples (here 1.9 ms): the clock really moved
        assert!(2.0 * a * 1e-6 / w / FS > 0.0019);
        let mut ch = Channel::new(p);
        let mut parts = Vec::new();
        for piece in x.chunks(7777) {
            parts.extend(ch.process(piece));
        }
        parts.extend(ch.flush());
        assert_eq!(y, parts);
    }

    #[test]
    fn dropouts_mute_about_rate_times_duration() {
        let x = vec![1.0; 48000 * 600]; // 10 minutes
        let y = Channel::run(ChannelParams { dropouts: Some((0.5, 0.1)), seed: 3, ..Default::default() }, &x);
        let muted = y.iter().filter(|&&v| v == 0.0).count() as f64 / y.len() as f64;
        // 0.5 / s x 0.1 s = 5 % (a little less where events overlap)
        assert!((0.04..0.055).contains(&muted), "{muted}");
    }
}
