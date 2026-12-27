//! Fountain code (PROTOCOL 9): a systematic random linear code. Symbol esi < K is source symbol esi itself; esi >= K is
//! the sum of all source symbols, each times a pseudo-random coefficient. The receiver solves for the K source symbols
//! from ANY K received symbols (nearly always; a few more above [`MAX_K_BYTES`]).
//!
//! Two fields: GF(256) up to K = [`MAX_K_BYTES`], a byte a coefficient ([`coefficient_bytes`]): K random symbols are enough
//! in 99.6 %, one more in 99.998 %. Above it GF(2), a bit a coefficient ([`coefficient_words`], packed 64 to a u64, so the
//! elimination XORs 64 columns at once): 29 %, 58 % ..., which among hundreds of repair symbols is nothing, while bytes
//! would cost up to 64 MB of rows and seconds of work.

use std::collections::BTreeMap;

use crate::hash::fmix32;
use crate::packet::MAX_K;

/// Objects of up to this many source symbols have byte coefficients, GF(256); bigger ones bits, GF(2). On air (PROTOCOL 9).
pub const MAX_K_BYTES: usize = 2048;

/// Products in GF(256) modulo x^8 + x^4 + x^3 + x^2 + 1 (0x11D, the field of the QR codes), and the inverses.
struct Field {
    mul: [[u8; 256]; 256],
    inv: [u8; 256],
}

const fn product(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0;
    while b > 0 {
        if b & 1 == 1 { p ^= a; }
        a = (a << 1) ^ (if a & 0x80 != 0 { 0x1D } else { 0 });
        b >>= 1;
    }
    p
}

/// (made by the compiler: `static` with a `const` block costs nothing at run time)
static FIELD: Field = {
    let mut f = Field { mul: [[0; 256]; 256], inv: [0; 256] };
    let mut a = 1;
    while a < 256 {
        let mut b = 1;
        while b < 256 {
            let p = product(a as u8, b as u8);
            f.mul[a][b] = p;
            if p == 1 { f.inv[a] = b as u8; }
            b += 1;
        }
        a += 1;
    }
    f
};

/// acc += c * x in GF(256), byte by byte. Written as eight shifts and masks without a table look-up, for the compiler then
/// does 16 or 32 bytes at once (SSE2, NEON); no `unsafe`.
fn add_times(acc: &mut [u8], c: u8, x: &[u8]) {
    match c {
        0 => {}
        1 => xor_into(acc, x),
        _ => {
            let mask: [u8; 8] = std::array::from_fn(|i| if c >> i & 1 == 1 { 0xFF } else { 0 });
            for (a, &x) in acc.iter_mut().zip(x) {
                let (mut x, mut p) = (x, 0);
                for m in mask {
                    p ^= x & m;
                    x = (x << 1) ^ (0x1D & ((x as i8 >> 7) as u8)); // times x: the bit shifted out folds back
                }
                *a ^= p;
            }
        }
    }
}

fn bit(row: &[u64], col: usize) -> bool {
    (row[col / 64] >> (col % 64)) & 1 == 1
}

/// Coefficient row of symbol `esi` for K <= [`MAX_K_BYTES`]: byte j = the coefficient of source symbol j. Specification
/// (PROTOCOL 9): esi < k: 1 at esi, else 0. esi >= k: the words of [`coefficient_words`], byte j (the lowest first) of word
/// w = the coefficient of source symbol 4 w + j; all zero -> coefficient (esi mod k) = 1.
pub fn coefficient_bytes(image_id: u16, esi: u16, k: usize) -> Vec<u8> {
    let e = esi as usize;
    let mut row = vec![0u8; k];
    if e < k {
        row[e] = 1;
        return row;
    }
    let key = ((image_id as u32) << 16) | esi as u32;
    for (w, four) in row.chunks_mut(4).enumerate() {
        let word = fmix32(key.wrapping_add((w as u32 + 1).wrapping_mul(0x9E37_79B9)));
        four.copy_from_slice(&word.to_le_bytes()[..four.len()]);
    }
    if row.iter().all(|&x| x == 0) {
        row[e % k] = 1;
    }
    row
}

