//! JBIG2 generic region coding (ITU-T T.88, 6.2 and Annex E), lossless: one picture of
//! 1-bit pixels -> one arithmetic-coded payload, and back. Codec 4 (bilevel_picture.rs,
//! PROTOCOL 10.3, DECISIONS E12) sends these payloads; DESIGN E52 has the measurements.
//!
//! How it works: every pixel is predicted from 16 neighbours already sent (the "context",
//! template 0). Each of the 65536 contexts keeps its own estimate "here a white (or black)
//! pixel is usual, this surely"; the arithmetic coder then spends a tiny part of a bit on an
//! expected pixel and several bits on a surprise. The decoder sees the same neighbours, so it
//! keeps the same estimates and nothing about them is sent.
//!
//! Only the generic region: no symbol dictionary. Its lossy use replaces a character by a
//! similar one (the Xerox copiers of 2013 changed digits), which a message must never do.
//!
//! The payload ends with FF AC, and inside it an FF is never followed by a byte above 8F (the
//! coder's bit stuffing): so FF AC is a mark a receiver can search for after a hole.

/// A 1-bit picture, one byte per pixel: 1 = black (JBIG2's convention), 0 = white.
#[derive(Clone, PartialEq, Debug)]
pub struct Bitmap {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Bitmap {
    pub fn new(w: usize, h: usize) -> Self {
        Bitmap { w, h, px: vec![0; w * h] }
    }
    pub fn row(&self, y: usize) -> &[u8] {
        &self.px[y * self.w..(y + 1) * self.w]
    }
    /// Rows `from .. to` as a picture of their own (a strip).
    pub fn rows(&self, from: usize, to: usize) -> Bitmap {
        Bitmap { w: self.w, h: to - from, px: self.px[from * self.w..to * self.w].to_vec() }
    }
}

/// What every payload ends with.
pub const END: [u8; 2] = [0xFF, 0xAC];

/// T.88 Table E.1: (probability of the less probable symbol, next state after a more
/// probable one, after a less probable one, swap the two symbols).
#[rustfmt::skip]
const QE: [(u32, u8, u8, bool); 47] = [
    (0x5601, 1, 1, true), (0x3401, 2, 6, false), (0x1801, 3, 9, false), (0x0AC1, 4, 12, false),
    (0x0521, 5, 29, false), (0x0221, 38, 33, false), (0x5601, 7, 6, true), (0x5401, 8, 14, false),
    (0x4801, 9, 14, false), (0x3801, 10, 14, false), (0x3001, 11, 17, false), (0x2401, 12, 18, false),
    (0x1C01, 13, 20, false), (0x1601, 29, 21, false), (0x5601, 15, 14, true), (0x5401, 16, 14, false),
    (0x5101, 17, 15, false), (0x4801, 18, 16, false), (0x3801, 19, 17, false), (0x3401, 20, 18, false),
    (0x3001, 21, 19, false), (0x2801, 22, 19, false), (0x2401, 23, 20, false), (0x2201, 24, 21, false),
    (0x1C01, 25, 22, false), (0x1801, 26, 23, false), (0x1601, 27, 24, false), (0x1401, 28, 25, false),
    (0x1201, 29, 26, false), (0x1101, 30, 27, false), (0x0AC1, 31, 28, false), (0x09C1, 32, 29, false),
    (0x08A1, 33, 30, false), (0x0521, 34, 31, false), (0x0441, 35, 32, false), (0x02A1, 36, 33, false),
    (0x0221, 37, 34, false), (0x0141, 38, 35, false), (0x0111, 39, 36, false), (0x0085, 40, 37, false),
    (0x0049, 41, 38, false), (0x0025, 42, 39, false), (0x0015, 43, 40, false), (0x0009, 44, 41, false),
    (0x0005, 45, 42, false), (0x0001, 45, 43, false), (0x5601, 46, 46, false),
];

/// A context's state: the index into QE and the symbol that is more probable now.
#[derive(Clone, Copy, Default)]
struct State {
    i: u8,
    mps: u8,
}

/// The MQ encoder, T.88 Annex E.2 (the software conventions, Figures E.3 - E.12).
struct Encoder {
    a: u32,
    c: u32,
    ct: u32,
    /// out[0] is a dummy: a carry may go into the byte before the first one; it never does.
    out: Vec<u8>,
}

impl Encoder {
    fn new() -> Self {
        Encoder { a: 0x8000, c: 0, ct: 12, out: vec![0] }
    }

