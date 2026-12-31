//! The two-way link of a receiver (EXPERIMENT exp/two-way): phonon_core::link's station and its ear on the receiver's own
//! audio, the objects to send, and what the app shows of it.
//!
//! Its clock is the audio fed: a receiver that is not fed does nothing. What it wants sent it says with
//! [`RxEvent::LinkSend`]; the shell takes the sound into a transmitter ([`Receiver::link_take`]), plays it as any other and
//! says when it is over ([`Receiver::link_sent`]), also when it could not be played. From the one to the other, and
//! [`DEAF_S`] more, the receiver hears silence: its own sound is not a partner's.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use phonon_core as ic;
use ic::header::Layout;
use ic::link::{self, Config, Do, Frame, State, Station, Step, Tell, Way};
use ic::link_ear::Ear;
use ic::rx::Event;
use ic::rx::{Locked, RxMemory};
use ic::stream::StreamEvent;
use ic::tx::TxParams;
use ic::tx_stream::TxStream;
use serde::Serialize;

use crate::receiver::RxEvent;
use crate::transmitter::SignalInfo;
use crate::{invalid, state, Receiver, Result, Transmitter, FS};

/// Our own sound still comes from the room and out of the sound card's buffers this long after its end.
const DEAF_S: f64 = 0.4;
/// ... in a link through the air, where the reply comes sooner: ours is 20 dB down before the speaker is told quiet (DESIGN E111).
const DEAF_AIR_S: f64 = 0.2;
/// The silence before our sound in a link through the air; a modem with a pilot needs more of it (0.1 s cost air-qpsk 0.8 dB in movement, DESIGN E111).
const LEAD_AIR_S: f64 = 0.1;
const LEAD_AIR_PILOT_S: f64 = 0.2;
/// The longest burst before a receipt.
const BURST_S: f64 = 45.0;
/// How late a reply can be told: the receiver's own 0.1 s for a frame, and the sound cards' buffers on both sides. (Near the
/// threshold it takes up to 2 s: then an ask may meet the late reply, and it is asked again.)
const DECODE_S: f64 = 0.7;
/// What is due is put off for sound that waits, but not longer than this.
const BEHIND_MOST_S: f64 = 30.0;
/// The longest text that goes in fsk16's frames: by air OFDM is faster over two of them (a one-block burst 4.1-4.9 s), by
/// radio over three (narrow 5.2-8.2 s).
const TEXT_FRAMES_AIR: usize = 2;
const TEXT_FRAMES_RADIO: usize = 3;
/// Messages go together up to so many letters (a burst of a few seconds: none of them is shown before all are there).
const TOGETHER_LETTERS: usize = 1200;
/// Contents sent before that are remembered: the partner is asked what it has of one before it is sent again.
const SENT_MAX: usize = 64;
/// Contents that were not delivered are kept so many (a picture's bytes are in each); the app has the older ones on its disk.
const UNSENT_MAX: usize = 8;

/// How this station sends.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkSettings {
    /// link::NAME_MAX letters
    pub name: String,
    /// from the partner's end to our first block: the lead-in tone, a VOX tail (at least the tone)
    pub pause_s: f64,
    /// a tone before every transmission, for a radio's VOX
    pub lead_in_s: f64,
    pub fm_comp: bool,
    /// when a silent link closes: by link::CLOSES_S
    pub closes: u8,
    /// a call here is answered with "it rings" by the device itself (never by radio)
    pub rings: bool,
    /// without a link: 0 everything is received, 1 calls alone in every kind of link, 2 + a kind: in that one
    pub waits: u8,
}

/// [`LinkSettings::waits`]
fn waits_of(code: u8) -> link::Waits {
    match code { 0 => link::Waits::Everything, 1 => link::Waits::Calls, k => link::Waits::CallsBy(k - 2) }
}

/// An object on its way, ours or the partner's.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkItem {
    pub id: u16,
    pub label: String,
    /// packets missing and all (0: not known yet)
    pub missing: usize,
    pub of: usize,
    /// ours: the partner it is for (it waits for a link with them)
    pub to: String,
    /// it goes, or comes, with that
    pub modem: String,
    /// the partner's: "picture" with its size, "file" (a longer text too), "" (its header is not known yet)
    pub kind: &'static str,
    pub size: [u16; 2],
    /// ours: which parts of it the partner has, by its last receipt: a '1' or a '0' for each (link::packet_map); "": not told
    pub cells: String,
    /// ours, while a burst of it sounds: its packets first .. first + packets (those from `of` on are repair packets)
    pub first: usize,
    pub packets: usize,
    /// ours: the object it goes in (several messages can go in one)
    pub with: u16,
}

/// The link as the app shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct LinkView {
    /// "idle", "calling", "ringing", "answering" (our user has answered, the caller was not heard since), "linked", "ending" (our user has ended it, goodbye is not said yet)
    pub state: &'static str,
    /// the partner's name, or whom we call ("": anybody)
    pub partner: String,
    /// the ladder of modems (link::KIND_RADIO, KIND_AIR, KIND_ULTRA)
    pub kind: u8,
    /// the Hz all of a link of this kind occupies, frames and data [lo, hi]: by radio and by ultrasound it is one narrow band, known from
    /// the start; by air None (the frames take 2 kHz, the data 20)
    pub band: Option<[f64; 2]>,
    /// the modem our data go with now
    pub modem: String,
    /// ... and their bytes a second while they sound
    pub speed: f64,
    /// something of ours is on air
    pub sending: bool,
    /// ours, not delivered yet, the one on its way first
    pub items: Vec<LinkItem>,
    /// the partner's, while it comes
    pub incoming: Option<LinkItem>,
    /// the modems of its ladder, by their steps ([`Receiver::link_tell`] names them by number)
    pub steps: Vec<String>,
    /// "ringing": whole seconds until the call is over here; else 0
    pub left_s: u32,
    /// "calling": the partner's device has said that it rings
    pub rung: bool,
    /// "calling" and silent: our user may call again
    pub again: bool,
    /// "answering": our answer goes after the caller's next call, not over it
    pub answer_waits: bool,
    /// "linked" and silent: whole seconds until the link ends if the partner is not heard (link::Station::closes_at); else 0
    pub closes_s: u32,
}

/// What a station's user is told once.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct LinkNews {
    /// "ringing", "rings" (our call, at the partner's), "linked", "no_answer", "missed" (a call here ended without a link; `id` 1: our user had answered), "other_version", "delivered", "received", "cancelled" (`id` of the partner's will not come), "unsent" (`id` of ours: the partner did not answer for it, [`Receiver::link_again`]; then "lost"), "lost", "ended" (nothing was said for long),
    /// "goodbye" (the partner's user has ended it), "parted" (ours has, and the partner's goodbye was heard after ours),
    /// "beacon" (the partner is there: a silent link was checked), "pinged" (our user's question whether it is; `text`: "SECONDS SNR STEP QUESTIONS", "": no reply)
    pub what: &'static str,
    /// the partner
    pub name: String,
    /// delivered, received: the object
    pub id: u16,
    pub label: String,
    /// received: a message's words (a mark before them: link::unmark)
    pub text: String,
    /// received, again, delivered: the modem it came or went with last (again: "" when nothing says)
    pub modem: String,
}

/// One object to send.
struct Content {
    /// messages, with their numbers; empty: a picture or a file
    texts: Vec<(u8, String)>,
    /// those of them our user has taken away since they went out: not told of any more
    gone: Vec<u8>,
    /// they go in frames (link::text_frames), not as an object
    frames: bool,
    layout: Layout,
    codec: u8,
    bytes: Arc<Vec<u8>>,
    label: String,
    /// packet size -> the next packet never sent
    next: BTreeMap<usize, usize>,
    /// the last receipt's
    missing: usize,
    of: usize,
    map: link::PacketMap,
    /// that receipt came after our last burst: nothing it lacks has gone out since
    told: bool,
    /// the burst on air
    first: usize,
    packets: usize,
    /// it went out with that last
    modem: String,
}

/// What waits to be played.
#[derive(Clone)]
enum Order {
    Frame(Frame, Way),
    /// a receipt, a short text of ours after it
    Both(Frame, Vec<Frame>, Way),
    Text(Vec<Frame>, Way),
    Burst { layout: Layout, codec: u8, bytes: Arc<Vec<u8>>, step: Step, again: Vec<usize>, first: usize, packets: usize, round: usize },
}

/// What the headers said of the partner's object heard last.
#[derive(Default)]
struct Coming {
    /// the object
    id: u16,
    modem: String,
    kind: &'static str,
    size: [u16; 2],
    /// one block, whole or not at all, as a few words go: nothing to show of it on its way
    short: bool,
}

/// Our half of a test of the channel: the steps to try, those tried, the one on its way.
struct Probes {
    left: VecDeque<u8>,
    /// the slower ones, the next one last: for when the first did not come
    slower: Vec<u8>,
    tried: Vec<u8>,
    /// one came whole
    came: bool,
    id: u16,
    /// the partner began it: its half is done
    back: bool,
}

pub(crate) struct LinkApp {
    probes: Option<Probes>,
    /// how the partner's last burst at each step of the ladder came: codewords, of so many, the SNR (at most one for each step)
    came: BTreeMap<u8, (usize, usize, f64)>,
    st: Station,
    ear: Ear,
    settings: LinkSettings,
    contents: BTreeMap<u16, Content>,
    /// those the partner did not answer for, UNSENT_MAX of them: our user may send them once more
    unsent: VecDeque<(u16, Content)>,
    /// the next short text's number (a random start: a partner remembers those of an earlier run of the app)
    next_text: u8,
    sent_ids: VecDeque<u16>,
    bursts: usize,
    order: Option<Order>,
    /// from an order until its sound is over
    sending: bool,
    deaf_until: f64,
    /// the sound recorded and not fed yet (Receiver::link_behind)
    behind_s: f64,
    incoming: Option<u16>,
    coming: Coming,
    /// the messages of the object that came whole last, and its id (link::texts_of_object)
    words: Option<(u16, Vec<(u8, String)>)>,
    /// the modem of the partner's last frame
    heard_by: &'static str,
    shown: LinkView,
    /// lines for the link's log ([`RxEvent::LinkLog`]) since the last step
    log: Vec<(f64, String)>,
}

/// "5 blocks, SNR 11.2 (8.6-11.8)"
fn snr_words(v: &[f64]) -> String {
    if v.is_empty() { return "no SNR".into(); }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    format!("{} blocks, SNR {:.1} ({:.1}-{:.1})", s.len(), s[s.len() / 2], s[0], s[s.len() - 1])
}

/// The bytes at a content's beginning without which nothing of it shows: a picture's caption and preview, and the stream's first.
fn head(c: &Content) -> usize {
    if !ic::picture::is_joined(&c.layout) { return 0; }
    ic::picture::joined_at(&c.bytes, &vec![true; c.bytes.len()]).map_or(0, |(_, stream)| (stream + 1).min(c.bytes.len()))
}

