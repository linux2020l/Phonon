//! Two stations of the two-way link (link.rs, EXPERIMENT exp/two-way) against each other, without sound.
//!
//!   cargo run --release -p phonon-core --example link_sim -- facts            the ladders: seconds, bytes, thresholds
//!   cargo run --release -p phonon-core --example link_sim -- stress [N [FIRST]]  N random sessions (100000) from this seed: what must never happen
//!   cargo run --release -p phonon-core --example link_sim -- one SEED         one of them, line by line
//!   cargo run --release -p phonon-core --example link_sim -- burst            seconds of data before a receipt, by channel
//!   cargo run --release -p phonon-core --example link_sim -- kinds            frames of two kinds against M-FSK's alone
//!   cargo run --release -p phonon-core --example link_sim -- hand             a phone that a hand moves: the steps for that, against none
//!   cargo run --release -p phonon-core --example link_sim -- room [N [BYTES [still|noises|held|swung [SEED]]]]  the app's link in a room
//!   cargo run --release -p phonon-core --example link_sim -- away [N [SEED]]  run 76: a device is taken away or turned down amid a talk
//!   cargo run --release -p phonon-core --example link_sim -- silence [N]      words after minutes of silence
//!   cargo run --release -p phonon-core --example link_sim -- oneway           against one-way transmissions
//!   cargo run --release -p phonon-core --example link_sim -- talk SNR FADE_DB BYTES   the channel and settings of `link_audio session`
//!
//! The channel: an SNR for each direction that wanders (fade_db, over fade_s seconds), and a share `drop` of
//! transmissions lost whole. A packet is lost by its block's SNR against the modem's measured threshold
//! (margin_cal.json: 10 % of the codewords lost there), a frame by fsk16's short block's (DESIGN E63: 7 of 10 at -7.5 dB).
//! Who transmits hears nothing; two at once destroy each other. A frame is noticed only when it has been decoded: a real
//! station also hears that somebody is sending, and must wait then. Without that one session of 300,000 on a good
//! channel is lost (stress 1 40056568: two bursts at once, then two asks at once, then one gives up while the other asks).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use phonon_core::channel::Rng;
use phonon_core::fountain::Decoder;
use phonon_core::link::{self, Blocks, Config, Do, Frame, Lack, State, Station, Step, Tell, Way, CALL_TRIES, TRIES};
use phonon_core::mfsk::{self, Block};
use phonon_core::tx::TxParams;

const FRAME_NEED_DB: f64 = -7.0;
/// A frame is seen to begin so long after its start, over so many dB (link_audio frame).
const HINT_S: f64 = 1.0;
const HINT_NEED_DB: f64 = -2.0;
/// Objects under this size go as short texts.
const TEXT_BYTES: usize = 40;
/// ... and one of three under this as a longer text, before the others.
const WORDS_BYTES: usize = 3000;
/// From the end until the receiver has told (link_audio latency: 0.1 s and the sound cards' buffers; the data 0.8 s before
/// their end, less some CPU time).
const FRAME_TOLD_S: f64 = 0.4;
const DATA_TOLD_S: f64 = 0.2;

/// margin_cal.json "db ... still".
const RADIO: [(&str, f64); 7] = [("narrow-bpsk", -2.4), ("narrow-qpsk", 0.6), ("narrow-16qam", 8.1), ("narrow-64qam", 13.8),
                                 ("narrow-256qam", 18.6), ("narrow-1024qam", 22.5), ("narrow-4096qam", 27.0)];

/// The modems with their own codes (fec None: ldpc12 up to QPSK, ldpc23 above), or one code for all of them (link::ladders,
/// without its fsk16).
fn radio(top: usize, fec: Option<&str>) -> Vec<Step> {
    if fec == Some("ldpc12") { return link::ladders()[0].iter().skip(1).take(top).cloned().collect(); }
    RADIO[..top].iter().map(|&(m, db)| Step::of(m, &TxParams::new(m, None, None, None).expect("a modem").fec, db, -2.9)).collect()
}

/// ... with fsk16's long blocks under them (one packet a block, no pause between blocks): the frames pass 4 dB deeper than
/// narrow-bpsk's data, and there the link would hold and carry nothing.
fn with_fsk16(l: Vec<Step>) -> Vec<Step> {
    [vec![link::ladders()[0][0].clone()], l].concat()
}

fn frame_s() -> f64 {
    mfsk::block_samples(4, Block::Short) as f64 / 48000.0
}

/// A frame of this kind.
fn way_s(way: Way) -> f64 {
    way.block_s(false)
}

/// ... of this frame: a receipt "all of it is here" takes half (LINK.md 3).
fn said_s(f: &Frame, way: Way) -> f64 {
    if f.receipt().is_none() || std::env::var("LONG_RECEIPTS").is_ok() { return way_s(way); }
    let (sf, b) = way.receipt_block(false, false);
    phonon_core::mfsk::block_samples(sf, b) as f64 / 48000.0
}

fn config(ladder: Vec<Step>, turn_s: f64, burst_s: f64) -> Config {
    Config { ladders: vec![ladder], ways: vec![[Way::Fsk; 3]], turn_s, lead_s: 0.0, frame_s: frame_s(), decode_s: FRAME_TOLD_S, burst_s, extra: 0.1, rings: true, margin_db: 2.0 }
}

#[derive(Clone, Copy, Debug)]
struct Path {
    snr: [f64; 2],
    fade_db: f64,
    fade_s: f64,
    drop: f64,
    /// B's pause before it sends (A's: the Config's)
    turn_b: f64,
    /// the share of the time with an echo that M-FSK's frames do not pass, and with a motion the robust QPSK's do not; a
    /// spell of it; how often the partner's direction is alike
    echo: f64,
    motion: f64,
    /// ... of that motion only a hand's (5-20 cm/s): it breaks the data and no frame
    hand: bool,
    /// ... and that hand swings the phone (run 66): SWUNG in IN_HAND's place
    swing: bool,
    /// a room's own echo lets a frame's SNR read no more than this
    frames_to: f64,
    /// the share of the frames with a noise beside them: they read 3-9 dB less (run 72)
    noise: f64,
    spell_s: f64,
    alike: f64,
    /// now and then a station's computer gives the receiver no time, for up to so long (0: never); then the sound that waits is
    /// decoded [`CATCH_UP`] times faster than it came
    stall_s: f64,
    /// nothing is said while more than BEHIND_S of sound waits
    hold: bool,
    /// the share of the bursts with losses whose lost packets the end of the transmission brings after all, up to [`RESCUE_S`] after the
    /// station was told of them (run 74, 75: 0.7-1 s; a slow phone longer)
    rescue: f64,
    /// from this second on the SNR at A and at B is so much less: a device was taken away, or turned down (run 76)
    away: (f64, [f64; 2]),
}
const RESCUE_S: f64 = 3.0;

const STALL_EVERY_S: f64 = 60.0;
const CATCH_UP: f64 = 4.0;
/// The hopping frame is told up to so much later than the others (13 frames of run 64: 0.1 .. 2.0 s after their end).
const HOP_TOLD_S: f64 = 1.6;

const STILL: Path = Path { away: (f64::INFINITY, [0.0; 2]), rescue: 0.0, stall_s: 0.0, hold: true, snr: [0.0; 2], fade_db: 0.0, fade_s: 10.0, drop: 0.0, turn_b: 1.0, echo: 0.0, motion: 0.0, hand: false, swing: false, frames_to: f64::INFINITY, noise: 0.0, spell_s: 30.0, alike: 1.0 };
/// The share of codewords a hand's movement leaves of each modem (5, 10 and 20 cm/s in the simulated room, noise aside), and how much too
/// low the SNR of its blocks is told.
const IN_HAND: [(&str, f64); 6] = [("room-fsk64", 1.0), ("room-qpsk-x3", 0.97), ("room-bpsk", 0.7), ("room-qpsk", 0.35), ("room-firm-qpsk", 1.0), ("room-move-qpsk", 0.8)];
/// ... and of one swung to the partner and back, 20-40 cm/s (run 66, live).
const SWUNG: [(&str, f64); 3] = [("room-fsk64", 1.0), ("room-qpsk-x3", 0.97), ("room-bpsk", 0.1)];

