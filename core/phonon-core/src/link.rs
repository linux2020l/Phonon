//! The two-way link (EXPERIMENT exp/two-way, a sketch: not in PROTOCOL, no app uses it; ROADMAP 1 "Half-duplex link").
//!
//! Two stations on one channel take turns: call -> answer -> data -> receipt "N missing" -> only those again. The
//! data are ordinary transmissions; the frames of the link itself ([`Frame`]) go in M-FSK short blocks (24 bytes,
//! fsk16: 1.4 s), whose record has two format bits and uses one value of four.
//!
//! **This file has no sound and no clock.** A [`Station`] is told what happened (a frame heard, data heard, a tap,
//! "your transmission has ended", "it is now t seconds") and says what to do ([`Do`]). So the same code runs in an
//! app and in a simulation of thousands of sessions (examples/link_sim.rs), and a fault found there is this file's.
//!
//! **Who may send, and when** (all the rest follows from these):
//! 1. A station sends only after a tap of its user (call, answer, send, end) or in reply to its partner.
//! 2. An exchange is one object and its receipts. Who starts it holds the only timer: a lost burst or a lost
//!    receipt is noticed by that side alone, which then asks ([`Frame::Ask`], 1.4 s) instead of sending data twice.
//!    The other side only replies.
//! 3. Between exchanges either side may start. The one that has just replied has the first word if it said so
//!    (`want` in the receipt), otherwise the sender goes on. Two starts at once do meet now and then: both hear
//!    nothing, both ask, the caller sooner.
//! 4. An answer goes out right after a call is heard, when the caller surely listens (a tap comes 5-20 s after the
//!    card appeared: sent at once, the answer met the next call and both were lost). The caller confirms it, with
//!    its data or with an answer of its own; until then the called one does not count the link as made.
//! 5. Every wait has an end: [`TRIES`] unanswered asks and the link is lost, with no further sending.
//! 6. Who hears chooses the speed ([`step_by_yield`]: the step that would have brought the most through its last
//!    blocks), who sends follows it, a step slower for every burst that brought nothing.
//! 7. What is missing is the fountain decoder's lack of rank, and what is whole is what the receiver says; the caller of
//!    [`Station::data`] must not count packets instead.

use std::collections::{BTreeMap, VecDeque};

use crate::channel::Rng;

pub const FRAME_BYTES: usize = crate::mfsk::RECORD_BYTES;
/// The short block's record format of the link's frames (byte 0 bits 7-6; 0 = a text).
pub const FRAME_FORMAT: u8 = 1;
/// Letters of a name: two names, the type and the session fill the record's 22 bytes.
pub const NAME_MAX: usize = 9;
/// Unanswered calls before the station gives up: about a minute, the partner's user has to see the card and tap.
pub const CALL_TRIES: u32 = 8;
/// The pause after a call, for the answer (its decoding, the frame, ours; and the turn), at the least: the partner
/// counts on it.
pub const LISTEN_S: f64 = 6.0;
/// Unanswered asks before the link is lost, at the least: it also takes longer than the partner's longest burst (two
/// bursts at once: the shorter one's sender asks a partner that is still sending and deaf).
pub const TRIES: u32 = 6;
/// Receipts one after another that bring nothing new, before the link is lost (frames pass, data do not).
pub const STALLS: u32 = 6;
/// Answers nobody confirmed before the one who was called gives up.
pub const ANSWER_TRIES: u32 = 3;
/// A card "NAME is calling" stays this long after the last call heard.
pub const RING_S: f64 = 30.0;
/// After this long with nothing said a new object begins with a new call ...
pub const IDLE_S: f64 = 120.0;
/// ... and this much later the link closes by itself, silently. Two limits, for the two sides close at slightly
/// different times: with one, an object begun in between went to a partner that was gone.
pub const CLOSE_S: f64 = 180.0;
/// An object with packets of another size begins anew at a faster step when finishing it takes this many times longer
/// (link_sim talk: with 1 the worst 10 % got worse, a channel that has just risen falls again; without the rule an object
/// begun in a fade at the slowest step stays there to its end).
const ANEW: f64 = 2.0;
/// Blocks whose SNR chooses the partner's step.
pub const SNRS: usize = 12;
/// Receipt: nothing of this object was heard.
pub const NOTHING: u16 = u16::MAX;

