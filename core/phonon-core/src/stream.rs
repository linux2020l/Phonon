//! The streaming receiver (PROTOCOL 15): audio in pieces as it comes from a microphone;
//! a transmission decoded while it plays.
//!
//!   idle      every HOP_S, look for a preamble in the newest audio
//!   preamble  wait for the header's audio, read it; no header = false alarm
//!   segment   decode each block the moment its audio is complete (SegmentDecoder)
//!   next      the next segment's preamble right after the last block; same settings =
//!             next segment, other settings of the same picture = next part, another
//!             picture = a new transmission; none after a full segment = decode the
//!             segment at the predicted place anyway
//!   done      every object complete, or the transmission ended: if little is missing,
//!             the post-processing (the batch receiver, window by window, over the raw
//!             audio kept) on its own thread while the live receiver listens on; "done"
//!             when it ends (or is cancelled: cancel_post, a new transmission)
//!
//! Two bands: one BandReceiver on the audio (dewarped by the air pilot) and one on the
//! ultrasonic band shifted down; both share the results and the memory. Beside them the
//! M-FSK listeners (stream_mfsk.rs): one on the raw audio, one on the ultra band's
//! baseband (the ultra-fsk* modems, PROTOCOL 19.6). The analog
//! picture modem is not here yet (stage 3e): its transmission ends with a "done" event
//! without a result. The same events and results as the reference, piece for piece.

use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use rustfft::num_complex::Complex64;

use crate::doppler::Dewarper;
use crate::header::{Header, Kind, Layout};
use crate::receiver::{self, data_freq_offset, header_kind, make_result, n_objects, sync_samples, PartParams,
                      ReceiveResult, Sync, WEAK_PREAMBLE_SCORE};
use crate::analog;
use crate::rx::{Event, Locked, RxMemory, RxState, SharedState};
use crate::segment::{DoneBlock, Rescue, RxModem, SegmentDecoder, MAX_TIMING_STEP};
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
/// While a transmission is open (stability plan 5.4), the band keeps the audio from this
/// much before the earliest point anything may still read (the second pass reads its
/// blocks with 1 s on both sides) ...
pub const LIVE_MARGIN_S: f64 = 1.0;
/// ... and drops it only once this much more has piled up (a drop moves the rest).
pub const LIVE_SLACK_S: f64 = 10.0;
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

    /// The ultra band's tone has just ended: what it still holds back (ultra.rs `ended`).
    fn ended(&mut self) -> Option<Vec<f64>> {
        match self {
            FrontEnd::Dewarp(_) => None,
            FrontEnd::Down(d) => d.ended(),
        }
    }

    /// The audible band's (every ultra OFDM modem has a pilot: there no tone is foreign by the modem).
    fn dewarper(&mut self) -> Option<&mut Dewarper> {
        match self {
            FrontEnd::Dewarp(d) => Some(d),
            FrontEnd::Down(_) => None,
        }
    }
}

/// One part of the open transmission (the reference's session["part"]).
struct Part {
    params: PartParams,
    modem: std::sync::Arc<RxModem>,
    key: (String, String, u8, u8),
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
    rescan_from: Option<i64>,
    cut_searched: i64,
    /// joined at the postamble: nothing was decoded live, the post-processing is the
    /// whole reception (always run)
    late: bool,
    /// the last finished segment's second pass, running on its own thread
    second: Option<SecondRun>,
    /// rescan_from was set by the postamble: a second pass ending later keeps it
    rescan_fixed: bool,
    /// where the open segment's preamble starts (also a guessed one's)
    seg_from: i64,
    /// where its last header heard starts, the postamble's too
    head_at: i64,
    /// [start, end) of the segments the live pass decoded whole, every codeword good: the
    /// post-processing has nothing to win there and skips windows made only of them
    clean: Vec<(i64, i64)>,
    /// the look back (RX-33): the audio before the first header heard, when that header
    /// is not the transmission's first, decoded on its own thread into a fresh state; its
    /// packets join this transmission's when it ends (back_apply)
    back: Option<JoinHandle<RxState>>,
    /// the frequency offset of the last preamble whose header decoded (RX-33: a segment
    /// after a preamble without a header uses it, not that preamble's own estimate)
    header_fo: f64,
    /// the two-way link it is of: whoever reads its headers again needs it (their CRC has it)
    link: Option<u16>,
    /// a piece of live video: its header (heard, or known from the piece before)
    live: Option<Header>,
}

fn key_of(h: &Header) -> (String, String, u8, u8) {
    (h.modem.clone(), h.fec.clone(), h.depth, h.round)
}

/// The kind whose header is the longest a preamble's blip allows (blip unclear: robust).
fn blip_kind(s: &Sync) -> Kind {
    if s.short { Kind::Short } else if s.fast_header == Some(true) { Kind::Air } else { Kind::Robust }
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
    /// where the last header of it that was heard begins (samples): a newer transmission may be heard before this is told
    pub head_at: i64,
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
    /// stopped before its last window (cancel_post, or a new transmission began)
    pub cancelled: bool,
}

/// The post-processing runs only when it has a chance (plan 5.3b, variant B, the author
/// 2026-11-30): every object of the picture heard and at most this share of their source
/// symbols missing. Measured after the clock fix (9a0de65): it completed 1 of 83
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
    memory: &'a Locked<RxMemory>,
    events: &'a mut Vec<StreamEvent>,
    listening: bool,
    /// the raw input and this band's journal (the post-processing reads them, P5)
    store: &'a mut AudioStore,
    journal: &'a [(u64, i64)],
    /// a file, not a microphone (StreamReceiver::set_wait): no work goes on while a
    /// thread runs (the audio waits in the buffer) ...
    wait: bool,
    /// ... and here the threads are waited for (flush, settle); without it the caller
    /// waits (StreamReceiver::running) and goes on with feed(&[])
    block: bool,
}

/// What the stream reports: the receiver's events, or the end of a transmission.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Rx(Event),
    Done(Done),
    /// the post-processing's progress: windows decoded / in all (its "done" follows)
    Post { done: usize, total: usize },
}

/// A finished segment's second pass on its own thread (it would hold the live receiver
/// for seconds near the threshold): the live receiver decodes the next segment
/// meanwhile and adds what it rescued when it ends (Session.second).
struct SecondRun {
    dec: SegmentDecoder,
    run: JoinHandle<(Vec<DoneBlock>, Rescue)>,
    /// the band buffer's base when the segment ended (dec's positions are relative to it)
    base: i64,
    seg_from: i64,
}

/// One window of a post-processing on its own thread: the picture's state after it and
/// the window's events.
type PostRun = JoinHandle<(RxState, Vec<Event>)>;

/// A transmission's post-processing (stability plan 5.3b-2): the windows left, decoded
/// one at a time on a thread of their own, each on a COPY of the picture's state (a
/// cancelled window leaves the state as it was); the live receiver goes on listening
/// meanwhile. Its "done" goes out when the last window ends.
struct PostJob {
    sess: Session,
    st: SharedState,
    /// packets and objects already reported (only news is passed on)
    seen: BTreeSet<(u8, u16)>,
    reported: BTreeSet<u8>,
    /// the live pass's counters: the post-processing only adds packets
    live: (usize, usize, i64, f64),
    todo: VecDeque<(i64, i64)>,
    total: usize,
    post: PostStats,
    batch: bool,
    running: Option<(PostRun, Instant)>,
    /// raised when the window running is no longer wanted (crate::cancel, C3b)
    cancel: Arc<AtomicBool>,
}

/// An analog picture being received (the reference's session["analog"] and ["arx"]).
struct AnalogSession {
    s: Sync,
    h: Header,
    timing: f64,
    rx: Option<crate::analog::Receiver>,
    /// the band buffer's base when `rx` was made: the result's preamble time is counted
    /// from it (the buffer is trimmed behind the receiver since then)
    base0: i64,
    /// a neural picture's decoder network, on its own thread "phonon-neural" (stability
    /// plan C2a: seconds at 480p on a phone; the feed does not wait for it): its RGB
    neural: Option<std::thread::JoinHandle<Vec<u8>>>,
    /// a new transmission was looked for up to here (analog_cut_off; absolute)
    cut_searched: i64,
}

/// So many times the kept audio may be looked back at again, at once (look_from).
const LOOK_AGAIN: i64 = 4;

/// Where a look back over [a, b) begins. Headers that each say "60 000 blocks before me" made the
/// receiver decode the same minute again for each (audit a2-13: 139 s for 36 s of sound). An honest
/// transmission may need the same sound twice (of two that overlap, the one whose header came later),
/// so that is allowed while all look backs together (`looked`) are at most twice as long as what was
/// heard, and then only the sound since the last one (`looked_to`). (For one transmission lost and
/// found again that is the better look anyway: live, ultra, 8-16 packets more.)
fn look_from(a: i64, b: i64, looked: i64, looked_to: i64, keep: i64) -> i64 {
    if looked.max(2 * b - LOOK_AGAIN * keep) + b - a > 2 * b { a.max(looked_to) } else { a }
}

/// What a receiver that knows the sender looks for: a two-way link's station knows its band, its frames and its steps. The rest takes no
/// work, starts nothing by chance, and nobody else's transmission holds the receiver while the partner speaks (DECISIONS J28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seek {
    /// the band where transmissions with a preamble too are looked for (the OFDM modems; true: the ultrasonic one), of the link of
    /// [`StreamReceiver::set_link`] alone; None: in no band
    pub data: Option<bool>,
    /// the M-FSK and slow OFDM blocks, (sf, block), in the audible band and in the ultrasonic one
    pub blocks: [Vec<(u32, crate::mfsk::Block)>; 2],
}

struct BandReceiver {
    /// only the link's own transmissions are received; and none is looked for ([`Seek`])
    own: bool,
    sleeps: bool,
    /// the header read last was somebody else's
    foreign: bool,
    /// the two-way link whose headers are read too (header::decode_soft)
    link: Option<u16>,
    analog: Option<AnalogSession>,
    ultra: bool,
    front: FrontEnd,
    keep: i64,
    buf: Buffer,
    pre_len: i64,
    searched_to: i64,
    last_search_end: i64,
    /// flush is running: no more audio will come, so a header is read with what there is
    at_end: bool,
    done_image: Option<u16>,
    /// the last segment heard of done_image's transmission, (header, start): what follows on
    /// its grid is its own rest, not a repeat. None: analog
    done_last: Option<(Header, i64)>,
    session: Option<Session>,
    newer: Option<String>,
    post: Option<PostJob>,
    /// a transmission that ended while its last segment's second pass still runs: its
    /// end (finalize) waits for it, and so does the search for the next transmission
    /// (the audio waits in the buffer), so every decision is the one it would have been
    closing: Option<(Session, Option<i64>, i64)>,
    /// Where the band's audio would begin if only the idle search dropped it (as before
    /// stability plan 5.4): a late join looks back to here (the post-processing reads the
    /// raw store, not the band), so trimming the band changes nothing it decodes.
    floor: i64,
    /// all look backs together (samples), and the end of the last one (look_from)
    looked: i64,
    looked_to: i64,
    /// the modem and the channel of the last block of live video: the next piece comes right after it
    live_channel: Option<(String, (Vec<Complex64>, Vec<f64>))>,
}

