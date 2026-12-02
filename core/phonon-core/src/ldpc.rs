//! LDPC codes with soft-decision decoding (Python: `ldpc.py`, PROTOCOL 7.2).
//!
//! Every codeword is N = 2040 bits (255 bytes); the rate is set by the message bits K:
//! "ldpc" 1784 (7/8), "ldpc23" 1360 (2/3), "ldpc12" 1016 (1/2). The parity-check matrix
//! H is BUILT by a normative procedure (column weight 3, no 4-cycles where avoidable,
//! lowest degree, fmix32 tie-break), so it is not stored anywhere: [`Code::new`] builds it.
//!
//! The decoder is the same normalized min-sum (factor 0.75, up to 50 iterations, early
//! stop) in the same floating-point order as the numpy reference, so the decoded bits AND
//! the iteration counts are identical (tests/test_core.py checks this).

use std::sync::OnceLock;

use crate::hash::fmix32;

pub const N: usize = 2040;
pub const COL_WEIGHT: usize = 3;
pub const NORMALIZATION: f64 = 0.75;
pub const MAX_ITERATIONS: u32 = 50;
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
    /// The 3 edges of every variable, ascending (the order the reference sums them in).
    var_edges: Vec<[u32; COL_WEIGHT]>,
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
        let mut var_edges = vec![[0u32; COL_WEIGHT]; N];
        let mut fill = vec![0usize; N];
        for (e, &v) in var.iter().enumerate() {
            var_edges[v as usize][fill[v as usize]] = e as u32;
            fill[v as usize] += 1;
        }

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
        Code { k, chk, var, starts, var_edges, info, pivots, reduced: h }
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

    /// All parity checks hold for these hard decisions (true = bit 1).
    fn checks_hold(&self, hard: &[bool]) -> bool {
        self.starts.windows(2).all(|w| {
            (w[0]..w[1]).fold(false, |p, e| p ^ hard[self.var[e] as usize]) == false
        })
    }

    /// Unsatisfied parity checks (the profiler's trace only, B1).
    fn unsatisfied(&self, hard: &[bool]) -> u32 {
        self.starts.windows(2).filter(|w| (w[0]..w[1]).fold(false, |p, e| p ^ hard[self.var[e] as usize])).count() as u32
    }

    fn message_from(&self, total: &[f64]) -> Vec<u8> {
        let mut out = vec![0u8; self.k / 8];
        for (i, &pos) in self.info.iter().enumerate() {
            if total[pos as usize] < 0.0 {
                out[i / 8] |= 0x80 >> (i % 8);
            }
        }
        out
    }

    /// Soft decode one codeword: N LLRs (positive = bit 0) -> (message or None,
    /// iterations). Python `ldpc.decode` for one row; None after MAX_ITERATIONS.
    pub fn decode(&self, llr: &[f64]) -> (Option<Vec<u8>>, u32) {
        assert_eq!(llr.len(), N, "an LDPC codeword has {N} LLRs");
        let hard: Vec<bool> = llr.iter().map(|&l| l < 0.0).collect();
        if self.checks_hold(&hard) {
            return (Some(self.message_from(llr)), 0);
        }
        let n_edges = self.chk.len();
        let mut r = vec![0.0f64; n_edges]; // check -> variable messages
        let mut q = vec![0.0f64; n_edges]; // variable -> check
        let mut total = llr.to_vec();
        let mut hard = hard;
        // the profiler's trace (B1): unsatisfied checks before and after each iteration;
        // measured only, the decoding is the same
        let mut trace = crate::profile::on().then(|| vec![self.unsatisfied(&hard)]);
        for it in 1..=MAX_ITERATIONS {
            for w in self.starts.windows(2) {
                let (s, end) = (w[0], w[1]);
                // Extrinsic messages into this check, the parity of their signs and the
                // two smallest magnitudes (the reference's reduceat steps, per check).
                let mut sign_par = false;
                let mut min1 = f64::INFINITY;
                for e in s..end {
                    q[e] = total[self.var[e] as usize] - r[e];
                    sign_par ^= q[e] < 0.0;
                    min1 = min1.min(q[e].abs());
                }
                let mut n_min = 0u32;
                let mut min2 = f64::INFINITY;
                for e in s..end {
                    let mag = q[e].abs();
                    if mag == min1 {
                        n_min += 1;
                    } else {
                        min2 = min2.min(mag);
                    }
                }
                if n_min >= 2 {
                    min2 = min1;
                }
                for e in s..end {
                    let mag = q[e].abs();
                    let other = if mag == min1 && n_min == 1 { min2 } else { min1 };
                    let neg = q[e] < 0.0;
                    let sign = if sign_par ^ neg { -1.0 } else { 1.0 };
                    r[e] = NORMALIZATION * sign * other;
                }
            }
            // New totals: channel LLR + the sum of the incoming messages, summed in the
            // reference's order (0 + r_e0 + r_e1 + r_e2, then added to the LLR).
            for v in 0..N {
                let [a, b, c] = self.var_edges[v];
                let sum = ((0.0 + r[a as usize]) + r[b as usize]) + r[c as usize];
                total[v] = llr[v] + sum;
                hard[v] = total[v] < 0.0;
            }
            if self.checks_hold(&hard) {
                if let Some(t) = trace.as_mut() {
                    t.push(0);
                    crate::profile::ldpc_trace(t, Some(it), self.starts.len() - 1);
                }
                return (Some(self.message_from(&total)), it);
            }
            if let Some(t) = trace.as_mut() {
                t.push(self.unsatisfied(&hard));
            }
        }
        if let Some(t) = trace.as_ref() {
            crate::profile::ldpc_trace(t, None, self.starts.len() - 1);
        }
        (None, MAX_ITERATIONS)
    }
}

impl Code {
    /// decode, counted by the profiler (B0) when it is on.
    fn decode_counted(&self, llr: &[f64]) -> (Option<Vec<u8>>, u32) {
        let t = crate::profile::codeword_start();
        let r = self.decode(llr);
        crate::profile::codeword_end(t, r.0.is_some(), r.1);
        r
    }

    /// Decode many codewords (`llr` = n x N values, codeword after codeword) on up to
    /// `threads` threads (0 = as many as the CPU has). The codewords are independent, so
    /// the results equal decoding them one by one, in the same order.
    pub fn decode_many(&self, llr: &[f64], threads: usize) -> Vec<(Option<Vec<u8>>, u32)> {
        let _p = crate::profile::span(crate::profile::Stage::Ldpc);
        assert_eq!(llr.len() % N, 0, "llr length is not a multiple of {N}");
        let n = llr.len() / N;
        let threads = if threads == 0 {
            std::thread::available_parallelism().map_or(1, |t| t.get())
        } else {
            threads
        }
        .min(n.max(1));
        if threads <= 1 {
            return llr.chunks(N).map(|cw| self.decode_counted(cw)).collect();
        }
        // Split the codewords into `threads` runs; thread::scope lets the threads borrow
        // `llr` and `self` and guarantees they have finished when the scope ends.
        let per = n.div_ceil(threads);
        std::thread::scope(|s| {
            let handles: Vec<_> = llr
                .chunks(per * N)
                .map(|part| s.spawn(move || part.chunks(N).map(|cw| self.decode_counted(cw)).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|h| h.join().expect("LDPC thread panicked")).collect()
        })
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
}
