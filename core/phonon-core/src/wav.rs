//! WAV files as bytes, and sample-rate conversion. Not normative; one implementation for
//! both apps, so a file opened on the phone decodes as it does on the PC.

use std::f64::consts::PI;

/// A WAV file's format (the fmt chunk).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Format {
    /// 1 = integer PCM, 3 = float (WAVE_FORMAT_EXTENSIBLE: its sub-format)
    pub tag: u16,
    pub channels: usize,
    pub rate: u32,
    /// bytes per sample
    pub width: usize,
}

/// Sample rates read from a file: a telephone's to a sound card's highest, with room.
const MIN_RATE: u32 = 4000;
const MAX_RATE: u32 = 384_000;

impl Format {
    fn parse(fmt: &[u8]) -> Result<Format, String> {
        if fmt.len() < 16 {
            return Err("bad WAV fmt chunk".into());
        }
        let mut tag = u16::from_le_bytes([fmt[0], fmt[1]]);
        let channels = u16::from_le_bytes([fmt[2], fmt[3]]).max(1) as usize;
        let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        let bits = u16::from_le_bytes([fmt[14], fmt[15]]) as usize;
        if tag == 0xFFFE && fmt.len() >= 26 {
            tag = u16::from_le_bytes([fmt[24], fmt[25]]); // WAVE_FORMAT_EXTENSIBLE: the sub-format
        }
        // (the resampler's filter grows with the rate: a file that says 4 GHz asked for 687 GB, and
        // an allocation that fails ends the app; one of a few Hz computed for minutes)
        if !(MIN_RATE..=MAX_RATE).contains(&rate) {
            return Err(format!("WAV sample rate {rate} Hz (supported: {MIN_RATE} to {MAX_RATE})"));
        }
        let width = bits / 8;
        if width == 0 {
            return Err("bad WAV sample size".into());
        }
        if !matches!((tag, width), (1, 1) | (1, 2) | (1, 3) | (1, 4) | (3, 4) | (3, 8)) {
            return Err(format!("unsupported WAV format {tag}, {bits} bits"));
        }
        Ok(Format { tag, channels, rate, width })
    }

    /// One sample's bytes -> -1..1. (A float file may hold NaN or infinity: read as silence,
    /// one such sample would spoil every filter after it.)
    fn sample(&self, b: &[u8]) -> f64 {
        let v = match (self.tag, self.width) {
            (1, 1) => (b[0] as f64 - 128.0) / 128.0,
            (1, 2) => i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0,
            (1, 3) => (i32::from_le_bytes([0, b[0], b[1], b[2]])) as f64 / 2147483648.0,
            (1, 4) => i32::from_le_bytes(b.try_into().unwrap()) as f64 / 2147483648.0,
            (3, 4) => f32::from_le_bytes(b.try_into().unwrap()) as f64,
            _ => f64::from_le_bytes(b.try_into().unwrap()), // (3, 8): parse() allows nothing else
        };
        if v.is_finite() { v } else { 0.0 }
    }

    fn frame(&self) -> usize {
        self.width * self.channels
    }
}

/// The fmt and the data chunk of a whole file (a data chunk longer than the file: up to
/// its end).
fn chunks(data: &[u8]) -> Result<(Format, &[u8]), String> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut fmt, mut body) = (None, None);
    let mut pos = 12;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = (pos + 8 + size).min(data.len());
        match id {
            b"fmt " => fmt = Some(&data[pos + 8..end]),
            b"data" => body = Some(&data[pos + 8..end]),
            _ => {}
        }
        pos = pos + 8 + size + (size & 1);
    }
    let (fmt, body) = (fmt.ok_or("WAV without fmt")?, body.ok_or("WAV without data")?);
    Ok((Format::parse(fmt)?, body))
}

/// The louder of channels given by their energies (a tie: the first).
fn loudest(e: &[f64]) -> usize {
    (0..e.len()).max_by(|&a, &b| e[a].total_cmp(&e[b]).then(b.cmp(&a))).unwrap_or(0)
}

/// The louder channel of interleaved frames (energy of the raw values: the same choice as
/// the reference).
fn louder(f: &Format, body: &[u8]) -> usize {
    if f.channels == 1 {
        return 0;
    }
    let mut e = vec![0.0f64; f.channels];
    for fr in body.chunks_exact(f.frame()) {
        for (c, ec) in e.iter_mut().enumerate() {
            let v = f.sample(&fr[c * f.width..(c + 1) * f.width]);
            *ec += v * v;
        }
    }
    loudest(&e)
}

