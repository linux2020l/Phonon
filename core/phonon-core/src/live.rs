//! Live video (PROTOCOL 10.5, DECISIONS E17): a camera's frames sent as they come. The coded frames are one row of bytes, cut
//! into blocks of ~0.8 to 2 s; each block is an object of its own, so it is there the moment it is decoded, and a lost one costs
//! what is up to the next key frame. Every ~4 s a short start and a header: there one can join.
//!
//! [`Sender`]: frames in (or frames a phone's own encoder made), sound out, without a pause; frames are left out when more wait
//! than can be sent, so the delay does not grow. [`Watch`]: the blocks that came, their frames in order.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use crate::header::{self, Carried, Header, Kind, Layout};
use crate::packet::CODEC_FILE;
use crate::picture::LAYOUT_LIVE;
use crate::receiver::sync_samples;
use crate::segment::RxModem;
use crate::signals;
use crate::tx::{self, TxParams, AMPLITUDE};
use crate::video::{shape, yuv, Coded, Frame, Look, OnePass, Yuv, MAX_PIXELS};

const SR: f64 = 48000.0;
/// A stream's number and a piece's: 13 bits each, from 0 (the header's width - 1 and height - 1).
pub const NUMBERS: u16 = 1 << 13;
/// A block's number and where its first frame begins (u16 each, little-endian, as all here).
const BLOCK_HEAD: usize = 4;
/// ... none begins in it
const NO_FRAME: u16 = 0xFFFF;
/// What stands before a frame's bytes: a kind, the length (u16), then the frame's number: its low byte; of a key frame all of it
/// (u16), the width and height (u16), the frames a second (u8) and how much later than the promptest frame one may come (u8, 0.1 s).
const REST: u8 = 0;
const FRAME: u8 = 1;
const KEY: u8 = 2;
const FRAME_HEAD: usize = 4;
const KEY_HEAD: usize = 11;
/// Slower than this (bytes a second) a picture says nothing.
const LEAST_RATE: f64 = 800.0;
/// Under this a key frame comes less often: it would take it all.
const FAST_RATE: f64 = 2000.0;
/// A start and a header each so many seconds, about.
const PIECE_S: f64 = 4.0;
/// The packets sent for each 10 that are needed: nobody can ask for a lost one again.
const SPARE: f64 = 0.1;
/// The part of the rate the encoder is given: it holds it over seconds only, and two devices' clocks differ.
const SHARE: f64 = 0.95;
/// The next block is built when so much sound is left (s), twice the time the slowest of the last ones took: what is built early is old when
/// it is heard.
const AHEAD_S: (f64, f64) = (0.05, 0.6);
/// A sound card that takes much at once waits so long for the block being built: a silence amid a block loses it.
const WAIT: std::time::Duration = std::time::Duration::from_millis(400);

/// No block is shorter: 3 symbols have no pilot on every carrier.
const SHORTEST_S: f64 = 0.5;

/// How far behind the camera the picture may be: a shorter delay takes shorter blocks (an echo costs them more) and more key frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delay { Short, Usual, Long }

impl Delay {
    pub fn named(name: &str) -> Option<Delay> {
        match name { "short" => Some(Delay::Short), "usual" => Some(Delay::Usual), "long" => Some(Delay::Long), _ => None }
    }

    /// A block's length, from and to.
    fn block_s(self) -> (f64, f64) {
        match self { Delay::Short => (0.5, 0.95), Delay::Usual => (0.95, 1.3), Delay::Long => (1.4, 2.3) }
    }

    fn key_s(self, rate: f64) -> f64 {
        match (self, rate >= FAST_RATE) { (Delay::Short, true) => 1.0, (Delay::Short, false) | (Delay::Usual, true) => 2.0, (Delay::Usual, false) => 3.0, (Delay::Long, _) => 4.0 }
    }
}

/// How a modem carries it.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub depth: usize,
    /// a block's seconds
    pub block_s: f64,
    /// blocks after one header
    pub blocks: usize,
    /// a block's bytes, its head with them
    pub bytes: usize,
    pub key_s: f64,
    rate: f64,
}

