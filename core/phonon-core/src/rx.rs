//! The receiver after demodulation (PROTOCOL 15): a demodulated block -> its codewords
//! -> packets -> the fountain decoder of each object; the memory of incomplete pictures
//! across transmissions. The first Python receiver gave the same events and counters
//! (compared until 2026-12-04, tag python-reference-last).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use rustfft::num_complex::Complex64;

use crate::fountain::Decoder;
use crate::interleave::deinterleave;
use crate::packet::{self, Packet, CODEC_FILE, CODEC_WEBP, MAX_K};
use crate::{ldpc, rs};

/// A byte with quality below this is an RS erasure.
pub const ERASURE_THRESHOLD: f64 = 0.4;
/// A file's object 0: "partial" events for its first this many source symbols (the name).
pub const FILE_PARTIALS: usize = 3;
/// A "partial" event each time a picture's received start grows by 10 % of K.
pub const PARTIAL_STEP: f64 = 0.1;
/// Pictures RxMemory keeps (the oldest is dropped).
pub const MAX_IMAGES: usize = 8;

/// The FEC of a transmission (ProtocolParams.fec / rs_parity).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fec {
    Rs { parity: usize },
    Ldpc { k: usize },
}

/// What the receiver needs of ProtocolParams for one block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockParams {
    pub fec: Fec,
    pub depth: usize,
    pub use_erasures: bool,
}

impl BlockParams {
    pub fn block_bytes(&self) -> usize {
        self.depth * ldpc::CODEWORD_BYTES
    }

    /// Bytes of one packet (one codeword's message).
    pub fn packet_size(&self) -> usize {
        match self.fec {
            Fec::Ldpc { k } => k / 8,
            Fec::Rs { parity } => ldpc::CODEWORD_BYTES - parity,
        }
    }

    pub fn symbol_size(&self) -> usize {
        packet::data_size(self.packet_size())
    }
}

/// Decode the `depth` codewords of one demodulated block (data and quality per byte,
/// 8 LLRs per byte). Returns (message or None, corrected bytes) per codeword, in
/// codeword order; corrected = -1 for a failure.
pub fn fec_decode_block(data: &[u8], quality: &[f64], llr: &[f64], p: &BlockParams,
                        threads: usize) -> Vec<(Option<Vec<u8>>, i64)> {
    let depth = p.depth;
    match p.fec {
        Fec::Ldpc { k } => {
            // the same reordering as the bytes: byte i of codeword c is block byte i * depth + c,
            // and its 8 soft bits travel with it
            let n_bytes = p.block_bytes() / depth;
            let mut cw_llr = vec![0.0; depth * n_bytes * 8];
            for c in 0..depth {
                for i in 0..n_bytes {
                    let src = (i * depth + c) * 8;
                    let dst = (c * n_bytes + i) * 8;
                    cw_llr[dst..dst + 8].copy_from_slice(&llr[src..src + 8]);
                }
            }
            let code = ldpc::code(k).expect("a known LDPC code");
            let results = code.decode_many(&cw_llr, threads);
            results.into_iter().enumerate().map(|(c, (msg, _))| {
                let fixed = match &msg {
                    // bytes that differ from the plain hard decision at the message positions
                    Some(m) => {
                        let cw = &cw_llr[c * ldpc::N..(c + 1) * ldpc::N];
                        let mut hard = vec![0u8; k / 8];
                        for (j, &pos) in code.info.iter().enumerate() {
                            if cw[pos as usize] < 0.0 {
                                hard[j / 8] |= 0x80 >> (j % 8);
                            }
                        }
                        hard.iter().zip(m).filter(|(a, b)| a != b).count() as i64
                    }
                    None => 0,
                };
                (msg, fixed)
            }).collect()
        }
        Fec::Rs { parity } => {
            let codewords = deinterleave(data, depth);
            codewords.iter().enumerate().map(|(c, cw)| {
                let erasures: Option<Vec<usize>> = if p.use_erasures {
                    Some((0..cw.len()).filter(|&i| quality[i * depth + c] < ERASURE_THRESHOLD).collect())
                } else {
                    None
                };
                match rs::decode(cw, parity, erasures.as_deref()) {
                    Some((m, n)) => (Some(m), n as i64),
                    None => (None, -1),
                }
            }).collect()
        }
    }
}

