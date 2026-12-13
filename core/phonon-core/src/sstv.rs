//! Classic SSTV (DESIGN E30, roadmap snapshot 25), first ported from a Python module.
//!
//! Not the Phonon protocol: a picture is one FM tone (1500 Hz black ... 2300 Hz white,
//! 1200 Hz sync pulses) with a VIS code in front that names the mode. The modes and the
//! receiver's reasons: DESIGN E30 (and the first Python module's docstring, tag
//! python-reference-last, python/phonon/sstv.py, which this file followed function by
//! function, so the two were compared on the same audio until 2026-12-04).
//!
//! The picture comes in and goes out as RGB bytes at the mode's size (rows x width x 3):
//! scaling and cropping a photo is the app's job (Pictures.kt / PIL), as for our modems.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64 as C;

use crate::ofdm_rx::median;

pub const SR: u32 = 48000;
pub const AMPLITUDE: f64 = 0.5;
pub const F_SYNC: f64 = 1200.0;
pub const F_BLACK: f64 = 1500.0;
pub const F_WHITE: f64 = 2300.0;
pub const F_LEADER: f64 = 1900.0;
pub const F_BIT1: f64 = 1100.0;
pub const F_BIT0: f64 = 1300.0;
const VIS_LEADER_MS: f64 = 300.0;
const VIS_BREAK_MS: f64 = 10.0;
const VIS_BIT_MS: f64 = 30.0;
/// The least share of a leader half's energy in the leader tone (find_vis).
const LEADER_MIN_TONE: f64 = 0.10;
pub const EXT_VIS: u32 = 0x23;

pub const RX_SR: f64 = 12000.0;
const DECIM: usize = 4;
const HALF_BAND: f64 = 1700.0;

// --- modes --------------------------------------------------------------------------

/// What a scan segment carries (the channel letters of the mode tables).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ch { R, G, B, Y, Y0, Y1, RY, BY, C, K }

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    /// a fixed tone (hz on even lines, hz on odd lines), ms
    Tone(f64, f64, f64),
    /// `width` pixels of a channel over ms
    Scan(Ch, f64),
}

impl Seg {
    pub fn ms(&self) -> f64 {
        match self {
            Seg::Tone(_, _, ms) => *ms,
            Seg::Scan(_, ms) => *ms,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour { Rgb, Ycc, Grey }

#[derive(Clone, Debug)]
pub struct Mode {
    pub key: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub vis: u32,
    pub width: usize,
    pub height: usize,
    pub line: Vec<Seg>,
    pub sync_ms: f64,
    pub rows_per_line: usize,
    pub doubled: bool,
    pub header: Vec<Seg>,
    pub colour: Colour,
}

impl Mode {
    pub fn lines(&self) -> usize {
        self.height / self.rows_per_line
    }

    pub fn line_ms(&self) -> f64 {
        self.line.iter().map(|s| s.ms()).sum()
    }

    /// The shortest pixel of the line's scans, in seconds (as mode_products).
    fn pixel_s(&self) -> f64 {
        self.line.iter().filter_map(|s| if let Seg::Scan(_, ms) = s { Some(*ms) } else { None })
            .fold(f64::INFINITY, f64::min) / self.width as f64 / 1000.0
    }

    fn header_ms(&self) -> f64 {
        self.header.iter().map(|s| s.ms()).sum()
    }

    /// Where the line's sync pulse starts, from the start of the line.
    pub fn sync_offset_ms(&self) -> f64 {
        let mut t = 0.0;
        for s in &self.line {
            if let Seg::Tone(hz, _, _) = s {
                if *hz == F_SYNC {
                    return t;
                }
            }
            t += s.ms();
        }
        0.0
    }

    /// Picture time without the VIS.
    pub fn seconds(&self) -> f64 {
        (self.header_ms() + self.lines() as f64 * self.line_ms()) / 1000.0
    }
}

fn sync(ms: f64) -> Seg {
    Seg::Tone(F_SYNC, F_SYNC, ms)
}

fn black(ms: f64) -> Seg {
    Seg::Tone(F_BLACK, F_BLACK, ms)
}

fn tone(hz: f64, ms: f64) -> Seg {
    Seg::Tone(hz, hz, ms)
}

#[allow(clippy::too_many_arguments)]
fn mode(key: &'static str, name: &'static str, family: &'static str, vis: u32, width: usize,
        height: usize, line: Vec<Seg>, sync_ms: f64) -> Mode {
    Mode { key, name, family, vis, width, height, line, sync_ms, rows_per_line: 1,
           doubled: false, header: vec![], colour: Colour::Rgb }
}

fn martin(key: &'static str, name: &'static str, vis: u32, scan: f64, doubled: bool) -> Mode {
    let line = vec![sync(4.862), black(0.572), Seg::Scan(Ch::G, scan), black(0.572),
                    Seg::Scan(Ch::B, scan), black(0.572), Seg::Scan(Ch::R, scan), black(0.572)];
    Mode { rows_per_line: if doubled { 2 } else { 1 }, doubled,
           ..mode(key, name, "Martin", vis, 320, 256, line, 4.862) }
}

fn scottie(key: &'static str, name: &'static str, vis: u32, scan: f64, doubled: bool) -> Mode {
    let line = vec![black(1.5), Seg::Scan(Ch::G, scan), black(1.5), Seg::Scan(Ch::B, scan),
                    sync(9.0), black(1.5), Seg::Scan(Ch::R, scan)];
    Mode { rows_per_line: if doubled { 2 } else { 1 }, doubled, header: vec![sync(9.0)],
           ..mode(key, name, "Scottie", vis, 320, 256, line, 9.0) }
}

fn sc2(key: &'static str, name: &'static str, vis: u32, scan: f64) -> Mode {
    let line = vec![sync(5.5225), black(0.5), Seg::Scan(Ch::R, scan), Seg::Scan(Ch::G, scan),
                    Seg::Scan(Ch::B, scan)];
    mode(key, name, "Wraase SC2", vis, 320, 256, line, 5.5225)
}

fn pasokon(key: &'static str, name: &'static str, vis: u32, unit_hz: f64) -> Mode {
    let u = 1000.0 / unit_hz;
    let line = vec![sync(25.0 * u), black(5.0 * u), Seg::Scan(Ch::R, 640.0 * u), black(5.0 * u),
                    Seg::Scan(Ch::G, 640.0 * u), black(5.0 * u), Seg::Scan(Ch::B, 640.0 * u),
                    black(5.0 * u)];
    mode(key, name, "Pasokon", vis, 640, 496, line, 25.0 * u)
}

fn pd(key: &'static str, name: &'static str, vis: u32, width: usize, height: usize,
      pixel_ms: f64) -> Mode {
    let s = width as f64 * pixel_ms;
    let line = vec![sync(20.0), black(2.08), Seg::Scan(Ch::Y0, s), Seg::Scan(Ch::RY, s),
                    Seg::Scan(Ch::BY, s), Seg::Scan(Ch::Y1, s)];
    Mode { rows_per_line: 2, colour: Colour::Ycc,
           ..mode(key, name, "PD", vis, width, height, line, 20.0) }
}

fn mp(key: &'static str, name: &'static str, vis: u32, scan: f64) -> Mode {
    let line = vec![sync(9.0), black(1.0), Seg::Scan(Ch::Y0, scan), Seg::Scan(Ch::RY, scan),
                    Seg::Scan(Ch::BY, scan), Seg::Scan(Ch::Y1, scan)];
    Mode { rows_per_line: 2, colour: Colour::Ycc,
           ..mode(key, name, "MMSSTV MP", vis, 320, 256, line, 9.0) }
}

fn mr(key: &'static str, name: &'static str, family: &'static str, vis: u32, width: usize,
      height: usize, y_scan: f64) -> Mode {
    let line = vec![sync(9.0), black(1.0), Seg::Scan(Ch::Y, y_scan), black(0.1),
                    Seg::Scan(Ch::RY, y_scan / 2.0), black(0.1), Seg::Scan(Ch::BY, y_scan / 2.0),
                    black(0.1)];
    Mode { colour: Colour::Ycc, ..mode(key, name, family, vis, width, height, line, 9.0) }
}

fn bw(key: &'static str, name: &'static str, vis: u32, width: usize, height: usize,
      scan: f64) -> Mode {
    Mode { colour: Colour::Grey,
           ..mode(key, name, "Robot B/W", vis, width, height,
                  vec![sync(7.0), Seg::Scan(Ch::K, scan)], 7.0) }
}

/// Every mode, in a fixed order (the order matters: the mode search without a
/// VIS keeps the first of two modes with the same line).
pub fn modes() -> &'static [Mode] {
    use std::sync::OnceLock;
    static MODES: OnceLock<Vec<Mode>> = OnceLock::new();
    MODES.get_or_init(|| {
        vec![
            martin("martin-m1", "Martin M1", 0x2C, 146.432, false),
            martin("martin-m2", "Martin M2", 0x28, 73.216, false),
            martin("martin-m3", "Martin M3", 0x24, 146.432, true),
            martin("martin-m4", "Martin M4", 0x20, 73.216, true),
            scottie("scottie-s1", "Scottie S1", 0x3C, 138.24, false),
            scottie("scottie-s2", "Scottie S2", 0x38, 88.064, false),
            scottie("scottie-s3", "Scottie S3", 0x34, 138.24, true),
            scottie("scottie-s4", "Scottie S4", 0x30, 88.064, true),
            scottie("scottie-dx", "Scottie DX", 0x4C, 345.6, false),
            sc2("sc2-60", "Wraase SC2-60", 0x3B, 78.128),
            sc2("sc2-120", "Wraase SC2-120", 0x3F, 156.512),
            sc2("sc2-180", "Wraase SC2-180", 0x37, 235.0),
            pasokon("pasokon-p3", "Pasokon P3", 0x71, 4800.0),
            pasokon("pasokon-p5", "Pasokon P5", 0x72, 3200.0),
            pasokon("pasokon-p7", "Pasokon P7", 0x73, 2400.0),
            Mode { colour: Colour::Ycc,
                   ..mode("robot-36", "Robot 36", "Robot", 0x08, 320, 240,
                          vec![sync(9.0), black(3.0), Seg::Scan(Ch::Y, 88.0),
                               Seg::Tone(F_BLACK, F_WHITE, 4.5), tone(F_LEADER, 1.5),
                               Seg::Scan(Ch::C, 44.0)], 9.0) },
            Mode { colour: Colour::Ycc,
                   ..mode("robot-72", "Robot 72", "Robot", 0x0C, 320, 240,
                          vec![sync(9.0), black(3.0), Seg::Scan(Ch::Y, 138.0), black(4.5),
                               tone(F_LEADER, 1.5), Seg::Scan(Ch::RY, 69.0), tone(F_WHITE, 4.5),
                               tone(F_LEADER, 1.5), Seg::Scan(Ch::BY, 69.0)], 9.0) },
            bw("bw-8", "Robot B/W 8", 0x02, 160, 120, 59.9),
            bw("bw-12", "Robot B/W 12", 0x06, 160, 120, 93.0),
            bw("bw-24", "Robot B/W 24", 0x0A, 320, 240, 93.0),
            pd("pd-50", "PD 50", 0x5D, 320, 256, 0.286),
            pd("pd-90", "PD 90", 0x63, 320, 256, 0.532),
            pd("pd-120", "PD 120", 0x5F, 640, 496, 0.19),
            pd("pd-160", "PD 160", 0x62, 512, 400, 0.382),
            pd("pd-180", "PD 180", 0x60, 640, 496, 0.286),
            pd("pd-240", "PD 240", 0x61, 640, 496, 0.382),
            pd("pd-290", "PD 290", 0x5E, 800, 616, 0.286),
            mp("mp-73", "MMSSTV MP73", 0x2523, 140.0),
            mp("mp-115", "MMSSTV MP115", 0x2923, 223.0),
            mp("mp-140", "MMSSTV MP140", 0x2A23, 270.0),
            mp("mp-175", "MMSSTV MP175", 0x2C23, 340.0),
            mr("mr-73", "MMSSTV MR73", "MMSSTV MR", 0x4523, 320, 256, 138.0),
            mr("mr-90", "MMSSTV MR90", "MMSSTV MR", 0x4623, 320, 256, 171.0),
            mr("mr-115", "MMSSTV MR115", "MMSSTV MR", 0x4923, 320, 256, 220.0),
            mr("mr-140", "MMSSTV MR140", "MMSSTV MR", 0x4A23, 320, 256, 269.0),
            mr("mr-175", "MMSSTV MR175", "MMSSTV MR", 0x4C23, 320, 256, 337.0),
            mr("ml-180", "MMSSTV ML180", "MMSSTV ML", 0x8523, 640, 496, 176.5),
            mr("ml-240", "MMSSTV ML240", "MMSSTV ML", 0x8623, 640, 496, 236.5),
            mr("ml-280", "MMSSTV ML280", "MMSSTV ML", 0x8923, 640, 496, 277.5),
            mr("ml-320", "MMSSTV ML320", "MMSSTV ML", 0x8A23, 640, 496, 317.5),
        ]
    })
}

pub fn get_mode(key: &str) -> Option<&'static Mode> {
    let k = key.to_lowercase().replace(['_', ' '], "-");
    modes().iter().find(|m| m.key == k)
}

pub fn by_vis(code: u32) -> Option<&'static Mode> {
    modes().iter().find(|m| m.vis == code)
}

// --- picture <-> channels -----------------------------------------------------------

/// numpy's rint: round half to even.
fn rint(x: f64) -> f64 {
    x.round_ties_even()
}

/// RGB -> YCbCr, full range (JPEG), rounded to 8 bits (sstv._ycc).
pub fn ycc(rgb: &[u8]) -> Vec<f64> {
    let mut out = Vec::with_capacity(rgb.len());
    for px in rgb.chunks_exact(3) {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let cb = 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b;
        let cr = 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b;
        for v in [y, cb, cr] {
            out.push(rint(v).clamp(0.0, 255.0));
        }
    }
    out
}