impl Plan {
    /// None: an unknown modem, one too slow, or not for live video (the narrow and the ultrasonic ones: later).
    pub fn of(modem: &str, delay: Delay) -> Option<Plan> {
        let p = params(modem, None)?;
        let (from, to) = delay.block_s();
        let all: Vec<Plan> = header::depths(&p.modem).iter().map(|&d| TxParams { depth: d as usize, ..p.clone() }).filter_map(|q| {
            let block_s = q.block_samples() as f64 / SR;
            if !(SHORTEST_S..=to).contains(&block_s) { return None; }
            let source = q.depth - (q.depth as f64 * SPARE / (1.0 + SPARE)).ceil() as usize;
            let (bytes, blocks) = (source * q.symbol_size(), ((PIECE_S / block_s).round() as usize).clamp(1, 15));
            let seconds = sync_samples(q.header_kind()) as f64 / SR + blocks as f64 * block_s;
            let rate = (blocks * bytes.checked_sub(BLOCK_HEAD)?) as f64 / seconds;
            Some(Plan { depth: q.depth, block_s, blocks, bytes, key_s: delay.key_s(rate), rate })
        }).collect();
        // (the densest modems' blocks end at 64 codewords: for a long delay the longest there is)
        let from = from.min(all.iter().map(|x| x.block_s).fold(0.0, f64::max));
        all.into_iter().filter(|x| x.block_s >= from).max_by(|a, b| a.rate.total_cmp(&b.rate)).filter(|x| x.rate >= LEAST_RATE)
    }

    /// Bytes a second.
    pub fn rate(&self) -> f64 { self.rate }

    /// A row of bytes in a block.
    fn room(&self) -> usize { self.bytes - BLOCK_HEAD }

    /// What may wait to go on air, s: a block may be filling, and a key frame just have come. Beyond it frames are left out, so none
    /// comes to the receiver much later than this after the promptest one: a player that holds so much never stops (DESIGN E108).
    pub fn reserve_s(&self) -> f64 { self.block_s + 0.7 * self.key_s }

    /// From the camera to the screen, about: a block fills, is on air and is decoded, then what the player holds.
    pub fn delay_s(&self) -> f64 { 1.5 * self.block_s + 0.4 + self.reserve_s() }
}

fn params(modem: &str, depth: Option<usize>) -> Option<TxParams> {
    if !modem.starts_with("air-") && !crate::ofdm::is_extreme(modem) || crate::analog::is_analog(modem) { return None; }
    let mut p = TxParams::new(modem, None, depth, Some(0.0))?;
    (p.live, p.auto_depth) = (true, false);
    (p.header_kind() == Kind::Short).then_some(p)
}

/// A frame in the row of bytes (PROTOCOL 10.5); None: longer than its length can say.
pub fn frame_bytes(n: u16, key: bool, w: u16, h: u16, fps: u8, reserve_s: f64, data: &[u8]) -> Option<Vec<u8>> {
    let mut b = vec![if key { KEY } else { FRAME }];
    b.extend(u16::try_from(data.len()).ok()?.to_le_bytes());
    if key {
        [n, w, h].iter().for_each(|v| b.extend(v.to_le_bytes()));
        b.extend([fps, (reserve_s * 10.0).round().clamp(0.0, 255.0) as u8]);
    } else {
        b.push(n as u8);
    }
    b.extend(data);
    Some(b)
}

/// Block `number` of the stream: a piece of the row, its first frame beginning at `first` ([`NO_FRAME`]: none does).
pub fn block_bytes(number: u16, first: u16, row: &[u8], bytes: usize) -> Vec<u8> {
    let mut b = Vec::with_capacity(bytes);
    b.extend(number.to_le_bytes());
    b.extend(first.to_le_bytes());
    b.extend(row);
    b.resize(bytes, REST);
    b
}

// ------------------------------------------------------------------ the sender

/// The coded frames on their way into blocks, and the sound on its way out.
#[derive(Default)]
struct Air {
    row: VecDeque<u8>,
    /// where frames begin in the row, counted from the stream's first byte; how much is gone
    begins: VecDeque<u64>,
    gone: u64,
    sound: VecDeque<f32>,
    /// samples the sound card takes at once
    asks: usize,
    /// the next frame's number
    next: u16,
    /// a block's time of frames is coded: the first block may go, full or not
    enough: bool,
    begun: bool,
    /// no more frames; the last sound is made; nobody listens
    ended: bool,
    over: bool,
    closed: bool,
    sent: usize,
    dropped: usize,
}

type Shared = Arc<(Mutex<Air>, Condvar)>;

fn locked(s: &Shared) -> MutexGuard<'_, Air> { s.0.lock().unwrap_or_else(|e| e.into_inner()) }

