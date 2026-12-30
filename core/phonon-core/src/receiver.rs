//! The batch receiver (PROTOCOL 15): a recording -> preambles -> headers -> parts ->
//! segments (segment.rs) -> the picture's objects; analog and neural pictures through
//! analog.rs. The reasons for its rules: DECISIONS B / C and DESIGN (the first Python
//! receiver's docstrings, tag python-reference-last, python/phonon/pipeline.py, have the
//! longer story).

use std::collections::BTreeMap;

use crate::header::{self, Header, Kind, Layout, Newer};
use crate::ldpc;
use crate::rx::{SharedState, BlockParams, Event, Locked, MemoryNote, RxMemory, RxState};
use crate::segment::{RxModem, SegmentDecoder, MAX_TIMING_STEP};
use crate::{analog, doppler, image, modems, ofdm, signals, sync, ultra};

/// A preamble at least this strong is trusted on its own, also without a header (the
/// segment then keeps the last header's settings, RX-33).
pub const MIN_PREAMBLE_SCORE: f64 = 0.3;
/// A weaker one, down to this score, counts only with a clear blip AND a header that
/// decodes (RX-34, DESIGN E57). Found this weak, a preamble's timing (+-1.3 ms) and offset
/// (+-2 Hz) are still right, and the robust header reads ~4 dB below the score 0.3 (fsk4,
/// simulated); but on the live corpus 87 such findings an hour are speech or noise, 95 %
/// of them with an unclear blip, the rest stopped by the header's RS + CRC.
pub const WEAK_PREAMBLE_SCORE: f64 = 0.15;

/// The search's filter: a strong preamble, or a weak one whose blip is clear.
pub fn search_keeps(score: f64, fast_header: Option<bool>) -> bool {
    score >= MIN_PREAMBLE_SCORE || (score >= WEAK_PREAMBLE_SCORE && fast_header.is_some())
}

/// A weak preamble (or a start mark, a mere 20 ms) whose header did not decode: not one at all.
pub fn weak_unconfirmed(s: &Sync, header: &Option<Header>) -> bool {
    (s.short || s.score < MIN_PREAMBLE_SCORE) && header.is_none()
}
pub const GAP_S: f64 = 0.02;
pub const SYNC_INTERVAL_S: f64 = 30.0;
pub const MAX_CLOCK_PPM: f64 = 300.0;
/// Robust header retries at these timing shifts (ms) when it fails at the preamble's.
pub const HEADER_RETRY_SHIFTS_MS: [f64; 6] = [-4.0, -8.0, -6.0, -2.0, -10.0, 2.0];
const SR: f64 = 48000.0;
const LAYOUT_RAW: u8 = 0;
const LAYOUT_PREVIEW: u8 = 2;
const LAYOUT_FILE: u8 = 3;

fn round_i(x: f64) -> i64 {
    x.round_ties_even() as i64 // a tie goes to the even number (as numpy's round)
}

pub fn n_objects(l: &Layout) -> usize {
    match l.mode {
        LAYOUT_RAW => 1,
        LAYOUT_FILE => (l.width as usize).max(1),
        // codec 3's stream of strips: the grid's high half counts the objects
        crate::picture::LAYOUT_STREAM => l.cols as usize,
        // the same after its preview (object 0); the link's: both in one
        crate::picture::LAYOUT_STREAM_PREVIEW => l.cols as usize + 1, // (picture::is_joined: 0 + 1)
        m => l.cols as usize * l.rows as usize + usize::from(m == LAYOUT_PREVIEW),
    }
}

/// Does this modem's segment begin with a start mark and the short header (0.12 s for 1.23)? The extreme modems (DECISIONS B46)
/// and air from QPSK up: their data needs 5 dB or more over it. air-bpsk's and room's data passes where it is lost (B50, B51).
pub fn starts_short(modem: &str) -> bool {
    modems::of(modem).is_some_and(|m| m.start == Kind::Short)
}

/// The kind of a segment whose start was heard, `short` or not. The project's recordings from before TX-44 have air's modems
/// behind a preamble and the air header; they are what the receiver is measured on, so it reads both.
pub fn heard_kind(modem: &str, short: bool) -> Kind {
    match header_kind(modem) {
        Kind::Short if !short => Kind::Air,
        k => k,
    }
}

pub fn is_live(l: &Layout) -> bool { l.mode == crate::picture::LAYOUT_LIVE }

/// The header kind a modem's segments carry (PROTOCOL 5.2, 6.5).
pub fn header_kind(modem: &str) -> Kind {
    // (the air header: air (E28) and, since TX-7, room (E32: a room's echo broke the fast
    // header in 73 of 100 rooms and the robust one in 24, the air header in none))
    match modems::of(modem) {
        Some(m) if m.start == Kind::Fast && too_narrow_for_fast(modem) => Kind::Robust,
        Some(m) => m.start,
        None => Kind::Robust,
    }
}

/// A width of narrow (ofdm::WIDTHS) that does not hold the fast header's 400-2600 Hz.
pub fn too_narrow_for_fast(modem: &str) -> bool {
    ofdm::split_width(modem).is_some_and(|(_, w)| ofdm::WIDTHS[w].2 < 88)
}

pub use crate::modems::is_ultra;

/// The band a modem occupies in the received audio, Hz (lo, hi): what the apps' waterfall
/// zooms to (ROADMAP "Waterfall band zoom"). Not on air and not used for decoding.
/// fsk4: its four tones plus half a tone spacing on each side; an OFDM modem (also
/// analog and the neural pictures): its profile's band; ultra: shifted up by
/// ULTRA_SHIFT_HZ, as it is sent (PROTOCOL 13). None: a name this core does not know.
pub fn on_air_band_hz(modem: &str) -> Option<(f64, f64)> {
    // (the link's frames too, which are in no list of modems)
    if modems::of(modem).is_some_and(|m| matches!(m.kind, modems::Kind::Mfsk | modems::Kind::Repeated)) {
        return Some(crate::mfsk::band_hz(is_ultra(modem)));
    }
    if modem == "fsk4" {
        let p = signals::FskParams::data();
        return Some((p.base_freq - p.spacing / 2.0, p.base_freq + 3.5 * p.spacing));
    }
    let (lo, hi) = match ofdm::OfdmModem::by_name(modem) {
        Some(m) => m.profile.band_hz,
        None => ofdm::profile(modems::profile(modem))?.band_hz, // (analog and the neural pictures)
    };
    let shift = if is_ultra(modem) { signals::ULTRA_SHIFT_HZ } else { 0.0 };
    Some((lo + shift, hi + shift))
}

/// Is the offset taken off already, by the band's own Doppler tone? The preamble's estimate is only worse then: a room's
/// echo turns it by up to 5 Hz (DESIGN E32).
fn own_pilot(kind: Kind) -> bool {
    matches!(kind, Kind::Air | Kind::Ultra | Kind::Short)
}

/// The frequency offset the data blocks are read with: the preamble's, or 0 after an air
/// header (PROTOCOL 5.2: air and room read with offset 0).
pub fn data_freq_offset(modem: &str, preamble_hz: f64) -> f64 {
    if own_pilot(header_kind(modem)) { 0.0 } else { preamble_hz }
}