impl Path {
    /// The share of a modem's codewords that a hand leaves.
    fn left(&self, modem: &str) -> f64 {
        let of = |t: &[(&str, f64)]| t.iter().find(|m| m.0 == modem).map_or(0.0, |m| m.1);
        if self.swing { of(&SWUNG) } else { of(&IN_HAND) }
    }
    /// What a frame's SNR reads.
    fn frame_db(&self, db: f64) -> f64 {
        -10.0 * (10f64.powf(-db / 10.0) + 10f64.powf(-self.frames_to / 10.0)).log10()
    }
}
const HAND_HIDES_DB: f64 = 12.0;
/// What the robust QPSK's frame needs more than M-FSK's of the same transmitter (3 dB of it the lower mean; 3.5 before LINK-3.0,
/// whose shorter symbols need 1 dB less).
const QPSK_NEED_DB: f64 = 2.5;
/// ... and the hopping one of 64 tones (its bench, 2026-12-25: 4 of 4 at -12 dB, 2 of 4 at -14), seen to begin so long after its start.
const HOP_NEED_DB: f64 = -5.5;
const HOP_HINT_S: f64 = 3.0;
const HOP_HINT_NEED_DB: f64 = -8.0;

/// The wandering SNR: eight turning vectors of random speed around 1 / fade_s, the same for both directions.
struct Fade(Vec<(f64, f64)>, f64);

impl Fade {
    fn new(p: &Path, r: &mut Rng) -> Fade {
        Fade((0..8).map(|_| ((0.3 + 1.4 * r.uniform()) / p.fade_s, r.uniform() * 6.283)).collect(), p.fade_db)
    }
    fn at(&self, t: f64) -> f64 {
        self.1 * self.0.iter().map(|(w, a)| (w * t + a).sin()).sum::<f64>() / 2.0
    }
}

#[derive(Clone, Debug)]
enum What {
    Frame(Frame, Way),
    /// a short text of two frames
    Text { id: u16, way: Way },
    /// `first`: the first packet's number
    Data { id: u16, first: usize, packets: usize, step: usize },
}

/// `last`: its sender is free after it (a receipt with a text after it is two of these)
#[derive(Clone, Debug)]
struct OnAir {
    from: usize, start: f64, end: f64, what: What, last: bool,
    /// its sender hears nothing from here on: earlier than `start` when sound still waited
    deaf: f64,
}

/// A station's clock is the sound its receiver was given. When (by the wall) it was given none, and for how long.
#[derive(Default)]
struct Stalls(Vec<(f64, f64)>);

impl Stalls {
    fn new(seed: u64, most: f64) -> Stalls {
        let (mut r, mut t, mut v) = (Rng::new(seed), 0.0, vec![]);
        while most > 0.0 && t < 5000.0 {
            let s = 0.5 + (most - 0.5) * r.uniform();
            t += (0.5 + r.uniform()) * STALL_EVERY_S;
            v.push((t, s));
            t += Self::over(s);
        }
        Stalls(v)
    }
    /// From a stall's begin until nothing waits any more.
    fn over(s: f64) -> f64 { s * CATCH_UP / (CATCH_UP - 1.0) }
    fn at(&self, t: f64) -> Option<(f64, f64)> { self.0.iter().copied().find(|&(from, s)| from <= t && t < from + Self::over(s)) }
    /// The station's time at `t` by the wall.
    fn heard(&self, t: f64) -> f64 { self.at(t).map_or(t, |(from, s)| from + CATCH_UP * (t - from - s).max(0.0)) }
    /// When the sound of `t` is decoded.
    fn wall(&self, t: f64) -> f64 { self.at(t).map_or(t, |(from, s)| from + s + (t - from) / CATCH_UP) }
    /// When what is asked of the station at `t` is done.
    fn free(&self, t: f64) -> f64 { self.at(t).map_or(t, |(from, s)| t.max(from + s)) }
    /// When the station, whose time to speak is `due`, does.
    fn speaks(&self, due: f64, hold: bool) -> f64 {
        let t = self.wall(due);
        match self.at(t) { Some((from, s)) if hold && t - self.heard(t) > link::BEHIND_S => from + Self::over(s), _ => t }
    }
}

/// What a user does and when.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tap { Call, Send(usize), End, Off }

#[derive(Default, Clone, Debug)]
struct Outcome {
    delivered: [usize; 2],
    delivered_at: [f64; 2],
    linked_at: f64,
    lost: usize,
    no_answer: bool,
    collisions: usize,
    transmissions: usize,
    air_s: f64,
    end: f64,
    good: bool,
    after_end: bool,
    missed: bool,
    stayed: bool,
    /// receipts said once more with nothing heard of the partner in between
    doubled: usize,
    /// objects taken for sent again, their receipts lost (nobody here sends a thing twice): a line too many in the talk
    twice: usize,
    fault: Option<String>,
}

/// A user whose call is silent and not answered taps "call again" after 15-35 s (people are not clocks: two who tapped after the same time met
/// for ever), so many times.
const AGAIN_TAPS: usize = 7;

struct World {
    st: [Station; 2],
    cfg: Config,
    path: Path,
    fade: Fade,
    r: Rng,
    air: Vec<OnAir>,
    off: [f64; 2],
    stalls: [Stalls; 2],
    /// the objects' bytes by id
    bytes: BTreeMap<u16, usize>,
    /// (object, packet size) -> its receiver's fountain decoder (the numbers alone, a byte for each packet), kept from one
    /// session to the next as a receiver keeps it
    have: BTreeMap<(u16, usize), Decoder>,
    /// the packet size its receiver heard last
    front: BTreeMap<u16, usize>,
    /// (object, packet size) -> its sender's next packet's number
    next: BTreeMap<(u16, usize), usize>,
    whole: std::collections::BTreeSet<u16>,
    /// what the end of a transmission (its number in `air`) will bring: object, packet size, packets, step
    rescued: BTreeMap<usize, (u16, usize, Vec<usize>, usize)>,
    /// how often each user has tapped "call again"
    again: [usize; 2],
    session: u16,
    out: Outcome,
    trace: bool,
    seed: u64,
}

impl World {
    fn noise_db(&mut self) -> f64 {
        // (no draw without it: the other channels stay the same sessions)
        if self.path.noise > 0.0 && self.r.uniform() < self.path.noise { 3.0 + 6.0 * self.r.uniform() } else { 0.0 }
    }

    fn snr(&self, to: usize, t: f64) -> f64 {
        self.path.snr[to] + self.fade.at(t) - if t >= self.path.away.0 { self.path.away.1[to] } else { 0.0 }
    }
    /// Which spell there is at `t`: (an echo, a motion).
    fn spell(&self, to: usize, t: f64) -> (bool, bool) {
        let p = self.path;
        if p.echo + p.motion <= 0.0 { return (false, false); }
        let n = (t / p.spell_s) as u64;
        let mut both = Rng::new(self.seed ^ n << 20 ^ 0xEC40);
        let mut own = Rng::new(self.seed ^ n << 20 ^ 0xEC41 + to as u64);
        let u = if both.uniform() < p.alike { both.uniform() } else { own.uniform() };
        (u < p.echo, u >= p.echo && u < p.echo + p.motion)
    }
    /// How fast the receiver says the channel changes: now and then wrong.
    fn turns(&mut self, to: usize, t: f64) -> f64 {
        let moves = self.path.hand && self.spell(to, t).1;
        let wrong = self.r.uniform() < if moves && self.path.swing { 0.33 } else if moves { 0.1 } else { 0.03 };
        if moves != wrong { 1.4 + 5.0 * self.r.uniform() } else { self.r.uniform() }
    }
    /// A frame of a kind at `t`: its spell lets it through, and the noise does.
    fn frame_passes(&mut self, to: usize, t: f64, snr: f64, way: Way) -> bool {
        let (echo, motion) = self.spell(to, t);
        if echo && way == Way::Fsk || motion && !self.path.hand && way == Way::Qpsk { return false; }
        self.passes(snr, FRAME_NEED_DB + match way { Way::Qpsk => QPSK_NEED_DB, Way::Hop64 => HOP_NEED_DB, Way::Fsk | Way::Hop16 => 0.0 })
    }
    /// 10 % lost at `need`, a steep curve around it
    fn passes(&mut self, snr: f64, need: f64) -> bool {
        self.r.uniform() > 1.0 / (1.0 + 9.0 * ((snr - need) / 0.35).exp())
    }
    /// The codewords of a block, which share its noise (they are interleaved): mostly all of them or none. 10 % lost at `need`.
    fn block(&mut self, snr: f64, need: f64, n: usize) -> Vec<bool> {
        let at = snr + 0.45 + 0.35 * self.r.normal();
        (0..n).map(|_| at + 0.1 * self.r.normal() > need).collect()
    }

