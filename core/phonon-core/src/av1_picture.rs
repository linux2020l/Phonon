//! Codec 3: an AV1 picture in strips (PROTOCOL 10.1, DECISIONS E9).
//!
//! The picture is cut into N strips of equal height S = 8 * ceil(height / (8 N)); the
//! last one is filled down to S by repeating the picture's last row. Every strip is its
//! own AV1 still (a "temporal unit" of raw OBUs, no AVIF container):
//!
//! ```text
//! 12 00                temporal delimiter OBU
//! 7A 02 i N            padding OBU, 2 bytes: the strip's index i and the count N
//! 0A ..                sequence header OBU (identical in every strip: same size)
//! 32 ..                frame OBU (key frame, shown)
//! ```
//!
//! and the strips follow each other, top first, in ONE byte stream (cut into objects as
//! files are only past 2048 symbols): one fountain code for the whole picture, so any K
//! packets complete it. Decoders skip padding OBUs (AV1 spec 5.3.1); the 6 bytes before
//! the sequence header give a receiver both a place to start again after a hole and the
//! strip the bytes belong to.
//!
//! A receiver with holes decodes every strip from its start up to its first hole: dav1d
//! with keep_partial (av1.rs), twice, with two different fillers in the holes (00, FF).
//! Rows where the two agree are not yet exact: dav1d stops at an error before filtering
//! the superblock row it was in (64 rows), and the loop filters reach 8 rows up from
//! there. So the exact rows end ROW_MARGIN above the start of the superblock row where the
//! two decodes part (measured, DESIGN E49: 0 wrong of 3551 holes; "8 rows less" was wrong
//! 38 times, by up to 56 rows). The rows below are not shown (masked). The strips below a
//! hole are not touched by it.
//!
//! Layout 5 (PROTOCOL 10.2, DECISIONS E11) adds a preview in its own object before the
//! stream: the picture at a quarter of each side, a stream of one strip in the same format.
//! It is small (PREVIEW_SHARE of the bytes) and gets as much again in repair, so it
//! usually arrives when the picture does not; the receiver shows it scaled up wherever the
//! picture's rows are not exact (DESIGN E51).

use crate::av1;

/// The most strips (the header's 4 bits).
pub const MAX_STRIPS: usize = 15;
/// AV1's superblock: dav1d filters a decoded superblock row only when the next one is
/// done, so after an error the rows of the row it stopped in are not final.
pub const SUPERBLOCK: usize = 64;
/// Rows above that superblock row the loop filters (deblocking, CDEF, restoration) still
/// change. Receiver behaviour, measured (DESIGN E49).
pub const ROW_MARGIN: usize = 8;
/// A strip's first bytes, its headers (delimiter, padding, sequence header, frame header): with a
/// hole there nothing of the strip is shown. The headers end near byte 30; the rest is margin.
const HEAD_BYTES: usize = 40;
/// The bytes every strip starts with, before its index and count.
const START: [u8; 4] = [0x12, 0x00, 0x7A, 0x02];
/// The two fillers of unknown bytes: different in every bit, so the two decodes part
/// where the data stops being known.
const FILLERS: [u8; 2] = [0x00, 0xFF];

/// The strips' height for a picture of `height` rows in `n` strips.
pub fn strip_height(height: usize, n: usize) -> usize {
    8 * height.div_ceil(8 * n.max(1))
}

/// Whether `n` strips are valid for this height: 1..=15 and none of them only filling.
pub fn strips_valid(height: usize, n: usize) -> bool {
    (1..=MAX_STRIPS).contains(&n) && height > 0 && (n - 1) * strip_height(height, n) < height
}

/// Encodes an RGB picture (8 bits each, row after row) as codec 3's stream: `n` strips,
/// `quality` 1..100 (ravif's scale), speed 6, every strip in one thread with one tile (the
/// same input gives the same bytes on every machine with the same encoder version); the
/// strips are encoded side by side on up to `threads` threads.
pub fn encode(rgb: &[u8], width: usize, height: usize, quality: f32, n: usize, threads: usize) -> Result<Vec<u8>, String> {
    if rgb.len() != width * height * 3 || width == 0 {
        return Err("RGB size does not match".into());
    }
    if !strips_valid(height, n) {
        return Err(format!("{n} strips do not fit {height} rows"));
    }
    let s = strip_height(height, n);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<Result<Vec<u8>, String>>> = (0..n).map(|_| None).collect();
    let results = std::sync::Mutex::new(&mut out);
    std::thread::scope(|sc| {
        for _ in 0..threads.clamp(1, n) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let r = encode_strip(rgb, width, height, s, i, n, quality);
                results.lock().unwrap()[i] = Some(r);
            });
        }
    });
    let mut stream = Vec::new();
    for r in out {
        stream.extend(r.expect("every strip encoded")?);
    }
    Ok(stream)
}

