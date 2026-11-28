//! The transmitter (python/imgsound/pipeline.py: default_fec / repair / depth, schedule,
//! object_repairs, _parts, _more_part, _build_part_blocks, transmit_objects, lead_in_tone,
//! air_pilot, _fm_emphasis_compensation): a picture's objects -> the audio on air.
//! CORE.md 11, stage 4. Every rule and its reason is in the reference's docstrings; the
//! signal is the reference's to float rounding (python/tests/test_core.py).

use std::f64::consts::PI;

use crate::header::{self, Header, Kind, Layout};
use crate::interleave::interleave;
use crate::packet::{self, MAX_ESI, MAX_K};
use crate::receiver::{header_kind, is_ultra, n_objects, sync_samples};
use crate::segment::RxModem;
use crate::signals::{self, fsk_modulate};
use crate::{fountain, ldpc, ofdm, rs};

pub const LEAD_SILENCE_S: f64 = 0.3;
pub const TAIL_SILENCE_S: f64 = 0.3;
pub const GAP_S: f64 = 0.02;
pub const AMPLITUDE: f64 = 0.5;
pub const PREVIEW_REPAIR_FRACTION: f64 = 1.0;
pub const PREVIEW_MIN_REPAIR: f64 = 3.0;
pub const MORE_FRACTION: f64 = 0.3;
pub const LEAD_IN_HZ: f64 = 1500.0;
pub const LEAD_IN_AMPLITUDE: f64 = 0.5;
pub const FM_EMPHASIS_TAU_S: f64 = 750e-6;
const EMPHASIS_UPPER_HZ: f64 = 12000.0;
pub const DEPTH_STEPS: [usize; 9] = [4, 6, 8, 12, 16, 24, 32, 48, 64];
const SR: f64 = 48000.0;
const LAYOUT_PREVIEW: u8 = 2;
const LAYOUT_FILE: u8 = 3;

/// pipeline.MORE_ROBUST: the modem of a hybrid picture's preview part.
pub fn more_robust(base: &str) -> &str {
    match base {
        "narrow-16qam" => "narrow-qpsk", "narrow-qpsk" => "narrow-bpsk", "narrow-bpsk" => "fsk4",
        "fsk4" => "fsk4",
        "room-16qam" => "room-qpsk", "room-qpsk" => "room-bpsk", "room-bpsk" => "room-bpsk",
        "air-16qam" => "air-qpsk", "air-qpsk" => "air-bpsk", "air-bpsk" => "air-bpsk",
        "air-64qam" => "air-16qam", "air-256qam" => "air-64qam", "air-1024qam" => "air-256qam",
        "air-4096qam" => "air-1024qam", "air-1024qam-lo64" => "air-256qam",
        "ultra-256qam" => "ultra-64qam", "ultra-64qam" => "ultra-16qam", "ultra-16qam" => "ultra-qpsk",
        "ultra-qpsk" => "ultra-bpsk", "ultra-bpsk" => "ultra-bpsk",
        other => other,
    }
}

fn base_of(modem: &str) -> &str {
    modem.split_once('@').map_or(modem, |(b, _)| b)
}

fn base_modulation(base: &str) -> &str {
    if let Some((_, m, _, _)) = ofdm::uneven(base) {
        return m;
    }
    base.split_once('-').map_or(base, |(_, m)| m)
}

fn dense(base: &str) -> bool {
    matches!(base_modulation(base), "16qam" | "64qam" | "256qam" | "1024qam" | "4096qam")
}

pub fn default_fec(modem: &str) -> &'static str {
    let base = base_of(modem);
    if base == "fsk4" {
        "ldpc"
    } else if dense(base) {
        "ldpc23"
    } else {
        "ldpc12"
    }
}

pub fn default_repair(modem: &str) -> f64 {
    let base = base_of(modem);
    if base.starts_with("air") || base.starts_with("ultra") { 0.2 } else { 0.1 }
}

/// modem.supports_band: a digital OFDM modem other than ultra.
fn supports_band(base: &str) -> bool {
    match base.split_once('-') {
        Some((p, m)) => ofdm::profile(p).is_some() && p != "ultra" && ofdm::modulation(m).is_some(),
        None => false,
    }
}

