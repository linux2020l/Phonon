//! Codec 4: a black-and-white picture (a document, a scheme, a map) in strips, lossless
//! (PROTOCOL 10.3, DECISIONS E12). Layout 4 as codec 3's (av1_picture.rs): the same strip
//! heights, one byte stream, one fountain code over the whole picture. A strip is
//!
//! ```text
//! i N                  the strip's index (0-based) and the number of strips
//! ..  FF AC            its rows as one JBIG2 generic region payload (jbig2.rs)
//! ```
//!
//! FF AC ends every payload and never occurs inside one (the coder's bit stuffing), so after
//! a hole a receiver looks for FF AC and reads from the two bytes behind it which strip
//! starts there. The decoder knows how far into the bytes each row reached, so the rows that
//! do not depend on the hole are known exactly, with one decode (DESIGN E52: 0 wrong of 320
//! holes).
//!
//! Colour -> black and white is the transmitter's business ([`threshold`]): every pixel is
//! compared with the mean around it, because one threshold for a whole photograph turns its
//! darker side black.

use crate::av1_picture::{strip_height, strips_valid, Picture};
use crate::jbig2::{self, Bitmap, END};

/// How [`threshold`] is asked to work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threshold {
    /// a pixel is black when it is this many percent darker than the mean around it
    /// (1..=50; 15 = Bradley and Roth 2007, the default)
    pub dark: u32,
    /// first a 3 x 3 median: grain and dust disappear (a photo: 25-50 % fewer bytes), but so
    /// do lines one pixel wide
    pub clean: bool,
}

impl Default for Threshold {
    fn default() -> Self {
        Threshold { dark: 15, clean: false }
    }
}

/// An RGB picture in black and white. Transmitter policy. The mean is over a square of
/// 1/8 of the width around the pixel, from a table of sums (the same work for any square).
pub fn threshold(rgb: &[u8], w: usize, h: usize, t: Threshold) -> Bitmap {
    assert_eq!(rgb.len(), w * h * 3);
    // luma with JPEG's weights, in 1/256
    let mut grey: Vec<u8> = rgb.chunks_exact(3)
        .map(|c| ((77 * c[0] as u32 + 150 * c[1] as u32 + 29 * c[2] as u32 + 128) >> 8) as u8).collect();
    if t.clean {
        grey = median3(&grey, w, h);
    }
    // sums[y][x] = the sum of all pixels above y and left of x
    let mut sums = vec![0u64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0u64;
        for x in 0..w {
            row += grey[y * w + x] as u64;
            sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1] + row;
        }
    }
    let r = (w / 16).max(1);
    let keep = 100 - t.dark.clamp(1, 50) as u64;
    let mut b = Bitmap::new(w, h);
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r) * (w + 1), (y + r + 1).min(h) * (w + 1));
        let rows = ((y1 - y0) / (w + 1)) as u64;
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let sum = sums[y1 + x1] + sums[y0 + x0] - sums[y0 + x1] - sums[y1 + x0];
            // grey < (sum / area) * keep %, without a division
            b.px[y * w + x] = (grey[y * w + x] as u64 * rows * (x1 - x0) as u64 * 100 < sum * keep) as u8;
        }
    }
    b
}

/// Whether a picture is probably a document (print, writing, a scheme on paper), so that the
/// apps can offer codec 4. Transmitter policy; only a suggestion, so it is strict: 2 of
/// 899 ordinary photos pass, and a page with much around it does not (DESIGN E53).
///
/// The picture is cut into square cells (24 pixels at 1280). A cell's paper is its 80th
/// percentile of brightness. Two shares decide: `flat`, the pixels within 6 % of their
/// cell's paper, and `print`, the cells with some ink on mostly flat paper. A clear sky is
/// flat too but has no print; leaves have dark spots but no flat paper between them. A
/// colourful picture (the test card) would lose its colours: never offered.
pub fn looks_like_document(rgb: &[u8], w: usize, h: usize) -> bool {
    assert_eq!(rgb.len(), w * h * 3);
    let n = (24 * w.max(h) / 1280).max(8);
    if w < n || h < n {
        return false;
    }
    let (mut flat, mut print, mut pixels, mut cells) = (0usize, 0usize, 0usize, 0usize);
    let mut colour = [0usize; 256]; // how many pixels have this max - min of R, G, B
    let mut cell: Vec<u32> = Vec::with_capacity(n * n);
    for y in (0..=h - n).step_by(n) {
        for x in (0..=w - n).step_by(n) {
            cell.clear();
            for row in y..y + n {
                for c in rgb[(row * w + x) * 3..(row * w + x + n) * 3].chunks_exact(3) {
                    cell.push((77 * c[0] as u32 + 150 * c[1] as u32 + 29 * c[2] as u32) >> 8);
                    colour[(c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])) as usize] += 1;
                }
            }
            let at = cell.len() * 4 / 5;
            let paper = (*cell.select_nth_unstable(at).1).max(1);
            // |pixel / paper - 1| < percent
            let near = |percent: u32| cell.iter().filter(|&&g| g.abs_diff(paper) * 100 < paper * percent).count();
            let ink = cell.iter().filter(|&&g| g * 100 < paper * 75).count();
            flat += near(6);
            let some_ink = ink * 100 > cell.len() * 2 && ink * 100 < cell.len() * 45;
            print += (some_ink && near(8) * 100 > cell.len() * 45) as usize;
            pixels += cell.len();
            cells += 1;
        }
    }
    let mut below = 0;
    let median_colour = colour.iter().position(|&k| { below += k; below * 2 >= pixels }).unwrap_or(0);
    let (flat, print) = (flat as f64 / pixels as f64, print as f64 / cells as f64);
    median_colour <= 40 && flat + print >= 1.05
}