pub struct Sender {
    plan: Plan,
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    air: Shared,
    /// our own encoder, made with the first frame it gets
    coder: Mutex<Option<OnePass>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Sender {
    /// `w` x `h`: the camera's picture; `id`: the stream's number (any; another for each stream).
    pub fn new(modem: &str, w: usize, h: usize, look: Look, delay: Delay, id: u16) -> Result<Sender, String> {
        let plan = Plan::of(modem, delay).ok_or_else(|| format!("{modem} is not for live video"))?;
        let (width, height, fps) = shape(w, h, plan.rate() * 8.0, look);
        let air = Shared::default();
        let sound = Sound::new(modem, &plan, id % NUMBERS)?;
        let (theirs, p) = (air.clone(), plan.clone());
        let worker = std::thread::Builder::new().name("live".into()).spawn(move || build(&theirs, &p, sound)).map_err(|e| e.to_string())?;
        Ok(Sender { plan, width, height, fps, air, coder: Mutex::new(None), worker: Some(worker) })
    }

    pub fn plan(&self) -> &Plan { &self.plan }

    /// What an encoder is told: bits a second, a key frame each so many frames.
    pub fn orders(&self) -> (f64, usize) {
        let heads = (FRAME_HEAD as u32 * self.fps) as f64 + KEY_HEAD as f64 / self.plan.key_s;
        ((self.plan.rate() * SHARE - heads) * 8.0, (self.plan.key_s * self.fps as f64).round() as usize)
    }

    /// The number for the next frame, asked `fps` times a second; None: leave it out, too much waits already.
    pub fn number(&self) -> Option<u16> {
        let mut a = locked(&self.air);
        let n = a.next;
        a.next = n.wrapping_add(1);
        let most = self.plan.rate() * self.plan.reserve_s();
        if a.row.len() as f64 > most { a.dropped += 1; return None; }
        Some(n)
    }

    /// The next frame, RGB of `width` x `height`; they come `fps` a second.
    pub fn push(&self, rgb: &[u8]) -> Result<(), String> {
        let Some(n) = self.number() else { return Ok(()) };
        let x: Yuv = yuv(rgb, self.width, self.height)?;
        let mut c = self.coder.lock().unwrap_or_else(|e| e.into_inner());
        if c.is_none() {
            let (bits, keys) = self.orders();
            *c = Some(OnePass::new(self.width, self.height, self.fps, bits, keys)?);
        }
        for f in c.as_mut().unwrap().push(n, &x)? { self.put(f)?; }
        Ok(())
    }

    /// A frame already coded: AV1, its number from [`Self::number`].
    pub fn put(&self, (n, key, data): Coded) -> Result<(), String> {
        let bytes = frame_bytes(n, key, self.width as u16, self.height as u16, self.fps as u8, self.plan.reserve_s(), &data).ok_or("a frame over 64 kB")?;
        let mut a = locked(&self.air);
        if a.ended { return Ok(()); }
        let at = a.gone + a.row.len() as u64;
        a.begins.push_back(at);
        a.row.extend(bytes);
        a.enough |= (n as f64 + 1.0) / self.fps as f64 >= self.plan.block_s;
        self.air.1.notify_all();
        Ok(())
    }

    /// No more frames: what there is goes out, then [`Self::read`] gives nothing.
    pub fn finish(&self) -> Result<(), String> {
        let rest = match self.coder.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { Some(c) => c.finish()?, None => vec![] };
        for f in rest { self.put(f)?; }
        locked(&self.air).ended = true;
        self.air.1.notify_all();
        Ok(())
    }

    /// Blocks made into sound, frames left out.
    pub fn counts(&self) -> (usize, usize) { let a = locked(&self.air); (a.sent, a.dropped) }

    /// The next `n` samples; silence before the first block and where none is ready. Empty: the end.
    pub fn read(&self, n: usize) -> Vec<f32> {
        let mut a = locked(&self.air);
        a.asks = n;
        self.air.1.notify_all();
        let until = std::time::Instant::now() + WAIT;
        while a.begun && !a.over && a.sound.len() < n {
            let Some(left) = until.checked_duration_since(std::time::Instant::now()) else { break };
            a = self.air.1.wait_timeout(a, left).map_or_else(|e| e.into_inner().0, |x| x.0);
        }
        if a.over && a.sound.is_empty() { return vec![]; }
        let have = n.min(a.sound.len());
        let mut out: Vec<f32> = a.sound.drain(..have).collect();
        out.resize(n, 0.0);
        self.air.1.notify_all();
        out
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        locked(&self.air).closed = true;
        self.air.1.notify_all();
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}

/// The sender's own thread: a block each time the sound runs short.
fn build(air: &Shared, plan: &Plan, mut sound: Sound) {
    let mut took = 0.0f64;
    loop {
        let block = {
            let mut a = locked(air);
            loop {
                if a.closed { return; }
                if a.ended && a.row.is_empty() { a.over = true; air.1.notify_all(); return; }
                let due = a.sound.len() < a.asks + ((2.0 * took).clamp(AHEAD_S.0, AHEAD_S.1) * SR) as usize && (a.begun || a.ended);
                if due || !a.begun && (a.enough || a.row.len() >= plan.room()) { break; }
                a = air.1.wait(a).unwrap_or_else(|e| e.into_inner());
            }
            a.begun = true;
            let take = plan.room().min(a.row.len());
            let row: Vec<u8> = a.row.drain(..take).collect();
            let from = a.gone;
            a.gone += take as u64;
            let mut first = NO_FRAME;
            while let Some(&b) = a.begins.front().filter(|&&b| b < from + take as u64) {
                if first == NO_FRAME { first = (b - from) as u16; }
                a.begins.pop_front();
            }
            (first, row)
        };
        let t0 = std::time::Instant::now();
        let x = sound.block(block.0, &block.1);
        took = t0.elapsed().as_secs_f64().max(0.9 * took);
        let mut a = locked(air);
        a.sound.extend(x);
        a.sent += 1;
        air.1.notify_all();
    }
}

/// Blocks into sound, a start and a header before each `plan.blocks` of them.
struct Sound {
    params: TxParams,
    modem: RxModem,
    plan: Plan,
    id: u16,
    /// the piece, the block in it, the block of all
    piece: u16,
    at: usize,
    number: u16,
    pilot_hz: Option<f64>,
    /// samples made
    made: u64,
}

impl Sound {
    fn new(modem: &str, plan: &Plan, id: u16) -> Result<Sound, String> {
        let params = params(modem, Some(plan.depth)).ok_or("an unknown modem")?;
        let m = RxModem::by_name(modem).ok_or("an unknown modem")?;
        let pilot_hz = if crate::rx_status::has_pilot(modem) { crate::tx_stream::notch_hz(&m) } else { None };
        let s = Sound { params, modem: m, plan: plan.clone(), id, piece: 0, at: 0, number: 0, pilot_hz, made: 0 };
        header::modulate(&s.header(), Kind::Short)?;    // (all it can refuse is the same in every one)
        Ok(s)
    }

    fn image_id(&self) -> u16 { piece_id(self.id, self.piece) }

    fn header(&self) -> Header {
        let n = self.plan.blocks;
        Header {
            modem: self.params.modem.clone(), fec: self.params.fec.clone(), depth: self.plan.depth as u8, n_blocks: n as u8, first_block: 0,
            image_id: self.image_id(), layout: Layout { mode: LAYOUT_LIVE, width: self.piece + 1, height: self.id + 1, cols: 1, rows: n as u8 },
            total_blocks: n as u16, postamble: false, round: header::round_of(0), rv: self.params.rv,
            carried: Carried { codec: CODEC_FILE, first: 0, rest: (n * self.plan.bytes) as u32 }, link: None,
        }
    }

    fn block(&mut self, first: u16, row: &[u8]) -> Vec<f32> {
        let mut x = vec![];
        if self.at == 0 {
            x.extend(signals::start_mark());
            x.extend(header::modulate(&self.header(), Kind::Short).expect("checked in new"));
        }
        let b = block_bytes(self.number, first, row, self.plan.bytes);
        let RxModem::Ofdm(m) = &self.modem else { unreachable!("params: OFDM only") };
        x.extend(m.modulate_block(&tx::object_block(&self.params, m, &b, self.at as u8, CODEC_FILE, self.image_id())));
        self.number = self.number.wrapping_add(1);
        self.at += 1;
        if self.at == self.plan.blocks { (self.at, self.piece) = (0, (self.piece + 1) % NUMBERS); }
        let from = self.made;
        self.made += x.len() as u64;
        x.iter().enumerate().map(|(i, v)| {
            // (without a gap from block to block; its first 20 ms rise)
            let n = from + i as u64;
            let tone = self.pilot_hz.map_or(0.0, |hz| (std::f64::consts::TAU * (hz * n as f64 / SR).fract()).cos() * signals::PILOT_AMPLITUDE * (n as f64 / 960.0).min(1.0));
            ((v + tone) * AMPLITUDE) as f32
        }).collect()
    }
}

/// A piece's image_id: no sum over its bytes, which are not there yet when its header goes out.
fn piece_id(stream: u16, piece: u16) -> u16 { crate::packet::make_image_id(&[&stream.to_le_bytes(), &piece.to_le_bytes()]) }

// ------------------------------------------------------------------ the receiver

/// The header of the piece after `h`'s: all of it is known before it comes. A stream does not change while it is on air.
pub fn next_header(h: &Header) -> Header {
    let (stream, piece) = (h.layout.height.wrapping_sub(1), h.layout.width % NUMBERS);
    Header { image_id: piece_id(stream, piece), layout: Layout { width: piece + 1, ..h.layout }, ..h.clone() }
}

/// The most bytes and frames kept for a player that is behind (a recording is read faster than it is shown).
const MOST_KEPT: (usize, usize) = (4 << 20, 4000);

/// A frame on its way to the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// counted from the first one heard (0), the missing ones too
    pub number: u64,
    pub key: bool,
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    pub data: Vec<u8>,
}

/// The blocks of one stream as they come.
#[derive(Default)]
pub struct Watch {
    /// the stream's number on air
    pub id: Option<u16>,
    last: Option<u16>,
    /// the row of bytes without a hole so far: a frame's beginning
    row: Vec<u8>,
    /// the row goes on in the next block
    whole: bool,
    /// the last frame's number on air and counted; None: no key frame since the last hole
    frame: Option<(u16, u64)>,
    counted: Option<(u16, u64)>,
    pub blocks: usize,
    /// blocks not heard
    pub lost: usize,
    pub head: Option<(usize, usize, u32)>,
    /// how much later than the promptest frame one may come, s (as its sender says)
    pub reserve_s: f64,
    kept: VecDeque<Shot>,
    bytes: usize,
}

impl Watch {
    /// A block came. true: another stream begins.
    pub fn add(&mut self, l: &Layout, data: &[u8]) -> bool {
        let id = l.height.wrapping_sub(1);
        let new = self.id != Some(id);
        if new { *self = Watch { id: Some(id), ..Watch::default() }; }
        let Some((head, row)) = data.split_at_checked(BLOCK_HEAD) else { return new };
        let (number, first) = (u16::from_le_bytes([head[0], head[1]]), u16::from_le_bytes([head[2], head[3]]));
        let step = self.last.map_or(1, |l| number.wrapping_sub(l));
        // (the same again, or one from before)
        if step == 0 || step >= 1 << 15 { return new; }
        self.last = Some(number);
        self.blocks += 1;
        self.lost += step as usize - 1;
        if step > 1 { self.hole(); }
        let from = if self.whole { 0 } else { first as usize };
        // (nothing begins in it: it goes on with a frame whose beginning is lost)
        let Some(row) = row.get(from..) else { return new };
        self.whole = true;
        self.row.extend_from_slice(row);
        if self.frames().is_none() { self.hole(); }
        new
    }

