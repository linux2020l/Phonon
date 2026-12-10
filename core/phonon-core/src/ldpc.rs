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
/// The LLR of a filler bit (known 0): large, finite (f32, no inf - inf in the decoder).
const KNOWN_LLR: f32 = 1000.0;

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
        // circulant (rb, cb, P): check rb * Z + r holds bit cb * Z + (r + P) mod Z
        let mut edges: Vec<(u32, u32)> = Vec::with_capacity(t.circulants.len() * z);
        for &(rb, cb, p) in t.circulants {
            for r in 0..z {
                edges.push(((rb as usize * z + r) as u32, (cb as usize * z + (r + p as usize) % z) as u32));
            }
        }
        edges.sort_unstable();
        let (chk, var): (Vec<u32>, Vec<u32>) = edges.into_iter().unzip();
        let starts = check_starts(&chk);
        // the parity part (columns kb * Z ..) is square and invertible: eliminating it
        // first makes every parity column a pivot, so the message stays in columns 0 .. K-1
        let (pivots, reduced) = eliminate(m, n, &chk, &var, info_cols..n);
        assert_eq!(pivots.len(), m, "the 5G NR parity part is invertible");
        let sent: Vec<u32> = (2 * z..n).filter(|&c| c < t.k || c >= info_cols).take(N).map(|c| c as u32).collect();
        assert_eq!(sent.len(), N, "the 5G NR code is long enough for one codeword");
        Code { k: t.k, n, chk, var, starts, info: (0..t.k as u32).collect(), pivots, reduced, sent,
               known: (t.k..info_cols).map(|c| c as u32).collect(), factor: t.factor, info_air: Vec::new() }
            .with_info_air()
    }

    pub fn message_bytes(&self) -> usize {
        self.k / 8
    }

    /// k/8 message bytes -> the 255 codeword bytes sent (bits MSB first, in air order).
    /// None if the length is wrong.
    pub fn encode(&self, message: &[u8]) -> Option<Vec<u8>> {
        let x = self.encode_full(message)?;
        let mut out = vec![0u8; CODEWORD_BYTES];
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
                    let src = &llr[c * N..(c + 1) * N];
                    // punctured bits start at 0 (no information), fillers at "surely 0",
                    // the sent ones at their channel LLR
                    if self.n != N {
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

static CODES: [OnceLock<Code>; 6] = [const { OnceLock::new() }; 6];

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

    /// A 5G NR codeword satisfies every check of its H, carries the message in columns
    /// 0 .. K-1, zeros in the fillers, and is sent from column 2Z on without the fillers.
    #[test]
    fn nr_layout() {
        for t in crate::ldpc_nr::CODES {
            let c = code_of(t.fec).unwrap();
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
}
