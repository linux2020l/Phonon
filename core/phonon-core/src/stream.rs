//! The streaming receiver (python/phonon/stream.py): audio in pieces as it comes from
//! a microphone; a transmission decoded while it plays (CORE.md 11, stage 3d).
//!
//!   idle      every HOP_S, look for a preamble in the newest audio
//!   preamble  wait for the header's audio, read it; no header = false alarm
//!   segment   decode each block the moment its audio is complete (SegmentDecoder)
//!   next      the next segment's preamble right after the last block; same settings =
//!             next segment, other settings of the same picture = next part, another
//!             picture = a new transmission; none after a full segment = decode the
//!             segment at the predicted place anyway
//!   done      every object complete, or the transmission ended: if something is
//!             missing, one batch pass (receiver::receive_band) over the audio kept so far
//!
//! Two bands: one BandReceiver on the audio (dewarped by the air pilot) and one on the
//! ultrasonic band shifted down; both share the results and the memory. The analog
//! picture modem is not here yet (stage 3e): its transmission ends with a "done" event
//! without a result. The same events and results as the reference, piece for piece.

use std::cell::RefCell;
use std::rc::Rc;

use crate::doppler::Dewarper;
use crate::header::{Header, Kind, Layout};
use crate::receiver::{self, data_freq_offset, header_kind, make_result, n_objects, sync_samples, PartParams,
                      ReceiveResult, Sync, MIN_PREAMBLE_SCORE};
use crate::analog;
use crate::rx::{Event, RxMemory, SharedState};
use crate::segment::{RxModem, SegmentDecoder, MAX_TIMING_STEP};
use crate::store::{AudioStore, SampleFormat};
use crate::signals::AIR_PILOT_HZ;
use crate::sync as syncmod;
use crate::ultra::Downconverter;

pub const HOP_S: f64 = 0.25;
pub const NEXT_TOLERANCE_S: f64 = 0.3;
pub const KEEP_S: f64 = 60.0;
/// Raw audio kept in the store while no transmission is open (P5): the bands' KEEP_S, plus
/// room for the front ends' delay.
pub const STORE_KEEP_S: f64 = KEEP_S + 10.0;
/// Raw audio read on both sides of a post-processing window (the front end's pilot
/// tracker locks in it).
pub const RAW_MARGIN_S: f64 = 3.0;
pub const CUT_BLOCKS: usize = 2;
const SR: f64 = 48000.0;

fn round_i(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// The growing audio of one band with `base` = the absolute index of its first sample.
#[derive(Default)]
struct Buffer {
    data: Vec<f64>,
    base: i64,
}

impl Buffer {
    fn end(&self) -> i64 {
        self.base + self.data.len() as i64
    }

    fn drop_before(&mut self, absolute: i64) {
        let k = (absolute - self.base).clamp(0, self.data.len() as i64) as usize;
        if k > 0 {
            self.data.drain(..k);
            self.base += k as i64;
        }
    }
}

/// The audible band's dewarper or the ultra band's downconverter.
enum FrontEnd {
    Dewarp(Box<Dewarper>),
    Down(Box<Downconverter>),
}

impl FrontEnd {
    fn process(&mut self, x: &[f64]) -> Vec<f64> {
        match self {
            FrontEnd::Dewarp(d) => d.process(x),
            FrontEnd::Down(d) => d.process(x),
        }
    }

    fn flush(&mut self) -> Vec<f64> {
        match self {
            FrontEnd::Dewarp(d) => d.flush(),
            FrontEnd::Down(d) => d.flush(),
        }
    }

    fn locked(&self) -> bool {
        match self {
            FrontEnd::Dewarp(d) => d.tracker.locked(),
            FrontEnd::Down(d) => d.tracker.locked(),
        }
    }
}

/// One part of the open transmission (the reference's session["part"]).
struct Part {
    params: PartParams,
    modem: Rc<RxModem>,
    key: (String, String, u8, u8, u8),
    /// (segment number in the part, preamble start) of the preambles heard
    syncs: Vec<(i64, i64)>,
    j: i64,
    seg_len: i64,
    bps: usize,
}

/// The open transmission (the reference's session dict).
struct Session {
    image_id: u16,
    layout: Layout,
    anchor: Sync,
    st: SharedState,
    syncs: usize,
    headers: usize,
    dec: Option<SegmentDecoder>,
    part: Option<Part>,
    n_before: usize,
    lookback_from: i64,
    next_at: i64,
    n_blocks: usize,
    first_block: i64,
    df: f64,
    inferred: bool,
    good_before: usize,
    rescan_from: Option<i64>,
    cut_searched: i64,
    /// joined at the postamble: nothing was decoded live, the post-processing is the
    /// whole reception (always run)
    late: bool,
    /// where the open segment's preamble starts (also a guessed one's)
    seg_from: i64,
    /// [start, end) of the segments the live pass decoded whole, every codeword good: the
    /// post-processing has nothing to win there and skips windows made only of them
    clean: Vec<(i64, i64)>,
}

fn key_of(h: &Header) -> (String, String, u8, u8, u8) {
    (h.modem.clone(), h.fec.clone(), h.rs_parity, h.depth, h.round)
}

/// The kind whose header is the longest a preamble's blip allows (blip unclear: robust).
fn blip_kind(s: &Sync) -> Kind {
    if s.fast_header == Some(true) { Kind::Air } else { Kind::Robust }
}

/// A "done" result as the stream reports it: the result or None, the reason, and
/// whether it came from the live pass or the final batch pass.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub result: Option<ReceiveResult>,
    pub reason: String,
    pub batch: bool,
    /// what the post-processing cost (stability plan 5.3b: measured before it is sliced)
    pub post: PostStats,
}