/// read_wav: (mono samples in -1..1, sample rate). 8-bit unsigned, 16 / 24 / 32-bit
/// integer and 32 / 64-bit float; a stereo file gives its louder channel.
pub fn read(data: &[u8]) -> Result<(Vec<f64>, u32), String> {
    let (f, body) = chunks(data)?;
    let c = louder(&f, body);
    let x = body.chunks_exact(f.frame()).map(|fr| f.sample(&fr[c * f.width..(c + 1) * f.width])).collect();
    Ok((x, f.rate))
}

/// The louder channel of a whole file (a StreamDecoder fed that file then reads the same
/// channel as read()).
pub fn louder_channel(data: &[u8]) -> Result<usize, String> {
    let (f, body) = chunks(data)?;
    Ok(louder(&f, body))
}

/// A stereo file read as a stream picks its louder channel from its first this many
/// seconds (it cannot see the whole file first; read() can).
pub const CHANNEL_CHOICE_S: f64 = 10.0;

/// A WAV file read piece by piece as it comes (stability plan P6: a recording is never
/// whole in memory): bytes in any pieces (one byte at a time too) -> mono samples at
/// `rate_out`, the same as resample(read()) gives (a stereo file: see CHANNEL_CHOICE_S,
/// unless the caller names the channel). Its data chunk is read up to its size or the
/// file's end, the chunks after it are ignored; the fmt chunk must come before it.
pub struct StreamDecoder {
    rate_out: u32,
    /// the header so far (until the data chunk begins)
    head: Vec<u8>,
    fmt: Option<Format>,
    /// bytes of the data chunk still to come (None: the header is not read yet)
    left: Option<usize>,
    /// an incomplete frame carried to the next piece
    part: Vec<u8>,
    channel: Option<usize>,
    /// a stereo file's samples while its channel is being chosen (per channel)
    pending: Vec<Vec<f64>>,
    rs: Option<Resampler>,
}

impl StreamDecoder {
    /// `channel`: the channel to read (None: a mono file's only one, a stereo file's
    /// louder in its first CHANNEL_CHOICE_S).
    pub fn new(rate_out: u32, channel: Option<usize>) -> StreamDecoder {
        StreamDecoder { rate_out, head: vec![], fmt: None, left: None, part: vec![], channel, pending: vec![], rs: None }
    }

    /// The file's format, once its header is read.
    pub fn format(&self) -> Option<Format> {
        self.fmt
    }