/// Everything collected for one object.
#[derive(Clone)]
pub struct ObjectState {
    pub first: Packet,
    pub decoder: Decoder,
    pub symbol_size: usize,
    /// (source symbols, known) once solved
    pub solved: Option<(Vec<Vec<u8>>, Vec<bool>)>,
    /// source symbols in the last "partial" event
    pub partial_reported: usize,
}

impl ObjectState {
    fn new(first: Packet, p: &BlockParams) -> Option<ObjectState> {
        let k = packet::n_source(first.obj_len as usize, p.packet_size());
        let decoder = Decoder::new(k, p.symbol_size(), first.image_id).ok()?;
        Some(ObjectState { first, decoder, symbol_size: p.symbol_size(), solved: None, partial_reported: 0 })
    }

    pub fn k(&self) -> usize {
        self.decoder.k()
    }

    /// true = every source symbol known. Solves once, when the decoder's rank reaches K
    /// (it knows its rank at every moment); a complete object is never solved again, an
    /// incomplete one costs nothing here (this runs after every piece of audio).
    pub fn try_solve(&mut self) -> bool {
        if !self.complete() && self.decoder.rank() == self.decoder.k() {
            self.solved = Some(self.decoder.solve());
        }
        self.complete()
    }

    pub fn complete(&self) -> bool {
        matches!(&self.solved, Some((_, known)) if known.iter().all(|&k| k))
    }

    /// The object's bytes, if complete.
    pub fn data(&self) -> Option<Vec<u8>> {
        if !self.complete() {
            return None;
        }
        let (src, _) = self.solved.as_ref().unwrap();
        let mut out: Vec<u8> = src.concat();
        out.truncate(self.first.obj_len as usize);
        Some(out)
    }

    /// (n, bytes): the first n source symbols received directly, in order; no solving.
    pub fn quick_prefix(&self) -> (usize, Option<Vec<u8>>) {
        let sym = self.decoder.symbols();
        let mut n = 0;
        while n < self.decoder.k() && sym.contains_key(&(n as u16)) {
            n += 1;
        }
        if n == 0 {
            return (0, None);
        }
        let mut out: Vec<u8> = (0..n).flat_map(|i| sym[&(i as u16)].iter().cloned()).collect();
        out.truncate(self.first.obj_len as usize);
        (n, Some(out))
    }

    /// EXPERIMENT (branch exp/damaged-preview): every source symbol known so far, zeros in
    /// the holes, cut to the object's length, with the missing byte ranges [start, end).
    /// None if nothing is known beyond the first gap (then [`prefix`] says all there is) or
    /// the object is complete. A WebP decoder draws garbage after a hole (its arithmetic
    /// coder loses step); the shell decides which rows are exact (decoded twice with other
    /// fillers) and marks the picture damaged.
    pub fn damaged(&mut self) -> Option<Damaged> {
        if self.complete() {
            return None;
        }
        if self.solved.is_none() {
            self.solved = Some(self.decoder.solve());
        }
        let (src, known) = self.solved.as_ref().unwrap();
        let first_gap = known.iter().position(|&k| !k)?;
        if !known[first_gap..].iter().any(|&k| k) {
            return None;                        // only a prefix: nothing new to show
        }
        let len = self.first.obj_len as usize;
        let n = self.symbol_size;
        let mut data = Vec::with_capacity(known.len() * n);
        let mut missing: Vec<(u32, u32)> = Vec::new();
        for (i, (s, &k)) in src.iter().zip(known).enumerate() {
            if k {
                data.extend_from_slice(s);
            } else {
                data.extend(std::iter::repeat_n(0u8, n));
                let (a, b) = ((i * n).min(len) as u32, ((i + 1) * n).min(len) as u32);
                match missing.last_mut() {
                    Some(last) if last.1 == a => last.1 = b,
                    _ if a < b => missing.push((a, b)),
                    _ => {}
                }
            }
        }
        data.truncate(len);
        Some(Damaged { data, missing, missing_symbols: known.iter().filter(|&&k| !k).count(), k: known.len() })
    }

