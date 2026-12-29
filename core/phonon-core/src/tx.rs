//! The transmitter: a picture's objects -> the audio on air. The rules: PROTOCOL 2-9 and
//! the transmitter policy in each section; the reasons: DECISIONS B / C (the first Python
//! transmitter's docstrings, tag python-reference-last, python/phonon/pipeline.py, have
//! the longer story; its signal was this one's to float rounding until 2026-12-04).

use std::f64::consts::PI;

use crate::header::{self, Kind, Layout};
use crate::interleave::interleave_by;
use crate::packet::{self, MAX_ESI, MAX_K};
use crate::receiver::{n_objects, sync_samples};
use crate::segment::RxModem;
use crate::signals::fsk_modulate_blocks;
use crate::{fountain, ldpc, mfsk, ofdm};

pub const LEAD_SILENCE_S: f64 = 0.3;
pub const TAIL_SILENCE_S: f64 = 0.3;
/// ... of an extreme modem: the pilot's tone, before the header has to be read with it.
pub const EXTREME_LEAD_S: f64 = 0.1;
pub const EXTREME_TAIL_S: f64 = 0.05;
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

/// The modem of a hybrid picture's preview part (PROTOCOL 3.3: the preview in its own,
/// more robust part). A narrow modem keeps its width.
pub fn more_robust(modem: &str) -> String {
    let base = modem.split('@').next().unwrap_or(modem);
    let next = more_robust_base(base);
    if next.starts_with("narrow-") { format!("{next}{}", &modem[base.len()..]) } else { next.to_string() }
}

fn more_robust_base(base: &str) -> &str {
    match base {
        "narrow-4096qam" => "narrow-1024qam", "narrow-1024qam" => "narrow-256qam",
        "narrow-256qam" => "narrow-64qam", "narrow-64qam" => "narrow-16qam",
        "narrow-16qam" => "narrow-qpsk", "narrow-qpsk" => "narrow-bpsk", "narrow-bpsk" => "fsk4",
        "fsk4" => "fsk4",
        "room-qpsk" => "room-bpsk", "room-bpsk" => "room-bpsk",
        "room-move-16qam" => "room-move-qpsk", "room-move-qpsk" => "room-firm-qpsk",
        "air-16qam" => "air-qpsk", "air-qpsk" => "room-qpsk", "air-bpsk" => "room-bpsk",
        "air-64qam" => "air-16qam", "air-256qam" => "air-64qam", "air-1024qam" => "air-256qam",
        "air-4096qam" => "air-1024qam", "air-1024qam-lo64" => "air-256qam",
        // (the preview of a picture passes where the picture does not: a room's echo)
        "extreme-16384qam" | "extreme-4096qam" => "air-1024qam",
        "ultra-4096qam" => "ultra-1024qam", "ultra-1024qam" => "ultra-256qam",
        "ultra-256qam" => "ultra-64qam", "ultra-64qam" => "ultra-16qam", "ultra-16qam" => "ultra-qpsk",
        "ultra-qpsk" => "ultra-bpsk", "ultra-bpsk" => "ultra-bpsk",
        "ultra-room-4096qam" => "ultra-room-1024qam", "ultra-room-1024qam" => "ultra-room-256qam", "ultra-room-256qam" => "ultra-room-64qam", "ultra-room-64qam" => "ultra-room-16qam", "ultra-room-16qam" => "ultra-room-qpsk", "ultra-room-qpsk" => "ultra-room-bpsk",
        "ultra-room-bpsk" => "ultra-room-bpsk",
        other => other,
    }
}

fn base_modulation(base: &str) -> &str {
    if let Some((_, m, _)) = ofdm::uneven(base) {
        return m;
    }
    ofdm::split_name(base).map_or(base, |(_, m)| m)
}

fn dense(base: &str) -> bool {
    matches!(base_modulation(base), "16qam" | "64qam" | "256qam" | "1024qam" | "4096qam" | "16384qam")
}

/// TX-19 (DESIGN E56): fsk4 with LDPC 1/2 like the other BPSK / QPSK-class modems (until
/// then 7/8: on fading and HF it was no better than narrow-bpsk, 1.6x slower; with 1/2 it
/// needs 5-9 dB less than narrow-bpsk, 2.7x slower).
pub fn default_fec(modem: &str) -> &'static str {
    let base = modem;
    if ofdm::is_extreme(base) {
        "ldpc" // (the least protection: at the speaker the densest points pass, a slower code only costs speed)
    } else if dense(base) {
        "ldpc23"
    } else {
        "ldpc12"
    }
}

/// The shorter blocks of air-qpsk, for the two-way link's words alone: 4 to 7 symbols, 0.8-1.4 s in place of 2.05. Under them it hears
/// up to 3 dB worse in echoes, and with 2 symbols a room's echo took everything (DESIGN E105).
pub const LINK_WORDS: [usize; 5] = [8, 10, 12, 14, 16];

/// The depth of a modem's blocks in the two-way link where it is not the default one: a burst there is short and its answer is
/// waited for (None: the default).
pub fn link_depth(modem: &str) -> Option<usize> {
    (modem == "ultra-room-256qam").then_some(4)
}

/// The ultrasonic M-FSK modems take the M-FSK family's 0.1, not the ultra OFDM's 0.2: a
/// block of theirs rides out a moving phone that costs an OFDM block (PROTOCOL 19.6).
pub fn default_repair(modem: &str) -> f64 {
    let base = modem;
    if mfsk::is_mfsk(base) {
        0.1
    } else if base.starts_with("room-move-") {
        0.3 // (a hand at 10 cm/s takes the codewords of the high part of the band, about 1 in 5)
    } else if ofdm::is_extreme(base) {
        0.0 // (the author: no spare packets, the file or nothing; DECISIONS B46)
    } else if matches!(base, "air-1024qam-lo64" | "air-4096qam") || base.starts_with("ultra") { 0.2 } else { 0.1 }
}

