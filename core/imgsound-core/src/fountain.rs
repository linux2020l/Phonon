//! Fountain code (Python: `fountain.py`, PROTOCOL 9): a systematic random linear code
//! over GF(2). Symbol esi < K is source symbol esi itself; esi >= K is the XOR of a
//! pseudo-random subset of the source symbols, chosen by [`coefficient_words`]. The
//! receiver solves for the K source symbols from ANY K (or a few more) received symbols.
//!
//! The coefficient rows are bit-packed here (64 coefficients per u64), so the Gaussian
//! elimination XORs 64 columns at once; the Python version uses one bool per byte.

use std::collections::BTreeMap;

use crate::hash::fmix32;
use crate::packet::MAX_K;

fn bit(row: &[u64], col: usize) -> bool {
    (row[col / 64] >> (col % 64)) & 1 == 1
}

/// Coefficient row of symbol `esi` as bits: bit j % 64 of word j / 64 = coefficient of
/// source symbol j. Specification (PROTOCOL 9, all arithmetic mod 2^32):
/// - esi < k: only source symbol esi;
/// - esi >= k: key = (image_id << 16) | esi; 32-bit word w = fmix32(key + (w + 1) *
///   0x9E3779B9), its bit j (LSB first) = coefficient of source symbol 32 w + j;
///   all zero -> coefficient (esi mod k) set.
pub fn coefficient_words(image_id: u16, esi: u16, k: usize) -> Vec<u64> {
    let mut row = vec![0u64; k.div_ceil(64)];
    let e = esi as usize;
    if e < k {
        row[e / 64] |= 1 << (e % 64);
        return row;
    }
    let key = ((image_id as u32) << 16) | esi as u32;
    for w in 0..k.div_ceil(32) {
        let word = fmix32(key.wrapping_add((w as u32 + 1).wrapping_mul(0x9E37_79B9)));
        // Two 32-bit words make one u64: word w fills bits 32 * (w % 2) ... of u64 w / 2.
        row[w / 2] |= (word as u64) << (32 * (w % 2));
    }
    // Bits at and beyond k (the tail of the last word) are not coefficients: clear them.
    if k % 64 != 0 {
        let last = row.len() - 1;
        row[last] &= (1u64 << (k % 64)) - 1;
    }
    if row.iter().all(|&x| x == 0) {
        let j = e % k;
        row[j / 64] |= 1 << (j % 64);
    }
    row
}

/// The same row as one bool per source symbol (as Python's `fountain.coefficients`).
pub fn coefficients(image_id: u16, esi: u16, k: usize) -> Vec<bool> {
    let row = coefficient_words(image_id, esi, k);
    (0..k).map(|j| bit(&row, j)).collect()
}

/// Cut a payload into K source symbols of `symbol_size` bytes (the last one zero-padded).
pub fn split_source(payload: &[u8], symbol_size: usize) -> Vec<Vec<u8>> {
    let k = payload.len().div_ceil(symbol_size).max(1);
    (0..k)
        .map(|i| {
            let start = (i * symbol_size).min(payload.len());
            let end = ((i + 1) * symbol_size).min(payload.len());
            let mut s = payload[start..end].to_vec();
            s.resize(symbol_size, 0);
            s
        })
        .collect()
}

/// Encoded symbol number `esi`: the XOR of the selected source symbols.
pub fn encode_symbol(source: &[Vec<u8>], image_id: u16, esi: u16) -> Vec<u8> {
    let row = coefficient_words(image_id, esi, source.len());
    let mut out = vec![0u8; source.first().map_or(0, |s| s.len())];
    for (j, s) in source.iter().enumerate() {
        if bit(&row, j) {
            for (o, b) in out.iter_mut().zip(s) {
                *o ^= b;
            }
        }
    }
    out
}

/// Why a decoder could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecoderError {
    /// K zero or above the receiver limit (PROTOCOL 16.3).
    BadK(usize),
}

/// Collects the received symbols of one object and solves for its source symbols.
pub struct Decoder {
    k: usize,
    symbol_size: usize,
    image_id: u16,
    /// esi -> data. A BTreeMap is kept sorted by esi, as Python's `sorted(symbols)`.
    symbols: BTreeMap<u16, Vec<u8>>,
}

