//! LDPC codes with soft-decision decoding (PROTOCOL 7.2).
//!
//! Every codeword is N = 2040 bits (255 bytes) on air; the rate is set by the message
//! bits K: 1784 (7/8), 1360 (2/3), 1016 (1/2). Two families, by FEC name (on air:
//! header.FEC_IDS):
//! - "ldpc", "ldpc23", "ldpc12": the 5G NR codes (3GPP TS 38.212), rate-matched to 2040
//!   bits (`ldpc_nr.rs`; DECISIONS D1, DESIGN E39: 0.3-0.7 dB stronger). The transmitter
//!   sends these. Their H has more columns than bits sent (punctured and filler bits).
//! - "ldpc-reg", "ldpc23-reg", "ldpc12-reg": the first, regular codes (column weight 3),
//!   received only (until the format freeze), so older transmissions still decode. Their
//!   H is BUILT by a normative procedure (no 4-cycles where avoidable, lowest degree,
//!   fmix32 tie-break): [`Code::regular`].
//!
//! The decoder is a LAYERED normalized min-sum (factor 0.8, up to 50 iterations, early
//! stop when all checks hold). It replaced the first flooding schedule
//! (factor 0.75) on 2026-12-02 (stability plan B1b): on BPSK + AWGN it needs 1.6-1.9x
//! fewer iterations with a lower frame error rate at every point; on the live
//! recordings and the simulated channels it loses fewer codewords (DECISIONS D1).
//! Since B2 (2026-12-02) it runs in f32 with 8 codewords side by side in SIMD lanes:
//! 6-7x faster on one core, every codeword's result and iterations equal to decoding it
//! alone.

use std::sync::OnceLock;

use crate::hash::fmix32;
use crate::ldpc_nr::NrCode;

/// Bits of a codeword on air.
pub const N: usize = 2040;
pub const COL_WEIGHT: usize = 3;
/// The min-sum normalization of the regular codes (each 5G NR code has its own, NrCode).
pub const NORMALIZATION: f32 = 0.8;
/// Codewords decoded side by side, one SIMD lane each (B2).
const LANES: usize = 8;
pub const MAX_ITERATIONS: u32 = 50;
/// The most edges of one check in the three codes (24 in the rate 7/8 one).
const MAX_CHECK_DEGREE: usize = 32;
pub const CODEWORD_BYTES: usize = N / 8;
/// The LLR of a filler bit (known 0): above every soft bit there can be, and finite (f32, no inf - inf
/// in the decoder). The soft bits grow with the square of the input's level: 15 000 - 30 000 from a
/// cable. With the 1000 used until RX-54 the bits known for certain were then the least sure of their
/// checks, which cost 0.2 - 0.9 dB (DECISIONS B26). A check holds at most 4 fillers and at least 3
/// other bits, so this value never reaches another bit.
const KNOWN_LLR: f32 = 1e30;

/// The FEC names, the 5G NR codes first; index i and i + 3 have the same K.
pub const NAMES: [&str; 6] = ["ldpc", "ldpc23", "ldpc12", "ldpc-reg", "ldpc23-reg", "ldpc12-reg"];

/// The static name of `fec` (one of NAMES), e.g. for a name read from a header.
pub fn name_of(fec: &str) -> Option<&'static str> {
    NAMES.iter().copied().find(|&n| n == fec)
}

/// Message bits of the codes, by FEC name (the names are on air: header.FEC_IDS).
pub fn k_of(fec: &str) -> Option<usize> {
    match fec {
        "ldpc" | "ldpc-reg" => Some(1784),
        "ldpc23" | "ldpc23-reg" => Some(1360),
        "ldpc12" | "ldpc12-reg" => Some(1016),
        _ => None,
    }
}

/// One LDPC code: H as edges, the systematic encoder and the decoder's tables.
pub struct Code {
    pub k: usize,
    /// Columns of H (bits of the whole codeword): N for a regular code, more for 5G NR.
    pub n: usize,
    /// Edges (check, variable) of H, sorted by check, then variable.
    pub chk: Vec<u32>,
    pub var: Vec<u32>,
    /// First edge of every check (checks are contiguous in `chk`), plus the end.
    starts: Vec<usize>,
    /// Where the message bits sit in the codeword (regular: the non-pivot columns,
    /// ascending; 5G NR: columns 0 .. K-1).
    pub info: Vec<u32>,
    pivots: Vec<u32>,
    /// Rows of H in reduced row echelon form (bit-packed), one per pivot.
    reduced: Vec<Vec<u64>>,
    /// The column of each of the N bits on air, in air order (regular: 0 .. N-1).
    pub sent: Vec<u32>,
    /// Filler columns, always 0 (5G NR shortening; regular: none).
    known: Vec<u32>,
    /// The min-sum normalization factor of this code.
    pub factor: f32,
    /// Per message bit: its position on air, or None if it is punctured (5G NR: the
    /// first 2Z columns).
    pub info_air: Vec<Option<u32>>,
}

