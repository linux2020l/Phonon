//! LDPC decoder speed and quality on BPSK + AWGN (stability plan B2).
//!
//! For each code and Es/N0 point: random messages are encoded, sent as BPSK through
//! white noise (fixed seed, so every run decodes the very same LLRs), and decoded with
//! `decode_many` on one thread and on all cores. Prints the frame error rate, the mean
//! iterations, codewords per second on one core and the wall time on all cores.
//!
//!     cargo run --release -p phonon-core --example ldpc_bench            (~1 min)
//!     cargo run --release -p phonon-core --example ldpc_bench -- 2048    (more codewords)

use std::time::Instant;

use phonon_core::channel::Rng;
use phonon_core::ldpc;

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(512);
    // Es/N0 points per code: clean / around the waterfall / hopeless
    // both families (5G NR, sent; regular, received only) at the same points
    let plan: [(&str, [f64; 4]); 6] = [
        ("ldpc12", [2.0, -1.5, -2.0, -4.0]),
        ("ldpc23", [4.0, 1.0, 0.5, -1.0]),
        ("ldpc", [7.0, 4.0, 3.5, 2.0]),
        ("ldpc12-reg", [2.0, -1.5, -2.0, -4.0]),
        ("ldpc23-reg", [4.0, 1.0, 0.5, -1.0]),
        ("ldpc-reg", [7.0, 4.0, 3.5, 2.0]),
    ];
    println!("{:>10} {:>6} {:>6} {:>6} {:>12} {:>12} {:>10}",
             "fec", "Es/N0", "FER", "iters", "cw/s 1 core", "all cores s", "checksum");
    let mut total_one = 0.0;
    for (fec, points) in plan {
        let code = ldpc::code_of(fec).unwrap();
        let k = code.k;
        for snr in points {
            let mut rng = Rng::new(1000 + k as u64 + (snr * 10.0) as i64 as u64);
            let sigma = (10f64.powf(-snr / 10.0) / 2.0).sqrt();
            let mut msgs = Vec::with_capacity(n);
            let mut llr = Vec::with_capacity(n * ldpc::N);
            for _ in 0..n {
                let msg: Vec<u8> = (0..k / 8).map(|_| rng.next_u64() as u8).collect();
                let cw = code.encode(&msg).unwrap();
                for b in 0..ldpc::N {
                    let x = if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -1.0 } else { 1.0 };
                    let y = x + sigma * rng.normal();
                    llr.push(2.0 * y / (sigma * sigma));
                }
                msgs.push(msg);
            }
            let t = Instant::now();
            let one = code.decode_many(&llr, 1);
            let t_one = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let all = code.decode_many(&llr, 0);
            let t_all = t.elapsed().as_secs_f64();
            assert_eq!(one, all, "one thread and all cores must give the same results");
            let errors = one.iter().zip(&msgs).filter(|((m, _), sent)| m.as_deref() != Some(&sent[..])).count();
            let iters: u64 = one.iter().map(|r| r.1 as u64).sum();
            // a fingerprint of all results: two decoders that agree print the same one
            let sum = one.iter().enumerate().fold(0u64, |h, (i, (m, it))| {
                h.wrapping_mul(1_000_003).wrapping_add((i as u64) << 8 ^ (*it as u64) ^ (m.is_some() as u64) << 7)
            });
            total_one += t_one;
            println!("{fec:>10} {snr:>6.1} {:>6.3} {:>6.1} {:>12.0} {:>12.3} {:>10x}",
                     errors as f64 / n as f64, iters as f64 / n as f64, n as f64 / t_one, t_all, sum & 0xffff_ffff);
        }
    }
    println!("one core, all points: {total_one:.2} s");
}