/// What the link sends besides data.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// `to` empty: anybody
    Call { session: u16, from: String, to: String },
    /// to a call, and the caller's confirmation of it. `step`: the ladder's step the partner may send at, by how it
    /// was heard
    Answer { session: u16, step: u8, want: bool },
    /// "what do you have of my object n?" (the receipt did not come)
    Ask { session: u16, n: u8 },
    /// `missing` packets of object n (0: it is whole, [`NOTHING`]: not heard; K less the fountain decoder's RANK, not
    /// less the packets received: a packet can be a sum of those already there); `step`: send at this one; `want`: the
    /// replier has something to send itself
    Receipt { session: u16, n: u8, missing: u16, step: u8, want: bool },
    Bye { session: u16 },
}

fn name_bytes(s: &str) -> Vec<u8> {
    let mut b = crate::mfsk::koi8u_encode(s).unwrap_or_default();
    b.truncate(NAME_MAX);
    b
}

impl Frame {
    pub fn session(&self) -> u16 {
        match *self {
            Frame::Call { session, .. } | Frame::Answer { session, .. } | Frame::Ask { session, .. }
            | Frame::Receipt { session, .. } | Frame::Bye { session } => session,
        }
    }

    /// Byte 0: format (2 bits), type (3), want (1), 0 (2); the session; the rest by the type; CRC-16 as a text
    /// record's.
    pub fn to_bytes(&self) -> [u8; FRAME_BYTES] {
        let (kind, want, rest) = match self {
            Frame::Call { from, to, .. } => {
                let mut b = name_bytes(from);
                b.resize(NAME_MAX, 0);
                b.extend(name_bytes(to));
                (0, false, b)
            }
            Frame::Answer { step, want, .. } => (1, *want, vec![*step]),
            Frame::Ask { n, .. } => (2, false, vec![*n]),
            Frame::Receipt { n, missing, step, want, .. } => {
                (3, *want, vec![*n, (missing >> 8) as u8, *missing as u8, *step])
            }
            Frame::Bye { .. } => (4, false, vec![]),
        };
        let mut r = [0u8; FRAME_BYTES];
        r[0] = FRAME_FORMAT << 6 | kind << 3 | (want as u8) << 2;
        r[1..3].copy_from_slice(&self.session().to_be_bytes());
        r[3..3 + rest.len()].copy_from_slice(&rest);
        let crc = crate::crc::crc16_ccitt(&r[..FRAME_BYTES - 2], 0xFFFF);
        r[FRAME_BYTES - 2..].copy_from_slice(&crc.to_be_bytes());
        r
    }

    /// None: not a frame of the link (a text, a wrong CRC, an unknown type).
    pub fn parse(r: &[u8]) -> Option<Frame> {
        if r.len() != FRAME_BYTES || r[0] >> 6 != FRAME_FORMAT {
            return None;
        }
        if u16::from_be_bytes([r[FRAME_BYTES - 2], r[FRAME_BYTES - 1]]) != crate::crc::crc16_ccitt(&r[..FRAME_BYTES - 2], 0xFFFF) {
            return None;
        }
        let name = |b: &[u8]| crate::mfsk::koi8u_decode(b.split(|&c| c == 0).next().unwrap_or_default());
        let (session, want) = (u16::from_be_bytes([r[1], r[2]]), r[0] >> 2 & 1 == 1);
        Some(match r[0] >> 3 & 7 {
            0 => Frame::Call { session, from: name(&r[3..3 + NAME_MAX]), to: name(&r[3 + NAME_MAX..3 + 2 * NAME_MAX]) },
            1 => Frame::Answer { session, step: r[3], want },
            2 => Frame::Ask { session, n: r[3] },
            3 => Frame::Receipt { session, n: r[3], missing: u16::from_be_bytes([r[4], r[5]]), step: r[6], want },
            4 => Frame::Bye { session },
            _ => return None,
        })
    }
}

/// One step of the ladder of modems, the slowest first.
#[derive(Debug, Clone)]
pub struct Step {
    pub modem: String,
    pub fec: String,
    /// the SNR it needs (3 kHz, average)
    pub need_db: f64,
    /// content bytes of a packet: packets of two sizes do not add up to one object
    pub symbol: usize,
    /// seconds of a transmission besides its blocks (preamble, header, postamble, silence)
    pub head_s: f64,
    pub block_s: f64,
    pub per_block: usize,
}

impl Step {
    pub fn seconds(&self, packets: usize) -> f64 {
        self.head_s + packets.div_ceil(self.per_block) as f64 * self.block_s
    }
}

/// The step for a signal heard at `snr_db`, with `margin_db` in hand: the fastest that fits, else the slowest.
pub fn step_for(ladder: &[Step], snr_db: f64, margin_db: f64) -> u8 {
    ladder.iter().rposition(|s| s.need_db + margin_db <= snr_db).unwrap_or(0) as u8
}

