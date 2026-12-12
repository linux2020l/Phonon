//! OFDM modem (PROTOCOL 6.3). This file: the profiles (as a table), the constellations,
//! the known sequences (pilots, scrambler) and the TRANSMITTER (`modulate_block`). The
//! receiver is ofdm_rx.rs.
//!
//! The transmitter's samples come from float math (FFT): a port must match them within
//! float tolerance (ARCHITECTURE 2), checked against the vectors of PROTOCOL 17 (which round
//! every sample to 2^-24).

use std::sync::Arc;

use rustfft::num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use crate::hash::fmix32;

pub const SAMPLE_RATE: f64 = 48000.0;
pub const OUTPUT_RMS: f64 = 0.3;
pub const CLIP: f64 = 1.0;
/// Clip-and-filter rounds of the PAPR reduction (DESIGN E37 item 8: 4 rounds clipping at
/// full scale left peaks that grew back over it after the filter, and the final hard clip
/// cut 2-4 % of the samples at the low targets: broadband clicks, the "stripes" seen on a
/// waterfall; 8 rounds clipping at PAPR_CLIP_LEVEL leave <= 0.03 %).
pub const PAPR_ITERATIONS: usize = 8;
/// The level the PAPR rounds clip at, as a share of CLIP: a little under full scale, so that
/// what the out-of-band filter grows back stays under the final hard clip.
pub const PAPR_CLIP_LEVEL: f64 = 0.95;
/// The Doppler pilot's notch, in every profile (PROTOCOL 6.3).
pub const PILOT_NOTCH_HZ: (f64, f64) = (6925.0, 7075.0);

/// An OFDM profile. Receiver-only fields are kept for later.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: &'static str,
    pub band_hz: (f64, f64),
    pub cp: usize,
    pub backoff: usize,
    pub freq_smooth: usize,
    pub fft_size: usize,
    pub pilot_spacing: usize,
    pub min_block_symbols: usize,
    /// Transmitter policy: the interleaving depth (codewords per block) when the caller
    /// gives none and min_block_symbols does not set it (PROTOCOL 6.5, DECISIONS D3).
    pub default_depth: usize,
    pub time_smooth: usize,
    pub timing_per_symbol: bool,
    pub notch_hz: Option<(f64, f64)>,
}

impl Profile {
    pub fn spacing_hz(&self) -> f64 {
        SAMPLE_RATE / self.fft_size as f64
    }

    pub fn symbol(&self) -> usize {
        self.fft_size + self.cp
    }

    /// FFT bins used: the band, minus the notch, cut to a multiple of pilot_spacing.
    pub fn carriers(&self) -> Vec<usize> {
        let sp = self.spacing_hz();
        let lo = (self.band_hz.0 / sp).ceil() as usize;
        let hi = (self.band_hz.1 / sp).floor() as usize;
        let mut bins: Vec<usize> = (lo..=hi)
            .filter(|&b| match self.notch_hz {
                Some((n0, n1)) => {
                    let f = b as f64 * sp;
                    f < n0 || f > n1
                }
                None => true,
            })
            .collect();
        bins.truncate(bins.len() / self.pilot_spacing * self.pilot_spacing);
        bins
    }

}

/// The profiles of PROTOCOL 6.3.
pub fn profile(name: &str) -> Option<Profile> {
    let base = Profile {
        name: "",
        band_hz: (0.0, 0.0),
        cp: 0,
        backoff: 0,
        freq_smooth: 2,
        fft_size: 1920,
        pilot_spacing: 4,
        min_block_symbols: 0,
        default_depth: 4,
        time_smooth: 12,
        timing_per_symbol: true,
        notch_hz: Some(PILOT_NOTCH_HZ),
    };
    Some(match name {
        "narrow" => Profile { name: "narrow", band_hz: (400.0, 2600.0), cp: 384, backoff: 192,
                              time_smooth: 4, timing_per_symbol: false,
                              // 8: a ~1 s fade on HF / FM costs a block of 4 (DECISIONS D3, 2026-12-12)
                              default_depth: 8, ..base },
        "room" => Profile { name: "room", band_hz: (800.0, 6000.0), cp: 2160, backoff: 144,
                            freq_smooth: 0, fft_size: 3840, ..base },
        "air" => Profile { name: "air", band_hz: (300.0, 20000.0), cp: 960, backoff: 96,
                           freq_smooth: 0, fft_size: 3840, min_block_symbols: 8, ..base },
        "ultra" => Profile { name: "ultra", band_hz: (400.0, 3400.0), cp: 768, backoff: 192,
                             time_smooth: 4, timing_per_symbol: false, notch_hz: None, ..base },
        _ => return None,
    })
}

