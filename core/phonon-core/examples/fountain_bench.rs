//! What the fountain code gives and costs (PROTOCOL 9; docs/ARCHITECTURE.md 8; stability plan P3).
//!
//! Run (from core/):  cargo run --release -p phonon-core --example fountain_bench      (~20 s)
//!
//! First: how often a one-way transmission is whole, by its size and the share of packets lost, with the usual 10 % of
//! repair packets (at least one). Then the time of every add (the receiver's live work), its dearest packet, the solve
//! and the memory, for objects of bytes (K <= MAX_K_BYTES) and of bits.

use std::time::Instant;

use phonon_core::fountain::{encode_symbol, split_source, Decoder, MAX_K_BYTES};
use phonon_core::hash::fmix32;

fn main() {
    println!("one way, 10 % of repair packets: % of transmissions whole, by the share of packets lost");
    println!("{:>6} {:>8} {:>8} {:>8} {:>8}", "K", "2 %", "5 %", "8 %", "10 %");
    for k in [3usize, 5, 10, 20, 40, 170] {
        let sent = k + k.div_ceil(10);
        print!("{k:6}");
        for loss in [0.02, 0.05, 0.08, 0.1] {
            let n = 4000u32;
            let whole = (0..n).filter(|&t| {
                let mut d = Decoder::new(k, 1, t as u16).unwrap();
                (0..sent as u32).filter(|&e| fmix32(t << 12 | e) as f64 / 4294967296.0 >= loss).for_each(|e| d.add(e as u16, &[0]));
                d.rank() == k
            }).count();
            print!(" {:8.1}", 100.0 * whole as f64 / n as f64);
        }
        println!();
    }

    let sym = 120usize;
    println!("\ncost, symbols of {sym} B (bytes up to K = {MAX_K_BYTES}, bits above)");
    println!("{:>6} {:>7} {:>10} {:>12} {:>9} {:>9} {:>12}", "K", "lost", "adding, s", "dearest, ms", "solve, s", "MB", "one sent, us");
    for (k, lost) in [(170usize, 10u32), (1000, 10), (1000, 100), (2048, 10), (2048, 30), (2048, 100), (8192, 10), (8192, 30)] {
        let payload: Vec<u8> = (0..k * sym).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[3]).collect();
        let source = split_source(&payload, sym);
        let mut dec = Decoder::new(k, sym, 0x1234).unwrap();
        let (mut all, mut dearest, mut made, mut repair) = (0f64, 0f64, 0f64, 0);
        for esi in (0..65535u32).filter(|&e| e >= k as u32 || fmix32(e) % 100 >= lost) {
            let t = Instant::now();
            let s = encode_symbol(&source, 0x1234, esi as u16);
            if esi >= k as u32 { made += t.elapsed().as_secs_f64(); repair += 1; }
            let t = Instant::now();
            dec.add(esi as u16, &s);
            let t = t.elapsed().as_secs_f64();
            (all, dearest) = (all + t, dearest.max(t));
            if dec.rank() == k { break; }
        }
        let t = Instant::now();
        let (got, known) = dec.solve();
        let solve = t.elapsed().as_secs_f64();
        let ok = known.iter().all(|&x| x) && got == source;
        println!("{k:6} {lost:5} % {all:10.3} {:12.2} {solve:9.3} {:9.1} {:12.0}{}", dearest * 1e3, dec.bytes() as f64 / 1e6,
                 made * 1e6 / repair as f64, if ok { "" } else { "   NOT EQUAL" });
    }
}
