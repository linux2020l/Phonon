//! The two-way link (docs/LINK.md, experimental; ROADMAP 1 "Half-duplex link").
//!
//! Two stations on one channel take turns: call -> answer -> data -> receipt "N missing" -> only those again. The
//! data are ordinary transmissions; the frames of the link itself ([`Frame`]) go in M-FSK short blocks (24 bytes,
//! fsk16: 1.4 s), whose record has two format bits and uses one value of four.
//!
//! **This file has no sound and no clock.** A [`Station`] is told what happened (a frame heard, data heard, a tap,
//! "your transmission has ended", "it is now t seconds") and says what to do ([`Do`]). So the same code runs in an
//! app and in a simulation of thousands of sessions (examples/link_sim.rs), and a fault found there is this file's.
//! What the receiver's events mean for it: link_ear.rs.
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
//!    A goodbye that meets the partner's sending waits for its end, and a receipt still owed says goodbye itself; a
//!    partner that goes on all the same is told again, [`GOODBYES`] times. A goodbye is answered by one: then both are done;
//!    without that it is said again [`GOODBYE_AGAIN`] times, and the link is over all the same. Before there is a link (a call given up)
//!    one goodbye is enough, and only a partner that goes on is told again.
//! 5. Every wait has an end: [`TRIES`] unanswered asks and the link is lost, with no further sending.
//! 6. Who hears chooses the speed ([`step_by_yield`]: the step that would have brought the most through its last
//!    blocks), who sends follows it, a step slower for every burst that brought nothing.
//! 7. Through the air a frame goes in one of two kinds ([`Way`]): an exchange begins in the first, the short one (where
//!    the partner is heard only in the other, two of three begin in that); a frame left unanswered is said once more in the first kind, then by turns in the two, and so is a receipt or an
//!    answer the partner asks for again; a reply to a frame goes in the kind that frame was heard in.
//! 8. What is missing is the fountain decoder's lack of rank ([`Lack`]), and what is whole is what the receiver says; the
//!    caller of [`Station::data`] must not count packets instead.
//! 9. Receipts name an object by its content's id (packet::make_image_id), the one its packets carry: the receiver keeps
//!    unfinished objects by it, so one that was broken off goes on in the next session from where it stopped (its sender
//!    asks first). And they say the size of the packets they count: packets of two sizes do not add up.

use std::collections::{BTreeMap, VecDeque};

use crate::channel::Rng;
use crate::mfsk::Block;

pub const FRAME_BYTES: usize = crate::mfsk::RECORD_BYTES;
/// The short block's record format of the link's frames (byte 0 bits 7-6; 0 = a text).
pub const FRAME_FORMAT: u8 = 1;
/// What both apps must have alike for a link (docs/LINK.md 3-8): the frames, the ladders (a step is told by its number), the
/// contents, the pause after a call. One more with every change of these, 1-7. It goes in the call and the answer: a
/// partner with another one is told so, instead of a link that breaks somewhere later (run 52). It grows with published releases
/// only (the author, 2026-12-30): 1 is v0.7.0's, 2 the next one's, with all that the builds between them (their 2-5) had tried.
pub const LINK_VERSION: u8 = 2;
/// How our station behaves (docs/LINK.md 9-11): not on air, any two of one LINK_VERSION understand each other. One more with
/// every change of that, 0 again with a new LINK_VERSION; a line in docs/VERSIONS.md for each.
pub const LINK_REVISION: u8 = 3;

/// "LINK-2.0", beside TX and RX.
pub fn version() -> String {
    format!("LINK-{LINK_VERSION}.{LINK_REVISION}")
}
/// Letters of a name: two names, the type and the session fill the record's 22 bytes.
pub const NAME_MAX: usize = 9;
/// Calls the station says by itself, each in the next kind of frame, until the partner's device says that it rings; then it is silent
/// and its user may call again (DECISIONS J27). By radio one: nothing goes out there without a hand.
pub const CALL_TRIES: u32 = 3;
/// Whoever is called as "anybody" rings after a random part of this: several devices may have heard the call.
const RING_SPREAD_S: f64 = 3.0;
/// The caller waits so much longer than the card there stays.
const CALL_LONGER_S: f64 = 15.0;
/// Between two calls by chance up to so many frames: two callers at once must not meet again every time.
const CALL_RANDOM: f64 = 3.0;
/// Unanswered asks before the link is lost, at the least: it also takes longer than the partner's longest burst (two
/// bursts at once: the shorter one's sender asks a partner that is still sending and deaf).
pub const TRIES: u32 = 6;
/// Receipts one after another that bring nothing new, before the link is lost (frames pass, data do not).
pub const STALLS: u32 = 6;
/// Bursts in a row that may bring nothing new without being a failure of their step.
const DULL: u32 = 3;
/// All the packets of a burst say nothing new once in 2^(packets x missing): rarer than once in 2^this, and the step has failed.
const DULL_BITS: usize = 8;
/// Between our receipt and our own unanswered object right after it.
const AGAIN_S: f64 = 0.3;
/// A partner that goes on after our user's goodbye is told again so many times.
pub const GOODBYES: u32 = 3;
/// A goodbye that no goodbye answered is said again so many times; then the link is over without one.
pub const GOODBYE_AGAIN: u32 = 2;
/// Answers nobody confirmed before the one who was called gives up. (Since the caller is silent after "it rings", no call of its brings
/// another chance: with 3 there were 3 % fewer messages delivered, link_sim stress.)
pub const ANSWER_TRIES: u32 = 5;
/// A card "NAME is calling" stays this long after the last call heard: the caller is silent meanwhile.
pub const RING_S: f64 = 120.0;
/// After this long with nothing heard of the partner what is known of the channel is old: a new object is asked for first
/// (is the partner there, and at what step), and the choice of speed begins anew.
pub const IDLE_S: f64 = 120.0;
/// Silence does not end a link (the author, 2026-12-26): after so much of it a frame asks whether the partner is there ...
pub const CHECK_S: f64 = 600.0;
/// ... the one who was called that much later, so that one of the two asks ...
const CHECK_LATER_S: f64 = 30.0;
/// ... so many times without a reply, then the link is lost: CHECKS_AT_ONCE one after another, in both kinds of frame, the others
/// CHECK_GAP_S apart (somebody stands between, a door is shut) ...
pub const CHECK_TRIES: u32 = 7;
const CHECKS_AT_ONCE: u32 = 3;
const CHECK_GAP_S: f64 = 60.0;
/// ... for the object of this number. Nobody needs to have it: "nothing" is a reply too, so every LINK-1 understands it.
pub const CHECK_ID: u16 = 0;
/// By radio nothing goes out unattended: there the link closes by itself after this long, silently.
pub const CLOSE_S: f64 = 900.0;
/// ... and what its users can choose instead, by the code on air (the call, the answer): the shorter of the two stations' holds. Infinite: never; by
/// radio, where nothing asks whether the partner is there, an hour then.
pub const CLOSES_S: [f64; 5] = [300.0, 900.0, 1800.0, 3600.0, f64::INFINITY];
pub const CLOSES_USUAL: u8 = 1;
/// ... and this much before that a new object begins with a new call: the two sides close at slightly different times, and an
/// object begun in between went to a partner that was gone.
const CLOSING_S: f64 = 60.0;
/// An object with packets of another size begins anew at a faster step when finishing it takes this many times longer
/// (link_sim talk: with 1 the worst 10 % got worse, a channel that has just risen falls again; without the rule an object
/// begun in a fade at the slowest step stays there to its end).
const ANEW: f64 = 2.0;
/// A step that lost most of a burst is not told again for so many bursts (one that lost a single block: for the next one
/// only; run 56 sent a picture of 27 kB at half the speed because a text of one block was lost before it).
const FAILED_BURSTS: u32 = 4;
/// ... and one that nothing came of amid a movement, for twice as many each time in a row, so many times: a phone swung all the time
/// lost every fifth burst to the same try (link_sim room).
const FALLS: u32 = 4;
/// Our receipt was not heard when the partner's silence began so long before its end (its ask says how long). All the logs up to run 66:
/// 21 of 4.4 s and more, one of 1.0 (whole seconds, and two clocks), and with 1.0 that one was answered by room-fsk64 for nothing.
const UNHEARD_S: f64 = 2.5;
/// A frame's SNR in a room reads 10-13 dB where the data's is 23 (its own echo is in it): the first step of the whole band, by such a frame
/// alone, is told this much sooner (air-qpsk from 9.9 dB on), unless the frame says that the phone moves. Of 31 bursts of air-qpsk after a
/// frame of 10 dB and more 27 came nearly whole (the logs up to run 66).
const SOONER_DB: f64 = 5.0;
/// The steps meant: the band costs them more than this ([`Step::band_db`]).
const WIDE_DB: f64 = 8.0;
/// Exchanges in a row begun in the second kind of frame, until the first, four times as short, is tried again.
const HOPS: u32 = 2;
/// ... or until the blocks are heard so much better than then.
const BETTER_DB: f64 = 4.0;
/// Seconds of the first burst at the two slowest steps after a faster one was lost; the next ones are longer by as much each, up to
/// `burst_s`: whoever walked soon stands (run 63: 43 s of room-qpsk-x3 went on at 16 dB), and who walks on pays for few more receipts.
const FELL_BURST_S: f64 = 15.0;

/// A step that lost most of a burst.
#[derive(Debug, Clone, Copy)]
struct Failed {
    step: usize,
    /// for so many bursts more it is not told
    left: u32,
    /// the SNR its blocks were heard at
    at_db: f64,
}
/// Blocks whose SNR chooses the partner's step.
pub const SNRS: usize = 12;
/// After so many blocks in a row without a loss at a step the next one is told, though the SNR is up to TRIAL_DB short of
/// it: the thresholds are of white noise, and the SNR told of a burst scatters by more (run 59: 17.9 of a 64QAM burst, 22.5
/// of the 16QAM one after it). Only when the rest would gain by it at least what a try for nothing costs, and only one such
/// try a session unless the SNR rises: without these two 40 kB took 113 s for 95 where 256QAM was 1 dB too far (link_audio).
const CLEAN_BLOCKS: usize = SNRS;
const TRIAL_DB: f64 = 3.0;
/// ... of a phone that moves, by the frames' SNR.
const TRIAL_MOVES_DB: f64 = 2.0;
/// A few words in one block go at a sturdier step than the one told when that takes at most this much longer.
const SURE_S: f64 = 2.0;
/// Words through the air to a partner that hears well go at this step of the ladder (air-qpsk), however few they are and however much
/// more it could take: 0.4 s of sound in place of a frame's 2.0, and 5 dB or more in hand (the author, 2026-12-29; DECISIONS J18).
const WORDS_STEP: usize = 4;
/// An SNR so near the most that a modem lets be told says "at least this" of the channel.
const CEILING_DB: f64 = 3.0;
/// The pauses a station can tell of (seconds, [`Config::turn_s`]): 4 bits on air, the last for all that is longer.
pub const PAUSES_S: [f64; 10] = [0.2, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 7.0, 10.0];
/// Receipt: nothing of this object was heard.
pub const NOTHING: u16 = u16::MAX;

/// What the link sends besides data.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// `to` empty: anybody; `kind`: the ladder ([`Config::ladders`]) of the whole session, 0-15; `pause`: how long the
    /// sender takes before it transmits (PAUSES_S): a VOX tone. Both then keep the longer of the two
    /// `closes`: by [`CLOSES_S`]
    /// `last`: the caller says no other by itself, so an answer can come at any moment (by radio always)
    Call { session: u16, kind: u8, pause: u8, closes: u8, last: bool, from: String, to: String },
    /// "I have heard the call, my user is being told": the device's own word, if its user lets it (Config::rings), never by radio
    Rings { session: u16, from: String },
    /// to a call, and the caller's confirmation of it. `step`: the ladder's step the partner may send at, by how it
    /// was heard; `from`: who answers (a call may be to anybody)
    Answer { session: u16, step: u8, pause: u8, closes: u8, want: bool, from: String },
    /// "what do you have of my object?" (the receipt did not come, or it was begun in an earlier session). `silent`: the
    /// asker has heard nothing of the partner for so many seconds (255: or more), by which the partner knows whether it was
    /// its receipt that was lost, or the data
    Ask { session: u16, id: u16, silent: u8 },
    /// `missing` packets of `symbol` bytes of the object (0: it is whole, [`NOTHING`]: not heard; K less the fountain
    /// decoder's RANK, not less the packets received: a packet can be a sum of those already there); `step`: send at
    /// this one; `want`: the replier has something to send itself; `last`: and goodbye, as [`Frame::Bye`]
    Receipt { session: u16, id: u16, missing: u16, symbol: u8, step: u8, moves: Moves, want: bool, last: bool,
        /// a short text of the replier follows in the same transmission
        more: bool, map: PacketMap },
    Bye { session: u16 },
    /// One piece of a short text (run 50: a text of a few words took 4.9 s of OFDM, 1.8 s of it data): TEXT_LETTERS
    /// letters of KOI8-U; `n`: the text's number, its object is [`text_id`]; `part` 0..TEXT_PARTS, `last`: the text's last;
    /// `more`: another piece follows in this transmission (pieces that were lost go again without the others)
    Text { session: u16, n: u8, part: u8, last: bool, more: bool, letters: Vec<u8> },
    /// a call to `to`, or an answer, of an app with another [`LINK_VERSION`]: its names are all that is read of it
    Other { session: u16, version: u8, call: bool, from: String, to: String },
}

/// How a frame is sent. By radio in fsk16. Through the air in the robust QPSK, which an echo does not hurt (run 53: receipts
/// 26 dB over the noise were lost in an echo the data passed; run 55: 22 of 22 heard, fsk16 0 of 3 from across a room), and
/// where that is not heard, in a hopping short block, which passes a walk too: of 16 tones, 2.5 s, and where that is not heard
/// either (the longest echoes, a weak signal), of 64 tones, 5.5 s (DESIGN E90).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    #[default]
    Fsk,
    Qpsk,
    Hop16,
    Hop64,
}

/// What a station without a link receives: everything, a call among it; or calls alone, in every kind of link or in this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Waits {
    #[default]
    Everything,
    Calls,
    CallsBy(u8),
}

/// How the channel moves, by what our receiver heard last (a receipt says it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Moves {
    #[default]
    Unknown,
    Still,
    Slowly,
    Fast,
}

impl Moves {
    fn of(code: u8) -> Moves {
        [Moves::Unknown, Moves::Still, Moves::Slowly, Moves::Fast][code as usize & 3]
    }
}

impl Way {
    /// Its mode and block (mfsk.rs, slow.rs).
    pub fn block(self, ultra: bool) -> (u32, Block) {
        match (self, ultra) { (Way::Fsk, _) => (4, Block::Short), (Way::Qpsk, false) => (105, Block::Short), (Way::Qpsk, true) => (115, Block::Short), (Way::Hop16, _) => (4, Block::RoomShort), (Way::Hop64, _) => (6, Block::RoomShort) }
    }

    /// ... of its receipt "all of it is here" ([`Frame::receipt`]); `four`: QPSK's of 0.72 s, not of 0.9.
    pub fn receipt_block(self, ultra: bool, four: bool) -> (u32, Block) {
        match self { Way::Fsk => (4, Block::Receipt), Way::Qpsk => (if ultra { 116 } else { 106 } + four as u32, Block::Receipt), Way::Hop16 => (4, Block::RoomReceipt), Way::Hop64 => (6, Block::RoomReceipt) }
    }

    /// ... and back. None: no frame's.
    pub fn of(sf: u32, b: Block) -> Option<Way> {
        match (sf, b) { (4, Block::Short) => Some(Way::Fsk), (105 | 115, Block::Short) => Some(Way::Qpsk), (4, Block::RoomShort) => Some(Way::Hop16), (6, Block::RoomShort) => Some(Way::Hop64),
                          (4, Block::Receipt) => Some(Way::Fsk), (106 | 107 | 116 | 117, Block::Receipt) => Some(Way::Qpsk), (4, Block::RoomReceipt) => Some(Way::Hop16), (6, Block::RoomReceipt) => Some(Way::Hop64), _ => None }
    }

    /// Seconds of a frame's block.
    pub fn block_s(self, ultra: bool) -> f64 {
        let (sf, b) = self.block(ultra);
        crate::mfsk::block_samples(sf, b) as f64 / 48000.0
    }

    /// How much later than the others' its frame's end is told ([`HOP_LATE_S`]).
    pub fn late_s(self) -> f64 {
        if self == Way::Hop64 { HOP_LATE_S } else { 0.0 }
    }

    /// How much longer its frame is than the ordinary one ([`Config::frame_s`]).
    fn longer_s(self) -> f64 {
        if matches!(self, Way::Hop16 | Way::Hop64) { self.block_s(false) - Way::Fsk.block_s(false) } else { 0.0 }
    }

    /// The modem's name for people.
    pub fn modem(self, ultra: bool) -> &'static str {
        match (self, ultra) { (Way::Fsk, false) => "fsk16", (Way::Fsk, true) => "ultra-room-fsk16", (Way::Qpsk, false) => "room-qpsk-x7", (Way::Qpsk, true) => "ultra-qpsk-x7",
                                      (Way::Hop16, false) => "room-fsk16", (Way::Hop16, true) => "ultra-room-fsk16", (Way::Hop64, false) => "room-fsk64", (Way::Hop64, true) => "ultra-room-fsk64" }
    }

    /// The SNR told of a frame as fsk16's of the same transmitter would be: at the same peak the robust QPSK's mean is lower
    /// (3.0 / 5.3 dB), its estimate has an error of its own (0.8 / 0.5), and it says no more than 10.55 / 10.1 dB, the noise
    /// the transmitter makes by cutting the peaks (measured with none else; by the frame's content 0.3 dB more or less).
    pub fn on_frames_scale(self, told_db: f64, ultra: bool) -> f64 {
        match (self, ultra) { (Way::Fsk | Way::Hop16 | Way::Hop64, _) => told_db, (Way::Qpsk, false) => channel_db(told_db, 10.55, SEEN_OVER_DB) + 3.8, (Way::Qpsk, true) => channel_db(told_db, 10.1, SEEN_OVER_DB) + 5.8 }
    }

}

/// Letters of a text in one frame, and the most frames of a text (2 bits on air).
pub const TEXT_LETTERS: usize = 18;
pub const TEXT_PARTS: usize = 4;

/// A short text's object in receipts: its number under a byte of its own.
pub fn text_id(n: u8) -> u16 {
    0xFE00 | n as u16
}

/// The frames of a text, in at most `most` of them. None: longer, or with a letter KOI8-U has not.
pub fn text_frames(session: u16, n: u8, text: &str, most: usize) -> Option<Vec<Frame>> {
    let b = crate::mfsk::koi8u_encode(text)?;
    if b.is_empty() || b.contains(&0) || b.len() > TEXT_LETTERS * most.min(TEXT_PARTS) { return None; }
    let parts = b.chunks(TEXT_LETTERS);
    let last = parts.len() - 1;
    Some(parts.enumerate().map(|(i, c)| Frame::Text { session, n, part: i as u8, last: i == last, more: i < last, letters: c.to_vec() }).collect())
}

/// ... only those the partner lacks: `here`: a bit for each part it has, the first the highest. All, when that leaves none.
pub fn text_frames_lacked(frames: Vec<Frame>, here: u8) -> Vec<Frame> {
    let lacked = |f: &Frame| matches!(f, Frame::Text { part, .. } if here & (0x80 >> part) == 0);
    if !frames.iter().any(lacked) { return frames; }
    let mut v: Vec<Frame> = frames.into_iter().filter(lacked).collect();
    if let Some(Frame::Text { more, .. }) = v.last_mut() { *more = false; }
    v
}

/// Between two messages that go together, in one text or one object with one receipt: the next has the next number.
const NEXT_TEXT: char = '\u{5}';

/// Messages with their numbers, the first's known to the partner otherwise (its frame says it); a number left out is an empty one.
pub fn join_texts(texts: &[(u8, String)]) -> String {
    let mut s = String::new();
    for (i, (n, words)) in texts.iter().enumerate() {
        if i > 0 { s.extend(std::iter::repeat_n(NEXT_TEXT, n.wrapping_sub(texts[i - 1].0) as usize)); }
        s.extend(words.chars().filter(|&c| c != NEXT_TEXT));
    }
    s
}

/// ... and back.
pub fn split_texts(first: u8, s: &str) -> Vec<(u8, String)> {
    s.split(NEXT_TEXT).enumerate().take(256).filter(|(_, w)| !w.is_empty()).map(|(i, w)| (first.wrapping_add(i as u8), w.to_string())).collect()
}

/// The words of an object of messages, too long for frames: before them the first one's number, 2 letters of 6 bits as in [`marked`].
pub fn texts_object(texts: &[(u8, String)]) -> String {
    let n = texts.first().map_or(0, |t| t.0);
    [NEXT_TEXT, char::from(b'0' + (n >> 6)), char::from(b'0' + (n & 63))].iter().collect::<String>() + &join_texts(texts)
}

/// ... and back. None: another text.
pub fn texts_of_object(s: &str) -> Option<Vec<(u8, String)>> {
    let rest = s.strip_prefix(NEXT_TEXT)?;
    let b = rest.as_bytes();
    let digit = |i: usize| b.get(i).and_then(|c| c.checked_sub(b'0')).filter(|&d| d < 64);
    let (high, low) = (digit(0).filter(|&d| d < 4)?, digit(1)?);
    Some(split_texts(high << 6 | low, &rest[2..]))
}

/// An object's text for people: its messages, a line each.
pub fn texts_shown(s: &str) -> String {
    texts_of_object(s).map_or_else(|| s.to_string(), |v| v.into_iter().map(|t| t.1).collect::<Vec<_>>().join("\n"))
}

/// What a text, or a picture's caption, says of an earlier message, in MARK_LETTERS letters before its words: a control
/// letter (1-4) and three of 6 bits each ('0' and on, the high ones first): 1 bit "the message is the writer's own", 1 bit 0,
/// 16 bits its object. No frame of its own: a reply of a few words still fits one frame, and receipts and repeats are a text's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// these words answer it
    Reply = 1,
    /// these words are instead of its own
    Edit = 2,
    /// it is taken away (no words)
    Delete = 3,
    /// the rest of that object will not come: its sender's user has stopped it (no words)
    Cancel = 4,
    /// (5 stands between messages)
    /// that object of the writer's comes later than the words after it: its place among them is here. "p1920x1080", "f"
    Soon = 6,
    /// the whole talk before this is taken away (no words, no object)
    Clear = 7,
    /// a question to the station, not to its user: "signal"
    Ask = 8,
    /// ... and its answer: [`Station::report`]
    Tell = 14,
}
pub const MARK_LETTERS: usize = 4;

/// `words` with a mark of the message whose object is `re`; `own`: the writer's, not the reader's.
pub fn marked(mark: Mark, re: u16, own: bool, words: &str) -> String {
    let v = (own as u32) << 17 | re as u32;
    let digit = |i: u32| char::from(b'0' + (v >> (6 * i) & 63) as u8);
    [mark as u8 as char, digit(2), digit(1), digit(0)].iter().collect::<String>() + words
}

/// ... and back: the mark, the object, is it the writer's own; the words. None: a text without one.
pub fn unmark(text: &str) -> (Option<(Mark, u16, bool)>, &str) {
    let b = text.as_bytes();
    let mark = match b.first() { Some(1) => Mark::Reply, Some(2) => Mark::Edit, Some(3) => Mark::Delete, Some(4) => Mark::Cancel, Some(6) => Mark::Soon, Some(7) => Mark::Clear, Some(8) => Mark::Ask, Some(14) => Mark::Tell, _ => return (None, text) };
    if b.len() < MARK_LETTERS || !b[1..MARK_LETTERS].iter().all(|c| (b'0'..b'0' + 64).contains(c)) { return (None, text); }
    let v = b[1..MARK_LETTERS].iter().fold(0u32, |v, c| v << 6 | (c - b'0') as u32);
    (Some((mark, v as u16, v >> 17 == 1)), &text[MARK_LETTERS..])
}

/// What a receiver lacks of an object: packets of `symbol` bytes. missing 0: it is whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lack {
    pub missing: usize,
    pub symbol: usize,
    /// which of its packets are here ([`packet_map`]); NO_MAP: not told
    pub map: PacketMap,
}

impl Lack {
    pub fn of(missing: usize, symbol: usize) -> Lack {
        Lack { missing, symbol, map: NO_MAP }
    }
}

/// Bytes a receipt has to spare: which parts of the object the partner has, for the sender's eyes (the author, run 56).
pub const MAP_BYTES: usize = 13;
pub type PacketMap = [u8; MAP_BYTES];
pub const NO_MAP: PacketMap = [0; MAP_BYTES];

/// The cells of a map of `k` packets.
pub fn map_cells(k: usize) -> usize {
    k.min(8 * MAP_BYTES)
}

/// Cell c of n stands for the packets c * k / n .. (c + 1) * k / n and is set (bit 7 of byte 0 first) when all of them are
/// here. The repair packets have no place in it: `missing` counts them too, so it can say less than the map lacks.
pub fn packet_map(k: usize, here: impl Fn(usize) -> bool) -> PacketMap {
    let (n, mut m) = (map_cells(k), NO_MAP);
    for c in 0..n {
        if (c * k / n..(c + 1) * k / n).all(&here) { m[c / 8] |= 0x80 >> (c % 8); }
    }
    m
}

/// Packets to send once more at the beginning of the next burst: of the first `head` source packets of `k`, those sent before
/// `next` that the partner's `map` lacks; and how many of them it may have all the same (a cell of a large object is several
/// packets). A picture shows nothing without them, and the fountain code brings them only with the very last packet (run 60).
pub fn first_again(map: &PacketMap, k: usize, next: usize, head: usize) -> (Vec<usize>, usize) {
    if *map == NO_MAP || k == 0 { return (vec![], 0); }
    let (n, mut again, mut spare) = (map_cells(k), vec![], 0);
    for c in (0..n).filter(|c| map[c / 8] & (0x80 >> (c % 8)) == 0) {
        let (from, to) = (c * k / n, (c + 1) * k / n);
        let here = from..to.min(head).min(next);
        if to - from > 1 { spare += here.len(); }
        again.extend(here);
    }
    (again, spare)
}

/// All source packets sent before `next` that the partner lacks (`missing` = its receipt's count), and how many of these it
/// has all the same. None: the map says too little, more than a tenth of them for nothing (a cell of a large object is several
/// packets), or nothing was lost. Where the map names every packet and repair packets have come too, fewer are missing than the map
/// lacks: any `missing` of them do.
pub fn lost_again(map: &PacketMap, k: usize, next: usize, missing: usize) -> Option<(Vec<usize>, usize)> {
    let (mut all, _) = first_again(map, k, next, k);
    let lost = missing.saturating_sub(k.saturating_sub(next));
    if map_cells(k) == k { all.truncate(lost); }
    let had = all.len().saturating_sub(lost);
    (!all.is_empty() && had <= lost / 10).then_some((all, had))
}

/// A name as a frame carries it: KOI8-U, NAME_MAX letters at most, one it has not: "?" (never an empty name for a
/// name that was given: empty means anybody).
fn name_bytes(s: &str) -> Vec<u8> {
    s.trim().chars().take(NAME_MAX).map(|c| crate::mfsk::koi8u_encode(&c.to_string()).and_then(|b| b.first().copied()).unwrap_or(b'?')).collect()
}

/// The code of a pause: the shortest of PAUSES_S that is not shorter.
fn pause_code(s: f64) -> u8 {
    PAUSES_S.iter().position(|&p| p >= s - 1e-9).unwrap_or(PAUSES_S.len() - 1) as u8
}

fn pause_s(code: u8) -> f64 {
    PAUSES_S[(code as usize).min(PAUSES_S.len() - 1)]
}

/// A name as the partner will see it.
pub fn name_on_air(s: &str) -> String {
    crate::mfsk::koi8u_decode(&name_bytes(s))
}

fn same_name(a: &str, b: &str) -> bool {
    name_on_air(a).to_lowercase() == name_on_air(b).to_lowercase()
}

impl Frame {
    pub fn session(&self) -> u16 {
        match *self {
            Frame::Call { session, .. } | Frame::Answer { session, .. } | Frame::Ask { session, .. }
            | Frame::Receipt { session, .. } | Frame::Rings { session, .. } | Frame::Bye { session } | Frame::Text { session, .. } | Frame::Other { session, .. } => session,
        }
    }

    /// The six bytes of a receipt that says "all of it is here" and nothing more, for the short block; None: any other frame.
    pub fn receipt(&self) -> Option<[u8; 6]> {
        let Frame::Receipt { session, id, missing: 0, step, moves, want, last, more: false, .. } = *self else { return None };
        let ([a, b], [c, d]) = (session.to_be_bytes(), id.to_be_bytes());
        Some([a, b, c, d, (moves as u8) << 4 | step & 15, (want as u8) << 7 | (last as u8) << 6])
    }

    /// ... and back. None: bits that must be 0 are not.
    pub fn of_receipt(r: [u8; 6]) -> Option<Frame> {
        if r[4] >> 6 != 0 || r[5] & 0x3F != 0 { return None; }
        Some(Frame::Receipt { session: u16::from_be_bytes([r[0], r[1]]), id: u16::from_be_bytes([r[2], r[3]]), missing: 0, symbol: 0, step: r[4] & 15, moves: Moves::of(r[4] >> 4),
                              want: r[5] >> 7 == 1, last: r[5] >> 6 & 1 == 1, more: false, map: NO_MAP })
    }

    /// For a log: without the names (they are personal).
    pub fn words(&self) -> String {
        match self {
            Frame::Call { session, kind, pause, last, to, .. } => format!("call {session:04x} kind {kind} pause {} s to {}{}", pause_s(*pause), if to.is_empty() { "anybody" } else { "a name" }, if *last { ", the last" } else { "" }),
            Frame::Rings { session, .. } => format!("rings {session:04x}"),
            Frame::Answer { session, step, pause, want, .. } => format!("answer {session:04x} step {step} pause {} s{}", pause_s(*pause), if *want { " want" } else { "" }),
            Frame::Ask { id: CHECK_ID, silent, .. } => format!("check, {silent} s after your last"),
            Frame::Ask { id, silent, .. } => format!("ask {id:04x}, {silent} s after your last"),
            Frame::Receipt { id, missing, symbol, step, moves, want, last, .. } => format!("receipt {id:04x} missing {} of {symbol} B step {step}{}{}{}",
                if *missing == NOTHING { "all".into() } else { missing.to_string() },
                match moves { Moves::Unknown => "", Moves::Still => " still", Moves::Slowly => " moving", Moves::Fast => " moving fast" }, if *want { " want" } else { "" }, if *last { " goodbye" } else { "" }),
            Frame::Bye { .. } => "goodbye".into(),
            Frame::Other { version, call, .. } => format!("{} of another version of the app ({version}, ours {LINK_VERSION})", if *call { "a call" } else { "an answer" }),
            Frame::Text { n, part, last, letters, .. } => format!("text {:04x} part {}{}, {} letters", text_id(*n), part + 1, if *last { "" } else { ", not the last" }, letters.len()),
        }
    }

    /// Byte 0: format (2 bits), type (3), want (1), last (1), 0 (1) (a text: more (1), part (2); a call: LINK_VERSION (3), an
    /// answer has it in byte 13); the session; the rest by the type; CRC-16 as a text
    /// record's.
    pub fn to_bytes(&self) -> [u8; FRAME_BYTES] {
        let (kind, want, rest) = match self {
            Frame::Call { kind, pause, closes, last, from, to, .. } => {
                let kind = (*kind).min(KIND_ULTRA);
                let kind = if *last && kind != KIND_RADIO { kind + 2 } else { kind };
                let mut b = vec![kind + 5 * (*closes).min(CLOSES_S.len() as u8 - 1) + 25 * (*pause).min(PAUSES_S.len() as u8 - 1)];
                b.extend(name_bytes(from));
                b.resize(1 + NAME_MAX, 0);
                b.extend(name_bytes(to));
                (0, false, b)
            }
            Frame::Answer { step, pause, closes, want, from, .. } => {
                let mut b = [vec![pause << 4 | step & 15], name_bytes(from)].concat();
                b.resize(1 + NAME_MAX, 0);
                b.extend([LINK_VERSION, *closes]);
                (1, *want, b)
            }
            Frame::Ask { id, silent, .. } => (2, false, [&id.to_be_bytes()[..], &[*silent]].concat()),
            Frame::Receipt { id, missing, symbol, step, moves, want, map, .. } => {
                (3, *want, [&id.to_be_bytes()[..], &missing.to_be_bytes()[..], &[*symbol, (*moves as u8) << 4 | step & 15], &map[..]].concat())
            }
            Frame::Bye { .. } => (4, false, vec![]),
            Frame::Rings { from, .. } => (7, false, name_bytes(from)),
            Frame::Text { n, last, more, letters, .. } => (5 + *last as u8, *more, [&[*n], &letters[..letters.len().min(TEXT_LETTERS)]].concat()),
            Frame::Other { .. } => unreachable!("only heard"),
        };
        let last = matches!(self, Frame::Receipt { last: true, .. });
        let part = match self { Frame::Text { part, .. } => part & 3, Frame::Receipt { more, .. } => *more as u8, _ => 0 };
        let version = if kind == 0 { LINK_VERSION } else { 0 };
        let mut r = [0u8; FRAME_BYTES];
        r[0] = FRAME_FORMAT << 6 | kind << 3 | (want as u8) << 2 | (last as u8) << 1 | part | version;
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
        let name = |at: usize| crate::mfsk::koi8u_decode(r[at..at + NAME_MAX].split(|&c| c == 0).next().unwrap_or_default());
        let two = |at: usize| u16::from_be_bytes([r[at], r[at + 1]]);
        let (session, want) = (two(1), r[0] >> 2 & 1 == 1);
        Some(match r[0] >> 3 & 7 {
            0 if r[0] & 7 != LINK_VERSION => Frame::Other { session, version: r[0] & 7, call: true, from: name(4), to: name(4 + NAME_MAX) },
            1 if r[13] != LINK_VERSION => Frame::Other { session, version: r[13], call: false, from: name(4), to: String::new() },
            0 => Frame::Call { session, kind: if r[3] % 5 > KIND_ULTRA { r[3] % 5 - 2 } else { r[3] % 5 }, pause: r[3] / 25, closes: r[3] / 5 % 5, last: r[3] % 5 == KIND_RADIO || r[3] % 5 > KIND_ULTRA, from: name(4), to: name(4 + NAME_MAX) },
            1 => Frame::Answer { session, step: r[3] & 15, pause: r[3] >> 4, closes: r[14].min(CLOSES_S.len() as u8 - 1), want, from: name(4) },
            2 => Frame::Ask { session, id: two(3), silent: r[5] },
            3 => Frame::Receipt { session, id: two(3), missing: two(5), symbol: r[7], step: r[8] & 15, moves: Moves::of(r[8] >> 4), want, last: r[0] >> 1 & 1 == 1, more: r[0] & 1 == 1, map: r[9..9 + MAP_BYTES].try_into().expect("13 bytes") },
            4 => Frame::Bye { session },
            7 => Frame::Rings { session, from: name(3) },
            k @ (5 | 6) => Frame::Text { session, n: r[3], part: r[0] & 3, last: k == 6, more: want, letters: r[4..4 + TEXT_LETTERS].split(|&c| c == 0).next().unwrap_or_default().to_vec() },
            _ => return None,
        })
    }
}

