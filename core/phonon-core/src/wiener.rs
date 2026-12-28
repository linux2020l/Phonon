//! The channel of every cell of an OFDM block, estimated from the pilots around it (receiver
//! behaviour, PROTOCOL 15; DECISIONS B29, DESIGN E87).
//!
//! A pilot tells the channel at its own symbol and carrier only. A cell between pilots is a
//! weighted sum of those near it, and the best weights depend on how alike the channel is some
//! symbols later and some carriers away: over seconds and only on the same carrier in a room
//! where nothing moves, over 0.1 s for a phone in a hand. With that likeness known, the weights
//! of the least mean squared error are the solution of a small set of linear equations (a
//! Wiener filter, "kriging"; receivers of mobile DVB-T do the same).
//!
//! The likeness is not assumed, it is read from the block's own pilots, band by band: a model
//! with seven numbers ([`Likeness`]), and of the values tried those win with which each pilot is best
//! predicted from the OTHER pilots around it.
//!
//! Deterministic: nothing here depends on the order of a hash map or on threads.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;

use rustfft::num_complex::Complex64;

/// The pilots a cell is estimated from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    /// those up to this many symbols and carriers away,
    pub near_symbols: usize,
    pub near_carriers: usize,
    /// ... and further in time only those (nearly) on its own carriers: where the channel stands still
    /// they tell it as well as the near ones, and the noise falls with their number (narrow's blocks have
    /// 31 symbols and more; without them the plain average over 16 symbols was better there).
    pub far_symbols: usize,
    pub far_carriers: usize,
    /// Cells estimated together: a multiple of the pilots' spacing.
    pub group: usize,
    /// Pilots far under the noise are expected too (up to -25 dB each; the slow OFDM, slow.rs).
    pub weak: bool,
}

/// The modems of PROTOCOL 6.
pub const PLAIN: Reach = Reach { near_symbols: 6, near_carriers: 6, far_symbols: 16, far_carriers: 1, group: 4, weak: false };
/// The extreme modems' (DECISIONS B45): pilots on every 12th or 16th carrier, so the near ones are further away.
const WIDE: Reach = Reach { near_symbols: 8, near_carriers: 16, far_symbols: 8, far_carriers: 16, group: 16, weak: false };
/// A spacing of the pilots from which on they are read with WIDE.
const WIDE_SPACING: usize = 12;
/// Carriers that share one likeness, about (air: 8 bands of ~2.4 kHz; narrow, ultra: one).
const BAND_CARRIERS: usize = 196;
/// The likeness is judged on at most this many windows of a band, each this many carriers wide.
const WINDOWS: usize = 16;
const WINDOW_CARRIERS: usize = 12;
/// ... and up to 2 x this + 1 symbols long: a slow change shows only over a long time.
const WINDOW_SYMBOLS: usize = 10;
/// (windows, carriers, symbols to a side)
type Size = (usize, usize, usize);
const SPARSE: Size = (WINDOWS, WINDOW_CARRIERS, WINDOW_SYMBOLS);
/// ... with WIDE: two or three pilots of each symbol
const SPARSE_WIDE: Size = (WINDOWS, 32, 8);
/// ... where most cells are known
const DENSE: Size = (4, 6, 5);
/// Fewer pilots than this in a window say nothing about each other.
const MIN_WINDOW_PILOTS: usize = 6;
/// Rounds over the seven numbers, one step at a time.
const ROUNDS: usize = 2;

const ZERO: Complex64 = Complex64 { re: 0.0, im: 0.0 };
const ONE: Complex64 = Complex64 { re: 1.0, im: 0.0 };
/// Samples in a millisecond.
const MS: f64 = 48.0;

/// The values tried for each number of [`Likeness`], in its order, and where the search starts.
const VALUES: [&[f64]; 7] = [
    &[3.0, 1.0, 0.3, 0.1, 0.03, 0.01, 0.003, 0.001],
    &[0.0, 0.03, 0.08, 0.15, 0.3, 0.5],
    &[0.0, 0.06, 0.15, 0.3, 0.6, 1.0, 1.6],
    &[0.02, 0.05, 0.1, 0.2, 0.4, 0.7],
    &[-3.0, -1.5, -0.8, -0.3, 0.0],
    &[0.3, 1.0, 2.5],
    &[5.0, 12.0, 25.0],
];
pub(crate) const START: [usize; 7] = [4, 2, 2, 2, 2, 1, 1];
/// The noise tried where the pilots may be weak (Reach::weak): the four values before VALUES[0]'s.
const WEAK: usize = 4;
const WEAK_NOISE: [f64; WEAK] = [300.0, 100.0, 30.0, 10.0];