/// The post-processing of one transmission: windows decoded / skipped (decoded whole
/// live), the seconds they took in all and the longest single window (the longest time
/// one call would block if the post-processing ran one window per call).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PostStats {
    pub windows: usize,
    pub skipped: usize,
    pub secs: f64,
    pub longest_s: f64,
    /// before the post-processing (to choose when it is worth running, plan 5.3b, variant
    /// B): the objects heard / in the layout, and the source symbols the heard but
    /// incomplete objects still lacked (sum over them of K minus the decoder's rank)
    pub objects_heard: usize,
    pub objects_total: usize,
    pub missing_before: usize,
    pub k_before: usize,
    /// not run: not worth it (POST_MAX_MISSING)
    pub declined: bool,
}

/// The post-processing runs only when it has a chance (plan 5.3b, variant B, the author
/// 2026-11-30): every object of the picture heard and at most this share of their source
/// symbols missing. Measured after the clock fix (5f24423): it completed 1 of 83
/// simulated transmissions (2 of 995 symbols missing) and 0 of 20 live ones (median
/// 52 % / 86 % missing), for ~2700 s of CPU. A picture not completed stays in the
/// memory of unfinished pictures: a repeat completes it.
pub const POST_MAX_MISSING: f64 = 0.10;

impl PostStats {
    fn worth_it(&self) -> bool {
        self.objects_total > 0 && self.objects_heard == self.objects_total
            && self.missing_before as f64 <= POST_MAX_MISSING * self.k_before as f64
    }
}

struct Shared<'a> {
    memory: &'a RefCell<RxMemory>,
    events: &'a mut Vec<StreamEvent>,
    listening: bool,
    /// the raw input and this band's journal (the post-processing reads them, P5)
    store: &'a mut AudioStore,
    journal: &'a [(u64, i64)],
}

/// What the stream reports: the receiver's events, or the end of a transmission.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Rx(Event),
    Done(Done),
}

/// An analog picture being received (the reference's session["analog"] and ["arx"]).
struct AnalogSession {
    s: Sync,
    h: Header,
    timing: f64,
    rx: Option<crate::analog::Receiver>,
}

struct BandReceiver {
    analog: Option<AnalogSession>,
    ultra: bool,
    front: FrontEnd,
    keep: i64,
    buf: Buffer,
    pre_len: i64,
    searched_to: i64,
    last_search_end: i64,
    done_image: Option<u16>,
    session: Option<Session>,
    newer: Option<String>,
}

impl BandReceiver {
    fn new(ultra: bool, keep_s: f64) -> BandReceiver {
        let front = if ultra { FrontEnd::Down(Box::new(Downconverter::new())) }
                    else { FrontEnd::Dewarp(Box::new(Dewarper::new(AIR_PILOT_HZ))) };
        BandReceiver {
            analog: None, ultra, front, keep: (keep_s * SR) as i64, buf: Buffer::default(),
            pre_len: round_i(syncmod::preamble_seconds() * SR), searched_to: 0, last_search_end: 0,
            done_image: None, session: None, newer: None,
        }
    }

    fn emit(sh: &mut Shared, e: Event) {
        if sh.listening {
            sh.events.push(StreamEvent::Rx(e));
        }
    }

    /// The live state's events (packets, blocks, ...) moved to the stream's list.
    fn drain(sh: &mut Shared, st: &SharedState) {
        let evs = std::mem::take(&mut st.borrow_mut().events);
        if sh.listening {
            sh.events.extend(evs.into_iter().map(StreamEvent::Rx));
        }
    }

    fn feed(&mut self, x: &[f64], sh: &mut Shared, results: &mut Vec<Done>) {
        let y = self.front.process(x);
        self.buf.data.extend_from_slice(&y);
        self.process(sh, results);
    }

    fn flush(&mut self, sh: &mut Shared, results: &mut Vec<Done>) {
        let y = self.front.flush();
        self.buf.data.extend_from_slice(&y);
        if self.analog.is_some() {
            if !self.receive_analog(sh, results) {
                // the body was cut off
                let d = Done { result: None, reason: "analog picture cut off".into(), batch: false, post: PostStats::default() };
                results.push(d.clone());
                if sh.listening {
                    sh.events.push(StreamEvent::Done(d));
                }
                self.analog = None;
            }
            return;
        }
        if let Some(mut dec) = self.session.as_mut().and_then(|s| s.dec.take()) {
            let st = self.session.as_ref().unwrap().st.clone();
            dec.step(&self.buf.data, &mut st.borrow_mut());
            Self::drain(sh, &st);
            self.finish_segment(&mut dec, sh);
        }
        if self.session.is_some() {
            self.finalize(None, sh, results);
        }
    }