    /// The next bytes of the file -> the samples they complete.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<f64>, String> {
        if self.left.is_none() {
            self.head.extend_from_slice(bytes);
            let Some(at) = self.header()? else { return Ok(vec![]) };
            let head = std::mem::take(&mut self.head);
            return self.body(&head[at..]);
        }
        self.body(bytes)
    }

    /// The end of the file: the samples still held (the resampler's tail, a short stereo
    /// file's samples while it was choosing).
    pub fn finish(&mut self) -> Result<Vec<f64>, String> {
        if self.left.is_none() {
            // the file ended inside its header: as read() says it
            return chunks(&self.head).map(|_| vec![]);
        }
        let mut out = vec![];
        if !self.pending.is_empty() {
            let x = self.choose();
            out = self.rs.as_mut().unwrap().push(&x);
        }
        out.extend(self.rs.as_mut().unwrap().finish());
        Ok(out)
    }

    /// The header: Some(where the data begins in `head`) once it is all there.
    fn header(&mut self) -> Result<Option<usize>, String> {
        let d = &self.head;
        if d.len() < 12 {
            return Ok(None);
        }
        if &d[..4] != b"RIFF" || &d[8..12] != b"WAVE" {
            return Err("not a WAV file".into());
        }
        let mut pos = 12;
        while pos + 8 <= d.len() {
            let id = &d[pos..pos + 4];
            let size = u32::from_le_bytes(d[pos + 4..pos + 8].try_into().unwrap()) as usize;
            if id == b"data" {
                let f = self.fmt.ok_or("WAV without fmt (before its data)")?;
                self.left = Some(size);
                self.rs = Some(Resampler::new(f.rate, self.rate_out));
                return Ok(Some(pos + 8));
            }
            if pos + 8 + size > d.len() {
                return Ok(None); // this chunk is not complete yet
            }
            if id == b"fmt " {
                self.fmt = Some(Format::parse(&d[pos + 8..pos + 8 + size])?);
            }
            pos = pos + 8 + size + (size & 1);
        }
        Ok(None)
    }

    fn body(&mut self, bytes: &[u8]) -> Result<Vec<f64>, String> {
        let f = self.fmt.unwrap();
        let left = self.left.unwrap();
        let bytes = &bytes[..bytes.len().min(left)];
        self.left = Some(left - bytes.len());
        // whole frames: the carried part first
        let fr = f.frame();
        let mut x: Vec<f64> = vec![];
        let mut rest = bytes;
        if !self.part.is_empty() {
            let need = (fr - self.part.len()).min(rest.len());
            self.part.extend_from_slice(&rest[..need]);
            rest = &rest[need..];
            if self.part.len() == fr {
                let p = std::mem::take(&mut self.part);
                self.frames(&f, &p, &mut x);
            }
        }
        let whole = rest.len() / fr * fr;
        self.frames(&f, &rest[..whole], &mut x);
        self.part.extend_from_slice(&rest[whole..]);
        Ok(self.rs.as_mut().unwrap().push(&x))
    }

    /// Frames -> the chosen channel's samples into x (while choosing: kept aside).
    fn frames(&mut self, f: &Format, data: &[u8], x: &mut Vec<f64>) {
        let c = match self.channel {
            Some(c) => c.min(f.channels - 1),
            None if f.channels == 1 => 0,
            None => {
                if self.pending.is_empty() {
                    self.pending = vec![vec![]; f.channels];
                }
                for frm in data.chunks_exact(f.frame()) {
                    for (c, p) in self.pending.iter_mut().enumerate() {
                        p.push(f.sample(&frm[c * f.width..(c + 1) * f.width]));
                    }
                }
                if self.pending[0].len() as f64 >= CHANNEL_CHOICE_S * f.rate as f64 {
                    x.extend(self.choose());
                }
                return;
            }
        };
        x.extend(data.chunks_exact(f.frame()).map(|frm| f.sample(&frm[c * f.width..(c + 1) * f.width])));
    }

    /// The louder of the pending channels: chosen from now on, its samples returned.
    fn choose(&mut self) -> Vec<f64> {
        let p = std::mem::take(&mut self.pending);
        let e: Vec<f64> = p.iter().map(|ch| ch.iter().map(|v| v * v).sum()).collect();
        let best = loudest(&e);
        self.channel = Some(best);
        p.into_iter().nth(best).unwrap_or_default()
    }
}

/// write_wav: 16-bit PCM, mono ("both") or stereo with one side silent ("left" / "right").
pub fn write(samples: &[f64], rate: u32, speaker: &str) -> Vec<u8> {
    let ch: u16 = if speaker == "both" { 1 } else { 2 };
    let n = samples.len() * ch as usize * 2;
    let mut out = Vec::with_capacity(44 + n);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * ch as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(ch * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(n as u32).to_le_bytes());
    for &v in samples {
        let p = pcm16(v);
        match speaker {
            "left" => { out.extend_from_slice(&p.to_le_bytes()); out.extend_from_slice(&[0, 0]); }
            "right" => { out.extend_from_slice(&[0, 0]); out.extend_from_slice(&p.to_le_bytes()); }
            _ => out.extend_from_slice(&p.to_le_bytes()),
        }
    }
    out
}

/// round(clip(v, -1, 1) * 32767) as numpy does it (round half to even).
pub fn pcm16(v: f64) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round_ties_even() as i16
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Modified Bessel function I0 (power series; converges for the window's arguments).
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    let q = x * x / 4.0;
    loop {
        term *= q / (k * k);
        sum += term;
        if term < sum * 1e-17 {
            return sum;
        }
        k += 1.0;
    }
}

/// Samples cut into pieces of n (the last one may be shorter), as a microphone gives
/// them: a stream decoder's output fed to a stream receiver (P6).
pub struct Pieces {
    n: usize,
    carry: Vec<f64>,
}

impl Pieces {
    pub fn new(n: usize) -> Pieces {
        Pieces { n: n.max(1), carry: vec![] }
    }

    /// More samples -> the pieces they complete.
    pub fn push(&mut self, x: &[f64]) -> Vec<Vec<f64>> {
        self.carry.extend_from_slice(x);
        let whole = self.carry.len() / self.n * self.n;
        let out = self.carry[..whole].chunks(self.n).map(|c| c.to_vec()).collect();
        self.carry.drain(..whole);
        out
    }