/// A receiver closed (or replaced) with a post-processing window running: the window
/// stops at its next block instead of running on for nothing (C3b).
impl Drop for BandReceiver {
    fn drop(&mut self) {
        if let Some(job) = &self.post {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl BandReceiver {
    fn new(ultra: bool, keep_s: f64) -> BandReceiver {
        let front = if ultra { FrontEnd::Down(Box::new(Downconverter::new())) }
                    else { FrontEnd::Dewarp(Box::new(Dewarper::new(AIR_PILOT_HZ))) };
        BandReceiver {
            own: false, sleeps: false, foreign: false, link: None, analog: None, ultra, front, keep: (keep_s * SR) as i64, buf: Buffer::default(),
            pre_len: round_i(syncmod::preamble_seconds() * SR), searched_to: 0, last_search_end: 0,
            at_end: false, done_image: None, done_last: None, session: None, newer: None, post: None, closing: None, floor: 0, looked: 0, looked_to: 0, live_channel: None,
        }
    }

    fn emit(sh: &mut Shared, e: Event) {
        if sh.listening {
            sh.events.push(StreamEvent::Rx(e));
        }
    }

    /// The live state's events (packets, blocks, ...) moved to the stream's list.
    fn drain(sh: &mut Shared, st: &SharedState) {
        let evs = std::mem::take(&mut st.lock().events);
        if sh.listening {
            sh.events.extend(evs.into_iter().map(StreamEvent::Rx));
        }
    }

    /// Returns the front end's output (the ultra band's baseband feeds the ultrasonic
    /// M-FSK listener).
    fn feed(&mut self, x: &[f64], sh: &mut Shared, results: &mut Vec<Done>) -> Vec<f64> {
        let p = crate::profile::span(crate::profile::Stage::Front);
        let y = self.front.process(x);
        drop(p);
        self.buf.data.extend_from_slice(&y);
        self.process(sh, results);
        self.trim_live();
        let kept = self.buf.base;
        if let Some(d) = self.front.dewarper() {
            d.forget_track(kept);
        }
        y
    }

    /// Stability plan 5.4: while a digital transmission is open, the band keeps only the
    /// audio still needed (it used to keep the whole transmission: 1.4 GB an hour as
    /// f64). Needed: the open segment from its preamble (its decoder and second pass),
    /// and the place a new transmission is looked for after this one ends (rescan_from:
    /// the bad tail of the last segment, maybe the one before). Everything else in the
    /// session is absolute; only the open segment decoder counts in buffer positions
    /// (shifted here). A second pass running took its audio along. Not while the
    /// transmission is closing (its end decides where the search resumes) or for an
    /// analog picture (its receiver counts from the picture's start).
    fn trim_live(&mut self) {
        if self.closing.is_some() {
            return;
        }
        if let Some(a) = self.analog.as_mut() {
            // an analog picture: only what its receiver still reads (it kept the whole
            // picture: 292 s, 112 MB for a 4-megapixel one, and after it the search went
            // over all of it again)
            let Some(from) = a.rx.as_ref().and_then(|rx| rx.needed_from()) else { return };
            let base = self.buf.base;
            // (and a header heard meanwhile, while it is not known whose sound it is: analog_cut_off)
            let from = from.min(a.cut_searched - base);
            let keep_from = from + base - (LIVE_MARGIN_S * SR) as i64;
            if keep_from - base < (LIVE_SLACK_S * SR) as i64 {
                return;
            }
            self.buf.drop_before(keep_from);
            let k = self.buf.base - base;
            if let Some(rx) = a.rx.as_mut() {
                rx.shift(k);
            }
            return;
        }
        let base = self.buf.base;
        let Some(sess) = self.session.as_mut() else { return };
        let mut keep_from = sess.seg_from.min(sess.rescan_from.unwrap_or(i64::MAX));
        if let Some(dec) = sess.dec.as_ref() {
            keep_from = keep_from.min(dec.earliest() + base);
        }
        keep_from -= (LIVE_MARGIN_S * SR) as i64;
        let k = keep_from - base;
        if k < (LIVE_SLACK_S * SR) as i64 {
            return;
        }
        self.buf.drop_before(keep_from);
        let k = self.buf.base - base; // (what was dropped: never beyond the buffer's end)
        if let Some(dec) = sess.dec.as_mut() {
            dec.shift(k);
        }
    }

    /// Returns the front end's last output, as [`BandReceiver::feed`].
    fn flush(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> Vec<f64> {
        let y = self.front.flush();
        self.buf.data.extend_from_slice(&y);
        if self.session.is_none() && self.analog.is_none() && self.closing.is_none() {
            // RX-14: the front end's delayed tail has never been searched (idle searches
            // every HOP_S of NEW audio only). Without this, a preamble near the end of a
            // file was lost: a transmission whose start is cut, ending < ~1 s before the
            // end of the recording, never got its postamble's late join (DESIGN E33).
            self.last_search_end = i64::MIN / 2;
            self.at_end = true;
            self.process(sh, results);
            self.at_end = false;
        }
        loop {
            if self.analog.is_some() {
                // (the end of the input: a neural decoder running is waited for)
                if !self.receive_analog(sh, results, true) {
                    // the body was cut off
                    let head_at = self.analog.as_ref().map_or(0, |a| a.s.start);
                    let d = Done { result: None, reason: "analog picture cut off".into(), batch: false,
                                   post: PostStats::default(), head_at };
                    report(d, sh, results);
                    // (a header heard after its signal, still waiting for analog_cut_off to know)
                    self.searched_to = self.analog.take().map_or(self.searched_to, |a| a.cut_searched);
                    self.last_search_end = i64::MIN / 2;
                    self.at_end = true;
                    self.process(sh, results);
                    self.at_end = false;
                    continue; // (what it began, if anything, ends here too)
                }
                break;
            }
            if let Some(mut dec) = self.session.as_mut().and_then(|s| s.dec.take()) {
                let st = self.session.as_ref().unwrap().st.clone();
                dec.step(&self.buf.data, &mut st.lock());
                Self::drain(sh, &st);
                self.finish_segment(dec, sh);
            }
            if self.session.is_some() {
                self.finalize(None, sh, results);
            }
            if self.closing.is_none() {
                break;
            }
            // the end of the input: the last second pass may take the time it needs; the
            // audio that came meanwhile (fed faster than real time: a recording) is
            // searched and decoded then, as live feeds would have done
            self.closing_poll(true, sh, results);
            self.process(sh, results);
        }
        while self.post.is_some() {
            self.post_poll(true, sh, results);
        }
        y
    }

    fn process(&mut self, sh: &mut Shared, results: &mut Vec<Done>) {
        if sh.wait && sh.block {
            self.settle(sh, results);
        }
        if !self.closing_poll(false, sh, results) {
            return; // (the audio waits in the buffer)
        }
        self.second_poll(false, sh);
        self.back_poll(false, sh);
        self.post_poll(false, sh, results);
        self.neural_poll();
        loop {
            if sh.wait {
                // a file: no work beside a thread (the result then does not depend on how
                // fast it runs); a blocking caller waits for it here
                if sh.block {
                    self.settle(sh, results);
                } else if self.jobs() {
                    return;
                }
            }
            if self.closing.is_some() {
                return; // a transmission is ending: no search before its end is decided
            }
            let changed = if self.analog.is_some() {
                self.receive_analog(sh, results, false)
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

    /// Work waiting for a thread: a second pass, a closing transmission, a post-processing.
    fn jobs(&self) -> bool {
        self.closing.is_some() || self.post.is_some()
            || self.session.as_ref().is_some_and(|s| s.second.is_some() || s.back.is_some())
            || self.analog.as_ref().is_some_and(|a| a.neural.is_some())
    }

    /// A thread of that work has not ended yet.
    fn running(&self) -> bool {
        let second = |s: &Session| s.second.as_ref().is_some_and(|r| !r.run.is_finished());
        self.closing.as_ref().is_some_and(|c| second(&c.0))
            || self.session.as_ref().is_some_and(second)
            || self.session.as_ref().is_some_and(|s| s.back.as_ref().is_some_and(|r| !r.is_finished()))
            || self.post.as_ref().is_some_and(|p| p.running.as_ref().is_some_and(|r| !r.0.is_finished()))
            || self.analog.as_ref().is_some_and(|a| a.neural.as_ref().is_some_and(|n| !n.is_finished()))
    }

    /// A file (P6, StreamReceiver::set_wait) with a caller that may block: every thread's
    /// work is waited for and taken in at once, as if the CPU were infinitely fast: the
    /// second pass, the end of a closing transmission and its whole post-processing. The
    /// result then does not depend on the CPU, and no audio piles up meanwhile.
    fn settle(&mut self, sh: &mut Shared, results: &mut Vec<Done>) {
        self.closing_poll(true, sh, results);
        self.second_poll(true, sh);
        self.back_poll(true, sh);
        while self.post.is_some() {
            self.post_poll(true, sh, results);
        }
        if self.analog.as_ref().is_some_and(|a| a.neural.is_some()) {
            self.receive_analog(sh, results, true);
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
        // weak preambles too (receiver::search_keeps): each caller drops one whose header does
        // not decode (weak_unconfirmed), as the batch receiver does
        receiver::find_starts(&b.data[lo as usize..hi as usize], self.ultra).into_iter()
            .map(|s| Sync { start: s.start + lo + b.base, ..s })
            .filter(|s| lo_abs <= s.start && s.start < hi_abs
                    && s.start + self.pre_len <= b.end())
            .collect()
    }

    fn header_ready(&self, s: &Sync) -> bool {
        // A fast blip waits for the longest fast kind (air, 0.8 s); at the end of the input
        // no more audio comes, so a shorter header (narrow fast, 0.24 s) is read as it is
        // (a header cut short simply does not decode, as in the batch receiver).
        self.at_end || s.start + sync_samples(blip_kind(s)) + MAX_TIMING_STEP as i64 <= self.buf.end()
    }

    fn read_header(&mut self, s: &Sync) -> (Option<Header>, f64) {
        let local = Sync { start: s.start - self.buf.base, ..s.clone() };
        let mut nv = vec![];
        let (h, timing) = receiver::read_header(&self.buf.data, &local, self.ultra, self.link, &mut nv);
        self.newer = receiver::newer_version(h.as_ref(), &nv);
        self.foreign = self.own && h.as_ref().is_some_and(|h| h.link.is_none() || h.link != self.link);
        (h.filter(|_| !self.foreign), timing)
    }

    /// A weak preamble whose header (nor a newer one) did not decode: as if never found.
    fn unconfirmed(&self, s: &Sync, h: &Option<Header>) -> bool {
        receiver::weak_unconfirmed(s, h) && self.newer.is_none()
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
        for s in if self.sleeps { vec![] } else { self.search(self.searched_to, end - self.pre_len + 1) } {
            if !self.header_ready(&s) {
                self.searched_to = s.start; // look at it again with more audio
                return false;
            }
            let (h, timing) = self.read_header(&s);
            let foreign = self.foreign;
            self.searched_to = s.start + if s.short { receiver::mark_samples() } else { self.pre_len };
            let again = match &h {
                Some(h) => self.unwarp(&s, h, sh),
                None => self.unwarp_unread(&s, sh),
            };
            if again {
                return true; // (the same preamble is found once more, in the band made again)
            }
            if foreign || self.unconfirmed(&s, &h) {
                continue;
            }
            Self::emit(sh, self.preamble_event(&s, &h));
            let Some(h) = h else { continue };
            if Some(h.image_id) == self.done_image && !receiver::is_live(&h.layout) {
                // The last segments and the postamble of the transmission that gave it (most
                // pictures are complete before the end): nothing to say. Saying "repeat" there
                // put "Already received" over the good result, at nearly every reception
                if let Some(own) = self.done_last.as_ref().and_then(|last| receiver::goes_on(last, &s, &h)) {
                    self.done_last = Some(own);
                    continue;
                }
                // a picture we have: skipped, but said, or the app shows nothing at all
                // (live 2026-12-05: the same test card again looked like a failed reception)
                Self::emit(sh, Event::Repeat { image_id: h.image_id, until: 0, link: h.link.is_some() });
                continue;
            }
            // (live video has none: whatever came through the checksum)
            if h.postamble && receiver::is_live(&h.layout) {
                continue;
            }
            if h.postamble {
                self.late_join(&s, h, sh, results);
                return true;
            }
            self.start_session(&s, &h, timing, sh, results);
            self.look_back(&s, &h, sh);
            return true;
        }
        self.searched_to = self.searched_to.max(end - self.pre_len);
        if let Some(d) = self.front.dewarper() {
            // nothing is being received: the next one may have a pilot (`unwarp` stopped the delay for
            // a header that did not decode the second time, or for a picture we have)
            d.stand_still(false);
        }
        if self.buf.data.len() as i64 > self.keep + SR as i64 {
            self.buf.drop_before(end - self.keep); // keep KEEP_S of audio while idle
        }
        if end - self.floor > self.keep + SR as i64 {
            self.floor = end - self.keep;
        }
        false
    }

    /// A header of a modem without a pilot, while the dewarper follows a tone: the tone is somebody
    /// else's (a whistle, a carrier near 7 kHz), and the second since the preamble is already stretched
    /// by it. The band is made again from there on, from the raw audio, the delay standing still
    /// (DECISIONS B28). true = made again: look for the preamble once more.
    fn unwarp(&mut self, s: &Sync, h: &Header, sh: &mut Shared) -> bool {
        // what a search may start before the preamble, and the preamble may move: 0.1 s
        let from = s.start - (0.1 * SR) as i64;
        let (base, end) = (self.buf.base, self.buf.end());
        let Some(d) = self.front.dewarper() else { return false };
        // Only as it arrives. In a backlog (searched when the transmission before it was closed) the
        // tone followed NOW may be the pilot of the next one.
        let fresh = end - s.start < sync_samples(blip_kind(s)) + 2 * SR as i64;
        if crate::rx_status::has_pilot(&h.modem) || analog::is_analog(&h.modem) || d.stands_still()
            || !d.moved_after(s.start) || !fresh || from < base {
            return false;
        }
        let Some(y) = d.stand_still_from(from, |a, n| Self::raw_from(sh, a, n)) else { return false };
        self.buf.data.truncate((from - base) as usize);
        self.buf.data.extend_from_slice(&y);
        self.searched_to = from;
        self.last_search_end = i64::MIN / 2;
        true
    }

    /// The same for a header that did not decode: a dense one (narrow-64qam's) does not survive the
    /// stretching, so it is read on the side, from the raw audio.
    fn unwarp_unread(&mut self, s: &Sync, sh: &mut Shared) -> bool {
        let Some(d) = self.front.dewarper() else { return false };
        if s.short || d.stands_still() || !d.moved_after(s.start) {
            return false; // (a mark's modems have the pilot)
        }
        let a = d.input_of(s.start) - (0.1 * SR) as i64;
        let n = sync_samples(blip_kind(s)) + (0.2 * SR) as i64;
        let Some(x) = Self::raw_from(sh, a, n as usize) else { return false };
        for p in syncmod::find_all_preambles(&x, WEAK_PREAMBLE_SCORE) {
            let p = Sync { start: p.start as i64, score: p.score, freq_offset_hz: p.freq_offset_hz,
                           fast_header: p.fast_header, span: None, short: false };
            if let (Some(h), _) = receiver::read_header(&x, &p, false, self.link, &mut vec![]) {
                return self.unwarp(s, &h, sh);
            }
        }
        false
    }

    /// `n` raw samples from input sample `a` on (past the end silence, as the front end's flush gives
    /// itself); None = the store no longer has them.
    fn raw_from(sh: &mut Shared, a: i64, n: usize) -> Option<Vec<f64>> {
        if a < sh.store.start() as i64 {
            return None;
        }
        let mut x = sh.store.read(a as u64, n).ok()?;
        x.resize(n, 0.0);
        Some(x)
    }

    /// The raw audio of a stretch as this band hears it, for the batch receiver. A modem without a
    /// pilot: as it is, a tone in it is foreign.
    fn band_audio(raw: Vec<f64>, ultra: bool, has_pilot: bool) -> Vec<f64> {
        if ultra {
            crate::ultra::to_baseband(&raw)
        } else if has_pilot {
            crate::doppler::dewarp(&raw, AIR_PILOT_HZ)
        } else {
            raw
        }
    }

    /// A postamble heard while idle: one batch pass over the kept audio, "done".
    fn late_join(&mut self, s: &Sync, h: Header, sh: &mut Shared, results: &mut Vec<Done>) {
        self.start_session(s, &Header { postamble: false, ..h }, 0.0, sh, results);
        // look back as far as the band kept audio before 5.4 trimmed it (`floor`)
        let base = self.floor;
        if let Some(sess) = self.session.as_mut() {
            sess.dec = None;
            sess.late = true;
            sess.lookback_from = base;
            sess.rescan_from = Some(s.start + sync_samples(blip_kind(s)));
            self.finalize(None, sh, results);
        }
    }

    /// RX-33 (DESIGN E55): the first header heard is not the transmission's first (its
    /// first_block > 0): the segments before it were missed live (no preamble, or a
    /// header that did not decode), but their audio is still kept. Live 2026-12-17 (ultra-
    /// bpsk through rooms, out/hwtest/run28): 15 to 31 of 71 packets lay there unused, as
    /// the only other reader of that audio, the post-processing, runs only when <= 10 %
    /// is missing (POST_MAX_MISSING). So it is decoded now, on its own thread, by the
    /// batch receiver (it places a segment whose preamble or header was lost by its
    /// neighbours, the header just heard among them), from as many segments back as the
    /// header says there were (at most what the band kept, `floor`) to the end of this
    /// header. Once, at the start of the transmission: ~1 s of CPU on a PC per 70 s of
    /// ultra-bpsk audio.
    fn look_back(&mut self, s: &Sync, h: &Header, sh: &mut Shared) {
        let (floor, pre_len, ultra) = (self.floor, self.pre_len, self.ultra);
        let Some(sess) = self.session.as_mut() else { return }; // (a modem the core lacks)
        let Some(part) = sess.part.as_ref() else { return };
        if h.first_block == 0 || sess.late {
            return;
        }
        let segments = (h.first_block as u64).div_ceil(part.bps as u64) as i64;
        let b = s.start + sync_samples(blip_kind(s));
        let a = look_from((s.start - segments * part.seg_len - pre_len).max(floor), b, self.looked, self.looked_to, self.keep);
        if b - a <= part.seg_len.min(self.keep) / 2 {
            return; // (the band kept less than half a segment before it: nothing whole)
        }
        let raw = Self::raw_window(sh, a, b);
        if (raw.len() as i64) < pre_len {
            return; // (the store no longer has this stretch)
        }
        #[cfg(test)]
        tests::LOOKED.with(|n| n.set(n.get() + raw.len() as i64));
        self.looked = self.looked.max(2 * b - LOOK_AGAIN * self.keep) + b - a;
        self.looked_to = b;
        let (image_id, layout, link) = (sess.image_id, sess.layout, sess.link);
        let has_pilot = crate::rx_status::has_pilot(&h.modem);
        // a fresh state, not a copy of the picture's: the live pass adds to that one
        // meanwhile; the two are joined packet by packet when this ends (merge_from)
        let run = std::thread::Builder::new().name("phonon-post".into()).spawn(move || {
            let _p = crate::profile::span(crate::profile::Stage::Post);
            let audio = Self::band_audio(raw, ultra, has_pilot);
            let st = Locked::new(RxState { listening: false, ..Default::default() });
            receiver::receive_band_into(&audio, false, st.clone(), image_id, layout, ultra, link);
            st.into_value()
        });
        sess.back = run.ok(); // (no thread to be had: no look back)
        sess.st.lock().looking = sess.back.is_some();
    }

    fn back_poll(&mut self, wait: bool, sh: &mut Shared) {
        let Some(sess) = self.session.as_mut() else { return };
        Self::back_apply(sess, wait, sh);
    }

    /// The look back ended (or, with `wait`, once it ends): its packets into the
    /// picture's state, with their events (only the new ones).
    fn back_apply(sess: &mut Session, wait: bool, sh: &mut Shared) {
        let Some(run) = sess.back.as_ref() else { return };
        if !wait && !run.is_finished() {
            return;
        }
        let other = sess.back.take().unwrap().join();
        sess.st.lock().looking = false;
        // (a panic on the thread: nothing to add)
        if let Ok(other) = other {
            let st = sess.st.clone();
            st.lock().merge_from(&other, sess.image_id);
            Self::drain(sh, &st);
        }
    }

    fn start_session(&mut self, s: &Sync, h: &Header, timing: f64, sh: &mut Shared, results: &mut Vec<Done>) {
        // a new transmission wins over the last one's post-processing (the author,
        // 2026-11-30): that one's "done" goes out now with what it has
        self.post_cancel(sh, results);
        if analog::is_analog(&h.modem) {
            // an analog picture: one header + body; decoded while the body arrives
            self.analog = Some(AnalogSession { s: s.clone(), h: h.clone(), timing, rx: None, base0: 0, neural: None, cut_searched: s.start + self.pre_len });
            Self::emit(sh, Event::Layout(h.layout));
            return;
        }
        Self::emit(sh, Event::Layout(h.layout));
        // (a live piece is of now: nothing of it is kept for later)
        let mut own = RxMemory::default();
        let n = Some(n_objects(&h.layout));
        let (st, note) = if receiver::is_live(&h.layout) { own.state(h.image_id, n, sh.listening) } else { sh.memory.lock().state(h.image_id, n, sh.listening) };
        if let Some(note) = note {
            Self::emit(sh, Event::Memory { image_id: h.image_id, note });
        }
        // (its id is no sum over its bytes, which are not made yet when its header goes out)
        if receiver::is_live(&h.layout) { st.lock().unchecked = true; }
        let n_before = st.lock().n_before;
        self.session = Some(Session {
            image_id: h.image_id, layout: h.layout, anchor: s.clone(), st, syncs: 1, headers: 1, dec: None, part: None,
            n_before, lookback_from: 0, next_at: 0, n_blocks: 0, first_block: 0, df: 0.0, inferred: false,
            rescan_from: None, cut_searched: 0, seg_from: s.start, head_at: s.start, clean: vec![], late: false, second: None, rescan_fixed: false,
            back: None, header_fo: s.freq_offset_hz, link: h.link,
            live: receiver::is_live(&h.layout).then(|| h.clone()),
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
        let (Some(params), Some(modem)) = (PartParams::from_header(h, s.short), RxModem::by_name(&h.modem)) else {
            return false;
        };
        let bps = params.blocks_per_segment(&modem);
        let seg_len = sync_samples(params.kind) + bps * params.block_samples(&modem);
        let sess = self.session.as_mut().unwrap();
        sess.st.lock().current_params = Some(params.clone());
        sess.part = Some(Part { params, modem: std::sync::Arc::new(modem), key: key_of(h), syncs: vec![], j: -1, seg_len,
                                bps: bps as usize });
        self.start_segment(s, h.first_block as i64, h.n_blocks as usize, timing, Some(h));
        true
    }

    fn start_segment(&mut self, s: &Sync, first_block: i64, n_blocks: usize, timing: f64, h: Option<&Header>) {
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
            receiver::believable_clock(sxy / sxx / part.seg_len as f64)
        } else {
            None
        };
        let df = data_freq_offset(&part.params.modem, s.freq_offset_hz);
        let data = s.start - base + sync_samples(part.params.kind)
            + round_i(timing.clamp(-MAX_TIMING_STEP, MAX_TIMING_STEP));
        let mut dec = SegmentDecoder::new(part.modem.clone(), part.params.block, sess.image_id, data, n_blocks,
                                          first_block, df, ratio, None)
            .after(h.and_then(|h| crate::header::Lead::of(h, header_kind(&h.modem))));
        dec.names = (part.params.modem.clone(), part.params.fec.clone());
        dec.round = part.key.3;
        if part.params.live { dec.before = self.live_channel.take().filter(|c| c.0 == dec.names.0).map(|c| c.1); }
        dec.tag = sess.st.lock().new_tag();
        dec.pilot_locked = self.front.locked();
        if let Some(d) = self.front.dewarper() {
            // a tone followed now, by a modem that sends none, is somebody else's (see `unwarp`): the
            // delay stands still until the transmission ends, and says nothing about the clock
            let foreign = !crate::rx_status::has_pilot(&part.params.modem) && (d.stands_still() || dec.pilot_locked);
            d.stand_still(foreign);
            dec.pilot_locked &= !foreign;
        }
        sess.dec = Some(dec);
        sess.n_blocks = n_blocks;
        sess.first_block = first_block;
        sess.df = df;
        sess.inferred = false;
        sess.seg_from = s.start;
    }

    /// A neural picture's decoder thread that has ended: its picture is taken in, like the
    /// polls of the second pass and the post-processing. Without it a file fed in pieces
    /// (the apps' "open recording": feed, then feed(&[]) while has_jobs) never got past
    /// `jobs()`, which counts the finished thread, to receive_analog, which takes it: the
    /// app hung (RX-15).
    fn neural_poll(&mut self) {
        let Some(a) = self.analog.as_mut() else { return };
        if a.neural.as_ref().is_some_and(|n| n.is_finished()) {
            Self::take_neural(a);
        }
    }

    /// Joins the neural decoder's thread and gives its picture to the analog receiver.
    fn take_neural(a: &mut AnalogSession) {
        // (a panic on the thread: the picture stays grey)
        let rgb = a.neural.take().unwrap().join().ok()
            .unwrap_or_else(|| vec![128; 3 * a.h.layout.width as usize * a.h.layout.height as usize]);
        if let Some(rx) = a.rx.as_mut() {
            rx.set_rgb(rgb);
        }
    }

    /// The open analog picture (stream._receive_analog). true = finished (state changed).
    /// A neural picture's decoder runs on its own thread: false until it is done, or with
    /// `wait` it is waited for.
    fn receive_analog(&mut self, sh: &mut Shared, results: &mut Vec<Done>, wait: bool) -> bool {
        let _p = crate::profile::span(crate::profile::Stage::Analog);
        let base = self.buf.base;
        // Taken out, and put back only while more is to come: should anything below fail, the
        // picture is over and the band listens on (an error that came back with every piece of
        // sound made it deaf until Stop: audit a2-2).
        let mut session = self.analog.take().unwrap();
        let a = &mut session;
        if a.rx.is_none() {
            a.base0 = base;
        }
        // (the receiver was made with positions from base0; trim_live shifts it since)
        let local = Sync { start: a.s.start - base, ..a.s.clone() };
        let local0 = Sync { start: a.s.start - a.base0, ..a.s.clone() };
        if let Some(run) = a.neural.as_ref() {
            if !wait && !run.is_finished() {
                self.analog = Some(session);
                return false;
            }
            Self::take_neural(a);
        }
        let rx = a.rx.get_or_insert_with(|| {
            let mut rx = receiver::analog_receiver(&local, &a.h, a.timing);
            rx.defer_neural = true;
            rx
        });
        let mut evs = Vec::new();
        let step = receiver::analog_result(&self.buf.data, &local0, &a.h, rx, sh.listening, &mut evs);
        for e in evs.drain(..) {
            Self::emit(sh, e);
        }
        if let receiver::AnalogStep::Neural = step {
            let (vals, rel) = rx.neural_input.take().unwrap_or_default();
            let h = a.h.clone();
            match std::thread::Builder::new().name("phonon-neural".into())
                .spawn(move || receiver::neural_rgb(&h, &vals, &rel)) {
                Ok(run) => a.neural = Some(run),
                Err(_) => {
                    // (no thread: the picture stays grey)
                    let (w, hh) = (a.h.layout.width as usize, a.h.layout.height as usize);
                    rx.set_rgb(vec![128; 3 * w * hh]);
                }
            }
            let later = a.neural.is_some() && !wait;
            self.analog = Some(session);
            return !later && self.receive_analog(sh, results, wait);
        }
        let r = match step {
            receiver::AnalogStep::More => {
                self.analog = Some(session);
                return self.analog_cut_off(sh, results);
            }
            receiver::AnalogStep::Neural => unreachable!(),
            receiver::AnalogStep::Lost => None,
            receiver::AnalogStep::Done(r) => Some(*r),
        };
        if r.is_some() {
            self.done_image = Some(a.h.image_id);
            self.done_last = None;
        }
        let start = a.s.start;
        let reason = if r.is_some() {
            String::new()
        } else if a.rx.as_ref().is_some_and(|rx| rx.too_big) {
            format!("a neural picture above 480p ({}x{}): not decoded", a.h.layout.width, a.h.layout.height)
        } else {
            "analog meta frame lost".to_string()
        };
        let d = Done { result: r, reason, batch: false, post: PostStats::default(), head_at: start };
        report(d, sh, results);
        self.searched_to = start + self.pre_len;
        self.last_search_end = i64::MIN / 2;
        true
    }

    /// An analog picture whose sender stopped, and a new transmission after it: a decodable header, and
    /// the picture's own signal gone since (a fade, or another sender beside it: the picture goes on).
    /// The picture's header says how long it is, up to 5 minutes, and the band waited for all of it,
    /// whatever came instead (audit a2-R3). true = the picture was ended.
    fn analog_cut_off(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let end = self.buf.end();
        if ((end - self.last_search_end) as f64) < HOP_S * SR {
            return false;
        }
        self.last_search_end = end;
        let mut searched = end - self.pre_len + 1;
        for s in self.search(self.analog.as_ref().unwrap().cut_searched, searched) {
            if !self.header_ready(&s) {
                searched = s.start; // look at it again with more audio
                break;
            }
            if self.read_header(&s).0.is_none() {
                continue;
            }
            let rx = self.analog.as_ref().unwrap().rx.as_ref().unwrap();
            match rx.goes_on_after(&self.buf.data, s.start - self.buf.base) {
                Some(true) => continue,
                None => {
                    searched = s.start;
                    break;
                }
                Some(false) => {}
            }
            let head_at = self.analog.as_ref().unwrap().s.start;
            let d = Done { result: None, reason: "analog picture cut off".into(), batch: false, post: PostStats::default(), head_at };
            report(d, sh, results);
            self.analog = None;
            self.searched_to = s.start; // (idle reads it again and begins its reception)
            self.last_search_end = i64::MIN / 2;
            return true;
        }
        let a = self.analog.as_mut().unwrap();
        a.cut_searched = a.cut_searched.max(searched);
        false
    }

    /// Advance the open transmission. true = state changed (call again).
    fn receive(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let sess = self.session.as_mut().unwrap();
        let st = sess.st.clone();
        if let Some(mut dec) = sess.dec.take() {
            dec.step(&self.buf.data, &mut st.lock());
            Self::drain(sh, &st);
            if let (true, Some(b)) = (sess.part.as_ref().is_some_and(|p| p.params.live), dec.done.last()) {
                self.live_channel = Some((dec.names.0.clone(), (b.demod.channel.clone(), b.demod.channel_looks.clone())));
            }
            if self.cut_off(&dec, sh, results) {
                return true;
            }
            let sess = self.session.as_mut().unwrap();
            let layout = sess.layout;
            // (a live piece ends at its last block: the next one begins right there)
            if sess.live.is_none() && st.lock().all_complete(n_objects(&layout)) {
                Self::drain(sh, &st); // (the last object's event came with the check)
                self.finish_segment(dec, sh);
                self.finalize(None, sh, results);
                return true;
            }
            // (counted in the guessed segment's own blocks, not as the state's total before
            // and after: that needed the last segment's second pass waited for, on the
            // feed: ~2 s, stability plan C3a)
            let good = dec.done.iter().map(|b| b.oks.iter().filter(|&&o| o).count()).sum::<usize>();
            if sess.live.is_some() && sess.inferred && good == 0 && (dec.blk >= 2 || dec.finished()) {
                // a live piece known from the one before, but nothing there: the stream is over; what else came is looked for
                let from = sess.seg_from + receiver::mark_samples();
                self.finalize(Some(from), sh, results);
                return true;
            }
            if sess.inferred && dec.blk >= 2 && good == 0 {
                // a segment guessed after a lost preamble, its first two blocks gave nothing
                self.note_empty_tail(&dec);
                self.finalize(None, sh, results);
                return true;
            }
            if !dec.finished() {
                sess.dec = Some(dec);
                return false;
            }
            let base = self.buf.base;
            self.session.as_mut().unwrap().next_at = dec.start + base; // the next segment starts here
            self.finish_segment(dec, sh);
        }
        self.next_segment(sh, results)
    }

    /// The segment's last block is decoded: its second pass starts on a thread of its own
    /// (or, with nothing to retry, the segment is done at once).
    fn finish_segment(&mut self, mut dec: SegmentDecoder, sh: &mut Shared) {
        // the one before must have ended (it has, unless the CPU is behind the audio)
        self.second_poll(true, sh);
        let base = self.buf.base;
        let sess = self.session.as_mut().unwrap();
        let seg_from = sess.seg_from;
        // (live video: what comes later than the next block is not seen any more)
        let live = sess.part.as_ref().is_some_and(|p| p.params.live);
        let Some(mut job) = (!live).then(|| dec.second_pass_job(&self.buf.data)).flatten() else {
            Self::segment_done(sess, dec, None, base, seg_from, sh);
            return;
        };
        let has_pilot = sess.part.as_ref().is_some_and(|p| crate::rx_status::has_pilot(&p.params.modem));
        if let (true, Some(d)) = (has_pilot, self.front.dewarper()) {
            let spans: Vec<(i64, i64)> = job.lost().iter().map(|s| (s.0 + base, s.1 + base)).collect();
            // the tracker's tremble is under a tenth of a sample, and costs the densest points codewords (DESIGN E99)
            let extreme = sess.part.as_ref().is_some_and(|p| crate::modems::is_extreme(&p.params.modem));
            let straight = if extreme { 0.0 } else { crate::doppler::STRAIGHT };
            if let Some(mut again) = d.again(&spans, straight, |a, n| Self::raw_from(sh, a, n)) {
                again.count_from(base);
                job.with_again(again);
            }
        }
        match std::thread::Builder::new().name("phonon-second".into()).spawn(move || job.run()) {
            Ok(run) => sess.second = Some(SecondRun { dec, run, base, seg_from }),
            Err(_) => Self::segment_done(sess, dec, None, base, seg_from, sh), // (no thread: no 2nd pass)
        }
    }

    /// The segment's second pass ended (or, with `wait`, once it ends): what it rescued
    /// goes into the state.
    fn second_poll(&mut self, wait: bool, sh: &mut Shared) {
        let Some(sess) = self.session.as_mut() else { return };
        Self::second_apply(sess, wait, sh);
    }

    fn second_apply(sess: &mut Session, wait: bool, sh: &mut Shared) -> bool {
        let Some(r) = sess.second.as_ref() else { return true };
        if !wait && !r.run.is_finished() {
            return false;
        }
        let r = sess.second.take().unwrap();
        // (a panic on the thread: the blocks are gone, the segment ends without them)
        let out = r.run.join().ok();
        Self::segment_done(sess, r.dec, out, r.base, r.seg_from, sh);
        true
    }

    /// A segment with its second pass done: its rescued codewords into the state, the
    /// codewords still lost reported, the empty tail and a whole segment noted.
    fn segment_done(sess: &mut Session, mut dec: SegmentDecoder, out: Option<(Vec<DoneBlock>, Rescue)>, base: i64,
                    seg_from: i64, sh: &mut Shared) {
        let st = sess.st.clone();
        let (done, rescue) = out.unwrap_or_else(|| (std::mem::take(&mut dec.done), Rescue::default()));
        dec.finish_with(done, rescue, &mut st.lock());
        Self::drain(sh, &st);
        let bad = Self::trailing_bad(&dec);
        if !sess.rescan_fixed {
            sess.rescan_from = if bad > 0 { Some(dec.done[dec.done.len() - bad].start + base) } else { None };
        }
        if dec.done.len() == dec.n_blocks && dec.done.iter().all(|x| x.oks.iter().all(|&o| o)) {
            sess.clean.push((seg_from, dec.start + base));
        }
    }

    /// The transmission that ended while its last second pass ran: once that ends, its
    /// end as it would have been. false = still waiting (nothing else may happen).
    fn closing_poll(&mut self, wait: bool, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let Some((sess, _, _)) = self.closing.as_mut() else { return true };
        if !Self::second_apply(sess, wait, sh) {
            return false;
        }
        let (sess, resume_at, end) = self.closing.take().unwrap();
        self.finalize_session(sess, resume_at, end, sh, results);
        true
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
            let sess = self.session.as_mut().unwrap();
            if h.as_ref().is_some_and(|h| h.postamble && h.image_id == sess.image_id) {
                // this transmission's own end marker, not a new transmission: the segment
                // ends first (next_segment reads it). Heard here only when the audio is
                // ahead of the decoder (a recording, or after a second pass waited).
                sess.cut_searched = s.start + self.pre_len;
                return false;
            }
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

    /// The piece of live video after this one starts at `at`, without a gap, and all its header says is known: it is received
    /// whether or not its start is heard (near a loud last block's echo the mark was lost in one piece of four, run 73). A header
    /// read there counts more than what was expected.
    fn next_live(&mut self, at: i64, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let sess = self.session.as_ref().unwrap();
        let Some(was) = sess.live.clone() else { return false };
        let s = Sync { start: at, score: 0.0, freq_offset_hz: sess.header_fo, fast_header: None, span: None, short: true };
        if !self.header_ready(&s) {
            return false;
        }
        let (heard, timing) = self.read_header(&s);
        let next = crate::live::next_header(&was);
        let read = heard.is_some();
        let h = match heard {
            Some(h) if receiver::is_live(&h.layout) && !h.postamble => h,
            // (something else begins there: found as any other)
            Some(_) => { self.finalize(Some(at), sh, results); return true; }
            None => next,
        };
        self.finalize(Some(at + receiver::mark_samples()), sh, results);
        if read { Self::emit(sh, self.preamble_event(&s, &Some(h.clone()))); }
        self.start_session(&s, &h, if read { timing } else { 0.0 }, sh, results);
        if let (false, Some(sess)) = (read, self.session.as_mut()) {
            (sess.inferred, sess.syncs, sess.headers) = (true, 0, 0);
        }
        true
    }

    fn next_segment(&mut self, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let tol = (NEXT_TOLERANCE_S * SR) as i64;
        let at = self.session.as_ref().unwrap().next_at;
        if self.session.as_ref().unwrap().live.is_some() {
            return self.next_live(at, sh, results);
        }
        if self.buf.end() < at + self.pre_len + tol {
            return false; // wait for the audio
        }
        let cands = self.search(at - tol, at + tol);
        // max by score, the first one on a tie
        let mut best: Option<Sync> = None;
        for c in cands {
            if best.as_ref().is_none_or(|b| c.score > b.score) {
                best = Some(c);
            }
        }
        if let Some(s) = best {
            if !self.header_ready(&s) {
                return false;
            }
            let (h, timing) = self.read_header(&s);
            if self.unconfirmed(&s, &h) {
                return self.no_next_preamble(at, sh, results);
            }
            self.session.as_mut().unwrap().syncs += 1;
            Self::emit(sh, self.preamble_event(&s, &h));
            if let Some(h) = h {
                let sess = self.session.as_mut().unwrap();
                sess.headers += 1;
                sess.header_fo = s.freq_offset_hz;
                // (the same content with another layout is another transmission too: a file
                // sent again with another FEC is cut into another number of objects)
                if h.image_id != sess.image_id || h.layout != sess.layout {
                    self.finalize(Some(s.start), sh, results);
                    return true;
                }
                sess.head_at = s.start;
                if h.postamble {
                    sess.rescan_from = Some(s.start + sync_samples(blip_kind(&s)));
                    sess.rescan_fixed = true;
                    self.finalize(None, sh, results);
                    return true;
                }
                if key_of(&h) == sess.part.as_ref().unwrap().key {
                    self.start_segment(&s, h.first_block as i64, h.n_blocks as usize, timing, Some(&h));
                } else if !self.start_part(&s, &h, timing) {
                    self.finalize(None, sh, results);
                }
                return true;
            }
            // a preamble without a header: same settings, the next blocks
            let sess = self.session.as_ref().unwrap();
            if sess.n_blocks == sess.part.as_ref().unwrap().bps {
                let (fb, nb) = (sess.first_block + sess.n_blocks as i64, sess.n_blocks);
                // RX-33 (receiver::receive_part): the last header's frequency offset first,
                // the preamble's own tried on the first block
                let own = data_freq_offset(&sess.part.as_ref().unwrap().params.modem, s.freq_offset_hz);
                let s = Sync { freq_offset_hz: sess.header_fo, ..s };
                self.start_segment(&s, fb, nb, 0.0, None);
                if let Some(dec) = self.session.as_mut().and_then(|x| x.dec.as_mut()) {
                    dec.alt_df = Some(own);
                }
                return true;
            }
            self.finalize(None, sh, results);
            return true;
        }
        self.no_next_preamble(at, sh, results)
    }

    /// No preamble where the next segment would start (at): a full segment is followed by
    /// a guessed one at that place, once; otherwise the transmission ends.
    fn no_next_preamble(&mut self, at: i64, sh: &mut Shared, results: &mut Vec<Done>) -> bool {
        let sess = self.session.as_ref().unwrap();
        if sess.n_blocks == sess.part.as_ref().unwrap().bps && !sess.inferred {
            let ghost = Sync { start: at, score: 0.0, freq_offset_hz: sess.df, fast_header: None, span: None, short: false };
            let (fb, nb) = (sess.first_block + sess.n_blocks as i64, sess.n_blocks);
            self.start_segment(&ghost, fb, nb, 0.0, None);
            let sess = self.session.as_mut().unwrap();
            sess.part.as_mut().unwrap().syncs.pop(); // a guessed position must not steer the clock
            sess.inferred = true;
            return true;
        }
        self.finalize(None, sh, results);
        true
    }

    /// The raw audio band samples [a, b) came from (found through the journal), plus
    /// RAW_MARGIN_S on both sides (the pilot tracker locks there); a fresh front end makes
    /// them band samples again (on the post-processing's thread). They are not aligned
    /// with the band's (the receiver finds the preambles itself); a stretch the store no
    /// longer has (or never had: a failed disk) comes back shorter or empty.
    fn raw_window(sh: &mut Shared, a: i64, b: i64) -> Vec<f64> {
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
        sh.store.read(ra, (rb - ra.min(rb)) as usize).unwrap_or_default()
    }

    /// The transmission ended: back to listening at once; "done" now, or when its
    /// post-processing ends.
    fn finalize(&mut self, resume_at: Option<i64>, sh: &mut Shared, results: &mut Vec<Done>) {
        if let Some(d) = self.front.dewarper() {
            d.stand_still(false);
        }
        let mut sess = self.session.take().unwrap();
        // the look back's packets belong to this transmission's result: it is waited for
        // (it began with the transmission, so it has nearly always ended by now)
        Self::back_apply(&mut sess, true, sh);
        // (where the band ended when the transmission did: the end is decided as of then)
        let end = self.buf.end();
        if !Self::second_apply(&mut sess, false, sh) {
            self.closing = Some((sess, resume_at, end));
            return;
        }
        self.finalize_session(sess, resume_at, end, sh, results);
    }

    /// `buf_end`: the band's end when the transmission ended.
    fn finalize_session(&mut self, sess: Session, resume_at: Option<i64>, buf_end: i64, sh: &mut Shared,
                        results: &mut Vec<Done>) {
        let st = sess.st.clone();
        let complete = { let mut s = st.lock(); !s.objects.is_empty() && s.settle(n_objects(&sess.layout)) };
        Self::drain(sh, &st);
        let mut post = PostStats::default();
        if !complete {
            let s = st.lock();
            post.objects_heard = s.objects.len();
            post.objects_total = n_objects(&sess.layout);
            post.k_before = s.objects.values().map(|o| o.k()).sum();
            post.missing_before = s.objects.values().filter(|o| !o.complete())
                .map(|o| o.k().saturating_sub(o.decoder.rank())).sum();
        }
        // (a window is two segments: of an extreme modem's, minutes of audio in memory, and its lost blocks were read again; a live piece would come too late)
        let long = sess.part.as_ref().is_some_and(|p| crate::modems::is_extreme(&p.params.modem) || p.params.live);
        post.declined = !complete && !sess.late && (long || !post.worth_it());
        self.searched_to = match resume_at {
            Some(r) => r,
            None => (buf_end - self.pre_len).min(sess.rescan_from.unwrap_or(buf_end)),
        };
        self.last_search_end = 0;
        // The post-processing (stability plan P5): the transmission's audio again, window
        // by window, read from the raw store (not kept in RAM), each window through a
        // fresh front end and the batch receiver; only news is passed on. A window = two
        // segments + a preamble, one segment apart: every segment is whole in one, with a
        // neighbour (a segment whose preamble was lost is placed by its neighbours).
        // Windows of segments the live pass decoded whole are skipped. It stops as soon as
        // everything is complete. The counters stay the live pass's.
        let seg = sess.part.as_ref().map(|p| p.seg_len);
        if let (false, false, Some(seg)) = (complete, post.declined, seg) {
            let end = resume_at.or(sess.rescan_from).unwrap_or(buf_end);
            let (win, hop) = (2 * seg + self.pre_len, seg);
            let mut todo = VecDeque::new();
            let mut a = sess.lookback_from.max(0);
            while a < end {
                let b = (a + win).min(end);
                if Self::window_needed(&sess.clean, a, b) {
                    todo.push_back((a, b));
                } else {
                    post.skipped += 1;
                }
                if b >= end {
                    break;
                }
                a += hop;
            }
            let (seen, reported, live) = {
                let s = st.lock();
                let seen = s.objects.iter().flat_map(|(&o, ob)| ob.decoder.symbols().keys().map(move |&e| (o, e)))
                    .collect();
                (seen, s.reported.clone(), (s.total, s.failed, s.corrected, s.max_drift))
            };
            let total = todo.len();
            self.post = Some(PostJob { sess, st, seen, reported, live, todo, total, post, batch: false, running: None,
                                   cancel: Arc::new(AtomicBool::new(false)) });
            self.post_next(sh, results);
            return;
        }
        self.finish(sess, st, false, post, sh, results);
    }

    /// Start the post-processing's next window on its own thread, or end it ("done")
    /// when nothing is left or everything is complete.
    fn post_next(&mut self, sh: &mut Shared, results: &mut Vec<Done>) {
        loop {
            let job = self.post.as_mut().unwrap();
            let complete = job.st.lock().all_complete(n_objects(&job.sess.layout));
            let next = if complete { None } else { job.todo.pop_front() };
            let Some((a, b)) = next else {
                let job = self.post.take().unwrap();
                self.post_end(job, sh, results);
                return;
            };
            let t0 = Instant::now();
            let raw = Self::raw_window(sh, a, b);
            let job = self.post.as_mut().unwrap();
            if (raw.len() as i64) < self.pre_len {
                // (the store no longer has this stretch)
                job.post.windows += 1;
                continue;
            }
            // the thread gets the raw audio and a copy of the state: nothing it touches
            // is shared (RxState is plain data, Send)
            let state = job.st.lock().clone();
            let (ultra, listening, image_id, layout, link) = (self.ultra, sh.listening, job.sess.image_id, job.sess.layout, job.sess.link);
            let has_pilot = job.sess.part.as_ref().is_none_or(|p| crate::rx_status::has_pilot(&p.params.modem));
            let cancel = job.cancel.clone();
            let run = std::thread::Builder::new().name("phonon-post".into()).spawn(move || {
                let _p = crate::profile::span(crate::profile::Stage::Post);
                crate::cancel::install(cancel);
                let audio = Self::band_audio(raw, ultra, has_pilot);
                let st = Locked::new(state);
                let out = receiver::receive_band_into(&audio, listening, st.clone(), image_id, layout, ultra, link);
                let state = st.into_value();
                (state, out.events)
            });
            match run {
                Ok(h) => job.running = Some((h, t0)),
                // no thread to be had: end the post-processing with what there is
                Err(_) => {
                    let job = self.post.take().unwrap();
                    self.post_end(job, sh, results);
                }
            }
            return;
        }
    }

    /// The post-processing's window finished (or, with `wait`, once it finishes): its
    /// state becomes the picture's, its news is passed on, the next window starts.
    fn post_poll(&mut self, wait: bool, sh: &mut Shared, results: &mut Vec<Done>) {
        let Some(job) = self.post.as_mut() else { return };
        let Some((run, _)) = job.running.as_ref() else {
            self.post_next(sh, results);
            return;
        };
        if !wait && !run.is_finished() {
            return;
        }
        let (run, t0) = job.running.take().unwrap();
        if let Ok((state, events)) = run.join() {
            *job.st.lock() = state;
            for e in events {
                let keep = match &e {
                    Event::Packet { obj, esi, .. } => job.seen.insert((*obj, *esi)),
                    // another set of an object's packets came to the front (crate::whole)
                    Event::Memory { note, .. } => {
                        job.seen.retain(|(o, _)| note.k.iter().all(|(m, _)| m != o));
                        job.seen.extend(note.known.iter().copied());
                        true
                    }
                    Event::Object { obj, .. } => job.reported.insert(*obj),
                    Event::Preamble { .. } | Event::Layout(_) | Event::CodewordFailed { .. }
                    | Event::Block { .. } | Event::Repeat { .. } | Event::Hint { .. } => false,
                    _ => true,
                };
                if keep {
                    Self::emit(sh, e);
                }
            }
            job.batch = true;
        } // (a panic on the thread: the state stays as it was)
        let dt = t0.elapsed().as_secs_f64();
        job.post.windows += 1;
        job.post.secs += dt;
        job.post.longest_s = job.post.longest_s.max(dt);
        if sh.listening {
            sh.events.push(StreamEvent::Post { done: job.total - job.todo.len(), total: job.total });
        }
        self.post_next(sh, results);
    }

    /// Stop the post-processing now (its window still running is left to finish on its
    /// own, its result unused): "done" with what there is.
    fn post_cancel(&mut self, sh: &mut Shared, results: &mut Vec<Done>) {
        if let Some(mut job) = self.post.take() {
            job.cancel.store(true, Ordering::Relaxed); // its window running stops soon
            job.post.cancelled = job.running.take().is_some() || !job.todo.is_empty();
            self.post_end(job, sh, results);
        }
    }

    fn post_end(&mut self, job: PostJob, sh: &mut Shared, results: &mut Vec<Done>) {
        {
            let mut s = job.st.lock();
            (s.total, s.failed, s.corrected, s.max_drift) = job.live;
        }
        self.finish(job.sess, job.st, job.batch, job.post, sh, results);
    }

    /// The transmission's result and "done".
    fn finish(&mut self, sess: Session, st: SharedState, batch: bool, post: PostStats, sh: &mut Shared,
              results: &mut Vec<Done>) {
        let mut result: Option<ReceiveResult> = None;
        if !st.lock().objects.is_empty() {
            let mut s = st.lock();
            // (no part: the header named a modem the core lacks; only the memory's packets)
            if let Some(main) = s.main_params.clone().or_else(|| sess.part.as_ref().map(|p| p.params.clone())) {
                result = Some(make_result(&mut s, &sess.layout, sess.image_id, sess.syncs, sess.headers, &sess.anchor, &main));
            }
        }
        Self::drain(sh, &st);
        if let Some(r) = result.as_mut() {
            r.earlier_packets = sess.n_before;
        }
        if result.as_ref().is_some_and(|r| r.ok()) {
            self.done_image = Some(sess.image_id);
            self.done_last = sess.part.as_ref().map(|p| {
                let (modem, fec, depth, round) = p.key.clone();
                (Header { modem, fec, depth, round, n_blocks: 0, first_block: sess.first_block as u16, image_id: sess.image_id,
                          layout: sess.layout, total_blocks: 0, postamble: false, rv: 0, carried: p.params.carried(), link: None }, sess.seg_from)
            });
            sh.memory.lock().forget(sess.image_id);
        }
        let unknown = st.lock().unknown_codec;
        let reason = match (&result, unknown) {
            (Some(_), _) => String::new(),
            (None, Some(c)) => crate::packet::unknown_codec_text(c),
            (None, None) => "no valid packet".to_string(),
        };
        let d = Done { result, reason, batch, post, head_at: sess.head_at };
        report(d, sh, results);
    }
}

/// A transmission's "done" goes to ONE place (stability plan 5.5): the events when
/// somebody listens (every app), else the results (take_results). It used to go to both,
/// and the results were never cleared: every picture heard stayed in memory.
fn report(d: Done, sh: &mut Shared, results: &mut Vec<Done>) {
    if sh.listening {
        sh.events.push(StreamEvent::Done(d));
    } else {
        results.push(d);
    }
}

/// Listens on both bands (stream.StreamReceiver): feed / flush, the events and the
/// "done" results of either band in order.
pub struct StreamReceiver {
    /// what is looked for, and what it is to become once nothing is being received ([`Self::set_seek`])
    seek: Option<Seek>,
    seek_next: Option<Seek>,
    pub memory: Locked<RxMemory>,
    pub listening: bool,
    bands: Vec<BandReceiver>,
    /// the "done" results when nobody listens (see report); taken by take_results
    results: Vec<Done>,
    pub events: Vec<StreamEvent>,
    /// The raw input as it came (before the bands' front ends), kept for the
    /// post-processing (stability plan P5): in memory unless the app gives a file store
    /// (set_store). While nothing is being received only the last STORE_KEEP_S stay.
    store: AudioStore,
    /// Per band: (raw samples in, band samples out) after every piece. The front ends
    /// delay and (dewarping) stretch the audio, so a stretch of a band's audio is found
    /// in the raw audio through these pairs.
    journal: Vec<Vec<(u64, i64)>>,
    /// a file, not a microphone (set_wait)
    wait: bool,
    /// the M-FSK modems (experimental, stream_mfsk.rs): on the raw audio, beside the bands
    mfsk: crate::stream_mfsk::MfskListener,
    /// the ultrasonic M-FSK modems (PROTOCOL 19.6): on the ultra band's baseband (Doppler
    /// removed by its front end); None when the ultra band is off
    mfsk_ultra: Option<crate::stream_mfsk::MfskListener>,
    /// the ultrasonic band for its M-FSK modems, which need no tone followed
    plain: Downconverter,
}

impl StreamReceiver {
    pub fn new(listening: bool, ultra: bool, memory: Option<Locked<RxMemory>>) -> StreamReceiver {
        let mut bands = vec![BandReceiver::new(false, KEEP_S)];
        if ultra {
            bands.push(BandReceiver::new(true, KEEP_S));
        }
        let journal = vec![vec![]; bands.len()];
        // in memory, as f32: lossless for 16 / 24-bit and float audio
        let store = AudioStore::in_memory(SampleFormat::F32);
        StreamReceiver { seek: None, seek_next: None, memory: memory.unwrap_or_default(), listening, bands, results: vec![], events: vec![], store,
                         journal, wait: false, mfsk: Default::default(),
                         plain: Downconverter::plain(),
                         mfsk_ultra: ultra.then(|| crate::stream_mfsk::MfskListener::new(true)) }
    }

    /// The session of the two-way link this receiver is in: its headers and blocks are read beside everybody's, and
    /// [`Header::link`] tells them apart. None: a link's transmissions do not decode here.
    pub fn set_link(&mut self, link: Option<u16>) {
        self.bands.iter_mut().for_each(|b| b.link = link);
        self.mfsk.set_link(link);
        if let Some(u) = &mut self.mfsk_ultra { u.set_link(link); }
    }

    /// Look for this alone; None: for everything, as a receiver that knows nothing of the sender must. It takes effect as soon as no
    /// transmission is open.
    pub fn set_seek(&mut self, seek: Option<Seek>) {
        self.seek_next = seek;
    }

    fn take_seek(&mut self) {
        if self.seek == self.seek_next || self.receiving() { return; }
        self.seek = self.seek_next.clone();
        let of = |ultra: bool| self.seek.as_ref().map(|s| &s.blocks[ultra as usize][..]);
        self.mfsk.seek(of(false));
        if let Some(u) = &mut self.mfsk_ultra { u.seek(of(true)); }
        for b in &mut self.bands {
            (b.own, b.sleeps) = self.seek.as_ref().map_or((false, false), |s| (true, s.data != Some(b.ultra)));
        }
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

    /// A file rather than a microphone (stability plan P6): the receiver waits for its
    /// threads (second pass, post-processing) instead of going on with the next audio, so
    /// the result does not depend on how fast the CPU is or the file is fed, and no audio
    /// piles up while they run. A microphone must not wait (it would fall behind).
    pub fn set_wait(&mut self, on: bool) {
        self.wait = on;
    }

    /// The raw audio store (P5).
    pub fn store(&self) -> &AudioStore {
        &self.store
    }

    pub fn feed(&mut self, x: &[f64]) {
        self.feed_as(x, false);
    }

    /// File mode (set_wait): the work held back while a thread ran, done now, waiting for
    /// every thread on the way (for callers that may block: tests, stream_regress).
    pub fn settle(&mut self) {
        self.feed_as(&[], true);
    }

    /// Some work waits for a thread (a second pass, a transmission closing, a
    /// post-processing). In file mode (set_wait) nothing goes on meanwhile: the caller
    /// waits until `running()` is false, then calls feed(&[]) (a lock released in
    /// between), and again while this stays true.
    pub fn has_jobs(&self) -> bool {
        self.bands.iter().any(|b| b.jobs())
    }

    /// One of those threads has not ended yet.
    pub fn running(&self) -> bool {
        self.bands.iter().any(|b| b.running())
    }

    fn feed_as(&mut self, x: &[f64], block: bool) {
        self.take_seek();
        self.store.append(x);
        let mem = self.memory.clone();
        let (mut baseband, mut ended) = (Vec::new(), None);
        for (b, j) in self.bands.iter_mut().zip(self.journal.iter_mut()) {
            {
                let mut sh = Shared { memory: &mem, events: &mut self.events, listening: self.listening,
                                      store: &mut self.store, journal: j, wait: self.wait, block };
                let _p = crate::profile::span(if b.ultra { crate::profile::Stage::FeedUltra } else { crate::profile::Stage::FeedAudible });
                let y = b.feed(x, &mut sh, &mut self.results);
                if b.ultra {
                    baseband = y;
                    if self.mfsk_ultra.as_ref().is_some_and(|u| u.awaits_frames()) { ended = b.front.ended(); }
                }
            }
            j.push((self.store.end(), b.buf.end()));
        }
        let mut out = crate::stream_mfsk::Out { memory: &mem, listening: self.listening, events: &mut self.events,
                                                results: &mut self.results };
        {
            let _p = crate::profile::span(crate::profile::Stage::FeedMfsk);
            self.mfsk.feed(x, x, &mut out);
            if let Some(u) = self.mfsk_ultra.as_mut() {
                u.feed(&self.plain.process(x), &baseband, &mut out);
                if let Some(rest) = ended { u.early(&rest, &mut out); }
            }
        }
        self.forget_old_audio();
    }

    pub fn flush(&mut self) {
        let mem = self.memory.clone();
        let mut baseband = Vec::new();
        for (b, j) in self.bands.iter_mut().zip(self.journal.iter_mut()) {
            {
                let mut sh = Shared { memory: &mem, events: &mut self.events, listening: self.listening,
                                      store: &mut self.store, journal: j, wait: self.wait, block: true };
                let y = b.flush(&mut sh, &mut self.results);
                if b.ultra {
                    baseband = y;
                }
            }
            j.push((self.store.end(), b.buf.end()));
        }
        let mut out = crate::stream_mfsk::Out { memory: &mem, listening: self.listening, events: &mut self.events,
                                                results: &mut self.results };
        {
            let _p = crate::profile::span(crate::profile::Stage::FeedMfsk);
            self.mfsk.flush(&mut out);
            if let Some(u) = self.mfsk_ultra.as_mut() {
                // the front end's delayed tail first, then the listener's end
                u.feed(&self.plain.flush(), &baseband, &mut out);
                u.flush(&mut out);
            }
        }
        self.forget_old_audio();
    }

    /// While nothing is being received, the raw audio before the last STORE_KEEP_S (and
    /// the journal entries before it) are not needed any more.
    fn forget_old_audio(&mut self) {
        // (the bands' transmissions only: the M-FSK listener reads no stored audio)
        if self.bands_receiving() {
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

    /// A transmission is being received, or post-processed (its raw audio is kept).
    pub fn receiving(&self) -> bool {
        self.bands_receiving() || self.mfsk.receiving() || self.mfsk_ultra.as_ref().is_some_and(|u| u.receiving())
    }

    fn bands_receiving(&self) -> bool {
        self.bands.iter().any(|b| b.session.is_some() || b.analog.is_some() || b.post.is_some() || b.closing.is_some())
    }

    /// A post-processing is running.
    pub fn post_processing(&self) -> bool {
        self.bands.iter().any(|b| b.post.is_some())
    }

    /// Stop the post-processing (the app's Cancel): its "done" comes with what there is.
    pub fn cancel_post(&mut self) {
        let mem = self.memory.clone();
        for (b, j) in self.bands.iter_mut().zip(self.journal.iter_mut()) {
            let mut sh = Shared { memory: &mem, events: &mut self.events, listening: self.listening,
                                  store: &mut self.store, journal: j, wait: self.wait, block: true };
            // (a transmission still ending: its last second pass is waited for, seconds)
            b.closing_poll(true, &mut sh, &mut self.results);
            b.post_cancel(&mut sh, &mut self.results);
        }
    }

    /// The longest band buffer now, seconds (stability plan 5.4: measured by stream_regress).
    pub fn band_buffer_s(&self) -> f64 {
        self.bands.iter().map(|b| b.buf.data.len() as f64 / SR).fold(0.0, f64::max)
    }

    pub fn pilot_locked(&self) -> bool {
        self.bands.iter().any(|b| b.front.locked())
    }

    /// The events so far (cleared).
    pub fn take_events(&mut self) -> Vec<StreamEvent> {
        std::mem::take(&mut self.events)
    }

    /// The "done" results so far (cleared); only a receiver nobody listens to has any.
    pub fn take_results(&mut self) -> Vec<Done> {
        std::mem::take(&mut self.results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Layout;
    use crate::packet::CODEC_WEBP;
    use crate::picture::LAYOUT_RAW;
    use crate::tx::{transmit_objects, TxParams};

    thread_local! {
        /// samples the look backs of this test (its thread feeds) decoded again
        pub(super) static LOOKED: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    }

    /// Look backs of a minute, a header a second: the first few whole, then only what is new, however
    /// long it was quiet before.
    #[test]
    fn looking_back_again_has_a_limit() {
        let keep = 60 * SR as i64;
        for quiet in [1, 2, 10, 600] {
            let (mut looked, mut to, mut whole) = (0, 0, 0);
            for i in 0..10 {
                let b = quiet * keep + i * SR as i64; // (a header a second)
                let a = look_from(b - keep, b, looked, to, keep);
                assert!(a == b - keep || a == to);
                whole += (a == b - keep) as i64;
                looked = looked.max(2 * b - LOOK_AGAIN * keep) + b - a;
                to = b;
            }
            assert_eq!(whole, (2 * quiet).min(LOOK_AGAIN), "after {quiet} minutes");
        }
    }

    /// Audit a2-13: headers that each say "60 000 blocks came before me" (1.3 s of sound each): the
    /// minute before them is decoded once, not for each of them.
    #[test]
    fn nothing_is_looked_back_at_twice() {
        let mut x = vec![0.0; 20 * SR as usize];
        for id in 1..=5 {
            let h = Header { link: None, modem: "air-16qam".into(), fec: "ldpc23".into(), depth: 1, n_blocks: 1, first_block: 60_000, image_id: id,
                             layout: Layout { mode: 3, width: 1, height: 0, cols: 1, rows: 1 }, total_blocks: 0,
                             postamble: false, round: 0, rv: 0,
                             carried: crate::header::Carried { codec: crate::packet::CODEC_FILE, first: 0, rest: 1000 } };
            x.extend(crate::signals::start_mark());
            x.extend(crate::header::modulate(&h, header_kind(&h.modem)).unwrap());
            x.extend(vec![0.0; 2 * SR as usize]);
        }
        let mut rx = StreamReceiver::new(true, false, None);
        rx.set_wait(true);
        LOOKED.with(|n| n.set(0));
        for piece in x.chunks(4800) {
            rx.feed(piece);
            rx.settle(); // (a file: the look back's thread is waited for)
        }
        rx.flush();
        let sessions = rx.take_events().iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Layout(_)))).count();
        let looked = LOOKED.with(|n| n.get());
        assert!(sessions == 5 && looked > 15 * SR as i64, "{sessions} transmissions, {looked} samples");
        assert!(looked <= 2 * x.len() as i64, "{:.1} s decoded again of {:.1} s", looked as f64 / SR, x.len() as f64 / SR);
    }

    fn feed_all(rx: &mut StreamReceiver, x: &[f64]) {
        for piece in x.chunks(4800) {
            rx.feed(piece);
        }
    }

    /// The "done" results among events (a listening receiver reports them only there).
    fn dones(events: Vec<StreamEvent>) -> Vec<Done> {
        events.into_iter().filter_map(|e| match e {
            StreamEvent::Done(d) => Some(d),
            _ => None,
        }).collect()
    }

    /// C3b: on a thread whose cancel flag is raised the batch pass (a post-processing
    /// window) decodes no block; the same signal decodes on a thread without one.
    #[test]
    fn a_cancelled_window_decodes_nothing() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let sig = std::sync::Arc::new(sig);
        let run = |raised: bool| {
            let sig = sig.clone();
            std::thread::spawn(move || {
                crate::cancel::install(Arc::new(AtomicBool::new(raised)));
                let r = receiver::receive(&sig, false, None);
                r.result.as_ref().map(|r| r.codewords_total).unwrap_or(0)
            }).join().unwrap()
        };
        assert!(run(false) > 0, "the signal itself does not decode");
        assert_eq!(run(true), 0, "a cancelled pass decoded blocks");
    }

    /// A room's long dense echo inside the prefix (Gaussian taps over 40 ms of room's 45 ms,
    /// amplitude decay 40 ms, no noise at all): timed symbol by symbol room-bpsk loses whole
    /// blocks there; the receiver's second try, one delay for the block, decodes them
    /// (SegmentDecoder::step, DECISIONS B22, DESIGN E78). Every block of 4 such rooms.
    #[test]
    fn a_long_dense_echo_is_timed_by_the_block() {
        dense_echo("room-bpsk", 600, 1920, 1920.0);
    }

    /// A dense echo of 15 ms (decay 20 ms): the strongest arrival, where the preamble is found, is not the first, the
    /// window reaches into the next symbol and 1024QAM loses the blocks, and the air header its place; the other window, 15 ms
    /// into the prefix, reads them (OfdmModem::other_window, DECISIONS B23, B43, DESIGN E79, E98).
    #[test]
    fn a_strongest_arrival_after_the_first_moves_the_window() {
        dense_echo("air-1024qam-lo64", 6000, 720, 960.0);
        dense_echo("air-1024qam", 6000, 720, 960.0);
    }

    /// The preamble is timed by its strongest arrival: here an echo 28 ms behind a first sound a little weaker (run 55, a
    /// phone across a room: 26 and 32 ms). The pilots see such a window modulo 26.7 ms, as if it were exact, and every
    /// block of the burst was lost; its cyclic prefixes say where its symbols begin (OfdmModem::cp_late).
    #[test]
    fn a_burst_timed_by_an_echo_past_what_the_pilots_see() {
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        for modem in ["room-bpsk", "room-qpsk", "air-16qam"] {
            let p = TxParams::new(modem, None, None, None).unwrap();
            let (dry, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
            let late = 28 * SR as usize / 1000;
            let sig: Vec<f64> = (0..dry.len() + SR as usize).map(|i| {
                let at = |i: Option<usize>| i.and_then(|i| dry.get(i)).copied().unwrap_or(0.0);
                0.6 * at(Some(i)) + 0.8 * at(i.checked_sub(late))
            }).collect();
            let sigma = crate::channel::noise_sigma(crate::channel::active_power(&sig), 30.0);
            let mut rng = crate::channel::Rng::new(55);
            let y: Vec<f64> = sig.iter().map(|v| v + sigma * rng.normal()).collect();
            let mut rx = StreamReceiver::new(true, false, None);
            feed_all(&mut rx, &y);
            rx.flush();
            let blocks: Vec<(usize, usize)> = rx.take_events().into_iter().filter_map(|e| match e {
                StreamEvent::Rx(Event::Block { ok, n, .. }) => Some((ok, n)),
                _ => None,
            }).collect();
            // (two equal arrivals leave notches: a few codewords may be lost, not the burst)
            let (ok, n) = blocks.iter().fold((0, 0), |s, b| (s.0 + b.0, s.1 + b.1));
            assert!(n > 0 && 10 * ok >= 9 * n, "{modem}: {ok} of {n} codewords, {blocks:?}");
        }
    }

    /// The strongest arrival comes 10 ms after the first, less than the pilots see: they turn the phases back, but the window
    /// still takes in 10 ms of the next symbol. Live (2026-12-27, a phone in the middle of a room, 25 dB over the noise)
    /// air-16qam lost 1056 of 1056 codewords so; read 10 ms earlier, none (DECISIONS C15).
    #[test]
    fn a_burst_timed_by_an_echo_the_pilots_do_see() {
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..12000u32).map(|i| (i * 7 % 251) as u8).collect();
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let (dry, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        // two rooms where the window left 10 ms late loses 64 and 87 of 96 codewords
        for seed in [4, 8] {
            let mut rng = crate::channel::Rng::new(seed);
            // the first sounds over 10 ms, the strongest, the room's tail after it
            let mut paths = vec![(480, 1.0)];
            paths.extend((0..24).map(|k| (20 * k, 0.4 * rng.normal())));
            paths.extend((1..100).map(|k| (480 + 24 * k, 0.4 * (-(k as f64) / 40.0).exp() * rng.normal())));
            let mut sig = vec![0.0; dry.len() + SR as usize];
            for (d, gain) in paths {
                for (s, v) in sig[d..].iter_mut().zip(&dry) { *s += gain * v; }
            }
            let sigma = crate::channel::noise_sigma(crate::channel::active_power(&sig), 25.0);
            let y: Vec<f64> = sig.iter().map(|v| v + sigma * rng.normal()).collect();
            let mut rx = StreamReceiver::new(true, false, None);
            feed_all(&mut rx, &y);
            rx.flush();
            let (ok, n) = rx.take_events().into_iter().fold((0, 0), |s, e| match e {
                StreamEvent::Rx(Event::Block { ok, n, .. }) => (s.0 + ok, s.1 + n),
                _ => s,
            });
            assert!(n == 96 && ok >= 90, "room {seed}: {ok} of {n} codewords in the first pass");
        }
    }

    /// A segment's first block has no earlier block's channel to lean on: near the threshold
    /// narrow-1024qam lost it (live: 0-2 of 8 codewords, the later ones 7-8) when the channel was
    /// averaged over +-4 symbols only (DECISIONS B25, DESIGN E81; now crate::wiener, B29).
    /// 27 dB in 3 kHz, 4 seeds: at most 2 codewords lost (18 of 32 decode with +-4).
    #[test]
    fn a_segments_first_block_decodes_near_the_threshold() {
        let p = TxParams::new("narrow-1024qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..4000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (dry, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        // an echo of 2.5 ms inside the prefix: the channel changes from carrier to carrier, so
        // the estimate cannot be averaged over neighbours, only over time
        let sig: Vec<f64> = (0..dry.len()).map(|i| dry[i] + if i >= 120 { 0.5 * dry[i - 120] } else { 0.0 }).collect();
        let sigma = crate::channel::noise_sigma(crate::channel::active_power(&sig), 27.0);
        let (mut ok, mut n) = (0, 0);
        for seed in 0..4 {
            let mut rng = crate::channel::Rng::new(810 + seed);
            let y: Vec<f64> = sig.iter().chain(&vec![0.0; SR as usize]).map(|v| v + sigma * rng.normal()).collect();
            let mut rx = StreamReceiver::new(true, false, None);
            feed_all(&mut rx, &y);
            rx.flush();
            let first = rx.take_events().into_iter().find_map(|e| match e {
                StreamEvent::Rx(Event::Block { ok, n, .. }) => Some((ok, n)),
                _ => None,
            }).expect("a block");
            ok += first.0;
            n += first.1;
        }
        assert!(n == 32 && ok >= 30, "{ok} of {n} codewords of the first blocks");
    }

    /// `bytes` through 4 rooms of `taps` Gaussian taps with amplitude decay `tau` samples, no
    /// noise: every codeword of every block, and the object, must decode.
    fn dense_echo(modem: &str, bytes: u32, taps: usize, tau: f64) {
        use rustfft::{num_complex::Complex64, FftPlanner};
        let p = TxParams::new(modem, None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..bytes).map(|i| (i * 7 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let mut planner = FftPlanner::<f64>::new();
        let n = (sig.len() + 2 * SR as usize).next_power_of_two();
        let (fwd, inv) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
        let mut x: Vec<Complex64> = (0..n).map(|i| Complex64::new(sig.get(i).copied().unwrap_or(0.0), 0.0)).collect();
        fwd.process(&mut x);
        for seed in 1..=4u64 {
            let mut r = seed * 0x9E37_79B9_7F4A_7C15;
            let mut uniform = || { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r >> 11) as f64 / (1u64 << 53) as f64 };
            let mut h = vec![Complex64::new(0.0, 0.0); n];
            for (i, v) in h.iter_mut().take(taps).enumerate() {
                let g = (0..12).map(|_| uniform()).sum::<f64>() - 6.0; // ~ normal
                v.re = 0.01 * g * (-(i as f64) / tau).exp();
            }
            fwd.process(&mut h);
            let mut y: Vec<Complex64> = x.iter().zip(&h).map(|(a, b)| a * b / n as f64).collect();
            inv.process(&mut y);
            let y: Vec<f64> = y[..sig.len() + SR as usize].iter().map(|c| c.re).collect();
            let mut rx = StreamReceiver::new(true, false, None);
            feed_all(&mut rx, &y);
            rx.flush();
            let ev = rx.take_events();
            let blocks: Vec<(usize, usize)> = ev.iter().filter_map(|e| match e {
                StreamEvent::Rx(Event::Block { ok, n, .. }) => Some((*ok, *n)),
                _ => None,
            }).collect();
            assert!(!blocks.is_empty() && blocks.iter().all(|b| b.0 == b.1), "room {seed}: {blocks:?}");
            assert!(dones(ev).iter().any(|d| d.result.as_ref().is_some_and(|r| r.ok())), "room {seed}");
        }
    }

    /// C2a: a neural picture's decoder runs on its own thread "phonon-neural" (a live feed
    /// does not wait for it; a file and flush do), and one above 480p is never decoded.
    #[test]
    fn neural_decoder_on_its_own_thread_and_the_480p_limit() {
        use crate::jscc::{self, Complex64};
        static THREADS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        fn dec(_m: &str, _x: &[f32], h: usize, w: usize) -> Option<Vec<f32>> {
            THREADS.lock().unwrap().push(std::thread::current().name().unwrap_or("?").to_string());
            std::thread::sleep(std::time::Duration::from_millis(300)); // a slow network
            Some(vec![0.2; 3 * 16 * h * 16 * w])
        }
        // (the only test that sets the decoder: the others expect none or never reach it)
        jscc::set_decoder(Some(dec));
        let modem = "air-jscc-c16-ml";
        let make = |w: usize, h: usize| -> Vec<f64> {
            let vals: Vec<Complex64> = (0..jscc::n_values(modem, w, h))
                .map(|i| Complex64::new(((i * 7) % 5) as f64 / 2.0 - 1.0, ((i * 3) % 5) as f64 / 2.0 - 1.0)).collect();
            let (mt, g) = jscc::grid(&analog::modem(), &vals);
            let enc = analog::Encoded { meta: mt, grid: g, preview_groups: vec![] };
            analog::transmit_as(modem, enc, w, h, 77).0
        };
        let tail = vec![0.0; 2 * SR as usize];
        // live (no wait), a file (wait) and a file the apps' way (wait, and after every
        // piece feed(&[]) while has_jobs, as phonon-api's Receiver::catch_up: it hung, RX-15): the picture
        // is the decoder's, made on its thread
        for (wait, apps) in [(false, false), (true, false), (true, true)] {
            THREADS.lock().unwrap().clear();
            let mut rx = StreamReceiver::new(true, false, None);
            rx.set_wait(wait);
            let sig = [make(64, 48), tail.clone()].concat();
            let t0 = std::time::Instant::now();
            for piece in sig.chunks(4800) {
                rx.feed(piece);
                while apps && rx.has_jobs() {
                    assert!(t0.elapsed().as_secs() < 30, "file mode hangs on a finished neural thread");
                    if rx.running() {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    } else {
                        rx.feed(&[]);
                    }
                }
            }
            rx.flush();
            let wait = (wait, apps);
            let d = dones(rx.take_events());
            assert_eq!(d.len(), 1, "wait {wait:?}: {:?}", d.iter().map(|d| &d.reason).collect::<Vec<_>>());
            let r = d[0].result.as_ref().expect("a picture");
            // the decoder's 0.2 everywhere -> 51 (grey without a decoder would be 128)
            assert_eq!(r.objects[&0].as_deref(), Some(crate::image::png_rgb(&vec![51; 3 * 64 * 48], 64, 48).unwrap().as_slice()),
                       "wait {wait:?}: not the decoder's picture");
            assert_eq!(*THREADS.lock().unwrap(), vec!["phonon-neural".to_string()], "wait {wait:?}");
        }
        // above 480p: refused by the transmitter, and a receiver never runs the network on it
        assert!(jscc::transmit(modem, &[], 864, 480).is_err());
        THREADS.lock().unwrap().clear();
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &make(864, 480));
        feed_all(&mut rx, &tail);
        rx.flush();
        let d = dones(rx.take_events());
        assert!(d.iter().all(|d| d.result.is_none()), "a picture above 480p was decoded");
        assert!(d.iter().any(|d| d.reason.contains("480p")), "{:?}", d.iter().map(|d| &d.reason).collect::<Vec<_>>());
        assert!(THREADS.lock().unwrap().is_empty(), "the network ran");
        jscc::set_decoder(None);
    }

    /// 5.5: a "done" goes to one place: the events when listening (nothing is kept in the
    /// results), the results when not (taken once); the demodulated blocks are not kept.
    #[test]
    fn a_done_is_reported_once_and_not_kept() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..8_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let tail = vec![0.0; 2 * SR as usize];
        for listening in [true, false] {
            let mut rx = StreamReceiver::new(listening, false, None);
            feed_all(&mut rx, &sig);
            feed_all(&mut rx, &tail);
            rx.flush();
            let (from_events, from_results) = (dones(rx.take_events()), rx.take_results());
            let got = if listening { &from_events } else { &from_results };
            assert_eq!(from_events.len() + from_results.len(), 1, "listening {listening}");
            let r = got[0].result.as_ref().expect("a result");
            assert_eq!(r.payload(), Some(&payload));
            assert!(r.raw_blocks.is_empty(), "raw blocks kept");
            assert!(rx.take_results().is_empty(), "taken twice");
        }
    }

    /// The same picture twice (a beacon, "send again", the live test card of 2026-12-05): the
    /// second is skipped as a picture the band has, and said (Event::Repeat), not silent;
    /// it gives no second "done".
    #[test]
    fn a_repeat_of_a_complete_picture_is_said() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..4_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let gap = vec![0.0; 2 * SR as usize];
        let mut rx = StreamReceiver::new(true, false, None);
        for _ in 0..2 {
            feed_all(&mut rx, &sig);
            feed_all(&mut rx, &gap);
        }
        rx.flush();
        let ev = rx.take_events();
        let repeats = ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))).count();
        let d = dones(ev);
        assert_eq!(d.len(), 1, "one done");
        assert!(d[0].result.as_ref().is_some_and(|r| r.ok()));
        assert!(repeats >= 1, "the repeat was not said");
    }

    /// A picture is mostly complete before its transmission ends: the segments and the postamble
    /// still to come are its own, no repeat (audit a4-1: "Already received" replaced the good
    /// result). A real repeat is said, also heard from its middle, and "Send more" is.
    #[test]
    fn a_transmissions_own_rest_is_not_a_repeat() {
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let gap = vec![0.0; 3 * SR as usize];
        let cases = [("air-16qam", 4_000u32), ("air-16qam", 60_000), ("narrow-16qam", 4_000), ("air-qpsk", 20_000)];
        std::thread::scope(|t| for (modem, n) in cases {
            let (raw, gap) = (&raw, &gap);
            t.spawn(move || {
                let p = TxParams::new(modem, None, None, None).unwrap();
                let payload: Vec<u8> = (0..n).map(|i| (i * 13 % 251) as u8).collect();
                let send = |round| transmit_objects(&[&payload], raw, CODEC_WEBP, &p, round, 0.3).unwrap().0;
                let (sig, more) = (send(0), send(1));
                // (receptions, repeats said) of this after the first transmission
                let hear = |then: &[f64]| {
                    let mut rx = StreamReceiver::new(true, false, None);
                    for x in [&sig[..], gap, then, gap] {
                        feed_all(&mut rx, x);
                    }
                    rx.flush();
                    let ev = rx.take_events();
                    let said = ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))).count();
                    (dones(ev).iter().filter(|d| d.result.as_ref().is_some_and(|r| r.ok())).count(), said)
                };
                assert_eq!(hear(&[]), (1, 0), "{modem}, {n} bytes: its own rest was called a repeat");
                for (what, again) in [("again", &sig[..]), ("again, from 40 %", &sig[sig.len() * 2 / 5..]), ("send more", &more[..])] {
                    let (done, said) = hear(again);
                    assert!(done == 1 && said >= 1, "{modem}, {n} bytes, {what}: {done} done, {said} repeats said");
                }
            });
        });
    }

    /// RX-52 (crate::whole), as heard: the first try fails half way, the sender takes a stronger
    /// code and is cut off too, then sends the first way again and its beginning is lost. All of
    /// it counts, and what comes out is the picture. The same as a file that the stronger
    /// code cuts into two objects (another layout under the same image_id).
    #[test]
    fn a_repeat_with_another_code_adds_to_the_picture() {
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let file = |n| Layout { mode: crate::picture::LAYOUT_FILE, width: n, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..12_000u32).map(|i| (i * i % 251) as u8).collect();
        let send = |fec: &str, cut: usize, l: Layout, codec: u8, heard: std::ops::Range<f64>| {
            let p = TxParams::new("air-16qam", Some(fec), None, None).unwrap();
            let objects: Vec<&[u8]> = payload.chunks(cut).collect();
            let mut x = transmit_objects(&objects, &l, codec, &p, 0, 0.3).unwrap().0;
            let n = x.len() as f64;
            x.truncate((heard.end * n) as usize);
            x.drain(..(heard.start * n) as usize);
            x.extend(vec![0.0; 12 * SR as usize]);
            x
        };
        for (l1, l2, cut, codec) in [(raw, raw, 12_000, CODEC_WEBP), (file(1), file(2), 6_000, crate::packet::CODEC_FILE)] {
            let mut rx = StreamReceiver::new(true, false, None);
            rx.set_wait(true);
            let mut hear = |x: Vec<f64>| {
                for piece in x.chunks(4800) {
                    rx.feed(piece);
                    rx.settle();
                }
                dones(rx.take_events())
            };
            let first = hear(send("ldpc23", 12_000, l1, codec, 0.0..0.6));
            assert!(first.len() == 1 && first[0].result.as_ref().is_some_and(|r| !r.ok()), "too much was heard");
            let kept = first[0].result.as_ref().unwrap().symbols_received;
            let second = hear(send("ldpc12", cut, l2, codec, 0.0..0.25));
            assert!(second[0].result.as_ref().is_some_and(|r| !r.ok() && r.earlier_packets == kept));
            let third = hear(send("ldpc23", 12_000, l1, codec, 0.4..1.0));
            let r = third.iter().rev().find_map(|d| d.result.as_ref()).expect("a result");
            assert_eq!(r.payload(), Some(&payload), "layout {}: {} packets kept", l1.mode, r.earlier_packets);
        }
    }

    /// main-1 of the audit: one picture with settings A, then B, then A again in one recording, so
    /// broken that no one of them is enough: the batch receiver (the look back and the
    /// post-processing use it) panicked, B's time window held none of B's preambles. And the same
    /// settings twice, the second from its middle: they lie on two time grids.
    #[test]
    fn repeats_in_one_recording_are_parts_of_their_own() {
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..9_000u32).map(|i| (i * i % 251) as u8).collect();
        let send = |modem: &str, heard: std::ops::Range<f64>| {
            let p = TxParams::new(modem, None, None, None).unwrap();
            let mut x = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap().0;
            let n = x.len() as f64;
            x.iter_mut().enumerate().filter(|(i, _)| !heard.contains(&(*i as f64 / n))).for_each(|(_, v)| *v = 0.0);
            x.extend(vec![0.0; SR as usize]);
            x
        };
        for (what, sent) in [("A, B, A", vec![("air-16qam", 0.0..0.5), ("air-qpsk", 0.0..0.3), ("air-16qam", 0.0..0.5)]),
                             ("A, A", vec![("air-16qam", 0.0..0.6), ("air-16qam", 0.4..1.01)])] {
            let x: Vec<f64> = sent.into_iter().flat_map(|(m, h)| send(m, h)).collect();
            let r = receiver::receive(&x, false, None).result.unwrap_or_else(|e| panic!("{what}: {e}"));
            if what == "A, A" {
                assert_eq!(r.payload(), Some(&payload), "{what}");
            }
            assert!(!r.damaged, "{what}");
        }
    }

    /// RX-14 (DESIGN E33): a single-segment narrow-16qam whose start is lost (a VOX that
    /// keys late) is joined late by its postamble, also when the recording ends right
    /// after the transmission: flush searches the front end's delayed tail and reads a
    /// header with the audio there is. Before, the postamble stayed in that unsearched
    /// tail, or waited for audio of the longest (air) header kind, and nothing was found.
    #[test]
    fn a_postamble_at_the_end_of_a_file_is_found() {
        let p = TxParams::new("narrow-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..1_000u32).map(|i| (i * 11 % 251) as u8).collect();
        let (mut sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let cut = (0.6 * SR) as usize;       // 0.3 s lead silence + most of the first preamble
        sig[..cut].iter_mut().for_each(|v| *v = 0.0);
        let mut rx = StreamReceiver::new(true, false, None);
        for piece in sig.chunks(SR as usize / 4) {   // 0.25 s, as the apps feed it
            rx.feed(piece);
        }
        rx.flush();
        let got = dones(rx.take_events());
        assert_eq!(got.len(), 1, "one transmission");
        assert_eq!(got[0].result.as_ref().and_then(|r| r.payload()), Some(&payload));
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
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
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
        assert!(dones(rx.take_events()).iter().any(|d| d.result.as_ref().is_some_and(|r| r.payload() == Some(&payload))));
        // the journal: raw and band ends grow together (the band lags by the front end)
        let j = &rx.journal[0];
        assert!(j.windows(2).all(|w| w[1].0 >= w[0].0 && w[1].1 >= w[0].1));
        let (r, b) = j[j.len() - 2];
        assert!((r as i64 - b).abs() < sr as i64, "raw {r} vs band {b}");
    }

    /// 5.4: during a long transmission the band keeps about one segment (plus the open
    /// one's start, the margin and the slack), not the whole transmission; the picture
    /// still arrives whole.
    #[test]
    fn a_long_transmission_keeps_a_bounded_band_buffer() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..600_000u32).map(|i| (i * 11 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let sig_s = sig.len() as f64 / SR;
        let mut rx = StreamReceiver::new(true, false, None);
        let mut max_buf = 0.0f64;
        for piece in sig.chunks(4800).chain(std::iter::once(&vec![0.0; 2 * SR as usize][..])) {
            rx.feed(piece);
            max_buf = max_buf.max(rx.band_buffer_s());
        }
        rx.flush();
        let ok = dones(rx.take_events()).iter().any(|d| d.result.as_ref().is_some_and(|r| r.payload() == Some(&payload)));
        assert!(ok, "not received whole");
        assert!(sig_s > 150.0, "{sig_s} s: too short to show anything");
        eprintln!("band buffer: at most {max_buf:.1} s of {sig_s:.0} s");
        assert!(max_buf < 80.0, "{max_buf:.1} s of {sig_s:.0} s kept");
    }

    /// An extreme transmission of `blocks` blocks (1.36 s each): (what it carries, its sound).
    fn extreme(blocks: usize) -> (Vec<u8>, Vec<f64>) {
        let p = TxParams::new("extreme-4096qam", None, None, Some(0.0)).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..blocks * p.depth * p.symbol_size()).map(|i| (i * 13 % 251) as u8).collect();
        let (sig, tl) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.0).unwrap();
        assert_eq!(tl.len(), blocks);
        (payload, sig)
    }

    /// Everything the receiver says of `x` and 2 s of silence, and the longest its band's buffer was, s.
    fn all_of(x: &[f64]) -> (Vec<StreamEvent>, f64) {
        let mut rx = StreamReceiver::new(true, false, None);
        let mut longest = 0.0f64;
        for piece in x.chunks(4800).chain([&vec![0.0; 2 * SR as usize][..]]) {
            rx.feed(piece);
            longest = longest.max(rx.band_buffer_s());
        }
        rx.flush();
        (rx.take_events(), longest)
    }

    /// PROTOCOL 3.2: a start mark and a header each 30 s, no end mark; who comes late, or lost the start, reads from the next
    /// one on (DECISIONS B48).
    #[test]
    fn an_extreme_transmission_can_be_joined() {
        let (payload, sig) = extreme(24);
        let (events, longest) = all_of(&sig);
        let headers = |events: &[StreamEvent]| -> Vec<(bool, u8, u16)> { events.iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) => Some((h.postamble, h.n_blocks, h.first_block)),
            _ => None,
        }).collect() };
        let blocks = |events: &[StreamEvent]| -> Vec<(i64, bool)> { events.iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Block { block, ok, n, .. }) => Some((*block, ok == n)), _ => None }).collect() };
        assert_eq!(headers(&events), [(false, 22, 0), (false, 2, 22)]);
        assert_eq!(blocks(&events), (0..24).map(|b| (b, true)).collect::<Vec<_>>());
        assert_eq!(dones(events).iter().find_map(|d| d.result.as_ref()?.payload().cloned()), Some(payload));
        assert!(longest < 40.0, "{longest:.1} s of {:.0} s kept", sig.len() as f64 / SR);
        let (events, _) = all_of(&sig[4 * SR as usize..]);
        assert_eq!(headers(&events), [(false, 2, 22)]);
        assert_eq!(blocks(&events), [(22, true), (23, true)]);
    }

    /// Run 70: the volume turned by 4 dB while blocks played: their points have two sizes, and the pilot tells it (DECISIONS B49).
    #[test]
    fn a_change_of_volume_is_followed() {
        let (payload, mut sig) = extreme(6);
        let from = 3.0 * SR;
        for (i, v) in sig.iter_mut().enumerate() {
            *v *= 10f64.powf(-4.0 / 20.0 * ((i as f64 - from) / (2.0 * SR)).clamp(0.0, 1.0));
        }
        let (events, _) = all_of(&sig);
        let live: Vec<bool> = events.iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Block { ok, n, .. }) => Some(ok == n), _ => None }).collect();
        assert!(live.len() == 6 && live.contains(&false), "the change harms no block: {live:?}");
        assert_eq!(dones(events).iter().find_map(|d| d.result.as_ref()?.payload().cloned()), Some(payload));
    }

    /// PROTOCOL 5: a header that says more blocks than a segment has is garbage: nothing is kept for it.
    #[test]
    fn a_header_of_too_many_blocks_is_garbage() {
        let read = |modem: &str, n_blocks: u8| {
            let h = Header { link: None, modem: modem.into(), fec: "ldpc".into(), depth: if modem.starts_with("extreme") { 129 } else { 64 }, n_blocks, first_block: 0, image_id: 7,
                             layout: Layout { mode: 3, width: 1, height: 0, cols: 1, rows: 1 }, total_blocks: 0,
                             postamble: false, round: 0, rv: 0,
                             carried: crate::header::Carried { codec: crate::packet::CODEC_FILE, first: 0, rest: 1000 } };
            let (p, m) = (PartParams::from_header(&h, true).unwrap(), RxModem::by_name(modem).unwrap());
            let mut x = crate::header::modulate(&h, header_kind(modem)).unwrap();
            let before = if receiver::starts_short(modem) { crate::receiver::mark_samples() } else { sync_samples(header_kind(modem)) - x.len() as i64 - (crate::tx::GAP_S * SR) as i64 };
            x.splice(0..0, vec![0.0; before as usize]);
            x.extend(vec![0.0; SR as usize]);
            let s = Sync { start: 0, score: 1.0, freq_offset_hz: 0.0, fast_header: Some(true), span: None, short: receiver::starts_short(modem) };
            (p.blocks_per_segment(&m) as u8, crate::receiver::read_header(&x, &s, false, None, &mut vec![]).0.is_some())
        };
        for modem in ["extreme-4096qam", "air-1024qam"] {
            let (most, _) = read(modem, 1);
            assert_eq!((read(modem, most).1, read(modem, most + 1).1, read(modem, 255).1), (true, false, false), "{modem}, {most}");
        }
    }

    /// Run 70: a file of many objects lacked ONE packet of one of them, and "send more" began with the others: minutes in vain.
    /// Its first block has something for every object, and the last block of a transmission too.
    #[test]
    fn a_round_brings_every_object_at_once() {
        let p = TxParams::new("extreme-4096qam", None, None, None).unwrap();
        let data: Vec<Vec<u8>> = (0..5usize).map(|o| (0..40_000).map(|i| (i * 13 % 251 + o) as u8).collect()).collect();
        let objects: Vec<&[u8]> = data.iter().map(|d| &d[..]).collect();
        let l = Layout { mode: crate::picture::LAYOUT_FILE, width: 5, height: 0, cols: 1, rows: 1 };
        let blocks = |more: usize| crate::tx_stream::TxStream::new(&objects, &l, crate::packet::CODEC_FILE, &p, more, 0.3).unwrap().timeline()
            .iter().map(|b| (0..5).map(|o| b.packets.iter().filter(|x| x.0 == o).count()).collect::<Vec<_>>()).collect::<Vec<_>>();
        let first = &blocks(1)[0];
        assert!(first.iter().all(|&n| n >= p.depth / 5 - 5), "{first:?}");
        let sent: Vec<usize> = (0..5).map(|o| blocks(0).iter().map(|b| b[o]).sum()).collect();
        let k = crate::packet::n_source(40_000, p.symbol_size());
        assert!(sent.iter().all(|&n| n >= k + 2 && n - sent.iter().min().unwrap() <= 1), "{sent:?} of {k}");
    }

    /// PROTOCOL 3.2: 0.22 s from the first sound to the first block, one after another without a pause, each received; a start
    /// mark alone (its header lost) is nothing.
    #[test]
    fn extreme_transmissions_start_short() {
        let p = TxParams::new("extreme-4096qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let contents: Vec<Vec<u8>> = (0..3).map(|k| (0..15_000u32).map(|i| (i * 13 % 251) as u8 ^ k).collect()).collect();
        let mut x = vec![];
        for c in &contents {
            let (sig, tl) = transmit_objects(&[c], &raw, CODEC_WEBP, &p, 0, 0.0).unwrap();
            assert!((tl[0].start as f64) < 0.23 * SR && (sig.len() as f64) < 1.3 * SR, "{} {}", tl[0].start, sig.len());
            x.extend(sig);
        }
        x.extend(vec![0.0; SR as usize / 2]);
        x.extend(crate::signals::start_mark());
        let (events, _) = all_of(&x);
        let starts = events.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count();
        let got: Vec<Vec<u8>> = dones(events).iter().filter_map(|d| d.result.as_ref()?.payload().cloned()).collect();
        assert!(starts == 3 && got == contents, "{starts} starts, {} contents", got.len());
    }

    /// DECISIONS B51: air from QPSK up starts and ends short, and a recording from before (a preamble and the air header at each
    /// segment and at the end) is read on the same grid of blocks.
    #[test]
    fn air_starts_short_and_the_long_start_is_still_read() {
        let p = TxParams::new("air-qpsk", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..60_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (sig, tl) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.0).unwrap();
        let short = sync_samples(Kind::Short) as usize;
        let segments = tl.last().unwrap().segment + 1;
        assert!(segments >= 2 && tl[0].start == (0.3 * SR) as usize + short, "{segments} {}", tl[0].start);
        assert_eq!(sig.len(), tl.last().unwrap().end + short + (0.3 * SR) as usize);
        let read = |x: &[f64]| {
            let (events, _) = all_of(x);
            let heads: Vec<Header> = events.iter().filter_map(|e| match e {
                StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) => Some(h.clone()), _ => None }).collect();
            (heads, dones(events).iter().find_map(|d| d.result.as_ref()?.payload().cloned()))
        };
        let (heads, got) = read(&sig);
        assert!(got.as_ref() == Some(&payload) && heads.len() == segments + 1 && heads.last().unwrap().postamble, "{}", heads.len());
        let mut old = vec![0.0; (0.3 * SR) as usize];
        for (k, h) in heads.iter().enumerate() {
            old.extend(crate::signals::preamble(true).iter().map(|v| v * 0.5));
            old.extend(vec![0.0; (crate::tx::GAP_S * SR) as usize]);
            old.extend(crate::header::modulate(h, Kind::Air).unwrap().iter().map(|v| v * 0.5));
            old.extend(vec![0.0; (crate::tx::GAP_S * SR) as usize]);
            let of: Vec<_> = tl.iter().filter(|b| b.segment == k).collect();
            if let (Some(a), Some(b)) = (of.first(), of.last()) { old.extend(&sig[a.start..b.end]); }
        }
        old.extend(vec![0.0; (0.3 * SR) as usize]);
        assert_eq!(read(&old), (heads, Some(payload)));
        // (the batch receiver, which places segments by their distance)
        assert!(crate::receiver::receive(&old, false, None).result.is_ok_and(|r| r.ok()));
    }

    /// DECISIONS B47: 13 kB in 0.95 s, the quiet ends counted. Four symbols have two pilots on a carrier of three: the header shows the rest, in
    /// an echo at 1.5 ms too, whose waves across the band the pilots alone lose more of.
    #[test]
    fn a_picture_in_less_than_a_second() {
        let p = TxParams::new("extreme-4096qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let content: Vec<u8> = (0..13_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (sig, tl) = transmit_objects(&[&content], &raw, CODEC_WEBP, &p, 0, 0.0).unwrap();
        assert!(tl.len() == 1 && (sig.len() as f64) < 0.96 * SR, "{}", sig.len());
        let heard: Vec<f64> = (0..sig.len() + 4800).map(|i| {
            let at = |d: usize| i.checked_sub(d).and_then(|i| sig.get(i)).copied().unwrap_or(0.0);
            at(0) + 0.1 * at(31) + 0.05 * at(72)
        }).collect();
        let (events, _) = all_of(&heard);
        assert_eq!(dones(events).iter().find_map(|d| d.result.as_ref()?.payload().cloned()), Some(content));
    }

    /// Its header says 74 s, and the sender stops after 4 s: the receiver does not wait for the rest, and hears the next one.
    #[test]
    fn an_extreme_sender_that_stops_is_not_waited_for() {
        let p = TxParams::new("extreme-4096qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let long: Vec<u8> = (0..1_500_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let mut tx = crate::tx_stream::TxStream::new(&[&long], &raw, CODEC_WEBP, &p, 0, 0.0).unwrap();
        assert!(tx.total_samples() as f64 / SR > 70.0);
        let mut x = tx.read(6 * SR as usize).unwrap();
        // (the rest of its first 30 s, and 30 s with nothing)
        x.resize(66 * SR as usize, 0.0);
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &x);
        while rx.has_jobs() { // (the lost blocks' second pass, on its thread)
            std::thread::sleep(std::time::Duration::from_millis(5));
            rx.feed(&[]);
        }
        assert!(!rx.receiving(), "still waiting for a sender that is gone");
        let (payload, next) = extreme(1);
        feed_all(&mut rx, &next);
        rx.flush();
        assert!(dones(rx.take_events()).iter().any(|d| d.result.as_ref().is_some_and(|r| r.payload() == Some(&payload))));
    }

    /// A transmission heard only from 1 s after its last data preamble: the receiver joins
    /// at the postamble and post-processes (the setup of the late-join tests).
    fn late_join_setup() -> (Vec<f64>, usize) {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..150_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let mut all = StreamReceiver::new(true, false, None);
        feed_all(&mut all, &sig);
        all.flush();
        let starts: Vec<i64> = all.take_events().iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) if !h.postamble => Some(*start),
            _ => None,
        }).collect();
        let from = (*starts.last().unwrap() as usize) + SR as usize;
        (sig, from)
    }

    /// P6, file mode: the same results whether the caller waits for the threads with its
    /// lock released (has_jobs / running / feed(&[]), as the app does) or blocks
    /// (settle), with a post-processing on the way (a late join), and nothing cancelled.
    #[test]
    fn a_file_decodes_the_same_however_its_caller_waits() {
        let (sig, from) = late_join_setup();
        let run = |blocking: bool| -> Vec<(Option<ReceiveResult>, String, bool, usize, bool)> {
            let mut rx = StreamReceiver::new(true, false, None);
            rx.set_wait(true);
            let mut events = vec![];
            for piece in sig[from..].chunks(4800).chain(std::iter::once(&vec![0.0; 2 * SR as usize][..])) {
                rx.feed(piece);
                if blocking {
                    rx.settle();
                } else {
                    while rx.has_jobs() {
                        while rx.running() {
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        rx.feed(&[]);
                    }
                }
                assert!(!rx.has_jobs());
                events.extend(rx.take_events());
            }
            rx.flush();
            events.extend(rx.take_events());
            dones(events).into_iter().map(|d| (d.result, d.reason, d.batch, d.post.windows, d.post.cancelled)).collect()
        };
        let (a, b) = (run(false), run(true));
        assert!(!a.is_empty() && a.iter().all(|d| !d.4), "nothing cancelled");
        assert!(a.iter().any(|d| d.2 && d.3 > 0), "a post-processing ran");
        assert!(a == b, "pausing and blocking differ");
    }

    /// The post-processing runs on its own thread: the live receiver takes more audio
    /// meanwhile, and "done" comes later without a flush, after a progress event.
    #[test]
    fn the_post_processing_runs_beside_the_live_receiver() {
        let (sig, from) = late_join_setup();
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &sig[from..]);
        let (mut waited, mut events) = (0, rx.take_events());
        while !events.iter().any(|e| matches!(e, StreamEvent::Done(_))) && waited < 600 {
            rx.feed(&vec![0.0; 4800]); // 100 ms of silence
            std::thread::sleep(std::time::Duration::from_millis(20));
            events.extend(rx.take_events());
            waited += 1;
        }
        assert!(events.iter().any(|e| matches!(e, StreamEvent::Post { .. })));
        let d = dones(events).into_iter().next().expect("a done without flush");
        assert!(d.result.as_ref().is_some_and(|r| r.symbols_received > 0) && !d.post.cancelled, "{:?}", d.post);
        assert!(!rx.post_processing());
    }

    /// Cancel: "done" at once with what there is, marked cancelled.
    #[test]
    fn a_cancelled_post_processing_reports_at_once() {
        let (sig, from) = late_join_setup();
        let mut rx = StreamReceiver::new(true, false, None);
        // up to the postamble's header: the late join starts the post-processing
        let (sig, mut i) = ([sig, vec![0.0; SR as usize]].concat(), from);
        while !rx.post_processing() && i < sig.len() {
            rx.feed(&sig[i..(i + 4800).min(sig.len())]);
            i += 4800;
        }
        assert!(rx.post_processing(), "no post-processing started");
        rx.cancel_post();
        assert!(!rx.post_processing());
        let d = dones(rx.take_events()).into_iter().next().expect("a done at once");
        assert!(d.post.cancelled, "{:?}", d.post);
    }

    /// Joining at the postamble (every data preamble missed): nothing is decoded live, so
    /// the post-processing is the whole reception and runs whatever is missing.
    #[test]
    fn a_late_join_is_post_processed() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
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
        let d = dones(rx.take_events()).into_iter().find(|d| d.result.is_some()).expect("a result");
        assert!(!d.post.declined && d.post.windows > 0, "{:?}", d.post);
        assert!(d.result.as_ref().unwrap().symbols_received > 0);
    }

    /// RX-33 (DESIGN E55): the first segment's preamble lost (zeroed), its data still
    /// there: the receiver joins at the second segment's header, and the look back decodes
    /// the first segment from the kept audio while the transmission goes on (its packets
    /// come with block -1, merge_from), so the result is the same as hearing it all.
    #[test]
    fn the_segments_before_the_first_header_heard_are_decoded() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..150_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (mut sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let mut all = StreamReceiver::new(true, false, None);
        feed_all(&mut all, &sig);
        all.flush();
        let events = all.take_events();
        let starts: Vec<i64> = events.iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) if !h.postamble => Some(*start),
            _ => None,
        }).collect();
        assert!(starts.len() >= 2, "{} data preambles", starts.len());
        let whole = dones(events).into_iter().find_map(|d| d.result).expect("a result").symbols_received;
        let a = starts[0] as usize;
        sig[a..a + (syncmod::preamble_seconds() * SR) as usize].fill(0.0);
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &sig);
        rx.flush();
        let events = rx.take_events();
        let back = events.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Packet { block: -1, .. }))).count();
        assert!(back > 0, "no packet from the look back");
        // how easily those decoded is not known, and not told as "easily"
        assert!(events.iter().all(|e| !matches!(e, StreamEvent::Rx(Event::Packet { block: -1, margin: Some(_), .. }))));
        let r = dones(events).into_iter().find_map(|d| d.result).expect("a result");
        assert!(r.ok(), "{} symbols, {whole} heard whole", r.symbols_received);
    }

    /// C3a (a timing check, run in release: cargo test --release -p phonon-core --lib
    /// -- --ignored ghost --nocapture): a segment whose preamble is lost (here: zeroed)
    /// is guessed ("ghost"); the feed that guesses it no longer waits for the previous
    /// segment's second pass (here given work by a 0.4 s dropout). Before C3a that wait
    /// was up to ~2 s on one feed (air-64qam, fades).
    #[test]
    #[ignore]
    fn ghost_segment_feed_does_not_wait() {
        let p = TxParams::new("air-16qam", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..400_000u32).map(|i| (i * 11 % 251) as u8).collect();
        let (mut sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let mut all = StreamReceiver::new(true, false, None);
        feed_all(&mut all, &sig);
        all.flush();
        let starts: Vec<i64> = all.take_events().iter().filter_map(|e| match e {
            StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) if !h.postamble => Some(*start),
            _ => None,
        }).collect();
        assert!(starts.len() >= 3, "{} data preambles", starts.len());
        let (a, b) = (starts[0] as usize, starts[1] as usize);
        let mid = (a + b) / 2;
        sig[mid..mid + (0.4 * SR) as usize].iter_mut().for_each(|v| *v = 0.0); // a dropout: work for the 2nd pass
        let pre = receiver::sync_samples(receiver::header_kind(&p.modem)) as usize;
        sig[b..b + pre].iter_mut().for_each(|v| *v = 0.0); // the second preamble lost
        let mut rx = StreamReceiver::new(true, false, None);
        let (mut longest, mut at) = (0.0f64, 0usize);
        for (i, piece) in sig.chunks(4800).chain(std::iter::once(&vec![0.0; 2 * SR as usize][..])).enumerate() {
            let t = std::time::Instant::now();
            rx.feed(piece);
            let dt = t.elapsed().as_secs_f64();
            if dt > longest {
                (longest, at) = (dt, i * 4800);
            }
        }
        rx.flush();
        let ok = dones(rx.take_events()).iter().any(|d| d.result.as_ref().is_some_and(|r| r.payload() == Some(&payload)));
        eprintln!("longest feed {longest:.3} s at {:.1} s (second preamble at {:.1} s); whole: {ok}",
                  at as f64 / SR, b as f64 / SR);
        assert!(ok, "not received whole");
        // (this PC, 2026-12-02: before C3a 0.95 s on the feed that guessed the ghost,
        // after 0.40 s elsewhere: a segment's ordinary end)
        assert!(longest < 0.7, "a feed took {longest:.3} s");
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

    /// RX-34 (DESIGN E57): a weak preamble (score below MIN_PREAMBLE_SCORE) counts when its
    /// header decodes: an fsk4 transmission whose every preamble is weak decodes in both
    /// receivers; a weak preamble with no header after it is not a preamble at all.
    #[test]
    fn a_weak_preamble_counts_only_with_its_header() {
        use crate::channel::{active_power, Channel, ChannelParams};
        use crate::receiver::{search_keeps, ReceiveError, MIN_PREAMBLE_SCORE};
        let p = TxParams::new("fsk4", None, None, None).unwrap();
        let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let payload: Vec<u8> = (0..600u32).map(|i| (i * 7 % 251) as u8).collect();
        let (sig, _) = transmit_objects(&[&payload], &raw, CODEC_WEBP, &p, 0, 0.3).unwrap();
        let pad = vec![0.0; SR as usize];
        let x = [pad.clone(), sig.clone(), pad.clone()].concat();
        let power = active_power(&x);
        let noisy = |x: &[f64], snr: f64, seed: u64| Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power,
                                                                                  seed, ..Default::default() }, x);
        let weak = |y: &[f64]| {
            let f = syncmod::find_all_preambles(y, WEAK_PREAMBLE_SCORE);
            !f.is_empty() && f.iter().all(|s| s.score < MIN_PREAMBLE_SCORE)
        };
        // the highest SNR (0.5 dB steps) where every preamble is weak
        let (snr, y) = (0..16).map(|i| -3.0 - 0.5 * i as f64).map(|snr| (snr, noisy(&x, snr, 3)))
            .find(|(_, y)| weak(y)).expect("an SNR with only weak preambles");
        let r = receiver::receive(&y, false, None).result
            .unwrap_or_else(|e| panic!("{snr} dB, batch: {e:?}"));
        assert_eq!(r.payload(), Some(&payload), "{snr} dB, batch");
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &y);
        rx.flush();
        assert!(dones(rx.take_events()).iter().any(|d| d.result.as_ref().is_some_and(|r| r.payload() == Some(&payload))),
                "{snr} dB, stream");
        // only the first preamble, nothing after it: found by the search, kept by neither receiver
        let pre = crate::signals::preamble(false).len();
        let start = SR as usize + (0.3 * SR) as usize;
        let mut lone = x.clone();
        lone[start + pre..].iter_mut().for_each(|v| *v = 0.0);
        let y = (1..40).map(|seed| noisy(&lone, snr, seed))
            .find(|y| syncmod::find_all_preambles(y, WEAK_PREAMBLE_SCORE).iter()
                .any(|s| s.score < MIN_PREAMBLE_SCORE && search_keeps(s.score, s.fast_header)))
            .expect("a weak preamble with a clear blip");
        assert!(matches!(receiver::receive(&y, true, None).result, Err(ReceiveError::NoPreamble)));
        let mut rx = StreamReceiver::new(true, false, None);
        feed_all(&mut rx, &y);
        rx.flush();
        assert!(!rx.take_events().iter().any(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))),
                "the stream receiver reported a header-less weak preamble");
    }
}