/// One strip: rows i*S .. (i+1)*S (the last row repeated past the picture), as an AV1
/// still with the padding OBU [i, n] after its temporal delimiter.
fn encode_strip(rgb: &[u8], width: usize, height: usize, s: usize, i: usize, n: usize, quality: f32) -> Result<Vec<u8>, String> {
    let px: Vec<rgb::RGB8> = (i * s..(i + 1) * s).flat_map(|r| {
        let r = r.min(height - 1);
        rgb[r * width * 3..(r + 1) * width * 3].chunks(3).map(|c| rgb::RGB8::new(c[0], c[1], c[2]))
    }).collect();
    let enc = ravif::Encoder::new().with_quality(quality.clamp(1.0, 100.0)).with_speed(6)
        .with_bit_depth(ravif::BitDepth::Eight).with_num_threads(Some(1));
    let avif = enc.encode_rgb(imgref::Img::new(&px[..], width, s)).map_err(|e| e.to_string())?;
    let obus = mdat(&avif.avif_file).ok_or("no AV1 data in ravif's output")?;
    if !obus.starts_with(&START[..2]) {
        return Err("ravif's AV1 data does not start with a temporal delimiter".into());
    }
    let mut out = Vec::with_capacity(obus.len() + 4);
    out.extend_from_slice(&START);
    out.extend_from_slice(&[i as u8, n as u8]);
    out.extend_from_slice(&obus[2..]);
    Ok(out)
}

/// A whole picture as an AVIF file (ravif, 4:4:4, speed 6, all cores): how a sealed or
/// signed AV1 picture is sent (inside a wrapped file, PROTOCOL 11: whole or nothing, so no
/// strips), and a file any AVIF viewer opens.
pub fn encode_avif(rgb: &[u8], width: usize, height: usize, quality: f32) -> Result<Vec<u8>, String> {
    if rgb.len() != width * height * 3 || width == 0 {
        return Err("RGB size does not match".into());
    }
    let px: Vec<rgb::RGB8> = rgb.chunks(3).map(|c| rgb::RGB8::new(c[0], c[1], c[2])).collect();
    let enc = ravif::Encoder::new().with_quality(quality.clamp(1.0, 100.0)).with_speed(6)
        .with_bit_depth(ravif::BitDepth::Eight);
    Ok(enc.encode_rgb(imgref::Img::new(&px[..], width, height)).map_err(|e| e.to_string())?.avif_file)
}

/// Whether these bytes are an AVIF file (its `ftyp` box names the brand avif).
pub fn is_avif(file: &[u8]) -> bool {
    file.len() >= 12 && &file[4..8] == b"ftyp" && &file[8..12] == b"avif"
}

/// An AVIF file's picture: (width, height, RGB). The AV1 data of its top-level `mdat` box
/// decoded by dav1d, at most header::MAX_PIXELS (a file from the air: any size claimed is
/// capped before decoding). Made for the files [`encode_avif`] writes (one still, no alpha).
pub fn decode_avif(file: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if !is_avif(file) {
        return None;
    }
    let p = av1::decode(mdat(file)?, false, crate::header::MAX_PIXELS as usize)?;
    Some((p.width, p.height, p.to_rgb()))
}

/// The payload of the top-level `mdat` box of an AVIF (ISO BMFF) file: the AV1 OBUs.
fn mdat(file: &[u8]) -> Option<&[u8]> {
    let mut i = 0usize;
    while i + 8 <= file.len() {
        let size32 = u32::from_be_bytes(file[i..i + 4].try_into().ok()?) as usize;
        let (head, size) = match size32 {
            0 => (8, file.len() - i),
            1 => (16, u64::from_be_bytes(file.get(i + 8..i + 16)?.try_into().ok()?) as usize),
            s => (8, s),
        };
        if size < head || i.checked_add(size)? > file.len() {
            return None;
        }
        if &file[i + 4..i + 8] == b"mdat" {
            return Some(&file[i + head..i + size]);
        }
        i += size;
    }
    None
}

