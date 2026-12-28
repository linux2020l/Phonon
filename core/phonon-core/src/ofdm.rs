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
    /// Another backoff, tried on a block (or header) that fails: the window in the middle of
    /// the prefix, for a room whose strongest arrival, which the preamble is found at, is
    /// not the first (DECISIONS B23). None: the backoff is there already, or not measured.
    pub early_backoff: Option<usize>,
    /// Transmitter policy: the WOLA cross-fade between symbols, in samples (even; 0 =
    /// symbols joined edge to edge). At most cp - backoff and at most backoff, so it
    /// stays outside the receiver's FFT window (join_symbols).
    pub wola: usize,
    pub freq_smooth: usize,
    pub fft_size: usize,
    pub pilot_spacing: usize,
    pub min_block_symbols: usize,
    /// Transmitter policy: the interleaving depth (codewords per block) when the caller
    /// gives none and min_block_symbols does not set it (PROTOCOL 6.5, DECISIONS D3).
    pub default_depth: usize,
    pub time_smooth: usize,
    pub timing_per_symbol: bool,
    /// The plain average's other time_smooth, for a failed block (DECISIONS B25; `plain`): a
    /// longer one for a channel that stands still (a cable, a radio on the desk), where a dense
    /// modulation needs a better channel estimate than +-4 symbols give. None: long already.
    pub long_time_smooth: Option<usize>,
    pub notch_hz: Option<(f64, f64)>,
    /// Each codeword in its own part of the band (crate::interleave::places), not over the whole of it.
    pub words_by_hz: bool,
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

/// The widths of a radio's audio channel a narrow modem can be sent in (EXPERIMENT, the author 2026-12-25): (the name's
/// ending, first carrier, carriers, depth). "" is narrow as it was; the others are multiples of 12 carriers of 25 Hz,
/// so that every symbol has the same number of pilots at 1 in 4 and at 1 in 6. The order is on air (header::modem_id).
/// All hold 1025-1900 Hz: the preamble and the robust header are the same for every width. The depth grows with the
/// width: a block lasts as long as narrow's, against the same fades (DECISIONS D3).
pub const WIDTHS: [(&str, usize, usize, usize); 8] = [
    ("", 16, 88, 8), ("@0.9", 41, 36, 3), ("@1.5", 29, 60, 6), ("@2.7", 13, 108, 10),
    ("@3.6", 16, 144, 12), ("@4.2", 16, 168, 16), ("@5.1", 16, 204, 16), ("@6.0", 16, 240, 24)];

/// "narrow-64qam@4.2" -> ("narrow-64qam", its place in WIDTHS); None: an ending no narrow modem has.
pub fn split_width(modem: &str) -> Option<(&str, usize)> {
    let Some(at) = modem.find('@') else { return Some((modem, 0)) };
    let w = WIDTHS.iter().position(|w| w.0 == &modem[at..])?;
    modem.starts_with("narrow-").then_some((&modem[..at], w))
}

/// The profile a DATA modem uses (EXPERIMENT, the next format): every 6th cell a pilot instead of every 4th, +11 %
/// speed, where the channel estimate from the cells around (wiener.rs) loses less than that is worth: narrow from 64QAM
/// on, the BPSK and QPSK of room and air (notes 2026-12-24: 0-0.5 dB). 1/4 stays, codewords lost at 1/6
/// against 1/4:
/// - narrow up to 16QAM: short-wave fading (paths 4 ms apart, 2 Hz spread) 20-90 % against 0-5 %;
/// - air from 16QAM on: not measured (the room's 16QAM of 80 ms symbols lost 2 dB in a hand);
/// - air's old shape from 16QAM on: in a hand (34 dB, 12 rooms) 26 % against 4 %; still, 1024QAM loses 0.2-0.4 dB;
/// - ultra: 16QAM in a hand did not decode.
/// The headers and the analog pictures keep [`profile`].
pub fn data_profile(name: &str, modulation: &str) -> Option<Profile> {
    let mut p = profile(name)?;
    if matches!((name, modulation), ("narrow", "64qam" | "256qam" | "1024qam" | "4096qam") | ("room" | "air", "bpsk" | "qpsk")) {
        p.pilot_spacing = 6;
        // one carrier more, for a multiple of 6 (90: 400-2625 Hz)
        if name == "narrow" { p.band_hz.1 = 2625.0; }
    }
    // (every 16th costs 16384QAM about 1 dB, for 3 % of speed: DESIGN E99)
    if (name, modulation) == ("extreme", "16384qam") { p.pilot_spacing = 12; }
    Some(p)
}