/// Samples from a segment's start to its first block: preamble + gap + header + gap; the short kind: start mark + header (3.2).
pub fn sync_samples(kind: Kind) -> i64 {
    if kind == Kind::Short {
        return mark_samples() + header::n_samples(kind) as i64;
    }
    round_i(sync::preamble_seconds() * SR) + 2 * (GAP_S * SR) as i64 + header::n_samples(kind) as i64
}

pub fn mark_samples() -> i64 {
    round_i(signals::MARK_SECONDS * SR)
}

/// Every start in `samples`, in time order: the preambles worth reading a header after, and in the audible band the start marks.
pub fn find_starts(samples: &[f64], ultra: bool) -> Vec<Sync> {
    let mut v: Vec<Sync> = sync::find_all_preambles(samples, WEAK_PREAMBLE_SCORE).into_iter()
        .filter(|s| search_keeps(s.score, s.fast_header))
        .map(|s| Sync { start: s.start as i64, score: s.score, freq_offset_hz: s.freq_offset_hz, fast_header: s.fast_header,
                        span: None, short: false }).collect();
    if !ultra {
        v.extend(sync::find_marks(samples).into_iter().map(|(at, score)| Sync { start: at as i64, score, freq_offset_hz: 0.0,
                                                                                fast_header: None, span: None, short: true }));
        v.sort_by_key(|s| s.start);
    }
    v
}

/// A segment's parameters from its header.
#[derive(Debug, Clone, PartialEq)]
pub struct PartParams {
    pub modem: String,
    pub fec: String,
    pub block: BlockParams,
    /// how its segments start ([`heard_kind`])
    pub kind: Kind,
    /// of live video
    pub live: bool,
}

impl PartParams {
    /// `short`: its start was a start mark ([`Sync::short`]).
    pub fn from_header(h: &Header, short: bool) -> Option<PartParams> {
        let fec = ldpc::name_of(&h.fec)?;
        // (a header's depth is never 0: the transmitter writes the depth it used)
        Some(PartParams { modem: h.modem.clone(), fec: h.fec.clone(), live: is_live(&h.layout), kind: heard_kind(&h.modem, short),
                          block: BlockParams { fec, depth: (h.depth as usize).max(1), rv: h.rv, contents: h.carried.contents(&h.layout),
                                               row: ofdm::OfdmModem::by_name(&h.modem).map_or(0, |m| m.words_row()) } })
    }

    /// The header's `carried` again.
    pub fn carried(&self) -> header::Carried {
        let c = self.block.contents;
        header::Carried { codec: c.codec, first: c.first.unwrap_or(0), rest: c.rest }
    }

    pub fn block_samples(&self, m: &RxModem) -> i64 {
        m.samples_for_bytes(self.block.block_bytes()) as i64
    }

    pub fn blocks_per_segment(&self, m: &RxModem) -> i64 {
        blocks_per_segment(self.block_samples(m))
    }
}

/// Normative (PROTOCOL 3.2): the blocks behind one preamble and header: 30 s of them (30 s / block rounded half up with
/// integers).
pub fn blocks_per_segment(block_samples: i64) -> i64 {
    let interval = (SYNC_INTERVAL_S * 1000.0) as i64 * SR as i64 / 1000;
    ((2 * interval + block_samples) / (2 * block_samples)).clamp(1, 255)
}

/// No more blocks than a segment has (PROTOCOL 5, validation). The receiver keeps a segment's sound until its end: one of
/// 255 blocks was 334 s of it.
fn fits_a_segment(h: &Header) -> bool {
    match (PartParams::from_header(h, true), RxModem::by_name(&h.modem)) {
        (Some(p), Some(m)) => h.n_blocks as i64 <= p.blocks_per_segment(&m),
        _ => true, // (analog and the neural pictures: their own checks)
    }
}

/// A preamble as the receiver uses it (sync.SyncResult with `span` for a postamble
/// moved to its segment's start).
#[derive(Debug, Clone, PartialEq)]
pub struct Sync {
    pub start: i64,
    pub score: f64,
    pub freq_offset_hz: f64,
    pub fast_header: Option<bool>,
    pub span: Option<i64>,
    /// a start mark ([`starts_short`]), not a preamble
    pub short: bool,
}

/// A short header that does not decode is read again so many ms beside its mark: among echoes the strongest arrival is not where the
/// header reads best. Run 79: a burst whose 24 codewords were whole was thrown away, 1 ms beside the header read (DESIGN E114).
/// Only where an arrival stands out: a phone's microphone gives a mark a second that is none, and each try costs it CPU.
const SHORT_RETRY_SHIFTS_MS: [f64; 6] = [-1.0, 1.0, -2.0, 2.0, -3.0, 3.0];

/// What was too new to read, for the message "update the app" (PROTOCOL 16.2): the
/// highest header version seen, else the first unknown modem id or layout; None if a header
/// was read.
pub fn newer_version(h: Option<&Header>, newer: &[Newer]) -> Option<String> {
    if h.is_some() || newer.is_empty() {
        return None;
    }
    let versions: Vec<u8> = newer.iter().filter_map(|n| match n { Newer::Version(v) => Some(*v), _ => None }).collect();
    Some(match versions.iter().max() {
        Some(v) => format!("header v{v}"),
        None => match newer[0] {
            Newer::ModemId(m) => format!("modem id {m}"),
            Newer::Layout(m) => format!("picture layout {m}"),
            Newer::Version(v) => format!("header v{v}"),
        },
    })
}

/// The header after preamble `s` (PROTOCOL 5): (header or None, timing offset). `link`: header::decode_soft.
pub fn read_header(samples: &[f64], s: &Sync, ultra: bool, link: Option<u16>, newer: &mut Vec<Newer>) -> (Option<Header>, f64) {
    let _p = crate::profile::span(crate::profile::Stage::Header);
    let at = s.start + if s.short { mark_samples() } else { round_i(sync::preamble_seconds() * SR) + (GAP_S * SR) as i64 };
    let mut kinds = match s.fast_header {
        Some(true) => vec![Kind::Fast, Kind::Air, Kind::Robust],
        _ => vec![Kind::Robust, Kind::Fast, Kind::Air],
    };
    if ultra {
        kinds = vec![Kind::Ultra]; // the ultrasonic modems have one kind, their own
    } else if s.short {
        kinds = vec![Kind::Short];
    }
    if at >= 0 {
        for &kind in &kinds {
            let df = if own_pilot(kind) { 0.0 } else { s.freq_offset_hz };
            let (h, timing) = header::demodulate(samples, at as usize, df, kind, link, newer);
            if let Some(h) = h {
                let fast = kind != Kind::Robust;
                if (heard_kind(&h.modem, s.short) == kind || (h.postamble && fast)) && is_ultra(&h.modem) == ultra && fits_a_segment(&h) {
                    return (Some(h), timing);
                }
            }
        }
    }
    if kinds[0] == Kind::Short && s.start >= 0 && sync::arrival(samples, s.start as usize) >= sync::WEAK_MARK_THRESHOLD {
        for ms in SHORT_RETRY_SHIFTS_MS {
            let shift = round_i(ms * 1e-3 * SR);
            if at + shift < 0 { continue; }
            let (h, timing) = header::demodulate(samples, (at + shift) as usize, 0.0, Kind::Short, link, newer);
            if let Some(h) = h.filter(|h| (heard_kind(&h.modem, true) == Kind::Short || h.postamble) && !is_ultra(&h.modem) && fits_a_segment(h)) {
                return (Some(h), timing + shift as f64);
            }
        }
    }
    if kinds[0] == Kind::Robust {
        for ms in HEADER_RETRY_SHIFTS_MS {
            let shift = round_i(ms * 1e-3 * SR);
            if at + shift < 0 {
                continue;
            }
            let (h, timing) = header::demodulate(samples, (at + shift) as usize, s.freq_offset_hz, Kind::Robust, link, newer);
            if let Some(h) = h {
                if header_kind(&h.modem) == Kind::Robust && is_ultra(&h.modem) == ultra && fits_a_segment(&h) {
                    return (Some(h), timing + shift as f64);
                }
            }
        }
    }
    (None, 0.0)
}