/// Coefficient row of symbol `esi` for K > [`MAX_K_BYTES`], as bits: bit j % 64 of word j / 64 = coefficient of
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

/// The coefficients of symbol `esi` whichever the field is, one per source symbol (bits: 0 or 1).
pub fn coefficients(image_id: u16, esi: u16, k: usize) -> Vec<u8> {
    if k <= MAX_K_BYTES {
        return coefficient_bytes(image_id, esi, k);
    }
    let row = coefficient_words(image_id, esi, k);
    (0..k).map(|j| bit(&row, j) as u8).collect()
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

/// Encoded symbol number `esi`: the sum of the source symbols, each times its coefficient.
pub fn encode_symbol(source: &[Vec<u8>], image_id: u16, esi: u16) -> Vec<u8> {
    if let Some(s) = source.get(esi as usize) {
        return s.clone();
    }
    let mut out = vec![0u8; source.first().map_or(0, |s| s.len())];
    let row = coefficients(image_id, esi, source.len());
    source.iter().zip(row).for_each(|(s, c)| add_times(&mut out, c, s));
    out
}

/// Why a decoder could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecoderError {
    /// K zero or above the receiver limit (PROTOCOL 16.3).
    BadK(usize),
}

/// A reduced row of the decoder's echelon form over GF(2): its coefficients from word `from` = c / 64 on
/// (c = its column, its lowest coefficient: the bits below c are zero, the words before `from` are
/// not stored) and its reduced data.
#[derive(Clone)]
struct Row {
    from: usize,
    words: Vec<u64>,
    data: Vec<u8>,
}

/// The same over GF(256): its coefficients from its column c on (the first one is 1).
#[derive(Clone)]
struct ByteRow {
    bytes: Vec<u8>,
    data: Vec<u8>,
}

/// Decoder::place of a column that has no row yet.
const FREE: u16 = u16::MAX;
/// ... of source symbol c itself, as received: the coefficient row is the unit row c and the data is
/// `symbols[c]` (not copied: most kept rows are these).
const UNIT: u16 = u16::MAX - 1;

/// Collects the received symbols of one object and solves for its source symbols.
///
/// Incremental ("on the fly") elimination: every symbol is reduced by the rows kept so far
/// the moment it arrives, and kept as the row of its lowest remaining coefficient, or
/// dropped (it told nothing new). The elimination's work is so done once, spread over the
/// reception, and [`Decoder::rank`] (= K when everything can be solved) is known at every
/// moment. Before (stability plan P3, 2026-11-30) every check ran a whole elimination from
/// scratch: 0.48 s for K = 8192 on a PC, repeated at every piece of audio for every
/// complete object, so the receiver fell behind real time. [`Decoder::solve`] now only
/// substitutes back.
///
/// The result equals the full elimination's ([`Decoder::solve_from_scratch`], kept as the
/// tests' reference): the reduced row echelon form of the received rows is unique, so the
/// same source symbols are determined, with the same bytes.
#[derive(Clone)]
pub struct Decoder {
    k: usize,
    symbol_size: usize,
    image_id: u16,
    /// esi -> data. A BTreeMap is kept sorted by esi: the solver takes the symbols in that order.
    symbols: BTreeMap<u16, Vec<u8>>,
    /// place[c] = where the kept row with lowest coefficient c is: in `rows`, UNIT, or FREE. Two
    /// bytes a column: the table is made for K columns at the first packet, whose K the sender
    /// chose (56 bytes a column were 459 kB for a packet of 156, audit a2-12).
    place: Vec<u16>,
    /// the kept rows: one of the two is used, by K (the code's field)
    rows: Vec<Row>,
    byte_rows: Vec<ByteRow>,
    rank: usize,
}

fn xor_into(acc: &mut [u8], x: &[u8]) {
    acc.iter_mut().zip(x).for_each(|(a, b)| *a ^= b);
}

impl Decoder {
    pub fn new(k: usize, symbol_size: usize, image_id: u16) -> Result<Self, DecoderError> {
        if k == 0 || k > MAX_K {
            return Err(DecoderError::BadK(k));
        }
        Ok(Decoder { k, symbol_size, image_id, symbols: BTreeMap::new(), place: vec![FREE; k], rows: vec![],
                     byte_rows: vec![], rank: 0 })
    }

