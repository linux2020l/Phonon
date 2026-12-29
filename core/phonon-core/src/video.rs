//! Video without sound (DECISIONS E15): AV1 in an IVF file (the plain container VLC opens), sent as any file (PROTOCOL 11.1,
//! 11.5) and shown while it arrives. Nothing new on air.
//!
//! [`Encoder`]: rav1e, stretches of [`KEY_SECONDS`], each by itself. [`Player`]: frames one after another out of a file that is still
//! arriving, with holes where codewords were lost: a hole costs the picture up to the next key frame, no more.

use rav1e::prelude::*;

pub const EXTENSION: &str = ".ivf";
pub const KEY_SECONDS: f64 = 2.0;
/// The most pixels a frame may claim (a size from the air).
pub const MAX_PIXELS: usize = 1 << 20;
/// A longer video is only saved, not shown while it arrives.
pub const MAX_BYTES: usize = 16 << 20;
/// rav1e's preset: 0 the slowest, 10 the fastest.
const SPEED: u8 = 7;
const HEAD: usize = 32;
const FRAME_HEAD: usize = 12;
const MAX_FRAME: usize = 1 << 20;
/// Bytes known past a gap before it counts as lost, not as late.
const LATE_BYTES: usize = 4096;

/// Is it a video by its name (the only sign there is on air)?
pub fn is_video(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(EXTENSION)
}

/// (width, height, frames a second) for a picture of `w` x `h` at `bitrate` bits/s: even sides, never larger than the source.
pub fn shape(w: usize, h: usize, bitrate: f64) -> (usize, usize, u32) {
    let (pixels, fps) = match bitrate {
        b if b >= 150e3 => (426 * 240, 15),
        b if b >= 80e3 => (320 * 180, 15),
        b if b >= 40e3 => (256 * 144, 12),
        _ => (192 * 108, 8),
    };
    let s = (pixels as f64 / (w * h).max(1) as f64).sqrt().min(1.0);
    let even = |v: usize| (((v as f64 * s / 2.0).round() as usize) * 2).max(16);
    (even(w), even(h), fps)
}

/// One frame's Y, U, V rows.
type Yuv = [Vec<u8>; 3];

/// Encodes the frames as they are pushed: every stretch of [`KEY_SECONDS`] by itself, on a thread of its own, at the finest
/// quantizer that fits its share of the rate. So a changing scene never makes one second heavier than the sound can carry,
/// and a stretch needs nothing of the one before it.
pub struct Encoder {
    w: usize,
    h: usize,
    fps: u32,
    /// the most bytes a second
    rate: f64,
    frames: u32,
    /// the stretch being filled
    now: Vec<Yuv>,
    /// the stretches being encoded, in order
    work: std::collections::VecDeque<std::thread::JoinHandle<Result<Vec<u8>, String>>>,
    out: Vec<u8>,
}

/// The quantizer's ends (AV1: 0..=255): finer than the first is not seen on so small a picture.
const QUANTIZERS: (i32, i32) = (50, 255);
/// How many times a stretch is encoded at most to find its quantizer.
const TRIES: usize = 4;

impl Encoder {
    pub fn new(w: usize, h: usize, fps: u32, bitrate: u32) -> Result<Encoder, String> {
        if w < 16 || h < 16 || w % 2 != 0 || h % 2 != 0 || w * h > MAX_PIXELS || !(1..=60).contains(&fps) || bitrate < 1000 {
            return Err(format!("a video of {w}x{h} at {fps} frames/s, {bitrate} bit/s cannot be encoded"));
        }
        Ok(Encoder { w, h, fps, rate: bitrate as f64 / 8.0, frames: 0, now: vec![], work: Default::default(), out: vec![] })
    }

    /// The next frame, RGB row after row.
    pub fn push(&mut self, rgb: &[u8]) -> Result<(), String> {
        let (w, h) = (self.w, self.h);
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
        self.now.push([y, u, v]);
        self.frames += 1;
        if self.now.len() >= (KEY_SECONDS * self.fps as f64) as usize { self.start() } else { Ok(()) }
    }

