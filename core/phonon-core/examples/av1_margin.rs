//! The measurement behind codec 3's exact-row rule (DESIGN E49, DECISIONS E9): over random
//! holes in single strips, how many rows the two fillers (00, FF) agree on but are NOT
//! the whole strip's rows, and how each candidate rule for "exact rows" does (wrong =
//! claimed a row that is not exact; given up = exact rows not claimed).
//!
//! Run (core/, ~1 min for 5 pictures of 640x480):
//! `cargo run --release -p phonon-core --example av1_margin -- PIC.png [PIC.png ...]`
//! Prints per rule "wrong W of N, exact rows given up R per hole" and the gap histogram.
use phonon_core::{av1, av1_picture as ap};
fn load(p: &str) -> (Vec<u8>, usize, usize) {
    let mut r = png::Decoder::new(std::fs::File::open(p).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    let (w, h) = (i.width as usize, i.height as usize);
    let ch = buf.len() / (w * h);
    ((0..w * h).flat_map(|k| [buf[k * ch], buf[k * ch + 1], buf[k * ch + 2]]).collect(), w, h)
}
fn main() {
    let mut seed = 7u64;
    let mut rnd = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
    let mut hist = std::collections::BTreeMap::new();
    let mut worst = 0usize;
    let mut stats = std::collections::BTreeMap::new();
    for p in std::env::args().skip(1) {
        let (rgb, w, h) = load(&p);
        for n in [4usize, 8] {
            let s = ap::encode(&rgb, w, h, 60.0, n, 8).unwrap();
            let sh = ap::strip_height(h, n);
            for &(at, len) in &ap::split(&s, n).unwrap() {
                let strip = &s[at..at + len];
                let whole = av1::decode(strip, false, w * sh).unwrap().to_rgb();
                for _ in 0..60 {
                    let a0 = 8 + rnd(len - 8);
                    let a1 = (a0 + 1 + rnd(120)).min(len);
                    let fill = |f: u8| -> Vec<u8> { strip.iter().enumerate().map(|(i, &b)| if i >= a0 && i < a1 { f } else { b }).collect() };
                    let (Some(x), Some(y)) = (av1::decode(&fill(0), true, w * sh), av1::decode(&fill(0xFF), true, w * sh)) else { continue };
                    if (x.width, x.height, y.width, y.height) != (w, sh, w, sh) { continue; }
                    let (x, y) = (x.to_rgb(), y.to_rgb());
                    let w3 = w * 3;
                    let agree = (0..sh).take_while(|&r| x[r * w3..(r + 1) * w3] == y[r * w3..(r + 1) * w3]).count();
                    let exact = (0..sh).take_while(|&r| x[r * w3..(r + 1) * w3] == whole[r * w3..(r + 1) * w3]).count();
                    if agree == sh { continue; }
                    let gap = agree.saturating_sub(exact);
                    *hist.entry(gap).or_insert(0usize) += 1;
                    worst = worst.max(gap);
                    // rules: (name, rows claimed)
                    let rules = [("agree-8", agree.saturating_sub(8)), ("agree-64", agree.saturating_sub(64)),
                                 ("floor64(agree)-8", (agree / 64 * 64).saturating_sub(8)),
                                 ("floor64(agree-8)-8", (agree.saturating_sub(8) / 64 * 64).saturating_sub(8)),
                                 ("floor64(agree)-64-8", (agree / 64 * 64).saturating_sub(72))];
                    for (i, (_, r)) in rules.iter().enumerate() {
                        let e = stats.entry(i).or_insert((rules[i].0, 0usize, 0usize, 0usize));
                        if *r > exact { e.1 += 1 } else { e.2 += exact - r }
                        e.3 += 1;
                    }
                }
            }
        }
    }
    for (_, (n, bad, lost, cnt)) in &stats { println!("{n:22} wrong {bad:4} of {cnt}, exact rows given up {:.1} per hole", *lost as f64 / *cnt as f64); }
    println!("gap (rows the fillers agree on but are not exact): {hist:?}; worst {worst}");
}
