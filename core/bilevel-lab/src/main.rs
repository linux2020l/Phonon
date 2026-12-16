//! bilevel-lab: black-and-white documents as JBIG2 generic regions in strips. How many bytes,
//! and what is left of the picture when packets are lost, before any repair (DESIGN E52; the
//! codec itself: phonon-core's jbig2.rs, bilevel_picture.rs). The pictures (P4 .pbm) come from python/lab/bilevel_pictures.py.
//!
//!     cargo run --release -- size  A.pbm B.pbm    bytes by strips, time (seconds)
//!     cargo run --release -- loss  A.pbm B.pbm    rows kept with lost packets (seconds)
//!     cargo run --release -- rule  A.pbm B.pbm    which rows before a hole are exact: the
//!                                                 decoder's own count against two fillers
//!
use phonon_core::bilevel_picture;
use phonon_core::jbig2::{self, Bitmap};
use std::time::Instant;

/// The bytes of a packet's symbol in the loss simulation.
const SYMBOL: usize = 120;

/// Fixed-seed random numbers (splitmix64): the same run gives the same table.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn read_pbm(path: &str) -> Result<Bitmap, String> {
    let d = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    // "P4 <width> <height> " then packed rows, the first pixel in the top bit, 1 = black
    let mut at = 0;
    let mut word = || {
        while d.get(at).is_some_and(|c| c.is_ascii_whitespace()) { at += 1 }
        let from = at;
        while d.get(at).is_some_and(|c| !c.is_ascii_whitespace()) { at += 1 }
        String::from_utf8_lossy(&d[from..at]).into_owned()
    };
    let (magic, w, h) = (word(), word(), word());
    let bad = || format!("{path}: not a P4 .pbm without comments");
    let (w, h): (usize, usize) = (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?);
    let bits = d.get(at + 1..).ok_or_else(bad)?;
    let stride = w.div_ceil(8);
    if magic != "P4" || w == 0 || h == 0 || w * h > 1 << 25 || bits.len() < stride * h { return Err(bad()) }
    let mut b = Bitmap::new(w, h);
    for y in 0..h {
        for x in 0..w { b.px[y * w + x] = bits[y * stride + x / 8] >> (7 - x % 8) & 1 }
    }
    Ok(b)
}

/// Strip height as in PROTOCOL 10.1, without the filling of the last strip.
fn strips(b: &Bitmap, n: usize) -> Vec<Bitmap> {
    let s = 8 * b.h.div_ceil(8 * n);
    (0..b.h).step_by(s).map(|y| b.rows(y, (y + s).min(b.h))).collect()
}

fn size(name: &str, b: &Bitmap) {
    let t = Instant::now();
    let one = jbig2::encode(b);
    let enc = t.elapsed();
    let t = Instant::now();
    let back = jbig2::decode(&one, b.w, b.h);
    let dec = t.elapsed();
    assert!(back == (b.clone(), b.h), "{name}: the round trip is not exact");
    print!("{name:18}{:>5}x{:<5}", b.w, b.h);
    for n in [1, 4, 8, 15] {
        print!("{:>9}", bilevel_picture::encode(b, n).map_or("-".into(), |s| s.len().to_string()));
    }
    println!("{:>8.0}{:>8.0}", enc.as_secs_f64() * 1e3, dec.as_secs_f64() * 1e3);
}

/// The exact rows of a strip's stream with the bytes in `known` (nothing repaired).
/// `needs[i]` = per row of strip i the payload bytes it needs; `at[i]` = the strip's start.
fn rows_kept(stream: &[u8], known: &[bool], at: &[usize], needs: &[Vec<usize>]) -> usize {
    let mut kept = 0;
    for (i, &from) in at.iter().enumerate() {
        // the strip is found when its [i, N] and the mark before it arrived
        let mark = if i == 0 { from } else { from - 2 };
        if !known[mark..from + 2].iter().all(|&k| k) { continue }
        let payload = from + 2;
        let end = at.get(i + 1).copied().unwrap_or(stream.len());
        let got = known[payload..end].iter().take_while(|&&k| k).count();
        kept += needs[i].partition_point(|&n| n <= got);
    }
    kept
}

fn loss(name: &str, b: &Bitmap) {
    for n in [1, 4, 8, 15] {
        let (mut stream, mut at, mut needs) = (Vec::new(), Vec::new(), Vec::new());
        for (i, s) in strips(b, n).iter().enumerate() {
            let p = jbig2::encode(s);
            needs.push(jbig2::decode_rows(&p, s.w, s.h).1);
            at.push(stream.len());
            stream.extend([i as u8, n as u8]);
            stream.extend(p);
        }
        let packets = stream.len().div_ceil(SYMBOL);
        print!("{name:18}{n:>7}{packets:>9}");
        for p in [0.01, 0.02, 0.05, 0.1, 0.2] {
            let (mut rng, runs, mut kept) = (Rng(7), 400, 0);
            for _ in 0..runs {
                let got: Vec<bool> = (0..packets).map(|_| rng.unit() >= p).collect();
                let known: Vec<bool> = (0..stream.len()).map(|k| got[k / SYMBOL]).collect();
                kept += rows_kept(&stream, &known, &at, &needs);
            }
            print!("{:>7.0}%", 100.0 * kept as f64 / (runs * b.h) as f64);
        }
        println!();
    }
}

fn rule(name: &str, b: &Bitmap) {
    let p = jbig2::encode(b);
    let needs = jbig2::decode_rows(&p, b.w, b.h).1;
    let (mut rng, holes) = (Rng(11), 20);
    let (mut ours_wrong, mut two_wrong, mut worst, mut ours, mut two) = (0, 0, 0usize, 0, 0);
    let agree = |x: &Bitmap, y: &Bitmap| (0..b.h).take_while(|&r| x.row(r) == y.row(r)).count();
    for _ in 0..holes {
        let cut = (rng.unit() * p.len() as f64) as usize;
        let exact = needs.partition_point(|&n| n <= cut);
        let fill = |v: u8| {
            let mut d = p[..cut].to_vec();
            d.resize(p.len() + (b.w * b.h).max(4096), v);
            jbig2::decode(&d, b.w, b.h).0
        };
        let (zeros, ones) = (fill(0), fill(0xFF));
        let (claimed, right) = (agree(&zeros, &ones), agree(&zeros, b));
        ours += exact;
        two += claimed;
        ours_wrong += (exact > right) as usize;
        if claimed > right {
            two_wrong += 1;
            worst = worst.max(claimed - right);
        }
    }
    println!("{name:18}{holes:>6}{:>12.1}{ours_wrong:>7}{:>13.1}{two_wrong:>7}{worst:>12}",
        ours as f64 / holes as f64, two as f64 / holes as f64);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (head, run): (String, fn(&str, &Bitmap)) = match args.first().map(String::as_str) {
        Some("size") => ("picture                 size  1 strip        4        8       15  enc ms  dec ms".into(), size),
        Some("loss") => (format!("{SYMBOL}-byte packets, no repair: rows shown\npicture            strips  packets  1% lost   2%     5%     10%     20%"), loss),
        Some("rule") => ("picture            holes  rows, ours  wrong  rows, two f.  wrong  worst rows".into(), rule),
        _ => { eprintln!("bilevel-lab size | loss | rule  A.pbm ..."); std::process::exit(2) }
    };
    println!("{head}");
    for path in &args[1..] {
        match read_pbm(path) {
            Ok(b) => run(std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(path), &b),
            Err(e) => { eprintln!("{e}"); std::process::exit(1) }
        }
    }
}