/// The value `step` of number `i` (`weak`: Reach::weak), None past the last.
fn value(i: usize, step: usize, weak: bool) -> Option<f64> {
    match (i, weak) {
        (0, true) if step < WEAK => Some(WEAK_NOISE[step]),
        (0, true) => VALUES[0].get(step - WEAK).copied(),
        _ => VALUES[i].get(step).copied(),
    }
}

/// How alike the channel is at two cells. The sound comes in an early cluster (the direct path,
/// the table) and in the room's tail; in each the energy falls exponentially with the delay, and
/// each forgets its past at its own rate: the tail's paths come from all sides, so a moving phone
/// changes them against each other, while the Doppler pilot has already stilled the direct one.
pub(crate) struct Likeness {
    /// a pilot's noise, as a share of the channel's mean power
    pub(crate) noise: f64,
    /// how fast the early cluster and the tail change, radians a symbol
    early_rate: f64,
    tail_rate: f64,
    /// the tail's share of the energy
    tail_share: f64,
    /// the first arrival, the decay of the early cluster and of the tail, samples
    first: f64,
    early: f64,
    tail: f64,
}

impl Likeness {
    fn of(step: &[usize; 7], weak: bool) -> Likeness {
        let v = |i: usize| value(i, step[i], weak).expect("a step of the list");
        Likeness { noise: v(0), early_rate: v(1), tail_rate: v(2), tail_share: v(3), first: v(4) * MS,
                   early: v(5) * MS, tail: v(6) * MS }
    }

    /// How fast the channel changes, by its early sound or by a tail that weighs something: beside a speaker the direct sound is
    /// nearly all there is. None: nothing seems to change, but so much is taken for noise that a fast movement may be in it.
    fn turns(&self) -> Option<f64> {
        let rate = if self.tail_share >= 0.05 { self.early_rate.max(self.tail_rate) } else { self.early_rate };
        (rate > 0.0 || self.noise < 0.3).then_some(rate)
    }

    /// The correlation of two cells `symbols` and `bins` apart, without the noise (1 at 0, 0).
    fn at(&self, symbols: f64, bins: f64, fft_size: usize) -> Complex64 {
        let w = TAU * bins / fft_size as f64;
        let kept = |rate: f64| (-0.5 * (rate * symbols).powi(2)).exp();
        // 1 / (1 + jwT): the spectrum of a decay with the time constant T
        let early = (1.0 - self.tail_share) / Complex64::new(1.0, w * self.early) * kept(self.early_rate);
        let tail = self.tail_share / Complex64::new(1.0, w * self.tail) * kept(self.tail_rate);
        (early + tail) * Complex64::from_polar(1.0, -w * self.first)
    }

    /// The correlation matrix of pilots at (symbol, bin) `places`, their noise on its diagonal.
    fn matrix(&self, places: &[(i32, i32)], fft_size: usize) -> Vec<Complex64> {
        let n = places.len();
        let mut a = vec![ZERO; n * n];
        for i in 0..n {
            for j in 0..=i {
                let v = self.at((places[i].0 - places[j].0) as f64, (places[i].1 - places[j].1) as f64, fft_size);
                a[i * n + j] = v;
                a[j * n + i] = v.conj();
            }
            a[i * n + i] += self.noise;
        }
        a
    }

    /// The weights of cells at `places` (symbols, carriers side by side) for the channel of the cell at
    /// (0, 0), and the share of the channel's power they leave unknown.
    pub(crate) fn weights(&self, places: &[(i32, i32)], fft_size: usize) -> (Vec<Complex64>, f64) {
        let to_own: Vec<Complex64> = places.iter().map(|p| self.at(p.0 as f64, p.1 as f64, fft_size)).collect();
        let mut w = to_own.clone();
        solve(&mut self.matrix(places, fft_size), places.len(), &mut w, 1);
        let known: f64 = to_own.iter().zip(&w).map(|(a, b)| (a.conj() * b).re).sum();
        (w.iter().map(|v| v.conj()).collect(), (1.0 - known).max(0.0))
    }
}