    fn process(&mut self, sh: &mut Shared, results: &mut Vec<Done>) {
        loop {
            let changed = if self.analog.is_some() {
                self.receive_analog(sh, results)
            } else if self.session.is_none() {
                self.idle(sh, results)
            } else {
                self.receive(sh, results)
            };
            if !changed {
                return;
            }
        }
    }

    /// Preambles starting in [lo_abs, hi_abs) whose whole preamble is in the buffer.
    fn search(&self, lo_abs: i64, hi_abs: i64) -> Vec<Sync> {
        let b = &self.buf;
        let lo = (lo_abs - b.base).max(0);
        let hi = (hi_abs - b.base + self.pre_len).min(b.data.len() as i64);
        if hi - lo < self.pre_len {
            return vec![];
        }
        syncmod::find_all_preambles(&b.data[lo as usize..hi as usize], syncmod::DETECT_THRESHOLD).into_iter()
            .map(|s| Sync { start: s.start as i64 + lo + b.base, score: s.score, freq_offset_hz: s.freq_offset_hz,
                            fast_header: s.fast_header, span: None })
            .filter(|s| s.score >= MIN_PREAMBLE_SCORE && lo_abs <= s.start && s.start < hi_abs
                    && s.start + self.pre_len <= b.end())
            .collect()
    }

    fn header_ready(&self, s: &Sync) -> bool {
        s.start + sync_samples(blip_kind(s)) + MAX_TIMING_STEP as i64 <= self.buf.end()
    }

    fn read_header(&mut self, s: &Sync) -> (Option<Header>, f64) {
        let local = Sync { start: s.start - self.buf.base, ..s.clone() };
        let mut nv = vec![];
        let (h, timing) = receiver::read_header(&self.buf.data, &local, self.ultra, &mut nv);
        self.newer = receiver::newer_version(h.as_ref(), &nv);
        (h, timing)
    }

    fn preamble_event(&self, s: &Sync, h: &Option<Header>) -> Event {
        Event::Preamble { start: s.start, score: s.score, freq_offset_hz: s.freq_offset_hz, header: h.clone(),
                          newer: self.newer.clone(), fast_header: s.fast_header }
    }

    fn idle(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let end = self.buf.end();
        if ((end - self.last_search_end) as f64) < HOP_S * SR {
            return false;
        }
        self.last_search_end = end;
        for s in self.search(self.searched_to, end - self.pre_len + 1) {
            if !self.header_ready(&s) {
                self.searched_to = s.start; // look at it again with more audio
                return false;
            }
            let (h, timing) = self.read_header(&s);
            self.searched_to = s.start + self.pre_len;
            Self::emit(sh, self.preamble_event(&s, &h));
            let Some(h) = h else { continue };
            if Some(h.image_id) == self.done_image {
                continue; // a picture we have
            }
            if h.postamble {
                self.late_join(&s, h, sh, results);
                return true;
            }
            self.start_session(&s, &h, timing, sh, results);
            return true;
        }
        self.searched_to = self.searched_to.max(end - self.pre_len);
        if self.buf.data.len() as i64 > self.keep + SR as i64 {
            self.buf.drop_before(end - self.keep); // keep KEEP_S of audio while idle
        }
        false
    }

    /// A postamble heard while idle: one batch pass over the kept audio, "done".
    fn late_join(&mut self, s: &Sync, h: Header, sh: &mut Shared, results: &mut Vec<Done>) {
        self.start_session(s, &Header { postamble: false, ..h }, 0.0, sh, results);
        let base = self.buf.base;
        if let Some(sess) = self.session.as_mut() {
            sess.dec = None;
            sess.late = true;
            sess.lookback_from = base;
            sess.rescan_from = Some(s.start + sync_samples(blip_kind(s)));
            self.finalize(None, sh, results);
        }
    }

    fn start_session(&mut self, s: &Sync, h: &Header, timing: f64, sh: &mut Shared, results: &mut Vec<Done>) {
        if analog::is_analog(&h.modem) {
            // an analog picture: one header + body; decoded while the body arrives
            self.analog = Some(AnalogSession { s: s.clone(), h: h.clone(), timing, rx: None });
            Self::emit(sh, Event::Layout(h.layout));
            return;
        }
        Self::emit(sh, Event::Layout(h.layout));
        let (st, note) = sh.memory.borrow_mut().state(h.image_id, sh.listening);
        if let Some(note) = note {
            Self::emit(sh, Event::Memory { image_id: h.image_id, note });
        }
        let n_before = st.borrow().n_before;
        self.session = Some(Session {
            image_id: h.image_id, layout: h.layout, anchor: s.clone(), st, syncs: 1, headers: 1, dec: None, part: None,
            n_before, lookback_from: 0, next_at: 0, n_blocks: 0, first_block: 0, df: 0.0, inferred: false,
            good_before: 0, rescan_from: None, cut_searched: 0, seg_from: s.start, clean: vec![], late: false,
        });
        if !self.start_part(s, h, timing) {
            // a modem or FEC the core lacks: report the transmission as not received
            self.finalize(None, sh, results);
            return;
        }
        let pre_len = self.pre_len;
        let sess = self.session.as_mut().unwrap();
        sess.lookback_from = s.start - sess.part.as_ref().unwrap().seg_len - pre_len;
    }

