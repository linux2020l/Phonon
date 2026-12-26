//! The segment header's code (EXPERIMENT exp/slow-ofdm: the next format): a polar code of 256 bits, 176 of them
//! information (the last 24 a CRC), read by a list decoder of 8. At the same length as a
//! Reed-Solomon code with hard decisions it needs 1.6-5 dB less (notes 2026-12-24, format-candidates 2).
//!
//! The code: u[0..256], the information in the places the construction chose, the others 0; x = u G (Arikan's
//! transform); x goes out, bit j at place ORDER(j). Which places carry information: Bhattacharyya's bound from
//! z = 0.5, a tie to the lower place.
//! ORDER: Fisher-Yates by xorshift32 seeded with 0x9E37_79B9 (as mfsk::permutation).

use std::sync::OnceLock;

/// The code's length, the information bits (with the CRC).
pub const N: usize = 256;
pub const INFO: usize = 176;
const CRC_BITS: usize = 24;
pub const FIELD_BITS: usize = INFO - CRC_BITS;
/// Paths the decoder keeps.
const LIST: usize = 8;

/// 5G's CRC24C (polynomial 0xB2B117), started from ones, over bits.
fn crc24(bits: &[u8]) -> u32 {
    bits.iter().fold(0xFF_FFFF, |r, &b| {
        let top = (r >> 23) as u8 ^ b;
        let r = (r << 1) & 0xFF_FFFF;
        if top & 1 == 1 { r ^ 0xB2_B117 } else { r }
    })
}

struct Tables {
    /// the places of u that carry information, ascending
    info: Vec<usize>,
    frozen: [bool; N],
    /// where x[j] goes on air
    order: Vec<usize>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        fn split(z: &[f64]) -> Vec<f64> {
            if z.len() == 1 { return z.to_vec(); }
            let (a, b) = z.split_at(z.len() / 2);
            let worse: Vec<f64> = a.iter().zip(b).map(|(a, b)| a + b - a * b).collect();
            let better: Vec<f64> = a.iter().zip(b).map(|(a, b)| a * b).collect();
            [split(&worse), split(&better)].concat()
        }
        let z = split(&[0.5; N]);
        let mut by: Vec<usize> = (0..N).collect();
        by.sort_by(|&a, &b| z[a].total_cmp(&z[b])); // stable: a tie to the lower place
        let mut info = by[..INFO].to_vec();
        info.sort();
        let mut frozen = [true; N];
        info.iter().for_each(|&i| frozen[i] = false);
        let mut order: Vec<usize> = (0..N).collect();
        let mut x = 0x9E37_79B9u32;
        for i in (1..N).rev() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            order.swap(i, x as usize % (i + 1));
        }
        Tables { info, frozen, order }
    })
}

/// FIELD_BITS bits (0 / 1) -> N bits on air. `mask`: added (XOR) to the CRC; 0 for all but a two-way link (header::link_mask).
pub fn encode(fields: &[u8], mask: u32) -> Vec<u8> {
    assert_eq!(fields.len(), FIELD_BITS);
    let t = tables();
    let crc = crc24(fields) ^ mask;
    let mut x = [0u8; N];
    let all = fields.iter().copied().chain((0..CRC_BITS).rev().map(|i| (crc >> i) as u8 & 1));
    t.info.iter().zip(all).for_each(|(&i, b)| x[i] = b);
    let mut h = 1;
    while h < N {
        for i in (0..N).step_by(2 * h) {
            for j in i..i + h { x[j] ^= x[j + h]; }
        }
        h *= 2;
    }
    let mut out = vec![0; N];
    (0..N).for_each(|j| out[t.order[j]] = x[j]);
    out
}

/// One decoder pass: the paths' costs and what they decided.
struct Paths {
    cost: Vec<f64>,
    u: Vec<[u8; N]>,
}

impl Paths {
    /// A node of the tree over the LLRs of every path: each path's bits of this stretch, and which path each
    /// one came from.
    fn node(&mut self, llr: Vec<Vec<f64>>, lo: usize) -> (Vec<Vec<u8>>, Vec<usize>) {
        let n = llr[0].len();
        if n == 1 {
            return self.leaf(&llr, lo);
        }
        let h = n / 2;
        let left = llr.iter().map(|l| (0..h).map(|i| l[i].signum() * l[i + h].signum() * l[i].abs().min(l[i + h].abs())).collect()).collect();
        let (x1, from1) = self.node(left, lo);
        let right = x1.iter().zip(&from1).map(|(x, &p)| (0..h).map(|i| llr[p][i + h] + (1.0 - 2.0 * x[i] as f64) * llr[p][i]).collect()).collect();
        let (x2, from2) = self.node(right, lo + h);
        let x = x2.iter().zip(&from2).map(|(b, &p)| (0..h).map(|i| x1[p][i] ^ b[i]).chain(b.iter().copied()).collect()).collect();
        (x, from2.iter().map(|&p| from1[p]).collect())
    }