    fn doing(&mut self, who: usize, now: f64, dos: Vec<Do>, heard: &mut Vec<(usize, Tell)>) {
        let deaf = self.stalls[who].heard(now);
        for d in dos {
            let (what, secs) = match d {
                Do::Tell(t) => {
                    if self.trace { println!("{now:8.1} {}    {t:?}", self.st[who].name); }
                    heard.push((who, t));
                    continue;
                }
                Do::Send(f, way) => {
                    self.session = f.session();
                    { let s = said_s(&f, way); (What::Frame(f, way), s) }
                }
                Do::Text { id, way, .. } => (What::Text { id, way }, 2.0 * way_s(way)),
                Do::SendText(f, way, id) => {
                    // (two transmissions one right after the other for the model: heard, or not, each for itself)
                    let secs = way_s(way);
                    if self.trace { println!("{now:8.1} {} -> {:?} and a text, {:.1} s", self.st[who].name, f, 3.0 * secs); }
                    self.out.transmissions += 1;
                    self.out.air_s += secs;
                    self.air.push(OnAir { from: who, start: now, end: now + secs, what: What::Frame(f, way), last: false, deaf });
                    self.air.push(OnAir { from: who, start: now + secs, end: now + 3.0 * secs, what: What::Text { id, way }, last: true, deaf });
                    continue;
                }
                Do::Data { id, packets, step, fresh } => {
                    let s = &self.cfg.ladders[kind_of(&self.cfg) as usize][step as usize];
                    let next = self.next.entry((id, s.symbol)).or_insert(0);
                    if fresh { *next = 0; }
                    let first = *next;
                    *next += packets;
                    // (the link's words have shorter blocks of their own)
                    if packets != s.whole(packets) && !(s.modem == "air-qpsk" && phonon_core::tx::LINK_WORDS.contains(&packets)) { self.out.fault = Some(format!("{packets} packets do not fill blocks")); }
                    (What::Data { id, first, packets, step: step as usize }, s.seconds(packets))
                }
            };
            if self.trace { println!("{now:8.1} {} -> {what:?}, {secs:.1} s", self.st[who].name); }
            // (one reply for one transmission: the partner has said nothing since we told it of this object. A goodbye is said again)
            if let What::Frame(Frame::Receipt { id, last: false, .. }, _) = &what {
                if self.air.iter().rev().take_while(|a| a.from == who).any(|a| matches!(&a.what, What::Frame(Frame::Receipt { id: i, .. }, _) if i == id)) {
                    self.out.doubled += 1;
                    self.out.fault = Some(format!("{who} answers one transmission twice"));
                }
            }
            if self.air.iter().any(|a| a.from == who && a.end > now) { self.out.fault = Some(format!("{who} starts at {now:.1} while it transmits")); }
            self.out.transmissions += 1;
            self.out.air_s += secs;
            self.air.push(OnAir { from: who, start: now, end: now + secs, what, last: true, deaf });
        }
    }
}

/// The kind of link a session has: the last of its ladders.
fn kind_of(cfg: &Config) -> u8 {
    cfg.ladders.len() as u8 - 1
}

/// So long after the last tap a link that is still there may stay: four checks.
const SEEN_S: f64 = 4.0 * link::CHECK_S;

fn linked(w: &World) -> bool {
    (0..2).all(|i| w.st[i].state == State::Linked && w.off[i].is_infinite() && w.st[i].waiting().count() == 0)
}