/// A modulation: bits per carrier, the per-axis Gray PAM (None = BPSK) and the scale
/// to unit mean energy.
#[derive(Debug, Clone, PartialEq)]
pub struct Modulation {
    pub name: &'static str,
    pub bpc: usize,
    /// (levels, Gray bits per level: gray[i * (bpc/2) + j], MSB first)
    pub pam: Option<(Vec<f64>, Vec<u8>)>,
    pub scale: f64,
}

/// 2^bits-PAM, levels -(L-1)..(L-1) step 2, level i carries the bits of i ^ (i >> 1)
/// (PROTOCOL 6.3).
fn gray_pam(bits: usize) -> (Vec<f64>, Vec<u8>) {
    let n = 1usize << bits;
    let levels = (0..n).map(|i| -(n as f64 - 1.0) + 2.0 * i as f64).collect();
    let mut gray = Vec::with_capacity(n * bits);
    for i in 0..n {
        let g = i ^ (i >> 1);
        for j in (0..bits).rev() {
            gray.push(((g >> j) & 1) as u8);
        }
    }
    (levels, gray)
}

pub fn modulation(name: &str) -> Option<Modulation> {
    let qam = |bpc: usize, energy: f64, name: &'static str| Modulation {
        name,
        bpc,
        pam: Some(gray_pam(bpc / 2)),
        scale: 1.0 / energy.sqrt(),
    };
    Some(match name {
        "bpsk" => Modulation { name: "bpsk", bpc: 1, pam: None, scale: 1.0 },
        // QPSK's 2-PAM is (+1, -1) with bit 0 -> +1: NOT the -1, +1 order.
        "qpsk" => Modulation { name: "qpsk", bpc: 2, pam: Some((vec![1.0, -1.0], vec![0, 1])),
                               scale: 1.0 / 2f64.sqrt() },
        "16qam" => qam(4, 10.0, "16qam"),
        "64qam" => qam(6, 42.0, "64qam"),
        "256qam" => qam(8, 170.0, "256qam"),
        "1024qam" => qam(10, 682.0, "1024qam"),
        "4096qam" => qam(12, 2730.0, "4096qam"),
        _ => return None,
    })
}

impl Modulation {
    /// Bits (0 / 1, `bpc` per point) -> one constellation point.
    fn map(&self, bits: &[u8]) -> Complex64 {
        match &self.pam {
            None => Complex64::new(1.0 - 2.0 * bits[0] as f64, 0.0),
            Some((levels, gray)) => {
                let half = self.bpc / 2;
                let level_of = |b: &[u8]| {
                    // the level whose Gray bits are b (lut[gray @ weights] = levels)
                    let v = b.iter().fold(0usize, |a, &x| (a << 1) | x as usize);
                    let li = (0..levels.len())
                        .find(|&li| gray[li * half..(li + 1) * half].iter()
                            .fold(0usize, |a, &x| (a << 1) | x as usize) == v)
                        .expect("Gray table covers every value");
                    levels[li]
                };
                Complex64::new(level_of(&bits[..half]) * self.scale, level_of(&bits[half..]) * self.scale)
            }
        }
    }
}