/// A postamble becomes its segment's start (PROTOCOL 3.5).
fn place_postambles(syncs: &mut [Sync], headers: &mut [(Option<Header>, f64)]) {
    for i in 0..syncs.len() {
        let Some(h) = headers[i].0.clone() else { continue };
        if !h.postamble {
            continue;
        }
        let (Some(pp), Some(m)) = (PartParams::from_header(&h, syncs[i].short), RxModem::by_name(&h.modem)) else { continue };
        let span = h.n_blocks as i64 * pp.block_samples(&m) + sync_samples(pp.kind);
        syncs[i].start -= span;
        syncs[i].score -= 1.0;
        syncs[i].span = Some(span);
        headers[i] = (Some(Header { postamble: false, ..h }), 0.0);
    }
}

/// A clock ratio measured from the preambles' places, if two sound cards can differ by so much
/// (MAX_CLOCK_PPM). Beyond it a preamble was false or stood elsewhere: live, -265 880 ppm was used
/// for a segment's 63 block decodings (audit a1-6).
pub(crate) fn believable_clock(ratio: f64) -> Option<f64> {
    ((ratio - 1.0).abs() * 1e6 <= MAX_CLOCK_PPM).then_some(ratio)
}

/// The clock ratio from a segment's preamble and its postamble (PROTOCOL 3.5), if within
/// MAX_CLOCK_PPM.
fn postamble_clock(pre: &Sync, post: Option<&Sync>) -> Option<f64> {
    let post = post?;
    let span = post.span?;
    if pre.span.is_some() || span == 0 {
        return None;
    }
    believable_clock((post.start + span - pre.start) as f64 / span as f64)
}

/// (slope, intercept) of the least-squares line (np.polyfit(x, y, 1)).
fn line(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let sxy: f64 = x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let sxx: f64 = x.iter().map(|a| (a - mx).powi(2)).sum();
    let b = sxy / sxx;
    (b, my - b * mx)
}

fn key_of(h: &Header) -> (String, String, u8, u8) {
    (h.modem.clone(), h.fec.clone(), h.depth, h.round)
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReceiveError {
    NoPreamble,
    /// preambles found, no header decoded (newer: what was too new)
    NoHeader { preambles: usize, newer: Option<String> },
    NoPacket { codewords: usize, preambles: usize, headers: usize },
    /// only packets in a content codec this receiver lacks (PROTOCOL 8.1)
    UnknownCodec(u8),
    /// a header naming a modem or FEC the core lacks
    NotYet(String),
    /// an analog picture whose meta frame could not be decoded
    AnalogLost,
    /// the recording ends inside an analog picture's body (receive() does not try the ultra
    /// band then: more audio is the answer, not another band)
    AnalogNeedMoreAudio,
}

impl std::fmt::Display for ReceiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ReceiveError::NoPreamble => write!(f, "No preamble found"),
            ReceiveError::NoHeader { newer: Some(w), .. } => write!(
                f, "sent with a NEWER protocol version ({w}; this program reads header v{}): update the program",
                header::VERSION),
            ReceiveError::NoHeader { preambles, .. } => write!(f, "{preambles} preambles found, but no header could be decoded"),
            ReceiveError::NoPacket { codewords, preambles, headers } => write!(
                f, "No valid packet in {codewords} codewords ({preambles} preambles, {headers} headers)"),
            ReceiveError::UnknownCodec(c) => write!(f, "{}", crate::packet::unknown_codec_text(*c)),
            ReceiveError::NotYet(w) => write!(f, "{w}: not in the native core yet"),
            ReceiveError::AnalogLost => write!(f, "analog picture: its meta frame could not be decoded"),
            ReceiveError::AnalogNeedMoreAudio => write!(f, "analog picture: the recording ends inside its body"),
        }
    }
}

/// What a receive gives: the objects and the counters.
#[derive(Debug, Clone, PartialEq)]
pub struct ReceiveResult {
    pub objects: BTreeMap<usize, Option<Vec<u8>>>,
    pub layout: Layout,
    pub codec: u8,
    pub image_id: u16,
    pub payload_len: u32,
    pub modem: String,
    pub fec: String,
    pub interleave_depth: usize,
    pub k: usize,
    pub symbols_received: usize,
    pub source_missing: Vec<usize>,
    pub codewords_total: usize,
    pub codewords_failed: usize,
    pub bytes_corrected: i64,
    pub syncs_found: usize,
    pub headers_ok: usize,
    pub preamble_start_s: f64,
    pub preamble_score: f64,
    pub freq_offset_hz: f64,
    pub timing_drift: f64,
    pub raw_blocks: BTreeMap<i64, Vec<u8>>,
    pub earlier_packets: usize,
    pub partial: BTreeMap<usize, (Vec<u8>, u32)>,
    /// codecs 3 and 4 (strips): for an object in `partial`, which of its bytes are known
    /// (its bytes there are then the whole object, unknown ones 0, not a prefix)
    pub partial_known: BTreeMap<usize, Vec<bool>>,
    /// analog pictures: the carrier SNR from the training symbols
    pub analog_snr_db: Option<f64>,
    /// every object could be put together, but together they are not the picture the
    /// image_id was made from (PROTOCOL 8, crate::whole): `objects` are all None then
    pub damaged: bool,
}

impl ReceiveResult {
    pub fn ok(&self) -> bool {
        !self.damaged && !self.objects.is_empty() && self.objects.values().all(|v| v.is_some())
    }

    /// Single-object transmissions: the object, if complete.
    pub fn payload(&self) -> Option<&Vec<u8>> {
        if self.objects.len() == 1 { self.objects.get(&0).and_then(|v| v.as_ref()) } else { None }
    }
}

/// What a receive call reports besides its result: the events (if listening).
pub struct Outcome {
    pub result: Result<ReceiveResult, ReceiveError>,
    pub events: Vec<Event>,
}

