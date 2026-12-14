//! How long the AV1 encoder takes (codec 3, av1_picture): each picture as 1 / 4 / 8 strips
//! (on all cores, as the apps call it) and as a sealed AVIF (encode_avif), the median of
//! `RUNS` runs, with the bytes and a hash of the stream. The hash shows whether a build
//! change (ravif features "asm" / "threading") changed the bits or only the speed.
//!
//! Run (core/; ~1 min for one Full HD picture without asm):
//! `cargo run --release -p phonon-core --example av1_speed -- ../samples/test_card_full.png [QUALITY]`

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use phonon_core::av1_picture as ap;

const RUNS: usize = 3;

fn load(p: &str) -> (Vec<u8>, usize, usize) {
    let mut r = png::Decoder::new(std::fs::File::open(p).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    let (w, h) = (i.width as usize, i.height as usize);
    let ch = buf.len() / (w * h);
    ((0..w * h).flat_map(|k| [buf[k * ch], buf[k * ch + 1], buf[k * ch + 2]]).collect(), w, h)
}

/// Median time in ms of RUNS calls, the output of the last one.
fn timed(f: impl Fn() -> Vec<u8>) -> (f64, Vec<u8>) {
    let mut ms = Vec::new();
    let mut out = Vec::new();
    for _ in 0..RUNS {
        let t = Instant::now();
        out = f();
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (ms[RUNS / 2], out)
}

fn hash(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quality: f32 = args.get(1).map_or(60.0, |q| q.parse().unwrap());
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let (rgb, w, h) = load(&args[0]);
    println!("{} {w}x{h} quality {quality}, {threads} threads, median of {RUNS}", args[0]);
    for n in [1, 4, 8] {
        if !ap::strips_valid(h, n) {
            continue;
        }
        let (ms, s) = timed(|| ap::encode(&rgb, w, h, quality, n, threads).unwrap());
        println!("  {n} strips  {ms:8.0} ms  {:7} bytes  hash {:016x}", s.len(), hash(&s));
    }
    let (ms, s) = timed(|| ap::encode_avif(&rgb, w, h, quality).unwrap());
    println!("  avif      {ms:8.0} ms  {:7} bytes  hash {:016x}", s.len(), hash(&s));
}