    /// The filled stretch to a thread; as many at once as there are cores.
    fn start(&mut self) -> Result<(), String> {
        let frames = std::mem::take(&mut self.now);
        if frames.is_empty() { return Ok(()); }
        while self.work.len() >= std::thread::available_parallelism().map_or(2, |n| n.get()) {
            self.collect()?;
        }
        let (w, h, fps, first) = (self.w, self.h, self.fps, self.frames as usize - frames.len());
        let most = (self.rate * frames.len() as f64 / fps as f64) as usize;
        let job = move || stretch(&frames, w, h, fps, first as u64, most);
        self.work.push_back(std::thread::Builder::new().name("video".into()).spawn(job).map_err(|e| e.to_string())?);
        Ok(())
    }

    fn collect(&mut self) -> Result<(), String> {
        if let Some(j) = self.work.pop_front() {
            self.out.extend(j.join().map_err(|_| "the video encoder failed".to_string())??);
        }
        Ok(())
    }

    /// The whole file.
    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        self.start()?;
        while !self.work.is_empty() { self.collect()?; }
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

/// The frames of one stretch, encoded into at most `most` bytes if the coarsest quantizer allows.
fn stretch(frames: &[Yuv], w: usize, h: usize, fps: u32, first: u64, most: usize) -> Result<Vec<u8>, String> {
    let (mut lo, mut hi) = QUANTIZERS;      // the answer lies between
    let mut best: Option<Vec<u8>> = None;
    let mut q = 130;
    for _ in 0..TRIES {
        let x = coded(frames, w, h, fps, first, q)?;
        let fits = x.len() <= most;
        // (the size halves about every 40 steps)
        let step = (40.0 * (x.len() as f64 / most.max(1) as f64).log2()).round() as i32;
        if fits { hi = q - 1 } else { lo = q + 1 }
        let done = fits && (step > -3 || hi < lo);
        if fits || best.as_ref().is_none_or(|b| b.len() > most && x.len() < b.len()) { best = Some(x); }
        if done || hi < lo { break; }
        q = (q + step + i32::from(!fits)).clamp(lo, hi);
    }
    match best {
        Some(b) if b.len() <= most => Ok(b),
        _ => coded(frames, w, h, fps, first, QUANTIZERS.1),
    }
}

/// The frames at one quantizer, each behind its IVF head.
fn coded(frames: &[Yuv], w: usize, h: usize, fps: u32, first: u64, q: i32) -> Result<Vec<u8>, String> {
    let mut c = EncoderConfig::with_speed_preset(SPEED);
    (c.width, c.height, c.time_base, c.quantizer) = (w, h, Rational::new(1, fps as u64), q as usize);
    (c.chroma_sampling, c.pixel_range) = (ChromaSampling::Cs420, PixelRange::Full);
    c.color_description = Some(ColorDescription { color_primaries: ColorPrimaries::BT709,
        transfer_characteristics: TransferCharacteristics::SRGB, matrix_coefficients: MatrixCoefficients::BT601 });
    // (one key frame, the first)
    (c.min_key_frame_interval, c.max_key_frame_interval) = (frames.len() as u64, frames.len() as u64);
    let mut ctx: Context<u8> = Config::new().with_encoder_config(c).with_threads(1).new_context().map_err(|e| e.to_string())?;
    for x in frames {
        let mut f = ctx.new_frame();
        for (plane, (data, stride)) in f.planes.iter_mut().zip(x.iter().zip([w, w / 2, w / 2])) {
            plane.copy_from_raw_u8(data, stride, 1);
        }
        ctx.send_frame(f).map_err(|e| e.to_string())?;
    }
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
        assert_eq!([shape(1920, 1080, 120e3), shape(1080, 1920, 120e3), shape(100, 60, 120e3)], [(320, 180, 15), (180, 320, 15), (100, 60, 15)]);
    }
}