/// `kind`: of the link; the band of the frames is by it (data have it in their modem).
fn sound(o: &Order, s: &LinkSettings, kind: u8, session: u16) -> Result<TxStream> {
    let frames = if kind == link::KIND_ULTRA { "ultra-room-fsk16" } else { "fsk16" };
    let set = |mut p: TxParams| {
        (p.lead_in_s, p.fm_emphasis_comp, p.end_sound, p.link) = (s.lead_in_s, s.fm_comp, false, Some(session));
        if kind == link::KIND_AIR { p.lead_silence_s = Some(if ic::rx_status::has_pilot(&p.modem) { LEAD_AIR_PILOT_S } else { LEAD_AIR_S }); }
        p
    };
    let modem = |m: &str, fec: Option<&str>| TxParams::new(m, fec, ic::tx::link_depth(m), None).map(set).ok_or_else(|| invalid(format!("unknown modem {m}")));
    Ok(match o {
        // (QPSK's in 4 symbols, 0.72 s, through the air, where it was heard 10 times of 10; in 5, 0.9 s, elsewhere: 1.3 dB more. Runs 78-80)
        Order::Frame(f, way) if f.receipt().is_some() => TxStream::receipt(f.receipt().expect("one"), *way, kind == link::KIND_AIR, &modem(frames, None)?),
        Order::Frame(f, way) => TxStream::frame(f.to_bytes(), *way, &modem(frames, None)?),
        Order::Both(r, f, way) => TxStream::frames(&std::iter::once(r).chain(f).map(|f| f.to_bytes()).collect::<Vec<_>>(), *way, &modem(frames, None)?),
        Order::Text(f, way) => TxStream::frames(&f.iter().map(|f| f.to_bytes()).collect::<Vec<_>>(), *way, &modem(frames, None)?),
        Order::Burst { layout, codec, bytes, step, again, first, packets, round } =>
            TxStream::burst(&[bytes.as_slice()], layout, *codec, &modem(&step.modem, Some(&step.fec))?, again, *first, *packets, *round),
    }.map_err(|e| e.to_string())?)
}

impl LinkApp {
    fn config(settings: &LinkSettings) -> Result<Config> {
        if link::name_on_air(&settings.name).is_empty() { return Err(invalid("a name is needed: the partner sees who calls")); }
        let bye = sound(&Order::Frame(Frame::Bye { session: 0 }, Way::Fsk), &LinkSettings { lead_in_s: 0.0, fm_comp: false, ..settings.clone() }, link::KIND_RADIO, 0)?;
        Ok(Config { ladders: link::ladders(), ways: link::ways(), turn_s: settings.pause_s.max(settings.lead_in_s), lead_s: settings.lead_in_s, frame_s: bye.total_samples() as f64 / FS, decode_s: DECODE_S,
                           burst_s: BURST_S, extra: 0.1, rings: settings.rings, margin_db: 2.0 })
    }

    pub(crate) fn new(settings: LinkSettings, seed: u64) -> Result<LinkApp> {
        let mut st = Station::new(&settings.name, Self::config(&settings)?, seed);
        (st.close, st.waits) = (settings.closes, waits_of(settings.waits));
        Ok(LinkApp { probes: None, came: BTreeMap::new(), st, ear: Ear::default(), settings, contents: BTreeMap::new(), unsent: VecDeque::new(), next_text: (seed >> 3) as u8, sent_ids: VecDeque::new(),
                     bursts: 0, order: None, sending: false, behind_s: 0.0, deaf_until: 0.0, incoming: None, coming: Coming::default(), words: None, heard_by: "", shown: LinkView::default(), log: vec![] })
    }

    /// Its sound is in the ultrasonic band.
    fn ultra(&self) -> bool {
        self.st.kind() == link::KIND_ULTRA
    }

    /// The session whose data the receiver is to read.
    pub(crate) fn session(&self) -> Option<u16> {
        self.st.linked_session()
    }

    /// What it is to look for ([`Station::seek`]).
    pub(crate) fn seek(&self) -> Option<ic::stream::Seek> {
        self.st.seek()
    }

    /// The receiver must not hear now: it is our own sound.
    pub(crate) fn deaf(&self, now: f64) -> bool {
        self.sending || now < self.deaf_until
    }