    fn hole(&mut self) {
        self.row.clear();
        self.whole = false;
        self.frame = None;
    }

    /// The whole frames out of the row; None: it is none of ours.
    fn frames(&mut self) -> Option<()> {
        let mut at = 0;
        while let Some(&kind) = self.row.get(at) {
            let r = &self.row[at..];
            let head = match kind {
                // (the rest of the block is nothing)
                REST => { at = self.row.len(); break; }
                FRAME => FRAME_HEAD,
                KEY => KEY_HEAD,
                _ => return None,
            };
            if r.len() < head { break; }
            let u16_at = |i: usize| u16::from_le_bytes([r[i], r[i + 1]]);
            let Some(data) = r.get(head..head + u16_at(1) as usize) else { break };
            let (n, seen) = if kind == KEY {
                let (w, h, fps) = (u16_at(5) as usize, u16_at(7) as usize, r[9] as u32);
                if w == 0 || h == 0 || w * h > MAX_PIXELS || !(1..=60).contains(&fps) { return None; }
                (self.head, self.reserve_s) = (Some((w, h, fps)), r[10] as f64 / 10.0);
                (u16_at(3), self.counted)
            } else {
                // (without a key frame it shows nothing)
                let Some((last, count)) = self.frame else { at += head + data.len(); continue };
                (last.wrapping_add(r[3].wrapping_sub(last as u8) as u16), Some((last, count)))
            };
            let count = seen.map_or(0, |(last, c)| c + n.wrapping_sub(last) as u64);
            (self.frame, self.counted) = (Some((n, count)), Some((n, count)));
            let (width, height, fps) = self.head?;
            self.bytes += data.len();
            self.kept.push_back(Shot { number: count, key: kind == KEY, width, height, fps, data: data.to_vec() });
            at += head + data.len();
        }
        self.row.drain(..at);
        // (what is shown next must begin with a key frame)
        while self.bytes > MOST_KEPT.0 || self.kept.len() > MOST_KEPT.1 {
            loop {
                let Some(x) = self.kept.pop_front() else { break };
                self.bytes -= x.data.len();
                if self.kept.front().is_none_or(|n| n.key) { break; }
            }
        }
        Some(())
    }