/// One session. `taps`: (when, who, what); a card is answered after `answer_s` (None: never).
fn session(cfg: &Config, path: Path, taps: &[(f64, usize, Tap)], answer_s: Option<f64>, seed: u64, trace: bool) -> Outcome {
    let link_kind = kind_of(cfg);
    let late = link::late_s(link_kind);
    let mut r = Rng::new(seed);
    let fade = Fade::new(&path, &mut r);
    let mut w = World { st: [Station::new("A", cfg.clone(), seed * 2 + 1), Station::new("B", Config { turn_s: path.turn_b, rings: cfg.rings && seed % 5 != 0, ..cfg.clone() }, seed * 2 + 2)], cfg: cfg.clone(), path, fade, r,
                        air: vec![], off: [f64::INFINITY; 2], again: [0; 2], stalls: [Stalls::new(seed ^ 0x1A6 << 32, path.stall_s), Stalls::new(seed ^ 0x1A7 << 32, path.stall_s)], bytes: BTreeMap::new(), have: BTreeMap::new(), front: BTreeMap::new(), next: BTreeMap::new(), whole: Default::default(), rescued: BTreeMap::new(), session: 0, out: Outcome::default(), trace, seed };
    // events that are not a station's own: 0 tap, 1 transmission ends, 2 its receiver has told, 3 its header is heard, 4 the card's answer,
    // 5 the end of a transmission brings what was told as lost
    let mut events: Vec<(f64, u8, usize)> = taps.iter().enumerate().map(|(i, t)| (w.stalls[t.1].free(t.0), 0, i)).collect();
    let mut received: Vec<(usize, u16, u16)> = vec![]; // (who, session, object: a session that broke off can tell it again)
    let mut now = 0.0;
    for _ in 0..200_000 {
        let next = events.iter().enumerate().min_by(|a, b| a.1 .0.total_cmp(&b.1 .0)).map(|(i, e)| (e.0, i));
        let own = (0..2).filter(|&i| now < w.off[i]).map(|i| (w.stalls[i].speaks(w.st[i].due(), path.hold), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        let (t_event, t_own) = (next.map_or(f64::INFINITY, |e| e.0), own.map_or(f64::INFINITY, |o| o.0));
        if t_event.is_infinite() && t_own.is_infinite() {
            w.out.end = now;
            break;
        }
        // (a silent link stays and is checked now and then: enough of that was seen)
        if t_event.is_infinite() && t_own > taps.iter().fold(0.0, |m, t| f64::max(m, t.0)) + SEEN_S && linked(&w) {
            w.out.end = now;
            w.out.stayed = true;
            break;
        }
        let n_air = w.air.len();
        let mut tells = vec![];
        if t_own < t_event {
            now = now.max(t_own);
            let i = own.expect("finite").1;
            if now < w.off[i] {
                let d = w.st[i].tick(w.stalls[i].heard(now).max(w.st[i].due()));
                w.doing(i, now, d, &mut tells);
            }
        } else {
            let (t, kind, i) = events.remove(next.expect("finite").1);
            now = now.max(t);
            match kind {
                0 => {
                    let (_, who, tap) = taps[i];
                    let heard = w.stalls[who].heard(now);
                    if now >= w.off[who] { continue; }
                    let partner = w.st[1 - who].name.clone();
                    if trace { println!("{now:8.1} {} user: {tap:?}", w.st[who].name); }
                    match tap {
                        Tap::Call => { w.again[who] = 0; w.st[who].call(heard, &partner, link_kind) }
                        Tap::Send(b) => {
                            // (the link has closed by itself: the object waits for the next call, no fault)
                            w.out.after_end |= w.out.linked_at > 0.0 && w.st[who].state == State::Idle;
                            let id = (1 + who as u16) << 8 | i as u16;
                            w.bytes.insert(id, b);
                            if b < TEXT_BYTES { w.st[who].send_text(heard, id) } else if b < WORDS_BYTES && id % 3 == 0 { w.st[who].send_words(heard, id, b, false) } else { w.st[who].send(heard, id, b, false) }
                        }
                        Tap::End => w.st[who].end(heard),
                        Tap::Off => w.off[who] = now,
                    }
                }
                1 => {
                    let a = w.air[i].from;
                    if now < w.off[a] {
                        w.st[a].sent(w.air[i].end);
                        // (the caller is silent now: its user taps "call again" after a while)
                        if w.st[a].may_call_again() { events.push((now + 15.0 + 20.0 * Rng::new(seed ^ (i as u64) << 24 ^ 0xA6A).uniform(), 6, a)); }
                    }
                }
                6 => {
                    if now >= w.off[i] || w.again[i] >= AGAIN_TAPS || !w.st[i].may_call_again() { continue; }
                    w.again[i] += 1;
                    let t = w.stalls[i].heard(now);
                    if trace { println!("{now:8.1} {} user: again", w.st[i].name); }
                    w.st[i].call_again(t);
                }
                2 => {
                    let a = w.air[i].clone();
                    let to = 1 - a.from;
                    let over = w.air.iter().any(|b| b.from == to && b.deaf < a.end && b.end > a.start);
                    let heard_at = w.stalls[to].heard(now);
                    if over {
                        w.out.collisions += 1;
                        if trace { println!("{now:8.1}    not heard, both spoke: {:?} of {}", a.what, w.st[a.from].name); }
                    }
                    if now >= w.off[to] || a.end > w.off[a.from] || over || w.r.uniform() < w.path.drop { continue; }
                    let d = match a.what {
                        What::Frame(f, way) => {
                            let snr = w.snr(to, (a.start + a.end) / 2.0);
                            if !w.frame_passes(to, a.start, snr, way) { continue; }
                            // (as bytes: what does not come back is a fault of the format)
                            let f = Frame::parse(&f.to_bytes()).expect("a frame");
                            let guess = w.path.frame_db(snr) + 1.5 * w.r.normal() - w.noise_db();
                            let turns = (way == Way::Qpsk).then(|| w.turns(to, a.start));
                            if f.session() == w.st[to].session() { w.st[to].felt(heard_at, turns); }
                            let (have, front, whole) = (&w.have, &w.front, &w.whole);
                            let of = |id: u16| if whole.contains(&id) { Some(Lack::of(0, 0)) } else {
                                front.get(&id).map(|&symbol| { let d = &have[&(id, symbol)]; Lack::of(d.k() - d.rank(), symbol) })
                            };
                            let ours = f.session() == w.st[to].session();
                            w.st[to].sounded(a.end);
                            let d = w.st[to].frame(heard_at, &f, way, guess, &of);
                            // (a call's session is its own only now: as Ear::hear)
                            if !ours && f.session() == w.st[to].session() { w.st[to].felt(heard_at, turns); }
                            d
                        }
                        What::Text { id, way } => {
                            let snr = w.snr(to, (a.start + a.end) / 2.0);
                            let heard = (0..2).filter(|_| w.frame_passes(to, a.start, snr, way)).count();
                            if heard == 0 { continue; }
                            let again = w.whole.contains(&id);
                            if heard == 2 { w.whole.insert(id); }
                            let (session, guess) = (w.st[a.from].session(), w.path.frame_db(snr) + 1.5 * w.r.normal() - w.noise_db());
                            w.st[to].sounded(a.end);
                            w.st[to].text(heard_at, session, id, (2 - heard, 0), way, guess, again)
                        }
                        What::Data { id, first, packets, step } => {
                            let s = cfg.ladders[link_kind as usize][step].clone();
                            let of_block = |b: usize| s.per_block.min(packets - b * s.per_block);
                            let (mut good, mut snrs, mut turns) = (vec![], vec![], vec![]);
                            if !w.passes(w.snr(to, a.start + 1.0), (s.need_db - 3.0).max(-6.0)) { continue; }
                            if w.path.swing && w.spell(to, a.start).1 && w.path.left(&s.modem) == 0.0 {
                                // (nothing to read: half of the time its last header alone is heard, and told when all of it was tried again)
                                if Rng::new(seed ^ (i as u64) << 24 ^ 0x51D).uniform() < 0.5 { continue; }
                                let lack = if w.whole.contains(&id) { Some(Lack::of(0, 0)) } else { w.front.get(&id).map(|&symbol| { let d = &w.have[&(id, symbol)]; Lack::of(d.k() - d.rank(), symbol) }) };
                                let d = w.st[to].data(heard_at, id, lack, &Blocks { step: Some(step), until: a.end, ..Default::default() });
                                w.doing(to, now, d, &mut tells);
                                continue;
                            }
                            for b in 0..packets.div_ceil(s.per_block) {
                                let mid = a.start + s.head_s * 0.7 + (b as f64 + 0.5) * s.block_s;
                                let snr = (0..5).map(|q| w.snr(to, mid + (q as f64 - 2.0) / 5.0 * s.block_s)).sum::<f64>() / 5.0;
                                // (the receiver tells no more than the modem lets it see)
                                let hand = w.path.hand && w.spell(to, mid).1;
                                let told = snr + 0.7 * w.r.normal() - if hand { HAND_HIDES_DB } else { 0.0 };
                                snrs.push(told.min(s.on_frames_scale(f64::INFINITY)));
                                if s.modem != "room-fsk64" { turns.push(w.turns(to, mid)); }
                                let mut words = w.block(snr, s.need_db, of_block(b));
                                if hand {
                                    // (a hand is now slow, now fast: a block loses many words or few)
                                    let left = w.path.left(&s.modem);
                                    let left = (left + (1.0 - left) * left * (2.0 * w.r.uniform() - 1.0)).clamp(0.0, 1.0);
                                    for ok in &mut words { *ok &= w.r.uniform() < left; }
                                }
                                good.extend(words);
                            }
                            let k = w.bytes[&id].div_ceil(s.symbol);
                            let d = w.have.entry((id, s.symbol)).or_insert_with(|| Decoder::new(k, 1, id).expect("k"));
                            for (i, _) in good.iter().enumerate().filter(|g| *g.1) { d.add((first + i) as u16, &[0]); }
                            if good.contains(&true) { w.front.insert(id, s.symbol); }
                            let mut luck = Rng::new(seed ^ (i as u64) << 24 ^ 0x5E5);
                            if good.contains(&false) && luck.uniform() < w.path.rescue {
                                w.rescued.insert(i, (id, s.symbol, good.iter().enumerate().filter(|g| !*g.1).map(|(q, _)| first + q).collect(), step));
                                events.push((now + RESCUE_S * luck.uniform(), 5, i));
                            }
                            if d.k() == d.rank() { w.whole.insert(id); }
                            let lack = if w.whole.contains(&id) { Some(Lack::of(0, 0)) } else {
                                w.front.get(&id).map(|&symbol| { let d = &w.have[&(id, symbol)]; Lack::of(d.k() - d.rank(), symbol) })
                            };
                            w.st[to].data(heard_at, id, lack, &Blocks { step: Some(step), snrs, turns, came: good.iter().filter(|g| **g).count(), of: good.len(), until: a.end })
                        }
                    };
                    w.doing(to, now, d, &mut tells);
                }
                5 => {
                    let (from, until) = (w.air[i].from, w.air[i].end);
                    let (id, symbol, packets, step) = w.rescued.remove(&i).expect("put there with the event");
                    if now >= w.off[1 - from] { continue; }
                    let d = w.have.get_mut(&(id, symbol)).expect("a burst of it was heard");
                    for p in packets { d.add(p as u16, &[0]); }
                    // (an object is told when it is whole; a few packets more go into the next receipt by themselves)
                    if d.k() > d.rank() { w.front.insert(id, symbol); continue; }
                    if !w.whole.insert(id) { continue; }
                    let heard_at = w.stalls[1 - from].heard(now);
                    if trace { println!("{now:8.1}    the end of a transmission brings {id} whole to {}", w.st[1 - from].name); }
                    let d = w.st[1 - from].data(heard_at, id, Some(Lack::of(0, 0)), &Blocks { step: Some(step), until, ..Default::default() });
                    w.doing(1 - from, now, d, &mut tells);
                }
                3 => {
                    let a = &w.air[i];
                    let to = 1 - a.from;
                    let now = w.stalls[to].heard(now);
                    let way = if let What::Frame(_, w) | What::Text { way: w, .. } = a.what { w } else { Way::Fsk };
                    let hop_late = if way == Way::Hop64 { link::HOP_LATE_S } else { 0.0 };
                    let until = match a.what {
                        What::Data { .. } => a.end + DATA_TOLD_S,
                        // (seen to begin, then its first frame told: it says that another one follows)
                        What::Text { .. } if now > a.start + late + way_s(way) => a.end + FRAME_TOLD_S + hop_late,
                        _ => a.start + way_s(way) + FRAME_TOLD_S + hop_late,
                    };
                    let snr = w.snr(to, now);
                    // (the robust QPSK's frames are not seen to begin)
                    let (start, first) = (a.start, now <= a.start + late + way_s(way));
                    let passes = matches!(w.air[i].what, What::Data { .. }) || (way != Way::Qpsk || !first) && w.frame_passes(to, start, 99.0, way);
                    let a = &w.air[i];
                    let seen = matches!(a.what, What::Data { .. }) || passes && snr > if now > a.start + late + way_s(way) { FRAME_NEED_DB } else if way == Way::Hop64 { HOP_HINT_NEED_DB } else { HINT_NEED_DB };
                    if seen && !w.air.iter().any(|b| b.from == to && b.end > a.start && b.deaf < now) { w.st[to].busy(until + late); }
                }
                _ => { let t = w.stalls[i].heard(now); w.st[i].answer(t) }
            }
        }
        for a in n_air..w.air.len() {
            let (start, end, data) = (w.air[a].start, w.air[a].end, matches!(w.air[a].what, What::Data { .. }));
            let (own, to) = (&w.stalls[w.air[a].from], &w.stalls[1 - w.air[a].from]);
            if w.air[a].last { events.push((own.free(end), 1, a)); }
            let hop = matches!(w.air[a].what, What::Frame(_, Way::Hop64) | What::Text { way: Way::Hop64, .. });
            let hop_told = if hop { HOP_TOLD_S * Rng::new(seed ^ (a as u64) << 24 ^ 0x40B).uniform() } else { 0.0 };
            let lost = match &w.air[a].what { What::Data { step, .. } if w.path.swing && w.spell(1 - w.air[a].from, start).1 && w.path.left(&cfg.ladders[link_kind as usize][*step].modem) == 0.0 => 0.9 * (end - start), _ => 0.0 };
            events.push((to.wall(end + lost + late + if data { DATA_TOLD_S } else { FRAME_TOLD_S + hop_told } - 0.01), 2, a));
            if data { events.push((to.wall(start + late + 1.5), 3, a)); } else {
                // (a hopping frame's first array is as long as 7 of its symbols: seen later)
                events.push((to.wall(start + late + if hop { HOP_HINT_S } else { HINT_S }), 3, a));
            }
            if let What::Text { way, .. } = w.air[a].what { events.push((to.wall(start + late + way_s(way) + FRAME_TOLD_S), 3, a)); }
        }
        for (who, t) in tells {
            match &t {
                Tell::Ringing(_) => if let Some(s) = answer_s { events.push((w.stalls[who].free(now + s), 4, who)); },
                Tell::Linked(_) => if w.out.linked_at == 0.0 { w.out.linked_at = now; },
                Tell::NoAnswer => w.out.no_answer = true,
                Tell::Lost => w.out.lost += 1,
                // (it stays in the queue: a user who sends it again)
                Tell::Unsent(_) | Tell::Probed(_) => {}
                Tell::Delivered(n) => {
                    if !w.whole.contains(n) { w.out.fault = Some(format!("{who} was told object {n} arrived, it did not")); }
                    w.out.delivered[who] += 1;
                    w.out.delivered_at[who] = now;
                }
                Tell::Received(n) => {
                    if received.contains(&(who, w.session, *n)) { w.out.fault = Some(format!("object {n} reported twice")); }
                    received.push((who, w.session, *n));
                }
                // (one of an earlier link can only look so)
                Tell::Again(n) => w.out.twice += received.contains(&(who, w.session, *n)) as usize,
                Tell::Lacks { missing, of, .. } => if missing > of { w.out.fault = Some(format!("{missing} of {of} missing")); },
                Tell::Rings(_) | Tell::Ended | Tell::Missed(..) | Tell::Goodbye | Tell::Parted | Tell::Beacon | Tell::Pinged(_) | Tell::OtherVersion(_) => {}
            }
        }
    }
    if w.out.end == 0.0 { w.out.fault = Some("it never ends".into()); }
    for i in 0..2 {
        if w.st[i].state != State::Idle && w.off[i].is_infinite() && !w.out.stayed { w.out.fault = Some(format!("{i} is left in {:?}", w.st[i].state)); }
        let after = w.air.iter().filter(|a| a.from == i && a.start > w.off[1 - i]).count();
        // (a data burst, its asks, an answer; and what its user asks for after that: every call has its tries)
        let calls = taps.iter().filter(|t| t.1 == i && t.0 > w.off[1 - i] && t.2 != Tap::End).count();
        let asks = (TRIES + link::CHECK_TRIES) as usize + (cfg.burst_s / cfg.reply_s(cfg.turn_s.max(path.turn_b))) as usize;
        if after > asks + 3 + (calls + 1) * CALL_TRIES as usize * (1 + AGAIN_TAPS) { w.out.fault = Some(format!("{i} sent {after} times to a partner that is off")); }
    }
    w.out
}

fn on_all_cores<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new((0..n).map(|_| None).collect::<Vec<Option<T>>>()));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n { return; }
                let v = f(i);
                out.lock().unwrap()[i] = Some(v);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|v| v.expect("every piece done")).collect()
}

