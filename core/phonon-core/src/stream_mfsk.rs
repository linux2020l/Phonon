//! The M-FSK modems (mfsk.rs, EXPERIMENTAL) in the streaming receiver: a listener beside
//! the bands, fed the same raw 48 kHz audio. It has no preamble or segment to wait for:
//! mfsk::Live finds and decodes every block on its own (Costas arrays, E60), and each
//! block's header C (mfsk.rs) says where it belongs. The events and the "done" are those of
//! the other modems (PROTOCOL 19.4):
//!
//!   a block decoded   Preamble (a header made from header C, for the displays), Block,
//!                     its Packet (and Object / Partial as the fountain decoder gives them)
//!   the layout        Layout once the description's parts 0..2 are heard (a file's as
//!                     soon as its first object tells it, mfsk::file_layout); a receiver
//!                     that began in the middle holds the object events until then
//!   done              every object complete, the round's last block, another
//!                     transmission, no block for END_BLOCKS block lengths (the slow OFDM:
//!                     longer, end_wait), or (the early
//!                     end, ROADMAP 4) the next block's first two arrays missing where it
//!                     would start: their score (mfsk::Probe) under ABSENT_SCORE, ~1/4 block
//!                     after the last block instead of 2 block lengths (fsk256 ~11 s, not 72)
//!   after done        the blocks that follow a complete transmission without a gap (its
//!                     repair blocks: a one-packet text goes out in 2) are skipped without a
//!                     word; the same picture after a gap of END_BLOCKS lengths: Repeat
//!   a hint            Hint: a block's start seen in its first two Costas arrays (mfsk::Hint,
//!                     DESIGN E72) while no transmission is open: fsk256's long block says
//!                     itself ~10 s after its start instead of ~36 s. One per block: none
//!                     until the hinted block's end, none in a finished transmission's tail
//!                     (another kind's waits until its repair block is known not to come)
//!   a short block     (PROTOCOL 19.5) its record's text, made into the object the apps
//!                     send for a text (filedata::wrap(text, "message.txt", text)), as a
//!                     transmission of one block: the same events and "done" as a long
//!                     text, so the apps see an ordinary text. No transmission id on air:
//!                     the record's CRC-16 stands in for one (repeats known by content), and
//!                     its state stays out of the memory of pictures (an id that is not one
//!                     must not pick up or forget a picture's packets)
//!
//! Costs ~6 ms of CPU per second of audio on clean synthetic noise (the three detectors,
//! `mfsk::tests::measure`), but far more on real recordings, where the data symbols mimic
//! the Costas arrays and every candidate over the threshold is tried in full: measured
//! 2026-12-21 on a PC core, the M-FSK listener alone takes 0.13 s of CPU per second of audio
//! on the ultra recordings of run 42 (0.20 before the refine's coarse-to-fine search; 0.07
//! since 2026-12-22: the soft bits' medians selected, not sorted, PHONON_PROFILE=1), and the
//! whole receiver ~0.08 s per second on 10 s of recorded room noise. It gives no event
//! for a false start (a codeword that does not decode, or a CRC-32 that fails, is dropped
//! without a word).

use crate::header::{Header, Layout, LayoutError};
use crate::mfsk::{self, Block, BlockHeader, Description, Message, Record};
use crate::packet::{Packet, CODEC_FILE};
use crate::receiver::{make_result, n_objects, PartParams, ReceiveResult, Sync};
use crate::rx::{BlockParams, Event, Locked, RxMemory, SharedState};
use crate::stream::{Done, PostStats, StreamEvent};

/// No block for this many block lengths after the last one: the transmission ended. (The
/// detector reports a block about half a block after its end, E60: 2 lengths leave room.)
pub const END_BLOCKS: i64 = 2;

/// A frame told early comes the usual way within ~1.3 s, or not at all.
const EARLY_KEPT: i64 = 10 * 48_000;

/// The slow OFDM waits longer (EXPERIMENT). Its blocks are reported 1.1-1.8 s after their end, so 2 lengths
/// alone ended a transmission after ONE lost block, and ultra-qpsk-x3's 4 s after a few steps with the phone (live
/// 2026-12-24). The price: the "done" comes that much later when the last block (it says it is the last) is lost.
const SLOW_LATE: i64 = 3 * 48_000;
const SLOW_WAIT_MIN: i64 = 12 * 48_000;

/// How long after the end of its last block (samples) an open transmission waits for the next one.
fn end_wait(sf: u32, b: Block) -> i64 {
    let blocks = END_BLOCKS * mfsk::block_samples(sf, b) as i64;
    if b == Block::Slow { (blocks + SLOW_LATE).max(SLOW_WAIT_MIN) } else { blocks }
}

/// The early end: the next block's first two arrays score under this where it would start:
/// none there. DESIGN E72 (40 trials a point): a block scores >= 2.0 even 3 dB under its
/// decode threshold, noise alone < 1.5 in 78-95 % of places (above: the usual wait).
pub const ABSENT_SCORE: f64 = 1.6;

/// A complete transmission's next (repair) block is there: its first two arrays score at
/// least this where it would start (DESIGN E76: there 9.7-13.9, none 1.9-2.0; a weak block
/// under it is no matter, its tones are too weak for a false hint, mfsk::HINT_THRESHOLD).
pub const REPAIR_SCORE: f64 = 6.0;

/// What the listener reports into: the stream's events (somebody listens) or its results.
pub(crate) struct Out<'a> {
    pub memory: &'a Locked<RxMemory>,
    pub listening: bool,
    pub events: &'a mut Vec<StreamEvent>,
    pub results: &'a mut Vec<Done>,
}

impl Out<'_> {
    fn emit(&mut self, e: Event) {
        if self.listening {
            self.events.push(StreamEvent::Rx(e));
        }
    }

    /// A "done" goes to one place (stream.rs report).
    fn done(&mut self, d: Done) {
        if self.listening {
            self.events.push(StreamEvent::Done(d));
        } else {
            self.results.push(d);
        }
    }
}

/// One transmission being received.
struct Session {
    image_id: u16,
    sf: u32,
    /// a short block's text (its id is the record's CRC-16, its state not in the memory)
    block: Block,
    /// a short block's record (empty for long blocks): a repeat is the same bytes
    record: Vec<u8>,
    round: u8,
    st: SharedState,
    desc: Description,
    layout: Option<Layout>,
    /// the description names a layout this receiver does not know (its text, said once)
    newer: Option<String>,
    /// object events waiting for the layout
    held: Vec<Event>,
    /// the first block heard (the result's "preamble")
    anchor: Sync,
    blocks: usize,
    n_before: usize,
    /// where the last block heard ends (samples of the audio fed)
    end: i64,
    /// ... and where its start was told to be
    head_at: i64,
}

/// A transmission complete before its last block: is its next (repair) block there? Its
/// tones can look like another kind's start (live run 43: "fsk256, block in 30 s" after an
/// fsk64 file), so the hints of other kinds wait for the answer (mfsk::Probe).
struct Repair {
    sf: u32,
    block: Block,
    /// where that block would start (samples of the audio fed), and its offset
    start: i64,
    offset_hz: f64,
    held: Vec<mfsk::Hint>,
}

/// The M-FSK listener (all three modes) of one band: the raw audio, or the ultra band's
/// baseband (its front end shifted it down and removed the Doppler: PROTOCOL 19.6), whose
/// blocks are the ultra-fsk* modems'.
pub(crate) struct MfskListener {
    live: mfsk::Live,
    /// the slow OFDM's blocks (EXPERIMENT, slow.rs): the same messages by another signal
    slow: crate::slow::Detector,
    ultra: bool,
    link: Option<u16>,
    /// the link the last block belonged to
    by: Option<u16>,
    /// samples of the audio so far: for the M-FSK modems, and for the slow OFDM (the ultra band's comes ~1.2 s later)
    fed: i64,
    fed_slow: i64,
    /// frames told before their time ([`Self::early`]): (start, message), until they come the usual way
    early: Vec<(i64, Vec<u8>)>,
    session: Option<Session>,
    /// the last picture (or short text: its block) received complete: a repeat of it is
    /// skipped (stream.rs done_image)
    done_image: Option<(u16, Block)>,
    /// that transmission's tail: (image_id, block, sf, where its last block ends). Its
    /// blocks after "done" are not a repeat: before RX-37 each one said "Already received"
    /// in the apps over the success just shown.
    tail: Option<(u16, Block, u32, i64)>,
    /// the record of the last short text received complete: the id (its CRC-16) alone
    /// could match another text (1 in 65 536), the bytes cannot
    done_record: Vec<u8>,
    /// where the last hinted block ends: no other hint before then
    hint_until: i64,
    /// the complete transmission's next block, while it is not known whether it comes
    repair: Option<Repair>,
    /// only what the link's partner sends is received ([`Self::seek`])
    own: bool,
}

impl Default for MfskListener {
    fn default() -> Self {
        Self::new(false)
    }
}

/// The FEC an M-FSK block names: ldpc12, or short192 for the short block.
fn fec_of(b: Block) -> &'static str {
    match b {
        Block::Long | Block::Room | Block::Slow => mfsk::FEC,
        Block::Short | Block::RoomShort | Block::Receipt | Block::RoomReceipt => SHORT_FEC,
    }
}