    fn encode(&mut self, st: &mut State, bit: u8) {
        let (qe, nmps, nlps, switch) = QE[st.i as usize];
        self.a -= qe;
        if bit == st.mps {
            if self.a & 0x8000 != 0 {
                self.c += qe;
                return;
            }
            if self.a < qe { self.a = qe } else { self.c += qe }
            st.i = nmps;
        } else {
            if self.a < qe { self.c += qe } else { self.a = qe }
            if switch { st.mps ^= 1 }
            st.i = nlps;
        }
        loop {
            self.a <<= 1;
            self.c <<= 1;
            self.ct -= 1;
            if self.ct == 0 { self.byte_out() }
            if self.a & 0x8000 != 0 { break }
        }
    }

    fn byte_out(&mut self) {
        let last = self.out.last_mut().expect("the dummy byte is always there");
        if *last != 0xFF && self.c >= 0x800_0000 {
            *last += 1;             // the carry
            if *last == 0xFF { self.c &= 0x7FF_FFFF }
        }
        // after an FF only 7 bits go into the next byte, so a later carry has a place and
        // FF is never followed by a byte above 8F
        if *last == 0xFF {
            self.out.push((self.c >> 20) as u8);
            self.c &= 0xF_FFFF;
            self.ct = 7;
        } else {
            self.out.push((self.c >> 19) as u8);
            self.c &= 0x7_FFFF;
            self.ct = 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        let top = self.c + self.a;
        self.c |= 0xFFFF;
        if self.c >= top { self.c -= 0x8000 }
        self.c <<= self.ct;
        self.byte_out();
        self.c <<= self.ct;
        self.byte_out();
        if *self.out.last().expect("not empty") != 0xFF { self.out.push(0xFF) }
        self.out.push(END[1]);
        self.out.remove(0);
        self.out
    }
}

/// The MQ decoder, T.88 Annex E.3, which also tells how far into the data it has looked.
struct Decoder<'a> {
    data: &'a [u8],
    a: u32,
    c: u32,
    ct: u32,
    pos: usize,
    /// One past the last byte that had any influence so far.
    seen: usize,
}

impl<'a> Decoder<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut d = Decoder { data, a: 0x8000, c: 0, ct: 0, pos: 0, seen: 0 };
        d.c = (d.byte(0) as u32) << 16;
        d.byte_in();
        d.c <<= 7;
        d.ct -= 7;
        d
    }

    fn byte(&mut self, at: usize) -> u8 {
        self.seen = self.seen.max(at + 1);
        self.data.get(at).copied().unwrap_or(0xFF)
    }

    fn byte_in(&mut self) {
        if self.byte(self.pos) == 0xFF {
            let next = self.byte(self.pos + 1);
            if next > 0x8F {        // the end mark: feed ones, stay here
                self.c += 0xFF00;
                self.ct = 8;
            } else {
                self.pos += 1;
                self.c += (next as u32) << 9;
                self.ct = 7;
            }
        } else {
            self.pos += 1;
            self.c += (self.byte(self.pos) as u32) << 8;
            self.ct = 8;
        }
    }

    fn decode(&mut self, st: &mut State) -> u8 {
        let (qe, nmps, nlps, switch) = QE[st.i as usize];
        self.a -= qe;
        let lps_side = (self.c >> 16) < qe;
        if !lps_side {
            self.c -= qe << 16;
            if self.a & 0x8000 != 0 { return st.mps }
        }
        // "conditional exchange": the smaller interval is always the less probable symbol's
        let is_mps = if lps_side { self.a < qe } else { self.a >= qe };
        if lps_side { self.a = qe }
        let bit = if is_mps { st.mps } else { 1 - st.mps };
        if is_mps {
            st.i = nmps;
        } else {
            if switch { st.mps ^= 1 }
            st.i = nlps;
        }
        while self.a & 0x8000 == 0 {
            if self.ct == 0 { self.byte_in() }
            self.a <<= 1;
            self.c <<= 1;
            self.ct -= 1;
        }
        bit
    }
}

