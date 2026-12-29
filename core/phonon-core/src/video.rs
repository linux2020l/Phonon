//! Video without sound (DECISIONS E15): AV1 in an IVF file (the plain container VLC opens), sent as any file (PROTOCOL 11.1,
//! 11.5) and shown while it arrives. Nothing new on air.
//!
//! [`Encoder`]: rav1e, stretches of 2 s (4 at a low rate), each by itself. [`Player`]: frames one after another out of a file that is still
//! arriving, with holes where codewords were lost: a hole costs the picture up to the next key frame, no more.

use rav1e::prelude::*;

pub const EXTENSION: &str = ".ivf";
/// The most pixels a frame may claim (a size from the air).
pub const MAX_PIXELS: usize = 1 << 20;
/// A longer video is only saved, not shown while it arrives.
pub const MAX_BYTES: usize = 16 << 20;
const HEAD: usize = 32;
pub(crate) const FRAME_HEAD: usize = 12;
const MAX_FRAME: usize = 1 << 20;
/// Bytes known past a gap before it counts as lost, not as late.
const LATE_BYTES: usize = 4096;

/// Is it a video by its name (the only sign there is on air)?
pub fn is_video(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(EXTENSION)
}

/// What a video's bits go to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look { Usual, Sharp, Smooth }

impl Look {
    pub fn named(name: &str) -> Option<Look> {
        match name { "usual" => Some(Look::Usual), "sharp" => Some(Look::Sharp), "smooth" => Some(Look::Smooth), _ => None }
    }
}

/// (width, height, frames a second) for a picture of `w` x `h` at `bitrate` bits/s: even sides, never larger than the source.
pub fn shape(w: usize, h: usize, bitrate: f64, look: Look) -> (usize, usize, u32) {
    let (usual, sharp, smooth) = match bitrate {
        b if b >= 80e3 => ((320, 15), (426, 15), (320, 30)),
        b if b >= 40e3 => ((256, 12), (320, 10), (256, 20)),
        b if b >= 16e3 => ((192, 8), (256, 5), (160, 12)),
        _ => ((160, 5), (192, 4), (128, 8)),
    };
    let (width, fps) = match look { Look::Usual => usual, Look::Sharp => sharp, Look::Smooth => smooth };
    let pixels = width * width * 9 / 16;
    let s = (pixels as f64 / (w * h).max(1) as f64).sqrt().min(1.0);
    let even = |v: usize| (((v as f64 * s / 2.0).round() as usize) * 2).max(16);
    (even(w), even(h), fps)
}

/// One frame's Y, U, V rows.
pub type Yuv = [Vec<u8>; 3];

/// An RGB picture, row after row, as Y, U, V (4:2:0; even sides).
pub(crate) fn yuv(rgb: &[u8], w: usize, h: usize) -> Result<Yuv, String> {
    if rgb.len() != w * h * 3 {
        return Err("RGB size does not match".into());
    }
    let px = |r: usize, c: usize| { let i = (r * w + c) * 3; [rgb[i] as f32, rgb[i + 1] as f32, rgb[i + 2] as f32] };
    let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    let mut y = Vec::with_capacity(w * h);
    for r in 0..h {
        for c in 0..w {
            let p = px(r, c);
            y.push(byte(0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]));
        }
    }
    let (mut u, mut v) = (Vec::with_capacity(w * h / 4), Vec::with_capacity(w * h / 4));
    for r in (0..h).step_by(2) {
        for c in (0..w).step_by(2) {
            let mut m = [0f32; 3];
            for p in [px(r, c), px(r, c + 1), px(r + 1, c), px(r + 1, c + 1)] {
                (0..3).for_each(|i| m[i] += p[i] / 4.0);
            }
            u.push(byte(128.0 - 0.168_736 * m[0] - 0.331_264 * m[1] + 0.5 * m[2]));
            v.push(byte(128.0 + 0.5 * m[0] - 0.418_688 * m[1] - 0.081_312 * m[2]));
        }
    }
    Ok([y, u, v])
}