/// The short block's code as the results and events name it (PROTOCOL 7.2; no FEC id).
pub const SHORT_FEC: &str = "short192";

/// The part parameters an M-FSK result names (one codeword a block).
fn params(sf: u32, b: Block, ultra: bool) -> PartParams {
    PartParams { live: false, kind: crate::header::Kind::Robust, modem: mfsk::modem_name(sf, b, ultra).to_string(), fec: fec_of(b).to_string(),
                 block: BlockParams { fec: fec_of(b), depth: 1, rv: 0, contents: crate::packet::Contents::NONE, row: 0 } }
}

/// A short block's text as the packets of a one-object file (what the apps send for a
/// text: filedata::wrap(text, "message.txt", text flag)), with a block header for the
/// session: block 0, the last, round 0, part 0 of a file's description. The fountain
/// symbols from esi 0 on until they solve it (one, for any text a record holds).
fn short_packets(text: &str, image_id: u16) -> (BlockHeader, Vec<Packet>) {
    let wrapped = crate::filedata::wrap(text.as_bytes(), "message.txt", true, false, false);
    let l = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
    let d = mfsk::description(&l, 1);
    let h = BlockHeader { block_no: 0, last: true, round: 0, part: [d[0], d[1]] };
    let src = crate::fountain::split_source(&wrapped, mfsk::SYMBOL_BYTES);
    let pkts = (0..src.len() as u16 + 1).map(|esi| Packet {
        codec: CODEC_FILE, image_id, obj: 0, obj_len: wrapped.len() as u32, esi,
        data: crate::fountain::encode_symbol(&src, image_id, esi),
    }).collect();
    (h, pkts)
}

impl MfskListener {
    /// The two-way link whose blocks are read too, beside everybody's.
    pub fn set_link(&mut self, link: Option<u16>) {
        (self.link, self.slow.link) = (link, link);
    }

    /// What to look for ([`crate::stream::Seek`]): these blocks alone; `own`: of the link's own. None: everything.
    pub fn seek(&mut self, blocks: Option<&[(u32, Block)]>) {
        self.own = blocks.is_some();
        self.live.only(blocks);
        self.slow.only(blocks.map(|b| b.iter().map(|b| b.0).collect()));
        self.repair = None; // (its block may be looked for no more)
    }

    pub fn new(ultra: bool) -> MfskListener {
        MfskListener { own: false, live: mfsk::Live::of(ultra), slow: crate::slow::Detector::new(ultra), ultra, link: None, by: None, fed: 0, fed_slow: 0, early: vec![], session: None, done_image: None, tail: None,
                       done_record: Vec::new(), hint_until: 0, repair: None }
    }

    /// A transmission is open.
    pub fn receiving(&self) -> bool {
        self.session.is_some()
    }

    /// The link's frames are waited for: a slow OFDM one is told as soon as it has ended ([`Self::early`]).
    pub fn awaits_frames(&self) -> bool {
        self.own || self.link.is_some()
    }

    /// The signal has ended, and `rest` is the band's sound that [`Self::feed`] gets only later: a copy of the detector reads
    /// it now, and the link's frames in it are told at once. The detector itself goes on as if nothing was, and what the
    /// copy did not find it tells as ever.
    pub fn early(&mut self, rest: &[f64], out: &mut Out) {
        let mut copy = self.slow.clone();
        for f in copy.feed(rest) {
            let frame = match f.block {
                Block::Receipt => true,
                Block::Short => crate::link::Frame::parse(&f.message).is_some(),
                _ => false,
            };
            // (a break in its middle: half of it is enough to read it, but its sender is still speaking)
            let over = f.start + mfsk::block_samples(f.sf, f.block) as i64 <= self.fed;
            if !frame || !over || self.told_early(&f).is_some() { continue; }
            self.early.push((f.start, f.message.clone()));
            self.block(f, out);
        }
    }

    /// Where this frame is among those told early.
    fn told_early(&self, f: &mfsk::Found) -> Option<usize> {
        let near = mfsk::block_samples(f.sf, f.block) as i64 / 2;
        self.early.iter().position(|e| (e.0 - f.start).abs() < near && e.1 == f.message)
    }

    /// This frame, come the usual way, was told already.
    fn was_early(&mut self, f: &mfsk::Found) -> bool {
        // (what never came the usual way: not kept for ever)
        self.early.retain(|e| e.0 > f.start - EARLY_KEPT);
        self.told_early(f).map(|i| self.early.remove(i)).is_some()
    }

    /// `x`: the band for the M-FSK modems, `slow`: for the slow OFDM (the same sound; the ultra band's with the movement
    /// taken out, and later).
    pub fn feed(&mut self, x: &[f64], slow: &[f64], out: &mut Out) {
        let mut found = self.live.feed(x);
        found.extend(self.slow.feed(slow).into_iter().filter(|f| self.early.is_empty() || !self.was_early(f)).collect::<Vec<_>>());
        found.sort_by_key(|f| f.start); // (the three modes' detectors one after another)
        self.fed += x.len() as i64;
        self.fed_slow += slow.len() as i64;
        for f in found {
            self.block(f, out);
        }
        for h in self.live.take_hints().into_iter().chain(self.slow.take_hints()) {
            self.hint(h, out);
        }
        for r in self.live.take_rows() {
            let (levels, picked) = r.cells();
            let (arrays, _) = mfsk::layout(r.sf, r.block);
            out.emit(Event::SymbolRows { modem: mfsk::modem_name(r.sf, r.block, self.ultra).to_string(), start: r.start,
                                         symbols: mfsk::n_symbols(r.sf, r.block), tones: mfsk::tones(r.sf),
                                         arrays: arrays.iter().map(|a| a.1 as u16).collect(), first: r.first, levels,
                                         picked });
        }
        for p in self.live.take_probes() {
            // (a probe whose block decoded meanwhile, or of another transmission, is old)
            let gone = self.session.as_ref().is_some_and(|s| s.sf == p.sf && s.block == p.block && s.end == p.start)
                && p.score < ABSENT_SCORE;
            if gone {
                self.finish(out);
            }
            if self.repair.as_ref().is_some_and(|r| r.sf == p.sf && r.block == p.block && r.start == p.start) {
                self.repair_answer(p.score, out);
            }
        }
        let ended = self.session.as_ref()
            .is_some_and(|s| (if crate::slow::mode(s.sf).is_some() { self.fed_slow } else { self.fed }) > s.end + end_wait(s.sf, s.block));
        if ended {
            self.finish(out);
        }
    }

    /// The end of the audio: the last blocks, then the open transmission's "done".
    pub fn flush(&mut self, out: &mut Out) {
        for f in self.live.flush().into_iter().chain(self.slow.flush()) {
            if self.was_early(&f) { continue; }
            self.block(f, out);
        }
        if self.session.is_some() {
            self.finish(out);
        }
    }

    /// A block's start seen early: said only while no transmission is open (its blocks
    /// say more), outside a finished transmission's tail, once per block.
    fn hint(&mut self, h: mfsk::Hint, out: &mut Out) {
        let len = mfsk::block_samples(h.sf, h.block) as i64;
        // a finished transmission's tail: the transmitter's last blocks of the SAME kind,
        // within END_BLOCKS of ITS block lengths. Another kind is another transmission (live
        // run 37: a long fsk256 text 5 s after a short one was taken for the short one's tail,
        // counted in long blocks, 72 s: no hint, the zoom with its first block at 37 s)
        let in_tail = self.tail.is_some_and(|(_, b, sf, end)| {
            sf == h.sf && b == h.block && h.start <= end + END_BLOCKS * mfsk::block_samples(sf, b) as i64
        });
        // another kind's start INSIDE the finished transmission's blocks: its own tones
        // (2 symbols of slack: a hint's start is that exact)
        let inside = self.tail.is_some_and(|(_, _, _, end)| h.start + 2 * (mfsk::samples_per_symbol(h.sf) as i64) < end);
        if self.session.is_some() || in_tail || inside || h.start < self.hint_until {
            return;
        }
        if let Some(r) = self.repair.as_mut() {
            r.held.push(h);
            return;
        }
        self.hint_until = h.start + len;
        // its symbols measured as they come, for the apps' map
        if h.block != Block::Slow {
            self.live.track(h.sf, Some((h.start, h.offset_hz, h.block)));
        }
        out.emit(Event::Hint { modem: mfsk::modem_name(h.sf, h.block, self.ultra).to_string(), start: h.start, end: h.start + len,
                               freq_offset_hz: h.offset_hz, score: h.score });
    }

    /// After a complete transmission: wait for its next block at `start` (none was its last).
    fn expect_repair(&mut self, sf: u32, block: Block, start: i64, offset_hz: f64, held: Vec<mfsk::Hint>) {
        self.repair = Some(Repair { sf, block, start, offset_hz, held });
        self.live.probe(sf, start, offset_hz, block);
    }

    /// The probe of the expected repair block. There: the hints inside it were its tones, and
    /// the block after it is asked about. Not there (or not known: an infinite score): the
    /// hints that waited were another transmission's.
    fn repair_answer(&mut self, score: f64, out: &mut Out) {
        let Some(mut r) = self.repair.take() else { return };
        if score >= REPAIR_SCORE && score.is_finite() {
            let end = r.start + mfsk::block_samples(r.sf, r.block) as i64;
            if let Some(t) = self.tail.as_mut() {
                t.3 = t.3.max(end);
            }
            r.held.retain(|h| h.start >= end);
            self.expect_repair(r.sf, r.block, end, r.offset_hz, r.held);
        } else {
            for h in r.held {
                self.hint(h, out);
            }
        }
    }