/// The profiles of PROTOCOL 6.3.
pub fn profile(name: &str) -> Option<Profile> {
    let base = Profile {
        name: "",
        band_hz: (0.0, 0.0),
        cp: 0,
        backoff: 0,
        early_backoff: None,
        // 1 ms (DECISIONS B16): the clicks at the joints fall from ~-8 to ~-45 dB
        wola: 48,
        freq_smooth: 2,
        fft_size: 1920,
        pilot_spacing: 4,
        min_block_symbols: 0,
        default_depth: 4,
        time_smooth: 12,
        timing_per_symbol: true,
        long_time_smooth: None,
        notch_hz: Some(PILOT_NOTCH_HZ),
        words_by_hz: false,
    };
    Some(match name {
        "narrow" => Profile { name: "narrow", band_hz: (400.0, 2600.0), cp: 384, backoff: 192,
                              time_smooth: 4, timing_per_symbol: false, long_time_smooth: Some(16),
                              // 8: a ~1 s fade on HF / FM costs a block of 4 (DECISIONS D3, 2026-12-12)
                              default_depth: 8, ..base },
        // room / air: freq_smooth 2 is the upper limit, choose_freq_smooth picks 0..2 per
        // block (RX-35, DECISIONS B17, DESIGN E58): a fixed 0 cost 0.5-1.2 dB at threshold
        // EXPERIMENT (notes/format-v-next/room-shape, 2026-12-24; until then 800-6000 Hz, 80 ms + 45 ms): the symbol twice as
        // long at the same prefix, for a room's long echo; the band up to 8 kHz, above it a hand's Doppler costs QPSK
        // ~5 dB. The notch stays empty: the 7 kHz tone helped room in a hand at 2-3 m (QPSK 3 dB) and harmed it at 1 m
        // (BPSK 2 dB), so it is not sent (rx_status::has_pilot).
        "room" => Profile { name: "room", band_hz: (800.0, 8000.0), cp: 2160, backoff: 144,
                            fft_size: 7680, min_block_symbols: 8, ..base },
        // room's symbol in the whole band, for speed with the phone lying still (until 2026-12-27 "air"; it took air's
        // name and place, DECISIONS B41): the old shape's speed, and 1-5 dB better than it at 1-3 m; in a hand 1-9 dB worse
        "air" => Profile { name: "air", band_hz: (300.0, 20000.0), cp: 2160, backoff: 144,
                           fft_size: 7680, min_block_symbols: 8, early_backoff: Some(720), ..base },
        // for the phone's microphone at the speaker, or a cable (DECISIONS B45): hardly any echo there, so a prefix of 10 ms and
        // few pilots; the 7 kHz tone as air
        "extreme" => Profile { name: "extreme", band_hz: (300.0, 20000.0), cp: 480, backoff: 96, fft_size: 7680,
                               pilot_spacing: 16, min_block_symbols: 8, ..base },
        // air's old shape: the air header, the analog and neural pictures, which have no
        // measured twin of the new one
        "air80" => Profile { name: "air80", band_hz: (300.0, 20000.0), cp: 960, backoff: 96,
                           fft_size: 3840, min_block_symbols: 8, early_backoff: Some(480), ..base },
        "ultra" => Profile { name: "ultra", band_hz: (400.0, 3400.0), cp: 768, backoff: 192,
                             time_smooth: 4, timing_per_symbol: false, notch_hz: None, long_time_smooth: Some(16),
                             early_backoff: Some(384), ..base },
        // ultra for a room's long echo (DECISIONS B24, DESIGN E80): four times ultra's symbol, air's prefix; until
        // 2026-12-26 80 ms + 32 ms. EXPERIMENT (run 58; simulated): 16QAM in an echo of 0.4 s 1 % -> 97 % of the codewords,
        // 9 % faster, the same in a hand; QPSK in a hand and a strong echo together 94 -> 78 %
        "ultra-room" => Profile { name: "ultra-room", band_hz: (400.0, 3400.0), cp: 2160, backoff: 192,
                                  fft_size: 7680, time_smooth: 2, timing_per_symbol: false, notch_hz: None,
                                  long_time_smooth: Some(8), early_backoff: Some(1080), ..base },
        // EXPERIMENT (DECISIONS B38, DESIGN E89): settings for a phone that moves. The echoes of a room each move their own
        // way, so the channel changes and has to be learnt again and again: shorter symbols, more pilots. No Doppler tone in
        // any of them: among echoes, following it harms (B36).
        // "room-move": the whole band, each codeword in its part of it: movement takes the high ones, the low ones pass
        "room-move" => Profile { name: "room-move", band_hz: (800.0, 18000.0), cp: 1440, backoff: 144, fft_size: 3840,
                                 pilot_spacing: 2, min_block_symbols: 8, words_by_hz: true, ..base },
        // "room-firm": only the band that bears it
        "room-firm" => Profile { name: "room-firm", band_hz: (800.0, 7000.0), cp: 1440, backoff: 144, fft_size: 3840,
                                 pilot_spacing: 2, min_block_symbols: 8, ..base },
        "ultra-move" => Profile { name: "ultra-move", band_hz: (400.0, 3400.0), cp: 768, backoff: 192, pilot_spacing: 2,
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
        "16384qam" => qam(14, 10922.0, "16384qam"),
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

/// The modems for a channel without an echo (PROTOCOL 3.2, 5.1, DECISIONS B45): one segment, deeper blocks.
pub fn is_extreme(modem: &str) -> bool {
    modem.starts_with("extreme-")
}

/// "air-16qam" -> ("air", "16qam"); some profiles have a "-" in their own name:
/// "ultra-room-qpsk" -> ("ultra-room", "qpsk"). None: no "-" (fsk4).
pub fn split_name(modem: &str) -> Option<(&str, &str)> {
    for profile in ["ultra-room", "room-move", "room-firm", "ultra-move"] {
        if let Some(m) = modem.strip_prefix(profile).and_then(|m| m.strip_prefix('-')) {
            return Some((profile, m));
        }
    }
    let (p, m) = modem.split_once('-')?;
    Some((p, m.split('@').next().unwrap_or(m))) // (a width is no part of the modulation: split_width)
}

/// PAPR target by profile and modulation; None = not clipped (transmitter policy,
/// DECISIONS B7). Chosen in DESIGN E37 item 8 on a peak-limited channel (the noise fixed
/// against full scale), each the best within 0.2 dB of its measured optimum: BPSK / QPSK
/// 4 dB, 16QAM 7, 64QAM 8, 256QAM 9; ultra takes 10 for 256QAM; 1024 / 4096QAM stay unclipped (any target
/// costs them >= 1 dB); the extreme ones 13 dB, 3 dB more margin than unclipped (DESIGN E99). narrow 16QAM keeps 8: narrow is the radio profile, and through the
/// FM model 7 lost ~0.5 dB (DESIGN E18, E37 item 8: the louder mean drives the radio's
/// limiter harder); a live A/B through a radio decides (HARDWARE_TESTS 4).
pub fn default_papr_db(profile: &str, modulation: &str) -> Option<f64> {
    match (profile, modulation) {
        ("narrow", "16qam") => return Some(8.0),
        ("ultra", "256qam") => return Some(10.0),
        ("extreme", _) => return Some(13.0),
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

/// An OFDM modem: profile + modulation (or several, by frequency: [`uneven`]).
#[derive(Clone)]
pub struct OfdmModem {
    pub profile: Profile,
    pub carriers: Vec<usize>,
    /// the modulations its carriers have; the first is the one of its name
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
    /// Receiver: a block's channel estimated by crate::wiener (DECISIONS B29); false: the plain
    /// average over time_smooth symbols and up to freq_smooth carriers (see `plain`).
    pub wiener: bool,
    fft: Arc<dyn Fft<f64>>,
    ifft: Arc<dyn Fft<f64>>,
}

/// The modulation from each frequency on, ascending, the first from 0 Hz (PROTOCOL 6.3).
pub type Loading = &'static [(f64, &'static str)];

/// Uneven modems: name -> (profile, the main modulation, the loading). Fewer bits where a speaker and a microphone hear each
/// other worse, more where they do it well (DESIGN E23, E99).
pub fn uneven(name: &str) -> Option<(&'static str, &'static str, Loading)> {
    Some(match name {
        "air-1024qam-lo64" => ("air", "1024qam", &[(0.0, "64qam"), (2700.0, "1024qam")]),
        "extreme-4096qam" => ("extreme", "4096qam", &[(0.0, "256qam"), (600.0, "1024qam"), (1000.0, "4096qam"), (14000.0, "1024qam")]),
        "extreme-16384qam" => ("extreme", "16384qam", &[(0.0, "256qam"), (600.0, "1024qam"), (1000.0, "4096qam"), (4000.0, "16384qam"),
                                                         (12000.0, "4096qam"), (16000.0, "1024qam")]),
        _ => return None,
    })
}

impl OfdmModem {
    /// `loading`: which modulation from which frequency on; empty: `main` on every carrier.
    pub fn new(profile: Profile, main: Modulation, papr_db: Option<f64>, loading: Loading) -> OfdmModem {
        let carriers = profile.carriers();
        let sp = profile.spacing_hz();
        let mut classes = vec![main];
        let mut carrier_class = vec![0usize; carriers.len()];
        for &(from_hz, name) in loading {
            let class = classes.iter().position(|c| c.name == name).unwrap_or_else(|| {
                classes.push(modulation(name).expect("a modulation of the table"));
                classes.len() - 1
            });
            for (c, &k) in carrier_class.iter_mut().zip(&carriers) {
                if k as f64 * sp >= from_hz {
                    *c = class;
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
        OfdmModem { profile, carriers, classes, carrier_class, papr_db, row_bits, turn, wiener: true, fft, ifft }
    }

    /// The same modem with its two backoffs exchanged (applied twice: itself again); None
    /// when the profile has one.
    pub fn other_window(&self) -> Option<OfdmModem> {
        let early = self.profile.early_backoff?;
        let mut m = self.clone();
        m.profile.early_backoff = Some(m.profile.backoff);
        m.profile.backoff = early;
        Some(m)
    }

    /// The same modem with the plain average of the pilots for a channel estimate. `long`: over
    /// the profile's long_time_smooth where it has one.
    pub fn plain(&self, long: bool) -> OfdmModem {
        let mut m = self.clone();
        m.wiener = false;
        if let (true, Some(t)) = (long, m.profile.long_time_smooth) {
            m.profile.time_smooth = t;
        }
        m
    }

    /// The same modem without the carrier turn: the fast and air headers (and analog's
    /// meta frame) stay real BPSK (PROTOCOL 6.3), with the profile's own pilots.
    pub fn unturned(self) -> OfdmModem {
        let name = self.profile.name;
        let mut m = OfdmModem::new(profile(name).expect("a profile's name"), modulation("bpsk").expect("bpsk"), self.papr_db, &[]);
        m.turn = None;
        m
    }

    /// By name: "air-16qam", "air-1024qam-lo64".
    pub fn by_name(name: &str) -> Option<OfdmModem> {
        let base = name;
        if let Some((p, m, loading)) = uneven(base) {
            return Some(OfdmModem::new(data_profile(p, m)?, modulation(m)?, default_papr_db(p, m), loading));
        }
        let (_, width) = split_width(base)?;
        let (p, m) = split_name(base)?;
        let mut prof = data_profile(p, m)?;
        if width > 0 {
            let (_, first, n, depth) = WIDTHS[width];
            prof.band_hz = (first as f64 * prof.spacing_hz(), (first + n - 1) as f64 * prof.spacing_hz());
            prof.default_depth = depth;
        }
        Some(OfdmModem::new(prof, modulation(m)?, default_papr_db(p, m), &[]))
    }

    /// crate::interleave::places' `row`: the data bits of a symbol where the codewords go by frequency, else 0.
    pub fn words_row(&self) -> usize {
        if self.profile.words_by_hz { self.row_bits[0] } else { 0 }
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
        crate::signals::scrambler(n)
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
        let mut out = self.join_symbols(&body, n_sym);
        out.iter_mut().for_each(|v| *v = v.clamp(-CLIP, CLIP));
        out
    }

    /// Symbol bodies -> the block: cyclic prefix and WOLA edges (transmitter policy,
    /// PROTOCOL 6.3, DECISIONS B16). Joined edge to edge, every joint is a step that
    /// splatters a click over the whole audio band (measured -8 dB re the in-band power
    /// above 4 kHz on narrow). Instead each symbol is extended cyclically by h = wola / 2
    /// samples on both sides and the two neighbours cross-fade over those wola samples
    /// with raised-cosine weights that sum to 1. The cross-fade sits in the last h samples
    /// of a symbol and the first h of the next one's prefix: outside the receiver's FFT
    /// window, which starts cp - backoff into the symbol and ends backoff before its end,
    /// so the receiver is unchanged (it loses h samples of echo margin at each side).
    /// The block keeps its length: its first symbol fades in over its first wola samples,
    /// its last fades out over its last wola (again outside the FFT window), so a block
    /// meets the next block or a header without a step.
    fn join_symbols(&self, body: &[f64], n_sym: usize) -> Vec<f64> {
        let p = &self.profile;
        let (n, cp, sym, w) = (p.fft_size, p.cp, p.symbol(), p.wola);
        let h = w / 2;
        // rise[k], k = 0..w: the raised-cosine weight, 0 -> 1; the falling edge is 1 - rise,
        // so where one symbol rises and its neighbour falls the weights sum to exactly 1.
        let rise: Vec<f64> = (0..w)
            .map(|k| 0.5 - 0.5 * (std::f64::consts::PI * (k as f64 + 0.5) / w as f64).cos())
            .collect();
        let mut out = vec![0.0f64; n_sym * sym];
        let len = out.len() as i64;
        for s in 0..n_sym {
            let b = &body[s * n..(s + 1) * n];
            let t0 = (s * sym) as i64;
            // This symbol's span on the block's time axis, u relative to its start. Inside
            // the block, edges are centred on the joints; at the block's two ends they lie
            // inside the block.
            let first = s == 0;
            let last = s + 1 == n_sym;
            let (u_lo, rise_at) = if first { (0i64, 0i64) } else { (-(h as i64), -(h as i64)) };
            let (u_hi, fall_at) = if last {
                (sym as i64, sym as i64 - w as i64)
            } else {
                (sym as i64 + h as i64, sym as i64 - h as i64)
            };
            for u in u_lo..u_hi {
                let t = t0 + u;
                if t < 0 || t >= len {
                    continue;
                }
                // The periodic signal: the prefix is the body's tail, so sample u of the
                // symbol is body[(u - cp) mod n] (also for the extensions beyond both ends).
                let v = b[(u - cp as i64).rem_euclid(n as i64) as usize];
                let g = if u < rise_at + w as i64 {
                    rise[(u - rise_at) as usize]
                } else if u >= fall_at {
                    1.0 - rise[(u - fall_at) as usize]
                } else {
                    1.0
                };
                out[t as usize] += g * v;
            }
        }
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

    /// The widths of narrow: whole rows of pilots at both spacings, the preamble and the robust header (1000-1937.5 Hz) on
    /// top of the carriers, and as long a block as narrow's within 20 %.
    #[test]
    fn widths_of_narrow() {
        let block = |m: &OfdmModem| m.samples_for_bytes(m.profile.default_depth * 255) as f64;
        for (w, first, n, _) in WIDTHS.iter().skip(1) {
            for m in ["bpsk", "16qam", "64qam"] {
                let (o, base) = (OfdmModem::by_name(&format!("narrow-{m}{w}")).unwrap(), OfdmModem::by_name(&format!("narrow-{m}")).unwrap());
                assert_eq!((o.carriers[0], o.carriers.len(), n % 12), (*first, *n, 0), "{w}");
                assert!(o.carriers[0] <= 41 && *o.carriers.last().unwrap() >= 76, "{w}");
                assert!((block(&o) / block(&base) - 1.0).abs() < 0.2, "{m}{w}: {} / {}", block(&o), block(&base));
            }
        }
    }

    #[test]
    fn carrier_counts() {
        // PROTOCOL 6.3: narrow 88, air 1564, ultra 120. EXPERIMENT: ultra-room 480, room 1128 (800 .. 8000 Hz every 6.25 = 1153, less the
        // 25 of the notch), air 3128 (300 .. 20000 = 3153, less 25)
        for (name, n) in [("narrow", 88), ("room", 1128), ("air", 3128), ("air80", 1564), ("ultra", 120), ("ultra-room", 480),
                          ("room-move", 1364), ("room-firm", 490), ("ultra-move", 120)] {
            assert_eq!(profile(name).unwrap().carriers().len(), n, "{name}");
        }
    }

    /// The extreme modems (PROTOCOL 6.3, 6.5): the loading by frequency, and default blocks that fill their symbols.
    #[test]
    fn extreme_loading() {
        for (name, ps, symbols, depth) in [("extreme-4096qam", 16, 8, 129), ("extreme-16384qam", 12, 9, 155)] {
            let m = OfdmModem::by_name(name).unwrap();
            assert_eq!((m.profile.pilot_spacing, m.carriers.len()), (ps, 3120), "{name}");
            assert_eq!(m.classes[0].name, name.split_once('-').unwrap().1, "the first class is the name's");
            let loading = uneven(name).unwrap().2;
            for (j, &k) in m.carriers.iter().enumerate() {
                let hz = k as f64 * 6.25;
                let want = loading.iter().rev().find(|l| l.0 <= hz).unwrap().1;
                assert_eq!(m.classes[m.carrier_class[j]].name, want, "{name} at {hz} Hz");
            }
            assert_eq!(m.samples_for_bytes(depth * 255), symbols * m.profile.symbol(), "{name}");
            let room: usize = (0..symbols).map(|s| m.row_bits[s % ps]).sum();
            assert!(room - depth * 2040 < 2040, "{name}: {} bits of {room} unused", room - depth * 2040);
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
            // The receiver's FFT window: backoff samples before the end of the prefix (the
            // last samples of a symbol hold the WOLA cross-fade); the shift of the window by
            // backoff turns carrier k by -2 pi k backoff / n, undone below.
            let b = p.backoff;
            for s in 0..x.len() / sym {
                let at = s * sym + p.cp - b;
                for (c, &v) in spec.iter_mut().zip(&x[at..at + n]) {
                    *c = Complex64::new(v, 0.0);
                }
                m.fft.process(&mut spec);
                for (j, &k) in m.carriers.iter().enumerate() {
                    let shift = Complex64::from_polar(1.0, 2.0 * std::f64::consts::PI * (k * b) as f64 / n as f64);
                    spec[k] *= shift;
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