/// Solves A X = B: A is n x n, Hermitian and positive (a correlation matrix with noise on its
/// diagonal), B n x m, both by rows. B becomes X; A is used up (Cholesky, then two triangles).
fn solve(a: &mut [Complex64], n: usize, b: &mut [Complex64], m: usize) {
    for j in 0..n {
        let d = a[j * n + j].re - (0..j).map(|k| a[j * n + k].norm_sqr()).sum::<f64>();
        let d = d.max(1e-18).sqrt();
        a[j * n + j] = Complex64::new(d, 0.0);
        for i in j + 1..n {
            let mut v = a[i * n + j];
            for k in 0..j {
                v -= a[i * n + k] * a[j * n + k].conj();
            }
            a[i * n + j] = v / d;
        }
    }
    // row `to` of B minus f x row `from`
    fn take(b: &mut [Complex64], m: usize, to: usize, from: usize, f: Complex64) {
        let (low, high) = b.split_at_mut(to.max(from) * m);
        let (y, x) = if to > from { (&mut high[..m], &low[from * m..(from + 1) * m]) }
                     else { (&mut low[to * m..(to + 1) * m], &high[..m]) };
        y.iter_mut().zip(x).for_each(|(y, x)| *y -= f * x);
    }
    for i in 0..n {
        for k in 0..i {
            take(b, m, i, k, a[i * n + k]);
        }
        b[i * m..(i + 1) * m].iter_mut().for_each(|v| *v /= a[i * n + i].re);
    }
    for i in (0..n).rev() {
        for k in i + 1..n {
            take(b, m, i, k, a[k * n + i].conj());
        }
        b[i * m..(i + 1) * m].iter_mut().for_each(|v| *v /= a[i * n + i].re);
    }
}

/// Windows with the same pattern of pilots: the pattern, (symbol, bin) from the window's corner,
/// and each window's pilots (cell indices, in the pattern's order).
type Windows = BTreeMap<Vec<(i32, i32)>, Vec<Vec<usize>>>;

/// How badly the pilots of `windows` are predicted from each other: (score, the smaller the better;
/// the channel's mean power). With A the pilots' correlation matrix and x their values, the
/// error of pilot i predicted from the others is (A^-1 x)_i / (A^-1)_ii, its expected square
/// 1 / (A^-1)_ii; the score is the log-likelihood of those errors, the best power put in.
fn misfit(x: &[Complex64], windows: &Windows, like: &Likeness, fft_size: usize) -> (f64, f64) {
    let (mut logs, mut errors, mut count) = (0.0, 0.0, 0.0);
    for (places, same) in windows {
        let (n, k) = (places.len(), same.len());
        let m = k + n;
        let mut a = like.matrix(places, fft_size);
        // the right side: the windows' values, then the unit matrix (for the inverse's diagonal)
        let mut b = vec![ZERO; n * m];
        for i in 0..n {
            for (c, cells) in same.iter().enumerate() {
                b[i * m + c] = x[cells[i]];
            }
            b[i * m + k + i] = ONE;
        }
        solve(&mut a, n, &mut b, m);
        for i in 0..n {
            let d = b[i * m + k + i].re.max(1e-12);
            errors += b[i * m..i * m + k].iter().map(|v| v.norm_sqr()).sum::<f64>() / d;
            logs -= k as f64 * d.ln();
            count += k as f64;
        }
    }
    if count == 0.0 {
        return (0.0, 1.0); // nothing to judge by
    }
    let power = errors / count;
    (count * power.max(1e-300).ln() + logs, power)
}