/// PAPR target by profile and modulation; None = not clipped (transmitter policy,
/// DECISIONS B7). Chosen in DESIGN E37 item 8 on a peak-limited channel (the noise fixed
/// against full scale), each the best within 0.2 dB of its measured optimum: BPSK / QPSK
/// 4 dB, 16QAM 7, 64QAM 8, 256QAM 9; room keeps 9 / 11 for 64 / 256QAM (its 256QAM loses
/// 2 dB at 9) and ultra takes 10 for 256QAM; 1024 / 4096QAM stay unclipped (any target
/// costs them >= 1 dB). narrow 16QAM keeps 8: narrow is the radio profile, and through the
/// FM model 7 lost ~0.5 dB (DESIGN E18, E37 item 8: the louder mean drives the radio's
/// limiter harder); a live A/B through a radio decides (HARDWARE_TESTS 4).
pub fn default_papr_db(profile: &str, modulation: &str) -> Option<f64> {
    match (profile, modulation) {
        ("narrow", "16qam") => return Some(8.0),
        ("room", "64qam") => return Some(9.0),
        ("room", "256qam") => return Some(11.0),
        ("ultra", "256qam") => return Some(10.0),
        _ => {}
    }
    match modulation {
        "bpsk" | "qpsk" => Some(4.0),
        "16qam" => Some(7.0),
        "64qam" => Some(8.0),
        "256qam" => Some(9.0),
        _ => None,
    }
}

/// An OFDM modem: profile + modulation (+ an edge modulation below a frequency: the
/// uneven modems of E23, "air-1024qam-lo64").
pub struct OfdmModem {
    pub profile: Profile,
    pub carriers: Vec<usize>,
    pub classes: Vec<Modulation>,
    /// Class (index into `classes`) of every carrier.
    pub carrier_class: Vec<usize>,
    pub papr_db: Option<f64>,
    /// Data bits per symbol for each row of the pilot pattern.
    pub row_bits: Vec<usize>,
    /// The carrier turn of PROTOCOL 6.3 (BPSK data modems): carrier j's pilots and data
    /// multiplied by exp(i pi j^2 / n). None = not turned (every other modem, and the
    /// headers, see `unturned`).
    pub turn: Option<Vec<Complex64>>,
    fft: Arc<dyn Fft<f64>>,
    ifft: Arc<dyn Fft<f64>>,
}

/// Uneven modems (E23): name -> (profile, modulation, modulation below low_hz, low_hz).
pub fn uneven(name: &str) -> Option<(&'static str, &'static str, &'static str, f64)> {
    match name {
        "air-1024qam-lo64" => Some(("air", "1024qam", "64qam", 2700.0)),
        _ => None,
    }
}

impl OfdmModem {
    pub fn new(profile: Profile, modulation: Modulation, papr_db: Option<f64>,
               edge: Option<(Modulation, f64)>) -> OfdmModem {
        let carriers = profile.carriers();
        let sp = profile.spacing_hz();
        let mut classes = vec![modulation];
        let mut carrier_class = vec![0usize; carriers.len()];
        if let Some((m, low_hz)) = edge {
            classes.push(m);
            // carriers below low_hz (outside the core band) -> class 1
            for (c, &k) in carrier_class.iter_mut().zip(&carriers) {
                let f = k as f64 * sp;
                if f < low_hz || f > f64::INFINITY {
                    *c = 1;
                }
            }
        }
        let ps = profile.pilot_spacing;
        let row_bits = (0..ps)
            .map(|r| (0..carriers.len())
                .filter(|&j| (j + r) % ps != 0)
                .map(|j| classes[carrier_class[j]].bpc)
                .sum())
            .collect();
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(profile.fft_size);
        let ifft = planner.plan_fft_inverse(profile.fft_size);
        // Why turn BPSK: with every cell real (data AND pilots) each symbol is an even
        // function of time, so is its clipping error, and an even error's spectrum is real:
        // ALL the clipping noise would land on the data axis (DECISIONS B14). Quadratic
        // phases (Newman's) break that symmetry; a linear phase would not (it is only a
        // time shift, still symmetric about another sample).
        let turn = (classes.len() == 1 && classes[0].pam.is_none()).then(|| {
            let n = carriers.len() as f64;
            (0..carriers.len())
                .map(|j| {
                    let phi = std::f64::consts::PI * (j * j) as f64 / n;
                    Complex64::new(phi.cos(), phi.sin())
                })
                .collect()
        });
        OfdmModem { profile, carriers, classes, carrier_class, papr_db, row_bits, turn, fft, ifft }
    }