/// An OBU header at `at`: (type, length of its header with the size field, total length
/// of the OBU), if its bytes are there.
fn obu_at(d: &[u8], at: usize) -> Option<(u8, usize, usize)> {
    let h = *d.get(at)?;
    if h & 0x80 != 0 || h & 0x02 == 0 {
        return None; // forbidden bit, or no size field (Phonon's OBUs always have one)
    }
    let mut pos = at + 1 + usize::from(h & 0x04 != 0);
    let mut size = 0usize;
    for k in 0..8 {
        let b = *d.get(pos)?;
        pos += 1;
        size |= ((b & 0x7F) as usize) << (7 * k);
        if b & 0x80 == 0 {
            return Some(((h >> 3) & 0x0F, pos - at, (pos - at).checked_add(size)?));
        }
    }
    None
}

/// The strips of a complete stream: (start, length) for strips 0..n in order, or why not.
pub fn split(stream: &[u8], n: usize) -> Result<Vec<(usize, usize)>, String> {
    let mut strips: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    while at < stream.len() {
        let (t, _, len) = obu_at(stream, at).ok_or("a broken OBU")?;
        if at + len > stream.len() {
            return Err("an OBU runs past the end".into());
        }
        if t == 2 {
            // a temporal delimiter starts a strip: the padding OBU [i, n] must follow
            if stream.get(at..at + 6) != Some(&[START[0], START[1], START[2], START[3], strips.len() as u8, n as u8][..]) {
                return Err(format!("strip {} does not start as codec 3's strips do", strips.len()));
            }
            strips.push((at, 0));
        } else if strips.is_empty() {
            return Err("data before the first strip".into());
        }
        at += len;
        let last = strips.last_mut().unwrap();
        last.1 = at - last.0;
    }
    if strips.len() != n {
        return Err(format!("{} strips, the header says {n}", strips.len()));
    }
    Ok(strips)
}

/// A received picture: RGB (8 bits each, row after row; rows not known are mid-grey) and
/// which rows are exact.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub exact: Vec<bool>,
}

impl Picture {
    pub fn complete(&self) -> bool {
        self.exact.iter().all(|&e| e)
    }
}

/// What a strip gave last time: re-decoded only when more of its bytes are known.
#[derive(Clone, Debug, Default)]
struct StripCache {
    start: Option<usize>,
    known: usize,
    /// rows of this strip that are exact (from its top), and their RGB
    rows: usize,
    rgb: Vec<u8>,
}

/// Builds the picture of one transmission as its bytes arrive (complete or with holes).
/// Each update decodes only the strips whose known bytes changed (RULES 1).
#[derive(Clone, Debug)]
pub struct Assembler {
    width: usize,
    height: usize,
    n: usize,
    s: usize,
    strips: Vec<StripCache>,
}

impl Assembler {
    /// None when the size or the strip count are not valid (refused before any memory).
    pub fn new(width: usize, height: usize, n: usize) -> Option<Assembler> {
        if width == 0 || width * height > crate::header::MAX_PIXELS as usize || !strips_valid(height, n) {
            return None;
        }
        Some(Assembler { width, height, n, s: strip_height(height, n), strips: vec![StripCache::default(); n] })
    }

    /// The picture from the stream's bytes; `known[i]` says whether byte i arrived (all true
    /// for a complete stream). Unknown bytes may hold anything.
    pub fn update(&mut self, stream: &[u8], known: &[bool]) -> Picture {
        assert_eq!(stream.len(), known.len());
        let starts = self.starts(stream, known);
        for i in 0..self.n {
            let Some(start) = starts[i] else { continue };
            // the strip's end: its frame OBU's end if the sizes are known, else the next start
            let end = self.strip_end(stream, known, start)
                .or_else(|| starts[i + 1..].iter().flatten().next().copied())
                .unwrap_or(stream.len());
            if end < start {
                continue; // (the strips' starts out of order: not a stream our encoder makes)
            }
            let n_known = known[start..end].iter().filter(|&&k| k).count();
            let c = &self.strips[i];
            if c.start == Some(start) && c.known == n_known {
                continue; // nothing new for this strip
            }
            let (rows, rgb) = self.decode_strip(&stream[start..end], &known[start..end]);
            // never lose rows a strip had (a later, more damaged guess must not erase them)
            if rows >= self.strips[i].rows {
                self.strips[i] = StripCache { start: Some(start), known: n_known, rows, rgb };
            }
        }
        self.picture()
    }

