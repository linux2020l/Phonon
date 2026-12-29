//! OFDM receiver for one block (PROTOCOL 6.3 receiver behaviour, 15), step by step:
//! frequency shift, FFT per symbol, timing slope, residual
//! frequency, common phase, the channel (a plain average; crate::wiener), noise, SNR,
//! equalisation, soft and hard bits, quality per byte.
//!
//! A receiver algorithm: "equivalent", not bit-exact (ARCHITECTURE 2). The FFTs, sin / cos /
//! atan2 of another implementation may differ in the last bits; the first Python receiver
//! (until 2026-12-04, tag python-reference-last) matched within a tolerance, the decoded
//! bytes exactly.

use rustfft::num_complex::Complex64;
use rustfft::FftPlanner;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::demap::{hard_demap, soft_demap, Pam};
use crate::ofdm::{Modulation, OfdmModem, SAMPLE_RATE};
use crate::wiener;

/// Diagnostics only (examples/constellation.rs): one demodulated block as the receiver saw
/// it, handed to a sink when one is set. Nothing in the receiver reads it back; with no
/// sink (the default, and always in the apps) it costs one atomic load per block.
pub struct BlockDump<'a> {
    pub profile: &'static str,
    pub fft_size: usize,
    /// FFT bin of every carrier (frequency = bin * 48000 / fft_size)
    pub carriers: &'a [usize],
    /// bits per point on every carrier (uneven modems differ by carrier)
    pub carrier_bpc: Vec<usize>,
    /// the block's first sample in the receiver's buffer (a retry has the same one)
    pub start: usize,
    pub n_sym: usize,
    /// equalised data points, symbol by symbol, carriers ascending
    pub z: &'a [Complex64],
    /// the nearest constellation point of each (a hard decision: decision-directed EVM)
    pub ideal: Vec<Complex64>,
    /// soft-bit weights (0 = a dropout symbol)
    pub weights: &'a [f64],
    pub pos_sym: &'a [usize],
    pub pos_car: &'a [usize],
    /// the block's channel per carrier from the pilots (0 = no pilot look)
    pub channel: &'a [Complex64],
    /// pilot noise per carrier (smoothed, the receiver's own estimate)
    pub pilot_noise: &'a [f64],
    pub snr_db: Option<f64>,
}

type DumpSink = Box<dyn Fn(&BlockDump) + Send + Sync>;
static DUMP_ON: AtomicBool = AtomicBool::new(false);
static DUMP_SINK: Mutex<Option<DumpSink>> = Mutex::new(None);

/// Set (Some) or clear (None) the sink of every OFDM block demodulated from now on, on
/// any thread (diagnostics; see BlockDump).
pub fn set_block_dump(sink: Option<DumpSink>) {
    let on = sink.is_some();
    *DUMP_SINK.lock().unwrap() = sink;
    DUMP_ON.store(on, Ordering::SeqCst);
}

/// The channel `lead` (0: not known there) with the phase, the delay and the level of `pilots`, the same channel where `looks` > 0.
fn on_the_pilots(lead: &[Complex64], pilots: &[Complex64], looks: &[f64]) -> Vec<Complex64> {
    let nc = lead.len();
    let both = |j: usize| looks[j] > 0.0 && lead[j].norm() > 0.0;
    let mut turn: Vec<Complex64> = (0..nc).map(|j| if both(j) { pilots[j] * lead[j].conj() * looks[j] } else { Complex64::new(0.0, 0.0) }).collect();
    // the slope from neighbours first, then from ever longer steps: what is left never wraps
    let mut slope = 0.0;
    for lag in (2..11).map(|b| 1 << b).filter(|&l| l < nc) {
        let t = angle((0..nc - lag).map(|j| turn[j + lag] * turn[j].conj()).sum()) / lag as f64;
        slope += t;
        turn.iter_mut().enumerate().for_each(|(j, v)| *v *= cis(-t * j as f64));
    }
    let phase = angle(turn.iter().sum());
    let power = |x: &[Complex64]| (0..nc).filter(|&j| both(j)).map(|j| x[j].norm_sqr()).sum::<f64>();
    let gain = (power(pilots) / power(lead).max(1e-300)).sqrt();
    (0..nc).map(|j| lead[j] * cis(slope * j as f64 + phase) * gain).collect()
}

/// The nearest point of modulation `m` to `z` (the hard decision, as demap_points takes it).
fn nearest_point(m: &Modulation, z: Complex64) -> Complex64 {
    match &m.pam {
        None => Complex64::new(if z.re < 0.0 { -1.0 } else { 1.0 }, 0.0),
        Some((levels, _)) => {
            let near = |v: f64| *levels.iter().min_by(|a, b| (v - **a).abs().total_cmp(&(v - **b).abs())).unwrap();
            Complex64::new(near(z.re / m.scale) * m.scale, near(z.im / m.scale) * m.scale)
        }
    }
}

/// The noise estimate's smoothing, floor and SNR bias (receiver tuning, not normative).
const NOISE_SMOOTH_CARRIERS: usize = 8;

/// Short holes (DESIGN E31): a symbol whose FFT window has a 5 ms stretch below
/// HOLE_LOW x the block's median level (a 20 ms dropout inside a 100 ms symbol) or above
/// HOLE_HIGH x (a click). Its pilots keep ~0.8 of their level, above the 0.4 dropout
/// test, but they are smeared (the hole spreads every carrier over its neighbours): in
/// the estimates they made the whole block's channel wrong (air-256qam: EVM 28 -> 18 dB
/// on all symbols). Such a symbol is kept out of the estimates; its soft bits stay,
/// weighted by its own pilots' scatter around the channel of the others.
const HOLE_WINDOW: usize = 240;
const HOLE_LOW: f64 = 0.35;
const HOLE_HIGH: f64 = 4.0;
const NOISE_FLOOR: f64 = 0.1;

fn snr_bias_db(profile: &str) -> f64 {
    match profile {
        "narrow" | "ultra" | "ultra-room" | "ultra-move" => 1.0,
        "room" | "room-firm" => 1.6,
        "air" | "air80" | "room-move" | "extreme" => 2.1,
        _ => 1.5,
    }
}

/// The live constellation view keeps at most this many of a block's points (air: ~12 000).
pub const VIEW_POINTS: usize = 2048;

/// A block's equalised data points for the live constellation view: a display copy,
/// nothing in the receiver reads it. Fixed size whatever comes from the air.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Constellation {
    /// bits per point (1 = BPSK, 4 = 16QAM ...); 0 = no points (FSK)
    pub bpc: usize,
    /// re, im, re, im ...; 1000 = the outermost ideal point, so the ideal grid is
    /// 2^(bpc / 2) even steps from -1000 to 1000 on both axes (BPSK: +-1000, 0)
    pub points: Vec<i16>,
    /// how much the decoder trusts each point: 255 = at least the block's middle one, less in a fade
    pub trust: Vec<u8>,
    /// the SNR of an even channel that would carry as much ([`even_snr_db`]): the number to show. The receiver and
    /// the two-way link keep [`DemodResult::snr_db`], which their thresholds were measured with
    pub snr_db: Option<f64>,
    /// an M-FSK block's symbol map instead of points (mfsk::SymbolMap)
    pub symbols: Option<crate::mfsk::SymbolMap>,
}

impl Constellation {
    /// Evenly picked points of modulation `m`; `which`: their indices in `z` and in the soft bits' `weights`.
    fn of(m: &Modulation, z: &[Complex64], weights: &[f64], which: &[usize]) -> Constellation {
        let outer = m.scale * m.pam.as_ref().map_or(1.0, |(l, _)| l.len() as f64 - 1.0);
        let n = which.len().min(VIEW_POINTS);
        // (a float -> i16 cast saturates: a wild point lands on the edge, NaN on 0)
        let milli = |v: f64| (v / outer * 1000.0) as i16;
        let picked: Vec<usize> = (0..n).map(|i| which[i * which.len() / n]).collect();
        let points = picked.iter().map(|&i| z[i]).flat_map(|c| [milli(c.re), milli(c.im)]).collect();
        let w: Vec<f64> = picked.iter().map(|&i| weights[i]).collect();
        let middle = median(&w).max(1e-30);
        let u: Vec<f64> = w.iter().map(|v| v / middle).collect();
        let zs: Vec<Complex64> = picked.iter().map(|&i| z[i] / m.scale).collect();
        Constellation { bpc: m.bpc, points, trust: u.iter().map(|v| (v * 255.0) as u8).collect(), snr_db: even_snr_db(m, &zs, &u), symbols: None }
    }
}

/// What one block gives.
#[derive(Debug, Clone)]
pub struct DemodResult {
    pub data: Vec<u8>,
    pub quality: Vec<f64>,
    pub timing_offset: f64,
    pub llr: Vec<f64>,
    pub residual_hz: f64,
    pub channel: Vec<Complex64>,
    pub channel_looks: Vec<f64>,
    pub snr_db: Option<f64>,
    /// how fast the channel changes, radians a second (wiener::Cells::turns): what tells a movement
    pub turns: Option<f64>,
    /// for the display only
    pub view: Constellation,
}