    fn start_part(&mut self, s: &Sync, h: &Header, timing: f64) -> bool {
        let (Some(params), Some(modem)) = (PartParams::from_header(h, true), RxModem::by_name(&h.modem)) else {
            return false;
        };
        let bps = params.blocks_per_segment(&modem);
        let seg_len = sync_samples(header_kind(&h.modem)) + bps * params.block_samples(&modem);
        let sess = self.session.as_mut().unwrap();
        sess.st.borrow_mut().current_params = Some(params.clone());
        sess.part = Some(Part { params, modem: Rc::new(modem), key: key_of(h), syncs: vec![], j: -1, seg_len,
                                bps: bps as usize });
        self.start_segment(s, h.first_block as i64, h.n_blocks as usize, timing);
        true
    }

    fn start_segment(&mut self, s: &Sync, first_block: i64, n_blocks: usize, timing: f64) {
        let base = self.buf.base;
        let sess = self.session.as_mut().unwrap();
        let part = sess.part.as_mut().unwrap();
        part.j += 1;
        part.syncs.push((part.j, s.start));
        let ratio = if part.syncs.len() >= 2 {
            let n = part.syncs.len() as f64;
            let mx = part.syncs.iter().map(|p| p.0 as f64).sum::<f64>() / n;
            let my = part.syncs.iter().map(|p| p.1 as f64).sum::<f64>() / n;
            let sxy: f64 = part.syncs.iter().map(|p| (p.0 as f64 - mx) * (p.1 as f64 - my)).sum();
            let sxx: f64 = part.syncs.iter().map(|p| (p.0 as f64 - mx).powi(2)).sum();
            Some(sxy / sxx / part.seg_len as f64)
        } else {
            None
        };
        let df = data_freq_offset(&part.params.modem, s.freq_offset_hz);
        let data = s.start - base + sync_samples(header_kind(&part.params.modem))
            + round_i(timing.clamp(-MAX_TIMING_STEP, MAX_TIMING_STEP));
        let mut dec = SegmentDecoder::new(part.modem.clone(), part.params.block, sess.image_id, data, n_blocks,
                                          first_block, df, ratio, None);
        dec.names = (part.params.modem.clone(), part.params.fec.clone());
        dec.pilot_locked = self.front.locked();
        sess.dec = Some(dec);
        sess.n_blocks = n_blocks;
        sess.first_block = first_block;
        sess.df = df;
        sess.inferred = false;
        sess.seg_from = s.start;
    }

    /// The open analog picture (stream._receive_analog). true = finished (state changed).
    fn receive_analog(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let base = self.buf.base;
        let a = self.analog.as_mut().unwrap();
        let local = Sync { start: a.s.start - base, ..a.s.clone() };
        let rx = a.rx.get_or_insert_with(|| receiver::analog_receiver(&local, &a.h, a.timing));
        let mut evs = Vec::new();
        let step = receiver::analog_result(&self.buf.data, &local, &a.h, rx, sh.listening, &mut evs);
        for e in evs {
            Self::emit(sh, e);
        }
        let r = match step {
            receiver::AnalogStep::More => return false,
            receiver::AnalogStep::Lost => None,
            receiver::AnalogStep::Done(r) => Some(*r),
        };
        if r.is_some() {
            self.done_image = Some(a.h.image_id);
        }
        let start = a.s.start;
        let reason = if r.is_some() { String::new() } else { "analog meta frame lost".to_string() };
        let d = Done { result: r, reason, batch: false, post: PostStats::default() };
        results.push(d.clone());
        if sh.listening {
            sh.events.push(StreamEvent::Done(d));
        }
        self.searched_to = start + self.pre_len;
        self.analog = None;
        true
    }

    /// Advance the open transmission. true = state changed (call again).
    fn receive(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let sess = self.session.as_mut().unwrap();
        let st = sess.st.clone();
        if let Some(mut dec) = sess.dec.take() {
            dec.step(&self.buf.data, &mut st.borrow_mut());
            Self::drain(sh, &st);
            if self.cut_off(&dec, sh, results) {
                return true;
            }
            let sess = self.session.as_mut().unwrap();
            let layout = sess.layout;
            if st.borrow_mut().all_complete(n_objects(&layout)) {
                self.finish_segment(&mut dec, sh);
                self.finalize(None, sh, results);
                return true;
            }
            let good = { let s = st.borrow(); s.total - s.failed };
            if sess.inferred && dec.blk >= 2 && good == sess.good_before {
                // a segment guessed after a lost preamble, its first two blocks gave nothing
                self.note_empty_tail(&dec);
                self.finalize(None, sh, results);
                return true;
            }
            if !dec.finished() {
                sess.dec = Some(dec);
                return false;
            }
            self.finish_segment(&mut dec, sh);
            let base = self.buf.base;
            self.session.as_mut().unwrap().next_at = dec.start + base; // the next segment starts here
        }
        self.next_segment(sh, results)
    }

