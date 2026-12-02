//! LDPC codes with soft-decision decoding (Python: `ldpc.py`, PROTOCOL 7.2).
//!
//! Every codeword is N = 2040 bits (255 bytes); the rate is set by the message bits K:
//! "ldpc" 1784 (7/8), "ldpc23" 1360 (2/3), "ldpc12" 1016 (1/2). The parity-check matrix
//! H is BUILT by a normative procedure (column weight 3, no 4-cycles where avoidable,
//! lowest degree, fmix32 tie-break), so it is not stored anywhere: [`Code::new`] builds it.
//!
//! The decoder is a LAYERED normalized min-sum (factor 0.8, up to 50 iterations, early
//! stop when all checks hold). It replaced the numpy reference's flooding schedule
//! (factor 0.75) on 2026-12-02 (stability plan B1b): on BPSK + AWGN it needs 1.6-1.9x
//! fewer iterations with a lower frame error rate at every point; on the live
//! recordings and the simulated channels it loses fewer codewords (DECISIONS D1).
//! Since B2 (2026-12-02) it runs in f32 with 8 codewords side by side in SIMD lanes:
//! 6-7x faster on one core, every codeword's result and iterations equal to decoding it
//! alone.

use std::sync::OnceLock;

use crate::hash::fmix32;

pub const N: usize = 2040;
pub const COL_WEIGHT: usize = 3;
pub const NORMALIZATION: f32 = 0.8;
/// Codewords decoded side by side, one SIMD lane each (B2).
const LANES: usize = 8;
pub const MAX_ITERATIONS: u32 = 50;
/// The most edges of one check in the three codes (24 in the rate 7/8 one).
const MAX_CHECK_DEGREE: usize = 32;
pub const CODEWORD_BYTES: usize = N / 8;
const WORDS: usize = N.div_ceil(64); // 32 u64 per bit-packed row of H

/// Message bits of the codes, by FEC name (the names are on air: header.FEC_IDS).
pub fn k_of(fec: &str) -> Option<usize> {
    match fec {
        "ldpc" => Some(1784),
        "ldpc23" => Some(1360),
        "ldpc12" => Some(1016),
        _ => None,
    }
}

/// One LDPC code: H as edges, the systematic encoder and the decoder's tables.
pub struct Code {
    pub k: usize,
    /// Edges (check, variable) of H, sorted by check, then variable.
    pub chk: Vec<u32>,
    pub var: Vec<u32>,
    /// First edge of every check (checks are contiguous in `chk`), plus the end.
    starts: Vec<usize>,
    /// Where the message bits sit in the codeword (the non-pivot columns, ascending).
    pub info: Vec<u32>,
    pivots: Vec<u32>,
    /// Rows of H in reduced row echelon form (bit-packed), one per pivot.
    reduced: Vec<[u64; WORDS]>,
}

fn get(row: &[u64; WORDS], col: usize) -> bool {
    (row[col / 64] >> (col % 64)) & 1 == 1
}

/// H by the normative steps of PROTOCOL 7.2 (Python `parity_check_edges`).
fn build_edges(k: usize) -> (Vec<u32>, Vec<u32>) {
    let m = N - k;
    let mut check_deg = vec![0u32; m];
    let mut check_vars: Vec<Vec<u32>> = vec![Vec::new(); m];
    let mut var_checks: Vec<[u32; COL_WEIGHT]> = Vec::with_capacity(N);
    let mut allowed = vec![false; m];
    for v in 0..N {
        let mut chosen: Vec<u32> = Vec::with_capacity(COL_WEIGHT);
        for e in 0..COL_WEIGHT {
            // 1. candidates = checks not chosen for v yet ("free")
            allowed.iter_mut().for_each(|a| *a = true);
            for &c in &chosen {
                allowed[c as usize] = false;
            }
            let free: Vec<usize> = (0..m).filter(|&c| allowed[c]).collect();
            // 2. drop checks sharing a variable with v's chosen checks (4-cycles)
            for &c in &chosen {
                for &u in &check_vars[c as usize] {
                    for &cc in &var_checks[u as usize] {
                        allowed[cc as usize] = false;
                    }
                }
            }
            let mut cand: Vec<usize> = (0..m).filter(|&c| allowed[c]).collect();
            if cand.is_empty() {
                cand = free; // ... unless that removes all of them
            }
            // 3. lowest current degree, 4. smallest fmix32 key (first c on a tie of keys)
            let low = cand.iter().map(|&c| check_deg[c]).min().unwrap();
            let key = |c: usize| fmix32(((v as u32) << 16) | ((c as u32) << 2) | e as u32);
            let mut best = usize::MAX;
            let mut best_key = u32::MAX;
            for &c in cand.iter().filter(|&&c| check_deg[c] == low) {
                let kc = key(c);
                if best == usize::MAX || kc < best_key {
                    best = c;
                    best_key = kc;
                }
            }
            chosen.push(best as u32);
            check_deg[best] += 1;
        }
        for &c in &chosen {
            check_vars[c as usize].push(v as u32);
        }
        var_checks.push([chosen[0], chosen[1], chosen[2]]);
    }
    let mut edges: Vec<(u32, u32)> = (0..N)
        .flat_map(|v| var_checks[v].iter().map(move |&c| (c, v as u32)))
        .collect();
    edges.sort_unstable(); // by check, then variable (as numpy's lexsort)
    edges.into_iter().unzip()
}