    /// Add a received symbol; a duplicate esi is ignored (the first one counts).
    /// Data of another length is cut or zero-padded to the symbol size.
    pub fn add(&mut self, esi: u16, data: &[u8]) {
        if self.symbols.contains_key(&esi) {
            return;
        }
        let mut d = data.to_vec();
        d.resize(self.symbol_size, 0);
        let e = esi as usize;
        if e < self.k && self.place[e] == FREE {
            // a source symbol whose column is still free: kept as it is (no copy, no XOR)
            self.place[e] = UNIT;
            self.rank += 1;
            self.symbols.insert(esi, d);
            return;
        }
        let mut acc = d.clone();
        self.symbols.insert(esi, d);
        if self.k <= MAX_K_BYTES {
            self.reduce_and_keep_bytes(coefficient_bytes(self.image_id, esi, self.k), acc);
        } else {
            self.reduce_and_keep(&mut coefficient_words(self.image_id, esi, self.k), &mut acc);
        }
    }

    /// [`Decoder::reduce_and_keep`] over GF(256).
    fn reduce_and_keep_bytes(&mut self, mut row: Vec<u8>, mut data: Vec<u8>) {
        for c in 0..self.k {
            let x = row[c];
            if x == 0 {
                continue;
            }
            match self.place[c] {
                FREE => {
                    // divided by x, so that its first coefficient is 1
                    let by = &FIELD.mul[FIELD.inv[x as usize] as usize];
                    let scaled = |v: &[u8]| v.iter().map(|&a| by[a as usize]).collect::<Vec<u8>>();
                    self.place[c] = self.byte_rows.len() as u16;
                    self.byte_rows.push(ByteRow { bytes: scaled(&row[c..]), data: scaled(&data) });
                    self.rank += 1;
                    return;
                }
                UNIT => add_times(&mut data, x, &self.symbols[&(c as u16)]), // (column c is not looked at again)
                i => {
                    let kept = &self.byte_rows[i as usize];
                    add_times(&mut row[c..], x, &kept.bytes);
                    add_times(&mut data, x, &kept.data);
                }
            }
        }
    }

    /// Reduce a new row by the kept ones, lowest column first; keep it at its first free
    /// column, or drop it when it became zero (a combination of rows already kept).
    fn reduce_and_keep(&mut self, row: &mut [u64], data: &mut [u8]) {
        let mut w = 0; // the words before w are zero
        loop {
            while w < row.len() && row[w] == 0 {
                w += 1;
            }
            if w == row.len() {
                return; // nothing new
            }
            let c = w * 64 + row[w].trailing_zeros() as usize;
            match self.place[c] {
                FREE => {
                    self.place[c] = self.rows.len() as u16; // (at most K rows, K <= MAX_K = 8192)
                    self.rows.push(Row { from: w, words: row[w..].to_vec(), data: data.to_vec() });
                    self.rank += 1;
                    return;
                }
                UNIT => {
                    row[w] &= !(1u64 << (c % 64));
                    xor_into(data, &self.symbols[&(c as u16)]);
                }
                i => {
                    // the kept row has bit c and nothing below it: this clears bit c
                    let kept = &self.rows[i as usize];
                    row[kept.from..].iter_mut().zip(&kept.words).for_each(|(x, y)| *x ^= y);
                    xor_into(data, &kept.data);
                }
            }
        }
    }

    pub fn n_received(&self) -> usize {
        self.symbols.len()
    }

    /// Source symbols of the object.
    pub fn k(&self) -> usize {
        self.k
    }

    /// Independent rows kept so far; = K when every source symbol can be solved.
    pub fn rank(&self) -> usize {
        self.rank
    }

    /// Memory it holds, about (each Vec and map entry counted as 48 bytes more than its content).
    pub fn bytes(&self) -> usize {
        2 * self.k + self.symbols.len() * (self.symbol_size + 48)
            + self.rows.iter().map(|r| 8 * r.words.len() + r.data.len() + 2 * 48).sum::<usize>()
            + self.byte_rows.iter().map(|r| r.bytes.len() + r.data.len() + 2 * 48).sum::<usize>()
    }