/// The step that brings the most, by the SNRs of the partner's last blocks: its speed times the share of those blocks
/// it would have come through. With receipts a lost block costs its own time only, so a step that loses a third and is
/// twice as fast is the better one (a one-way transmission must stay below its repair).
pub fn step_by_yield(ladder: &[Step], snrs: impl Iterator<Item = f64> + Clone, slack_db: f64) -> u8 {
    let brings = |s: &Step| snrs.clone().filter(|&v| v >= s.need_db + slack_db).count() as f64 * (s.per_block * s.symbol) as f64 / s.block_s;
    // (the first of equals: with nothing coming through at any step, the slowest)
    let mut best = (0, brings(&ladder[0]));
    for (i, s) in ladder.iter().enumerate().skip(1) { if brings(s) > best.1 { best = (i, brings(s)); } }
    best.0 as u8
}

#[derive(Debug, Clone)]
pub struct Config {
    pub ladder: Vec<Step>,
    /// silence after the partner's end before ours: PTT, VOX tail, the partner's own turn
    pub turn_s: f64,
    /// a frame on air
    pub frame_s: f64,
    /// from a frame's end until the receiver has told it (measured, link_audio latency: 1.6 s for fsk16's short block,
    /// for its detector compares with ~2 s of sound; data are told before their postamble ends)
    pub decode_s: f64,
    /// the longest burst of data before a receipt
    pub burst_s: f64,
    /// packets sent over those missing, as a share of them (any packet replaces any). Whole blocks go out, so there are
    /// nearly always the 2-4 more that repair packets need (random sums over GF(2): with e over the missing the object
    /// still lacks something once in 2^e); a minimum of 1-6 on top changed nothing (link_sim talk)
    pub extra: f64,
    /// dB in hand when a step is chosen by one frame's SNR; half of it by the blocks' of the data
    pub margin_db: f64,
}

impl Config {
    /// How long after our end the reply may still come.
    pub fn reply_s(&self) -> f64 {
        2.0 * self.decode_s + self.turn_s + self.frame_s + 0.5
    }
}

/// What the station wants done. After Send and Data comes [`Station::sent`].
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Send(Frame),
    /// `packets` new packets of our object `n` (bytes long) at the ladder's step
    Data { n: u8, bytes: usize, packets: usize, step: u8 },
    Tell(Tell),
}

/// What the user is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Tell {
    Ringing(String),
    Linked,
    NoAnswer,
    /// our object n is whole at the partner's: its receipt said so
    Delivered(u8),
    /// the partner's object n is whole here
    Received(u8),
    /// the partner does not answer any more
    Lost,
    /// the partner said Bye, or the link closed after CLOSE_S
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Calling,
    Ringing,
    /// linked, no exchange of ours open
    Linked,
    /// our object is on its way: the timer is ours
    Sending,
}

struct Out {
    n: u8,
    bytes: usize,
    /// packets still wanted by the last receipt; None: nothing sent yet, or nothing heard
    missing: Option<usize>,
    /// fixed by the first burst: packets of one size only
    symbol: Option<usize>,
    /// send data at the next tick (else: ask)
    burst: bool,
}

pub struct Station {
    pub name: String,
    pub state: State,
    cfg: Config,
    rng: Rng,
    session: u16,
    to: String,
    /// this session was called by us
    caller: bool,
    /// the partner was heard after our answer: it knows of the link
    sure: bool,
    /// when the last call was heard
    call_at: f64,
    /// when the link was last used: something of the partner heard, something sent
    used: f64,
    tries: u32,
    stalls: u32,
    /// when the partner was last heard
    heard_at: f64,
    /// when the state's own act is due; infinite: none
    timer: f64,
    on_air: bool,
    /// the partner is being heard: nothing is sent before this
    busy: f64,
    reply: Option<(f64, Frame)>,
    /// the partner said it has something to send: it starts first
    partner_first: bool,
    queue: VecDeque<usize>,
    out: Option<Out>,
    next_n: u8,
    /// the partner's objects of this session: packets missing
    heard: BTreeMap<u8, usize>,
    /// the SNR of its last blocks (SNRS at most)
    snrs: VecDeque<f64>,
    /// the step the partner told us to send at, and the one we tell it
    send_step: u8,
    tell_step: u8,
}

impl Station {
    pub fn new(name: &str, cfg: Config, seed: u64) -> Station {
        Station { name: name.into(), state: State::Idle, cfg, rng: Rng::new(seed), session: 0, to: String::new(), caller: false, sure: false, call_at: 0.0, used: 0.0, tries: 0, stalls: 0, heard_at: 0.0,
                  timer: f64::INFINITY, on_air: false, busy: 0.0, reply: None, partner_first: false, queue: VecDeque::new(), out: None, next_n: 0,
                  heard: BTreeMap::new(), snrs: VecDeque::new(), send_step: 0, tell_step: 0 }
    }

