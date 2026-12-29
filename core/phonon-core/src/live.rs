//! Live video (PROTOCOL 10.5, DECISIONS E16): a camera's frames sent as they come. The film is cut into pieces of ~2 s (~4 at
//! a low rate), each a small transmission of its own: its start, one header, its blocks, nothing after. So one can join at any
//! piece, a lost one costs its own seconds only, and nobody needs to know how long it will be.
//!
//! [`Sender`]: frames in, sound out, without a pause; a phone that is too slow leaves pieces out, the delay does not grow.
//! [`Watch`]: the pieces that came, their frames in order.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::header::Layout;
use crate::packet::CODEC_FILE;
use crate::picture::LAYOUT_LIVE;
use crate::receiver::sync_samples;
use crate::tx::TxParams;
use crate::tx_stream::TxStream;
use crate::video::{shape, stretch, yuv, Frame, Look, Yuv, FRAME_HEAD, MAX_PIXELS};

const SR: f64 = 48000.0;
/// A stream's number and a piece's: 13 bits each, from 0 (the header's width - 1 and height - 1).
pub const NUMBERS: u16 = 1 << 13;
/// width, height (u16), frames a second, frames (u8); then every frame's length (u16). All little-endian.
const HEAD: usize = 6;
/// Slower than this (bytes a second) a picture says nothing.
const LEAST_RATE: f64 = 300.0;
/// From here on pieces of about 2 s; under it a key frame that often would take it all.
const FAST_RATE: f64 = 2000.0;
/// A piece's length: the one whose blocks carry the most.
const FAST_S: (f64, f64) = (1.3, 3.0);
const SLOW_S: (f64, f64) = (3.2, 4.8);
/// The packets sent for each 10 that are needed: nobody can ask for a lost one again.
const SPARE: f64 = 0.1;

/// How a modem carries the pieces.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// a full piece on air, and a little: two sound cards' clocks, and the camera's
    pub seconds: f64,
    pub depth: usize,
    pub blocks: usize,
    /// the bytes a piece holds
    pub bytes: usize,
}

impl Plan {
    /// None: an unknown modem, or one too slow.
    pub fn of(modem: &str) -> Option<Plan> {
        let p = params(modem, None)?;
        let sync = sync_samples(p.header_kind());
        let all: Vec<Plan> = crate::header::depths(&p.modem).iter().map(|&d| TxParams { depth: d as usize, ..p.clone() }).filter(|q| q.deep_enough())
            .flat_map(|q| {
                let one = q.block_samples() as i64;
                (1..=q.blocks_per_segment() as i64).map_while(move |n| {
                    let seconds = (sync + n * one) as f64 / SR * 1.002;
                    let packets = n as f64 * q.depth as f64;
                    let source = packets - (packets * SPARE / (1.0 + SPARE)).ceil();
                    (seconds <= SLOW_S.1).then(|| Plan { seconds, depth: q.depth, blocks: n as usize, bytes: source as usize * q.symbol_size() })
                })
            }).collect();
        [(FAST_S, FAST_RATE), (SLOW_S, LEAST_RATE)].iter().find_map(|((from, to), least)| {
            all.iter().filter(|x| (*from..=*to).contains(&x.seconds)).max_by(|a, b| a.rate().total_cmp(&b.rate())).filter(|x| x.rate() >= *least).cloned()
        })
    }

    pub fn rate(&self) -> f64 { self.bytes as f64 / self.seconds }
}

fn params(modem: &str, depth: Option<usize>) -> Option<TxParams> {
    if crate::mfsk::is_mfsk(modem) || crate::analog::is_analog(modem) { return None; }
    let mut p = TxParams::new(modem, None, depth, Some(0.0))?;
    (p.live, p.auto_depth) = (true, false);
    Some(p)
}