/// The whole receiver: the air pilot's warp undone, receive_band; if nothing, the
/// ultrasonic band shifted down. The audible error wins unless a preamble was found there.
pub fn receive(samples: &[f64], listening: bool, memory: Option<&mut RxMemory>) -> Outcome {
    let mut memory = memory;
    let a = receive_band(&doppler::dewarp(samples, signals::AIR_PILOT_HZ), listening,
                         memory.as_deref_mut(), false);
    if a.result.is_ok() || a.result == Err(ReceiveError::AnalogNeedMoreAudio) {
        return a;
    }
    let u = receive_band(&ultra::to_baseband(samples), listening, memory, true);
    match &u.result {
        Err(ReceiveError::NoPreamble) => {
            // the audible attempt's events and error; the ultra attempt saw nothing
            Outcome { result: a.result, events: a.events.into_iter().chain(u.events).collect() }
        }
        _ => Outcome { result: u.result, events: a.events.into_iter().chain(u.events).collect() },
    }
}

/// The demodulated bytes of every block, by block number (before the FEC).
pub type RawBlocks = BTreeMap<i64, Vec<u8>>;

/// [`receive`] for measurements (sweep.py, I4): the same two bands, no memory, no events,
/// and the demodulated bytes of every block returned beside the result, ALSO when nothing
/// could be decoded (the raw BER of a failed attempt is still a real number). The result's
/// own raw_blocks is left empty: the bytes are returned once, not twice.
pub fn receive_measured(samples: &[f64]) -> (Result<ReceiveResult, ReceiveError>, RawBlocks) {
    let band = |x: &[f64], ultra: bool| {
        let mut raw = RawBlocks::new();
        let r = receive_band_inner(x, false, Target::Measure(&mut raw), ultra, &mut Vec::new());
        (r, raw)
    };
    let a = band(&doppler::dewarp(samples, signals::AIR_PILOT_HZ), false);
    if a.0.is_ok() || a.0 == Err(ReceiveError::AnalogNeedMoreAudio) {
        return a;
    }
    let u = band(&ultra::to_baseband(samples), true);
    // the same choice as receive(): the audible attempt unless the ultra one found a preamble
    if u.0 == Err(ReceiveError::NoPreamble) { a } else { u }
}

/// One band's receiver: preambles, headers, parts, segments, the result.
pub fn receive_band(samples: &[f64], listening: bool, memory: Option<&mut RxMemory>,
                    ultra: bool) -> Outcome {
    let mut events = Vec::new();
    let result = receive_band_inner(samples, listening, Target::Memory(memory), ultra, &mut events);
    Outcome { result, events }
}

/// receive_band for one window of a transmission whose state is already open (the
/// stream's post-processing, stability plan P5): only the segments of picture `image_id`
/// with this layout (the same content cut otherwise is another transmission) are decoded,
/// straight into `st` (its fountain decoders), without RxMemory, which would reset the
/// state's counters at every window.
/// `link`: the two-way link the transmission is of (its headers are read with it, header::decode_soft).
pub fn receive_band_into(samples: &[f64], listening: bool, st: SharedState, image_id: u16, layout: Layout,
                         ultra: bool, link: Option<u16>) -> Outcome {
    let mut events = Vec::new();
    let result = receive_band_inner(samples, listening, Target::State { st, image_id, layout, link }, ultra, &mut events);
    Outcome { result, events }
}