/// Encodes the frames as they are pushed, a stretch after a stretch, at the rate the sound carries: up to any moment never
/// more bytes than it has brought by then, and what a quiet stretch leaves goes to the ones after it. A stretch needs
/// nothing of the one before it.
pub struct Encoder {
    w: usize,
    h: usize,
    fps: u32,
    /// the most bytes a second
    rate: f64,
    frames: u32,
    /// the stretch being filled
    now: Vec<Yuv>,
    /// the one being encoded, on a thread of its own
    work: Option<std::thread::JoinHandle<Result<(Vec<u8>, i32), String>>>,
    /// bytes the stretches before have left
    saved: f64,
    /// what the one being encoded may take of its own time
    share: f64,
    /// the last one's quantizer
    q: i32,
    out: Vec<u8>,
}

/// The quantizer's ends (AV1: 0..=255): finer than the first is not seen on so small a picture.
const QUANTIZERS: (i32, i32) = (50, 255);
/// The quantizers tried at once, around the last stretch's; how many times at most; the part of the bytes that is enough to
/// stop at (the rest is not lost: the next stretch gets it).
const TRIED: [i32; 5] = [-20, -9, 0, 9, 20];
const ROUNDS: usize = 3;
const ENOUGH: f64 = 0.85;
/// The most seconds of the rate that may be left for later.
const SAVED_S: f64 = 6.0;

impl Encoder {
    pub fn new(w: usize, h: usize, fps: u32, bitrate: u32) -> Result<Encoder, String> {
        if w < 16 || h < 16 || w % 2 != 0 || h % 2 != 0 || w * h > MAX_PIXELS || !(1..=60).contains(&fps) || bitrate < 1000 {
            return Err(format!("a video of {w}x{h} at {fps} frames/s, {bitrate} bit/s cannot be encoded"));
        }
        Ok(Encoder { w, h, fps, rate: bitrate as f64 / 8.0, frames: 0, now: vec![], work: None, saved: 0.0, share: 0.0, q: 130, out: vec![] })
    }

    /// A key frame costs as much as seconds of what follows it: at a low rate it comes less often, and a hole costs more.
    fn stretch_s(&self) -> f64 { if self.rate < 5000.0 { 4.0 } else { 2.0 } }

    /// The next frame, RGB row after row.
    pub fn push(&mut self, rgb: &[u8]) -> Result<(), String> {
        self.now.push(yuv(rgb, self.w, self.h)?);
        self.frames += 1;
        if self.now.len() >= (self.stretch_s() * self.fps as f64) as usize { self.start() } else { Ok(()) }
    }

    /// The filled stretch to a thread, once the one before it is done: it says what is left for this one.
    fn start(&mut self) -> Result<(), String> {
        self.collect()?;
        let frames = std::mem::take(&mut self.now);
        if frames.is_empty() { return Ok(()); }
        let (w, h, fps, first, q) = (self.w, self.h, self.fps, self.frames as usize - frames.len(), self.q);
        self.share = self.rate * frames.len() as f64 / fps as f64;
        // (half of what is left: the next stretch may need it more)
        let most = (self.share + self.saved / 2.0) as usize;
        let job = move || stretch(&frames, w, h, fps, first as u64, most, q);
        self.work = Some(std::thread::Builder::new().name("video".into()).spawn(job).map_err(|e| e.to_string())?);
        Ok(())
    }

    fn collect(&mut self) -> Result<(), String> {
        if let Some(j) = self.work.take() {
            let (bytes, q) = j.join().map_err(|_| "the video encoder failed".to_string())??;
            self.saved = (self.saved + self.share - bytes.len() as f64).min(self.rate * SAVED_S);
            self.q = q;
            self.out.extend(bytes);
        }
        Ok(())
    }

    /// The whole file.
    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        self.start()?;
        self.collect()?;
        let mut f = b"DKIF\0\0\x20\0AV01".to_vec();
        f.extend((self.w as u16).to_le_bytes());
        f.extend((self.h as u16).to_le_bytes());
        for v in [self.fps, 1, self.frames, 0] {
            f.extend(v.to_le_bytes());
        }
        f.append(&mut self.out);
        Ok(f)
    }
}

