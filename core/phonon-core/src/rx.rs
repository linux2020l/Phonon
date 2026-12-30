//! The receiver after demodulation (PROTOCOL 15): a demodulated block -> its codewords
//! -> packets -> the fountain decoder of each object; the memory of incomplete pictures
//! across transmissions. Which packets belong together and when a picture is whole:
//! crate::whole. The first Python receiver gave the same events and counters
//! (compared until 2026-12-04, tag python-reference-last).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use rustfft::num_complex::Complex64;

use crate::fountain::Decoder;
use crate::packet::{self, Packet, CODEC_FILE, CODEC_WEBP, MAX_K};
use crate::ldpc;

/// A file's object 0: "partial" events for its first this many source symbols (the name).
pub const FILE_PARTIALS: usize = 3;
/// A "partial" event each time a picture's received start grows by 10 % of K.
pub const PARTIAL_STEP: f64 = 0.1;
/// A text message's object 0 past FILE_PARTIALS: a "partial" event each time its
/// received start grows by 2 % of K (every symbol of a text under 50 symbols).
pub const TEXT_STEP: f64 = 0.02;
/// A video (video.rs): a "partial" event of any of its objects, with holes (`known`), each 1/16 of K, at most this many
/// source symbols.
pub const VIDEO_STEP: usize = 64;
/// Pictures RxMemory keeps (RxMemory::state says which one goes).
pub const MAX_IMAGES: usize = 8;
/// A kept picture with fewer packets than this goes first when the memory is full: eight
/// stray transmissions of one packet must not push out a picture nearly received.
const FEW_PACKETS: usize = 8;

/// Memory all kept pictures may hold together, besides the one being received (audit a2-12: each
/// number from the air has its cap, but the caps multiply). About 400 000 packets, hours of sound:
/// no honest listening comes near it.
pub const MAX_KEPT_BYTES: usize = 64 << 20;

/// What the receiver needs of ProtocolParams for one block: the LDPC code (its name, one
/// of ldpc::NAMES), the interleaving depth and the codewords' redundancy version (the
/// header's rv, PROTOCOL 7.2; 0 with the regular codes). (Packet Reed-Solomon, with its
/// per-byte erasures, was removed 2026-12-10, DECISIONS D1.)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockParams {
    pub fec: &'static str,
    pub depth: usize,
    pub rv: u8,
    /// the transmission's objects as its header says them
    pub contents: packet::Contents,
    /// OfdmModem::words_row: 0, or where the codewords stand by frequency
    pub row: usize,
}

impl BlockParams {
    /// Message bits of the code (ldpc::k_of).
    pub fn ldpc_k(&self) -> usize {
        ldpc::k_of(self.fec).expect("BlockParams holds an LDPC name")
    }

    pub fn block_bytes(&self) -> usize {
        self.depth * ldpc::CODEWORD_BYTES
    }

    /// Bytes of one packet (one codeword's message).
    pub fn packet_size(&self) -> usize {
        self.ldpc_k() / 8
    }

    pub fn symbol_size(&self) -> usize {
        packet::data_size(self.packet_size())
    }
}

/// Decode the `depth` codewords of one demodulated block from its soft bits (8 LLRs per
/// byte, in block order). Returns (message or None, corrected bytes) per codeword, in
/// codeword order; corrected = -1 for a failure.
pub fn fec_decode_block(llr: &[f64], p: &BlockParams, threads: usize) -> Vec<(Option<Vec<u8>>, i64)> {
    fec_decode_codewords(&codeword_llrs(llr, p), p, threads)
}

/// A block's soft bits in codeword order: codeword c = [c * ldpc::N, (c + 1) * ldpc::N).
pub fn codeword_llrs(llr: &[f64], p: &BlockParams) -> Vec<f64> {
    let depth = p.depth;
    // the same reordering as the bytes: byte i of codeword c is block byte i * depth + c,
    // and its 8 soft bits travel with it
    let n_bytes = p.block_bytes() / depth;
    let mut cw_llr = vec![0.0; depth * n_bytes * 8];
    let at = crate::interleave::places(depth, n_bytes, p.row);
    for c in 0..depth {
        for i in 0..n_bytes {
            let src = at.as_ref().map_or(i * depth + c, |at| at[c * n_bytes + i]) * 8;
            let dst = (c * n_bytes + i) * 8;
            cw_llr[dst..dst + 8].copy_from_slice(&llr[src..src + 8]);
        }
    }
    cw_llr
}