    fn leaf(&mut self, llr: &[Vec<f64>], i: usize) -> (Vec<Vec<u8>>, Vec<usize>) {
        // what deciding 0 / 1 against the LLR costs
        let zero = |p: usize| self.cost[p] + (-llr[p][0]).max(0.0);
        let one = |p: usize| self.cost[p] + llr[p][0].max(0.0);
        let k = llr.len();
        if tables().frozen[i] {
            self.cost = (0..k).map(zero).collect();
            return (vec![vec![0]; k], (0..k).collect());
        }
        let mut all: Vec<(f64, usize, u8)> = (0..k).map(|p| (zero(p), p, 0)).chain((0..k).map(|p| (one(p), p, 1))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.truncate(LIST);
        self.cost = all.iter().map(|a| a.0).collect();
        self.u = all.iter().map(|a| { let mut u = self.u[a.1]; u[i] = a.2; u }).collect();
        (all.iter().map(|a| vec![a.2]).collect(), all.iter().map(|a| a.1).collect())
    }
}

/// N LLRs in the order on air (positive: a 0) -> the FIELD_BITS bits whose CRC is right with one of `masks`, and which one; or None.
pub fn decode(llr: &[f64], masks: &[u32]) -> Option<(Vec<u8>, usize)> {
    if llr.len() != N || llr.iter().any(|v| !v.is_finite()) || llr.iter().all(|v| *v == 0.0) {
        return None;
    }
    let t = tables();
    let l: Vec<f64> = (0..N).map(|j| llr[t.order[j]]).collect();
    let mut p = Paths { cost: vec![0.0], u: vec![[0; N]] };
    p.node(vec![l], 0);
    // (the paths are in the order of their cost)
    p.u.iter().find_map(|u| {
        let bits: Vec<u8> = t.info.iter().map(|&i| u[i]).collect();
        let (fields, crc) = bits.split_at(FIELD_BITS);
        let sent = crc.iter().fold(0, |a, &b| a << 1 | b as u32) ^ crc24(fields);
        masks.iter().position(|&m| m == sent).map(|m| (fields.to_vec(), m))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;

    fn fields(r: &mut Rng) -> Vec<u8> {
        (0..FIELD_BITS).map(|_| (r.next_u64() >> 40) as u8 & 1).collect()
    }

    /// In white noise at 0 dB a bit (1.6 dB more a bit of information than the limit for 256 bits asks) nearly
    /// every block is read, at 2 dB every one; and never a wrong one. (The 240 / 164 bits first planned, 0 dB: this one 80.1 % of 6000, the lab's own decoder 80.5 % of 1500.)
    #[test]
    fn reads_in_noise() {
        let mut r = Rng::new(9);
        println!("info {:?} sum {}", &tables().info[..12], tables().info.iter().sum::<usize>());
        for (db, least) in [(20.0, 400), (2.0, 396), (1.0, 380), (0.0, 290)] {
            let s = 10f64.powf(-db / 20.0) / 2f64.sqrt();
            let good = (0..400).filter(|_| {
                let f = fields(&mut r);
                let llr: Vec<f64> = encode(&f, 0).iter().map(|&b| 2.0 * (1.0 - 2.0 * b as f64 + s * r.normal()) / (s * s)).collect();
                let got = decode(&llr, &[0]).map(|d| d.0);
                assert!(got.is_none() || got.as_ref() == Some(&f), "a wrong header");
                got.is_some()
            }).count();
            println!("{db} dB: {good} of 400");
            assert!(good >= least, "{db} dB: {good} of 400");
        }
    }

    #[test]
    fn noise_and_nothing_are_no_header() {
        let mut r = Rng::new(10);
        assert_eq!(decode(&[0.0; N], &[0, 0x5A_0001]), None);
        assert_eq!(decode(&[f64::NAN; N], &[0, 0x5A_0001]), None);
        assert_eq!(decode(&[1.0; 100], &[0, 0x5A_0001]), None);
        for _ in 0..3000 {
            let llr: Vec<f64> = (0..N).map(|_| 4.0 * r.normal()).collect();
            assert_eq!(decode(&llr, &[0]).map(|d| d.0), None);
        }
    }

    /// All ones (a bit stuck) or all zeros on air: the CRC starts from ones, so the empty word is refused.
    #[test]
    fn the_empty_word_is_refused() {
        assert_eq!(decode(&[5.0; N], &[0, 0x5A_0001]), None);
        assert_eq!(decode(&[-5.0; N], &[0, 0x5A_0001]), None);
    }
}