/// The frames of one stretch and their quantizer: the finest found that takes at most `most` bytes (the coarsest one if none
/// does). `q`: where to look first.
fn stretch(frames: &[Yuv], w: usize, h: usize, fps: u32, first: u64, most: usize, q: i32) -> Result<(Vec<u8>, i32), String> {
    let (mut lo, mut hi) = QUANTIZERS;      // the answer lies between
    let mut best: Option<(Vec<u8>, i32)> = None;
    let mut tries = TRIED.map(|d| q + d);
    for _ in 0..ROUNDS {
        let mut now: Vec<i32> = tries.iter().map(|t| (*t).clamp(lo, hi)).collect();
        now.dedup();
        let done: Vec<_> = std::thread::scope(|s| {
            let jobs: Vec<_> = now.iter().map(|&q| s.spawn(move || coded(frames, w, h, fps, first, q))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("the video encoder failed".into()))).collect()
        });
        // (what is nearest to `most` says where to look next: the size halves about every 40 steps)
        let (mut near, mut next) = (f64::MAX, q);
        for (x, &q) in done.into_iter().zip(&now) {
            let x = x?;
            let off = 40.0 * (x.len() as f64 / most.max(1) as f64).log2();
            if off.abs() < near { (near, next) = (off.abs(), q + off.round() as i32); }
            if x.len() <= most {
                hi = hi.min(q - 1);
                if best.as_ref().is_none_or(|b| q < b.1) { best = Some((x, q)); }
            } else {
                lo = lo.max(q + 1);
            }
        }
        if hi < lo || best.as_ref().is_some_and(|b| b.0.len() as f64 >= ENOUGH * most as f64) { break; }
        // (between two ends close together: evenly, for the size may jump where the estimate does not see it)
        tries = if hi - lo > 40 { TRIED.map(|d| next + d / 2) } else { [1, 2, 3, 4, 5].map(|k| lo + (hi - lo) * k / 6) };
    }
    match best {
        Some(b) => Ok(b),
        None => Ok((coded(frames, w, h, fps, first, QUANTIZERS.1)?, QUANTIZERS.1)),
    }
}

/// rav1e's preset (0 the slowest, 10 the fastest) for so many pixels a second: a small one has the time for more,
/// and at its low rate it is seen.
fn speed(pixels: usize) -> u8 {
    // (9 for 7: 1 dB for a third of the time; the rates that carry the larger pictures have 41 dB and more)
    if pixels > 400_000 { 9 } else { 7 }
}

fn colours(c: &mut EncoderConfig) {
    (c.chroma_sampling, c.pixel_range) = (ChromaSampling::Cs420, PixelRange::Full);
    c.color_description = Some(ColorDescription { color_primaries: ColorPrimaries::BT709,
        transfer_characteristics: TransferCharacteristics::SRGB, matrix_coefficients: MatrixCoefficients::BT601 });
}

fn send(ctx: &mut Context<u8>, x: &Yuv, w: usize) -> Result<(), String> {
    let mut f = ctx.new_frame();
    for (plane, (data, stride)) in f.planes.iter_mut().zip(x.iter().zip([w, w / 2, w / 2])) {
        plane.copy_from_raw_u8(data, stride, 1);
    }
    ctx.send_frame(f).map_err(|e| e.to_string())
}

/// A coded frame: its number, whether it is a key frame, an AV1 temporal unit.
pub type Coded = (u16, bool, Vec<u8>);

/// Frames as they come, each coded once, at a steady rate (a live camera, live.rs). A frame comes out some frames later.
pub struct OnePass {
    ctx: Context<u8>,
    w: usize,
    h: usize,
    /// the numbers of the frames inside, the encoder's own number of the first
    inside: std::collections::VecDeque<u16>,
    first: u64,
}

impl OnePass {
    /// `keys`: a key frame each so many frames.
    pub fn new(w: usize, h: usize, fps: u32, bitrate: f64, keys: usize) -> Result<OnePass, String> {
        // (9: 5-10 ms a frame of 192x112 on a PC, 0.5 dB under preset 7 at 1.8 times its time: DESIGN E107)
        let mut c = EncoderConfig::with_speed_preset(9);
        (c.width, c.height, c.time_base, c.bitrate, c.low_latency) = (w, h, Rational::new(1, fps as u64), bitrate as i32, true);
        // (with a bit rate the quantizer is the coarsest allowed: at its default 10 kbit/s became 42)
        (c.quantizer, c.min_quantizer) = (255, 0);
        (c.min_key_frame_interval, c.max_key_frame_interval) = (0, keys as u64);
        c.reservoir_frame_delay = Some((keys as i32).max(12));
        c.speed_settings.scene_detection_mode = SceneDetectionSpeed::None;
        c.speed_settings.rdo_lookahead_frames = 1;
        colours(&mut c);
        let ctx = Config::new().with_encoder_config(c).with_threads(1).new_context().map_err(|e| e.to_string())?;
        Ok(OnePass { ctx, w, h, inside: Default::default(), first: 0 })
    }