    /// Where each strip starts: the 6 bytes [12 00 7A 02 i n] all known.
    fn starts(&self, d: &[u8], known: &[bool]) -> Vec<Option<usize>> {
        let mut starts = vec![None; self.n];
        let mut at = 0;
        while at + 6 <= d.len() {
            if d[at..at + 4] == START && known[at..at + 6].iter().all(|&k| k)
                && d[at + 5] as usize == self.n && (d[at + 4] as usize) < self.n
                && starts[d[at + 4] as usize].is_none() {
                starts[d[at + 4] as usize] = Some(at);
                at += 6;
            } else {
                at += 1;
            }
        }
        starts
    }

    /// The end of the strip starting at `start`, if every OBU header and size on the way
    /// (delimiter, padding, sequence header, frame) is known.
    fn strip_end(&self, d: &[u8], known: &[bool], start: usize) -> Option<usize> {
        let mut at = start;
        for _ in 0..4 {
            let (_, head, len) = obu_at(d, at)?;
            if !known.get(at..at + head)?.iter().all(|&k| k) {
                return None;
            }
            at += len;
        }
        (at <= d.len()).then_some(at)
    }

    /// (exact rows from the strip's top, their RGB).
    fn decode_strip(&self, data: &[u8], known: &[bool]) -> (usize, Vec<u8>) {
        let pixels = self.width * self.s;
        let rgb_of = |p: &av1::Planes| (p.width == self.width && p.height == self.s).then(|| p.to_rgb());
        if known.iter().all(|&k| k) {
            // every byte arrived: an error here is a real one, so no keep_partial
            return match av1::decode(data, false, pixels).as_ref().and_then(rgb_of) {
                Some(rgb) => (self.s, rgb),
                None => (0, Vec::new()),
            };
        }
        // a hole in the frame header: both decodes can end without an error and give the same flat
        // grey, which then counted as exact (audit a2-11: holes at 22, 23 and 28 bytes)
        if known.iter().take(HEAD_BYTES).any(|&k| !k) {
            return (0, Vec::new());
        }
        let fill = |f: u8| -> Vec<u8> { data.iter().zip(known).map(|(&b, &k)| if k { b } else { f }).collect() };
        let (Some(a), Some(b)) = (av1::decode(&fill(FILLERS[0]), true, pixels), av1::decode(&fill(FILLERS[1]), true, pixels)) else {
            return (0, Vec::new());
        };
        if (a.width, a.height) != (self.width, self.s) || (b.width, b.height) != (self.width, self.s) {
            return (0, Vec::new());
        }
        let w3 = self.width * 3;
        let (ra, rb) = (a.to_rgb(), b.to_rgb());
        let agree = (0..self.s).take_while(|&r| ra[r * w3..(r + 1) * w3] == rb[r * w3..(r + 1) * w3]).count();
        let rows = if agree == self.s { self.s } else { (agree / SUPERBLOCK * SUPERBLOCK).saturating_sub(ROW_MARGIN) };
        (rows, ra)
    }

    fn picture(&self) -> Picture {
        let w3 = self.width * 3;
        let mut rgb = vec![128u8; w3 * self.height];
        let mut exact = vec![false; self.height];
        for (i, c) in self.strips.iter().enumerate() {
            for r in 0..c.rows {
                let y = i * self.s + r;
                if y >= self.height {
                    break;
                }
                rgb[y * w3..(y + 1) * w3].copy_from_slice(&c.rgb[r * w3..(r + 1) * w3]);
                exact[y] = true;
            }
        }
        Picture { width: self.width, height: self.height, rgb, exact }
    }
}

/// Transmitter policy (DESIGN E51): the preview of layout 5 gets about this share of the
/// picture's bytes (and as much again in repair symbols, tx::object_repairs).
pub const PREVIEW_SHARE: f64 = 0.025;