    fn finish_segment(&mut self, dec: &mut SegmentDecoder, sh: &mut Shared) {
        let st = self.session.as_ref().unwrap().st.clone();
        dec.finish(&self.buf.data, &mut st.borrow_mut());
        Self::drain(sh, &st);
        self.note_empty_tail(dec);
        let base = self.buf.base;
        let sess = self.session.as_mut().unwrap();
        if dec.done.len() == sess.n_blocks && dec.done.iter().all(|x| x.oks.iter().all(|&o| o)) {
            sess.clean.push((sess.seg_from, dec.start + base));
        }
    }

    /// Whether the post-processing window [a, b) holds anything the live pass did not
    /// decode whole: a stretch longer than the next-preamble tolerance (the joints between
    /// clean segments are a few samples off) outside every clean segment.
    fn window_needed(clean: &[(i64, i64)], a: i64, b: i64) -> bool {
        let tol = (NEXT_TOLERANCE_S * SR) as i64;
        let mut at = a; // [a, at) is covered by clean segments
        for &(c0, c1) in clean {
            // clean is in time order: segments follow each other
            if c1 <= at {
                continue;
            }
            if c0 >= b {
                break; // starts after the window: only the window's own tail counts
            }
            if c0 - at > tol {
                return true; // a gap before this clean segment
            }
            at = at.max(c1);
            if at >= b {
                return false;
            }
        }
        b - at > tol
    }

    fn trailing_bad(dec: &SegmentDecoder) -> usize {
        dec.done.iter().rev().take_while(|x| !x.oks.iter().any(|&o| o)).count()
    }

    fn note_empty_tail(&mut self, dec: &SegmentDecoder) {
        let bad = Self::trailing_bad(dec);
        let base = self.buf.base;
        let sess = self.session.as_mut().unwrap();
        sess.rescan_from = if bad > 0 { Some(dec.done[dec.done.len() - bad].start + base) } else { None };
    }

    /// CUT_BLOCKS blocks without a packet AND a decodable header after their start: the
    /// transmission was cut off and a new one began.
    fn cut_off(&mut self, dec: &SegmentDecoder, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let bad = Self::trailing_bad(dec);
        if bad < CUT_BLOCKS {
            return false;
        }
        let frm = (dec.done[dec.done.len() - bad].start + self.buf.base).max(self.session.as_ref().unwrap().cut_searched);
        for s in self.search(frm, self.buf.end() - self.pre_len + 1) {
            if !self.header_ready(&s) {
                return false;
            }
            let (h, _) = self.read_header(&s);
            if h.is_some() {
                Self::emit(sh, self.preamble_event(&s, &h));
                self.finalize(Some(s.start), sh, results);
                return true;
            }
        }
        let end = self.buf.end() - self.pre_len;
        let sess = self.session.as_mut().unwrap();
        sess.cut_searched = frm.max(end);
        false
    }

    fn next_segment(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let tol = (NEXT_TOLERANCE_S * SR) as i64;
        let at = self.session.as_ref().unwrap().next_at;
        if self.buf.end() < at + self.pre_len + tol {
            return false; // wait for the audio
        }
        let cands = self.search(at - tol, at + tol);
        if !cands.is_empty() {
            // max by score, the first one on a tie (Python max)
            let mut s = cands[0].clone();
            for c in &cands[1..] {
                if c.score > s.score {
                    s = c.clone();
                }
            }
            if !self.header_ready(&s) {
                return false;
            }
            let (h, timing) = self.read_header(&s);
            self.session.as_mut().unwrap().syncs += 1;
            Self::emit(sh, self.preamble_event(&s, &h));
            if let Some(h) = h {
                let sess = self.session.as_mut().unwrap();
                sess.headers += 1;
                if h.image_id != sess.image_id {
                    self.finalize(Some(s.start), sh, results);
                    return true;
                }
                if h.postamble {
                    sess.rescan_from = Some(s.start + sync_samples(blip_kind(&s)));
                    self.finalize(None, sh, results);
                    return true;
                }
                if key_of(&h) == sess.part.as_ref().unwrap().key {
                    self.start_segment(&s, h.first_block as i64, h.n_blocks as usize, timing);
                } else if !self.start_part(&s, &h, timing) {
                    self.finalize(None, sh, results);
                }
                return true;
            }
            // a preamble without a header: same settings, the next blocks
            let sess = self.session.as_ref().unwrap();
            if sess.n_blocks == sess.part.as_ref().unwrap().bps {
                let (fb, nb) = (sess.first_block + sess.n_blocks as i64, sess.n_blocks);
                self.start_segment(&s, fb, nb, 0.0);
                return true;
            }
            self.finalize(None, sh, results);
            return true;
        }
        // no preamble where the next segment would start
        let sess = self.session.as_ref().unwrap();
        if sess.n_blocks == sess.part.as_ref().unwrap().bps && !sess.inferred {
            let ghost = Sync { start: at, score: 0.0, freq_offset_hz: sess.df, fast_header: None, span: None };
            let (fb, nb) = (sess.first_block + sess.n_blocks as i64, sess.n_blocks);
            self.start_segment(&ghost, fb, nb, 0.0);
            let sess = self.session.as_mut().unwrap();
            sess.part.as_mut().unwrap().syncs.pop(); // a guessed position must not steer the clock
            sess.inferred = true;
            let s = sess.st.borrow();
            sess.good_before = s.total - s.failed;
            return true;
        }
        self.finalize(None, sh, results);
        true
    }