    /// The first bytes known without a gap (for an incomplete object); None if the
    /// first symbol is missing.
    pub fn prefix(&mut self) -> Option<Vec<u8>> {
        if self.solved.is_none() {
            self.solved = Some(self.decoder.solve());
        }
        let (src, known) = self.solved.as_ref().unwrap();
        let n = known.iter().position(|&k| !k).unwrap_or(known.len());
        if n == 0 {
            return None;
        }
        let mut out: Vec<u8> = src[..n].concat();
        out.truncate(self.first.obj_len as usize);
        Some(out)
    }
}

/// An incomplete object with holes (EXPERIMENT, [`ObjectState::damaged`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Damaged {
    /// the object's length, zeros where symbols are missing
    pub data: Vec<u8>,
    /// missing byte ranges [start, end), ascending
    pub missing: Vec<(u32, u32)>,
    pub missing_symbols: usize,
    pub k: usize,
}

/// How easily a codeword decoded, from the bytes its FEC corrected (receiver display,
/// not normative): 0 = easily (large margin), 1 = with some margin, 2 = at the edge.
/// LDPC: the corrected share of the packet's bytes, <= 2 % / <= 16 % / more. Measured on
/// all live recordings (ldpc12, 2026-12-05): extra noise a codeword still decoded under,
/// median 6.5 dB with 0 bytes corrected, 2.8 dB at 3-5 %, 1.5 dB at 9-16 %, 0.75-1 dB above
/// (the iteration count told it worse: only 0 / 1-2 / more). RS (not measured): it corrects
/// at most parity / 2 bytes; <= 1/8 of that / <= 1/2 / more.
pub fn margin_class(n_fixed: i64, p: &BlockParams) -> u8 {
    let n = n_fixed.max(0) as f64;
    let (easy, some) = match p.fec {
        Fec::Ldpc { k } => (0.02 * (k / 8) as f64, 0.16 * (k / 8) as f64),
        Fec::Rs { parity } => (parity as f64 / 16.0, parity as f64 / 4.0),
    };
    if n <= easy { 0 } else if n <= some { 1 } else { 2 }
}

/// What the live display is told (pipeline's emit kinds "packet", "object", "partial",
/// "block", "codeword_failed").
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// a packet decoded; `margin` = how easily its codeword decoded ([`margin_class`])
    Packet { obj: u8, esi: u16, k: usize, block: i64, margin: u8 },
    Object { obj: u8, data: Vec<u8> },
    Partial { obj: u8, data: Vec<u8>, length: u32 },
    /// how a block went, for the receiver display (rx_status)
    Block { block: i64, ok: usize, n: usize, snr_db: Option<f64>, modem: String, fec: String,
            /// its points, for the live constellation view
            view: crate::ofdm_rx::Constellation },
    /// a codeword even the second pass could not save
    CodewordFailed { block: i64, index: usize },
    /// a preamble and its header (None: not decoded; newer: what was too new)
    Preamble { start: i64, score: f64, freq_offset_hz: f64, header: Option<crate::header::Header>,
               newer: Option<String>, fast_header: Option<bool> },
    /// the picture's layout, from the first header
    Layout(crate::header::Layout),
    /// this picture was heard before (RxMemory)
    Memory { image_id: u16, note: MemoryNote },
    /// an analog picture growing while its body arrives (PNG; rows not received: grey)
    AnalogProgress { obj: u8, data: Vec<u8> },
    /// a picture this band received complete is heard again (a beacon, "send again", the
    /// same picture once more): skipped, nothing new in it; once per segment header heard
    Repeat { image_id: u16 },
}

/// What the receiver has collected so far, over all parts and segments (_RxState).
/// (Clone + Send: the post-processing decodes a copy on its own thread, stream.rs)
#[derive(Default, Clone)]
pub struct RxState {
    /// by object number (a BTreeMap: the highest object = the last key)
    pub objects: BTreeMap<u8, ObjectState>,
    /// The demodulated bytes of every block, for measurements (BER) only: kept when
    /// keep_raw is set (receive_measured: sweeps), else empty. Nothing decodes from them, and
    /// over a long transmission they grow to tens of MB (stability plan 5.5).
    pub raw_blocks: BTreeMap<i64, Vec<u8>>,
    pub keep_raw: bool,
    pub total: usize,
    pub failed: usize,
    pub corrected: i64,
    pub max_drift: f64,
    /// the parameters of the part being decoded now (set by the caller), and of the part
    /// that carries the main picture (the highest object)
    pub current_params: Option<crate::receiver::PartParams>,
    pub main_params: Option<crate::receiver::PartParams>,
    /// false = nobody listens: no events (pipeline: emit is _no_events)
    pub listening: bool,
    pub events: Vec<Event>,
    pub reported: BTreeSet<u8>,
    /// packets from earlier transmissions (RxMemory)
    pub n_before: usize,
    /// a packet in a codec this receiver lacks (packet::is_known_codec)
    pub unknown_codec: Option<u8>,
}

