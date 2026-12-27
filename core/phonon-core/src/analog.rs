//! The analog picture modem (PROTOCOL 12, DESIGN E4 / E15): a line scan over OFDM. First its on-air tables, locked by the vectors
//! analog_meta_frame / analog_training / analog_blocks (the meta frame, the training
//! symbols' known values, the body's block lengths); below them the modem itself (row
//! groups, DCT, SoftCast gains, channels and cells, the transmitter, the receiver with
//! its clock search and LLSE estimate). The picture <-> planes steps are in image.rs.

use crate::crc::crc16_ccitt;
use crate::hash::fmix32;
use crate::rs;

pub const TRAIN_EVERY: usize = 16;
pub const BLOCK_SYMBOLS: usize = 48;
const TRAIN_KEY: u32 = 0xE4E4E4E4;
/// meta frame payload before its CRC-16: the header's payload size minus the CRC
/// The meta frame: 22 bytes and a CRC-16, coded in RS(40, 24).
const FRAME_BYTES: usize = 22;
const FRAME_PARITY: usize = 16;
const FRAME_CODED: usize = FRAME_BYTES + 2 + FRAME_PARITY;
const META_BYTES: usize = 1 + 2 + 1 + 18;

/// The meta frame's fields (analog.Meta).
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub grey: bool,
    /// body symbols
    pub n_sym: u16,
    /// coefficients sent per 32-pixel segment, 1..=32
    pub keep: u8,
    /// 3 kinds x 6 bins: byte b = 8 (log2 variance + 4)
    pub lam: [u8; 18],
}

impl Meta {
    /// ">BHB18B": flags, n_sym big-endian, keep, the 18 variance bytes.
    pub fn pack(&self) -> Vec<u8> {
        let mut out = vec![self.grey as u8];
        out.extend_from_slice(&self.n_sym.to_be_bytes());
        out.push(self.keep);
        out.extend_from_slice(&self.lam);
        out
    }

    /// None if `b` is shorter than the packed fields.
    pub fn unpack(b: &[u8]) -> Option<Meta> {
        if b.len() < META_BYTES {
            return None;
        }
        let mut lam = [0u8; 18];
        lam.copy_from_slice(&b[4..22]);
        Some(Meta { grey: b[0] & 1 == 1, n_sym: u16::from_be_bytes([b[1], b[2]]), keep: b[3], lam })
    }
}

/// The coded meta frame (40 bytes): payload padded to 22 bytes, CRC-16-CCITT (init
/// 0xFFFF, big-endian), then shortened RS with the header's parity, as the header.
pub fn meta_coded(meta: &Meta) -> Vec<u8> {
    let mut payload = meta.pack();
    payload.resize(FRAME_BYTES, 0);
    let crc = crc16_ccitt(&payload, 0xFFFF);
    payload.extend_from_slice(&crc.to_be_bytes());
    rs::encode(&payload, FRAME_PARITY).expect("40 bytes fit one RS codeword")
}

/// Whether body symbol `s` is a training symbol.
pub fn is_training(s: usize) -> bool {
    s % TRAIN_EVERY == 0
}

/// Known QPSK value of data cell `c` of training symbol `s` as (re, im):
/// ((1 - 2 b0) + i (1 - 2 b1)) / sqrt 2, b0 / b1 = bits 0 / 1 of
/// fmix32(0xE4E4E4E4 ^ ((s << 12) | c)) (PROTOCOL 12). The key is taken to 32 bits, as
/// the reference's uint64 arithmetic masked to 32.
pub fn training_value(s: usize, c: usize) -> (f64, f64) {
    let key = (((s as u64) << 12) | c as u64) as u32;
    let v = fmix32(key ^ TRAIN_KEY);
    let r = std::f64::consts::FRAC_1_SQRT_2;
    ((1.0 - 2.0 * (v & 1) as f64) * r, (1.0 - 2.0 * ((v >> 1) & 1) as f64) * r)
}

/// Body block lengths (PROTOCOL 12): blocks of 48 symbols; the remainder its own block if
/// at least half a block, else added to the last one.
pub fn blocks(n_sym: usize) -> Vec<usize> {
    let (q, r) = (n_sym / BLOCK_SYMBOLS, n_sym % BLOCK_SYMBOLS);
    if q == 0 {
        return vec![r];
    }
    if r == 0 {
        return vec![BLOCK_SYMBOLS; q];
    }
    if 2 * r >= BLOCK_SYMBOLS {
        let mut v = vec![BLOCK_SYMBOLS; q];
        v.push(r);
        return v;
    }
    let mut v = vec![BLOCK_SYMBOLS; q - 1];
    v.push(BLOCK_SYMBOLS + r);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The receiver's table gives every channel the cells cells() lists, in its order.
    #[test]
    fn channel_cols_equal_cells() {
        let m = modem();
        let ps = m.profile.pilot_spacing;
        let t = channel_cols(&m);
        for n_sym in [1, 7, 23, 100] {
            for (k, want) in cells(&m, n_sym).iter().enumerate() {
                let got: Vec<(usize, usize)> = (0..n_sym).filter(|&s| !is_training(s))
                    .flat_map(|s| t[s % ps][k].iter().map(move |&c| (s, c))).collect();
                assert_eq!(&got, want, "n_sym {n_sym} channel {k}");
            }
        }
    }

    #[test]
    fn meta_round_trip() {
        let m = Meta { grey: true, n_sym: 1234, keep: 20, lam: [7; 18] };
        assert_eq!(Meta::unpack(&m.pack()), Some(m));
        assert_eq!(Meta::unpack(&[0; 5]), None);
    }

    #[test]
    fn blocks_cover_the_body() {
        for n in 1..500 {
            let b = blocks(n);
            assert_eq!(b.iter().sum::<usize>(), n);
            assert!(b[..b.len() - 1].iter().all(|&x| x == BLOCK_SYMBOLS));
        }
    }
}

// ---------------------------------------------------------------------------------------
// The modem itself: a line scan over OFDM (the design: DESIGN E4 / E15, PROTOCOL 12).

use std::sync::Arc;

use rustfft::num_complex::Complex64;

use crate::header::{Header, Kind, Layout};
use crate::image::{self, Filter};
use crate::ofdm::{self, OfdmModem};
use crate::ofdm_rx::median;

pub const MODEM: &str = "air-analog";
pub const SEG: usize = 32;
pub const BINS: [usize; 7] = [0, 1, 2, 4, 8, 16, 32];
pub const N_CHANNELS: usize = 12;
pub const FRONTS: usize = 4;
pub const MIN_CHANNEL_SNR_DB: f64 = 0.0;
pub const PAPR_DB: f64 = 14.0;
pub const MAX_PIXELS: usize = 1 << 22;
pub const DEFAULT_QUALITY: u32 = 100;
pub const CLOCK_SYMBOLS: usize = 33;
pub const PROGRESS_SYMBOLS: usize = 8;
/// At most about this many pictures are shown while one arrives: each is the whole
/// picture made again (a 4-megapixel one every 8 symbols was 358 of them, the receiver's
/// work growing with the square of the picture's length). Pictures up to ~320 symbols
/// (~30 s on air) still show every 8 symbols.
pub const MAX_SHOWN: usize = 40;
const LAYOUT_IMAGE: u8 = 1;
const FS: f64 = 48000.0;