    /// Band samples [a, b) made again from the raw store: the raw stretch they came from
    /// (found through the journal) plus RAW_MARGIN_S on both sides (the pilot tracker
    /// locks there), through a fresh front end. The window's samples are not aligned with
    /// the band's (the receiver finds the preambles in it itself); a stretch the store no
    /// longer has (or never had: a failed disk) comes back shorter or empty.
    fn band_window(sh: &mut Shared, ultra: bool, a: i64, b: i64) -> Vec<f64> {
        let margin = (RAW_MARGIN_S * SR) as i64;
        let to_raw = |band: i64| -> i64 {
            let j = sh.journal;
            if j.is_empty() {
                return band;
            }
            // the first entry at or after this band sample: the band lags the raw input
            // by the front end's delay there
            let k = j.partition_point(|e| e.1 < band).min(j.len() - 1);
            j[k].0 as i64 - (j[k].1 - band)
        };
        let ra = (to_raw(a) - margin).max(0) as u64;
        let rb = (to_raw(b) + margin).max(0) as u64;
        let raw = sh.store.read(ra, (rb - ra.min(rb)) as usize).unwrap_or_default();
        if raw.is_empty() {
            return raw;
        }
        if ultra { crate::ultra::to_baseband(&raw) } else { crate::doppler::dewarp(&raw, AIR_PILOT_HZ) }
    }

    /// Report the transmission ("done") and go back to listening.
    fn finalize(&mut self, resume_at: Option<i64>, sh: &mut Shared, results: &mut Vec<Done>) {
        let sess = self.session.take().unwrap();
        let st = sess.st.clone();
        let complete = { let mut s = st.borrow_mut(); !s.objects.is_empty() && s.all_complete(n_objects(&sess.layout)) };
        let mut result: Option<ReceiveResult> = None;
        let mut batch = false;
        let mut post = PostStats::default();
        if !complete {
            let s = st.borrow();
            post.objects_heard = s.objects.len();
            post.objects_total = n_objects(&sess.layout);
            post.k_before = s.objects.values().map(|o| o.k()).sum();
            post.missing_before = s.objects.values().filter(|o| !o.complete())
                .map(|o| o.k().saturating_sub(o.decoder.rank())).sum();
        }
        post.declined = !complete && !sess.late && !post.worth_it();
        if !complete && !post.declined {
            // one batch pass over everything kept; only news is passed on
            let (mut seen, mut reported) = {
                let s = st.borrow();
                let seen: std::collections::BTreeSet<(u8, u16)> = s.objects.iter()
                    .flat_map(|(&o, ob)| ob.decoder.symbols().keys().map(move |&e| (o, e))).collect();
                (seen, s.reported.clone())
            };
            // The post-processing (stability plan P5): the transmission's audio again, window
            // by window, read from the raw store (not kept in RAM), each window through a
            // fresh front end and the batch receiver, straight into this transmission's
            // state; only news is passed on. A window = two segments + a preamble, one
            // segment apart: every segment is whole in one, with a neighbour (a segment
            // whose preamble was lost is placed by its neighbours). It stops as soon as
            // everything is complete. The counters stay the live pass's: the
            // post-processing only adds packets.
            if let Some(seg) = sess.part.as_ref().map(|p| p.seg_len) {
                let end = resume_at.or(sess.rescan_from).unwrap_or(self.buf.end());
                let start = sess.lookback_from.max(0);
                let live = { let s = st.borrow(); (s.total, s.failed, s.corrected, s.max_drift) };
                let n_obj = n_objects(&sess.layout);
                let (win, hop) = (2 * seg + self.pre_len, seg);
                let mut a = start;
                while a < end {
                    let b = (a + win).min(end);
                    let needed = Self::window_needed(&sess.clean, a, b);
                    let t0 = std::time::Instant::now();
                    let audio = if needed { Self::band_window(sh, self.ultra, a, b) } else { vec![] };
                    if needed && audio.len() as i64 >= self.pre_len {
                        let out = receiver::receive_band_into(&audio, true, sh.listening, st.clone(), sess.image_id,
                                                              self.ultra);
                        for e in out.events {
                            let keep = match &e {
                                Event::Packet { obj, esi, .. } => seen.insert((*obj, *esi)),
                                Event::Object { obj, .. } => reported.insert(*obj),
                                Event::Preamble { .. } | Event::Layout(_) | Event::CodewordFailed { .. }
                                | Event::Memory { .. } | Event::Block { .. } => false,
                                _ => true,
                            };
                            if keep {
                                Self::emit(sh, e);
                            }
                        }
                        batch = true;
                    }
                    if needed {
                        let dt = t0.elapsed().as_secs_f64();
                        post.windows += 1;
                        post.secs += dt;
                        post.longest_s = post.longest_s.max(dt);
                    } else {
                        post.skipped += 1;
                    }
                    if b >= end || st.borrow_mut().all_complete(n_obj) {
                        break;
                    }
                    a += hop;
                }
                let mut s = st.borrow_mut();
                (s.total, s.failed, s.corrected, s.max_drift) = live;
            }
        }
        if result.is_none() && !st.borrow().objects.is_empty() {
            let mut s = st.borrow_mut();
            // (no part: the header named a modem the core lacks; only the memory's packets)
            if let Some(main) = s.main_params.clone().or_else(|| sess.part.as_ref().map(|p| p.params.clone())) {
                result = Some(make_result(&mut s, &sess.layout, sess.image_id, sess.syncs, sess.headers, &sess.anchor, &main));
            }
        }
        if let Some(r) = result.as_mut() {
            r.earlier_packets = sess.n_before;
        }
        if result.as_ref().is_some_and(|r| r.ok()) {
            self.done_image = Some(sess.image_id);
            sh.memory.borrow_mut().forget(sess.image_id);
        }
        let unknown = st.borrow().unknown_codec;
        let reason = match (&result, unknown) {
            (Some(_), _) => String::new(),
            (None, Some(c)) => crate::packet::unknown_codec_text(c),
            (None, None) => "no valid packet".to_string(),
        };
        let d = Done { result, reason, batch, post };
        results.push(d.clone());
        if sh.listening {
            sh.events.push(StreamEvent::Done(d));
        }
        self.searched_to = match resume_at {
            Some(r) => r,
            None => (self.buf.end() - self.pre_len).min(sess.rescan_from.unwrap_or(self.buf.end())),
        };
        self.last_search_end = 0;
    }
}