impl RxState {
    pub fn all_complete(&mut self, n_objects: usize) -> bool {
        self.objects.len() == n_objects && self.objects.values_mut().all(|o| o.try_solve())
    }

    /// Whether add_codeword would take this codeword (true) or not: it depends on the
    /// codeword alone, not on the state (the second pass decides on its own thread and
    /// the receiver adds them later, segment.rs).
    pub fn codeword_usable(message: Option<&[u8]>, p: &BlockParams, image_id: u16) -> bool {
        let Some(pkt) = message.and_then(packet::parse_packet) else { return false };
        let k = packet::n_source(pkt.obj_len as usize, p.packet_size());
        pkt.image_id == image_id && k <= MAX_K && (!packet::is_known_codec(pkt.codec) || k >= 1)
    }

    /// Hand one decoded codeword to the fountain decoder (_add_codeword). false = not
    /// usable (no packet, another picture, an object above the K limit).
    pub fn add_codeword(&mut self, message: Option<&[u8]>, n_fixed: i64, p: &BlockParams,
                        image_id: u16, block: i64) -> bool {
        let _p = crate::profile::span(crate::profile::Stage::Fountain);
        let Some(pkt) = message.and_then(packet::parse_packet) else { return false };
        if pkt.image_id != image_id || packet::n_source(pkt.obj_len as usize, p.packet_size()) > MAX_K {
            return false;
        }
        if !packet::is_known_codec(pkt.codec) {
            // a newer format (PROTOCOL 8.1): never decoded as WebP; the codeword was fine
            self.unknown_codec = Some(pkt.codec);
            return true;
        }
        self.corrected += n_fixed;
        let obj = pkt.obj;
        let stale = matches!(self.objects.get(&obj),
                             Some(o) if o.first.obj_len != pkt.obj_len || o.symbol_size != p.symbol_size());
        if stale {
            // remembered packets of another size (sent with another FEC): start over
            self.objects.remove(&obj);
        }
        if !self.objects.contains_key(&obj) {
            let Some(o) = ObjectState::new(pkt.clone(), p) else { return false };
            self.objects.insert(obj, o);
        }
        let o = self.objects.get_mut(&obj).unwrap();
        o.decoder.add(pkt.esi, &pkt.data);
        if Some(&obj) == self.objects.keys().next_back() {
            self.main_params = self.current_params.clone();
        }
        if !self.listening {
            return true;
        }
        let o = self.objects.get_mut(&obj).unwrap();
        let k = o.k();
        self.events.push(Event::Packet { obj, esi: pkt.esi, k, block, margin: margin_class(n_fixed, p) });
        if !self.reported.contains(&obj) && o.decoder.n_received() >= k && o.try_solve() {
            self.reported.insert(obj);
            let data = o.data().unwrap();
            self.events.push(Event::Object { obj, data });
        } else if !self.reported.contains(&obj) && (pkt.esi as usize) < k
            && (pkt.codec == CODEC_WEBP || (pkt.codec == CODEC_FILE && obj == 0)) {
            let (n, data) = o.quick_prefix();
            // a picture: every PARTIAL_STEP of K (progressive display); a file: its first
            // 1..FILE_PARTIALS source symbols only (enough for its name: filedata::peek)
            let due = if pkt.codec == CODEC_WEBP {
                n >= o.partial_reported + ((PARTIAL_STEP * k as f64) as usize).max(2)
            } else {
                n > o.partial_reported && n <= FILE_PARTIALS
            };
            if due {
                o.partial_reported = n;
                let length = o.first.obj_len;
                self.events.push(Event::Partial { obj, data: data.unwrap(), length });
            }
        }
        true
    }