/// Framed as an analog picture: the line scan or a neural modem (jscc.rs, keep = 0).
pub fn is_analog(modem: &str) -> bool {
    modem == MODEM || crate::jscc::is_neural(modem)
}

/// The OFDM of the analog modem: air's old shape, QPSK pilots / training, 14 dB PAPR.
pub fn modem() -> OfdmModem {
    OfdmModem::new(ofdm::profile("air80").unwrap(), ofdm::modulation("qpsk").unwrap(), Some(PAPR_DB), None)
}

/// Data cells per symbol (carriers minus the pilots; the same in every symbol).
pub fn n_data(m: &OfdmModem) -> usize {
    let nc = m.carriers.len();
    nc - (0..nc).filter(|&j| m.is_pilot(0, j)).count()
}

/// The 32 x 32 orthonormal DCT-II matrix c[k][n] (scipy dct(norm="ortho")).
fn dct_matrix() -> Vec<[f64; SEG]> {
    (0..SEG).map(|k| {
        let s = if k == 0 { (1.0 / SEG as f64).sqrt() } else { (2.0 / SEG as f64).sqrt() };
        let mut row = [0.0; SEG];
        for (n, v) in row.iter_mut().enumerate() {
            *v = s * (std::f64::consts::PI * k as f64 * (2 * n + 1) as f64 / (2 * SEG) as f64).cos();
        }
        row
    }).collect()
}

fn dct(x: &[f64], c: &[[f64; SEG]]) -> [f64; SEG] {
    let mut out = [0.0; SEG];
    for (k, o) in out.iter_mut().enumerate() {
        *o = (0..SEG).map(|n| c[k][n] * x[n]).sum();
    }
    out
}

fn idct(x: &[f64], c: &[[f64; SEG]]) -> [f64; SEG] {
    let mut out = [0.0; SEG];
    for (n, o) in out.iter_mut().enumerate() {
        *o = (0..SEG).map(|k| c[k][n] * x[k]).sum();
    }
    out
}

/// (3 kinds x 32) variances from the 18 meta bytes.
pub fn lam_table(lam: &[u8; 18]) -> [[f64; SEG]; 3] {
    let mut t = [[0.0; SEG]; 3];
    for (kind, row) in t.iter_mut().enumerate() {
        for (i, v) in row.iter_mut().enumerate() {
            let bin = BINS.iter().rposition(|&b| b <= i).unwrap(); // searchsorted(right) - 1
            *v = 2f64.powf(lam[kind * 6 + bin] as f64 / 8.0 - 4.0);
        }
    }
    t
}