impl Code {
    /// Build a code with `k` message bits (a few ms). Use [`code`] for a cached one.
    pub fn new(k: usize) -> Code {
        let m = N - k;
        let (chk, var) = build_edges(k);
        let mut starts: Vec<usize> = (0..chk.len()).filter(|&i| i == 0 || chk[i] != chk[i - 1]).collect();
        starts.push(chk.len());

        // Gauss-Jordan elimination of H over GF(2): the pivots and the reduced rows.
        let mut h = vec![[0u64; WORDS]; m];
        for (&c, &v) in chk.iter().zip(&var) {
            h[c as usize][v as usize / 64] |= 1 << (v % 64);
        }
        let mut pivots = Vec::with_capacity(m);
        let mut row = 0;
        for col in 0..N {
            let Some(p) = (row..m).find(|&r| get(&h[r], col)) else { continue };
            h.swap(row, p);
            let pivot = h[row];
            for r in 0..m {
                if r != row && get(&h[r], col) {
                    for w in 0..WORDS {
                        h[r][w] ^= pivot[w];
                    }
                }
            }
            pivots.push(col as u32);
            row += 1;
            if row == m {
                break;
            }
        }
        let is_pivot = {
            let mut p = vec![false; N];
            pivots.iter().for_each(|&c| p[c as usize] = true);
            p
        };
        let info: Vec<u32> = (0..N as u32).filter(|&c| !is_pivot[c as usize]).take(k).collect();
        h.truncate(pivots.len());
        assert!(starts.windows(2).all(|w| w[1] - w[0] <= MAX_CHECK_DEGREE), "a check with too many edges");
        Code { k, chk, var, starts, info, pivots, reduced: h }
    }

    pub fn message_bytes(&self) -> usize {
        self.k / 8
    }

    /// k/8 message bytes -> 255 codeword bytes (bits MSB first). None if the length is wrong.
    pub fn encode(&self, message: &[u8]) -> Option<Vec<u8>> {
        if message.len() * 8 != self.k {
            return None;
        }
        let mut x = [0u64; WORDS];
        for (i, &pos) in self.info.iter().enumerate() {
            if (message[i / 8] >> (7 - i % 8)) & 1 == 1 {
                x[pos as usize / 64] |= 1 << (pos % 64);
            }
        }
        // Parity bit at pivot i = parity of (reduced row i AND x): the row has its pivot
        // (still 0 in x) and no other pivot, so this is the sum over the free columns.
        let mut parity = Vec::with_capacity(self.pivots.len());
        for r in &self.reduced {
            let ones: u32 = r.iter().zip(&x).map(|(a, b)| (a & b).count_ones()).sum();
            parity.push(ones & 1 == 1);
        }
        for (&p, &bit) in self.pivots.iter().zip(&parity) {
            if bit {
                x[p as usize / 64] |= 1 << (p % 64);
            }
        }
        let mut out = vec![0u8; CODEWORD_BYTES];
        for b in 0..N {
            if (x[b / 64] >> (b % 64)) & 1 == 1 {
                out[b / 8] |= 0x80 >> (b % 8);
            }
        }
        Some(out)
    }