/// The YCbCr modes (PD, Robot) are sent in BT.601's studio range: Y 16-235, Cb / Cr 16-240.
/// MMSSTV sends so (DESIGN E43: our full-range reading of its PD 120 gave Y = 0.853 x +
/// 15.7, Cb / Cr = 0.871 x + 15.5 on the colour bars, i.e. 219/255 and 224/255) and reads
/// so; we sent and read full range (JPEG), so its pictures came out 12 % pale here and ours
/// over-saturated there. The grey modes stay full range (not measured).
const STUDIO_Y: (f64, f64) = (16.0, 219.0);
const STUDIO_C: f64 = 224.0;

/// Full-range YCbCr triples (ycc()) -> studio range, rounded to 8 bits as ycc() is.
fn studio(full: Vec<f64>) -> Vec<f64> {
    full.chunks_exact(3)
        .flat_map(|p| [STUDIO_Y.0 + p[0] * STUDIO_Y.1 / 255.0,
                       128.0 + (p[1] - 128.0) * STUDIO_C / 255.0,
                       128.0 + (p[2] - 128.0) * STUDIO_C / 255.0])
        .map(rint)
        .collect()
}

/// Studio-range YCbCr (any float, as received) -> RGB bytes, rounded to 8 bits first
/// (sstv._rgb_from_ycc), then stretched to full range.
fn rgb_from_ycc(y: f64, cb: f64, cr: f64) -> [u8; 3] {
    let q = |v: f64| rint(v).clamp(0.0, 255.0);
    let (y, cb, cr) = ((q(y) - STUDIO_Y.0) * 255.0 / STUDIO_Y.1,
                       (q(cb) - 128.0) * 255.0 / STUDIO_C, (q(cr) - 128.0) * 255.0 / STUDIO_C);
    let px = [y + 1.402 * cr, y - 0.344136 * cb - 0.714136 * cr, y + 1.772 * cb];
    px.map(|v| rint(v).clamp(0.0, 255.0) as u8)
}

/// Pixel values 0..255 of channel ch on line k (sstv._line_values).
fn line_values(m: &Mode, rgb: &[u8], ycc: &[f64], k: usize, ch: Ch) -> Vec<f64> {
    let w = m.width;
    let r = k * m.rows_per_line;
    let rgb_at = |row: usize, x: usize, c: usize| rgb[(row * w + x) * 3 + c] as f64;
    let ycc_at = |row: usize, x: usize, c: usize| ycc[(row * w + x) * 3 + c];
    let rgb_idx = |ch: Ch| match ch { Ch::R => 0, Ch::G => 1, _ => 2 };
    if m.doubled {
        let c = rgb_idx(ch);
        return (0..w).map(|x| (rgb_at(r, x, c) + rgb_at(r + 1, x, c)) / 2.0).collect();
    }
    match ch {
        Ch::R | Ch::G | Ch::B => (0..w).map(|x| rgb_at(r, x, rgb_idx(ch))).collect(),
        Ch::K | Ch::Y | Ch::Y0 => (0..w).map(|x| ycc_at(r, x, 0)).collect(),
        Ch::Y1 => (0..w).map(|x| ycc_at(r + 1, x, 0)).collect(),
        Ch::C | Ch::RY | Ch::BY => {
            let ch = if ch == Ch::C { if k % 2 == 0 { Ch::RY } else { Ch::BY } } else { ch };
            let idx = if ch == Ch::RY { 2 } else { 1 };
            if m.rows_per_line == 2 {
                (0..w).map(|x| (ycc_at(r, x, idx) + ycc_at(r + 1, x, idx)) / 2.0).collect()
            } else {
                (0..w).map(|x| ycc_at(r, x, idx)).collect()
            }
        }
    }
}

// --- transmitter --------------------------------------------------------------------

/// (hz, ms) of the VIS: leader, break, leader, start bit, bits, stop bit.
pub fn vis_segments(code: u32) -> Vec<(f64, f64)> {
    let mut seg = vec![(F_LEADER, VIS_LEADER_MS), (F_SYNC, VIS_BREAK_MS),
                       (F_LEADER, VIS_LEADER_MS), (F_SYNC, VIS_BIT_MS)];
    let bits: Vec<u32> = if code > 0x7F {
        (0..16).map(|i| (code >> i) & 1).collect()
    } else {
        let mut b: Vec<u32> = (0..7).map(|i| (code >> i) & 1).collect();
        let parity = b.iter().sum::<u32>() % 2;
        b.push(parity);
        b
    };
    seg.extend(bits.iter().map(|&b| (if b == 1 { F_BIT1 } else { F_BIT0 }, VIS_BIT_MS)));
    seg.push((F_SYNC, VIS_BIT_MS));
    seg
}

/// RGB bytes at the mode's size (height x width x 3) -> SSTV audio at sr.
/// Phase-continuous; every edge at its exact time, rounded per edge (sstv.transmit).
/// The whole signal: [`SstvStream`] read to the end.
pub fn transmit(rgb: &[u8], m: &Mode, sr: u32, vis: bool) -> Vec<f32> {
    let mut st = SstvStream::new(rgb.to_vec(), m, sr, vis);
    let mut out = Vec::with_capacity(st.total_samples());
    loop {
        let c = st.read(1 << 16);
        if c.is_empty() {
            break;
        }
        out.extend(c);
    }
    out
}

/// The SSTV signal made while it is read (stability plan E6): a slow mode is minutes of
/// audio (Pasokon P7: 407 s, 78 MB as f32, and the app kept an f64 copy too: +234 MB);
/// this keeps the picture and one line's tones. The same samples as the whole signal
/// was: the same times summed in the same order, each edge rounded alike, the phase
/// accumulated per sample.
pub struct SstvStream {
    rgb: Vec<u8>,
    ycc: Vec<f64>,
    mode: &'static Mode,
    sr: f64,
    /// (hz, ms) of the tones being sent (first the VIS and the mode's header, then one line
    /// at a time); `seg` = the next one; `line` = the next line to make
    tones: Vec<(f64, f64)>,
    seg: usize,
    line: usize,
    /// time (ms) and sample of the current tone's start and end; its frequency
    t_ms: f64,
    from: i64,
    to: i64,
    hz: f64,
    at: i64,
    cum: f64,
    total: usize,
}

impl SstvStream {
    pub fn new(rgb: Vec<u8>, m: &Mode, sr: u32, vis: bool) -> SstvStream {
        assert_eq!(rgb.len(), m.width * m.height * 3, "picture size != mode size");
        // (a Mode is one of modes(): 'static)
        let mode = get_mode(m.key).expect("a known mode");
        let ycc = match m.colour {
            Colour::Ycc => studio(ycc(&rgb)),
            Colour::Grey => ycc(&rgb),
            Colour::Rgb => vec![],
        };
        let mut prefix = vec![];
        if vis {
            prefix.extend(vis_segments(m.vis));
        }
        for s in &m.header {
            if let Seg::Tone(hz, _, ms) = s {
                prefix.push((*hz, *ms));
            }
        }
        // the length: the same sum of times, without the pixels' values
        let mut t = 0.0f64;
        for &(_, ms) in &prefix {
            t += ms;
        }
        for _ in 0..m.lines() {
            for s in &m.line {
                match s {
                    Seg::Tone(_, _, ms) => t += ms,
                    Seg::Scan(_, ms) => {
                        let px = ms / m.width as f64;
                        for _ in 0..m.width {
                            t += px;
                        }
                    }
                }
            }
        }
        let total = (rint(t * sr as f64 / 1000.0) as i64).max(0) as usize;
        SstvStream { rgb, ycc, mode, sr: sr as f64, tones: prefix, seg: 0, line: 0,
                     t_ms: 0.0, from: 0, to: 0, hz: 0.0, at: 0, cum: 0.0, total }
    }

    pub fn total_samples(&self) -> usize {
        self.total
    }

    /// The next tone, making the next line's when the current list ends. false: the end.
    fn next_tone(&mut self) -> bool {
        while self.seg >= self.tones.len() {
            let m = self.mode;
            if self.line >= m.lines() {
                return false;
            }
            let k = self.line;
            self.line += 1;
            self.tones.clear();
            self.seg = 0;
            for s in &m.line {
                match s {
                    Seg::Tone(even, odd, ms) => self.tones.push((if k % 2 == 0 { *even } else { *odd }, *ms)),
                    Seg::Scan(ch, ms) => {
                        let px = ms / m.width as f64;
                        for v in line_values(m, &self.rgb, &self.ycc, k, *ch) {
                            self.tones.push((F_BLACK + (F_WHITE - F_BLACK) * v / 255.0, px));
                        }
                    }
                }
            }
        }
        let (hz, ms) = self.tones[self.seg];
        self.seg += 1;
        self.from = rint(self.t_ms * self.sr / 1000.0) as i64;
        self.t_ms += ms;
        self.to = rint(self.t_ms * self.sr / 1000.0) as i64;
        self.hz = hz;
        self.at = self.from;
        true
    }

    /// Up to `max` samples; empty at the end.
    pub fn read(&mut self, max: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(max.min(self.total));
        let two_pi = 2.0 * PI;
        while out.len() < max {
            if self.at >= self.to && !self.next_tone() {
                break;
            }
            while self.at < self.to && out.len() < max {
                self.cum += self.hz;
                out.push((AMPLITUDE * (two_pi * self.cum / self.sr).sin()) as f32);
                self.at += 1;
            }
        }
        out
    }
}

// --- receiver -----------------------------------------------------------------------

/// scipy.signal.firwin(numtaps, cutoff, fs) with its default Hamming window.
fn firwin(numtaps: usize, cutoff: f64, fs: f64) -> Vec<f64> {
    let c = cutoff / (fs / 2.0);
    let alpha = 0.5 * (numtaps - 1) as f64;
    let sinc = |x: f64| if x == 0.0 { 1.0 } else { (PI * x).sin() / (PI * x) };
    let mut h: Vec<f64> = (0..numtaps)
        .map(|i| {
            let m = i as f64 - alpha;
            let win = 0.54 - 0.46 * (2.0 * PI * i as f64 / (numtaps - 1) as f64).cos();
            c * sinc(c * m) * win
        })
        .collect();
    let s: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= s);
    h
}

/// One SSTV picture found in a recording.
#[derive(Clone, Debug)]
pub struct Picture {
    pub mode: &'static Mode,
    /// RGB bytes, height x width x 3 (rows not received: grey 128)
    pub image: Vec<u8>,
    pub start_s: f64,
    pub vis: bool,
    pub offset_hz: f64,
    pub clock_ppm: f64,
    pub syncs: usize,
    pub rows: usize,
    pub snr_db: f64,
    pub notes: Vec<String>,
}

/// The recording as a complex baseband around 1900 Hz at RX_SR plus running sums
/// (sstv._Baseband).
pub struct Baseband {
    z: Vec<C>,
    s: Vec<C>,
    a: Vec<f64>,
    p: Vec<f64>,
    n: usize,
    pub seconds: f64,
}

impl Baseband {
    pub fn new(x: &[f64], sr: u32) -> Self {
        let resampled;
        let x = if sr != SR {
            resampled = crate::wav::resample(x, sr, SR);
            &resampled[..]
        } else {
            x
        };
        let lp = firwin(255, HALF_BAND, SR as f64);
        let h: Vec<C> = lp.iter().enumerate()
            .map(|(k, v)| C::from_polar(*v, 2.0 * PI * F_LEADER * (k as f64 - 127.0) / SR as f64))
            .collect();
        let len = x.len();
        let n_out = len.div_ceil(DECIM);
        let mut z = Vec::with_capacity(n_out);
        for m in 0..n_out {
            // oaconvolve(x, h, "same")[m * DECIM]: y[i] = sum h[k] x[i + 127 - k]
            let i = (m * DECIM) as i64;
            let mut acc = C::new(0.0, 0.0);
            let k_lo = (i + 127 - len as i64 + 1).max(0) as usize;
            let k_hi = ((i + 127) as usize).min(254);
            for k in k_lo..=k_hi {
                acc += h[k] * x[(i + 127 - k as i64) as usize];
            }
            let ph = C::from_polar(1.0, -2.0 * PI * F_LEADER * m as f64 / RX_SR);
            z.push(acc * ph);
        }
        let n = z.len();
        let mut s = vec![C::new(0.0, 0.0); n + 1];
        let mut a = vec![0.0; n + 1];
        let mut p = vec![0.0; n + 1];
        for i in 0..n {
            let d = if i == 0 { C::new(0.0, 0.0) } else { z[i] * z[i - 1].conj() };
            s[i + 1] = s[i] + d;
            a[i + 1] = a[i] + d.norm();
            p[i + 1] = p[i] + z[i].norm_sqr();
        }
        Baseband { z, s, a, p, n, seconds: n as f64 / RX_SR }
    }

    fn idx(&self, t: f64) -> usize {
        rint(t * RX_SR).clamp(0.0, self.n as f64) as usize
    }

    /// tone() for one window: the exact frequency.
    fn tone_exact(&self, hz: f64, a: f64, b: f64) -> f64 {
        let (ia, ib) = (self.idx(a), self.idx(b));
        if ib <= ia {
            return 0.0;
        }
        let mut s = C::new(0.0, 0.0);
        for n in ia..ib {
            s += self.z[n] * C::from_polar(1.0, -2.0 * PI * (hz - F_LEADER) * n as f64 / RX_SR);
        }
        s.norm_sqr() / ((ib - ia) as f64 * (self.p[ib] - self.p[ia]).max(1e-30))
    }

    /// tone() for a set of windows: the tone rounded to 5 Hz (one table per tone).
    fn tone_key(hz: f64) -> f64 {
        rint(hz / 5.0) * 5.0
    }

    fn tone_win(&self, key: f64, ia: usize, ib: usize) -> f64 {
        let mut s = C::new(0.0, 0.0);
        for n in ia..ib {
            s += self.z[n] * C::from_polar(1.0, -2.0 * PI * (key - F_LEADER) * n as f64 / RX_SR);
        }
        let n = (ib.saturating_sub(ia)).max(1) as f64;
        let pw = if ib > ia { self.p[ib] - self.p[ia] } else { 0.0 };
        s.norm_sqr() / (n * pw.max(1e-30))
    }