    /// The next moment `tick` has something to do.
    pub fn due(&self) -> f64 {
        if self.on_air { return f64::INFINITY; }
        // (a reply owed goes before anything of our own: the partner is waiting for it)
        self.reply.as_ref().map_or(self.timer, |r| r.0).max(self.busy)
    }

    // ---- the user's taps

    pub fn call(&mut self, now: f64, to: &str) {
        if self.state != State::Idle { return; }
        let session = (self.rng.next_u64() >> 40) as u16;
        self.open(session, true);
        (self.state, self.to, self.timer) = (State::Calling, to.into(), now);
    }

    pub fn answer(&mut self, now: f64) {
        if self.state != State::Ringing { return; }
        self.state = State::Linked;
        // still in the pause after the call: at once; else after the next call, and if none comes anyway
        let period = self.pause() + 4.0 * self.cfg.frame_s;
        let at_once = now + self.cfg.frame_s + 2.0 * self.cfg.decode_s < self.call_at + self.pause();
        self.timer = if at_once { now } else { (self.call_at + period + 1.0).max(now) };
    }

    pub fn ignore(&mut self) {
        if self.state == State::Ringing { self.close(); }
    }

    /// An object to send when its turn comes; before a link it waits for one.
    pub fn send(&mut self, now: f64, bytes: usize) {
        self.queue.push_back(bytes);
        if self.state == State::Linked && self.sure && self.reply.is_none() && !self.on_air {
            if now > self.used + IDLE_S {
                let to = std::mem::take(&mut self.to);
                self.close();
                return self.call(now, &to);
            }
            // (a random start: both users may tap at the same moment)
            self.timer = now + self.cfg.turn_s * (1.0 + self.rng.uniform());
        }
    }

    pub fn end(&mut self, now: f64) {
        if matches!(self.state, State::Linked | State::Sending) {
            let bye = Frame::Bye { session: self.session };
            self.close();
            self.reply = Some((now, bye));
        } else {
            self.close();
        }
    }

    // ---- what is heard

    /// A transmission is being heard and lasts until about `until`.
    pub fn busy(&mut self, until: f64) {
        self.busy = self.busy.max(until);
    }

    /// A frame of the link, heard at `snr_db`.
    pub fn frame(&mut self, now: f64, f: &Frame, snr_db: f64) -> Vec<Do> {
        if let Frame::Call { session, from, to } = f {
            return self.called(now, *session, from, to, snr_db);
        }
        if self.state == State::Idle || self.state == State::Ringing || f.session() != self.session { return vec![]; }
        // (its data say more than a frame of 1.4 s)
        if self.snrs.is_empty() { self.tell_step = step_for(&self.cfg.ladder, snr_db, self.cfg.margin_db); }
        (self.used, self.heard_at, self.tries, self.partner_first) = (now, now, 0, false);
        let mut out = self.surely(now);
        match *f {
            Frame::Answer { step, want, .. } => {
                (self.send_step, self.partner_first) = (step, want);
                if self.caller && self.state != State::Sending {
                    self.state = State::Linked;
                    self.timer = self.next_start(now, want);
                    // our data confirm it, if they go out now; else a frame does
                    if want || self.queue.is_empty() { self.reply = Some((now + self.cfg.turn_s, self.answer_frame())); }
                } else if self.state == State::Linked {
                    self.timer = self.next_start(now, want && self.queue.is_empty());
                }
            }
            Frame::Ask { n, .. } => {
                let missing = self.heard.get(&n).map_or(NOTHING, |&m| m.min(NOTHING as usize - 1) as u16);
                self.owe(now, n, missing);
            }
            Frame::Receipt { n, missing, step, want, .. } => out.extend(self.receipt(now, n, missing, step, want)),
            Frame::Bye { .. } => {
                self.close();
                out.push(Do::Tell(Tell::Ended));
            }
            Frame::Call { .. } => unreachable!("above"),
        }
        out
    }

    /// The partner is heard in this session: the link is made.
    fn surely(&mut self, now: f64) -> Vec<Do> {
        if self.sure { return vec![]; }
        (self.sure, self.tries, self.timer) = (true, 0, now + CLOSE_S);
        vec![Do::Tell(Tell::Linked)]
    }

    /// The partner's last object is not whole yet.
    fn partner_open(&self) -> bool {
        self.heard.last_key_value().is_some_and(|(_, &m)| m > 0)
    }

    /// The caller's pause after a call.
    fn pause(&self) -> f64 {
        LISTEN_S + self.cfg.turn_s
    }

