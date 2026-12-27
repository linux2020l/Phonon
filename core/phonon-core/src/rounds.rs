//! A lost block decoded in rounds (receiver behaviour, PROTOCOL 15; DECISIONS B37).
//!
//! The pilots are 1/4 or 1/6 of a block's cells. A phone that moves in a room changes the channel faster than
//! they can tell. But most of the block's other cells are nearly known too, even when its codewords fail: the
//! soft bits after the LDPC decoder are better than those before it. So every cell becomes a pilot, as sure
//! as its bits are; the channel is estimated again from all of them, the codewords are decoded again, and so on
//! while more of them hold. (Known as turbo equalisation, or iterative channel estimation.)
//!
//! Only adds codewords: each passes its CRC as any other. Deterministic, whatever the number of threads.

use rustfft::num_complex::Complex64;

use crate::demap::{soft_demap, Pam};
use crate::ldpc;
use crate::ofdm::{Modulation, OfdmModem};
use crate::ofdm_rx::{smooth_carriers, BlockCells};
use crate::rx::{codeword_llrs, BlockParams};
use crate::wiener::{self, Likeness};

/// At most this many. All of them together take 0.1-0.3 s a lost block on a PC.
const ROUNDS: usize = 8;
/// The likeness of the channel is judged anew in the first rounds only (it takes most of the time).
const FITS: usize = 3;
/// LDPC iterations of a round: the soft bits hardly change after them.
const ITERATIONS: u32 = 25;
/// The channel of a cell comes from the cells up to this many symbols and carriers around it.
const NEAR_SYMBOLS: i32 = 2;
const NEAR_CARRIERS: i32 = 8;
/// Carriers that share one likeness, about 1.2 kHz of air's: echoes turn faster the higher the tone.
const BAND_HZ: f64 = 1225.0;
/// The noise is judged over this many carriers to each side (ofdm_rx.rs has the same for the pilots).
const NOISE_CARRIERS: usize = 8;
/// A bit of a codeword that holds: as good as certain.
const SURE: f64 = 60.0;

const ZERO: Complex64 = Complex64 { re: 0.0, im: 0.0 };

/// What is believed to have been sent in each cell: the mean, and how far from it the truth may be (squared).
struct Belief {
    mean: Vec<Complex64>,
    spread: Vec<f64>,
}

impl Belief {
    fn sure(&self, i: usize) -> bool {
        self.mean[i].norm_sqr() > 0.6 && self.spread[i] < 0.1 * self.mean[i].norm_sqr()
    }
}

struct Block<'a> {
    modem: &'a OfdmModem,
    p: &'a BlockParams,
    cells: BlockCells,
    /// the first bit of each cell in the block's stream; None: a pilot
    bits_at: Vec<Option<usize>>,
    /// the scrambler, by byte
    scrambler: Vec<u8>,
}

/// The codewords of a block `cells` that the rounds decode; `known` = those decoded before (they help from the
/// start). None: not for this modem or packet (uneven modems, a repeated transmission's other bits).
pub fn decode(modem: &OfdmModem, cells: BlockCells, p: &BlockParams, known: &[Option<Vec<u8>>]) -> Option<Vec<Option<Vec<u8>>>> {
    if !modem.uniform() || p.rv != 0 || cells.error.is_empty() {
        return None;
    }
    let code = ldpc::code_of(p.fec)?;
    let nc = modem.carriers.len();
    let mut at = 0;
    let bits_at = (0..cells.y.len()).map(|i| (!modem.is_pilot(i / nc, i % nc)).then(|| {
        at += modem.classes[0].bpc;
        at - modem.classes[0].bpc
    })).collect();
    let mut b = Block { modem, p, cells, bits_at, scrambler: OfdmModem::scrambler(p.block_bytes()) };
    // each codeword's soft bits once it holds: kept, a later round cannot lose it
    let mut held: Vec<Option<Vec<f32>>> = known.iter().map(|w| w.as_ref().and_then(|w| code.encode(w)).map(|e| {
        (0..ldpc::N).map(|i| if e[i / 8] >> (7 - i % 8) & 1 == 1 { -SURE as f32 } else { SURE as f32 }).collect()
    })).collect();
    let mut words = known.to_vec();
    let mut steps = vec![wiener::START; b.bands().len()];
    let mut noise = vec![1.0; b.cells.y.len()];
    let mut count = vec![held.iter().flatten().count()];
    for round in 0..=ROUNDS {
        let soft = code.soft_many(&codeword_llrs(&b.soft_bits(), p), ITERATIONS);
        let soft: Vec<Vec<f32>> = soft.into_iter().enumerate().map(|(c, (word, bits))| {
            if word.is_some() && held[c].is_none() {
                words[c] = word;
                held[c] = Some(bits.iter().map(|v| v.signum() * SURE as f32).collect());
            }
            held[c].clone().unwrap_or(bits)
        }).collect();
        count.push(held.iter().flatten().count());
        let n = count.len();
        // nothing at all after two rounds, or no more in two: it goes no further
        let stuck = round >= 2 && (count[n - 1] == 0 || count[n - 1] == count[n - 3]);
        if count[n - 1] == held.len() || stuck || round == ROUNDS {
            break;
        }
        let belief = b.belief(&soft);
        b.estimate(&belief, &mut steps, &mut noise, round < FITS);
    }
    Some(words)
}