    /// Seconds waiting to be shown.
    pub fn waiting_s(&self) -> f64 { self.head.map_or(0.0, |h| self.kept.len() as f64 / h.2 as f64) }

    fn next_shot(&mut self) -> Option<Shot> {
        let x = self.kept.pop_front()?;
        self.bytes -= x.data.len();
        Some(x)
    }
}

/// Decodes what a [`Watch`] keeps, frame after frame; apart from it, for a frame takes a while.
#[derive(Default)]
pub struct Shower {
    decoder: Option<crate::av1::Decoder>,
}

impl Shower {
    /// The next frame. `take`: the next one kept ([`Watch`]).
    pub fn next(&mut self, mut take: impl FnMut() -> Option<Shot>) -> Option<Frame> {
        loop {
            let s = take()?;
            if s.key { self.decoder = crate::av1::Decoder::new(MAX_PIXELS); }
            let Some(d) = self.decoder.as_mut() else { continue };
            match d.push(&s.data).filter(|x| (x.width, x.height) == (s.width, s.height)) {
                Some(planes) => return Some(Frame { at_s: s.number as f64 / s.fps as f64, planes }),
                // (no picture: the rest needs it)
                None => self.decoder = None,
            }
        }
    }
}

impl crate::rx::Locked<Watch> {
    pub fn next_shot(&self) -> Option<Shot> { self.lock().next_shot() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Channel, ChannelParams};
    use crate::rx::Event;
    use crate::stream::{StreamEvent, StreamReceiver};