    /// Soft decode one codeword: N LLRs (positive = bit 0) -> (message or None,
    /// iterations); None after MAX_ITERATIONS. The same decoder as
    /// [`decode_many`](Self::decode_many), with one lane.
    pub fn decode(&self, llr: &[f64]) -> (Option<Vec<u8>>, u32) {
        assert_eq!(llr.len(), N, "an LDPC codeword has {N} LLRs");
        self.decode_lanes::<1>(llr).pop().expect("one codeword in, one result out")
    }

    /// Decode many codewords (`llr` = n x N values, codeword after codeword) on up to
    /// `threads` threads (0 = as many as the CPU has). The codewords are independent, so
    /// the results equal decoding them one by one, in the same order, whatever the split.
    pub fn decode_many(&self, llr: &[f64], threads: usize) -> Vec<(Option<Vec<u8>>, u32)> {
        let _p = crate::profile::span(crate::profile::Stage::Ldpc);
        assert_eq!(llr.len() % N, 0, "llr length is not a multiple of {N}");
        let n = llr.len() / N;
        let threads = if threads == 0 {
            std::thread::available_parallelism().map_or(1, |t| t.get())
        } else {
            threads
        }
        // each thread gets at least LANES codewords: fewer would leave lanes idle
        .min(n.div_ceil(LANES).max(1));
        if threads <= 1 {
            return self.decode_lanes::<LANES>(llr);
        }
        // Split the codewords into `threads` runs; thread::scope lets the threads borrow
        // `llr` and `self` and guarantees they have finished when the scope ends.
        let per = n.div_ceil(threads);
        std::thread::scope(|s| {
            let handles: Vec<_> = llr
                .chunks(per * N)
                .map(|part| s.spawn(move || self.decode_lanes::<LANES>(part)))
                .collect();
            handles.into_iter().flat_map(|h| h.join().expect("LDPC thread panicked")).collect()
        })
    }