/// The transmission settings.
#[derive(Debug, Clone, PartialEq)]
pub struct TxParams {
    pub modem: String,
    /// An LDPC code's name (ldpc::k_of; checked in new())
    pub fec: String,
    pub depth: usize,
    /// the caller gave no depth: a short content may take a smaller one ([`fit_depth`])
    pub auto_depth: bool,
    pub repair_fraction: f64,
    /// the caller gave no repair fraction: a one-packet content on an FSK modem may go out
    /// without a repair packet ([`one_codeword`])
    pub auto_repair: bool,
    pub fm_emphasis_comp: bool,
    pub robust_preview: bool,
    pub sequential: bool,
    /// None = auto (postamble_kind), Some(true) = always, Some(false) = never
    pub postamble: Option<bool>,
    pub lead_in_s: f64,
    /// The end sound after an audible M-FSK transmission (end_sound; on by default, TX-25):
    /// a person hears that it is over. The other modems end with their postamble; the ultra
    /// ones are not heard.
    pub end_sound: bool,
    /// A PAPR target for the data blocks instead of the modem's default (ofdm::
    /// default_papr_db); None = the default. For live A/B tests of the targets only
    /// (abtest.py plan "papr", DECISIONS B7): the apps never set it. The headers keep their
    /// default, so two variants differ only in their data. Not on air: the receiver needs
    /// nothing (PROTOCOL 6.3 Level is transmitter policy).
    pub papr_db: Option<f64>,
    /// The redundancy version of every codeword (header byte 3, PROTOCOL 7.2, DECISIONS
    /// D5): 0 = the transmission itself (the default); 1..3 = a repeat that sends other
    /// bits of the same 5G NR codes (incremental redundancy). The regular codes: 0 only.
    pub rv: u8,
    /// the session of the two-way link this belongs to: only its two receivers read it (header::link_mask)
    pub link: Option<u16>,
    /// a piece of live video (live.rs): its own start, nothing after its blocks
    pub live: bool,
}

impl TxParams {
    /// With the defaults by modem for what is None / 0 (ProtocolParams.__post_init__).
    /// None for an unknown modem or a FEC that is not an LDPC code (packet RS was removed
    /// 2026-12-10, DECISIONS D1).
    /// An M-FSK modem (mfsk.rs, experimental): ldpc12 and one codeword a block only (its
    /// receiver knows the block without a header: E60).
    pub fn new(modem: &str, fec: Option<&str>, depth: Option<usize>, repair: Option<f64>) -> Option<TxParams> {
        let mfsk = mfsk::is_mfsk(modem);
        if !mfsk {
            RxModem::by_name(modem)?;
        }
        let fec = fec.unwrap_or_else(|| default_fec(modem)).to_string();
        ldpc::k_of(&fec)?;
        if mfsk && (fec != mfsk::FEC || depth.is_some_and(|d| d > 1)) {
            return None;
        }
        let mut p = TxParams {
            modem: modem.to_string(), fec, depth: 4, auto_depth: !matches!(depth, Some(d) if d > 0), repair_fraction: repair.unwrap_or_else(|| default_repair(modem)),
            auto_repair: repair.is_none(),
            fm_emphasis_comp: false, robust_preview: true, sequential: true, postamble: None, lead_in_s: 0.0,
            end_sound: true, papr_db: None, rv: 0, link: None, live: false,
        };
        p.depth = match depth {
            _ if mfsk => 1,
            Some(d) if d > 0 => d,
            _ => p.default_depth(),
        };
        if mfsk {
            p.auto_depth = false;
        }
        Some(p)
    }

    /// Sets the redundancy version; Err when the code has no such version (rv > 3, or
    /// rv != 0 with a regular code), so encoding can never meet one.
    pub fn set_rv(&mut self, rv: u8) -> Result<(), String> {
        if rv > 3 || (rv != 0 && (ldpc::full_of(&self.fec).is_none() || self.mfsk_sf().is_some())) {
            return Err(format!("redundancy version {rv} with {} (0..3, 5G NR codes only)", self.fec));
        }
        self.rv = rv;
        Ok(())
    }

    /// The SF of an M-FSK modem (mfsk.rs), None for the others. An M-FSK modem has no
    /// RxModem: [`TxParams::modem_obj`] is never called for one.
    pub fn mfsk_sf(&self) -> Option<u32> {
        mfsk::sf_of(&self.modem)
    }

    /// The block an M-FSK modem sends its content in: the room block for room-fsk*
    /// (PROTOCOL 19.7), else the long block (a text that fits a record: the short block,
    /// [`short_record`], the room modems excepted).
    pub fn mfsk_block(&self) -> mfsk::Block {
        mfsk::block_of(&self.modem)
    }

    pub fn modem_obj(&self) -> RxModem {
        let mut m = RxModem::by_name(&self.modem).expect("checked in new()");
        if let (RxModem::Ofdm(o), Some(db)) = (&mut m, self.papr_db) {
            o.papr_db = Some(db);
        }
        m
    }

    pub fn ldpc_k(&self) -> usize {
        ldpc::k_of(&self.fec).expect("an LDPC code, checked in new()")
    }

    /// Bytes of one packet: the codeword's message (M-FSK: behind its 5-byte block header).
    pub fn packet_size(&self) -> usize {
        if self.mfsk_sf().is_some() {
            return mfsk::PACKET_BYTES;
        }
        self.ldpc_k() / 8
    }

    pub fn symbol_size(&self) -> usize {
        if self.mfsk_sf().is_some() { mfsk::SYMBOL_BYTES } else { packet::data_size(self.packet_size()) }
    }

    pub fn block_bytes(&self) -> usize {
        self.depth * ldpc::CODEWORD_BYTES
    }

    pub fn block_samples(&self) -> usize {
        if let Some(sf) = self.mfsk_sf() {
            return mfsk::block_samples(sf, self.mfsk_block());
        }
        self.modem_obj().samples_for_bytes(self.block_bytes())
    }

    fn long_enough(&self, depth: usize) -> bool {
        match self.modem_obj() {
            RxModem::Ofdm(m) => m.samples_for_bytes(depth * ldpc::CODEWORD_BYTES) >= MIN_FIT_SYMBOLS * m.profile.symbol(),
            RxModem::Fsk(_) => true,
        }
    }

    /// Is a block of this depth no shorter than the modem's own (the pilots of a few symbols alone tell the channel badly, and a
    /// knock takes all of it)? An extreme modem's: 4 symbols are enough (DECISIONS B47).
    pub fn deep_enough(&self) -> bool {
        self.depth >= if ofdm::is_extreme(&self.modem) { 64 } else { self.default_depth() }
    }

    /// The depths under this one that a few packets may take ([`fit_depth`]): narrow only.
    pub fn shallow_depths(&self) -> Vec<usize> {
        if !self.modem.starts_with("narrow-") { return vec![]; }
        header::DEPTHS.iter().map(|&d| d as usize).filter(|&d| d < self.depth && self.long_enough(d)).collect()
    }

    /// ... and in a burst of the two-way link: room and air too (a lost block costs its own time only).
    pub fn link_depths(&self) -> Vec<usize> {
        if self.modem == "air-qpsk" { return LINK_WORDS.to_vec(); }
        if !["narrow-", "room-", "air-"].iter().any(|f| self.modem.starts_with(f)) || mfsk::is_mfsk(&self.modem) { return vec![]; }
        header::DEPTHS.iter().map(|&d| d as usize).filter(|&d| d < self.depth && self.long_enough(d)).collect()
    }