    pub fn push(&mut self, number: u16, x: &Yuv) -> Result<Vec<Coded>, String> {
        if x[0].len() != self.w * self.h { return Err("the frame's size does not match".into()); }
        send(&mut self.ctx, x, self.w)?;
        self.inside.push_back(number);
        self.take()
    }

    /// What is still inside.
    pub fn finish(&mut self) -> Result<Vec<Coded>, String> {
        self.ctx.flush();
        self.take()
    }

    fn take(&mut self) -> Result<Vec<Coded>, String> {
        let mut out = vec![];
        loop {
            match self.ctx.receive_packet() {
                Ok(p) => {
                    while self.first < p.input_frameno { self.inside.pop_front(); self.first += 1; }
                    let n = *self.inside.front().ok_or("a frame that was not sent")?;
                    out.push((n, p.frame_type == FrameType::KEY, p.data));
                }
                Err(EncoderStatus::Encoded) => {}
                Err(EncoderStatus::NeedMoreData | EncoderStatus::LimitReached) => return Ok(out),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

/// The frames at one quantizer, each behind its IVF head.
fn coded(frames: &[Yuv], w: usize, h: usize, fps: u32, first: u64, q: i32) -> Result<Vec<u8>, String> {
    let mut c = EncoderConfig::with_speed_preset(speed(w * h * fps as usize));
    (c.width, c.height, c.time_base, c.quantizer) = (w, h, Rational::new(1, fps as u64), q as usize);
    colours(&mut c);
    // (one key frame, the first)
    (c.min_key_frame_interval, c.max_key_frame_interval) = (frames.len() as u64, frames.len() as u64);
    let mut ctx: Context<u8> = Config::new().with_encoder_config(c).with_threads(1).new_context().map_err(|e| e.to_string())?;
    for x in frames { send(&mut ctx, x, w)?; }
    ctx.flush();
    let mut out = vec![];
    loop {
        match ctx.receive_packet() {
            Ok(p) => {
                out.extend((p.data.len() as u32).to_le_bytes());
                out.extend((first + p.input_frameno).to_le_bytes());
                out.extend(&p.data);
            }
            Err(EncoderStatus::Encoded) => {}
            Err(EncoderStatus::NeedMoreData | EncoderStatus::LimitReached) => return Ok(out),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// What the file's first bytes say.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    pub width: usize,
    pub height: usize,
    /// frames a second
    pub rate: f64,
    pub frames: u32,
}

impl Head {
    /// None: not a video we can show.
    pub fn read(b: &[u8]) -> Option<Head> {
        if b.len() < HEAD || !b.starts_with(b"DKIF\0\0\x20\0AV01") {
            return None;
        }
        let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let (width, height) = (u16::from_le_bytes([b[12], b[13]]) as usize, u16::from_le_bytes([b[14], b[15]]) as usize);
        let rate = u32_at(16) as f64 / u32_at(20) as f64;
        (width > 0 && height > 0 && width * height <= MAX_PIXELS && (0.5..=120.0).contains(&rate))
            .then_some(Head { width, height, rate, frames: u32_at(24) })
    }

    pub fn seconds(&self) -> f64 { self.frames as f64 / self.rate }
}

pub struct Frame {
    /// when it is shown, seconds from the start
    pub at_s: f64,
    pub planes: crate::av1::Planes,
}

#[derive(Default)]
pub struct Player {
    data: Vec<u8>,
    known: Vec<bool>,
    /// one past the last known byte
    front: usize,
    head: Option<Head>,
    at: usize,
    last: Option<u64>,
    /// the frames up to the next key frame are lost
    lost: bool,
    decoder: Option<crate::av1::Decoder>,
}

impl Player {
    /// The file as far as it is known now (all of it each time: more bytes than before, never others).
    pub fn update(&mut self, data: Vec<u8>, known: Vec<bool>) {
        if data.len() != known.len() {
            return;
        }
        self.front = known.iter().rposition(|&k| k).map_or(0, |i| i + 1);
        (self.data, self.known) = (data, known);
        if self.head.is_none() && self.have(0, HEAD) {
            self.head = Head::read(&self.data);
        }
    }

    pub fn head(&self) -> Option<Head> { self.head }

    /// Every byte is known.
    pub fn whole(&self) -> bool { !self.known.is_empty() && self.known.iter().all(|&k| k) }

    /// From the start again.
    pub fn rewind(&mut self) {
        (self.at, self.last, self.lost, self.decoder) = (0, None, false, None);
    }

    /// The missing bytes before `to` may still arrive: little is known past them, and the file's last byte is not.
    fn may_come(&self, to: usize) -> bool {
        self.front <= to + LATE_BYTES && self.front < self.data.len()
    }

    fn have(&self, from: usize, to: usize) -> bool {
        to <= self.known.len() && self.known[from..to].iter().all(|&k| k)
    }

    fn frame_head(&self, at: usize) -> (usize, u64) {
        (u32::from_le_bytes(self.data[at..at + 4].try_into().unwrap()) as usize, u64::from_le_bytes(self.data[at + 4..at + 12].try_into().unwrap()))
    }

    fn head_fits(&self, (size, n): (usize, u64)) -> bool {
        size > 0 && size <= MAX_FRAME && self.last.is_none_or(|l| n > l) && n < self.head.map_or(0, |h| h.frames as u64)
    }

    /// Seconds of video that can be shown from what is known without a gap; past a gap: by its share of the file.
    pub fn ready_s(&self) -> f64 {
        let Some(h) = self.head else { return 0.0 };
        let (mut at, mut n) = (self.at.max(HEAD), self.last.map_or(0, |l| l + 1));
        while !self.lost && at + FRAME_HEAD <= self.known.len() && self.have(at, at + FRAME_HEAD) {
            let (size, k) = self.frame_head(at);
            if size > MAX_FRAME || !self.have(at + FRAME_HEAD, at + FRAME_HEAD + size) { break; }
            (at, n) = (at + FRAME_HEAD + size, k + 1);
        }
        let by_share = if self.front > at + LATE_BYTES { self.front as f64 / self.data.len() as f64 * h.seconds() } else { 0.0 };
        (n as f64 / h.rate).max(by_share)
    }

    /// The next frame; None: not here yet, or the end ([`Self::ended`]).
    pub fn next(&mut self) -> Option<Frame> {
        let h = self.head?;
        self.at = self.at.max(HEAD);
        loop {
            if self.lost {
                self.at = self.key_from(self.at)?;
                (self.lost, self.decoder) = (false, None);
            }
            let (at, body) = (self.at, self.at + FRAME_HEAD);
            if !self.have(at, body) {
                if self.may_come(body) { return None; }
                self.lost = true;
                continue;
            }
            let (size, n) = self.frame_head(at);
            if !self.head_fits((size, n)) {
                (self.lost, self.at) = (true, at + 1);
                continue;
            }
            if !self.have(body, body + size) {
                if self.may_come(body + size) { return None; }
                (self.lost, self.at) = (true, body);
                continue;
            }
            (self.at, self.last) = (body + size, Some(n));
            if self.decoder.is_none() {
                self.decoder = crate::av1::Decoder::new(MAX_PIXELS);
            }
            match self.decoder.as_mut()?.push(&self.data[body..body + size]) {
                Some(p) if (p.width, p.height) == (h.width, h.height) => return Some(Frame { at_s: n as f64 / h.rate, planes: p }),
                _ => self.lost = true,
            }
        }
    }

    /// Every byte is known, and the last frame was given.
    pub fn ended(&self) -> bool {
        self.head.is_some() && self.at + FRAME_HEAD >= self.data.len()
    }

    /// The next key frame at `from` or later: its frame header, a temporal delimiter (12 00) and a sequence header (0A).
    /// None: none known yet (the search goes on from there the next time).
    fn key_from(&mut self, from: usize) -> Option<usize> {
        let mut p = from;
        while p + FRAME_HEAD + 3 <= self.front {
            if self.data[p + 12..p + 15] == [0x12, 0, 0x0A] && self.have(p, p + 15) && self.head_fits(self.frame_head(p)) {
                return Some(p);
            }
            p += 1;
        }
        self.at = p;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 160;
    const H: usize = 90;

    /// A grey field, a bright square that moves one pixel a frame.
    fn frame(n: usize) -> Vec<u8> {
        (0..W * H).flat_map(|i| {
            let (r, c) = (i / W, i % W);
            if (30..60).contains(&r) && (n..n + 30).contains(&c) { [230, 60, 40] } else { [70 + (c / 4) as u8, 90, 120] }
        }).collect()
    }

    fn film(frames: usize) -> Vec<u8> {
        let mut e = Encoder::new(W, H, 10, 60_000).unwrap();
        (0..frames).for_each(|n| e.push(&frame(n)).unwrap());
        e.finish().unwrap()
    }

    fn like(p: &crate::av1::Planes, n: usize) -> f64 {
        let (a, b) = (p.to_rgb(), frame(n));
        a.iter().zip(&b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64
    }

    #[test]
    fn a_film_plays_while_it_arrives() {
        let f = film(60);
        let (mut p, mut shown) = (Player::default(), vec![]);
        for end in (0..f.len()).step_by(1500).chain([f.len()]) {
            let mut d = f.clone();
            d[end..].fill(0);
            p.update(d, (0..f.len()).map(|i| i < end).collect());
            let ready = p.ready_s();
            while let Some(x) = p.next() {
                assert!(x.at_s < ready + 1e-9, "{} of {ready}", x.at_s);
                assert!(like(&x.planes, shown.len()) < 60.0, "frame {}: {}", shown.len(), like(&x.planes, shown.len()));
                shown.push(x.at_s);
            }
        }
        assert_eq!(shown, (0..60).map(|n| n as f64 / 10.0).collect::<Vec<_>>());
        assert!(p.ended() && p.head().unwrap().seconds() == 6.0);
        p.rewind();
        assert!(p.next().unwrap().at_s == 0.0);
    }

    /// A lost codeword: every frame shown is right; all those before it and from the next key frame that is whole are there.
    #[test]
    fn a_hole_costs_up_to_the_next_key_frame() {
        let f = film(100);
        let (mut at, mut starts) = (HEAD, vec![HEAD]);      // (of the frames in the file, and its end)
        while at < f.len() {
            at += FRAME_HEAD + u32::from_le_bytes(f[at..at + 4].try_into().unwrap()) as usize;
            starts.push(at);
        }
        for at in (40..f.len() - 300).step_by(f.len() / 25) {
            let mut d = f.clone();
            d[at..at + 216].fill(0);
            let mut p = Player::default();
            p.update(d, (0..f.len()).map(|i| !(at..at + 216).contains(&i)).collect());
            let mut shown = vec![];
            while let Some(x) = p.next() {
                let n = (x.at_s * 10.0).round() as usize;
                assert!(like(&x.planes, n) < 60.0, "hole at {at}: frame {n}");
                shown.push(n);
            }
            let next = (0..100).step_by(20).find(|&n| starts[n] >= at + 216).unwrap_or(100);
            let whole: Vec<usize> = (0..100).filter(|&n| starts[n + 1] <= at || n >= next).collect();
            assert_eq!(shown, whole, "hole at {at}");
        }
    }

    #[test]
    fn garbage_is_not_a_film() {
        let mut r = crate::channel::Rng::new(5);
        for n in [0, 10, 40, 3000] {
            let mut d: Vec<u8> = (0..n).map(|_| r.next_u64() as u8).collect();
            if n > 32 {
                d[..12].copy_from_slice(b"DKIF\0\0\x20\0AV01");
                d[12..32].copy_from_slice(&[160, 0, 90, 0, 10, 0, 0, 0, 1, 0, 0, 0, 60, 0, 0, 0, 0, 0, 0, 0]);
            }
            let mut p = Player::default();
            p.update(d.clone(), vec![true; n]);
            while p.next().is_some() {}
        }
        assert!(Encoder::new(5000, 5000, 15, 100_000).is_err());
        assert_eq!([shape(1920, 1080, 120e3, Look::Usual), shape(1080, 1920, 120e3, Look::Usual), shape(100, 60, 120e3, Look::Usual)], [(320, 180, 15), (180, 320, 15), (100, 60, 15)]);
    }
}