    /// After every piece of audio: the receiver's events, the time; what the shell is to know.
    pub(crate) fn step(&mut self, now: f64, events: &[StreamEvent], memory: &Locked<RxMemory>) -> Vec<RxEvent> {
        for e in events {
            match e {
                StreamEvent::Rx(Event::Link { frame, way, snr_db, start, end, .. }) => {
                    // (a call says itself what the link will be)
                    let ultra = if let Frame::Call { kind, .. } = frame { *kind == link::KIND_ULTRA } else { self.ultra() };
                    self.heard_by = way.modem(ultra);
                    self.log.push((now, format!("heard {} by {}, SNR {:.1}, begun at {:.2}, {:.2} s", frame.words(), self.heard_by, snr_db.unwrap_or(f64::NAN), *start as f64 / FS, (end - start) as f64 / FS)));
                }
                StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) => {
                    let picture = h.layout.mode != ic::picture::LAYOUT_FILE;
                    // (an M-FSK block's header says the content only after a few of them: its size is 0 until then)
                    if ic::mfsk::is_mfsk(&h.modem) && h.total_blocks == 0 { self.coming = Coming { id: h.image_id, modem: h.modem.clone(), ..Default::default() } }
                    else { self.coming = Coming { id: h.image_id, modem: h.modem.clone(), kind: if picture { "picture" } else { "file" }, size: if picture { [h.layout.width, h.layout.height] } else { [0; 2] }, short: !picture && h.total_blocks == 1 } }
                    self.log.push((now, format!("heard a header {:04x} {} block {} of {}{}", h.image_id, h.modem, h.first_block, h.total_blocks, if h.postamble { ", the last" } else { "" })));
                }
                // (the only block of a slow modem says what it is after its end: not a picture is enough, the words show the rest)
                StreamEvent::Rx(Event::Object { obj: 0, data }) if self.coming.kind != "picture" => {
                    let text = ic::filedata::unwrap(data, None).ok().filter(|f| f.text).and_then(|f| String::from_utf8(f.data).ok());
                    if let Some(texts) = text.and_then(|t| link::texts_of_object(&t)) { self.words = Some((ic::packet::make_image_id(&[data.as_slice()]), texts)); }
                }
                _ => {}
            }
        }
        let mut todo = self.ear.hear(now, events, memory, &mut self.st);
        if let Some(h) = self.ear.heard.take() {
            if let Some(s) = h.blocks.step {
                let mut v = h.blocks.snrs.clone();
                v.sort_by(f64::total_cmp);
                self.came.insert(s as u8, (h.blocks.came, h.blocks.of, v.get(v.len() / 2).copied().unwrap_or(f64::NAN)));
            }
            // (one that was here already is told of no more)
            if h.lack.is_some_and(|l| l.missing == 0) && self.incoming == Some(h.id) { self.incoming = None; }
            // (a burst of one M-FSK block is told with its end: the object is begun all the same, before what is said next. Run 72)
            if h.lack.is_some_and(|l| l.missing > 0) { self.incoming = Some(h.id); }
            let left = h.lack.map_or("nothing of it".to_string(), |l| if l.missing == 0 { "whole".into() } else { format!("missing {} of {} B", l.missing, l.symbol) });
            self.log.push((now, format!("heard a burst of {:04x}: {left}; {} of {} codewords; on a frame's scale {}", h.id, h.blocks.came, h.blocks.of, snr_words(&h.blocks.snrs))));
        }
        // (sound that still waits to be decoded may be the partner speaking: run 64's PC was up to 15 s behind, and spoke over it. Not
        // for ever: a computer that never catches up still has its say)
        let due = self.st.due();
        let waits = self.behind_s > link::BEHIND_S && now < due + BEHIND_MOST_S;
        if due <= now && !waits { todo.extend(self.st.tick(now)); }
        let mut out = vec![];
        for d in todo {
            match d {
                Do::Tell(t) => out.extend(self.news(now, t)),
                Do::Send(f, way) => {
                    let modem = way.modem(self.ultra());
                    self.log.push((now, format!("say {} by {modem}", f.words())));
                    (self.order, self.sending) = (Some(Order::Frame(f, way)), true);
                    out.push(RxEvent::LinkSend { data: false, id: 0, modem: modem.into(), packets: 0, of: 0 });
                }
                Do::SendText(r, way, id) => {
                    let modem = way.modem(self.ultra());
                    let f = self.text_frames(id, modem, 0);
                    self.log.push((now, format!("say {}, and send {id:04x}, a text in {} frames, by {modem}", r.words(), f.len())));
                    (self.order, self.sending) = (Some(Order::Both(r, f, way)), true);
                    out.push(RxEvent::LinkSend { data: true, id, modem: modem.into(), packets: 0, of: 0 });
                }
                Do::Text { id, way, here } => {
                    let modem = way.modem(self.ultra());
                    let f = self.text_frames(id, modem, here);
                    self.log.push((now, format!("send {id:04x}, a text in {} frames of {modem}", f.len())));
                    (self.order, self.sending) = (Some(Order::Text(f, way)), true);
                    out.push(RxEvent::LinkSend { data: true, id, modem: modem.into(), packets: 0, of: 0 });
                }
                Do::Data { id, packets, step, fresh } => {
                    let step = self.st.ladder()[step as usize].clone();
                    let (modem, symbol) = (step.modem.clone(), step.symbol);
                    let c = self.contents.get_mut(&id).expect("the station sends what it was given");
                    let first_bytes = head(c);
                    let next = c.next.entry(step.symbol).or_insert(0);
                    // (past the last number a packet can have: from the first again)
                    if fresh || *next + packets + step.per_block > ic::packet::MAX_ESI as usize { *next = 0; }
                    // (a picture's first packets that were lost: before anything else, or it shows nothing until all of it is there)
                    let k = c.bytes.len().div_ceil(symbol);
                    let (mut again, mut spare) = if c.of == k && !fresh { link::first_again(&c.map, k, *next, first_bytes.div_ceil(symbol)) } else { (vec![], 0) };
                    again.truncate(packets);
                    // (and all the other lost ones of a picture, where the map says well enough which they are: a repair packet is worth
                    // as much to the fountain decoder but shows nothing before the last of all, and the picture stood still; run 66)
                    if first_bytes > 0 && c.told && c.of == k && !fresh {
                        if let Some((all, had)) = link::lost_again(&c.map, k, *next, c.missing) {
                            again = all;
                            again.truncate(packets);
                            spare = had;
                        }
                    }
                    c.told = false;
                    // (the last burst of an object still brings as many new ones as the station counted)
                    let packets = if spare > 0 && c.missing <= packets { step.whole(packets + spare) } else { packets };
                    let new = packets - again.len();
                    let once_more = if again.is_empty() { String::new() } else { format!(", the first {} lost ones again", again.len()) };
                    self.log.push((now, format!("send {id:04x}, {} B, {}: {packets} packets of {}{once_more}", c.bytes.len(), step.modem, step.symbol)));
                    self.order = Some(Order::Burst { layout: c.layout, codec: c.codec, bytes: c.bytes.clone(), step, again, first: *next, packets, round: self.bursts % 256 });
                    (c.first, c.packets) = (*next, new);
                    *next += new;
                    self.bursts += 1;
                    self.sending = true;
                    if !self.sent_ids.contains(&id) { self.sent_ids.push_back(id); }
                    if self.sent_ids.len() > SENT_MAX { self.sent_ids.pop_front(); }
                    let c = self.contents.get_mut(&id).expect("above");
                    let of = c.bytes.len().div_ceil(symbol);
                    c.modem.clone_from(&modem);
                    // (the partner said how many it lacks of them; nothing yet: all)
                    if c.of != of { (c.missing, c.of, c.map) = (of, of, link::NO_MAP); }
                    // (the app knows a message by its number; several: none of them alone is on air)
                    let shown = if let [(n, _)] = c.texts[..] { link::text_id(n) } else { id };
                    out.push(RxEvent::LinkSend { data: true, id: shown, modem, packets, of });
                }
            }
        }
        if let Some(id) = self.ear.hears() { self.incoming = Some(id); }
        if self.st.state == State::Idle { self.incoming = None; }
        let v = self.view(now, memory);
        if v != self.shown {
            if v.state != self.shown.state { self.log.push((now, format!("{} -> {}", if self.shown.state.is_empty() { "closed" } else { self.shown.state }, v.state))); }
            self.shown = v.clone();
            out.push(RxEvent::LinkState(v));
        }
        out.extend(self.log.drain(..).map(|(t, line)| RxEvent::LinkLog { t, line }));
        out
    }

    /// The frames of our short text the partner lacks, which go with `modem`.
    fn text_frames(&mut self, id: u16, modem: &str, here: u8) -> Vec<Frame> {
        let c = self.contents.get_mut(&id).expect("the station sends what it was given");
        c.modem = modem.into();
        let f = link::text_frames(self.st.session(), c.texts[0].0, &link::join_texts(&c.texts), link::TEXT_PARTS).expect("checked when it was given");
        link::text_frames_lacked(f, here)
    }

    /// Our object is not wanted any more. The partner, if it has a part of it, is told that the rest will not come.
    fn cancel(&mut self, now: f64, id: u16) -> Result<()> {
        let message = |c: &Content| c.texts.iter().position(|t| link::text_id(t.0) == id);
        // (a message can be one of several that go together)
        let Some((id, at, several)) = self.contents.iter().find_map(|(&k, c)| message(c).map(|i| (k, i, c.texts.len() > 1))).or_else(|| self.contents.contains_key(&id).then_some((id, 0, false))) else { return Ok(()) };
        self.log.push((now, format!("our user cancels {id:04x}{}", if several { ", one of its messages" } else { "" })));
        if several {
            let alone = self.st.untouched(id);
            let c = self.contents.get_mut(&id).expect("found above");
            let n = c.texts[at].0;
            if alone {
                c.texts.remove(at);
                let left = std::mem::take(&mut c.texts);
                self.withdraw(id);
                return self.put_texts(now, left);
            }
            // (they are on their way, as they were put together: the partner takes that one away when it is there)
            c.gone.push(n);
            return self.send_text(now, &link::marked(link::Mark::Delete, link::text_id(n), true, ""));
        }
        let begun = self.st.cancel(now, id);
        // (a short text on its way is there whole, or not at all)
        let short = self.contents.remove(&id).is_some_and(|c| c.frames);
        if begun && !short { self.send_text(now, &link::marked(link::Mark::Cancel, id, true, ""))?; }
        Ok(())
    }

    /// The partner did not answer for it: out of the queue, until our user sends it once more. News of each message in it.
    fn put_aside(&mut self, id: u16) -> Vec<RxEvent> {
        self.st.drop_waiting(id);
        let Some(c) = self.contents.remove(&id) else { return vec![] };
        let ids: Vec<u16> = if c.texts.is_empty() { vec![id] } else { c.texts.iter().filter(|t| !c.gone.contains(&t.0)).map(|t| link::text_id(t.0)).collect() };
        self.unsent.push_back((id, c));
        if self.unsent.len() > UNSENT_MAX { self.unsent.pop_front(); }
        ids.into_iter().map(|id| RxEvent::LinkNews(LinkNews { what: "unsent", name: self.st.partner().into(), id, ..Default::default() })).collect()
    }

    /// Our user sends `id` (one of its messages) once more: the same object under the same number, so a partner that has it shows it
    /// once, and one that has a part goes on from there.
    fn send_again(&mut self, now: f64, id: u16) -> Result<()> {
        let at = self.unsent.iter().position(|(k, c)| *k == id || c.texts.iter().any(|t| link::text_id(t.0) == id)).ok_or_else(|| state("it is not here any more"))?;
        let (id, c) = self.unsent.remove(at).expect("found above");
        if self.contents.contains_key(&id) { return Err(state("this is waiting to be sent already")); }
        self.log.push((now, format!("our user sends {id:04x} again")));
        let (len, frames, words) = (c.bytes.len(), c.frames, !c.texts.is_empty());
        self.contents.insert(id, Content { map: link::NO_MAP, told: false, first: 0, packets: 0, ..c });
        if frames { self.st.send_text(now, id); } else if words { self.st.send_words(now, id, len, true); } else { self.st.send(now, id, len, true); }
        Ok(())
    }

    /// Nothing of it was sent.
    fn withdraw(&mut self, id: u16) {
        self.st.drop_waiting(id);
        self.contents.remove(&id);
    }

    fn news(&mut self, now: f64, t: Tell) -> Vec<RxEvent> {
        let (what, name, id) = match t {
            Tell::Ringing(n) => ("ringing", n, 0),
            Tell::Rings(n) => ("rings", n, 0),
            // (1: the call was ours)
            Tell::Linked(n) => ("linked", n, self.st.caller() as u16),
            Tell::NoAnswer => ("no_answer", self.st.partner().to_string(), 0),
            Tell::Missed(n, answered) => ("missed", n, answered as u16),
            Tell::OtherVersion(n) => ("other_version", n, 0),
            Tell::Probed(id) => return self.probed(now, id, false),
            Tell::Delivered(id) | Tell::Unsent(id) if self.probes.as_ref().is_some_and(|p| p.id == id) => return self.probed(now, id, matches!(t, Tell::Delivered(_))),
            Tell::Unsent(id) => {
                self.log.push((now, format!("unsent {id:04x}")));
                return self.put_aside(id);
            }
            Tell::Lost => ("lost", self.st.partner().to_string(), 0),
            Tell::Ended => ("ended", self.st.partner().to_string(), 0),
            Tell::Goodbye => ("goodbye", self.st.partner().to_string(), 0),
            Tell::Parted => ("parted", self.st.partner().to_string(), 0),
            Tell::Pinged(p) => {
                self.log.push((now, p.as_ref().map_or("the ping has no reply".into(), |p| format!("the ping has its reply: {:.1} s, SNR {:.1}, step {}, question {}", p.seconds, p.snr_db, p.step, p.tries))));
                let text = p.map_or(String::new(), |p| format!("{:.1} {:.0} {} {}", p.seconds, p.snr_db, p.step, p.tries));
                return vec![RxEvent::LinkNews(LinkNews { what: "pinged", name: self.st.partner().to_string(), id: 0, label: String::new(), text, modem: String::new() })];
            }
            Tell::Beacon => ("beacon", self.st.partner().to_string(), 0),
            Tell::Delivered(id) => ("delivered", self.st.partner().to_string(), id),
            Tell::Received(id) => ("received", self.st.partner().to_string(), id),
            Tell::Again(id) => ("again", self.st.partner().to_string(), id),
            Tell::Lacks { id, missing, of, map } => {
                if let Some(c) = self.contents.get_mut(&id) { (c.missing, c.of, c.map, c.told) = (missing, of, map, true); }
                return vec![];
            }
        };
        self.log.push((now, if id <= 1 { what.to_string() } else { format!("{what} {id:04x}") }));
        let one = |what, id, label: String, text: String, modem: &str| RxEvent::LinkNews(LinkNews { what, name: name.clone(), id, label, text, modem: modem.into() });
        if what == "delivered" {
            let Some(c) = self.contents.remove(&id) else { return vec![one(what, id, String::new(), String::new(), "")] };
            if c.texts.is_empty() { return vec![one(what, id, c.label, String::new(), &c.modem)]; }
            return c.texts.into_iter().filter(|t| !c.gone.contains(&t.0)).map(|(n, words)| one(what, link::text_id(n), words, String::new(), &c.modem)).collect();
        }
        // (it may have come once more by another modem)
        if what == "again" && self.coming.id == id { return vec![one(what, id, String::new(), String::new(), &self.coming.modem)]; }
        if what != "received" { return vec![one(what, id, String::new(), String::new(), "")]; }
        if self.incoming == Some(id) { self.incoming = None; }
        let (texts, modem, mut out) = match (self.ear.text(id), self.words.take_if(|w| w.0 == id)) {
            (Some(text), _) => (link::split_texts(id as u8, text), self.heard_by.to_string(), vec![]),
            // (the messages have numbers of their own: the line of what was coming is not theirs)
            (None, Some((_, texts))) => (texts, self.coming.modem.clone(), if self.coming.short { vec![] } else { vec![one("cancelled", id, String::new(), String::new(), "")] }),
            _ => return vec![one(what, id, String::new(), String::new(), &self.coming.modem)],
        };
        for (n, words) in texts {
            if let (Some((link::Mark::Cancel, gone, true)), _) = link::unmark(&words) {
                self.log.push((now, format!("the partner sends no more of {gone:04x}")));
                self.st.forget(now, gone);
                self.ear.forget(gone);
                if self.incoming == Some(gone) { self.incoming = None; }
                out.push(one("cancelled", gone, String::new(), String::new(), ""));
            } else if let (Some((link::Mark::Ask, ..)), ask) = link::unmark(&words) {
                // (a probe says nothing; the rest is answered here, but how loud this device is only the app knows)
                let mut w = ask.split(' ');
                match w.next() {
                    Some("probe") => {}
                    Some(half @ ("test" | "tested")) => {
                        let steps: Vec<u8> = w.filter_map(|s| s.parse().ok()).take(16).collect();
                        out.push(one("tested", 0, String::new(), self.tell_test(now, &steps), ""));
                        if half == "test" { self.probe_all(now, true); }
                    }
                    _ => out.push(one(what, link::text_id(n), String::new(), words, &modem)),
                }
            } else { out.push(one(what, link::text_id(n), String::new(), words, &modem)); }
        }
        out
    }

    /// How the partner's probes at `steps` came, to the partner; the same words for our user: "test STEP:PERCENT:SNR ...".
    fn tell_test(&mut self, now: f64, steps: &[u8]) -> String {
        let words = steps.iter().map(|s| match self.came.get(s) {
            Some(&(came, of, snr)) if of > 0 => format!(" {s}:{}:{}", 100 * came / of, if snr.is_finite() { format!("{snr:.0}") } else { "-".into() }),
            _ => format!(" {s}:0:-"),
        }).collect::<String>();
        self.came.clear();
        self.incoming = None;
        let words = format!("test{words}");
        if let Err(e) = self.send_text(now, &link::marked(link::Mark::Tell, 0, true, &words)) { self.log.push((now, format!("the test is not told: {e}"))); }
        words
    }

    /// Our half of a test: a block at each step from below the present one up, until one does not come whole; is that the first, down until one does.
    fn probe_all(&mut self, now: f64, back: bool) {
        let (steps, at) = self.st.probe_steps();
        self.probes = Some(Probes { left: steps[at..].to_vec().into(), slower: steps[..at].to_vec(), tried: vec![], came: false, id: 0, back });
        self.probe(now);
    }

    fn probe(&mut self, now: f64) {
        let Some(p) = self.probes.as_mut() else { return };
        let Some(step) = p.left.pop_front() else {
            let p = self.probes.take().expect("above");
            let words = p.tried.iter().map(|s| format!(" {s}")).collect::<String>();
            let words = format!("{}{words}", if p.back { "tested" } else { "test" });
            if let Err(e) = self.send_text(now, &link::marked(link::Mark::Ask, 0, true, &words)) { self.log.push((now, format!("the test's end is not told: {e}"))); }
            return;
        };
        p.tried.push(step);
        // (words no two times the same: their id is their checksum)
        self.next_text = self.next_text.wrapping_add(1);
        let words = link::texts_object(&[(self.next_text, link::marked(link::Mark::Ask, 0, true, "probe"))]);
        let bytes = Arc::new(ic::filedata::wrap(words.as_bytes(), &text_name(clock_ms() / 100 + step as u64), true, false, false));
        let id = ic::packet::make_image_id(&[bytes.as_slice()]);
        p.id = id;
        let len = bytes.len();
        self.contents.insert(id, Content { texts: vec![], gone: vec![], frames: false, layout: crate::transmitter::file_layout(1), codec: ic::packet::CODEC_FILE, bytes, label: String::new(), next: BTreeMap::new(), missing: 0, of: 0, map: link::NO_MAP, told: false, first: 0, packets: 0, modem: String::new() });
        self.st.send_probe(now, id, len, step);
    }

    /// Our probe has had its receipt; denser ones than one that did not come whole are not tried.
    fn probed(&mut self, now: f64, id: u16, whole: bool) -> Vec<RxEvent> {
        self.contents.remove(&id);
        self.log.push((now, format!("the probe {id:04x} {}", if whole { "came" } else { "did not come whole" })));
        if self.st.state == State::Idle { self.probes = None; return vec![]; }
        if let Some(p) = self.probes.as_mut() {
            // (so few words are whole after one codeword of eight; but a partner that heard all of it never names a slower step)
            let whole = whole && p.tried.last().is_some_and(|&s| self.st.told_step() >= s);
            p.came |= whole;
            if !whole { p.left.clear(); }
            if !p.came { p.left.extend(p.slower.pop()); }
            // (from there only down)
            if p.tried.len() > 1 && p.tried[1] < p.tried[0] && p.came { p.left.clear(); }
        }
        self.probe(now);
        vec![]
    }

    fn view(&self, now: f64, memory: &Locked<RxMemory>) -> LinkView {
        let item = |id: u16, label: &str, c: &Content| LinkItem { id, label: label.into(), missing: c.missing, of: c.of, to: self.st.waits_for(id).into(), modem: c.modem.clone(), kind: "", size: [0; 2], with: id,
            cells: if c.map == link::NO_MAP || c.frames { String::new() } else { (0..link::map_cells(c.of)).map(|i| if c.map[i / 8] >> (7 - i % 8) & 1 == 1 { '1' } else { '0' }).collect() }, first: c.first, packets: c.packets };
        // (each message of several that go together)
        let items = |id: u16| self.contents.get(&id).into_iter().flat_map(move |c| if c.texts.is_empty() { vec![item(id, &c.label, c)] } else {
            c.texts.iter().filter(|t| !c.gone.contains(&t.0)).map(|(n, words)| LinkItem { id: link::text_id(*n), ..item(id, words, c) }).collect()
        });
        let state = match self.st.state {
            State::Idle if self.st.ending() => "ending",
            State::Idle => "idle",
            State::Calling => "calling",
            State::Ringing => "ringing",
            State::Linked if self.st.answering() => "answering",
            State::Linked | State::Sending => "linked",
        };
        LinkView { state, partner: self.st.partner().to_string(), kind: self.st.kind(), band: self.band(), modem: self.st.sends_at().modem.clone(), speed: self.st.sends_at().speed(), steps: self.st.ladder().iter().map(|s| s.modem.clone()).collect(), sending: self.sending,
                   items: self.st.waiting().flat_map(items).collect(),
                   incoming: self.incoming.filter(|_| !self.coming.short).map(|id| {
                       let (missing, of) = memory.lock().progress(id).unwrap_or((0, 0));
                       LinkItem { id, label: String::new(), missing, of, to: String::new(), modem: self.coming.modem.clone(), kind: self.coming.kind, size: self.coming.size, cells: String::new(), first: 0, packets: 0, with: id }
                   }),
                   rung: self.st.rings_there(), again: self.st.may_call_again(), answer_waits: self.st.answer_waits(),
                   left_s: self.st.rings_until().map_or(0, |t| (t - now).max(0.0).ceil() as u32),
                   closes_s: self.st.closes_at().filter(|t| t.is_finite()).map_or(0, |t| (t - now).max(0.0).ceil() as u32) }
    }

    /// [`LinkView::band`]
    fn band(&self) -> Option<[f64; 2]> { band_of(self.st.kind(), self.st.ladder()) }

    /// `bytes`: one object. Contents sent before are asked for first.
    /// `texts`: messages, before pictures and files; else empty.
    fn send(&mut self, now: f64, layout: Layout, codec: u8, bytes: Arc<Vec<u8>>, label: &str, texts: Vec<(u8, String)>, begun: bool) -> Result<u16> {
        let small = link::ladders().iter().flatten().map(|s| s.symbol).min().unwrap_or(1);
        if bytes.is_empty() || bytes.len() > ic::packet::MAX_K * small {
            return Err(invalid(format!("the link takes at most {} at a time", ic::filedata::describe_size(ic::packet::MAX_K * small))));
        }
        let id = ic::packet::make_image_id(&[bytes.as_slice()]);
        if self.contents.contains_key(&id) { return Err(state("this is waiting to be sent already")); }
        let (len, words) = (bytes.len(), !texts.is_empty());
        self.log.push((now, format!("to send: {id:04x}, {len} B{}", if words { format!(", {} messages", texts.len()) } else { String::new() })));
        self.contents.insert(id, Content { texts, gone: vec![], frames: false, layout, codec, bytes, label: label.into(), next: BTreeMap::new(), missing: 0, of: 0, map: link::NO_MAP, told: false, first: 0, packets: 0, modem: String::new() });
        let begun = begun || self.sent_ids.contains(&id);
        if words { self.st.send_words(now, id, len, begun); } else { self.st.send(now, id, len, begun); }
        Ok(id)
    }

    /// The most frames messages go in now.
    fn most_frames(&self) -> usize {
        let radio = if self.st.state == State::Idle { self.settings.lead_in_s > 0.0 } else { self.st.kind() == link::KIND_RADIO };
        // (while the partner's object is on its way only frames go between its bursts: there a text of any number of them)
        if self.st.partner_open() { link::TEXT_PARTS } else if radio { TEXT_FRAMES_RADIO } else { TEXT_FRAMES_AIR }
    }

    /// A message. With those that wait, nothing of them sent yet: together they are one transmission and one receipt.
    fn send_text(&mut self, now: f64, text: &str) -> Result<()> {
        let used = |n: u8| self.contents.values().chain(self.unsent.iter().map(|u| &u.1)).any(|c| c.texts.iter().any(|t| t.0 == n));
        let Some(n) = (0..=255u8).map(|i| self.next_text.wrapping_add(i)).find(|&n| !used(n)) else { return Err(state("256 messages wait already")) };
        let new = (n, text.to_string());
        let short = |texts: &[(u8, String)]| link::text_frames(0, 0, &link::join_texts(texts), self.most_frames()).is_some();
        let letters = |texts: &[(u8, String)]| texts.iter().map(|t| t.1.chars().count() + 1).sum::<usize>();
        let waiting = self.contents.iter().find(|(&id, c)| !c.texts.is_empty() && self.st.untouched(id) && self.st.waits_for(id) == self.st.sends_to()).and_then(|(&id, c)| {
            let all = [&c.texts[..], std::slice::from_ref(&new)].concat();
            // (numbers in a row; and words that can go between the partner's bursts do not wait for longer ones)
            let fits = n.wrapping_sub(all[0].0) < 64 && letters(&all) <= TOGETHER_LETTERS && (short(&all) || !self.st.partner_open());
            fits.then_some((id, all))
        });
        self.next_text = n.wrapping_add(1);
        let Some((id, all)) = waiting else { return self.put_texts(now, vec![new]) };
        self.withdraw(id);
        self.put_texts(now, all)
    }

    /// A few words go in frames, more as an object; to a partner that hears well through the air only what fits one frame
    /// goes in it, the rest as an object ([`Station::quick_words`]; the author, 2026-12-29).
    fn put_texts(&mut self, now: f64, texts: Vec<(u8, String)>) -> Result<()> {
        let (l, codec) = (crate::transmitter::file_layout(1), ic::packet::CODEC_FILE);
        // (while the partner's object comes only frames go between its bursts)
        let quick = self.incoming.is_none() && self.st.quick_words(now);
        let most = if quick { 1 } else { self.most_frames() };
        if link::text_frames(0, 0, &link::join_texts(&texts), most).is_none() {
            let bytes = Arc::new(ic::filedata::wrap(link::texts_object(&texts).as_bytes(), &text_name(clock_ms() / 100), true, false, false));
            return self.send(now, l, codec, bytes, "", texts, false).map(|_| ());
        }
        let id = link::text_id(texts[0].0);
        self.log.push((now, format!("to send: {id:04x}, {}", if texts.len() == 1 { "a short text".into() } else { format!("{} short texts", texts.len()) })));
        self.contents.insert(id, Content { texts, gone: vec![], frames: true, layout: l, codec, bytes: Arc::new(vec![]), label: String::new(), next: BTreeMap::new(), missing: 0, of: 0, map: link::NO_MAP, told: false, first: 0, packets: 0, modem: String::new() });
        self.st.send_text(now, id);
        Ok(())
    }

}