    /// The end of a burst of the partner's object `n`: `missing` packets still, the SNR of every block of it.
    pub fn data(&mut self, now: f64, n: u8, missing: usize, snrs_db: &[f64]) -> Vec<Do> {
        if !matches!(self.state, State::Linked | State::Sending) { return vec![]; }
        (self.used, self.heard_at, self.tries, self.partner_first) = (now, now, 0, false);
        let mut out = self.surely(now);
        let before = self.heard.insert(n, missing);
        self.snrs.extend(snrs_db);
        while self.snrs.len() > SNRS { self.snrs.pop_front(); }
        self.tell_step = step_by_yield(&self.cfg.ladder, self.snrs.iter().copied(), self.cfg.margin_db / 2.0);
        self.owe(now, n, missing.min(NOTHING as usize - 1) as u16);
        if missing == 0 && before != Some(0) { out.push(Do::Tell(Tell::Received(n))); }
        out
    }

    /// Our transmission has ended.
    pub fn sent(&mut self, now: f64) {
        (self.on_air, self.used) = (false, now);
        self.timer = match self.state {
            // (random by 3 calls' length: two callers at once must not meet again every time)
            State::Calling => now + self.pause() + 3.0 * self.rng.uniform() * self.cfg.frame_s,
            // (longer than the caller's pause: it calls again if it did not hear us)
            State::Linked if !self.sure => now + self.pause() + self.cfg.frame_s + self.wait(),
            State::Sending if self.out.as_ref().is_some_and(|o| !o.burst) => now + self.wait(),
            // both have an object open: we have just told the partner what it lacks, so it goes on now, we after it
            State::Sending if self.partner_open() => now + 2.0 * self.cfg.reply_s(),
            State::Sending => now,
            // the first word is ours, or the partner goes on: then we start only when it does not
            State::Linked if self.queue.is_empty() => now + CLOSE_S,
            // the partner's object is not whole yet: it goes on first, we wait for it to end or to vanish
            State::Linked if self.partner_open() => now + 3.0 * self.cfg.reply_s(),
            State::Linked if self.partner_first => now + self.cfg.reply_s(),
            State::Linked => now + self.cfg.turn_s,
            // (a Bye may still be going out when the next call comes: the card's own time stays)
            State::Idle | State::Ringing => self.timer,
        };
    }

    /// Time goes on: call it at [`Station::due`].
    pub fn tick(&mut self, now: f64) -> Vec<Do> {
        if now < self.due() { return vec![]; }
        if let Some((_, f)) = self.reply.take() { return self.put(f); }
        match self.state {
            State::Calling if self.tries < CALL_TRIES => {
                self.tries += 1;
                self.put(Frame::Call { session: self.session, from: self.name.clone(), to: self.to.clone() })
            }
            State::Calling => self.give_up(Tell::NoAnswer),
            State::Ringing => self.give_up(Tell::Ended),
            State::Linked if !self.sure && self.tries < ANSWER_TRIES => {
                self.tries += 1;
                let f = self.answer_frame();
                self.put(f)
            }
            State::Linked if !self.sure => self.give_up(Tell::Lost),
            State::Linked => match self.queue.pop_front() {
                Some(bytes) => {
                    self.out = Some(Out { n: self.next_n, bytes, missing: None, symbol: None, burst: true });
                    self.next_n = self.next_n.wrapping_add(1);
                    (self.state, self.tries, self.stalls, self.heard_at) = (State::Sending, 0, 0, now);
                    self.burst()
                }
                None => self.give_up(Tell::Ended),
            },
            State::Sending if self.out.as_ref().is_some_and(|o| o.burst) => self.burst(),
            State::Sending if self.tries < TRIES || now < self.heard_at + self.cfg.burst_s + self.cfg.reply_s() => {
                self.tries += 1;
                let n = self.out.as_ref().expect("Sending has an object").n;
                self.put(Frame::Ask { session: self.session, n })
            }
            State::Sending => self.give_up(Tell::Lost),
            State::Idle => {
                self.timer = f64::INFINITY;
                vec![]
            }
        }
    }

    // ---- inside

    fn open(&mut self, session: u16, caller: bool) {
        (self.caller, self.sure) = (caller, false);
        (self.session, self.tries, self.next_n, self.out, self.reply) = (session, 0, 0, None, None);
        self.heard.clear();
        self.snrs.clear();
        (self.send_step, self.tell_step) = (0, 0);
    }

    /// Objects waiting are kept for the next link; the one on its way goes back to the front.
    fn close(&mut self) {
        if let Some(o) = self.out.take() { self.queue.push_front(o.bytes); }
        (self.state, self.timer, self.reply) = (State::Idle, f64::INFINITY, None);
    }