    /// The received symbols by esi (sorted).
    pub fn symbols(&self) -> &BTreeMap<u16, Vec<u8>> {
        &self.symbols
    }

    /// (source symbols, known): the ones not determined are zero and not known.
    ///
    /// Back substitution, highest column first, so the higher rows are final when a row
    /// needs them. A kept row c has, above c, columns with a kept row and free columns
    /// (no row). Column j with a determined row: one XOR of source symbol j. Column j with
    /// an undetermined row: that row (its own column + free columns only) is added, which
    /// clears j and may add or cancel free columns. Row c is determined when no free
    /// column is left. The XORs only ever touch free columns and j itself, so the columns
    /// with a kept row to clear are those the row has at the start. A complete object
    /// (rank = K) has no free column: one XOR of data per coefficient, once.
    pub fn solve(&self) -> (Vec<Vec<u8>>, Vec<bool>) {
        let k = self.k;
        if k <= MAX_K_BYTES {
            return self.solve_bytes();
        }
        let n_words = k.div_ceil(64);
        let mut source = vec![vec![0u8; self.symbol_size]; k];
        let mut known = vec![false; k];
        // undetermined rows: (reduced coefficients, full width; reduced data), by column
        let mut open: BTreeMap<usize, (Vec<u64>, Vec<u8>)> = BTreeMap::new();
        for c in (0..k).rev() {
            match self.place[c] {
                FREE => {}
                UNIT => {
                    source[c] = self.symbols[&(c as u16)].clone();
                    known[c] = true;
                }
                i => {
                    let Row { from, words, data } = &self.rows[i as usize];
                    let mut row = vec![0u64; n_words];
                    row[*from..].copy_from_slice(words);
                    let mut acc = data.clone();
                    // the columns above c that have a kept row (fixed: see above)
                    let mut above: Vec<usize> = Vec::new();
                    for (wi, &word) in row.iter().enumerate().skip(*from) {
                        let mut bits = word;
                        while bits != 0 {
                            let j = wi * 64 + bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            if j > c && self.place[j] != FREE {
                                above.push(j);
                            }
                        }
                    }
                    for j in above {
                        if known[j] {
                            row[j / 64] &= !(1u64 << (j % 64));
                            xor_into(&mut acc, &source[j]);
                        } else {
                            let (rj, dj) = &open[&j];
                            row.iter_mut().zip(rj).for_each(|(x, y)| *x ^= y);
                            xor_into(&mut acc, dj);
                        }
                    }
                    // determined = only its own bit c is left
                    let only_c = row.iter().enumerate()
                        .all(|(wi, &x)| x == if wi == c / 64 { 1u64 << (c % 64) } else { 0 });
                    if only_c {
                        source[c] = acc;
                        known[c] = true;
                    } else {
                        open.insert(c, (row, acc));
                    }
                }
            }
        }
        (source, known)
    }

    /// [`Decoder::solve`] over GF(256). Of a row that is not determined only its coefficients at the free columns are kept
    /// (the other ones are cleared by then): an object that lacks a few packets costs hardly more than a whole one.
    fn solve_bytes(&self) -> (Vec<Vec<u8>>, Vec<bool>) {
        let k = self.k;
        let mut source = vec![vec![0u8; self.symbol_size]; k];
        let mut known = vec![false; k];
        let free: Vec<usize> = (0..k).filter(|&c| self.place[c] == FREE).collect();
        // undetermined rows by column: (coefficients at the free columns, reduced data)
        let mut open: BTreeMap<usize, (Vec<u8>, Vec<u8>)> = BTreeMap::new();
        for c in (0..k).rev() {
            match self.place[c] {
                FREE => {}
                UNIT => {
                    source[c] = self.symbols[&(c as u16)].clone();
                    known[c] = true;
                }
                i => {
                    let ByteRow { bytes, data } = &self.byte_rows[i as usize];
                    let mut acc = data.clone();
                    let mut rest: Vec<u8> = free.iter().map(|&f| if f > c { bytes[f - c] } else { 0 }).collect();
                    for (j, &x) in bytes.iter().enumerate().skip(1).map(|(d, x)| (c + d, x)) {
                        if x == 0 || self.place[j] == FREE {
                            continue;
                        }
                        if known[j] {
                            add_times(&mut acc, x, &source[j]);
                        } else {
                            let (rj, dj) = &open[&j];
                            add_times(&mut rest, x, rj);
                            add_times(&mut acc, x, dj);
                        }
                    }
                    if rest.iter().all(|&x| x == 0) {
                        source[c] = acc;
                        known[c] = true;
                    } else {
                        open.insert(c, (rest, acc));
                    }
                }
            }
        }
        (source, known)
    }