    /// One decoded block.
    fn block(&mut self, f: mfsk::Found, out: &mut Out) {
        let sync = Sync { start: f.start, score: f.score, freq_offset_hz: f.offset_hz, fast_header: None, span: None, short: false };
        let newer = |what: String, out: &mut Out| {
            out.emit(Event::Preamble { start: sync.start, score: sync.score, freq_offset_hz: sync.freq_offset_hz,
                                       header: None, newer: Some(what), fast_header: None });
        };
        let mut link = None;
        let (h, pkts) = match f.block {
            Block::Long | Block::Room | Block::Slow => match mfsk::unsealed(f.message.clone(), self.link).and_then(|(m, l)| { link = l; mfsk::parse_message(&m) }) {
                None => return, // the CRC-32 failed: a false start that decoded by chance
                Some(_) if self.own && link.is_none() => return,
                Some(Message::Newer(v)) => return newer(format!("M-FSK header format {v}"), out),
                Some(Message::Block(h, pkt)) => (h, vec![pkt]),
            },
            Block::Receipt | Block::RoomReceipt => {
                if let (Some(frame), Some(way)) = (mfsk::receipt_of(&f.message).and_then(crate::link::Frame::of_receipt), crate::link::Way::of(f.sf, f.block)) {
                    out.emit(Event::Link { frame, way, start: f.start, end: f.start + mfsk::block_samples(f.sf, f.block) as i64,
                                           snr_db: f.snr_db.map(|v| way.on_frames_scale(v, self.ultra)), turns: f.turns });
                }
                return;
            }
            Block::Short | Block::RoomShort => match mfsk::parse_record(&f.message) {
                None => return, // the CRC-16 failed (or a length over 21)
                Some(Record::Text(_)) if self.own => return,
                Some(Record::Newer(v)) => {
                    if let (Some(frame), Some(way)) = (crate::link::Frame::parse(&f.message), crate::link::Way::of(f.sf, f.block)) {
                        return out.emit(Event::Link { frame, way, start: f.start, end: f.start + mfsk::block_samples(f.sf, f.block) as i64, snr_db: f.snr_db.map(|v| way.on_frames_scale(v, self.ultra)), turns: f.turns });
                    }
                    return newer(format!("M-FSK record format {v}"), out);
                }
                // (no modem sends a text in the records of the link's own frames; ultra-room-fsk16 has one of them for its short texts)
                Some(Record::Text(_)) if mfsk::record_block_of(mfsk::modem_name(f.sf, f.block, self.ultra)) != Some(f.block) => return,
                Some(Record::Text(text)) => {
                    // the record's own CRC-16 (bytes 22-23) as its id: the CRC of the whole
                    // record, its CRC included, would be the same constant for every text
                    let n = f.message.len();
                    short_packets(&text, u16::from_be_bytes([f.message[n - 2], f.message[n - 1]]))
                }
            },
        };
        let (image_id, codec) = (pkts[0].image_id, pkts[0].codec);
        let len = mfsk::block_samples(f.sf, f.block) as i64;
        // (the same content from another sender: another transmission, not the first one's tail)
        if link != self.by {
            if self.session.is_some() { self.finish(out); }
            (self.by, self.tail) = (link, None);
        }
        let same = self.session.as_ref().is_some_and(|s| s.image_id == image_id && s.sf == f.sf
                                                          && s.round == h.round && s.block == f.block);
        if !same && self.session.is_some() {
            self.finish(out);
        }
        if self.session.is_none() {
            let known = !f.block.is_record() || self.done_record == f.message;
            // a block of the transmission just completed, no gap before it (the same gap
            // that would have ended it): its tail, nothing new and nothing to say
            if let Some((id, b, sf, end)) = self.tail.as_mut() {
                if known && *id == image_id && *b == f.block && *sf == f.sf && f.start <= *end + END_BLOCKS * len {
                    *end = (*end).max(f.start + len);
                    // its last block: nothing more to wait for
                    if h.last {
                        self.repair_answer(0.0, out);
                    }
                    return;
                }
            }
            if known && self.done_image == Some((image_id, f.block)) {
                out.emit(Event::Repeat { image_id, until: f.start + if h.last { len } else { 2 * len }, link: link.is_some() });
                return;
            }
            self.start(&sync, f.sf, f.block, h.round, image_id, out);
        }
        if f.block.is_record() {
            self.session.as_mut().unwrap().record = f.message.clone();
        }
        let sess = self.session.as_mut().unwrap();
        if !sess.desc.add(h.block_no, h.part) {
            // the same image id with another description: another transmission
            self.finish(out);
            self.start(&sync, f.sf, f.block, h.round, image_id, out);
            self.session.as_mut().unwrap().desc.add(h.block_no, h.part);
        }
        let sess = self.session.as_mut().unwrap();
        sess.blocks += 1;
        sess.end = sess.end.max(f.start + len);
        sess.head_at = sync.start;
        let modem = mfsk::modem_name(f.sf, f.block, self.ultra).to_string();
        let fec = fec_of(f.block);
        let header = Header {
            modem: modem.clone(), fec: fec.into(), depth: 1, n_blocks: 1, first_block: h.block_no,
            image_id, layout: sess.layout.unwrap_or_default(),
            total_blocks: sess.desc.total_blocks().unwrap_or(0), postamble: h.last, round: h.round, rv: 0,
            carried: Default::default(), // (its packets say it)
            link,
        };
        out.emit(Event::Preamble { start: sync.start, score: sync.score, freq_offset_hz: sync.freq_offset_hz,
                                   header: Some(header), newer: None, fast_header: None });
        let evs = {
            let mut s = sess.st.lock();
            s.total += 1;
            s.tag = s.new_tag(); // (one block = one segment)
            for pkt in pkts {
                // (a short text's extra symbol, after the first solved it, adds nothing)
                if s.objects.get(&0).is_some_and(|o| o.complete()) && f.block.is_record() {
                    break;
                }
                s.add_mfsk_packet(pkt, f.iterations, h.block_no as i64);
            }
            // no points: the block's symbol map in their place (the apps' view of the last block)
            let block = Event::Block { block: h.block_no as i64, ok: 1, n: 1, snr_db: f.snr_db, turns: f.turns, modem, fec: fec.into(),
                                       view: crate::ofdm_rx::Constellation { symbols: f.map.clone(), points: f.points.clone(), bpc: if f.points.is_empty() { 0 } else { 2 }, ..Default::default() } };
            // (a burst of the link may be over before its blocks have said what the content is: its station needs their SNR now. Held with
            // the packets it never came, and a photo stayed at the slowest modem for good, run 63)
            if link.is_some() { out.emit(block) } else { s.events.push(block) }
            std::mem::take(&mut s.events)
        };
        if sess.layout.is_none() {
            let obj0 = sess.st.lock().objects.get(&0).map(|o| o.first.obj_len);
            sess.layout = match sess.desc.layout() {
                Some(Ok(l)) => Some(l),
                Some(Err(LayoutError::Newer(m))) => {
                    if sess.newer.is_none() {
                        // (said once, as a segment header's; its packets have no place to go)
                        let text = format!("picture layout {m}");
                        out.emit(Event::Preamble { start: sync.start, score: sync.score, freq_offset_hz: sync.freq_offset_hz,
                                                   header: None, newer: Some(text.clone()), fast_header: None });
                        sess.newer = Some(text);
                    }
                    None
                }
                Some(Err(LayoutError::Bad(_))) => None,
                None if codec == CODEC_FILE => mfsk::file_layout(&sess.desc, obj0),
                None => None,
            };
            if let Some(l) = sess.layout {
                // what earlier transmissions left is told AFTER the layout, as stream.rs does: the apps
                // empty their packet map at a Layout (told at the start, the packets vanished from it; live
                // 2026-12-24). This transmission's first ones are in it too; their own events follow.
                let note = {
                    let mut s = sess.st.lock();
                    s.begin(n_objects(&l));
                    (sess.n_before > 0).then(|| crate::rx::MemoryNote { packets: sess.n_before, ..s.fronts(None) })
                };
                out.emit(Event::Layout(l));
                if let Some(note) = note {
                    out.emit(Event::Memory { image_id, note });
                }
                for e in std::mem::take(&mut sess.held) {
                    out.emit(e);
                }
            }
        }
        if sess.layout.is_some() {
            for e in evs {
                out.emit(e);
            }
        } else if out.listening {
            sess.held.extend(evs);
        }
        let complete = match sess.layout {
            Some(l) => {
                let (complete, evs) = {
                    let mut s = sess.st.lock();
                    (s.all_complete(n_objects(&l)), std::mem::take(&mut s.events))
                };
                evs.into_iter().for_each(|e| out.emit(e)); // (the last object, once it is checked)
                complete
            }
            None => false,
        };
        if complete || h.last {
            self.finish(out);
            // (the slow OFDM's detector gives no hint inside its own blocks and answers no probe)
            if complete && !h.last && f.block != Block::Slow {
                self.expect_repair(f.sf, f.block, f.start + len, f.offset_hz, Vec::new());
            }
        } else {
            // where the next block would start: is it there? (the early end, feed); its symbols
            // measured as they come (the apps' map)
            if f.block != Block::Slow {
                self.live.probe(f.sf, f.start + len, f.offset_hz, f.block);
                self.live.track(f.sf, Some((f.start + len, f.offset_hz, f.block)));
            }
        }
    }