    fn give_up(&mut self, why: Tell) -> Vec<Do> {
        self.close();
        vec![Do::Tell(why)]
    }

    fn put(&mut self, f: Frame) -> Vec<Do> {
        self.on_air = true;
        vec![Do::Send(f)]
    }

    /// Until we ask again: longer with every try, and a frame longer for the one who was called: when both ask at
    /// once, the caller's next ask is heard (chance alone let two stations miss each other ten times running).
    fn wait(&mut self) -> f64 {
        let second = if self.caller { 0.0 } else { self.cfg.frame_s + 2.0 * self.cfg.decode_s };
        self.cfg.reply_s() * (1.0 + 0.2 * self.tries as f64) + second + self.rng.uniform() * self.cfg.frame_s
    }

    /// When our next object may start: at once, or after the partner had time to begin.
    fn next_start(&self, now: f64, partner_first: bool) -> f64 {
        let first = if partner_first { self.cfg.reply_s() } else { self.cfg.turn_s };
        now + if self.queue.is_empty() { CLOSE_S } else { first }
    }

    fn answer_frame(&self) -> Frame {
        Frame::Answer { session: self.session, step: self.tell_step, want: !self.queue.is_empty() }
    }

    fn owe(&mut self, now: f64, n: u8, missing: u16) {
        let f = Frame::Receipt { session: self.session, n, missing, step: self.tell_step, want: !self.queue.is_empty() };
        self.reply = Some((now + self.cfg.turn_s, f));
    }

    fn called(&mut self, now: f64, session: u16, from: &str, to: &str, snr_db: f64) -> Vec<Do> {
        if !to.is_empty() && to != self.name { return vec![]; }
        let step = step_for(&self.cfg.ladder, snr_db, self.cfg.margin_db);
        self.call_at = now;
        // the step to send at until the partner tells one: it hears us about as we hear it, a step less to be safe
        let guess = step.saturating_sub(1);
        match self.state {
            State::Idle => {
                self.open(session, false);
                (self.state, self.to, self.timer, self.tell_step) = (State::Ringing, from.into(), now + RING_S, step);
                self.send_step = guess;
                vec![Do::Tell(Tell::Ringing(from.into()))]
            }
            State::Ringing if session == self.session => {
                self.timer = now + RING_S;
                vec![]
            }
            // it waits for our answer, or did not hear it
            State::Linked if session == self.session => {
                self.reply = Some((now + self.cfg.turn_s, self.answer_frame()));
                vec![]
            }
            // both call each other, both users have said yes: the smaller session number is the link's. Without that
            // rule two calls sent within a second each took the other's session, and neither link was made
            State::Calling if from == self.to && session < self.session => {
                self.open(session, false);
                (self.state, self.timer, self.tell_step, self.send_step) = (State::Linked, f64::INFINITY, step, guess);
                self.reply = Some((now + self.cfg.turn_s, self.answer_frame()));
                vec![]
            }
            // our partner lost the link, we did not notice yet: its user calls again, ours has already said yes to it
            State::Linked | State::Sending if from == self.to => {
                self.close();
                self.open(session, false);
                (self.state, self.timer, self.tell_step, self.send_step) = (State::Linked, f64::INFINITY, step, guess);
                self.reply = Some((now + self.cfg.turn_s, self.answer_frame()));
                vec![]
            }
            _ => vec![],
        }
    }

    fn receipt(&mut self, now: f64, n: u8, missing: u16, step: u8, want: bool) -> Vec<Do> {
        self.send_step = step;
        let Some(o) = self.out.as_mut().filter(|o| o.n == n) else { return vec![] };
        if missing == 0 {
            self.out = None;
            (self.state, self.tries) = (State::Linked, 0);
            self.timer = self.next_start(now, want);
            return vec![Do::Tell(Tell::Delivered(n))];
        }
        let left = (missing != NOTHING).then_some(missing as usize);
        if left.is_some() && left != o.missing { self.stalls = 0; } else { self.stalls += 1; }
        (o.missing, o.burst) = (left, true);
        if self.stalls > STALLS { return self.give_up(Tell::Lost); }
        self.timer = now + self.cfg.turn_s;
        vec![]
    }