/// One step of the ladder of modems, the slowest first.
#[derive(Debug, Clone)]
pub struct Step {
    pub modem: String,
    pub fec: String,
    /// the SNR it needs (3 kHz), said as a FRAME of the same transmitter would be heard ([`Step::level_db`]): one scale
    /// for all the steps and the frames
    pub need_db: f64,
    /// the power of its data against a frame's (dB): both go out at the same peak, and OFDM's mean is lower
    pub level_db: f64,
    /// the receiver tells a block's SNR in its modem's own band; in 3 kHz it is this much higher
    pub band_db: f64,
    /// ... and tells no more than this, however good the channel: the noise the transmitter makes itself by cutting the
    /// peaks. Run 51: a phone 30-50 dB over the noise was told 10.7 of room-qpsk's 10.8, the step above asked for 11, and
    /// a picture took four minutes at the slow one
    pub best_db: f64,
    /// content bytes of a packet: packets of two sizes do not add up to one object
    pub symbol: usize,
    /// seconds of a transmission besides its blocks (preamble, header, postamble, silence)
    pub head_s: f64,
    pub block_s: f64,
    pub per_block: usize,
    /// the shallower blocks a few packets may go in instead of a whole one, the shallowest first (narrow: a block of
    /// bpsk is 12 s)
    pub shallow: Vec<usize>,
    /// a burst of an object of more than one packet has at least this many: M-FSK's first three blocks together say what
    /// kind of content it is (mfsk::Description), and without it nothing is shown
    pub least: usize,
    /// only for a phone that moves ([`rungs`])
    pub moves: bool,
}

impl Step {
    /// `modem` as the transmitter sends it; `threshold_db`: the SNR of its own signal it needs.
    pub fn of(modem: &str, fec: &str, threshold_db: f64, level_db: f64) -> Step {
        let p = crate::tx::TxParams::new(modem, Some(fec), crate::tx::link_depth(modem), None).expect("a modem and its code");
        let block_s = p.block_samples() as f64 / 48000.0;
        Step { modem: modem.into(), fec: fec.into(), need_db: threshold_db - level_db, level_db, band_db: 0.0, best_db: f64::INFINITY, symbol: p.symbol_size(), head_s: p.airtime_for_blocks(1, true) - block_s,
               block_s, per_block: p.depth, shallow: if modem == "air-qpsk" { vec![] } else { p.link_depths() }, least: if crate::mfsk::is_mfsk(modem) { 3 } else { 1 }, moves: false }
    }

    /// A block's SNR as the receiver tells it, on the frames' scale: the transmitter's own noise taken off, as far as it can
    /// be told from the channel's.
    pub fn on_frames_scale(&self, told_db: f64) -> f64 {
        channel_db(told_db, self.best_db, SEEN_OVER_DB) + self.band_db - self.level_db
    }

    /// The most its blocks can tell on the frames' scale.
    fn ceiling_db(&self) -> f64 {
        self.on_frames_scale(self.best_db)
    }

    /// Of `packets` ([`Step::whole`]).
    pub fn seconds(&self, packets: usize) -> f64 {
        self.head_s + self.block_s * packets as f64 / self.per_block as f64
    }

    /// So many packets take so long that a step not tried yet is tried by a burst of `short_s` first.
    fn is_long(&self, packets: usize, short_s: f64) -> bool {
        self.seconds(packets) > 3.0 * short_s
    }

    /// The blocks of a burst of `burst_s`; with TAIL_S more when that is all of `packets`.
    fn at_most(&self, burst_s: f64, packets: usize) -> usize {
        let of = |s: f64| (((s - self.head_s) / self.block_s).floor() as usize).max(1);
        let all = packets.div_ceil(self.per_block);
        if all <= of(burst_s + TAIL_S) { all.max(of(burst_s)) } else { of(burst_s) }
    }

    /// Content bytes a second while its blocks sound.
    pub fn speed(&self) -> f64 {
        (self.per_block * self.symbol) as f64 / self.block_s
    }

    /// What goes on air for `wanted` packets: whole blocks, or one shallower block for a few.
    pub fn whole(&self, wanted: usize) -> usize {
        self.shallow.iter().copied().find(|&d| d >= wanted).unwrap_or(wanted.div_ceil(self.per_block).max(1) * self.per_block)
    }
}

/// The ladders a session can use, by the call's `kind`: through a radio (narrow), through the air (room, air), through the air
/// in the ultrasonic band. One
/// code for all of a ladder, so its packets add up; under it M-FSK's long blocks (packets of their own size), for the
/// frames pass deeper than the slowest OFDM's data: fsk16 by radio, room-fsk64 through the air (the author, after run 55:
/// "fsk16 does not fit a room at all"), and there room-qpsk-x3 with the same packets over it, eight times as fast. (modem, threshold: SNR in 3 kHz where 10 % of the codewords are lost,
/// plain noise, measured with this code; the level of its data against a frame's; [`Step::band_db`], [`Step::best_db`]:
/// link_audio levels).
pub fn ladders() -> Vec<Vec<Step>> {
    let of = |l: &[Row], moves| l.iter().map(|&(m, db, level, band_db, best_db)| Step { band_db, best_db, moves, ..Step::of(m, "ldpc12", db, level) }).collect::<Vec<_>>();
    vec![of(&RADIO, false), [of(&AIR, false), of(&AIR_MOVES, true), of(&AIR_DENSE, false)].concat(), of(&ULTRA, false)]
}

/// The steps of a ladder to choose among, by their numbers, the slowest first: for a phone that moves its own two over the two at
/// the bottom, which pass a hand's movement as they are; else all but those.
fn rungs(ladder: &[Step], moves: bool) -> Vec<usize> {
    (0..ladder.len()).filter(|&i| i <= 1 || ladder[i].moves == moves).collect()
}
/// ... and the kinds their frames go in ([`Config::ways`]).
pub fn ways() -> Vec<[Way; 3]> {
    vec![[Way::Fsk; 3], [Way::Qpsk, Way::Hop16, Way::Hop64], [Way::Qpsk, Way::Hop16, Way::Hop64]]
}
pub const KIND_RADIO: u8 = 0;
pub const KIND_AIR: u8 = 1;
/// As through the air, and not heard by people (17-19.5 kHz): the same frames and steps in the ultrasonic band.
pub const KIND_ULTRA: u8 = 2;
/// The receiver tells of the ultrasonic band up to so much later (tone_track.rs: it follows the movement first). Most frames come
/// at once (stream_mfsk.rs `early`; DECISIONS J32), but not a weak one, so the waits count on this.
const ULTRA_LATE_S: f64 = 1.15;
/// The short room block (room-fsk64, ultra-room-fsk64) is told up to so much later than the other frames (run 64: 0.1 .. 2.0 s
/// after its end, DECODE_S counts 0.7 of them).
pub const HOP_LATE_S: f64 = 1.4;
/// A receiver this much behind the sound (it waits for the computer) says nothing: what waits may be the partner speaking.
pub const BEHIND_S: f64 = 0.5;
pub fn late_s(kind: u8) -> f64 {
    if kind == KIND_ULTRA { ULTRA_LATE_S } else { 0.0 }
}
type Row = (&'static str, f64, f64, f64, f64);
const RADIO: [Row; 7] = [("fsk16", -6.6, 0.0, 0.0, f64::INFINITY), ("narrow-bpsk", -2.4, -2.9, 0.0, 12.3), ("narrow-qpsk", 0.6, -2.9, 0.0, 12.6), ("narrow-16qam", 5.4, -5.3, 0.0, 21.7),
                         ("narrow-64qam", 10.3, -5.4, 0.0, 21.8), ("narrow-256qam", 14.6, -6.2, 0.0, 25.6), ("narrow-1024qam", 22.5, -7.5, 0.0, 40.0)];
const AIR: [Row; 8] = [("room-fsk64", -12.0, 0.0, 0.0, f64::INFINITY), ("room-qpsk-x3", -1.0, -3.0, 0.8, 10.65), ("room-bpsk", 2.5, -2.8, 4.4, 10.8), ("room-qpsk", 5.8, -2.9, 4.4, 10.8), ("air-qpsk", 10.7, -2.2, 9.0, 13.3),
                       ("air-16qam", 15.4, -4.2, 10.4, 19.6), ("air-64qam", 19.8, -5.0, 10.6, 23.2), ("air-256qam", 24.3, -5.8, 9.1, 27.5)];
/// ... and over the first two of these for a phone that moves (DECISIONS J15): the other modems' symbols are too long for it.
const AIR_MOVES: [Row; 2] = [("room-firm-qpsk", 4.8, -2.9, 5.1, 10.4), ("room-move-qpsk", 9.2, -2.4, 9.3, 12.0)];
/// The first step is told by the best of so many frames, none older than this.
const FRAMES: usize = 3;
const FRAMES_S: f64 = 60.0;
/// The partner's frames are quieter by more than this: what its blocks said before is out of date ([`Station::snrs_now`]). In one place they
/// read within 3 dB of each other.
const FELL_DB: f64 = 4.0;
/// ... the best of so many of them: one is a noise beside a frame, two in a row are the channel.
const LEVELS: usize = 2;
/// 1024QAM after a burst at 64QAM, without one at the step before it: its threshold (35.1 dB by air on the frames' scale) with so much in hand. Run 79: a 64QAM burst
/// read 39, 1024QAM came whole at 36 and lost half at 32. Through the air alone: a radio distorts, and no run has shown it there.
const JUMP_DB: f64 = 3.0;
/// That the partner has heard us is news for so long: a channel that fades does so for both.
const HEARD_US_S: f64 = 30.0;
/// ... and for so much longer for every kind before the one it was heard in: those it had tried first (run 78: 34 s, all of them its own).
const TRIED_S: f64 = 8.0;
/// A kind of frame in which our receipt was not heard is not taken for so many exchanges, twice as many each time in a row, so many times.
/// One not heard costs 15-60 s, the longer kind 0.3-2 s a receipt. Run 80: heard at 8 dB the computer answered in ultra-qpsk-x7, the phone
/// heard that at -8, and the loss was forgotten with the next exchange.
const DEAF: u32 = 8;
const DEAF_FALLS: u32 = 3;
/// A burst goes on for so much longer than burst_s when the object is whole then: a tail of its own costs the turns. Run 80: 21 packets, 11 s.
const TAIL_S: f64 = 10.0;
/// Our user's question whether the partner is there is said so many times, each in the next kind of frame.
const PINGS: u32 = 3;
/// A channel that changes faster than this, radians a second, moves (Event::Block's `turns`; DESIGN E92: of 157 blocks of a still phone
/// none, 54 of 63 at 5 cm/s, 67 of 68 at 10-20), and how fast is fast.
const TURNS_MOVE: f64 = 1.4;
const TURNS_FAST: f64 = 4.0;
/// What was heard last says whether it moves: two of three; and that it does no more: all three.
const TURNS: usize = 3;
/// ... and the densest, after those two so that the steps kept their numbers (LINK-5.0, the author, 2026-12-30: "256 and 1024 for the link").
const AIR_DENSE: [Row; 1] = [("air-1024qam", 28.0, -7.1, 8.8, 38.8)];
/// Measured the same way (the frames: ultra-qpsk-x7 is heard from -8 dB, at a walk of 1 m/s and in echoes; ultra-room-fsk64 from -12, in
/// echoes, up to 0.3 m/s). The ultra-room modems, for the frames pass where the others' data would not (run 58: in a room's
/// echo ultra-64qam never came).
const ULTRA: [Row; 7] = [("ultra-room-fsk64", -12.6, 0.0, 0.0, f64::INFINITY), ("ultra-qpsk-x3", -3.1, -4.4, 0.8, 10.5), ("ultra-room-bpsk", -1.0, -4.5, 0.2, 12.7), ("ultra-room-qpsk", 2.1, -4.7, 0.1, 12.7),
                         ("ultra-room-16qam", 7.4, -5.8, -0.4, 18.8), ("ultra-room-64qam", 12.1, -6.4, -1.9, 21.6), ("ultra-room-256qam", 16.6, -6.9, -1.9, 26.0)];
/// The channel's noise can be told from the transmitter's own while it is at most this much weaker (the told SNR scatters by
/// 0.2-0.3 dB; 6 dB weaker it takes 1 dB off).
const SEEN_OVER_DB: f64 = 6.0;

/// The channel's SNR of one told with the transmitter's own noise in it, which alone is `best_db`; no more than `over` above that.
fn channel_db(told_db: f64, best_db: f64, over: f64) -> f64 {
    let ratio = |db: f64| 10f64.powf(-db / 10.0);
    -10.0 * (ratio(told_db) - ratio(best_db)).max(ratio(best_db + over)).log10()
}

/// The step for a signal heard at `snr_db`, with `margin_db` in hand: the fastest that fits, else the slowest.
pub fn step_for(ladder: &[Step], snr_db: f64, margin_db: f64) -> u8 {
    (0..ladder.len()).rev().find(|&i| needs(ladder, i, margin_db, -2.0) <= snr_db).unwrap_or(0) as u8
}

/// ... by a frame alone, before any data: one of the whole band for a still phone [`SOONER_DB`] sooner.
fn first_step(ladder: &[Step], snr_db: f64, margin_db: f64) -> u8 {
    let (usual, sooner) = (step_for(ladder, snr_db, margin_db), step_for(ladder, snr_db, margin_db - SOONER_DB));
    let wide = |i: u8| ladder[i as usize].band_db > WIDE_DB && !ladder[i as usize].moves;
    if wide(sooner) && !wide(usual) { sooner } else { usual }
}

/// What step i needs, with a margin; `second`: the margin of the one over the slowest steps with packets of their own size
/// (fsk16). It is 3-4 times as fast, a burst of it for nothing costs seconds, and an object begun at the slowest stays
/// there: with the ordinary margin 3000 bytes at 3 +- 3 dB took 123 s in the worst 10 %, without fsk16 77 (link_sim talk).
fn needs(ladder: &[Step], i: usize, margin_db: f64, second: f64) -> f64 {
    let own = i > 0 && ladder[i - 1].symbol != ladder[i].symbol;
    ladder[i].need_db + if own { second } else { margin_db }
}

/// The step that brings the most, by the SNRs of the partner's last blocks: its speed times the share of those blocks
/// it would have come through. With receipts a lost block costs its own time only, so a step that loses a third and is
/// twice as fast is the better one (a one-way transmission must stay below its repair).
pub fn step_by_yield(ladder: &[Step], snrs: impl Iterator<Item = f64> + Clone, slack_db: f64) -> u8 {
    let brings = |i: usize| {
        let s = &ladder[i];
        snrs.clone().filter(|&v| v >= needs(ladder, i, slack_db, 0.0)).count() as f64 * s.speed()
    };
    // (the first of equals: with nothing coming through at any step, the slowest)
    let mut best = (0, brings(0));
    for i in 1..ladder.len() { if brings(i) > best.1 { best = (i, brings(i)); } }
    best.0 as u8
}

/// A burst of the partner's as its blocks were heard.
#[derive(Debug, Clone, Default)]
pub struct Blocks {
    /// the ladder's step it came at
    pub step: Option<usize>,
    /// the SNR of every block, on the frames' scale ([`Step::on_frames_scale`])
    pub snrs: Vec<f64>,
    /// how fast the channel of every block changed that could tell it, radians a second
    pub turns: Vec<f64>,
    /// codewords decoded, and all of those blocks
    pub came: usize,
    pub of: usize,
    /// when the burst was over, by the clock of [`Station::data`]'s `now` (0: not known)
    pub until: f64,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// by the call's `kind` ([`ladders`])
    pub ladders: Vec<Vec<Step>>,
    /// ... and what its frames go in ([`Way`]): every exchange begins in the first, a frame that was not answered goes in the
    /// second, then in the third ([`Station::other_way`]). All the same: a radio (no echo, and its band cuts the robust QPSK's)
    pub ways: Vec<[Way; 3]>,
    /// silence after the partner's end before our first block: PTT, a VOX tail and our own lead-in tone, the partner's
    /// own turn. Told to the partner ([`PAUSES_S`]): the longer of the two is the session's
    pub turn_s: f64,
    /// our own lead-in tone: it sounds within that pause, the first block comes at its end
    pub lead_s: f64,
    /// a frame on air
    pub frame_s: f64,
    /// from a frame's end until the receiver has told it (measured, link_audio latency: 0.1 s and the sound cards' buffers;
    /// near the threshold up to 2 s: mfsk look_ahead; data are told before their postamble ends)
    pub decode_s: f64,
    /// the longest burst of data before a receipt
    pub burst_s: f64,
    /// packets sent over those missing, as a share of them (any packet replaces any; as many as are missing are enough in
    /// 99.6 %, fountain.rs). They are for the blocks lost: one packet alone was slower on a weak channel (4 kB 123 s
    /// against 114), faster on a steady one (20 kB 95 s against 99)
    pub extra: f64,
    /// dB in hand when a step is chosen by one frame's SNR; half of it by the blocks' of the data
    pub margin_db: f64,
    /// a call is answered with "it rings" by the device itself ([`Frame::Rings`]; never by radio): its user's own setting
    pub rings: bool,
}

impl Config {
    /// How long after our end the reply may still come, with the session's pause.
    pub fn reply_s(&self, turn_s: f64) -> f64 {
        2.0 * self.decode_s + turn_s + self.frame_s + 0.5
    }
}

/// What the station wants done. After Send and Data comes [`Station::sent`].
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Send(Frame, Way),
    /// `packets` new packets of our object `id` at the ladder's step: whole blocks, or one shallower block
    /// ([`Step::whole`])
    /// `fresh`: the partner has nothing of it, so from the first packet on (the content's own bytes in their order, each worth
    /// a packet; the repair packets that would go on from there say nothing until enough of them are there)
    Data { id: u16, packets: usize, step: u8, fresh: bool },
    /// our short text `id`, all its frames one after another ([`text_frames`])
    /// (`here`: parts the partner has already)
    Text { id: u16, way: Way, here: u8 },
    /// this receipt and the short text `id` after it, in one transmission: the partner's object goes on right after them
    SendText(Frame, Way, u16),
    Tell(Tell),
}

/// The reply to our user's question whether the partner is there.
#[derive(Debug, Clone, PartialEq)]
pub struct Pinged {
    /// from the beginning of the question it answers
    pub seconds: f64,
    /// how the reply was heard
    pub snr_db: f64,
    /// the step the partner names for our data
    pub step: u8,
    /// how many questions it took, each in a sturdier kind of frame
    pub tries: u32,
}

/// The kinds of frame before `floor` did not reach the partner.
#[derive(Debug, Clone, Copy)]
struct Deaf {
    floor: usize,
    /// for so many exchanges yet; 0: they may be tried
    left: u32,
    /// lost so many times in a row
    falls: u32,
    /// [`Station::level`] then
    level: f64,
}

/// What the user is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Tell {
    /// our object was not answered for [`TRIES`] times (then Lost): it waits for the next link like the others, unless the app takes it back
    Unsent(u16),
    Ringing(String),
    /// our call rings at the partner's device, which calls itself so
    Rings(String),
    /// with whom ("": it did not say)
    Linked(String),
    NoAnswer,
    /// this one called and there is no link: it has stopped calling, or nobody answered here for [`RING_S`]; true: our user had answered
    Missed(String, bool),
    /// our object is whole at the partner's: its receipt said so
    Delivered(u16),
    /// the partner still lacks this many of so many packets of our object (its receipt)
    Lacks { id: u16, missing: usize, of: usize, map: PacketMap },
    /// our probe was heard, and not whole ([`Station::send_probe`]; whole: Delivered)
    Probed(u16),
    /// the partner's object is whole here
    Received(u16),
    /// the partner sends once more what is whole here already, and has heard that it is
    Again(u16),
    /// this one calls us, or answered our call, with another [`LINK_VERSION`]: there can be no link
    OtherVersion(String),
    /// the partner does not answer any more
    Lost,
    /// by radio nothing was said for CLOSE_S
    Ended,
    /// the partner's user has ended it (its goodbye was heard)
    Goodbye,
    /// our user has ended it, and the partner's goodbye was heard after ours
    Parted,
    /// a silent link was checked ([`CHECK_S`]): the partner asked, or answered our ask
    Beacon,
    /// what came of our user's question whether the partner is there ([`Station::ping`]); None: no reply
    Pinged(Option<Pinged>),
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

/// An object waiting for its turn.
struct Wait {
    id: u16,
    bytes: usize,
    /// some of it went out in an earlier session: ask what is there before sending
    begun: bool,
    /// a short text in frames: as short as an ask, so it is said again instead
    text: bool,
    /// a longer text, an object: it goes before pictures and files, and between two bursts of one
    words: bool,
    /// put off between two bursts for such a text, this session: how far it was, and its stalls
    kept: Option<(Out, u32)>,
    /// a short text that went beside an object: its receipt is not here yet
    aired: bool,
    /// whom it is for; "": the first partner linked
    to: String,
    probe: Option<u8>,
}

struct Out {
    id: u16,
    bytes: usize,
    text: bool,
    words: bool,
    /// packets still wanted by the last receipt; None: nothing sent yet, or nothing heard
    missing: Option<usize>,
    /// of what size; fixed by the first burst: packets of one size only
    symbol: Option<usize>,
    /// send data at the next tick (else: ask)
    burst: bool,
    /// a short text: the parts of it the partner has ([`text_frames_lacked`])
    here: u8,
    /// of its last burst
    step: Option<usize>,
    /// room-qpsk-x3 brought nothing where the slowest step goes on: a walk
    walks: bool,
    /// packets of its last burst
    sent: usize,
    /// bursts in a row that were heard well and brought nothing new
    dull: u32,
    /// a test of the channel: one block at this step, once, whatever comes of it ([`Station::send_probe`])
    probe: Option<u8>,
}

pub struct Station {
    pub name: String,
    pub state: State,
    /// what is received while there is no link
    pub waits: Waits,
    cfg: Config,
    /// when a silent link is to close, by [`CLOSES_S`]: as our user has it, and this session's
    pub close: u8,
    closes: u8,
    /// this session's ladder
    pub(crate) kind: u8,
    /// the kind of our next frame, and was our last transmission a frame: what comes after it then says how it fared
    way: Way,
    said: bool,
    /// the kind that passes now, by its place in [`Config::ways`]: the partner was last heard in it (not the first: somebody
    /// walks), and so many exchanges in a row began in it since the one before it was last tried
    passes: usize,
    /// the kind it was heard in last: its next may take as long
    from_it: usize,
    /// what our last receipt said: the object, packets missing, their size
    lacks: Option<(u16, usize, usize)>,
    hops: u32,
    /// the object of our last receipt and when it ended, until the partner is heard to act on it
    told: Option<(u16, f64)>,
    /// ... and that receipt was our last transmission: a partner that has heard us since has heard it
    told_last: bool,
    /// ... and it said "all of it is here"
    told_whole: bool,
    /// a text comes right after the partner's receipt: it goes beside its object, which may be open still
    beside_comes: bool,
    /// The turn is the partner's until then (DECISIONS J26): we have asked something, or said what it lacks, and it is about to speak.
    /// Its next transmission gives the turn back, news of an earlier one do not
    theirs: f64,
    /// what is on air wants an answer
    asks: bool,
    /// ... and says that the partner's object is not whole: that goes on
    said_lacks: bool,
    /// when the sound ended of which the next frame or text tells ([`Station::sounded`])
    sounded: Option<f64>,
    /// steps for a phone that moves that brought nothing, in a row
    falls: u32,
    /// the end of the partner's last transmission
    heard_end: f64,
    /// this session's pause: the longer of ours and the partner's; and the caller's own, between its calls
    turn: f64,
    call_turn: f64,
    rng: Rng,
    session: u16,
    to: String,
    /// the last session of another version its user was told of
    other: Option<u16>,
    /// this session was called by us
    caller: bool,
    /// the partner was heard after our answer: it knows of the link
    sure: bool,
    /// when the last call was heard; and the caller will say it again by itself, unless it hears that we ring
    call_at: f64,
    call_again: bool,
    /// we call, and the partner's device has said that it rings
    rung: bool,
    /// what is on air says that we ring
    ring_on_air: bool,
    /// when the link was last used: something of the partner heard, something sent
    used: f64,
    tries: u32,
    /// the last frame heard came with no ask of ours before it
    unasked: bool,
    /// a check of a silent link is on air, or waits for its reply
    checking: bool,
    stalls: u32,
    /// when the partner was last heard
    heard_at: f64,
    /// when the state's own act is due; infinite: none
    timer: f64,
    on_air: bool,
    /// when the last transmission of ours was asked for
    aired_at: f64,
    /// the session of the last goodbye heard: a call of it told later was cut on air, or is an older one
    gone: Option<u16>,
    /// the short text of ours sent before the next burst of our object, and is it on air
    beside: Option<u16>,
    beside_on_air: bool,
    /// what is (or was last) on air is a receipt for the partner's whole object
    said_whole: bool,
    /// the partner is being heard: nothing is sent before this
    busy: f64,
    reply: Option<(f64, Frame)>,
    /// the partner said it has something to send: it starts first
    partner_first: bool,
    /// our user has ended the link: this many times more its partner is told so, if it goes on (it did not hear it)
    goodbyes: u32,
    /// it was the partner's user who ended it: a goodbye of ours only says that we have heard
    left: bool,
    /// our user ended it before there was a link: one goodbye, nobody waits for its answer
    quit: bool,
    /// our goodbye as it was said last (a receipt can be one)
    farewell: Option<Frame>,
    queue: VecDeque<Wait>,
    out: Option<Out>,
    /// the partner's objects of this session: packets missing; and the one heard last
    heard: BTreeMap<u16, usize>,
    /// those of them whole here that the partner knows to be ([`Station::settle`])
    settled: std::collections::BTreeSet<u16>,
    last: Option<u16>,
    /// the SNR of its last blocks (SNRS at most), and the most that the modem of each lets be told
    /// ... and [`Station::level`] then, and when it was
    snrs: VecDeque<(f64, f64, f64, f64)>,
    /// the step the partner told us to send at, and the one we tell it
    send_step: u8,
    tell_step: u8,
    /// the fastest step that lost most of a burst and for how many bursts more it is not told again: noise is not all that
    /// breaks a modem, and the SNR says nothing of the rest
    failed: Option<Failed>,
    /// the fastest step at which a burst of the partner came, this session
    came: Option<usize>,
    /// blocks in a row without a loss, and their step
    clean: (usize, usize),
    /// the step told as a try, its SNR too low
    trial: Option<usize>,
    /// the same of our own bursts: the partner got nothing of one. It heard none of it, so the step it tells is an old one
    /// (run 58: 16QAM sent again after every loss of it, four times); `at_db`: of the frames, as `frame_db`
    lost: Option<Failed>,
    /// the SNR of the partner's last frame
    frame_db: f64,
    /// its last [`FRAMES`]: when each was heard, its SNR
    frames: VecDeque<(f64, f64)>,
    /// ... of the first kind alone (a hopping frame reads 10 dB less of the same channel)
    levels: VecDeque<(f64, f64)>,
    /// the step told before the partner's frames became quieter: told again when they are as loud again
    before_fall: Option<u8>,
    /// the kinds of frame that the partner does not hear of us
    deaf: Option<Deaf>,
    /// the step whose lone block was lost last: the second time it is no bad luck
    lone: Option<usize>,
    /// the quietest block of its last burst
    last_low: Option<f64>,
    /// our user asks whether the partner is there: the questions said, when the last one began
    ping: Option<(u32, f64)>,
    /// a step over the two slowest brought nothing, and none has since: which of those two goes now and its bursts in a row
    fell: Option<(usize, u32)>,
    /// the fastest step of ours the partner has got something at, this session
    proved: Option<usize>,
    /// how fast the channel changed in what was heard last (TURNS at most), and what is believed of it
    turns: VecDeque<f64>,
    moving: bool,
    /// the step we tell, and the one told to us, are of the [`rungs`] for a phone that moves. `failed`, `came`, `clean`, `trial`
    /// and `lost`, `fell`, `proved`, Out::step count those rungs, not the ladder's steps
    tell_moves: bool,
    send_moves: bool,
    /// our bursts for nothing in a row when those rungs changed: they say nothing of the new ones
    stalls_before: u32,
}

impl Station {
    pub fn new(name: &str, cfg: Config, seed: u64) -> Station {
        Station { name: name.into(), waits: Waits::Everything, call_again: false, rung: false, ring_on_air: false, unasked: false, theirs: f64::NEG_INFINITY, asks: false, said_lacks: false, sounded: None, falls: 0, state: State::Idle, cfg, close: CLOSES_USUAL, closes: CLOSES_USUAL, kind: 0, way: Way::default(), said: false, passes: 0, from_it: 0, lacks: None, hops: 0, told: None, told_last: false, told_whole: false, beside_comes: false, heard_end: f64::NEG_INFINITY, turn: 0.0, call_turn: 0.0, rng: Rng::new(seed), session: 0, to: String::new(), other: None, caller: false, sure: false, call_at: 0.0, used: 0.0, tries: 0, stalls: 0, heard_at: 0.0,
                  timer: f64::INFINITY, on_air: false, aired_at: f64::NEG_INFINITY, gone: None, checking: false, beside: None, beside_on_air: false, said_whole: false, busy: f64::NEG_INFINITY, reply: None, partner_first: false, goodbyes: 0, left: false, quit: false, farewell: None, queue: VecDeque::new(), out: None,
                  heard: BTreeMap::new(), settled: Default::default(), last: None, snrs: VecDeque::new(), frames: VecDeque::new(), levels: VecDeque::new(), before_fall: None, deaf: None, lone: None, last_low: None, ping: None, send_step: 0, tell_step: 0, failed: None, came: None, clean: (0, 0), trial: None, lost: None, frame_db: 0.0, fell: None, proved: None,
                  turns: VecDeque::new(), moving: false, tell_moves: false, send_moves: false, stalls_before: 0 }
    }

    /// Other settings, between two links; objects waiting stay.
    pub fn configure(&mut self, name: &str, cfg: Config) -> bool {
        let idle = self.state == State::Idle && (self.reply.is_none() || self.quit) && !self.on_air;
        if idle { (self.name, self.cfg, self.reply) = (name.into(), cfg, None); }
        idle
    }

    /// Until when a call here waits for our user (each call heard again puts it off).
    pub fn rings_until(&self) -> Option<f64> {
        (self.state == State::Ringing).then_some(self.timer)
    }

    /// The next moment `tick` has something to do.
    pub fn due(&self) -> f64 {
        if self.on_air { return f64::INFINITY; }
        // (a reply owed goes before anything of our own: the partner is waiting for it)
        // (the pause counts from the end of what is being heard: without it a receipt began in its partner's postamble)
        self.reply.as_ref().map_or(self.timer, |r| r.0).max(self.after(self.busy)).max(self.theirs)
    }

    /// Is it news of a sound that ended (`until`) before our last transmission began? The partner has heard us since, or is hearing us, and
    /// what it says next answers that: old news are taken in, and are no turn of ours (DECISIONS J26).
    fn is_old(&self, until: f64) -> bool {
        until <= self.aired_at
    }

    /// The partner was heard after our last transmission: it has had its turn.
    fn turn_back(&mut self, now: f64) {
        if self.theirs > now { self.timer = self.timer.max(self.after(now)); }
        self.theirs = f64::NEG_INFINITY;
    }