/// Where receive_band puts what it decodes.
enum Target<'a> {
    /// a state from the memory of unfinished pictures (or a fresh one)
    Memory(Option<&'a mut RxMemory>),
    /// this state, for this picture only
    State { st: SharedState, image_id: u16, layout: Layout, link: Option<u16> },
    /// a fresh state that keeps the demodulated bytes, moved here at the end (measurements)
    Measure(&'a mut RawBlocks),
}

fn receive_band_inner(samples: &[f64], listening: bool, target: Target,
                      ultra: bool, events: &mut Vec<Event>) -> Result<ReceiveResult, ReceiveError> {
    let found = find_starts(samples, ultra);
    let link = match &target { Target::State { link, .. } => *link, _ => None };
    let (mut syncs, mut headers, mut newer) = (vec![], vec![], vec![]);
    for s in found {
        let mut nv: Vec<Newer> = vec![];
        let h = read_header(samples, &s, ultra, link, &mut nv);
        if weak_unconfirmed(&s, &h.0) && nv.is_empty() {
            continue; // a weak preamble without a header (nor a newer one): as if never found
        }
        syncs.push(s);
        headers.push(h);
        newer.push(nv);
    }
    if syncs.is_empty() {
        return Err(ReceiveError::NoPreamble);
    }
    let headers_ok = headers.iter().filter(|h| h.0.is_some()).count();
    let only = match &target { Target::State { image_id, layout, .. } => Some((*image_id, *layout)), _ => None };
    let good: Vec<usize> = (0..headers.len())
        .filter(|&i| headers[i].0.as_ref().is_some_and(|h| only.is_none_or(|o| (h.image_id, h.layout) == o)))
        .collect();
    if listening {
        for ((s, (h, _)), nv) in syncs.iter().zip(&headers).zip(&newer) {
            events.push(Event::Preamble { start: s.start, score: s.score, freq_offset_hz: s.freq_offset_hz,
                                          header: h.clone(), newer: newer_version(h.as_ref(), nv),
                                          fast_header: s.fast_header });
        }
    }
    if good.is_empty() {
        let all: Vec<Newer> = newer.into_iter().flatten().collect();
        return Err(ReceiveError::NoHeader { preambles: syncs.len(), newer: newer_version(None, &all) });
    }
    place_postambles(&mut syncs, &mut headers);
    let first = headers[good[0]].0.clone().unwrap();
    if analog::is_analog(&first.modem) {
        // an analog picture: the other receiver
        let (s, timing) = (&syncs[good[0]], headers[good[0]].1);
        let mut rx = analog_receiver(s, &first, timing);
        let mut step = analog_result(samples, s, &first, &mut rx, listening, events);
        if let AnalogStep::Neural = step {
            // (only with defer_neural, which this batch pass does not set)
            let (v, r) = rx.neural_input.take().unwrap_or_default();
            rx.set_rgb(neural_rgb(&first, &v, &r));
            step = analog_result(samples, s, &first, &mut rx, listening, events);
        }
        return match step {
            AnalogStep::Neural => Err(ReceiveError::AnalogLost),
            AnalogStep::Done(r) => Ok(*r),
            AnalogStep::Lost => Err(ReceiveError::AnalogLost),
            AnalogStep::More => Err(ReceiveError::AnalogNeedMoreAudio),
        };
    }
    let image_id = first.image_id;
    let mut layout = first.layout;
    if listening {
        events.push(Event::Layout(layout));
    }
    let same: Vec<usize> = good.iter().copied().filter(|&i| headers[i].0.as_ref().is_some_and(|h| h.image_id == image_id)).collect();
    let part_list = parts_of(&syncs, &headers, same);

    let (mut memory, given, raw_out) = match target {
        Target::Memory(m) => (m, None, None),
        Target::State { st, .. } => (None, Some(st), None),
        Target::Measure(out) => (None, None, Some(out)),
    };
    let keep_raw = raw_out.is_some();
    let (st_rc, note) = match (given, memory.as_deref_mut()) {
        (Some(st), _) => (st, None),
        (None, Some(m)) => m.state(image_id, Some(n_objects(&layout)), listening),
        (None, None) => (Locked::new(RxState { listening, keep_raw, ..Default::default() }), None),
    };
    if let Some(note) = note {
        if listening {
            events.push(Event::Memory { image_id, note });
        }
    }
    let mut st = st_rc.lock();
    st.listening = listening;
    let mut part_params: Vec<PartParams> = Vec::new();
    let mut failure = None;
    // (a session's own state, Target::State, knows where its transmission began)
    let own_session = only.is_some();
    let mut tx_first = 0; // the first part of the transmission going on
    for p_i in 0..part_list.len() {
        let t_from = if p_i > 0 { (syncs[*part_list[p_i - 1].last().unwrap()].start + 1) as f64 } else { f64::NEG_INFINITY };
        let t_to = if p_i + 1 < part_list.len() { syncs[part_list[p_i + 1][0]].start as f64 } else { samples.len() as f64 };
        // the same content sent again in another cut (a file, another FEC): its own layout
        let settings = |p: usize| { let h = headers[part_list[p][0]].0.as_ref().unwrap(); (key_of(h), h.layout) };
        let own = settings(p_i).1;
        // settings this transmission had already, or another layout: the next one begins
        if own != layout || (tx_first..p_i).any(|p| settings(p) == settings(p_i)) {
            tx_first = p_i;
            if !own_session {
                st.next_transmission();
            }
        }
        if own != layout {
            layout = own;
            if listening {
                events.push(Event::Layout(layout));
            }
        }
        st.begin(n_objects(&layout));
        match receive_part(samples, &syncs, &headers, &part_list[p_i], t_from, t_to, &layout, &mut st) {
            Ok(pp) => part_params.push(pp),
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
        events.append(&mut st.events);
        if st.all_complete(n_objects(&layout)) {
            break;
        }
    }
    events.append(&mut st.events);
    let mut result = if let Some(e) = failure {
        Err(e)
    } else if st.objects.is_empty() && st.unknown_codec.is_some() {
        Err(ReceiveError::UnknownCodec(st.unknown_codec.unwrap()))
    } else if st.objects.is_empty() {
        Err(ReceiveError::NoPacket { codewords: st.total, preambles: syncs.len(), headers: headers_ok })
    } else {
        let main = st.main_params.clone().unwrap_or_else(|| part_params[0].clone());
        Ok(make_result(&mut st, &layout, image_id, syncs.len(), headers_ok, &syncs[good[0]], &main))
    };
    events.append(&mut st.events); // (the last check's)
    if let Some(m) = memory {
        // (the state stays in the memory: it was put there by state())
        if result.as_ref().is_ok_and(|r| r.ok()) {
            m.forget(image_id);
        }
    }
    if let Some(out) = raw_out {
        // make_result moved the bytes into the result; a failure left them in the state
        *out = match &mut result {
            Ok(r) => std::mem::take(&mut r.raw_blocks),
            Err(_) => std::mem::take(&mut st.raw_blocks),
        };
    }
    result
}

/// The parts of a picture's segments `idx`: RUNS of segments of one transmission, in time
/// order. A new part begins where the settings change, and where a segment is not at the
/// place the one before it says (another transmission with the same settings): a part has
/// one time grid. Before RX-52 all segments of equal settings were one part, also across a
/// repeat: a preview picture sent twice (settings A, B, A, B) left B without a segment in
/// its time window, and a repeat's segments were looked for on the first one's grid.
fn parts_of(syncs: &[Sync], headers: &[(Option<Header>, f64)], mut idx: Vec<usize>) -> Vec<Vec<usize>> {
    let place = |i: usize| (headers[i].0.as_ref().expect("only segments with a header"), syncs[i].start);
    // (by place, not by when it was found: a postamble stands at its segment's start)
    idx.sort_by_key(|&i| syncs[i].start);
    let mut parts: Vec<Vec<usize>> = vec![];
    for i in idx {
        match parts.last_mut() {
            Some(part) if on_one_grid(place(*part.last().expect("never empty")), place(i), syncs[i].short) => part.push(i),
            _ => parts.push(vec![i]),
        }
    }
    parts
}

/// Whether two segments (header, start) are of one transmission: the same settings and
/// layout, and the second stands where its block number says, counted from the first.
/// `short`: the second one's start.
fn on_one_grid((a, a_start): (&Header, i64), (b, b_start): (&Header, i64), short: bool) -> bool {
    if key_of(a) != key_of(b) || a.layout != b.layout {
        return false;
    }
    let (Some(pp), Some(m)) = (PartParams::from_header(b, short), RxModem::by_name(&b.modem)) else { return true };
    let bps = pp.blocks_per_segment(&m);
    let segments = b.first_block as i64 / bps - a.first_block as i64 / bps;
    let there = segments * (sync_samples(pp.kind) + bps * pp.block_samples(&m));
    let is = b_start - a_start;
    // (10 ms, or a clock error of 300 ppm over a long distance)
    (is - there).abs() as f64 <= 480f64.max(300e-6 * is.abs() as f64)
}

/// The segment that preamble `s` with header `h` begins (a postamble: ends) as (header,
/// start), if it is of the same transmission as `before`; else None: another transmission.
pub fn goes_on(before: &(Header, i64), s: &Sync, h: &Header) -> Option<(Header, i64)> {
    let (mut s, mut h) = ([s.clone()], [(Some(h.clone()), 0.0)]);
    place_postambles(&mut s, &mut h);
    let h = h[0].0.take()?;
    on_one_grid((&before.0, before.1), (&h, s[0].start), s[0].short).then_some((h, s[0].start))
}

/// Every segment of one part (PROTOCOL 3.3).
#[allow(clippy::too_many_arguments)]
fn receive_part(samples: &[f64], syncs: &[Sync], headers: &[(Option<Header>, f64)], idx: &[usize], t_from: f64,
                t_to: f64, layout: &Layout, st: &mut RxState) -> Result<PartParams, ReceiveError> {
    let anchor_i = idx[0];
    let anchor_sync = &syncs[anchor_i];
    let anchor_h = headers[anchor_i].0.as_ref().unwrap();
    let pp = PartParams::from_header(anchor_h, anchor_sync.short)
        .ok_or_else(|| ReceiveError::NotYet(format!("FEC {}", anchor_h.fec)))?;
    let modem = std::sync::Arc::new(RxModem::by_name(&anchor_h.modem)
        .ok_or_else(|| ReceiveError::NotYet(format!("modem {}", anchor_h.modem)))?);
    st.current_params = Some(pp.clone());
    let bps = pp.blocks_per_segment(&modem);
    let block_samples = pp.block_samples(&modem);
    let sync_len = sync_samples(pp.kind);
    let seg_len = sync_len + bps * block_samples;

    // the segment index of every preamble in this part's window, relative to the anchor
    let mut found: BTreeMap<i64, usize> = BTreeMap::new();
    let mut posts: BTreeMap<i64, usize> = BTreeMap::new();
    for (i, s) in syncs.iter().enumerate() {
        if !(t_from <= s.start as f64 && (s.start as f64) < t_to) {
            continue;
        }
        let offset = s.start - anchor_sync.start;
        let j = round_i(offset as f64 / seg_len as f64);
        let on_grid = ((offset - j * seg_len).abs() as f64) <= 200f64.max(200e-6 * offset.abs() as f64);
        if !idx.contains(&i) && !(headers[i].0.is_none() && on_grid) {
            continue;
        }
        if s.span.is_some() {
            posts.insert(j, i);
        }
        if !found.contains_key(&j) || s.score > syncs[found[&j]].score {
            found.insert(j, i);
        }
    }
    if found.is_empty() {
        return Ok(pp); // (two parts found at the same place: the window holds neither)
    }
    let js: Vec<i64> = found.keys().cloned().collect();
    let starts: Vec<f64> = js.iter().map(|j| syncs[found[j]].start as f64).collect();
    let (a, b, clock_ratio) = if js.len() >= 2 {
        let (b, a) = line(&js.iter().map(|&j| j as f64).collect::<Vec<_>>(), &starts);
        (a, b, believable_clock(b / seg_len as f64))
    } else {
        (starts[0] - (js[0] * seg_len) as f64, seg_len as f64, None)
    };
    let clock_guess = if clock_ratio.is_none() && posts.contains_key(&js[0]) {
        postamble_clock(&syncs[found[&js[0]]], Some(&syncs[posts[&js[0]]]))
    } else {
        None
    };
    let j_first = ((t_from.max(-seg_len as f64) - a) / b).floor() as i64;
    let j_last = (js.iter().max().unwrap() + 1).min(((t_to - a) / b).floor() as i64);
    let mut order: Vec<i64> = (j_first..=j_last).collect();
    order.sort_by_key(|&j| (!found.contains_key(&j), j.abs())); // stable

    for j in order {
        let (h, h_timing, seg_start, df) = match found.get(&j) {
            Some(&i) => {
                let s = &syncs[i];
                (headers[i].0.as_ref(), headers[i].1, s.start, data_freq_offset(&anchor_h.modem, s.freq_offset_hz))
            }
            None => (None, 0.0, round_i(a + b * j as f64), data_freq_offset(&anchor_h.modem, anchor_sync.freq_offset_hz)),
        };
        if (seg_start as f64) < t_from || seg_start as f64 >= t_to {
            continue;
        }
        let (n_blocks, first_block) = match h {
            Some(h) if key_of(h) == key_of(anchor_h) => (h.n_blocks as usize, h.first_block as i64),
            _ => (bps as usize, anchor_h.first_block as i64 + j * bps),
        };
        if first_block < 0 {
            continue;
        }
        let start = seg_start + sync_len + round_i(h_timing.clamp(-MAX_TIMING_STEP, MAX_TIMING_STEP));
        // RX-33 (DESIGN E55): a preamble whose header did not decode is weak, and so may be
        // its frequency estimate (live 2026-12-17, ultra-bpsk: -20.8 Hz where the headers
        // said +0.4; the segment decoded as noise, -16 dB, and at +3.5 dB with theirs). Its
        // segment starts with the offset of the nearest preamble of the part whose header
        // decoded; its own is tried on the first block too (the offset may have moved).
        let (df, alt_df) = match found.get(&j) {
            Some(&i) if headers[i].0.is_none() => {
                let near = idx.iter().map(|&k| &syncs[k]).min_by_key(|t| (t.start - seg_start).abs())
                    .map_or(anchor_sync.freq_offset_hz, |t| t.freq_offset_hz);
                (data_freq_offset(&anchor_h.modem, near), Some(df))
            }
            _ => (df, None),
        };
        let mut dec = SegmentDecoder::new(modem.clone(), pp.block, anchor_h.image_id, start, n_blocks, first_block, df,
                                          clock_ratio, clock_guess);
        dec.alt_df = alt_df;
        dec.names = (pp.modem.clone(), pp.fec.clone());
        dec.round = anchor_h.round;
        dec.tag = st.new_tag();
        dec.step(samples, st);
        dec.finish(samples, st);
        if st.all_complete(n_objects(layout)) {
            break;
        }
    }
    Ok(pp)
}

/// The result from the state: objects, counters, the main part's parameters.
pub fn make_result(st: &mut RxState, layout: &Layout, image_id: u16, n_syncs: usize, headers_ok: usize, anchor: &Sync,
               main: &PartParams) -> ReceiveResult {
    let whole = st.settle(n_objects(layout));
    let objects: BTreeMap<usize, Option<Vec<u8>>> = (0..n_objects(layout))
        .map(|o| (o, st.objects.get(&(o as u8)).and_then(|s| s.data()))).collect();
    // every object put together, but not this picture: nothing of it can be trusted
    let damaged = !whole && objects.values().all(|v| v.is_some());
    let objects = if damaged { objects.into_keys().map(|o| (o, None)).collect() } else { objects };
    let first = st.objects.values().next().unwrap().first.clone();
    // (values of object 0 taken first: the loop below changes the objects)
    let obj0 = st.objects.get(&0);
    let payload_len = obj0.map_or(0, |o| o.first.obj_len);
    let mut source_missing = vec![];
    let mut partial = BTreeMap::new();
    let mut partial_known = BTreeMap::new();
    for (&o, s) in st.objects.iter_mut() {
        // An unfinished object is solved for this result only, one at a time: all its K symbols are
        // made for it, also when one packet of it came, and they stayed with the picture (audit
        // a2-12: 89 s of sound kept 4 GB)
        let unfinished = !s.complete();
        if unfinished {
            s.solved = Some(s.decoder.solve());
        }
        if o == 0 {
            let known = &s.solved.as_ref().unwrap().1;
            source_missing = known.iter().enumerate().filter(|(_, &k)| !k).map(|(i, _)| i).collect();
        }
        if objects.get(&(o as usize)).is_some_and(|v| v.is_some()) {
            continue;
        }
        if crate::packet::is_strip_codec(s.first.codec) && crate::picture::is_stream(layout.mode) {
            // every known byte, holes included: the strips are decoded around them
            let (data, known) = s.masked(true);
            partial.insert(o as usize, (data, s.first.obj_len));
            partial_known.insert(o as usize, known);
        } else if let Some(p) = s.prefix() {
            partial.insert(o as usize, (p, s.first.obj_len));
        }
        if unfinished {
            s.solved = None;
        }
    }
    ReceiveResult {
        layout: *layout,
        codec: first.codec,
        image_id,
        payload_len,
        modem: main.modem.clone(),
        fec: main.fec.clone(),
        interleave_depth: main.block.depth,
        k: st.objects.values().map(|o| o.k()).sum(),
        symbols_received: st.objects.values().map(|o| o.decoder.n_received()).sum(),
        source_missing,
        codewords_total: st.total,
        codewords_failed: st.failed,
        bytes_corrected: st.corrected,
        syncs_found: n_syncs,
        headers_ok,
        preamble_start_s: anchor.start as f64 / SR,
        preamble_score: anchor.score,
        freq_offset_hz: anchor.freq_offset_hz,
        timing_drift: st.max_drift,
        // (taken, not copied: the state ends with its result)
        raw_blocks: std::mem::take(&mut st.raw_blocks),
        earlier_packets: st.n_before,
        partial,
        partial_known,
        objects,
        analog_snr_db: None,
        damaged,
    }
}

/// For the comparison tests: a MemoryNote's (packets, known, k).
pub fn note_parts(n: &MemoryNote) -> (usize, Vec<(u8, u16)>, Vec<(u8, usize)>) {
    (n.packets, n.known.clone(), n.k.clone())
}

/// The analog receiver for the picture after preamble s / header h (PROTOCOL 12).
pub fn analog_receiver(s: &Sync, h: &Header, timing: f64) -> analog::Receiver {
    let data = s.start + sync_samples(header_kind(&h.modem)) + round_i(timing.clamp(-MAX_TIMING_STEP, MAX_TIMING_STEP));
    analog::Receiver::new(h.clone(), data, data_freq_offset(&h.modem, s.freq_offset_hz))
}

/// What one analog_result call gives.
pub enum AnalogStep {
    Lost,
    /// the body is not all there yet
    More,
    /// a neural picture's body is all there, its decoder deferred (Receiver::defer_neural):
    /// run neural_rgb on rx.neural_input, rx.set_rgb, then analog_result again
    Neural,
    Done(Box<ReceiveResult>),
}

/// The deferred neural decoder (AnalogStep::Neural): the picture's RGB bytes.
pub fn neural_rgb(h: &Header, vals: &[crate::jscc::Complex64], rel: &[f64]) -> Vec<u8> {
    crate::jscc::picture(&h.modem, h.layout.width as usize, h.layout.height as usize, vals, rel)
}

/// Feeds the analog receiver; the result with the picture as a PNG
/// object once the body is complete ("analog_progress" events while it grows).
pub fn analog_result(samples: &[f64], s: &Sync, h: &Header, rx: &mut analog::Receiver, listening: bool,
                     events: &mut Vec<Event>) -> AnalogStep {
    let shown = rx.step(samples);
    if rx.lost {
        return AnalogStep::Lost;
    }
    let (w, hh) = (h.layout.width as usize, h.layout.height as usize);
    if !rx.finished {
        if let (Some(p), true) = (shown, listening) {
            // (never an error here: header::check_layout gave the size)
            events.extend(image::png_rgb(&p.rgb, w, hh).ok().map(|data| Event::AnalogProgress { obj: 0, data }));
        }
        return AnalogStep::More;
    }
    if rx.neural_input.is_some() && rx.result.as_ref().is_some_and(|p| p.rgb.is_empty()) {
        return AnalogStep::Neural;
    }
    let pic = rx.result.as_ref().unwrap();
    let Ok(png) = image::png_rgb(&pic.rgb, w, hh) else { return AnalogStep::Lost };
    if listening {
        events.push(Event::Layout(h.layout));
        events.push(Event::Object { obj: 0, data: png.clone() });
    }
    let payload_len = png.len() as u32;
    let mut objects = BTreeMap::new();
    objects.insert(0, Some(png));
    AnalogStep::Done(Box::new(ReceiveResult {
        objects, layout: h.layout, codec: crate::packet::CODEC_WEBP, image_id: h.image_id, payload_len,
        modem: h.modem.clone(), fec: "analog".into(), interleave_depth: 1, k: 0, symbols_received: 0,
        source_missing: vec![], codewords_total: 0, codewords_failed: 0, bytes_corrected: 0, syncs_found: 1,
        headers_ok: 1, preamble_start_s: s.start as f64 / SR, preamble_score: s.score, freq_offset_hz: s.freq_offset_hz,
        timing_drift: 0.0, raw_blocks: BTreeMap::new(), earlier_packets: 0, partial: BTreeMap::new(), partial_known: BTreeMap::new(),
        analog_snr_db: Some(pic.snr_db),
        damaged: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_impossible_clock_is_not_believed() {
        assert_eq!(believable_clock(1.0 + 30e-6), Some(1.0 + 30e-6));
        assert_eq!(believable_clock(1.0 - 299e-6), Some(1.0 - 299e-6));
        for r in [1.0 + 301e-6, 1.0 - 0.265880, f64::NAN, f64::INFINITY] {
            assert_eq!(believable_clock(r), None, "{r}");
        }
    }
    use crate::channel::Rng;
    use crate::packet::CODEC_WEBP;
    use crate::tx::{self, TxParams};
    use crate::tx_stream::TxStream;

    fn signal(modem: &str) -> (Vec<u8>, TxStream, Vec<f64>) {
        signal_rv(modem, 0)
    }

    /// Every modem on air has a band for the waterfall, inside 0-24 kHz; ultra up near
    /// ultrasound, fsk4 around its tones.
    #[test]
    fn every_modem_has_its_band() {
        for m in header::MODEM_IDS.iter().flatten() {
            let (lo, hi) = on_air_band_hz(m).unwrap_or_else(|| panic!("{m}: no band"));
            assert!(0.0 < lo && lo < hi && hi < 24000.0, "{m}: {lo}..{hi}");
        }
        assert_eq!(on_air_band_hz("fsk4"), Some((875.0, 1875.0)));
        assert_eq!(on_air_band_hz("narrow-qpsk"), Some((400.0, 2600.0)));
        assert_eq!(on_air_band_hz("narrow-64qam"), Some((400.0, 2625.0)));
        assert_eq!(on_air_band_hz("ultra-bpsk"), Some((17400.0, 20400.0)));
        // the link's frames, which are in no list of modems: where their tones and carriers are, not all of the room's band
        assert_eq!(on_air_band_hz("room-fsk16"), Some((500.0, 2500.0)));
        assert_eq!(on_air_band_hz("room-qpsk-x7"), Some((500.0, 2500.0)));
        assert_eq!(on_air_band_hz("ultra-qpsk-x7"), Some((17500.0, 19500.0)));
        assert_eq!(on_air_band_hz("nothing"), None);
    }

    /// The test payload sent with redundancy version `rv` (PROTOCOL 7.2).
    fn signal_rv(modem: &str, rv: u8) -> (Vec<u8>, TxStream, Vec<f64>) {
        let payload: Vec<u8> = (0..2000u32).map(|i| (i * 13 % 251) as u8).collect();
        let raw = Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 };
        let mut p = TxParams::new(modem, None, None, None).unwrap();
        p.set_rv(rv).unwrap();
        let s = TxStream::new(&[&payload], &raw, CODEC_WEBP, &p, 0, tx::MORE_FRACTION).unwrap();
        let (sig, _) = TxStream::new(&[&payload], &raw, CODEC_WEBP, &p, 0, tx::MORE_FRACTION).unwrap().collect().unwrap();
        (payload, s, sig)
    }

    /// Among close echoes with much noise the strongest arrival is not where a short header reads best (run 79, DESIGN E114): beside its mark
    /// half as many again are read, and none of them is another modem's.
    #[test]
    fn a_short_header_is_read_beside_its_mark() {
        let (_, _, sig) = signal("air-16qam");
        let sig = &sig[..60000];
        let (mut at_mark, mut beside) = (0, 0);
        for seed in 0..60 {
            let mut r = Rng::new(seed);
            let taps: Vec<(usize, f64)> = (0..12).map(|i| {
                let ms = if i == 0 { 0.0 } else { r.uniform() * 12.0 };
                ((ms * 48.0) as usize, r.normal() * (-ms / 1.5).exp())
            }).collect();
            let mut y: Vec<f64> = (0..sig.len()).map(|i| taps.iter().filter(|t| t.0 <= i).map(|t| t.1 * sig[i - t.0]).sum()).collect();
            let g = crate::channel::noise_sigma(crate::channel::active_power(&y), 3.0);
            for v in &mut y { *v += g * r.normal(); }
            for (at, score) in sync::find_marks(&y) {
                let s = Sync { start: at as i64, freq_offset_hz: 0.0, short: true, score, fast_header: None, span: None };
                at_mark += header::demodulate(&y, at + mark_samples() as usize, 0.0, Kind::Short, None, &mut vec![]).0.is_some() as u32;
                if let (Some(h), _) = read_header(&y, &s, false, None, &mut vec![]) {
                    assert_eq!(h.modem, "air-16qam");
                    beside += 1;
                }
            }
        }
        println!("at the mark {at_mark}, beside it too {beside}, of 60");
        assert!(beside >= at_mark + 5, "{at_mark} {beside}");
    }

    /// receive_measured (sweep.py's BER): on a clean signal every block it demodulated
    /// equals the transmitter's block_bytes, and the result still has the payload.
    #[test]
    fn measured_blocks_equal_sent_blocks() {
        for modem in ["fsk4", "narrow-qpsk"] {
            let (payload, s, sig) = signal(modem);
            let (r, raw) = receive_measured(&sig);
            let r = r.expect(modem);
            assert_eq!(r.payload(), Some(&payload), "{modem}");
            assert!(r.raw_blocks.is_empty(), "{modem}: the bytes are returned once");
            assert!(!raw.is_empty(), "{modem}");
            for (b, data) in &raw {
                assert_eq!(Some(data), s.block_bytes(*b as usize).as_ref(), "{modem} block {b}");
            }
        }
    }

    /// A failed attempt still returns what it demodulated: the blocks are replaced by
    /// noise (preambles and headers kept), so no packet survives, but every block was read.
    #[test]
    fn measured_blocks_returned_on_failure() {
        let (_, s, mut sig) = signal("narrow-qpsk");
        let mut rng = Rng::new(7);
        for b in s.timeline() {
            for x in &mut sig[b.start..b.end] {
                *x = 0.1 * rng.normal();
            }
        }
        let (r, raw) = receive_measured(&sig);
        assert!(matches!(r, Err(ReceiveError::NoPacket { .. })), "{:?}", r.err());
        assert_eq!(raw.len(), s.timeline().len(), "every block demodulated");
        assert_ne!(raw[&0], s.block_bytes(0).unwrap());
    }

    /// Chase combining (crate::chase): at an SNR where two receptions of the same
    /// transmission each give no packet at all (so taking the codewords either decoded,
    /// as before, gives nothing either), the second one, received with the first in
    /// memory, decodes the picture.
    #[test]
    fn a_repeat_combines_with_the_lost_codewords_of_the_first() {
        use crate::channel::{active_power, Channel, ChannelParams};
        let (payload, _, sig) = signal("narrow-qpsk");
        let mut x = vec![0.0; 48000];
        x.extend(&sig);
        x.extend(vec![0.0; 48000]);
        let power = active_power(&x);
        let noisy = |snr: f64, seed: u64| Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power,
                                                                       seed, ..Default::default() }, &x);
        let nothing = |y: &[f64]| matches!(receive(y, false, None).result, Err(ReceiveError::NoPacket { .. }));
        // the highest SNR (0.5 dB steps) where both receptions alone give nothing
        let snr = (0..20).map(|i| 6.0 - 0.5 * i as f64)
            .find(|&snr| nothing(&noisy(snr, 1)) && nothing(&noisy(snr, 2)))
            .expect("an SNR where one reception gives nothing");
        let mut memory = RxMemory::default();
        let first = receive(&noisy(snr, 1), false, Some(&mut memory));
        assert!(first.result.is_err(), "{snr} dB");
        let second = receive(&noisy(snr, 2), false, Some(&mut memory)).result;
        let r = second.unwrap_or_else(|e| panic!("{snr} dB: the repeat did not decode: {e:?}"));
        assert_eq!(r.payload(), Some(&payload), "{snr} dB");
    }

    /// Incremental redundancy (DECISIONS D5): at the highest SNR where a repeat of the
    /// same version (rv 0 twice: chase) still loses the picture, a repeat with rv 2 (new
    /// parity) decodes it. And a listener who hears only a repeat: rv 3 alone decodes on a
    /// clean channel (it holds the message bits), rv 2 alone gives nothing (parity).
    #[test]
    fn a_repeat_with_another_version_decodes_where_chase_does_not() {
        use crate::channel::{active_power, Channel, ChannelParams};
        let (payload, _, sig0) = signal_rv("narrow-qpsk", 0);
        let (_, _, sig2) = signal_rv("narrow-qpsk", 2);
        let pad = |s: &[f64]| [vec![0.0; 48000], s.to_vec(), vec![0.0; 48000]].concat();
        let (x0, x2) = (pad(&sig0), pad(&sig2));
        let power = active_power(&x0);
        let noisy = |x: &[f64], snr: f64, seed: u64| Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power,
                                                                                  seed, ..Default::default() }, x);
        // whether a listener has the whole picture after both (a part of it is Ok too)
        let whole = |first: &[f64], second: &[f64], snr: f64| {
            let mut memory = RxMemory::default();
            [(first, 1), (second, 2)].into_iter().any(|(x, seed)| receive(&noisy(x, snr, seed), false, Some(&mut memory))
                .result.is_ok_and(|r| r.payload() == Some(&payload)))
        };
        let snr = (0..20).map(|i| 4.0 - 0.5 * i as f64)
            .find(|&snr| !whole(&x0, &x0, snr))
            .expect("an SNR where chase loses the picture");
        println!("chase loses it at {snr} dB");
        assert!(whole(&x0, &x2, snr), "{snr} dB: rv 0 + rv 2 did not decode");
        // a late listener
        let (_, _, sig3) = signal_rv("narrow-qpsk", 3);
        let r = receive(&pad(&sig3), false, None).result.expect("rv 3 alone, clean");
        assert_eq!(r.payload(), Some(&payload));
        assert!(matches!(receive(&x2, false, None).result, Err(ReceiveError::NoPacket { .. })), "rv 2 alone");
    }
}