fn facts() {
    println!("a frame (fsk16 short block): {:.2} s; fsk64 {:.2}, fsk256 {:.2}", frame_s(), mfsk::block_samples(6, Block::Short) as f64 / 48000.0, mfsk::block_samples(8, Block::Short) as f64 / 48000.0);
    for fec in [None, Some("ldpc12")] {
        for s in radio(7, fec) {
            println!("{:15} {:7} need {:5.1} dB  packet {:3} B  head {:.2} s  block {:5.2} s of {:2}  net {:6.0} bit/s in the blocks", s.modem, s.fec, s.need_db, s.symbol,
                     s.head_s, s.block_s, s.per_block, (s.per_block * s.symbol * 8) as f64 / s.block_s);
        }
    }
}

/// A random session: both users tap at random, the channel is anything.
fn random_session(seed: u64, trace: bool) -> Outcome {
    let mut r = Rng::new(seed ^ 0x5EED);
    let mut u = |a: f64, b: f64| a + (b - a) * r.uniform();
    let path = Path { snr: { let m = u(-9.0, 30.0); [m, m + u(-4.0, 4.0)] }, fade_db: u(0.0, 6.0), fade_s: u(0.5, 30.0), drop: u(0.0, 0.5), turn_b: u(0.1, 6.0), rescue: 0.5, ..STILL };
    let ladder = radio(5, (u(0.0, 1.0) < 0.5).then_some("ldpc12"));
    let ladder = if u(0.0, 1.0) < 0.5 { with_fsk16(ladder) } else { ladder };
    let cfg = Config { margin_db: u(0.0, 4.0), extra: u(0.0, 0.3), ..config(ladder, u(0.1, 6.0), u(5.0, 60.0)) };
    // (half of them with frames of two kinds, and spells of echo and motion)
    let (cfg, path) = if seed % 2 == 0 { (cfg, path) } else {
        let echo = u(0.0, 0.5);
        // (and half of those by ultrasound: its steps, all told later)
        let (ways, ladders) = if seed % 4 == 3 { (link::ways(), link::ladders()) } else { (link::ways()[..2].to_vec(), link::ladders()[..2].to_vec()) };
        (Config { ways, ladders, ..cfg }, Path { echo, motion: u(0.0, 1.0 - echo).max(0.0) * 0.5, spell_s: u(5.0, 120.0), alike: u(0.0, 1.0), hand: seed % 8 < 4, ..path })
    };
    let mut taps = vec![(0.0, 0, Tap::Call)];
    if u(0.0, 1.0) < 0.2 { taps.push((u(0.0, 3.0), 1, Tap::Call)); }
    for who in 0..2 { for _ in 0..u(0.0, 4.0) as usize { let text = u(0.0, 1.0) < 0.4; taps.push((u(0.0, 200.0), who, Tap::Send(if text { 20 } else { u(TEXT_BYTES as f64, 8000.0) as usize }))); } }
    if u(0.0, 1.0) < 0.3 { taps.push((u(5.0, 300.0), u(0.0, 2.0) as usize, Tap::End)); }
    if u(0.0, 1.0) < 0.3 { taps.push((u(5.0, 300.0), u(0.0, 2.0) as usize, Tap::Off)); }
    if u(0.0, 1.0) < 0.3 { taps.push((u(100.0, 600.0), 0, Tap::Call)); }
    let answer = (u(0.0, 1.0) < 0.9).then(|| u(1.0, 25.0));
    // (and by ultrasound, where a silent link stays, something after a long silence)
    if seed % 4 == 3 { for who in 0..2 { if u(0.0, 1.0) < 0.5 { taps.push((u(300.0, 2500.0), who, Tap::Send(if u(0.0, 1.0) < 0.4 { 20 } else { u(TEXT_BYTES as f64, 8000.0) as usize }))); } } }
    let mut o = session(&cfg, path, &taps, answer, seed, trace);
    // a good channel, nobody switched off, an answer: everything asked for must arrive
    let sends = taps.iter().filter(|t| matches!(t.2, Tap::Send(_))).count();
    let good = path.snr[0].min(path.snr[1]) - 2.0 * path.fade_db > 3.0 && path.drop < 0.05 && answer.is_some() && path.echo + path.motion < 0.05;
    if good && !o.after_end && !taps.iter().any(|t| matches!(t.2, Tap::End | Tap::Off)) {
        o.good = true;
        // (two users who call each other within a second or two may miss each other all eight times: counted, no fault)
        if o.no_answer && o.linked_at == 0.0 && taps.iter().filter(|t| t.2 == Tap::Call && t.0 < 5.0).count() == 2 { o.missed = true; }
        else if o.delivered[0] + o.delivered[1] < sends { o.fault = Some("a good channel, not everything arrived".into()); }
    }
    o
}