    fn start(&mut self, s: &Sync, sf: u32, block: Block, round: u8, image_id: u16, out: &mut Out) {
        let st = match block {
            Block::Long | Block::Room | Block::Slow => {
                // (what it kept is told once the layout is known: block)
                out.memory.lock().state(image_id, None, out.listening).0
            }
            // a short text is whole in its block: nothing to keep or pick up
            Block::Short | Block::RoomShort | Block::Receipt | Block::RoomReceipt => {
                let st = crate::rx::RxState { listening: out.listening, unchecked: true, ..Default::default() };
                crate::rx::Locked::new(st)
            }
        };
        let n_before = {
            let mut g = st.lock();
            g.current_params = Some(params(sf, block, self.ultra));
            g.n_before
        };
        self.repair = None;     // (what waited was this transmission's hint, or nothing)
        self.session = Some(Session { image_id, sf, block, record: Vec::new(), round, st, desc: Description::default(), layout: None, newer: None, held: vec![],
                                      anchor: s.clone(), blocks: 0, n_before, end: s.start, head_at: s.start });
    }

    /// The open transmission's result and "done".
    fn finish(&mut self, out: &mut Out) {
        let sess = self.session.take().unwrap();
        self.repair = None;
        if sess.block != Block::Slow {
            self.live.track(sess.sf, None);
        }
        let mut result: Option<ReceiveResult> = None;
        let mut reason = String::new();
        let evs = {
            let mut s = sess.st.lock();
            match sess.layout {
                Some(l) if !s.objects.is_empty() => {
                    let main = s.main_params.clone().unwrap_or_else(|| params(sess.sf, sess.block, self.ultra));
                    let mut r = make_result(&mut s, &l, sess.image_id, sess.blocks, sess.blocks, &sess.anchor, &main);
                    r.earlier_packets = sess.n_before;
                    result = Some(r);
                }
                // its packets stay in the memory: a repeat completes it
                None if !s.objects.is_empty() => reason = match (&sess.newer, sess.desc.layout()) {
                    (Some(n), _) => format!("a newer format ({n}): update the app"),
                    (None, Some(Err(LayoutError::Bad(why)))) => format!("the picture's description is wrong: {why}"),
                    _ => "the picture's description was not heard".into(),
                },
                _ => {}
            }
            if result.is_none() && reason.is_empty() {
                reason = match s.unknown_codec {
                    Some(c) => crate::packet::unknown_codec_text(c),
                    None => "no valid packet".into(),
                };
            }
            std::mem::take(&mut s.events)
        };
        if sess.layout.is_some() {
            evs.into_iter().for_each(|e| out.emit(e));
        }
        if result.as_ref().is_some_and(|r| r.ok()) {
            self.done_image = Some((sess.image_id, sess.block));
            self.tail = Some((sess.image_id, sess.block, sess.sf, sess.end));
            self.done_record = sess.record.clone();
            if !sess.block.is_record() {
                out.memory.lock().forget(sess.image_id);
            }
        } else {
            self.tail = None;
        }
        out.done(Done { result, reason, batch: false, post: PostStats::default(), head_at: sess.head_at });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Layout;
    use crate::packet::CODEC_WEBP;
    use crate::picture::LAYOUT_FILE;
    use crate::stream::StreamReceiver;
    use crate::tx::{TxParams, MORE_FRACTION};
    use crate::tx_stream::TxStream;

    fn signal(objects: &[&[u8]], l: &Layout, codec: u8, modem: &str) -> Vec<f64> {
        signal_with(objects, l, codec, modem, None)
    }

    fn signal_with(objects: &[&[u8]], l: &Layout, codec: u8, modem: &str, repair: Option<f64>) -> Vec<f64> {
        let p = TxParams::new(modem, None, None, repair).unwrap();
        TxStream::new(objects, l, codec, &p, 0, MORE_FRACTION).unwrap().collect().unwrap().0
    }

    /// The link's frames in `x` by ultrasound, with a little noise: when each is told, seconds.
    fn frames_told(x: &[f64]) -> Vec<f64> {
        let mut r = crate::channel::Rng::new(3);
        let mut rx = StreamReceiver::new(true, true, None);
        rx.set_link(Some(77));
        let mut told = vec![];
        for (i, c) in x.chunks(4800).enumerate() {
            rx.feed(&c.iter().map(|v| v + 0.003 * r.normal()).collect::<Vec<_>>());
            told.extend(rx.take_events().iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Link { .. }))).map(|_| (i + 1) as f64 * 0.1));
        }
        told
    }

    /// The ultrasonic band comes 1.2 s late (the tone is followed first); the link's frames do not wait for it.
    #[test]
    fn a_frame_by_ultrasound_is_told_as_soon_as_it_ends() {
        use crate::link::{Frame, Way};
        let p = TxParams::new("ultra-room-fsk16", None, None, None).unwrap();
        let quiet = |s: f64| vec![0.0; (s * 48_000.0) as usize];
        for way in [Way::Qpsk, Way::Hop16] {
            let f = TxStream::frame(Frame::Ask { session: 77, id: 5, silent: 9 }.to_bytes(), way, &p).unwrap().collect().unwrap().0;
            let end = |n: f64| 2.0 * n + n * f.len() as f64 / 48_000.0;
            let told = frames_told(&[quiet(2.0), f.clone(), quiet(3.0)].concat());
            assert!(told.len() == 1 && told[0] < end(1.0) + 0.4, "{way:?}: once, at once: {told:?}, its end {}", end(1.0));
            // the same frame again is another one, though the first is still on its way through the usual path
            let told = frames_told(&[quiet(2.0), f.clone(), quiet(2.0), f.clone(), quiet(3.0)].concat());
            assert!(told.len() == 2 && told[1] < end(2.0) + 0.4, "{way:?}: {told:?}");
            // the sound breaks off within it and comes back: told once, for the receiver itself did not take that for an end
            let mut broken = f.clone();
            let mid = f.len() / 2;
            broken[mid..mid + 14_400].fill(0.0);
            let told = frames_told(&[quiet(2.0), broken, quiet(3.0)].concat());
            assert!(told.len() == 1 && told[0] > end(1.0) - 0.4, "{way:?}: {told:?}, its end {}", end(1.0));
        }
    }

    fn receive(x: &[f64]) -> (Vec<StreamEvent>, Vec<Done>) {
        receive_bands(x, false)
    }

    /// As [`receive`], with the ultrasonic band on or off.
    fn receive_bands(x: &[f64], ultra: bool) -> (Vec<StreamEvent>, Vec<Done>) {
        let mut rx = StreamReceiver::new(true, ultra, None);
        for piece in x.chunks(4800) {
            rx.feed(piece);
        }
        rx.flush();
        let ev = rx.take_events();
        let done = ev.iter().filter_map(|e| match e { StreamEvent::Done(d) => Some(d.clone()), _ => None }).collect();
        (ev, done)
    }

    /// A long text on fsk16 (k source symbols, one a block, sent in order): the receiver's
    /// "partial" events show it as it arrives, a start of the text that grows block by
    /// block, long before the whole object (ROADMAP 4, the streaming text).
    #[test]
    fn a_long_text_shows_as_it_arrives() {
        let t: String = (0..120).map(|i| format!("line {i}: Привіт {}\n", i * 7919 % 1000)).collect();
        let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
        let k = text.len().div_ceil(mfsk::SYMBOL_BYTES);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let (ev, done) = receive(&signal(&[&text], &l, CODEC_FILE, "fsk16"));
        assert!(done.len() == 1 && done[0].result.as_ref().unwrap().ok());
        let mut shown = vec![];
        for e in &ev {
            match e {
                StreamEvent::Rx(Event::Partial { obj: 0, data, .. }) => {
                    let p = crate::filedata::preview_text(data).unwrap_or_default();
                    assert!(t.starts_with(&p));
                    shown.push(p.len());
                }
                StreamEvent::Rx(Event::Object { obj: 0, .. }) => break,
                _ => {}
            }
        }
        // (the first symbols hold the name; the text from about the second block)
        assert!(shown.len() >= k - 2, "{} partial events for {k} symbols", shown.len());
        assert!(shown.windows(2).all(|w| w[0] <= w[1]), "{shown:?}");
        assert!(shown[shown.len() / 2] > t.len() / 4, "{shown:?} of {}", t.len());
    }

    /// A picture's two parts of 1200 bytes by a slow modem, no sound for `gap_s` seconds from 20 s on: the events' names
    /// in order, a Memory with its packets, a Packet and a Done with how many it brought / whether it is whole.
    fn slow_with_a_gap(gap_s: usize) -> Vec<(&'static str, usize)> {
        let part = |s: u32| (0..1200u32).map(|i| (i.wrapping_mul(2654435761 + 2 * s) >> 13) as u8).collect::<Vec<u8>>();
        let (a, b) = (part(0), part(1));
        let l = Layout { mode: crate::picture::LAYOUT_IMAGE, width: 240, height: 240, cols: 1, rows: 2 };
        let mut x = vec![0.0; 48000];
        x.extend(signal(&[&a, &b], &l, CODEC_WEBP, "room-qpsk-x3"));
        x.extend(vec![0.0; 2 * 48000]);
        x[20 * 48000..(20 + gap_s) * 48000].fill(0.0);
        let (ev, _) = receive(&x);
        ev.iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Layout(_)) => Some(("layout", 0)),
            StreamEvent::Rx(Event::Memory { note, .. }) => Some(("memory", note.packets)),
            StreamEvent::Rx(Event::Packet { .. }) => Some(("packet", 1)),
            StreamEvent::Done(d) => Some(("done", d.result.as_ref().is_some_and(|r| r.ok()) as usize)),
            _ => None,
        }).collect()
    }

    /// The phone carried a few steps (live 2026-12-24): some blocks of a slow modem are lost, the transmission stays
    /// open: one layout, one "done".
    #[test]
    fn a_slow_transmission_outlives_a_break() {
        let ev = slow_with_a_gap(8);
        let n = |what| ev.iter().filter(|e| e.0 == what).count();
        assert_eq!((n("layout"), n("memory"), n("done")), (1, 0, 1), "{ev:?}");
    }

    /// A break longer than the wait: the same transmission begins again, and what it had is told after the layout
    /// (the apps empty their packet map at one), every packet of the first part.
    #[test]
    fn kept_packets_are_told_after_the_layout() {
        let ev = slow_with_a_gap(18);
        let at: Vec<usize> = ev.iter().enumerate().filter(|(_, e)| e.0 == "layout").map(|(i, _)| i).collect();
        assert_eq!(at.len(), 2, "{ev:?}");
        let before = ev[..at[1]].iter().filter(|e| e.0 == "packet").count();
        assert!(before > 5, "{ev:?}");
        assert_eq!(ev[at[1] + 1], ("memory", before), "{ev:?}");
        assert_eq!(ev.iter().filter(|e| e.0 == "memory").count(), 1, "{ev:?}");
    }

    /// The early hint (DESIGN E72): a transmission of several blocks after 5 s of noise
    /// (signal 10 dB over fsk16's threshold): its first block is hinted once, before it
    /// decodes, at its start, with its end; the later blocks (a transmission open) and the
    /// noise give none.
    #[test]
    fn the_first_block_is_hinted() {
        let t: String = (0..40).map(|i| format!("line {i}\n")).collect();
        let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let mut x = vec![0.0; 5 * 48000];
        x.extend(signal(&[&text], &l, CODEC_FILE, "fsk16"));
        x.extend(vec![0.0; 3 * 48000]);
        let power = 0.5; // (the tones' power)
        let x = crate::channel::Channel::run(crate::channel::ChannelParams {
            snr_db: Some(4.0), signal_power: power, clock_ppm: 30.0, seed: 72, ..Default::default() }, &x);
        let (ev, done) = receive(&x);
        assert!(done.len() == 1 && done[0].result.as_ref().unwrap().ok());
        let hints: Vec<(usize, i64, i64, String)> = ev.iter().enumerate().filter_map(|(i, e)| match e {
            StreamEvent::Rx(Event::Hint { modem, start, end, .. }) => Some((i, *start, *end, modem.clone())),
            _ => None,
        }).collect();
        let (first, start) = ev.iter().enumerate().find_map(|(i, e)| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(_), .. }) => Some((i, *start)),
            _ => None,
        }).unwrap();
        assert_eq!(hints.len(), 1, "{hints:?}");
        let (i, s, e, modem) = &hints[0];
        assert!(*i < first, "the hint after the block");
        assert_eq!(modem, "fsk16");
        assert!((s - start).abs() <= 2 * mfsk::samples_per_symbol(4) as i64, "hint at {s}, block at {start}");
        assert_eq!(e - s, mfsk::block_samples(4, Block::Long) as i64);
    }

    /// The first-array tier (DESIGN E73): a strong fsk64 transmission (20 dB over its decode
    /// threshold) after 5 s of noise, fed in 100 ms pieces as the apps do: one hint, at the
    /// block's start, with a score near the cap, heard less than 3 s after the start (the
    /// first array 0.22 s + the ~2 s noise reference); the two arrays' tier alone came at
    /// ~4.9 s (a quarter block, 2.9 s, + the reference).
    #[test]
    fn a_strong_block_is_hinted_by_its_first_array() {
        let t: String = (0..40).map(|i| format!("line {i}\n")).collect();
        let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let lead = 5 * 48000;
        let mut x = vec![0.0; lead];
        x.extend(signal(&[&text], &l, CODEC_FILE, "fsk64"));
        let x = crate::channel::Channel::run(crate::channel::ChannelParams {
            snr_db: Some(9.0), signal_power: 0.5, clock_ppm: 30.0, seed: 74, ..Default::default() }, &x);
        let mut rx = StreamReceiver::new(true, false, None);
        let mut fed = 0usize;
        let (mut hints, mut block) = (vec![], None);
        for piece in x.chunks(4800) {
            rx.feed(piece);
            fed += piece.len();
            for e in rx.take_events() {
                match e {
                    StreamEvent::Rx(Event::Hint { start, score, .. }) => hints.push((fed, start, score)),
                    StreamEvent::Rx(Event::Preamble { start, header: Some(_), .. }) if block.is_none() => block = Some(start),
                    _ => {}
                }
            }
            if block.is_some() {
                break;
            }
        }
        // (the block starts after the signal's own lead-in, not at `lead`)
        let block = block.expect("the first block decodes");
        assert_eq!(hints.len(), 1, "{hints:?}");
        let (heard, start, score) = hints[0];
        let tol = 2 * mfsk::samples_per_symbol(6) as i64;
        assert!((start - block).abs() <= tol, "hint at {start}, block at {block}");
        assert!(score >= mfsk::HINT1_THRESHOLD, "score {score}");
        let lag = (heard as f64 - block as f64) / 48000.0;
        println!("first-array hint {lag:.2} s after the start, score {score:.2}");
        assert!(lag < 3.0, "hint {lag:.2} s after the start");
    }

    /// A long transmission right after a short one of the same mode is hinted (live run 37:
    /// a long fsk256 text 5 s after a short one got no hint, taken for the short one's tail):
    /// fsk16, a short text, 2 s of noise, a long text: the long block hinted at its start,
    /// before it decodes (the old tail, END_BLOCKS long blocks after the short one, hid it;
    /// the short block itself, 1.4 s, decodes before a hint could come).
    #[test]
    fn a_long_text_after_a_short_one_is_hinted() {
        let long_text = crate::filedata::wrap(b"a longer text right after a short one", "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let mut x = short_signal(&["first"], 4, 0.5);
        x.extend(vec![0.0; 2 * 48000]);
        let long_from = x.len() as i64;
        x.extend(signal(&[&long_text], &l, CODEC_FILE, "fsk16"));
        let x = crate::channel::Channel::run(crate::channel::ChannelParams {
            snr_db: Some(10.0), signal_power: 0.5, clock_ppm: 30.0, seed: 75, ..Default::default() }, &x);
        let (ev, done) = receive(&x);
        assert_eq!(done.len(), 2, "{done:?}");
        let hints: Vec<(usize, i64)> = ev.iter().enumerate().filter_map(|(i, e)| match e {
            StreamEvent::Rx(Event::Hint { start, .. }) => Some((i, *start)),
            _ => None,
        }).collect();
        let long = ev.iter().enumerate().find_map(|(i, e)| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(_), .. }) if *start >= long_from => Some((i, *start)),
            _ => None,
        }).expect("the long text's first block");
        let &(i, s) = hints.iter().find(|h| h.1 >= long_from - 48000).unwrap_or_else(|| panic!("no hint on the long text: {hints:?}"));
        assert!(i < long.0, "the long block's hint after its decode");
        assert!((s - long.1).abs() <= 2 * mfsk::samples_per_symbol(4) as i64, "hint at {s}, block at {}", long.1);
    }

    /// Live run 43: an fsk64 file complete after 2 of its 3 blocks; the third (a
    /// repair block) must not be hinted as another mode's start (without the wait: 8 of 8
    /// fsk64 files, 4 of 8 fsk256). Another transmission in its place still is hinted: the
    /// file cut off after block 2, 1 s of quiet, an fsk16 text.
    #[test]
    fn a_repair_block_is_not_hinted_as_another_start() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        std::thread::scope(|sc| {
            for seed in 0..3u64 {
                let l = &l;
                sc.spawn(move || {
                    let mut rng = crate::channel::Rng::new(100 + seed);
                    let bytes: Vec<u8> = (0..180).map(|_| (rng.normal() * 64.0) as i64 as u8).collect();
                    let file = crate::filedata::wrap(&bytes, "file.bin", false, false, false);
                    let full = signal(&[&file], l, CODEC_FILE, "fsk64");
                    let run = |x: &[f64]| {
                        let x = crate::channel::Channel::run(crate::channel::ChannelParams {
                            snr_db: Some(15.0), signal_power: 0.5, clock_ppm: 30.0, seed, ..Default::default() }, x);
                        let (ev, done) = receive(&x);
                        assert!(done[0].result.as_ref().unwrap().ok());
                        let hints: Vec<String> = ev.iter().filter_map(|e| match e {
                            StreamEvent::Rx(Event::Hint { modem, .. }) => Some(modem.clone()), _ => None }).collect();
                        (hints, done.len())
                    };
                    assert_eq!(run(&full), (vec!["fsk64".to_string()], 1), "{seed}");
                    let len = mfsk::block_samples(6, Block::Long);
                    let text = crate::filedata::wrap(b"a longer text right after a short one", "message.txt", true, false, false);
                    let mut x = full[..(0.3 * 48000.0) as usize + 2 * len].to_vec();
                    x.extend(vec![0.0; 48000]);
                    x.extend(signal(&[&text], l, CODEC_FILE, "fsk16"));
                    x.extend(vec![0.0; len / 2]);
                    let (hints, done) = run(&x);
                    assert_eq!((hints, done), (vec!["fsk64".to_string(), "fsk16".to_string()], 2), "{seed}");
                });
            }
        });
    }

    /// The early end (ROADMAP 4): an fsk64 transmission cut off after its second block, noise
    /// after it: its "done" (incomplete) comes ~1/4 block after the cut, once the next
    /// block's first two arrays are missing where it would start, not after END_BLOCKS
    /// block lengths (23.6 s).
    #[test]
    fn a_transmission_cut_off_ends_early() {
        let t: String = (0..300).map(|i| format!("line {i}\n")).collect();
        let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let full = signal(&[&text], &l, CODEC_FILE, "fsk64");
        let (ev, _) = receive(&full);
        let start0 = ev.iter().find_map(|e| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) if h.first_block == 0 => Some(*start),
            _ => None,
        }).unwrap();
        let len = mfsk::block_samples(6, Block::Long) as i64;
        let cut = (start0 + 2 * len) as usize;
        assert!(full.len() > cut + len as usize, "at least 3 blocks");
        let mut x = full[..cut].to_vec();
        x.extend(vec![0.0; 30 * 48000]);
        let x = crate::channel::Channel::run(crate::channel::ChannelParams {
            snr_db: Some(0.0), signal_power: 0.5, clock_ppm: 30.0, seed: 73, ..Default::default() }, &x);
        let mut rx = StreamReceiver::new(true, false, None);
        let mut fed = 0usize;
        let mut done_at = None;
        for piece in x.chunks(4800) {
            rx.feed(piece);
            fed += piece.len();
            if rx.take_events().iter().any(|e| matches!(e, StreamEvent::Done(d) if d.result.as_ref().is_some_and(|r| !r.ok()))) {
                done_at = Some(fed);
                break;
            }
        }
        let after = done_at.expect("a done before the audio's end") as f64 - cut as f64;
        let secs = after / 48000.0;
        println!("done {secs:.1} s after the cut (block {:.1} s)", len as f64 / 48000.0);
        assert!(after < 0.25 * len as f64 + 4.0 * 48000.0, "done {secs:.1} s after the cut");
    }

    /// The end sound (TX-25, tx::end_sound): after an audible M-FSK transmission, in the
    /// airtime, off when switched off, never on an ultra modem; the text still arrives.
    #[test]
    fn the_end_sound_after_an_mfsk_text() {
        let text = crate::filedata::wrap("CQ CQ de Phonon, a text in one block or two".as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let sound = (crate::tx::END_SOUND_GAP_S * 48000.0) as usize + crate::tx::end_sound().len();
        let build = |modem: &str, on: bool| {
            let mut p = TxParams::new(modem, None, None, None).unwrap();
            p.end_sound = on;
            let x = TxStream::new(&[&text], &l, CODEC_FILE, &p, 0, MORE_FRACTION).unwrap().collect().unwrap().0;
            let air = crate::tx::airtime_objects(&[&text], &l, &p, 0, MORE_FRACTION).unwrap();
            assert_eq!(x.len(), (air * 48000.0).round() as usize, "{modem} {on}: the airtime is the signal's length");
            x
        };
        let (on, off) = (build("fsk16", true), build("fsk16", false));
        assert_eq!(on.len(), off.len() + sound);
        // the sound itself: the last 0.3 s before the tail's silence, at the tones' level
        let tail = (crate::tx::TAIL_SILENCE_S * 48000.0) as usize;
        let s = &on[on.len() - tail - crate::tx::end_sound().len()..on.len() - tail];
        let peak = s.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        assert!((peak - crate::tx::AMPLITUDE).abs() < 0.01, "peak {peak}");
        assert_eq!(build("ultra-room-fsk16", true).len(), build("ultra-room-fsk16", false).len());
        let (_, done) = receive(&on);
        assert!(done.len() == 1 && done[0].result.as_ref().unwrap().ok());
    }

    /// No detector takes the end sound for a start: 20 of them, 1 s apart, clean, 20 dB and
    /// 0 dB over white noise, through the stream receiver (every OFDM / FSK band, M-FSK,
    /// the ultra band) and the SSTV detector with starts without a VIS on.
    #[test]
    fn no_detector_takes_the_end_sound_for_a_start() {
        let sound: Vec<f64> = crate::tx::end_sound().iter().map(|v| v * crate::tx::AMPLITUDE).collect();
        let mut x = Vec::new();
        for _ in 0..20 {
            x.extend(vec![0.0; 48000]);
            x.extend(&sound);
        }
        x.extend(vec![0.0; 48000]);
        for snr in [None, Some(20.0), Some(0.0)] {
            let y = crate::channel::Channel::run(crate::channel::ChannelParams {
                snr_db: snr, signal_power: crate::channel::active_power(&sound), seed: 74, ..Default::default() }, &x);
            let (ev, done) = receive_bands(&y, true);
            let starts: Vec<&StreamEvent> = ev.iter()
                .filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. } | Event::Hint { .. }))).collect();
            assert!(starts.is_empty() && done.is_empty(), "{snr:?}: {starts:?}");
            let mut sstv = crate::sstv::Live::new(true);
            for piece in y.chunks(4800) {
                sstv.feed(piece);
            }
            sstv.flush();
            let n = sstv.take_events().iter().filter(|e| matches!(e, crate::sstv::LiveEvent::Start(_))).count();
            assert_eq!(n, 0, "{snr:?}: SSTV starts");
        }
    }

    /// A one-packet text too long for a short record (30 letters) on fsk16: sent in ONE
    /// long block (tx::one_codeword, DESIGN E62), the file's layout from object 0 alone;
    /// received whole.
    #[test]
    fn a_short_text_in_one_block() {
        let text = crate::filedata::wrap("Привіт, світ! Як справи у вас?".as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let x = signal(&[&text], &l, CODEC_FILE, "fsk16");
        let p = TxParams::new("fsk16", None, None, None).unwrap();
        // 0.6 s of silence + 1 block of 4.304 s + the end sound (TX-25)
        assert_eq!(x.len(), (0.6 * 48000.0) as usize + p.block_samples() + p.end_sound_samples());
        let (_, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok());
        assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()));
    }

    /// The same text with a repair fraction the user chose (10 %): 2 long blocks, "done"
    /// after the first, the second (repair) block skipped without a word (RX-37).
    #[test]
    fn a_short_text_with_its_repair_block() {
        let text = crate::filedata::wrap("Привіт, світ! Як справи у вас?".as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let x = signal_with(&[&text], &l, CODEC_FILE, "fsk16", Some(0.1));
        let p = TxParams::new("fsk16", None, None, None).unwrap();
        // 0.6 s of silence + 2 blocks of 4.304 s + the end sound (TX-25)
        assert_eq!(x.len(), (0.6 * 48000.0) as usize + 2 * p.block_samples() + p.end_sound_samples());
        let (ev, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok());
        assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()));
        assert_eq!(r.modem, "fsk16");
        // the layout came before the object
        let li = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Layout(_)))).unwrap();
        let oi = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Object { .. }))).unwrap();
        assert!(li < oi);
        // its second block (the repair one) after "done": skipped without a word (RX-37;
        // before, a Repeat the apps showed as "Already received" over the success)
        assert!(!ev.iter().any(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))), "a repeat in its own tail");
        assert_eq!(ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count(), 1);
    }

    /// The same text sent again after a gap of END_BLOCKS block lengths: no new "done",
    /// its blocks say Repeat (the apps: "Already received"), as the other modems do.
    #[test]
    fn the_same_text_again_after_a_gap_is_a_repeat() {
        // (too long for a short record: the long blocks' repeat; the short one's below)
        let text = crate::filedata::wrap(b"CQ CQ CQ de Phonon, the long way", "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let one = signal(&[&text], &l, CODEC_FILE, "fsk16");
        let gap = vec![0.0; (END_BLOCKS as usize + 1) * mfsk::block_samples(4, mfsk::Block::Long)];
        let x: Vec<f64> = one.iter().chain(&gap).chain(&one).copied().collect();
        let (ev, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        assert!(done[0].result.as_ref().unwrap().ok());
        let repeats = ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))).count();
        // one block a sending since tx::one_codeword (DESIGN E62; two before)
        assert_eq!(repeats, 1, "the second sending's one block");
    }

    /// A receiver that begins in the middle (50 ms before block 3 of a 2-tile picture):
    /// the description is collected from the blocks heard (parts 3, 0, 1, 2), the objects'
    /// events wait for it, the picture is complete (fountain repair, 1.0).
    #[test]
    fn begun_in_the_middle() {
        let a: Vec<u8> = (0..700).map(|i| (i * 7 % 251) as u8).collect();
        let b: Vec<u8> = (0..500).map(|i| (i * 13 % 241) as u8).collect();
        // (a picture in 2 tiles: the payloads are not WebP, the receiver only collects them)
        let l = Layout { mode: 1, width: 64, height: 32, cols: 2, rows: 1 };
        let p = TxParams::new("fsk16", None, None, Some(1.0)).unwrap();
        let (x, tl) = TxStream::new(&[&a, &b], &l, CODEC_WEBP, &p, 0, MORE_FRACTION).unwrap().collect().unwrap();
        assert!(tl.len() >= 10);
        let cut = tl[3].start - 2400;
        assert!(cut > tl[2].start);
        let (ev, done) = receive(&x[cut..]);
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok(), "{:?}", done[0].reason);
        assert_eq!(r.objects[&0].as_deref(), Some(a.as_slice()));
        assert_eq!(r.objects[&1].as_deref(), Some(b.as_slice()));
        let li = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Layout(_)))).unwrap();
        let first_packet = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Packet { .. }))).unwrap();
        assert!(li < first_packet, "held until the layout");
        // the layout needs parts 0..2: blocks 3, 4, 5, 6 heard (3 = total, 4 = mode, 5, 6)
        let blocks_before = ev[..li].iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count();
        assert_eq!(blocks_before, 4);
    }

    /// Short blocks as audio (PROTOCOL 19.5; the transmitter sends none yet): `lead` s of
    /// silence before each record's block, 1 s after the last.
    fn short_signal(texts: &[&str], sf: u32, lead: f64) -> Vec<f64> {
        let mut x = Vec::new();
        for t in texts {
            x.extend(vec![0.0; (lead * 48000.0) as usize]);
            let rec = mfsk::build_record(t).unwrap();
            x.extend(mfsk::modulate_block(&rec, sf, Block::Short).unwrap().iter().map(|v| 0.5 * v));
        }
        x.extend(vec![0.0; 48000]);
        x
    }

    /// A block is decoded once its audio is here, not 1.5 blocks later (mfsk.rs try_ripe):
    /// fsk256's short block (12.8 s) with 3 s of silence after it, fed in 0.1 s pieces and
    /// never flushed, still gives its "done" (it came 7.9 s after the end before; a
    /// listener stopped earlier showed the text only then). The ~2 s left are the
    /// detector's normalisation blocks.
    #[test]
    fn a_block_is_decoded_soon_after_its_end() {
        let mut x = short_signal(&["CQ CQ"], 8, 0.5);
        x.truncate(x.len() - 48000);
        x.extend(vec![0.0; 3 * 48000]);
        let mut rx = StreamReceiver::new(true, false, None);
        for piece in x.chunks(4800) {
            rx.feed(piece);
        }
        let ev = rx.take_events();
        let done: Vec<&Done> = ev.iter().filter_map(|e| match e { StreamEvent::Done(d) => Some(d), _ => None }).collect();
        assert_eq!(done.len(), 1, "no done within 3 s of the block's end");
        assert_eq!(text_of(done[0]), "CQ CQ");
    }

    /// The text a result holds, as the apps unwrap it.
    fn text_of(d: &Done) -> String {
        let r = d.result.as_ref().unwrap_or_else(|| panic!("{}", d.reason));
        assert!(r.ok());
        let f = crate::filedata::unwrap(r.objects[&0].as_deref().unwrap(), None).unwrap();
        assert!(f.text && f.name == "message.txt");
        String::from_utf8(f.data).unwrap()
    }

    /// A short block's text on every mode, in both charsets: one "done" with an ordinary
    /// text (the object the apps send for a text), the mode and the short code named.
    #[test]
    fn a_short_block_text() {
        for (sf, t) in [(4, "CQ CQ de Phonon 73"), (6, "Їжак Ґава є: Phonon"), (8, "Привіт, 73!")] {
            let (ev, done) = receive(&short_signal(&[t], sf, 1.0));
            assert_eq!(done.len(), 1, "SF{sf}: {done:?}");
            assert_eq!(text_of(&done[0]), t);
            let r = done[0].result.as_ref().unwrap();
            assert_eq!((r.modem.as_str(), r.fec.as_str()), (mfsk::name_of(sf, false), SHORT_FEC));
            assert!(r.objects[&0].as_deref() == Some(crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false).as_slice()));
            assert_eq!(ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count(), 1);
            assert!(ev.iter().any(|e| matches!(e, StreamEvent::Rx(Event::Object { .. }))));
            assert!(!ev.iter().any(|e| matches!(e, StreamEvent::Rx(Event::Memory { .. }))));
        }
    }

    /// The same short text twice with no gap: one "done", the second block its tail (no
    /// word); after a gap of END_BLOCKS short blocks: Repeat; another text: its own "done".
    #[test]
    fn short_repeats_known_by_content() {
        let gap = (END_BLOCKS + 1) as f64 * mfsk::block_samples(4, Block::Short) as f64 / 48000.0;
        let x: Vec<f64> = [short_signal(&["CQ CQ", "CQ CQ"], 4, 0.3), short_signal(&["CQ CQ", "73!"], 4, gap)].concat();
        let (ev, done) = receive(&x);
        let texts: Vec<String> = done.iter().map(text_of).collect();
        assert_eq!(texts, vec!["CQ CQ", "73!"]);
        let repeats = ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))).count();
        assert_eq!(repeats, 1, "the third CQ CQ, after the gap");
    }

    /// Short and long transmissions back to back: each received, a short block ending an
    /// open long transmission as another transmission does.
    #[test]
    fn short_and_long_mixed() {
        let long_text = crate::filedata::wrap(b"a longer text sent the old way", "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let long = signal(&[&long_text], &l, CODEC_FILE, "fsk16");
        let x: Vec<f64> = [short_signal(&["first"], 4, 0.5), long, short_signal(&["second"], 4, 0.2)].concat();
        let (_, done) = receive(&x);
        let mut texts: Vec<String> = done.iter().map(text_of).collect();
        texts.sort();
        assert_eq!(texts, vec!["a longer text sent the old way", "first", "second"]);
    }

    /// The transmitter's short block (TX-23, PROTOCOL 19.5): a text that fits a record goes
    /// out as ONE short block on every mode (fsk16 1.376 s instead of 4.304), received as
    /// the same object the app sent; with a repair fraction 2 identical short blocks, the
    /// second skipped without a word.
    #[test]
    fn a_short_text_through_the_transmitter() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        for (sf, modem, t) in [(4, "fsk16", "Привіт, світ"), (6, "fsk64", "CQ de Phonon"), (8, "fsk256", "73!")] {
            let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
            let x = signal(&[&text], &l, CODEC_FILE, modem);
            // (+ the end sound, TX-25)
            let es = TxParams::new(modem, None, None, None).unwrap().end_sound_samples();
            assert_eq!(x.len(), (0.6 * 48000.0) as usize + mfsk::block_samples(sf, Block::Short) + es, "{modem}");
            let (_, done) = receive(&x);
            assert_eq!(done.len(), 1, "{modem}: {done:?}");
            let r = done[0].result.as_ref().unwrap();
            assert!(r.ok() && r.fec == SHORT_FEC);
            assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()), "{modem}");
        }
        let text = crate::filedata::wrap("Привіт, світ".as_bytes(), "message.txt", true, false, false);
        let x = signal_with(&[&text], &l, CODEC_FILE, "fsk16", Some(0.1));
        let es = TxParams::new("fsk16", None, None, None).unwrap().end_sound_samples();
        assert_eq!(x.len(), (0.6 * 48000.0) as usize + 2 * mfsk::block_samples(4, Block::Short) + es);
        let (ev, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        assert_eq!(done[0].result.as_ref().unwrap().objects[&0].as_deref(), Some(text.as_slice()));
        assert!(!ev.iter().any(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))));
        assert_eq!(ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count(), 1);
    }

    /// The room modems through the transmitter (PROTOCOL 19.7): a short text goes out as one
    /// ROOM block (no short block: it has no echo defence), and a two-block file as two;
    /// received as room blocks, named room-fsk64 / -fsk256, the objects as sent.
    #[test]
    fn room_modems_through_the_transmitter() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        for (sf, modem) in [(6, "room-fsk64"), (8, "room-fsk256")] {
            let text = crate::filedata::wrap("CQ de Phonon".as_bytes(), "message.txt", true, false, false);
            let x = signal(&[&text], &l, CODEC_FILE, modem);
            let es = TxParams::new(modem, None, None, None).unwrap().end_sound_samples();
            assert_eq!(x.len(), (0.6 * 48000.0) as usize + mfsk::block_samples(sf, Block::Room) + es, "{modem}");
            let (ev, done) = receive(&x);
            assert_eq!(done.len(), 1, "{modem}: {done:?}");
            let r = done[0].result.as_ref().unwrap();
            assert!(r.ok() && r.fec == mfsk::FEC, "{modem}");
            assert_eq!(r.modem, modem);
            assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()), "{modem}");
            assert!(ev.iter().any(|e| matches!(e, StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) if h.modem == modem)));
        }
        let file = crate::filedata::wrap(&[0x5Au8; 200], "data.bin", false, false, false);
        let x = signal_with(&[&file], &l, CODEC_FILE, "room-fsk64", Some(0.0));
        let (_, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok());
        assert_eq!(r.objects[&0].as_deref(), Some(file.as_slice()));
    }

    /// The packets' colours (rx::mfsk_margin_class, DESIGN E86): a strong fsk16 file decodes
    /// "easily"; 0.5 dB over the threshold (-6 dB in 3 kHz) not one of its packets does. Until
    /// 2026-12-23 every M-FSK packet was "easily", so the apps advised a faster modem.
    #[test]
    fn a_packet_tells_how_easily_its_block_decoded() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let bytes: Vec<u8> = (0..600u32).map(|i| (i * i * 7919 >> 5) as u8).collect();
        let file = crate::filedata::wrap(&bytes, "data.bin", false, false, false);
        let x = signal(&[&file], &l, CODEC_FILE, "fsk16");
        let margins = |snr_db: f64| -> Vec<Option<u8>> {
            let sigma = crate::channel::noise_sigma(crate::channel::active_power(&x), snr_db);
            let mut rng = crate::channel::Rng::new(86);
            let y: Vec<f64> = x.iter().map(|v| v + sigma * rng.normal()).collect();
            receive(&y).0.iter().filter_map(|e| match e {
                StreamEvent::Rx(Event::Packet { margin, .. }) => Some(*margin), _ => None }).collect()
        };
        let (strong, weak) = (margins(10.0), margins(-5.5));
        assert!(strong.len() >= 6 && strong.iter().all(|&m| m == Some(0)), "{strong:?}");
        assert!(weak.len() >= 3 && weak.iter().all(|&m| m >= Some(1)), "{weak:?}");
    }

    /// A moving phone: the sound read at t - d(t), d = amp_m / 343 m/s x sin(2 pi hz t)
    /// (windowed-sinc interpolation, 32 taps: exact enough at 19 kHz).
    fn moving(x: &[f64], amp_m: f64, hz: f64) -> Vec<f64> {
        use std::f64::consts::PI;
        let sr = 48000.0;
        (0..x.len()).map(|i| {
            let t = i as f64 / sr;
            let pos = i as f64 - amp_m / 343.0 * (2.0 * PI * hz * t).sin() * sr;
            let k0 = pos.floor() as i64;
            let mut acc = 0.0;
            for k in k0 - 15..=k0 + 16 {
                if k < 0 || k as usize >= x.len() {
                    continue;
                }
                let u = pos - k as f64;
                let sinc = if u.abs() < 1e-12 { 1.0 } else { (PI * u).sin() / (PI * u) };
                let w = 0.5 + 0.5 * (PI * u / 16.0).cos();
                acc += x[k as usize] * sinc * w;
            }
            acc
        }).collect()
    }

    /// The ultrasonic variant (PROTOCOL 19.6, TX-24 / RX-40): ultra-fsk* is the same block
    /// moved to 17.5-19.5 kHz, without a pilot; heard by the ultra band's listener and named
    /// ultra-fsk*, not by the audible one; a receiver without the ultra band hears nothing.
    /// The Doppler tracker (mfsk::block_powers_tracked, E67): ultra-fsk64 on a moving phone
    /// (+-5 cm at 1 Hz) at -10.5 dB in 3 kHz: the sync's offset line alone decodes 1 of
    /// these 5 trials (RX-41: 90 % only from -8 dB), with the tracker 5 of 5.
    #[test]
    fn the_tracker_receives_a_moving_phone() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let text = crate::filedata::wrap("CQ de Phonon".as_bytes(), "message.txt", true, false, false);
        let x = moving(&signal(&[&text], &l, CODEC_FILE, "ultra-fsk64"), 0.05, 1.0);
        let sigma = crate::channel::noise_sigma(crate::channel::active_power(&x), -10.5);
        let mut ok = 0;
        for seed in 0..5 {
            let mut rng = crate::channel::Rng::new(670 + seed);
            let y: Vec<f64> = x.iter().map(|v| v + sigma * rng.normal()).collect();
            let (_, done) = receive_bands(&y, true);
            ok += done.iter().filter(|d| d.result.as_ref().is_some_and(|r| r.objects.get(&0).and_then(|o| o.as_deref()) == Some(text.as_slice()))).count();
        }
        assert!(ok >= 4, "{ok} of 5 at -10.5 dB moving");
    }

    /// A short text on each mode, a long one (too long for a record) on ultra-room-fsk16, and a
    /// short one while the phone moves +-5 cm at 1 Hz (0.31 m/s: Doppler up to +-17 Hz).
    #[test]
    fn the_ultrasonic_variant() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let long = "Привіт, світ! Як справи у вас?";
        for (modem, t) in [("ultra-room-fsk16", "Привіт, світ"), ("ultra-fsk64", "CQ de Phonon"), ("ultra-fsk256", "73!"),
                           ("ultra-room-fsk16", long), ("ultra-room-fsk64", "CQ de Phonon")] {
            let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
            let x = signal(&[&text], &l, CODEC_FILE, modem);
            // nothing left in the audible M-FSK band: < -40 dB of the whole
            let low: f64 = {
                let z = mfsk::Baseband::all(&x); // mixed down by FC, low-passed: 500-2500 Hz
                z.iter().map(|c| c.norm_sqr()).sum::<f64>() / z.len() as f64
            };
            let all: f64 = x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64;
            assert!(low < all * 1e-4, "{modem}: audible band {:.1} dB", 10.0 * (low / all).log10());
            // no pilot (PROTOCOL 19.6): the lead silence stays silent
            assert!(x[..(0.25 * 48000.0) as usize].iter().all(|v| v.abs() < 1e-9), "{modem}: a pilot in the lead");
            let (_, done) = receive_bands(&x, true);
            assert_eq!(done.len(), 1, "{modem} {t}: {done:?}");
            let r = done[0].result.as_ref().unwrap();
            assert!(r.ok(), "{modem}");
            assert_eq!(r.modem, modem);
            assert_eq!(r.fec, if t == long || mfsk::record_block_of(modem).is_none() { mfsk::FEC } else { SHORT_FEC }, "{modem} {t}");
            assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()), "{modem}");
            let (_, none) = receive_bands(&x, false);
            assert!(none.is_empty(), "{modem}: heard without the ultra band: {none:?}");
        }
        let text = crate::filedata::wrap("Привіт, світ".as_bytes(), "message.txt", true, false, false);
        for modem in ["ultra-room-fsk16", "ultra-fsk64", "ultra-room-fsk64"] {
            let x = moving(&signal(&[&text], &l, CODEC_FILE, modem), 0.05, 1.0);
            let (_, done) = receive_bands(&x, true);
            assert_eq!(done.len(), 1, "{modem} moving: {done:?}");
            assert_eq!(done[0].result.as_ref().unwrap().objects[&0].as_deref(), Some(text.as_slice()), "{modem} moving");
        }
        // and the audible one is still named fsk16 with the ultra band on
        let x = signal(&[&text], &l, CODEC_FILE, "fsk16");
        let (_, done) = receive_bands(&x, true);
        assert_eq!(done.len(), 1, "{done:?}");
        assert_eq!(done[0].result.as_ref().unwrap().modem, "fsk16");
    }

    /// EXPERIMENT (slow.rs): a file of a few blocks and a one-block text by every slow OFDM modem that fits a
    /// test, whole, named by its modem, points shown; the ultrasonic ones on a moving phone too.
    #[test]
    fn the_slow_ofdm() {
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let long: String = "The quick brown fox 0123456789. ".repeat(12);
        for (modem, t, cm) in [("room-qpsk-x3", long.as_str(), 0.0), ("room-qpsk-x6", long.as_str(), 0.0), ("room-qpsk-x11", "CQ de Phonon", 0.0), ("room-qpsk-x23", "73!", 0.0),
                               ("ultra-qpsk-x3", long.as_str(), 0.0), ("ultra-qpsk-x3", long.as_str(), 0.05), ("ultra-qpsk-x5", long.as_str(), 0.05),
                               ("ultra-qpsk-x11", "CQ de Phonon", 0.05), ("ultra-qpsk-x21", "73!", 0.05)] {
            let text = crate::filedata::wrap(t.as_bytes(), "message.txt", true, false, false);
            let x = signal(&[&text], &l, CODEC_FILE, modem);
            let x = if cm > 0.0 { moving(&x, cm, 1.0) } else { x };
            let (events, done) = receive_bands(&x, true);
            assert_eq!(done.len(), 1, "{modem} {cm}: {done:?}");
            let r = done[0].result.as_ref().unwrap_or_else(|| panic!("{modem} {cm}: {done:?}"));
            assert_eq!((r.modem.as_str(), r.objects[&0].as_deref()), (modem, Some(text.as_slice())), "{modem} {cm}");
            let shown = events.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Block { view, .. }) if view.bpc == 2 && view.points.len() == 2040)).count();
            assert!(shown >= 1, "{modem}: no points");
        }
    }
}