/// Listens on both bands (stream.StreamReceiver): feed / flush, the events and the
/// "done" results of either band in order.
pub struct StreamReceiver {
    pub memory: Rc<RefCell<RxMemory>>,
    pub listening: bool,
    bands: Vec<BandReceiver>,
    pub results: Vec<Done>,
    pub events: Vec<StreamEvent>,
    /// The raw input as it came (before the bands' front ends), kept for the
    /// post-processing (stability plan P5): in memory unless the app gives a file store
    /// (set_store). While nothing is being received only the last STORE_KEEP_S stay.
    store: AudioStore,
    /// Per band: (raw samples in, band samples out) after every piece. The front ends
    /// delay and (dewarping) stretch the audio, so a stretch of a band's audio is found
    /// in the raw audio through these pairs.
    journal: Vec<Vec<(u64, i64)>>,
}

impl StreamReceiver {
    pub fn new(listening: bool, ultra: bool, memory: Option<Rc<RefCell<RxMemory>>>) -> StreamReceiver {
        let mut bands = vec![BandReceiver::new(false, KEEP_S)];
        if ultra {
            bands.push(BandReceiver::new(true, KEEP_S));
        }
        let journal = vec![vec![]; bands.len()];
        // in memory, as f32: lossless for 16 / 24-bit and float audio
        let store = AudioStore::in_memory(SampleFormat::F32);
        StreamReceiver { memory: memory.unwrap_or_default(), listening, bands, results: vec![], events: vec![], store,
                         journal }
    }

    /// Keep the raw audio in this store (the app's files, in the microphone's format)
    /// instead of memory. Before the first piece only.
    pub fn set_store(&mut self, store: AudioStore) -> Result<(), String> {
        if self.store.end() > 0 {
            return Err("set_store: audio was already fed".into());
        }
        self.store = store;
        Ok(())
    }

    /// The raw audio store (P5).
    pub fn store(&self) -> &AudioStore {
        &self.store
    }

    pub fn feed(&mut self, x: &[f64]) {
        self.store.append(x);
        let mem = self.memory.clone();
        for (b, j) in self.bands.iter_mut().zip(self.journal.iter_mut()) {
            {
                let mut sh = Shared { memory: &mem, events: &mut self.events, listening: self.listening,
                                      store: &mut self.store, journal: j };
                b.feed(x, &mut sh, &mut self.results);
            }
            j.push((self.store.end(), b.buf.end()));
        }
        self.forget_old_audio();
    }

    pub fn flush(&mut self) {
        let mem = self.memory.clone();
        for (b, j) in self.bands.iter_mut().zip(self.journal.iter_mut()) {
            {
                let mut sh = Shared { memory: &mem, events: &mut self.events, listening: self.listening,
                                      store: &mut self.store, journal: j };
                b.flush(&mut sh, &mut self.results);
            }
            j.push((self.store.end(), b.buf.end()));
        }
        self.forget_old_audio();
    }