fn stress(n: usize, first: usize) {
    let out = on_all_cores(n, |i| random_session((first + i) as u64, false));
    let faults: Vec<(usize, &String)> = out.iter().enumerate().filter_map(|(i, o)| o.fault.as_ref().map(|f| (i, f))).collect();
    let sum = |f: &dyn Fn(&Outcome) -> usize| out.iter().map(f).sum::<usize>();
    println!("{n} sessions: {} linked, {} objects delivered, {} links lost, {} collisions in {} transmissions, longest {:.0} s",
             out.iter().filter(|o| o.linked_at > 0.0).count(), sum(&|o| o.delivered[0] + o.delivered[1]), sum(&|o| o.lost), sum(&|o| o.collisions),
             sum(&|o| o.transmissions), out.iter().map(|o| o.end).fold(0.0, f64::max));
    println!("links that stayed through the silence: {}", sum(&|o| o.stayed as usize));
    println!("on a good channel with nobody leaving: {}; two callers at once that never met: {}", sum(&|o| o.good as usize), sum(&|o| o.missed as usize));
    println!("one transmission answered twice: {}", sum(&|o| o.doubled));
    println!("taken for sent again: {} (up to 1 in 500 sessions: two receipts lost in a row look the same)", sum(&|o| o.twice));
    println!("FAULTS: {}", faults.len());
    let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (i, f) in &faults { let e = kinds.entry(f.chars().filter(|c| !c.is_ascii_digit() && *c != '.').collect()).or_insert((0, *i)); e.0 += 1; }
    for (k, (c, i)) in kinds { println!("  {c} x {k} (first: seed {})", first + i); }
}

/// Both users send a short text at the same moment, on a good channel: does either never arrive, how long do both take.
/// `one`: that session alone, line by line.
fn texts(n: usize, one: Option<usize>) {
    for turn_s in [0.5, 1.0, 3.0, 7.0] {
        let cfg = config(radio(5, None), turn_s, 45.0);
        let path = Path { snr: [15.0; 2], fade_db: 0.0, fade_s: 10.0, drop: 0.02, turn_b: turn_s, ..STILL };
        let v = on_all_cores(one.map_or(n, |_| 1), |i| {
            let i = one.unwrap_or(i);
            let near = Rng::new(i as u64).uniform();
            let taps = [(0.0, 0, Tap::Call), (60.0, 0, Tap::Send(20)), (60.0 + near, 1, Tap::Send(20)), (60.5, 0, Tap::Send(20)), (61.0, 1, Tap::Send(20))];
            let o = session(&cfg, path, &taps, Some(2.5), 9_000 + i as u64, one.is_some());
            (o.linked_at > 0.0).then(|| (o.delivered == [2, 2]).then(|| o.delivered_at[0].max(o.delivered_at[1]) - 60.0))
        });
        let v: Vec<Option<f64>> = v.into_iter().flatten().collect();
        let ok: Vec<f64> = v.iter().flatten().copied().collect();
        if let Some(i) = v.iter().position(|v| v.is_none()) { print!("(the first: {i}) "); }
        println!("two texts each at once, pause {turn_s} s: {} of {} sessions not whole; the last after {:.0} s, 99 % {:.0} s, longest {:.0} s", v.len() - ok.len(), v.len(), part(&ok, 0.5), part(&ok, 0.99), part(&ok, 1.0));
    }
}

/// A talk of five minutes through the air as in the app, a picture in it, on computers that now and then have no time for the receiver.
fn late(n: usize, one: Option<usize>) {
    println!("20 kB and 8 short texts in 5 minutes: all delivered, links lost, collisions and transmissions a session, seconds to the last one from its tap (median / 90 %)");
    for (channel, motion) in [("a good channel", 0.0), ("motion all the time", 1.0)] {
        for (name, stall_s, hold) in [("never behind", 0.0, true), ("up to 5 s behind, speaks", 5.0, false), ("up to 5 s behind, waits", 5.0, true), ("up to 15 s behind, speaks", 15.0, false), ("up to 15 s behind, waits", 15.0, true)] {
            let cfg = Config { ways: vec![link::ways()[1]], ladders: vec![link::ladders()[1].clone()], ..config(vec![], 0.5, 45.0) };
            let v = on_all_cores(one.map_or(n, |_| 1), |i| {
                let i = one.unwrap_or(i);
                let mut r = Rng::new(31_000 + i as u64);
                let mut taps = vec![(0.0, 0, Tap::Call), (40.0, i % 2, Tap::Send(20_000))];
                taps.extend((0..8).map(|q| (40.0 + 260.0 * r.uniform(), q % 2, Tap::Send(20))));
                let last = taps.iter().fold(0.0, |m, t| f64::max(m, t.0));
                let o = session(&cfg, Path { snr: [20.0; 2], motion, stall_s, hold, turn_b: 0.5, rescue: 0.5, ..STILL }, &taps, Some(2.5), 31_000 + i as u64, one.is_some());
                (o.delivered[0] + o.delivered[1] == 9, o.lost, o.collisions, o.transmissions, o.delivered_at[0].max(o.delivered_at[1]) - last)
            });
            let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.4).collect();
            let mean = |f: &dyn Fn(&(bool, usize, usize, usize, f64)) -> usize| v.iter().map(f).sum::<usize>() as f64 / v.len() as f64;
            println!("  {channel:20} {name:26} {:5.1} %  lost {:5.3}  collisions {:5.2} of {:5.1}   {:4.0} / {:4.0} s", 100.0 * ok.len() as f64 / v.len() as f64, mean(&|v| v.1), mean(&|v| v.2), mean(&|v| v.3), part(&ok, 0.5), part(&ok, 0.9));
        }
    }
}

/// The kinds of frame against one alone, where echo and motion come and go.
fn kinds(n: usize) {
    println!("20 kB from A to B, then a text back: delivered, seconds from the link (median / 90 %), from the call to the link (median / 90 %), transmissions");
    for (name, echo, motion, alike) in [("neither", 0.0, 0.0, 1.0), ("an echo all the time", 1.0, 0.0, 1.0), ("motion all the time", 0.0, 1.0, 1.0), ("half the time echo", 0.5, 0.0, 1.0), ("a third each", 0.33, 0.33, 1.0), ("a third each, every direction its own", 0.33, 0.33, 0.0), ("one echo, the other motion", 0.5, 0.5, 0.0)] {
        for (label, ways) in [("fsk16", [Way::Fsk; 3]), ("fsk+qpsk", [Way::Fsk, Way::Qpsk, Way::Qpsk]), ("qpsk+64", [Way::Qpsk, Way::Hop64, Way::Hop64]), ("all three", [Way::Qpsk, Way::Hop16, Way::Hop64])] {
            for snr in [20.0, -2.0] {
                let cfg = Config { ways: vec![ways], ..config(with_fsk16(radio(5, Some("ldpc12"))), 1.0, 45.0) };
                let path = Path { snr: [snr; 2], echo, motion, alike, spell_s: 30.0, ..STILL };
                let bytes = if snr > 0.0 { 20_000 } else { 300 };
                let v = on_all_cores(n, |i| {
                    let o = session(&cfg, path, &[(0.0, 0, Tap::Send(bytes)), (0.1, 1, Tap::Send(20)), (0.2, 0, Tap::Call)], Some(2.5), 5_000 + i as u64, false);
                    (o.delivered == [1, 1], o.linked_at, o.delivered_at[0].max(o.delivered_at[1]) - o.linked_at, o.transmissions)
                });
                let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.2).collect();
                let link: Vec<f64> = v.iter().filter(|v| v.1 > 0.0).map(|v| v.1).collect();
                println!("  {name:38} {snr:4.0} dB {label:8} {:5.1} %  {:4.0} / {:4.0} s   link {:4.0} / {:4.0} s   {:4.1}", 100.0 * ok.len() as f64 / n as f64, part(&ok, 0.5), part(&ok, 0.9), part(&link, 0.5), part(&link, 0.9),
                         v.iter().map(|v| v.3).sum::<usize>() as f64 / n as f64);
            }
        }
    }
}

/// The app's own link through the air in a room, where a frame's SNR reads 12.5 dB at the most: a phone at rest, held, swung (run 66).
fn room(n: usize, bytes: usize, only: &str, one: Option<usize>) {
    println!("{bytes} bytes from A to B: delivered, seconds from the link (median / 90 %), links lost, both at once, transmissions");
    let cfg = Config { ways: link::ways()[..2].to_vec(), ladders: link::ladders()[..2].to_vec(), ..config(vec![], 0.5, 45.0) };
    for (name, motion, spell_s, swing) in [("still", 0.0, 30.0, false), ("still, noises", 0.0, 30.0, false), ("held a third", 0.33, 30.0, false), ("held always", 1.0, 30.0, false), ("swung 2 of 3", 0.67, 60.0, true), ("swung always", 1.0, 30.0, true)] {
        if !name.contains(only) { continue; }
        for snr in [9.0, 12.0, 16.0, 25.0] {
            let path = Path { snr: [snr; 2], fade_db: 1.5, motion, hand: true, swing, spell_s, turn_b: 0.5, frames_to: 12.5, noise: if name.contains("noises") { 0.2 } else { 0.0 }, ..STILL };
            let v = on_all_cores(one.map_or(n, |_| 1), |i| {
                // (with noises: a few words first, as in run 72)
                let taps = [(0.0, 0, Tap::Call), (12.0, 0, Tap::Send(12)), (24.0, 0, Tap::Send(bytes))];
                let (words, last) = if path.noise > 0.0 { (1, 24.0) } else { (0, 12.0) };
                let taps = if words > 0 { taps.to_vec() } else { vec![taps[0], (12.0, 0, Tap::Send(bytes))] };
                let o = session(&cfg, path, &taps, Some(2.5), 41_000 + one.unwrap_or(i) as u64, one.is_some());
                (o.delivered[0] == 1 + words, o.delivered_at[0] - o.linked_at - last + 12.0, o.lost, o.transmissions, o.fault.is_some(), o.collisions)
            });
            let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.1).collect();
            let mean = |sum: usize| sum as f64 / v.len() as f64;
            println!("  {name:13} {snr:3.0} dB  {:5.1} %  {:4.0} / {:4.0} s   {:3} lost  {:4.2}  {:5.1}{}", 100.0 * mean(ok.len()), part(&ok, 0.5), part(&ok, 0.9), v.iter().map(|v| v.2).sum::<usize>(),
                     mean(v.iter().map(|v| v.5).sum()), mean(v.iter().map(|v| v.3).sum()), if v.iter().any(|v| v.4) { "  FAULTS" } else { "" });
        }
    }
}