/// Walks one row and gives each pixel's context: 5 pixels two rows up, 7 one row up, 4 to the
/// left (T.88 Figure 3 with the adaptive pixels at their default places). Outside = white.
struct Context {
    up2: u32,
    up1: u32,
    left: u32,
}

impl Context {
    fn start(up2: &[u8], up1: &[u8]) -> Self {
        let at = |r: &[u8], x: usize| r.get(x).copied().unwrap_or(0) as u32;
        Context { up2: at(up2, 0) << 1 | at(up2, 1), up1: at(up1, 0) << 2 | at(up1, 1) << 1 | at(up1, 2), left: 0 }
    }
    fn at(&mut self, up2: &[u8], up1: &[u8], x: usize) -> usize {
        self.up2 = (self.up2 << 1 | up2.get(x + 2).copied().unwrap_or(0) as u32) & 0x1F;
        self.up1 = (self.up1 << 1 | up1.get(x + 3).copied().unwrap_or(0) as u32) & 0x7F;
        (self.up2 << 11 | self.up1 << 4 | self.left) as usize
    }
    fn push(&mut self, bit: u8) {
        self.left = (self.left << 1 | bit as u32) & 0xF;
    }
}

/// One picture -> its payload (ends with FF AC). T.88's options: template 0, the adaptive
/// pixels at their default places, no typical prediction (it saved nothing, DESIGN E52).
pub fn encode(b: &Bitmap) -> Vec<u8> {
    let mut states = vec![State::default(); 1 << 16];
    let mut e = Encoder::new();
    let white = vec![0u8; b.w];
    for y in 0..b.h {
        let up1 = if y >= 1 { b.row(y - 1) } else { &white };
        let up2 = if y >= 2 { b.row(y - 2) } else { &white };
        let mut cx = Context::start(up2, up1);
        for (x, &p) in b.row(y).iter().enumerate() {
            e.encode(&mut states[cx.at(up2, up1, x)], p);
            cx.push(p);
        }
    }
    e.finish()
}

/// Decodes a w x h picture from the first bytes of a payload. Returns the picture and, for
/// each of its exact rows from the top, how many payload bytes that row and the rows above
/// it need. A row is exact when it depends on `data` only, not on anything past its end; the
/// first row that is not ends the work (the rows below stay white). A payload with its end
/// mark gives all h rows. Any bytes are safe to decode: the work is bounded by w x h.
pub fn decode_rows(data: &[u8], w: usize, h: usize) -> (Bitmap, Vec<usize>) {
    let mut states = vec![State::default(); 1 << 16];
    let mut d = Decoder::new(data);
    let mut b = Bitmap::new(w, h);
    let white = vec![0u8; w];
    let mut needs = Vec::with_capacity(h);
    // past the end mark the decoder feeds itself ones (T.88 E.3.4): nothing is missing
    let whole = data.ends_with(&END);
    for y in 0..h {
        let (above, rest) = b.px.split_at_mut(y * w);
        let up1 = if y >= 1 { &above[(y - 1) * w..] } else { &white[..] };
        let up2 = if y >= 2 { &above[(y - 2) * w..(y - 1) * w] } else { &white[..] };
        let row = &mut rest[..w];
        let mut cx = Context::start(up2, up1);
        for (x, p) in row.iter_mut().enumerate() {
            *p = d.decode(&mut states[cx.at(up2, up1, x)]);
            cx.push(*p);
        }
        if !whole && d.seen > data.len() {
            row.fill(0);
            break;
        }
        needs.push(d.seen.min(data.len()));
    }
    (b, needs)
}