    /// While nothing is being received, the raw audio before the last STORE_KEEP_S (and
    /// the journal entries before it) are not needed any more.
    fn forget_old_audio(&mut self) {
        if self.receiving() {
            return;
        }
        self.store.discard_before(self.store.end().saturating_sub((STORE_KEEP_S * SR) as u64));
        let start = self.store.start();
        for j in self.journal.iter_mut() {
            // keep the last entry before the start: a stretch beginning there needs it
            let k = j.partition_point(|e| e.0 < start).saturating_sub(1);
            j.drain(..k);
        }
    }

    pub fn receiving(&self) -> bool {
        self.bands.iter().any(|b| b.session.is_some() || b.analog.is_some())
    }

    pub fn pilot_locked(&self) -> bool {
        self.bands.iter().any(|b| b.front.locked())
    }

    /// The events so far (cleared).
    pub fn take_events(&mut self) -> Vec<StreamEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Layout;
    use crate::packet::CODEC_WEBP;
    use crate::picture::LAYOUT_RAW;
    use crate::tx::{transmit_objects, TxParams};

    fn feed_all(rx: &mut StreamReceiver, x: &[f64]) {
        for piece in x.chunks(4800) {
            rx.feed(piece);
        }
    }

    /// The raw store (P5): everything while a transmission is open, only the last
    /// STORE_KEEP_S (+ one chunk) while idle.
    #[test]
    fn the_store_keeps_a_minute_when_idle_and_the_whole_transmission_when_receiving() {
        let sr = SR as usize;
        let mut rx = StreamReceiver::new(true, false, None);
        // 3 minutes of silence: only the last ~70 s (+ a chunk) stay
        feed_all(&mut rx, &vec![0.0; 180 * sr]);
        let kept = (rx.store().end() - rx.store().start()) as f64 / SR;
        assert!(kept >= STORE_KEEP_S && kept <= STORE_KEEP_S + crate::store::CHUNK_S as f64, "{kept} s kept");
        // a transmission: while it is open, nothing of it is forgotten
        let p = TxParams::new("air-16qam", None, 0, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..60_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let start = rx.store().end();
        let half = sig.len() / 2;
        feed_all(&mut rx, &sig[..half]);
        assert!(rx.receiving(), "the transmission is open");
        assert!(rx.store().start() <= start, "its start is still kept");
        feed_all(&mut rx, &sig[half..]);
        feed_all(&mut rx, &vec![0.0; 3 * sr]);
        rx.flush();
        assert!(rx.results.iter().any(|d| d.result.as_ref().is_some_and(|r| r.payload() == Some(&payload))));
        // the journal: raw and band ends grow together (the band lags by the front end)
        let j = &rx.journal[0];
        assert!(j.windows(2).all(|w| w[1].0 >= w[0].0 && w[1].1 >= w[0].1));
        let (r, b) = j[j.len() - 2];
        assert!((r as i64 - b).abs() < sr as i64, "raw {r} vs band {b}");
    }

    /// Joining at the postamble (every data preamble missed): nothing is decoded live, so
    /// the post-processing is the whole reception and runs whatever is missing.
    #[test]
    fn a_late_join_is_post_processed() {
        let p = TxParams::new("air-16qam", None, 0, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..150_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        // where the preambles are: one receiver hears it all
        let mut all = StreamReceiver::new(true, false, None);
        feed_all(&mut all, &sig);
        all.flush();
        let starts: Vec<i64> = all.take_events().iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) if !h.postamble => Some(*start),
            _ => None,
        }).collect();
        assert!(starts.len() >= 2, "{} data preambles", starts.len());
        // another one starts listening 1 s after the last data preamble
        let from = (*starts.last().unwrap() as usize) + SR as usize;
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &sig[from..]);
        feed_all(&mut rx, &vec![0.0; 2 * SR as usize]);
        rx.flush();
        let d = rx.results.iter().find(|d| d.result.is_some()).expect("a result");
        assert!(!d.post.declined && d.post.windows > 0, "{:?}", d.post);
        assert!(d.result.as_ref().unwrap().symbols_received > 0);
    }

    /// The post-processing skips a window only when clean segments cover all of it
    /// (joints of a few samples between them do not count as gaps).
    #[test]
    fn a_window_of_clean_segments_is_skipped() {
        let need = BandReceiver::window_needed;
        let clean = [(20_000, 50_000), (50_010, 100_000), (300_000, 400_000)];
        assert!(!need(&clean, 21_000, 99_000), "inside two clean segments with a joint");
        assert!(!need(&clean, 20_000, 100_000 + 1000), "a short tail past the last one");
        assert!(need(&clean, 0, 99_000), "the audio before the first clean segment");
        assert!(need(&clean, 90_000, 310_000), "a lost segment between clean ones");
        assert!(need(&clean, 350_000, 450_000), "the end after the last clean segment");
        assert!(need(&[], 0, 100_000), "no clean segment");
    }
}