    /// The full Gaussian elimination from scratch over every received symbol. Kept as the reference that
    /// [`Decoder::solve`] is tested against, and for `examples/fountain_bench.rs`; the
    /// receiver does not use it. One elimination for both fields: the bits 0 and 1 are the same numbers in GF(256).
    pub fn solve_from_scratch(&self) -> (Vec<Vec<u8>>, Vec<bool>) {
        let k = self.k;
        let mut a: Vec<Vec<u8>> = self.symbols.keys().map(|&e| coefficients(self.image_id, e, k)).collect();
        let mut b: Vec<Vec<u8>> = self.symbols.values().cloned().collect();
        let n = a.len();

        // Reduced row echelon form.
        let mut pivot_row_of: Vec<Option<usize>> = vec![None; k];
        let mut row = 0;
        for col in 0..k {
            if row >= n {
                break;
            }
            // The first row at or below `row` with a coefficient in this column, else next column.
            // (`let ... else` = "if the pattern does not match, run the else block".)
            let Some(p) = (row..n).find(|&r| a[r][col] != 0) else { continue };
            a.swap(row, p);
            b.swap(row, p);
            let by = &FIELD.mul[FIELD.inv[a[row][col] as usize] as usize];
            a[row].iter_mut().chain(b[row].iter_mut()).for_each(|x| *x = by[*x as usize]);
            // Eliminate this column in every other row. Rust does not allow reading the
            // pivot row while another row of the same Vec is being changed, so the pivot
            // row is copied once per column (cheap next to the sums).
            let pa = a[row].clone();
            let pb = b[row].clone();
            for r in 0..n {
                let x = a[r][col];
                if r != row && x != 0 {
                    add_times(&mut a[r], x, &pa);
                    add_times(&mut b[r], x, &pb);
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
                if a[r].iter().filter(|&&x| x != 0).count() == 1 {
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

    /// A tiny deterministic generator (xorshift): no rand crate in the core.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// The incremental decoder against the full elimination from scratch: the same
    /// (source, known) for random objects, losses, orders, duplicates and too few symbols.
    #[test]
    fn incremental_solve_equals_the_full_elimination() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for case in 0..400 {
            let k = 1 + rng.below(if case % 10 == 0 { 300 } else { 70 });
            let sym = 1 + rng.below(24);
            let image_id = rng.next() as u16;
            let payload: Vec<u8> = (0..k * sym).map(|_| rng.next() as u8).collect();
            let src = split_source(&payload, sym);
            let mut dec = Decoder::new(k, sym, image_id).unwrap();
            // from almost nothing to well over K, source and repair symbols mixed, in a random order
            let n = rng.below(k + k / 2 + 6) + 1;
            for _ in 0..n {
                let esi = if rng.below(3) == 0 { rng.below(k) } else { k + rng.below(2 * k + 8) };
                dec.add(esi as u16, &encode_symbol(&src, image_id, esi as u16));
                if rng.below(8) == 0 {
                    // a duplicate esi with other data: ignored (the first one counts)
                    dec.add(esi as u16, &vec![0xA5; sym]);
                }
            }
            let (got, known) = dec.solve();
            let (want, want_known) = dec.solve_from_scratch();
            assert_eq!(known, want_known, "case {case}: k {k}, {} symbols", dec.n_received());
            assert_eq!(got, want, "case {case}");
            assert_eq!(dec.rank() == k, known.iter().all(|&x| x), "case {case}: rank {}", dec.rank());
            for (i, &kn) in known.iter().enumerate() {
                if kn {
                    assert_eq!(got[i], src[i], "case {case}: source symbol {i}");
                }
            }
        }
    }

    /// The same above MAX_K_BYTES, where the coefficients are bits (few cases: the reference is slow there).
    #[test]
    fn the_same_with_bits() {
        let mut rng = Rng(0xB175);
        for (case, lost, more) in [(0, 60, 80), (1, 60, 40), (2, 5, 5)] {
            let (k, sym, id) = (MAX_K_BYTES + 1 + case * 70, 3, 77 + case as u16);
            let payload: Vec<u8> = (0..k * sym).map(|_| rng.next() as u8).collect();
            let src = split_source(&payload, sym);
            let mut dec = Decoder::new(k, sym, id).unwrap();
            let gone: Vec<usize> = (0..lost).map(|_| rng.below(k)).collect();
            for esi in (0..k + more).filter(|e| !gone.contains(e)) {
                dec.add(esi as u16, &encode_symbol(&src, id, esi as u16));
            }
            let (got, known) = dec.solve();
            assert_eq!((&got, &known), (&dec.solve_from_scratch().0, &dec.solve_from_scratch().1), "case {case}");
            assert!(known.iter().enumerate().all(|(i, &kn)| !kn || got[i] == src[i]), "case {case}");
            assert_eq!(dec.rank() == k, more > lost, "case {case}: rank {} of {k}", dec.rank());
        }
    }

    /// The field: every number but 0 has its inverse, the product is commutative and spreads over a sum, and the fast
    /// `add_times` says what the table says.
    #[test]
    fn the_field_of_256() {
        for a in 0..256usize {
            assert_eq!(FIELD.mul[a][FIELD.inv[a] as usize], (a > 0) as u8, "{a}");
            let all: Vec<u8> = (0..=255).collect();
            let mut acc = vec![0x5A; 256];
            add_times(&mut acc, a as u8, &all);
            for b in 0..256usize {
                assert_eq!(acc[b] ^ 0x5A, FIELD.mul[a][b], "{a} * {b}");
                assert_eq!(FIELD.mul[a][b], FIELD.mul[b][a]);
                assert_eq!(FIELD.mul[a][b ^ 0x35], FIELD.mul[a][b] ^ FIELD.mul[a][0x35]);
            }
        }
    }

    /// What the bytes are for: with exactly as many packets as are missing the object is whole in over 99 % (bits: 29 %),
    /// with one more practically always.
    #[test]
    fn as_many_as_are_missing_are_enough() {
        let whole = |spare: usize| (0..2000u16).filter(|&id| {
            let mut dec = Decoder::new(60, 1, id).unwrap();
            (6..66 + spare).for_each(|esi| dec.add(esi as u16, &[0]));
            dec.rank() == 60
        }).count();
        let (none, one) = (whole(0), whole(1));
        assert!((1980..2000).contains(&none), "{none} of 2000 with none to spare");
        assert!(one >= 1999, "{one} of 2000 with one to spare");
    }

    /// K = 8192 (MAX_K) with 10 % of the packets lost: complete, equal to the source, and
    /// the decoder's rank says so before solving.
    #[test]
    fn biggest_object_with_losses() {
        let (k, sym, id) = (MAX_K, 8, 0x0BAD);
        let payload: Vec<u8> = (0..k * sym).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[3]).collect();
        let src = split_source(&payload, sym);
        let mut dec = Decoder::new(k, sym, id).unwrap();
        for esi in (0..(k + k / 5) as u32).filter(|e| e % 10 != 7) {
            dec.add(esi as u16, &encode_symbol(&src, id, esi as u16));
        }
        assert_eq!(dec.rank(), k);
        let (got, known) = dec.solve();
        assert!(known.iter().all(|&x| x));
        assert_eq!(got, src);
    }

    #[test]
    fn limits() {
        assert!(Decoder::new(0, 10, 0).is_err());
        assert!(Decoder::new(MAX_K + 1, 10, 0).is_err());
    }
}