/// The windows of the band of carriers b0..b1 to judge the likeness on, spread over the block.
fn windows_of(seen: &[bool], n_sym: usize, bins: &[usize], (b0, b1): (usize, usize), size: Size) -> Windows {
    let nc = bins.len();
    let width = size.1.min(b1 - b0);
    let height = n_sym.min(2 * size.2 + 1);
    let (across, along) = ((b1 - b0) / width, n_sym / height);
    let all = across * along;
    let taken = all.min(size.0);
    let mut windows = Windows::new();
    for t in 0..taken {
        let g = t * all / taken;
        let c0 = b0 + g % across * width;
        // (a multiple of 4 symbols: the same pattern of pilots, solved once for all)
        let s0 = (g / across * height / 4 * 4).min(n_sym - height);
        let cells: Vec<usize> = (s0..s0 + height).flat_map(|s| (c0..c0 + width).map(move |j| s * nc + j))
            .filter(|&i| seen[i]).collect();
        if cells.len() >= MIN_WINDOW_PILOTS {
            let place = |&i: &usize| ((i / nc - s0) as i32, bins[i % nc] as i32 - bins[c0] as i32);
            windows.entry(cells.iter().map(place).collect()).or_default().push(cells);
        }
    }
    windows
}

/// The likeness of one band: steps to neighbouring values, one number after the other, as long
/// as the pilots are predicted better. `step`: where the band before ended (its neighbour is a
/// good start). Returns the channel's mean power with it.
fn fit(x: &[Complex64], windows: &Windows, step: &mut [usize; 7], fft_size: usize, weak: bool) -> f64 {
    let mut best = misfit(x, windows, &Likeness::of(step, weak), fft_size);
    for _ in 0..ROUNDS {
        let mut moved = false;
        for i in 0..step.len() {
            for up in [true, false] {
                let before = step[i];
                loop {
                    let mut next = *step;
                    next[i] = if up { step[i] + 1 } else { step[i].wrapping_sub(1) };
                    if value(i, next[i], weak).is_none() {
                        break;
                    }
                    let s = misfit(x, windows, &Likeness::of(&next, weak), fft_size);
                    if s.0 >= best.0 {
                        break;
                    }
                    (best, *step) = (s, next);
                }
                if step[i] != before {
                    moved = true;
                    break; // it got better this way: not back again
                }
            }
        }
        if !moved {
            break;
        }
    }
    best.1
}

/// The likeness of the carriers `band` where most cells are `seen`, not only pilots (rounds.rs), and the
/// channel's mean power. Small windows: the work grows with the cube of the cells in one.
/// `search` false: `step` as it is, only the power is judged.
pub(crate) fn likeness(x: &[Complex64], seen: &[bool], n_sym: usize, bins: &[usize], band: (usize, usize),
                       step: &mut [usize; 7], fft_size: usize, search: bool) -> (Likeness, f64) {
    let windows = windows_of(seen, n_sym, bins, band, DENSE);
    let power = if search { fit(x, &windows, step, fft_size, false) }
                else { misfit(x, &windows, &Likeness::of(step, false), fft_size).1 };
    (Likeness::of(step, false), power.max(1e-30))
}

/// What [`estimate`] says of every cell (symbol by symbol, carriers ascending).
pub struct Cells {
    pub h: Vec<Complex64>,
    /// the expected |error|^2 of a cell: the noise and the estimate's own error
    pub error: Vec<f64>,
    /// of a pilot: |error|^2 of its prediction from the others over the expected one (1 on
    /// average; more on a carrier with a whistle, in a symbol with a click); 0 elsewhere
    pub surprise: Vec<f64>,
    /// how fast the channel changes, radians a symbol: the median of the bands that can tell it (a phone that moves, a person who
    /// walks); None: too few can
    pub turns: Option<f64>,
}

/// The channel of a block of `n_sym` symbols and carriers `bins`: `x` = each pilot's
/// channel, `seen` = which cells hold a pilot to believe, `spacing` = the pilots' own.
pub fn estimate(x: &[Complex64], seen: &[bool], n_sym: usize, bins: &[usize], fft_size: usize, spacing: usize) -> Cells {
    estimate_with(x, seen, n_sym, bins, fft_size, &Reach { group: spacing, ..if spacing < WIDE_SPACING { PLAIN } else { WIDE } })
}