    /// The same modem without the carrier turn: the fast and air headers (and analog's
    /// meta frame) stay real BPSK (PROTOCOL 6.3).
    pub fn unturned(mut self) -> OfdmModem {
        self.turn = None;
        self
    }

    /// By name: "air-16qam", "air-1024qam-lo64".
    pub fn by_name(name: &str) -> Option<OfdmModem> {
        let base = name;
        if let Some((p, m, low, low_hz)) = uneven(base) {
            return Some(OfdmModem::new(profile(p)?, modulation(m)?, default_papr_db(p, m),
                                       Some((modulation(low)?, low_hz))));
        }
        let (p, m) = base.split_once('-')?;
        Some(OfdmModem::new(profile(p)?, modulation(m)?, default_papr_db(p, m), None))
    }

    pub fn uniform(&self) -> bool {
        self.classes.len() == 1
    }

    pub fn is_pilot(&self, s: usize, j: usize) -> bool {
        (j + s) % self.profile.pilot_spacing == 0
    }

    /// OFDM symbols for a block of n_bytes.
    pub fn n_symbols(&self, n_bytes: usize) -> usize {
        let bits = n_bytes * 8;
        if self.uniform() {
            return bits.div_ceil(self.row_bits[0]);
        }
        let per: usize = self.row_bits.iter().sum();
        let (full, rem) = (bits / per, bits % per);
        let mut n = full * self.row_bits.len();
        if rem > 0 {
            // the first row count whose running sum reaches rem (np.searchsorted + 1)
            let mut acc = 0;
            for (r, &b) in self.row_bits.iter().enumerate() {
                acc += b;
                if acc >= rem {
                    n += r + 1;
                    break;
                }
            }
        }
        n
    }

    /// Data bits carried by n_sym symbols.
    pub fn bits_in(&self, n_sym: usize) -> usize {
        let ps = self.row_bits.len();
        (n_sym / ps) * self.row_bits.iter().sum::<usize>() + self.row_bits[..n_sym % ps].iter().sum::<usize>()
    }

    pub fn samples_for_bytes(&self, n_bytes: usize) -> usize {
        self.n_symbols(n_bytes) * self.profile.symbol()
    }

    /// Pilot value at symbol s, carrier index j: 1 - 2 (fmix32((s << 12) | j) & 1).
    pub fn pilot_value(s: usize, j: usize) -> f64 {
        1.0 - 2.0 * (fmix32(((s as u32) << 12) | j as u32) & 1) as f64
    }

    /// Scrambler byte i = fmix32(i + 0xA5A5) & 0xFF, restarted every block.
    pub fn scrambler(n: usize) -> Vec<u8> {
        (0..n).map(|i| (fmix32(i as u32 + 0xA5A5) & 0xFF) as u8).collect()
    }

    /// One block of data -> samples.
    pub fn modulate_block(&self, data: &[u8]) -> Vec<f64> {
        let nc = self.carriers.len();
        let n_sym = self.n_symbols(data.len());
        let n_bits = self.bits_in(n_sym);
        // Pad to whole symbols BEFORE scrambling (an unscrambled zero tail = one big peak).
        let mut padded = data.to_vec();
        padded.resize(n_bits.div_ceil(8), 0);
        let scr = Self::scrambler(padded.len());
        let bits: Vec<u8> = padded.iter().zip(&scr)
            .flat_map(|(&d, &s)| (0..8).rev().map(move |b| ((d ^ s) >> b) & 1))
            .take(n_bits)
            .collect();

        // The grid, symbol by symbol, carriers ascending: pilots and data points.
        let mut grid = vec![Complex64::new(0.0, 0.0); n_sym * nc];
        let mut pos = 0;
        for s in 0..n_sym {
            for j in 0..nc {
                grid[s * nc + j] = if self.is_pilot(s, j) {
                    Complex64::new(Self::pilot_value(s, j), 0.0)
                } else {
                    let m = &self.classes[self.carrier_class[j]];
                    let pt = m.map(&bits[pos..pos + m.bpc]);
                    pos += m.bpc;
                    pt
                };
            }
        }

        self.modulate_grid(&grid, n_sym)
    }