/// The transmission settings (pipeline.ProtocolParams on the TX side).
#[derive(Debug, Clone, PartialEq)]
pub struct TxParams {
    pub modem: String,
    pub fec: String,
    pub rs_parity: u8,
    pub depth: usize,
    pub repair_fraction: f64,
    pub fm_emphasis_comp: bool,
    pub robust_preview: bool,
    pub sequential: bool,
    /// None = auto (postamble_kind), Some(true) = always, Some(false) = never
    pub postamble: Option<bool>,
    pub lead_in_s: f64,
}

impl TxParams {
    /// With the defaults by modem for what is None / 0 (ProtocolParams.__post_init__).
    pub fn new(modem: &str, fec: Option<&str>, rs_parity: u8, depth: Option<usize>, repair: Option<f64>) -> Option<TxParams> {
        RxModem::by_name(modem)?;
        let fec = fec.unwrap_or_else(|| default_fec(modem)).to_string();
        let mut p = TxParams {
            modem: modem.to_string(), fec, rs_parity, depth: 4, repair_fraction: repair.unwrap_or_else(|| default_repair(modem)),
            fm_emphasis_comp: false, robust_preview: true, sequential: true, postamble: None, lead_in_s: 0.0,
        };
        p.depth = match depth {
            Some(d) if d > 0 => d,
            _ => p.default_depth(),
        };
        Some(p)
    }

    pub fn modem_obj(&self) -> RxModem {
        RxModem::by_name(&self.modem).expect("checked in new()")
    }

    pub fn ldpc_k(&self) -> Option<usize> {
        ldpc::k_of(&self.fec)
    }

    pub fn packet_size(&self) -> usize {
        match self.ldpc_k() {
            Some(k) => k / 8,
            None => ldpc::CODEWORD_BYTES - self.rs_parity as usize,
        }
    }

    pub fn symbol_size(&self) -> usize {
        packet::data_size(self.packet_size())
    }

    pub fn block_bytes(&self) -> usize {
        self.depth * ldpc::CODEWORD_BYTES
    }

    pub fn block_samples(&self) -> usize {
        self.modem_obj().samples_for_bytes(self.block_bytes())
    }

    pub fn blocks_per_segment(&self) -> usize {
        let b = self.block_samples() as i64;
        let interval = 30_000 * SR as i64 / 1000;
        ((2 * interval + b) / (2 * b)).clamp(1, 255) as usize
    }

    pub fn header_kind(&self) -> Kind {
        header_kind(&self.modem)
    }

    /// pipeline.default_depth.
    fn default_depth(&self) -> usize {
        let RxModem::Ofdm(m) = self.modem_obj() else { return 4 };
        let need = m.profile.min_block_symbols;
        if need == 0 {
            return 4;
        }
        for d in DEPTH_STEPS {
            let p = TxParams { depth: d, ..self.clone() };
            if p.block_samples() >= need * m.profile.symbol() {
                return d;
            }
        }
        *DEPTH_STEPS.last().unwrap()
    }

    /// ProtocolParams.postamble_kind: the postamble's header kind, or None.
    pub fn postamble_kind(&self, n_segments: usize) -> Option<Kind> {
        if self.postamble == Some(false) {
            return None;
        }
        if n_segments <= 1 {
            return Some(self.header_kind());
        }
        if let Ok((_, Some((lo, hi)))) = header::split_band(&self.modem) {
            if !(lo <= crate::receiver::FAST_HEADER_BAND_HZ.0 && hi >= crate::receiver::FAST_HEADER_BAND_HZ.1) {
                return if self.postamble.is_none() { None } else { Some(Kind::Robust) };
            }
        }
        Some(if self.header_kind() == Kind::Air { Kind::Air } else { Kind::Fast })
    }

    /// ProtocolParams.airtime_for_blocks: seconds on air for a transmission (last = false:
    /// a part that is not the last one, no postamble) of n_blocks blocks.
    pub fn airtime_for_blocks(&self, n_blocks: usize, last: bool) -> f64 {
        let n_segments = n_blocks.div_ceil(self.blocks_per_segment());
        let kind = if last { self.postamble_kind(n_segments) } else { None };
        let lead = self.lead_in_samples() + if self.lead_in_s != 0.0 { (GAP_S * SR) as usize } else { 0 };
        LEAD_SILENCE_S + TAIL_SILENCE_S + lead as f64 / SR
            + n_segments as f64 * sync_samples(self.header_kind()) as f64 / SR
            + kind.map_or(0.0, |k| sync_samples(k) as f64 / SR)
            + (n_blocks * self.block_samples()) as f64 / SR
    }