    fn tone_many(&self, hz: f64, a: &[f64], b: &[f64]) -> Vec<f64> {
        let key = Self::tone_key(hz);
        a.iter().zip(b).map(|(&a, &b)| self.tone_win(key, self.idx(a), self.idx(b))).collect()
    }

    fn at(c: &[C], n: usize, t: f64) -> C {
        let p = (t * RX_SR).clamp(0.0, n as f64);
        let i = (p as usize).min(n - 1);
        let frac = p - i as f64;
        c[i] + (c[i + 1] - c[i]) * frac
    }

    fn at_r(c: &[f64], n: usize, t: f64) -> f64 {
        let p = (t * RX_SR).clamp(0.0, n as f64);
        let i = (p as usize).min(n - 1);
        let frac = p - i as f64;
        c[i] + (c[i + 1] - c[i]) * frac
    }

    /// The tuning offset (Hz, within +-`span`) at which a tone near `centre` is strongest,
    /// its energy summed over the windows [a, b) s (each window coherent, the windows not:
    /// a sync pulse's phase depends on the picture before it). Bug 4: the power-weighted
    /// frequency (freq()) is pulled toward the middle of whatever noise the receiver's filter
    /// lets through (a WebSDR's SSB filter ends at ~2300 Hz, so the leader read ~1850 for
    /// 1919 Hz and the VIS was dropped); a peak is not. A 5 Hz grid, then a parabola
    /// through the best point and its neighbours.
    fn tone_peak(&self, centre: f64, wins: &[(f64, f64)], span: f64) -> f64 {
        let energy = |off: f64| -> f64 {
            let w = -2.0 * PI * (centre + off - F_LEADER) / RX_SR;
            let step = C::from_polar(1.0, w);
            let mut total = 0.0;
            for &(a, b) in wins {
                let (ia, ib) = (self.idx(a), self.idx(b));
                if ib <= ia {
                    continue;
                }
                // the rotation advanced by multiplication (one complex product a sample)
                let mut rot = C::from_polar(1.0, w * ia as f64);
                let mut s = C::new(0.0, 0.0);
                for n in ia..ib {
                    s += self.z[n] * rot;
                    rot *= step;
                }
                total += s.norm_sqr() / (ib - ia) as f64;
            }
            total
        };
        const STEP: f64 = 5.0;
        let n = (span / STEP).round() as i64;
        let e: Vec<f64> = (-n..=n).map(|k| energy(k as f64 * STEP)).collect();
        let i = argmax(&e);
        let best = (i as i64 - n) as f64 * STEP;
        if i == 0 || i == e.len() - 1 {
            return best;
        }
        let (l, c, r) = (e[i - 1], e[i], e[i + 1]);
        let d = l - 2.0 * c + r;
        if d >= 0.0 {
            return best;
        }
        best + STEP * 0.5 * (l - r) / d
    }

    /// Power-weighted frequency (Hz) over [a, b) seconds.
    pub fn freq(&self, a: f64, b: f64) -> f64 {
        let s = Self::at(&self.s, self.n, b) - Self::at(&self.s, self.n, a);
        F_LEADER + s.arg() * RX_SR / (2.0 * PI)
    }

    pub fn coherence(&self, a: f64, b: f64) -> f64 {
        let s = Self::at(&self.s, self.n, b) - Self::at(&self.s, self.n, a);
        let m = Self::at_r(&self.a, self.n, b) - Self::at_r(&self.a, self.n, a);
        s.norm() / m.max(1e-30)
    }
}

/// numpy.arange(start, stop, step).
fn arange(start: f64, stop: f64, step: f64) -> Vec<f64> {
    let n = ((stop - start) / step).ceil();
    if n <= 0.0 {
        return vec![];
    }
    (0..n as usize).map(|i| start + i as f64 * step).collect()
}

fn argmax(v: &[f64]) -> usize {
    let mut best = 0;
    for (i, x) in v.iter().enumerate() {
        if *x > v[best] {
            best = i;
        }
    }
    best
}

/// (leader start s, tuning offset Hz) of every VIS-like leader from start_s.
pub fn find_vis(bb: &Baseband, start_s: f64) -> Vec<(f64, f64)> {
    let t = arange(start_s, bb.seconds - 0.7, 0.002);
    if t.is_empty() {
        return vec![];
    }
    let mut off = vec![0.0; t.len()];
    let mut score = vec![0.0; t.len()];
    // (time, offset) of the last tone_peak: a leader's offset holds for its whole length
    let mut peak: Option<(f64, f64)> = None;
    for (i, &ti) in t.iter().enumerate() {
        let f1 = bb.freq(ti + 0.02, ti + 0.28);
        let f2 = bb.freq(ti + 0.33, ti + 0.59);
        let c1 = bb.coherence(ti + 0.02, ti + 0.28);
        let c2 = bb.coherence(ti + 0.33, ti + 0.59);
        let rough = (f1 + f2) / 2.0 - F_LEADER;
        // a cheap gate only (noise pulls freq() by up to ~150 Hz, both halves alike)
        if !((f1 - f2).abs() < 60.0 && rough.abs() < 400.0 && c1 > 0.2 && c2 > 0.2) {
            off[i] = rough;
            continue;
        }
        let o = match peak {
            Some((tp, op)) if ti - tp < 0.1 => op,
            _ => {
                let op = bb.tone_peak(F_LEADER, &[(ti + 0.02, ti + 0.28), (ti + 0.33, ti + 0.59)], 250.0);
                peak = Some((ti, op));
                op
            }
        };
        off[i] = o;
        if o.abs() >= 250.0 {
            continue;
        }
        // each part's share of the band's energy in that one tone (1 = a pure tone)
        let lead1 = bb.tone_exact(F_LEADER + o, ti + 0.02, ti + 0.28);
        let lead2 = bb.tone_exact(F_LEADER + o, ti + 0.33, ti + 0.59);
        let e = bb.tone_exact(F_SYNC + o, ti + 0.301, ti + 0.309)
            + bb.tone_exact(F_SYNC + o, ti + 0.612, ti + 0.638)
            + lead1 + lead2;
        // Both leader halves must be a tone, not only the sum: the two short windows
        // (break, start bit) alone reached 1.24 on Phonon's own hopping 4-FSK header
        // (leader 0.02 / 0.00) and started a false Martin M2 (2026-12-11). A real leader
        // still has 0.26-0.38 where the detector gives up (-2 ... -4 dB in 3 kHz), 0.5 at
        // 0 dB, 0.9 at 10 dB.
        score[i] = if e > 1.2 && lead1 >= LEADER_MIN_TONE && lead2 >= LEADER_MIN_TONE { e } else { 0.0 };
    }
    let mut out = vec![];
    let mut i = 0;
    let dts = arange(-0.004, 0.004, 1.0 / RX_SR);
    while i < t.len() {
        if score[i] <= 0.0 {
            i += 1;
            continue;
        }
        // the best alignment within a leader's half from the first that scores (the wider
        // gate of bug 4 lets the score start up to ~0.3 s early: the break and start-bit
        // checks fail there, so the true alignment still scores highest)
        let mut j = i;
        while j < t.len() && t[j] - t[i] < 0.35 {
            j += 1;
        }
        let k = i + argmax(&score[i..j]);
        let tk0 = t[k];
        let o = off[k];
        let w = |hz: f64, a: f64, b: f64| -> Vec<f64> {
            let a: Vec<f64> = dts.iter().map(|d| tk0 + d + a).collect();
            let b: Vec<f64> = dts.iter().map(|d| tk0 + d + b).collect();
            bb.tone_many(hz, &a, &b)
        };
        let e1 = w(F_SYNC + o, 0.3, 0.31);
        let e2 = w(F_LEADER + o, 0.3, 0.31);
        let e3 = w(F_LEADER + o, 0.29, 0.3);
        let e4 = w(F_LEADER + o, 0.31, 0.32);
        let e: Vec<f64> = (0..dts.len()).map(|q| e1[q] - e2[q] + e3[q] + e4[q]).collect();
        let tk = tk0 + dts[argmax(&e)];
        out.push((tk, o));
        i = j;
        while i < t.len() && t[i] < tk + 0.6 {
            i += 1;
        }
    }
    out
}

/// (mode, time the picture starts, a note) for a leader found at t0.
const VIS_SHIFTS: [f64; 5] = [0.0, -0.005, 0.005, -0.010, 0.010];

/// One reading of the VIS bits (sstv._read_vis_at): by_tone = the standard 1100 vs 1300 Hz
/// energy over 26 of each bit's 30 ms; else each bit's mean frequency over its late 18 ms
/// against 1200 Hz.
fn read_vis_at(bb: &Baseband, t0: f64, off: f64, by_tone: bool, shift: f64) -> (Option<&'static Mode>, f64, String) {
    let bit0 = t0 + 0.64 + shift;
    let bits = |first: usize, n: usize| -> Vec<u32> {
        if by_tone {
            let a: Vec<f64> = (0..n).map(|i| bit0 + (first + i) as f64 * 0.03 + 0.002).collect();
            let b: Vec<f64> = a.iter().map(|x| x + 0.026).collect();
            let e1 = bb.tone_many(F_BIT1 + off, &a, &b);
            let e0 = bb.tone_many(F_BIT0 + off, &a, &b);
            return e1.iter().zip(&e0).map(|(x, y)| (x > y) as u32).collect();
        }
        (0..n).map(|i| {
            let a = bit0 + (first + i) as f64 * 0.03 + 0.010;
            (bb.freq(a, a + 0.018) < F_SYNC + off) as u32
        }).collect()
    };
    let b = bits(0, 8);
    let byte: u32 = b.iter().enumerate().map(|(i, v)| v << i).sum();
    let (code, n_bits) = if byte == EXT_VIS {
        let b2 = bits(8, 8);
        (EXT_VIS | (b2.iter().enumerate().map(|(i, v)| v << i).sum::<u32>() << 8), 16)
    } else {
        if b.iter().sum::<u32>() % 2 == 1 {
            return (None, 0.0, format!("VIS parity error (byte {byte:#04x})"));
        }
        (byte & 0x7F, 8)
    };
    let start = bit0 + n_bits as f64 * 0.03 + 0.03;
    match by_vis(code) {
        Some(m) => (Some(m), start, String::new()),
        None => (None, start, format!("unknown VIS code {code:#x}")),
    }
}