    /// A square that moves over a field; its place tells the frame.
    fn picture(w: usize, h: usize, n: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| {
            let (r, c) = (i / w, i % w);
            if (h / 3..2 * h / 3).contains(&r) && (n % (w - 16)..n % (w - 16) + 16).contains(&c) { [230, 60, 40] } else { [70 + (c / 4) as u8, 90, 120] }
        }).collect()
    }

    fn sender(modem: &str, delay: Delay) -> Sender { Sender::new(modem, 640, 360, Look::Usual, delay, 77).unwrap() }

    /// `seconds` of the stream as a sound card takes it: a frame, then the sound of its time. The sound, when each frame was
    /// taken (samples), the sender.
    fn stream(modem: &str, delay: Delay, seconds: f64) -> (Vec<f64>, Sender) { film(sender(modem, delay), seconds) }

    fn film(s: Sender, seconds: f64) -> (Vec<f64>, Sender) {
        let (mut x, n) = (vec![], (seconds * s.fps as f64) as usize);
        for i in 0..n {
            s.push(&picture(s.width, s.height, i)).unwrap();
            let to = ((i + 1) as f64 / s.fps as f64 * SR) as usize;
            x.extend(s.read(to - x.len()).iter().map(|&v| v as f64));
        }
        s.finish().unwrap();
        loop {
            let y = s.read(4800);
            if y.is_empty() { return (x, s); }
            x.extend(y.iter().map(|&v| v as f64));
        }
    }

    /// What is seen of `x`: each frame's number and how long after it was filmed it came (s), and the watch.
    fn seen(x: &[f64], from_s: f64) -> (Vec<(usize, f64)>, Watch) {
        let mut rx = StreamReceiver::new(true, false, None);
        rx.set_wait(true);
        let (mut w, mut now, mut d, mut out) = (Watch::default(), None, Shower::default(), vec![]);
        let mut first = None;
        for (i, c) in x.chunks(4800).chain([&vec![0.0; 96_000][..]]).enumerate() {
            rx.feed(c);
            rx.settle();
            for e in rx.take_events() {
                match e {
                    StreamEvent::Rx(Event::Layout(l)) => { assert_eq!(l.mode, LAYOUT_LIVE); now = Some(l); }
                    StreamEvent::Rx(Event::Object { data, .. }) => { w.add(&now.unwrap(), &data); }
                    StreamEvent::Rx(Event::Memory { .. } | Event::Repeat { .. }) => panic!("a live piece was kept: {e:?}"),
                    _ => {}
                }
            }
            while let Some(f) = d.next(|| w.next_shot()) {
                let fps = w.head.unwrap().2 as f64;
                let a = f.planes.to_rgb();
                let off = |n: usize| a.iter().zip(&picture(f.planes.width, f.planes.height, n)).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
                // (which one the first is: the picture tells)
                let first = *first.get_or_insert_with(|| (0..150).min_by(|&p, &q| off(p).total_cmp(&off(q))).unwrap());
                let n = first + (f.at_s * fps).round() as usize;
                let off = off(n);
                assert!(off < 100.0, "frame {n}: {off:.0}");
                out.push((n, from_s + (i + 1) as f64 * 0.1 - n as f64 / fps));
            }
        }
        (out, w)
    }

