//! Codec 4 (jbig2.rs, bilevel_picture.rs): the coder against an independent JBIG2 decoder,
//! the stream's form, whole and partial pictures. The key property, as codec 3's: a row
//! marked exact equals the sent picture's row, whatever is lost.

use phonon_core::bilevel_picture::{decode, encode, threshold, to_rgb, Assembler, Threshold};
use phonon_core::jbig2::{self, Bitmap};

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// White, black, noise of several densities, boxes; widths around a byte and a word.
fn pictures() -> Vec<Bitmap> {
    let mut rng = Rng(3);
    let mut all = Vec::new();
    for (w, h) in [(1, 1), (2, 3), (7, 9), (8, 8), (33, 5), (64, 40), (129, 70)] {
        for percent in [0, 100, 2, 50, 97] {
            let mut b = Bitmap::new(w, h);
            b.px.iter_mut().for_each(|p| *p = (rng.below(100) < percent) as u8);
            all.push(b);
        }
        all.push(boxes(w, h));
    }
    all
}

fn boxes(w: usize, h: usize) -> Bitmap {
    let mut b = Bitmap::new(w, h);
    for (i, p) in b.px.iter_mut().enumerate() {
        *p = ((i % w / 5 + i / w / 7) % 2) as u8;
    }
    b
}

/// A drawing-like picture: boxes with some noise (so that every strip has many bytes).
fn drawing(w: usize, h: usize) -> Bitmap {
    let (mut b, mut rng) = (boxes(w, h), Rng(9));
    b.px.iter_mut().for_each(|p| *p ^= (rng.below(40) == 0) as u8);
    b
}

/// Collects the pixels of the independent decoder.
struct Sink(Vec<u8>);
impl hayro_jbig2::Decoder for Sink {
    fn push_pixel(&mut self, black: bool) {
        self.0.push(black as u8)
    }
    fn push_pixel_chunk(&mut self, black: bool, chunks: u32) {
        self.0.resize(self.0.len() + 8 * chunks as usize, black as u8)
    }
    fn next_line(&mut self) {}
}

#[test]
fn round_trip_and_an_independent_decoder_agree() {
    for b in pictures() {
        assert_eq!(jbig2::decode(&jbig2::encode(&b), b.w, b.h), (b.clone(), b.h), "{}x{}", b.w, b.h);
        let file = jbig2::to_file(&b);
        assert!(jbig2::is_file(&file));
        assert_eq!(jbig2::from_file(&file, b.w * b.h).as_ref(), Some(&b));
        let mut sink = Sink(Vec::new());
        hayro_jbig2::Image::new(&file).expect("parse").decode(&mut sink).expect("decode");
        assert!(sink.0 == b.px, "hayro-jbig2 differs: {}x{}", b.w, b.h);
    }
}

#[test]
fn the_end_mark_is_only_at_the_end() {
    for b in pictures() {
        let p = jbig2::encode(&b);
        assert_eq!(p.windows(2).position(|m| m == jbig2::END), Some(p.len() - 2));
    }
}

#[test]
fn rows_before_a_cut_are_exact() {
    for b in pictures() {
        let p = jbig2::encode(&b);
        for cut in 0..p.len() {
            let (got, exact) = jbig2::decode(&p[..cut], b.w, b.h);
            assert_eq!(got.px[..exact * b.w], b.px[..exact * b.w]);
        }
    }
}

#[test]
fn files_from_the_air_are_refused_not_trusted() {
    let b = drawing(64, 40);
    let file = jbig2::to_file(&b);
    assert_eq!(jbig2::from_file(&file, 64 * 40 - 1), None, "over the cap");
    for cut in 0..file.len() - 22 {
        assert_eq!(jbig2::from_file(&file[..cut], 1 << 20), None, "cut at {cut}");
    }
    let mut rng = Rng(5);
    for _ in 0..500 {
        // any damage: a picture or none, never a panic or a big allocation
        let mut d = file.clone();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(d.len());
            d[at] = rng.below(256) as u8;
        }
        let _ = jbig2::from_file(&d, 1 << 20);
    }
}

#[test]
fn whole_pictures_in_every_strip_count() {
    // 133 rows: the last strip is lower than the others
    let b = drawing(101, 133);
    for n in 1..=15 {
        match encode(&b, n) {
            Ok(stream) => {
                let p = decode(&stream, b.w, b.h, n).unwrap();
                assert!(p.complete() && p.rgb == to_rgb(&b), "{n} strips");
            }
            Err(_) => assert!(!phonon_core::av1_picture::strips_valid(b.h, n), "{n} strips refused"),
        }
    }
    assert!(Assembler::new(101, 133, 0).is_none() && Assembler::new(0, 133, 1).is_none());
    assert!(Assembler::new(8193, 8193, 1).is_none(), "over the size cap");
}