/// Decode codewords given in codeword order (any number: ldpc::N soft bits each, of
/// redundancy version p.rv), as fec_decode_block returns them.
pub fn fec_decode_codewords(cw_llr: &[f64], p: &BlockParams, threads: usize) -> Vec<(Option<Vec<u8>>, i64)> {
    if p.rv != 0 {
        // another redundancy version: its bits go to their places in the circular buffer
        let len = buffer_len(p);
        let mut buf = vec![0.0; cw_llr.len() / ldpc::N * len];
        for (air, b) in cw_llr.chunks(ldpc::N).zip(buf.chunks_mut(len)) {
            add_air(p, p.rv, air, b);
        }
        return fec_decode_buffers(&buf, 1 << p.rv, p, threads);
    }
    // RV0 alone: the code's own graph on the N bits as sent (the receiver before IR)
    decode_with(ldpc::code_of(p.fec).expect("a known LDPC code"), cw_llr, threads)
}

/// Soft bits of one codeword in the decoder's layout: a 5G NR code's circular buffer
/// (ldpc::FullCode, PROTOCOL 7.2: every redundancy version's bits at their positions),
/// the N bits as sent for a regular code (rv 0 only).
pub fn buffer_len(p: &BlockParams) -> usize {
    ldpc::full_of(p.fec).map_or(ldpc::N, |f| f.code.sent.len())
}

/// Adds N soft bits received with redundancy version `rv` to their positions in `buffer`
/// (buffer_len values).
pub fn add_air(p: &BlockParams, rv: u8, air: &[f64], buffer: &mut [f64]) {
    match ldpc::full_of(p.fec) {
        Some(f) => f.add_rv(rv as usize, air, buffer),
        None => buffer.iter_mut().zip(air).for_each(|(b, a)| *b += a),
    }
}

/// Decode buffers (buffer_len values each, codeword after codeword) that hold the bits
/// of the redundancy versions in `mask` (bit rv): the whole graph's checks those bits
/// reach (FullCode::code_for). A regular code: its own graph.
pub fn fec_decode_buffers(buf: &[f64], mask: u8, p: &BlockParams, threads: usize) -> Vec<(Option<Vec<u8>>, i64)> {
    match ldpc::full_of(p.fec) {
        Some(f) => decode_with(f.code_for(mask), buf, threads),
        None => decode_with(ldpc::code_of(p.fec).expect("a known LDPC code"), buf, threads),
    }
}

/// (message or None, corrected bytes) per codeword of `llr` (code.sent.len() each).
fn decode_with(code: &ldpc::Code, llr: &[f64], threads: usize) -> Vec<(Option<Vec<u8>>, i64)> {
    let w = code.sent.len();
    let results = code.decode_many(llr, threads);
    results.into_iter().enumerate().map(|(c, (msg, _))| {
        let fixed = match &msg {
            // bytes that differ from the plain hard decision at the message positions sent
            // (a punctured message bit, 5G NR's first 2Z, has no hard decision: it
            // counts as agreeing)
            Some(m) => {
                let cw = &llr[c * w..(c + 1) * w];
                let mut hard = m.clone();
                for (j, air) in code.info_air.iter().enumerate() {
                    if let Some(pos) = air {
                        let bit = 0x80 >> (j % 8);
                        if cw[*pos as usize] < 0.0 { hard[j / 8] |= bit } else { hard[j / 8] &= !bit }
                    }
                }
                hard.iter().zip(m).filter(|(a, b)| a != b).count() as i64
            }
            None => 0,
        };
        (msg, fixed)
    }).collect()
}

/// One set of packets of one object: all of the same codec, object length and symbol size
/// ([`ObjectState::fits`]), so they are cut from the same bytes in the same way.
#[derive(Clone)]
pub struct ObjectState {
    pub first: Packet,
    pub decoder: Decoder,
    pub symbol_size: usize,
    /// (source symbols, known) once solved
    pub solved: Option<(Vec<Vec<u8>>, Vec<bool>)>,
    /// source symbols in the last "partial" event
    pub partial_reported: usize,
    /// esi -> the segment it came with (RxState::tag), the newest that brought it
    pub(crate) tags: BTreeMap<u16, u32>,
    /// esi -> (segment, data): the same packet number heard again with OTHER bytes, the
    /// newest such; one of the two is wrong, crate::whole finds out which
    pub(crate) alts: BTreeMap<u16, (u32, Vec<u8>)>,
    /// packets heard in the transmission going on (repeated ones too)
    pub(crate) heard: usize,
}