    fn packets(&self) -> usize {
        self.objects.values().map(|o| o.decoder.n_received()).sum()
    }
}

/// A value several owners hold at once, possibly on different threads (DECISIONS I1).
/// Rust idiom: `Arc` = shared ownership across threads (freed when the last owner drops
/// it), `Mutex` = one thread at a time; each user takes [`Locked::lock`] for as long as it
/// works on the value, and the guard it gets unlocks when it goes out of scope.
///
/// Lock order, to never deadlock: the memory ([`RxMemory`]) before a picture's state,
/// never a state's lock while waiting for the memory's. A lock is not re-entrant: a
/// second `lock()` of the same value while the first guard lives blocks for ever (where
/// the former `RefCell` would have panicked), so take one guard per statement or block.
pub struct Locked<T>(Arc<Mutex<T>>);

impl<T> Locked<T> {
    pub fn new(v: T) -> Self {
        Locked(Arc::new(Mutex::new(v)))
    }

    /// The value, locked until the guard is dropped. A thread that panicked while holding
    /// it leaves the value as it was ("poisoned"): it is used anyway, as everywhere in the
    /// core (a panic is a bug that the tests catch, not a state to recover from).
    pub fn lock(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The value itself when this is its last owner, else a copy of it.
    pub fn into_value(self) -> T where T: Clone {
        match Arc::try_unwrap(self.0) {
            Ok(m) => m.into_inner().unwrap_or_else(|e| e.into_inner()),
            Err(arc) => arc.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        }
    }
}

// (by hand: derive(Clone) would ask T: Clone, but a clone here is one more owner of the
// same value, not a copy of it)
impl<T> Clone for Locked<T> {
    fn clone(&self) -> Self {
        Locked(self.0.clone())
    }
}

impl<T: Default> Default for Locked<T> {
    fn default() -> Self {
        Locked::new(T::default())
    }
}

/// A receiver state that several owners hold at once: RxMemory hands out the SAME state
/// object it keeps (the streaming receiver's live session and a batch pass over the same
/// picture then work on one object).
pub type SharedState = Locked<RxState>;

/// Packets of pictures not received completely, kept by image_id.
#[derive(Default)]
pub struct RxMemory {
    /// in insertion order, newest last
    states: Vec<(u16, SharedState)>,
}

impl RxMemory {
    /// The state to receive into (RxMemory.state): the remembered one with fresh
    /// counters (statistics are per transmission), or a new one; kept as the newest
    /// (the oldest beyond 8 dropped). Also returns the "memory" event's contents when
    /// packets were known.
    pub fn state(&mut self, image_id: u16, listening: bool) -> (SharedState, Option<MemoryNote>) {
        let mut note = None;
        let st = match self.states.iter().position(|(id, _)| *id == image_id) {
            None => Locked::new(RxState::default()),
            Some(i) => {
                let st = self.states.remove(i).1;
                {
                    let mut s = st.lock();
                    let objects = std::mem::take(&mut s.objects);
                    *s = RxState { objects, ..Default::default() }; // counters reset in place
                    s.n_before = s.packets();
                    if s.n_before > 0 {
                        note = Some(MemoryNote {
                            packets: s.n_before,
                            known: s.objects.iter()
                                .flat_map(|(&o, ob)| ob.decoder.symbols().keys().map(move |&e| (o, e)))
                                .collect(),
                            k: s.objects.iter().map(|(&o, ob)| (o, ob.k())).collect(),
                        });
                    }
                }
                st
            }
        };
        st.lock().listening = listening;
        self.states.push((image_id, st.clone()));
        while self.states.len() > MAX_IMAGES {
            self.states.remove(0);
        }
        (st, note)
    }

    pub fn forget(&mut self, image_id: u16) {
        self.states.retain(|(id, _)| *id != image_id);
    }

    pub fn packets(&self, image_id: u16) -> usize {
        self.states.iter().find(|(id, _)| *id == image_id).map_or(0, |(_, s)| s.lock().packets())
    }
}

/// The "memory" event's contents.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryNote {
    pub packets: usize,
    pub known: Vec<(u8, u16)>,
    pub k: Vec<(u8, usize)>,
}