/// Run 76: messages side by side, then one device goes away or is turned down; messages, and a picture. A sends.
fn away(n: usize, one: Option<usize>) {
    println!("after the change: 4 messages, seconds each from the tap (mean); 40 kB (600 B where A is 31 dB quieter), seconds (median / 90 %); all delivered, links lost, collisions");
    let cfg = Config { ways: link::ways()[..2].to_vec(), ladders: link::ladders()[..2].to_vec(), ..config(vec![], 0.5, 45.0) };
    for (name, fall) in [("nothing changes", [0.0, 0.0]), ("both 12 dB less", [12.0; 2]), ("both 20 dB less", [20.0; 2]), ("A quieter, 12 dB", [0.0, 12.0]), ("A quieter, 20 dB", [0.0, 20.0]), ("A quieter, 31 dB", [0.0, 31.0]), ("B quieter, 20 dB", [20.0, 0.0]), ("B quieter, 31 dB", [31.0, 0.0])] {
        let path = Path { snr: [25.0; 2], fade_db: 1.0, turn_b: 0.5, frames_to: 18.0, away: (75.0, fall), ..STILL };
        let run = |i: usize, words: usize, picture: bool| {
            let mut taps = vec![(0.0, 0, Tap::Call), (15.0, 0, Tap::Send(100)), (35.0, 0, Tap::Send(20)), (55.0, 0, Tap::Send(200))];
            taps.extend((0..words).map(|q| (80.0 + 40.0 * q as f64, 0, Tap::Send(if q % 2 == 0 { 100 } else { 20 }))));
            if picture { taps.push((240.0, 0, Tap::Send(if fall[1] > 25.0 { 600 } else { 40_000 }))); }
            let (all, last) = (taps.len() - 1, taps.last().expect("some").0);
            let o = session(&cfg, path, &taps, Some(2.5), 61_000 + i as u64, one.is_some());
            (o.delivered[0] == all, o.delivered_at[0] - last, o.lost, o.collisions, o.fault.is_some())
        };
        if let Some(i) = one { run(i, 4, true); continue; }
        let words: Vec<f64> = (1..=4).map(|w| { let v = on_all_cores(n, |i| run(i, w, false)); let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.1).collect(); ok.iter().sum::<f64>() / ok.len().max(1) as f64 }).collect();
        let v = on_all_cores(n, |i| run(i, 4, true));
        let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.1).collect();
        println!("  {name:18} {}   {:4.0} / {:4.0} s   {:5.1} %  {:3} lost  {:4.2}{}", words.iter().map(|w| format!("{w:5.1}")).collect::<String>(), part(&ok, 0.5), part(&ok, 0.9), 100.0 * ok.len() as f64 / n as f64,
                 v.iter().map(|v| v.2).sum::<usize>(), v.iter().map(|v| v.3).sum::<usize>() as f64 / n as f64, if v.iter().any(|v| v.4) { "  FAULTS" } else { "" });
    }
}

/// Words after minutes of silence, when the channel is not what it was: seconds from the tap to our user's "delivered".
fn silence(n: usize) {
    println!("words 200 s and 500 s after a file, the SNR wandering meanwhile: delivered, seconds (median / 90 % / mean), transmissions");
    let cfg = Config { ways: link::ways()[..2].to_vec(), ladders: link::ladders()[..2].to_vec(), ..config(vec![], 0.5, 45.0) };
    for bytes in [60, 300] {
        for (name, fade_db, motion) in [("as it was", 1.5, 0.0), ("changed", 6.0, 0.0), ("held a third", 1.5, 0.33)] {
            for snr in [5.0, 10.0, 16.0, 25.0] {
                let path = Path { snr: [snr; 2], fade_db, fade_s: 100.0, motion, hand: true, turn_b: 0.5, frames_to: 12.5, ..STILL };
                let v = on_all_cores(n, |i| {
                    let at = if i % 2 == 0 { 200.0 } else { 500.0 } + 60.0;
                    // (the third tap: words, by its number)
                    let o = session(&cfg, path, &[(0.0, 0, Tap::Call), (12.0, 0, Tap::Send(6000)), (at, 0, Tap::Send(bytes))], Some(2.5), 51_000 + i as u64, false);
                    (o.delivered[0] == 2, o.delivered_at[0] - at, o.transmissions, o.fault.clone())
                });
                let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.1).collect();
                println!("  {bytes:3} B  {name:13} {snr:3.0} dB  {:5.1} %  {:5.1} / {:5.1} / {:5.1} s  {:5.2}{}", 100.0 * ok.len() as f64 / n as f64, part(&ok, 0.5), part(&ok, 0.9),
                         ok.iter().sum::<f64>() / ok.len().max(1) as f64, v.iter().map(|v| v.2).sum::<usize>() as f64 / n as f64, v.iter().enumerate().find_map(|(i, v)| v.3.as_ref().map(|f| format!("  FAULT in {i}: {f}"))).unwrap_or_default());
            }
        }
    }
}

/// A phone that a hand moves: the ladder with its steps for that against the one without.
fn hand(n: usize, one: Option<usize>) {
    println!("20 kB from A to B through the air: delivered, seconds from the link (median / 90 %), links lost, transmissions");
    for (name, motion, spell_s) in [("still", 0.0, 30.0), ("a third of the time, 10 s", 0.33, 10.0), ("a third of the time, 30 s", 0.33, 30.0), ("two thirds, 30 s", 0.67, 30.0), ("all the time", 1.0, 30.0)] {
        for snr in [8.0, 14.0, 25.0] {
            for (label, moves) in [("without", false), ("with", true)] {
                let ladder: Vec<Step> = link::ladders()[1].iter().filter(|s| moves || !s.moves).cloned().collect();
                let cfg = Config { ways: vec![link::ways()[1]], ladders: vec![ladder], ..config(vec![], 0.5, 45.0) };
                let path = Path { snr: [snr; 2], motion, hand: true, spell_s, turn_b: 0.5, ..STILL };
                let v = on_all_cores(one.map_or(n, |_| 1), |i| {
                    let o = session(&cfg, path, &[(0.0, 0, Tap::Call), (5.0, 0, Tap::Send(20_000))], Some(2.5), 41_000 + one.unwrap_or(i) as u64, one.is_some());
                    (o.delivered[0] == 1, o.delivered_at[0] - o.linked_at, o.lost, o.transmissions, o.fault.is_some())
                });
                let ok: Vec<f64> = v.iter().filter(|v| v.0).map(|v| v.1).collect();
                println!("  {name:26} {snr:3.0} dB {label:8} {:5.1} %  {:4.0} / {:4.0} s   {:3} lost  {:5.1}{}", 100.0 * ok.len() as f64 / v.len() as f64, part(&ok, 0.5), part(&ok, 0.9), v.iter().map(|v| v.2).sum::<usize>(),
                         v.iter().map(|v| v.3).sum::<usize>() as f64 / v.len() as f64, if v.iter().any(|v| v.4) { "  FAULTS" } else { "" });
            }
        }
    }
}

const CHANNELS: [(&str, Path); 5] = [
    ("steady, 12 dB", Path { snr: [12.0, 12.0], fade_db: 0.0, fade_s: 10.0, drop: 0.0, turn_b: 1.0, ..STILL }),
    ("steady, 22 dB", Path { snr: [22.0, 22.0], fade_db: 0.0, fade_s: 10.0, drop: 0.0, turn_b: 1.0, ..STILL }),
    ("walking, 12 +- 4 dB / 8 s", Path { snr: [12.0, 12.0], fade_db: 4.0, fade_s: 8.0, drop: 0.02, turn_b: 1.0, ..STILL }),
    ("slow, 12 +- 5 dB / 60 s", Path { snr: [12.0, 12.0], fade_db: 5.0, fade_s: 60.0, drop: 0.02, turn_b: 1.0, ..STILL }),
    ("weak, 3 +- 3 dB / 20 s", Path { snr: [3.0, 3.0], fade_db: 3.0, fade_s: 20.0, drop: 0.05, turn_b: 1.0, ..STILL }),
];