/// (mode or None, time the picture starts, a note) for a leader found at t0 (sstv._read_vis):
/// the standard reading first; without a valid code, the settled-frequency reading at a few
/// shifts, the valid code most shifts agree on (then the smallest shift). For encoders whose
/// "0" is not at 1300 Hz or that glide slowly between tones (seen live, 2026-11-29).
pub fn read_vis(bb: &Baseband, t0: f64, off: f64) -> (Option<&'static Mode>, f64, String) {
    let (m, start, note) = read_vis_at(bb, t0, off, true, 0.0);
    if m.is_some() {
        return (m, start, note);
    }
    // vis code -> [(|shift|, mode, start)], in the order first seen
    let mut votes: Vec<(u32, Vec<(f64, &'static Mode, f64)>)> = vec![];
    for &shift in &VIS_SHIFTS {
        if let (Some(m2), s2, _) = read_vis_at(bb, t0, off, false, shift) {
            match votes.iter_mut().find(|(v, _)| *v == m2.vis) {
                Some((_, l)) => l.push((shift.abs(), m2, s2)),
                None => votes.push((m2.vis, vec![(shift.abs(), m2, s2)])),
            }
        }
    }
    let key = |l: &Vec<(f64, &'static Mode, f64)>| (l.len(), -l.iter().map(|x| x.0).fold(f64::INFINITY, f64::min));
    let mut best: Option<&Vec<(f64, &'static Mode, f64)>> = None;
    for (_, l) in &votes {
        // the first of equals wins
        if best.map_or(true, |b| key(l).partial_cmp(&key(b)) == Some(std::cmp::Ordering::Greater)) {
            best = Some(l);
        }
    }
    match best {
        None => (None, 0.0, note),
        Some(l) => {
            let mut pick = l[0];
            for x in l {
                if x.0 < pick.0 { pick = *x; }
            }
            (Some(pick.1), pick.2, String::new())
        }
    }
}

/// Start sample and 'sync-ness' per sample over [a, b) (sstv._sync_track).
fn sync_track(bb: &Baseband, off: f64, a: f64, b: f64) -> (usize, Vec<f64>) {
    let i0 = ((a * RX_SR).trunc() as i64).max(0) as usize;
    let i1 = ((b * RX_SR).trunc() as i64).min(bb.n as i64).max(0) as usize;
    let u = (i0..i1.max(i0))
        .map(|i| {
            let t = i as f64 / RX_SR;
            let f = bb.freq(t - 0.00025, t + 0.00025);
            ((F_BLACK + off - f) / (F_BLACK - F_SYNC)).clamp(0.0, 1.0)
        })
        .collect();
    (i0, u)
}

/// scipy.signal.find_peaks(x, height, distance): local maxima (the middle of a flat
/// top), at least `height`, then the highest first, dropping neighbours closer than
/// `distance`.
fn find_peaks(x: &[f64], height: f64, distance: usize) -> Vec<usize> {
    let mut peaks = vec![];
    let n = x.len();
    let mut i = 1;
    while n >= 3 && i < n - 1 {
        if x[i - 1] < x[i] {
            let mut ahead = i + 1;
            while ahead < n - 1 && x[ahead] == x[i] {
                ahead += 1;
            }
            if x[ahead] < x[i] {
                peaks.push((i + ahead - 1) / 2);
                i = ahead;
            }
        }
        i += 1;
    }
    peaks.retain(|&p| x[p] >= height);
    if distance > 1 && peaks.len() > 1 {
        let mut keep = vec![true; peaks.len()];
        let mut order: Vec<usize> = (0..peaks.len()).collect();
        order.sort_by(|&a, &b| x[peaks[a]].total_cmp(&x[peaks[b]]));
        for &j in order.iter().rev() {
            if !keep[j] {
                continue;
            }
            let mut k = j;
            while k > 0 && peaks[j] - peaks[k - 1] < distance {
                keep[k - 1] = false;
                k -= 1;
            }
            let mut k = j + 1;
            while k < peaks.len() && peaks[k] - peaks[j] < distance {
                keep[k] = false;
                k += 1;
            }
        }
        peaks = peaks.into_iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| p).collect();
    }
    peaks
}

/// Leading edges (s) of sync pulses (sstv._pulses). With `tuned` = Some(off): the
/// matched 1200 Hz + off energy; without: the moving mean of u.
fn pulses(bb: &Baseband, i0: usize, u: &[f64], sync_s: f64, min_gap_s: f64,
          tuned: Option<f64>) -> Vec<f64> {
    let l = (rint(sync_s * RX_SR) as usize).max(1);
    if u.len() <= l {
        return vec![];
    }
    let cnt = u.len() - l;
    let (m, height) = match tuned {
        Some(off) => {
            // a running sum over the span
            let key = Baseband::tone_key(F_SYNC + off);
            let ia: Vec<usize> = (0..cnt).map(|i| bb.idx((i0 + i) as f64 / RX_SR)).collect();
            let ib: Vec<usize> = (0..cnt)
                .map(|i| bb.idx((i0 + i) as f64 / RX_SR + l as f64 / RX_SR)).collect();
            let lo = *ia.iter().min().unwrap();
            let hi = *ib.iter().max().unwrap();
            let mut w = vec![C::new(0.0, 0.0); hi - lo + 1];
            for n in lo..hi {
                w[n - lo + 1] = w[n - lo]
                    + bb.z[n] * C::from_polar(1.0, -2.0 * PI * (key - F_LEADER) * n as f64 / RX_SR);
            }
            let m: Vec<f64> = (0..cnt)
                .map(|i| {
                    let (a, b) = (ia[i], ib[i]);
                    let nn = (b.saturating_sub(a)).max(1) as f64;
                    let pw = if b > a { bb.p[b] - bb.p[a] } else { 0.0 };
                    let e = if b > a { (w[b - lo] - w[a - lo]).norm_sqr() } else { 0.0 };
                    e / (nn * pw.max(1e-30))
                })
                .collect();
            (m, 0.3)
        }
        None => {
            let mut c = vec![0.0; u.len() + 1];
            for i in 0..u.len() {
                c[i + 1] = c[i] + u[i];
            }
            ((0..=cnt).map(|i| (c[i + l] - c[i]) / l as f64).collect::<Vec<_>>(), 0.5)
        }
    };
    let pk = find_peaks(&m, height, ((min_gap_s * RX_SR) as usize).max(1));
    pk.iter()
        .map(|&p| {
            let mut pos = p as f64;
            if p > 0 && p < m.len() - 1 {
                let (y0, y1, y2) = (m[p - 1], m[p], m[p + 1]);
                let den = y0 - 2.0 * y1 + y2;
                if den.abs() > 1e-12 {
                    pos += 0.5 * (y0 - y2) / den;
                }
            }
            i0 as f64 / RX_SR + pos / RX_SR
        })
        .collect()
}

/// (a, b, used): line k's sync at a + b k (sstv._fit_lines).
fn fit_lines(p: &[f64], t_first: f64, t_line: f64, n_lines: usize) -> (f64, f64, usize) {
    if p.len() < 3 {
        return (t_first, t_line, 0);
    }
    let mut ratios = vec![];
    for w in p.windows(2) {
        let d = w[1] - w[0];
        let n = rint(d / t_line);
        if n >= 1.0 && (d / n.max(1.0) - t_line).abs() < 0.03 * t_line {
            ratios.push(d / n);
        }
    }
    let t_est = if ratios.len() >= 2 { median(&ratios) } else { t_line };
    let mut pk: Vec<(f64, i64)> = p.iter()
        .map(|&x| (x, rint((x - t_first) / t_est) as i64))
        .filter(|&(_, k)| k >= 0 && (k as usize) < n_lines)
        .collect();
    if pk.len() < 3 {
        return (t_first, t_est, pk.len());
    }
    // one pulse per line: the one closest to the rough grid
    let resid = |x: f64, k: i64| (x - (t_first + k as f64 * t_est)).abs();
    pk.sort_by(|a, b| a.1.cmp(&b.1).then(resid(a.0, a.1).total_cmp(&resid(b.0, b.1))));
    pk.dedup_by_key(|e| e.1);
    let (p, k): (Vec<f64>, Vec<f64>) = pk.iter().map(|&(x, k)| (x, k as f64)).unzip();
    let idx: Vec<usize> = if p.len() > 400 {
        let step = (p.len() - 1) as f64 / 399.0;
        (0..400).map(|i| if i == 399 { p.len() - 1 } else { (i as f64 * step) as usize }).collect()
    } else {
        (0..p.len()).collect()
    };
    let mut sl = vec![];
    for (ii, &i) in idx.iter().enumerate() {
        for &j in &idx[ii + 1..] {
            let dk = k[j] - k[i];
            if dk > 0.0 {
                sl.push((p[j] - p[i]) / dk);
            }
        }
    }
    let mut b = if sl.is_empty() { t_est } else { median(&sl) };
    let mut a = median(&p.iter().zip(&k).map(|(x, k)| x - b * k).collect::<Vec<_>>());
    let tol = 0.0015f64.max(0.002 * t_line);
    let inl: Vec<usize> = (0..p.len()).filter(|&i| (p[i] - (a + b * k[i])).abs() < tol).collect();
    if inl.len() >= 3 {
        let nn = inl.len() as f64;
        let kb = inl.iter().map(|&i| k[i]).sum::<f64>() / nn;
        let pb = inl.iter().map(|&i| p[i]).sum::<f64>() / nn;
        let sxy: f64 = inl.iter().map(|&i| (k[i] - kb) * (p[i] - pb)).sum();
        let sxx: f64 = inl.iter().map(|&i| (k[i] - kb) * (k[i] - kb)).sum();
        b = sxy / sxx;
        a = pb - b * kb;
    }
    (a, b, inl.len())
}

/// Each line's sync time from its own pulse, for a clock that wanders (bug 3: a WebSDR's
/// drifts by up to ~1500 ppm, so one straight fit is off by several ms over a picture;
/// a pixel of Martin M2 is 0.23 ms). None: the straight fit (a, b) holds (every smoothed
/// line within a pixel, `pixel_s`, of it): keep today's timing. (fit_lines'
/// 1.5 ms inlier tolerance is no test: +-300 ppm over 30 s stays inside it and shifts a
/// Martin M2 line by ~6 pixels.)
///
/// 1. An anchor: the pulse with the most others on the grid q + j b, |j| <= 4 (+-2 ms).
/// 2. A walk from it, forward then back: the next line is predicted from the last
///    accepted pulse and the local period (over the last 8 accepted lines); the pulse
///    nearest the prediction is taken within +-2 ms, otherwise the prediction stands
///    (a missed pulse, an outlier, a dropout are bridged).
/// 3. Smoothing: each line from a least-squares line over the accepted pulses within +-8
///    lines (3 at least; otherwise the walk's value), so one pulse's jitter moves no line.
fn line_times(pulses: &[f64], a: f64, b: f64, n_lines: usize, pixel_s: f64) -> Option<Vec<f64>> {
    const TOL: f64 = 0.002;
    const SPAN: usize = 8;
    if pulses.len() < 3 || n_lines == 0 {
        return None;
    }
    // the pulse nearest t (pulses are in time order)
    let nearest = |t: f64| -> f64 {
        let i = pulses.partition_point(|&q| q < t);
        let mut best = f64::INFINITY;
        for &q in pulses[i.saturating_sub(1)..(i + 1).min(pulses.len())].iter() {
            if (q - t).abs() < (best - t).abs() {
                best = q;
            }
        }
        best
    };
    let (mut anchor, mut votes) = (pulses[0], 0);
    for &q in pulses {
        let n = (-4i32..=4).filter(|&j| j != 0 && (nearest(q + j as f64 * b) - (q + j as f64 * b)).abs() <= TOL).count();
        if n > votes {
            (anchor, votes) = (q, n);
        }
    }
    if votes < 3 {
        return None;
    }
    let k_anchor = rint((anchor - a) / b);
    if k_anchor < 0.0 || k_anchor >= n_lines as f64 {
        return None;
    }
    let k_anchor = k_anchor as usize;
    let mut walk = vec![0.0; n_lines];
    let mut got: Vec<Option<f64>> = vec![None; n_lines];
    walk[k_anchor] = anchor;
    got[k_anchor] = Some(anchor);
    for dir in [1i64, -1] {
        // the accepted pulses of this direction, newest last: (line, time)
        let mut acc: Vec<(i64, f64)> = vec![(k_anchor as i64, anchor)];
        let mut k = k_anchor as i64 + dir;
        while k >= 0 && (k as usize) < n_lines {
            let (k_last, t_last) = *acc.last().unwrap();
            let (k_old, t_old) = acc[acc.len().saturating_sub(SPAN + 1)];
            let period = if k_last != k_old { (t_last - t_old) / (k_last - k_old) as f64 } else { b };
            let pred = t_last + (k - k_last) as f64 * period;
            let q = nearest(pred);
            if (q - pred).abs() <= TOL {
                walk[k as usize] = q;
                got[k as usize] = Some(q);
                acc.push((k, q));
            } else {
                walk[k as usize] = pred;
            }
            k += dir;
        }
    }
    let mut out = walk.clone();
    for (k, v) in out.iter_mut().enumerate() {
        let lo = k.saturating_sub(SPAN);
        let hi = (k + SPAN).min(n_lines - 1);
        let pts: Vec<(f64, f64)> = (lo..=hi).filter_map(|j| got[j].map(|q| (j as f64 - k as f64, q))).collect();
        let Some((c0, c1)) = line_fit(&pts, b) else { continue };
        // once more without the outliers (the first line's pulse, merged with the VIS's
        // end, reads ~1.2 ms early: it alone pulled its 8 neighbours by up to 2 pixels)
        let res: Vec<f64> = pts.iter().map(|p| (p.1 - (c0 + c1 * p.0)).abs()).collect();
        let lim = (3.0 * median(&res)).max(0.5 * pixel_s);
        let kept: Vec<(f64, f64)> = pts.iter().zip(&res).filter(|(_, r)| **r <= lim).map(|(p, _)| *p).collect();
        *v = line_fit(&kept, b).unwrap_or((c0, c1)).0; // the line's value at x = 0, line k
    }
    let worst = out.iter().enumerate().map(|(k, t)| (t - (a + b * k as f64)).abs()).fold(0.0, f64::max);
    if worst < pixel_s {
        return None;
    }
    Some(out)
}

/// A pulse within this of a line's time counts as that line's (wandered()).
const HIT_TOL_S: f64 = 0.5e-3;
/// The per-line times must hit this many times as many lines as the straight fit. The SSTV
/// night (DESIGN E43): a steady clock in noise 1.0-1.6 (the per-line walk's false pulses),
/// a timing that really bends 2.3-7.9 (there the redraw gained up to +0.18 SSIM), the
/// wandering test clock ~14.
const WANDER_GAIN: f64 = 2.0;

/// The lines whose nearest pulse lies within HIT_TOL_S of times[k] (pulses in time order).
fn hits(pulses: &[f64], times: &[f64]) -> usize {
    times.iter().filter(|&&t| {
        let i = pulses.partition_point(|&q| q < t);
        pulses[i.saturating_sub(1)..(i + 1).min(pulses.len())].iter().any(|q| (q - t).abs() <= HIT_TOL_S)
    }).count()
}

/// Did the clock wander, so that finish() must time each line by its own pulse? Yes when
/// the per-line times hit clearly more pulses than the straight fit: a wandering clock
/// leaves most pulses off any straight line, while a steady clock's pulses sit on it and
/// the per-line walk only adds the false pulses it followed in noise.
fn wandered(pulses: &[f64], per_line: &[f64], straight: &[f64]) -> bool {
    hits(pulses, per_line) as f64 > WANDER_GAIN * hits(pulses, straight) as f64
}

/// Least squares t = c0 + c1 x over (x, t); None below 3 points; c1 = `slope` if x is constant.
fn line_fit(pts: &[(f64, f64)], slope: f64) -> Option<(f64, f64)> {
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len() as f64;
    let (xm, ym) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
    let sxx: f64 = pts.iter().map(|p| (p.0 - xm).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - xm) * (p.1 - ym)).sum();
    let c1 = if sxx > 0.0 { sxy / sxx } else { slope };
    Some((ym - c1 * xm, c1))
}

/// rho of sync pulses starting at t (sstv._sync_rho): the share of the power one
/// 1200 Hz tone explains over the pulse's middle 80 %.
fn sync_rho(bb: &Baseband, t: &[f64], m: &Mode, off: f64) -> Vec<f64> {
    let l = m.sync_ms / 1000.0;
    let ta: Vec<f64> = t.iter().map(|t| t + 0.1 * l).collect();
    let tb: Vec<f64> = t.iter().map(|t| t + 0.9 * l).collect();
    bb.tone_many(F_SYNC + off, &ta, &tb)
}

/// SNR (dB in 3 kHz) from the lines' rho (sstv._snr_from_rho).
fn snr_from_rho(rho: &[f64]) -> f64 {
    if rho.is_empty() {
        return f64::NAN;
    }
    let r = median(rho).clamp(1e-4, 1.0 - 1e-6);
    10.0 * (r / (1.0 - r) * 2.0 * HALF_BAND / 3000.0).log10()
}

/// SNR (dB in 3 kHz) from the sync pulses at their fitted places (sstv._sync_snr).
fn sync_snr(bb: &Baseband, a: f64, b: f64, m: &Mode, off: f64) -> f64 {
    let l = m.sync_ms / 1000.0;
    let t: Vec<f64> = (0..m.lines()).map(|k| a + b * k as f64)
        .filter(|t| t + l <= bb.seconds).collect();
    snr_from_rho(&sync_rho(bb, &t, m, off))
}

/// d[n] = z[n] z*[n-1] after a low-pass as narrow as the mode allows (sstv._mode_products).
/// The pixel band's half-width (Hz) for a picture's SNR (bug 4a, HARDWARE_TESTS run 22): the
/// mode's own (`wide`: what its pixel rate needs) from 30 dB up, PIXEL_BAND_LOW_HZ from 10 dB
/// down, geometric between. A pixel is the power-weighted frequency in this band, and the
/// noise in it pulls the pixel toward the noise's middle: through a WebSDR's SSB filter
/// (noise up to ~2300 Hz, its middle ~1300) a picture at 0 dB lost half its brightness
/// (mean 126 -> ~60) with the wide band. +-500 Hz still holds the video band (1500-2300
/// Hz) and keeps the mean within ~5; it costs ~1 dB of sharpness on a clean picture, so
/// clean pictures keep the wide band. A non-finite SNR (not measured): the wide band.
fn pixel_band(wide: f64, snr_db: f64) -> f64 {
    if !snr_db.is_finite() || wide <= PIXEL_BAND_LOW_HZ {
        return wide;
    }
    let x = ((snr_db - 10.0) / 20.0).clamp(0.0, 1.0);
    PIXEL_BAND_LOW_HZ * (wide / PIXEL_BAND_LOW_HZ).powf(x)
}

const PIXEL_BAND_LOW_HZ: f64 = 500.0;

/// The products the pixels are read from: the baseband, low-passed to the pixel band
/// (centred on the picture's tuning, 1900 + off Hz, so a narrow band keeps both ends of
/// the video band), times its own conjugate one sample earlier.
fn mode_products(bb: &Baseband, m: &Mode, snr_db: f64, off: f64) -> Vec<C> {
    let min_scan = m.line.iter()
        .filter_map(|s| if let Seg::Scan(_, ms) = s { Some(*ms) } else { None })
        .fold(f64::INFINITY, f64::min);
    let pixel_s = min_scan / m.width as f64 / 1000.0;
    let wide = HALF_BAND.min(1.25 * (400.0 + 0.5 / pixel_s));
    let band = pixel_band(wide, snr_db);
    let filtered;
    let z: &[C] = if band < HALF_BAND * 0.9 {
        let g = firwin(63, band, RX_SR);
        // the low-pass moved to +off: h[k] = g[k] e^(j w (k - 31)) (g is symmetric about 31,
        // so the delay stays 31 samples); off = 0 gives g itself
        let w = 2.0 * PI * off / RX_SR;
        let h: Vec<C> = g.iter().enumerate().map(|(k, gk)| C::from_polar(*gk, w * (k as f64 - 31.0))).collect();
        let len = bb.z.len() as i64;
        filtered = (0..len)
            .map(|i| {
                let mut acc = C::new(0.0, 0.0);
                for (k, hk) in h.iter().enumerate() {
                    let j = i + 31 - k as i64;
                    if j >= 0 && j < len {
                        acc += bb.z[j as usize] * hk;
                    }
                }
                acc
            })
            .collect::<Vec<C>>();
        &filtered
    } else {
        &bb.z
    };
    let mut d = vec![C::new(0.0, 0.0); z.len()];
    for i in 1..z.len() {
        d[i] = z[i] * z[i - 1].conj();
    }
    d
}

/// The pixel window's width in pixels for a measured SNR (sstv._pixel_width, E30).
pub fn pixel_width(snr_db: f64, pixel_s: f64) -> f64 {
    if !snr_db.is_finite() {
        return 1.0;
    }
    let w = 2.0 * 10f64.powf((20.0 - snr_db) / 30.0) * (0.457e-3 / pixel_s).powf(0.8);
    w.clamp(1.0, 6.0)
}

/// Frequency of one pixel starting at start_s (sstv._pixel_freq).
/// The baseband filter smears a scan's ends this far (sstv.EDGE_GUARD_S, E30).
const EDGE_GUARD_S: f64 = 0.25e-3;

/// Frequency of one pixel; the window stays EDGE_GUARD_S inside the scan segment
/// `seg` = (start, end) s (sstv._pixel_freq).
fn pixel_freq(d: &[C], start_s: f64, pixel_s: f64, width: f64, seg: (f64, f64)) -> f64 {
    let mut ic = (start_s + pixel_s / 2.0) * RX_SR - 0.25;
    let h = (width * pixel_s * RX_SR / 2.0).max(1.0);
    let lo = (seg.0 + EDGE_GUARD_S) * RX_SR - 0.25;
    let hi = (seg.1 - EDGE_GUARD_S) * RX_SR - 0.25;
    let ok = hi - lo >= 1.0;
    if ok {
        ic = ic.clamp(lo + 0.5, hi - 0.5);
    }
    let kk = h.ceil() as i64;
    let base = ic.floor() as i64;
    let last = d.len() as i64 - 1;
    let mut s = C::new(0.0, 0.0);
    for o in -kk..kk + 2 {
        let n = base + o;
        let inside = !ok || ((n as f64) >= lo && (n as f64) <= hi);
        let w = if inside { (1.0 - ((n as f64 - ic) / h).powi(2)).max(0.0) } else { 0.0 };
        s += d[n.clamp(0, last) as usize] * w;
    }
    F_LEADER + s.arg() * RX_SR / (2.0 * PI)
}

fn decode_picture(bb: &Baseband, m: &'static Mode, t_img: f64, off: f64, vis: bool,
                  t_sync0: Option<f64>) -> Picture {
    let t_line = m.line_ms() / 1000.0;
    let s_off = m.sync_offset_ms() / 1000.0;
    let head = m.header_ms() / 1000.0;
    let first_sync = t_sync0.unwrap_or(t_img + head + s_off);
    let span_end = first_sync + m.lines() as f64 * t_line * 1.04;
    let (i0, u) = sync_track(bb, off, first_sync - 0.5 * t_line, span_end);
    let p = pulses(bb, i0, &u, m.sync_ms / 1000.0, 0.5 * t_line, Some(off));
    let (a, b, used) = fit_lines(&p, first_sync, t_line, m.lines());
    let r = b / t_line;
    let snr_db = sync_snr(bb, a, b, m, off);
    let lines = m.lines();
    let line_start: Vec<f64> = (0..lines).map(|k| a + b * k as f64 - s_off * r).collect();
    let inside = line_start.iter().filter(|ls| *ls + t_line * r <= bb.seconds + 0.01).count();
    let planes = render_lines(bb, m, &line_start, r, snr_db, off);
    let got_rows = inside * m.rows_per_line;
    Picture {
        mode: m,
        image: assemble(m, &planes, got_rows),
        start_s: line_start[0] - head,
        vis,
        offset_hz: off,
        clock_ppm: (r - 1.0) * 1e6,
        syncs: used,
        rows: got_rows.min(m.height),
        snr_db,
        notes: vec![],
    }
}

/// The planes of a picture: per scan channel, lines x width values 0..255.
type Planes = Vec<(Ch, Vec<f64>)>;

fn empty_planes(m: &Mode) -> Planes {
    m.line.iter()
        .filter_map(|s| if let Seg::Scan(ch, _) = s { Some((*ch, vec![128.0; m.lines() * m.width])) } else { None })
        .collect()
}

/// Every scan channel of the lines starting at line_start (s in bb): (channel, lines x
/// width values 0..255) (sstv._render_lines).
fn render_lines(bb: &Baseband, m: &Mode, line_start: &[f64], r: f64, snr_db: f64,
                off: f64) -> Planes {
    let d_mode = mode_products(bb, m, snr_db, off);
    let w = m.width;
    let mut planes: Planes = vec![];
    let mut acc = 0.0;
    for s in &m.line {
        if let Seg::Scan(ch, ms) = s {
            let pix = ms / w as f64 / 1000.0 * r;
            let width = pixel_width(snr_db, pix);
            let mut v = Vec::with_capacity(line_start.len() * w);
            for ls in line_start {
                let base = ls + (acc / 1000.0) * r;
                let seg = (base, base + w as f64 * (ms / w as f64) / 1000.0 * r);
                for x in 0..w {
                    let start = base + x as f64 * (ms / w as f64) / 1000.0 * r;
                    let f = pixel_freq(&d_mode, start, pix, width, seg) - off;
                    v.push(((f - F_BLACK) / (F_WHITE - F_BLACK) * 255.0).clamp(0.0, 255.0));
                }
            }
            planes.push((*ch, v));
        }
        acc += s.ms();
    }
    planes
}

/// The planes (all lines) -> RGB bytes; rows from got_rows on grey (sstv._assemble).
fn assemble(m: &Mode, planes: &Planes, got_rows: usize) -> Vec<u8> {
    let plane = |c: Ch| -> &Vec<f64> { &planes.iter().find(|(ch, _)| *ch == c).unwrap().1 };
    let (rows, w, lines) = (m.height, m.width, m.lines());
    let rpl = m.rows_per_line;
    let mut img = vec![128u8; rows * w * 3];
    let q = |v: f64| rint(v).clamp(0.0, 255.0) as u8;
    match m.colour {
        Colour::Rgb => {
            let (pr, pg, pb) = (plane(Ch::R), plane(Ch::G), plane(Ch::B));
            for row in 0..rows {
                let l = row / rpl;
                for x in 0..w {
                    let o = (row * w + x) * 3;
                    img[o] = q(pr[l * w + x]);
                    img[o + 1] = q(pg[l * w + x]);
                    img[o + 2] = q(pb[l * w + x]);
                }
            }
        }
        Colour::Grey => {
            let pk = plane(Ch::K);
            for row in 0..rows {
                for x in 0..w {
                    let g = q(pk[row * w + x]);
                    img[(row * w + x) * 3..(row * w + x) * 3 + 3].fill(g);
                }
            }
        }
        Colour::Ycc => {
            let robot36 = planes.iter().any(|(c, _)| *c == Ch::C);
            for row in 0..rows {
                for x in 0..w {
                    let (y, cb, cr) = if rpl == 2 {
                        let l = row / 2;
                        let yp = if row % 2 == 0 { plane(Ch::Y0) } else { plane(Ch::Y1) };
                        (yp[l * w + x], plane(Ch::BY)[l * w + x], plane(Ch::RY)[l * w + x])
                    } else if robot36 {
                        // Robot 36: R-Y on even lines, B-Y on odd ones
                        let c = plane(Ch::C);
                        let even = (row / 2) * 2;
                        let odd = (even + 1).min(lines - 1);
                        (plane(Ch::Y)[row * w + x], c[odd * w + x], c[even * w + x])
                    } else {
                        (plane(Ch::Y)[row * w + x], plane(Ch::BY)[row * w + x],
                         plane(Ch::RY)[row * w + x])
                    };
                    let px = rgb_from_ycc(y, cb, cr);
                    img[(row * w + x) * 3..(row * w + x) * 3 + 3].copy_from_slice(&px);
                }
            }
        }
    }
    if got_rows < rows {
        img[got_rows * w * 3..].fill(128);
    }
    img
}

/// One mode per distinct (line period, sync): the first in table order.
fn modes_by_line() -> Vec<&'static Mode> {
    let mut seen: Vec<(i64, u64)> = vec![];
    let mut out = vec![];
    for m in modes() {
        let key = (rint(m.line_ms() * 10.0) as i64, m.sync_ms.to_bits());
        if !seen.contains(&key) {
            seen.push(key);
            out.push(m);
        }
    }
    out
}

/// Why a mode does or does not explain the pulses `p` (all inside the window `u` covers):
/// (pulses, pulses in the line rhythm, median pulse width / the mode's sync length, score,
/// the rhythm's first line time). The score is the share of the lines between the first and
/// the last pulse that have a pulse in the rhythm.
struct NoVisStats {
    pulses: usize,
    fits: usize,
    width: f64,
    score: f64,
    p0: f64,
}

fn no_vis_stats(u: &[f64], t0_all: f64, m: &Mode, p: &[f64]) -> NoVisStats {
    let t_line = m.line_ms() / 1000.0;
    let mut fit_p = vec![];        // (p[i + 1], n) of the pulses in the line rhythm
    for w in p.windows(2) {
        let d = w[1] - w[0];
        let n = rint(d / t_line);
        if n >= 1.0 && (d / n.max(1.0) - t_line).abs() < 0.01 * t_line {
            fit_p.push((w[1], n));
        }
    }
    let l = (m.sync_ms / 1000.0 * RX_SR) as usize;
    let widths: Vec<f64> = fit_p.iter().take(40)
        .map(|&(q, _)| {
            let i = ((q - t0_all) * RX_SR) as usize;
            let lo = i.saturating_sub(l / 2).min(u.len());
            let hi = (i + 2 * l).min(u.len());
            u[lo..hi].iter().filter(|v| **v > 0.5).count() as f64
        })
        .collect();
    let width = if widths.is_empty() { 0.0 } else { median(&widths) / l as f64 };
    let span = if p.len() > 1 { p[p.len() - 1] - p[0] } else { 0.0 };
    let score = fit_p.len() as f64 / (span / t_line).max(1.0);
    let p0 = fit_p.first().map_or(0.0, |&(q, n)| q - n * t_line);
    NoVisStats { pulses: p.len(), fits: fit_p.len(), width, score, p0 }
}

/// The window's sync track and, per mode (one per line period), its pulses: found once,
/// then scored on each tail (detect_without_vis).
fn no_vis_pulses(bb: &Baseband) -> (Vec<f64>, f64, Vec<(&'static Mode, Vec<f64>)>) {
    let (i0, u) = sync_track(bb, 0.0, 0.0, bb.seconds);
    let per_mode = modes_by_line().into_iter()
        .map(|m| {
            let t_line = m.line_ms() / 1000.0;
            (m, pulses(bb, i0, &u, m.sync_ms / 1000.0, 0.5 * t_line, None))
        })
        .collect();
    (u, i0 as f64 / RX_SR, per_mode)
}

/// A picture whose VIS was not heard: the mode whose line period and sync length
/// explain the most sync pulses (sstv._find_without_vis). `tails`: the last this many
/// seconds of the window are scored, shortest first, the first that passes wins (item 4c:
/// a picture that began 5 s ago fills a 5 s tail, while noise before it in the whole 20 s
/// window held the score under the threshold until the picture had run ~15 s).
///
/// Returns (mode, tuning Hz, the rhythm's first line in the scored tail, the earliest pulse
/// of the whole window that keeps that rhythm, walking back from it: where the picture's
/// pulses begin, so the noise before a picture is not taken for its first lines).
fn detect_without_vis(bb: &Baseband, min_score: f64, tails: &[f64])
                      -> Option<(&'static Mode, f64, f64, f64)> {
    let (u, t0_all, per_mode) = no_vis_pulses(bb);
    let mut found = None;
    for &tail in tails {
        let from = bb.seconds - tail;
        let mut best: Option<(f64, &'static Mode, f64)> = None;
        for (m, p) in &per_mode {
            let p: Vec<f64> = p.iter().copied().filter(|q| *q >= from).collect();
            let s = no_vis_stats(&u, t0_all, m, &p);
            if s.pulses < 8 || s.fits < 6 || !(0.7..=1.35).contains(&s.width) {
                continue;
            }
            if best.map_or(true, |b| s.score > b.0) {
                best = Some((s.score, m, s.p0));
            }
        }
        if let Some((score, m, p0)) = best {
            if score >= min_score {
                found = Some((m, p0));
                break;
            }
        }
    }
    let (m, p0) = found?;
    let all = &per_mode.iter().find(|(pm, _)| std::ptr::eq(*pm, m)).unwrap().1;
    let rhythm_from = rhythm_start(all, p0, m.line_ms() / 1000.0);
    // the tuning: the strongest tone over up to 40 sync pulses' middles (bug 4: the median
    // of freq() read +217 Hz for +11 on a dark picture, HARDWARE_TESTS run 22)
    let wins: Vec<(f64, f64)> = (0..40)
        .map(|i| p0 + i as f64 * m.line_ms() / 1000.0)
        .filter(|q| *q >= 0.0 && q + m.sync_ms / 1000.0 < bb.seconds)
        .map(|q| (q + 0.0015, q + m.sync_ms / 1000.0 - 0.0015))
        .collect();
    let mut off = if wins.is_empty() { 0.0 } else { bb.tone_peak(F_SYNC, &wins, 250.0) };
    if off.abs() >= 250.0 || !off.is_finite() {
        off = 0.0;
    }
    Some((m, off, p0, rhythm_from))
}

/// The earliest pulse of `p` (sorted) reached from `p0` going back in steps of whole lines
/// (1% tolerance), at most 4 lines missing in a row: where this rhythm begins.
fn rhythm_start(p: &[f64], p0: f64, t_line: f64) -> f64 {
    let mut cur = p0;
    for &q in p.iter().rev().filter(|q| **q < p0 - 0.5 * t_line) {
        let n = rint((cur - q) / t_line);
        if n > 4.0 {
            break;
        }
        if n >= 1.0 && ((cur - q) / n - t_line).abs() < 0.01 * t_line {
            cur = q;
        }
    }
    cur
}

/// A picture whose VIS was not heard, decoded from its first sync pulse on.
fn find_without_vis(bb: &Baseband) -> Option<Picture> {
    let (m, off, p0, _) = detect_without_vis(bb, 0.3, &[f64::INFINITY])?;
    let t_img = p0 - m.sync_offset_ms() / 1000.0 - m.header_ms() / 1000.0;
    let mut pic = decode_picture(bb, m, t_img, off, false, Some(p0));
    pic.notes.push("mode found from the sync pulses (no VIS heard): rows start where the \
                    recording does".into());
    Some(pic)
}

/// Every SSTV picture in a recording: each VIS, its mode, the picture after it; if no
/// VIS is heard, a picture found from its sync pulses alone (sstv.receive).
pub fn receive(samples: &[f64], sr: u32) -> Vec<Picture> {
    let bb = Baseband::new(samples, sr);
    let mut out = vec![];
    let mut t = 0.0;
    loop {
        let found = find_vis(&bb, t);
        if found.is_empty() {
            break;
        }
        let mut progressed = false;
        for (t0, off) in found {
            // the edge refinement may land a little before t (a recording that starts
            // with the VIS gives t0 < 0)
            if t0 < t - 0.01 {
                continue;
            }
            let (m, start, _) = read_vis(&bb, t0, off);
            let Some(m) = m else { continue };
            out.push(decode_picture(&bb, m, start, off, true, None));
            t = start + m.seconds() * 0.98;
            progressed = true;
            break;
        }
        if !progressed {
            break;
        }
    }
    if out.is_empty() {
        if let Some(p) = find_without_vis(&bb) {
            out.push(p);
        }
    }
    out
}

// --- live receiver (the apps) ------------------------------------------------------

/// What the live receiver reports (sstv.LiveReceiver's events).
#[derive(Clone, Debug)]
pub enum LiveEvent {
    /// a picture began (no rows yet): its mode, tuning, VIS or not
    Start(Picture),
    /// the rows so far
    Progress(Picture),
    /// the final picture
    Done(Picture),
}

struct LivePic {
    m: &'static Mode,
    off: f64,
    vis: bool,
    first: f64,
    pulses: Vec<f64>,
    rho: std::collections::BTreeMap<usize, f64>,
    done_lines: usize,
    planes: Option<Planes>,
    region_to: f64,
    a: f64,
    b: f64,
    used: usize,
    end: f64,
    start: f64,
    next: usize,
    /// when to look again for a new picture's VIS (its own timer: see VIS_DURING_S)
    next_vis: usize,
}

/// SSTV while the audio arrives: the port of sstv.LiveReceiver (its docstring explains
/// the steps). feed() 48 kHz audio, take_events().
pub struct Live {
    pub detect_without_vis: bool,
    /// the audio kept, as 16-bit samples (x 32768): the last picture is drawn again from
    /// it at its end, so a long mode keeps minutes (Pasokon P7: 407 s, 78 MB as f32, 39 MB
    /// so). The apps' audio is 16-bit (i / 32768): kept exactly.
    buf: Vec<i16>,
    base: usize,
    n: usize,
    pic: Option<LivePic>,
    events: Vec<LiveEvent>,
    next_vis: usize,
    next_novis: usize,
    ignore_before: f64,
}

/// A sample as the live buffer keeps it (x 32768, rounded): a 16-bit one (i / 32768)
/// exactly, any other within 1 / 65536.
fn to_i16(v: f64) -> i16 {
    (v * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

fn from_i16(v: i16) -> f64 {
    v as f64 / 32768.0
}

const CHECK_S: f64 = 1.0;
const VIS_WINDOW_S: f64 = 2.5;
const NOVIS_S: f64 = 5.0;
const NOVIS_WINDOW_S: f64 = 20.0;
const NOVIS_SCORE: f64 = 0.6;
/// The tails of the no-VIS window scored, shortest first (detect_without_vis).
const NOVIS_TAILS_S: [f64; 3] = [5.0, 10.0, NOVIS_WINDOW_S];
/// The first no-VIS look this long after listening began (was NOVIS_WINDOW_S: a picture
/// joined at once waited 20 s; item 4c). Whatever audio is kept by then is scored.
const NOVIS_FIRST_S: f64 = 5.0;
/// The live picture's new rows every 0.4 s (was 2 s; MMSSTV draws line by line). Cheap:
/// 3-7 ms a time on the PC (measured 2026-12-09).
const PROGRESS_S: f64 = 0.4;
/// During a picture, a new picture's VIS is looked for every 2 s, on its own timer: one
/// look costs 20-70 ms (the 2.5 s window's baseband + find_vis), so tied to the 0.4 s
/// progress it took 14-18 % of a core (Martin M2, Robot 36) instead of ~3 %.
const VIS_DURING_S: f64 = 2.0;
const CHUNK_S: f64 = 20.0;
const FS: f64 = SR as f64;

impl Default for Live {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Live {
    pub fn new(detect_without_vis: bool) -> Self {
        Live { detect_without_vis, buf: vec![], base: 0, n: 0, pic: None, events: vec![],
               next_vis: (VIS_WINDOW_S * FS) as usize, next_novis: (NOVIS_FIRST_S * FS) as usize,
               ignore_before: 0.0 }
    }

    pub fn feed(&mut self, x: &[f64]) {
        self.buf.extend(x.iter().map(|&v| to_i16(v)));
        self.n += x.len();
        while self.step() {}
    }

    /// The audio ended: a picture under way ends with what arrived.
    pub fn flush(&mut self) {
        if self.pic.is_some() {
            self.progress();
            let stopped = self.now() < self.pic.as_ref().unwrap().end;
            self.finish(stopped);
        }
    }

    pub fn take_events(&mut self) -> Vec<LiveEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn receiving(&self) -> bool {
        self.pic.is_some()
    }

    fn now(&self) -> f64 {
        self.n as f64 / FS
    }

    fn step(&mut self) -> bool {
        let Some(p) = &mut self.pic else {
            if self.n >= self.next_vis {
                self.next_vis = self.n + (CHECK_S * FS) as usize;
                self.look_for_vis();
                return true;
            }
            if self.detect_without_vis && self.n >= self.next_novis {
                self.next_novis = self.n + (NOVIS_S * FS) as usize;
                self.look_without_vis();
                return true;
            }
            self.trim(self.n as i64 - (NOVIS_WINDOW_S * FS) as i64);
            return false;
        };
        if self.n >= p.next {
            p.next = self.n + (PROGRESS_S * FS) as usize;
            self.progress();
            let p = self.pic.as_mut().unwrap();
            let end = p.end;
            let look = self.n >= p.next_vis;
            if look {
                p.next_vis = self.n + (VIS_DURING_S * FS) as usize;
            }
            if self.now() >= end + 0.2 {
                self.finish(false);
            } else if let Some(new) = if look { self.vis_candidate() } else { None } {
                // a new picture's VIS: the sender moved on. Real when no pulse of this
                // picture falls in the VIS's own 0.6 s (inside a picture a pulse comes every
                // line); the new picture's pulses, already taken in, are dropped first.
                // A silence alone never ends a picture (the author, 2026-11-29).
                let vis_t = new.4;
                let p = self.pic.as_mut().unwrap();
                // (the VIS's own 10 ms break at 1200 Hz, 0.30 s in, is no line pulse)
                if !p.pulses.iter().any(|&q| q >= vis_t + 0.02 && q <= vis_t + 0.58
                                         && !(q >= vis_t + 0.28 && q <= vis_t + 0.33)) {
                    p.pulses.retain(|&q| q < vis_t);
                    self.finish(true);
                    self.begin(new.0, new.1, new.2, new.3);
                }
            }
            return true;
        }
        false
    }

    /// (baseband of the kept audio over [a_s, b_s), its start s), on the 4-sample grid.
    fn region(&self, a_s: f64, b_s: f64) -> (Baseband, f64) {
        let mut a = ((a_s * FS).trunc() as i64).max(self.base as i64) as usize;
        a += (DECIM - a % DECIM) % DECIM;
        let b = ((b_s * FS).trunc() as i64).min(self.n as i64).max(a as i64) as usize;
        let x: Vec<f64> = self.buf[a - self.base..b - self.base].iter().map(|&v| from_i16(v)).collect();
        (Baseband::new(&x, SR), a as f64 / FS)
    }

    fn trim(&mut self, keep_from: i64) {
        let k = keep_from.min(self.n as i64);
        let k = k - k.rem_euclid(DECIM as i64);
        if k > self.base as i64 {
            let k = k as usize;
            self.buf.drain(..k - self.base);
            self.base = k;
        }
    }

    fn look_for_vis(&mut self) {
        if let Some((m, off, vis, first, _)) = self.vis_candidate() {
            self.begin(m, off, vis, first);
        }
    }

    /// A whole VIS in the last VIS_WINDOW_S: (mode, offset, true, first line s, VIS s).
    fn vis_candidate(&self) -> Option<(&'static Mode, f64, bool, f64, f64)> {
        let (bb, t0) = self.region(self.now() - VIS_WINDOW_S, self.now());
        for (tv, off) in find_vis(&bb, 0.0) {
            if t0 + tv < self.ignore_before {
                continue;
            }
            let (m, start, _) = read_vis(&bb, tv, off);
            let Some(m) = m else { continue };
            if start > bb.seconds {
                continue;                       // its bits not all heard yet
            }
            let first = t0 + start + m.header_ms() / 1000.0 + m.sync_offset_ms() / 1000.0;
            return Some((m, off, true, first, t0 + tv));
        }
        None
    }

    fn look_without_vis(&mut self) {
        let (bb, t0) = self.region(self.now() - NOVIS_WINDOW_S, self.now());
        let Some((m, off, p0, from)) = detect_without_vis(&bb, NOVIS_SCORE, &NOVIS_TAILS_S) else { return };
        if t0 + p0 < self.ignore_before {
            return;
        }
        // rows start where the pulses' rhythm begins; when that is the window's own start
        // (a picture joined mid-way) at the earliest line still kept. Before item 4c the
        // rows always went back to the window's start: after noise, the picture's first row
        // sat in the noise and its end came that much early (a second Start, Robot 36).
        let t_line = m.line_ms() / 1000.0;
        let back = if from < 1.5 * t_line { ((from - 0.05).max(0.0) / t_line).floor() } else { 0.0 };
        self.begin(m, off, false, t0 + from - back * t_line);
    }

    fn begin(&mut self, m: &'static Mode, off: f64, vis: bool, first: f64) {
        let t_line = m.line_ms() / 1000.0;
        let start = first - m.sync_offset_ms() / 1000.0 - m.header_ms() / 1000.0;
        self.pic = Some(LivePic { m, off, vis, first, pulses: vec![], rho: Default::default(),
                                  done_lines: 0, planes: None, region_to: first - 0.5 * t_line,
                                  a: first, b: t_line, used: 0, end: start + m.seconds(), start,
                                  next: self.n, next_vis: self.n });
        self.trim(((first - 0.5 * t_line - 0.1) * FS).trunc() as i64);
        let pic = self.picture(0);
        self.events.push(LiveEvent::Start(pic));
    }

    fn progress(&mut self) {
        let (m, off, first, region_to) = {
            let p = self.pic.as_ref().unwrap();
            (p.m, p.off, p.first, p.region_to)
        };
        let t_line = m.line_ms() / 1000.0;
        let l = m.sync_ms / 1000.0;
        let a_s = (region_to - 1.5 * t_line).max(first - 0.5 * t_line);
        let (bb, t0) = self.region(a_s - 0.02, self.now());
        let end = t0 + bb.seconds;
        let (i0, u) = sync_track(&bb, off, a_s - t0, bb.seconds);
        let new = pulses(&bb, i0, &u, l, 0.5 * t_line, Some(off));
        let now = self.now();
        let p = self.pic.as_mut().unwrap();
        let mut last = p.pulses.last().copied().unwrap_or(-1e9);
        for q in new {
            let q = q + t0;
            if q > last + 0.5 * t_line && q + l <= end - 0.002 {
                p.pulses.push(q);
                last = q;
            }
        }
        p.region_to = now;
        let (a, b, used) = fit_lines(&p.pulses, first, t_line, m.lines());
        p.a = a;
        p.b = b;
        p.used = used;
        let r = b / t_line;
        let sync_t: Vec<f64> = (0..m.lines()).map(|k| a + b * k as f64).collect();
        let line_start: Vec<f64> = sync_t.iter().map(|s| s - m.sync_offset_ms() / 1000.0 * r).collect();
        let todo: Vec<usize> = (0..m.lines())
            .filter(|&k| line_start[k] + t_line * r <= end - 0.002 && line_start[k] >= t0 + 0.005
                    && k >= p.done_lines)
            .collect();
        if todo.is_empty() {
            return;
        }
        let ts: Vec<f64> = todo.iter().map(|&k| sync_t[k] - t0).collect();
        for (k, v) in todo.iter().zip(sync_rho(&bb, &ts, m, off)) {
            p.rho.insert(*k, v);
        }
        let snr = snr_from_rho(&p.rho.values().copied().collect::<Vec<_>>());
        let ls: Vec<f64> = todo.iter().map(|&k| line_start[k] - t0).collect();
        let part = render_lines(&bb, m, &ls, r, snr, off);
        let w = m.width;
        let planes = p.planes.get_or_insert_with(|| empty_planes(m));
        for (ch, v) in part {
            let full = &mut planes.iter_mut().find(|(c, _)| *c == ch).unwrap().1;
            for (i, &k) in todo.iter().enumerate() {
                full[k * w..(k + 1) * w].copy_from_slice(&v[i * w..(i + 1) * w]);
            }
        }
        p.done_lines = todo[todo.len() - 1] + 1;
        let rows = p.done_lines * m.rows_per_line;
        let pic = self.picture(rows);
        self.events.push(LiveEvent::Progress(pic));
    }

    /// The picture done: the lines not drawn live yet, or every line again when the clock
    /// wandered; in pieces. stopped: it ended before its time (the sender stopped, or the
    /// audio did).
    fn finish(&mut self, stopped: bool) {
        let p = self.pic.as_ref().unwrap();
        let m = p.m;
        let t_line = m.line_ms() / 1000.0;
        let r = p.b / t_line;
        let straight: Vec<f64> = (0..m.lines()).map(|k| p.a + p.b * k as f64).collect();
        // Every line by its own sync pulse only when the clock really wandered (a WebSDR's,
        // bug 3): then the straight fit misses many pulses the per-line times hit. With a
        // steady clock in noise the per-line walk follows false pulses instead and shifts
        // whole bands of lines (SSTV night 2026-12-13, DESIGN E43: rows off the slant about
        // twice as many as live), so the lines drawn live are kept and only the rest drawn.
        let per_line = line_times(&p.pulses, p.a, p.b, m.lines(), m.pixel_s())
            .filter(|t| wandered(&p.pulses, t, &straight));
        let redraw = per_line.is_some();
        let sync_t = per_line.unwrap_or(straight);
        let line_start: Vec<f64> = sync_t.iter().map(|s| s - m.sync_offset_ms() / 1000.0 * r).collect();
        let now = self.now();
        let mut n_in = line_start.iter().filter(|ls| *ls + t_line * r <= now + 0.01).count();
        if let (true, Some(&last)) = (stopped, p.pulses.last()) {
            // not the silence after a sender that stopped
            n_in = n_in.min((rint((last - p.a) / p.b) + 1.0).max(0.0) as usize);
        }
        let snr = snr_from_rho(&p.rho.values().copied().collect::<Vec<_>>());
        let per = ((CHUNK_S / t_line).floor() as usize).max(1);
        let (off, w, end) = (p.off, m.width, p.end);
        let (mut planes, mut k0) = match (&p.planes, redraw) {
            (Some(live), false) => (live.clone(), p.done_lines.min(n_in)),
            _ => (empty_planes(m), 0),
        };
        while k0 < n_in {
            let k1 = (k0 + per).min(n_in);
            let (bb, t0) = self.region(line_start[k0] - 0.05, line_start[k1 - 1] + t_line * r + 0.05);
            let ls: Vec<f64> = line_start[k0..k1].iter().map(|v| v - t0).collect();
            for (ch, v) in render_lines(&bb, m, &ls, r, snr, off) {
                let full = &mut planes.iter_mut().find(|(c, _)| *c == ch).unwrap().1;
                full[k0 * w..k1 * w].copy_from_slice(&v);
            }
            k0 = k1;
        }
        self.pic.as_mut().unwrap().planes = Some(planes);
        let pic = self.picture((n_in * m.rows_per_line).min(m.height));
        self.events.push(LiveEvent::Done(pic));
        self.ignore_before = end;
        self.pic = None;
        self.next_vis = self.n + (CHECK_S * FS) as usize;
        self.trim(self.n as i64 - (NOVIS_WINDOW_S * FS) as i64);
    }

    fn picture(&self, rows: usize) -> Picture {
        let p = self.pic.as_ref().unwrap();
        let m = p.m;
        let image = match &p.planes {
            Some(pl) => assemble(m, pl, rows),
            None => vec![128u8; m.width * m.height * 3],
        };
        let mut notes = vec![];
        if !p.vis {
            notes.push("mode found from the sync pulses (no VIS heard)".to_string());
        }
        Picture { mode: m, image, start_s: p.start, vis: p.vis, offset_hz: p.off,
                  clock_ppm: (p.b / (m.line_ms() / 1000.0) - 1.0) * 1e6, syncs: p.used, rows,
                  snr_db: snr_from_rho(&p.rho.values().copied().collect::<Vec<_>>()), notes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_buffer_keeps_16_bit_audio_exactly() {
        for i in i16::MIN..=i16::MAX {
            let v = i as f64 / 32768.0;
            assert_eq!(from_i16(to_i16(v)).to_bits(), v.to_bits());
        }
        assert_eq!(to_i16(1.5), i16::MAX);
        assert_eq!(to_i16(-1.5), i16::MIN);
    }

    /// The former whole-signal transmitter (before E6), the oracle for SstvStream.
    /// RGB bytes at the mode's size (height x width x 3) -> SSTV audio at sr.
    /// Phase-continuous; every edge at its exact time, rounded per edge (sstv.transmit).
    fn transmit_whole(rgb: &[u8], m: &Mode, sr: u32, vis: bool) -> Vec<f32> {
        assert_eq!(rgb.len(), m.width * m.height * 3, "picture size != mode size");
        let ycc_v = match m.colour {
            Colour::Ycc => studio(ycc(rgb)),
            Colour::Grey => ycc(rgb),
            Colour::Rgb => vec![],
        };
        let mut times = vec![0.0f64];
        let mut freqs: Vec<f64> = vec![];
        let mut push = |hz: f64, ms: f64, times: &mut Vec<f64>| {
            freqs.push(hz);
            let last = *times.last().unwrap();
            times.push(last + ms);
        };
        if vis {
            for (hz, ms) in vis_segments(m.vis) {
                push(hz, ms, &mut times);
            }
        }
        for s in &m.header {
            if let Seg::Tone(hz, _, ms) = s {
                push(*hz, *ms, &mut times);
            }
        }
        for k in 0..m.lines() {
            for s in &m.line {
                match s {
                    Seg::Tone(even, odd, ms) => push(if k % 2 == 0 { *even } else { *odd }, *ms, &mut times),
                    Seg::Scan(ch, ms) => {
                        let px = ms / m.width as f64;
                        for v in line_values(m, rgb, &ycc_v, k, *ch) {
                            push(F_BLACK + (F_WHITE - F_BLACK) * v / 255.0, px, &mut times);
                        }
                    }
                }
            }
        }
        let edges: Vec<i64> = times.iter().map(|t| rint(t * sr as f64 / 1000.0) as i64).collect();
        let total = (*edges.last().unwrap()).max(0) as usize;
        let mut out = Vec::with_capacity(total);
        let mut cum = 0.0f64;
        let two_pi = 2.0 * PI;
        for (i, f) in freqs.iter().enumerate() {
            for _ in edges[i]..edges[i + 1] {
                cum += f;
                out.push((AMPLITUDE * (two_pi * cum / sr as f64).sin()) as f32);
            }
        }
        out
    }

    /// E6: the streamed SSTV signal == the former whole one, sample for sample, for every
    /// mode family (read in odd pieces), and its length is known before reading.
    #[test]
    fn streamed_equals_whole() {
        for m in modes().iter().filter(|m| ["robot-36", "martin-m1", "scottie-s1", "pd-120", "pasokon-p3", "mp-73", "bw-8", "sc2-60", "mr-73", "ml-180", "robot-72", "scottie-dx"].contains(&m.key)) {
            let rgb: Vec<u8> = (0..m.width * m.height * 3).map(|i| ((i * 31 + i / 7) % 256) as u8).collect();
            let whole = transmit_whole(&rgb, m, 48000, true);
            let mut st = SstvStream::new(rgb.clone(), m, 48000, true);
            assert_eq!(st.total_samples(), whole.len(), "{}", m.key);
            let mut got = vec![];
            for step in [1usize, 4799, 48000, 13].iter().cycle() {
                let c = st.read(*step);
                if c.is_empty() {
                    break;
                }
                got.extend(c);
            }
            assert!(got.len() == whole.len() && got.iter().zip(&whole).all(|(a, b)| a.to_bits() == b.to_bits()), "{}", m.key);
        }
    }

    fn card(m: &Mode) -> Vec<u8> {
        // colour bars + a ramp: enough structure to see a misplaced pixel
        let mut v = vec![0u8; m.width * m.height * 3];
        for y in 0..m.height {
            for x in 0..m.width {
                let o = (y * m.width + x) * 3;
                let bar = x * 8 / m.width;
                v[o] = if bar & 1 == 0 { 230 } else { 20 };
                v[o + 1] = if bar & 2 == 0 { 230 } else { 20 };
                v[o + 2] = (y * 255 / m.height) as u8;
            }
        }
        v
    }

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let mse: f64 = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>()
            / a.len() as f64;
        10.0 * (255.0f64.powi(2) / mse.max(1e-9)).log10()
    }

    /// A transmission through the channel (white noise at snr_db, 3 kHz average, if any)
    /// into Live in 0.1 s pieces: (the last live picture's PSNR, the final picture's PSNR)
    /// to the source, over the rows both have.
    fn live_vs_final(key: &str, wander: Option<(f64, f64)>, clock_ppm: f64, snr_db: Option<f64>,
                     seed: u64) -> (f64, f64) {
        use crate::channel::{active_power, Channel, ChannelParams};
        let m = get_mode(key).unwrap();
        let img = card(m);
        let mut x = vec![0.0; 48000];
        x.extend(transmit(&img, m, SR, true).iter().map(|v| *v as f64 * 0.5));
        x.extend(vec![0.0; 48000]);
        let y = Channel::run(ChannelParams { clock_ppm, clock_wander: wander, snr_db,
                                             signal_power: active_power(&x), seed, ..Default::default() }, &x);
        let mut live = Live::new(false);
        let (mut last, mut done) = (None, None);
        for piece in y.chunks(4800) {
            live.feed(piece);
            for e in live.take_events() {
                match e {
                    LiveEvent::Progress(p) => last = Some(p),
                    LiveEvent::Done(p) => done = Some(p),
                    _ => {}
                }
            }
        }
        live.flush();
        for e in live.take_events() {
            if let LiveEvent::Done(p) = e {
                done = Some(p);
            }
        }
        let (last, done) = (last.expect("no live picture"), done.expect("no final picture"));
        let n = last.rows.min(done.rows) * m.width * 3;
        (psnr(&last.image[..n], &img[..n]), psnr(&done.image[..n], &img[..n]))
    }

    /// An SSB receiver's audio (bug 4): the transmission shifted by `shift_hz` (a mistuned
    /// SSB), white noise at `snr_db` (3 kHz, average), then the receiver's filter, 300-2300 Hz
    /// (a WebSDR's, as in HARDWARE_TESTS run 22: the noise sits unevenly around the tones).
    /// Into Live in 0.1 s pieces: the final picture (vis, offset Hz, rows, PSNR to the source,
    /// its mean brightness minus the source's).
    fn ssb_link(key: &str, shift_hz: f64, snr_db: f64, seed: u64) -> Option<(bool, f64, usize, f64, f64)> {
        use crate::channel::{active_power, Channel, ChannelParams};
        use rustfft::FftPlanner;
        let m = get_mode(key).unwrap();
        let img = card(m);
        let mut x = vec![0.0; 3 * 48000];
        x.extend(transmit(&img, m, SR, true).iter().map(|v| *v as f64 * 0.5));
        x.extend(vec![0.0; 48000]);
        let power = active_power(&x);
        let y = Channel::run(ChannelParams { snr_db: Some(snr_db), signal_power: power, seed, ..Default::default() }, &x);
        // shift + filter in one FFT: keep the positive band, move it by shift_hz, mirror
        let n = y.len();
        let mut v: Vec<C> = y.iter().map(|&s| C::new(s, 0.0)).collect();
        let mut planner = FftPlanner::new();
        planner.plan_fft_forward(n).process(&mut v);
        let df = 48000.0 / n as f64;
        let k_shift = (shift_hz / df).round() as i64;
        let mut w = vec![C::new(0.0, 0.0); n];
        for k in 1..n / 2 {
            let f_src = k as f64 * df;
            let kd = k as i64 + k_shift;
            let f_dst = kd as f64 * df;
            // the signal's tones are shifted; the receiver's filter acts on the shifted audio
            if kd > 0 && (kd as usize) < n / 2 && (300.0..2300.0).contains(&f_dst) && f_src > 0.0 {
                w[kd as usize] = v[k] * 2.0;
            }
        }
        planner.plan_fft_inverse(n).process(&mut w);
        let z: Vec<f64> = w.iter().map(|c| c.re / n as f64).collect();
        let mut live = Live::new(true);
        let mut done = None;
        for piece in z.chunks(4800) {
            live.feed(piece);
            for e in live.take_events() {
                if let LiveEvent::Done(p) = e {
                    done.get_or_insert(p);
                }
            }
        }
        live.flush();
        for e in live.take_events() {
            if let LiveEvent::Done(p) = e {
                done.get_or_insert(p);
            }
        }
        let p = done?;
        let rows = p.rows.min(m.height);
        let q = if p.mode.key == key { psnr(&p.image, &img) } else { 0.0 };
        let mean = |v: &[u8]| v.iter().map(|&b| b as f64).sum::<f64>() / v.len() as f64;
        Some((p.vis, p.offset_hz, rows, q, mean(&p.image) - mean(&img)))
    }

    /// Bug 4 (HARDWARE_TESTS run 22): through a WebSDR-like SSB filter the VIS was not read
    /// even at +10 dB (the leader's offset read by freq() was pulled by the noise) and a
    /// picture's tuning was off by 15-200 Hz; tone_peak reads both. Each case failed before.
    #[test]
    fn vis_and_tuning_through_an_ssb_filter() {
        for (key, shift, snr) in [("scottie-s2", 20.0, 0.0), ("martin-m2", -200.0, 4.0), ("scottie-s2", -50.0, -3.0)] {
            let (vis, off, rows, q, _) = ssb_link(key, shift, snr, 3).expect("no picture");
            println!("{key} {shift:+} Hz {snr:+} dB: vis {vis} offset {off:+.1} rows {rows} PSNR {q:.1}");
            assert!(vis && q > 0.0, "{key} {shift:+} Hz {snr:+} dB: VIS not read (or another mode)");
            assert!((off - shift).abs() < 3.0, "{key}: offset {off:+.1} for {shift:+}");
            assert_eq!(rows, 256, "{key}");
        }
    }

    /// Bug 4a (HARDWARE_TESTS run 22): through an SSB filter the noise pulled every pixel toward
    /// black (Martin M2 at 0 dB: mean -60 of 255, PSNR 9.2 dB); the pixel band narrows with
    /// the SNR (pixel_band). Each case failed before.
    #[test]
    fn pixels_keep_their_brightness_in_ssb_noise() {
        for (key, shift, snr) in [("martin-m2", -50.0, 0.0), ("scottie-s2", -50.0, 4.0)] {
            let (_, _, _, q, dm) = ssb_link(key, shift, snr, 3).expect("no picture");
            println!("{key} {shift:+} Hz {snr:+} dB: PSNR {q:.1}, mean {dm:+.1}");
            assert!(dm.abs() < 10.0, "{key}: mean off by {dm:+.1}");
            assert!(q > 15.0, "{key}: PSNR {q:.1}");
        }
    }

    #[test]
    fn pixel_band_wide_when_clean_narrow_in_noise() {
        assert_eq!(pixel_band(1700.0, f64::INFINITY), 1700.0);
        assert_eq!(pixel_band(1700.0, 35.0), 1700.0);
        assert_eq!(pixel_band(1700.0, 5.0), PIXEL_BAND_LOW_HZ);
        let mid = pixel_band(1700.0, 20.0);
        assert!((mid - (500.0f64 * 1700.0).sqrt()).abs() < 1e-9, "{mid}");
    }

    /// The table behind the test above (by hand: `cargo test --release -p phonon-core
    /// explore_ssb -- --ignored --nocapture`, ~2 min).
    #[test]
    #[ignore]
    fn explore_ssb() {
        for key in ["scottie-s2", "martin-m2"] {
            for shift in [-200.0, -50.0, 20.0, 150.0] {
                for snr in [10.0, 4.0, 0.0, -3.0, -6.0] {
                    let r = ssb_link(key, shift, snr, 3);
                    println!("SSB {key} shift {shift:+} snr {snr:+}: {}", match r {
                        Some((v, o, rows, q, dm)) => format!("vis {v} off {o:+.0} (err {:+.0}) rows {rows} psnr {q:.1} mean {dm:+.0}", o - shift),
                        None => "nothing".into() });
                }
            }
        }
    }

    /// ROADMAP 1 item 4c: how long Live takes to start a picture sent without a VIS, after
    /// `lead_s` of noise (white, 3 kHz SNR): seconds from the picture's start to the Start
    /// event (None: not within `listen_s`), the mode found, the number of Start events, the
    /// first Start's picture start minus the true one (s).
    fn novis_delay(key: &str, lead_s: f64, snr_db: f64, seed: u64, listen_s: f64)
                   -> (Option<f64>, Option<&'static str>, usize, f64) {
        use crate::channel::{active_power, Channel, ChannelParams};
        let m = get_mode(key).unwrap();
        let img = card(m);
        let pic: Vec<f64> = transmit(&img, m, SR, false).iter().map(|v| *v as f64 * 0.5).collect();
        let power = active_power(&pic);
        let mut x = vec![0.0; (lead_s * FS) as usize];
        x.extend(pic);
        x.truncate(((lead_s + listen_s) * FS) as usize);
        let y = Channel::run(ChannelParams { snr_db: Some(snr_db), signal_power: power, seed,
                                             ..Default::default() }, &x);
        let mut live = Live::new(true);
        let (mut at, mut mode, mut starts, mut fed, mut err) = (None, None, 0, 0usize, f64::NAN);
        for piece in y.chunks(4800) {
            live.feed(piece);
            fed += piece.len();
            for e in live.take_events() {
                if let LiveEvent::Start(p) = e {
                    starts += 1;
                    if at.is_none() {
                        at = Some(fed as f64 / FS - lead_s);
                        mode = Some(p.mode.key);
                        err = p.start_s - lead_s;
                    }
                }
            }
        }
        (at, mode, starts, err)
    }

    /// Item 4c: a picture sent without a VIS after 30 s of noise starts within 8 s, once,
    /// its rows from its own first line, give or take one (before: 15 s, and the rows began in the noise).
    #[test]
    fn picture_without_vis_found_soon_after_noise() {
        for key in ["robot-36", "martin-m2"] {
            let (at, mode, n, err) = novis_delay(key, 30.0, 10.0, 3, 12.0);
            println!("{key}: start after {at:?}, {mode:?}, {n} starts, start error {err:+.3} s");
            assert_eq!(mode, Some(key));
            assert!(at.unwrap() <= 8.0, "{key}: {at:?}");
            assert_eq!(n, 1, "{key}");
            // (a lost first pulse costs one line: Robot 36 +0.150 s)
            assert!(err.abs() <= 1.05 * get_mode(key).unwrap().line_ms() / 1000.0, "{key}: {err:+.3} s");
        }
    }

    /// The table for item 4c (by hand: `cargo test --release -p phonon-core explore_novis
    /// -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn explore_novis() {
        for key in ["robot-36", "martin-m2", "scottie-s2"] {
            for lead in [3.0, 30.0] {
                for snr in [20.0, 10.0, 3.0, 0.0] {
                    let (at, mode, n, err) = novis_delay(key, lead, snr, 3, 40.0);
                    println!("NOVIS {key} lead {lead:>4} snr {snr:+}: start after {} as {} ({n} starts), start error {err:+.2} s",
                             at.map_or("-".into(), |t| format!("{t:.1} s")), mode.unwrap_or("-"));
                }
            }
        }
        // false starts: noise alone (signal_power from a picture), 120 s
        for seed in 1..=5 {
            let (at, mode, n, _) = novis_delay("martin-m2", 120.0, 0.0, seed, 0.0);
            println!("NOISE seed {seed}: {n} starts, first at {:?} as {:?}", at.map(|t| t + 120.0), mode);
        }
    }

    /// Item 4c: why a weak picture without a VIS is not found. 15 s of a picture after 3 s
    /// of noise; per SNR, the true mode's pulses, those in the rhythm, the median width /
    /// sync length (0.7..1.35 passes), the score (0.6 passes in Live). By hand: `cargo
    /// test --release -p phonon-core diag_novis -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn diag_novis() {
        use crate::channel::{active_power, Channel, ChannelParams};
        for key in ["robot-36", "martin-m2", "scottie-s2"] {
            let m = get_mode(key).unwrap();
            let pic: Vec<f64> = transmit(&card(m), m, SR, false).iter().map(|v| *v as f64 * 0.5).collect();
            let power = active_power(&pic);
            let mut x = vec![0.0; 3 * 48000];
            x.extend(&pic[..15 * 48000]);
            for snr in [20.0, 10.0, 6.0, 3.0, 0.0] {
                let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power, seed: 3,
                                                     ..Default::default() }, &x);
                let bb = Baseband::new(&y, SR);
                let (u, t0, per_mode) = no_vis_pulses(&bb);
                let t_line = m.line_ms() / 1000.0;
                let p = &per_mode.iter().find(|(pm, _)| (pm.line_ms() - m.line_ms()).abs() < 0.05).unwrap().1;
                let s = no_vis_stats(&u, t0, m, p);
                let inside = p.iter().filter(|q| **q >= 3.0).count();
                println!("DIAG {key} {snr:+}: lines {:.0}, pulses {} ({inside} in the picture), rhythm {}, width {:.2}, score {:.2}",
                         15.0 / t_line, s.pulses, s.fits, s.width, s.score);
            }
        }
    }

    /// Bug 3 (ROADMAP 1): a receiver clock that wanders (a WebSDR's, +-1500 ppm over 20 s)
    /// must not make the final picture worse than the live one: finish() re-renders every
    /// line, so it must time each line by its own sync pulse, not by one straight fit.
    #[test]
    fn final_picture_survives_a_wandering_clock() {
        for key in ["martin-m2", "robot-36"] {
            let (l, f) = live_vs_final(key, Some((1500.0, 20.0)), 0.0, None, 1);
            println!("{key}: live {l:.1} dB, final {f:.1} dB");
            // the redraw must really happen (wandered() said yes): ~+12 dB in 2026-12
            assert!(f >= l + 6.0, "{key}: final {f:.1} dB, live {l:.1} dB: not redrawn?");
        }
    }

    /// A steady clock (30 ppm, as the SSTV night's) in noise: finish() must keep the lines
    /// drawn live, not re-time them by a per-line walk that followed false pulses (DESIGN
    /// E43): the final picture equals the live one over the rows both have.
    #[test]
    fn steady_clock_keeps_the_live_lines() {
        // robot-36 (36 s) at three levels, martin-m1 (114 s) at one: PD 120 (127 s) at
        // three made this test alone 2.5 min
        for (key, snr, seed) in [("robot-36", 0.0, 1), ("robot-36", 6.0, 2), ("robot-36", 15.0, 3),
                                 ("martin-m1", 6.0, 4)] {
            let (l, f) = live_vs_final(key, None, 30.0, Some(snr), seed);
            println!("{key} {snr} dB: live {l:.2} dB, final {f:.2} dB");
            assert!((f - l).abs() < 0.01, "{key} {snr} dB: final {f:.2} dB, live {l:.2} dB");
        }
    }

    /// The YCbCr modes' studio range (DESIGN E43): white is sent as Y 235, black as 16, the
    /// most saturated blue / red as Cb / Cr 240 (MMSSTV's levels), and every colour comes
    /// back within the 8-bit rounding.
    #[test]
    fn ycc_modes_use_the_studio_range() {
        let s = studio(ycc(&[255, 255, 255, 0, 0, 0, 0, 0, 255, 255, 0, 0]));
        assert_eq!(s, vec![235.0, 128.0, 128.0, 16.0, 128.0, 128.0, 41.0, 240.0, 110.0,
                           81.0, 90.0, 240.0]);
        for rgb in [[255u8, 255, 255], [0, 0, 0], [0, 0, 255], [255, 0, 0], [30, 200, 90], [128, 128, 128]] {
            let v = studio(ycc(&rgb));
            let back = rgb_from_ycc(v[0], v[1], v[2]);
            for c in 0..3 {
                assert!((back[c] as i32 - rgb[c] as i32).abs() <= 3, "{rgb:?} -> {v:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn vis_codes_unique() {
        let ms = modes();
        for (i, a) in ms.iter().enumerate() {
            for b in &ms[i + 1..] {
                assert_ne!(a.vis, b.vis, "{} {}", a.key, b.key);
            }
        }
        assert_eq!(ms.len(), 40);
    }

    #[test]
    fn loopback_robot36_and_bw8() {
        for key in ["robot-36", "bw-8"] {
            let m = get_mode(key).unwrap();
            let img = card(m);
            let x: Vec<f64> = transmit(&img, m, SR, true).iter().map(|v| *v as f64).collect();
            let mut y = vec![0.0; 24000];
            y.extend(x);
            let pics = receive(&y, SR);
            assert_eq!(pics.len(), 1, "{key}");
            assert_eq!(pics[0].mode.key, key);
            let ref_img = if m.colour == Colour::Grey {
                ycc(&img).chunks(3).flat_map(|p| [p[0] as u8; 3]).collect()
            } else {
                img.clone()
            };
            let q = psnr(&pics[0].image, &ref_img);
            assert!(q > 22.0, "{key}: {q:.1} dB");
        }
    }
}