    /// A grid of n_sym x carriers points (pilots included) -> samples: IFFT, level, PAPR
    /// reduction, cyclic prefix, clipping (the second half of modulate_block; the analog
    /// modem fills the data cells with its own values: analog.AnalogOfdm.modulate_values).
    pub fn modulate_grid(&self, grid: &[Complex64], n_sym: usize) -> Vec<f64> {
        let p = &self.profile;
        let n = p.fft_size;
        let nc = self.carriers.len();
        let rms = match self.papr_db {
            None => OUTPUT_RMS,
            Some(db) => 10f64.powf(-db / 20.0),
        };
        let gain = rms * n as f64 / (2.0 * nc as f64).sqrt();
        let mut body = vec![0.0f64; n_sym * n];
        let mut spec = vec![Complex64::new(0.0, 0.0); n];
        for s in 0..n_sym {
            spec.iter_mut().for_each(|c| *c = Complex64::new(0.0, 0.0));
            for (j, &k) in self.carriers.iter().enumerate() {
                spec[k] = match &self.turn {
                    Some(t) => grid[s * nc + j] * t[j],
                    None => grid[s * nc + j],
                };
            }
            self.irfft_into(&mut spec, &mut body[s * n..(s + 1) * n]);
            body[s * n..(s + 1) * n].iter_mut().for_each(|v| *v *= gain);
        }
        if self.papr_db.is_some() {
            self.reduce_papr(&mut body, n_sym);
        }
        let sym = p.symbol();
        let mut out = vec![0.0f64; n_sym * sym];
        for s in 0..n_sym {
            let b = &body[s * n..(s + 1) * n];
            let o = &mut out[s * sym..(s + 1) * sym];
            o[..p.cp].copy_from_slice(&b[n - p.cp..]); // cyclic prefix
            o[p.cp..].copy_from_slice(b);
        }
        out.iter_mut().for_each(|v| *v = v.clamp(-CLIP, CLIP));
        out
    }

    /// scipy's irfft: a half spectrum (bins 0..=N/2 in spec[..=N/2]) -> N real samples,
    /// normalised by 1/N. `spec` is used as the work buffer (length N).
    fn irfft_into(&self, spec: &mut [Complex64], out: &mut [f64]) {
        let n = spec.len();
        // Hermitian completion; DC and Nyquist are taken as real (as irfft does).
        spec[0].im = 0.0;
        if n % 2 == 0 {
            spec[n / 2].im = 0.0;
        }
        for k in 1..n.div_ceil(2) {
            spec[n - k] = spec[k].conj();
        }
        self.ifft.process(spec);
        let inv = 1.0 / n as f64;
        for (o, c) in out.iter_mut().zip(spec.iter()) {
            *o = c.re * inv;
        }
    }