/// The preview's size for a picture (PROTOCOL 10.2): a quarter on each side, rounded up.
pub fn preview_size(width: usize, height: usize) -> (usize, usize) {
    (width.div_ceil(4), height.div_ceil(4))
}

/// The picture shrunk to its preview size: each preview pixel the mean of the (up to) 4 x 4
/// pixels it covers. Transmitter policy (any preview of the right size is valid).
pub fn downscale(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (pw, ph) = preview_size(width, height);
    let mut out = Vec::with_capacity(pw * ph * 3);
    for py in 0..ph {
        let ys = 4 * py..(4 * py + 4).min(height);
        for px in 0..pw {
            let xs = 4 * px..(4 * px + 4).min(width);
            let n = (ys.len() * xs.len()) as u32;
            for c in 0..3 {
                let sum: u32 = ys.clone().flat_map(|y| xs.clone().map(move |x| rgb[(y * width + x) * 3 + c] as u32)).sum();
                out.push(((sum + n / 2) / n) as u8);
            }
        }
    }
    out
}

/// The preview of layout 5 (PROTOCOL 10.2): the picture shrunk to its preview size, as a
/// stream of one strip, at the highest quality whose bytes stay within `target` (8 halvings
/// of 1..100: a preview is small, each try takes milliseconds); quality 1 if even that is
/// over.
pub fn encode_preview(rgb: &[u8], width: usize, height: usize, target: usize) -> Result<Vec<u8>, String> {
    if rgb.len() != width * height * 3 || width == 0 {
        return Err("RGB size does not match".into());
    }
    let (pw, ph) = preview_size(width, height);
    let small = downscale(rgb, width, height);
    let (mut lo, mut hi) = (1.0f32, 100.0f32);
    let mut best = encode(&small, pw, ph, lo, 1, 1)?;
    if best.len() > target {
        return Ok(best);
    }
    for _ in 0..7 {
        let q = (lo + hi) / 2.0;
        let s = encode(&small, pw, ph, q, 1, 1)?;
        if s.len() <= target {
            best = s;
            lo = q;
        } else {
            hi = q;
        }
    }
    Ok(best)
}

impl Picture {
    /// The rows that are not exact, filled from the decoded preview (a quarter-size picture
    /// of the same scene, layout 5) scaled up bilinearly; the exact rows stay as they are
    /// and `exact` is not changed. Receiver behaviour.
    pub fn fill_from_preview(&mut self, preview: &Picture) {
        let (pw, ph) = (preview.width, preview.height);
        if pw == 0 || ph == 0 || preview.rgb.len() != pw * ph * 3 {
            return;
        }
        // preview pixel i covers picture pixels 4i .. 4i+3: its centre is at 4i + 1.5
        let axis = |x: usize, n: usize| -> (usize, usize, f32) {
            let f = ((x as f32 - 1.5) / 4.0).clamp(0.0, (n - 1) as f32);
            let i = f.floor() as usize;
            (i, (i + 1).min(n - 1), f - i as f32)
        };
        let xs: Vec<(usize, usize, f32)> = (0..self.width).map(|x| axis(x, pw)).collect();
        for y in (0..self.height).filter(|&y| !self.exact[y]) {
            let (y0, y1, fy) = axis(y, ph);
            for (x, &(x0, x1, fx)) in xs.iter().enumerate() {
                for c in 0..3 {
                    let p = |yy: usize, xx: usize| preview.rgb[(yy * pw + xx) * 3 + c] as f32;
                    let top = p(y0, x0) * (1.0 - fx) + p(y0, x1) * fx;
                    let bottom = p(y1, x0) * (1.0 - fx) + p(y1, x1) * fx;
                    self.rgb[(y * self.width + x) * 3 + c] = (top * (1.0 - fy) + bottom * fy).round() as u8;
                }
            }
        }
    }
}

/// The whole picture of a complete stream, or why not.
pub fn decode(stream: &[u8], width: usize, height: usize, n: usize) -> Result<Picture, String> {
    split(stream, n)?;
    let mut a = Assembler::new(width, height, n).ok_or("size or strip count not valid")?;
    let p = a.update(stream, &vec![true; stream.len()]);
    if !p.complete() {
        return Err("a strip did not decode".into());
    }
    Ok(p)
}
