//! What the fountain decoder costs on a big object (docs/ARCHITECTURE.md 8; stability plan P3).
//!
//! Run (from core/):  cargo run --release -p phonon-core --example fountain_bench
//!
//! An object of K = 8192 source symbols of 160 bytes (ldpc23's packet), sent with 20 %
//! repair symbols (the air default) through a channel that loses 10 % of the packets; the
//! received ones go into the decoder in their order, as the receiver does. Prints the time
//! of every add (the receiver's live work) and of the final solve.

use std::time::Instant;

use phonon_core::fountain::{encode_symbol, split_source, Decoder};

fn main() {
    let k = 8192usize;
    let sym = 160usize;
    let image_id = 0x1234u16;
    // a deterministic "picture": no rand crate needed
    let payload: Vec<u8> = (0..k * sym).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[3]).collect();
    let source = split_source(&payload, sym);
    let n_sent = k + k / 5;
    // every 10th packet lost (a fixed pattern: the same run every time)
    let received: Vec<u16> = (0..n_sent as u32).filter(|e| e % 10 != 7).map(|e| e as u16).collect();

    let mut dec = Decoder::new(k, sym, image_id).unwrap();
    let t = Instant::now();
    let mut complete_at = None;
    for (i, &esi) in received.iter().enumerate() {
        dec.add(esi, &encode_symbol(&source, image_id, esi));
        if complete_at.is_none() && dec.rank() == k {
            complete_at = Some(i + 1);
        }
    }
    let t_add = t.elapsed();
    let t = Instant::now();
    let (got, known) = dec.solve();
    let t_solve = t.elapsed();
    let ok = known.iter().all(|&x| x) && got.concat()[..payload.len()] == payload[..];
    let t = Instant::now();
    let (old, _) = dec.solve_from_scratch();
    let t_old = t.elapsed();
    println!("K = {k}, symbol {sym} B, sent {n_sent}, received {}", received.len());
    println!("complete after {} packets (K + {})", complete_at.unwrap_or(0), complete_at.unwrap_or(0) as i64 - k as i64);
    println!("adding every packet (the elimination, once): {:.3} s in all", t_add.as_secs_f64());
    println!("solve (back substitution):                   {:.3} s   (complete and equal: {ok})", t_solve.as_secs_f64());
    println!("old solve from scratch (was run at every audio piece): {:.3} s  (same bytes: {})",
             t_old.as_secs_f64(), old == got);
}