/// numpy's median (the mean of the two middle values for an even count).
pub fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let n = s.len();
    if n == 0 {
        return f64::NAN;
    }
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

fn angle(c: Complex64) -> f64 {
    c.im.atan2(c.re)
}

fn cis(phi: f64) -> Complex64 {
    Complex64::new(phi.cos(), phi.sin())
}

/// np.interp(x, xp, fp) for integer points: clamped to the end values outside xp.
fn interp(x: f64, xp: &[f64], fp: &[f64]) -> f64 {
    if x <= xp[0] {
        return fp[0];
    }
    if x >= xp[xp.len() - 1] {
        return fp[fp.len() - 1];
    }
    let i = xp.partition_point(|&v| v <= x) - 1;
    fp[i] + (fp[i + 1] - fp[i]) * (x - xp[i]) / (xp[i + 1] - xp[i])
}

/// Box sum over +-t rows and +-f columns with zeros outside (scipy convolve1d, mode
/// "constant", kernel of ones), of an (rows x cols) array.
fn box_sum<T: Copy + Default + std::ops::Add<Output = T>>(a: &[T], rows: usize, cols: usize,
                                                         t: usize, f: usize) -> Vec<T> {
    let mut tmp = vec![T::default(); rows * cols];
    for r in 0..rows {
        let (lo, hi) = (r.saturating_sub(t), (r + t).min(rows - 1));
        for c in 0..cols {
            let mut acc = T::default();
            for rr in lo..=hi {
                acc = acc + a[rr * cols + c];
            }
            tmp[r * cols + c] = acc;
        }
    }
    if f == 0 {
        return tmp;
    }
    let mut out = vec![T::default(); rows * cols];
    for r in 0..rows {
        for c in 0..cols {
            let (lo, hi) = (c.saturating_sub(f), (c + f).min(cols - 1));
            let mut acc = T::default();
            for cc in lo..=hi {
                acc = acc + tmp[r * cols + cc];
            }
            out[r * cols + c] = acc;
        }
    }
    out
}

/// Weighted box average: (average, total weight); average 0 where the weight is 0.
fn weighted_average(x: &[Complex64], w: &[f64], rows: usize, cols: usize, f: usize,
                    t: usize) -> (Vec<Complex64>, Vec<f64>) {
    let wx: Vec<Complex64> = x.iter().zip(w).map(|(a, &b)| a * b).collect();
    let num = box_sum(&wx, rows, cols, t, f);
    let den = box_sum(w, rows, cols, t, f);
    let avg = num.iter().zip(&den)
        .map(|(n, &d)| if d > 0.0 { n / d.max(1e-12) } else { Complex64::new(0.0, 0.0) })
        .collect();
    (avg, den)
}

/// The frequency smoothing (0 ..= max_f carriers each side) with the smallest expected
/// error of the channel estimate in this block (receiver behaviour, DESIGN E47).
///
/// Smoothing across carriers trades noise for bias: averaging 2f + 1 carriers cuts the
/// estimate's noise, but where the channel changes from carrier to carrier (an echo, even
/// one inside the guard, or a steep response edge) the average is no longer the carrier's
/// own value. Both parts are measured on the block's pilots, nothing is assumed:
/// - sigma2: the pilots' scatter around their carrier's block mean m_j (looks L_j);
/// - bias of f: |m_j - M_j|^2, M_j = the looks-weighted mean of m over +-f carriers
///   (S_j looks). That difference also holds noise, sigma2 (1/L_j - 1/S_j) on average,
///   which is taken off so a flat channel shows no bias;
/// - noise of f: sigma2 / (looks in the estimate's +-t symbols x +-f carriers box), the
///   same box weighted_average sums.
/// The smallest bias + noise wins; a tie keeps the wider smoothing (the profile's own).
fn choose_freq_smooth(x: &[Complex64], w: &[f64], rows: usize, cols: usize, max_f: usize,
                      t: usize) -> usize {
    if max_f == 0 || cols == 0 {
        return max_f;
    }
    let looks: Vec<f64> = (0..cols).map(|j| (0..rows).map(|s| w[s * cols + j]).sum()).collect();
    let mean: Vec<Complex64> = (0..cols).map(|j| {
        if looks[j] > 0.0 {
            (0..rows).map(|s| x[s * cols + j] * w[s * cols + j]).sum::<Complex64>() / looks[j]
        } else {
            Complex64::new(0.0, 0.0)
        }
    }).collect();
    let scatter: f64 = (0..rows * cols).map(|i| (x[i] - mean[i % cols]).norm_sqr() * w[i]).sum();
    let dof: f64 = looks.iter().map(|&l| (l - 1.0).max(0.0)).sum();
    if dof < 1.0 {
        return max_f; // too few pilots to judge: the profile's smoothing
    }
    let sigma2 = scatter / dof;
    let seen: Vec<usize> = (0..cols).filter(|&j| looks[j] > 0.0).collect();
    let mut best = (f64::INFINITY, max_f);
    // from the widest down: a later f must be strictly better to replace it
    for f in (0..=max_f).rev() {
        let mut bias = 0.0;
        for &j in &seen {
            let (lo, hi) = (j.saturating_sub(f), (j + f).min(cols - 1));
            let s: f64 = looks[lo..=hi].iter().sum();
            let m: Complex64 = (lo..=hi).map(|k| mean[k] * looks[k]).sum::<Complex64>() / s;
            bias += (mean[j] - m).norm_sqr() - sigma2 * (1.0 / looks[j] - 1.0 / s);
        }
        let den = box_sum(w, rows, cols, t, f);
        let cells: Vec<f64> = den.iter().filter(|&&d| d > 0.0).map(|&d| sigma2 / d).collect();
        let noise = cells.iter().sum::<f64>() / (cells.len() as f64).max(1.0);
        let err = bias / seen.len() as f64 + noise;
        if err < best.0 {
            best = (err, f);
        }
    }
    best.1
}

/// Per-carrier mean of total / count over +-half carriers,
/// floored at NOISE_FLOOR x its median.
pub(crate) fn smooth_carriers(total: &[f64], count: &[f64], half: usize) -> Vec<f64> {
    let n = total.len();
    let win = |v: &[f64], j: usize| v[j.saturating_sub(half)..(j + half + 1).min(n)].iter().sum::<f64>();
    let num: Vec<f64> = (0..n).map(|j| win(total, j)).collect();
    let den: Vec<f64> = (0..n).map(|j| win(count, j)).collect();
    let mean: Vec<f64> = num.iter().zip(&den).map(|(a, &b)| a / b.max(1e-12)).collect();
    let seen: Vec<f64> = mean.iter().zip(&den).filter(|(_, &d)| d > 0.0).map(|(&m, _)| m).collect();
    let med = if seen.is_empty() { 1.0 } else { median(&seen) };
    mean.iter().zip(&den)
        .map(|(&m, &d)| (if d > 0.0 { m } else { med }).max(NOISE_FLOOR * med.max(1e-30)))
        .collect()
}

/// A carrier this many times noisier than the median of its window is hit by a tone. Not less: an
/// echo makes some carriers truly 4 - 10 times noisier. With 4, narrow-4096qam in a late echo decoded 53
/// codewords instead of 73 (in a short one a few more, and some recordings too); with 10 nothing
/// changes without a tone, and the tone is found as well (DESIGN E83).
const TONE_NOISE: f64 = 10.0;

/// [`smooth_carriers`] where a steady tone (a whistle, a carrier on HF) may sit on one carrier: that
/// one keeps its own noise and is left out of its neighbours' mean. In the plain mean it made all 17
/// carriers of the window look noisy: their good soft bits were thrown away, its own trusted too much
/// (narrow-64qam with a tone 15 dB under the signal: 3 dB, DECISIONS B26).
fn noise_beside_tones(total: &[f64], count: &[f64], half: usize) -> Vec<f64> {
    let n = total.len();
    let own: Vec<Option<f64>> = total.iter().zip(count).map(|(t, &c)| (c > 0.0).then(|| t / c)).collect();
    let seen: Vec<f64> = own.iter().flatten().copied().collect();
    let med = if seen.is_empty() { 1.0 } else { median(&seen) }.max(1e-30);
    (0..n).map(|j| {
        let window: Vec<(f64, f64)> = (j.saturating_sub(half)..(j + half + 1).min(n))
            .filter_map(|i| own[i].map(|v| (v, count[i]))).collect();
        if window.is_empty() {
            return med;
        }
        let limit = TONE_NOISE * median(&window.iter().map(|x| x.0).collect::<Vec<f64>>());
        let (sum, looks) = window.iter().filter(|x| x.0 <= limit).fold((0.0, 0.0), |s, x| (s.0 + x.0 * x.1, s.1 + x.1));
        own[j].filter(|&v| v > limit).unwrap_or(sum / looks.max(1e-12)).max(NOISE_FLOOR * med)
    }).collect()
}