    /// The decoder: layered (row-by-row) normalized min-sum, L codewords side by side.
    ///
    /// Layered: the checks are processed one after the other, and each one updates the
    /// totals of its bits AT ONCE, so the next check in the same iteration already sees
    /// them. Flooding (all checks from the old totals, then all bits) needs about twice
    /// the iterations for the same result (B1b).
    ///
    /// Side by side (B2): every codeword of a block has the same H, so L of them walk the
    /// same edges together; each value is an array [f32; L], one LANE per codeword, and
    /// the loops over the lanes become SIMD instructions (SSE on the PC, NEON on the
    /// phone). The decoder is limited by memory latency (the scattered reads of
    /// `total[v]`), not by arithmetic, and one scattered read now brings L values.
    /// The lanes never mix: lane l computes exactly what a one-lane decoder computes, so
    /// L = 8 and L = 1 give the same bits and iterations (test `lanes_equal_one_lane`).
    ///
    /// A lane whose codeword is done (decoded, or MAX_ITERATIONS) takes the next one at
    /// once: a hopeless codeword runs 50 iterations, a good one about 8, and the good
    /// ones must not wait for it. A lane with no codeword left is set to zeros, which
    /// stay zeros (no growth, no NaN) and are ignored.
    fn decode_lanes<const L: usize>(&self, llr: &[f64]) -> Vec<(Option<Vec<u8>>, u32)> {
        use crate::profile;
        let n = llr.len() / N;
        let mut out: Vec<(Option<Vec<u8>>, u32)> = vec![(None, 0); n];
        let mut total = vec![[0.0f32; L]; N]; // channel LLR + all incoming messages, per bit
        let mut r = vec![[0.0f32; L]; self.chk.len()]; // check -> bit messages, per edge
        let mut hard = vec![0u32; N]; // per bit: bit l set = lane l decides 1 (total < 0)
        let mut slot: [Option<usize>; L] = [None; L]; // the codeword in each lane
        let mut iters = [0u32; L];
        let mut next = 0; // the next codeword to load
        let profiling = profile::on();
        // the profiler's per-lane record: decoding time, the unsatisfied-check trace (B1)
        // and the input's hash (B1a)
        let mut prof: Vec<(u64, Vec<u32>, u64)> = vec![(0, Vec::new(), 0); if profiling { L } else { 0 }];
        loop {
            for l in 0..L {
                while slot[l].is_none() && next < n {
                    let c = next;
                    next += 1;
                    let src = &llr[c * N..(c + 1) * N];
                    for (t, &x) in total.iter_mut().zip(src) {
                        t[l] = x as f32;
                    }
                    let unsat = self.lane_unsatisfied(&total, l);
                    if unsat == 0 {
                        // the hard decisions are a codeword already
                        out[c] = (Some(self.lane_message(&total, l)), 0);
                        if profiling {
                            profile::codeword_ns(true, 0, 0);
                            profile::ldpc_trace(&[0], Some(0), self.starts.len() - 1, profile::ldpc_input(src));
                        }
                        continue;
                    }
                    slot[l] = Some(c);
                    iters[l] = 0;
                    if profiling {
                        prof[l] = (0, vec![unsat], profile::ldpc_input(src));
                    }
                }
                if slot[l].is_none() {
                    total.iter_mut().for_each(|t| t[l] = 0.0); // r of a free lane is 0 already
                }
            }
            let active = slot.iter().filter(|s| s.is_some()).count();
            if active == 0 {
                break;
            }
            let t0 = profiling.then(std::time::Instant::now);
            self.iterate(&mut total, &mut r);

            // Which lanes still have unsatisfied checks: XOR of the decision masks over
            // each check's bits = the lanes where that check fails.
            for (h, t) in hard.iter_mut().zip(&total) {
                *h = (0..L).fold(0, |m, l| m | (u32::from(t[l] < 0.0) << l));
            }
            let mut failing = 0u32;
            let mut counts = [0u32; L]; // unsatisfied checks per lane (profiler only)
            for w in self.starts.windows(2) {
                let m = self.var[w[0]..w[1]].iter().fold(0, |m, &v| m ^ hard[v as usize]);
                failing |= m;
                if profiling {
                    (0..L).for_each(|l| counts[l] += (m >> l) & 1);
                }
            }
            let share = t0.map_or(0, |t| t.elapsed().as_nanos() as u64 / active as u64);
            for l in 0..L {
                let Some(c) = slot[l] else { continue };
                iters[l] += 1;
                if profiling {
                    prof[l].0 += share;
                    prof[l].1.push(counts[l]);
                }
                let decoded = (failing >> l) & 1 == 0;
                if !decoded && iters[l] < MAX_ITERATIONS {
                    continue;
                }
                out[c] = (decoded.then(|| self.lane_message(&total, l)), iters[l]);
                if profiling {
                    let (ns, trace, input) = std::mem::take(&mut prof[l]);
                    profile::codeword_ns(decoded, iters[l], ns);
                    profile::ldpc_trace(&trace, decoded.then_some(iters[l]), self.starts.len() - 1, input);
                }
                slot[l] = None;
                // the next codeword in this lane must start from zero messages
                r.iter_mut().for_each(|e| e[l] = 0.0);
            }
        }
        out
    }

    /// One layered iteration over all checks, every lane.
    fn iterate<const L: usize>(&self, total: &mut [[f32; L]], r: &mut [[f32; L]]) {
        const SIGN: u32 = 0x8000_0000;
        // the messages into one check (total minus this check's own last message)
        let mut q = [[0.0f32; L]; MAX_CHECK_DEGREE];
        for w in self.starts.windows(2) {
            let (vars, rs) = (&self.var[w[0]..w[1]], &mut r[w[0]..w[1]]);
            // per lane: the XOR of the messages' sign bits, the two smallest magnitudes
            // and the edge holding the smallest. Written as selects (no branches), so
            // the lanes run in SIMD.
            let mut par = [0u32; L];
            let mut min1 = [f32::INFINITY; L];
            let mut min2 = [f32::INFINITY; L];
            let mut at = [0u32; L];
            for (i, (&v, re)) in vars.iter().zip(rs.iter()).enumerate() {
                let t = &total[v as usize];
                let qi = &mut q[i];
                for l in 0..L {
                    let m = t[l] - re[l];
                    qi[l] = m;
                    par[l] ^= m.to_bits();
                    let mag = m.abs();
                    let below1 = mag < min1[l];
                    let below2 = mag < min2[l];
                    min2[l] = if below1 { min1[l] } else if below2 { mag } else { min2[l] };
                    at[l] = if below1 { i as u32 } else { at[l] };
                    min1[l] = if below1 { mag } else { min1[l] };
                }
            }
            // new message on each edge: the product of the OTHER edges' signs times the
            // smallest OTHER magnitude, scaled; the bit's total takes it at once
            let mut small = [0.0f32; L];
            let mut other_small = [0.0f32; L];
            for l in 0..L {
                small[l] = NORMALIZATION * min1[l];
                other_small[l] = NORMALIZATION * min2[l];
            }
            for (i, (&v, re)) in vars.iter().zip(rs.iter_mut()).enumerate() {
                let t = &mut total[v as usize];
                let qi = &q[i];
                for l in 0..L {
                    let m = qi[l];
                    let mag = if at[l] == i as u32 { other_small[l] } else { small[l] };
                    // mag >= 0; its sign = the other edges' signs = all signs XOR its own
                    let msg = f32::from_bits(mag.to_bits() | ((par[l] ^ m.to_bits()) & SIGN));
                    re[l] = msg;
                    t[l] = m + msg;
                }
            }
        }
    }