    /// The end: the last, shorter piece (if any).
    pub fn finish(&mut self) -> Option<Vec<f64>> {
        (!self.carry.is_empty()).then(|| std::mem::take(&mut self.carry))
    }
}

/// resample (scipy.signal.resample_poly with its defaults): up / down by the reduced
/// ratio, FIR = firwin(2 * 10 * max + 1, 1 / max, kaiser 5.0) * up, output aligned to
/// the input, length ceil(n * up / down).
pub fn resample(x: &[f64], rate_in: u32, rate_out: u32) -> Vec<f64> {
    let mut r = Resampler::new(rate_in, rate_out);
    let mut y = r.push(x);
    y.extend(r.finish());
    y
}

/// resample() piece by piece (P6): the same numbers, whatever the pieces (every output
/// sums the same inputs in the same order).
pub struct Resampler {
    up: usize,
    down: usize,
    hp: Vec<f64>,
    remove: usize,
    /// the input from x_base on (older samples are no longer needed)
    x: Vec<f64>,
    x_base: usize,
    n_in: usize,
    /// the next output's index
    i: usize,
    same: bool,
}

impl Resampler {
    pub fn new(rate_in: u32, rate_out: u32) -> Resampler {
        if rate_in == rate_out || rate_in == 0 || rate_out == 0 {
            return Resampler { up: 1, down: 1, hp: vec![], remove: 0, x: vec![], x_base: 0, n_in: 0, i: 0, same: true };
        }
        let g = gcd(rate_in, rate_out);
        let (up, down) = ((rate_out / g) as usize, (rate_in / g) as usize);
        let max_rate = up.max(down);
        let half = 10 * max_rate;
        let taps = 2 * half + 1;
        let fc = 1.0 / max_rate as f64;
        let alpha = half as f64;
        let i0b = bessel_i0(5.0);
        let mut h: Vec<f64> = (0..taps).map(|i| {
            let m = i as f64 - alpha;
            let sinc = if m == 0.0 { 1.0 } else { (PI * fc * m).sin() / (PI * fc * m) };
            let r = 2.0 * i as f64 / (taps - 1) as f64 - 1.0;
            fc * sinc * bessel_i0(5.0 * (1.0 - r * r).max(0.0).sqrt()) / i0b
        }).collect();
        let s: f64 = h.iter().sum();
        h.iter_mut().for_each(|v| *v = *v / s * up as f64);
        // zero padding in front so that output sample 0 is at the filter's centre
        let pre = down - half % down;
        let mut hp = vec![0.0; pre];
        hp.extend_from_slice(&h);
        let remove = (half + pre) / down;
        Resampler { up, down, hp, remove, x: vec![], x_base: 0, n_in: 0, i: 0, same: false }
    }

    /// Output i = sum_j hp[j] * u[k - j], k = (remove + i) down, u = x upsampled by up
    /// (zeros between): the input samples m with k - m up in 0..hp.len(), up to m_hi.
    fn out(&self, i: usize, m_hi: usize) -> f64 {
        let k = (self.remove + i) * self.down;
        let m_lo = (k + 1).saturating_sub(self.hp.len()).div_ceil(self.up);
        let mut acc = 0.0;
        if m_lo <= m_hi {
            for m in m_lo..=m_hi {
                acc += self.hp[k - m * self.up] * self.x[m - self.x_base];
            }
        }
        acc
    }

    /// The next input -> the outputs it completes (those whose last input has come).
    pub fn push(&mut self, x: &[f64]) -> Vec<f64> {
        if self.same {
            return x.to_vec();
        }
        self.x.extend_from_slice(x);
        self.n_in += x.len();
        let mut y = vec![];
        loop {
            let k = (self.remove + self.i) * self.down;
            if k / self.up >= self.n_in {
                break;
            }
            y.push(self.out(self.i, k / self.up));
            self.i += 1;
        }
        // drop the input no later output reads (in steps: a drop moves the rest)
        let k = (self.remove + self.i) * self.down;
        let m_lo = (k + 1).saturating_sub(self.hp.len()).div_ceil(self.up).min(self.n_in);
        if m_lo > self.x_base + 65536 {
            self.x.drain(..m_lo - self.x_base);
            self.x_base = m_lo;
        }
        y
    }