/// The receiver's errors.
/// A block's cells, symbol by symbol, carriers ascending, with its timing and phases taken out: what was
/// received, the channel, and the squared error to expect (1e30: nothing is known). For rounds.rs.
#[derive(Default)]
pub struct BlockCells {
    pub y: Vec<Complex64>,
    pub h: Vec<Complex64>,
    pub error: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DemodError {
    TooShort,
}

impl OfdmModem {
    /// Demodulate one block of `n_bytes` starting at `start`.
    pub fn demodulate_block(&self, samples: &[f64], start: usize, n_bytes: usize,
                            freq_offset_hz: f64, clock_ratio: Option<f64>,
                            channel_prior: Option<(&[Complex64], &[f64])>)
                            -> Result<DemodResult, DemodError> {
        self.demodulate_inner(samples, start, n_bytes, freq_offset_hz, clock_ratio, channel_prior, None, None, None)
    }

    /// [`Self::demodulate_block`] of a block right behind a symbol whose sound is known (its last `fft` samples and what is
    /// before them): that one shows the channel at every carrier it has, a few pilots only some (DECISIONS B47).
    pub fn demodulate_led(&self, samples: &[f64], start: usize, n_bytes: usize, freq_offset_hz: f64, clock_ratio: Option<f64>,
                          (sound, fft): (&[f64], usize)) -> Result<DemodResult, DemodError> {
        let lead = self.seen_through(samples, start, sound, fft);
        self.demodulate_inner(samples, start, n_bytes, freq_offset_hz, clock_ratio, None, None, None, lead.as_deref())
    }

    /// [`Self::demodulate_block`] with what the blocks before it showed of every carrier (0: nothing): a block of 4 symbols has one
    /// pilot a carrier.
    pub fn demodulate_after(&self, samples: &[f64], start: usize, n_bytes: usize, freq_offset_hz: f64, clock_ratio: Option<f64>,
                            channel: &[Complex64]) -> Result<DemodResult, DemodError> {
        self.demodulate_inner(samples, start, n_bytes, freq_offset_hz, clock_ratio, None, None, None, Some(channel))
    }

    /// The channel at this modem's carriers by the known `sound` that ends where the block starts (0: not seen there).
    /// Divided by the sound as it was sent, clipped peaks and all: the transmitter's own noise is no error here.
    fn seen_through(&self, samples: &[f64], start: usize, sound: &[f64], n: usize) -> Option<Vec<Complex64>> {
        let b = self.profile.backoff;
        let got = samples.get(start.checked_sub(n + b)?..start - b)?;
        let sent = sound.get(sound.len().checked_sub(n + b)?..sound.len() - b)?;
        let step = self.profile.fft_size / n;
        let fft = FftPlanner::<f64>::new().plan_fft_forward(n);
        let spectrum = |x: &[f64]| {
            let mut a: Vec<Complex64> = x.iter().map(|&v| Complex64::new(v, 0.0)).collect();
            fft.process(&mut a);
            a
        };
        let (got, sent) = (spectrum(got), spectrum(sent));
        let there: Vec<f64> = self.carriers.iter().filter(|&&k| k % step == 0).map(|&k| sent[k / step].norm()).collect();
        let least = 0.4 * median(&there);
        Some(self.carriers.iter().map(|&k| if k % step == 0 && sent[k / step].norm() > least { got[k / step] / sent[k / step] }
            else { Complex64::new(0.0, 0.0) }).collect())
    }

    /// The same block's cells (`error` empty: this modem's channel is no estimate of each cell).
    pub fn demodulate_cells(&self, samples: &[f64], start: usize, n_bytes: usize, freq_offset_hz: f64,
                            clock_ratio: Option<f64>) -> Result<BlockCells, DemodError> {
        let mut cells = BlockCells::default();
        self.demodulate_inner(samples, start, n_bytes, freq_offset_hz, clock_ratio, None, None, Some(&mut cells), None)?;
        Ok(cells)
    }

    /// The analog modem's reading (analog.AnalogOfdm.demodulate_values): the block's
    /// equalised data points z and their soft-bit weights (the reference captures both
    /// where it would demap them), and the timing offset.
    pub fn demodulate_values(&self, samples: &[f64], start: usize, n_bytes: usize, freq_offset_hz: f64,
                             clock_ratio: Option<f64>) -> Result<(Vec<Complex64>, Vec<f64>, f64), DemodError> {
        let mut cap = (vec![], vec![]);
        let r = self.demodulate_inner(samples, start, n_bytes, freq_offset_hz, clock_ratio, None, Some(&mut cap), None, None)?;
        Ok((cap.0, cap.1, r.timing_offset))
    }

    /// The frequency offset left in a block after `freq_offset_hz`, from its cyclic
    /// prefixes (DESIGN E32): the prefix is a copy of the symbol's end, so on a channel
    /// that does not change within a symbol, prefix sample i and sample i + N differ only
    /// by the turn 2*pi*offset*N/fs (every carrier makes whole turns in N samples). Only
    /// the second half of each prefix is used: the first carries the previous symbol's
    /// echo. An echo within that half does not bias the turn; a longer one dilutes it and
    /// biases it a little (the signal's own correlation at the echo's lag): in E32's rooms
    /// 0.02 Hz median, 0.11 Hz at worst for room (45 ms prefix), 0.2 / 2 Hz for narrow
    /// (8 ms), against the preamble's 0.6 / 5.5 Hz (its 50 ms tones never settle).
    /// Unambiguous within +-fs / (2N): 6.25 Hz for room / air, 12.5 Hz for narrow.
    /// Returns (offset Hz to add to freq_offset_hz, coherence 0..1), or None when the
    /// block's audio is not all there.
    pub fn cp_offset(&self, samples: &[f64], start: usize, n_bytes: usize, freq_offset_hz: f64)
                     -> Option<(f64, f64)> {
        let p = &self.profile;
        let n = p.fft_size;
        let sym = p.symbol();
        let n_sym = self.n_symbols(n_bytes);
        let len = n_sym * sym;
        let half = p.cp / 2;
        if n_sym == 0 || half == 0 || start + len > samples.len() {
            return None;
        }
        // Analytic signal of the block, only the carriers' band (+-20 Hz for the offset
        // itself): out-of-band noise and other signals would only dilute the turn.
        let mut planner = FftPlanner::<f64>::new();
        let mut a: Vec<Complex64> = samples[start..start + len].iter().map(|&v| Complex64::new(v, 0.0)).collect();
        planner.plan_fft_forward(len).process(&mut a);
        let (k_lo, k_hi) = (*self.carriers.first()? as f64, *self.carriers.last()? as f64);
        let hz = |k: f64| k * SAMPLE_RATE / n as f64 + freq_offset_hz;
        let bin = |f: f64| f * len as f64 / SAMPLE_RATE;
        let (lo, hi) = (bin(hz(k_lo) - 20.0).floor().max(1.0) as usize, bin(hz(k_hi) + 20.0).ceil() as usize);
        for (i, c) in a.iter_mut().enumerate() {
            if i < lo || i > hi.min(len.div_ceil(2) - 1) {
                *c = Complex64::new(0.0, 0.0);
            }
        }
        planner.plan_fft_inverse(len).process(&mut a);
        let w = -2.0 * std::f64::consts::PI * freq_offset_hz / SAMPLE_RATE;
        let z = |i: usize| a[i] * cis(w * i as f64);
        let (mut acc, mut pa, mut pb) = (Complex64::new(0.0, 0.0), 0.0, 0.0);
        for s in 0..n_sym {
            for i in s * sym + p.cp - half..s * sym + p.cp {
                let (x, y) = (z(i), z(i + n));
                acc += x.conj() * y;
                pa += x.norm_sqr();
                pb += y.norm_sqr();
            }
        }
        if pa <= 0.0 || pb <= 0.0 {
            return None;
        }
        let offset = acc.arg() / (2.0 * std::f64::consts::PI * n as f64 / SAMPLE_RATE);
        Some((offset, acc.norm() / (pa * pb).sqrt()))
    }