    /// Unsatisfied checks of lane `l`'s hard decisions.
    fn lane_unsatisfied<const L: usize>(&self, total: &[[f32; L]], l: usize) -> u32 {
        self.starts.windows(2)
            .filter(|w| self.var[w[0]..w[1]].iter().fold(false, |p, &v| p ^ (total[v as usize][l] < 0.0)))
            .count() as u32
    }

    /// The message bits of lane `l`'s hard decisions.
    fn lane_message<const L: usize>(&self, total: &[[f32; L]], l: usize) -> Vec<u8> {
        let mut out = vec![0u8; self.k / 8];
        for (i, &pos) in self.info.iter().enumerate() {
            if total[pos as usize][l] < 0.0 {
                out[i / 8] |= 0x80 >> (i % 8);
            }
        }
        out
    }
}

static CODES: [OnceLock<Code>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];

/// The code for `k` (1784, 1360 or 1016), built once and kept (thread-safe).
pub fn code(k: usize) -> Option<&'static Code> {
    let i = match k {
        1784 => 0,
        1360 => 1,
        1016 => 2,
        _ => return None,
    };
    Some(CODES[i].get_or_init(|| Code::new(k)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_then_decode_with_noise() {
        for k in [1784, 1360, 1016] {
            let c = code(k).unwrap();
            assert_eq!(c.chk.len(), N * COL_WEIGHT);
            let msg: Vec<u8> = (0..k / 8).map(|i| (i * 37 % 256) as u8).collect();
            let cw = c.encode(&msg).unwrap();
            // BPSK LLRs, a few bits flipped with low confidence
            let mut llr: Vec<f64> = (0..N)
                .map(|b| if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -4.0 } else { 4.0 })
                .collect();
            for b in (0..N).step_by(97) {
                llr[b] = -0.5 * llr[b].signum();
            }
            let (got, it) = c.decode(&llr);
            assert_eq!(got.as_deref(), Some(&msg[..]), "k = {k}");
            assert!(it >= 1);
        }
    }

    /// The side-by-side decoder (8 lanes, lanes refilled as codewords finish) gives
    /// exactly what decoding each codeword alone gives: message and iterations.
    #[test]
    fn lanes_equal_one_lane() {
        let mut rng = crate::channel::Rng::new(7);
        for k in [1784, 1360, 1016] {
            let c = code(k).unwrap();
            // 21 codewords (not a multiple of 8) from clean to hopeless, mixed in order
            let mut llr = Vec::new();
            for i in 0..21 {
                let msg: Vec<u8> = (0..k / 8).map(|_| rng.next_u64() as u8).collect();
                let cw = c.encode(&msg).unwrap();
                let sigma = [0.3, 0.8, 1.0, 1.3, 2.5][i % 5];
                for b in 0..N {
                    let x = if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -1.0 } else { 1.0 };
                    llr.push(2.0 * (x + sigma * rng.normal()) / (sigma * sigma));
                }
            }
            let alone: Vec<_> = llr.chunks(N).map(|cw| c.decode(cw)).collect();
            assert!(alone.iter().any(|r| r.0.is_some()) && alone.iter().any(|r| r.0.is_none()), "k = {k}: a mix");
            assert_eq!(c.decode_lanes::<LANES>(&llr), alone, "k = {k}");
            assert_eq!(c.decode_many(&llr, 3), alone, "k = {k}, threads");
        }
    }
}