#[test]
fn exact_rows_are_exact_whatever_is_lost() {
    let b = drawing(160, 240);
    let (want, mut rng) = (to_rgb(&b), Rng(17));
    let (mut rows, mut below_a_hole) = (0, 0);
    for n in [1, 4, 10] {
        let stream = encode(&b, n).unwrap();
        for _ in 0..60 {
            // 1-3 lost packets of 40 bytes; garbage in the holes, as unknown bytes may be
            let (mut d, mut known) = (stream.clone(), vec![true; stream.len()]);
            for _ in 0..1 + rng.below(3) {
                let at = rng.below(stream.len());
                for k in at..(at + 40).min(stream.len()) {
                    known[k] = false;
                    d[k] = rng.below(256) as u8;
                }
            }
            let p = Assembler::new(b.w, b.h, n).unwrap().update(&d, &known);
            assert!(!p.complete());
            for y in 0..b.h {
                let r = y * b.w * 3..(y + 1) * b.w * 3;
                if p.exact[y] {
                    assert_eq!(p.rgb[r.clone()], want[r], "{n} strips, row {y}");
                    rows += 1;
                } else {
                    assert!(p.rgb[r].iter().all(|&v| v == 128), "an unknown row is grey");
                }
            }
            below_a_hole += p.exact.windows(2).any(|e| !e[0] && e[1]) as usize;
        }
    }
    assert!(rows > 10_000 && below_a_hole > 80, "{rows} exact rows, {below_a_hole} times some below a hole");
}

#[test]
fn a_growing_stream_never_loses_rows() {
    let b = drawing(160, 240);
    let stream = encode(&b, 4).unwrap();
    let (mut a, mut known, mut rng) = (Assembler::new(b.w, b.h, 4).unwrap(), vec![false; stream.len()], Rng(23));
    let mut order: Vec<usize> = (0..stream.len().div_ceil(40)).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let mut before = 0;
    for k in order {
        let end = (k * 40 + 40).min(stream.len());
        known[k * 40..end].fill(true);
        let p = a.update(&stream, &known);
        let exact = p.exact.iter().filter(|&&e| e).count();
        assert!(exact >= before, "{before} -> {exact} rows");
        before = exact;
    }
    assert_eq!(before, b.h);
}

#[test]
fn garbage_streams_do_not_panic() {
    let mut rng = Rng(31);
    for _ in 0..200 {
        // few different values, so end marks and strip numbers do occur
        let d: Vec<u8> = (0..rng.below(400)).map(|_| [0xFF, 0xAC, 0, 1, 2, 3, 0x55][rng.below(7)]).collect();
        let known: Vec<bool> = d.iter().map(|_| rng.below(10) > 0).collect();
        Assembler::new(50, 60, 3).unwrap().update(&d, &known);
    }
}

#[test]
fn threshold_follows_the_light_and_cleans_dust() {
    // dark lines on paper whose light falls to a third from left to right, one grain of dust
    let (w, h) = (320, 64);
    let mut rgb = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let light = 240 - 160 * x / w;
            let v = if y % 16 < 3 { light / 3 } else if (x, y) == (200, 40) { 0 } else { light };
            rgb.extend([v as u8; 3]);
        }
    }
    let line = |y: usize| (y % 16 < 3) as u8;
    let plain = threshold(&rgb, w, h, Threshold::default());
    let dust = 40 * w + 200;
    assert!((0..w * h).all(|i| plain.px[i] == if i == dust { 1 } else { line(i / w) }));
    let clean = threshold(&rgb, w, h, Threshold { clean: true, ..Threshold::default() });
    assert!((0..w * h).all(|i| clean.px[i] == line(i / w)));
}

/// The document rule: a page of print in uneven light passes; an empty page, a smooth sky,
/// noise and the same page on coloured paper do not, nor does a picture smaller than a cell.
#[test]
fn looks_like_a_document() {
    use phonon_core::bilevel_picture::looks_like_document;
    let (w, h) = (640, 480);
    let grey = |f: &dyn Fn(usize, usize) -> f64| -> Vec<u8> {
        (0..w * h).flat_map(|i| [f(i % w, i / w) as u8; 3]).collect()
    };
    let light = |x: usize, y: usize| 230.0 - x as f64 * 0.1 - y as f64 * 0.05;
    let ink = |x: usize, y: usize| y % 18 < 8 && x % 9 < 6 && (x + y) % 4 == 0;
    let page = grey(&|x, y| if ink(x, y) { 40.0 } else { light(x, y) });
    assert!(looks_like_document(&page, w, h));
    assert!(!looks_like_document(&grey(&light), w, h), "an empty page or a sky");
    let mut rng = Rng(5);
    let noise: Vec<u8> = (0..w * h).flat_map(|_| [rng.below(256) as u8; 3]).collect();
    assert!(!looks_like_document(&noise, w, h));
    let yellow: Vec<u8> = page.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2] / 2]).collect();
    assert!(!looks_like_document(&yellow, w, h), "its colour would be lost");
    assert!(!looks_like_document(&[0; 75], 5, 5));
}