    /// The next packets of our object: those missing and a few more, whole blocks, at most burst_s of them.
    fn burst(&mut self) -> Vec<Do> {
        let o = self.out.as_mut().expect("Sending has an object");
        // (a burst that brought nothing was perhaps not heard at all, and then the partner's advice is an old one: a step
        // slower for every such burst)
        let top = (self.send_step as usize).min(self.cfg.ladder.len() - 1).saturating_sub(self.stalls as usize);
        let fits = |i: &usize| o.symbol.is_none_or(|s| s == self.cfg.ladder[*i].symbol);
        let packets = |missing: usize| missing + (missing as f64 * self.cfg.extra).ceil() as usize;
        // the step told, or the nearest slower one with this object's packets; is there none (the channel got worse
        // than their code allows), the slowest with them, and after two bursts for nothing the step told
        let go_on = (0..=top).rev().find(fits).or_else(|| (self.stalls < 2).then(|| (0..self.cfg.ladder.len()).find(fits)).flatten()).unwrap_or(top);
        // packets of another size do not add to those there: the object anew at the step told when nothing is there, or
        // when the rest takes ANEW times longer than all of it there (the channel got much better)
        let (rest, anew) = (&self.cfg.ladder[go_on], &self.cfg.ladder[top]);
        let step = match o.missing {
            Some(m) if rest.seconds(packets(m)) <= ANEW * anew.seconds(packets(o.bytes.div_ceil(anew.symbol))) => go_on,
            _ => top,
        };
        let s = &self.cfg.ladder[step];
        if o.symbol.is_some_and(|old| old != s.symbol) { (o.missing, self.stalls) = (None, 0); }
        o.symbol = Some(s.symbol);
        let wanted = packets(o.missing.unwrap_or(o.bytes.div_ceil(s.symbol)));
        let most = (((self.cfg.burst_s - s.head_s) / s.block_s).floor() as usize).max(1);
        o.burst = false;
        self.on_air = true;
        vec![Do::Data { n: o.n, bytes: o.bytes, packets: wanted.div_ceil(s.per_block).min(most) * s.per_block, step: step as u8 }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        let step = |modem: &str, need_db, block_s, symbol| Step { modem: modem.into(), fec: "ldpc12".into(), need_db, symbol, head_s: 3.0, block_s, per_block: 8 };
        Config { ladder: vec![step("slow", -2.0, 12.0, 120), step("middle", 1.0, 6.0, 120), step("fast", 9.0, 3.0, 163)],
                 turn_s: 0.5, frame_s: 1.4, decode_s: 0.5, burst_s: 30.0, extra: 0.1, margin_db: 2.0 }
    }

    /// Two linked stations, A the caller.
    fn linked() -> (Station, Station, f64) {
        let (mut a, mut b) = (Station::new("Оля", cfg(), 1), Station::new("Ivan", cfg(), 2));
        a.call(0.0, "Ivan");
        let Do::Send(call) = a.tick(0.0).remove(0) else { panic!() };
        assert_eq!(b.frame(1.4, &call, 5.0), [Do::Tell(Tell::Ringing("Оля".into()))]);
        a.sent(1.4);
        assert_eq!(b.tick(7.0), []);
        // the tap comes late in the pause after the call: the answer waits for the next call
        b.answer(7.0);
        assert_eq!(b.tick(7.0), []);
        let t = a.due();
        assert!((7.9..12.2).contains(&t), "{t}");
        assert_eq!(a.tick(t), [Do::Send(call.clone())]);
        a.sent(t + 1.4);
        assert_eq!(b.frame(t + 1.4, &call, 5.0), []);
        let Do::Send(answer) = b.tick(b.due()).remove(0) else { panic!() };
        b.sent(t + 3.3);
        assert_eq!(a.frame(t + 3.3, &answer, 5.0), [Do::Tell(Tell::Linked)]);
        let Do::Send(confirmed) = a.tick(a.due()).remove(0) else { panic!() };
        a.sent(t + 5.2);
        assert_eq!(b.frame(t + 5.2, &confirmed, 5.0), [Do::Tell(Tell::Linked)]);
        assert_eq!((a.state, b.state), (State::Linked, State::Linked));
        assert_eq!((a.reply.is_none(), b.reply.is_none()), (true, true), "nobody confirms a confirmation");
        (a, b, t + 5.2)
    }

    #[test]
    fn frames_go_there_and_back() {
        for f in [Frame::Call { session: 0xBEEF, from: "Оля".into(), to: "Ivan-1234".into() }, Frame::Call { session: 1, from: "a".into(), to: String::new() },
                  Frame::Answer { session: 7, step: 3, want: true }, Frame::Ask { session: 7, n: 255 },
                  Frame::Receipt { session: 7, n: 2, missing: 513, step: 1, want: false }, Frame::Bye { session: 65535 }] {
            let b = f.to_bytes();
            assert_eq!(Frame::parse(&b), Some(f));
            // today's receivers: "a newer format", not a text
            assert_eq!(crate::mfsk::parse_record(&b), Some(crate::mfsk::Record::Newer(FRAME_FORMAT)));
            let mut bad = b;
            bad[5] ^= 1;
            assert_eq!(Frame::parse(&bad), None);
        }
        assert_eq!(Frame::parse(&crate::mfsk::build_record("hello").unwrap()), None);
    }

    #[test]
    fn an_object_goes_in_bursts_until_nothing_is_missing() {
        let (mut a, mut b, t) = linked();
        a.send(t, 2400); // 20 packets of 120 bytes
        let t = a.due();
        // step 1 was told in the answer (5 dB less 2 in hand): 20 + 2 packets in 3 blocks of 8 fit into 30 s
        assert_eq!(a.tick(t), [Do::Data { n: 0, bytes: 2400, packets: 24, step: 1 }]);
        assert_eq!(a.due(), f64::INFINITY, "nothing is due while it sends");
        a.sent(t + 21.0);
        assert_eq!(b.data(t + 21.0, 0, 5, &[5.0, 0.0, -1.0]), []);
        let Do::Send(r) = b.tick(b.due()).remove(0) else { panic!() };
        assert_eq!(r, Frame::Receipt { session: a.session, n: 0, missing: 5, step: 0, want: false }, "the middle step would bring one block of three at twice the speed");
        assert_eq!(a.frame(t + 23.0, &r, 12.0), []);
        assert_eq!(a.tick(a.due()), [Do::Data { n: 0, bytes: 2400, packets: 8, step: 0 }]);
        assert_eq!(b.data(t + 40.0, 0, 0, &[12.0]), [Do::Tell(Tell::Received(0))]);
        assert_eq!(b.data(t + 40.0, 0, 0, &[12.0]), [], "told once");
        let Frame::Receipt { session, n, missing, step, .. } = r else { panic!() };
        let _ = (missing, step);
        assert_eq!(a.frame(t + 42.0, &Frame::Receipt { session, n, missing: 0, step: 2, want: false }, 12.0), [Do::Tell(Tell::Delivered(0))]);
        assert_eq!(a.state, State::Linked);
    }

    #[test]
    fn an_objects_packets_keep_their_size() {
        let (mut a, _, t) = linked();
        a.send(t, 6000);
        a.tick(a.due());
        a.sent(t + 30.0);
        // "fast" has packets of another size: the best of the same size goes on
        a.frame(t + 32.0, &Frame::Receipt { session: a.session, n: 0, missing: 30, step: 2, want: false }, 20.0);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { step: 1, .. }]));
    }

    #[test]
    fn a_partner_gone_ends_it_soon_and_for_good() {
        let (mut a, _, t) = linked();
        a.send(t, 2400);
        let (mut now, mut sent, mut told) = (a.due(), 0, vec![]);
        while a.due().is_finite() {
            now = a.due();
            for d in a.tick(now) {
                match d {
                    Do::Tell(x) => told.push(x),
                    _ => { sent += 1; now += 2.0; a.sent(now); }
                }
            }
        }
        assert_eq!((told, a.state), (vec![Tell::Lost], State::Idle));
        assert!((1 + TRIES as usize..12).contains(&sent), "{sent}");
        assert!(now - t < 120.0, "{now}");
        // and a call nobody answers
        a.call(now, "Ivan");
        let mut calls = 0;
        while a.due().is_finite() {
            let t = a.due();
            for d in a.tick(t) { if let Do::Send(_) = d { calls += 1; a.sent(t + 1.4); } }
        }
        assert_eq!((calls, a.state), (CALL_TRIES, State::Idle));
    }

    #[test]
    fn nothing_is_sent_without_a_tap() {
        let mut b = Station::new("Ivan", cfg(), 3);
        let call = Frame::Call { session: 9, from: "x".into(), to: "Ivan".into() };
        b.frame(0.0, &call, 10.0);
        for f in [Frame::Ask { session: 9, n: 0 }, Frame::Answer { session: 9, step: 0, want: false }, Frame::Bye { session: 9 }] { b.frame(1.0, &f, 10.0); }
        b.data(2.0, 0, 3, &[10.0]);
        assert_eq!(b.tick(b.due()), [Do::Tell(Tell::Ended)], "the card goes out by itself");
        // a call to somebody else, and another session's frames in a link
        assert_eq!(b.frame(50.0, &Frame::Call { session: 9, from: "x".into(), to: "Petro".into() }, 10.0), []);
        let (mut a, _, t) = linked();
        a.frame(t, &Frame::Ask { session: a.session ^ 1, n: 0 }, 10.0);
        assert!(a.reply.is_none());
    }
}