/// A piece's bytes (PROTOCOL 10.5): the frames that fit into `most`.
pub fn pack(frames: &[&[u8]], w: usize, h: usize, fps: u32, most: usize) -> Vec<u8> {
    let (mut n, mut size) = (0, HEAD);
    while n < frames.len().min(255) && frames[n].len() <= u16::MAX as usize && size + 2 + frames[n].len() <= most {
        size += 2 + frames[n].len();
        n += 1;
    }
    let mut out = Vec::with_capacity(size);
    out.extend((w as u16).to_le_bytes());
    out.extend((h as u16).to_le_bytes());
    out.extend([fps as u8, n as u8]);
    frames[..n].iter().for_each(|f| out.extend((f.len() as u16).to_le_bytes()));
    frames[..n].iter().for_each(|f| out.extend_from_slice(f));
    out
}

/// What a piece says (from the air: every number is checked), as far as its bytes go.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    /// how many frames it was sent with
    pub sent: usize,
    pub frames: Vec<Vec<u8>>,
}

impl Piece {
    /// `b`: the piece, or its first bytes.
    pub fn read(b: &[u8]) -> Option<Piece> {
        let head = b.get(..HEAD)?;
        let (width, height) = (u16::from_le_bytes([head[0], head[1]]) as usize, u16::from_le_bytes([head[2], head[3]]) as usize);
        let (fps, sent) = (head[4] as u32, head[5] as usize);
        if width == 0 || height == 0 || width * height > MAX_PIXELS || !(1..=60).contains(&fps) || sent == 0 { return None; }
        let sizes: Vec<usize> = b.get(HEAD..HEAD + 2 * sent)?.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as usize).collect();
        let (mut at, mut frames) = (HEAD + 2 * sent, vec![]);
        for n in sizes {
            let Some(f) = b.get(at..at + n) else { break };
            frames.push(f.to_vec());
            at += n;
        }
        Some(Piece { width, height, fps, sent, frames })
    }

    pub fn seconds(&self) -> f64 { self.sent as f64 / self.fps as f64 }
}

// ------------------------------------------------------------------ the sender

type Work = std::thread::JoinHandle<Result<(Vec<f32>, i32, f64), String>>;

pub struct Sender {
    plan: Plan,
    modem: String,
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    /// frames in a piece
    pub frames: usize,
    id: u16,
    /// the piece being filled: its number and frames
    number: u16,
    now: Vec<Yuv>,
    /// the full one that waits for the encoder
    waiting: Option<(u16, Vec<Yuv>)>,
    work: Option<Work>,
    /// sound to be played, and how much of the first is played
    ready: VecDeque<Vec<f32>>,
    at: usize,
    lead: Option<f64>,
    q: i32,
    /// added to the encoder's preset: this device is slow
    faster: u8,
    ended: bool,
    /// pieces given as sound, and left out
    pub sent: usize,
    pub dropped: usize,
}

/// The most pieces of sound that wait: more is delay.
const MOST_READY: usize = 2;

impl Sender {
    /// `w` x `h`: the camera's picture; `id`: the stream's number (any; another for each stream); `lead_in_s`: a tone first, for
    /// a radio's VOX.
    pub fn new(modem: &str, w: usize, h: usize, look: Look, id: u16, lead_in_s: f64) -> Result<Sender, String> {
        let plan = Plan::of(modem).ok_or_else(|| format!("{modem} is too slow for live video"))?;
        let (width, height, fps) = shape(w, h, plan.rate() * 8.0, look);
        let frames = ((plan.seconds * fps as f64).ceil() as usize).min(255);
        Ok(Sender { frames, plan, modem: modem.into(), width, height, fps, id: id % NUMBERS, number: 0, now: vec![], waiting: None, work: None,
                    ready: VecDeque::new(), at: 0, lead: Some(lead_in_s), q: 130, faster: 0, ended: false, sent: 0, dropped: 0 })
    }

    pub fn plan(&self) -> &Plan { &self.plan }

    /// A frame of `width` x `height` for [`Self::push`] (made without the sender: it takes a while).
    pub fn frame(rgb: &[u8], w: usize, h: usize) -> Result<Yuv, String> { yuv(rgb, w, h) }

    /// The next frame; they come `fps` a second.
    pub fn push(&mut self, f: Yuv) -> Result<(), String> {
        if f[0].len() != self.width * self.height { return Err("the frame's size does not match".into()); }
        if self.ended { return Ok(()); }
        self.now.push(f);
        if self.now.len() >= self.frames { self.full(); }
        self.poll()
    }