    /// How many samples later than the symbols themselves this block is taken (negative: earlier), by its cyclic prefixes
    /// alone: x(t) and x(t + N) are the same from where the echo of the symbol before has died to the prefix's end, and the
    /// end is sharp. For a block whose preamble was timed by an echo stronger than the first sound (run 55: 26 and 32 ms late,
    /// 0 of 144 codewords): the pilots, `pilot_spacing` carriers apart, see the timing only modulo N / pilot_spacing
    /// (26.7 ms) and call such a window exact. None: not all of the audio is there, or no prefix stands out.
    pub fn cp_late(&self, samples: &[f64], start: usize, n_bytes: usize) -> Option<i64> {
        const RUN: usize = 240; // the match is summed over 5 ms
        const LEAST_MATCH: f64 = 0.25;
        const SAME: f64 = 0.8; // of the best match: still the prefix
        let p = &self.profile;
        let (n, sym) = (p.fft_size, p.symbol());
        let n_sym = self.n_symbols(n_bytes);
        let len = n_sym * sym;
        if n_sym < 3 || p.cp < 2 * RUN || start + len > samples.len() { return None; }
        let mut planner = FftPlanner::<f64>::new();
        let mut a: Vec<Complex64> = samples[start..start + len].iter().map(|&v| Complex64::new(v, 0.0)).collect();
        planner.plan_fft_forward(len).process(&mut a);
        let bin = |k: usize| k * len / n;
        let (lo, hi) = (bin(*self.carriers.first()?), bin(*self.carriers.last()?));
        for (i, c) in a.iter_mut().enumerate() { if i < lo || i > hi { *c = Complex64::new(0.0, 0.0); } }
        planner.plan_fft_inverse(len).process(&mut a);
        // folded by the symbol: whole symbols only, or the seam would show
        let (mut c, mut e) = (vec![Complex64::new(0.0, 0.0); sym], vec![0.0; sym]);
        for i in 0..(n_sym - 1) * sym {
            let (x, y) = (a[i], a[i + n]);
            c[i % sym] += x.conj() * y;
            e[i % sym] += (x.norm_sqr() + y.norm_sqr()) / 2.0;
        }
        let (mut sc, mut se) = ((0..RUN).map(|i| c[i]).sum::<Complex64>(), e[..RUN].iter().sum::<f64>());
        let matched: Vec<f64> = (0..sym).map(|i| {
            let v = sc.norm() / se.max(1e-30);
            sc += c[(i + RUN) % sym] - c[i];
            se += e[(i + RUN) % sym] - e[i];
            v
        }).collect();
        let best = matched.iter().copied().fold(0.0, f64::max);
        if best < LEAST_MATCH { return None; }
        // the longest run of it round the circle; its last sample is the prefix's end
        let from = matched.iter().position(|&v| v < SAME * best)?;
        let (mut longest, mut end, mut run) = (0, 0, 0);
        for i in 1..=sym {
            if matched[(from + i) % sym] >= SAME * best { run += 1; } else {
                if run > longest { (longest, end) = (run, from + i - 1 + RUN); }
                run = 0;
            }
        }
        let late = (p.cp as i64 - end as i64).rem_euclid(sym as i64);
        Some(if late > sym as i64 / 2 { late - sym as i64 } else { late })
    }