    /// ProtocolParams.label: "air-16qam, LDPC(1024,684), D=24, +10% repair".
    pub fn label(&self) -> String {
        let (fec, erasures) = match self.ldpc_k() {
            Some(k) => (format!("LDPC({},{k})", ldpc::N), ""),
            None if self.rs_parity > 0 => (format!("RS(255,{})", self.packet_size()), " +erasures"),
            None => ("no FEC".to_string(), ""),
        };
        let repair = if self.repair_fraction != 0.0 { format!(", +{:.0}% repair", self.repair_fraction * 100.0) } else { String::new() };
        format!("{}, {fec}, D={}{erasures}{repair}", self.modem, self.depth)
    }

    pub fn lead_in_samples(&self) -> usize {
        if self.lead_in_s != 0.0 { (self.lead_in_s * 1000.0).round_ties_even() as usize * SR as usize / 1000 } else { 0 }
    }

    fn fec_encode(&self, packet: &[u8]) -> Vec<u8> {
        match self.ldpc_k() {
            Some(k) => ldpc::code(k).unwrap().encode(packet).expect("a packet of the code's size"),
            None => rs::encode(packet, self.rs_parity as usize).expect("a packet of the code's size"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TxError {
    TooManySymbols { obj: usize, size: usize, k: usize },
    EsiOverflow,
    NotForUltra(&'static str),
    BadModem(String),
}

impl std::fmt::Display for TxError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            TxError::TooManySymbols { obj, size, k } => write!(
                f, "object {obj} of {size} bytes needs {k} fountain symbols (at most {MAX_K}): send it as tiles, \
                    at a lower quality, or as a file"),
            TxError::EsiOverflow => write!(f, "Object too large for 16-bit symbol IDs"),
            TxError::NotForUltra(w) => write!(f, "{w}"),
            TxError::BadModem(m) => write!(f, "unknown modem {m:?}"),
        }
    }
}

/// pipeline.schedule: the (object, esi) order on air.
pub fn schedule(sizes: &[usize], repairs: &[f64], p: &TxParams, first_esi: Option<&[usize]>,
                n_packets: Option<&[usize]>, rank: Option<&[usize]>) -> Result<Vec<(usize, usize)>, TxError> {
    // sort key: (rank, i) for sequential sending, else (-1, (i + 0.5) / n); then object, esi
    let mut entries: Vec<((i64, f64), usize, usize)> = Vec::new();
    let mut counts = Vec::new();
    for (o, (&size, &r)) in sizes.iter().zip(repairs).enumerate() {
        let k = packet::n_source(size, p.packet_size());
        if k > MAX_K {
            return Err(TxError::TooManySymbols { obj: o, size, k });
        }
        let n = match n_packets {
            None => k + (k as f64 * r).ceil() as usize,
            Some(np) => np[o],
        };
        let e0 = first_esi.map_or(0, |f| f[o]);
        counts.push(e0 + n);
        match rank {
            Some(rk) if p.sequential => entries.extend((0..n).map(|i| ((rk[o] as i64, i as f64), o, e0 + i))),
            _ => entries.extend((0..n).map(|i| ((-1, (i as f64 + 0.5) / n as f64), o, e0 + i))),
        }
    }
    entries.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut order: Vec<(usize, usize)> = entries.into_iter().map(|(_, o, e)| (o, e)).collect();
    let big = (0..sizes.len()).fold(0, |b, i| if sizes[i] > sizes[b] { i } else { b }); // first max
    while order.len() % p.depth != 0 {
        order.push((big, counts[big]));
        counts[big] += 1;
    }
    if counts.iter().max().copied().unwrap_or(0) as i64 - 1 > MAX_ESI as i64 {
        return Err(TxError::EsiOverflow);
    }
    Ok(order)
}

/// Layout.send_order: preview first, then tiles by distance from the centre (strips top
/// down, a file in order).
pub fn send_order(l: &Layout) -> Vec<usize> {
    let n = n_objects(l);
    if l.mode == LAYOUT_FILE {
        return (0..n).collect();
    }
    let first = usize::from(l.mode == LAYOUT_PREVIEW);
    let n_tiles = l.cols as usize * l.rows as usize;
    if l.cols == 1 && l.rows > 1 {
        return (0..first).chain((0..n_tiles).map(|i| first + i)).collect();
    }
    let (w, h, c, r) = (l.width as i64, l.height as i64, l.cols as i64, l.rows as i64);
    let xs: Vec<i64> = (0..=c).map(|i| (2 * i * w + c) / (2 * c)).collect();
    let ys: Vec<i64> = (0..=r).map(|j| (2 * j * h + r) / (2 * r)).collect();
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let mut dist = Vec::new();
    for j in 0..r as usize {
        for i in 0..c as usize {
            let (mx, my) = ((xs[i] + xs[i + 1]) as f64 / 2.0, (ys[j] + ys[j + 1]) as f64 / 2.0);
            dist.push((mx - cx).powi(2) + (my - cy).powi(2)); // multiples of 1/4: round(, 6) changes nothing
        }
    }
    let mut tiles: Vec<usize> = (0..n_tiles).collect();
    tiles.sort_by(|&a, &b| dist[a].total_cmp(&dist[b]).then(a.cmp(&b)));
    (0..first).chain(tiles.into_iter().map(|i| first + i)).collect()
}

/// pipeline.object_repairs: the preview of a hybrid picture gets extra protection.
pub fn object_repairs(l: &Layout, sizes: &[usize], p: &TxParams) -> Vec<f64> {
    let mut r = vec![p.repair_fraction; sizes.len()];
    if l.mode == LAYOUT_PREVIEW {
        let k = packet::n_source(sizes[0], p.packet_size()) as f64;
        r[0] = PREVIEW_REPAIR_FRACTION.max(PREVIEW_MIN_REPAIR / k).max(p.repair_fraction);
    }
    r
}

/// One part of a transmission: settings, object numbers, repair fractions, and for a
/// "send more" round the first esi and the count per object.
pub struct TxPart {
    pub params: TxParams,
    pub objs: Vec<usize>,
    pub repairs: Vec<f64>,
    pub first_esi: Option<Vec<usize>>,
    pub n_packets: Option<Vec<usize>>,
}

/// pipeline._parts: one part, or two for a hybrid picture with a robust preview.
pub fn parts(objects: &[&[u8]], l: &Layout, p: &TxParams) -> Vec<TxPart> {
    let sizes: Vec<usize> = objects.iter().map(|o| o.len()).collect();
    let repairs = object_repairs(l, &sizes, p);
    let (base, band) = header::split_band(&p.modem).unwrap_or((&p.modem, None));
    let mut robust = more_robust(base).to_string();
    if let Some((lo, hi)) = band {
        if supports_band(&robust) {
            robust = format!("{robust}@{lo}-{hi}");
        }
    }
    if l.mode == LAYOUT_PREVIEW && p.robust_preview && robust != p.modem {
        let needs_long = match RxModem::by_name(&robust) {
            Some(RxModem::Ofdm(m)) => m.profile.min_block_symbols > 0,
            _ => false,
        };
        let mut pp = TxParams { modem: robust.clone(), ..p.clone() };
        pp.depth = if needs_long { pp.default_depth() } else { 1 };
        let rest: Vec<usize> = (1..objects.len()).collect();
        let rest_repairs = rest.iter().map(|&o| repairs[o]).collect();
        return vec![
            TxPart { params: pp, objs: vec![0], repairs: vec![repairs[0]], first_esi: None, n_packets: None },
            TxPart { params: p.clone(), objs: rest, repairs: rest_repairs, first_esi: None, n_packets: None },
        ];
    }
    vec![TxPart { params: p.clone(), objs: (0..objects.len()).collect(), repairs, first_esi: None, n_packets: None }]
}

/// pipeline._more_part: "send more" round `more` (>= 1): new repair symbols only.
pub fn more_part(objects: &[&[u8]], l: &Layout, p: &TxParams, more: usize, fraction: f64) -> Result<Vec<TxPart>, TxError> {
    let mut used = vec![0usize; objects.len()];
    for part in parts(objects, l, p) {
        let sizes: Vec<usize> = part.objs.iter().map(|&o| objects[o].len()).collect();
        for (i, esi) in schedule(&sizes, &part.repairs, &part.params, None, None, None)? {
            let o = part.objs[i];
            used[o] = used[o].max(esi + 1);
        }
    }
    let n: Vec<usize> = objects.iter().map(|o| (packet::n_source(o.len(), p.packet_size()) as f64 * fraction).ceil() as usize).collect();
    let first: Vec<usize> = (0..objects.len()).map(|o| used[o] + (more - 1) * (n[o] + p.depth)).collect();
    Ok(vec![TxPart { params: p.clone(), objs: (0..objects.len()).collect(), repairs: vec![fraction; objects.len()],
                     first_esi: Some(first), n_packets: Some(n) }])
}

/// Where one interleaved block sits in the signal (pipeline.BlockOnAir).
#[derive(Debug, Clone, PartialEq)]
pub struct BlockOnAir {
    pub start: usize,
    pub end: usize,
    pub block: usize,
    pub segment: usize,
    pub modem: String,
    pub packets: Vec<(usize, usize)>,
    pub n_source: Vec<(usize, usize)>,
}

/// pipeline.segment_label: "blocks 12-23 of 96, ~41 s left" for a segment header.
pub fn segment_label(h: &header::Header) -> String {
    let text = format!("blocks {}-{}", h.first_block, h.first_block as i64 + h.n_blocks as i64 - 1);
    if h.total_blocks == 0 {
        return text;
    }
    let Some(p) = TxParams::new(&h.modem, Some(&h.fec), h.rs_parity, Some(h.depth as usize), None) else { return text };
    let n = (h.total_blocks as i64 - h.first_block as i64).max(0) as usize;
    let left = p.airtime_for_blocks(n, true) - LEAD_SILENCE_S - TAIL_SILENCE_S;
    format!("{text} of {}, ~{left:.0} s left", h.total_blocks)
}

/// pipeline.lead_in_tone.
pub fn lead_in_tone(n: usize) -> Vec<f64> {
    let mut x: Vec<f64> = (0..n).map(|i| LEAD_IN_AMPLITUDE * (2.0 * PI * LEAD_IN_HZ * i as f64 / SR).sin()).collect();
    let r = (n / 2).min((0.005 * SR) as usize);
    for i in 0..r {
        let w = 0.5 - 0.5 * (PI * i as f64 / r.max(1) as f64).cos();
        x[i] *= w;
        x[n - r + i] *= 0.5 - 0.5 * (PI * (r - 1 - i) as f64 / r.max(1) as f64).cos();
    }
    x
}

/// The Doppler pilot of a modem whose profile has one in its band (air), else none.
fn air_pilot_hz(modem: &RxModem) -> Option<f64> {
    let RxModem::Ofdm(m) = modem else { return None };
    let (n0, n1) = m.profile.notch_hz?;
    let c = (n0 + n1) / 2.0;
    (m.profile.band_hz.0 < c && c < m.profile.band_hz.1).then_some(c)
}

/// The FM pre-emphasis compensation: a de-emphasis filter, rescaled to the same peak.
fn fm_emphasis_compensation(x: &[f64]) -> Vec<f64> {
    // scipy.signal.bilinear([tau, 1], [tau2, 1], fs) for a first-order section
    let (tau, tau2) = (FM_EMPHASIS_TAU_S, 1.0 / (2.0 * PI * EMPHASIS_UPPER_HZ));
    let k = 2.0 * SR;
    let (b0, b1) = (1.0 + k * tau, 1.0 - k * tau);
    let (a0, a1) = (1.0 + k * tau2, 1.0 - k * tau2);
    let (mut b, a) = ([b0 / a0, b1 / a0], [1.0, a1 / a0]);
    // normalised to 0 dB at 1 kHz (freqz)
    let w = 2.0 * PI * 1000.0 / SR;
    let z = rustfft::num_complex::Complex64::from_polar(1.0, -w);
    let h = (b[0] + b[1] * z) / (a[0] + a[1] * z);
    b = [b[0] / h.norm(), b[1] / h.norm()];
    // inverse = the filter (a, b): lfilter with numerator a and denominator b
    let (num, den) = (a, b);
    let mut y = vec![0.0; x.len()];
    let (mut xp, mut yp) = (0.0, 0.0);
    for i in 0..x.len() {
        y[i] = (num[0] * x[i] + num[1] * xp - den[1] * yp) / den[0];
        xp = x[i];
        yp = y[i];
    }
    let peak_before = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let peak_after = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak_after > 0.0 {
        y.iter_mut().for_each(|v| *v *= peak_before / peak_after);
    }
    y
}

/// The blocks of one part (pipeline._build_part_blocks), object numbers global.
fn part_blocks(objects: &[&[u8]], part: &TxPart, codec: u8, image_id: u16, rank: &[usize])
               -> Result<(Vec<Vec<u8>>, Vec<(usize, usize)>), TxError> {
    let p = &part.params;
    let sizes: Vec<usize> = part.objs.iter().map(|&o| objects[o].len()).collect();
    let order = schedule(&sizes, &part.repairs, p, part.first_esi.as_deref(), part.n_packets.as_deref(), Some(rank))?;
    let sources: Vec<Vec<Vec<u8>>> = part.objs.iter().map(|&o| fountain::split_source(objects[o], p.symbol_size())).collect();
    let codewords: Vec<Vec<u8>> = order.iter().map(|&(i, esi)| {
        let o = part.objs[i];
        let sym = fountain::encode_symbol(&sources[i], image_id, esi as u16);
        let pkt = packet::build_packet(codec, image_id, o as u8, objects[o].len() as u32, esi as u32, &sym)
            .expect("checked sizes");
        p.fec_encode(&pkt)
    }).collect();
    let blocks = codewords.chunks(p.depth).map(|c| {
        let refs: Vec<&[u8]> = c.iter().map(|v| v.as_slice()).collect();
        interleave(&refs)
    }).collect();
    Ok((blocks, order.into_iter().map(|(i, e)| (part.objs[i], e)).collect()))
}

fn modulate_blocks(m: &RxModem, blocks: &[Vec<u8>]) -> Vec<f64> {
    match m {
        RxModem::Ofdm(o) => blocks.iter().flat_map(|b| o.modulate_block(b)).collect(),
        RxModem::Fsk(p) => fsk_modulate(&blocks.concat(), p),
    }
}

/// pipeline.transmit_objects: the whole signal, and one BlockOnAir per block.
pub fn transmit_objects(objects: &[&[u8]], l: &Layout, codec: u8, p: &TxParams, more: usize, more_fraction: f64)
                        -> Result<(Vec<f64>, Vec<BlockOnAir>), TxError> {
    let image_id = packet::make_image_id(objects);
    let gap = (GAP_S * SR) as usize;
    let ultra = is_ultra(&p.modem);
    let mut out: Vec<f64> = vec![0.0; (LEAD_SILENCE_S * SR) as usize];
    if p.lead_in_s != 0.0 {
        if ultra {
            return Err(TxError::NotForUltra("a lead-in tone is for a radio's VOX, not for the ultra modems"));
        }
        out.extend(lead_in_tone(p.lead_in_samples()));
        out.extend(vec![0.0; gap]);
    }
    let part_list = if more == 0 { parts(objects, l, p) } else { more_part(objects, l, p, more, more_fraction)? };
    let seq = send_order(l);
    let mut built = Vec::new();
    for part in &part_list {
        let rank: Vec<usize> = part.objs.iter().map(|o| seq.iter().position(|s| s == o).unwrap_or(0)).collect();
        let (blocks, order) = part_blocks(objects, part, codec, image_id, &rank)?;
        built.push((part, blocks, order));
    }
    let total_blocks: usize = built.iter().map(|b| b.1.len()).sum();
    let mut timeline = Vec::new();
    let (mut segment, mut block_index) = (0usize, 0usize);
    let mut last_h: Option<Header> = None;
    for (part, blocks, order) in &built {
        let pp = &part.params;
        let m = pp.modem_obj();
        let d = pp.depth;
        let per_seg = pp.blocks_per_segment();
        let bs = pp.block_samples();
        let k_of = |o: usize| packet::n_source(objects[o].len(), pp.packet_size());
        for first in (0..blocks.len()).step_by(per_seg) {
            let seg_blocks = &blocks[first..(first + per_seg).min(blocks.len())];
            let h = Header {
                modem: pp.modem.clone(), fec: pp.fec.clone(), rs_parity: if pp.fec == "rs" { pp.rs_parity } else { 0 },
                depth: pp.depth as u8, n_blocks: seg_blocks.len() as u8, first_block: (block_index + first) as u16,
                image_id, layout: *l, total_blocks: total_blocks as u16, postamble: false, round: more.min(255) as u8,
            };
            let kind = pp.header_kind();
            out.extend(signals::preamble(kind != Kind::Robust));
            out.extend(vec![0.0; gap]);
            out.extend(header::modulate(&h, kind).map_err(TxError::BadModem)?);
            out.extend(vec![0.0; gap]);
            let at = out.len();
            for j in 0..seg_blocks.len() {
                let b = first + j;
                let pk: Vec<(usize, usize)> = order[b * d..(b + 1) * d].to_vec();
                let mut ks: Vec<(usize, usize)> = Vec::new();
                for &(o, _) in &pk {
                    if !ks.iter().any(|x| x.0 == o) {
                        ks.push((o, k_of(o)));
                    }
                }
                timeline.push(BlockOnAir { start: at + j * bs, end: at + (j + 1) * bs, block: block_index + b, segment,
                                           modem: pp.modem.clone(), packets: pk, n_source: ks });
            }
            out.extend(modulate_blocks(&m, seg_blocks));
            last_h = Some(h);
            segment += 1;
        }
        block_index += blocks.len();
    }
    let (last_part, last_blocks, _) = built.last().unwrap();
    let lp = &last_part.params;
    if let (Some(kind), Some(h)) = (lp.postamble_kind(last_blocks.len().div_ceil(lp.blocks_per_segment())), last_h) {
        out.extend(signals::preamble(kind != Kind::Robust));
        out.extend(vec![0.0; gap]);
        out.extend(header::modulate(&Header { postamble: true, ..h }, kind).map_err(TxError::BadModem)?);
        out.extend(vec![0.0; gap]);
    }
    out.extend(vec![0.0; (TAIL_SILENCE_S * SR) as usize]);
    if p.fm_emphasis_comp {
        if ultra {
            return Err(TxError::NotForUltra("FM pre-emphasis compensation is for a radio, not for the ultra modems"));
        }
        out = fm_emphasis_compensation(&out);
    }
    if ultra {
        out = signals::ultra_shift_up(&out);
    } else if let Some(hz) = air_pilot_hz(&p.modem_obj()) {
        let pilot = signals::pilot(out.len(), hz, signals::PILOT_AMPLITUDE);
        out.iter_mut().zip(pilot).for_each(|(v, q)| *v += q);
    }
    out.iter_mut().for_each(|v| *v *= AMPLITUDE);
    Ok((out, timeline))
}

/// pipeline.airtime_objects (seconds), from the same plan without building the audio.
pub fn airtime_objects(objects: &[&[u8]], l: &Layout, p: &TxParams, more: usize, more_fraction: f64) -> Result<f64, TxError> {
    let part_list = if more == 0 { parts(objects, l, p) } else { more_part(objects, l, p, more, more_fraction)? };
    let lead = |q: &TxParams| if q.lead_in_s != 0.0 { (q.lead_in_samples() + (GAP_S * SR) as usize) as f64 / SR } else { 0.0 };
    let mut total = LEAD_SILENCE_S + TAIL_SILENCE_S;
    for (i, part) in part_list.iter().enumerate() {
        let sizes: Vec<usize> = part.objs.iter().map(|&o| objects[o].len()).collect();
        let pp = &part.params;
        let n_blocks = schedule(&sizes, &part.repairs, pp, part.first_esi.as_deref(), part.n_packets.as_deref(), None)?.len() / pp.depth;
        let n_segments = n_blocks.div_ceil(pp.blocks_per_segment());
        let kind = if i + 1 == part_list.len() { pp.postamble_kind(n_segments) } else { None };
        total += n_segments as f64 * sync_samples(pp.header_kind()) as f64 / SR
            + kind.map_or(0.0, |k| sync_samples(k) as f64 / SR)
            + (n_blocks * pp.block_samples()) as f64 / SR;
    }
    Ok(total + lead(p))
}