    /// No more frames: what there is goes out, then [`Self::read`] gives nothing.
    pub fn finish(&mut self) {
        if !self.ended && !self.now.is_empty() { self.full(); }
        self.ended = true;
    }

    fn full(&mut self) {
        let x = (self.number, std::mem::take(&mut self.now));
        self.number = (self.number + 1) % NUMBERS;
        // (the older one goes: the newer is nearer to now)
        if self.waiting.replace(x).is_some() { self.dropped += 1; }
    }

    fn poll(&mut self) -> Result<(), String> {
        if self.work.as_ref().is_some_and(|w| w.is_finished()) {
            let (sound, q, took) = self.work.take().unwrap().join().map_err(|_| "the video encoder failed".to_string())??;
            // (near the piece's own length the next one would come late)
            if took > 0.7 * self.plan.seconds { self.faster = (self.faster + 1).min(3); }
            self.q = q;
            self.ready.push_back(sound);
        }
        if self.work.is_none() && self.ready.len() < MOST_READY {
            if let Some((number, frames)) = self.waiting.take() {
                let (plan, modem, w, h, fps, id, q, faster) = (self.plan.clone(), self.modem.clone(), self.width, self.height, self.fps, self.id, self.q, self.faster);
                let lead = self.lead.take();
                let job = move || {
                    let t0 = Instant::now();
                    let (piece, q) = encode(&frames, w, h, fps, &plan, q, faster)?;
                    let x = sound(&piece, &modem, &plan, id, number, lead)?;
                    Ok((x, q, t0.elapsed().as_secs_f64()))
                };
                self.work = Some(std::thread::Builder::new().name("live".into()).spawn(job).map_err(|e| e.to_string())?);
            }
        }
        Ok(())
    }

    /// The next `n` samples; silence where no piece is ready. Empty: the end.
    pub fn read(&mut self, n: usize) -> Result<Vec<f32>, String> {
        self.poll()?;
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            let Some(x) = self.ready.front() else { break };
            let to = x.len().min(self.at + n - out.len());
            out.extend_from_slice(&x[self.at..to]);
            self.at = to;
            if to == x.len() {
                self.ready.pop_front();
                self.at = 0;
                self.sent += 1;
            }
        }
        if out.is_empty() && self.ended && self.work.is_none() && self.waiting.is_none() { return Ok(out); }
        out.resize(n, 0.0);
        Ok(out)
    }
}

/// The frames as a piece of at most the plan's bytes, and their quantizer.
fn encode(frames: &[Yuv], w: usize, h: usize, fps: u32, plan: &Plan, q: i32, faster: u8) -> Result<(Vec<u8>, i32), String> {
    let most = plan.bytes.saturating_sub(HEAD + 2 * frames.len());
    let budget = Duration::from_secs_f64(0.5 * plan.seconds);
    // (`stretch` counts each frame with its IVF head)
    let (ivf, q) = stretch(frames, w, h, fps, 0, most + FRAME_HEAD * frames.len(), q, faster, Some(budget))?;
    let (mut at, mut parts) = (0, vec![]);
    while at + FRAME_HEAD <= ivf.len() {
        let n = u32::from_le_bytes(ivf[at..at + 4].try_into().unwrap()) as usize;
        parts.push(&ivf[at + FRAME_HEAD..at + FRAME_HEAD + n]);
        at += FRAME_HEAD + n;
    }
    let piece = pack(&parts, w, h, fps, plan.bytes);
    if piece[5] == 0 { return Err("the picture does not fit this modem".into()); }
    Ok((piece, q))
}