impl Block<'_> {
    fn modulation(&self) -> &Modulation {
        &self.modem.classes[0]
    }

    fn bands(&self) -> Vec<(usize, usize)> {
        let nc = self.modem.carriers.len();
        let hz = nc as f64 * crate::ofdm::SAMPLE_RATE / self.modem.profile.fft_size as f64;
        let width = nc.div_ceil(((hz / BAND_HZ).round() as usize).max(1));
        (0..nc).step_by(width).map(|a| (a, (a + width).min(nc))).collect()
    }

    /// The soft bits of the block's stream (unscrambled), in units of the likelihood itself: the decoder does not
    /// mind the scale, `belief` does.
    fn soft_bits(&self) -> Vec<f64> {
        let (m, c) = (self.modulation(), &self.cells);
        let data: Vec<usize> = (0..c.y.len()).filter(|&i| self.bits_at[i].is_some()).collect();
        let z: Vec<Complex64> = data.iter().map(|&i| c.y[i] / if c.h[i].norm() > 1e-12 { c.h[i] } else { Complex64::new(1e-12, 0.0) }).collect();
        let mut out = vec![0.0; data.len() * m.bpc];
        match &m.pam {
            None => {
                let re: Vec<f64> = z.iter().map(|v| v.re).collect();
                let w: Vec<f64> = data.iter().map(|&i| c.h[i].norm_sqr() / c.error[i]).collect();
                soft_demap(&[&re], &w, &Pam { levels: &[1.0, -1.0], gray: &[0, 1], nbits: 1 }, &mut out);
            }
            Some((levels, gray)) => {
                let (re, im): (Vec<f64>, Vec<f64>) = z.iter().map(|v| (v.re / m.scale, v.im / m.scale)).unzip();
                let w: Vec<f64> = data.iter().map(|&i| c.h[i].norm_sqr() / c.error[i] * m.scale * m.scale).collect();
                soft_demap(&[&re, &im], &w, &Pam { levels, gray, nbits: m.bpc / 2 }, &mut out);
            }
        }
        out.truncate(self.p.block_bytes() * 8);
        for (i, v) in out.iter_mut().enumerate() {
            *v = v.clamp(-SURE, SURE) * if self.scrambled(i) { -1.0 } else { 1.0 };
        }
        out
    }

    fn scrambled(&self, bit: usize) -> bool {
        self.scrambler[bit / 8] >> (7 - bit % 8) & 1 == 1
    }

    /// What each cell held, by the soft bits of the codewords (codeword by codeword).
    fn belief(&self, soft: &[Vec<f32>]) -> Belief {
        let (m, nc) = (self.modulation(), self.modem.carriers.len());
        let (depth, n) = (self.p.depth, self.p.block_bytes() / self.p.depth);
        // (byte of the block -> its codeword's byte: places, turned round)
        let from = crate::interleave::places(depth, n, self.p.row).map(|at| {
            let mut from = vec![(0, 0); at.len()];
            for (i, &b) in at.iter().enumerate() { from[b] = (i / n, i % n); }
            from
        });
        // the probability of a 0 in the stream's bit i (PROTOCOL 7: byte k * depth + c is byte k of codeword c)
        let zero = |i: usize| {
            if i >= self.p.block_bytes() * 8 {
                return 1.0; // (the last symbol's filling: zeros)
            }
            let (byte, bit) = (i / 8, i % 8);
            let (c, k) = from.as_ref().map_or((byte % depth, byte / depth), |f| f[byte]);
            let v = soft[c][k * 8 + bit] as f64 * if self.scrambled(i) { -1.0 } else { 1.0 };
            1.0 / (1.0 + (-v).exp())
        };
        let mut out = Belief { mean: vec![ZERO; self.cells.y.len()], spread: vec![0.0; self.cells.y.len()] };
        for i in 0..self.cells.y.len() {
            let Some(at) = self.bits_at[i] else {
                out.mean[i] = Complex64::new(OfdmModem::pilot_value(i / nc, i % nc), 0.0);
                continue;
            };
            // of one axis: the mean and the mean square of its levels
            let axis = |at: usize, levels: &[f64], gray: &[u8], n: usize| {
                levels.iter().enumerate().fold((0.0, 0.0), |a, (q, &l)| {
                    let w: f64 = (0..n).map(|k| if gray[q * n + k] == 0 { zero(at + k) } else { 1.0 - zero(at + k) }).product();
                    (a.0 + w * l, a.1 + w * l * l)
                })
            };
            let (re, im, scale) = match &m.pam {
                None => (axis(at, &[1.0, -1.0], &[0, 1], 1), (0.0, 0.0), 1.0),
                Some((levels, gray)) => (axis(at, levels, gray, m.bpc / 2), axis(at + m.bpc / 2, levels, gray, m.bpc / 2), m.scale),
            };
            out.mean[i] = Complex64::new(re.0, im.0) * scale;
            out.spread[i] = ((re.1 + im.1) * scale * scale - out.mean[i].norm_sqr()).max(0.0);
        }
        out
    }

    /// The channel of every cell from the cells around it. Every cell of a band has the same weights, solved
    /// once. For that all cells must look alike: one that is not sure says, by its share of doubt, what the round
    /// before said is there. A cell never tells about itself: its own error would confirm itself.
    fn estimate(&mut self, b: &Belief, steps: &mut [[usize; 7]], noise: &mut [f64], fit: bool) {
        let bins = &self.modem.carriers;
        let (nc, fft) = (bins.len(), self.modem.profile.fft_size);
        let c = &self.cells;
        let n = c.y.len();
        let n_sym = n / nc;
        let sure: Vec<bool> = (0..n).map(|i| b.sure(i) && c.error[i] < 1e29).collect();
        let seen: Vec<Complex64> = (0..n).map(|i| if sure[i] { c.y[i] / b.mean[i] } else { ZERO }).collect();
        let places: Vec<(i32, i32)> = (-NEAR_SYMBOLS..=NEAR_SYMBOLS)
            .flat_map(|s| (-NEAR_CARRIERS..=NEAR_CARRIERS).map(move |f| (s, f))).filter(|&p| p != (0, 0)).collect();
        let (b, c, noise_now) = (b, c, &*noise);
        let one_band = &|(b0, b1): (usize, usize), step: &mut [usize; 7]| -> Vec<(Complex64, f64)> {
            let (like, power): (Likeness, f64) = wiener::likeness(&seen, &sure, n_sym, bins, (b0, b1), step, fft, fit);
            let (weights, left) = like.weights(&places, fft);
            let width = b1 - b0;
            let cell = |k: usize| k / width * nc + b0 + k % width;
            // what each cell says of the channel, and how much of that is its own
            let (says, own): (Vec<Complex64>, Vec<f64>) = (0..n_sym * width).map(cell).map(|i| {
                let e = b.mean[i].norm_sqr();
                if e < 1e-6 || c.error[i] > 1e29 {
                    return (c.h[i], 0.0);
                }
                let doubt = (noise_now[i] + b.spread[i] / like.noise).max(1.0) - 1.0;
                let own = e / (e + doubt).max(1.0);
                (c.y[i] / b.mean[i] * own + c.h[i] * (1.0 - own), own)
            }).unzip();
            let square: f64 = weights.iter().map(|w| w.norm_sqr()).sum::<f64>().max(1e-12);
            (0..n_sym * width).map(|k| {
                let (i, s, j) = (cell(k), (k / width) as i32, (k % width) as i32);
                let (mut sum, mut lost) = (ZERO, 0.0);
                for (&(ds, df), w) in places.iter().zip(&weights) {
                    if (0..n_sym as i32).contains(&(s + ds)) && (0..width as i32).contains(&(j + df)) {
                        let k = (s + ds) as usize * width + (j + df) as usize;
                        sum += w * says[k];
                        lost += w.norm_sqr() * (1.0 - own[k]);
                    } else {
                        sum += w * c.h[i]; // beyond the edge: what was said of this very cell
                        lost += w.norm_sqr();
                    }
                }
                let error = power * (like.noise * noise_now[i] + left * (1.0 + lost / square));
                (sum, if c.error[i] > 1e29 { 1e30 } else { error.max(1e-30) })
            }).collect()
        };
        let (mut h, mut error) = (vec![ZERO; n], vec![1e30; n]);
        std::thread::scope(|t| {
            let runs: Vec<_> = self.bands().into_iter().zip(steps)
                .map(|(band, step)| (band, t.spawn(move || one_band(band, step)))).collect();
            for ((b0, b1), run) in runs {
                for (k, (a, e)) in run.join().expect("a band's thread").into_iter().enumerate() {
                    let i = k / (b1 - b0) * nc + b0 + k % (b1 - b0);
                    (h[i], error[i]) = (a, e);
                }
            }
        });
        // The noise is not even (a whistle, a click): what the sure cells missed by against what was
        // expected, by carrier and by symbol
        let miss: Vec<f64> = (0..n).map(|i| if sure[i] { (c.y[i] - h[i] * b.mean[i]).norm_sqr() / error[i] } else { 0.0 }).collect();
        let by_carrier = |v: &dyn Fn(usize) -> f64| -> Vec<f64> { (0..nc).map(|j| (0..n_sym).map(|s| v(s * nc + j)).sum()).collect() };
        let carrier = smooth_carriers(&by_carrier(&|i| miss[i]), &by_carrier(&|i| sure[i] as u8 as f64), NOISE_CARRIERS);
        for s in 0..n_sym {
            let row = s * nc..(s + 1) * nc;
            let (sum, looks) = row.clone().filter(|&i| sure[i])
                .fold((0.0, 0.0), |a, i| (a.0 + miss[i] / carrier[i % nc].max(1e-9), a.1 + 1.0));
            let symbol = if looks > 0.0 { f64::max(sum / looks, 1.0) } else { 1.0 };
            for i in row {
                let f = (carrier[i % nc] * symbol).clamp(0.05, 1e4);
                error[i] = (error[i] * f).min(1e30);
                noise[i] = (noise[i] * f).clamp(0.05, 1e4);
            }
        }
        (self.cells.h, self.cells.error) = (h, error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{hand_in_a_room, Rng};
    use crate::rx::fec_decode_block;

    /// A block of random codewords by `modem`, heard in a room by a phone that swings: what was sent, what the
    /// ordinary decoder gets, what the rounds make of it.
    #[allow(clippy::type_complexity)]
    fn moved(modem: &str, swing_m: f64, seed: u64) -> (Vec<Vec<u8>>, Vec<Option<Vec<u8>>>, Vec<Option<Vec<u8>>>) {
        let m = OfdmModem::by_name(modem).unwrap();
        let p = BlockParams { fec: "ldpc12", depth: 24, rv: 0, contents: crate::packet::Contents::NONE, row: 0 };
        let code = ldpc::code_of(p.fec).unwrap();
        let mut r = Rng::new(seed);
        let sent: Vec<Vec<u8>> = (0..p.depth).map(|_| (0..p.packet_size()).map(|_| r.next_u64() as u8).collect()).collect();
        let words: Vec<Vec<u8>> = sent.iter().map(|w| code.encode(w).unwrap()).collect();
        let block = crate::interleave::interleave(&words.iter().map(|w| &w[..]).collect::<Vec<_>>());
        let before = 9_600;
        let mut x = vec![0.0; before];
        x.extend(m.modulate_block(&block));
        x.extend(vec![0.0; before]);
        let mut x = hand_in_a_room(&x, swing_m, seed);
        x.iter_mut().for_each(|v| *v += 1e-3 * r.normal());
        let at = before + 60;
        let first = m.demodulate_block(&x, at, block.len(), 0.0, None, None).unwrap();
        let first: Vec<_> = fec_decode_block(&first.llr, &p, 0).into_iter().map(|w| w.0).collect();
        let cells = m.demodulate_cells(&x, at, block.len(), 0.0, None).unwrap();
        let after = decode(&m, cells, &p, &first).unwrap();
        (sent, first, after)
    }

    /// The channel changes faster than the pilots tell: the ordinary decoder gets a part of the words, or none.
    #[test]
    fn the_data_help_where_the_pilots_are_too_few() {
        for (swing_m, ordinary) in [(0.003, 1..20), (0.004, 0..1)] {
            let (sent, first, after) = moved("wide-room-16qam", swing_m, 3);
            assert!(ordinary.contains(&first.iter().flatten().count()), "{swing_m}: not the case meant");
            assert!(after.iter().zip(&sent).all(|(a, s)| a.as_ref() == Some(s)), "{swing_m}: {} words", after.iter().flatten().count());
        }
    }

    /// Too much movement: nothing, and no word that was not sent.
    #[test]
    fn nothing_is_made_up() {
        let (sent, first, after) = moved("wide-room-16qam", 0.0065, 3);
        assert_eq!(first.iter().flatten().count(), 0, "not the case meant");
        assert!(after.iter().zip(&sent).all(|(a, s)| a.as_ref().is_none_or(|a| a == s)));
    }

    /// Not for modems with several modulations, nor for a repeat's other bits.
    #[test]
    fn what_the_rounds_do_not_take() {
        let p = BlockParams { fec: "ldpc12", depth: 1, rv: 0, contents: crate::packet::Contents::NONE, row: 0 };
        let cells = || BlockCells { y: vec![ZERO; 1], h: vec![ZERO; 1], error: vec![1.0; 1] };
        assert!(decode(&OfdmModem::by_name("air-1024qam-lo64").unwrap(), cells(), &p, &[None]).is_none());
        assert!(decode(&OfdmModem::by_name("air-qpsk").unwrap(), cells(), &BlockParams { rv: 1, ..p }, &[None]).is_none());
    }
}