    /// The next frame or text told ended at `until` (seconds of audio); not said: just now.
    pub fn sounded(&mut self, until: f64) {
        self.sounded = Some(until);
    }

    /// This session's ladder of modems.
    pub fn ladder(&self) -> &[Step] {
        &self.cfg.ladders[self.kind as usize]
    }

    /// This session's number, on air.
    pub fn session(&self) -> u16 {
        self.session
    }

    /// The session its data are read by (StreamReceiver::set_link).
    pub fn linked_session(&self) -> Option<u16> {
        // (a partner that did not hear our goodbye may be sending: it is told after that, not into it)
        (self.state != State::Idle || self.parting()).then_some(self.session)
    }

    /// What the receiver is to look for. In a session: its band, its frames and, once somebody has answered, its steps. Without one, and
    /// while we ring (whoever calls must not change our reception: our user has agreed to nothing yet), as our user wants it ([`Waits`]).
    /// None: everything.
    pub fn seek(&self) -> Option<crate::stream::Seek> {
        let mut blocks = [vec![], vec![]];
        let mut frames = |kind: usize| {
            let ultra = kind == KIND_ULTRA as usize;
            if let Some(w) = self.cfg.ways.get(kind) { blocks[ultra as usize].extend(w.iter().map(|w| w.block(ultra))); }
        };
        let mut data = None;
        if self.linked_session().is_none() || self.state == State::Ringing {
            match self.waits {
                Waits::Everything => return None,
                Waits::Calls => (0..self.cfg.ladders.len()).for_each(frames),
                Waits::CallsBy(kind) => frames(kind as usize),
            }
        } else {
            frames(self.kind as usize);
            if self.state != State::Calling {
                let ultra = self.kind == KIND_ULTRA;
                data = Some(ultra);
                let b = &mut blocks[ultra as usize];
                b.extend(self.ladder().iter().filter_map(|s| Some((crate::mfsk::sf_of(&s.modem)?, crate::mfsk::block_of(&s.modem)))));
                // (its short receipts all the while: a text may go beside the partner's object, in no state of its own)
                b.extend(self.ways().iter().flat_map(|w| [false, true].map(|four| w.receipt_block(ultra, four))));
            }
        }
        for b in &mut blocks { b.sort_by_key(|b| (b.0, b.1 as u8)); b.dedup(); }
        Some(crate::stream::Seek { data, blocks })
    }

    /// Our user has ended the link, and the partner has not said that it knows.
    fn parting(&self) -> bool {
        self.state == State::Idle && self.goodbyes > 0 && !self.left
    }

    /// This session's ladder: its number.
    pub fn kind(&self) -> u8 {
        self.kind
    }

    /// The partner's name ("": not known, or no session).
    pub fn partner(&self) -> &str {
        &self.to
    }

    /// The step the partner told us to send at.
    pub fn sends_at(&self) -> &Step {
        let l = self.ladder();
        &l[(self.send_step as usize).min(l.len() - 1)]
    }