/// The piece's transmission; `lead`: it is the first, with silence and a tone of so many seconds before.
fn sound(piece: &[u8], modem: &str, plan: &Plan, id: u16, number: u16, lead: Option<f64>) -> Result<Vec<f32>, String> {
    let mut p = params(modem, Some(plan.depth)).ok_or("an unknown modem")?;
    p.lead_in_s = lead.unwrap_or(0.0);
    // the packets fill whole blocks: as many blocks as the piece and its spare packets need, no more
    let k = crate::packet::n_source(piece.len(), p.symbol_size());
    let blocks = ((k as f64 * (1.0 + SPARE)) / plan.depth as f64).ceil().min(plan.blocks as f64);
    p.repair_fraction = ((blocks * plan.depth as f64 - 0.5) / k as f64 - 1.0).max(0.0);
    let l = Layout { mode: LAYOUT_LIVE, width: number + 1, height: id + 1, cols: 1, rows: 1 };
    let mut s = TxStream::new(&[piece], &l, CODEC_FILE, &p, 0, 0.0).map_err(|e| e.to_string())?;
    let mut out = if lead.is_some() { vec![0.0; (crate::tx::LEAD_SILENCE_S * SR) as usize] } else { vec![] };
    loop {
        let x = s.read(1 << 14).map_err(|e| e.to_string())?;
        if x.is_empty() { return Ok(out); }
        out.extend(x.iter().map(|&v| v as f32));
    }
}

// ------------------------------------------------------------------ the receiver

/// The most pieces kept for a player that is behind (a recording is read faster than it is shown): ~2 MB.
const MOST_KEPT: usize = 64;

/// The pieces of one stream as they come.
#[derive(Default)]
pub struct Watch {
    /// the stream's number on air
    pub id: Option<u16>,
    last: Option<u16>,
    /// the first heard is 0; goes on past [`NUMBERS`]
    index: u64,
    pub pieces: usize,
    /// not heard at all, or not whole
    pub lost: usize,
    pub head: Option<(usize, usize, u32)>,
    kept: VecDeque<(u64, Piece)>,
}

impl Watch {
    /// A piece ended: `data`, its first bytes (all of them, or up to a hole). true: another stream begins.
    pub fn add(&mut self, l: &Layout, data: &[u8], whole: bool) -> bool {
        let (number, id) = (l.width - 1, l.height - 1);
        let new = self.id != Some(id);
        if new { *self = Watch { id: Some(id), ..Watch::default() }; }
        if let Some(last) = self.last {
            let step = (number + NUMBERS - last) % NUMBERS;
            // (0: the same again; far ahead: an old one, or another sender with this number)
            if step == 0 { return new; }
            self.index += step as u64;
            self.lost += step as usize - 1;
        }
        self.last = Some(number);
        if !whole { self.lost += 1; }
        if let Some(p) = Piece::read(data).filter(|p| !p.frames.is_empty()) {
            self.pieces += usize::from(whole);
            self.head = Some((p.width, p.height, p.fps));
            self.kept.push_back((self.index, p));
            if self.kept.len() > MOST_KEPT { self.kept.pop_front(); }
        }
        new
    }

    /// Seconds waiting to be shown.
    pub fn waiting_s(&self) -> f64 { self.kept.iter().map(|x| x.1.seconds()).sum() }

    fn next_piece(&mut self) -> Option<(u64, Piece)> { self.kept.pop_front() }
}

/// Decodes what a [`Watch`] keeps, frame after frame; apart from it, for a frame takes a while.
#[derive(Default)]
pub struct Shower {
    now: Option<(u64, Piece, usize, crate::av1::Decoder)>,
    /// a whole piece's seconds (the last one of a stream is shorter)
    seconds: f64,
}

impl Shower {
    /// The next frame; `at_s` counts from the first piece heard, lost ones too. `take`: the next piece ([`Watch`]).
    pub fn next(&mut self, mut take: impl FnMut() -> Option<(u64, Piece)>) -> Option<Frame> {
        loop {
            if self.now.is_none() {
                let (i, p) = take()?;
                self.seconds = self.seconds.max(p.seconds());
                self.now = Some((i, p, 0, crate::av1::Decoder::new(MAX_PIXELS)?));
            }
            let (i, p, n, d) = self.now.as_mut().unwrap();
            let shown = p.frames.get(*n).and_then(|f| d.push(f)).filter(|x| (x.width, x.height) == (p.width, p.height));
            match shown {
                Some(planes) => {
                    let at_s = *i as f64 * self.seconds + *n as f64 / p.fps as f64;
                    *n += 1;
                    return Some(Frame { at_s, planes });
                }
                // its end (or a frame that is no picture: the rest needs it)
                None => self.now = None,
            }
        }
    }
}