    #[test]
    fn plans() {
        for (modem, delay, block, least) in [("air-qpsk", Delay::Short, 0.95, 8e3), ("air-qpsk", Delay::Long, 2.3, 9e3), ("air-16qam", Delay::Short, 0.95, 20e3), ("air-16qam", Delay::Usual, 1.3, 21e3),
                                             ("air-4096qam", Delay::Short, 0.95, 55e3), ("extreme-4096qam", Delay::Short, 0.95, 100e3)] {
            let p = Plan::of(modem, delay).unwrap();
            println!("{modem} {delay:?}: {p:?}, {:.1} kbit/s, {:.1} s", p.rate() * 8e-3, p.delay_s());
            assert!(p.block_s <= block && p.rate() * 8.0 >= least, "{modem}: {p:?}, {:.0} bit/s", p.rate() * 8.0);
        }
        // (a modem is for all three delays or for none: the app greys it by the one chosen now)
        for m in header::MODEM_IDS.iter().flatten() {
            let fits = [Delay::Short, Delay::Usual, Delay::Long].map(|d| Plan::of(m, d).is_some());
            assert!(fits.iter().all(|f| *f == fits[0]), "{m}: {fits:?}");
            if fits[0] { print!("{m} "); }
        }
        println!();
        for m in ["narrow-64qam", "room-16qam", "ultra-16qam", "air-bpsk", "fsk64", "air-analog", "nothing"] { assert_eq!(Plan::of(m, Delay::Long), None, "{m}"); }
    }