    /// Iterative clipping and filtering of the symbol bodies:
    /// clip at PAPR_CLIP_LEVEL of full scale, then remove what the clipping put outside our
    /// carriers.
    fn reduce_papr(&self, body: &mut [f64], n_sym: usize) {
        let n = self.profile.fft_size;
        let mut keep = vec![false; n / 2 + 1];
        self.carriers.iter().for_each(|&k| keep[k] = true);
        let mut spec = vec![Complex64::new(0.0, 0.0); n];
        for _ in 0..PAPR_ITERATIONS {
            for s in 0..n_sym {
                let b = &mut body[s * n..(s + 1) * n];
                for (c, &v) in spec.iter_mut().zip(b.iter()) {
                    *c = Complex64::new(v.clamp(-CLIP * PAPR_CLIP_LEVEL, CLIP * PAPR_CLIP_LEVEL), 0.0);
                }
                self.fft.process(&mut spec);
                for (k, &kp) in keep.iter().enumerate() {
                    if !kp {
                        spec[k] = Complex64::new(0.0, 0.0);
                    }
                }
                self.irfft_into(&mut spec, b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrier_counts() {
        // PROTOCOL 6.3: narrow 88, room 416, air 1564, ultra 120
        for (name, n) in [("narrow", 88), ("room", 416), ("air", 1564), ("ultra", 120)] {
            assert_eq!(profile(name).unwrap().carriers().len(), n, "{name}");
        }
    }

    /// The carrier turn (PROTOCOL 6.3, DECISIONS B14): a BPSK data modem's clipping noise
    /// lies on both axes alike; without the turn it all lies on the data axis.
    #[test]
    fn bpsk_turn_splits_the_clipping_noise() {
        // (along, across): the mean squared error of the sent cells on the data axis and
        // across it, after the mean gain the clipping gives (the receiver's channel estimate
        // takes that gain out too)
        fn noise(m: &OfdmModem) -> (f64, f64) {
            let p = &m.profile;
            let (n, nc, sym) = (p.fft_size, m.carriers.len(), p.symbol());
            let data: Vec<u8> = (0..4000u32).map(|i| (fmix32(i) & 0xFF) as u8).collect();
            let x = m.modulate_block(&data);
            let gain = 10f64.powf(-m.papr_db.unwrap() / 20.0) * n as f64 / (2.0 * nc as f64).sqrt();
            let n_bits = m.bits_in(x.len() / sym);
            let scr = OfdmModem::scrambler(n_bits.div_ceil(8));
            let mut padded = data.clone();
            padded.resize(n_bits.div_ceil(8), 0);
            let bits: Vec<f64> = padded.iter().zip(&scr)
                .flat_map(|(&d, &s)| (0..8).rev().map(move |b| 1.0 - 2.0 * (((d ^ s) >> b) & 1) as f64))
                .collect();
            let (mut sent, mut got) = (Vec::new(), Vec::new());
            let (mut pos, mut spec) = (0, vec![Complex64::new(0.0, 0.0); n]);
            for s in 0..x.len() / sym {
                for (c, &v) in spec.iter_mut().zip(&x[s * sym + p.cp..(s + 1) * sym]) {
                    *c = Complex64::new(v, 0.0);
                }
                m.fft.process(&mut spec);
                for (j, &k) in m.carriers.iter().enumerate() {
                    let t = m.turn.as_ref().map_or(Complex64::new(1.0, 0.0), |t| t[j]);
                    let v = if m.is_pilot(s, j) {
                        OfdmModem::pilot_value(s, j)
                    } else {
                        pos += 1;
                        bits[pos - 1]
                    };
                    sent.push(v);
                    got.push(spec[k] / t / gain);
                }
            }
            let a = sent.iter().zip(&got).map(|(s, g)| s * g.re).sum::<f64>() / sent.len() as f64;
            let along = sent.iter().zip(&got).map(|(s, g)| (g.re / a - s).powi(2)).sum::<f64>();
            let across = got.iter().map(|g| (g.im / a).powi(2)).sum::<f64>();
            (along / sent.len() as f64, across / sent.len() as f64)
        }
        for name in ["narrow-bpsk", "ultra-bpsk", "air-bpsk"] {
            let m = OfdmModem::by_name(name).unwrap();
            assert!(m.turn.is_some(), "{name}");
            let (along, across) = noise(&m);
            assert!(along > 0.003 && (0.7..1.4).contains(&(along / across)), "{name}: {along} {across}");
            // without the turn (the headers): all on the data axis
            let (along0, across0) = noise(&OfdmModem::by_name(name).unwrap().unturned());
            assert!(across0 < 1e-6 && along0 > 1.5 * along, "{name} unturned: {along0} {across0}");
        }
        for name in ["narrow-qpsk", "air-16qam", "air-1024qam-lo64"] {
            assert!(OfdmModem::by_name(name).unwrap().turn.is_none(), "{name}");
        }
    }

    #[test]
    fn gray_tables() {
        let (l, g) = gray_pam(2); // _PAM4: -3 00, -1 01, 1 11, 3 10
        assert_eq!(l, vec![-3.0, -1.0, 1.0, 3.0]);
        assert_eq!(g, vec![0, 0, 0, 1, 1, 1, 1, 0]);
    }
}