/// (channel, looks) per carrier from blocks' pilot estimates (_channel_prior): their sum
/// weighted by the looks, each block first turned onto the first one's common phase.
pub fn channel_prior(blocks: &[(Vec<Complex64>, Vec<f64>)]) -> (Vec<Complex64>, Vec<f64>) {
    let (h0, l0) = &blocks[0];
    let mut acc: Vec<Complex64> = h0.iter().zip(l0).map(|(h, &l)| h * l).collect();
    let mut looks = l0.clone();
    for (h, l) in &blocks[1..] {
        let turn: Complex64 = acc.iter().zip(h.iter().zip(l)).map(|(a, (h, &l))| a.conj() * h * l).sum();
        let rot = Complex64::from_polar(1.0, -turn.im.atan2(turn.re));
        for j in 0..acc.len() {
            acc[j] += h[j] * l[j] * rot;
            looks[j] += l[j];
        }
    }
    let ch = acc.iter().zip(&looks).map(|(a, &l)| if l > 0.0 { a / l.max(1e-12) } else { Complex64::new(0.0, 0.0) }).collect();
    (ch, looks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn margin_classes() {
        // ldpc12: 127-byte packets: <= 2.54 bytes easy, <= 20.32 some margin
        let p = BlockParams { fec: Fec::Ldpc { k: 1016 }, depth: 24, use_erasures: false };
        let c: Vec<u8> = [0, 2, 3, 20, 21, 127].iter().map(|&n| margin_class(n, &p)).collect();
        assert_eq!(c, [0, 0, 1, 1, 2, 2]);
        // RS(255, 223): corrects 16 bytes; <= 2 easy, <= 8 some margin
        let r = BlockParams { fec: Fec::Rs { parity: 32 }, depth: 4, use_erasures: true };
        let c: Vec<u8> = [0, 2, 3, 8, 9, 16].iter().map(|&n| margin_class(n, &r)).collect();
        assert_eq!(c, [0, 0, 1, 1, 2, 2]);
    }

    /// EXPERIMENT damaged(): the known symbols in place, zeros and the byte ranges where
    /// symbols are missing; nothing when only a prefix is known or the object is complete.
    #[test]
    fn damaged_keeps_what_is_known_in_place() {
        let p = BlockParams { fec: Fec::Ldpc { k: 1016 }, depth: 24, use_erasures: false };
        let n = p.symbol_size();
        let obj: Vec<u8> = (0..(5 * n - 7)).map(|i| (i % 251 + 1) as u8).collect();
        let first = Packet { codec: 0, image_id: 7, obj: 0, obj_len: obj.len() as u32, esi: 0, data: vec![] };
        let mut o = ObjectState::new(first, &p).unwrap();
        assert_eq!(o.k(), 5);
        let sym = |i: usize| { let mut s = obj[i * n..((i + 1) * n).min(obj.len())].to_vec(); s.resize(n, 0); s };
        // symbols 0 and 1 only: a prefix, nothing more to show
        o.decoder.add(0, &sym(0));
        o.decoder.add(1, &sym(1));
        assert_eq!(o.damaged(), None);
        // + symbol 3 and the last one (4): holes at symbol 2
        o.solved = None;
        o.decoder.add(3, &sym(3));
        o.decoder.add(4, &sym(4));
        let d = o.damaged().unwrap();
        assert_eq!(d.data.len(), obj.len());
        assert_eq!(d.missing, vec![((2 * n) as u32, (3 * n) as u32)]);
        assert_eq!((d.missing_symbols, d.k), (1, 5));
        assert_eq!(&d.data[..2 * n], &obj[..2 * n]);
        assert!(d.data[2 * n..3 * n].iter().all(|&b| b == 0));
        assert_eq!(&d.data[3 * n..], &obj[3 * n..]);
        // the first symbol missing: still shown (prefix() has nothing then)
        let first = Packet { codec: 0, image_id: 8, obj: 0, obj_len: obj.len() as u32, esi: 0, data: vec![] };
        let mut o = ObjectState::new(first, &p).unwrap();
        o.decoder.add(2, &sym(2));
        assert_eq!(o.prefix(), None);
        o.solved = None;
        assert_eq!(o.damaged().unwrap().missing, vec![(0, (2 * n) as u32), ((3 * n) as u32, obj.len() as u32)]);
    }
}