    /// Our objects not delivered yet, the one on its way first.
    pub fn waiting(&self) -> impl Iterator<Item = u16> + '_ {
        self.out.iter().map(|o| o.id).chain(self.queue.iter().map(|w| w.id))
    }

    /// Whom our object `id` waits for ("": the first partner linked). Another partner never gets it.
    pub fn waits_for(&self, id: u16) -> &str {
        self.queue.iter().find(|w| w.id == id).map_or(&self.to, |w| &w.to)
    }

    /// The first object waiting for this partner: a text before pictures and files (the author, 2026-12-26).
    fn next(&self) -> Option<usize> {
        self.next_words().or_else(|| self.queue.iter().position(|w| w.to.is_empty() || same_name(&w.to, &self.to)))
    }

    /// ... and the first text of any length.
    fn next_words(&self) -> Option<usize> {
        self.queue.iter().position(|w| (w.text || w.words) && (w.to.is_empty() || same_name(&w.to, &self.to)))
    }

    /// ... and the first short text for it.
    fn next_text(&self) -> Option<u16> {
        self.queue.iter().find(|w| w.text && (w.to.is_empty() || same_name(&w.to, &self.to))).map(|w| w.id)
    }

    /// Our object `id` waits and nothing of it was sent yet, in this session or before: others can still be put with it.
    pub fn untouched(&self, id: u16) -> bool {
        self.queue.iter().any(|w| w.id == id && !w.begun && !w.aired && w.kept.is_none())
    }

    fn aired(&mut self, id: u16) {
        for w in self.queue.iter_mut().filter(|w| w.id == id) { w.aired = true; }
    }

    /// Whom a new object would be for now ("": the first partner linked).
    pub fn sends_to(&self) -> &str {
        if matches!(self.state, State::Idle | State::Ringing) { "" } else { &self.to }
    }

    /// Our object `id` is not to be sent any more, one on its way neither. True: some of it was sent (the partner is waiting
    /// for the rest: it is to be told).
    pub fn cancel(&mut self, now: f64, id: u16) -> bool {
        let kept = self.queue.iter().any(|w| w.id == id && w.kept.is_some());
        self.drop_waiting(id);
        if self.out.as_ref().is_none_or(|o| o.id != id) { return kept; }
        let begun = self.out.take().is_some_and(|o| o.step.is_some() || o.text);
        if self.state == State::Sending {
            (self.state, self.tries, self.stalls) = (State::Linked, 0, 0);
            if !self.on_air { self.timer = self.next_start(now, false); }
        }
        begun
    }

    /// The partner sends no more of its object `id`: nobody waits for the rest.
    pub fn forget(&mut self, now: f64, id: u16) {
        self.heard.remove(&id);
        if self.last == Some(id) { self.last = None; }
        if self.state == State::Linked && self.reply.is_none() && !self.on_air { self.timer = self.next_start(now, false); }
    }

    /// An object no longer wanted; one on its way goes on (its partner has a part of it).
    pub fn drop_waiting(&mut self, id: u16) {
        self.queue.retain(|w| w.id != id);
    }

    /// When our next transmission begins, if one is about to. None: we listen.
    #[cfg(test)]
    fn sends_next(&self) -> Option<f64> {
        let goes = self.reply.is_some() || match self.state {
            State::Calling => !self.rung && self.tries < self.calls(),
            State::Linked if !self.sure => self.tries < ANSWER_TRIES,
            State::Linked => self.next().is_some(),
            State::Sending => true,
            State::Idle | State::Ringing => false,
        };
        (goes && !self.on_air).then(|| self.due())
    }

    /// What the session's transmissions wait after the partner's end.
    pub fn turn_s(&self) -> f64 {
        self.turn
    }

    /// Words given now go as an object at [`WORDS_STEP`]: the partner hears well, stands still, and is not amid an object of its own.
    /// (After a long silence nothing is known of the channel, and an object would be asked for first.)
    pub fn quick_words(&self, now: f64) -> bool {
        let top = self.lost.map_or(usize::MAX, |f| f.step - 1).min(self.send_step as usize);
        self.kind == KIND_AIR && matches!(self.state, State::Linked | State::Sending) && self.sure && !self.send_moves && !self.partner_open()
            && top >= WORDS_STEP && now <= self.heard_end + IDLE_S
    }

    // ---- the user's taps

    /// `kind`: the ladder; one the station does not have: the first.
    pub fn call(&mut self, now: f64, to: &str, kind: u8) {
        if self.state != State::Idle { return; }
        let session = (self.rng.next_u64() >> 40) as u16;
        self.closes = self.close;
        self.open(session, true, if (kind as usize) < self.cfg.ladders.len() { kind } else { 0 }, 0.0);
        (self.state, self.to, self.timer) = (State::Calling, to.into(), now);
    }

    pub fn answer(&mut self, now: f64) {
        if self.state != State::Ringing { return; }
        self.state = State::Linked;
        // (the call's own word on a movement came after it)
        self.choose_by_frame();
        // "it rings" was about to go: the answer goes in its place, the caller is listening for just that
        if let Some((at, Frame::Rings { .. })) = self.reply.take() {
            (self.timer, self.call_again) = (at, false);
            return;
        }
        // the caller listens until our user answers, or is about to call again: then after that call, and if none comes anyway
        let next = self.ways()[(self.place(self.way) + 1).min(2)].longer_s();
        let period = self.ring_wait_s() + CALL_RANDOM * self.cfg.frame_s + self.cfg.frame_s + next + self.decode_s() + self.hop_late_s() + 1.0;
        let at_once = !self.call_again || now < self.call_at + self.call_turn;
        self.timer = if at_once { now } else { (self.call_at + period).max(now) };
    }

    /// Our user has answered, and the answer waits for the caller's next call.
    pub fn answer_waits(&self) -> bool {
        self.answering() && self.call_again && self.tries == 0 && !self.on_air
    }

    /// We call, the partner's device rings.
    pub fn rings_there(&self) -> bool {
        self.state == State::Calling && self.rung
    }

    /// We call and are silent: our user may call again.
    pub fn may_call_again(&self) -> bool {
        self.state == State::Calling && !self.on_air && self.tries > 0 && (self.rung || self.tries >= self.calls())
    }

    pub fn call_again(&mut self, now: f64) {
        if !self.may_call_again() { return; }
        // (in the kind the partner was heard in; where it was not, from the first)
        if !self.rung { self.first_way(); }
        (self.tries, self.rung, self.timer) = (0, false, now);
    }

    /// Calls said by themselves.
    fn calls(&self) -> u32 {
        if self.kind == KIND_RADIO { 1 } else { CALL_TRIES }
    }

    /// The caller's wait for "it rings".
    fn ring_wait_s(&self) -> f64 {
        self.call_turn + self.cfg.frame_s + self.way.longer_s() + 2.0 * self.decode_s() + self.hop_late_s() + RING_SPREAD_S * self.to.is_empty() as u8 as f64
    }

    /// Our device's own word on a call.
    fn ring(&mut self, now: f64, anybody: bool, last: bool) {
        self.call_again = !last;
        // (with a pause longer than the caller's, which does not know of it, our word would meet its next call)
        if !self.cfg.rings || self.kind == KIND_RADIO || self.turn > self.call_turn + 0.01 { return; }
        let by_chance = if anybody { RING_SPREAD_S * self.rng.uniform() } else { 0.0 };
        self.reply = Some((self.after(now) + by_chance, Frame::Rings { session: self.session, from: self.name.clone() }));
    }

    pub fn ignore(&mut self) {
        if self.state == State::Ringing { self.close(); }
    }

    /// An object to send when its turn comes; before a link it waits for one.
    /// `begun`: some of it may be at the partner's already (sent before, whole or not): it is asked first.
    pub fn send(&mut self, now: f64, id: u16, bytes: usize, begun: bool) {
        self.enqueue(now, id, bytes, begun, false, false, None);
    }

    /// One block at `step`, whatever was told, to hear how it comes: its receipt is the end of it, whole or not (Delivered, Probed).
    pub fn send_probe(&mut self, now: f64, id: u16, bytes: usize, step: u8) {
        self.enqueue(now, id, bytes, false, false, true, Some(step));
    }

    /// Our user asks whether the partner is there: a frame that needs an answer, up to PINGS times. False: there is no link, or it is asked already.
    pub fn ping(&mut self, now: f64) -> bool {
        if !matches!(self.state, State::Linked | State::Sending) || !self.sure || self.ping.is_some() { return false; }
        self.ping = Some((0, now));
        if self.state == State::Linked && self.reply.is_none() && !self.on_air {
            // (the reply to a check may be coming)
            let soon = if self.checking { self.wait() } else { self.turn * (1.0 + self.rng.uniform()) };
            self.timer = self.timer.min(now + soon);
        }
        true
    }

    /// We have nothing to say: no content, and no question of our user's ([`Station::ping`]).
    fn idle(&self) -> bool {
        self.next().is_none() && self.ping.is_none()
    }

    /// Its question is said, and not answered yet.
    fn pinging(&self) -> bool {
        self.ping.is_some_and(|p| p.0 > 0)
    }

    /// The step the partner wants us at.
    pub fn told_step(&self) -> u8 {
        self.send_step
    }

    /// The steps a test of the channel can try, and the one to begin at: below the present one. Not the slowest, a block of it takes too long.
    pub fn probe_steps(&self) -> (Vec<u8>, usize) {
        let set = rungs(self.ladder(), false);
        let now = set.iter().rposition(|&i| i <= self.send_step as usize).unwrap_or(0);
        (set.iter().skip(1).map(|&i| i as u8).collect(), now.saturating_sub(2).min(set.len().saturating_sub(2)))
    }

    /// The same for a text that is an object: before pictures and files, and between the bursts of one on its way.
    pub fn send_words(&mut self, now: f64, id: u16, bytes: usize, begun: bool) {
        self.enqueue(now, id, bytes, begun, false, true, None);
    }

    /// A short text (`id`: [`text_id`]), sent as [`Do::Text`].
    pub fn send_text(&mut self, now: f64, id: u16) {
        self.enqueue(now, id, 0, false, true, false, None);
    }

    fn enqueue(&mut self, now: f64, id: u16, bytes: usize, begun: bool, text: bool, words: bool, probe: Option<u8>) {
        let to = self.sends_to().to_string();
        self.queue.push_back(Wait { id, bytes, begun, text, words, kept: None, aired: false, to, probe });
        if self.state == State::Linked && self.sure && self.reply.is_none() && !self.on_air {
            if self.kind == KIND_RADIO && now > self.used + self.close_s() - CLOSING_S {
                let (to, kind) = (self.to.clone(), self.kind);
                self.close();
                return self.call(now, &to, kind);
            }
            // (the reply to a check may be coming)
            if self.checking || self.pinging() { self.timer = self.timer.min(now + self.wait()); return; }
            // (a random start: both users may tap at the same moment)
            self.timer = now + self.turn * (1.0 + self.rng.uniform());
        }
    }

    pub fn end(&mut self, now: f64) {
        // (a second tap: the goodbye of the first one goes on)
        if self.state == State::Idle { return; }
        let (calling, unsure) = (self.state == State::Calling, self.state == State::Linked && !self.sure);
        let (linked, owed) = (matches!(self.state, State::Linked | State::Sending), self.reply.take());
        // our answer is said and the caller is about to confirm it: a goodbye at once met that confirmation, neither was
        // heard, and the caller stayed linked with nobody. After it, or when it does not come
        let confirmed = match self.state {
            State::Linked if !self.sure && owed.is_none() && self.timer.is_finite() && self.said => self.timer,
            _ => now,
        };
        let called = self.tries > 0;
        // (the device there may be about to say that it rings: a goodbye over that was lost, and the card stayed. After it, or when it is heard)
        let rings_until = if calling && called && !self.rung && self.kind != KIND_RADIO { self.aired_at + self.cfg.frame_s + self.way.longer_s() + self.ring_wait_s() - self.decode_s() } else { now };
        self.close();
        if calling && called || unsure {
            // (nobody has heard that there is a link. One goodbye: a card there goes out, an answer on its way is told, and our user is
            // done. Silence left the card there, it was answered, and "linked" stood on it with nobody, run 64)
            (self.goodbyes, self.left, self.quit) = (GOODBYES, true, true);
            let cut = self.way;
            if calling { self.set_way(self.ways()[0]); }
            // A frame of ours that is on air is cut, and half of it is enough to be read. Whoever has read it hears no other of its
            // kind before it would have ended, and a goodbye inside that time was lost: the card there stayed for half a minute
            let at = if !self.on_air { if unsure { confirmed } else { now } } else if cut == self.way { now.max(self.aired_at + self.cfg.frame_s + cut.longer_s()) } else { now };
            self.reply = Some((at.max(rings_until), Frame::Bye { session: self.session }));
            return;
        }
        if !linked { return; }
        (self.goodbyes, self.tries) = (GOODBYES, 0);
        self.reply = Some(match owed {
            // a receipt we owe says goodbye itself: without it the partner would not know that its object is here
            Some((at, Frame::Receipt { session, id, missing, symbol, step, moves, map, .. })) => (at, Frame::Receipt { session, id, missing, symbol, step, moves, want: false, last: true, more: false, map }),
            // (the partner is still sending: it would not hear us. After it, with the receipt of that: Station::data)
            _ => (if self.busy > now { self.after(self.busy) } else { confirmed }, Frame::Bye { session: self.session }),
        });
    }

    /// Goodbye is not said yet, is on air, or the partner's has not come yet.
    pub fn ending(&self) -> bool {
        self.state == State::Idle && !self.quit && (self.reply.is_some() || self.on_air) || self.parting()
    }

    /// Our user has answered a call, and the caller has not been heard since: there is no link yet.
    pub fn answering(&self) -> bool {
        self.state == State::Linked && !self.sure
    }

    // ---- what is heard

    /// A transmission is being heard and lasts until about `until`.
    pub fn busy(&mut self, until: f64) {
        self.busy = self.busy.max(until);
    }

    /// What was being heard is over, sooner than it said.
    pub fn quiet(&mut self, now: f64) {
        self.busy = self.busy.min(now);
    }

    /// A frame of the link, heard at `snr_db`; `have`: what the receiver has of an object, None: nothing.
    pub fn frame(&mut self, now: f64, f: &Frame, way: Way, snr_db: f64, have: &dyn Fn(u16) -> Option<Lack>) -> Vec<Do> {
        let until = self.sounded.take().unwrap_or(now);
        if let Frame::Bye { session } = f { self.gone = Some(*session); }
        if let Frame::Call { session, kind, pause, closes, last, from, to } = f {
            // (a long call that was cut can be told after the goodbye that followed it)
            if self.gone == Some(*session) { return vec![]; }
            let was = (self.state, self.session);
            let out = self.called(now, *session, *kind, pause_s(*pause), *last, from, to, way, snr_db);
            // (the session is that call's)
            if (self.state, self.session) != was || self.session == *session { self.closes = self.close.min(*closes); }
            return out;
        }
        if let Frame::Other { session, call, from, to, .. } = f {
            if *call {
                // (said once for all the calls of one session)
                let ours = to.is_empty() || same_name(to, &self.name);
                if !ours || self.state != State::Idle || self.other == Some(*session) { return vec![]; }
                self.other = Some(*session);
            } else {
                if self.state != State::Calling || *session != self.session { return vec![]; }
                self.close();
                self.reply = Some((self.after(now), Frame::Bye { session: *session }));
            }
            return vec![Do::Tell(Tell::OtherVersion(from.clone()))];
        }
        // (its pieces are put together by the ear: Station::text)
        if matches!(f, Frame::Text { .. }) { return vec![]; }
        if self.state == State::Idle { return self.late(now, f, way, have); }
        if f.session() != self.session { return vec![]; }
        if matches!(f, Frame::Bye { .. }) && !self.sure {
            return match self.state {
                // (it had answered, we did not hear that, and its user has thought better of it)
                State::Calling => self.give_up(Tell::NoAnswer),
                State::Ringing => self.missed(false),
                // (it may have heard our answer and wait for ours to its goodbye)
                _ => {
                    self.leave(now);
                    vec![Do::Tell(Tell::Missed(self.to.clone(), true))]
                }
            };
        }
        if let Frame::Rings { from, .. } = f {
            if self.state != State::Calling { return vec![]; }
            (self.rung, self.timer) = (true, now + RING_S + CALL_LONGER_S);
            self.set_way(way);
            return vec![Do::Tell(Tell::Rings(from.clone()))];
        }
        if self.state == State::Ringing { return vec![]; }
        let lost = match (f, self.told) {
            (Frame::Ask { id, silent, .. }, Some((told, end))) if told == *id => *silent as f64 > now - self.decode_s() - self.cfg.frame_s - way.longer_s() - end + UNHEARD_S,
            _ => false,
        };
        let told = self.told.map(|t| t.0);
        let old = self.is_old(until);
        if !old { self.turn_back(now); }
        self.frame_heard(now, way, snr_db);
        self.heard(now);
        self.follow(now, way, lost);
        // (its data say more than a frame of 1.4 s)
        self.choose_by_frame();
        self.unasked = self.tries == 0;
        (self.used, self.heard_at, self.tries, self.partner_first) = (now, now, 0, false);
        if std::mem::take(&mut self.checking) { self.timer = self.next_start(now, false); }
        if let Frame::Answer { from, pause, closes, .. } = f {
            if !from.is_empty() { self.to = from.clone(); }
            self.turn = self.turn.max(pause_s(*pause));
            self.closes = self.closes.min(*closes);
        }
        let mut out = self.surely(now);
        match *f {
            Frame::Answer { step, want, .. } => {
                self.advised(step);
                self.partner_first = want;
                if self.caller && self.state != State::Sending {
                    self.state = State::Linked;
                    self.timer = self.next_start(now, want);
                    // our data confirm it, if they go out now; else a frame does
                    if want || self.next().is_none() { self.reply = Some((self.after(now), self.answer_frame())); }
                } else if self.state == State::Linked {
                    self.timer = self.next_start(now, want && self.next().is_none());
                }
            }
            Frame::Ask { id, .. } => {
                if id == CHECK_ID { out.push(Do::Tell(Tell::Beacon)); }
                let lack = have(id);
                // (our receipt was heard and it asks again: a burst was between the two, and nothing came of it. Of an object never
                // heard of perhaps nothing was sent yet)
                let before = self.heard.get(&id).copied();
                self.settle(id);
                // (an earlier link's, or the partner has gone on since we said "whole", or heard that: its user sends it once more)
                if lack.is_some_and(|l| l.missing == 0) && id != CHECK_ID && (before.is_none() || self.settled.remove(&id) || before == Some(0) && told == Some(id) && self.told_last && !lost) {
                    out.push(Do::Tell(Tell::Again(id)));
                }
                let nothing = lack.is_none_or(|l| l.missing > 0 && before == Some(l.missing));
                if nothing && !lost && id != CHECK_ID && (told == Some(id) || before.is_none()) { self.nothing_came(None, told == Some(id)); }
                if let Some(l) = lack {
                    self.heard.insert(id, l.missing);
                    self.last = Some(id);
                }
                // (our receipt for it went out before this ask was told: that was the answer)
                if !(old && told == Some(id)) { self.owe(now, id, lack); }
            }
            Frame::Receipt { id, missing, symbol, step, want, last, more, map, .. } => {
                if id == CHECK_ID {
                    out.push(Do::Tell(match self.ping.take_if(|p| p.0 > 0) {
                        Some((tries, at)) => {
                            self.timer = self.next_start(now, want);
                            Tell::Pinged(Some(Pinged { seconds: now - at, snr_db, step, tries }))
                        }
                        None => Tell::Beacon,
                    }));
                }
                // (its text comes now: not over it)
                self.beside_comes = more;
                if more { self.busy(now + self.cfg.frame_s + way.longer_s() + way.late_s()); }
                out.extend(self.receipt(now, id, Lack { missing: missing as usize, symbol: symbol as usize, map }, step, want));
                if last && self.state != State::Idle { out.extend(self.leave(now)); }
            }
            Frame::Bye { .. } => out.extend(self.leave(now)),
            Frame::Call { .. } | Frame::Rings { .. } | Frame::Text { .. } | Frame::Other { .. } => unreachable!("above"),
        }
        out
    }

    /// The partner speaks of `id`: with its objects that are whole here it is done, it has heard so.
    fn settle(&mut self, id: u16) {
        self.settled.extend(self.heard.iter().filter(|(&i, &m)| i != id && m == 0).map(|(&i, _)| i));
    }

    /// The partner's transmission has ended; after a long silence what was known of the channel does not count.
    fn heard(&mut self, now: f64) {
        if now > self.heard_end + IDLE_S { self.fresh(); }
        self.heard_end = now - self.decode_s();
    }

    /// Nothing is known of the channel, from here to the partner and back.
    fn fresh(&mut self) {
        self.snrs.clear();
        (self.before_fall, self.deaf, self.lone, self.last_low) = (None, None, None, None);
        (self.failed, self.lost, self.proved, self.fell) = (None, None, None, None);
        (self.came, self.clean, self.trial) = (None, (0, 0), None);
        self.turns.clear();
        (self.moving, self.tell_moves, self.falls) = (false, false, 0);
    }

    /// How the channel moves, for our receipt.
    pub fn moves(&self) -> Moves {
        let mut t: Vec<f64> = self.turns.iter().copied().collect();
        t.sort_by(f64::total_cmp);
        match t.get(t.len() / 2) {
            None => Moves::Unknown,
            Some(_) if !self.moving => Moves::Still,
            Some(&t) => if t >= TURNS_FAST { Moves::Fast } else { Moves::Slowly },
        }
    }

    /// What was heard says how fast the channel changed (None: it cannot). A frame of fourteen says so falsely, and a hand
    /// rests for a moment: two of three for "it moves", three in a row for "no more".
    pub fn felt(&mut self, now: f64, turns: Option<f64>) {
        // (what was known before a long silence goes now, not after this)
        self.heard(now);
        self.feels(turns);
    }

    fn feels(&mut self, turns: Option<f64>) {
        let Some(t) = turns.filter(|_| self.ladder().iter().any(|s| s.moves)) else { return };
        self.turns.push_back(t);
        if self.turns.len() > TURNS { self.turns.pop_front(); }
        let over = self.turns.iter().filter(|&&t| t >= TURNS_MOVE).count();
        self.moving = if self.moving { over > 0 || self.turns.len() < TURNS } else { over >= 2 };
    }

    fn frame_heard(&mut self, now: f64, way: Way, snr_db: f64) {
        if way == self.ways()[0] {
            self.levels.retain(|f| f.0 > now - FRAMES_S);
            if self.levels.len() == LEVELS { self.levels.pop_front(); }
            self.levels.push_back((now, snr_db));
            // (blocks with no such frame near before them: this one is nearer than any other)
            for s in self.snrs.iter_mut().filter(|s| s.2 == f64::NEG_INFINITY) { s.2 = snr_db; }
        }
        self.frame_db = snr_db;
        self.frames.retain(|f| f.0 > now - FRAMES_S);
        if self.frames.len() == FRAMES { self.frames.pop_front(); }
        self.frames.push_back((now, snr_db));
    }

    /// The partner's frames have become quieter than at its blocks: the step told goes down at once, not with the next block that comes. Run 78:
    /// air-qpsk was asked for at -3 dB four times in a row, 70 s for one text.
    fn fall_back(&mut self) {
        if self.moving || self.tell_moves || self.snrs.is_empty() { return; }
        let level = self.level();
        if !self.snrs.iter().any(|s| self.fallen(s.2) > 0.0) {
            if let Some(step) = self.before_fall.take() { self.tell_step = self.tell_step.max(step); }
            return;
        }
        let all = &self.cfg.ladders[self.kind as usize];
        let set = rungs(all, false);
        let ladder: Vec<Step> = set.iter().map(|&i| all[i].clone()).collect();
        // (a block at its modem's ceiling was better than it said: not under what the frames alone would tell)
        let step = (step_by_yield(&ladder, self.snrs_now().into_iter(), self.cfg.margin_db / 2.0) as usize).max(first_step(&ladder, level, self.cfg.margin_db) as usize);
        if (set[step] as u8) < self.tell_step {
            self.before_fall.get_or_insert(self.tell_step);
            self.tell_step = set[step] as u8;
        }
    }

    /// How loud the partner's frames are now: the best of the last ones (a noise beside one is not the channel).
    fn level(&self) -> f64 {
        // (run 78: a frame of 4 minutes ago stood for the level of a block, and 12 dB less later were not seen)
        self.levels.iter().filter(|f| f.0 > self.heard_end - FRAMES_S).map(|f| f.1).fold(f64::NEG_INFINITY, f64::max)
    }

    /// By how much its frames are quieter now than they `were`; within FELL_DB, or with none of the first kind lately: 0.
    fn fallen(&self, were: f64) -> f64 {
        let level = self.level();
        if level.is_finite() && were - level > FELL_DB { were - level } else { 0.0 }
    }

    /// The SNRs of its last blocks as they would be now: when its frames have become quieter by FELL_DB since a block, that block would be
    /// quieter by as much. Run 76: the phone went away from the computer, its few words came by sturdier steps, which say nothing of the
    /// faster ones, and three minutes later a picture was still asked for at the 16QAM of the first messages: 21 s for nothing.
    fn snrs_now(&self) -> Vec<f64> {
        self.snrs.iter().map(|&(db, _, was, _)| db - self.fallen(was)).collect()
    }

    /// The step told by the frames' SNR alone, when no data say more. A frame's SNR is right amid a movement too; a data block's is
    /// 10-20 dB too low there.
    fn choose_by_frame(&mut self) {
        self.fall_back();
        // (the partner's last burst came whole and faster than anything for movement: it stays)
        if self.moving && !self.tell_moves && self.clean.0 > 0 && self.outruns(self.clean.1) { return; }
        if self.moving != self.tell_moves { self.other_rungs(); }
        if !self.snrs.is_empty() { return; }
        let all = &self.cfg.ladders[self.kind as usize];
        let set = rungs(all, self.tell_moves);
        let ladder: Vec<Step> = set.iter().map(|&i| all[i].clone()).collect();
        // (one frame is not enough to believe a movement, but enough not to hurry)
        let calm = self.turns.back().is_none_or(|&t| t < TURNS_MOVE);
        // (a noise beside one frame is not the channel: the best of the last ones. Run 72: one at 3.2 dB among 6.5-14 cost 17.8 s)
        let step = if calm { first_step(&ladder, self.frames.iter().map(|f| f.1).fold(self.frame_db, f64::max), self.cfg.margin_db) }
            else { step_for(&ladder, self.frame_db, self.cfg.margin_db) } as usize;
        self.tell_step = set[self.failed.map_or(step, |f| step.min(f.step - 1))] as u8;
    }

    /// Amid a movement nothing came of the partner's burst at step `at` (None: the one told): the steps for a phone that moves, and if it was
    /// one of those the next one down. Without a word of it here the step told stayed 16QAM while a hand swung the phone (run 66).
    /// `sent`: false when there was perhaps no burst.
    fn nothing_came(&mut self, at: Option<usize>, sent: bool) {
        if !self.moving { return; }
        let at = at.unwrap_or(self.tell_step as usize);
        self.clean = (0, 0);
        let moved = self.tell_moves;
        if !moved { self.other_rungs(); }
        let all = &self.cfg.ladders[self.kind as usize];
        let set = rungs(all, true);
        // (not the two at the bottom: the sender changes between those itself)
        if let Some(i) = set.iter().position(|&i| i == at).filter(|&i| i > 1 && moved && sent) {
            self.failed = Some(Failed { step: i, left: FAILED_BURSTS << self.falls, at_db: self.frame_db });
            self.falls = (self.falls + 1).min(FALLS);
        }
        let ladder: Vec<Step> = set.iter().map(|&i| all[i].clone()).collect();
        let step = step_for(&ladder, self.frame_db, self.cfg.margin_db / 2.0) as usize;
        self.tell_step = set[self.failed.map_or(step, |f| step.min(f.step - 1))] as u8;
    }

    /// A step for a still phone, by its rung, is faster than all of those for one that moves.
    fn outruns(&self, rung: usize) -> bool {
        let all = self.ladder();
        let top = all.iter().filter(|s| s.moves).map(Step::speed).fold(0.0, f64::max);
        rungs(all, false).get(rung).is_some_and(|&i| all[i].speed() > top)
    }

    /// The partner is told steps of the other rungs from now on: what is known of the steps does not count there.
    fn other_rungs(&mut self) {
        self.tell_moves = !self.tell_moves;
        self.snrs.clear();
        (self.before_fall, self.lone, self.last_low) = (None, None, None);
        (self.failed, self.came, self.clean, self.trial) = (None, None, (0, 0), None);
    }

    /// How the partner is heard here, for its user: the last data's SNR and the last frame's ("-": none), how the channel moves ([`Moves`]), the step it is
    /// told to send at, the fastest that came ("-"), the one that failed ("-"), and the step we send at.
    pub fn report(&self) -> String {
        let rungs = rungs(self.ladder(), self.tell_moves);
        let of = |v: Option<usize>| v.and_then(|v| rungs.get(v)).map_or("-".into(), |v| v.to_string());
        let data = self.snrs.back().map_or("-".into(), |v| format!("{:.0}", v.0));
        format!("{data} {:.0} {} {} {} {} {}", self.frame_db, self.moves() as u8, self.tell_step, of(self.came), of(self.failed.map(|f| f.step)), self.send_step)
    }

    /// How long a link may be silent until something is done about it.
    fn silence_s(&self) -> f64 {
        if self.kind == KIND_RADIO { self.close_s() } else if self.caller { CHECK_S * self.of_usual() } else { CHECK_S * self.of_usual() + CHECK_LATER_S }
    }

    fn close_s(&self) -> f64 {
        let s = CLOSES_S[(self.closes as usize).min(CLOSES_S.len() - 1)];
        if self.kind == KIND_RADIO { s.min(3600.0) } else { s }
    }

    /// ... as a part of the usual one: the checks before the end stand closer together in a shorter time.
    fn of_usual(&self) -> f64 {
        self.close_s() / CLOSE_S
    }

    /// When a silent link ends if the partner is not heard before that (about: the checks' frames are not all of one length); None: it
    /// is not silent.
    pub fn closes_at(&self) -> Option<f64> {
        if self.state != State::Linked || !self.sure || self.on_air || self.reply.is_some() || self.next().is_some() || self.ping.is_some() || self.partner_open() { return None; }
        if self.kind == KIND_RADIO { return Some(self.timer); }
        // (the checks still to come, each in its kind of frame (Station::other_way), with the wait after it: Station::sent)
        let check = |n: u32| self.cfg.frame_s + self.ways()[match n { 1 => 0, n if n % 2 == 0 => 1, _ => 2 }].longer_s() + if n < CHECKS_AT_ONCE { self.wait_of(0.5) } else { CHECK_GAP_S * self.of_usual() };
        Some(self.timer + (self.tries + 1..=CHECK_TRIES).map(check).sum::<f64>())
    }

    /// The partner's goodbye: ours says that it was heard, and the partner can stop listening.
    fn leave(&mut self, now: f64) -> Vec<Do> {
        self.close();
        (self.goodbyes, self.left) = (GOODBYES, true);
        self.reply = Some((self.after(now), Frame::Bye { session: self.session }));
        vec![Do::Tell(Tell::Goodbye)]
    }

    /// After a goodbye. Ours: a partner that goes on did not hear it. The partner's: said again, it did not hear our reply.
    fn late(&mut self, now: f64, f: &Frame, way: Way, have: &dyn Fn(u16) -> Option<Lack>) -> Vec<Do> {
        if self.goodbyes == 0 || f.session() != self.session || self.on_air { return vec![]; }
        let over = matches!(f, Frame::Bye { .. } | Frame::Receipt { last: true, .. });
        if self.quit {
            if over { (self.goodbyes, self.reply) = (0, None); } else { self.no_link(now, way); }
            return vec![];
        }
        if self.left {
            if over && self.reply.is_none() {
                self.goodbyes -= 1;
                self.set_way(way);
                self.reply = Some((self.after(now), Frame::Bye { session: self.session }));
            }
            return vec![];
        }
        let mut out = vec![];
        match *f {
            Frame::Receipt { id, missing: 0, .. } if self.queue.iter().any(|w| w.id == id) => {
                self.drop_waiting(id);
                out.push(Do::Tell(Tell::Delivered(id)));
            }
            _ => {}
        }
        if over {
            (self.goodbyes, self.reply, self.timer) = (0, None, f64::INFINITY);
            out.push(Do::Tell(Tell::Parted));
            return out;
        }
        if self.reply.is_none() {
            self.goodbyes -= 1;
            self.other_way();
        }
        match *f {
            Frame::Ask { id, .. } => self.owe(now, id, have(id)),
            _ => self.reply = Some((self.after(now), Frame::Bye { session: self.session })),
        }
        out
    }

    /// Our user has given this call up, and the partner goes on with it.
    fn no_link(&mut self, now: f64, way: Way) {
        if self.goodbyes == 0 || self.on_air { return; }
        if self.reply.is_none() { self.goodbyes -= 1; }
        self.set_way(way);
        self.reply = Some((self.after(now), Frame::Bye { session: self.session }));
    }

    /// The call here is over without a link.
    fn missed(&mut self, answered: bool) -> Vec<Do> {
        self.give_up(Tell::Missed(self.to.clone(), answered))
    }

    /// The partner was heard in `way`; `lost`: it asks for what we have just told it.
    fn follow(&mut self, now: f64, way: Way, lost: bool) {
        self.from_it = self.place(way);
        // (it goes on without a question: what we have just said was heard)
        let heard = self.told.take().filter(|t| t.1 > now - HEARD_US_S - TRIED_S * self.from_it as f64).map(|_| self.place(self.way));
        self.passes = self.from_it;
        if lost {
            self.not_heard();
            return self.other_way();
        }
        if let Some(place) = heard { self.was_heard(place); }
        // The kind it speaks in is what its own words need. Ours may pass in a shorter one: run 76, the phone turned down spoke in the slow
        // kinds and was answered in them, 6 s for each receipt, though it heard the computer at 13 dB
        self.passes = self.passes.min(heard.unwrap_or(usize::MAX));
        self.way = self.ways()[self.passes.max(self.floor())];
    }

    /// What we said last, in the present kind of frame, did not reach the partner.
    fn not_heard(&mut self) {
        let place = self.place(self.way);
        // (nothing is sturdier than the last kind; by radio all three are one)
        if place + 1 >= self.ways().len() || self.ways()[place + 1] == self.way { return; }
        let falls = self.deaf.map_or(0, |d| (d.falls + 1).min(DEAF_FALLS));
        let floor = self.deaf.map_or(0, |d| d.floor).max(place + 1);
        self.deaf = Some(Deaf { floor, left: DEAF << falls, falls, level: self.level() });
    }

    /// ... and in the kind at `place` it did.
    fn was_heard(&mut self, place: usize) {
        self.deaf = self.deaf.filter(|d| place >= d.floor).map(|d| Deaf { left: d.left.saturating_sub(1), ..d });
    }

    /// The shortest kind of frame worth saying anything in. (A partner heard clearly louder than then has come nearer.)
    fn floor(&self) -> usize {
        self.deaf.filter(|d| d.left > 0 && !(d.level.is_finite() && self.level() > d.level + BETTER_DB)).map_or(0, |d| d.floor)
    }

    fn ways(&self) -> [Way; 3] {
        self.cfg.ways[self.kind as usize]
    }

    /// The place of a kind in this session's; one that is not its: the first.
    fn place(&self, way: Way) -> usize {
        self.ways().iter().position(|w| *w == way).unwrap_or(0)
    }

    /// What was said has no reply: how it is said again. After the first kind the second, 1.1 s longer, which passes a walk too; then the
    /// third, for the longest echoes and a weak signal; then these two by turns: what the first passes, one of them does (the author,
    /// 2026-12-27, DECISIONS J13; J10 said the first kind twice, for the only other one was four times as long).
    fn other_way(&mut self) {
        self.way = self.ways()[if self.place(self.way) == 1 { 2 } else { 1 }];
    }

    fn set_way(&mut self, way: Way) {
        self.way = self.ways()[self.place(way)];
    }

    /// The kind a new exchange begins in: the first; where the partner is heard only in a later one, HOPS exchanges in that
    /// and then one in the kind before it. Begun in the first every time, a walk lost each of them, both sides then said the long
    /// ones at once, and half the links broke (link_sim kinds, -2 dB).
    fn first_way(&mut self) {
        let floor = self.floor();
        if floor > 0 {
            (self.hops, self.way) = (0, self.ways()[self.passes.max(floor)]);
            return;
        }
        let stay = self.passes == 0 || self.hops < HOPS;
        self.hops = if stay && self.passes > 0 { self.hops + 1 } else { 0 };
        self.way = self.ways()[if stay { self.passes } else { self.passes - 1 }];
    }

    /// How much longer than an ordinary frame the partner's reply may be.
    fn longer_s(&self) -> f64 {
        self.ways()[self.passes.max(self.from_it)].longer_s().max(self.way.longer_s())
    }

    /// This session was called by us.
    pub fn caller(&self) -> bool {
        self.caller
    }

    /// How long after our end its reply may still come.
    fn reply_s(&self) -> f64 {
        self.cfg.reply_s(self.turn) + 2.0 * late_s(self.kind) + self.longer_s() + self.hop_late_s()
    }

    /// The short room block is told later than the rest: ours at the partner's, and its reply here.
    fn hop_late_s(&self) -> f64 {
        self.way.late_s() + self.ways()[self.passes.max(self.from_it)].late_s().max(self.way.late_s())
    }

    /// From a transmission's end until its receiver has told of it.
    fn decode_s(&self) -> f64 {
        self.cfg.decode_s + late_s(self.kind)
    }

    /// The partner is heard in this session: the link is made.
    fn surely(&mut self, now: f64) -> Vec<Do> {
        if self.sure { return vec![]; }
        (self.sure, self.tries, self.timer) = (true, 0, now + self.silence_s());
        for w in self.queue.iter_mut().filter(|w| w.to.is_empty()) { w.to.clone_from(&self.to); }
        vec![Do::Tell(Tell::Linked(self.to.clone()))]
    }

    /// The partner's last object is not whole yet.
    pub fn partner_open(&self) -> bool {
        self.last.is_some_and(|id| self.heard.get(&id).is_some_and(|&m| m > 0))
    }

    /// When our sound starts after the partner's end.
    fn after(&self, now: f64) -> f64 {
        now + self.turn - self.cfg.lead_s
    }

    /// The end of the partner's short text: `missing` of its frames were not heard, `here`: which were; `again`: the same text was whole here
    /// before (its receipt was lost), it is not told twice.
    pub fn text(&mut self, now: f64, session: u16, id: u16, (missing, here): (usize, u8), way: Way, snr_db: f64, again: bool) -> Vec<Do> {
        let until = self.sounded.take().unwrap_or(now);
        if session != self.session { return vec![]; }
        let old = self.is_old(until);
        // (one reply for one transmission, as in Station::data)
        if old && self.reply.is_none() && !self.parting() && self.told.is_some_and(|t| t.0 == id) {
            return if missing == 0 && !again && self.heard.insert(id, 0) != Some(0) { vec![Do::Tell(Tell::Received(id))] } else { vec![] };
        }
        self.follow(now, way, again && self.told.is_some_and(|t| t.0 == id));
        // (the numbers of texts come round again: another text is not the one that was here)
        if again { self.heard.insert(id, 0); } else { self.heard.remove(&id); }
        let mut lack = Lack::of(missing, TEXT_LETTERS);
        lack.map[0] = here;
        let lack = Some(lack);
        if self.parting() && self.reply.is_none() && !self.on_air {
            // (our goodbye was not heard: the receipt says it again)
            self.goodbyes -= 1;
            self.owe(now, id, lack);
            return if missing == 0 && self.heard.insert(id, 0) != Some(0) { vec![Do::Tell(Tell::Received(id))] } else { vec![] };
        }
        if matches!(self.state, State::Linked | State::Sending) {
            self.frame_heard(now, way, snr_db);
            self.choose_by_frame();
        }
        self.arrived(now, id, lack, &Blocks { until, ..Default::default() }, old)
    }

    /// The end of a burst of the partner's object: what is still missing (None: nothing came of it), and its blocks.
    pub fn data(&mut self, now: f64, id: u16, lack: Option<Lack>, blocks: &Blocks) -> Vec<Do> {
        if self.parting() && !self.on_air {
            // our user said goodbye while the partner was sending this, or it did not hear that
            if self.reply.is_none() { self.goodbyes -= 1; }
            let missing = lack.map_or(NOTHING as usize, |l| l.missing);
            self.owe(now, id, lack);
            return if missing == 0 && self.heard.insert(id, 0) != Some(0) { vec![Do::Tell(Tell::Received(id))] } else { vec![] };
        }
        if !matches!(self.state, State::Linked | State::Sending) { return vec![]; }
        let old = blocks.until > 0.0 && self.is_old(blocks.until);
        // One reply for one transmission: we have told the partner of this object since that sound, and it goes on by that. A second receipt
        // sounded over its next burst (run 64, 66, 74, 75). What came of it goes into the next receipt
        if old && self.reply.is_none() && self.told.is_some_and(|t| t.0 == id) {
            let missing = lack.map_or(NOTHING as usize, |l| l.missing);
            let before = self.heard.insert(id, missing);
            if !blocks.snrs.is_empty() {
                // (the ask took it for lost)
                if 2 * blocks.came >= blocks.of { (self.failed, self.falls) = (None, 0); }
                self.choose(blocks, lack);
            }
            return if missing == 0 && before != Some(0) { vec![Do::Tell(Tell::Received(id))] } else { vec![] };
        }
        // (sent again though we said that it is whole: that was not heard. Else as at the start of any exchange. Run 81: a picture sent once
        // more, long whole and forgotten here; asked for it we had said "nothing", the partner sent it as it should, and room-fsk16 followed)
        let told = self.told.take();
        if told.is_some_and(|t| t.0 == id) && self.told_whole && self.heard.get(&id) == Some(&0) {
            self.not_heard();
            self.other_way();
        } else {
            // (it goes on without a question: our receipt was heard, and in a shorter kind that says it passes again. Run 62: after one
            // call in the slow kind the receipts of a whole session came in it by turns, 6 s each)
            if told.is_some() {
                self.passes = self.passes.min(self.place(self.way));
                self.was_heard(self.place(self.way));
            }
            self.first_way();
        }
        let mut out = self.arrived(now, id, lack, blocks, old);
        // (sent again without a question)
        if lack.is_some_and(|l| l.missing == 0) && self.settled.remove(&id) { out.push(Do::Tell(Tell::Again(id))); }
        out
    }

    /// `old`: [`Station::is_old`].
    fn arrived(&mut self, now: f64, id: u16, lack: Option<Lack>, blocks: &Blocks, old: bool) -> Vec<Do> {
        if !matches!(self.state, State::Linked | State::Sending) { return vec![]; }
        if !old { self.turn_back(now); }
        (self.used, self.heard_at, self.tries, self.partner_first) = (now, now, 0, false);
        let mut out = self.surely(now);
        let missing = lack.map_or(NOTHING as usize, |l| l.missing);
        self.told = None;
        self.checking = false;
        self.heard(now);
        if !std::mem::take(&mut self.beside_comes) { self.settle(id); }
        let before = self.heard.insert(id, missing);
        self.last = Some(id);
        self.choose(blocks, lack);
        self.owe(now, id, lack);
        if missing == 0 && before != Some(0) { out.push(Do::Tell(Tell::Received(id))); }
        out
    }

    /// The step the partner is told to send at, after a burst of it that left `lack`.
    fn choose(&mut self, b: &Blocks, lack: Option<Lack>) {
        if b.snrs.is_empty() {
            if b.step.is_some() && b.came == 0 { self.nothing_came(b.step, true); }
            return;
        }
        for &t in &b.turns { self.feels(Some(t)); }
        let all = &self.cfg.ladders[self.kind as usize];
        // (the burst's own rungs: the partner may not have heard of the others)
        let of = b.step.map_or(self.tell_moves, |at| if at <= 1 { self.tell_moves } else { all[at].moves });
        if self.moving && !of && b.step.is_some_and(|at| at > 1) {
            // A step for a still phone amid a movement: it stays while it brings more than the best of those for one that moves.
            // Its SNR says nothing
            let at = b.step.expect("above");
            let top = all.iter().filter(|s| s.moves).map(Step::speed).fold(0.0, f64::max);
            if all[at].speed() * b.came as f64 > top * b.of as f64 { self.tell_step = at as u8; return; }
        }
        if self.moving != self.tell_moves { self.other_rungs(); }
        let all = &self.cfg.ladders[self.kind as usize];
        let set = rungs(all, self.tell_moves);
        let ladder: Vec<Step> = set.iter().map(|&i| all[i].clone()).collect();
        let mut now_db = b.snrs.clone();
        now_db.sort_by(f64::total_cmp);
        let now_db = now_db[now_db.len() / 2];
        let whole = b.of > 0 && b.came == b.of;
        let at = b.step.and_then(|at| set.iter().position(|&i| i == at));
        if self.moving {
            // By the frames' SNR, and what comes through. (The blocks' is too low amid a movement, but for M-FSK's: more than the last
            // frame said is news)
            self.frame_db = self.frame_db.max(now_db);
            let mut step = step_for(&ladder, self.frame_db, self.cfg.margin_db / 2.0) as usize;
            self.failed = self.failed.and_then(|f| (f.left > 1).then_some(Failed { left: f.left - 1, ..f }));
            if let Some(at) = at {
                if 2 * b.came < b.of && at > 0 { self.failed = Some(Failed { step: at, left: FAILED_BURSTS, at_db: self.frame_db }); }
                // (what came says more than a frame: a room's echo lets that read no more than 10-13 dB, and the faster of the two steps needs
                // 12.6 with its margin. It was never told there, however good the channel, link_sim room held)
                if at > step && ladder[at].speed() * b.came as f64 > ladder[step].speed() * b.of as f64 { step = at; }
                if at > 1 && 2 * b.came >= b.of { self.falls = 0; }
                // ... so after a burst that came whole it is tried, when that saves more than a wrong try costs
                let next = at + 1;
                let pays = |l: Lack| l.symbol == ladder[at].symbol && next < ladder.len() && ladder[at].seconds(l.missing) - ladder[next].seconds(l.missing) > self.short_s() + self.reply_s();
                if whole && step == at && at > 1 && lack.is_some_and(pays) && self.frame_db >= ladder[next].need_db - TRIAL_MOVES_DB { step = next; }
            }
            if let Some(f) = self.failed { step = step.min(f.step - 1); }
            self.tell_step = set[step] as u8;
            return;
        }
        // (a few words went at a sturdier step than the one told, as loud as its modem can tell: nothing is new of the channel)
        if whole && at.is_some_and(|at| set[at] < self.tell_step as usize && now_db > ladder[at].ceiling_db() - CEILING_DB) {
            // (but what was known may be out of date; this block says that the channel is at least so good)
            if self.snrs.iter().any(|s| self.fallen(s.2) > 0.0) {
                let step = step_by_yield(&ladder, self.snrs_now().into_iter().map(|db| db.max(now_db)), self.cfg.margin_db / 2.0) as usize;
                self.tell_step = self.tell_step.min(set[step.max(at.expect("above"))] as u8);
            }
            return;
        }
        // A block at the ceiling of its modem said "at least this". When a denser modem has told more, it no longer speaks against the
        // steps above that ceiling (run 63: the 7 blocks of a QPSK picture at 30.5 dB kept 256QAM, 31.1, away for a whole picture)
        let most = b.step.map_or(f64::INFINITY, |at| all[at].ceiling_db());
        self.snrs.retain(|&(db, of, ..)| of >= most || db <= of - CEILING_DB || db >= now_db);
        let level = self.level();
        self.before_fall = None;
        // (two bursts in a row so much better than blocks of over a minute ago: the channel is another. Run 80: 14 dB, and eight blocks at 5
        // kept the slow step)
        let low = b.snrs.iter().copied().fold(f64::INFINITY, f64::min);
        if let Some(last) = self.last_low.replace(low) {
            let old = self.heard_end - FRAMES_S;
            self.snrs.retain(|s| s.0 >= low.min(last) - FELL_DB || s.3 > old);
        }
        self.snrs.extend(b.snrs.iter().map(|&db| (db, most, level, self.heard_end)));
        while self.snrs.len() > SNRS { self.snrs.pop_front(); }
        // (and at once when the channel is clearly better than it was then: run 55 sent two pictures at a third of the speed
        // because of a burst lost at 7 dB, with 24 there again)
        self.failed = self.failed.and_then(|f| (f.left > 1 && now_db < f.at_db + BETTER_DB).then_some(Failed { left: f.left - 1, ..f }));
        let mut step = step_by_yield(&ladder, self.snrs_now().into_iter(), self.cfg.margin_db / 2.0) as usize;
        if let Some(at) = at {
            if 2 * b.came < b.of {
                let alone = b.snrs.len() == 1 && self.lone != Some(at);
                let left = if self.trial == Some(at) { u32::MAX } else if alone { 1 } else { FAILED_BURSTS };
                if b.snrs.len() == 1 { self.lone = Some(at); }
                // (movement spoils the SNR of the burst it breaks, not that of a frame beside it: what a frame said then is no news later)
                if at > 0 { self.failed = Some(Failed { step: at, left, at_db: now_db.max(self.frame_db) }); }
                self.came = self.came.filter(|&c| c < at);
            } else {
                self.came = self.came.max(Some(at));
                self.lone = self.lone.filter(|&l| l != at);
            }
            // (of a wider band nothing is known until something came in it: its slowest modem first)
            let from = at.max(1).min(ladder.len() - 1);
            let wider = (from..ladder.len()).find(|&i| ladder[i].band_db > ladder[from].band_db + 2.0);
            if let Some(wider) = wider.filter(|&w| self.came.is_none_or(|c| c < w)) { step = step.min(wider); }
            // (1024QAM asks for more than an SNR says: a flat, still channel. The step before it comes first)
            let last = ladder.len() - 1;
            if crate::modems::modulation(&ladder[last].modem) == "1024qam" && self.came.is_none_or(|c| c + if self.kind == KIND_AIR && now_db >= ladder[last].need_db + JUMP_DB { 2 } else { 1 } < last) { step = step.min(last - 1); }
            // (what was lost of this one costs more than it is faster than the one before)
            if at > 0 && step >= at && ladder[at].speed() * (b.came as f64) < ladder[at - 1].speed() * b.of as f64 { step = at - 1; }
            // a step that has just come without a loss is not too fast, whatever its SNR; and after enough of it the next one
            self.clean = if !whole { (0, 0) } else if self.clean.1 == at { (self.clean.0 + b.snrs.len(), at) } else { (b.snrs.len(), at) };
            if whole {
                step = step.max(at);
                let near = |i: usize| now_db >= needs(&ladder, i, self.cfg.margin_db / 2.0, 0.0) - TRIAL_DB;
                let pays = |i: usize| lack.is_some_and(|l| l.symbol == ladder[i].symbol && ladder[i].is_long(l.missing, self.short_s())
                    && ladder[at].seconds(l.missing) - ladder[i].seconds(l.missing) > self.short_s() + self.reply_s());
                if step == at && self.clean.0 >= CLEAN_BLOCKS && at + 1 < ladder.len() && near(at + 1) && pays(at + 1) { (step, self.trial) = (at + 1, Some(at + 1)); }
            }
        }
        if let Some(f) = self.failed { step = step.min(f.step - 1); }
        self.tell_step = set[step] as u8;
    }

    /// Seconds of the burst that tries a step: two turns.
    fn short_s(&self) -> f64 {
        2.0 * (self.reply_s() + self.turn)
    }

    /// Our transmission has ended.
    pub fn sent(&mut self, now: f64) {
        (self.on_air, self.used) = (false, now);
        let said_whole = std::mem::take(&mut self.said_whole);
        self.told_last = self.told.is_some_and(|t| t.1.is_infinite());
        if let Some(t) = self.told.as_mut().filter(|_| self.told_last) { t.1 = now; }
        let beside = std::mem::take(&mut self.beside_on_air);
        let ring = std::mem::take(&mut self.ring_on_air);
        self.timer = match self.state {
            State::Sending if beside => now + self.wait(),
            // (what ended was the goodbye of the call before)
            State::Calling if self.tries == 0 => now,
            State::Calling if self.rung || self.tries >= self.calls() => now + RING_S + CALL_LONGER_S,
            State::Calling => now + self.ring_wait_s() + CALL_RANDOM * self.rng.uniform() * self.cfg.frame_s,
            // (what ended says that we ring, our user has answered meanwhile)
            State::Linked if !self.sure && ring => now + self.turn,
            State::Linked if !self.sure => now + self.cfg.frame_s + self.wait(),
            // ours is unanswered and the partner has just sent its own: they met, it did not hear ours. It listens now and
            // lets us go first (`want`): ours once more at once
            State::Sending if said_whole && self.out.as_ref().is_some_and(|o| !o.burst) => now + AGAIN_S,
            State::Sending if self.out.as_ref().is_some_and(|o| !o.burst) => now + self.wait(),
            // both have an object open: we have just told the partner what it lacks, so it goes on now, we after it
            State::Sending if self.partner_open() => now + 2.0 * self.reply_s(),
            State::Sending => now,
            // the first word is ours, or the partner goes on: then we start only when it does not
            State::Linked if self.pinging() => now + self.wait(),
            State::Linked if self.checking => now + if self.tries < CHECKS_AT_ONCE || !self.idle() { self.wait() } else { (CHECK_GAP_S * self.of_usual()).max(self.wait()) },
            State::Linked if self.idle() => now + self.silence_s(),
            // the partner's object is not whole yet: it goes on first, we wait for it to end or to vanish
            State::Linked if self.partner_open() => now + 3.0 * self.reply_s(),
            State::Linked if self.partner_first => now + self.reply_s(),
            State::Linked => now + self.turn,
            State::Idle => if self.parting() { now + self.wait() } else { f64::INFINITY },
            // (a Bye may still be going out when the next call comes: the card's own time stays)
            State::Ringing => self.timer,
        };
        // Whose turn it is now, whatever came while we spoke: an answer to an earlier question is none to this one (run 64)
        let (asks, lacks) = (std::mem::take(&mut self.asks), std::mem::take(&mut self.said_lacks));
        if matches!(self.state, State::Linked | State::Sending) && self.sure {
            self.theirs = if asks { if self.state == State::Sending { self.timer } else { now + self.wait() } }
                else if lacks { now + if self.state == State::Sending { 2.0 } else { 3.0 } * self.reply_s() }
                else { f64::NEG_INFINITY };
        }
    }

    /// Time goes on: call it at [`Station::due`].
    pub fn tick(&mut self, now: f64) -> Vec<Do> {
        if now < self.due() { return vec![]; }
        self.aired_at = now;
        if let Some((_, f)) = self.reply.take() {
            // the partner's object goes on after this receipt, for minutes perhaps: our short text goes with it, not after
            // all that (the author, 2026-12-25). It stays in the queue until its own receipt is here
            if let (Frame::Receipt { session, id, missing: missing @ 1.., symbol, step, moves, last: false, map, .. }, State::Linked | State::Sending, Some(text)) = (&f, self.state, self.next_text()) {
                let f = Frame::Receipt { session: *session, id: *id, missing: *missing, symbol: *symbol, step: *step, moves: *moves, want: true, last: false, more: true, map: *map };
                let way = self.way;
                self.aired(text);
                self.put(f.clone());
                return vec![Do::SendText(f, way, text)];
            }
            return self.put(f);
        }
        match self.state {
            State::Calling if !self.rung && self.tries < self.calls() => {
                self.tries += 1;
                if self.tries > 1 { self.other_way(); }
                self.put(Frame::Call { session: self.session, kind: self.kind, pause: pause_code(self.cfg.turn_s), closes: self.close, last: self.tries == self.calls(), from: self.name.clone(), to: self.to.clone() })
            }
            State::Calling => self.give_up(Tell::NoAnswer),
            State::Ringing => self.missed(false),
            State::Linked if !self.sure && self.tries < ANSWER_TRIES => {
                self.tries += 1;
                if self.tries > 1 { self.other_way(); }
                let f = self.answer_frame();
                self.put(f)
            }
            State::Linked if !self.sure => self.give_up(Tell::NoAnswer),
            // (between two bursts of our own object: that goes on from where it was)
            State::Sending if self.ping.is_some() && self.out.as_ref().is_some_and(|o| o.burst && !o.text && o.probe.is_none()) => {
                let o = self.out.take().expect("above");
                self.beside = None;
                self.queue.push_front(Wait { id: o.id, bytes: o.bytes, begun: true, text: false, words: o.words, aired: false, to: self.to.clone(), kept: Some((o, self.stalls)), probe: None });
                self.state = State::Linked;
                self.ask_ping(now)
            }
            State::Linked if self.ping.is_some() => self.ask_ping(now),
            State::Linked => match self.next().and_then(|i| self.queue.remove(i)) {
                Some(w) => self.start(now, w),
                None if self.kind == KIND_RADIO => self.give_up(Tell::Ended),
                None if self.tries < CHECK_TRIES => {
                    if self.tries == 0 { self.first_way(); } else { self.other_way(); }
                    (self.tries, self.checking) = (self.tries + 1, true);
                    self.ask(now, CHECK_ID)
                }
                None => self.give_up(Tell::Lost),
            },
            // (our own object's next burst can be a minute: a short text goes before it, once for each)
            State::Sending if self.out.as_ref().is_some_and(|o| o.burst && !o.text) && self.next_words().is_some_and(|i| self.queue[i].text && self.beside != Some(self.queue[i].id)) => {
                let id = self.next_text().expect("above");
                (self.beside, self.beside_on_air, self.on_air, self.said, self.asks) = (Some(id), true, true, true, true);
                self.aired(id);
                vec![Do::Text { id, way: self.way, here: 0 }]
            }
            // (a longer one is an object itself: ours waits for it to be whole there, and goes on from where it was)
            State::Sending if self.out.as_ref().is_some_and(|o| o.burst && !o.text && !o.words) && self.next_words().is_some_and(|i| self.queue[i].words) => {
                let w = self.next_words().and_then(|i| self.queue.remove(i)).expect("above");
                let o = self.out.take().expect("above");
                self.beside = None;
                self.queue.push_front(Wait { id: o.id, bytes: o.bytes, begun: true, text: false, words: false, aired: false, to: self.to.clone(), kept: Some((o, self.stalls)), probe: None });
                self.start(now, w)
            }
            State::Sending if self.out.as_ref().is_some_and(|o| o.burst) => { self.beside = None; self.burst() }
            State::Sending if self.tries < TRIES || now < self.heard_at + self.cfg.burst_s + TAIL_S + self.reply_s() => {
                self.tries += 1;
                // (after data a new exchange begins)
                if self.said { self.other_way(); } else { self.first_way(); }
                let o = self.out.as_ref().expect("Sending has an object");
                if o.text { return self.burst(); }
                let id = o.id;
                self.ask(now, id)
            }
            State::Sending => self.unsent(),
            State::Idle => match self.farewell.clone().filter(|_| self.parting() && self.tries < GOODBYE_AGAIN) {
                Some(f) => {
                    self.tries += 1;
                    self.other_way();
                    self.put(f)
                }
                None => {
                    (self.goodbyes, self.timer) = (0, f64::INFINITY);
                    vec![]
                }
            },
        }
    }

    // ---- inside

    /// Our object `w` goes now: asked for first when some of it may be there, or from where it was put off.
    fn start(&mut self, now: f64, w: Wait) -> Vec<Do> {
        self.first_way();
        (self.state, self.tries, self.heard_at, self.checking) = (State::Sending, 0, now, false);
        // (words go at once, however long nothing was heard: 5 s instead of 10 where the channel is as it was, and one try lost costs about what the
        // question does; J22)
        let words = w.words && self.kind == KIND_AIR;
        let ask = w.probe.is_none() && (w.begun || !words && now > self.heard_end + IDLE_S) && !w.text && w.kept.is_none();
        let new = Out { id: w.id, bytes: w.bytes, text: w.text, words: w.words, missing: None, symbol: None, burst: !ask, here: 0, step: None, walks: false, sent: 0, dull: 0, probe: w.probe };
        let (o, stalls) = w.kept.unwrap_or((new, 0));
        (self.out, self.stalls) = (Some(o), stalls);
        if ask { self.ask(now, w.id) } else { self.burst() }
    }

    /// `partner_turn`: the caller's pause (ours to call: not known yet).
    fn open(&mut self, session: u16, caller: bool, kind: u8, partner_turn: f64) {
        (self.caller, self.sure, self.kind) = (caller, false, kind);
        let own = pause_s(pause_code(self.cfg.turn_s));
        (self.turn, self.call_turn) = (own.max(partner_turn), if caller { own } else { partner_turn });
        (self.session, self.tries, self.out, self.reply, self.last, self.goodbyes, self.left, self.quit) = (session, 0, None, None, None, 0, false, false);
        self.heard.clear();
        self.settled.clear();
        self.fresh();
        (self.call_again, self.rung) = (false, false);
        (self.said, self.passes, self.hops, self.told, self.theirs) = (false, 0, 0, None, f64::NEG_INFINITY);
        self.from_it = 0;
        self.first_way();
        (self.send_step, self.tell_step, self.checking, self.heard_end) = (0, 0, false, f64::NEG_INFINITY);
        (self.send_moves, self.stalls_before) = (false, 0);
    }

    /// Objects waiting are kept for the next link with the same partner; the one on its way goes back to the front.
    fn close(&mut self) {
        for w in &mut self.queue { w.kept = None; }
        // (a test of the channel ends with the link)
        self.queue.retain(|w| w.probe.is_none());
        if let Some(o) = self.out.take().filter(|o| o.probe.is_none()) { self.queue.push_front(Wait { id: o.id, bytes: o.bytes, begun: true, text: o.text, words: o.words, kept: None, aired: false, to: self.to.clone(), probe: None }); }
        (self.state, self.timer, self.reply, self.goodbyes, self.left, self.quit, self.checking) = (State::Idle, f64::INFINITY, None, 0, false, false, false);
        self.ping = None;
        self.theirs = f64::NEG_INFINITY;
    }

    /// The partner does not answer for our object: its user decides whether it goes once more (the author, 2026-12-30).
    fn unsent(&mut self) -> Vec<Do> {
        let id = self.out.as_ref().map(|o| o.id);
        self.close();
        id.map(|id| Do::Tell(Tell::Unsent(id))).into_iter().chain([Do::Tell(Tell::Lost)]).collect()
    }

    fn give_up(&mut self, why: Tell) -> Vec<Do> {
        self.close();
        vec![Do::Tell(why)]
    }

    /// The next question of a ping; after the last one it had no reply, and the link stays.
    fn ask_ping(&mut self, now: f64) -> Vec<Do> {
        let (said, _) = self.ping.expect("a ping");
        if said >= PINGS {
            self.ping = None;
            self.timer = self.next_start(now, false);
            return vec![Do::Tell(Tell::Pinged(None))];
        }
        self.ping = Some((said + 1, now));
        self.checking = false;
        self.way = self.ways()[said as usize];
        self.ask(now, CHECK_ID)
    }

    fn ask(&mut self, now: f64, id: u16) -> Vec<Do> {
        self.put(Frame::Ask { session: self.session, id, silent: (now - self.heard_end).min(255.0) as u8 })
    }

    fn put(&mut self, f: Frame) -> Vec<Do> {
        (self.on_air, self.said) = (true, true);
        // (its end: Station::sent)
        if let Frame::Receipt { id, .. } = f { self.told = Some((id, f64::INFINITY)); }
        self.said_whole = matches!(f, Frame::Receipt { missing: 0, .. });
        if let Frame::Receipt { missing, .. } = f { self.told_whole = missing == 0; }
        self.asks = matches!(f, Frame::Ask { .. });
        self.ring_on_air = matches!(f, Frame::Rings { .. });
        // (whoever hears it calls no more by itself)
        if self.ring_on_air { self.call_again = false; }
        self.said_lacks = matches!(f, Frame::Receipt { missing: 1.., id, .. } if id != CHECK_ID);
        if self.state == State::Idle { self.farewell = Some(f.clone()); }
        vec![Do::Send(f, self.way)]
    }

    /// Until we ask again: a frame longer for the one who was called: when both ask at once, the caller's next ask is
    /// heard (chance alone let two stations miss each other ten times running). The same for every try: longer with each,
    /// a caller one try ahead waited just as long as the called, and their short texts met six times (link_sim texts).
    fn wait(&mut self) -> f64 {
        let random = self.rng.uniform();
        self.wait_of(random)
    }

    /// ... with that `random` part of it, 0 to 1.
    fn wait_of(&self, random: f64) -> f64 {
        let frame_s = self.cfg.frame_s + self.longer_s();
        let second = if self.caller { 0.0 } else { frame_s + 2.0 * self.decode_s() };
        self.reply_s() + second + random * frame_s
    }

    /// When our next object may start: at once, or after the partner had time to begin.
    fn next_start(&self, now: f64, partner_first: bool) -> f64 {
        let first = if partner_first { self.reply_s() } else { self.turn - self.cfg.lead_s };
        now + if self.idle() { self.silence_s() } else { first }
    }

    fn answer_frame(&self) -> Frame {
        Frame::Answer { session: self.session, step: self.tell_step, pause: pause_code(self.cfg.turn_s), closes: self.close, want: self.next().is_some(), from: self.name.clone() }
    }

    fn owe(&mut self, now: f64, id: u16, lack: Option<Lack>) {
        self.lacks = lack.map(|l| (id, l.missing, l.symbol));
        let missing = lack.map_or(NOTHING, |l| l.missing.min(NOTHING as usize - 1) as u16);
        let f = Frame::Receipt { session: self.session, id, missing, symbol: lack.map_or(0, |l| l.symbol.min(255) as u8), step: self.tell_step, moves: self.moves(),
                                 want: (self.next().is_some() || self.out.is_some()) && self.state != State::Idle, last: self.state == State::Idle, more: false, map: lack.map_or(NO_MAP, |l| l.map) };
        self.reply = Some((self.after(now), f));
    }

    #[allow(clippy::too_many_arguments)]
    fn called(&mut self, now: f64, session: u16, kind: u8, turn: f64, last: bool, from: &str, to: &str, way: Way, snr_db: f64) -> Vec<Do> {
        // (a ladder of a newer app: there is nothing to talk with)
        let Some(ladder) = self.cfg.ladders.get(kind as usize) else { return vec![] };
        if !to.is_empty() && !same_name(to, &self.name) { return vec![]; }
        let still: Vec<Step> = ladder.iter().filter(|s| !s.moves).cloned().collect();
        let step = step_for(&still, snr_db, self.cfg.margin_db);
        self.call_at = now;
        self.frame_heard(now, way, snr_db);
        // the step to send at until the partner tells one: it hears us about as we hear it, a step less to be safe
        let guess = step.saturating_sub(1);
        match self.state {
            State::Idle if self.quit && session == self.session => {
                self.no_link(now, way);
                vec![]
            }
            State::Idle => {
                self.open(session, false, kind, turn);
                (self.state, self.to, self.timer, self.tell_step) = (State::Ringing, from.into(), now + RING_S, step);
                self.send_step = guess;
                self.set_way(way);
                self.ring(now, to.is_empty(), last);
                vec![Do::Tell(Tell::Ringing(from.into()))]
            }
            State::Ringing if session == self.session => {
                self.timer = now + RING_S;
                self.set_way(way);
                self.ring(now, to.is_empty(), last);
                vec![]
            }
            // it gave that call up, we did not hear so, and it calls anew: answered as the old one, nobody was there
            State::Ringing if !from.is_empty() && same_name(from, &self.to) => {
                self.open(session, false, kind, turn);
                (self.state, self.timer, self.tell_step, self.send_step) = (State::Ringing, now + RING_S, step, guess);
                self.set_way(way);
                self.ring(now, to.is_empty(), last);
                vec![]
            }
            // it waits for our answer, or did not hear it
            State::Linked if session == self.session => {
                self.call_again = false;
                self.follow(now, way, self.said);
                self.reply = Some((self.after(now), self.answer_frame()));
                vec![]
            }
            // both call each other, both users have said yes: the smaller session number is the link's. Without that
            // rule two calls sent within a second each took the other's session, and neither link was made
            State::Calling if (self.to.is_empty() || same_name(from, &self.to)) && session < self.session => {
                self.open(session, false, kind, turn);
                self.to = from.into();
                self.set_way(way);
                (self.state, self.timer, self.tell_step, self.send_step) = (State::Linked, f64::INFINITY, step, guess);
                self.reply = Some((self.after(now), self.answer_frame()));
                vec![]
            }
            // our partner lost the link, we did not notice yet: its user calls again, ours has already said yes to it
            State::Linked | State::Sending if same_name(from, &self.to) => {
                self.close();
                self.open(session, false, kind, turn);
                self.set_way(way);
                (self.state, self.timer, self.tell_step, self.send_step) = (State::Linked, f64::INFINITY, step, guess);
                self.reply = Some((self.after(now), self.answer_frame()));
                vec![]
            }
            _ => vec![],
        }
    }

    /// A burst of ours has its receipt; `lost`: the step of one that brought nothing. That step is left alone until
    /// FAILED_BURSTS others got through or the partner is heard clearly better, and then tried by a short burst. (Not the two
    /// at the bottom: those follow each other, [`Station::burst`].)
    fn remember(&mut self, lost: Option<usize>) {
        match lost.filter(|s| *s > 1) {
            Some(step) => {
                self.lost = Some(Failed { step, left: FAILED_BURSTS, at_db: self.frame_db });
                self.proved = self.proved.map(|p| p.min(step - 1));
            }
            None if lost.is_some() => {}
            None => self.lost = self.lost.and_then(|f| (f.left > 1 && self.frame_db < f.at_db + BETTER_DB).then_some(Failed { left: f.left - 1, ..f })),
        }
    }

    /// How many blocks the partner's burst of object `id` at `step` has, by what we told it is missing (it reckons the same way, [`Station::burst`]);
    /// None: we have told it nothing of that object.
    pub fn blocks_due(&self, id: u16, step: usize) -> Option<usize> {
        let s = self.ladder().get(step)?;
        let (_, missing, _) = self.lacks.filter(|l| l.0 == id && l.1 > 0 && l.1 < NOTHING as usize && l.2 == s.symbol)?;
        let packets = (missing + (missing as f64 * self.cfg.extra).ceil() as usize).max(s.least);
        let most = s.at_most(self.cfg.burst_s, packets);
        Some((s.whole(packets) / s.per_block).clamp(1, most))
    }

    /// The partner names a step for our data. Of the rungs we are not on: what our bursts said does not count there. Its place,
    /// and are they others.
    fn advised(&mut self, step: u8) -> (usize, bool) {
        self.send_step = step;
        let all = &self.cfg.ladders[self.kind as usize];
        let moves = if step <= 1 { self.send_moves } else { all.get(step as usize).is_some_and(|s| s.moves) };
        let others = moves != self.send_moves;
        if others {
            (self.send_moves, self.stalls_before) = (moves, self.stalls);
            (self.lost, self.proved, self.fell) = (None, None, None);
            if let Some(o) = self.out.as_mut() { o.step = o.step.map(|s| s.min(1)); }
        }
        (self.rung(), others)
    }

    /// The place of the step told to us among the rungs we are on.
    fn rung(&self) -> usize {
        let set = rungs(self.ladder(), self.send_moves);
        set.iter().rposition(|&i| i <= self.send_step as usize).unwrap_or(0)
    }

    fn receipt(&mut self, now: f64, id: u16, lack: Lack, step: u8, want: bool) -> Vec<Do> {
        let known = self.ladder().iter().any(|s| s.symbol == lack.symbol);
        let (rung, others) = self.advised(step);
        let Lack { missing, symbol, map } = lack;
        // a short text that went beside an object (Station::tick)
        if missing == 0 && self.out.as_ref().is_none_or(|o| o.id != id) && self.queue.iter().any(|w| w.id == id && w.text) {
            self.drop_waiting(id);
            self.timer = match self.state {
                State::Sending => self.after(now),
                _ if self.idle() => now + self.silence_s(),
                _ => now + 3.0 * self.reply_s(),
            };
            return vec![Do::Tell(Tell::Delivered(id))];
        }
        let Some(o) = self.out.as_mut().filter(|o| o.id == id) else { return vec![] };
        // (data over the slowest step came: our frames of the first kind, 6 dB sturdier than any of those, do too. Run 78: after a whole
        // burst of room-qpsk-x3 the next words took 5.5 s in the slowest kind, as before it)
        let came = missing == 0 || known && missing != NOTHING as usize && o.missing.is_none_or(|m| missing < m);
        if came && o.step.is_some_and(|s| s > 0) { (self.passes, self.hops, self.deaf) = (0, 0, None); }
        if missing == 0 {
            self.proved = self.proved.max(o.step);
            self.out = None;
            self.remember(None);
            (self.state, self.tries) = (State::Linked, 0);
            self.timer = self.next_start(now, want);
            return vec![Do::Tell(Tell::Delivered(id))];
        }
        // told already and not acted on yet, or said before the burst that is on air now: the same word once more. Taken
        // for a new one it "brought nothing": a slower step, and the next burst at once, over its receipt (run 50)
        if o.burst || self.on_air { return vec![]; }
        if o.probe.is_some() {
            self.out = None;
            (self.state, self.tries) = (State::Linked, 0);
            self.timer = self.next_start(now, want);
            return vec![Do::Tell(Tell::Probed(id))];
        }
        // (packets of a size we do not send: as if nothing were there)
        let left = (missing != NOTHING as usize && known).then_some(missing);
        // (a few repair packets for the last missing ones can all come and say nothing new: each does once in 2^missing. The partner
        // answered that burst itself and names no slower step: it is taken for that. Taken for a step that fails, 12 kB went by
        // narrow-qpsk in 107 s for 27, run 64)
        let same = left.is_some() && left == o.missing && o.symbol == Some(symbol);
        let dull = same && self.unasked && missing * o.sent <= DULL_BITS && o.dull < DULL && o.step.is_some_and(|s| s <= rung);
        if left.is_some() && !same { (self.stalls, o.dull) = (0, 0); } else if dull { o.dull += 1; } else if o.step.is_some() { self.stalls += 1; }
        // (that burst went at a step of the rungs before)
        if others { self.stalls_before = self.stalls; }
        (o.missing, o.burst) = (left, true);
        if o.text { o.here = map[0]; }
        if left.is_some() {
            o.symbol = Some(symbol);
            if o.step.is_some() && self.stalls == 0 { self.proved = self.proved.max(o.step); }
        }
        if o.step.is_some_and(|s| s > 1) { self.fell = (self.stalls > 0).then_some((0, 0)); }
        let (step, bytes) = (o.step, o.bytes);
        // (a partner that names a slower step than the burst's has heard it go, and knows best when to try that step again. With a memory
        // of our own beside it room-bpsk waited 54 s more than the partner had asked for, run 63)
        let knows = self.stalls > 0 && step.is_some_and(|s| rung < s);
        if !knows { self.remember(step.filter(|_| self.stalls > 0)); }
        let of = left.map(|m| (m, bytes.div_ceil(symbol).max(m)));
        if self.stalls > STALLS { return self.unsent(); }
        self.timer = self.after(now);
        of.map(|(missing, of)| Do::Tell(Tell::Lacks { id, missing, of, map })).into_iter().collect()
    }

    /// The next packets of our object: those missing and a few more, whole blocks, at most burst_s of them.
    fn burst(&mut self) -> Vec<Do> {
        self.asks = true;
        let all = &self.cfg.ladders[self.kind as usize];
        let set = rungs(all, self.send_moves);
        let ladder: Vec<&Step> = set.iter().map(|&i| &all[i]).collect();
        let (short, rung) = (self.short_s(), self.rung());
        let o = self.out.as_mut().expect("Sending has an object");
        if let Some(p) = o.probe {
            (o.burst, self.on_air, self.said) = (false, true, false);
            return vec![Do::Data { id: o.id, packets: all[p as usize].per_block, step: p, fresh: true }];
        }
        if o.text {
            (o.burst, self.on_air, self.said) = (false, true, true);
            return vec![Do::Text { id: o.id, way: self.way, here: o.here }];
        }
        // (a burst that brought nothing was perhaps not heard at all, and then the partner's advice is an old one: a step
        // slower for every such burst)
        if self.stalls < self.stalls_before { self.stalls_before = 0; }
        let quick = (o.words && self.kind == KIND_AIR && !self.send_moves).then_some(WORDS_STEP);
        let rung = quick.map_or(rung, |q| rung.min(q));
        let top = rung.saturating_sub((self.stalls - self.stalls_before) as usize);
        let top = self.lost.map_or(top, |f| top.min(f.step - 1));
        // the two steps at the bottom live through different things (the slowest also through a walk): one that brought nothing
        // is followed by the other, and what was changed for the slowest stays there while the SNR says no more than these two
        let top = match o.step {
            _ if top > 1 || ladder[0].symbol != ladder[1].symbol => { o.walks = false; top }
            Some(last) if last <= 1 && self.stalls > 0 => { o.walks = last == 1; 1 - last }
            _ if o.walks => 0,
            _ => top,
        };
        let fits = |i: &usize| o.symbol.is_none_or(|s| s == ladder[*i].symbol);
        // (an object of one packet: every packet is that one)
        let one = |s: &Step| o.bytes <= s.symbol;
        let packets = |s: &Step, missing: usize| {
            let n = if one(s) { 1 } else { (missing + (missing as f64 * self.cfg.extra).ceil() as usize).max(s.least) };
            let words = quick.filter(|&q| std::ptr::eq(s, ladder[q])).and_then(|_| crate::tx::LINK_WORDS.into_iter().find(|&d| d >= n));
            words.unwrap_or_else(|| s.whole(n))
        };
        // the step told, or the nearest slower one with this object's packets; is there none (the channel got worse
        // than their code allows), the slowest with them, and after two bursts for nothing the step told
        let go_on = (0..=top).rev().find(fits).or_else(|| (self.stalls < 2).then(|| (0..ladder.len()).find(fits)).flatten()).unwrap_or(top);
        // packets of another size do not add to those there: the object anew at the step told when nothing is there, or
        // when the rest takes ANEW times longer than all of it there (the channel got much better)
        let (rest, anew) = (&ladder[go_on], &ladder[top]);
        let step = match o.missing {
            Some(m) if rest.seconds(packets(rest, m)) <= ANEW * anew.seconds(packets(anew, o.bytes.div_ceil(anew.symbol))) => go_on,
            _ => top,
        };
        // a few words, one block: at the sturdiest step that takes little longer. Such a block is lost now and then whatever its
        // SNR (runs 56, 57, 59: 4 of them), and one loss costs more than the seconds of ten
        let lacks = |s: &Step| packets(s, o.missing.unwrap_or(o.bytes.div_ceil(s.symbol).max(1)));
        let (chosen, n) = (&ladder[step], lacks(&ladder[step]));
        let step = if n > chosen.per_block || self.stalls == 0 && quick == Some(step) { step } else {
            (0..step).find(|&i| ladder[i].symbol == chosen.symbol && ladder[i].seconds(lacks(&ladder[i])) <= chosen.seconds(n) + SURE_S).unwrap_or(step)
        };
        let s = &ladder[step];
        let fresh = o.missing.is_none();
        if o.symbol.is_some_and(|old| old != s.symbol) { (o.missing, self.stalls) = (None, 0); }
        o.symbol = Some(s.symbol);
        let wanted = packets(s, o.missing.unwrap_or(o.bytes.div_ceil(s.symbol).max(1)));
        // a step not tried yet in this session is tried by a short burst, two turns long: a wrong one costs little, and one
        // too slow does not hold the channel for all of burst_s (run 51: 45 s of room-bpsk, the choice of one frame). Not when it
        // all takes little longer: with 2 for the 3 below 20 kB took 28 s for 22 where the first choice was right (link_audio)
        let new = self.proved.is_none_or(|p| step > p) && s.is_long(wanted, short);
        let burst_s = if new { short.min(self.cfg.burst_s) } else { self.cfg.burst_s };
        let burst_s = match self.fell.as_mut().filter(|_| step <= 1 && ladder[0].symbol == ladder[1].symbol) {
            Some(f) => { *f = (step, if f.0 == step { f.1 + 1 } else { 1 }); burst_s.min(FELL_BURST_S * f.1 as f64) }
            None => burst_s,
        };
        let most = if burst_s < self.cfg.burst_s { (((burst_s - s.head_s) / s.block_s).floor() as usize).max(1) } else { s.at_most(burst_s, wanted) };
        (o.burst, o.step) = (false, Some(step));
        (self.on_air, self.said) = (true, false);
        o.sent = wanted.min(most * s.per_block);
        vec![Do::Data { id: o.id, packets: o.sent, step: set[step] as u8, fresh }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        let step = |modem: &str, need_db, block_s, symbol| Step { modem: modem.into(), fec: "ldpc12".into(), need_db, level_db: 0.0, band_db: 0.0, best_db: f64::INFINITY, symbol, head_s: 3.0, block_s, per_block: 8, shallow: vec![1, 2, 4], least: 1, moves: false };
        Config { ways: vec![[Way::Fsk; 3]], ladders: vec![vec![step("slow", -2.0, 12.0, 120), step("middle", 1.0, 6.0, 120), step("fast", 9.0, 3.0, 163)]],
                 turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 30.0, extra: 0.1, rings: true, margin_db: 2.0 }
    }

    /// Which packets are here, a cell for one or for several; and a frame brings it whole.
    #[test]
    fn a_receipt_has_a_map() {
        assert_eq!(packet_map(3, |i| i != 1)[0], 0b1010_0000);
        let m = packet_map(1000, |i| i != 500);
        let set: Vec<bool> = (0..map_cells(1000)).map(|c| m[c / 8] >> (7 - c % 8) & 1 == 1).collect();
        assert_eq!((set.len(), set.iter().filter(|s| !**s).count(), set[52]), (104, 1, false));
        assert_eq!(packet_map(104, |_| true), [255; MAP_BYTES]);
        for more in [false, true] {
            let f = Frame::Receipt { session: 7, id: 9, missing: 3, symbol: 120, step: 5, moves: Moves::Unknown, want: true, last: false, more, map: m };
            assert_eq!(Frame::parse(&f.to_bytes()), Some(f));
        }
    }

    /// A mark before the words: all of it comes back, fits a frame with them, and an ordinary text has none.
    #[test]
    fn words_of_an_earlier_message() {
        for mark in [Mark::Reply, Mark::Edit, Mark::Delete, Mark::Cancel] {
            for (re, own) in [(0, false), (0xFE07, true), (0xFFFF, true), (1, false)] {
                let s = marked(mark, re, own, "так");
                assert_eq!(unmark(&s), (Some((mark, re, own)), "так"));
                let frames = text_frames(1, 2, &s, TEXT_PARTS).unwrap();
                let [Frame::Text { letters, .. }] = &frames[..] else { panic!() };
                assert_eq!(unmark(&crate::mfsk::koi8u_decode(letters)), (Some((mark, re, own)), "так"));
            }
        }
        for s in ["", "так", "\u{1}", "\u{1}ab", "\u{1}ab\u{7f}", "\u{1}тут", "\u{5}000"] { assert_eq!(unmark(s), (None, s)); }
        assert_eq!(marked(Mark::Reply, 0xFE07, true, ""), "\u{1}_h7", "the letters on air");
    }

    /// Messages that go together come back with their numbers, those left out and marks too.
    #[test]
    fn messages_go_together() {
        let v: Vec<(u8, String)> = [(254, "раз"), (255, "два\nтри"), (1, "\u{1}_h7так"), (2, "чотири")].map(|(n, w)| (n, w.to_string())).to_vec();
        assert_eq!(split_texts(254, &join_texts(&v)), v);
        assert_eq!(texts_of_object(&texts_object(&v)), Some(v.clone()));
        for n in [0u8, 63, 64, 200, 255] { assert_eq!(texts_of_object(&texts_object(&[(n, "x".into())])), Some(vec![(n, "x".into())])); }
        for s in ["", "так", "\u{5}", "\u{5}0", "\u{5}4я", "\u{5}p0x", "\u{1}_h7"] { assert_eq!(texts_of_object(s), None, "{s:?}"); }
        assert_eq!(split_texts(7, "\u{5}\u{5}"), []);
        assert_eq!(join_texts(&[(3, "a\u{5}b".into())]), "ab", "the mark between them is no letter of theirs");
        assert_eq!((texts_shown(&texts_object(&v[..2])).as_str(), texts_shown("так").as_str()), ("раз\nдва\nтри", "так"));
    }

    /// Only the pieces the partner lacks go again; the last of them says that nothing follows it.
    #[test]
    fn only_lost_pieces_go_again() {
        let f = text_frames(9, 5, &"а".repeat(50), TEXT_PARTS).unwrap();
        let parts = |here| text_frames_lacked(f.clone(), here).iter().map(|f| match f { Frame::Text { part, last, more, .. } => (*part, *last, *more), _ => panic!() }).collect::<Vec<_>>();
        assert_eq!(parts(0), [(0, false, true), (1, false, true), (2, true, false)]);
        assert_eq!((parts(0xA0), parts(0x80), parts(0xE0)), (vec![(1, false, false)], vec![(1, false, true), (2, true, false)], parts(0)));
        let (mut a, mut b, t) = linked();
        a.send_text(t, text_id(5));
        a.tick(a.due());
        a.sent(t + 5.0);
        b.text(t + 5.5, b.session, text_id(5), (1, 0xA0), Way::Fsk, 9.0, false);
        let Do::Send(r, way) = b.tick(b.due()).remove(0) else { panic!() };
        assert!(matches!(r, Frame::Receipt { missing: 1, map: [0xA0, ..], .. }));
        a.frame(t + 8.0, &r, way, 9.0, &nothing);
        assert_eq!(a.tick(a.due()), [Do::Text { id: text_id(5), way: Way::Fsk, here: 0xA0 }]);
    }

    /// The partner's object is coming, for minutes perhaps: our short text goes with the receipt, and stays ours until its own.
    #[test]
    fn a_short_text_goes_beside_an_object() {
        let (mut a, mut b, t) = linked();
        a.send(t, 7, 2400, false);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
        b.send_text(t + 5.0, text_id(1));
        b.data(t + 30.0, 7, lack(12), &heard(Some(1), &[8.0], 0.4));
        let Do::SendText(receipt, way, id) = b.tick(b.due()).remove(0) else { panic!() };
        assert!(matches!(receipt, Frame::Receipt { id: 7, missing: 12, more: true, want: true, .. }) && id == text_id(1));
        b.sent(t + 34.0);
        a.sent(t + 29.0);
        // its sender hears both: the receipt of the text first, then its own object goes on
        a.frame(t + 32.0, &receipt, way, 10.0, &nothing);
        assert!(a.due() > t + 33.5, "not over the text");
        assert_eq!(a.text(t + 34.5, a.session, id, (0, 0x80), way, 10.0, false), [Do::Tell(Tell::Received(id))]);
        let Do::Send(r, way) = a.tick(a.due()).remove(0) else { panic!() };
        assert!(matches!(r, Frame::Receipt { missing: 0, more: false, .. }) && r.session() == b.session);
        a.sent(t + 37.0);
        assert_eq!(b.frame(t + 37.5, &r, way, 10.0, &nothing), [Do::Tell(Tell::Delivered(id))]);
        assert_eq!(b.waiting().count(), 0);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]), "the object goes on");
    }

    /// ... and our own short text goes before the next burst of our object, once.
    #[test]
    fn a_short_text_does_not_wait_for_our_object() {
        let (mut a, _, t) = linked();
        a.send(t, 7, 24000, false);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
        a.sent(t + 30.0);
        a.send_text(t + 31.0, text_id(3));
        let r = |id, missing| Frame::Receipt { session: 0, id, missing, symbol: 120, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
        let of = |a: &Station, f: Frame| match f { Frame::Receipt { id, missing, symbol, step, moves, want, last, more, map, .. } => Frame::Receipt { session: a.session, id, missing, symbol, step, moves, want, last, more, map }, f => f };
        a.frame(t + 33.0, &of(&a, r(7, 150)), Way::Fsk, 10.0, &nothing);
        assert_eq!(a.tick(a.due()), [Do::Text { id: text_id(3), way: Way::Fsk, here: 0 }]);
        a.sent(t + 36.0);
        // not heard: the object goes on, the text again before its next burst
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
        a.sent(t + 70.0);
        a.frame(t + 73.0, &of(&a, r(7, 90)), Way::Fsk, 10.0, &nothing);
        assert_eq!(a.tick(a.due()), [Do::Text { id: text_id(3), way: Way::Fsk, here: 0 }]);
        a.sent(t + 76.0);
        assert_eq!(a.frame(t + 78.0, &of(&a, r(text_id(3), 0)), Way::Fsk, 10.0, &nothing), [Do::Tell(Tell::Delivered(text_id(3)))]);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
    }

    /// Our user stops an object on its way: the next one goes, and nothing asks for the first any more.
    #[test]
    fn an_object_on_its_way_is_stopped() {
        let (mut a, _, t) = linked();
        a.send(t, 7, 24000, false);
        a.send(t, 8, 100, false);
        assert!(!a.cancel(t, 9) && a.waiting().count() == 2);
        a.tick(a.due());
        assert!(a.cancel(t + 5.0, 7), "some of it was sent");
        assert_eq!(a.waiting().collect::<Vec<_>>(), [8]);
        a.sent(t + 6.0);
        let late = Frame::Receipt { session: a.session, id: 7, missing: 9, symbol: 120, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
        assert_eq!(a.frame(t + 8.0, &late, Way::Fsk, 10.0, &nothing), []);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 8, .. }]));
        assert!(!a.cancel(t + 9.0, 7));
        // (one that did not begin)
        let (mut a, _, t) = linked();
        a.send(t, 7, 100, false);
        assert!(!a.cancel(t, 7) && a.waiting().count() == 0);
    }

    /// Two apps of different versions: each user is told, once, and nobody waits for a link.
    #[test]
    fn another_version_is_told() {
        let of = |f: &Frame| {
            let mut r = f.to_bytes();
            if r[0] >> 3 & 7 == 0 { r[0] = r[0] & !7 | LINK_VERSION ^ 1; } else { r[13] = LINK_VERSION ^ 1; }
            let crc = crate::crc::crc16_ccitt(&r[..FRAME_BYTES - 2], 0xFFFF).to_be_bytes();
            r[FRAME_BYTES - 2..].copy_from_slice(&crc);
            Frame::parse(&r).unwrap()
        };
        let mut b = Station::new("Ivan", cfg(), 2);
        let call = |to: &str| of(&Frame::Call { session: 5, kind: 0, pause: 0, closes: 1, last: true, from: "Olya".into(), to: to.into() });
        assert_eq!(b.frame(1.0, &call("Petro"), Way::Fsk, 10.0, &nothing), []);
        assert_eq!(b.frame(1.0, &call("ivan"), Way::Fsk, 10.0, &nothing), [Do::Tell(Tell::OtherVersion("Olya".into()))]);
        assert_eq!(b.frame(9.0, &call("ivan"), Way::Fsk, 10.0, &nothing), [], "once");
        assert_eq!((b.state, b.due()), (State::Idle, f64::INFINITY));
        let mut a = Station::new("Olya", cfg(), 1);
        a.call(0.0, "Ivan", 0);
        a.tick(0.0);
        a.sent(1.4);
        let answer = of(&Frame::Answer { session: a.session, step: 1, pause: 0, closes: 1, want: false, from: "Ivan".into() });
        assert_eq!(a.frame(4.0, &answer, Way::Fsk, 10.0, &nothing), [Do::Tell(Tell::OtherVersion("Ivan".into()))]);
        assert!(matches!(a.tick(a.due())[..], [Do::Send(Frame::Bye { .. }, _)]), "the other one must not wait");
        a.sent(6.0);
        assert_eq!((a.state, a.due()), (State::Idle, f64::INFINITY));
    }

    /// The kinds of the frames: the short robust QPSK first, the hopping ones where that is not heard, in both directions.
    #[test]
    fn a_frame_unanswered_goes_in_the_next_kind() {
        let both = Config { ways: vec![AIR_WAYS; 2], ladders: vec![cfg().ladders[0].clone(); 2], rings: false, ..cfg() };
        let (mut a, mut b) = (Station::new("A", both.clone(), 1), Station::new("B", both, 2));
        // (its end, and when the partner is told of it)
        let said = |s: &mut Station| {
            let t = s.due();
            let (f, w) = match s.tick(t).remove(0) { Do::Send(f, w) => (f, w), other => panic!("{other:?}") };
            let end = t + 1.4 + w.longer_s();
            s.sent(end);
            (f, w, end + 0.5)
        };
        a.call(0.0, "B", KIND_AIR);
        let (_, first, _) = said(&mut a);
        assert_eq!((first, said(&mut a).1), (Way::Qpsk, Way::Hop16), "a walk passes the second already");
        let (call, third, t) = said(&mut a);
        assert_eq!(third, Way::Hop64);
        b.frame(t, &call, third, 10.0, &nothing);
        b.answer(t);
        let (answer, way, t) = said(&mut b);
        assert_eq!(way, Way::Hop64, "in the kind it was called in");
        a.frame(t, &answer, way, 10.0, &nothing);
        let (confirmed, way, t) = said(&mut a);
        assert_eq!(way, Way::Hop64, "in the kind it was answered in");
        b.frame(t, &confirmed, way, 10.0, &nothing);
        // an object; its receipt is lost, and the first ask too
        a.send(t + 1.0, 7, 1000, false);
        let at = a.due();
        assert!(matches!(a.tick(at)[..], [Do::Data { .. }]));
        a.sent(at + 10.0);
        b.data(at + 10.5, 7, lack(0), &Blocks::default());
        assert_eq!(said(&mut b).1, Way::Hop64, "the partner was last heard in it");
        assert_eq!(said(&mut a).1, Way::Hop64, "so was ours");
        let (ask, way, t) = said(&mut a);
        assert!(matches!(ask, Frame::Ask { id: 7, silent: 10.., .. }), "{ask:?}");
        assert_eq!(way, Way::Hop16);
        // it did not hear what it was told in the slowest kind: the one before it
        b.frame(t, &ask, way, 10.0, &|_| lack(0));
        let (receipt, way, t) = said(&mut b);
        assert_eq!(way, Way::Hop16);
        assert_eq!(a.frame(t, &receipt, way, 10.0, &nothing), [Do::Tell(Tell::Delivered(7))]);
        // both heard in the first kind again: so begins the next. Its data are lost: the ask says that the receipt before was
        // heard, and the reply is in the ask's kind
        a.follow(0.0, Way::Qpsk, false);
        a.send(t + 1.0, 8, 1000, false);
        let at = a.due();
        a.tick(at);
        a.sent(at + 10.0);
        b.told = Some((8, t - 0.5));
        let (ask, way, t) = said(&mut a);
        b.frame(t, &ask, way, 10.0, &nothing);
        assert_eq!((way, said(&mut b).1), (Way::Qpsk, Way::Qpsk));
        // that reply is lost: on both sides the second kind, then the third; by turns after it
        for next in [Way::Hop16, Way::Hop64, Way::Hop16] {
            let (ask, way, t) = said(&mut a);
            b.frame(t, &ask, way, 10.0, &nothing);
            assert_eq!((way, said(&mut b).1), (next, next));
        }
        assert_eq!([said(&mut a).1, said(&mut a).1], [Way::Hop64, Way::Hop16]);
        // a radio's ladder has one kind and never turns
        let mut c = Station::new("C", cfg(), 3);
        c.call(0.0, "", 0);
        assert!((0..4).all(|n| { if n > 0 { c.call_again(20.0 * n as f64); } said(&mut c).1 == Way::Fsk }));
    }

    /// Where the partner is heard only in a longer kind, exchanges begin in it, and every third one tries the one before it.
    #[test]
    fn a_walk_does_not_cost_every_exchange_its_first_frame() {
        let mut a = Station::new("A", Config { ways: vec![AIR_WAYS], ..cfg() }, 1);
        for (heard, before) in [(Way::Hop16, Way::Qpsk), (Way::Hop64, Way::Hop16)] {
            a.follow(0.0, heard, false);
            let mut begun = || { a.first_way(); a.way };
            assert_eq!([begun(), begun(), begun(), begun(), begun(), begun()], [heard, heard, before, heard, heard, before]);
        }
        assert!((a.reply_s() - a.cfg.reply_s(a.turn) - Way::Hop64.longer_s() - HOP_LATE_S).abs() < 1e-9, "its reply is a long one, told late, whatever ours was");
        a.follow(0.0, Way::Qpsk, false);
        a.first_way();
        assert_eq!((a.way, a.longer_s()), (Way::Qpsk, 0.0));
    }

    const AIR_WAYS: [Way; 3] = [Way::Qpsk, Way::Hop16, Way::Hop64];

    fn nothing(_: u16) -> Option<Lack> { None }

    fn lack(missing: usize) -> Option<Lack> { Some(Lack::of(missing, 120)) }

    /// A burst heard: its step, its blocks' SNR, the share of codewords decoded.
    fn heard(step: Option<usize>, snrs: &[f64], came: f64) -> Blocks {
        Blocks { step, snrs: snrs.to_vec(), turns: vec![], came: (8.0 * came * snrs.len() as f64) as usize, of: 8 * snrs.len(), until: 0.0 }
    }

    /// Two linked stations, A the caller.
    fn linked() -> (Station, Station, f64) {
        let (mut a, mut b) = (Station::new("Оля", cfg(), 1), Station::new("Ivan", cfg(), 2));
        a.call(0.0, "ivan", 0);
        let Do::Send(call, _) = a.tick(0.0).remove(0) else { panic!() };
        assert_eq!(b.frame(1.4, &call, Way::Fsk, 5.0, &nothing), [Do::Tell(Tell::Ringing("Оля".into()))]);
        a.sent(1.4);
        // by radio the caller says one call and listens: the answer goes out when our user taps, however late
        let t = 60.0;
        assert!(a.due() > t && a.may_call_again() && b.tick(t).is_empty());
        b.answer(t + 1.9);
        assert_eq!(b.due(), t + 1.9);
        let Do::Send(answer, _) = b.tick(b.due()).remove(0) else { panic!() };
        b.sent(t + 3.3);
        assert_eq!(a.frame(t + 3.3, &answer, Way::Fsk, 5.0, &nothing), [Do::Tell(Tell::Linked("Ivan".into()))], "as it calls itself");
        let Do::Send(confirmed, _) = a.tick(a.due()).remove(0) else { panic!() };
        a.sent(t + 5.2);
        assert_eq!(b.frame(t + 5.2, &confirmed, Way::Fsk, 5.0, &nothing), [Do::Tell(Tell::Linked("Оля".into()))]);
        assert_eq!((a.state, b.state), (State::Linked, State::Linked));
        assert_eq!((a.reply.is_none(), b.reply.is_none()), (true, true), "nobody confirms a confirmation");
        (a, b, t + 5.2)
    }

    #[test]
    fn frames_go_there_and_back() {
        for f in [Frame::Call { session: 0xBEEF, kind: 1, pause: 8, closes: 1, last: true, from: "Оля".into(), to: "Ivan-1234".into() }, Frame::Call { session: 1, kind: 0, pause: 0, closes: 1, last: true, from: "a".into(), to: String::new() },
                  Frame::Answer { session: 7, step: 3, pause: 2, closes: 1, want: true, from: "Їжак".into() }, Frame::Ask { session: 7, id: 0xF00D, silent: 0 },
                  Frame::Receipt { session: 7, id: 0xF00D, missing: 513, symbol: 163, step: 1, moves: Moves::Unknown, want: false, last: true, more: false, map: NO_MAP }, Frame::Bye { session: 65535 },
                  Frame::Text { session: 7, n: 200, part: 3, last: true, more: false, letters: vec![0xC1; TEXT_LETTERS] }, Frame::Text { session: 7, n: 0, part: 0, last: false, more: true, letters: b"a".to_vec() }] {
            let b = f.to_bytes();
            assert_eq!(Frame::parse(&b), Some(f));
            // today's receivers: "a newer format", not a text
            assert_eq!(crate::mfsk::parse_record(&b), Some(crate::mfsk::Record::Newer(FRAME_FORMAT)));
            let mut bad = b;
            bad[5] ^= 1;
            assert_eq!(Frame::parse(&bad), None);
        }
        assert_eq!(Frame::parse(&crate::mfsk::build_record("hello").unwrap()), None);
        // a name is cut to its place, a letter the alphabet has not is seen, not lost
        assert_eq!((name_on_air(" Олександра1 "), name_on_air("日本")), ("Олександра1".chars().take(NAME_MAX).collect(), "??".into()));
    }

    #[test]
    fn the_ladders_climb() {
        // (each of the two sets of steps by itself: a session is on one of them at a time)
        for l in ladders().iter().flat_map(|l| [false, true].map(|moves| rungs(l, moves).into_iter().map(|i| l[i].clone()).collect::<Vec<Step>>())) {
            assert!(l.windows(2).all(|w| w[0].need_db < w[1].need_db), "{l:?}");
            assert!(l.windows(2).all(|w| w[0].speed() < w[1].speed()), "{:?}", l.iter().map(Step::speed).collect::<Vec<_>>());
            // one code: the packets of all the OFDM steps add up, and those of the slow ones under them (fsk16, the robust QPSK)
            let slow = l.iter().take_while(|s| crate::mfsk::is_mfsk(&s.modem)).count();
            assert!(slow > 0 && l[..slow].iter().all(|s| s.symbol == l[0].symbol));
            assert!(l[slow..].iter().all(|s| s.symbol == l[slow].symbol && s.symbol < 256));
        }
    }

    #[test]
    fn an_object_goes_in_bursts_until_nothing_is_missing() {
        let (mut a, mut b, t) = linked();
        a.send(t, 7, 2400, false); // 20 packets of 120 bytes
        a.proved = Some(1); // (its first burst is not a trial)
        let t = a.due();
        // step 1 was told in the answer (5 dB less 2 in hand): 20 + 2 packets in 3 blocks of 8 fit into 30 s
        assert_eq!(a.tick(t), [Do::Data { id: 7, packets: 24, step: 1, fresh: true }]);
        assert_eq!(a.due(), f64::INFINITY, "nothing is due while it sends");
        a.sent(t + 21.0);
        assert_eq!(b.data(t + 21.0, 7, lack(5), &heard(None, &[5.0, 0.0, -1.0], 1.0)), []);
        let Do::Send(r, _) = b.tick(b.due()).remove(0) else { panic!() };
        assert_eq!(r, Frame::Receipt { session: a.session, id: 7, missing: 5, symbol: 120, step: 0, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP }, "the middle step would bring one block of three at twice the speed");
        assert_eq!(a.frame(t + 23.0, &r, Way::Fsk, 12.0, &nothing), [Do::Tell(Tell::Lacks { id: 7, missing: 5, of: 20, map: NO_MAP })]);
        assert_eq!(a.tick(a.due()), [Do::Data { id: 7, packets: 8, step: 0, fresh: false }]);
        assert_eq!(b.data(t + 40.0, 7, lack(0), &heard(None, &[12.0], 1.0)), [Do::Tell(Tell::Received(7))]);
        assert_eq!(b.data(t + 40.0, 7, lack(0), &heard(None, &[12.0], 1.0)), [], "told once");
        assert_eq!(a.frame(t + 42.0, &Frame::Receipt { session: a.session, id: 7, missing: 0, symbol: 0, step: 2, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP }, Way::Fsk, 12.0, &nothing), [Do::Tell(Tell::Delivered(7))]);
        assert_eq!(a.state, State::Linked);
    }

    /// Run 51: a channel far better than what the transmitter's own noise lets the receiver tell. By every OFDM step's best
    /// SNR the link climbs, a wider band by its slowest modem first; and what its white-noise threshold needs is told right.
    #[test]
    fn the_best_that_can_be_told_leads_up() {
        for (kind, from, way) in [(KIND_AIR, 2, vec![4, 6]), (KIND_AIR, 3, vec![4, 6]), (KIND_RADIO, 1, vec![4, 5])] {
            let l = ladders()[kind as usize].clone();
            let mut b = Station::new("B", Config { ladders: vec![l.clone()], ..cfg() }, 1);
            let mut at = from;
            for next in way {
                b.choose(&heard(Some(at), &[l[at].on_frames_scale(l[at].best_db - 0.2); 12], 1.0), None);
                assert_eq!(b.tell_step, next, "kind {kind} from {at}");
                at = next as usize;
            }
        }
        // (told of room-qpsk at 10 dB in 3 kHz of white noise, and of air-qpsk at 15)
        let l = &ladders()[KIND_AIR as usize];
        assert!((l[3].on_frames_scale(4.5) - 12.9).abs() < 1.0 && (l[4].on_frames_scale(5.3) - 17.2).abs() < 1.0);
    }

    fn by_air() -> Station {
        Station { kind: KIND_AIR, frame_db: 25.0, ..Station::new("B", Config { ladders: ladders(), ways: ways(), ..cfg() }, 1) }
    }

    /// Run 72: heard at 7.2, 6.5 and 3.2 dB, the last beside a noise; told step 0, 17.8 s a packet.
    #[test]
    fn one_bad_frame_does_not_choose_the_first_step() {
        let told = |frames: &[(f64, f64)]| {
            let mut b = Station { frame_db: 0.0, ..by_air() };
            for &(at, db) in frames { b.frame_heard(at, Way::Qpsk, db); b.choose_by_frame(); }
            b.tell_step
        };
        assert_eq!(told(&[(2.5, 7.2), (8.8, 6.5), (33.2, 3.2)]), told(&[(2.5, 7.2)]));
        assert_eq!(told(&[(33.2, 3.2)]), 0);
        // (what was heard long ago says nothing, nor what came before three weak ones)
        assert_eq!(told(&[(2.5, 7.2), (90.0, 3.2)]), 0);
        assert_eq!(told(&[(2.5, 7.2), (8.0, 3.2), (14.0, 3.2), (20.0, 3.2)]), 0);
    }

    /// One block says falsely that the phone moves, a hand rests for a moment: neither changes what is believed. By radio nobody asks.
    #[test]
    fn a_movement_is_believed_by_two_of_three() {
        let mut b = by_air();
        assert_eq!(b.moves(), Moves::Unknown);
        let told: Vec<Moves> = [0.2, 3.0, 0.3, 0.0, 3.0, 2.0, 0.1, 9.0, 8.0, 0.0, 0.0, 0.0].iter().map(|&t| { b.feels(Some(t)); b.moves() }).collect();
        use Moves::{Fast, Slowly, Still};
        assert_eq!(told, [Still, Still, Still, Still, Still, Slowly, Slowly, Slowly, Fast, Fast, Slowly, Still]);
        let mut radio = Station { kind: KIND_RADIO, ..by_air() };
        for _ in 0..5 { radio.feels(Some(9.0)); }
        assert_eq!(radio.moves(), Moves::Unknown);
    }

    /// Amid a movement the steps for it, by the frames' SNR and what came; back with the phone at rest.
    #[test]
    fn a_phone_that_moves_gets_steps_of_its_own() {
        let (firm, moving) = (8, 9);
        let burst = |step, came: f64, turns: f64, db: f64| Blocks { step: Some(step), snrs: vec![db; 4], turns: vec![turns; 4], came: (came * 40.0) as usize, of: 40, until: 0.0 };
        let mut b = by_air();
        b.choose(&burst(5, 0.1, 5.0, -8.0), None);
        assert_eq!((b.tell_step, b.moves()), (moving, Moves::Fast), "the blocks' SNR is not believed there");
        b.choose(&burst(9, 0.3, 9.0, -10.0), None);
        assert_eq!(b.tell_step, firm);
        for _ in 0..FAILED_BURSTS { b.choose(&burst(8, 1.0, 5.0, -8.0), None); }
        assert_eq!(b.tell_step, moving, "tried again");
        b.choose(&burst(9, 1.0, 0.1, 19.0), None);
        assert_eq!((b.tell_step, b.moves()), (4, Moves::Still));
        // (it comes whole at a faster step all the same: a slow movement)
        let mut b = by_air();
        b.choose(&burst(4, 0.98, 2.0, 3.0), None);
        assert_eq!((b.tell_step, b.moves()), (4, Moves::Slowly));
        // (weak too: the frames say so)
        let mut b = Station { frame_db: 9.5, ..by_air() };
        b.choose(&burst(3, 0.1, 5.0, -8.0), None);
        assert_eq!(b.tell_step, firm);
    }

    /// The shorter of the two stations' times holds, on both sides; "never" asks for nothing; by radio it is an hour.
    #[test]
    fn a_silent_link_closes_when_its_users_want() {
        for (ours, theirs, kind, end) in [(1, 1, KIND_AIR, 900.0), (0, 1, KIND_AIR, 300.0), (3, 2, KIND_AIR, 1800.0), (4, 0, KIND_AIR, 300.0), (0, 4, KIND_RADIO, 300.0), (4, 4, KIND_RADIO, 3600.0), (4, 4, KIND_AIR, f64::INFINITY)] {
            let station = |name, close, seed| Station { close, ..Station::new(name, Config { ladders: ladders(), ways: ways(), ..cfg() }, seed) };
            let (mut a, mut b) = (station("A", ours, 1), station("B", theirs, 2));
            a.call(0.0, "B", kind);
            let Do::Send(call, way) = a.tick(0.0).remove(0) else { panic!() };
            a.sent(2.0);
            b.frame(2.0, &Frame::parse(&call.to_bytes()).unwrap(), way, 15.0, &nothing);
            b.answer(3.0);
            let Do::Send(answer, way) = b.tick(b.due()).remove(0) else { panic!() };
            b.sent(6.0);
            a.frame(6.0, &Frame::parse(&answer.to_bytes()).unwrap(), way, 15.0, &nothing);
            assert_eq!((a.closes, b.closes), (ours.min(theirs), ours.min(theirs)));
            let Do::Send(sure, way) = a.tick(a.due()).remove(0) else { panic!() };
            a.sent(9.0);
            b.frame(9.0, &Frame::parse(&sure.to_bytes()).unwrap(), way, 15.0, &nothing);
            for s in [&a, &b] {
                let at = s.closes_at().expect("silent") - 9.0;
                assert!(at == end || (at - end).abs() < 0.25 * end, "{ours} {theirs} kind {kind}: {at} for {end}");
            }
        }
    }

    /// In a room a frame reads 10-13 dB at most: the faster step for a phone that moves is tried after a burst that came whole, and stays
    /// while it brings more.
    #[test]
    fn a_faster_step_is_tried_amid_a_movement() {
        let burst = |step, came: usize| Blocks { step: Some(step), snrs: vec![-8.0; 4], turns: vec![3.0; 4], came, of: 40, until: 0.0 };
        let left = |missing| Some(Lack::of(missing, ladders()[1][8].symbol));
        let begun = |db| { let mut b = Station { frame_db: db, ..by_air() }; b.choose(&burst(3, 4), left(160)); assert_eq!(b.tell_step, 8); b };
        let mut b = begun(10.9);
        b.choose(&burst(8, 40), left(150));
        assert_eq!(b.tell_step, 9);
        b.choose(&burst(9, 32), left(120));
        assert_eq!(b.tell_step, 9, "a fifth lost, and twice as fast");
        b.choose(&burst(9, 10), left(110));
        assert_eq!(b.tell_step, 8);
        b.choose(&burst(8, 40), left(100));
        assert_eq!(b.tell_step, 8, "it failed a moment ago");
        // (a few packets are left; a weak signal; not all of it came)
        for (db, came, missing) in [(10.9, 40, 20), (8.0, 40, 150), (10.9, 39, 150)] {
            let mut b = begun(db);
            b.choose(&burst(8, came), left(missing));
            assert_eq!(b.tell_step, 8, "{db} dB, {came}, {missing}");
        }
    }

    /// Run 66, a phone swung by hand: nothing at all came of the partner's bursts, and it was told 16QAM five times on.
    #[test]
    fn a_burst_lost_whole_amid_a_movement() {
        let mut b = Station { state: State::Linked, sure: true, session: 5, heard_end: 95.0, ..by_air() };
        for _ in 0..2 { b.feels(Some(5.0)); }
        b.tell_step = 5;
        let (mut now, mut told) = (100.0, vec![]);
        for _ in 0..14 {
            // (its silence began with our last receipt: that was heard, the burst after it was not)
            let silent = b.told.map_or(30, |(_, end)| (now - b.decode_s() - b.cfg.frame_s - end).round() as u8);
            b.frame(now, &Frame::Ask { session: 5, id: 9, silent }, Way::Qpsk, 25.0, &nothing);
            assert_eq!(b.way, Way::Qpsk, "our receipt was heard: no slower kind");
            let at = b.due();
            let Do::Send(Frame::Receipt { step, .. }, _) = b.tick(at)[0] else { panic!() };
            b.sent(at + 1.4);
            told.push(step);
            now = at + 40.0;
        }
        assert_eq!(told[..4], [9, 8, 1, 1]);
        // a step that failed is tried again, and later each time
        let mut b = Station { frame_db: 25.0, ..by_air() };
        for _ in 0..2 { b.feels(Some(5.0)); }
        b.nothing_came(Some(5), true);
        let slow = |b: &mut Station| (0..).take_while(|_| { b.choose(&Blocks { step: Some(1), snrs: vec![5.0; 4], turns: vec![5.0; 4], came: 4, of: 4, until: 0.0 }, None); b.tell_step == 1 }).count();
        let mut waits = vec![];
        for _ in 0..3 {
            while b.tell_step > 1 { b.nothing_came(Some(b.tell_step as usize), true); }
            waits.push(slow(&mut b));
        }
        assert!(waits[0] < waits[1] && waits[1] < waits[2], "{waits:?}");
        // a still phone: the sender goes down itself, as before
        let mut b = Station { tell_step: 5, ..by_air() };
        b.nothing_came(Some(5), true);
        assert_eq!(b.tell_step, 5);
    }

    /// Run 66: what an ask was answered for was told 17 s late, and its second receipt sounded over the partner's next burst.
    #[test]
    fn a_burst_told_after_its_ask_has_no_second_receipt() {
        let late = Blocks { step: Some(5), until: 90.0, ..Default::default() };
        let mut b = Station { state: State::Linked, sure: true, session: 5, ..by_air() };
        b.frame(100.0, &Frame::Ask { session: 5, id: 9, silent: 30 }, Way::Qpsk, 25.0, &nothing);
        // (the receipt has not begun yet: it says the newer word)
        b.data(100.1, 9, lack(40), &late);
        let at = b.due();
        assert!(matches!(b.tick(at)[0], Do::Send(Frame::Receipt { missing: 40, .. }, _)));
        b.sent(at + 1.4);
        assert_eq!(b.data(105.0, 9, lack(0), &late), [Do::Tell(Tell::Received(9))], "told to our user all the same");
        assert!(b.reply.is_none());
        // the next burst has its own
        b.data(150.0, 9, lack(0), &Blocks { until: 149.0, ..late });
        assert!(b.reply.is_some());
    }

    /// Run 74, 75: "missing all" was said, and the end of the transmission brought the object while that sounded. No second receipt; and
    /// what we have to say ourselves waits for the partner, who goes on by the first one.
    #[test]
    fn one_reply_for_one_transmission() {
        let mut b = Station { state: State::Linked, sure: true, session: 5, ..by_air() };
        let burst = Blocks { step: Some(5), until: 99.8, ..Default::default() };
        b.data(100.0, 9, None, &burst);
        let at = b.due();
        assert!(matches!(b.tick(at)[0], Do::Send(Frame::Receipt { missing: NOTHING, .. }, _)));
        assert_eq!(b.data(at + 0.6, 9, lack(0), &burst), [Do::Tell(Tell::Received(9))]);
        b.send_text(at + 1.0, text_id(1));
        b.sent(at + 1.4);
        assert!(b.reply.is_none());
        assert!(b.due() >= at + 1.4 + 3.0 * b.reply_s(), "the partner is about to go on");
        // its next burst is heard: that has its reply, and then our text goes
        b.data(at + 6.0, 9, lack(0), &Blocks { until: at + 5.8, ..burst });
        assert!(matches!(b.tick(b.due())[0], Do::Send(Frame::Receipt { missing: 0, .. }, _)));
        b.sent(at + 8.0);
        assert!(matches!(b.tick(b.due())[0], Do::Text { .. }));
    }

    /// Run 64: our question was said again, then the answer to the first one was told: our next words met the answer to the second.
    #[test]
    fn an_answer_to_an_earlier_question_gives_no_turn() {
        for old in [true, false] {
            let mut a = Station { state: State::Linked, sure: true, session: 5, turn: 0.5, ..by_air() };
            a.send_text(100.0, text_id(1));
            a.send_text(100.0, text_id(2));
            for _ in 0..2 {
                let t = a.due();
                assert!(matches!(a.tick(t)[0], Do::Text { .. }));
                a.sent(t + 2.0);
            }
            let (said, waits) = (a.aired_at, a.due());
            let receipt = Frame::Receipt { session: 5, id: text_id(1), missing: 0, symbol: TEXT_LETTERS as u8, step: 3, moves: Moves::Still, want: false, last: false, more: false, map: NO_MAP };
            a.sounded(if old { said - 0.5 } else { said + 4.0 });
            assert_eq!(a.frame(said + 4.2, &receipt, Way::Qpsk, 20.0, &nothing), [Do::Tell(Tell::Delivered(text_id(1)))]);
            if !old { assert!(a.due() < said + 5.2, "its turn is over"); continue; }
            assert_eq!(a.due(), waits);
            // the answer to the second one
            a.sounded(said + 4.5);
            a.frame(said + 4.7, &receipt, Way::Qpsk, 20.0, &nothing);
            assert!(a.due() >= said + 5.2 - 1e-9 && a.due() < said + 5.7, "{} {}", a.due(), said);
        }
    }

    /// The echo of a room keeps a frame's SNR at 10-13 dB: the whole band is begun with from there on, but not for a phone that moves, and
    /// what is slower than that not sooner.
    #[test]
    fn the_whole_band_is_begun_sooner() {
        let still: Vec<Step> = ladders()[KIND_AIR as usize].iter().filter(|s| !s.moves).cloned().collect();
        let first = |db| first_step(&still, db, 2.0);
        assert_eq!([7.0, 9.0, 10.0, 12.0, 15.0, 18.0].map(first), [2, 2, 4, 4, 4, 4]);
        let all = ladders();
        let moving: Vec<Step> = rungs(&all[KIND_AIR as usize], true).iter().map(|&i| all[KIND_AIR as usize][i].clone()).collect();
        for db in [5.0, 9.0, 10.0, 12.0] {
            assert_eq!(first_step(&moving, db, 2.0), step_for(&moving, db, 2.0));
            for k in [KIND_RADIO, KIND_ULTRA] { assert_eq!(first_step(&all[k as usize], db, 2.0), step_for(&all[k as usize], db, 2.0)); }
        }
        // the one who was called names the first step: by the call, and what it says of a movement
        let named = |turns| {
            let mut b = Station::new("B", Config { ladders: ladders(), ways: ways(), ..cfg() }, 1);
            b.frame(10.0, &Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: String::new() }, Way::Qpsk, 11.0, &nothing);
            b.felt(10.0, Some(turns));
            b.answer(12.0);
            b.tell_step
        };
        assert_eq!((named(0.3), named(5.0)), (4, 3));
    }

    /// The sender goes a step slower for every burst that brought nothing; steps of the other kind begin without that debt.
    #[test]
    fn new_steps_begin_without_the_old_ones_losses() {
        let (mut a, _, t) = linked();
        (a.kind, a.cfg.ladders, a.cfg.ways, a.send_step) = (KIND_AIR, ladders(), ways(), 6);
        a.send(t, 7, 20_000, false);
        let mut at = a.due();
        let Do::Data { step: 6, .. } = a.tick(at)[0] else { panic!() };
        a.sent(at + 9.0);
        let told = |session, step| Frame::Receipt { session, id: 7, missing: NOTHING, symbol: 0, step, moves: Moves::Fast, want: false, last: false, more: false, map: NO_MAP };
        at += 12.0;
        a.frame(at, &told(a.session, 9), Way::Qpsk, 20.0, &nothing);
        let d = a.tick(a.due());
        assert!(matches!(d[0], Do::Data { step: 9, .. }), "{d:?}");
        a.sent(at + 9.0);
        a.frame(at + 12.0, &told(a.session, 9), Way::Qpsk, 20.0, &nothing);
        let d = a.tick(a.due());
        assert!(matches!(d[0], Do::Data { step: 8, .. }), "nothing came of that one: {d:?}");
    }

    /// The SNR says yes, the channel no (an echo, motion): the step is left alone for a while, then tried again.
    #[test]
    fn a_step_that_lost_its_burst_is_not_told_again_soon() {
        let mut b = Station::new("B", cfg(), 1);
        b.choose(&heard(Some(1), &[12.0; 4], 1.0), None);
        assert_eq!(b.tell_step, 2);
        b.choose(&heard(Some(2), &[12.0; 4], 0.3), None);
        assert_eq!(b.tell_step, 1);
        let told: Vec<u8> = (0..FAILED_BURSTS).map(|_| { b.choose(&heard(Some(1), &[12.0; 4], 1.0), None); b.tell_step }).collect();
        assert_eq!(told, [1, 1, 1, 2]);
        // ... or until it is heard clearly better than when it failed (run 55: lost at 7 dB, avoided at 24)
        b.choose(&heard(Some(2), &[12.0; 4], 0.3), None);
        b.choose(&heard(Some(1), &[12.0 + BETTER_DB; 4], 1.0), None);
        assert_eq!(b.tell_step, 2);
    }

    /// Run 58: the partner hears nothing of a fast step and goes on telling it. It is left alone for a while, or until the
    /// partner is heard clearly better, and tried again by a short burst.
    #[test]
    fn a_step_that_brought_nothing_is_remembered() {
        let steps = |snr: &dyn Fn(usize) -> f64| {
            let (mut a, _, t) = linked();
            a.cfg.ladders[0][2].symbol = 120;
            a.send(t, 7, 120 * 900, false);
            let (mut now, mut left, mut said) = (t, 900, vec![]);
            for i in 0..9 {
                now = a.due().max(now);
                let Do::Data { packets, step, .. } = a.tick(now)[0] else { panic!() };
                said.push(step);
                assert!(step < 2 || packets == 8, "a long burst of what was lost: {packets}");
                if step < 2 { left -= packets; }
                now += 30.0;
                a.sent(now);
                let r = Frame::Receipt { session: a.session, id: 7, missing: left as u16, symbol: 120, step: 2, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
                a.frame(now + 2.0, &r, Way::Fsk, snr(i), &nothing);
            }
            said
        };
        assert_eq!(steps(&|_| 12.0), [1, 2, 1, 1, 1, 1, 2, 1, 1]);
        assert_eq!(steps(&|i| if i < 3 { 12.0 } else { 12.0 + BETTER_DB }), [1, 2, 1, 1, 2, 1, 1, 1, 1]);
    }

    /// Run 63, the walk is over: the partner heard the burst that was lost and says itself when that step may come again; until then the
    /// bursts are short at first.
    #[test]
    fn a_partner_that_heard_the_loss_decides() {
        let (mut a, _, t) = linked();
        a.cfg.ladders[0][2].symbol = 120;
        a.cfg.ladders[0][1].block_s = 2.0;
        a.cfg.burst_s = 45.0;
        a.proved = Some(1);
        a.send_step = 2;
        a.send(t, 7, 120 * 900, false);
        let (mut now, mut left, mut said) = (t, 900, vec![]);
        for told in [1, 1, 1, 1, 2, 2] {
            now = a.due().max(now);
            let Do::Data { packets, step, .. } = a.tick(now)[0] else { panic!() };
            said.push((step, packets / 8));
            if said.len() > 1 { left -= packets; }
            now += 45.0;
            a.sent(now);
            let r = Frame::Receipt { session: a.session, id: 7, missing: if said.len() > 1 { left as u16 } else { NOTHING }, symbol: 120, step: told, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
            a.frame(now + 2.0, &r, Way::Fsk, 8.0, &nothing);
        }
        // (one that stalls goes a step under the one told; the blocks of 2 s fill 15, 30, 45 s less the head's 3)
        println!("{said:?}");
        assert_eq!(said[..5], [(2, 1), (0, 1), (1, 6), (1, 13), (1, 21)]);
        assert_eq!(said[5].0, 2, "as soon as it is told");
    }

    /// Run 64: the last repair packets came and said nothing new. The partner answered that burst itself and names no slower step: the
    /// step has not failed. Asked for, or told a slower one, it has.
    #[test]
    fn a_few_packets_that_say_nothing_new() {
        for (asked, told, stalls) in [(false, 1, 0), (false, 2, 0), (true, 1, 1), (false, 0, 1)] {
            let (mut a, _, t) = linked();
            a.cfg.ladders[0][2].symbol = 120;
            // (else the last packets go by the sturdier one at once)
            a.cfg.ladders[0][0].head_s = 10.0;
            a.send_step = 1;
            a.send(t, 7, 12000, false);
            let receipt = |step| Frame::Receipt { session: 5, id: 7, missing: 1, symbol: 120, step, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
            a.session = 5;
            a.tick(a.due());
            a.sent(t + 30.0);
            a.frame(t + 33.0, &receipt(1), Way::Fsk, 12.0, &nothing);
            let d = a.tick(a.due());
            assert!(matches!(d[..], [Do::Data { step: 1, .. }]), "{d:?}");
            a.sent(t + 45.0);
            if asked {
                assert!(matches!(a.tick(a.due())[..], [Do::Send(Frame::Ask { .. }, _)]));
                a.sent(t + 55.0);
            }
            a.frame(t + 60.0, &receipt(told), Way::Fsk, 12.0, &nothing);
            assert_eq!(a.stalls, stalls, "asked {asked}, told {told}");
            assert!(matches!(a.tick(a.due())[..], [Do::Data { step, .. }] if step == 1 - stalls as u8), "asked {asked}, told {told}");
        }
        // (not for ever: the fourth time it counts)
        let (mut a, _, t) = linked();
        a.cfg.ladders[0][2].symbol = 120;
        a.send(t, 7, 12000, false);
        let mut now = t;
        let stalls: Vec<u32> = (0..6).map(|_| {
            now = a.due().max(now);
            a.tick(now);
            now += 10.0;
            a.sent(now);
            now += 2.0;
            let r = Frame::Receipt { session: a.session, id: 7, missing: 1, symbol: 120, step: 2, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
            a.frame(now, &r, Way::Fsk, 12.0, &nothing);
            a.stalls
        }).collect();
        assert_eq!(stalls, [0, 0, 0, 0, 1, 2]);
    }

    /// The hopping frame is told later than the rest: the wait for its reply counts that, for ours there and for theirs here.
    #[test]
    fn the_slow_frame_is_told_late() {
        let (mut a, _, _) = linked();
        a.cfg.ways = vec![AIR_WAYS];
        a.set_way(Way::Qpsk);
        a.passes = 0;
        let short = a.reply_s();
        a.set_way(Way::Hop64);
        assert!((a.reply_s() - short - Way::Hop64.longer_s() - 2.0 * HOP_LATE_S).abs() < 1e-9);
        a.set_way(Way::Qpsk);
        a.passes = 2;
        assert!((a.reply_s() - short - Way::Hop64.longer_s() - HOP_LATE_S).abs() < 1e-9, "only the reply may be a slow one");
        a.passes = 1;
        assert!((a.reply_s() - short - Way::Hop16.longer_s()).abs() < 1e-9, "the one of 16 tones is told as soon as the rest");
    }

    /// Run 59: 17.9 dB told of a 64QAM burst without a loss, 1.6 short of its threshold and margin, and 16QAM came next. What
    /// comes whole is not taken back, and after enough of it, near the next step's threshold, that one is told for a long rest.
    #[test]
    fn a_step_that_comes_whole_stays_and_leads_on() {
        let after = |db: f64, bursts: usize, left: usize| {
            let mut b = Station::new("B", Config { ladders: ladders(), ways: ways(), ..cfg() }, 1);
            b.open(1, false, KIND_ULTRA, 0.5);
            for _ in 0..bursts { b.choose(&heard(Some(5), &[db; 6], 1.0), lack(left)); }
            b.tell_step
        };
        assert_eq!((after(17.9, 1, 900), after(17.9, 9, 900)), (5, 5), "256QAM is 5.6 dB away");
        assert_eq!((after(22.0, 1, 900), after(22.0, 2, 900)), (5, 6), "after twelve blocks");
        assert_eq!((after(22.0, 9, 40), after(22.0, 9, 280)), (5, 5), "the rest gains less than the try can cost");
        // a try for nothing is not repeated, unless the partner comes louder
        let mut b = Station::new("B", Config { ladders: ladders(), ways: ways(), ..cfg() }, 1);
        b.open(1, false, KIND_ULTRA, 0.5);
        let mut told = |step: usize, db: f64, came: f64| { b.choose(&heard(Some(step), &[db; 12], came), lack(900)); b.tell_step };
        assert_eq!((told(5, 22.0, 1.0), told(6, 22.0, 0.1)), (6, 5));
        assert!((0..20).all(|_| told(5, 22.0, 1.0) == 5));
        assert_eq!(told(5, 22.0 + BETTER_DB, 1.0), 6);
        // a loss begins the count anew
        let mut b = Station::new("B", Config { ladders: ladders(), ways: ways(), ..cfg() }, 1);
        b.open(1, false, KIND_ULTRA, 0.5);
        for came in [1.0, 0.8, 1.0] { b.choose(&heard(Some(5), &[22.0; 6], came), lack(900)); }
        assert_eq!(b.tell_step, 5);
    }

    /// A few words go at the sturdiest step that costs little (through the air that is air-qpsk: the steps under it have the long
    /// start, DECISIONS B51); that burst takes the partner's advice for pictures not down.
    #[test]
    fn a_few_words_go_sturdier() {
        for (kind, told, sent) in [(KIND_ULTRA, 5, 3), (KIND_ULTRA, 6, 3), (KIND_AIR, 6, 3), (KIND_AIR, 7, 4), (KIND_ULTRA, 1, 1), (KIND_RADIO, 5, 3)] {
            let (mut a, _, t) = linked();
            (a.kind, a.cfg.ladders, a.cfg.ways, a.send_step) = (kind, ladders(), ways(), told);
            a.send(t, 1, 200, false);
            let Do::Data { step, .. } = a.tick(a.due())[0] else { panic!() };
            assert_eq!(step, sent, "kind {kind} told {told}");
        }
        let l = ladders()[KIND_AIR as usize].clone();
        let mut b = Station::new("B", Config { ladders: vec![l.clone()], ..cfg() }, 1);
        b.choose(&heard(Some(6), &[30.0; 12], 1.0), None);
        let was = b.tell_step;
        for _ in 0..20 { b.choose(&heard(Some(2), &[l[2].ceiling_db() - 1.0], 1.0), None); }
        assert_eq!((was >= 6, b.tell_step), (true, was));
        // ... but words heard weakly do
        for _ in 0..12 { b.choose(&heard(Some(2), &[8.0], 1.0), None); }
        assert!(b.tell_step < 4, "{}", b.tell_step);
    }

    /// Words to a partner that hears well go by air-qpsk, no faster and no slower, few or many; after a loss the sturdier way.
    #[test]
    fn words_go_by_air_qpsk() {
        for (told, moves, quick) in [(3, false, false), (4, false, true), (7, false, true), (9, true, false)] {
            for bytes in [60, 2000] {
                let (mut a, _, t) = linked();
                (a.kind, a.cfg.ladders, a.cfg.ways, a.send_step, a.send_moves) = (KIND_AIR, ladders(), ways(), told, moves);
                assert_eq!(a.quick_words(t), quick, "told {told}");
                assert!(!a.quick_words(t + IDLE_S + 1.0));
                if !quick { continue; }
                a.send_words(t, 1, bytes, false);
                let Do::Data { step, packets, .. } = a.tick(a.due())[0] else { panic!() };
                assert_eq!((step as usize, packets), (WORDS_STEP, if bytes == 60 { 8 } else { 24 }), "told {told}, {bytes} B");
                if bytes > 60 { continue; }
                // nothing of it came
                a.sent(t + 1.0);
                assert!(matches!(a.tick(a.due())[..], [Do::Send(Frame::Ask { .. }, _)]));
                a.sent(t + 5.0);
                a.frame(t + 8.0, &Frame::Receipt { session: a.session, id: 1, missing: NOTHING, symbol: 0, step: told, moves: Moves::Still, want: false, last: false, more: false, map: NO_MAP }, Way::Qpsk, 25.0, &|_| None);
                let Do::Data { step, .. } = a.tick(a.due())[0] else { panic!() };
                assert!((step as usize) < WORDS_STEP, "{step}");
                assert!(!a.quick_words(t + 9.0));
            }
        }
    }

    /// A probe: one block at its step, once; whole or not, its receipt ends it, and what was known of the steps is not touched.
    #[test]
    fn a_probe_goes_once() {
        for missing in [0, 1, NOTHING] {
            let (mut a, _, t) = linked_by(KIND_AIR);
            a.cfg.ladders = ladders();
            a.send_step = 5;
            assert_eq!(a.probe_steps(), (vec![1, 2, 3, 4, 5, 6, 7, 10], 3));
            a.send_probe(t, 9, 30, 7);
            let n = a.ladder()[7].per_block;
            assert_eq!(a.tick(a.due()), [Do::Data { id: 9, packets: n, step: 7, fresh: true }]);
            a.sent(t + 4.0);
            // (not heard: it is asked for, and that is told the same way)
            if missing == NOTHING { assert!(matches!(a.tick(a.due())[..], [Do::Send(Frame::Ask { id: 9, .. }, _)])); a.sent(t + 12.0); }
            let r = Frame::Receipt { session: a.session, id: 9, missing, symbol: 120, step: 5, moves: Moves::Still, want: false, last: false, more: false, map: NO_MAP };
            assert_eq!(a.frame(t + 16.0, &r, Way::Qpsk, 25.0, &nothing), [Do::Tell(if missing == 0 { Tell::Delivered(9) } else { Tell::Probed(9) })]);
            assert!(a.out.is_none() && a.queue.is_empty() && a.lost.is_none() && a.stalls == 0);
            // and it does not wait for another link
            a.send_probe(t + 20.0, 10, 30, 7);
            a.tick(a.due());
            a.close();
            assert!(a.queue.is_empty());
        }
    }

    /// The partner's user sends what is here once more: told once each time. Our receipt lost: not.
    #[test]
    fn sent_once_more() {
        let (mut a, mut b, t) = linked();
        let here = |_: u16| Some(Lack::of(0, 120));
        let ask = |silent| Frame::Ask { session: a.session, id: 7, silent };
        let whole = Lack::of(0, 120);
        let mut t = t + 10.0;
        // (its end, our reply)
        let says = |b: &mut Station, t: &mut f64| { *t = b.due(); assert!(matches!(b.tick(*t)[..], [Do::Send(Frame::Receipt { missing: 0, .. }, _)])); *t += 1.4; b.sent(*t); };
        assert_eq!(b.data(t, 7, Some(whole), &heard(Some(1), &[20.0], 1.0)), [Do::Tell(Tell::Received(7))]);
        says(&mut b, &mut t);
        // not heard: the partner has heard nothing since before its data
        t += 6.0;
        assert_eq!(b.frame(t, &ask(14), Way::Fsk, 20.0, &here), []);
        says(&mut b, &mut t);
        // heard: another time it asks of it, its user has sent it again
        t += 6.0;
        assert_eq!(b.frame(t, &ask(5), Way::Fsk, 20.0, &here), [Do::Tell(Tell::Again(7))]);
        says(&mut b, &mut t);
        // and after another object of the partner's
        t += 6.0;
        assert_eq!(b.data(t, 8, Some(whole), &heard(Some(1), &[20.0], 1.0)), [Do::Tell(Tell::Received(8))]);
        says(&mut b, &mut t);
        t += 6.0;
        assert_eq!(b.frame(t, &ask(5), Way::Fsk, 20.0, &here), [Do::Tell(Tell::Again(7))]);
        a.end(t);
    }

    /// Run 81: the partner's user sends a picture once more that is no longer remembered here. We say "nothing", it comes: our receipt was heard,
    /// and the next goes in the same short kind. Sent again after "all of it is here", it was not heard.
    #[test]
    fn what_we_said_we_lack_comes_and_our_frames_stay_short() {
        for (remembered, way) in [(false, Way::Qpsk), (true, Way::Hop16)] {
            let both = Config { ways: vec![AIR_WAYS; 2], ladders: vec![cfg().ladders[0].clone(); 2], ..cfg() };
            let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_AIR, way: Way::Qpsk, ..Station::new("B", both, 2) };
            let whole = Lack::of(0, 120);
            let have = |_: u16| remembered.then_some(whole);
            let says = |b: &mut Station| {
                let t = b.due();
                let Do::Send(Frame::Receipt { missing, .. }, way) = b.tick(t)[0].clone() else { panic!("a receipt") };
                b.sent(t + 1.4);
                (missing, way, t + 1.4)
            };
            b.data(100.0, 7, Some(whole), &heard(Some(1), &[20.0], 1.0));
            let (_, _, t) = says(&mut b);
            b.frame(t + 30.0, &Frame::Ask { session: 5, id: 7, silent: 30 }, Way::Qpsk, 20.0, &have);
            let (missing, _, t) = says(&mut b);
            assert_eq!(missing, if remembered { 0 } else { NOTHING });
            b.data(t + 10.0, 7, Some(whole), &heard(Some(1), &[20.0], 1.0));
            assert_eq!(says(&mut b).1, way, "remembered {remembered}");
        }
    }

    /// Run 76, as the computer heard it: messages side by side at 25 dB, then the phone went away. Its words came by room-bpsk, near the most that
    /// this modem can tell, so they were no news, and the picture after them was asked for at 16QAM.
    #[test]
    fn what_was_heard_side_by_side_is_out_of_date() {
        let l = ladders()[KIND_AIR as usize].clone();
        let at = |modem: &str| l.iter().position(|s| s.modem == modem).unwrap();
        let (words, sturdy) = (at("air-qpsk"), at("room-bpsk"));
        let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_AIR, ..by_air() };
        let mut told = vec![];
        for (t, frame, burst) in [(10.0, Some(17.2), None), (20.0, Some(17.1), None), (34.0, None, Some((words, 25.5))), (44.0, Some(17.7), None), (82.0, Some(17.2), None), (105.0, Some(15.6), None),
                                  (133.0, None, Some((words, 24.6))), (161.0, None, Some((words, 15.4))), (171.0, Some(5.9), None), (193.0, Some(4.7), None),
                                  (199.0, None, Some((sturdy, 12.3))), (235.0, None, Some((sturdy, 12.6))), (270.0, None, Some((sturdy, 13.5))), (295.0, None, Some((sturdy, 11.6)))] {
            if let Some(db) = frame { b.frame_heard(t, Way::Qpsk, db); b.choose_by_frame(); }
            if let Some((step, db)) = burst { b.choose(&heard(Some(step), &[db], 1.0), Some(Lack::of(0, l[step].symbol))); }
            told.push(l[b.tell_step as usize].modem.clone());
        }
        assert_eq!(told[2], "air-16qam", "{told:?}");
        // (a quiet frame counts at once when the last loud one is over a minute old. Then 12-13.5 dB: air-qpsk asks for 13.9 here, and whole blocks lead up to it)
        assert_eq!((told[7].as_str(), told[8].as_str(), told[9].as_str()), ("air-16qam", "air-qpsk", "air-qpsk"), "{told:?}");
        assert_eq!((told[10].as_str(), told[13].as_str()), ("room-qpsk", "room-qpsk"), "{told:?}");
        // back beside the computer: at once as before
        for t in [300.0, 302.0] { b.frame_heard(t, Way::Qpsk, 17.0); }
        b.choose(&heard(Some(words), &[25.0; 3], 1.0), None);
        assert_eq!(l[b.tell_step as usize].modem, "air-16qam");
    }

    /// Run 78, the phone turned down 8 minutes into a link: its frames of 4 minutes before are not the level of the block that came
    /// after them, and what is told follows the frames, down and up again, with no block between.
    #[test]
    fn the_step_told_follows_the_frames() {
        let l = ladders()[KIND_AIR as usize].clone();
        let at = |modem: &str| l.iter().position(|s| s.modem == modem).unwrap();
        let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_AIR, ..by_air() };
        let frame = |b: &mut Station, t: f64, db: f64| { b.heard(t); b.frame_heard(t, Way::Qpsk, db); b.choose_by_frame(); l[b.tell_step as usize].modem.clone() };
        frame(&mut b, 100.0, -0.6);
        b.heard(358.0);
        b.choose(&heard(Some(at("room-bpsk")), &[15.5], 1.0), None);
        assert_eq!(l[b.tell_step as usize].modem, "air-qpsk");
        let told = [(369.0, 9.6), (380.0, 9.0), (392.0, -2.9), (421.0, -3.4), (435.0, -3.4), (520.0, 9.4), (530.0, 9.5)].map(|(t, db)| frame(&mut b, t, db));
        // (15.5 dB less the fall of 12.5 is the 3.0 that room-qpsk-x3 asks for with its slack; less 13.0 it is not)
        assert_eq!(told, ["air-qpsk", "air-qpsk", "air-qpsk", "room-qpsk-x3", "room-fsk64", "air-qpsk", "air-qpsk"]);
    }

    /// Only slow frames for over a minute (run 80, the far room): they read 10 dB less and say nothing of a fall.
    #[test]
    fn slow_frames_are_no_fall() {
        let l = ladders()[KIND_AIR as usize].clone();
        let step = l.iter().position(|s| s.modem == "room-qpsk").unwrap();
        let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_AIR, ..by_air() };
        b.heard(10.0);
        b.frame_heard(10.0, Way::Qpsk, 9.0);
        b.choose(&heard(Some(step), &[15.5, 15.0], 1.0), None);
        let told = b.tell_step;
        assert!(told >= step as u8);
        for t in [60.0, 100.0, 140.0] {
            b.heard(t);
            b.frame_heard(t, Way::Hop16, -1.0);
            b.choose_by_frame();
        }
        assert_eq!(b.tell_step, told);
    }

    /// Run 79: 39 dB at 64QAM is enough for 1024QAM (35.1 with nothing in hand) at once, 37 is not; and a burst of it that lost half is no reason to stay there.
    #[test]
    fn the_densest_step_needs_much_or_a_proof() {
        let l = ladders()[KIND_AIR as usize].clone();
        let at = |modem: &str| l.iter().position(|s| s.modem == modem).unwrap();
        let told = |bursts: &[(&str, f64, f64)]| {
            let mut b = Station { kind: KIND_AIR, ..by_air() };
            for &(modem, db, came) in bursts { b.choose(&heard(Some(at(modem)), &[db; 3], came), None); }
            l[b.tell_step as usize].modem.clone()
        };
        assert_eq!(told(&[("air-64qam", 39.0, 1.0)]), "air-1024qam");
        assert_eq!(told(&[("air-64qam", 37.0, 1.0)]), "air-256qam");
        assert_eq!(told(&[("air-16qam", 39.0, 1.0)]), "air-256qam", "from 16QAM never");
        assert_eq!(told(&[("air-64qam", 37.0, 1.0), ("air-256qam", 37.0, 1.0)]), "air-1024qam");
        assert_eq!(told(&[("air-64qam", 37.0, 1.0), ("air-256qam", 37.0, 1.0), ("air-1024qam", 32.0, 0.52)]), "air-256qam");
    }

    /// Run 78: after a whole burst of room-qpsk-x3 the next words go in the first kind of frame, whatever kind the receipt came in; after one of
    /// room-fsk64 they do not.
    #[test]
    fn data_that_came_bring_back_the_short_frames() {
        let both = Config { ways: vec![AIR_WAYS; 2], ladders: vec![ladders()[KIND_AIR as usize].clone(); 2], ..cfg() };
        for (step, passes) in [(1, 0), (0, 2)] {
            let mut a = Station { state: State::Sending, sure: true, session: 5, kind: KIND_AIR, ..Station::new("A", both.clone(), 2) };
            a.out = Some(Out { id: 7, bytes: 200, text: false, words: false, missing: None, symbol: None, burst: false, here: 0, step: Some(step), walks: false, sent: 3, dull: 0, probe: None });
            a.heard(100.0);
            a.follow(100.0, Way::Hop64, false);
            a.receipt(100.0, 7, Lack::of(0, 108), 1, false);
            assert_eq!(a.passes, passes, "step {step}");
        }
    }

    /// Run 76, the phone turned down: its words come in the slowest kind, and it hears us well. Our receipt that it went on after was heard in a
    /// shorter kind, so the next one goes in that; what it asks for again, or a word of ours long ago, says nothing of the kind.
    #[test]
    fn a_reply_goes_in_the_kind_that_is_heard_there() {
        let both = Config { ways: vec![AIR_WAYS; 2], ladders: vec![cfg().ladders[0].clone(); 2], ..cfg() };
        let reply = |told: Option<(u16, f64)>, lost: bool| {
            let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_AIR, way: Way::Qpsk, told, ..Station::new("B", both.clone(), 2) };
            b.follow(100.0, Way::Hop64, lost);
            assert_eq!(b.from_it, 2, "its next may be as long");
            b.way
        };
        assert_eq!(reply(Some((7, 85.0)), false), Way::Qpsk);
        // (it had tried its shorter kinds first, 34 s in run 78; longer ago than that it is no news)
        assert_eq!(reply(Some((7, 66.0)), false), Way::Qpsk);
        assert_eq!(reply(Some((7, 50.0)), false), Way::Hop64);
        assert_eq!(reply(None, false), Way::Hop64);
        assert_eq!(reply(Some((7, 85.0)), true), Way::Hop16);
    }

    /// Run 63, the phone beside the speaker: what a slow modem could not tell does not hold a denser step back, what it could does.
    #[test]
    fn a_ceiling_does_not_speak_against_more() {
        let l = ladders()[KIND_AIR as usize].clone();
        let told = |bursts: &[(usize, &[f64])]| {
            let mut b = Station::new("B", Config { ladders: vec![l.clone()], ..cfg() }, 1);
            for (step, snrs) in bursts { b.choose(&heard(Some(*step), snrs, 1.0), None); }
            b.tell_step
        };
        let first = [26.4, 30.5, 30.5, 30.5, 30.5, 30.5, 30.5];
        assert_eq!(told(&[(4, &first)]), 6);
        assert_eq!(told(&[(4, &first), (6, &[29.7, 32.0, 35.3])]), 6, "one of three would be lost at 256QAM");
        assert_eq!(told(&[(4, &first), (6, &[29.7, 32.0, 35.3]), (6, &[36.8, 38.6, 38.6, 39.2])]), 7, "it was 6");
        // blocks under their modem's ceiling told the channel itself, and stay; so do those at the ceiling when the denser one hears less
        // (ten blocks at 20 dB and two at 38 bring the most by air-qpsk; not slower than what has just come whole: 64QAM)
        assert_eq!(told(&[(4, &[20.0; 10]), (6, &[38.6, 38.6])]), 6);
        assert_eq!(told(&[(4, &first), (5, &[24.0; 3])]), 6);
    }

    /// Run 63, a walk: eight blocks of BPSK broken at -0.7 dB while the frames said 6.7, then M-FSK alone. The link stayed at the slowest
    /// step for good; and the one that movement broke must not come again at once because M-FSK is heard louder.
    #[test]
    fn from_the_slowest_step_the_link_climbs() {
        let l = ladders()[KIND_AIR as usize].clone();
        let mut b = Station::new("B", Config { ladders: vec![l], ..cfg() }, 1);
        b.frame_db = 6.7;
        b.choose(&heard(Some(2), &[-0.7; 8], 0.0), None);
        assert_eq!(b.tell_step, 0);
        let mut told = vec![];
        for _ in 0..8 { let at = b.tell_step as usize; b.choose(&heard(Some(at), &[7.0; 2], 1.0), None); told.push(b.tell_step); }
        println!("{told:?}");
        assert!(told[..2].contains(&1) && !told[..2].contains(&2) && *told.last().unwrap() >= 2, "{told:?}");
    }

    /// The caller stops when the device there says that it rings, and the answer goes at any moment after that (DECISIONS J27).
    #[test]
    fn a_call_that_rings_is_said_once() {
        for kind in [KIND_AIR, KIND_ULTRA] {
            let cfg = Config { ladders: ladders(), ways: ways(), decode_s: 0.7, ..cfg() };
            let (mut a, mut b) = (Station::new("a", cfg.clone(), 1), Station::new("b", cfg, 2));
            a.call(0.0, "b", kind);
            let Do::Send(call, way) = a.tick(0.0).remove(0) else { panic!() };
            assert!(matches!(call, Frame::Call { last: false, .. }));
            a.sent(1.4);
            assert!(!a.may_call_again(), "it calls again by itself");
            b.frame(2.1, &call, way, 15.0, &nothing);
            // a user quicker than the device: the answer goes in the place of its word
            let mut quick = Station::new("b", b.cfg.clone(), 2);
            quick.frame(2.1, &call, way, 15.0, &nothing);
            quick.answer(2.6);
            assert_eq!((quick.due(), quick.answer_waits()), (b.due(), false));
            assert!(matches!(quick.tick(quick.due())[..], [Do::Send(Frame::Answer { .. }, _)]));
            let Do::Send(rings, way) = b.tick(b.due()).remove(0) else { panic!() };
            assert!(matches!(rings, Frame::Rings { .. }));
            b.sent(4.0);
            assert!(a.due() > 4.7, "kind {kind}: the next call at {} would meet the word that it rings", a.due());
            assert_eq!(a.frame(4.7, &rings, way, 15.0, &nothing), [Do::Tell(Tell::Rings("b".into()))]);
            assert!(a.rings_there() && a.may_call_again() && a.due() > 4.7 + RING_S);
            b.answer(70.0);
            assert_eq!((b.due(), b.answer_waits()), (70.0, false), "at once");
            // the user calls again: one call more, in the kind the partner was heard in
            a.call_again(80.0);
            assert!(matches!(a.tick(80.0)[..], [Do::Send(Frame::Call { .. }, w)] if w == way));
        }
    }

    /// A device that does not say that it rings: the answer waits for the caller's next call, after the last one it goes at once.
    #[test]
    fn an_answer_waits_for_the_next_call() {
        let cfg = Config { ladders: ladders(), ways: ways(), rings: false, ..cfg() };
        let (mut a, mut b) = (Station::new("a", cfg.clone(), 1), Station::new("b", cfg, 2));
        a.call(0.0, "b", KIND_AIR);
        let mut calls = vec![];
        while !a.may_call_again() {
            let t = a.due();
            let Do::Send(call, way) = a.tick(t).remove(0) else { panic!() };
            a.sent(t + 1.4 + way.longer_s());
            calls.push((t + 1.4 + way.longer_s(), call, way));
        }
        assert_eq!(calls.iter().map(|c| matches!(c.1, Frame::Call { last: true, .. })).collect::<Vec<_>>(), [false, false, true]);
        b.frame(calls[0].0 + 0.5, &calls[0].1, calls[0].2, 15.0, &nothing);
        assert!(b.reply.is_none(), "silent");
        b.answer(calls[0].0 + 2.0);
        assert!(b.answer_waits() && b.due() > calls[1].0, "{} would meet the call that ends at {}", b.due(), calls[1].0);
        b.frame(calls[1].0 + 0.5, &calls[1].1, calls[1].2, 15.0, &nothing);
        assert!(!b.answer_waits() && b.due() < calls[1].0 + 1.5, "right after it");
        let mut c = Station::new("b", Config { ladders: ladders(), ways: ways(), rings: false, ..self::tests::cfg() }, 3);
        c.frame(calls[2].0 + 0.5, &calls[2].1, calls[2].2, 15.0, &nothing);
        c.answer(calls[2].0 + 9.0);
        assert_eq!(c.due(), calls[2].0 + 9.0);
    }

    /// A long object: a step is tried by a short burst, and then goes on for as long as a burst may last.
    #[test]
    fn a_new_step_begins_with_a_short_burst() {
        let (mut a, _, t) = linked();
        a.cfg.ladders[0][2].symbol = 120; // (all its packets add up)
        a.send(t, 7, 120 * 100, false);
        let mut packets = vec![];
        let (mut now, mut left) = (t, 100);
        for step in [1, 1, 2, 2] {
            now = a.due().max(now);
            let Do::Data { packets: n, .. } = a.tick(now)[0] else { panic!() };
            packets.push(n);
            left -= n;
            now += 30.0;
            a.sent(now);
            // (what is told is for the burst after it)
            let tell = if packets.len() == 1 { 1 } else { 2.max(step) };
            a.frame(now + 2.0, &Frame::Receipt { session: a.session, id: 7, missing: left as u16, symbol: 120, step: tell, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP }, Way::Fsk, 12.0, &nothing);
        }
        assert_eq!(packets, [8, 32, 8, 64], "the last: 52 packets and a tenth more, in whole blocks");
    }

    /// A short text: frames, a receipt; lost, it is said again, told once; two in turn; the goodbye.
    #[test]
    fn a_short_text_goes_in_frames() {
        assert_eq!(text_frames(1, 2, "日本", 3), None);
        assert_eq!(text_frames(1, 2, &"я".repeat(37), 2), None);
        let f = text_frames(1, 2, &"я".repeat(37), 3).unwrap();
        assert_eq!(f.iter().map(|f| match f { Frame::Text { part, more, letters, .. } => (*part, *more, letters.len()), _ => panic!() }).collect::<Vec<_>>(), [(0, true, 18), (1, true, 18), (2, false, 1)]);
        let (mut a, mut b, t) = linked();
        let (id, s) = (text_id(9), a.session);
        a.send_text(t, id);
        assert_eq!(a.tick(a.due()), [Do::Text { id, way: Way::Fsk, here: 0 }]);
        a.sent(t + 3.0);
        assert_eq!(b.text(t + 3.0, s ^ 1, id, (0, 0x80), Way::Fsk, 5.0, false), [], "another session's");
        assert_eq!(b.text(t + 3.0, s, id, (1, 0xA0), Way::Fsk, 5.0, false), []);
        assert!(matches!(b.tick(b.due())[..], [Do::Send(Frame::Receipt { missing: 1, .. }, _)]));
        b.sent(t + 5.0);
        // that receipt was lost: the text again, not a question
        assert_eq!(a.tick(a.due()), [Do::Text { id, way: Way::Fsk, here: 0 }]);
        a.sent(t + 12.0);
        assert_eq!(b.text(t + 12.0, s, id, (0, 0x80), Way::Fsk, 5.0, false), [Do::Tell(Tell::Received(id))]);
        let Do::Send(r, _) = b.tick(b.due()).remove(0) else { panic!() };
        b.sent(t + 14.0);
        assert_eq!(b.text(t + 15.0, s, id, (0, 0x80), Way::Fsk, 5.0, true), [], "told once");
        assert_eq!(a.frame(t + 14.0, &r, Way::Fsk, 5.0, &nothing), [Do::Tell(Tell::Delivered(id))]);
        // our user ends the link, the goodbye is lost, another text comes: received, and the goodbye said again
        b.reply = None;
        b.end(t + 20.0);
        b.tick(b.due());
        b.sent(t + 22.0);
        let next = text_id(10);
        assert_eq!(b.text(t + 25.0, s, next, (0, 0x80), Way::Fsk, 5.0, false), [Do::Tell(Tell::Received(next))]);
        assert!(matches!(b.tick(b.due())[..], [Do::Send(Frame::Receipt { missing: 0, last: true, .. }, _)]));
    }

    /// Both write at once: the texts met, nobody heard one. Whoever hears the other's second try says its own again right
    /// after the receipt, and the receipt asks for that turn.
    #[test]
    fn two_texts_that_met() {
        let (mut a, mut b, t) = linked();
        let (s, of_a, of_b) = (a.session, text_id(1), text_id(2));
        a.send_text(t, of_a);
        b.send_text(t, of_b);
        assert_eq!((a.tick(a.due()), b.tick(b.due())), (vec![Do::Text { id: of_a, way: Way::Fsk, here: 0 }], vec![Do::Text { id: of_b, way: Way::Fsk, here: 0 }]));
        a.sent(t + 3.0);
        b.sent(t + 3.0);
        // (the called one waits a frame longer, whatever chance adds)
        assert!(a.due() < b.due(), "{} {}", a.due(), b.due());
        assert_eq!(a.tick(a.due()), [Do::Text { id: of_a, way: Way::Fsk, here: 0 }]);
        let t = t + 12.0;
        a.sent(t);
        assert_eq!(b.text(t, s, of_a, (0, 0x80), Way::Fsk, 5.0, false), [Do::Tell(Tell::Received(of_a))]);
        let Do::Send(r, _) = b.tick(b.due()).remove(0) else { panic!() };
        assert!(matches!(r, Frame::Receipt { missing: 0, want: true, .. }), "{r:?}");
        b.sent(t + 2.0);
        assert_eq!(b.due(), t + 2.0 + AGAIN_S);
        assert_eq!(b.tick(b.due()), [Do::Text { id: of_b, way: Way::Fsk, here: 0 }]);
        // (nothing said just before: the ordinary wait)
        b.sent(t + 5.0);
        assert!(b.due() > t + 5.0 + b.cfg.reply_s(b.turn));
        assert_eq!(a.frame(t + 2.0, &r, Way::Fsk, 5.0, &nothing), [Do::Tell(Tell::Delivered(of_a))]);
    }

    /// A short text goes in one packet, not in a whole block of the same packet eight times.
    #[test]
    fn a_few_packets_take_a_shallow_block() {
        let (mut a, _, t) = linked();
        a.send(t, 1, 100, false);
        assert_eq!(a.tick(a.due()), [Do::Data { id: 1, packets: 1, step: 0, fresh: true }], "4.5 s at the slow step, 3.75 at the one told");
        let (mut a, _, t) = linked();
        a.send(t, 2, 300, false); // 3 packets and one more
        assert_eq!(a.tick(a.due()), [Do::Data { id: 2, packets: 4, step: 1, fresh: true }]);
        let s = &cfg().ladders[0][1];
        assert_eq!((s.whole(5), s.whole(8), s.whole(9)), (8, 8, 16));
        assert_eq!((s.seconds(4), s.seconds(8), s.seconds(16)), (6.0, 9.0, 15.0));
    }

    /// One keys its radio by hand, the other by VOX: the slower pause is both's, once the frames have told it.
    #[test]
    fn the_longer_pause_is_the_sessions() {
        let mut slow = cfg();
        slow.turn_s = 3.7;
        let (mut a, mut b) = (Station::new("a", cfg(), 1), Station::new("b", slow, 2));
        a.call(0.0, "b", 0);
        let Do::Send(call, _) = a.tick(0.0).remove(0) else { panic!() };
        a.sent(1.4);
        b.frame(1.9, &call, Way::Fsk, 5.0, &nothing);
        assert_eq!((a.turn_s(), b.turn_s()), (0.5, 4.0));
        b.answer(2.0);
        assert_eq!(b.sends_next(), Some(2.0));
        let Do::Send(answer, _) = b.tick(b.due()).remove(0) else { panic!() };
        assert_eq!(b.sends_next(), None, "it is sending");
        a.frame(4.0, &answer, Way::Fsk, 5.0, &nothing);
        assert_eq!((a.turn_s(), a.sends_next()), (4.0, Some(8.0)));
        assert_eq!((pause_s(pause_code(0.1)), pause_s(pause_code(2.0)), pause_s(pause_code(60.0)), pause_s(15)), (0.2, 2.0, 10.0, 10.0));
    }

    /// An object broken off with its session goes on in the next one: its sender asks first, and sends only the rest.
    #[test]
    fn a_broken_object_goes_on_in_the_next_session() {
        let (mut a, _, t) = linked();
        a.send(t, 7, 2400, false);
        a.tick(a.due());
        a.sent(t + 21.0);
        a.end(t + 21.0);
        assert!(matches!(a.tick(t + 21.0)[..], [Do::Send(Frame::Bye { .. }, _)]));
        a.sent(t + 22.4);
        assert_eq!((a.state, a.waiting().collect::<Vec<_>>()), (State::Idle, vec![7]));
        a.call(t + 60.0, "Ivan", 0);
        a.tick(t + 60.0);
        a.sent(t + 61.4);
        a.frame(t + 65.0, &Frame::Answer { session: a.session, step: 1, pause: 0, closes: 1, want: false, from: "Ivan".into() }, Way::Fsk, 5.0, &nothing);
        let ask = a.tick(a.due());
        assert_eq!(ask, [Do::Send(Frame::Ask { session: a.session, id: 7, silent: 1 }, Way::Fsk)]);
        a.sent(t + 68.0);
        a.frame(t + 71.0, &Frame::Receipt { session: a.session, id: 7, missing: 3, symbol: 120, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP }, Way::Fsk, 5.0, &nothing);
        assert_eq!(a.tick(a.due()), [Do::Data { id: 7, packets: 4, step: 1, fresh: false }]);
    }

    /// The user ends the link the moment the partner's object is whole: the partner is told both.
    #[test]
    fn a_goodbye_does_not_eat_the_receipt() {
        let whole = Some(Lack::of(0, 120));
        let (mut a, mut b, t) = linked();
        a.send(t, 7, 100, false);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
        assert_eq!(b.data(t + 9.0, 7, whole, &heard(None, &[12.0], 1.0)), [Do::Tell(Tell::Received(7))]);
        a.sent(t + 9.8);
        b.end(t + 9.1);
        let Do::Send(f, _) = b.tick(b.due()).remove(0) else { panic!() };
        assert!(matches!(f, Frame::Receipt { id: 7, missing: 0, last: true, .. }));
        assert!(b.ending());
        b.sent(t + 11.0);
        assert!(b.ending(), "until the partner's goodbye");
        assert_eq!(a.frame(t + 12.0, &f, Way::Fsk, 12.0, &nothing), [Do::Tell(Tell::Delivered(7)), Do::Tell(Tell::Goodbye)]);
        let Do::Send(bye, _) = a.tick(a.due()).remove(0) else { panic!() };
        assert!(matches!(bye, Frame::Bye { .. }));
        a.sent(t + 14.0);
        assert_eq!((a.state, a.due(), a.ending()), (State::Idle, f64::INFINITY, false));
        assert_eq!(b.frame(t + 14.5, &bye, Way::Fsk, 12.0, &nothing), [Do::Tell(Tell::Parted)]);
        assert_eq!((b.state, b.due(), b.ending()), (State::Idle, f64::INFINITY, false));
        // while it is still being heard: after it, with its receipt
        let (mut a, mut b, t) = linked();
        a.send(t, 8, 2400, false);
        a.tick(a.due());
        b.busy(t + 20.0);
        b.end(t + 10.0);
        assert!(b.due() >= t + 20.5, "not into its sending");
        assert_eq!(b.data(t + 19.0, 8, lack(3), &heard(None, &[12.0], 1.0)), []);
        assert!(matches!(b.tick(b.due())[..], [Do::Send(Frame::Receipt { id: 8, missing: 3, last: true, .. }, _)]));
        b.sent(t + 22.0);
        // it was not heard: the partner asks, and is told again; not for ever
        let ask = Frame::Ask { session: b.session, id: 8, silent: 0 };
        for i in 0..GOODBYES as usize + 2 {
            let now = t + 30.0 + 10.0 * i as f64;
            b.frame(now, &ask, Way::Fsk, 12.0, &|_| lack(3));
            let said = b.due().is_finite().then(|| b.tick(now + 1.0));
            assert_eq!(said.is_some(), i < GOODBYES as usize);
            if said.is_some() { b.sent(now + 2.4); }
        }
    }

    /// Run 64: a call given up is told. The card there goes out, or the one who has answered it learns that nobody is there; and
    /// whoever has ended it is free at once.
    #[test]
    fn a_call_given_up_is_told() {
        let both = Config { ways: vec![AIR_WAYS], ..cfg() };
        let start = |called: bool| {
            let (mut a, mut b) = (Station::new("A", both.clone(), 1), Station::new("B", both.clone(), 2));
            a.call(0.0, "B", 0);
            let Do::Send(call, way) = a.tick(0.0).remove(0) else { panic!() };
            a.sent(1.4);
            if called { b.frame(1.9, &call, way, 5.0, &nothing); }
            (a, b)
        };
        let bye = |s: &mut Station, t: f64| {
            let Do::Send(f @ Frame::Bye { .. }, Way::Qpsk) = s.tick(t).remove(0) else { panic!() };
            assert!(!s.ending());
            s.sent(t + 1.4);
            assert!(s.due().is_infinite(), "said once");
            f
        };
        // while the card is there
        let (mut a, mut b) = start(true);
        a.end(4.0);
        assert!(a.state == State::Idle && !a.ending());
        let f = bye(&mut a, 4.0);
        assert_eq!(b.frame(6.0, &f, Way::Qpsk, 5.0, &nothing), [Do::Tell(Tell::Missed("A".into(), false))]);
        assert_eq!((b.state, b.due()), (State::Idle, f64::INFINITY));
        // that was lost, and the tap comes: its answer is told that nobody is there
        let (mut a, mut b) = start(true);
        a.end(4.0);
        bye(&mut a, 4.0);
        b.answer(7.0);
        assert!(b.answering());
        let Do::Send(answer, way) = b.tick(b.due()).remove(0) else { panic!() };
        b.sent(8.5);
        assert_eq!(a.frame(9.0, &answer, way, 5.0, &nothing), []);
        assert!(!a.ending());
        let f = bye(&mut a, 10.0);
        assert_eq!(b.frame(12.0, &f, Way::Qpsk, 5.0, &nothing), [Do::Tell(Tell::Missed("A".into(), true))]);
        let Do::Send(last, way) = b.tick(b.due()).remove(0) else { panic!() };
        b.sent(14.0);
        assert_eq!(a.frame(14.5, &last, way, 5.0, &nothing), []);
        assert!(a.due().is_infinite() && b.due().is_infinite() && !b.ending());
        // nobody confirms the answer: no link, and it is said so
        let (_, mut b) = start(true);
        b.answer(3.0);
        let (mut told, mut said) = (vec![], 0);
        while b.due().is_finite() {
            let t = b.due();
            for d in b.tick(t) { match d { Do::Tell(x) => told.push(x), _ => { said += 1; b.sent(t + 1.4); } } }
        }
        assert_eq!((told, said), (vec![Tell::NoAnswer], ANSWER_TRIES));
        // the one who has answered thinks better of it, its answer lost: the caller stops, and if it calls on it is told again
        let (mut a, mut b) = start(true);
        b.answer(3.0);
        b.tick(b.due());
        b.sent(4.5);
        b.end(5.0);
        assert!(b.state == State::Idle && !b.ending());
        let call = Frame::Call { session: a.session, kind: 0, pause: 0, closes: 1, last: true, from: "A".into(), to: "B".into() };
        assert_eq!((b.frame(8.0, &call, Way::Qpsk, 5.0, &nothing), b.state), (vec![], State::Idle), "it does not ring again");
        let f = bye(&mut b, 9.0);
        assert_eq!(a.frame(11.0, &f, Way::Qpsk, 5.0, &nothing), [Do::Tell(Tell::NoAnswer)]);
        // given up and called again at once, in the middle of that goodbye: the new call follows it, and is the one answered there
        let (mut a, mut b) = start(true);
        a.end(4.0);
        a.tick(4.0);
        a.call(4.5, "B", 0);
        assert!(a.due().is_infinite());
        a.sent(5.4);
        let Do::Send(call, _) = a.tick(a.due()).remove(0) else { panic!() };
        assert!(a.state == State::Calling && b.session != a.session);
        b.frame(7.0, &call, Way::Qpsk, 5.0, &nothing);
        assert_eq!((b.state, b.session), (State::Ringing, a.session));
        // nothing was said yet: nothing to take back
        let mut a = Station::new("A", both.clone(), 1);
        a.call(0.0, "B", 0);
        a.end(0.0);
        assert!(a.due().is_infinite());
        // other settings do not wait for the goodbye
        let (mut a, _) = start(false);
        a.end(2.0);
        assert!(a.configure("C", both.clone()) && a.due().is_infinite());
    }

    /// A goodbye is answered by one, and both are done. Lost, it is said twice more, then the link is over without; the one
    /// who was told says it again as often as it is asked, and nothing more.
    #[test]
    fn a_goodbye_is_answered() {
        let (mut a, mut b, t) = linked();
        for s in [&mut a, &mut b] { s.cfg.ways = vec![[Way::Fsk, Way::Qpsk, Way::Hop64]]; }
        a.end(t);
        let Do::Send(bye, way) = a.tick(a.due()).remove(0) else { panic!() };
        a.sent(t + 1.4);
        assert_eq!(b.frame(t + 2.0, &bye, way, 9.0, &nothing), [Do::Tell(Tell::Goodbye)]);
        assert!(b.ending() && b.linked_session().is_none());
        let Do::Send(reply, _) = b.tick(b.due()).remove(0) else { panic!() };
        b.sent(t + 4.0);
        assert!(!b.ending() && b.due().is_infinite());
        // that was lost: said again, in the next kind of frame, and answered in that kind
        assert!(a.ending() && a.due() > t + 4.0, "not over the reply: {}", a.due() - t);
        let t = a.due();
        let Do::Send(again, other) = a.tick(t).remove(0) else { panic!() };
        assert!(again == bye && other != way);
        a.sent(t + 1.4);
        assert_eq!(b.frame(t + 2.0, &again, other, 9.0, &nothing), [], "told once");
        assert_eq!(b.tick(b.due()), [Do::Send(reply.clone(), other)]);
        b.sent(t + 4.0);
        assert_eq!(a.frame(t + 4.5, &reply, other, 9.0, &nothing), [Do::Tell(Tell::Parted)]);
        assert!(!a.ending() && a.due().is_infinite() && a.linked_session().is_none());
        // nobody there
        let (mut a, _, t) = linked();
        a.end(t);
        let (mut now, mut said) = (t, 0);
        while a.due().is_finite() {
            now = now.max(a.due());
            for d in a.tick(now) { assert!(matches!(d, Do::Send(Frame::Bye { .. }, _))); said += 1; now += 1.4; a.sent(now); }
        }
        assert_eq!((said, a.ending()), (1 + GOODBYE_AGAIN, false));
        assert!(now < t + 40.0, "{}", now - t);
        // a call may begin before it is over
        let (mut a, _, t) = linked();
        a.end(t);
        a.tick(a.due());
        a.sent(t + 1.4);
        a.call(t + 2.0, "Ivan", 0);
        assert!(matches!(a.tick(t + 2.0)[..], [Do::Send(Frame::Call { .. }, _)]) && !a.ending());
    }

    /// A longer text goes between two bursts of a picture, which then goes on from where it was; and before one that waits.
    #[test]
    fn a_long_text_does_not_wait_for_a_picture() {
        let of = |a: &Station, id, missing| Frame::Receipt { session: a.session, id, missing, symbol: 120, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
        let (mut a, _, t) = linked();
        a.send(t, 7, 24000, false);
        a.tick(a.due());
        a.sent(t + 30.0);
        a.send(t + 30.5, 8, 5000, false);
        a.send_words(t + 31.0, 9, 700, false);
        a.frame(t + 33.0, &of(&a, 7, 150), Way::Fsk, 10.0, &nothing);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 9, fresh: true, .. }]));
        assert_eq!(a.waiting().collect::<Vec<_>>(), [9, 7, 8]);
        a.sent(t + 45.0);
        // a second one waits for the first, not between its bursts
        a.send_words(t + 46.0, 10, 700, false);
        a.frame(t + 47.0, &of(&a, 9, 2), Way::Fsk, 10.0, &nothing);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 9, fresh: false, .. }]));
        a.sent(t + 55.0);
        for (id, now) in [(9, t + 57.0), (10, t + 70.0)] {
            assert_eq!(a.frame(now, &of(&a, id, 0), Way::Fsk, 10.0, &nothing), [Do::Tell(Tell::Delivered(id))]);
            let d = a.tick(a.due());
            if id == 9 { assert!(matches!(d[..], [Do::Data { id: 10, .. }]), "{d:?}"); }
            // (not asked for: this session knows what is missing)
            else { assert!(matches!(d[..], [Do::Data { id: 7, fresh: false, packets: 24.., .. }]), "{d:?}"); }
            a.sent(now + 8.0);
        }
        // put off and stopped by our user: the partner has a part of it; the link broken: asked for in the next one
        for stop in [true, false] {
            let (mut a, _, t) = linked();
            a.send(t, 7, 24000, false);
            a.tick(a.due());
            a.sent(t + 30.0);
            a.send_words(t + 31.0, 9, 700, false);
            a.frame(t + 33.0, &of(&a, 7, 150), Way::Fsk, 10.0, &nothing);
            a.tick(a.due());
            if stop { assert!(a.cancel(t + 40.0, 7) && a.waiting().eq([9])); continue; }
            a.sent(t + 45.0);
            a.end(t + 46.0);
            assert!(a.queue.iter().all(|w| w.kept.is_none() && w.begun) && a.waiting().eq([9, 7]));
        }
    }

    #[test]
    fn the_first_packets_again() {
        let map = |k: usize, lost: &[usize]| packet_map(k, |i| !lost.contains(&i));
        assert_eq!(first_again(&map(40, &[0, 1, 5, 20, 39]), 40, 30, 11), (vec![0, 1, 5], 0));
        assert_eq!(first_again(&map(40, &[0, 5]), 40, 4, 11), (vec![0], 0), "the rest was not sent yet");
        assert_eq!(first_again(&map(40, &[20]), 40, 40, 11), (vec![], 0));
        assert_eq!(first_again(&NO_MAP, 40, 40, 11), (vec![], 0), "nothing told");
        // three packets a cell: which of them is not told
        assert_eq!(first_again(&map(312, &[4]), 312, 312, 5), (vec![3, 4], 2));
        // all that was lost: each packet named; 4 not sent yet; with repair packets in place of 3 of them
        assert_eq!(lost_again(&map(40, &[0, 1, 5, 20, 39]), 40, 40, 5), Some((vec![0, 1, 5, 20, 39], 0)));
        assert_eq!(lost_again(&map(40, &[0, 5, 36, 37, 38, 39]), 40, 36, 6), Some((vec![0, 5], 0)));
        assert_eq!(lost_again(&map(40, &[0, 1, 5, 20, 39]), 40, 40, 2), Some((vec![0, 1], 0)));
        assert_eq!(lost_again(&map(40, &[]), 40, 40, 0), None);
        // cells of 3: a run of lost packets is known well, single ones are not
        let run: Vec<usize> = (100..130).collect();
        assert_eq!(lost_again(&map(312, &run), 312, 312, 30), Some(((99..132).collect(), 3)));
        assert_eq!(lost_again(&map(312, &[10, 50, 90]), 312, 312, 3), None);
    }

    /// Ended before the caller has confirmed our answer: the goodbye waits for that, not to meet it.
    #[test]
    fn a_goodbye_does_not_meet_the_confirmation() {
        for heard in [true, false] {
            let (mut a, mut b) = (Station::new("A", cfg(), 1), Station::new("B", cfg(), 2));
            a.call(0.0, "B", 0);
            let Do::Send(call, _) = a.tick(0.0).remove(0) else { panic!() };
            a.sent(1.4);
            b.frame(1.5, &call, Way::Fsk, 5.0, &nothing);
            b.answer(1.6);
            let Do::Send(answer, _) = b.tick(b.due()).remove(0) else { panic!() };
            b.sent(3.4);
            a.frame(3.5, &answer, Way::Fsk, 5.0, &nothing);
            b.end(3.6);
            let at = a.due();
            let Do::Send(confirmed, _) = a.tick(at).remove(0) else { panic!() };
            a.sent(at + 1.4);
            assert!(!b.ending() && b.due() > at + 1.4 + b.cfg.decode_s, "{} into {at}", b.due());
            if heard { b.frame(at + 1.9, &confirmed, Way::Fsk, 5.0, &nothing); assert!(b.due() < at + 3.0); }
            let Do::Send(bye, _) = b.tick(b.due()).remove(0) else { panic!() };
            assert_eq!(a.frame(20.0, &bye, Way::Fsk, 5.0, &nothing), [Do::Tell(Tell::Goodbye)]);
        }
    }

    /// The same receipt heard twice, before our next burst or told during it (run 50): nothing new, the next burst goes
    /// at the same step and its own receipt is waited for.
    #[test]
    fn a_receipt_told_twice_changes_nothing() {
        for late in [false, true] {
            let (mut a, _, t) = linked();
            a.send(t, 7, 12000, false);
            assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
            a.sent(t + 30.0);
            let r = Frame::Receipt { session: a.session, id: 7, missing: 60, symbol: 120, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
            assert!(matches!(a.frame(t + 33.0, &r, Way::Fsk, 12.0, &nothing)[..], [Do::Tell(Tell::Lacks { missing: 60, .. })]));
            if !late { assert_eq!(a.frame(t + 33.3, &r, Way::Fsk, 12.0, &nothing), []); }
            assert!(a.due() < t + 34.0);
            assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, step: 1, .. }]), "not a slower one");
            if late { assert_eq!(a.frame(t + 35.0, &r, Way::Fsk, 12.0, &nothing), []); }
            a.sent(t + 60.0);
            assert!(a.due() > t + 60.0 + 2.0, "the receipt has its time: {}", a.due() - t - 60.0);
        }
    }

    #[test]
    fn a_lead_in_tone_sounds_within_the_pause() {
        let mut b = Station::new("Ivan", Config { turn_s: 2.0, lead_s: 0.75, ..cfg() }, 2);
        let call = Frame::Call { session: 5, kind: 0, pause: 0, closes: 1, last: true, from: "A".into(), to: String::new() };
        b.frame(10.0, &call, Way::Fsk, 5.0, &nothing);
        b.answer(30.0);
        b.frame(30.5, &call, Way::Fsk, 5.0, &nothing);
        assert_eq!(b.due(), 30.5 + 2.0 - 0.75);
    }

    /// What Ivan did not get is not for Olena: it waits for Ivan.
    #[test]
    fn another_partner_never_gets_it() {
        let (mut a, _, t) = linked();
        a.send(t, 7, 2400, false);
        a.tick(a.due());
        a.sent(t + 21.0);
        a.end(t + 21.0);
        a.tick(t + 21.0);
        a.sent(t + 22.4);
        let mut answered = |to: &str, t: f64| {
            a.call(t, "", 0);
            a.tick(t);
            a.sent(t + 1.4);
            a.frame(t + 5.0, &Frame::Answer { session: a.session, step: 1, pause: 0, closes: 1, want: false, from: to.into() }, Way::Fsk, 5.0, &nothing);
            let first = a.tick(a.due());
            a.sent(t + 7.0);
            first
        };
        assert!(matches!(answered("Olena", t + 60.0)[..], [Do::Send(Frame::Answer { want: false, .. }, _)]));
        assert_eq!(a.waits_for(7), "Ivan");
        a.send(t + 67.0, 8, 100, false);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 8, .. }]), "Olena's own goes");
        a.sent(t + 75.0);
        a.end(t + 75.0);
        a.tick(t + 75.0);
        a.sent(t + 76.4);
        a.call(t + 100.0, "IVAN", 0);
        a.tick(t + 100.0);
        a.sent(t + 101.4);
        a.frame(t + 105.0, &Frame::Answer { session: a.session, step: 1, pause: 0, closes: 1, want: false, from: "Ivan".into() }, Way::Fsk, 5.0, &nothing);
        assert_eq!(a.tick(a.due()), [Do::Send(Frame::Ask { session: a.session, id: 7, silent: 1 }, Way::Fsk)]);
    }

    #[test]
    fn an_objects_packets_keep_their_size() {
        let (mut a, _, t) = linked();
        a.send(t, 3, 6000, false);
        a.tick(a.due());
        a.sent(t + 30.0);
        // "fast" has packets of another size: the best of the same size goes on
        a.frame(t + 32.0, &Frame::Receipt { session: a.session, id: 3, missing: 30, symbol: 120, step: 2, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP }, Way::Fsk, 20.0, &nothing);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { step: 1, .. }]));
    }

    #[test]
    fn a_partner_gone_ends_it_soon_and_for_good() {
        let (mut a, _, t) = linked();
        a.send(t, 3, 2400, false);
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
        // (its user is told which of ours was not answered for)
        assert_eq!((told, a.state), (vec![Tell::Unsent(3), Tell::Lost], State::Idle));
        assert!((1 + TRIES as usize..12).contains(&sent), "{sent}");
        assert!(now - t < 120.0, "{now}");
        // and a call nobody answers
        a.call(now, "Ivan", 0);
        let mut calls = 0;
        while a.due().is_finite() {
            let t = a.due();
            for d in a.tick(t) { if let Do::Send(_, _) = d { calls += 1; a.sent(t + 1.4); } }
        }
        assert_eq!((calls, a.state), (1, State::Idle), "by radio one call");
    }

    /// The same two in a link of `kind`, after `t`.
    fn linked_by(kind: u8) -> (Station, Station, f64) {
        let (mut a, mut b, t) = linked();
        (a.kind, b.kind) = (kind, kind);
        for s in [&mut a, &mut b] {
            s.cfg.ladders = vec![s.cfg.ladders[0].clone(); 3];
            s.cfg.ways = vec![AIR_WAYS; 3];
            s.timer = t + s.silence_s();
        }
        (a, b, t)
    }

    /// The partner was heard in the slowest kind; its data go on after a receipt of ours in a shorter one: that one is enough from then
    /// on, and so down to the first.
    #[test]
    fn a_receipt_heard_in_a_shorter_kind_ends_the_slow_one() {
        let (_, mut b, mut t) = linked_by(KIND_AIR);
        b.frame(t, &Frame::Ask { session: b.session, id: 7, silent: 0 }, Way::Hop64, 5.0, &nothing);
        let mut ways = vec![];
        for missing in [80, 70, 60, 50, 40, 30, 20, 10] {
            let Do::Send(_, way) = b.tick(b.due()).remove(0) else { panic!() };
            ways.push(way);
            b.sent(t + 5.0);
            t += 20.0;
            b.data(t, 7, lack(missing), &heard(Some(1), &[8.0], 0.9));
        }
        assert_eq!(ways, [Way::Hop64, Way::Hop64, Way::Hop64, Way::Hop16, Way::Hop16, Way::Hop16, Way::Qpsk, Way::Qpsk]);
    }

    /// Silence does not end a link: now and then the caller asks whether the partner is there, and its "nothing" is enough.
    #[test]
    fn a_silent_link_is_checked_and_stays() {
        let (mut a, mut b, mut t) = linked_by(KIND_AIR);
        for _ in 0..5 {
            assert!(a.due() > t + CHECK_S - 10.0 && a.due() < b.due(), "{} {} {t}", a.due(), b.due());
            t = a.due();
            let Do::Send(ask, way) = a.tick(t).remove(0) else { panic!() };
            assert!(matches!(ask, Frame::Ask { id: CHECK_ID, .. }) && way == Way::Qpsk);
            a.sent(t + 1.4);
            assert_eq!(b.frame(t + 2.0, &ask, way, 10.0, &nothing), [Do::Tell(Tell::Beacon)]);
            let Do::Send(r, way) = b.tick(b.due()).remove(0) else { panic!() };
            assert!(matches!(r, Frame::Receipt { missing: NOTHING, .. }));
            b.sent(t + 4.0);
            assert_eq!(a.frame(t + 4.5, &r, way, 10.0, &nothing), [Do::Tell(Tell::Beacon)]);
            t += 4.5;
        }
        assert_eq!((a.state, b.state), (State::Linked, State::Linked));
        // what is sent after a silence asks first, and goes when the partner has said "nothing"
        a.send(t + 300.0, 7, 2400, false);
        let ask = a.tick(a.due());
        assert!(matches!(ask[..], [Do::Send(Frame::Ask { id: 7, .. }, _)]), "{ask:?}");
        // words do not ask, unless some of them may be there
        for begun in [false, true] {
            let (mut a, _, t) = linked_by(KIND_AIR);
            a.cfg.ladders = ladders();
            a.send_words(t + 300.0, 7, 300, begun);
            let first = a.tick(a.due());
            assert_eq!(matches!(first[..], [Do::Send(Frame::Ask { id: 7, .. }, _)]), begun, "{first:?}");
            assert!(begun || matches!(first[..], [Do::Data { id: 7, .. }]), "{first:?}");
        }
    }

    /// Nobody replies: asked several times, some minutes, then the link is lost. By radio nothing is sent: it just closes.
    #[test]
    fn a_silent_link_with_nobody_there_is_lost() {
        for (kind, checks, end) in [(KIND_AIR, CHECK_TRIES, Tell::Lost), (KIND_ULTRA, CHECK_TRIES, Tell::Lost), (KIND_RADIO, 0, Tell::Ended)] {
            let (mut a, _, t) = linked_by(kind);
            let (mut sent, mut now, mut told) = (vec![], t, vec![]);
            // (what the user sees: when it will end, from the first to the last)
            let mut says = vec![a.closes_at().expect("silent")];
            while a.due().is_finite() {
                says.extend(a.closes_at());
                now = a.due();
                for d in a.tick(now) {
                    match d {
                        Do::Send(Frame::Ask { id: CHECK_ID, .. }, way) => { sent.push(way); a.sent(now + 1.4); }
                        Do::Tell(t) => told.push(t),
                        d => panic!("{d:?}"),
                    }
                }
            }
            assert_eq!((sent.len(), told, a.state), (checks as usize, vec![end], State::Idle));
            assert!(says.iter().all(|s| (s - now).abs() < 20.0) && a.closes_at().is_none(), "{says:?} {now}");
            if kind == KIND_RADIO { assert!((CLOSE_S..CLOSE_S + 1.0).contains(&(now - t))); continue; }
            assert_eq!(sent, [Way::Qpsk, Way::Hop16, Way::Hop64, Way::Hop16, Way::Hop64, Way::Hop16, Way::Hop64]);
            assert!((CHECK_S + 120.0..CHECK_S + 400.0).contains(&(now - t)), "{}", now - t);
        }
    }

    /// "Is the partner there?": the reply says how; without one it is asked in ever sturdier frames, and the link stays. An object on its way goes on.
    #[test]
    fn a_ping_asks_and_the_link_stays() {
        let reply = |a: &Station| Frame::Receipt { session: a.session, id: CHECK_ID, missing: NOTHING, symbol: 0, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
        let (mut a, _, t) = linked_by(KIND_AIR);
        assert!(!Station::new("x", cfg(), 1).ping(0.0), "no link");
        assert!(a.ping(t + 20.0) && !a.ping(t + 20.0));
        let at = a.due();
        assert!(at < t + 22.0);
        assert!(matches!(a.tick(at)[..], [Do::Send(Frame::Ask { id: CHECK_ID, .. }, Way::Qpsk)]));
        a.sent(at + 1.4);
        let r = reply(&a);
        assert_eq!(a.frame(at + 3.5, &r, Way::Qpsk, 11.0, &nothing), [Do::Tell(Tell::Pinged(Some(Pinged { seconds: 3.5, snr_db: 11.0, step: 1, tries: 1 })))]);
        assert!(a.due() > at + 100.0, "nothing more is asked");
        // nobody replies
        assert!(a.ping(at + 20.0));
        let (mut ways, mut told) = (vec![], vec![]);
        while told.is_empty() {
            let now = a.due();
            for d in a.tick(now) { match d { Do::Send(_, way) => { ways.push(way); a.sent(now + 1.4); } Do::Tell(t) => told.push(t), d => panic!("{d:?}") } }
        }
        assert_eq!((ways, told, a.state), (vec![Way::Qpsk, Way::Hop16, Way::Hop64], vec![Tell::Pinged(None)], State::Linked));
        // tapped while a frame of ours still sounds, or before our receipt has gone: soon after it, not at the next check of a silent link
        let (mut b, _, t0) = linked_by(KIND_AIR);
        b.frame(t0 + 1.0, &Frame::Ask { session: b.session, id: CHECK_ID, silent: 0 }, Way::Qpsk, 11.0, &nothing);
        assert!(b.ping(t0 + 1.1));
        let at_b = b.due();
        assert!(matches!(b.tick(at_b)[..], [Do::Send(Frame::Receipt { .. }, _)]));
        b.sent(at_b + 1.4);
        let ask = b.due();
        assert!(ask < at_b + 6.0, "{}", ask - at_b);
        assert!(matches!(b.tick(ask)[..], [Do::Send(Frame::Ask { id: CHECK_ID, .. }, _)]));
        // amid an object: after its receipt, and then the rest of it
        let t = at + 200.0;
        a.cfg.ladders = ladders();
        a.send_words(t, 7, 2400, false);
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, .. }]));
        assert!(a.ping(t + 1.0));
        a.sent(t + 20.0);
        let lacks = Frame::Receipt { session: a.session, id: 7, missing: 5, symbol: 108, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
        a.frame(t + 23.0, &lacks, Way::Qpsk, 11.0, &nothing);
        assert!(matches!(a.tick(a.due())[..], [Do::Send(Frame::Ask { id: CHECK_ID, .. }, Way::Qpsk)]));
        a.sent(t + 25.0);
        let r = reply(&a);
        assert!(matches!(a.frame(t + 28.0, &r, Way::Qpsk, 11.0, &nothing)[..], [Do::Tell(Tell::Pinged(Some(_)))]));
        assert!(matches!(a.tick(a.due())[..], [Do::Data { id: 7, fresh: false, .. }]), "what it lacks");
    }

    /// Run 80, the computer: it hears the phone well and is heard badly. The kind in which its receipt was lost is not taken again for DEAF
    /// exchanges, however short the kind the partner asks in; twice as many the next time; at once when the partner comes nearer.
    #[test]
    fn a_kind_that_was_not_heard_is_left_alone() {
        let both = Config { ways: vec![AIR_WAYS; 2], ladders: vec![ladders()[KIND_AIR as usize].clone(); 2], ..cfg() };
        let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_AIR, ..Station::new("B", both, 2) };
        // (an object that came whole; is the receipt heard? if not it is asked for)
        let mut t = 0.0;
        let mut one = |b: &mut Station, id: u16, db: f64, hears: &dyn Fn(Way) -> bool| {
            t += 10.0;
            b.data(t, id, Some(Lack::of(0, 108)), &heard(Some(1), &[db], 1.0));
            let mut said = vec![];
            loop {
                let now = b.due();
                let Do::Send(_, way) = b.tick(now).remove(0) else { panic!() };
                said.push(way);
                b.sent(now + 1.0);
                t = now + 1.0;
                if hears(way) { return said; }
                t += 14.0;
                b.frame(t, &Frame::Ask { session: 5, id, silent: 20 }, Way::Qpsk, db, &|_| Some(Lack::of(0, 108)));
            }
        };
        let far = |way: Way| way != Way::Qpsk;
        let said: Vec<usize> = (0..30).map(|i| one(&mut b, 100 + i, 8.0, &far).len()).collect();
        assert_eq!(said.iter().filter(|&&n| n > 1).count(), 3, "{said:?}");
        // and it is heard again
        let near: Vec<Vec<Way>> = (0..40).map(|i| one(&mut b, 200 + i, 8.0, &|_| true)).collect();
        assert_eq!(near.last().unwrap(), &[Way::Qpsk]);
        assert!(b.deaf.is_none());
    }

    /// Run 80: 248 packets of ultra-room-64qam were sent as 204, 45 s of them, and 24 by themselves.
    #[test]
    fn a_short_tail_goes_with_its_burst() {
        let l = &ladders()[KIND_ULTRA as usize][5];
        let of = |packets| l.at_most(45.0, packets);
        let most = of(10_000);
        assert_eq!(of(248), 62, "{most}");
        assert!(of(248 + 60) == most && of(8) == most);
    }

    /// Run 80: eight blocks at 5 dB in the far room, then back: the third good burst is not held by them. Within a minute they still count.
    #[test]
    fn a_channel_that_got_better_is_believed() {
        let l = ladders()[KIND_ULTRA as usize].clone();
        let at = |modem: &str| l.iter().position(|s| s.modem == modem).unwrap();
        let told = |gap: f64| {
            let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_ULTRA, ..by_air() };
            for i in 0..8 { b.heard(10.0 * i as f64); b.choose(&heard(Some(at("ultra-room-bpsk")), &[5.5], 1.0), None); }
            for (i, (modem, db)) in [("ultra-room-bpsk", 10.5), ("ultra-room-qpsk", 11.9), ("ultra-room-16qam", 13.8)].into_iter().enumerate() {
                b.heard(70.0 + gap + 10.0 * i as f64);
                b.choose(&heard(Some(at(modem)), &[db], 1.0), None);
            }
            (b.snrs.len(), l[b.tell_step as usize].modem.clone())
        };
        assert_eq!(told(80.0), (3, "ultra-room-16qam".into()));
        assert_eq!(told(5.0).0, 7, "four of the eight were over a minute ago");
    }

    /// One lost block of a step may be bad luck, two are not (run 80: ultra-room-qpsk at 1.7 and at 4.2 dB).
    #[test]
    fn a_lone_block_lost_twice_is_a_failure() {
        let mut b = Station { state: State::Linked, sure: true, session: 5, kind: KIND_ULTRA, ..by_air() };
        let mut left = vec![];
        for _ in 0..2 {
            b.choose(&heard(Some(3), &[4.0], 0.0), None);
            left.push(b.failed.unwrap().left);
            b.choose(&heard(Some(1), &[5.0], 1.0), None);
        }
        assert_eq!(left, [1, FAILED_BURSTS]);
    }

    /// Our user sends something while the reply to a check is on its way: not over that.
    #[test]
    fn a_message_amid_a_check_waits_for_its_reply() {
        let (mut a, _, _) = linked_by(KIND_AIR);
        let t = a.due();
        a.tick(t);
        a.send_text(t + 0.5, text_id(1));
        a.sent(t + 1.4);
        assert!(a.due() > t + 1.4 + a.reply_s() - 0.01, "{}", a.due() - t);
        let r = Frame::Receipt { session: a.session, id: CHECK_ID, missing: NOTHING, symbol: 0, step: 1, moves: Moves::Unknown, want: false, last: false, more: false, map: NO_MAP };
        a.frame(t + 4.0, &r, Way::Qpsk, 10.0, &nothing);
        assert!(a.due() < t + 5.0);
        assert!(matches!(a.tick(a.due())[..], [Do::Text { .. }]));
    }

    #[test]
    fn nothing_is_sent_without_a_tap() {
        let mut b = Station::new("Ivan", cfg(), 3);
        let call = Frame::Call { session: 9, kind: 0, pause: 0, closes: 1, last: true, from: "x".into(), to: "Ivan".into() };
        b.frame(0.0, &call, Way::Fsk, 10.0, &nothing);
        for f in [Frame::Ask { session: 9, id: 0, silent: 0 }, Frame::Answer { session: 9, step: 0, pause: 0, closes: 1, want: false, from: "x".into() }] { b.frame(1.0, &f, Way::Fsk, 10.0, &nothing); }
        b.data(2.0, 0, lack(3), &heard(None, &[10.0], 1.0));
        assert_eq!(b.tick(b.due()), [Do::Tell(Tell::Missed("x".into(), false))], "the card goes out by itself");
        // a call to somebody else, and another session's frames in a link
        assert_eq!(b.frame(50.0, &Frame::Call { session: 9, kind: 0, pause: 0, closes: 1, last: true, from: "x".into(), to: "Petro".into() }, Way::Fsk, 10.0, &nothing), []);
        assert_eq!(b.frame(50.0, &Frame::Call { session: 9, kind: 13, pause: 0, closes: 1, last: true, from: "x".into(), to: "Ivan".into() }, Way::Fsk, 10.0, &nothing), [], "a ladder of a newer app");
        let (mut a, _, t) = linked();
        a.frame(t, &Frame::Ask { session: a.session ^ 1, id: 0, silent: 0 }, Way::Fsk, 10.0, &nothing);
        assert!(a.reply.is_none());
    }
}