/// [`decode_rows`] without the bytes per row: the picture and the number of its exact rows.
pub fn decode(data: &[u8], w: usize, h: usize) -> (Bitmap, usize) {
    let (b, needs) = decode_rows(data, w, h);
    (b, needs.len())
}

/// The first bytes of a .jb2 file (T.88 D.4.1), then: sequential, one page.
const MAGIC: [u8; 13] = [0x97, b'J', b'B', b'2', 0x0D, 0x0A, 0x1A, 0x0A, 0x01, 0, 0, 0, 1];
/// Page information segment: number 0, type 48, page 1, 19 bytes.
const PAGE: [u8; 11] = [0, 0, 0, 0, 48, 0, 1, 0, 0, 0, 19];
/// Immediate lossless generic region segment: number 1, type 39, page 1 (its length follows).
const REGION: [u8; 7] = [0, 0, 0, 1, 39, 0, 1];
/// The region: at 0, 0; OR; template 0 with the default adaptive pixels.
const REGION_FLAGS: [u8; 18] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0xFF, 0xFD, 0xFF, 2, 0xFE, 0xFE, 0xFE];
/// End of page (number 2, type 49) and end of file (number 3, type 51), both empty.
const TAIL: [u8; 22] = [0, 0, 0, 2, 49, 0, 1, 0, 0, 0, 0, 0, 0, 0, 3, 51, 0, 0, 0, 0, 0, 0];

/// A picture as a .jb2 file any JBIG2 reader opens (T.88 Annex D.1): how a sealed or signed
/// black-and-white picture is sent (whole or nothing, so no strips).
pub fn to_file(b: &Bitmap) -> Vec<u8> {
    let payload = encode(b);
    let (w, h) = ((b.w as u32).to_be_bytes(), (b.h as u32).to_be_bytes());
    let length = (8 + REGION_FLAGS.len() as u32 + payload.len() as u32).to_be_bytes();
    // the page: size, no resolution, "lossless", not striped
    [&MAGIC[..], &PAGE, &w, &h, &[0; 8], &[1], &[0; 2],
     &REGION, &length, &w, &h, &REGION_FLAGS, &payload, &TAIL].concat()
}

/// Whether these bytes are a .jb2 file.
pub fn is_file(file: &[u8]) -> bool {
    file.starts_with(&MAGIC[..8])
}

/// The picture of a .jb2 file made by [`to_file`], at most `max_pixels`. None for any other
/// JBIG2 file (symbols, halftones, several regions): it stays a file to save.
pub fn from_file(file: &[u8], max_pixels: usize) -> Option<Bitmap> {
    let rest = file.strip_prefix(&MAGIC)?.strip_prefix(&PAGE)?;
    let size = rest.get(..8)?;
    let region = rest.get(19..)?.strip_prefix(&REGION)?;
    let length = u32::from_be_bytes(region.get(..4)?.try_into().ok()?) as usize;
    let region = region.get(4..)?.get(..length)?;
    let payload = region.strip_prefix(size)?.strip_prefix(&REGION_FLAGS)?;
    let side = |at: usize| Some(u32::from_be_bytes(size[at..at + 4].try_into().ok()?) as usize);
    let (w, h) = (side(0)?, side(4)?);
    if w == 0 || h == 0 || w.checked_mul(h)? > max_pixels {
        return None;
    }
    let (b, rows) = decode(payload, w, h);
    (rows == h).then_some(b)
}