fn get(row: &[u64], col: usize) -> bool {
    (row[col / 64] >> (col % 64)) & 1 == 1
}

/// H by the normative steps of PROTOCOL 7.2.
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

/// Gauss-Jordan elimination of H (m checks over n columns, edges `chk`/`var`) over GF(2),
/// trying the columns in `order`: (the pivot columns in that order, the reduced rows).
fn eliminate(m: usize, n: usize, chk: &[u32], var: &[u32], order: impl Iterator<Item = usize>) -> (Vec<u32>, Vec<Vec<u64>>) {
    let words = n.div_ceil(64);
    let mut h = vec![vec![0u64; words]; m];
    for (&c, &v) in chk.iter().zip(var) {
        h[c as usize][v as usize / 64] |= 1 << (v % 64);
    }
    let mut pivots = Vec::with_capacity(m);
    let mut row = 0;
    for col in order {
        let Some(p) = (row..m).find(|&r| get(&h[r], col)) else { continue };
        h.swap(row, p);
        let pivot = h[row].clone();
        for (r, hr) in h.iter_mut().enumerate() {
            if r != row && get(hr, col) {
                hr.iter_mut().zip(&pivot).for_each(|(a, b)| *a ^= b);
            }
        }
        pivots.push(col as u32);
        row += 1;
        if row == m {
            break;
        }
    }
    h.truncate(pivots.len());
    (pivots, h)
}

/// The first edge of every check in edges sorted by check, plus the end.
fn check_starts(chk: &[u32]) -> Vec<usize> {
    let mut starts: Vec<usize> = (0..chk.len()).filter(|&i| i == 0 || chk[i] != chk[i - 1]).collect();
    starts.push(chk.len());
    assert!(starts.windows(2).all(|w| w[1] - w[0] <= MAX_CHECK_DEGREE), "a check with too many edges");
    starts
}

impl Code {
    /// The regular code with `k` message bits (received only; a few ms). Use [`code_of`]
    /// for a cached one.
    pub fn regular(k: usize) -> Code {
        let m = N - k;
        let (chk, var) = build_edges(k);
        let starts = check_starts(&chk);
        // pivots: the columns that are not a sum of the columns before them
        let (pivots, reduced) = eliminate(m, N, &chk, &var, 0..N);
        let is_pivot = {
            let mut p = vec![false; N];
            pivots.iter().for_each(|&c| p[c as usize] = true);
            p
        };
        let info: Vec<u32> = (0..N as u32).filter(|&c| !is_pivot[c as usize]).take(k).collect();
        Code { k, n: N, chk, var, starts, info, pivots, reduced, sent: (0..N as u32).collect(), known: Vec::new(),
               factor: NORMALIZATION, info_air: Vec::new() }.with_info_air()
    }

    fn with_info_air(mut self) -> Code {
        let mut air = vec![None; self.n];
        for (b, &col) in self.sent.iter().enumerate() {
            air[col as usize] = Some(b as u32);
        }
        self.info_air = self.info.iter().map(|&col| air[col as usize]).collect();
        self
    }

    /// A 5G NR code from its table (`ldpc_nr.rs`; the module docs give the bit layout).
    pub fn nr(t: &NrCode) -> Code {
        let z = t.z;
        let n = t.col_blocks * z;
        let m = t.row_blocks * z;
        let info_cols = t.kb * z;
        let (chk, var) = nr_edges(t, t.row_blocks, t.col_blocks);
        let starts = check_starts(&chk);
        // the parity part (columns kb * Z ..) is square and invertible: eliminating it
        // first makes every parity column a pivot, so the message stays in columns 0 .. K-1
        let (pivots, reduced) = eliminate(m, n, &chk, &var, info_cols..n);
        assert_eq!(pivots.len(), m, "the 5G NR parity part is invertible");
        let sent: Vec<u32> = (2 * z..n).filter(|&c| c < t.k || c >= info_cols).take(t.n_tx).map(|c| c as u32).collect();
        assert_eq!(sent.len(), t.n_tx, "the 5G NR code is long enough for one codeword");
        Code { k: t.k, n, chk, var, starts, info: (0..t.k as u32).collect(), pivots, reduced, sent,
               known: (t.k..info_cols).map(|c| c as u32).collect(), factor: t.factor, info_air: Vec::new() }
            .with_info_air()
    }