fn lam_bytes(table: &[[f64; SEG]; 3]) -> [u8; 18] {
    let mut out = [0u8; 18];
    for (kind, row) in table.iter().enumerate() {
        for b in 0..6 {
            let (lo, hi) = (BINS[b], BINS[b + 1]);
            let v = (row[lo..hi].iter().sum::<f64>() / (hi - lo) as f64).max(1e-6);
            out[kind * 6 + b] = (8.0 * (v.log2() + 4.0)).round_ties_even().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub fn keep_for(quality: u32) -> usize {
    ((SEG as f64 * quality.clamp(1, 100) as f64 / 100.0).ceil() as usize).clamp(1, SEG)
}

fn pad(w: usize) -> usize {
    w.div_ceil(SEG) * SEG
}

/// (width, kind) of each part of a group: 0 luma sum, 1 luma difference, 2 chroma.
fn parts(width: usize, grey: bool) -> Vec<(usize, usize)> {
    if grey { vec![(width, 0), (width, 1)] } else { vec![(width, 0), (width, 1), (width / 2, 2), (width / 2, 2)] }
}

/// (groups, kind of each segment of a group).
pub fn layout(width: usize, height: usize, grey: bool) -> (usize, Vec<usize>) {
    let kinds = parts(width, grey).iter().flat_map(|&(w, k)| std::iter::repeat_n(k, pad(w) / SEG)).collect();
    (height.div_ceil(2), kinds)
}

/// Row groups (n_groups x n_seg * 32, values - 128) from the picture's planes: Y (w x h)
/// and Cb / Cr already resized to (max(1, w / 2) x n_groups), as analog._groups.
pub fn groups_from_planes(y: &[u8], cb: &[u8], cr: &[u8], w: usize, h: usize, grey: bool) -> Vec<f64> {
    let (ng, kinds) = layout(w, h, grey);
    let total = kinds.len() * SEG;
    let cw = (w / 2).max(1);
    let r2 = std::f64::consts::SQRT_2;
    let yv = |r: usize, x: usize| y[r.min(h - 1) * w + x] as f64 - 128.0; // odd height: the last row again
    let mut out = vec![0.0; ng * total];
    for g in 0..ng {
        let mut x0 = 0;
        for (pi, &(pw, _)) in parts(w, grey).iter().enumerate() {
            for x in 0..pad(pw) {
                let xc = x.min(pw.max(1) - 1); // padded: the last column repeated
                out[g * total + x0 + x] = match pi {
                    0 => (yv(2 * g, xc) + yv(2 * g + 1, xc)) / r2,
                    1 => (yv(2 * g, xc) - yv(2 * g + 1, xc)) / r2,
                    2 => cb[g * cw + xc] as f64 - 128.0,
                    _ => cr[g * cw + xc] as f64 - 128.0,
                };
            }
            x0 += pad(pw);
        }
    }
    out
}

/// Row groups of an RGB picture (analog._groups with this crate's colour conversion and
/// PIL's BOX resampling of the chroma).
pub fn image_to_groups(rgb: &[u8], w: usize, h: usize, grey: bool) -> Vec<f64> {
    let [y, cb, cr] = image::rgb_to_ycbcr(rgb, w, h);
    let ng = h.div_ceil(2);
    let cw = (w / 2).max(1);
    let (cbs, crs) = if grey {
        (vec![], vec![])
    } else {
        (image::resize(&cb, w, h, cw, ng, Filter::Box), image::resize(&cr, w, h, cw, ng, Filter::Box))
    };
    groups_from_planes(&y, &cbs, &crs, w, h, grey)
}

/// RGB bytes from row groups (analog._picture).
pub fn picture_from_groups(groups: &[f64], w: usize, h: usize, grey: bool) -> Vec<u8> {
    let (ng, kinds) = layout(w, h, grey);
    let total = kinds.len() * SEG;
    let r2 = std::f64::consts::SQRT_2;
    let to8 = |v: f64| (v + 128.0).round_ties_even().clamp(0.0, 255.0) as u8;
    let ps = parts(w, grey);
    let mut off = Vec::new();
    let mut acc = 0;
    for &(pw, _) in &ps {
        off.push(acc);
        acc += pad(pw);
    }
    let mut yp = vec![0u8; w * h];
    for r in 0..h {
        let g = r / 2;
        for x in 0..w {
            let (s, d) = (groups[g * total + off[0] + x], groups[g * total + off[1] + x]);
            yp[r * w + x] = to8(if r % 2 == 0 { (s + d) / r2 } else { (s - d) / r2 });
        }
    }
    if grey {
        return yp.iter().flat_map(|&v| [v, v, v]).collect();
    }
    let cw = w / 2;
    let plane = |o: usize| -> Vec<u8> {
        let mut small = Vec::with_capacity(ng * cw);
        for g in 0..ng {
            for x in 0..cw {
                small.push(to8(groups[g * total + o + x]));
            }
        }
        image::resize(&small, cw, ng, w, h, Filter::Bilinear)
    };
    image::ycbcr_to_rgb(&yp, &plane(off[2]), &plane(off[3]))
}

/// Groups of lost channels from the nearest good groups above and below (np.interp).
fn fill_groups(groups: &mut [f64], total: usize, bad: &[bool]) {
    let good: Vec<usize> = (0..bad.len()).filter(|&i| !bad[i]).collect();
    if good.len() == bad.len() || good.is_empty() {
        return;
    }
    for g in (0..bad.len()).filter(|&i| bad[i]) {
        let after = good.partition_point(|&q| q < g);
        for col in 0..total {
            groups[g * total + col] = if after == 0 {
                groups[good[0] * total + col]
            } else if after == good.len() {
                groups[good[after - 1] * total + col]
            } else {
                let (a, b) = (good[after - 1], good[after]);
                let (va, vb) = (groups[a * total + col], groups[b * total + col]);
                va + (vb - va) * (g - a) as f64 / (b - a) as f64
            };
        }
    }
}

fn strip(n_groups: usize) -> usize {
    n_groups.div_ceil(FRONTS)
}

fn slots(n_groups: usize) -> usize {
    strip(n_groups).div_ceil(N_CHANNELS / FRONTS)
}

/// Group sent by channel k in each slot (-1: none, padding).
pub fn channel_groups(k: usize, n_groups: usize) -> Vec<i64> {
    let per = N_CHANNELS / FRONTS;
    let st = strip(n_groups);
    (0..slots(n_groups)).map(|j| {
        let within = j * per + k / FRONTS;
        let g = (k % FRONTS) * st + within;
        if within < st && g < n_groups { g as i64 } else { -1 }
    }).collect()
}

fn reals_per_channel(w: usize, h: usize, grey: bool, keep: usize) -> usize {
    let (ng, kinds) = layout(w, h, grey);
    slots(ng) * kinds.len() * keep
}

/// Per channel: (symbol, data-cell column) of its cells, symbol by symbol.
fn cells(m: &OfdmModem, n_sym: usize) -> Vec<Vec<(usize, usize)>> {
    let nc = m.carriers.len();
    let mut out = vec![vec![]; N_CHANNELS];
    for s in (0..n_sym).filter(|&s| !is_training(s)) {
        let mut col = 0;
        for j in 0..nc {
            if !m.is_pilot(s, j) {
                out[j * N_CHANNELS / nc].push((s, col));
                col += 1;
            }
        }
    }
    out
}

/// cells() as a table (the receiver's, stability S5): per pilot phase (s % pilot_spacing),
/// per channel, the data-cell columns of that channel in a symbol. A channel's cells are
/// then (s, col) for every non-training s, col by col: the same order, without a list of
/// every cell of the body (16 bytes per cell, 70 MB for a 4-megapixel picture).
fn channel_cols(m: &OfdmModem) -> Vec<Vec<Vec<usize>>> {
    let nc = m.carriers.len();
    (0..m.profile.pilot_spacing).map(|r| {
        let mut out = vec![vec![]; N_CHANNELS];
        let mut col = 0;
        for j in 0..nc {
            if !m.is_pilot(r, j) {
                out[j * N_CHANNELS / nc].push(col);
                col += 1;
            }
        }
        out
    }).collect()
}

/// Cells per channel of a body of n_sym symbols, without building them.
fn cells_per_channel(m: &OfdmModem, n_sym: usize) -> Vec<usize> {
    let nc = m.carriers.len();
    let ps = m.profile.pilot_spacing;
    let per_res: Vec<Vec<usize>> = (0..ps).map(|r| {
        let mut c = vec![0; N_CHANNELS];
        (0..nc).filter(|&j| !m.is_pilot(r, j)).for_each(|j| c[j * N_CHANNELS / nc] += 1);
        c
    }).collect();
    let mut out = vec![0; N_CHANNELS];
    for s in (0..n_sym).filter(|&s| !is_training(s)) {
        for k in 0..N_CHANNELS {
            out[k] += per_res[s % ps][k];
        }
    }
    out
}

/// Body symbols (training included) so that every channel has room for need_reals;
/// None above 65535 (n_sym is 16 bits in the meta frame).
pub fn n_symbols(m: &OfdmModem, need_reals: usize) -> Option<usize> {
    let nd = n_data(m) as f64;
    let mut data_sym = (need_reals as f64 / (nd / N_CHANNELS as f64 * 2.0)).ceil() as usize + 1;
    loop {
        let n = data_sym + data_sym.div_ceil(TRAIN_EVERY - 1) + 1;
        if cells_per_channel(m, n).iter().min().unwrap() * 2 >= need_reals {
            return (n <= 65535).then_some(n);
        }
        data_sym += 1;
    }
}

/// SoftCast: g ~ lambda^-1/4, mean power g^2 lambda = 0.5 per real.
fn gains(lam: &[f64]) -> Vec<f64> {
    let g: Vec<f64> = lam.iter().map(|&l| l.max(1e-6).powf(-0.25)).collect();
    let mean = g.iter().zip(lam).map(|(g, l)| g * g * l).sum::<f64>() / g.len() as f64;
    let k = (0.5 / mean).sqrt();
    g.iter().map(|v| v * k).collect()
}

/// n_seg x keep variances of the segments (their kind's table, the first keep).
fn seg_lam(meta: &Meta, kinds: &[usize]) -> Vec<f64> {
    let t = lam_table(&meta.lam);
    kinds.iter().flat_map(|&k| t[k][..meta.keep as usize].to_vec()).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnalogError {
    TooLarge { width: usize, height: usize },
    TooManySymbols,
}

impl std::fmt::Display for AnalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            AnalogError::TooLarge { width, height } => {
                write!(f, "analog picture of {width} x {height} (at most {MAX_PIXELS} pixels)")
            }
            AnalogError::TooManySymbols => {
                write!(f, "analog picture needs more than 65535 symbols: make it smaller or send less detail")
            }
        }
    }
}

/// What encode gives: the meta frame, the body grid (n_sym x n_data data cells) and the
/// groups a receiver sees without noise (the preview).
pub struct Encoded {
    pub meta: Meta,
    pub grid: Vec<Complex64>,
    pub preview_groups: Vec<f64>,
}

/// analog.encode from the picture's row groups.
pub fn encode(groups: &[f64], w: usize, h: usize, grey: bool, quality: u32) -> Result<Encoded, AnalogError> {
    if w * h > MAX_PIXELS {
        return Err(AnalogError::TooLarge { width: w, height: h });
    }
    let m = modem();
    let keep = keep_for(quality);
    let (ng, kinds) = layout(w, h, grey);
    let ns = kinds.len();
    let c = dct_matrix();
    let mut coef = vec![0.0; ng * ns * SEG];
    for gs in 0..ng * ns {
        coef[gs * SEG..(gs + 1) * SEG].copy_from_slice(&dct(&groups[gs * SEG..(gs + 1) * SEG], &c));
    }
    let mut table = [[1.0; SEG]; 3];
    for (k, row) in table.iter_mut().enumerate() {
        let segs: Vec<usize> = (0..ns).filter(|&s| kinds[s] == k).collect();
        if segs.is_empty() {
            continue;
        }
        for (i, v) in row.iter_mut().enumerate() {
            let mut acc = 0.0;
            for g in 0..ng {
                for &s in &segs {
                    acc += coef[(g * ns + s) * SEG + i].powi(2);
                }
            }
            *v = acc / (ng * segs.len()) as f64;
        }
    }
    let n_sym = n_symbols(&m, reals_per_channel(w, h, grey, keep)).ok_or(AnalogError::TooManySymbols)?;
    let meta = Meta { grey, n_sym: n_sym as u16, keep: keep as u8, lam: lam_bytes(&table) };
    let lam = seg_lam(&meta, &kinds);
    let g = gains(&lam);
    let per = ns * keep;
    let mut vals = vec![0.0; ng * per];
    for gi in 0..ng {
        for s in 0..ns {
            for i in 0..keep {
                vals[gi * per + s * keep + i] = coef[(gi * ns + s) * SEG + i] * g[s * keep + i];
            }
        }
    }
    let nd = n_data(&m);
    let mut grid = vec![Complex64::new(0.0, 0.0); n_sym * nd];
    for s in (0..n_sym).filter(|&s| is_training(s)) {
        for col in 0..nd {
            let (re, im) = training_value(s, col);
            grid[s * nd + col] = Complex64::new(re, im);
        }
    }
    for (k, cl) in cells(&m, n_sym).iter().enumerate() {
        let mut stream = vec![0.0; 2 * cl.len()];
        for (j, &gi) in channel_groups(k, ng).iter().enumerate() {
            if gi >= 0 {
                let gi = gi as usize;
                stream[j * per..(j + 1) * per].copy_from_slice(&vals[gi * per..(gi + 1) * per]);
            }
        }
        for (q, &(s, col)) in cl.iter().enumerate() {
            grid[s * nd + col] = Complex64::new(stream[2 * q], stream[2 * q + 1]);
        }
    }
    let mut preview_groups = vec![0.0; ng * ns * SEG];
    for gs in 0..ng * ns {
        let mut kept = [0.0; SEG];
        kept[..keep].copy_from_slice(&coef[gs * SEG..gs * SEG + keep]);
        preview_groups[gs * SEG..(gs + 1) * SEG].copy_from_slice(&idct(&kept, &c));
    }
    Ok(Encoded { meta, grid, preview_groups })
}

/// One body block's data cells (nb x n_data) -> samples (AnalogOfdm.modulate_values):
/// the pilots restart in every block.
fn modulate_values(m: &OfdmModem, cells: &[Complex64], nb: usize) -> Vec<f64> {
    let nc = m.carriers.len();
    let mut grid = vec![Complex64::new(0.0, 0.0); nb * nc];
    let mut q = 0;
    for s in 0..nb {
        for j in 0..nc {
            grid[s * nc + j] = if m.is_pilot(s, j) {
                Complex64::new(OfdmModem::pilot_value(s, j), 0.0)
            } else {
                q += 1;
                cells[q - 1]
            };
        }
    }
    m.modulate_grid(&grid, nb)
}

/// analog.transmit from an encoded picture: the whole signal and its Layout.
pub fn transmit(enc: Encoded, w: usize, h: usize, image_id: u16) -> (Vec<f64>, Layout) {
    transmit_as(MODEM, enc, w, h, image_id)
}

/// The analog frame under a given modem id (the line scan, or a neural modem: jscc.rs),
/// whole: the stream below read to its end.
pub fn transmit_as(modem_name: &str, enc: Encoded, w: usize, h: usize, image_id: u16) -> (Vec<f64>, Layout) {
    let mut s = AnalogStream::new(modem_name, Arc::new(enc), w, h, image_id);
    let layout = s.layout();
    let sig = s.read(s.total_samples());
    (sig, layout)
}

/// The analog frame made while it is read (stability plan E5): the whole signal of a
/// 4-megapixel picture is ~5 min of audio, 110 MB as f64, and building it took a peak of
/// ~370 MB. This keeps the encoded picture (shared: the app keeps it too) and makes one
/// body block (48 OFDM symbols, ~1 s) at a time; the start (silence, preamble, header,
/// meta frame: ~2 s) is made up front. The samples are the ones the whole signal had:
/// each block was modulated on its own anyway (the pilots restart per block), and the
/// Doppler pilot is computed per sample from its index, with the same edge ramps.
pub struct AnalogStream {
    enc: Arc<Encoded>,
    m: OfdmModem,
    layout: Layout,
    /// body block lengths; `block` = the next one to make, `sym` = its first symbol
    blocks: Vec<usize>,
    block: usize,
    sym: usize,
    /// samples made and not yet read (before the pilot and the amplitude), from `pos`
    buf: Vec<f64>,
    pos: usize,
    tail_made: bool,
    /// index of the next sample read; the total
    at: usize,
    total: usize,
    /// the Doppler pilot's frequency, if this modem has one in its band
    pilot_hz: Option<f64>,
}

impl AnalogStream {
    pub fn new(modem_name: &str, enc: Arc<Encoded>, w: usize, h: usize, image_id: u16) -> AnalogStream {
        let m = modem();
        let layout = Layout { mode: LAYOUT_IMAGE, width: w as u16, height: h as u16, cols: 1, rows: 1 };
        let hd = Header { link: None, modem: modem_name.into(), fec: "ldpc".into(), depth: 1, n_blocks: 1, first_block: 0,
                          image_id, layout, total_blocks: 0, postamble: false, round: 0, rv: 0, carried: Default::default() };
        let kind = crate::receiver::header_kind(modem_name);
        let gap = (crate::tx::GAP_S * FS) as usize;
        let mut sig = vec![0.0; (crate::tx::LEAD_SILENCE_S * FS) as usize];
        sig.extend(crate::signals::preamble(kind != Kind::Robust));
        sig.extend(vec![0.0; gap]);
        sig.extend(crate::header::modulate(&hd, kind).expect("a valid analog header"));
        sig.extend(vec![0.0; gap]);
        sig.extend(crate::header::modulate_coded(&meta_coded(&enc.meta), kind));
        sig.extend(vec![0.0; gap]);
        let n_sym = enc.meta.n_sym as usize;
        let total = sig.len() + n_sym * m.profile.symbol() + (crate::tx::TAIL_SILENCE_S * FS) as usize;
        let pilot_hz = m.profile.notch_hz.map(|(n0, n1)| (n0 + n1) / 2.0)
            .filter(|&c| m.profile.band_hz.0 < c && c < m.profile.band_hz.1);
        AnalogStream { enc, m, layout, blocks: blocks(n_sym), block: 0, sym: 0, buf: sig, pos: 0, tail_made: false,
                       at: 0, total, pilot_hz }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn total_samples(&self) -> usize {
        self.total
    }

    /// The next piece of the signal into `buf`: a body block, then the tail. false: the end.
    fn refill(&mut self) -> bool {
        let nd = n_data(&self.m);
        if self.block < self.blocks.len() {
            let nb = self.blocks[self.block];
            self.buf = modulate_values(&self.m, &self.enc.grid[self.sym * nd..(self.sym + nb) * nd], nb);
            self.block += 1;
            self.sym += nb;
        } else if !self.tail_made {
            self.buf = vec![0.0; (crate::tx::TAIL_SILENCE_S * FS) as usize];
            self.tail_made = true;
        } else {
            return false;
        }
        self.pos = 0;
        true
    }

    /// Up to `max` samples; empty at the end.
    pub fn read(&mut self, max: usize) -> Vec<f64> {
        let mut out = Vec::with_capacity(max.min(self.total - self.at));
        while out.len() < max {
            if self.pos >= self.buf.len() && !self.refill() {
                break;
            }
            let k = (max - out.len()).min(self.buf.len() - self.pos);
            for &v in &self.buf[self.pos..self.pos + k] {
                let v = match self.pilot_hz {
                    Some(hz) => v + pilot_sample(self.at, self.total, hz),
                    None => v,
                };
                out.push(v * crate::tx::AMPLITUDE);
                self.at += 1;
            }
            self.pos += k;
        }
        out
    }
}

/// Sample `i` of signals::pilot(n, hz, PILOT_AMPLITUDE), the same arithmetic.
fn pilot_sample(i: usize, n: usize, hz: f64) -> f64 {
    let mut p = crate::signals::PILOT_AMPLITUDE * (2.0 * std::f64::consts::PI * hz * i as f64 / FS).cos();
    let r = (n / 2).min((0.02 * FS) as usize);
    let ramp = |j: usize| 0.5 - 0.5 * (std::f64::consts::PI * j as f64 / r.max(1) as f64).cos();
    if i < r {
        p *= ramp(i);
    } else if i >= n - r {
        p *= ramp(r - 1 - (i - (n - r)));
    }
    p
}

/// The picture's id from the meta frame and a 16 x 12 thumbnail. (The reference hashes
/// PIL's bicubic thumbnail; any deterministic one works: the id only has to be the same
/// for the same picture from the same sender.)
pub fn image_id(meta: &Meta, rgb: &[u8], w: usize, h: usize) -> u16 {
    let mut thumb = Vec::with_capacity(16 * 12 * 3);
    for c in 0..3 {
        let plane: Vec<u8> = (0..w * h).map(|i| rgb[3 * i + c]).collect();
        thumb.extend(image::resize(&plane, w, h, 16, 12, Filter::Box));
    }
    crate::packet::make_image_id(&[&meta.pack(), &thumb])
}

/// Seconds on air of everything but the body: silence, preamble, header, meta frame, gaps.
pub fn frame_seconds(modem_name: &str) -> f64 {
    let kind = crate::receiver::header_kind(modem_name);
    crate::tx::LEAD_SILENCE_S + crate::tx::TAIL_SILENCE_S + crate::receiver::sync_samples(kind) as f64 / FS
        + crate::header::n_samples_of(kind, FRAME_CODED) as f64 / FS + crate::tx::GAP_S
}

/// Seconds on air (analog.airtime); None if the picture is too large.
pub fn airtime(w: usize, h: usize, grey: bool, quality: u32) -> Option<f64> {
    let m = modem();
    let kind = crate::receiver::header_kind(MODEM);
    let n = n_symbols(&m, reals_per_channel(w, h, grey, keep_for(quality)))?;
    Some(crate::tx::LEAD_SILENCE_S + crate::tx::TAIL_SILENCE_S + crate::receiver::sync_samples(kind) as f64 / FS
         + crate::header::n_samples_of(kind, FRAME_CODED) as f64 / FS + crate::tx::GAP_S + (n * m.profile.symbol()) as f64 / FS)
}

// --- receiver ---------------------------------------------------------------------------

/// The meta frame after the header: (22 payload bytes or None, timing offset).
fn meta_decode(samples: &[f64], start: usize, df: f64, kind: Kind) -> (Option<Vec<u8>>, f64) {
    let Some(d) = crate::header::demodulate_coded(samples, start, df, kind, FRAME_CODED) else { return (None, 0.0) };
    let weak: Vec<usize> = (0..d.quality.len()).filter(|&i| d.quality[i] < 0.4).collect();
    for erasures in [Some(weak.as_slice()), None] {
        let Some((payload, _)) = rs::decode(&d.data, FRAME_PARITY, erasures) else { continue };
        let (body, crc) = (&payload[..FRAME_BYTES], &payload[FRAME_BYTES..FRAME_BYTES + 2]);
        if u16::from_be_bytes([crc[0], crc[1]]) == crc16_ccitt(body, 0xFFFF) {
            return (Some(body.to_vec()), d.timing_offset);
        }
    }
    (None, d.timing_offset)
}

fn expected_symbols(m: &OfdmModem, l: &Layout, meta: &Meta, modem_name: &str) -> Option<usize> {
    let (w, h) = (l.width as usize, l.height as usize);
    if w * h > MAX_PIXELS {
        return None;
    }
    if crate::jscc::is_neural(modem_name) {
        // a neural picture: its values decide (keep = 0, sides multiples of 16)
        // (at most 480p: a bigger one is invalid, no network ever runs on it)
        if meta.keep != crate::jscc::NEURAL_KEEP || !crate::jscc::size_ok(w, h) {
            return None;
        }
        return Some(crate::jscc::body_symbols(n_data(m), crate::jscc::n_values(modem_name, w, h)));
    }
    n_symbols(m, reals_per_channel(w, h, meta.grey, meta.keep as usize))
}

/// A received picture: its row groups, RGB bytes, the median channel SNR (dB).
#[derive(Debug, Clone)]
pub struct Picture {
    /// the received DCT groups (empty unless the receiver's keep_groups: for measurements)
    pub groups: Vec<f64>,
    pub rgb: Vec<u8>,
    pub snr_db: f64,
}

/// The analog picture after its header, decoded while the body arrives (analog.Receiver).
pub struct Receiver {
    pub header: Header,
    df: f64,
    kind: Kind,
    m: OfdmModem,
    nd: usize,
    data_start: i64,
    step_len: i64,
    pub meta: Option<Meta>,
    pub lost: bool,
    /// lost because it is a neural picture above 480p (jscc::size_ok)
    pub too_big: bool,
    pub finished: bool,
    pub result: Option<Picture>,
    /// A neural picture's decoder is left to the caller (the stream receiver runs it on
    /// its own thread): when finished, `result` has no RGB yet and `neural_input` holds the
    /// decoder's values and reliabilities (set_rgb puts the picture in).
    pub defer_neural: bool,
    pub neural_input: Option<(Vec<Complex64>, Vec<f64>)>,
    ratio: Option<f64>,
    z: Vec<Complex64>,
    h2: Vec<f64>,
    done_sym: usize,
    block: usize,
    shown_sym: usize,
    pos: i64,
    blocks: Vec<usize>,
    /// channel_cols: per pilot phase and channel, the data-cell columns
    chan_cols: Vec<Vec<Vec<usize>>>,
    /// Picture.groups filled (phonon-py's comparison with the reference); else empty: the
    /// final picture's copy of them was 50 MB for a 4-megapixel one, read by nobody
    pub keep_groups: bool,
}

/// Receiver::goes_on_after: the least correlation of the training symbols with what was sent. A
/// picture at -10 dB, which shows nothing, still has 0.3; another sound 0 +- 0.05.
const MIN_FIT: f64 = 0.15;
/// ... and the training symbols it needs (one is sent every 1.7 s).
const FIT_SYMBOLS: usize = 2;

impl Receiver {
    pub fn new(header: Header, data_start: i64, df: f64) -> Receiver {
        let kind = crate::receiver::header_kind(&header.modem);
        let m = modem();
        let nd = n_data(&m);
        let step_len = crate::header::n_samples_of(kind, FRAME_CODED) as i64 + (crate::tx::GAP_S * FS) as i64;
        Receiver { header, df, kind, m, nd, data_start, step_len, meta: None, lost: false, too_big: false,
                   finished: false, result: None, defer_neural: false, neural_input: None, ratio: None, z: vec![], h2: vec![], done_sym: 0, block: 0, shown_sym: 0, pos: 0,
                   blocks: vec![], chan_cols: vec![], keep_groups: false }
    }

    /// The first sample (index into the samples given to step) this receiver still reads:
    /// the meta frame's start until it is read, then the next body symbol's. None: it
    /// reads no more (finished or lost). The stream receiver drops the audio before it.
    pub fn needed_from(&self) -> Option<i64> {
        if self.lost || self.finished {
            None
        } else if self.meta.is_none() {
            Some(self.data_start)
        } else {
            Some(self.pos)
        }
    }

    /// The samples given to step lost their first k (the buffer was trimmed): every
    /// position moves k back.
    pub fn shift(&mut self, k: i64) {
        self.data_start -= k;
        self.pos -= k;
    }

    /// The body symbols whose audio is there: all, or up to 2 symbols before its end (drift, timing
    /// steps; div_euclid: rounds toward minus infinity).
    fn available(&self, n_samples: usize) -> usize {
        let (sym, n_sym) = (self.m.profile.symbol() as i64, self.meta.as_ref().map_or(0, |m| m.n_sym as usize));
        if self.pos + (n_sym - self.done_sym) as i64 * sym + 2 * sym <= n_samples as i64 {
            n_sym // the body is all here
        } else {
            n_sym.min(self.done_sym + ((n_samples as i64 - self.pos).div_euclid(sym) - 2).max(0) as usize)
        }
    }

    /// Whether the picture's signal goes on after `from` (an index into the samples given to step), by
    /// the training symbols sent since: their values are known (PROTOCOL 12), so how much they
    /// correlate with what came says whether it is this picture, whatever else sounds. None: too few
    /// of them yet.
    pub fn goes_on_after(&self, samples: &[f64], from: i64) -> Option<bool> {
        let sym = self.m.profile.symbol() as i64;
        let part = self.available(samples.len()) - self.done_sym; // (of the block not finished yet)
        let (z, h2) = if part >= 4 { self.values(samples, self.pos, part, self.ratio).map(|v| (v.0, v.1))? } else { (vec![], vec![]) };
        let first = (self.done_sym as i64 + (from - self.pos + sym - 1).div_euclid(sym)).max(0) as usize;
        let (mut both, mut got, mut sent, mut n) = (0.0, 0.0, 0.0, 0);
        for s in (first..self.done_sym + z.len() / self.nd).filter(|&s| is_training(s)) {
            for c in 0..self.nd {
                let (re, im) = training_value(s, c);
                let i = s * self.nd + c;
                let (v, w) = if s < self.done_sym { (self.z[i], self.h2[i]) } else { (z[i - self.z.len()], h2[i - self.z.len()]) };
                // (weighted by the channel's power: z = received / channel)
                both += (v.re * re + v.im * im) * w;
                got += v.norm_sqr() * w;
                sent += (re * re + im * im) * w;
            }
            n += 1;
        }
        // (silence: 0 or no number at all, so not "goes on")
        (n >= FIT_SYMBOLS).then(|| both / (got * sent).sqrt() >= MIN_FIT)
    }

    fn values(&self, samples: &[f64], pos: i64, nb: usize, ratio: Option<f64>)
              -> Option<(Vec<Complex64>, Vec<f64>, f64)> {
        if pos < 0 {
            return None;
        }
        let n_bytes = nb * self.nd * 2 / 8;
        self.m.demodulate_values(samples, pos as usize, n_bytes, self.df, ratio).ok()
    }

    /// The clock that gives the smallest error on the first block's training symbols: a
    /// 10 ppm grid, then +-5 ppm around the best in 2.5 ppm steps (analog._clock).
    fn clock(&self, samples: &[f64], nb: usize) -> f64 {
        let err = |ppm: f64| -> f64 {
            let Some((z, _, _)) = self.values(samples, self.pos, nb, Some(1.0 / (1.0 + ppm * 1e-6))) else {
                return f64::INFINITY;
            };
            let (mut acc, mut n) = (0.0, 0usize);
            for s in (0..nb).filter(|&s| is_training(s)) {
                for c in 0..self.nd {
                    let (re, im) = training_value(s, c);
                    acc += (z[s * self.nd + c] - Complex64::new(re, im)).norm_sqr();
                    n += 1;
                }
            }
            acc / n as f64
        };
        // the first minimum in the reference's dict order wins a tie
        let mut best = (f64::INFINITY, -120.0);
        for i in -12..=12 {
            let p = 10.0 * i as f64;
            let e = err(p);
            if e < best.0 {
                best = (e, p);
            }
        }
        let b = best.1;
        let mut fine = (f64::INFINITY, b);
        for p in [b - 5.0, b - 2.5, b + 2.5, b + 5.0] {
            let e = err(p);
            if e < fine.0 {
                fine = (e, p);
            }
        }
        if best.0 < fine.0 {
            fine = best;
        }
        1.0 / (1.0 + fine.1 * 1e-6)
    }

    /// Feed the recording so far; Some(picture) when enough new audio came (partial) or
    /// when the body is complete (then `finished` and `result`).
    pub fn step(&mut self, samples: &[f64]) -> Option<Picture> {
        if self.lost || self.finished {
            return None;
        }
        let sym = self.m.profile.symbol() as i64;
        if self.meta.is_none() {
            if self.data_start < 0 || self.data_start + self.step_len > samples.len() as i64 {
                return None;
            }
            let (raw, timing) = meta_decode(samples, self.data_start as usize, self.df, self.kind);
            let meta = raw.and_then(|r| Meta::unpack(&r));
            // n_sym follows from the picture size, grey and keep: one that disagrees is garbage
            let neural = crate::jscc::is_neural(&self.header.modem);
            let ok = meta.as_ref().is_some_and(|mt| {
                (neural || (1..=SEG as u8).contains(&mt.keep))
                    && expected_symbols(&self.m, &self.header.layout, mt, &self.header.modem) == Some(mt.n_sym as usize)
            });
            if !ok {
                self.lost = true;
                let (w, h) = (self.header.layout.width as usize, self.header.layout.height as usize);
                self.too_big = neural && !crate::jscc::size_ok(w, h);
                return None;
            }
            let mt = meta.unwrap();
            self.pos = self.data_start + self.step_len + timing.clamp(-48.0, 48.0).round_ties_even() as i64;
            self.blocks = blocks(mt.n_sym as usize);
            self.chan_cols = channel_cols(&self.m);
            // the whole body's values, allocated once (growing by doubling would hold up to
            // twice that; the shown pictures append their tail here for a moment)
            self.z.reserve_exact(mt.n_sym as usize * self.nd);
            self.h2.reserve_exact(mt.n_sym as usize * self.nd);
            self.meta = Some(mt);
        }
        let n_sym = self.meta.as_ref().unwrap().n_sym as usize;
        let avail = self.available(samples.len());
        if self.ratio.is_none() {
            let nc = self.blocks[0].min(CLOCK_SYMBOLS);
            if avail < nc {
                return None;
            }
            self.ratio = Some(self.clock(samples, nc));
        }
        while self.block < self.blocks.len() && self.done_sym + self.blocks[self.block] <= avail {
            let nb = self.blocks[self.block];
            let (z, h2, t) = self.values(samples, self.pos, nb, self.ratio)?;
            self.z.extend(z);
            self.h2.extend(h2);
            self.pos += nb as i64 * sym + t.clamp(-48.0, 48.0).round_ties_even() as i64;
            self.done_sym += nb;
            self.block += 1;
        }
        if self.done_sym == n_sym {
            self.finished = true;
            if self.defer_neural && crate::jscc::is_neural(&self.header.modem) {
                let (vals, rel, snr_db) = self.neural_values(&self.z, &self.h2, n_sym);
                self.neural_input = Some((vals, rel));
                let p = Picture { groups: vec![], rgb: vec![], snr_db };
                self.result = Some(p.clone());
                return Some(p);
            }
            let p = self.picture(&self.z, &self.h2, n_sym);
            self.result = Some(p.clone());
            return Some(p);
        }
        if crate::jscc::is_neural(&self.header.modem) || avail - self.shown_sym < PROGRESS_SYMBOLS.max(n_sym / MAX_SHOWN) {
            return None; // neural: the picture at the end only
        }
        // the symbols after the last whole block join the shown picture: appended to the
        // values for this picture only and cut off after it (a copy of all the values per
        // shown picture was 72 MB for a 4-megapixel one: stability, analog receiver)
        let done_len = self.z.len();
        let mut extra = avail - self.done_sym;
        if extra >= 4 {
            match self.values(samples, self.pos, extra, self.ratio) {
                Some((pz, ph, _)) => {
                    self.z.extend(pz);
                    self.h2.extend(ph);
                }
                None => extra = 0,
            }
        } else {
            extra = 0;
        }
        let n = self.done_sym + extra;
        let shown = (n > 0).then(|| self.picture(&self.z, &self.h2, n));
        self.z.truncate(done_len);
        self.h2.truncate(done_len);
        if shown.is_some() {
            self.shown_sym = avail;
        }
        shown
    }

    /// The picture from the first n body symbols (not received yet: grey).
    fn picture(&self, z: &[Complex64], h2: &[f64], n: usize) -> Picture {
        if crate::jscc::is_neural(&self.header.modem) {
            return self.neural_picture(z, h2, n);
        }
        let meta = self.meta.as_ref().unwrap();
        let (w, h) = (self.header.layout.width as usize, self.header.layout.height as usize);
        let (ng, kinds) = layout(w, h, meta.grey);
        let ns = kinds.len();
        let nd = self.nd;
        let nc = self.m.carriers.len();
        let ps = self.m.profile.pilot_spacing;
        // the data carrier of each data cell, per pilot phase
        let car_of: Vec<Vec<usize>> = (0..ps).map(|r| (0..nc).filter(|&j| !self.m.is_pilot(r, j)).collect()).collect();
        // noise per carrier from the training symbols (x |H|^2), averaged over +-4 carriers
        let (mut acc, mut cnt) = (vec![0.0; nc], vec![0.0; nc]);
        for s in (0..n).filter(|&s| is_training(s)) {
            for (c, &j) in car_of[s % ps].iter().enumerate() {
                let (re, im) = training_value(s, c);
                acc[j] += (z[s * nd + c] - Complex64::new(re, im)).norm_sqr() * h2[s * nd + c];
                cnt[j] += 1.0;
            }
        }
        let conv9 = |v: &[f64]| -> Vec<f64> {
            (0..nc).map(|i| (i.saturating_sub(4)..(i + 5).min(nc)).map(|q| v[q]).sum()).collect()
        };
        let (a9, c9) = (conv9(&acc), conv9(&cnt));
        let n0: Vec<f64> = a9.iter().zip(&c9).map(|(a, c)| a / c.max(1.0)).collect();
        let keep = meta.keep as usize;
        let lam = seg_lam(meta, &kinds);
        let g = gains(&lam);
        let gl: Vec<f64> = g.iter().zip(&lam).map(|(g, l)| g * l).collect();
        let per = ns * keep;
        let need = slots(ng) * per;
        let mut coef = vec![0.0; ng * ns * SEG];
        let mut bad = vec![false; ng];
        let mut snrs = Vec::new();
        for k in 0..N_CHANNELS {
            // this channel's cells of the first n symbols (as cells() lists them)
            let cl: Vec<(usize, usize)> = (0..n).filter(|&s| !is_training(s))
                .flat_map(|s| self.chan_cols[s % ps][k].iter().map(move |&c| (s, c))).collect();
            if cl.is_empty() {
                continue;
            }
            let sc: Vec<f64> = cl.iter().map(|&(s, c)| n0[car_of[s % ps][c]] / h2[s * nd + c].max(1e-12) / 2.0).collect();
            let got = (2 * cl.len()).min(need);
            let mut y = vec![0.0; need];
            let mut nv = vec![f64::INFINITY; need]; // not received: the LLSE gives 0
            for i in 0..got {
                let (s, c) = cl[i / 2];
                let v = z[s * nd + c];
                y[i] = if i % 2 == 0 { v.re } else { v.im };
                nv[i] = sc[i / 2];
            }
            let snr = 10.0 * (0.5 / median(&sc).max(1e-12)).log10();
            snrs.push(snr);
            for (j, &gi) in channel_groups(k, ng).iter().enumerate() {
                if gi < 0 {
                    continue;
                }
                let gi = gi as usize;
                for t in 0..per {
                    let q = j * per + t;
                    let (s, i) = (t / keep, t % keep);
                    coef[(gi * ns + s) * SEG + i] = gl[t] / (g[t] * gl[t] + nv[q]) * y[q];
                }
                if snr < MIN_CHANNEL_SNR_DB {
                    bad[gi] = true;
                }
            }
        }
        let c = dct_matrix();
        // the coefficients become the groups, segment by segment, in place (a second array
        // as big was 48 MB for a 4-megapixel picture)
        let mut groups = coef;
        for gs in 0..ng * ns {
            let seg = idct(&groups[gs * SEG..(gs + 1) * SEG], &c);
            groups[gs * SEG..(gs + 1) * SEG].copy_from_slice(&seg);
        }
        fill_groups(&mut groups, ns * SEG, &bad);
        let rgb = picture_from_groups(&groups, w, h, meta.grey);
        let snr_db = if snrs.is_empty() { f64::NAN } else { median(&snrs) };
        Picture { groups: if self.keep_groups { groups } else { Vec::new() }, rgb, snr_db }
    }

    /// A neural picture (jscc.received_values + the decoder): the data cells' values and
    /// their reliability |H|^2 / noise (noise per carrier from the training symbols, +-4
    /// carriers), the median SNR of those.
    fn neural_picture(&self, z: &[Complex64], h2: &[f64], n: usize) -> Picture {
        let (vals, rel, snr_db) = self.neural_values(z, h2, n);
        let (w, h) = (self.header.layout.width as usize, self.header.layout.height as usize);
        let rgb = crate::jscc::picture(&self.header.modem, w, h, &vals, &rel);
        Picture { groups: vec![], rgb, snr_db }
    }

    /// The deferred decoder's picture (defer_neural): RGB bytes of the picture's size.
    pub fn set_rgb(&mut self, rgb: Vec<u8>) {
        if let Some(p) = self.result.as_mut() {
            p.rgb = rgb;
        }
    }

    /// A neural picture's decoder input: (values, reliabilities, median SNR dB).
    fn neural_values(&self, z: &[Complex64], h2: &[f64], n: usize) -> (Vec<Complex64>, Vec<f64>, f64) {
        let nd = self.nd;
        let nc = self.m.carriers.len();
        let ps = self.m.profile.pilot_spacing;
        let car_of: Vec<Vec<usize>> = (0..ps).map(|r| (0..nc).filter(|&j| !self.m.is_pilot(r, j)).collect()).collect();
        let (mut acc, mut cnt) = (vec![0.0; nc], vec![0.0; nc]);
        for s in (0..n).filter(|&s| is_training(s)) {
            for (c, &j) in car_of[s % ps].iter().enumerate() {
                let (re, im) = training_value(s, c);
                acc[j] += (z[s * nd + c] - Complex64::new(re, im)).norm_sqr() * h2[s * nd + c];
                cnt[j] += 1.0;
            }
        }
        let conv9 = |v: &[f64]| -> Vec<f64> {
            (0..nc).map(|i| (i.saturating_sub(4)..(i + 5).min(nc)).map(|q| v[q]).sum()).collect()
        };
        let (a9, c9) = (conv9(&acc), conv9(&cnt));
        let n0: Vec<f64> = a9.iter().zip(&c9).map(|(a, c)| a / c.max(1.0)).collect();
        let (mut vals, mut rel) = (Vec::new(), Vec::new());
        for s in (0..n).filter(|&s| !is_training(s)) {
            for (c, &j) in car_of[s % ps].iter().enumerate() {
                let var = n0[j] / h2[s * nd + c].max(1e-12);
                vals.push(z[s * nd + c]);
                rel.push(1.0 / var.max(1e-6));
            }
        }
        let snr_db = median(&rel.iter().map(|r| 10.0 * r.log10()).collect::<Vec<_>>());
        (vals, rel, snr_db)
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;

    /// The whole-signal transmitter as it was before E5 (kept here to compare with).
    fn transmit_whole(modem_name: &str, enc: &Encoded, w: usize, h: usize, image_id: u16) -> Vec<f64> {
        let m = modem();
        let nd = n_data(&m);
        let layout = Layout { mode: LAYOUT_IMAGE, width: w as u16, height: h as u16, cols: 1, rows: 1 };
        let hd = Header { link: None, modem: modem_name.into(), fec: "ldpc".into(), depth: 1, n_blocks: 1, first_block: 0,
                          image_id, layout, total_blocks: 0, postamble: false, round: 0, rv: 0, carried: Default::default() };
        let kind = crate::receiver::header_kind(modem_name);
        let gap = (crate::tx::GAP_S * FS) as usize;
        let mut sig = vec![0.0; (crate::tx::LEAD_SILENCE_S * FS) as usize];
        sig.extend(crate::signals::preamble(kind != Kind::Robust));
        sig.extend(vec![0.0; gap]);
        sig.extend(crate::header::modulate(&hd, kind).expect("a valid analog header"));
        sig.extend(vec![0.0; gap]);
        sig.extend(crate::header::modulate_coded(&meta_coded(&enc.meta), kind));
        sig.extend(vec![0.0; gap]);
        let mut s0 = 0;
        for nb in blocks(enc.meta.n_sym as usize) {
            sig.extend(modulate_values(&m, &enc.grid[s0 * nd..(s0 + nb) * nd], nb));
            s0 += nb;
        }
        sig.extend(vec![0.0; (crate::tx::TAIL_SILENCE_S * FS) as usize]);
        if let Some((n0, n1)) = m.profile.notch_hz {
            let c = (n0 + n1) / 2.0;
            if m.profile.band_hz.0 < c && c < m.profile.band_hz.1 {
                let p = crate::signals::pilot(sig.len(), c, crate::signals::PILOT_AMPLITUDE);
                sig.iter_mut().zip(p).for_each(|(v, q)| *v += q);
            }
        }
        sig.iter_mut().for_each(|v| *v *= crate::tx::AMPLITUDE);
        sig
    }

    fn picture(w: usize, h: usize) -> Vec<u8> {
        (0..w * h * 3).map(|i| ((i * 37 + i / 7 * 11) % 251) as u8).collect()
    }

    #[test]
    fn streamed_equals_whole() {
        for (w, h, grey, q) in [(64, 48, false, 100), (33, 17, true, 37), (160, 120, false, 50), (47, 90, true, 1)] {
            let rgb = picture(w, h);
            let enc = encode(&image_to_groups(&rgb, w, h, grey), w, h, grey, q).unwrap();
            let id = image_id(&enc.meta, &rgb, w, h);
            let whole = transmit_whole(MODEM, &enc, w, h, id);
            let enc = Arc::new(enc);
            // read in odd pieces: a piece ends inside a block, across blocks, at the end
            let mut s = AnalogStream::new(MODEM, enc.clone(), w, h, id);
            assert_eq!(s.total_samples(), whole.len(), "{w}x{h}");
            let mut got = vec![];
            for k in [1usize, 4799, 48000, 7, 100_000].iter().cycle() {
                let c = s.read(*k);
                if c.is_empty() {
                    break;
                }
                got.extend(c);
            }
            assert_eq!(got.len(), whole.len(), "{w}x{h}");
            assert!(got.iter().zip(&whole).all(|(a, b)| a.to_bits() == b.to_bits()), "{w}x{h} grey {grey} q {q}");
            drop(s);
            // and transmit (the stream read at once) for the same picture
            let enc = Arc::try_unwrap(enc).ok().expect("one owner left");
            let (sig, _) = transmit(enc, w, h, id);
            assert!(sig.iter().zip(&whole).all(|(a, b)| a.to_bits() == b.to_bits()) && sig.len() == whole.len());
        }
    }
}