impl ObjectState {
    /// `symbol_size` = the packets' data bytes (BlockParams::symbol_size); K follows from
    /// it (packet::n_source counts the same: obj_len / data size, at least 1).
    pub(crate) fn new(first: Packet, symbol_size: usize) -> Option<ObjectState> {
        let k = (first.obj_len as usize).div_ceil(symbol_size).max(1);
        let decoder = Decoder::new(k, symbol_size, first.image_id).ok()?;
        Some(ObjectState { first, decoder, symbol_size, solved: None, partial_reported: 0, tags: BTreeMap::new(),
                           alts: BTreeMap::new(), heard: 0 })
    }

    /// Whether packets with these three values belong to this set.
    pub(crate) fn fits(&self, codec: u8, obj_len: u32, symbol_size: usize) -> bool {
        self.first.codec == codec && self.first.obj_len == obj_len && self.symbol_size == symbol_size
    }

    /// A packet of this set, heard in segment `tag`. Never overwrites: other bytes under a
    /// number already there are kept beside it (`alts`).
    pub(crate) fn put(&mut self, esi: u16, data: &[u8], tag: u32) {
        let mut d = data.to_vec();
        d.resize(self.symbol_size, 0); // (as Decoder::add does)
        match self.decoder.symbols().get(&esi) {
            Some(have) if *have != d => {
                self.alts.insert(esi, (tag, d));
                return;
            }
            Some(_) => {}
            None => self.decoder.add(esi, &d),
        }
        self.tags.insert(esi, tag);
    }

    pub fn k(&self) -> usize {
        self.decoder.k()
    }