fn part(v: &[f64], q: f64) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v.get(((v.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(f64::NAN)
}

/// An object of `bytes` from A to B over a link just made: (share delivered, seconds from the link to the last receipt: median, 90 %).
fn timed(cfg: &Config, path: Path, bytes: usize, n: usize) -> (f64, f64, f64) {
    let t = on_all_cores(n, |i| {
        let o = session(cfg, path, &[(0.0, 0, Tap::Send(bytes)), (0.1, 0, Tap::Call)], Some(2.5), 7_000 + i as u64, false);
        (o.delivered[0] == 1).then(|| o.delivered_at[0] - o.linked_at)
    });
    let ok: Vec<f64> = t.iter().flatten().copied().collect();
    (ok.len() as f64 / n as f64, part(&ok, 0.5), part(&ok, 0.9))
}

/// The same object as one transmission with `repair`: (seconds, share received whole). A lost segment header loses its segment.
fn one_way(s: &Step, path: Path, bytes: usize, repair: f64, n: usize) -> (f64, f64) {
    let k = bytes.div_ceil(s.symbol);
    let blocks = (k as f64 * (1.0 + repair)).ceil().max(k as f64 + 1.0) as usize;
    let blocks = blocks.div_ceil(s.per_block);
    let a_segment = ((30.0 / s.block_s).round() as usize).max(1);
    let segments = blocks.div_ceil(a_segment);
    let ok = on_all_cores(n, |i| {
        let mut r = Rng::new(90_000 + i as u64);
        let mut w = World { st: [Station::new("A", config(vec![s.clone()], 1.0, 30.0), 1), Station::new("B", config(vec![s.clone()], 1.0, 30.0), 2)],
                            cfg: config(vec![s.clone()], 1.0, 30.0), path, fade: Fade::new(&path, &mut r), r, air: vec![], off: [f64::INFINITY; 2], again: [0; 2], stalls: Default::default(),
                            bytes: BTreeMap::new(), have: BTreeMap::new(), front: BTreeMap::new(), next: BTreeMap::new(), whole: Default::default(), rescued: BTreeMap::new(), session: 0, out: Outcome::default(), trace: false, seed: i as u64 };
        let (mut head, mut d) = (false, Decoder::new(k, 1, i as u16).expect("k"));
        for b in 0..blocks {
            let t = s.head_s * 0.7 * (1 + b / a_segment) as f64 + b as f64 * s.block_s;
            if b % a_segment == 0 { head = w.passes(w.snr(1, t), (s.need_db - 3.0).max(-6.0)); }
            let snr = (0..5).map(|q| w.snr(1, t + (q as f64 + 0.5) / 5.0 * s.block_s)).sum::<f64>() / 5.0;
            for (q, ok) in w.block(snr, s.need_db, s.per_block).into_iter().enumerate() { if ok && head { d.add((b * s.per_block + q) as u16, &[0]); } }
        }
        d.rank() == k
    });
    (blocks as f64 * s.block_s + segments as f64 * s.head_s, ok.iter().filter(|&&o| o).count() as f64 / n as f64)
}

/// How long to send before a receipt, and what the turn costs.
fn burst(bytes: usize) {
    println!("{bytes} bytes, seconds from the link to the last receipt: median / 90 % (share delivered if not all); codes: own = ldpc12 up to QPSK, ldpc23 above; one = ldpc12 everywhere");
    for (name, path) in CHANNELS {
        println!("{name}");
        for turn in [0.3, 1.0, 2.0] {
            for (code, fec) in [("own", None), ("one", Some("ldpc12"))] {
                print!("  turn {turn} s, {code}: ");
                for b in [8.0, 15.0, 30.0, 60.0, 120.0] {
                    let (ok, m, p) = timed(&config(radio(5, fec), turn, b), Path { turn_b: turn, ..path }, bytes, 400);
                    print!(" {b:3.0} s: {m:4.0} /{p:4.0}{}", if ok < 0.995 { format!(" ({:.0} %)", ok * 100.0) } else { String::new() });
                }
                println!();
            }
        }
    }
}

fn oneway(bytes: usize) {
    println!("{bytes} bytes: one transmission (the fastest modem and repair that arrive in 95 % and more: known only afterwards) against the link (turn 1 s, 30 s bursts, one code)");
    for (name, path) in CHANNELS {
        let mut best: Option<(f64, String)> = None;
        for s in radio(5, None) {
            for rep in [0.1, 0.2, 0.5, 1.0, 2.0] {
                let (secs, ok) = one_way(&s, path, bytes, rep, 400);
                if ok >= 0.95 && best.as_ref().is_none_or(|b| secs < b.0) { best = Some((secs, format!("{} +{:.0} %", s.modem, rep * 100.0))); }
            }
        }
        let usual: Vec<String> = radio(5, None).iter().map(|s| { let (secs, ok) = one_way(s, path, bytes, 0.1, 400); format!("{} {secs:.0} s {:.0} %", &s.modem[7..], ok * 100.0) }).collect();
        let (ok, m, p) = timed(&config(radio(5, Some("ldpc12")), 1.0, 30.0), path, bytes, 800);
        println!("{name}\n   best one-way: {}\n   with the default 10 %: {}\n   link: {m:.0} s, 90 % within {p:.0} s, delivered {:.1} % (+ ~{:.0} s to make the link)",
                 best.map_or("none".into(), |b| format!("{:.0} s, {}", b.0, b.1)), usual.join(", "), ok * 100.0, 2.0 * (frame_s() + FRAME_TOLD_S + 1.0));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("facts") => facts(),
        Some("stress") => stress(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(100_000), a.get(2).and_then(|n| n.parse().ok()).unwrap_or(0)),
        Some("away") => away(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(1000), a.get(2).and_then(|n| n.parse().ok())),
        Some("silence") => silence(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(2000)),
        Some("texts") => texts(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(20_000), a.get(2).and_then(|n| n.parse().ok())),
        Some("burst") => burst(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(10_000)),
        Some("kinds") => kinds(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(2000)),
        Some("hand") => hand(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(1000), a.get(2).and_then(|n| n.parse().ok())),
        Some("late") => late(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(2000), a.get(2).and_then(|n| n.parse().ok())),
        Some("room") => room(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(1000), a.get(2).and_then(|n| n.parse().ok()).unwrap_or(21_000), a.get(3).map_or("", |s| s), a.get(4).and_then(|n| n.parse().ok())),
        Some("oneway") => oneway(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(10_000)),
        // (one session of `kinds` where somebody walks all the time)
        Some("walk") => {
            let snr = a[1].parse().expect("dB");
            let cfg = Config { ways: vec![link::ways()[1]], ..config(with_fsk16(radio(5, Some("ldpc12"))), 1.0, 45.0) };
            session(&cfg, Path { snr: [snr; 2], motion: 1.0, ..STILL }, &[(0.0, 0, Tap::Send(300)), (0.1, 1, Tap::Send(20)), (0.2, 0, Tap::Call)], Some(2.5), 5_000 + a[2].parse::<u64>().expect("a seed"), true);
        }
        Some("one") => { println!("{:?}", random_session(a[1].parse().expect("a seed"), true)); }
        Some("talk") => {
            let (snr, fade_db, bytes): (f64, f64, usize) = (a[1].parse().expect("dB"), a[2].parse().expect("dB"), a[3].parse().expect("bytes"));
            println!("without sound: SNR {snr}, fade {fade_db} dB, {bytes} bytes: delivered, median / 90 %");
            for (name, ladder) in [("own codes", radio(5, None)), ("one code (ldpc12)", radio(5, Some("ldpc12"))),
                                   ("one code and fsk16 under it (the app)", with_fsk16(radio(5, Some("ldpc12"))))] {
                let (ok, m, p) = timed(&config(ladder, 1.0, 45.0), Path { snr: [snr; 2], fade_db, fade_s: 12.0, drop: 0.0, turn_b: 1.0, ..STILL }, bytes, 1000);
                println!("   {name:36} {:5.1} % {m:4.0} / {p:4.0} s", ok * 100.0);
            }
        }
        _ => println!("facts | stress [N [FIRST]] | one SEED | texts [N [SEED]] | away [N [SEED]] | burst [BYTES] | oneway [BYTES] | kinds [N] | late [N [SEED]] | talk SNR FADE_DB BYTES"),
    }
}