    /// Every frame, through noise and a clock error, in time.
    #[test]
    fn a_camera_is_seen_as_it_films() {
        for (modem, delay, snr) in [("air-16qam", Delay::Short, 32.0), ("air-qpsk", Delay::Usual, 25.0), ("extreme-4096qam", Delay::Usual, 60.0)] {
            let (x, s) = stream(modem, delay, 12.0);
            let power = crate::channel::active_power(&x);
            let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power, clock_ppm: 30.0, ..Default::default() }, &x);
            let (got, w) = seen(&y, 0.0);
            let n = 12 * s.fps as usize;
            let (sent, dropped) = s.counts();
            let mut all: Vec<f64> = got.iter().map(|g| g.1).collect();
            all.sort_by(f64::total_cmp);
            let late = all[all.len() - 1];
            // (a player as LiveModel.kt: it holds the reserve after the promptest frame that came before it shows the first)
            let mut hold = f64::MAX;
            for g in &got {
                if g.0 as f64 / s.fps as f64 + g.1 > got[0].0 as f64 / s.fps as f64 + hold { break; }
                hold = hold.min(g.1 + w.reserve_s);
            }
            println!("  the player's delay {hold:.2} s, {} frames later than it", all.iter().filter(|l| **l > hold).count());
            assert!((w.reserve_s - s.plan.reserve_s()).abs() < 0.06 && late <= hold && (hold - s.plan.delay_s()).abs() < 0.5, "{modem}: {late:.2} of {hold:.2}");
            println!("{modem} {delay:?}: {} of {n} frames, {dropped} left out, {sent} blocks, half within {:.2} s, the latest {late:.2} s, said {:.2}", got.len(), all[all.len() / 2], s.plan.delay_s());
            assert_eq!((got.len() + dropped, w.lost, w.blocks, w.id), (n, 0, sent, Some(77)), "{modem}");
            assert!(dropped * 20 <= n && late < s.plan.delay_s() + 0.8, "{modem}: {dropped} left out, {late:.2} s");
        }
    }

    /// Joined in the first piece: from the second one's start on; a block lost in the third: from the next key frame.
    #[test]
    fn joined_late_and_with_a_block_lost() {
        let (mut x, s) = stream("air-16qam", Delay::Short, 14.0);
        let begin = x.iter().position(|v| v.abs() > 1e-3).unwrap();
        let (p, sync) = (&s.plan, sync_samples(Kind::Short) as usize);
        let block = (p.block_s * SR).round() as usize;
        let third = begin + 2 * (sync + p.blocks * block);
        x[third + sync + block..third + sync + 2 * block].fill(0.0);
        let from = begin + sync + block / 2;
        let (got, w) = seen(&x[from..], from as f64 / SR);
        assert_eq!(w.lost, 1);
        let (keys, last) = (s.orders().1, 14 * s.fps as usize - 1);
        let gaps: Vec<(usize, usize)> = got.windows(2).filter(|g| g[1].0 != g[0].0 + 1).map(|g| (g[0].0, g[1].0)).collect();
        println!("from {} to {}, a gap {gaps:?}, a key frame each {keys}", got[0].0, got.last().unwrap().0);
        // (from a key frame of the second piece; the gap ends with a key frame, a block's frames and a stretch at most are gone)
        assert!(got[0].0 % keys == 0 && got[0].0 <= (2.0 * PIECE_S * s.fps as f64) as usize && got.last().unwrap().0 == last);
        assert!(gaps.len() == 1 && gaps[0].1 % keys == 0 && gaps[0].1 - gaps[0].0 <= 2 * keys + 1, "{gaps:?}");
    }

    /// The third piece's start is not heard, nor the fourth's: they are known from the second. The stream ends in the middle of a
    /// piece: what follows is heard.
    #[test]
    fn a_start_not_heard_costs_nothing() {
        let (mut x, s) = stream("air-16qam", Delay::Usual, 18.0);
        let begin = x.iter().position(|v| v.abs() > 1e-3).unwrap();
        let (p, sync) = (&s.plan, sync_samples(Kind::Short) as usize);
        let piece = sync + p.blocks * (p.block_s * SR).round() as usize;
        let mut r = crate::channel::Rng::new(5);
        for k in [2, 3] { x[begin + k * piece..][..sync].iter_mut().for_each(|v| *v = ((r.next_u64() >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.3); }
        let (got, w) = seen(&x, 0.0);
        assert_eq!((got.len() + s.counts().1, w.lost, w.blocks), (18 * s.fps as usize, 0, s.counts().0));
        // cut in its fourth piece, another stream 0.3 s later
        x.truncate(begin + 3 * piece + sync + (1.5 * p.block_s * SR) as usize);
        x.extend(vec![0.0; 14_400]);
        let (y, t) = film(Sender::new("air-qpsk", 640, 360, Look::Usual, Delay::Usual, 78).unwrap(), 6.0);
        x.extend(&y);
        let mut rx = StreamReceiver::new(true, false, None);
        rx.set_wait(true);
        x.chunks(4800).chain([&vec![0.0; 96_000][..]]).for_each(|c| { rx.feed(c); rx.settle(); });
        let (mut now, mut w) = (None, Watch::default());
        for e in rx.take_events() {
            match e {
                StreamEvent::Rx(Event::Layout(l)) => now = Some(l),
                StreamEvent::Rx(Event::Object { data, .. }) => { w.add(&now.unwrap(), &data); }
                _ => {}
            }
        }
        assert_eq!((w.blocks, w.lost), (t.counts().0, 0));
    }

    /// Any bytes: no panic, no frame without a key frame, nothing kept without a bound.
    #[test]
    fn a_block_from_the_air_is_checked() {
        let mut r = crate::channel::Rng::new(3);
        let l = Layout { mode: LAYOUT_LIVE, width: 1, height: 1, cols: 1, rows: 1 };
        let mut w = Watch::default();
        for n in 0..4000u32 {
            let mut d: Vec<u8> = (0..r.next_u64() % 300).map(|_| r.next_u64() as u8 % if n % 2 == 0 { 255 } else { 3 }).collect();
            if d.len() >= 4 { d[..2].copy_from_slice(&(n as u16).to_le_bytes()); d[2..4].copy_from_slice(&((r.next_u64() % 20) as u16).to_le_bytes()); }
            w.add(&l, &d);
            assert!(w.row.len() <= KEY_HEAD + 0xFFFF + 300 && w.kept.len() <= MOST_KEPT.1 && w.kept.iter().map(|k| k.data.len()).sum::<usize>() == w.bytes);
            if n % 5 == 0 { w.next_shot(); }
        }
    }

    /// More comes than can be sent: frames are left out, the row does not grow; and a sender that is dropped ends its thread.
    #[test]
    fn too_much_is_left_out() {
        let s = sender("air-qpsk", Delay::Short);
        for _ in 0..400 {
            if let Some(n) = s.number() { s.put((n, false, vec![1; 900])).unwrap(); }
            s.read(480);
        }
        let most = s.plan.rate() * (s.plan.block_s + s.plan.key_s);
        assert!(s.counts().1 > 300 && (locked(&s.air).row.len() as f64) < most + 1000.0, "{:?}", s.counts());
        s.finish().unwrap();
        let t = std::time::Instant::now();
        while !s.read(4800).is_empty() { std::thread::sleep(std::time::Duration::from_millis(1)); assert!(t.elapsed().as_secs() < 60); }
    }
}