impl crate::rx::Locked<Watch> {
    pub fn next_piece(&self) -> Option<(u64, Piece)> { self.lock().next_piece() }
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

    /// `frames` of the stream as sound, read as they come, and the sender.
    fn stream(modem: &str, frames: usize) -> (Vec<f64>, Sender) {
        let (mut x, mut s) = (vec![], Sender::new(modem, 640, 360, Look::Usual, 77, 0.0).unwrap());
        for n in 0..frames {
            let f = Sender::frame(&picture(s.width, s.height, n), s.width, s.height).unwrap();
            // (frames come faster here than a camera's: the encoder is waited for)
            s.push(f).unwrap();
            if n + 1 == frames { s.finish(); }
            while s.work.is_some() || s.waiting.is_some() {
                s.poll().unwrap();
                while let Some(p) = s.ready.pop_front() { s.sent += 1; x.extend(p.iter().map(|&v| v as f64)); }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        (x, s)
    }

    /// What is seen of `x`: the frames' times, whether each looks as it was sent, and the watch.
    fn seen(x: &[f64], first: usize) -> (Vec<f64>, Watch) {
        let mut rx = StreamReceiver::new(true, false, None);
        rx.set_wait(true);
        let (mut w, mut now, mut d, mut times) = (Watch::default(), None, Shower::default(), vec![]);
        let mut done = false;
        for c in x.chunks(4800).chain([&vec![0.0; 96_000][..]]) {
            rx.feed(c);
            rx.settle();
            for e in rx.take_events() {
                match e {
                    StreamEvent::Rx(Event::Layout(l)) => { assert_eq!(l.mode, LAYOUT_LIVE); (now, done) = (Some(l), false); }
                    StreamEvent::Rx(Event::Object { data, .. }) => { w.add(&now.unwrap(), &data, true); done = true; }
                    StreamEvent::Done(r) => if !done { let part = r.result.and_then(|r| r.partial.get(&0).map(|p| p.0.clone())); w.add(&now.unwrap(), &part.unwrap_or_default(), false); },
                    StreamEvent::Rx(Event::Memory { .. } | Event::Repeat { .. }) => panic!("a live piece was kept: {e:?}"),
                    _ => {}
                }
            }
            while let Some(f) = d.next(|| w.next_piece()) {
                let (_, _, fps) = w.head.unwrap();
                let n = first + (f.at_s * fps as f64).round() as usize;
                let (a, b) = (f.planes.to_rgb(), picture(f.planes.width, f.planes.height, n));
                let off = a.iter().zip(&b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
                assert!(off < 100.0, "frame {n} at {:.2} s: {off:.0}", f.at_s);
                times.push(f.at_s);
            }
        }
        (times, w)
    }

    #[test]
    fn plans() {
        for (modem, from, to, least) in [("air-qpsk", 3.2, 4.8, 9e3), ("air-16qam", 1.3, 3.0, 21e3), ("air-1024qam", 1.3, 3.0, 55e3),
                                          ("extreme-4096qam", 1.3, 3.0, 140e3), ("narrow-64qam", 3.2, 4.8, 3.8e3)] {
            let p = Plan::of(modem).unwrap();
            assert!((from..=to).contains(&p.seconds) && p.rate() * 8.0 >= least, "{modem}: {p:?}, {:.0} bit/s", p.rate() * 8.0);
        }
        assert_eq!((Plan::of("narrow-bpsk"), Plan::of("fsk64"), Plan::of("air-analog"), Plan::of("nothing")), (None, None, None, None));
    }

    /// Every frame of every piece, through noise and a clock error; each piece takes no longer than its frames.
    #[test]
    fn a_camera_is_seen_as_it_films() {
        for (modem, snr) in [("air-16qam", 32.0), ("extreme-4096qam", 60.0), ("narrow-64qam", 30.0)] {
            let (fps, n) = { let s = Sender::new(modem, 640, 360, Look::Usual, 1, 0.0).unwrap(); (s.fps as usize, s.frames) };
            let frames = 3 * n + n / 2;
            let (x, s) = stream(modem, frames);
            assert_eq!((s.sent, s.dropped), (4, 0), "{modem}");
            assert!(x.len() as f64 / SR <= 4.0 * n as f64 / fps as f64 + 0.5, "{modem}: {:.2} s", x.len() as f64 / SR);
            let power = crate::channel::active_power(&x);
            let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power, clock_ppm: 30.0, ..Default::default() }, &x);
            let (times, w) = seen(&y, 0);
            assert_eq!(times.len(), frames, "{modem}: {} pieces, {} lost", w.pieces, w.lost);
            assert!(times.iter().enumerate().all(|(i, t)| (t * fps as f64 - i as f64).abs() < 1e-6), "{modem}");
            assert_eq!((w.pieces, w.lost, w.id), (4, 0, Some(77)), "{modem}");
        }
    }

    /// Joined in the middle of the second piece, with the fourth's start mark lost: the others are whole, the time goes on.
    #[test]
    fn joined_late_and_with_a_piece_lost() {
        let s = Sender::new("air-16qam", 640, 360, Look::Usual, 1, 0.0).unwrap();
        let n = s.frames;
        let (mut x, s) = stream("air-16qam", 5 * n);
        let lead = (crate::tx::LEAD_SILENCE_S * SR) as usize;
        let one = (x.len() - lead) / 5;
        x[lead + 3 * one - 200..lead + 3 * one + 3000].fill(0.0);
        let (times, w) = seen(&x[lead + one + one / 2..], 2 * n);
        let fps = s.fps as f64;
        assert_eq!(times, (0..n).chain(2 * n..3 * n).map(|i| i as f64 / fps).collect::<Vec<_>>());
        assert_eq!((w.pieces, w.lost), (2, 1));
    }

    /// A piece of any bytes, whole or cut: no panic, nothing beyond its own sizes.
    #[test]
    fn a_piece_from_the_air_is_checked() {
        let frames: Vec<Vec<u8>> = (1..9).map(|n| vec![n as u8; 40 * n]).collect();
        let refs: Vec<&[u8]> = frames.iter().map(|f| &f[..]).collect();
        let b = pack(&refs, 192, 108, 8, 1 << 20);
        let p = Piece::read(&b).unwrap();
        assert_eq!((p.width, p.height, p.fps, p.sent, &p.frames), (192, 108, 8, 8, &frames));
        assert_eq!((0..b.len()).filter_map(|n| Piece::read(&b[..n])).map(|p| p.frames.len()).max(), Some(7));
        assert_eq!(Piece::read(&pack(&refs, 192, 108, 8, 200)).unwrap().sent, 2);
        let mut r = crate::channel::Rng::new(3);
        for n in 0..2000 {
            let d: Vec<u8> = (0..n % 300).map(|_| r.next_u64() as u8).collect();
            if let Some(p) = Piece::read(&d) { assert!(p.width * p.height <= MAX_PIXELS && p.frames.len() <= p.sent); }
        }
    }

    /// An encoder that does not keep up: pieces are left out, never piled up, and the sound does not wait.
    #[test]
    fn a_slow_device_leaves_pieces_out() {
        let mut s = Sender::new("air-16qam", 640, 360, Look::Usual, 5, 0.0).unwrap();
        let f = Sender::frame(&picture(s.width, s.height, 0), s.width, s.height).unwrap();
        let n = s.frames;
        for _ in 0..20 * n { s.push(f.clone()).unwrap(); }
        assert!(s.dropped >= 10 && s.ready.len() <= MOST_READY, "{} left out", s.dropped);
        assert_eq!(s.read(4800).unwrap().len(), 4800);
        s.finish();
        let mut total = 0;
        loop { let x = s.read(48_000).unwrap(); if x.is_empty() { break; } total += x.len(); std::thread::sleep(Duration::from_millis(20)); }
        assert!(total > 0 && s.sent + s.dropped == 20, "{} + {}", s.sent, s.dropped);
    }
}