    /// Memory this set holds, about.
    pub(crate) fn bytes(&self) -> usize {
        let solved = self.solved.as_ref().map_or(0, |(source, _)| source.len() * (self.symbol_size + 25));
        self.decoder.bytes() + solved + self.alts.len() * (self.symbol_size + 64) + self.tags.len() * 16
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

    /// (bytes, known): the whole object (obj_len bytes), unknown bytes 0, and which bytes
    /// are known. solved = from the last solve (source symbols the repair symbols gave
    /// too), else the source symbols received directly.
    pub fn masked(&self, solved: bool) -> (Vec<u8>, Vec<bool>) {
        let (k, size, len) = (self.k(), self.symbol_size, self.first.obj_len as usize);
        let mut data = vec![0u8; k * size];
        let mut known = vec![false; k * size];
        let mut put = |i: usize, sym: &[u8]| {
            data[i * size..(i + 1) * size].copy_from_slice(sym);
            known[i * size..(i + 1) * size].fill(true);
        };
        match (&self.solved, solved) {
            (Some((src, ok)), true) => src.iter().zip(ok).enumerate().filter(|(_, (_, &ok))| ok)
                .for_each(|(i, (sym, _))| put(i, sym)),
            _ => self.decoder.symbols().range(..k as u16).for_each(|(&e, sym)| put(e as usize, sym)),
        }
        data.truncate(len);
        known.truncate(len);
        (data, known)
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

/// How easily a codeword decoded, from the bytes its FEC corrected (receiver display,
/// not normative): 0 = easily (large margin), 1 = with some margin, 2 = at the edge.
/// LDPC: the corrected share of the packet's bytes, <= 2 % / <= 16 % / more. Measured on
/// all live recordings (ldpc12, 2026-12-05): extra noise a codeword still decoded under,
/// median 6.5 dB with 0 bytes corrected, 2.8 dB at 3-5 %, 1.5 dB at 9-16 %, 0.75-1 dB above
/// (the iteration count told it worse: only 0 / 1-2 / more).
pub fn margin_class(n_fixed: i64, p: &BlockParams) -> u8 {
    let n = n_fixed.max(0) as f64;
    let bytes = p.packet_size() as f64;
    let (easy, some) = (0.02 * bytes, 0.16 * bytes);
    if n <= easy { 0 } else if n <= some { 1 } else { 2 }
}

/// [`margin_class`] of an M-FSK block, from its LDPC's iterations: <= 2 / <= 4 / more, the
/// same for every block. Measured (DESIGN E86, every M-FSK block in white noise and two
/// rooms): with < 1 dB left 92 % are told "at the edge" and none "easily", at >= 4 dB 78 %
/// "easily". Not from the wrong symbols: at the same margin a room's echo makes about twice
/// as many of them as noise does. (OFDM is the other way round: E34.)
pub fn mfsk_margin_class(iterations: u32) -> u8 {
    match iterations { 0..=2 => 0, 3..=4 => 1, _ => 2 }
}

/// What the live display is told (pipeline's emit kinds "packet", "object", "partial",
/// "block", "codeword_failed").
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// a packet decoded; `codec` = its content codec (PROTOCOL 8.1), `margin` = how easily
    /// its codeword decoded ([`margin_class`], [`mfsk_margin_class`]; None: not known here)
    Packet { obj: u8, esi: u16, k: usize, block: i64, codec: u8, margin: Option<u8> },
    Object { obj: u8, data: Vec<u8> },
    /// part of an object. known None: `data` = its first bytes without a gap (WebP, a
    /// file's name); Some: `data` = the whole object (`length` bytes, unknown ones 0) and
    /// which bytes are known (codecs 3 and 4, decoded around the holes: av1_picture,
    /// bilevel_picture)
    Partial { obj: u8, data: Vec<u8>, length: u32, known: Option<Vec<bool>> },
    /// how a block went, for the receiver display (rx_status)
    /// (`turns`: how fast its channel changed, radians a second; None: an M-FSK block)
    Block { block: i64, ok: usize, n: usize, snr_db: Option<f64>, turns: Option<f64>, modem: String, fec: String,
            /// its points, for the live constellation view
            view: crate::ofdm_rx::Constellation },
    /// a codeword even the second pass could not save
    CodewordFailed { block: i64, index: usize },
    /// a preamble and its header (None: not decoded; newer: what was too new)
    Preamble { start: i64, score: f64, freq_offset_hz: f64, header: Option<crate::header::Header>,
               newer: Option<String>, fast_header: Option<bool> },
    /// the picture's layout, from the first header
    Layout(crate::header::Layout),
    /// what is kept of this picture, or of one object of it (MemoryNote)
    Memory { image_id: u16, note: MemoryNote },
    /// an analog picture growing while its body arrives (PNG; rows not received: grey)
    AnalogProgress { obj: u8, data: Vec<u8> },
    /// a picture this band received complete is heard again (a beacon, "send again", the
    /// same picture once more): skipped, nothing new in it; once per segment header heard
    /// (`until`: where it ends, samples of the audio fed; 0: the Preamble before it says it; `link`: of the two-way link
    /// this receiver is in)
    Repeat { image_id: u16, until: i64, link: bool },
    /// an M-FSK block's start seen in its first two Costas arrays, before the block can
    /// decode (mfsk::Hint; no transmission open): its modem, where it starts and ends
    /// (samples of the audio fed), the tuning offset, the score. A hint, never data: if no
    /// block decodes by its end, it was nothing
    Hint { modem: String, start: i64, end: i64, freq_offset_hz: f64, score: f64 },
    /// a frame of the two-way link (EXPERIMENT, link.rs), where its block starts and ends, its SNR (mfsk::frame_snr_db)
    Link { frame: crate::link::Frame, way: crate::link::Way, start: i64, end: i64, snr_db: Option<f64>, turns: Option<f64> },
    /// an M-FSK block's symbols as they arrive (mfsk::LiveRows), for the apps' symbol map
    /// before the block decodes: the block (its modem, start in samples of the audio fed,
    /// symbols, tones, the first symbol of each Costas array), the first symbol here, each
    /// symbol's cells (0..255 over 30 dB above its median tone) and strongest tone. Raw:
    /// display only, never data
    SymbolRows { modem: String, start: i64, symbols: usize, tones: usize, arrays: Vec<u16>, first: usize,
                 levels: Vec<u8>, picked: Vec<u16> },
}

/// What the receiver has collected so far, over all parts and segments (_RxState).
/// (Clone + Send: the post-processing decodes a copy on its own thread, stream.rs)
#[derive(Default, Clone)]
pub struct RxState {
    /// By object number (a BTreeMap: the highest object = the last key): of each object the
    /// set of packets in front, the one this transmission feeds; the displays count it.
    pub objects: BTreeMap<u8, ObjectState>,
    /// The other sets of the same objects (object, set), never mixed with the front one: from
    /// a repeat with another FEC (another symbol size), a file cut into other objects, a
    /// stranger's transmission with the same image_id. At most MAX_BESIDE per object.
    pub(crate) others: Vec<(u8, ObjectState)>,
    /// the segment whose packets come now: each packet remembers it (ObjectState::tags)
    pub tag: u32,
    /// tags given out so far, over all transmissions of this picture (new_tag)
    pub(crate) n_tags: u32,
    /// the first tag of the transmission going on
    pub(crate) tx_from: u32,
    /// the sound before the first header heard is being decoded (stream.rs, the look back): more packets come of it
    pub(crate) looking: bool,
    /// how many objects the header's layout has; None: not known yet (M-FSK's first blocks)
    pub(crate) expect: Option<usize>,
    /// a short M-FSK text: its image_id is its record's CRC-16, not the CRC of its bytes
    /// (PROTOCOL 8), so there is nothing to compare
    pub unchecked: bool,
    /// packets so far, and at which count the two kinds of check last failed (crate::whole)
    pub(crate) version: u64,
    pub(crate) front_failed: Option<u64>,
    pub(crate) search_failed: Option<(u64, bool)>,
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
    /// the file arriving is a video by its name (object 0's first symbols)
    pub(crate) video: bool,
    /// packets from earlier transmissions (RxMemory)
    pub n_before: usize,
    /// a packet in a codec this receiver lacks (packet::is_known_codec)
    pub unknown_codec: Option<u8>,
    /// soft bits of lost codewords, for a repeat of this picture (crate::chase); kept
    /// across transmissions by RxMemory with the objects
    pub chase: crate::chase::ChaseStore,
}

impl RxState {
    /// Whether add_codeword would take this codeword (true) or not: it depends on the
    /// codeword alone, not on the state (the second pass decides on its own thread and
    /// the receiver adds them later, segment.rs).
    pub fn codeword_usable(message: Option<&[u8]>, p: &BlockParams, image_id: u16) -> bool {
        let Some(pkt) = message.and_then(|m| packet::parse_packet(m, &p.contents, image_id)) else { return false };
        let k = packet::n_source(pkt.obj_len as usize, p.symbol_size());
        k <= MAX_K && (!packet::is_known_codec(pkt.codec) || k >= 1)
    }

    /// Hand one decoded codeword to the fountain decoder (_add_codeword). false = not
    /// usable (no packet, another picture, an object above the K limit).
    pub fn add_codeword(&mut self, message: Option<&[u8]>, n_fixed: i64, p: &BlockParams,
                        image_id: u16, block: i64) -> bool {
        let _p = crate::profile::span(crate::profile::Stage::Fountain);
        let Some(pkt) = message.and_then(|m| packet::parse_packet(m, &p.contents, image_id)) else { return false };
        if packet::n_source(pkt.obj_len as usize, p.symbol_size()) > MAX_K {
            return false;
        }
        if !packet::is_known_codec(pkt.codec) {
            // a newer format (PROTOCOL 8.1): never decoded as WebP; the codeword was fine
            self.unknown_codec = Some(pkt.codec);
            return true;
        }
        self.corrected += n_fixed;
        self.add_packet(pkt, p.symbol_size(), Some(margin_class(n_fixed, p)), block)
    }

    /// A packet of an M-FSK block (mfsk.rs: 108-byte symbols behind the block header; the
    /// codeword's own check and the CRC-32 already passed), decoded in `iterations` of the
    /// LDPC. false as add_codeword.
    pub fn add_mfsk_packet(&mut self, pkt: Packet, iterations: u32, block: i64) -> bool {
        let _p = crate::profile::span(crate::profile::Stage::Fountain);
        let size = crate::mfsk::SYMBOL_BYTES;
        if (pkt.obj_len as usize).div_ceil(size).max(1) > MAX_K {
            return false;
        }
        if !packet::is_known_codec(pkt.codec) {
            self.unknown_codec = Some(pkt.codec);
            return true;
        }
        self.add_packet(pkt, size, Some(mfsk_margin_class(iterations)), block)
    }

    /// Packets another decoding of the same picture found (stream.rs: the look back over
    /// the audio before the first header heard, decoded on its own thread into a fresh
    /// state) added here as if decoded here, each into its own set, with the same events.
    /// Returns how many packets were new.
    pub fn merge_from(&mut self, other: &RxState, image_id: u16) -> usize {
        let mut new = 0;
        // the other's segments become new ones here (its tags count from its own start)
        let (live, base) = (self.tag, self.n_tags);
        self.n_tags += other.n_tags;
        for (obj, o) in other.sets() {
            let own = o.decoder.symbols().iter().map(|(&e, d)| (e, o.tags.get(&e).copied().unwrap_or(0), d));
            for (esi, tag, data) in own.chain(o.alts.iter().map(|(&e, (t, d))| (e, *t, d))) {
                let known = self.sets().any(|(n, m)| n == obj && m.fits(o.first.codec, o.first.obj_len, o.symbol_size)
                                            && m.decoder.symbols().get(&esi) == Some(data));
                if known {
                    continue;
                }
                self.tag = base + tag;
                let pkt = Packet { codec: o.first.codec, image_id, obj, obj_len: o.first.obj_len, esi,
                                   data: data.clone() };
                // (no margin: how easily it decoded is not known here; block -1: no live block)
                if self.add_packet(pkt, o.symbol_size, None, -1) {
                    new += 1;
                }
            }
        }
        self.tag = live;
        if self.unknown_codec.is_none() {
            self.unknown_codec = other.unknown_codec;
        }
        new
    }

    /// One packet (already checked: this picture, a known codec, K within the limit) into
    /// its own set's fountain decoder, with its events (a packet of a set that is not in
    /// front gives none: the displays count the front ones).
    fn add_packet(&mut self, pkt: Packet, symbol_size: usize, margin: Option<u8>, block: i64) -> bool {
        let obj = pkt.obj;
        if !self.own_set(&pkt, symbol_size) {
            return false;
        }
        self.version += 1;
        let tag = self.tag;
        let front = self.objects.get_mut(&obj).filter(|o| o.fits(pkt.codec, pkt.obj_len, symbol_size));
        let Some(o) = front else {
            if let Some((_, o)) = self.others.iter_mut().find(|(n, o)| *n == obj && o.fits(pkt.codec, pkt.obj_len, symbol_size)) {
                o.heard += 1;
                o.put(pkt.esi, &pkt.data, tag);
            }
            return true;
        };
        o.heard += 1;
        o.put(pkt.esi, &pkt.data, tag);
        if Some(&obj) == self.objects.keys().next_back() {
            self.main_params = self.current_params.clone();
        }
        if !self.listening {
            return true;
        }
        let o = self.objects.get_mut(&obj).unwrap();
        let k = o.k();
        self.events.push(Event::Packet { obj, esi: pkt.esi, k, block, codec: pkt.codec, margin });
        if !self.reported.contains(&obj) && o.decoder.n_received() >= k && o.try_solve() {
            // the last object missing waits until the whole is known to be this picture
            // (crate::whole, accept): the apps open and save a file once they have all of it
            let last = match self.expect {
                Some(n) => self.reported.len() + 1 >= n,
                None => pkt.codec == CODEC_FILE,
            };
            if !last || self.unchecked {
                let data = o.data().unwrap();
                self.reported.insert(obj);
                self.events.push(Event::Object { obj, data });
            }
        } else if !self.reported.contains(&obj) && (pkt.esi as usize) < k && packet::is_strip_codec(pkt.codec) {
            // every PARTIAL_STEP of K source symbols received, wherever they are (a
            // repair symbol adds none: no solving here, it costs O(K^2) per call)
            let n = o.decoder.symbols().range(..k as u16).count();
            if n >= o.partial_reported + ((PARTIAL_STEP * k as f64) as usize).max(2) {
                o.partial_reported = n;
                let (data, known) = o.masked(false);
                self.events.push(Event::Partial { obj, data, length: o.first.obj_len, known: Some(known) });
            }
        } else if !self.reported.contains(&obj) && (pkt.esi as usize) < k && pkt.codec == CODEC_FILE && self.video {
            let n = o.decoder.symbols().range(..k as u16).count();
            if n >= o.partial_reported + (k / 16).clamp(1, VIDEO_STEP) || pkt.esi as usize == k - 1 {
                o.partial_reported = n;
                let (data, known) = o.masked(false);
                self.events.push(Event::Partial { obj, data, length: o.first.obj_len, known: Some(known) });
            }
        } else if !self.reported.contains(&obj) && (pkt.esi as usize) < k
            && (pkt.codec == CODEC_WEBP || (pkt.codec == CODEC_FILE && obj == 0)) {
            let (n, data) = o.quick_prefix();
            // a picture: every PARTIAL_STEP of K (progressive display); a file: its first
            // 1..FILE_PARTIALS source symbols (enough for its name: filedata::peek)
            // a text message: on, every TEXT_STEP of K of its start (at least every symbol),
            // so a long text shows as it arrives (filedata::preview_text; the prefix is
            // copied once a step, not once a packet)
            let text = || data.as_deref().and_then(crate::filedata::peek_flags)
                .is_some_and(|(_, _, f)| f & crate::filedata::FLAG_TEXT != 0);
            let due = if pkt.codec == CODEC_WEBP {
                n >= o.partial_reported + ((PARTIAL_STEP * k as f64) as usize).max(2)
            } else if n <= FILE_PARTIALS {
                n > o.partial_reported
            } else {
                n >= o.partial_reported + ((TEXT_STEP * k as f64) as usize).max(1) && text()
            };
            if due {
                o.partial_reported = n;
                let length = o.first.obj_len;
                self.video = pkt.codec == CODEC_FILE && data.as_deref().and_then(crate::filedata::stored_at)
                    .is_some_and(|(name, _, _)| crate::video::is_video(&name));
                self.events.push(Event::Partial { obj, data: data.unwrap(), length, known: None });
            }
        }
        true
    }

    /// Packets kept, in all sets.
    pub(crate) fn packets(&self) -> usize {
        self.sets().map(|(_, o)| o.decoder.n_received()).sum()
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
    /// What is still missing of the content `image_id`, of ONE object (the two-way link's; EXPERIMENT). None: nothing of it
    /// is kept: never heard, or received whole.
    pub fn lack(&self, image_id: u16) -> Option<crate::link::Lack> {
        let st = &self.states.iter().find(|(id, _)| *id == image_id)?.1;
        let s = st.lock();
        let o = s.objects.get(&0)?;
        let got = o.decoder.symbols();
        let map = crate::link::packet_map(o.decoder.k(), |i| got.contains_key(&(i as u16)));
        Some(crate::link::Lack { missing: o.decoder.k() - o.decoder.rank(), symbol: o.symbol_size, map })
    }

    /// More packets of `image_id` may come from the sound already heard (RxState::looking).
    pub fn looking(&self, image_id: u16) -> bool {
        self.states.iter().any(|(id, st)| *id == image_id && st.lock().looking)
    }

    /// Packets missing of the content `image_id` (one object) and all of them. None: nothing of it is kept.
    pub fn progress(&self, image_id: u16) -> Option<(usize, usize)> {
        let st = &self.states.iter().find(|(id, _)| *id == image_id)?.1;
        let s = st.lock();
        let d = &s.objects.get(&0)?.decoder;
        Some((d.k() - d.rank(), d.k()))
    }

    /// The state to receive into (RxMemory.state): the remembered one with fresh
    /// counters (statistics are per transmission), or a new one; kept as the newest.
    /// Beyond MAX_IMAGES a picture with only a few packets goes first (FEW_PACKETS), else the
    /// oldest, never this one. `n_objects`: how many the header's layout has (None: not known
    /// yet, RxState::begin when it is). Also returns the "memory" event's contents when
    /// packets were known.
    pub fn state(&mut self, image_id: u16, n_objects: Option<usize>, listening: bool) -> (SharedState, Option<MemoryNote>) {
        let mut note = None;
        let st = match self.states.iter().position(|(id, _)| *id == image_id) {
            None => Locked::new(RxState::default()),
            Some(i) => {
                let st = self.states.remove(i).1;
                {
                    let mut s = st.lock();
                    let mut old = std::mem::take(&mut *s); // counters reset in place
                    // the last transmission's lost codewords become "earlier" (crate::chase)
                    old.chase.next_transmission();
                    old.objects.values_mut().chain(old.others.iter_mut().map(|(_, o)| o)).for_each(|o| o.heard = 0);
                    *s = RxState { objects: old.objects, others: old.others, chase: old.chase, tag: old.n_tags,
                                   n_tags: old.n_tags, tx_from: old.n_tags + 1, ..Default::default() };
                    s.n_before = s.packets();
                    if let Some(n) = n_objects {
                        s.begin(n); // (before the note: it tells the front sets)
                    }
                    if s.n_before > 0 {
                        note = Some(MemoryNote { packets: s.n_before, ..s.fronts(None) });
                    }
                }
                st
            }
        };
        {
            let mut s = st.lock();
            s.expect = n_objects;
            s.listening = listening;
        }
        self.states.push((image_id, st.clone()));
        // too many, or too much memory (MAX_KEPT_BYTES; soft bits have their own cap, below)
        let held = |s: &SharedState| s.lock().sets().map(|(_, o)| o.bytes()).sum::<usize>();
        let mut bytes: usize = self.states[..self.states.len() - 1].iter().map(|(_, s)| held(s)).sum();
        while self.states.len() > MAX_IMAGES || (bytes > MAX_KEPT_BYTES && self.states.len() > 1) {
            let earlier = &self.states[..self.states.len() - 1];
            let few = earlier.iter().position(|(_, s)| s.lock().packets() < FEW_PACKETS);
            bytes -= held(&self.states.remove(few.unwrap_or(0)).1);
        }
        // kept soft bits, all pictures together, within chase::MAX_CODEWORDS: the oldest
        // pictures' go first (the newest, this one, last)
        let mut kept: usize = self.states.iter().map(|(_, s)| s.lock().chase.len()).sum();
        for (_, s) in self.states.iter() {
            if kept <= crate::chase::MAX_CODEWORDS {
                break;
            }
            let mut s = s.lock();
            kept -= s.chase.len();
            s.chase.clear();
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

/// The "memory" event's contents: what the receiver has of the objects in `k`, in place of
/// what a display showed of them. At a transmission's start all objects; later one object,
/// when another set of its packets came to the front (RxState::own_set).
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryNote {
    /// packets kept from earlier transmissions, in all sets (one object: in this set)
    pub packets: usize,
    /// (object, packet number) of the sets in front
    pub known: Vec<(u8, u16)>,
    /// (object, K) of the sets in front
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

    /// A long text message arriving block by block (M-FSK packets, one source symbol each,
    /// in order): its text shows as it arrives (a "partial" event per symbol, each a start
    /// of the text), stops growing at a lost block, and the whole object comes at the end.
    #[test]
    fn a_text_shows_as_it_arrives() {
        let text: String = (0..600).map(|i| format!("line {i}: Привіт {}\n", i * 7919 % 1000)).collect();
        let w = crate::filedata::wrap(text.as_bytes(), crate::filedata::TEXT_NAME, true, false, false);
        let size = crate::mfsk::SYMBOL_BYTES;
        let k = w.len().div_ceil(size);
        let image_id = packet::make_image_id(&[&w]);
        assert!(k > 20, "{k} symbols");
        let mut st = RxState { listening: true, ..Default::default() };
        let gap = 12;
        let mut shown = 0;
        let order: Vec<usize> = (0..k).filter(|&i| i != gap).chain([gap]).collect();
        for (n, &i) in order.iter().enumerate() {
            let mut data = w[(i * size).min(w.len())..((i + 1) * size).min(w.len())].to_vec();
            data.resize(size, 0);
            let pkt = Packet { codec: CODEC_FILE, image_id, obj: 0, obj_len: w.len() as u32, esi: i as u16, data };
            assert!(st.add_mfsk_packet(pkt, 1, n as i64));
            assert_eq!(st.all_complete(1), n == k - 1, "block {n}"); // (as the listener asks after a block)
            for e in st.events.drain(..) {
                match e {
                    Event::Partial { obj: 0, data, .. } => {
                        let p = crate::filedata::preview_text(&data).unwrap_or_default();
                        assert!(text.starts_with(&p) && p.len() >= shown, "block {n}");
                        shown = p.len();
                    }
                    Event::Object { obj: 0, data } => assert_eq!(data, w),
                    _ => {}
                }
            }
            if i == gap - 1 {
                assert!(shown > 0, "nothing shown by block {n}");
            }
            if n == k - 2 {
                // past the lost block nothing new shows (zlib cannot resume after a hole)
                let before_gap = crate::filedata::preview_text(&w[..gap * size]).unwrap().len();
                assert!(shown <= before_gap);
            }
        }
        assert!(st.reported.contains(&0), "the whole object came");
    }

    #[test]
    fn margin_classes() {
        // ldpc12: 127-byte packets: <= 2.54 bytes easy, <= 20.32 some margin
        let p = BlockParams { fec: "ldpc12", depth: 24, rv: 0, contents: packet::Contents::NONE, row: 0 };
        let c: Vec<u8> = [0, 2, 3, 20, 21, 127].iter().map(|&n| margin_class(n, &p)).collect();
        assert_eq!(c, [0, 0, 1, 1, 2, 2]);
        // M-FSK: the LDPC's iterations (DESIGN E86)
        assert_eq!([0, 1, 2, 3, 4, 5, 36].map(mfsk_margin_class), [0, 0, 0, 1, 1, 2, 2]);
    }
}