/// As [`estimate`], from the pilots `r` says.
pub fn estimate_with(x: &[Complex64], seen: &[bool], n_sym: usize, bins: &[usize], fft_size: usize, r: &Reach) -> Cells {
    let nc = bins.len();
    let mut out = Cells { h: vec![ZERO; n_sym * nc], error: vec![1e30; n_sym * nc], surprise: vec![0.0; n_sym * nc], turns: None };
    let (mut turns, mut all) = (vec![], 0);
    let bands = ((nc as f64 / BAND_CARRIERS as f64).round() as usize).max(1);
    let width = nc.div_ceil(bands).next_multiple_of(r.group);
    let mut step = START;
    if r.weak { step[0] += WEAK; }
    let size = if r.group < WIDE_SPACING { SPARSE } else { SPARSE_WIDE };
    for b0 in (0..nc).step_by(width.max(1)) {
        let b1 = (b0 + width).min(nc);
        let power = fit(x, &windows_of(seen, n_sym, bins, (b0, b1), size), &mut step, fft_size, r.weak);
        let like = Likeness::of(&step, r.weak);
        all += 1;
        turns.extend(like.turns());
        // Cells with the same pattern of pilots around them have the same weights: solved once.
        let mut solved: HashMap<Vec<(i32, i32)>, (Vec<Complex64>, Vec<f64>)> = HashMap::new();
        for s in 0..n_sym {
            for c0 in (b0..b1).step_by(r.group) {
                let c1 = (c0 + r.group).min(b1);
                let g = c1 - c0;
                // the pilots of symbols s0..s1, up to `side` carriers beside the group
                let around = |s0: usize, s1: usize, side: usize| -> Vec<usize> {
                    let js = c0.saturating_sub(side)..(c1 + side).min(nc);
                    (s0..s1).flat_map(|q| js.clone().map(move |j| q * nc + j)).filter(|&i| seen[i]).collect()
                };
                let (from, to) = (s.saturating_sub(r.near_symbols), (s + r.near_symbols + 1).min(n_sym));
                let mut near = around(from, to, r.near_carriers);
                if !near.is_empty() {
                    near.extend(around(s.saturating_sub(r.far_symbols), from, r.far_carriers));
                    near.extend(around(to, (s + r.far_symbols + 1).min(n_sym), r.far_carriers));
                } else {
                    // in a long dropout: the nearest symbols with a pilot and the 3 behind them (then
                    // every carrier has one). Never all of the block's: the work grows with their cube
                    let ring = |d: usize| (s.saturating_sub(d), (s + d + 1).min(n_sym));
                    let first = (r.near_symbols + 1..n_sym).find(|&d| !around(ring(d).0, ring(d).1, r.near_carriers).is_empty());
                    near = first.map_or(vec![], |d| around(ring(d + 3).0, ring(d + 3).1, r.near_carriers));
                }
                if near.is_empty() {
                    continue; // (an error of 1e30: cells nobody knows anything about)
                }
                let n = near.len();
                // the pilots' places from the group's first cell, then the group's own cells
                let mut places: Vec<(i32, i32)> = near.iter()
                    .map(|&i| ((i / nc) as i32 - s as i32, bins[i % nc] as i32 - bins[c0] as i32)).collect();
                places.extend((c0..c1).map(|j| (0, (bins[j] - bins[c0]) as i32)));
                // (the split between the two is part of the pattern: an own cell may be a pilot too)
                places.push((n as i32, g as i32));
                let (weights, unknown) = solved.entry(places).or_insert_with_key(|places| {
                    let (pilots, own) = places[..n + g].split_at(n);
                    let to_own: Vec<Complex64> = pilots.iter().flat_map(|p| own.iter()
                        .map(|o| like.at((p.0 - o.0) as f64, (p.1 - o.1) as f64, fft_size))).collect();
                    let mut w = to_own.clone();
                    solve(&mut like.matrix(pilots, fft_size), n, &mut w, g);
                    // what the pilots leave unknown of each own cell, as a share of the power
                    let unknown = (0..g).map(|t| {
                        let known: f64 = (0..n).map(|i| (to_own[i * g + t].conj() * w[i * g + t]).re).sum();
                        (1.0 - known).max(0.0)
                    }).collect();
                    (w, unknown)
                });
                for t in 0..g {
                    let me = s * nc + c0 + t;
                    out.h[me] = near.iter().enumerate().map(|(i, &p)| weights[i * g + t].conj() * x[p]).sum();
                    out.error[me] = (power * (like.noise + unknown[t])).max(1e-30);
                    if let Some(i) = near.iter().position(|&p| p == me) {
                        // its prediction from the others follows from the estimate with it: the
                        // error grows by 1 / (1 - its own weight), so does the expected one
                        let others = (1.0 - weights[i * g + t].re).max(1e-6);
                        out.surprise[me] = (x[me] - out.h[me]).norm_sqr() / others / (power * like.noise).max(1e-30);
                    }
                }
            }
        }
    }
    out.turns = (3 * turns.len() >= all && all > 0).then(|| crate::ofdm_rx::median(&turns));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;

    /// air's grid, 200 carriers and `n_sym` symbols (air: 11) of 0.1 s: the direct path and 30 echoes (0.2 of
    /// the energy, 8 ms) whose lengths change by up to `turn` radians a symbol. Returns the
    /// true channel, the pilots' channel with noise of power `noise`, and where they are.
    fn scene(n_sym: usize, turn: f64, noise: f64, seed: u64) -> (Vec<Complex64>, Vec<Complex64>, Vec<bool>, Vec<usize>) {
        let bins: Vec<usize> = (1200..1400).collect();
        let nc = bins.len();
        let mut r = Rng::new(seed);
        let echoes: Vec<(f64, Complex64, f64)> = (0..30).map(|_| {
            let g = Complex64::new(r.normal(), r.normal()) * (0.2f64 / 60.0).sqrt();
            (r.exponential(8.0 * MS), g, turn * (2.0 * r.uniform() - 1.0))
        }).collect();
        let truth: Vec<Complex64> = (0..n_sym * nc).map(|i| {
            let (s, k) = ((i / nc) as f64, bins[i % nc] as f64);
            0.8f64.sqrt() + echoes.iter().map(|(d, g, w)| g * Complex64::from_polar(1.0, w * s - TAU * k * d / 3840.0)).sum::<Complex64>()
        }).collect();
        let seen: Vec<bool> = (0..n_sym * nc).map(|i| (i / nc + i % nc) % 4 == 0).collect();
        let x = truth.iter().zip(&seen).map(|(h, &p)| {
            let n = Complex64::new(r.normal(), r.normal()) * (noise / 2.0).sqrt();
            if p { h + n } else { ZERO }
        }).collect();
        (truth, x, seen, bins)
    }

    fn mean_error(truth: &[Complex64], h: &[Complex64]) -> f64 {
        truth.iter().zip(h).map(|(a, b)| (a - b).norm_sqr()).sum::<f64>() / truth.len() as f64
    }

    /// Against each carrier's mean over the block, the best a still channel's plain average can
    /// do: better standing still too (the neighbours help), several times better where the paths
    /// move apart; and the error it expects is the error it makes.
    #[test]
    fn follows_paths_that_move_apart() {
        for (turn, noise, share) in [(0.0, 0.01, 1.0), (0.0, 0.3, 0.5), (0.8, 0.01, 0.33)] {
            for seed in 1..=4 {
                let (truth, x, seen, bins) = scene(11, turn, noise, seed);
                let c = estimate(&x, &seen, 11, &bins, 3840, 4);
                let err = mean_error(&truth, &c.h);
                let mean: Vec<Complex64> = (0..x.len()).map(|i| {
                    let pilots: Vec<usize> = (0..11).map(|s| s * bins.len() + i % bins.len()).filter(|&p| seen[p]).collect();
                    pilots.iter().map(|&p| x[p]).sum::<Complex64>() / pilots.len() as f64
                }).collect();
                let plain = mean_error(&truth, &mean);
                assert!(err < share * plain, "turn {turn}, noise {noise}, seed {seed}: error {err:.4}, plain {plain:.4}");
                let expected = c.error.iter().sum::<f64>() / c.error.len() as f64;
                let made = err + noise;
                assert!((0.6..1.7).contains(&(expected / made)), "expected {expected:.4}, made {made:.4}");
            }
        }
    }

    /// A long block of a still channel (narrow, ultra): better than each carrier's mean over 16
    /// symbols either side, though most of those are too far for the neighbours to help.
    #[test]
    fn a_still_channel_uses_the_far_pilots() {
        let n_sym = 60;
        for seed in 1..=4 {
            let (truth, x, seen, bins) = scene(n_sym, 0.0, 0.1, seed);
            let nc = bins.len();
            let mean: Vec<Complex64> = (0..x.len()).map(|i| {
                let s = i / nc;
                let pilots: Vec<usize> = (s.saturating_sub(16)..(s + 17).min(n_sym)).map(|r| r * nc + i % nc).filter(|&p| seen[p]).collect();
                pilots.iter().map(|&p| x[p]).sum::<Complex64>() / pilots.len() as f64
            }).collect();
            let (err, plain) = (mean_error(&truth, &estimate(&x, &seen, n_sym, &bins, 3840, 4).h), mean_error(&truth, &mean));
            println!("seed {seed}: {:.2} of the mean's error", err / plain);
            assert!(err < 0.9 * plain, "seed {seed}: error {err:.5}, plain {plain:.5}");
        }
    }

    /// A pilot is as surprising as the others where only noise is, much more under a whistle.
    #[test]
    fn a_whistle_surprises() {
        let (_, mut x, seen, bins) = scene(11, 0.0, 0.01, 5);
        let nc = bins.len();
        for s in 0..11 {
            x[s * nc + 100] += if seen[s * nc + 100] { Complex64::from_polar(1.0, s as f64) } else { ZERO };
        }
        let c = estimate(&x, &seen, 11, &bins, 3840, 4);
        let mean = |j: usize| {
            let v: Vec<f64> = (0..11).filter(|s| seen[s * nc + j]).map(|s| c.surprise[s * nc + j]).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        let quiet = (0..60).map(mean).sum::<f64>() / 60.0;
        assert!(mean(100) > 5.0 * quiet, "{} against {quiet}", mean(100));
    }

    /// A long block with a long dropout: the cells inside it are estimated from the pilots nearest to
    /// them, not from the whole block (the work grows with the cube of their number).
    #[test]
    fn a_long_dropout() {
        let bins: Vec<usize> = (16..104).collect();
        let (n_sym, nc) = (400, bins.len());
        let seen: Vec<bool> = (0..n_sym * nc).map(|i| (i / nc + i % nc) % 4 == 0 && !(100..160).contains(&(i / nc))).collect();
        let x: Vec<Complex64> = seen.iter().map(|&p| if p { ONE } else { ZERO }).collect();
        let t = std::time::Instant::now();
        let c = estimate(&x, &seen, n_sym, &bins, 1920, 4);
        let took = t.elapsed().as_secs_f64();
        assert!(took < 10.0, "{took:.1} s"); // 0.03 s; 125 s with all of the block's pilots
        assert!(c.error.iter().all(|e| e.is_finite()));
        let worst = |s0: usize, s1: usize| c.h[s0 * nc..s1 * nc].iter().map(|h| (h - ONE).norm()).fold(0.0, f64::max);
        assert!(worst(0, 100) < 0.01 && worst(100, 160) < 0.5, "{:.3}, in the dropout {:.3}", worst(0, 100), worst(100, 160));
    }

    /// Nothing to go by (silence, no pilot, one symbol, fewer carriers than a window): finite
    /// numbers, and the same ones every time.
    #[test]
    fn empty_and_small_blocks() {
        let (_, x, seen, bins) = scene(11, 0.3, 0.1, 6);
        let nc = bins.len();
        let finite = |c: &Cells| c.h.iter().all(|h| h.is_finite()) && c.error.iter().all(|e| e.is_finite() && *e > 0.0)
            && c.surprise.iter().all(|s| s.is_finite());
        assert!(finite(&estimate(&vec![ZERO; 11 * nc], &seen, 11, &bins, 3840, 4)));
        assert!(finite(&estimate(&x, &vec![false; 11 * nc], 11, &bins, 3840, 4)));
        assert!(finite(&estimate(&x[..nc], &seen[..nc], 1, &bins, 3840, 4)));
        let few = |v: &[Complex64]| (0..11).flat_map(|s| v[s * nc..s * nc + 8].to_vec()).collect::<Vec<_>>();
        let few_seen: Vec<bool> = (0..11).flat_map(|s| seen[s * nc..s * nc + 8].to_vec()).collect();
        assert!(finite(&estimate(&few(&x), &few_seen, 11, &bins[..8], 3840, 4)));
        let (a, b) = (estimate(&x, &seen, 11, &bins, 3840, 4), estimate(&x, &seen, 11, &bins, 3840, 4));
        assert!(a.h == b.h && a.error == b.error && a.surprise == b.surprise);
    }
}