    pub fn blocks_per_segment(&self) -> usize {
        crate::receiver::blocks_per_segment(self.block_samples() as i64) as usize
    }

    pub fn header_kind(&self) -> Kind {
        crate::receiver::header_kind(&self.modem)
    }

    /// The interleaving depth when the caller gives none (PROTOCOL 6.5, DECISIONS D3): the
    /// profile's default_depth (narrow 8, others 4; FSK 4), or the smallest DEPTH_STEPS value whose
    /// block lasts min_block_symbols symbols when the profile has one (air, room). the dense ultra-room modems: 8, 12 and 16,
    /// 4 to 8 symbols (with 4 and 5 codewords a room's echo took 5-60 % more of them: DESIGN E97, E98).
    fn default_depth(&self) -> usize {
        let RxModem::Ofdm(m) = self.modem_obj() else { return 4 };
        let need = m.profile.min_block_symbols;
        match self.modem.as_str() {
            "ultra-room-256qam" => return 8,
            "ultra-room-1024qam" => return 12,
            "ultra-room-4096qam" => return 16,
            // (8 and 9 symbols, filled to the last bits: PROTOCOL 6.5)
            "extreme-4096qam" => return 129,
            "extreme-16384qam" => return 155,
            _ => {}
        }
        if need == 0 {
            return m.profile.default_depth;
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
    pub fn postamble_kind(&self) -> Option<Kind> {
        // (the extreme modems have none: DECISIONS B46)
        if self.postamble == Some(false) || self.live || ofdm::is_extreme(&self.modem) {
            return None;
        }
        // (a one-segment transmission had its own header kind here until TX-18: the robust
        // one is 2.97 s, a quarter of a short message's airtime; DECISIONS C4)
        // (a channel narrower than the fast header takes the robust one here too)
        Some(match self.header_kind() {
            k @ (Kind::Air | Kind::Ultra | Kind::Short) => k,
            Kind::Robust if crate::receiver::too_narrow_for_fast(&self.modem) => Kind::Robust,
            _ => Kind::Fast,
        })
    }

    /// The silence before and after the transmission, samples.
    pub fn silence_samples(&self) -> (usize, usize) {
        if self.live { return (0, 0); }
        let (a, b) = if ofdm::is_extreme(&self.modem) { (EXTREME_LEAD_S, EXTREME_TAIL_S) } else { (LEAD_SILENCE_S, TAIL_SILENCE_S) };
        ((a * SR) as usize, (b * SR) as usize)
    }

    /// ProtocolParams.airtime_for_blocks: seconds on air for a transmission (last = false:
    /// a part that is not the last one, no postamble) of n_blocks blocks.
    pub fn airtime_for_blocks(&self, n_blocks: usize, last: bool) -> f64 {
        let lead = self.lead_in_samples() + if self.lead_in_s != 0.0 { (GAP_S * SR) as usize } else { 0 };
        if self.mfsk_sf().is_some() {
            // no preambles, headers or postamble: the blocks back to back (E60)
            return LEAD_SILENCE_S + TAIL_SILENCE_S + lead as f64 / SR
                + (n_blocks * self.block_samples() + self.end_sound_samples()) as f64 / SR;
        }
        let n_segments = n_blocks.div_ceil(self.blocks_per_segment());
        let kind = if last { self.postamble_kind() } else { None };
        let (before, after) = self.silence_samples();
        (before + after + lead) as f64 / SR
            + n_segments as f64 * sync_samples(self.header_kind()) as f64 / SR
            + kind.map_or(0.0, |k| sync_samples(k) as f64 / SR)
            + (n_blocks * self.block_samples()) as f64 / SR
    }

    /// ProtocolParams.label: "air-16qam, LDPC(1024,684), D=24, +10% repair".
    pub fn label(&self) -> String {
        let fec = format!("LDPC({},{})", ldpc::N, self.ldpc_k());
        let repair = if self.repair_fraction != 0.0 { format!(", +{:.0}% repair", self.repair_fraction * 100.0) } else { String::new() };
        format!("{}, {fec}, D={}{repair}", self.modem, self.depth)
    }

    /// Samples the end sound adds (its quiet before it included): 0 when off, for a modem
    /// other than an audible M-FSK one.
    pub fn end_sound_samples(&self) -> usize {
        if self.end_sound && self.mfsk_sf().is_some() && !crate::receiver::is_ultra(&self.modem) {
            (END_SOUND_GAP_S * SR) as usize + end_sound().len()
        } else {
            0
        }
    }

    pub fn lead_in_samples(&self) -> usize {
        if self.lead_in_s != 0.0 { (self.lead_in_s * 1000.0).round_ties_even() as usize * SR as usize / 1000 } else { 0 }
    }

    /// rv 0: the base code's encoder (exactly the audio before redundancy versions); else
    /// the whole graph's (header::encode refuses an rv the code does not have).
    fn fec_encode(&self, packet: &[u8]) -> Vec<u8> {
        match (self.rv, ldpc::full_of(&self.fec)) {
            (0, _) | (_, None) => ldpc::code_of(&self.fec).unwrap().encode(packet),
            (rv, Some(full)) => full.encode_rv(packet, rv as usize),
        }.expect("a packet of the code's size")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TxError {
    TooManySymbols { obj: usize, size: usize, k: usize },
    EsiOverflow,
    /// more blocks than the 16-bit block numbers count ([`MAX_BLOCKS`])
    TooManyBlocks(usize),
    /// a depth over the header's byte
    Depth(usize),
    /// a layout every receiver refuses (Layout::problem)
    Layout(String),
    NotForUltra(&'static str),
    BadModem(String),
    /// a field that does not fit the header (header::modulate)
    Header(String),
}

impl std::fmt::Display for TxError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            TxError::TooManySymbols { obj, size, k } => write!(
                f, "object {obj} of {size} bytes needs {k} fountain symbols (at most {MAX_K}): send it as tiles, \
                    at a lower quality, or as a file"),
            TxError::EsiOverflow => write!(f, "Object too large for 16-bit symbol IDs"),
            TxError::TooManyBlocks(n) => write!(f, "{n} blocks, at most {MAX_BLOCKS} in one transmission: choose a longer \
                                                    block or less repair, or send it in parts"),
            TxError::Depth(d) => write!(f, "{d} codewords in a block (one of {:?}; extreme: {:?})", header::DEPTHS, header::EXTREME_DEPTHS),
            TxError::Layout(why) => write!(f, "nobody could receive this: {why}"),
            TxError::NotForUltra(w) => write!(f, "{w}"),
            TxError::BadModem(m) => write!(f, "unknown modem {m:?}"),
            TxError::Header(why) => write!(f, "{why}"),
        }
    }
}

/// The most blocks of one transmission or "send more" round: first_block and total_blocks of the
/// header (PROTOCOL 5.1) and the M-FSK block number (19.3) have 16 bits.
pub const MAX_BLOCKS: usize = u16::MAX as usize;

/// What does not fit the header is refused, for the airtime and for the signal alike (PROTOCOL
/// 16.3). Until TX-28 a count over 65535 wrapped: who heard the start got the file, who came later
/// refused every header and got nothing (audit a3-4). `n_blocks`: of all parts together.
pub(crate) fn check_limits(l: &Layout, parts: &[TxPart], n_blocks: usize) -> Result<(), TxError> {
    if let Some(why) = l.problem() {
        return Err(TxError::Layout(why));
    }
    if let Some(p) = parts.iter().find(|p| p.params.mfsk_sf().is_none() && !header::depths(&p.params.modem).iter().any(|&d| d as usize == p.params.depth)) {
        return Err(TxError::Depth(p.params.depth));
    }
    if n_blocks > MAX_BLOCKS { Err(TxError::TooManyBlocks(n_blocks)) } else { Ok(()) }
}

/// The (object, esi) order on air (PROTOCOL 10: sequential or interleaved objects).
pub fn schedule(sizes: &[usize], repairs: &[f64], p: &TxParams, first_esi: Option<&[usize]>,
                n_packets: Option<&[usize]>, rank: Option<&[usize]>) -> Result<Vec<(usize, usize)>, TxError> {
    // sort key: (rank, i) for sequential sending, else (-1, (i + 0.5) / n); then object, esi
    let mut entries: Vec<((i64, f64), usize, usize)> = Vec::new();
    let mut counts = Vec::new();
    for (o, (&size, &r)) in sizes.iter().zip(repairs).enumerate() {
        let k = packet::n_source(size, p.symbol_size());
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
            // ("send more": every object at once, for one of them may lack a single packet: DECISIONS B48)
            Some(rk) if p.sequential && first_esi.is_none() => entries.extend((0..n).map(|i| ((rk[o] as i64, i as f64), o, e0 + i))),
            _ => entries.extend((0..n).map(|i| ((-1, (i as f64 + 0.5) / n as f64), o, e0 + i))),
        }
    }
    entries.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut order: Vec<(usize, usize)> = entries.into_iter().map(|(_, o, e)| (o, e)).collect();
    // whole blocks: the rest of the last one to all objects, each by its size (the largest first)
    let mut spare = vec![0usize; sizes.len()];
    while order.len() % p.depth != 0 {
        let share = |i: usize| (spare[i] + 1) as f64 / sizes[i].max(1) as f64;
        let o = (0..sizes.len()).fold(0, |b, i| if share(i) < share(b) { i } else { b });
        order.push((o, counts[o]));
        counts[o] += 1;
        spare[o] += 1;
    }
    if counts.iter().max().copied().unwrap_or(0) as i64 - 1 > MAX_ESI as i64 {
        return Err(TxError::EsiOverflow);
    }
    Ok(order)
}

/// Layout.send_order: preview first, then tiles by distance from the centre (strips top
/// down, a file and a stream of strips in order).
pub fn send_order(l: &Layout) -> Vec<usize> {
    let n = n_objects(l);
    if l.mode == LAYOUT_FILE || crate::picture::is_stream(l.mode) {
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

/// Transmitter policy (PROTOCOL 9, DECISIONS D3, DESIGN E62): a content of ONE packet (a
/// short text) on an FSK modem (fsk4, fsk16 / 64 / 256) goes out in one codeword, without
/// the repair packet that rounding "10 % of 1 packet" up to a whole packet would add. That
/// second codeword halves nothing but the speed there: measured 0 dB on fsk4 / 64 / 256
/// (ideal, acoustic, fm), +0.7..0.8 dB on fsk16, for half the airtime (the author chose
/// fsk16 too, 2026-12-18). The OFDM modems keep it (~1 dB there). A repair fraction the
/// user chose stays.
pub fn one_codeword(sizes: &[usize], p: &TxParams) -> bool {
    p.auto_repair
        && (p.modem == "fsk4" || mfsk::is_mfsk(&p.modem))
        && sizes.iter().map(|&s| packet::n_source(s, p.symbol_size())).sum::<usize>() == 1
}

/// The short M-FSK block's record for this content, or None (transmitter policy, PROTOCOL
/// 19.5, TX-23): an M-FSK modem and a one-object file that is exactly what the apps send
/// for a text (filedata::wrap(text, "message.txt", text flag): so neither signed, sealed,
/// voice nor a named file) whose text fits a record (mfsk::build_record: UTF-8 if it fits
/// in 21 bytes, else KOI8-U). The receiver rebuilds that same object from the record
/// (stream_mfsk), so the apps on both sides see an ordinary text. Every block of the part
/// (1, or more with a repair fraction or a "send more" round) is then that one record.
pub fn short_record(objects: &[&[u8]], l: &Layout, p: &TxParams) -> Option<[u8; mfsk::RECORD_BYTES]> {
    // (room-fsk* send room blocks only: the short block has no echo defence, E74; ultra-room-fsk16 has a short one that hops)
    if !mfsk::is_mfsk(&p.modem) || mfsk::record_block_of(&p.modem).is_none() || l.mode != LAYOUT_FILE || objects.len() != 1 {
        return None;
    }
    let f = crate::filedata::unwrap(objects[0], None).ok()?;
    let text = std::str::from_utf8(&f.data).ok()?;
    // the same bytes the receiver will make: nothing of the original is lost
    if crate::filedata::wrap(text.as_bytes(), "message.txt", true, false, false) != objects[0] {
        return None;
    }
    mfsk::build_record(text)
}

/// Samples of one block of an M-FSK part of this content: a short block when
/// [`short_record`] gives a record.
pub fn mfsk_block_samples(objects: &[&[u8]], l: &Layout, p: &TxParams) -> usize {
    let sf = p.mfsk_sf().expect("an M-FSK modem");
    let b = short_record(objects, l, p).and(mfsk::record_block_of(&p.modem)).unwrap_or(p.mfsk_block());
    mfsk::block_samples(sf, b)
}

/// Repair packets of an extreme modem's content of more than one block (one of one block has none: DECISIONS B46, B48).
pub const EXTREME_LONG_REPAIR: f64 = 0.01;

/// Repair fraction per object (PROTOCOL 9): the preview of a hybrid picture (layout 2) or
/// of an AV1 picture (layout 5) gets extra protection; none for a one-packet content on
/// an FSK modem ([`one_codeword`]).
pub fn object_repairs(l: &Layout, sizes: &[usize], p: &TxParams) -> Vec<f64> {
    if one_codeword(sizes, p) {
        return vec![0.0; sizes.len()];
    }
    let mut fraction = p.repair_fraction;
    if p.auto_repair && ofdm::is_extreme(&p.modem) && sizes.iter().map(|&n| packet::n_source(n, p.symbol_size())).sum::<usize>() > p.depth {
        // (one codeword of thousands lost made a file of 5 minutes useless: run 70)
        fraction = EXTREME_LONG_REPAIR;
    }
    let mut r = vec![fraction; sizes.len()];
    if (l.mode == LAYOUT_PREVIEW || l.mode == crate::picture::LAYOUT_STREAM_PREVIEW) && !sizes.is_empty() {
        let k = packet::n_source(sizes[0], p.symbol_size()) as f64;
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
    /// packets that go first, before those from `first_esi` on (a burst of the link: [`burst_part`])
    pub again: Vec<usize>,
}

/// The least packets of a short transmission: the content once more than needed (but one
/// for a one-packet content on fsk4: [`one_codeword`]).
const MIN_PACKETS: usize = 2;
/// A shallower block keeps at least this many OFDM symbols (air's min_block_symbols).
const MIN_FIT_SYMBOLS: usize = 8;

/// Transmitter policy (PROTOCOL 6.5, DECISIONS D3): a block is filled with repair packets up
/// to its depth, so a message of one packet went out 4 (fsk4) or 8 times (narrow). When all
/// the part's packets fit into a shallower block, the block takes that depth (at least
/// [`MIN_PACKETS`]). fsk4 and the narrow modems only: on the others a block is short anyway
/// and the length of air's is what its pilots need. A depth the user chose stays.
fn fit_depth(p: &TxParams, sizes: &[usize], repairs: &[f64], n_packets: Option<&[usize]>) -> TxParams {
    let mut p = p.clone();
    let extreme = ofdm::is_extreme(&p.modem);
    if !p.auto_depth || !(p.modem == "fsk4" || p.modem.starts_with("narrow-") || extreme) {
        return p;
    }
    let need: usize = match n_packets {
        Some(n) => n.iter().sum(),
        None => sizes.iter().zip(repairs).map(|(&s, &r)| {
            let k = packet::n_source(s, p.symbol_size());
            k + (k as f64 * r).ceil() as usize
        }).sum(),
    };
    if extreme {
        // what fits one block: the shortest that holds it, of 4 symbols at least (3 were whole 13 and 15
        // times of 16 where 4 were each time: DESIGN E101). More: the depth that takes the fewest symbols, of the full block and those a symbol or two under it.
        // (the deeper one of two equal: it bears more)
        let symbols = |d: usize| need.max(1).div_ceil(d) * TxParams { depth: d, ..p.clone() }.block_samples();
        // (16384QAM needs its long block: in 8 symbols it lost 5 % of the codewords where 9 lost none)
        let from = match (p.modem == "extreme-16384qam", need <= p.depth) {
            (false, true) => 64,
            (false, false) => 112,
            (true, true) => 129,
            (true, false) => 155,
        };
        if let Some(d) = header::EXTREME_DEPTHS.iter().map(|&d| d as usize).filter(|&d| d >= from && d <= p.depth).rev().min_by_key(|&d| symbols(d)) {
            p.depth = d;
        }
        return p;
    }
    let least = if n_packets.is_none() && one_codeword(sizes, &p) { 1 } else { MIN_PACKETS };
    // (only the depths a header can say)
    if let Some(d) = header::DEPTHS.iter().map(|&d| d as usize).find(|&d| d >= need.max(least) && d < p.depth && p.long_enough(d)) {
        p.depth = d;
    }
    p
}

/// The settings the last (for a picture without a separate preview: the only) part is sent
/// with: p, its depth fitted to a short content.
pub fn sent_params(objects: &[&[u8]], l: &Layout, p: &TxParams) -> TxParams {
    parts(objects, l, p).pop().expect("at least one part").params
}

/// One part, or two for a hybrid picture with a robust preview (PROTOCOL 3.3).
pub fn parts(objects: &[&[u8]], l: &Layout, p: &TxParams) -> Vec<TxPart> {
    let sizes: Vec<usize> = objects.iter().map(|o| o.len()).collect();
    let repairs = object_repairs(l, &sizes, p);
    let robust = more_robust(&p.modem);
    if l.mode == LAYOUT_PREVIEW && p.robust_preview && robust != p.modem {
        let needs_long = match RxModem::by_name(&robust) {
            Some(RxModem::Ofdm(m)) => m.profile.min_block_symbols > 0,
            _ => false,
        };
        // the preview's more robust modem keeps its own default target
        let mut pp = TxParams { modem: robust.clone(), papr_db: None, ..p.clone() };
        pp.depth = if needs_long { pp.default_depth() } else { 1 };
        pp.auto_depth = false;
        let rest: Vec<usize> = (1..objects.len()).collect();
        let rest_repairs = rest.iter().map(|&o| repairs[o]).collect();
        return vec![
            TxPart { params: pp, objs: vec![0], repairs: vec![repairs[0]], first_esi: None, n_packets: None, again: vec![] },
            TxPart { params: p.clone(), objs: rest, repairs: rest_repairs, first_esi: None, n_packets: None, again: vec![] },
        ];
    }
    let params = fit_depth(p, &sizes, &repairs, None);
    vec![TxPart { params, objs: (0..objects.len()).collect(), repairs, first_esi: None, n_packets: None, again: vec![] }]
}

/// "Send more" round `more` (>= 1): new repair symbols only (PROTOCOL 9).
pub fn more_part(objects: &[&[u8]], l: &Layout, p: &TxParams, more: usize, fraction: f64) -> Result<Vec<TxPart>, TxError> {
    let mut used = vec![0usize; objects.len()];
    for part in parts(objects, l, p) {
        let sizes: Vec<usize> = part.objs.iter().map(|&o| objects[o].len()).collect();
        for (i, esi) in schedule(&sizes, &part.repairs, &part.params, None, None, None)? {
            let o = part.objs[i];
            used[o] = used[o].max(esi + 1);
        }
    }
    let n: Vec<usize> = objects.iter().map(|o| (packet::n_source(o.len(), p.symbol_size()) as f64 * fraction).ceil() as usize).collect();
    let first: Vec<usize> = (0..objects.len()).map(|o| used[o] + (more - 1) * (n[o] + p.depth)).collect();
    let params = fit_depth(p, &[], &[], Some(&n));
    Ok(vec![TxPart { params, objs: (0..objects.len()).collect(), repairs: vec![fraction; objects.len()],
                     first_esi: Some(first), n_packets: Some(n), again: vec![] }])
}

/// A burst of the two-way link (EXPERIMENT, link.rs): `n` packets of a content of ONE object, those of `again`, then
/// first, first + 1, ... `n`: whole blocks of `p`, or fewer than a block, then in one block of that depth (link::Step::whole).
pub fn burst_part(objects: &[&[u8]], p: &TxParams, again: &[usize], first: usize, n: usize) -> Result<Vec<TxPart>, TxError> {
    if objects.len() != 1 { return Err(TxError::Layout(format!("a burst carries one object, not {}", objects.len()))); }
    let mut params = p.clone();
    if n < p.depth { params.depth = n.max(1); }
    Ok(vec![TxPart { params, objs: vec![0], repairs: vec![0.0], first_esi: Some(vec![first]), n_packets: Some(vec![n]), again: again.to_vec() }])
}

/// Where one interleaved block sits in the signal.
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

/// "blocks 12-23 of 96, ~41 s left" for a segment header (the transmitter's display).
pub fn segment_label(h: &header::Header) -> String {
    let text = format!("blocks {}-{}", h.first_block, h.first_block as i64 + h.n_blocks as i64 - 1);
    if h.total_blocks == 0 {
        return text;
    }
    let Some(p) = TxParams::new(&h.modem, Some(&h.fec), Some(h.depth as usize), None) else { return text };
    let n = (h.total_blocks as i64 - h.first_block as i64).max(0) as usize;
    let (before, after) = p.silence_samples();
    let left = p.airtime_for_blocks(n, true) - (before + after) as f64 / SR;
    format!("{text} of {}, ~{left:.0} s left", h.total_blocks)
}

/// Quiet between an M-FSK transmission's last block and its end sound.
pub const END_SOUND_GAP_S: f64 = 0.1;

/// The M-FSK end sound (PROTOCOL 19.4, transmitter policy, TX-25; DESIGN E72, the author
/// chose it 2026-12-19 among 4): 1800 Hz for 120 ms, 20 ms quiet, 1200 Hz for 160 ms, each
/// with 8 ms raised-cosine fades, at the tones' level (raw amplitude 1, as mfsk::modulate).
/// Two different tones, not a steady carrier (a carrier gave a false SSTV VIS, run 34);
/// no detector takes it for a start (tests). The receiver needs none.
pub fn end_sound() -> Vec<f64> {
    let tone = |f: f64, s: f64| -> Vec<f64> {
        let n = (s * SR).round() as usize;
        let r = (0.008 * SR) as usize;
        (0..n).map(|i| {
            let w = if i < r { 0.5 - 0.5 * (PI * i as f64 / r as f64).cos() }
                    else if i >= n - r { 0.5 - 0.5 * (PI * (n - 1 - i) as f64 / r as f64).cos() } else { 1.0 };
            w * (2.0 * PI * f * i as f64 / SR).sin()
        }).collect()
    };
    let mut x = tone(1800.0, 0.12);
    x.extend(vec![0.0; (0.02 * SR) as usize]);
    x.extend(tone(1200.0, 0.16));
    x
}

/// The optional lead-in tone before the first preamble (PROTOCOL 3.1), with short fades.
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


/// The FM pre-emphasis compensation filter: (numerator, denominator) of the first-order
/// de-emphasis section, normalised to 0 dB at 1 kHz.
pub(crate) fn fm_compensation_filter() -> ([f64; 2], [f64; 2]) {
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
    (a, b)
}


/// One part's plan (without the coding): the order on air
/// as (index into part.objs, esi) and each object's source symbols. A block is coded only
/// when the signal reaches it ([`PartPlan::block`], stability plan E2a): Send waits for
/// the plan alone, and the coded content is never all in memory.
pub(crate) struct PartPlan {
    pub params: TxParams,
    pub objs: Vec<usize>,
    pub order: Vec<(usize, usize)>,
    sources: Vec<Vec<Vec<u8>>>,
    sizes: Vec<usize>,
}

impl PartPlan {
    pub fn new(objects: &[&[u8]], part: &TxPart, rank: &[usize]) -> Result<PartPlan, TxError> {
        let p = &part.params;
        let sizes: Vec<usize> = part.objs.iter().map(|&o| objects[o].len()).collect();
        let mut order = schedule(&sizes, &part.repairs, p, part.first_esi.as_deref(), part.n_packets.as_deref(), Some(rank))?;
        for (i, (_, esi)) in order.iter_mut().enumerate().filter(|_| !part.again.is_empty()) {
            *esi = part.again.get(i).copied().unwrap_or_else(|| *esi - part.again.len());
        }
        let sources = part.objs.iter().map(|&o| fountain::split_source(objects[o], p.symbol_size())).collect();
        Ok(PartPlan { params: p.clone(), objs: part.objs.clone(), order, sources, sizes })
    }

    pub fn n_blocks(&self) -> usize {
        self.order.len() / self.params.depth
    }

    /// The packets of block b as (object number, esi), object numbers global.
    pub fn packets(&self, b: usize) -> Vec<(usize, usize)> {
        let d = self.params.depth;
        self.order[b * d..(b + 1) * d].iter().map(|&(i, e)| (self.objs[i], e)).collect()
    }

    /// Block b of an M-FSK part: its 127 message bytes (block header, then the packet;
    /// mfsk::build_message). The modulator codes them (mfsk::modulate_block).
    pub fn mfsk_message(&self, b: usize, codec: u8, image_id: u16, h: &mfsk::BlockHeader) -> Vec<u8> {
        let (i, esi) = self.order[b];
        let sym = fountain::encode_symbol(&self.sources[i], image_id, esi as u16);
        let m = mfsk::build_message(h, codec, image_id, self.objs[i] as u8, self.sizes[i] as u32, esi as u32, &sym)
            .expect("checked sizes");
        match self.params.link { Some(session) => mfsk::sealed(m, session), None => m }
    }

    /// Block b coded and interleaved: its depth codewords (fountain symbol, packet, FEC).
    pub fn block(&self, b: usize, codec: u8, image_id: u16) -> Vec<u8> {
        let (p, d) = (&self.params, self.params.depth);
        let codewords: Vec<Vec<u8>> = self.order[b * d..(b + 1) * d].iter().map(|&(i, esi)| {
            let sym = fountain::encode_symbol(&self.sources[i], image_id, esi as u16);
            let pkt = packet::build_packet(codec, image_id, self.objs[i] as u8, self.sizes[i] as u32, esi as u32, &sym)
                .expect("checked sizes");
            p.fec_encode(&pkt)
        }).collect();
        let refs: Vec<&[u8]> = codewords.iter().map(|v| v.as_slice()).collect();
        interleave_by(&refs, match p.modem_obj() { RxModem::Ofdm(m) => m.words_row(), RxModem::Fsk(_) => 0 })
    }
}

/// A block that is one object, number `obj` of its transmission (live.rs): its source packets, then repair packets.
pub(crate) fn object_block(p: &TxParams, m: &ofdm::OfdmModem, object: &[u8], obj: u8, codec: u8, image_id: u16) -> Vec<u8> {
    let source = fountain::split_source(object, p.symbol_size());
    let words: Vec<Vec<u8>> = (0..p.depth).map(|esi| {
        let sym = fountain::encode_symbol(&source, image_id, esi as u16);
        p.fec_encode(&packet::build_packet(codec, image_id, obj, object.len() as u32, esi as u32, &sym).expect("checked sizes"))
    }).collect();
    let refs: Vec<&[u8]> = words.iter().map(|v| v.as_slice()).collect();
    interleave_by(&refs, m.words_row())
}

pub(crate) fn modulate_blocks(m: &RxModem, blocks: &[Vec<u8>]) -> Vec<f64> {
    match m {
        RxModem::Ofdm(o) => blocks.iter().flat_map(|b| o.modulate_block(b)).collect(),
        RxModem::Fsk(p) => fsk_modulate_blocks(blocks, p),
    }
}

/// The whole signal at once, and one BlockOnAir per block (tests, CLI). Built from
/// the streamed signal (tx_stream::TxStream), which an app reads piece by piece instead.
pub fn transmit_objects(objects: &[&[u8]], l: &Layout, codec: u8, p: &TxParams, more: usize, more_fraction: f64)
                        -> Result<(Vec<f64>, Vec<BlockOnAir>), TxError> {
    crate::tx_stream::TxStream::new(objects, l, codec, p, more, more_fraction)?.collect()
}

/// The airtime in seconds, from the same plan without building the audio.
pub fn airtime_objects(objects: &[&[u8]], l: &Layout, p: &TxParams, more: usize, more_fraction: f64) -> Result<f64, TxError> {
    let part_list = if more == 0 { parts(objects, l, p) } else { more_part(objects, l, p, more, more_fraction)? };
    // Counted in whole samples, as TxStream lays the signal out, and divided once at the
    // end: a sum of seconds per piece drifts in the last digits (6.9399999 s, not 6.94).
    let lead = if p.lead_in_s != 0.0 { p.lead_in_samples() + (GAP_S * SR) as usize } else { 0 };
    let (before, after) = p.silence_samples();
    let mut total = before + after + lead;
    let mut all_blocks = 0;
    for (i, part) in part_list.iter().enumerate() {
        let sizes: Vec<usize> = part.objs.iter().map(|&o| objects[o].len()).collect();
        let pp = &part.params;
        let n_blocks = schedule(&sizes, &part.repairs, pp, part.first_esi.as_deref(), part.n_packets.as_deref(), None)?.len() / pp.depth;
        all_blocks += n_blocks;
        if pp.mfsk_sf().is_some() {
            total += n_blocks * mfsk_block_samples(objects, l, pp);
            continue;
        }
        let n_segments = n_blocks.div_ceil(pp.blocks_per_segment());
        let kind = if i + 1 == part_list.len() { pp.postamble_kind() } else { None };
        let sync = |k| sync_samples(k) as usize; // a sync signal's length (never negative)
        total += n_segments * sync(pp.header_kind()) + kind.map_or(0, sync) + n_blocks * pp.block_samples();
    }
    check_limits(l, &part_list, all_blocks)?;
    // (after the last part, as TxStream)
    total += part_list.last().map_or(0, |q| q.params.end_sound_samples());
    Ok(total as f64 / SR)
}

#[cfg(test)]
mod tests {
    use super::TxParams;

    /// Transmitter policy, PROTOCOL 6.5 / DECISIONS D3: the default depth by profile
    /// (narrow 8 since TX-12; ultra / FSK 4; air, room and air by their symbol count: 8 at
    /// least), and a depth the caller gives always wins.
    #[test]
    fn default_depth_by_profile() {
        let d = |m: &str| TxParams::new(m, None, None, None).unwrap().depth;
        for m in ["narrow-bpsk", "narrow-qpsk", "narrow-16qam", "narrow-4096qam"] {
            assert_eq!(d(m), 8, "{m}");
        }
        for m in ["ultra-16qam", "ultra-4096qam", "fsk4"] {
            assert_eq!(d(m), 4, "{m}");
        }
        assert_eq!([d("ultra-room-64qam"), d("ultra-room-256qam"), d("ultra-room-1024qam"), d("room-move-16qam")], [4, 8, 12, 12]);
        assert_eq!(super::link_depth("ultra-room-256qam"), Some(4)); // (the link's own: DECISIONS B43)
        for m in ["air-1024qam-lo64", "air-4096qam", "ultra-room-4096qam"] {
            let p = TxParams::new(m, None, None, None).unwrap();
            let super::RxModem::Ofdm(o) = p.modem_obj() else { panic!("{m}") };
            assert_eq!(o.profile.fft_size, 7680, "{m}: the long symbol (DECISIONS B42)");
            // (air's bits of 8 symbols do not fit the largest depth there is)
            assert!(p.depth == 64 || p.block_samples() >= 8 * o.profile.symbol(), "{m}");
            assert_eq!(p.repair_fraction, 0.2, "{m}");
        }
        // the extreme ones: the least protection, blocks that fill their symbols (DECISIONS B45)
        for (m, depth) in [("extreme-4096qam", 129), ("extreme-16384qam", 155)] {
            let p = TxParams::new(m, None, None, None).unwrap();
            assert_eq!((p.depth, p.fec.as_str(), p.repair_fraction, p.blocks_per_segment()), (depth, "ldpc", 0.0, if depth == 129 { 22 } else { 20 }), "{m}");
            assert!(p.postamble_kind().is_none());
            assert!(p.link_depths().is_empty() && super::more_robust(m) == "air-1024qam");
        }
        // the least step of at least 7 symbols and a bit (codewords of 2040 bits; data cells x bits a symbol):
        // room 940, 1880; air 5210, 9384, 14076
        for (m, bits) in [("room-bpsk", 940), ("room-qpsk", 1880), ("air-qpsk", 5210), ("air-16qam", 9384), ("air-64qam", 14076)] {
            let least = super::DEPTH_STEPS.into_iter().find(|&k| (k * 2040usize).div_ceil(bits) >= 8).unwrap();
            assert_eq!(d(m), least, "{m}");
        }
        assert_eq!(TxParams::new("narrow-qpsk", None, Some(4), None).unwrap().depth, 4);
    }

    /// Short content, shallower block (DECISIONS D3): never under 2 packets or 8 symbols, all
    /// the packets still in one block; a long content, a depth given and the other profiles
    /// stay as they were. The plan's airtime is the signal's.
    #[test]
    fn short_content_takes_a_shallow_block() {
        let l = crate::header::Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let sent = |m: &str, depth: Option<usize>, bytes: usize| {
            let data: Vec<u8> = (0..bytes).map(|i| (i * 7) as u8).collect();
            let p = TxParams::new(m, None, depth, None).unwrap();
            let stream = crate::tx_stream::TxStream::new(&[&data], &l, crate::packet::CODEC_FILE, &p, 0, 0.3).unwrap();
            let plan = super::airtime_objects(&[&data], &l, &p, 0, 0.3).unwrap();
            assert_eq!(plan, stream.total_samples() as f64 / super::SR, "{m} {bytes}");
            (super::sent_params(&[&data], &l, &p).depth, stream.timeline().len())
        };
        for m in ["narrow-bpsk", "narrow-qpsk", "narrow-16qam"] {
            assert_eq!(sent(m, None, 35), (2, 1), "{m}");
        }
        // the extreme modems (DECISIONS B46), 216 bytes a codeword: 4 symbols at least, a long file in the fewest
        assert_eq!([1_000, 16_000, 20_000, 27_000, 80_000].map(|n| sent("extreme-4096qam", None, n)),
                   [(64, 1), (80, 1), (96, 1), (129, 1), (129, 3)]);
        assert_eq!([1_000, 33_000, 80_000].map(|n| sent("extreme-16384qam", None, n)), [(129, 1), (155, 1), (155, 3)]);
        // one packet on fsk4: one codeword, no repair packet (one_codeword, DESIGN E62)
        assert_eq!(sent("fsk4", None, 35), (1, 1));
        assert_eq!(sent("fsk4", None, 250), (4, 1)); // 3 source packets + 1: as before
        assert_eq!(sent("narrow-bpsk", None, 250), (4, 1)); // 3 source packets + 1
        assert_eq!(sent("narrow-4096qam", None, 35), (4, 1)); // (3 would be 7 symbols)
        assert_eq!(sent("narrow-bpsk", None, 2000).0, 8);
        assert_eq!(sent("narrow-bpsk", Some(8), 35), (8, 1));
        for m in ["room-qpsk", "air-16qam", "air-16qam"] {
            assert_eq!(sent(m, None, 35).0, TxParams::new(m, None, None, None).unwrap().depth, "{m}: its default");
        }
    }

    /// One codeword (DESIGN E62): a one-packet content on fsk4 / M-FSK goes out without a
    /// repair packet; two packets, an OFDM modem or a repair fraction the user chose keep it.
    #[test]
    fn one_packet_on_fsk_is_one_codeword() {
        let l = crate::header::Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let packets = |m: &str, repair: Option<f64>, bytes: usize| {
            let data: Vec<u8> = (0..bytes).map(|i| (i * 7) as u8).collect();
            let p = TxParams::new(m, None, None, repair).unwrap();
            let stream = crate::tx_stream::TxStream::new(&[&data], &l, crate::packet::CODEC_FILE, &p, 0, 0.3).unwrap();
            stream.timeline().iter().map(|b| b.packets.len()).sum::<usize>()
        };
        for m in ["fsk4", "fsk16", "fsk64", "fsk256"] {
            assert_eq!(packets(m, None, 35), 1, "{m}");
            assert_eq!(packets(m, Some(0.1), 35), 2, "{m} with the user's 10 %");
        }
        assert_eq!(packets("fsk16", None, 150), 3); // 2 source packets + 1 repair
        assert_eq!(packets("narrow-bpsk", None, 35), 2);
        assert_eq!(packets("room-bpsk", None, 35), 4);
    }

    /// Which content goes out as a short M-FSK block (PROTOCOL 19.5, TX-23): only what the
    /// apps send for a text, on an M-FSK modem, when it fits a record; and its airtime.
    #[test]
    fn short_record_policy() {
        use crate::filedata::wrap;
        let l = crate::header::Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let p = |m: &str| TxParams::new(m, None, None, None).unwrap();
        let rec = |o: &[u8], m: &str| super::short_record(&[o], &l, &p(m));
        let text = wrap("Привіт, світ".as_bytes(), "message.txt", true, false, false);
        for m in ["fsk16", "fsk64", "fsk256", "ultra-room-fsk16", "ultra-fsk64", "ultra-fsk256"] {
            let r = rec(&text, m).unwrap();
            assert_eq!(r[0] & 0x3F, 0x20 | 12, "KOI8-U, 12 letters");
            // the M-FSK family's repair, the ultrasonic ones too (PROTOCOL 19.6)
            assert_eq!(p(m).repair_fraction, 0.1, "{m}");
        }
        assert_eq!(p("ultra-bpsk").repair_fraction, 0.2);
        assert_eq!(rec(&text, "fsk4"), None);
        assert_eq!(rec(&text, "narrow-bpsk"), None);
        assert_eq!(rec(&wrap(b"1234567890123456789012", "message.txt", true, false, false), "fsk16"), None);
        assert_eq!(rec(&wrap("Привіт, світ".as_bytes(), "notes.txt", true, false, false), "fsk16"), None);
        assert_eq!(rec(&wrap("Привіт, світ".as_bytes(), "message.txt", false, false, false), "fsk16"), None);
        assert_eq!(rec(&wrap(b"hi", "message.txt", true, true, false), "fsk16"), None);
        assert_eq!(rec(&[0xFF, 0x00, 0x12], "fsk16"), None);
        // a picture's layout is not a file
        let pic = crate::header::Layout { mode: 1, width: 64, height: 32, cols: 1, rows: 1 };
        assert_eq!(super::short_record(&[&text], &pic, &p("fsk16")), None);
        // the airtime counts the short block: 0.6 s of silence + 1.376 s + the end sound
        // (TX-25: 0.1 s quiet + 0.3 s)
        let t = super::airtime_objects(&[&text], &l, &p("fsk16"), 0, super::MORE_FRACTION).unwrap();
        assert!((t - (0.6 + 1.376 + 0.4)).abs() < 1e-9, "{t}");
    }
}