/// The median of each pixel's 3 x 3 neighbourhood (the edge pixels repeated outside).
fn median3(a: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(a.len());
    for y in 0..h {
        let rows = [y.saturating_sub(1), y, (y + 1).min(h - 1)];
        for x in 0..w {
            let cols = [x.saturating_sub(1), x, (x + 1).min(w - 1)];
            let mut v = [0u8; 9];
            for (k, p) in v.iter_mut().enumerate() {
                *p = a[rows[k / 3] * w + cols[k % 3]];
            }
            out.push(*v.select_nth_unstable(4).1);
        }
    }
    out
}

/// The picture as codec 4's stream of `n` strips. The same picture always gives the same
/// bytes.
pub fn encode(b: &Bitmap, n: usize) -> Result<Vec<u8>, String> {
    if b.w == 0 || b.px.len() != b.w * b.h {
        return Err("picture size does not match".into());
    }
    if !strips_valid(b.h, n) {
        return Err(format!("{n} strips do not fit {} rows", b.h));
    }
    let s = strip_height(b.h, n);
    let mut stream = Vec::new();
    for i in 0..n {
        stream.extend([i as u8, n as u8]);
        stream.extend(jbig2::encode(&b.rows(i * s, ((i + 1) * s).min(b.h))));
    }
    Ok(stream)
}

/// What a strip gave last time: decoded again only when its known start got longer.
#[derive(Clone, Debug, Default)]
struct StripCache {
    known: usize,
    /// the strip's exact rows from its top, one byte per pixel
    px: Vec<u8>,
}

/// Builds the picture of one transmission as its bytes arrive, complete or with holes; only
/// the strips that got bytes they can use are decoded again (RULES 1).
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

    /// The picture from the stream's bytes; `known[i]` says whether byte i arrived. Rows not
    /// known are mid-grey, as codec 3's.
    pub fn update(&mut self, stream: &[u8], known: &[bool]) -> Picture {
        assert_eq!(stream.len(), known.len());
        for (i, start) in self.starts(stream, known) {
            let got = known[start..].iter().take_while(|&&k| k).count();
            let mut data = &stream[start..start + got];
            if let Some(end) = data.windows(2).position(|m| m == END) {
                data = &data[..end + 2];
            }
            // (a strip's known start only grows: the rows it gave are never lost)
            if data.len() <= self.strips[i].known {
                continue;
            }
            let rows = self.s.min(self.height - i * self.s);
            let (b, exact) = jbig2::decode(data, self.width, rows);
            self.strips[i] = StripCache { known: data.len(), px: b.px[..exact * self.width].to_vec() };
        }
        self.picture()
    }

    /// (strip, where its payload starts), for every strip whose [i, N] can be trusted: at
    /// the stream's start, or right behind an end mark. Each strip at most once, in order.
    fn starts(&self, d: &[u8], known: &[bool]) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for at in 0..d.len().saturating_sub(1) {
            let mark = at.saturating_sub(2);
            if (at == 0 || (at >= 2 && d[mark..at] == END)) && known[mark..at + 2].iter().all(|&k| k) {
                let i = d[at] as usize;
                let next = out.last().map_or(0, |&(i, _)| i + 1);
                if d[at + 1] as usize == self.n && i < self.n && i >= next && (at > 0 || i == 0) {
                    out.push((i, at + 2));
                }
            }
        }
        out
    }

    fn picture(&self) -> Picture {
        let w = self.width;
        let mut rgb = vec![128u8; w * self.height * 3];
        let mut exact = vec![false; self.height];
        for (i, c) in self.strips.iter().enumerate() {
            let top = i * self.s;
            for (p, &black) in rgb[top * w * 3..].chunks_exact_mut(3).zip(&c.px) {
                p.fill(if black == 1 { 0 } else { 255 });
            }
            exact[top..top + c.px.len() / w].fill(true);
        }
        Picture { width: w, height: self.height, rgb, exact }
    }
}

/// The whole picture of a complete stream, or why not.
pub fn decode(stream: &[u8], width: usize, height: usize, n: usize) -> Result<Picture, String> {
    let mut a = Assembler::new(width, height, n).ok_or("size or strip count not valid")?;
    let p = a.update(stream, &vec![true; stream.len()]);
    if p.complete() { Ok(p) } else { Err("a strip is missing or not complete".into()) }
}

/// Black and white as RGB (0 or 255 each).
pub fn to_rgb(b: &Bitmap) -> Vec<u8> {
    b.px.iter().flat_map(|&p| [if p == 1 { 0 } else { 255 }; 3]).collect()
}