    pub fn message_bytes(&self) -> usize {
        self.k / 8
    }

    /// k/8 message bytes -> the codeword bytes sent (255 for the packet codes, 72 for the
    /// short block's; bits MSB first, in air order). None if the length is wrong.
    pub fn encode(&self, message: &[u8]) -> Option<Vec<u8>> {
        let x = self.encode_full(message)?;
        let mut out = vec![0u8; self.sent.len().div_ceil(8)];
        for (b, &col) in self.sent.iter().enumerate() {
            if x[col as usize] == 1 {
                out[b / 8] |= 0x80 >> (b % 8);
            }
        }
        Some(out)
    }

    /// k/8 message bytes -> every bit of the codeword, one per H column (0 or 1), the
    /// punctured and filler ones too (for checks against an independent H).
    pub fn encode_full(&self, message: &[u8]) -> Option<Vec<u8>> {
        if message.len() * 8 != self.k {
            return None;
        }
        let mut x = vec![0u64; self.n.div_ceil(64)];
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
        Some((0..self.n).map(|b| ((x[b / 64] >> (b % 64)) & 1) as u8).collect())
    }

    /// Soft decode one codeword: N LLRs (positive = bit 0) -> (message or None,
    /// iterations); None after MAX_ITERATIONS. The same decoder as
    /// [`decode_many`](Self::decode_many), with one lane.
    pub fn decode(&self, llr: &[f64]) -> (Option<Vec<u8>>, u32) {
        assert_eq!(llr.len(), self.sent.len(), "one LLR per sent bit");
        self.decode_lanes::<1>(llr).pop().expect("one codeword in, one result out")
    }