impl Decoder {
    pub fn new(k: usize, symbol_size: usize, image_id: u16) -> Result<Self, DecoderError> {
        if k == 0 || k > MAX_K {
            return Err(DecoderError::BadK(k));
        }
        Ok(Decoder { k, symbol_size, image_id, symbols: BTreeMap::new() })
    }

    /// Add a received symbol; a duplicate esi is ignored (the first one counts).
    /// Data of another length is cut or zero-padded to the symbol size.
    pub fn add(&mut self, esi: u16, data: &[u8]) {
        let mut d = data.to_vec();
        d.resize(self.symbol_size, 0);
        self.symbols.entry(esi).or_insert(d);
    }

    pub fn n_received(&self) -> usize {
        self.symbols.len()
    }

    /// Source symbols of the object.
    pub fn k(&self) -> usize {
        self.k
    }

    /// The received symbols by esi (sorted).
    pub fn symbols(&self) -> &BTreeMap<u16, Vec<u8>> {
        &self.symbols
    }

    /// Gaussian elimination over GF(2), the same steps as the Python reference.
    /// Returns (source symbols, known): rows not determined are zero and not known.
    pub fn solve(&self) -> (Vec<Vec<u8>>, Vec<bool>) {
        let k = self.k;
        let mut a: Vec<Vec<u64>> =
            self.symbols.keys().map(|&e| coefficient_words(self.image_id, e, k)).collect();
        let mut b: Vec<Vec<u8>> = self.symbols.values().cloned().collect();
        let n = a.len();

        // Reduced row echelon form; in GF(2) "subtract a row" = XOR it.
        let mut pivot_row_of: Vec<Option<usize>> = vec![None; k];
        let mut row = 0;
        for col in 0..k {
            if row >= n {
                break;
            }
            // The first row at or below `row` with a 1 in this column, else next column.
            // (`let ... else` = "if the pattern does not match, run the else block".)
            let Some(p) = (row..n).find(|&r| bit(&a[r], col)) else { continue };
            a.swap(row, p);
            b.swap(row, p);
            // Eliminate this column in every other row. Rust does not allow reading the
            // pivot row while another row of the same Vec is being changed, so the pivot
            // row is copied once per column (cheap next to the XORs).
            let pa = a[row].clone();
            let pb = b[row].clone();
            for r in 0..n {
                if r != row && bit(&a[r], col) {
                    a[r].iter_mut().zip(&pa).for_each(|(x, y)| *x ^= y);
                    b[r].iter_mut().zip(&pb).for_each(|(x, y)| *x ^= y);
                }
            }
            pivot_row_of[col] = Some(row);
            row += 1;
        }

        let mut source = vec![vec![0u8; self.symbol_size]; k];
        let mut known = vec![false; k];
        for (col, r) in pivot_row_of.iter().enumerate() {
            // Determined only if its pivot row has no other unknown left in it.
            if let Some(r) = *r {
                if a[r].iter().map(|w| w.count_ones()).sum::<u32>() == 1 {
                    source[col] = b[r].clone();
                    known[col] = true;
                }
            }
        }
        (source, known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_from_repair_symbols_only() {
        let payload: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 251) as u8).collect();
        let src = split_source(&payload, 50);
        let k = src.len();
        let mut dec = Decoder::new(k, 50, 0x1234).unwrap();
        // No source symbol at all: K + 10 repair symbols only.
        for esi in k..2 * k + 10 {
            dec.add(esi as u16, &encode_symbol(&src, 0x1234, esi as u16));
        }
        let (got, known) = dec.solve();
        assert!(known.iter().all(|&x| x));
        assert_eq!(got, src);
    }

    #[test]
    fn too_few_symbols_give_a_partial_result() {
        let src = split_source(&[7u8; 500], 50);
        let mut dec = Decoder::new(src.len(), 50, 1).unwrap();
        dec.add(3, &src[3]);
        let (got, known) = dec.solve();
        assert_eq!(known.iter().filter(|&&x| x).count(), 1);
        assert!(known[3] && got[3] == src[3]);
    }

    #[test]
    fn limits() {
        assert!(Decoder::new(0, 10, 0).is_err());
        assert!(Decoder::new(MAX_K + 1, 10, 0).is_err());
    }
}