/// The time as a text's name: the same words said twice are two contents (their id is the bytes' checksum).
fn text_name(n: u64) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut v = n % 36u64.pow(4);
    let mut s = vec![];
    for _ in 0..4 {
        s.push(digits[(v % 36) as usize]);
        v /= 36;
    }
    String::from_utf8(s).expect("digits") + ".txt"
}

fn clock_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Receiver {
    /// `f` on the open link: (it, the seconds of audio fed); the view after it.
    fn link<T>(&self, f: impl FnOnce(&mut LinkApp, f64) -> Result<T>) -> Result<(T, LinkView)> {
        self.with_link(|l, now, memory| {
            let l = l.as_mut().ok_or_else(|| state("the link is not open"))?;
            let v = f(l, now)?;
            Ok((v, l.view(now, memory)))
        })
    }

    /// This receiver is a station of the two-way link from now on; one that is already: with other settings (not during a
    /// link), what waits to be sent stays.
    pub fn link_open(&self, settings: LinkSettings) -> Result<LinkView> {
        let cfg = LinkApp::config(&settings)?;
        let app = LinkApp::new(settings.clone(), clock_ms())?;
        self.with_link(|l, _, _| match l {
            Some(l) => {
                if !l.st.configure(&settings.name, cfg) { return Err(state("the link is in use")); }
                (l.st.close, l.st.waits) = (settings.closes, waits_of(settings.waits));
                l.settings = settings;
                Ok(())
            }
            None => {
                *l = Some(app);
                Ok(())
            }
        })?;
        self.link_view()
    }

    pub fn link_close(&self) {
        self.with_link(|l, _, _| *l = None);
    }

    pub fn link_view(&self) -> Result<LinkView> {
        self.link(|_, _| Ok(())).map(|v| v.1)
    }

    /// `to` "": anybody; `kind`: link::KIND_RADIO, KIND_AIR, KIND_ULTRA.
    pub fn link_call(&self, to: &str, kind: u8) -> Result<LinkView> {
        self.link(|l, now| {
            l.log.push((now, "our user calls".into()));
            l.st.call(now, to, kind);
            Ok(())
        }).map(|v| v.1)
    }

    /// The call once more (LinkView::again).
    pub fn link_call_again(&self) -> Result<LinkView> {
        self.link(|l, now| {
            l.log.push((now, "our user calls again".into()));
            l.st.call_again(now);
            Ok(())
        }).map(|v| v.1)
    }

    pub fn link_answer(&self) -> Result<LinkView> {
        self.link(|l, now| {
            l.log.push((now, "our user answers".into()));
            l.st.answer(now);
            Ok(())
        }).map(|v| v.1)
    }

    pub fn link_ignore(&self) -> Result<LinkView> {
        self.link(|l, _| {
            l.st.ignore();
            Ok(())
        }).map(|v| v.1)
    }

    /// Say goodbye. Before there is a link (calling, answering) the station is idle at once and says one short goodbye beside that: the
    /// caller of this cuts the sound on air.
    pub fn link_end(&self) -> Result<LinkView> {
        self.link(|l, now| {
            l.log.push((now, "our user ends it".into()));
            l.st.end(now);
            Ok(())
        }).map(|v| v.1)
    }

    /// An object of ours is not wanted any more, one on its way too (its sound is the caller's to stop).
    pub fn link_drop(&self, id: u16) -> Result<LinkView> {
        self.link(|l, now| l.cancel(now, id)).map(|v| v.1)
    }

    /// What the partner did not answer for ("unsent"), once more: `id` of any message of it. Err: not kept any more, it is given anew.
    pub fn link_again(&self, id: u16) -> Result<LinkView> {
        self.link(|a, now| a.send_again(now, id)).map(|v| v.1)
    }

    /// The answer to the partner's "signal?" (link::Mark::Ask): how it is heard here, and `more` of the app's own words.
    pub fn link_tell(&self, more: &str) -> Result<LinkView> {
        self.link(|a, now| {
            let words = format!("{} {more}", a.st.report());
            a.send_text(now, &link::marked(link::Mark::Tell, 0, true, &words))
        }).map(|v| v.1)
    }

    /// A test of the channel, both ways: first our probes, then the partner's by itself. Each half's result comes as LinkNews: "tested", how
    /// the partner's came here, and a received message with link::Mark::Tell, "test STEP:PERCENT:SNR ...", how ours came there.
    pub fn link_test(&self) -> Result<LinkView> {
        self.link(|a, now| {
            if !matches!(a.st.state, State::Linked | State::Sending) || a.st.answering() { return Err(state("a test needs a link")); }
            if a.probes.is_some() { return Err(state("a test is running")); }
            a.probe_all(now, false);
            Ok(())
        }).map(|v| v.1)
    }

    /// Is the partner there? A frame of ours and its reply, 3-4 s when it is heard well; news "pinged".
    pub fn link_ping(&self) -> Result<LinkView> {
        self.link(|a, now| if a.st.ping(now) { Ok(()) } else { Err(state("a ping needs a link, and one is enough")) }).map(|v| v.1)
    }

    pub fn link_text(&self, text: &str) -> Result<LinkView> {
        if text.trim().is_empty() { return Err(invalid("an empty message")); }
        self.link(|a, now| a.send_text(now, text)).map(|v| v.1)
    }

    /// The picture or file `tx` holds (Transmitter::set_picture_av1, set_picture_bilevel, encode_file), as one object whatever
    /// its strips; a preview goes in front of its picture (picture::is_joined).
    /// `caption`: words that come with a picture ("": none). `begun`: some of it was sent in an earlier run of the app: the partner
    /// is asked first what it has (of this run's own the station knows it).
    pub fn link_content(&self, tx: &Transmitter, label: &str, caption: &str, begun: bool) -> Result<LinkView> {
        let (layout, bytes, codec) = tx.one_object(caption)?;
        self.link(|a, now| a.send(now, layout, codec, bytes, label, vec![], begun)).map(|v| v.1)
    }

    /// The sound asked for by [`RxEvent::LinkSend`], into `tx` to be read (Transmitter::read_signal).
    pub fn link_take(&self, tx: &Transmitter, speaker: &str, level: f64) -> Result<SignalInfo> {
        let (order, mut settings, kind, session) = self.link(|l, _| {
            Ok((l.order.take().ok_or_else(|| state("the link has nothing to send"))?, l.settings.clone(), l.st.kind(), l.st.session()))
        })?.0;
        // (what a radio needs: a call by radio answered by a station set up so, and one through the air by the same)
        if kind == link::KIND_ULTRA { (settings.lead_in_s, settings.fm_comp) = (0.0, false); }
        // (planned without the receiver's lock)
        Ok(tx.play(sound(&order, &settings, kind, session)?, speaker, level))
    }

    /// So much sound is recorded and not fed yet (told before every piece): meanwhile the station says nothing.
    pub fn link_behind(&self, behind_s: f64) {
        self.with_link(|link, _, _| if let Some(l) = link { l.behind_s = behind_s; })
    }

    /// That sound is over, or could not be played. `behind_s`: the sound recorded and not fed yet (our own is in it).
    pub fn link_sent(&self, behind_s: f64) -> Result<LinkView> {
        self.link(|l, now| {
            let now = now + behind_s.max(0.0);
            l.log.push((now, format!("our sound is over ({behind_s:.2} s of it not heard yet)")));
            if l.sending { l.st.sent(now); }
            (l.order, l.sending, l.deaf_until) = (None, false, now + if l.st.kind() == link::KIND_AIR { DEAF_AIR_S } else { DEAF_S });
            for c in l.contents.values_mut() { (c.first, c.packets) = (0, 0); }
            Ok(())
        }).map(|v| v.1)
    }
}