    /// The end of the input: the outputs left (ceil(n up / down) in all).
    pub fn finish(&mut self) -> Vec<f64> {
        if self.same || self.n_in == 0 {
            return vec![];
        }
        let n_out = (self.n_in * self.up).div_ceil(self.down);
        let mut y = vec![];
        while self.i < n_out {
            let k = (self.remove + self.i) * self.down;
            y.push(self.out(self.i, (k / self.up).min(self.n_in - 1)));
            self.i += 1;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip() {
        let x: Vec<f64> = (0..100).map(|i| (i as f64 * 0.1).sin() * 0.5).collect();
        for sp in ["both", "left", "right"] {
            let (y, r) = read(&write(&x, 48000, sp)).unwrap();
            assert_eq!(r, 48000);
            assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-4));
        }
    }

    /// A test WAV: `chans` interleaved, 16-bit or float32, a padded odd chunk before the data.
    fn wav_bytes(chans: &[Vec<f64>], rate: u32, float: bool) -> Vec<u8> {
        let (nc, w) = (chans.len(), if float { 4 } else { 2 });
        let n = chans[0].len() * nc * w;
        let mut out = vec![];
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(4 + 24 + 12 + 8 + n as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&(if float { 3u16 } else { 1u16 }).to_le_bytes());
        out.extend_from_slice(&(nc as u16).to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * (nc * w) as u32).to_le_bytes());
        out.extend_from_slice(&((nc * w) as u16).to_le_bytes());
        out.extend_from_slice(&((w * 8) as u16).to_le_bytes());
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&[1, 2, 3, 0]);
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(n as u32).to_le_bytes());
        for i in 0..chans[0].len() {
            for c in chans {
                if float {
                    out.extend_from_slice(&(c[i] as f32).to_le_bytes())
                } else {
                    out.extend_from_slice(&pcm16(c[i]).to_le_bytes())
                }
            }
        }
        out
    }

    /// Audit a2-4, a2-7: a header that says 4 GHz (or 1 Hz) is refused before the resampler's filter is
    /// made; a sample that is not a number is silence.
    #[test]
    fn a_damaged_wav_is_refused_or_read() {
        let x: Vec<f64> = (0..1000).map(|i| (i as f64 * 0.1).sin() * 0.5).collect();
        for (rate, ok) in [(0, false), (1, false), (3999, false), (4000, true), (384_000, true), (384_001, false), (4294967291, false)] {
            let mut w = wav_bytes(&[x.clone()], 48000, false);
            w[24..28].copy_from_slice(&u32::to_le_bytes(rate));
            assert_eq!(read(&w).is_ok(), ok, "{rate} Hz");
            assert_eq!(StreamDecoder::new(48000, None).push(&w).is_ok(), ok, "{rate} Hz, in pieces");
        }
        let mut bad = x.clone();
        (bad[10], bad[20], bad[30]) = (f64::NAN, f64::INFINITY, f64::NEG_INFINITY);
        let w = wav_bytes(&[bad, x.clone()], 48000, true);
        let y = read(&w).unwrap().0;
        assert!(y.iter().all(|v| v.is_finite()) && y.len() == x.len());
        assert!(stream_all(&w, 100, None).iter().all(|v| v.is_finite()));
    }

    fn stream_all(data: &[u8], piece: usize, channel: Option<usize>) -> Vec<f64> {
        let mut d = StreamDecoder::new(48000, channel);
        let mut y = vec![];
        for p in data.chunks(piece) {
            y.extend(d.push(p).unwrap());
        }
        y.extend(d.finish().unwrap());
        y
    }

    /// P6: piece by piece = resample(read()) exactly (the same sums in the same order),
    /// whatever the pieces: 48 / 44.1 / 8 kHz, 16-bit / float, one byte at a time too.
    #[test]
    fn a_stream_decodes_as_the_whole_file() {
        for (rate, float) in [(48000, false), (44100, false), (44100, true), (8000, false)] {
            let n = rate as usize * 3 / 2;
            let x: Vec<f64> = (0..n).map(|i| (i as f64 * 0.037).sin() * 0.6 + (i as f64 * 0.0011).cos() * 0.3).collect();
            let data = wav_bytes(&[x], rate, float);
            let (w, r) = read(&data).unwrap();
            let want = resample(&w, r, 48000);
            for piece in [1, 7, 4096, 65536, data.len()] {
                if piece == 1 && rate != 8000 {
                    continue; // (one byte at a time: the short file only)
                }
                let got = stream_all(&data, piece, None);
                assert_eq!(got.len(), want.len(), "{rate} {float} {piece}");
                assert!(got.iter().zip(&want).all(|(a, b)| a == b), "{rate} {float} {piece}");
            }
        }
    }

    /// A stereo file: given the channel, the same as read(); not given, the louder one in
    /// its first CHANNEL_CHOICE_S (here the same: the right side is louder throughout).
    #[test]
    fn a_stereo_stream_reads_the_louder_channel() {
        let n = 48000 * 12;
        let l: Vec<f64> = (0..n).map(|i| (i as f64 * 0.01).sin() * 0.1).collect();
        let r: Vec<f64> = (0..n).map(|i| (i as f64 * 0.02).sin() * 0.5).collect();
        let data = wav_bytes(&[l, r], 48000, false);
        let (want, _) = read(&data).unwrap();
        assert_eq!(louder_channel(&data).unwrap(), 1);
        assert_eq!(stream_all(&data, 5000, Some(1)), want);
        assert_eq!(stream_all(&data, 5000, None), want);
        // shorter than the choice window: chosen at the end
        let short = wav_bytes(&[vec![0.0; 1000], vec![0.25; 1000]], 48000, false);
        assert_eq!(stream_all(&short, 333, None), read(&short).unwrap().0);
    }

    #[test]
    fn a_stream_that_is_not_a_wav_says_so() {
        let mut d = StreamDecoder::new(48000, None);
        assert!(d.push(b"RIFX0000WAVEfmt ").is_err());
        let mut d = StreamDecoder::new(48000, None);
        assert!(d.push(b"RIFF").unwrap().is_empty());
        assert!(d.finish().is_err(), "a file that ends inside its header");
    }

    /// resample() as it was before the Resampler (P6), word for word: the Resampler must
    /// give the same numbers.
    fn old_resample(x: &[f64], rate_in: u32, rate_out: u32) -> Vec<f64> {
        if rate_in == rate_out {
            return x.to_vec();
        }
        let g = gcd(rate_in, rate_out);
        let (up, down) = ((rate_out / g) as usize, (rate_in / g) as usize);
        let n_in = x.len();
        let n_out = (n_in * up).div_ceil(down);
        let max_rate = up.max(down);
        let half = 10 * max_rate;
        let taps = 2 * half + 1;
        let fc = 1.0 / max_rate as f64;
        let alpha = half as f64;
        let i0b = bessel_i0(5.0);
        let mut h: Vec<f64> = (0..taps).map(|i| {
            let m = i as f64 - alpha;
            let sinc = if m == 0.0 { 1.0 } else { (PI * fc * m).sin() / (PI * fc * m) };
            let r = 2.0 * i as f64 / (taps - 1) as f64 - 1.0;
            fc * sinc * bessel_i0(5.0 * (1.0 - r * r).max(0.0).sqrt()) / i0b
        }).collect();
        let s: f64 = h.iter().sum();
        h.iter_mut().for_each(|v| *v = *v / s * up as f64);
        let pre = down - half % down;
        let mut hp = vec![0.0; pre];
        hp.extend_from_slice(&h);
        let remove = (half + pre) / down;
        (0..n_out).map(|i| {
            let k = (remove + i) * down;
            let m_hi = (k / up).min(n_in.saturating_sub(1));
            let m_lo = (k + 1).saturating_sub(hp.len()).div_ceil(up);
            let mut acc = 0.0;
            if n_in > 0 && m_lo <= m_hi {
                for m in m_lo..=m_hi {
                    acc += hp[k - m * up] * x[m];
                }
            }
            acc
        }).collect()
    }

    #[test]
    fn the_resampler_gives_the_old_numbers() {
        for (a, b, n) in [(44100, 48000, 200_000), (8000, 48000, 30_001), (96000, 48000, 150_000), (48000, 44100, 7), (16000, 48000, 0)] {
            let x: Vec<f64> = (0..n).map(|i| (i as f64 * 0.013).sin() + (i as f64 * 0.31).cos() * 0.2).collect();
            assert_eq!(resample(&x, a, b), old_resample(&x, a, b), "{a} -> {b}, {n}");
        }
    }

    #[test]
    fn resample_keeps_a_tone() {
        let x: Vec<f64> = (0..44100).map(|i| (2.0 * PI * 1000.0 * i as f64 / 44100.0).sin()).collect();
        let y = resample(&x, 44100, 48000);
        assert_eq!(y.len(), 48000);
        for (i, v) in y.iter().enumerate().take(47000).skip(1000) {
            assert!((v - (2.0 * PI * 1000.0 * i as f64 / 48000.0).sin()).abs() < 1e-3);
        }
    }
}