    #[allow(clippy::too_many_arguments)]
    fn demodulate_inner(&self, samples: &[f64], start: usize, n_bytes: usize,
                        freq_offset_hz: f64, clock_ratio: Option<f64>,
                        channel_prior: Option<(&[Complex64], &[f64])>,
                        capture: Option<&mut (Vec<Complex64>, Vec<f64>)>,
                        block_cells: Option<&mut BlockCells>, lead: Option<&[Complex64]>)
                        -> Result<DemodResult, DemodError> {
        let p = &self.profile;
        let n = p.fft_size;
        let nc = self.carriers.len();
        let ps = p.pilot_spacing;
        let sym = p.symbol();
        let n_sym = self.n_symbols(n_bytes);
        let len = n_sym * sym;
        if start + len > samples.len() {
            return Err(DemodError::TooShort);
        }
        let mut planner = FftPlanner::<f64>::new();
        let mut seg: Vec<f64> = samples[start..start + len].to_vec();

        // Frequency offset: analytic signal (scipy hilbert) shifted, real part.
        if freq_offset_hz != 0.0 {
            let fwd = planner.plan_fft_forward(len);
            let inv = planner.plan_fft_inverse(len);
            let mut a: Vec<Complex64> = seg.iter().map(|&v| Complex64::new(v, 0.0)).collect();
            fwd.process(&mut a);
            for (i, c) in a.iter_mut().enumerate() {
                let h = if i == 0 || (len % 2 == 0 && i == len / 2) {
                    1.0
                } else if i < len.div_ceil(2) {
                    2.0
                } else {
                    0.0
                };
                *c *= h / len as f64;
            }
            inv.process(&mut a);
            for (i, (v, c)) in seg.iter_mut().zip(&a).enumerate() {
                let t = i as f64 / SAMPLE_RATE;
                *v = (c * cis(-2.0 * std::f64::consts::PI * freq_offset_hz * t)).re;
            }
        }

        // FFT windows start `backoff` samples before the end of each prefix; undo the known
        // phase slope that this early start gives.
        let b = p.backoff;
        let fft = planner.plan_fft_forward(n);
        let mut y = vec![Complex64::new(0.0, 0.0); n_sym * nc];
        let mut buf = vec![Complex64::new(0.0, 0.0); n];
        // (and undo the carrier turn of BPSK data modems, PROTOCOL 6.3: from here on every
        // cell is as if it had been sent unturned)
        let unrot: Vec<Complex64> = self.carriers.iter().enumerate()
            .map(|(j, &k)| {
                let r = cis(2.0 * std::f64::consts::PI * k as f64 * b as f64 / n as f64);
                match &self.turn {
                    Some(t) => r * t[j].conj(),
                    None => r,
                }
            })
            .collect();
        for s in 0..n_sym {
            let o = s * sym + p.cp - b;
            for (c, &v) in buf.iter_mut().zip(&seg[o..o + n]) {
                *c = Complex64::new(v, 0.0);
            }
            fft.process(&mut buf);
            for (j, &k) in self.carriers.iter().enumerate() {
                y[s * nc + j] = buf[k] * unrot[j];
            }
        }

        let is_pilot = |s: usize, j: usize| self.is_pilot(s, j);
        let mut obs = vec![Complex64::new(0.0, 0.0); n_sym * nc];
        for s in 0..n_sym {
            for j in 0..nc {
                if is_pilot(s, j) {
                    obs[s * nc + j] = y[s * nc + j] / Self::pilot_value(s, j);
                }
            }
        }
        // Pilots of each symbol, in carrier order (hp), and their carrier bins (row 0: kp0).
        let hp: Vec<Vec<Complex64>> = (0..n_sym)
            .map(|s| (0..nc).filter(|&j| is_pilot(s, j)).map(|j| obs[s * nc + j]).collect())
            .collect();
        let kp0: Vec<usize> = (0..nc).filter(|&j| is_pilot(0, j)).map(|j| self.carriers[j]).collect();

        // Symbols inside a dropout must not be averaged into their neighbours.
        let level: Vec<f64> = hp.iter()
            .map(|r| (r.iter().map(|c| c.norm_sqr()).sum::<f64>() / r.len() as f64).sqrt())
            .collect();
        let med_level = median(&level).max(1e-12);
        let rel_level: Vec<f64> = level.iter().map(|l| l / med_level).collect();
        let mut good: Vec<bool> = rel_level.iter().map(|&r| r > 0.4).collect();
        // Short holes and clicks (HOLE_*): out of the estimates, but not erased (hole).
        let rms: Vec<Vec<f64>> = (0..n_sym).map(|s| {
            let o = s * sym + p.cp - b;
            seg[o..o + n].chunks(HOLE_WINDOW)
                .map(|c| (c.iter().map(|v| v * v).sum::<f64>() / c.len() as f64).sqrt()).collect()
        }).collect();
        let all: Vec<f64> = rms.iter().flatten().cloned().collect();
        let m = median(&all).max(1e-12);
        let mut hole = vec![false; n_sym];
        for s in 0..n_sym {
            let lo = rms[s].iter().cloned().fold(f64::INFINITY, f64::min);
            let hi = rms[s].iter().cloned().fold(0.0, f64::max);
            if good[s] && (lo < HOLE_LOW * m || hi > HOLE_HIGH * m) {
                hole[s] = true;
                good[s] = false;
            }
        }
        let any_good = good.iter().any(|&g| g);

        // 1) Timing: phase slope between neighbouring pilots exactly ps carriers apart.
        let near: Vec<bool> = kp0.windows(2).map(|w| w[1] - w[0] == ps).collect();
        let pairs: Vec<Complex64> = hp.iter()
            .map(|r| (0..near.len()).filter(|&i| near[i]).map(|i| r[i + 1] * r[i].conj()).sum())
            .collect();
        let s_idx: Vec<f64> = (0..n_sym).map(|s| s as f64 - (n_sym as f64 - 1.0) / 2.0).collect();
        let rate = match clock_ratio {
            Some(r) => -2.0 * std::f64::consts::PI * ps as f64 * (r - 1.0) * sym as f64 / n as f64,
            None => 0.0,
        };
        let centred: Vec<Complex64> = pairs.iter().zip(&s_idx).map(|(c, &si)| c * cis(-rate * si)).collect();
        let base: Complex64 = if any_good {
            centred.iter().zip(&good).map(|(c, &g)| if g { *c } else { Complex64::new(0.0, 0.0) }).sum()
        } else {
            centred.iter().sum()
        };
        let local: Vec<Complex64> = if p.timing_per_symbol {
            let gw: Vec<f64> = good.iter().map(|&g| g as u8 as f64).collect();
            let (smooth, _) = weighted_average(&centred, &gw, n_sym, 1, 0, p.time_smooth);
            smooth.iter().zip(&centred).map(|(s, c)| if s.norm() > 0.0 { *s } else { *c }).collect()
        } else {
            vec![base; n_sym]
        };
        let slope: Vec<f64> = local.iter().zip(&s_idx).map(|(l, &si)| (angle(*l) + rate * si) / ps as f64).collect();
        let block_slope = angle(base) / ps as f64;
        let timing_offset = -block_slope * n as f64 / (2.0 * std::f64::consts::PI);
        let derot = |s: usize, j: usize| cis(-slope[s] * self.carriers[j] as f64);

        // Residual frequency: the phase turn between the same pilots ps symbols apart.
        let mut flat = vec![Complex64::new(0.0, 0.0); n_sym * nc];
        for s in 0..n_sym {
            for j in 0..nc {
                flat[s * nc + j] = obs[s * nc + j] * derot(s, j);
            }
        }
        let mut cturn = Complex64::new(0.0, 0.0);
        for s in 0..n_sym.saturating_sub(ps) {
            if good[s] && good[s + ps] {
                for j in (0..nc).filter(|&j| is_pilot(s, j)) {
                    cturn += flat[(s + ps) * nc + j] * flat[s * nc + j].conj();
                }
            }
        }
        let cpe_rate = if cturn.norm() > 0.0 { angle(cturn) / ps as f64 } else { 0.0 };
        let spin: Vec<Complex64> = s_idx.iter().map(|&si| cis(-cpe_rate * si)).collect();
        let obs_flat: Vec<Complex64> = (0..n_sym * nc).map(|i| flat[i] * spin[i / nc]).collect();

        // 2) Common phase per symbol, against each carrier's block average.
        let w: Vec<f64> = (0..n_sym * nc)
            .map(|i| (is_pilot(i / nc, i % nc) && good[i / nc]) as u8 as f64).collect();
        let looks: Vec<f64> = (0..nc).map(|j| (0..n_sym).map(|s| w[s * nc + j]).sum()).collect();
        let mut refc: Vec<Complex64> = (0..nc)
            .map(|j| (0..n_sym).map(|s| obs_flat[s * nc + j] * w[s * nc + j]).sum::<Complex64>()
                / looks[j].max(1e-12))
            .collect();
        let n_seen = looks.iter().filter(|&&l| l > 0.0).count();
        if n_seen > 0 && n_seen < nc {
            // carriers without a single pilot look: interpolated from those with one
            let seen: Vec<usize> = (0..nc).filter(|&j| looks[j] > 0.0).collect();
            let xp: Vec<f64> = seen.iter().map(|&j| j as f64).collect();
            let fr: Vec<f64> = seen.iter().map(|&j| refc[j].re).collect();
            let fi: Vec<f64> = seen.iter().map(|&j| refc[j].im).collect();
            refc = (0..nc).map(|j| Complex64::new(interp(j as f64, &xp, &fr), interp(j as f64, &xp, &fi))).collect();
        }
        let block_channel: Vec<Complex64> = (0..nc)
            .map(|j| if looks[j] > 0.0 { refc[j] } else { Complex64::new(0.0, 0.0) }).collect();
        let mut prior: Option<(Vec<Complex64>, &[f64])> = None;
        if let Some((ph, pl)) = channel_prior {
            let turn: Complex64 = (0..nc).map(|j| ph[j].conj() * block_channel[j] * looks[j]).sum();
            let rot = cis(angle(turn));
            let ph: Vec<Complex64> = ph.iter().map(|c| c * rot).collect();
            refc = (0..nc).map(|j| (refc[j] * looks[j] + ph[j] * pl[j]) / (looks[j] + pl[j]).max(1e-12)).collect();
            prior = Some((ph, pl));
        }
        let cpe: Vec<f64> = (0..n_sym)
            .map(|s| angle((0..nc).filter(|&j| is_pilot(s, j))
                .map(|j| obs_flat[s * nc + j] * refc[j].conj()).sum()))
            .collect();
        let aligned: Vec<Complex64> = (0..n_sym * nc).map(|i| obs_flat[i] * cis(-cpe[i / nc])).collect();

        // 3) Per-carrier channel over +-time_smooth symbols and +-f carriers, f at most the
        //    profile's freq_smooth: less where the channel changes from carrier to carrier.
        let f = choose_freq_smooth(&aligned, &w, n_sym, nc, p.freq_smooth, p.time_smooth);
        let (mut h, mut weight) = weighted_average(&aligned, &w, n_sym, nc, f, p.time_smooth);
        if let Some((ph, pl)) = &prior {
            for i in 0..n_sym * nc {
                let j = i % nc;
                h[i] = (h[i] * weight[i] + ph[j] * pl[j]) / (weight[i] + pl[j]).max(1e-12);
                weight[i] += pl[j];
            }
        }
        for i in 0..n_sym * nc {
            if weight[i] <= 0.0 {
                h[i] = refc[i % nc];
            }
        }
        let resid: Vec<f64> = (0..n_sym * nc).map(|i| (aligned[i] - h[i]).norm_sqr() * w[i]).collect();
        let resid_k: Vec<f64> = (0..nc).map(|j| (0..n_sym).map(|s| resid[s * nc + j]).sum()).collect();
        // (narrow only: the window is 17 of its 47 carriers; of air's 1564 a tone reaches few, and there
        // the plain mean decodes more of the recordings)
        let pilot_noise = if p.name == "narrow" { noise_beside_tones(&resid_k, &looks, NOISE_SMOOTH_CARRIERS) }
                          else { smooth_carriers(&resid_k, &looks, NOISE_SMOOTH_CARRIERS) };
        let mut snr_db = None;
        let seen_k: Vec<usize> = (0..nc).filter(|&j| looks[j] > 0.0).collect();
        if !seen_k.is_empty() {
            let ratio: Vec<f64> = seen_k.iter().map(|&j| {
                let noise = resid_k[j] / looks[j];
                let sig = (0..n_sym).map(|s| h[s * nc + j].norm_sqr()).sum::<f64>() / n_sym as f64;
                sig / noise.max(1e-30)
            }).collect();
            snr_db = Some(10.0 * median(&ratio).max(1e-30).log10() - snr_bias_db(p.name));
        }
        let r_sym: Vec<f64> = (0..n_sym).map(|s| {
            if hole[s] {
                // its pilots (not in the estimates) against the channel of the others
                let js: Vec<usize> = (0..nc).filter(|&j| is_pilot(s, j) && looks[j] > 0.0).collect();
                return js.iter().map(|&j| (aligned[s * nc + j] - h[s * nc + j]).norm_sqr()).sum::<f64>()
                    / (js.len() as f64).max(1.0);
            }
            let ws: f64 = (0..nc).map(|j| w[s * nc + j]).sum();
            (0..nc).map(|j| resid[s * nc + j]).sum::<f64>() / ws.max(1e-12)
        }).collect();
        // Only symbols whose noise can be seen: a carrier with ONE look, not smoothed with its
        // neighbours, is its own estimate and has no residual at all. In room-64qam's blocks of 5
        // symbols three are like that (the pilots repeat every 4): their median was 0, and the other
        // two symbols were divided by it, that is erased (DECISIONS B26).
        let seen = |s: usize| f > 0 || prior.is_some() || (0..nc).any(|j| w[s * nc + j] > 0.0 && looks[j] > 1.0);
        let r_good: Vec<f64> = (0..n_sym).filter(|&s| good[s] && seen(s)).map(|s| r_sym[s]).collect();
        let sym_med = if r_good.is_empty() { median(&r_sym) } else { median(&r_good) }.max(1e-30);
        let sym_noise: Vec<f64> = r_sym.iter().map(|r| r / sym_med).collect();
        // 4) The channel of every cell from the pilots around it (crate::wiener, DECISIONS B29), with
        //    the error to expect there. Step 3's plain average stays where another channel is
        //    given (a prior is one value a carrier), for the analog values (their weights are
        //    measured with it), and for the SNR shown. A carrier or a symbol whose pilots surprise
        //    (a whistle, a click) counts less, as in step 3.
        let (mut cell_error, mut turns): (Option<Vec<f64>>, _) = (None, None);
        if self.wiener && prior.is_none() && capture.is_none() && any_good {
            let seen_pilot: Vec<bool> = w.iter().map(|&v| v > 0.0).collect();
            let cells = match lead {
                // the known symbol as one more row before the block's own
                Some(lead) => {
                    let mut x = on_the_pilots(lead, &refc, &looks);
                    let mut seen: Vec<bool> = lead.iter().map(|v| v.norm() > 0.0).collect();
                    x.extend_from_slice(&aligned);
                    seen.extend_from_slice(&seen_pilot);
                    let mut cells = wiener::estimate(&x, &seen, n_sym + 1, &self.carriers, n, ps);
                    cells.h.drain(..nc);
                    cells.error.drain(..nc);
                    cells.surprise.drain(..nc);
                    cells
                }
                None => wiener::estimate(&aligned, &seen_pilot, n_sym, &self.carriers, n, ps),
            };
            let by_carrier: Vec<f64> = (0..nc).map(|j| (0..n_sym).map(|s| cells.surprise[s * nc + j]).sum()).collect();
            let carrier = if p.name == "narrow" { noise_beside_tones(&by_carrier, &looks, NOISE_SMOOTH_CARRIERS) }
                          else { smooth_carriers(&by_carrier, &looks, NOISE_SMOOTH_CARRIERS) };
            let symbol: Vec<f64> = (0..n_sym).map(|s| {
                let pilots: f64 = (0..nc).map(|j| w[s * nc + j]).sum();
                let sum: f64 = (0..nc).map(|j| cells.surprise[s * nc + j] / carrier[j]).sum();
                if pilots > 0.0 { (sum / pilots).max(1.0) } else { 1.0 }
            }).collect();
            cell_error = Some((0..n_sym * nc).map(|i| cells.error[i] * carrier[i % nc] * symbol[i / nc]).collect());
            turns = cells.turns.map(|t| t * SAMPLE_RATE / sym as f64);
            h = cells.h;
        }
        if let (Some(out), Some(e)) = (block_cells, &cell_error) {
            out.y = (0..n_sym * nc).map(|i| y[i] * derot(i / nc, i % nc) * spin[i / nc] * cis(-cpe[i / nc])).collect();
            out.h = h.clone();
            out.error = (0..n_sym * nc).map(|i| match i / nc {
                s if hole[s] => e[i] * sym_noise[s].max(1.0),
                s if good[s] => e[i],
                _ => 1e30,
            }).collect();
        }
        // put the phases back: h * exp(j cpe) * conj(derot * spin)
        for s in 0..n_sym {
            for j in 0..nc {
                h[s * nc + j] = h[s * nc + j] * cis(cpe[s]) * (derot(s, j) * spin[s]).conj();
            }
        }

        // Equalise the data points (row-major: symbol by symbol, carriers ascending).
        let mut z = Vec::new();
        let mut hd = Vec::new();
        let mut pos_sym = Vec::new();
        let mut pos_car = Vec::new();
        for s in 0..n_sym {
            for j in 0..nc {
                if !is_pilot(s, j) {
                    let hh = h[s * nc + j];
                    let den = if hh.norm() > 1e-12 { hh } else { Complex64::new(1e-12, 0.0) };
                    z.push(y[s * nc + j] / den);
                    hd.push(hh);
                    pos_sym.push(s);
                    pos_car.push(j);
                }
            }
        }
        // Soft-bit weights: |H|^2 / the cell's error (plain average: the pilot noise of its
        // carrier and symbol), scaled to |H|^2's median; dropouts.
        let h2: Vec<f64> = hd.iter().map(|c| c.norm_sqr()).collect();
        let mut weights: Vec<f64> = (0..h2.len()).map(|i| h2[i] / match &cell_error {
            Some(e) => e[pos_sym[i] * nc + pos_car[i]],
            None => pilot_noise[pos_car[i]],
        }).collect();
        let scale = median(&h2) / median(&weights).max(1e-30);
        for (i, wv) in weights.iter_mut().enumerate() {
            *wv *= scale;
            let s = pos_sym[i];
            *wv *= (good[s] || hole[s]) as u8 as f64;
            // (a hole's pilots are in no estimate: its noise is the scatter around the others' channel)
            if cell_error.is_none() || hole[s] {
                *wv /= sym_noise[s].max(1.0);
            }
        }
        if let Some(c) = capture {
            *c = (z.clone(), weights.clone());
        }

        let nb = n_bytes * 8;
        let mut bits: Vec<u8>;
        let mut llr: Vec<f64>;
        let bpc_pos: Vec<usize>;
        if self.uniform() {
            let m = &self.classes[0];
            let (b_all, l_all) = demap_points(m, &z, &weights);
            bits = b_all;
            llr = l_all;
            bpc_pos = vec![m.bpc; z.len()];
            if let Some(snr) = snr_db {
                let used: Vec<usize> = (0..z.len()).filter(|&i| weights[i] > 0.0).collect();
                let zu: Vec<Complex64> = used.iter().map(|&i| z[i]).collect();
                let cu: Vec<usize> = used.iter().map(|&i| pos_car[i]).collect();
                snr_db = Some(snr.min(dd_snr_db(m, &zu, &cu, nc)));
            }
        } else {
            // The same limit as above, each carrier against its own points: with two pilots a carrier in a block the
            // channel passes through both, nothing is left over, and the pilots alone said 265 dB (run 67).
            if let Some(snr) = snr_db {
                let mut per: Vec<f64> = Vec::new();
                for (c, m) in self.classes.iter().enumerate() {
                    let used: Vec<usize> = (0..z.len()).filter(|&i| weights[i] > 0.0 && self.carrier_class[pos_car[i]] == c).collect();
                    let zu: Vec<Complex64> = used.iter().map(|&i| z[i]).collect();
                    let cu: Vec<usize> = used.iter().map(|&i| pos_car[i]).collect();
                    per.extend(dd_snr_by_carrier(m, &zu, &cu, nc));
                }
                if !per.is_empty() {
                    snr_db = Some(snr.min(10.0 * median(&per).max(1e-30).log10()));
                }
            }
            // classes per data position; bits fill the positions in order
            let cls: Vec<usize> = pos_car.iter().map(|&j| self.carrier_class[j]).collect();
            bpc_pos = cls.iter().map(|&c| self.classes[c].bpc).collect();
            let total: usize = bpc_pos.iter().sum();
            bits = vec![0; total];
            llr = vec![0.0; total];
            let mut starts = Vec::with_capacity(cls.len());
            let mut acc = 0;
            for &b in &bpc_pos {
                starts.push(acc);
                acc += b;
            }
            for (c, m) in self.classes.iter().enumerate() {
                let sel: Vec<usize> = (0..cls.len()).filter(|&i| cls[i] == c).collect();
                if sel.is_empty() {
                    continue;
                }
                let zc: Vec<Complex64> = sel.iter().map(|&i| z[i]).collect();
                // demap_points measures distances in the class's own level steps; the classes meet in
                // one codeword, so their soft bits must be in one unit: the steps' size squared
                // (without it the 64QAM carriers of air-1024qam-lo64 weighed 16 times too little)
                let unit = (m.scale / self.classes[0].scale).powi(2);
                let wc: Vec<f64> = sel.iter().map(|&i| weights[i] * unit).collect();
                let (bc, lc) = demap_points(m, &zc, &wc);
                for (q, &i) in sel.iter().enumerate() {
                    for t in 0..m.bpc {
                        bits[starts[i] + t] = bc[q * m.bpc + t];
                        llr[starts[i] + t] = lc[q * m.bpc + t];
                    }
                }
            }
        }
        if DUMP_ON.load(Ordering::Relaxed) {
            if let Some(sink) = DUMP_SINK.lock().unwrap().as_ref() {
                let cls = |j: usize| &self.classes[self.carrier_class[j]];
                sink(&BlockDump {
                    profile: p.name, fft_size: n, carriers: &self.carriers,
                    carrier_bpc: (0..nc).map(|j| cls(j).bpc).collect(), start, n_sym,
                    z: &z, ideal: z.iter().zip(&pos_car).map(|(&v, &j)| nearest_point(cls(j), v)).collect(),
                    weights: &weights, pos_sym: &pos_sym, pos_car: &pos_car,
                    channel: &block_channel, pilot_noise: &pilot_noise, snr_db,
                });
            }
        }
        // for the display: the modulation most carriers have (uneven modems), no dropouts
        let carriers_of = |c: usize| self.carrier_class.iter().filter(|&&k| k == c).count();
        let shown = (0..self.classes.len()).max_by_key(|&c| carriers_of(c)).unwrap_or(0);
        let which: Vec<usize> = (0..z.len())
            .filter(|&i| weights[i] > 0.0 && self.carrier_class[pos_car[i]] == shown).collect();
        let view = Constellation::of(&self.classes[shown], &z, &weights, &which);
        bits.truncate(nb);
        llr.truncate(nb);
        let scr = Self::scrambler(n_bytes);
        let mut data = vec![0u8; n_bytes];
        for (i, &bit) in bits.iter().enumerate() {
            data[i / 8] |= bit << (7 - i % 8);
        }
        for (d, s) in data.iter_mut().zip(&scr) {
            *d ^= s;
        }
        for (i, l) in llr.iter_mut().enumerate() {
            if (scr[i / 8] >> (7 - i % 8)) & 1 == 1 {
                *l = -*l;
            }
        }

        // Quality per byte: carrier strength x symbol strength, the weakest bit.
        let mag: Vec<f64> = h.iter().map(|c| c.norm()).collect();
        let med_mag = median(&mag).max(1e-12);
        let mut per_bit = Vec::with_capacity(nb);
        for (i, &b) in bpc_pos.iter().enumerate() {
            let r = mag[pos_sym[i] * nc + pos_car[i]] / med_mag * rel_level[pos_sym[i]].min(1.0);
            for _ in 0..b {
                if per_bit.len() < nb {
                    per_bit.push(r);
                }
            }
        }
        let quality: Vec<f64> = per_bit.chunks(8).map(|c| c.iter().cloned().fold(f64::INFINITY, f64::min)).collect();
        let residual_hz = cpe_rate / (2.0 * std::f64::consts::PI * sym as f64 / SAMPLE_RATE);
        Ok(DemodResult { data, quality, timing_offset, llr, residual_hz, channel: block_channel,
                         channel_looks: looks, snr_db, turns, view })
    }
}

/// Hard bits and LLRs of points of one modulation (the reference's _demap_cfg and
/// _soft_demap_cfg, through the demap module).
fn demap_points(m: &Modulation, z: &[Complex64], w: &[f64]) -> (Vec<u8>, Vec<f64>) {
    let n = z.len();
    match &m.pam {
        None => {
            // BPSK: the real part against (+1, -1), no scaling; hard = re < 0
            let re: Vec<f64> = z.iter().map(|c| c.re).collect();
            let pam = Pam { levels: &[1.0, -1.0], gray: &[0, 1], nbits: 1 };
            let mut llr = vec![0.0; n];
            soft_demap(&[&re], w, &pam, &mut llr);
            (re.iter().map(|&v| (v < 0.0) as u8).collect(), llr)
        }
        Some((levels, gray)) => {
            let re: Vec<f64> = z.iter().map(|c| c.re / m.scale).collect();
            let im: Vec<f64> = z.iter().map(|c| c.im / m.scale).collect();
            let pam = Pam { levels, gray, nbits: m.bpc / 2 };
            let mut llr = vec![0.0; n * m.bpc];
            soft_demap(&[&re, &im], w, &pam, &mut llr);
            let mut bits = vec![0u8; n * m.bpc];
            hard_demap(&[&re, &im], &pam, &mut bits);
            (bits, llr)
        }
    }
}

/// The SNR (Es/N0, dB) of an even channel that would bring the decoder as much as these points do (run 67: the middle
/// carrier's SNR said 13 dB where an echo's fades left the code 10, and -5 for a phone in a hand that had 8).
/// `z`: points in level steps; `u`: their weights, the noise of a point being c / u. Nothing sent is known: c is the
/// likeliest one (EM over the levels), then the exponential mean of the points' SNRs (EESM, as LTE receivers report it):
/// a strong point cannot make up for a faded one. Display only.
fn even_snr_db(m: &Modulation, z: &[Complex64], u: &[f64]) -> Option<f64> {
    const ROUNDS: usize = 12;
    const POINTS: usize = 1024;
    // a click or a whistle counts at most as this many times the usual noise
    const WILD: f64 = 20.0;
    // fitted on fading channels against the information the soft bits carry (HARDWARE_TESTS run 67)
    let beta = match m.bpc { 1 => 1.0, 2 => 2.0, 4 => 8.0, 6 => 28.0, 8 => 100.0, 10 => 350.0, _ => 1250.0 };
    let levels: &[f64] = m.pam.as_ref().map_or(&[-1.0, 1.0], |(l, _)| l);
    let axes = if m.pam.is_some() { 2 } else { 1 };
    let energy = axes as f64 * levels.iter().map(|l| l * l).sum::<f64>() / levels.len() as f64;
    let n = z.len().min(POINTS);
    let cells: Vec<(Complex64, f64)> = (0..n).map(|i| i * z.len() / n).map(|i| (z[i], u[i])).filter(|(_, u)| *u > 0.0).collect();
    if cells.is_empty() {
        return None;
    }
    let near = |x: f64| levels.iter().map(|l| (x - l).powi(2)).fold(f64::INFINITY, f64::min);
    // (the noise of one axis is half of c / u; BPSK has only one)
    let scatter = |c: f64| cells.iter().map(|(z, u)| {
        let axis = |x: f64| {
            let nearest = near(x);
            let (mut sum, mut all) = (0.0, 0.0);
            for l in levels {
                let d = (x - l).powi(2);
                let p = (-(d - nearest) * u / c).exp();
                (sum, all) = (sum + p * d, all + p);
            }
            sum / all
        };
        let d = if axes == 2 { axis(z.re) + axis(z.im) } else { 2.0 * axis(z.re) };
        (d * u).min(WILD * c)
    }).sum::<f64>() / cells.len() as f64;
    // (from the nearest levels' noise, too small if anything, up: from above the search stands still, a dense grid under
    // wide noise looks the same whatever its width)
    let first: Vec<f64> = cells.iter().map(|(z, u)| (near(z.re) + near(if axes == 2 { z.im } else { z.re })) * u).collect();
    let mut c = (median(&first) / std::f64::consts::LN_2).max(1e-9);
    for _ in 0..ROUNDS {
        c = scatter(c).max(1e-9);
    }
    let faded = cells.iter().map(|(_, u)| (-energy * u / c / beta).exp()).sum::<f64>() / cells.len() as f64;
    // (all points far above beta: the mean underflows, the weakest one decides)
    let snr = if faded > 1e-300 { -beta * faded.ln() } else { energy / c * cells.iter().map(|x| x.1).fold(f64::INFINITY, f64::min) };
    Some(10.0 * snr.max(1e-3).log10()).filter(|v| v.is_finite())
}

/// SNR from the data points' scatter around the nearest constellation point: per carrier,
/// median over the carriers.
fn dd_snr_db(m: &Modulation, z: &[Complex64], carrier: &[usize], nc: usize) -> f64 {
    if z.is_empty() {
        return f64::INFINITY;
    }
    10.0 * median(&dd_snr_by_carrier(m, z, carrier, nc)).log10()
}

/// [`dd_snr_db`]'s ratios, linear, one for every carrier with points.
fn dd_snr_by_carrier(m: &Modulation, z: &[Complex64], carrier: &[usize], nc: usize) -> Vec<f64> {
    let bpsk_levels = [-1.0, 1.0];
    let levels: &[f64] = match &m.pam {
        Some((l, _)) => l,
        None => &bpsk_levels,
    };
    let near = |v: f64| {
        let mut best = levels[0];
        let mut bd = f64::INFINITY;
        for &l in levels {
            if (v - l).abs() < bd {
                bd = (v - l).abs();
                best = l;
            }
        }
        best
    };
    let energy = levels.iter().map(|l| l * l).sum::<f64>() / levels.len() as f64
        * if m.pam.is_some() { 2.0 } else { 1.0 };
    let mut cnt = vec![0.0f64; nc];
    let mut err = vec![0.0f64; nc];
    for (c, &j) in z.iter().zip(carrier) {
        let zs = c / m.scale;
        let r = Complex64::new(near(zs.re), if m.pam.is_some() { near(zs.im) } else { 0.0 });
        cnt[j] += 1.0;
        err[j] += (zs - r).norm_sqr();
    }
    (0..nc).filter(|&j| cnt[j] > 0.0).map(|j| energy / (err[j] / cnt[j]).max(1e-30)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DESIGN E47: the smoothing stays the profile's on a flat channel (radio, cable) and
    /// narrows where an echo turns the phase from carrier to carrier.
    #[test]
    fn freq_smoothing_follows_the_channel() {
        // narrow's grid: 25 Hz carriers, pilots 1 in 4 shifting by one per symbol
        let (rows, cols, spacing) = (24usize, 88usize, 25.0);
        let w: Vec<f64> = (0..rows * cols).map(|i| ((i % cols + i / cols) % 4 == 0) as u8 as f64).collect();
        let pick = |echo: f64, delay_s: f64, noise: f64, seed: u64| {
            let mut r = crate::channel::Rng::new(seed);
            let x: Vec<Complex64> = (0..rows * cols).map(|i| {
                let j = (i % cols) as f64;
                let h = Complex64::new(1.0, 0.0) + cis(-2.0 * std::f64::consts::PI * spacing * j * delay_s) * echo;
                h + Complex64::new(r.normal(), r.normal()) * noise
            }).collect();
            choose_freq_smooth(&x, &w, rows, cols, 2, 4)
        };
        for seed in 1..=5 {
            // flat, from a weak signal to a strong one: the profile's 2 kept
            for noise in [0.3, 0.1, 0.01] {
                assert_eq!(pick(0.0, 0.0, noise, seed), 2, "flat, noise {noise}, seed {seed}");
            }
            // run 26's arrival at 2.5 ms, -20 dB (phase turn 0.39 rad per carrier), strong
            // signal: less smoothing
            assert!(pick(0.1, 2.5e-3, 0.01, seed) < 2, "echo, seed {seed}");
            // the same echo under a weak signal: the noise outweighs the bias, smoothing kept
            assert_eq!(pick(0.1, 2.5e-3, 0.3, seed), 2, "echo in noise, seed {seed}");
        }
    }

    #[test]
    fn clean_loopback_every_modulation() {
        for name in ["narrow-bpsk", "narrow-qpsk", "room-qpsk", "air-16qam", "air-64qam", "air-1024qam",
                     "air-1024qam-lo64", "ultra-qpsk"] {
            // (whole codewords' bytes, 8 symbols at least, as every block of air: in fewer some carriers have
            // no pilot in any symbol)
            let modem = OfdmModem::by_name(name).unwrap();
            let len = (1..).map(|k| 2040 * k).find(|&n| modem.n_symbols(n) >= 8).unwrap();
            let data: Vec<u8> = (0..len as u32).map(|i| (i * 7 + 3) as u8).collect();
            let loopback = |m: &OfdmModem| {
                let mut x = vec![0.0; 1000];
                x.extend(m.modulate_block(&data));
                x.extend(vec![0.0; 1000]);
                m.demodulate_block(&x, 1000, data.len(), 0.0, None, None).unwrap()
            };
            // Without PAPR reduction the modulator and the demodulator are exact inverses. (Peaks of 20 dB:
            // nothing to reduce. `None` is a level at which full scale cuts the peaks of 1560 carriers: -34 dB)
            let mut exact = OfdmModem::by_name(name).unwrap();
            exact.papr_db = Some(20.0);
            assert_eq!(loopback(&exact).data, data, "{name}");
            // With the default targets (TX-10, DECISIONS B7) the clipping noise may flip a
            // rare raw bit even on a clean channel (the LDPC code fixes it); only its level
            // is checked here.
            let r = loopback(&modem);
            assert!(r.snr_db.unwrap() > 12.0, "{name}: snr {:?}", r.snr_db); // PAPR clipping noise
            // (run 67: 265 dB, from pilots that leave no residual)
            assert!(r.snr_db.unwrap() < 60.0 && r.view.snr_db.unwrap() < 60.0, "{name}: {:?}, shown {:?}", r.snr_db, r.view.snr_db);
        }
    }

    /// The display's points: capped, and on the ideal grid the view draws (its scale).
    #[test]
    fn view_points_lie_on_the_grid() {
        for (name, bpc) in [("narrow-bpsk", 1), ("narrow-qpsk", 2), ("air-16qam", 4), ("air-64qam", 6),
                            ("air-1024qam-lo64", 10)] {
            let m = OfdmModem::by_name(name).unwrap();
            let data: Vec<u8> = (0..6120u32).map(|i| (i * 7 + 3) as u8).collect();
            let mut x = vec![0.0; 1000];
            x.extend(m.modulate_block(&data));
            x.extend(vec![0.0; 1000]);
            let v = m.demodulate_block(&x, 1000, data.len(), 0.0, None, None).unwrap().view;
            assert_eq!(v.bpc, bpc, "{name}");
            assert!(!v.points.is_empty() && v.points.len() <= 2 * VIEW_POINTS, "{name}: {}", v.points.len());
            if bpc > 4 {
                continue; // (denser grids: the PAPR clipping noise is near their step)
            }
            let l = 1 << (bpc / 2).max(1);
            let step = 2000.0 / (l as f64 - 1.0);
            let off = |p: i16| {
                let k = ((p as f64 + 1000.0) / step).round().clamp(0.0, l as f64 - 1.0);
                (p as f64 + 1000.0 - k * step).abs()
            };
            let mut d: Vec<f64> = v.points.chunks(2)
                .map(|p| if bpc == 1 { off(p[0]).max((p[1] as f64).abs()) } else { off(p[0]).max(off(p[1])) }).collect();
            d.sort_by(f64::total_cmp);
            assert!(d[d.len() / 2] < step / 4.0, "{name}: median distance {} of a step {step}", d[d.len() / 2]);
        }
    }

    /// The SNR to show: an even channel's own; in fades that of the even channel with the same information (worked out
    /// apart, run 67's fit), not the middle point's.
    #[test]
    fn the_shown_snr_counts_the_fades() {
        // (the mean SNR; the even channel's with the same information per bit in Rayleigh fades, by numpy apart from this code)
        let mut rng = crate::channel::Rng::new(3);
        for (name, db, even) in [("air-qpsk", 5.0, 2.4), ("air-16qam", 13.0, 9.7), ("air-256qam", 25.0, 21.5)] {
            let modem = OfdmModem::by_name(name).unwrap();
            let m = &modem.classes[0];
            let levels = &m.pam.as_ref().unwrap().0;
            let energy = 2.0 * levels.iter().map(|l| l * l).sum::<f64>() / levels.len() as f64;
            for fades in [false, true] {
                let n = 4000;
                let u: Vec<f64> = (0..n).map(|_| if fades { rng.exponential(1.0) } else { 1.0 }).collect();
                let z: Vec<Complex64> = u.iter().map(|u| {
                    let level = |r: f64| levels[(r * levels.len() as f64) as usize];
                    let s = (energy / 10f64.powf(db / 10.0) / u / 2.0).sqrt();
                    Complex64::new(level(rng.uniform()) + s * rng.normal(), level(rng.uniform()) + s * rng.normal())
                }).collect();
                let (shown, want) = (even_snr_db(m, &z, &u).unwrap(), if fades { even } else { db });
                assert!((shown - want).abs() < 1.0, "{name}, fades {fades}: {shown:.1} dB shown, {want} true");
            }
        }
    }

    /// cp_offset reads a 2 Hz offset through two strong echoes inside half the prefix
    /// (at 0.4 and 0.9 of it), with the demodulation told 0 Hz; and 0 once told 2 Hz.
    #[test]
    fn cyclic_prefix_reads_the_offset_through_echoes() {
        for name in ["room-bpsk", "narrow-qpsk", "air-16qam"] {
            let m = OfdmModem::by_name(name).unwrap();
            let data: Vec<u8> = (0..m.row_bits[0] * 12 / 8).map(|i| (i * 37 + 11) as u8).collect();
            let lead = 6000;
            let mut x = vec![0.0; lead];
            x.extend(m.modulate_block(&data));
            x.extend(vec![0.0; lead]);
            let half = m.profile.cp / 2;
            let (d1, d2) = (half * 2 / 5, half * 9 / 10);
            let y: Vec<f64> = (0..x.len()).map(|i| {
                x[i] + if i >= d1 { 0.6 * x[i - d1] } else { 0.0 } + if i >= d2 { 0.4 * x[i - d2] } else { 0.0 }
            }).collect();
            // shifted by +2 Hz (analytic signal x e^(j 2 pi 2 t), real part)
            let n = y.len();
            let mut a: Vec<Complex64> = y.iter().map(|&v| Complex64::new(v, 0.0)).collect();
            let mut planner = FftPlanner::<f64>::new();
            planner.plan_fft_forward(n).process(&mut a);
            for (i, c) in a.iter_mut().enumerate() {
                *c *= if i == 0 { 1.0 } else if i < n.div_ceil(2) { 2.0 } else { 0.0 } / n as f64;
            }
            planner.plan_fft_inverse(n).process(&mut a);
            let y: Vec<f64> = a.iter().enumerate()
                .map(|(i, c)| (c * cis(2.0 * std::f64::consts::PI * 2.0 * i as f64 / SAMPLE_RATE)).re).collect();
            let (off, rho) = m.cp_offset(&y, lead, data.len(), 0.0).unwrap();
            assert!((off - 2.0).abs() < 0.05, "{name}: {off} Hz");
            assert!(rho > 0.8, "{name}: coherence {rho}");
            let (off, _) = m.cp_offset(&y, lead, data.len(), 2.0).unwrap();
            assert!(off.abs() < 0.05, "{name}: {off} Hz left");
        }
    }

    /// A 20 ms hole in one symbol of an air-256qam block (30 dB SNR) leaves the other
    /// symbols' bit errors as they are without it (HOLE_*: before, 6 % -> 8.5 % on all).
    #[test]
    fn a_short_hole_spares_the_other_symbols() {
        let m = OfdmModem::by_name("air-256qam").unwrap();
        let per = m.row_bits[0];                                // bits per symbol (uniform)
        let n_sym = 10;
        let n_bytes = n_sym * per / 8;
        let mut rng: u64 = 99;
        let mut next = move || { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; rng };
        let data: Vec<u8> = (0..n_bytes).map(|_| next() as u8).collect();
        let sig = m.modulate_block(&data);
        let p_sig = sig.iter().map(|v| v * v).sum::<f64>() / sig.len() as f64;
        let std = (p_sig / 1e3 * 8.0).sqrt();                  // 30 dB in 3 kHz
        let lead = 4000;
        let noise: Vec<f64> = (0..sig.len() + 2 * lead).map(|_| {
            let a = (next() >> 11) as f64 / (1u64 << 53) as f64;
            let b = (next() >> 11) as f64 / (1u64 << 53) as f64;
            std * (-2.0 * a.max(1e-300).ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos()
        }).collect();
        let sym = m.profile.symbol();
        let bits = |d: &[u8]| -> Vec<u8> { d.iter().flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1)).collect() };
        let sent = bits(&data);
        let ber = |hole: bool| -> Vec<f64> {
            let mut x = vec![0.0; lead];
            x.extend_from_slice(&sig);
            x.extend(vec![0.0; lead]);
            if hole {
                let a = lead + 5 * sym + m.profile.cp + m.profile.fft_size / 2 - 480;
                x[a..a + 960].iter_mut().for_each(|v| *v = 0.0);
            }
            x.iter_mut().zip(&noise).for_each(|(v, n)| *v += n);
            let got = bits(&m.demodulate_block(&x, lead, n_bytes, 0.0, None, None).unwrap().data);
            (0..n_sym).map(|s| (s * per..(s + 1) * per).filter(|&i| got[i] != sent[i]).count() as f64 / per as f64).collect()
        };
        let (clean, holed) = (ber(false), ber(true));
        for s in (0..n_sym).filter(|&s| s != 5) {
            assert!(holed[s] < clean[s] + 0.01, "symbol {s}: {:.3} with the hole, {:.3} without", holed[s], clean[s]);
        }
    }
}