/// All that a link of this kind sends lies in it: its frames and every step of its ladder. None: by air.
fn band_of(kind: u8, ladder: &[link::Step]) -> Option<[f64; 2]> {
    if kind == link::KIND_AIR { return None; }
    let frames = ic::mfsk::band_hz(kind == link::KIND_ULTRA);
    let (lo, hi) = ladder.iter().filter_map(|s| ic::receiver::on_air_band_hz(&s.modem)).fold(frames, |b, m| (b.0.min(m.0), b.1.max(m.1)));
    Some([lo, hi])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Station as Home;
    use ic::channel::Rng;

    const STEP: usize = 4800;

    /// What the app's waterfall shows in a link: every one of its modems, and as little beside them as there is.
    #[test]
    fn the_band_of_a_link() {
        let l = link::ladders();
        let band = |kind: u8| band_of(kind, &l[kind as usize]);
        // (narrow's 64QAM and denser have one carrier more, ofdm.rs)
        assert_eq!(band(link::KIND_RADIO), Some([400.0, 2625.0]));
        assert_eq!(band(link::KIND_ULTRA), Some([17400.0, 20400.0]));
        assert_eq!(band(link::KIND_AIR), None);
    }

    /// One app: its receiver, its transmitter, the sound it plays, what it was told.
    struct App {
        rx: Receiver,
        tx: Transmitter,
        playing: bool,
        news: Vec<LinkNews>,
        texts: Vec<String>,
        seen: Vec<LinkItem>,
        /// a coming picture each time a part of it came: does it show at all, and its first row not exact yet
        drawn: Vec<(bool, Option<usize>)>,
        /// tenths of a second of its next burst that nobody hears
        spoilt: std::ops::Range<usize>,
        played: usize,
        /// how loud the other one hears it
        gain: f64,
        log: Vec<String>,
    }

    /// `tone`: a radio's VOX is opened by one.
    fn app(name: &str, tone: bool) -> App {
        let rx = Home::new().receiver();
        rx.link_open(LinkSettings { name: name.into(), pause_s: 1.0, lead_in_s: if tone { 0.6 } else { 0.0 }, fm_comp: false, closes: 1, rings: true, waits: 0 }).unwrap();
        App { rx, tx: Transmitter::new(), playing: false, news: vec![], texts: vec![], seen: vec![], drawn: vec![], spoilt: 0..0, played: 0, gain: 0.3, log: vec![] }
    }

    /// What the two hear of each other, 0.1 s at a time, until `done` or `most` seconds.
    fn talk(apps: &mut [App; 2], r: &mut Rng, most: f64, done: impl Fn(&[App; 2]) -> bool) -> f64 {
        let dir = std::env::temp_dir().join(format!("phonon_link_{}_{}", std::process::id(), r.next_u64()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut t = 0.0;
        while t < most && !done(apps) {
            let sound: Vec<Vec<f64>> = apps.iter_mut().map(|a| {
                let mut x = vec![0.0; STEP];
                if a.playing {
                    let pcm = a.tx.read_signal(STEP).unwrap();
                    if pcm.is_empty() {
                        a.playing = false;
                        a.rx.link_sent(0.0).unwrap();
                    }
                    for (v, b) in x.iter_mut().zip(pcm.chunks_exact(4)) { *v = i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0; }
                    if a.spoilt.contains(&a.played) { x.fill(0.0); }
                    a.played += 1;
                    if a.played == a.spoilt.end { a.spoilt = 0..0; }
                }
                x
            }).collect();
            let gain = [apps[1].gain, apps[0].gain];
            for (i, a) in apps.iter_mut().enumerate() {
                // (its own sound is loud in its own microphone)
                let x: Vec<f64> = (0..STEP).map(|k| (gain[i] * sound[1 - i][k] + sound[i][k]).clamp(-1.0, 1.0) + 0.02 * r.normal()).collect();
                a.rx.feed(&x);
                let mut events = vec![];
                let rx = a.rx.clone();
                rx.catch_up(&mut || Ok(())).unwrap();
                while let Some(e) = rx.next_event() { events.push(e); }
                for e in events {
                    match e {
                        RxEvent::LinkSend { packets, .. } => {
                            a.played = if packets > 0 { 0 } else { usize::MAX / 2 };
                            a.rx.link_take(&a.tx, "both", 0.8).unwrap();
                            a.playing = true;
                        }
                        RxEvent::LinkNews(n) => {
                            if !n.text.is_empty() { a.texts.push(n.text.clone()); }
                            a.news.push(n);
                        }
                        RxEvent::LinkState(v) => { a.seen.extend(v.incoming); }
                        RxEvent::Partial { .. } => { let some = a.rx.av1_picture().is_some(); a.drawn.push((some, a.rx.av1_front())); }
                        RxEvent::LinkLog { line, .. } => a.log.push(line),
                        _ => {}
                    }
                }
            }
            t += 0.1;
        }
        let _ = std::fs::remove_dir_all(&dir);
        t
    }

    fn told(a: &App) -> Vec<&'static str> {
        a.news.iter().map(|n| n.what).collect()
    }

    /// Two apps on one channel: a call, an answer, a text there, the same words back, a picture, goodbye.
    #[test]
    fn two_apps_talk() {
        let mut two = [app("Оля", true), app("Ivan", false)];
        let mut r = Rng::new(5);
        two[0].rx.link_call("ivan", link::KIND_AIR).unwrap();
        two[0].rx.link_text("Привіт!").unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"ringing"));
        assert_eq!(two[1].news[0], LinkNews { what: "ringing", name: "Оля".into(), ..Default::default() });
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"delivered"));
        assert_eq!((told(&two[0]), told(&two[1])), (vec!["linked", "delivered"], vec!["ringing", "linked", "received"]));
        assert_eq!((two[0].news[1].label.as_str(), &two[1].texts), ("Привіт!", &vec!["Привіт!".to_string()]));
        // the same words back are another content
        two[1].rx.link_text("Привіт!").unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[1]).contains(&"delivered"));
        assert_eq!(two[0].texts, ["Привіт!"]);
        // more than the frames take: an object
        let long = "Привіт! ".repeat(20);
        two[1].rx.link_text(&long).unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[1]).iter().filter(|w| **w == "delivered").count() == 2);
        assert_eq!((two[0].texts.len(), two[0].texts[1].trim()), (2, long.trim()));
        let modems = |a: &App, what: &str| a.news.iter().filter(|n| n.what == what).map(|n| n.modem.clone()).collect::<Vec<_>>();
        assert_eq!((modems(&two[0], "received"), modems(&two[0], "delivered")), (modems(&two[1], "delivered"), modems(&two[1], "received")));
        assert_eq!(modems(&two[0], "received")[0], "room-qpsk-x7");
        let audible = |m: &str| m.starts_with("room-") || m.starts_with("air-"); // (the ladder of this kind)
        assert!(audible(&modems(&two[0], "received")[1]));
        // (some noise: the bytes of several blocks)
        let rgb: Vec<u8> = (0..320 * 240 * 3).map(|i| ((i / 960 + i % 960 / 3) as f64 * 0.4 + 60.0 + 12.0 * r.normal()) as u8).collect();
        two[0].tx.set_picture_av1(&rgb, 320, 240, 40.0, 4, true).unwrap();
        let v = two[0].rx.link_content(&two[0].tx, "photo", "Оце кіт", false).unwrap();
        assert_eq!((v.items.len(), v.items[0].label.as_str()), (1, "photo"));
        assert!(two[0].rx.link_content(&two[0].tx, "photo", "Оце кіт", false).is_err(), "waiting already");
        talk(&mut two, &mut r, 90.0, |a| told(&a[0]).iter().filter(|w| **w == "delivered").count() == 2);
        assert_eq!((told(&two[0]).last(), told(&two[1]).last()), (Some(&"delivered"), Some(&"received")));
        let p = two[1].rx.av1_picture().unwrap();
        assert!(p.complete() && (p.width, p.height) == (320, 240));
        assert_eq!((two[1].rx.picture_caption().as_str(), two[0].rx.picture_caption().as_str()), ("Оце кіт", ""));
        let parts = two[1].rx.parts();
        assert_eq!(parts.layout.as_ref().map(|l| (l.labels.clone(), l.n_objects)), Some((vec!["picture".to_string()], 1)));
        // from the first block on all of it shows: the exact rows and under them the preview (front: Some)
        let d = &two[1].drawn;
        assert!(d.iter().all(|d| d.0) && matches!(d[0].1, Some(1..240)) && d.last().unwrap().1.is_none(), "{d:?}");
        assert!(two[1].seen.iter().any(|i| i.kind == "picture" && i.size == [320, 240] && audible(&i.modem)), "{:?}", two[1].seen);
        // sent once more: asked for first, and it is there: no data
        two[0].rx.link_content(&two[0].tx, "again", "Оце кіт", false).unwrap();
        let s = talk(&mut two, &mut r, 30.0, |a| told(&a[0]).iter().filter(|w| **w == "delivered").count() == 3);
        assert!(s < 10.0, "{s} s");
        // (and it is told there: the talk shows it at its new place too)
        let again = |a: &App| told(a).iter().filter(|w| **w == "again").count();
        assert_eq!(again(&two[1]), 1);
        // ... and by a station that was started again and has only its app's word for it (run 63: a photo's beginning went twice)
        two[0].rx.link(|a, _| { a.sent_ids.clear(); Ok(()) }).unwrap();
        let bursts = two[0].rx.link(|a, _| Ok(a.bursts)).unwrap().0;
        two[0].rx.link_content(&two[0].tx, "after a restart", "Оце кіт", true).unwrap();
        talk(&mut two, &mut r, 30.0, |a| told(&a[0]).iter().filter(|w| **w == "delivered").count() == 4);
        assert_eq!(again(&two[1]), 2);
        assert_eq!(two[0].rx.link(|a, _| Ok(a.bursts)).unwrap().0, bursts, "no data went");
        two[1].rx.link_end().unwrap();
        // (the one who ended it hears that the other knows: both are done in seconds)
        let s = talk(&mut two, &mut r, 20.0, |a| told(&a[0]).contains(&"goodbye") && a.iter().all(|a| a.rx.link_view().unwrap().state == "idle"));
        assert!(s < 9.0, "{s} s");
        assert_eq!(told(&two[1]).iter().filter(|w| **w == "goodbye").count(), 0);
        assert!(!told(&two[0]).contains(&"received") || two[0].texts.len() == 2, "nobody hears itself: {:?}", two[0].texts);
    }

    /// Run 64: a call given up is told: the card goes out there; and to one who has answered it already there was no link.
    #[test]
    fn a_call_given_up() {
        let (mut two, mut r) = ([app("Olha", false), app("Ivan", false)], Rng::new(13));
        two[0].rx.link_call("Ivan", link::KIND_AIR).unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"ringing"));
        assert_eq!(two[0].rx.link_end().unwrap().state, "idle", "at once");
        let s = talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"missed"));
        // (the goodbye lets "it rings" end first: over that it was lost)
        assert!(s < 7.0, "{s} s");
        assert_eq!((two[1].rx.link_view().unwrap().state, two[1].news.last().map(|n| (n.name.as_str(), n.id))), ("idle", Some(("Olha", 0))));
        talk(&mut two, &mut r, 3.0, |_| false);
        two[0].rx.link_call("Ivan", link::KIND_AIR).unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).iter().filter(|w| **w == "ringing").count() == 2);
        two[0].rx.link_end().unwrap();
        assert_eq!(two[1].rx.link_answer().unwrap().state, "answering");
        talk(&mut two, &mut r, 60.0, |a| told(&a[1]).iter().filter(|w| **w == "missed").count() == 2 && a.iter().all(|a| !a.playing));
        assert_eq!(two[1].news.last().map(|n| (n.what, n.id)), Some(("missed", 1)));
        assert!(two.iter().all(|a| !told(a).contains(&"linked")));
    }

    /// The sound of a call cut at any moment, in each kind of frame. The partner may read the whole call from its beginning: it hears
    /// no other frame of that kind before the call would have ended, and a long one it tells after the goodbye. The card goes out.
    /// (The second and the third call are said where the device does not say that it rings.)
    #[test]
    fn a_call_cut_in_the_middle() {
        std::thread::scope(|s| for (call, cuts) in [(1, vec![7, 9, 11, 13]), (2, vec![14, 18, 23]), (3, vec![30, 36, 42, 50])] { for cut in cuts { s.spawn(move || {
            let (mut two, mut r) = ([app("Olha", false), app("Ivan", false)], Rng::new(100 * call + cut));
            // (the shortest pause: a long one alone puts the goodbye behind a short frame)
            for (a, name) in two.iter().zip(["Olha", "Ivan"]) { a.rx.link_open(LinkSettings { name: name.into(), pause_s: 0.0, lead_in_s: 0.0, fm_comp: false, closes: 1, rings: call == 1, waits: 0 }).unwrap(); }
            two[0].rx.link_call("Ivan", link::KIND_AIR).unwrap();
            let sends = |a: &App| a.log.iter().filter(|l| l.contains("say call")).count();
            talk(&mut two, &mut r, 60.0, |a| sends(&a[0]) == call as usize && a[0].playing);
            talk(&mut two, &mut r, cut as f64 / 10.0 - 0.05, |_| false);
            assert!(two[0].playing, "call {call}: over before {cut} tenths");
            // (what the app does: the sound is stopped, the station told)
            two[0].rx.link_end().unwrap();
            two[0].playing = false;
            two[0].rx.link_sent(0.0).unwrap();
            let s = talk(&mut two, &mut r, 20.0, |a| a[1].rx.link_view().unwrap().state == "idle" && a[0].log.iter().any(|l| l.contains("say goodbye")) && !a[0].playing);
            // (and what is told late does not bring it back)
            talk(&mut two, &mut r, 3.0, |_| false);
            assert_eq!(two[1].rx.link_view().unwrap().state, "idle", "call {call} cut at {cut} tenths: {:?}", two[1].log);
            // (the rest of the call, "it rings" in the same kind of frame, whether said or not, then the goodbye)
            assert!(s < [8.0, 10.0, 16.0][call as usize - 1], "call {call} cut at {cut} tenths: {s} s");
            assert!(told(&two[1]).iter().filter(|w| **w == "ringing").count() <= 1, "call {call} cut at {cut} tenths: {:?}", two[1].log);
        }); } });
    }

    /// A computer that is behind the sound says nothing: what waits may be the partner. With the sound all heard, or after
    /// BEHIND_MOST_S, it has its say.
    #[test]
    fn nothing_is_said_while_sound_waits() {
        for most in [8.0, BEHIND_MOST_S + 5.0] {
            let a = app("Olha", false);
            a.rx.link_behind(3.0);
            a.rx.link_call("Ivan", link::KIND_AIR).unwrap();
            let mut said = None;
            for i in 0.. {
                let t = i as f64 * 0.1;
                if t > 60.0 || said.is_some() { break; }
                if most < 10.0 && t > most { a.rx.link_behind(0.1); }
                a.rx.feed(&[0.0; STEP]);
                a.rx.clone().catch_up(&mut || Ok(())).unwrap();
                while let Some(e) = a.rx.next_event() { if matches!(e, RxEvent::LinkSend { .. }) { said = Some(t); } }
            }
            let said = said.expect("it calls");
            assert!((most.min(BEHIND_MOST_S) - 0.2..most + 1.0).contains(&said), "{said} s, not {most}");
        }
    }

    /// Messages that wait go together, with one receipt: a few words in frames, more as an object. One taken away in time
    /// does not go; each keeps a number of its own.
    #[test]
    fn messages_that_wait_go_together() {
        let (mut two, mut r) = ([app("Olha", true), app("Ivan", true)], Rng::new(8));
        let v = two[0].rx.link_text("раз").and_then(|_| two[0].rx.link_text("два")).and_then(|_| two[0].rx.link_text("ні")).unwrap();
        assert_eq!(v.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["раз", "два", "ні"]);
        two[0].rx.link_drop(v.items[2].id).unwrap();
        two[0].rx.link_text("три").unwrap();
        two[0].rx.link_call("", 1).unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[1]).contains(&"ringing"));
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).iter().filter(|w| **w == "delivered").count() == 3);
        assert_eq!(two[1].texts, ["раз", "два", "три"]);
        let numbers = |a: &App, what| a.news.iter().filter(|n| n.what == what).map(|n| n.id).collect::<Vec<_>>();
        assert_eq!(numbers(&two[0], "delivered"), numbers(&two[1], "received"));
        let sent = |a: &App| a.log.iter().filter(|l| l.starts_with("send ")).cloned().collect::<Vec<_>>();
        assert_eq!(sent(&two[0]).len(), 1, "{:?}", sent(&two[0]));
        // longer ones: an object, its words with their numbers
        let long = ["Перше речення, довше за один кадр. ".repeat(3).trim().to_string(), "друге".into(), "Third one, long too, with a few more words in it".into()];
        for t in &long { two[1].rx.link_text(t).unwrap(); }
        talk(&mut two, &mut r, 60.0, |a| told(&a[1]).iter().filter(|w| **w == "delivered").count() == 3);
        assert_eq!(two[0].texts, long);
        assert_eq!(numbers(&two[1], "delivered"), numbers(&two[0], "received"));
        assert_eq!(sent(&two[1]).len(), 1, "{:?}", sent(&two[1]));
    }

    /// The first burst of a picture is one M-FSK block, told only with its end: the picture is on its way all the same when the
    /// text after it comes (run 72: the text stood before it in the talk).
    #[test]
    fn a_text_after_a_slow_beginning() {
        let mut two = [app("a", false), app("b", false)];
        let mut r = Rng::new(10);
        for a in &mut two { a.gain = 0.008; }
        two[0].rx.link_call("b", link::KIND_AIR).unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[1]).contains(&"ringing"));
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"linked") && told(&a[1]).contains(&"linked"));
        let bytes: Vec<u8> = (0..14_000).map(|_| (r.uniform() * 256.0) as u8).collect();
        two[0].tx.encode_file(&bytes, "big.bin", false, "room-qpsk", false).unwrap();
        let id = two[0].rx.link_content(&two[0].tx, "big", "", false).unwrap().items[0].id;
        talk(&mut two, &mut r, 10.0, |a| a[0].playing);
        assert_eq!(two[0].rx.link_view().unwrap().items[0].modem, "room-fsk64", "the test needs the slow one");
        two[0].rx.link_text("після").unwrap();
        talk(&mut two, &mut r, 90.0, |a| !a[1].texts.is_empty());
        assert_eq!((two[1].texts.len(), two[1].seen.first().map(|i| i.id)), (1, Some(id)));
    }

    /// While a picture comes: a text of its receiver goes at the next receipt, not after the picture; its sender sees which
    /// parts have arrived, then stops it, and the receiver is told.
    #[test]
    fn a_text_and_a_stop_amid_a_picture() {
        let mut two = [app("a", false), app("b", false)];
        let mut r = Rng::new(9);
        two[0].rx.link_call("b", link::KIND_AIR).unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"ringing"));
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"linked") && told(&a[1]).contains(&"linked"));
        let bytes: Vec<u8> = (0..60_000).map(|_| (r.uniform() * 256.0) as u8).collect();
        two[0].tx.encode_file(&bytes, "big.bin", false, "room-qpsk", false).unwrap();
        let id = two[0].rx.link_content(&two[0].tx, "big", "", false).unwrap().items[0].id;
        talk(&mut two, &mut r, 30.0, |a| a[1].rx.link_view().unwrap().incoming.is_some());
        two[1].rx.link_text("чую").unwrap();
        talk(&mut two, &mut r, 120.0, |a| told(&a[1]).contains(&"delivered"));
        assert_eq!((&two[0].texts, told(&two[1]).last()), (&vec!["чую".to_string()], Some(&"delivered")));
        let v = two[0].rx.link_view().unwrap();
        let i = &v.items[0];
        assert_eq!((v.items.len(), i.id, i.cells.len()), (1, id, link::map_cells(i.of)), "it goes on");
        let here = i.cells.chars().filter(|c| *c == '1').count();
        assert!(here > 0 && here < i.cells.len() && i.missing > 0 && i.missing < i.of, "{i:?}");
        // (the burst goes on: its place in the object is told)
        talk(&mut two, &mut r, 30.0, |a| a[0].rx.link_view().unwrap().items[0].packets > 0 && a[0].playing);
        two[0].rx.link_drop(id).unwrap();
        assert!(two[0].rx.link_view().unwrap().items.iter().all(|i| i.id != id));
        talk(&mut two, &mut r, 120.0, |a| told(&a[1]).contains(&"cancelled"));
        assert_eq!(two[1].news.last().map(|n| (n.what, n.id)), Some(("cancelled", id)));
        assert!(two[1].rx.link_view().unwrap().incoming.is_none());
        two[0].rx.link_text("далі").unwrap();
        talk(&mut two, &mut r, 30.0, |a| a[1].texts.contains(&"далі".to_string()));
        assert!(two[1].texts.contains(&"далі".to_string()));
    }

    /// A noise over the first block of a picture (run 60): its caption and preview go again first in the next burst, not with the
    /// last packet of all; and a long text written meanwhile goes between the two bursts, with a second picture after both.
    #[test]
    fn a_lost_beginning_and_a_long_text() {
        let mut two = [app("a", false), app("b", false)];
        let mut r = Rng::new(21);
        two[0].rx.link_call("b", link::KIND_AIR).unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"ringing"));
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"linked") && told(&a[1]).contains(&"linked"));
        let rgb: Vec<u8> = (0..640 * 480 * 3).map(|i| ((i / 1920 + i % 1920 / 3) as f64 * 0.2 + 60.0 + 12.0 * r.normal()) as u8).collect();
        two[0].tx.set_picture_av1(&rgb, 640, 480, 60.0, 8, true).unwrap();
        two[0].spoilt = 12..24;
        let id = two[0].rx.link_content(&two[0].tx, "photo", "Підпис", false).unwrap().items[0].id;
        talk(&mut two, &mut r, 30.0, |a| a[0].playing && a[0].played > 30 && a[0].spoilt.is_empty());
        let small: Vec<u8> = rgb[..160 * 120 * 3].to_vec();
        two[0].tx.set_picture_av1(&small, 160, 120, 30.0, 1, true).unwrap();
        two[0].rx.link_content(&two[0].tx, "second", "", false).unwrap();
        let long = "Довгий текст. ".repeat(12);
        two[0].rx.link_text(&long).unwrap();
        talk(&mut two, &mut r, 90.0, |a| told(&a[0]).contains(&"delivered"));
        assert_eq!((two[0].news.last().unwrap().label.trim(), two[1].texts.last().map(|t| t.trim())), (long.trim(), Some(long.trim())));
        assert!(two[1].drawn.iter().all(|d| !d.0), "the first burst alone shows nothing");
        talk(&mut two, &mut r, 60.0, |a| a[1].drawn.last().is_some_and(|d| d.0));
        let i = two[1].rx.link_view().unwrap().incoming.unwrap();
        assert!(i.id == id && i.missing > i.of / 3, "{i:?}");
        assert_eq!(two[1].rx.picture_caption(), "Підпис");
        talk(&mut two, &mut r, 240.0, |a| told(&a[0]).iter().filter(|w| **w == "delivered").count() == 3);
        assert_eq!(two[0].news.iter().filter(|n| n.what == "delivered").map(|n| n.label.trim()).collect::<Vec<_>>(), [long.trim(), "photo", "second"]);
        assert_eq!(told(&two[1]).iter().filter(|w| **w == "received").count(), 3);
    }

    /// A test of the channel: both directions tried from sturdy to fast, each side told how both came; nothing of it is a message, and the
    /// link goes on.
    #[test]
    fn a_test_of_the_channel() {
        let mut two = [app("a", false), app("b", false)];
        let mut r = Rng::new(21);
        two[0].rx.link_call("b", link::KIND_AIR).unwrap();
        assert!(two[0].rx.link_test().is_err(), "no link yet");
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"ringing"));
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"linked") && told(&a[1]).contains(&"linked"));
        // (b is heard worse)
        two[1].gain = 0.06;
        two[0].rx.link_test().unwrap();
        assert!(two[0].rx.link_test().is_err(), "one at a time");
        let tells = |a: &App| a.texts.iter().filter(|t| matches!(link::unmark(t).0, Some((link::Mark::Tell, ..)))).count();
        let over = |a: &[App; 2]| a.iter().all(|a| tells(a) == 1 && told(a).contains(&"tested"));
        let s = talk(&mut two, &mut r, 180.0, over);
        assert!(over(&two), "{:?} {:?}\n{:#?}", two[0].news, two[1].news, two[0].log);
        let here = |a: &App| a.news.iter().find(|n| n.what == "tested").unwrap().text.clone();
        let there = |a: &App| a.texts.iter().find_map(|t| match link::unmark(t) { (Some((link::Mark::Tell, ..)), w) => Some(w.to_string()), _ => None }).unwrap();
        // (both know the same of each direction)
        assert_eq!((here(&two[0]), here(&two[1])), (there(&two[1]), there(&two[0])));
        let best = |words: &str| words.split(' ').skip(1).filter(|w| w.split(':').nth(1) == Some("100")).last().map(|w| w.split(':').next().unwrap().parse::<u8>().unwrap());
        println!("{s:.0} s; a to b {}, b to a {}", here(&two[1]), here(&two[0]));
        assert!(best(&here(&two[1])) > best(&here(&two[0])), "{} {}", here(&two[1]), here(&two[0]));
        assert!([&two[0], &two[1]].iter().all(|a| best(&here(a)).is_some()), "{} {}", here(&two[1]), here(&two[0]));
        assert!(s < 120.0, "{s}");
        // no message of it anywhere, and the next one comes
        assert!(two.iter().all(|a| !told(a).contains(&"delivered") || a.news.iter().all(|n| n.what != "delivered" || n.label.starts_with(['\u{8}', '\u{e}']))));
        assert!(two.iter().all(|a| a.rx.link_view().unwrap().items.iter().all(|i| i.label.starts_with(['\u{8}', '\u{e}']))));
        two[0].rx.link_text("Далі").unwrap();
        talk(&mut two, &mut r, 40.0, |a| a[1].texts.iter().any(|t| t == "Далі"));
        assert!(two[1].texts.iter().any(|t| t == "Далі"));
    }

    /// A noise in the middle of a picture's first burst: the lost packets themselves go again, so the picture grows on
    /// during the second burst, not with its last packet; and no more packets go out for that.
    #[test]
    fn a_picture_grows_on_after_a_loss() {
        let mut two = [app("a", false), app("b", false)];
        let mut r = Rng::new(21);
        two[0].rx.link_call("b", link::KIND_AIR).unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"ringing"));
        two[1].rx.link_answer().unwrap();
        talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"linked") && told(&a[1]).contains(&"linked"));
        let rgb: Vec<u8> = (0..480 * 360 * 3).map(|i| ((i / 1440 + i % 1440 / 3) as f64 * 0.2 + 60.0 + 14.0 * r.normal()) as u8).collect();
        two[0].tx.set_picture_av1(&rgb, 480, 360, 62.0, 8, true).unwrap();
        two[0].spoilt = 32..52;
        two[0].rx.link_content(&two[0].tx, "photo", "", false).unwrap();
        let bursts = |a: &App| a.log.iter().filter(|l| l.contains(" packets of ")).count();
        talk(&mut two, &mut r, 120.0, |a| bursts(&a[0]) == 2);
        let i = two[0].rx.link_view().unwrap().items[0].clone();
        let (n, before) = (two[1].drawn.len(), two[1].drawn.last().and_then(|d| d.1).expect("a part is drawn"));
        assert!(i.missing > i.of / 2, "not the case meant: {i:?}");
        talk(&mut two, &mut r, 120.0, |a| a[1].drawn[n..].iter().any(|d| d.1.is_some_and(|row| row > before)));
        let sent: Vec<&String> = two[0].log.iter().filter(|l| l.contains(" packets of ")).collect();
        assert!(sent[1].contains("lost ones again"), "{sent:?}");
        let after: Vec<_> = two[1].drawn[n..].iter().filter_map(|d| d.1).collect();
        assert!(after.last().is_some_and(|&row| row > before), "from row {before}: {after:?}; {sent:?}");
        assert!(two[0].rx.link_view().unwrap().items[0].missing > 0, "whole already: says nothing");
    }

    /// The whole of a link in the ultrasonic band: the call, a text, a file; and nothing of it below 16 kHz.
    #[test]
    fn a_link_that_people_do_not_hear() {
        // (one is set up for a radio's VOX: its tone has no place here)
        let mut two = [app("a", true), app("b", false)];
        let mut r = Rng::new(11);
        two[0].rx.link_call("b", link::KIND_ULTRA).unwrap();
        talk(&mut two, &mut r, 30.0, |a| told(&a[1]).contains(&"ringing"));
        assert_eq!(two[1].rx.link_view().unwrap().kind, link::KIND_ULTRA);
        two[1].rx.link_answer().unwrap();
        two[0].rx.link_text("Тихо").unwrap();
        let s = talk(&mut two, &mut r, 60.0, |a| told(&a[0]).contains(&"delivered"));
        assert!(s < 25.0, "{s} s");
        assert_eq!((&two[1].texts, two[0].news.last().unwrap().modem.as_str()), (&vec!["Тихо".to_string()], "ultra-qpsk-x7"));
        let bytes: Vec<u8> = (0..3000).map(|_| (r.uniform() * 256.0) as u8).collect();
        two[1].tx.encode_file(&bytes, "a.bin", false, "room-qpsk", false).unwrap();
        two[1].rx.link_content(&two[1].tx, "a.bin", "", false).unwrap();
        talk(&mut two, &mut r, 120.0, |a| told(&a[1]).contains(&"delivered"));
        assert!(told(&two[0]).contains(&"received"), "{:?} {:?}", told(&two[0]), told(&two[1]));
        assert!(two[1].news.last().unwrap().modem.starts_with("ultra-"), "{}", two[1].news.last().unwrap().modem);
        two[0].rx.link_end().unwrap();
        talk(&mut two, &mut r, 20.0, |a| told(&a[1]).contains(&"goodbye"));
        assert!(told(&two[1]).contains(&"goodbye"));
        // every frame and every modem of the ladder, as it is played
        let settings = LinkSettings { name: "a".into(), pause_s: 1.0, lead_in_s: 0.0, fm_comp: false, closes: 1, rings: true, waits: 0 };
        for way in link::ways()[link::KIND_ULTRA as usize] {
            let x = sound(&Order::Frame(Frame::Bye { session: 1 }, way), &settings, link::KIND_ULTRA, 0).unwrap().collect().unwrap().0;
            assert!(audible_db(&x) < -30.0, "{}: {:.1} dB", way.modem(true), audible_db(&x));
        }
        assert!(link::ladders()[link::KIND_ULTRA as usize].iter().all(|s| s.modem.starts_with("ultra-")));
    }

    /// The silence before our sound is short in a link through the air alone; and the soonest reply to it (the pause, the silence: the
    /// speakers' own delays left out) comes after we hear again.
    #[test]
    fn a_reply_is_not_lost_in_our_own_deafness() {
        let s = LinkSettings { name: "a".into(), pause_s: 0.2, lead_in_s: 0.0, fm_comp: false, closes: 1, rings: true, waits: 0 };
        let silent = |kind| {
            let x = sound(&Order::Frame(Frame::Bye { session: 1 }, Way::Qpsk), &s, kind, 0).unwrap().collect().unwrap().0;
            let most = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            x.iter().position(|v| v.abs() > 0.2 * most).unwrap() as f64 / FS
        };
        for (kind, lead) in [(link::KIND_AIR, LEAD_AIR_S), (link::KIND_RADIO, 0.3), (link::KIND_ULTRA, 0.3)] {
            assert!((silent(kind) - lead).abs() < 0.03, "kind {kind}: {} s", silent(kind));
        }
        let data = |modem: &str| {
            let step = link::ladders()[link::KIND_AIR as usize].iter().find(|s| s.modem == modem).unwrap().clone();
            let o = Order::Burst { layout: crate::transmitter::file_layout(1), codec: ic::packet::CODEC_FILE, bytes: Arc::new(vec![7; 100]), step, again: vec![], first: 0, packets: 8, round: 0 };
            // (against the usual 0.3 s, as by radio)
            let long = |kind| sound(&o, &s, kind, 0).unwrap().total_samples() as f64 / FS;
            (100.0 * (0.3 - long(link::KIND_RADIO) + long(link::KIND_AIR))).round() / 100.0
        };
        assert_eq!((data("air-qpsk"), data("room-qpsk")), (LEAD_AIR_PILOT_S, LEAD_AIR_S));
        assert!(DEAF_AIR_S < link::PAUSES_S[0] + LEAD_AIR_S && DEAF_S < link::PAUSES_S[0] + 0.3);
    }

    /// The author's choice after runs 78-80: QPSK's receipt of 4 symbols through the air, of 5 by ultrasound; a radio's is M-FSK's short block.
    #[test]
    fn a_receipt_is_as_long_as_its_link_needs() {
        let s = LinkSettings { name: "a".into(), pause_s: 0.2, lead_in_s: 0.0, fm_comp: false, closes: 1, rings: true, waits: 0 };
        let r = Frame::Receipt { session: 1, id: 7, missing: 0, symbol: 0, step: 2, moves: link::Moves::Unknown, want: false, last: false, more: false, map: link::NO_MAP };
        let long = |kind, way: Way, four| {
            let bare = sound(&Order::Frame(r.clone(), way), &s, kind, 0).unwrap().total_samples();
            let lead = sound(&Order::Frame(Frame::Bye { session: 1 }, way), &s, kind, 0).unwrap().total_samples() - { let (sf, b) = way.block(kind == link::KIND_ULTRA); ic::mfsk::block_samples(sf, b) };
            let (sf, b) = way.receipt_block(kind == link::KIND_ULTRA, four);
            assert_eq!(bare, lead + ic::mfsk::block_samples(sf, b), "kind {kind}");
            ic::mfsk::block_samples(sf, b) as f64 / FS
        };
        let two = |v: f64| (v * 100.0).round() / 100.0;
        assert_eq!((two(long(link::KIND_AIR, Way::Qpsk, true)), two(long(link::KIND_ULTRA, Way::Qpsk, false)), two(long(link::KIND_RADIO, Way::Fsk, false))), (0.72, 0.9, 0.69));
    }

    /// The power below 16 kHz against all of it: a high-pass by a moving difference is not enough, so by the DFT at some tones.
    fn audible_db(x: &[f64]) -> f64 {
        let at = |hz: f64| {
            let w = 2.0 * std::f64::consts::PI * hz / FS;
            let (c, s) = x.iter().enumerate().fold((0.0, 0.0), |(c, s), (i, v)| (c + v * (w * i as f64).cos(), s + v * (w * i as f64).sin()));
            c * c + s * s
        };
        let mean = |from: f64, to: f64| (0..60).map(|i| at(from + (to - from) * i as f64 / 60.0)).sum::<f64>() / 60.0;
        10.0 * (mean(200.0, 15_500.0) / mean(17_300.0, 19_700.0)).log10()
    }

    #[test]
    fn what_the_link_refuses() {
        let a = app("a", true);
        assert!(a.rx.link_text(" ").is_err() && a.rx.link_take(&a.tx, "both", 1.0).is_err() && a.rx.link_content(&a.tx, "x", "", false).is_err());
        assert!(Home::new().receiver().link_view().is_err(), "not open");
        assert!(Home::new().receiver().link_open(LinkSettings { name: " ".into(), pause_s: 1.0, lead_in_s: 0.0, fm_comp: false, closes: 1, rings: true, waits: 0 }).is_err());
        a.tx.encode_file(&(0..1_200_000u32).map(|i| (i * 2654435761u32.wrapping_mul(i) >> 13) as u8).collect::<Vec<_>>(), "big.bin", false, "room-qpsk", false).unwrap();
        assert!(a.rx.link_content(&a.tx, "big", "words", false).is_err());
        assert!(a.rx.link_content(&a.tx, "big", "", false).unwrap_err().message().contains("at most"));
        // (one not begun can be dropped)
        let id = a.rx.link_text("no").unwrap().items[0].id;
        // (other settings between two links: what waits stays; not during one)
        let other = |pause_s| a.rx.link_open(LinkSettings { name: "b".into(), pause_s, lead_in_s: 0.0, fm_comp: false, closes: 1, rings: true, waits: 0 });
        assert_eq!(other(2.0).unwrap().items.len(), 1);
        a.rx.link_call("", 0).unwrap();
        assert!(other(3.0).is_err());
        a.rx.link_end().unwrap();
        assert!(other(3.0).is_ok());
        assert!(a.rx.link_drop(id).unwrap().items.is_empty());
    }
}
