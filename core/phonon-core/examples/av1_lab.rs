//! The AV1 side of python/lab/codec_loss.py (DESIGN E37, E51): the lab compares picture
//! codecs under lost symbols in Python, and this example encodes and "shows" codec 3's
//! stream exactly as the core does, so AV1 is measured by the real receiver code.
//!
//! Run (core/):
//! - `cargo run --release -p phonon-core --example av1_lab -- symbol MODEM`: the symbol size.
//! - `... -- encode PIC.png QUALITY STRIPS OUT.bin`: the stream (on all cores).
//! - `... -- show JOBS.txt`: each line `STREAM MASK WIDTH HEIGHT STRIPS OUT.rgb`; MASK has
//!   one byte per stream byte (1 = arrived); OUT.rgb is the picture shown (raw RGB, rows
//!   not exact mid-grey, as the apps show it) followed by one byte per row (1 = exact).
//!   Jobs run on all cores.

use std::sync::atomic::{AtomicUsize, Ordering};

use phonon_core::av1_picture as ap;

fn load(p: &str) -> (Vec<u8>, usize, usize) {
    let mut r = png::Decoder::new(std::fs::File::open(p).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    let (w, h) = (i.width as usize, i.height as usize);
    let ch = buf.len() / (w * h);
    ((0..w * h).flat_map(|k| [buf[k * ch], buf[k * ch + 1], buf[k * ch + 2]]).collect(), w, h)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("symbol") => {
            let p = phonon_core::tx::TxParams::new(&a[1], None, None, None).unwrap();
            println!("{}", p.symbol_size());
        }
        Some("encode") => {
            let (rgb, w, h) = load(&a[1]);
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            let s = ap::encode(&rgb, w, h, a[2].parse().unwrap(), a[3].parse().unwrap(), threads).unwrap();
            std::fs::write(&a[4], &s).unwrap();
            println!("{}", s.len());
        }
        Some("show") => {
            let jobs: Vec<Vec<String>> = std::fs::read_to_string(&a[1]).unwrap().lines()
                .filter(|l| !l.trim().is_empty()).map(|l| l.split('\t').map(String::from).collect()).collect();
            let next = AtomicUsize::new(0);
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            std::thread::scope(|sc| {
                for _ in 0..threads {
                    sc.spawn(|| loop {
                        let Some(j) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                        let stream = std::fs::read(&j[0]).unwrap();
                        let known: Vec<bool> = std::fs::read(&j[1]).unwrap().iter().map(|&b| b != 0).collect();
                        let (w, h, n): (usize, usize, usize) = (j[2].parse().unwrap(), j[3].parse().unwrap(), j[4].parse().unwrap());
                        let pic = ap::Assembler::new(w, h, n).unwrap().update(&stream, &known);
                        let mut out = pic.rgb;
                        out.extend(pic.exact.iter().map(|&e| e as u8));
                        std::fs::write(&j[5], &out).unwrap();
                    });
                }
            });
        }
        _ => panic!("give: symbol MODEM | encode PIC QUALITY STRIPS OUT | show JOBS"),
    }
}