    /// Decode many codewords (`llr` = n x N values, codeword after codeword) on up to
    /// `threads` threads (0 = as many as the CPU has). The codewords are independent, so
    /// the results equal decoding them one by one, in the same order, whatever the split.
    pub fn decode_many(&self, llr: &[f64], threads: usize) -> Vec<(Option<Vec<u8>>, u32)> {
        let _p = crate::profile::span(crate::profile::Stage::Ldpc);
        // (N per codeword; a whole circular buffer for FullCode's graph)
        let w = self.sent.len();
        assert_eq!(llr.len() % w, 0, "llr length is not a multiple of {w}");
        let n = llr.len() / w;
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
                .chunks(per * w)
                .map(|part| s.spawn(move || self.decode_lanes::<LANES>(part)))
                .collect();
            handles.into_iter().flat_map(|h| h.join().expect("LDPC thread panicked")).collect()
        })
    }

    /// As [`decode_many`](Self::decode_many) with all threads, and the soft bits after decoding, also of a codeword that
    /// failed: they are better than those that came in (rounds.rs). At most `iterations`.
    pub fn soft_many(&self, llr: &[f64], iterations: u32) -> Vec<(Option<Vec<u8>>, Vec<f32>)> {
        let w = self.sent.len();
        let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
        let groups = (llr.len() / w).div_ceil(LANES);
        std::thread::scope(|s| {
            let handles: Vec<_> = llr.chunks(groups.div_ceil(threads).max(1) * LANES * w)
                .map(|part| s.spawn(move || part.chunks(LANES * w).flat_map(|g| self.soft_lanes::<LANES>(g, iterations)).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|h| h.join().expect("LDPC thread panicked")).collect()
        })
    }

    /// Up to L codewords, side by side as in decode_lanes, all to the end of the slowest.
    fn soft_lanes<const L: usize>(&self, llr: &[f64], iterations: u32) -> Vec<(Option<Vec<u8>>, Vec<f32>)> {
        let _p = crate::profile::span(crate::profile::Stage::Ldpc);
        let w = self.sent.len();
        let mut total = vec![[0.0f32; L]; self.n];
        let mut r = vec![[0.0f32; L]; self.chk.len()];
        for &col in &self.known {
            total[col as usize] = [KNOWN_LLR; L];
        }
        for (l, c) in llr.chunks(w).enumerate() {
            for (&col, &x) in self.sent.iter().zip(c) {
                total[col as usize][l] = x as f32;
            }
        }
        let n = llr.len() / w;
        let holds = |total: &[[f32; L]]| (0..n).map(|l| self.lane_unsatisfied(total, l) == 0).collect::<Vec<bool>>();
        let mut ok = holds(&total);
        for _ in 0..iterations {
            if ok.iter().all(|&o| o) {
                break;
            }
            self.iterate(&mut total, &mut r);
            ok = holds(&total);
        }
        (0..n).map(|l| (ok[l].then(|| self.lane_message(&total, l)), self.sent.iter().map(|&c| total[c as usize][l]).collect())).collect()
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
        let w = self.sent.len();
        let n = llr.len() / w;
        let mut out: Vec<(Option<Vec<u8>>, u32)> = vec![(None, 0); n];
        let mut total = vec![[0.0f32; L]; self.n]; // channel LLR + all incoming messages, per bit
        let mut r = vec![[0.0f32; L]; self.chk.len()]; // check -> bit messages, per edge
        let mut hard = vec![0u32; self.n]; // per bit: bit l set = lane l decides 1 (total < 0)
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
                    let src = &llr[c * w..(c + 1) * w];
                    // punctured bits start at 0 (no information), fillers at "surely 0",
                    // the sent ones at their channel LLR
                    if self.n != w {
                        total.iter_mut().for_each(|t| t[l] = 0.0);
                    }
                    for &col in &self.known {
                        total[col as usize][l] = KNOWN_LLR;
                    }
                    for (&col, &x) in self.sent.iter().zip(src) {
                        total[col as usize][l] = x as f32;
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
                small[l] = self.factor * min1[l];
                other_small[l] = self.factor * min2[l];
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

/// The edges (check, bit) of a 5G NR code's first `rows` x `cols` blocks, sorted.
fn nr_edges(t: &NrCode, rows: usize, cols: usize) -> (Vec<u32>, Vec<u32>) {
    let z = t.z;
    // circulant (rb, cb, P): check rb * Z + r holds bit cb * Z + (r + P) mod Z
    let mut edges: Vec<(u32, u32)> = Vec::with_capacity(t.circulants.len() * z);
    for &(rb, cb, p) in t.circulants.iter().filter(|c| (c.0 as usize) < rows && (c.1 as usize) < cols) {
        for r in 0..z {
            edges.push(((rb as usize * z + r) as u32, (cb as usize * z + (r + p as usize) % z) as u32));
        }
    }
    edges.sort_unstable();
    edges.into_iter().unzip()
}

/// A 5G NR code with its whole base graph, for the redundancy versions of repeats
/// (38.212 5.4.2.1; DECISIONS D5, IR-HARQ). The circular buffer is every column from 2Z
/// on (N_cb = 66 Z on BG1, 50 Z on BG2), the fillers in it never sent; redundancy
/// version rv sends N bits from k0 = (0, 17, 33, 56)[rv] Z (BG1) or (0, 13, 25, 43)[rv] Z
/// (BG2) on, fillers skipped, wrapping around. RV0 is exactly what Code::nr sends.
pub struct FullCode {
    /// the decoder's graph: its `sent` is the buffer without the fillers, in column order
    /// (the LLRs of a combined reception, one per buffer position)
    pub code: Code,
    /// per redundancy version: the N buffer positions (indices into code.sent) it sends
    pub rv_pos: [Vec<u32>; 4],
    /// RV0's code (its encoder gives the columns of its blocks)
    base: &'static Code,
    /// the extension checks past RV0's rows, in order: (its own parity column, the other
    /// columns); each such column appears in no check before its own (38.212's
    /// extension rows: the identity on a new parity block)
    ext: Vec<(u32, Vec<u32>)>,
    /// RV0's checks (the extension checks follow them in `code`)
    base_checks: usize,
    /// per set of redundancy versions received (bit rv of the index): `code` without the
    /// extension checks whose own column none of them sent (code_for), built when first used
    trimmed: [OnceLock<Code>; 16],
}

impl FullCode {
    fn new(t: &NrCode, base: &'static Code) -> FullCode {
        let z = t.z;
        let (rows, cols) = if t.base_graph == 1 { (46, 68) } else { (42, 52) };
        let n = cols * z;
        let (chk, var) = nr_edges(t, rows, cols);
        let starts = check_starts(&chk);
        let info_cols = t.kb * z;
        let is_filler = |c: usize| c >= t.k && c < info_cols;
        let sent: Vec<u32> = (2 * z..n).filter(|&c| !is_filler(c)).map(|c| c as u32).collect();
        // extension checks: rows past RV0's; the parity column of each is its highest
        let mut ext = Vec::new();
        for w in starts.windows(2).skip(t.row_blocks * z) {
            let vars = &var[w[0]..w[1]];
            let own = *vars.iter().max().expect("a check has bits");
            assert!(own as usize >= t.col_blocks * z || vars.iter().all(|&v| (v as usize) < t.col_blocks * z),
                    "an extension check");
            ext.push((own, vars.iter().copied().filter(|&v| v != own).collect()));
        }
        let ncb = n - 2 * z;
        let starts_k0: [usize; 4] = if t.base_graph == 1 { [0, 17, 33, 56] } else { [0, 13, 25, 43] };
        let rv_pos = starts_k0.map(|m| {
            let k0 = m * z;
            let mut pos = Vec::with_capacity(N);
            let mut j = 0;
            while pos.len() < N {
                let col = 2 * z + (k0 + j) % ncb;
                if !is_filler(col) {
                    pos.push(sent.binary_search(&(col as u32)).expect("a buffer column") as u32);
                }
                j += 1;
            }
            pos
        });
        let code = Code { k: t.k, n, chk, var, starts, info: (0..t.k as u32).collect(), pivots: Vec::new(),
                          reduced: Vec::new(), sent, known: (t.k..info_cols).map(|c| c as u32).collect(),
                          factor: t.factor, info_air: Vec::new() }.with_info_air();
        FullCode { code, rv_pos, base, ext, base_checks: t.row_blocks * z, trimmed: [const { OnceLock::new() }; 16] }
    }

    /// The decoder's graph for a buffer that holds the bits of the redundancy versions in
    /// `mask` (bit rv) and zeros elsewhere: the whole graph without the extension checks
    /// whose own parity column is not among them. Same input layout as `code` (one LLR
    /// per buffer position) and the same result: such a check's own bit has LLR 0 and is
    /// in no other check, so every message it sends to its other bits is exactly 0 (the
    /// min-sum minimum includes that 0); it only costs time (the whole graph is 2.5-4.4 x
    /// slower per iteration than RV0's: rv0's mask gives RV0's checks alone).
    pub fn code_for(&self, mask: u8) -> &Code {
        self.trimmed[(mask & 15) as usize].get_or_init(|| {
            let mut sent_col = vec![false; self.code.n];
            for rv in (0..4).filter(|rv| mask >> rv & 1 == 1) {
                for &p in &self.rv_pos[rv] {
                    sent_col[self.code.sent[p as usize] as usize] = true;
                }
            }
            let keep: Vec<bool> = (0..self.code.starts.len() - 1)
                .map(|c| c < self.base_checks || sent_col[self.ext[c - self.base_checks].0 as usize])
                .collect();
            // the kept checks renumbered 0, 1, ... in their order
            let mut new_id = vec![0u32; keep.len()];
            let mut next = 0;
            for (c, &k) in keep.iter().enumerate() {
                new_id[c] = next;
                next += k as u32;
            }
            let (chk, var): (Vec<u32>, Vec<u32>) = self.code.chk.iter().zip(&self.code.var)
                .filter(|(c, _)| keep[**c as usize])
                .map(|(c, v)| (new_id[*c as usize], *v))
                .unzip();
            let starts = check_starts(&chk);
            Code { k: self.code.k, n: self.code.n, chk, var, starts, info: self.code.info.clone(), pivots: Vec::new(),
                   reduced: Vec::new(), sent: self.code.sent.clone(), known: self.code.known.clone(),
                   factor: self.code.factor, info_air: Vec::new() }.with_info_air()
        })
    }

    /// Every column of the whole code (0 or 1): RV0's code's columns, then each
    /// extension check's parity column, the XOR of its other bits. None: wrong length.
    pub fn encode_full(&self, message: &[u8]) -> Option<Vec<u8>> {
        let mut x = self.base.encode_full(message)?;
        x.resize(self.code.n, 0);
        let mut done = vec![false; self.code.n];
        done[..self.base.n].iter_mut().for_each(|d| *d = true);
        for (own, others) in &self.ext {
            debug_assert!(others.iter().all(|&v| done[v as usize]), "an extension check in order");
            x[*own as usize] = others.iter().fold(0, |p, &v| p ^ x[v as usize]);
            done[*own as usize] = true;
        }
        Some(x)
    }

    /// The 255 bytes redundancy version `rv` sends (bits MSB first, in air order).
    pub fn encode_rv(&self, message: &[u8], rv: usize) -> Option<Vec<u8>> {
        let x = self.encode_full(message)?;
        let mut out = vec![0u8; CODEWORD_BYTES];
        for (b, &p) in self.rv_pos[rv].iter().enumerate() {
            if x[self.code.sent[p as usize] as usize] == 1 {
                out[b / 8] |= 0x80 >> (b % 8);
            }
        }
        Some(out)
    }

    /// N soft bits received with redundancy version `rv` added to their buffer positions
    /// of `buffer` (one codeword's, code.sent.len() long).
    pub fn add_rv(&self, rv: usize, air: &[f64], buffer: &mut [f64]) {
        for (&p, &x) in self.rv_pos[rv].iter().zip(air) {
            buffer[p as usize] += x;
        }
    }
}

static CODES: [OnceLock<Code>; 6] = [const { OnceLock::new() }; 6];
static FULL: [OnceLock<FullCode>; 3] = [const { OnceLock::new() }; 3];

/// The whole-graph code of the 5G NR code named `fec` (None for the regular codes),
/// built once and kept.
pub fn full_of(fec: &str) -> Option<&'static FullCode> {
    let i = crate::ldpc_nr::CODES.iter().position(|t| t.fec == fec)?;
    let base = code_of(fec)?;
    Some(FULL[i].get_or_init(|| FullCode::new(crate::ldpc_nr::CODES[i], base)))
}

static SHORT: OnceLock<Code> = OnceLock::new();

/// The short M-FSK block's code (ldpc_nr::SHORT192: K 192, 576 bits sent), built once and kept.
pub fn short_code() -> &'static Code {
    SHORT.get_or_init(|| Code::nr(&crate::ldpc_nr::SHORT192))
}

/// The code named `fec` (NAMES), built once and kept (thread-safe).
pub fn code_of(fec: &str) -> Option<&'static Code> {
    let i = NAMES.iter().position(|&f| f == fec)?;
    Some(CODES[i].get_or_init(|| match crate::ldpc_nr::CODES.get(i) {
        Some(t) => Code::nr(t),
        None => Code::regular(k_of(fec).expect("every name has a K")),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_then_decode_with_noise() {
        for name in NAMES {
            let c = code_of(name).unwrap();
            let k = c.k;
            if name.ends_with("-reg") {
                assert_eq!(c.chk.len(), N * COL_WEIGHT);
            }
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
            assert_eq!(got.as_deref(), Some(&msg[..]), "{name}");
            assert!(it >= 1);
        }
    }

    /// The side-by-side decoder (8 lanes, lanes refilled as codewords finish) gives
    /// exactly what decoding each codeword alone gives: message and iterations.
    #[test]
    fn lanes_equal_one_lane() {
        let mut rng = crate::channel::Rng::new(7);
        for name in NAMES {
            let c = code_of(name).unwrap();
            let k = c.k;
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
            assert!(alone.iter().any(|r| r.0.is_some()) && alone.iter().any(|r| r.0.is_none()), "{name}: a mix");
            assert_eq!(c.decode_lanes::<LANES>(&llr), alone, "{name}");
            assert_eq!(c.decode_many(&llr, 3), alone, "{name}, threads");
        }
    }

    /// The input's volume changes nothing, neither the message nor the iterations: from a quiet microphone
    /// to a cable the soft bits grow a million times (a power of two: f32 then loses no bit). With the
    /// fillers at 1000 the loud ones decoded worse (audit a1-1).
    #[test]
    fn volume_does_not_matter() {
        let mut rng = crate::channel::Rng::new(23);
        for name in NAMES {
            let c = code_of(name).unwrap();
            let mut llr = Vec::new();
            for i in 0..32 {
                let msg: Vec<u8> = (0..c.k / 8).map(|_| rng.next_u64() as u8).collect();
                let cw = c.encode(&msg).unwrap();
                // around each code's threshold (rate 7/8, 2/3, 1/2)
                let sigma = match c.k { 1784 => 0.48, 1360 => 0.66, _ => 0.83 } * [0.97, 1.0, 1.03, 1.06][i % 4];
                llr.extend((0..N).map(|b| {
                    let x = if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -1.0 } else { 1.0 };
                    2.0 * (x + sigma * rng.normal()) / (sigma * sigma)
                }));
            }
            let usual = c.decode_many(&llr, 0);
            assert!(usual.iter().any(|r| r.0.is_some()), "{name}: none decodes, this shows nothing");
            for scale in [1.0 / 1048576.0, 1048576.0] {
                let scaled: Vec<f64> = llr.iter().map(|v| v * scale).collect();
                let same = c.decode_many(&scaled, 0).iter().zip(&usual).filter(|(a, b)| a == b).count();
                assert_eq!(same, usual.len(), "{name}, soft bits x {scale}: codewords with the same result");
            }
        }
    }

    /// A 5G NR codeword satisfies every check of its H, carries the message in columns
    /// 0 .. K-1, zeros in the fillers, and is sent from column 2Z on without the fillers.
    #[test]
    fn nr_layout() {
        for t in crate::ldpc_nr::CODES.into_iter().chain([&crate::ldpc_nr::SHORT192]) {
            let c = code_of(t.fec).unwrap_or_else(super::short_code);
            assert_eq!(c.sent.len(), t.n_tx, "{}", t.fec);
            let msg: Vec<u8> = (0..c.k / 8).map(|i| (i * 91 % 256) as u8).collect();
            let x = c.encode_full(&msg).unwrap();
            for w in c.starts.windows(2) {
                assert_eq!(c.var[w[0]..w[1]].iter().fold(0, |p, &v| p ^ x[v as usize]), 0, "{}", t.fec);
            }
            for i in 0..c.k {
                assert_eq!(x[i], (msg[i / 8] >> (7 - i % 8)) & 1, "{}: message bit {i}", t.fec);
            }
            assert!(x[c.k..t.kb * t.z].iter().all(|&b| b == 0), "{}: fillers", t.fec);
            assert_eq!(c.sent[0] as usize, 2 * t.z);
            assert!(c.sent.windows(2).all(|w| w[0] < w[1]) && !c.sent.iter().any(|&s| c.known.contains(&s)));
            let cw = c.encode(&msg).unwrap();
            for (b, &col) in c.sent.iter().enumerate() {
                assert_eq!((cw[b / 8] >> (7 - b % 8)) & 1, x[col as usize]);
            }
        }
    }

    /// The short block's code (K 192, 576 bits): 24 bytes in, 72 out; the side-by-side
    /// decoder equals one lane; on BPSK + AWGN it decodes at Es/N0 -1.5 dB (fec-lab and E63's
    /// Python decoder: FER 1 % near -2.9 dB for K 128 at rate 1/3, K 192 no worse) and not at
    /// -6 dB, so the measurement can fail.
    #[test]
    fn short_code() {
        let c = super::short_code();
        assert_eq!((c.k, c.sent.len(), c.message_bytes()), (192, 576, 24));
        assert_eq!(c.encode(&[0u8; 24]).unwrap(), vec![0u8; 72]);
        assert!(c.encode(&[0u8; 23]).is_none());
        let mut rng = crate::channel::Rng::new(19);
        let run = |esn0_db: f64, n: usize, rng: &mut crate::channel::Rng| -> (usize, Vec<f64>) {
            let sigma = (0.5 / 10f64.powf(esn0_db / 10.0)).sqrt();
            let mut llr = Vec::new();
            let mut msgs = Vec::new();
            for _ in 0..n {
                let msg: Vec<u8> = (0..24).map(|_| rng.next_u64() as u8).collect();
                let cw = c.encode(&msg).unwrap();
                for b in 0..576 {
                    let x = if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -1.0 } else { 1.0 };
                    llr.push(2.0 * (x + sigma * rng.normal()) / (sigma * sigma));
                }
                msgs.push(msg);
            }
            let got = c.decode_many(&llr, 0);
            let ok = got.iter().zip(&msgs).filter(|(g, m)| g.0.as_deref() == Some(m.as_slice())).count();
            (ok, llr)
        };
        let (ok, llr) = run(-1.5, 200, &mut rng);
        assert!(ok >= 198, "Es/N0 -1.5 dB: {ok} / 200 decoded");
        let alone: Vec<_> = llr.chunks(576).map(|cw| c.decode(cw)).collect();
        assert_eq!(c.decode_lanes::<LANES>(&llr), alone);
        let (bad, _) = run(-6.0, 50, &mut rng);
        assert!(bad <= 5, "Es/N0 -6 dB: {bad} / 50 decoded (should be hopeless)");
    }

    /// The whole graph (FullCode): its codewords satisfy every check, agree with RV0's
    /// code on its columns, and RV0 sends exactly what Code::encode sends.
    #[test]
    fn full_code_extends_rv0() {
        for t in crate::ldpc_nr::CODES {
            let f = full_of(t.fec).unwrap();
            let c = code_of(t.fec).unwrap();
            let buffer = if t.base_graph == 1 { 66 } else { 50 } * t.z - (t.kb * t.z - t.k);
            assert_eq!(f.code.sent.len(), buffer, "{}", t.fec);
            for seed in 0..3u32 {
                let msg: Vec<u8> = (0..c.k / 8).map(|i| (i as u32 * 73 + seed * 41) as u8).collect();
                let x = f.encode_full(&msg).unwrap();
                for w in f.code.starts.windows(2) {
                    assert_eq!(f.code.var[w[0]..w[1]].iter().fold(0, |p, &v| p ^ x[v as usize]), 0, "{}", t.fec);
                }
                assert_eq!(&x[..c.n], &c.encode_full(&msg).unwrap()[..], "{}", t.fec);
                assert_eq!(f.encode_rv(&msg, 0), c.encode(&msg), "{}: RV0", t.fec);
                for rv in 1..4 {
                    assert_ne!(f.encode_rv(&msg, rv), c.encode(&msg), "{}: RV{rv} sends other bits", t.fec);
                }
            }
        }
    }

    /// Noisy receptions summed on the buffer: two redundancy versions (0 + 2) decode where
    /// the same version twice (chase) mostly does not (fec-lab harq: +1.3 dB on 2/3), and
    /// RV3 alone decodes on a clean channel (a listener who heard only the repeat).
    #[test]
    fn redundancy_versions_combine() {
        let mut rng = crate::channel::Rng::new(5);
        let f = full_of("ldpc23").unwrap();
        let c = code_of("ldpc23").unwrap();
        // Es/N0 -3.3 dB per reception: between IR 0+2 (-4.0) and chase 0+0 (-2.7)
        let sigma = (1.0 / (2.0 * 10f64.powf(-3.3 / 10.0))).sqrt();
        let (mut ir, mut chase) = (0, 0);
        let rx = |cw: &[u8], rng: &mut crate::channel::Rng| -> Vec<f64> {
            (0..N).map(|b| {
                let x = if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -1.0 } else { 1.0 };
                2.0 * (x + sigma * rng.normal()) / (sigma * sigma)
            }).collect()
        };
        for _ in 0..20 {
            let msg: Vec<u8> = (0..c.k / 8).map(|_| rng.next_u64() as u8).collect();
            let (a, b) = (f.encode_rv(&msg, 0).unwrap(), f.encode_rv(&msg, 2).unwrap());
            let mut buf = vec![0.0; f.code.sent.len()];
            f.add_rv(0, &rx(&a, &mut rng), &mut buf);
            f.add_rv(2, &rx(&b, &mut rng), &mut buf);
            ir += (f.code.decode(&buf).0.as_deref() == Some(&msg[..])) as usize;
            let mut buf = vec![0.0; f.code.sent.len()];
            f.add_rv(0, &rx(&a, &mut rng), &mut buf);
            f.add_rv(0, &rx(&a, &mut rng), &mut buf);
            chase += (f.code.decode(&buf).0.as_deref() == Some(&msg[..])) as usize;
        }
        assert!(ir >= 16 && chase <= 8, "IR {ir} / 20, chase {chase} / 20");
        // the trimmed graph (code_for) decodes exactly as the whole one, faster
        for (mask, rvs) in [(1u8, &[0usize][..]), (5, &[0, 2]), (8, &[3]), (15, &[0, 1, 2, 3])] {
            let msg: Vec<u8> = (0..c.k / 8).map(|_| rng.next_u64() as u8).collect();
            let mut buf = vec![0.0; f.code.sent.len()];
            for &rv in rvs {
                f.add_rv(rv, &rx(&f.encode_rv(&msg, rv).unwrap(), &mut rng), &mut buf);
            }
            assert_eq!(f.code_for(mask).decode(&buf), f.code.decode(&buf), "mask {mask}");
        }
        assert_eq!(f.code_for(1).starts.len(), c.starts.len(), "rv0 alone: RV0's checks");
        // (the four versions together do not cover the whole buffer of 2/3: 4 x 2040 bits
        // overlap; the checks of the columns none sends stay out)
        assert!(f.code_for(15).starts.len() <= f.code.starts.len());
        // RV3 alone, clean
        let msg: Vec<u8> = (0..c.k / 8).map(|i| (i * 7) as u8).collect();
        let cw = f.encode_rv(&msg, 3).unwrap();
        let mut buf = vec![0.0; f.code.sent.len()];
        let llr: Vec<f64> = (0..N).map(|b| if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 { -8.0 } else { 8.0 }).collect();
        f.add_rv(3, &llr, &mut buf);
        assert_eq!(f.code.decode(&buf).0.as_deref(), Some(&msg[..]), "RV3 alone");
    }
}
