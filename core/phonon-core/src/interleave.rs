//! Block interleaving (PROTOCOL 7).
//!
//! D equal-length codewords are sent column by column: byte 0 of every codeword, then
//! byte 1 of every codeword, ... A burst of lost bytes is then spread over D codewords.

/// The most parts of the band the codewords of a block are divided among ([`places`]).
pub const PARTS: usize = 4;

/// EXPERIMENT (PROTOCOL 7.3, room-move): each codeword in its own part of the band, so that a moving phone, which spoils the
/// high carriers first, spoils some codewords and leaves the others whole. Byte i of codeword c is the block's byte
/// `places[c * n + i]`. None: the ordinary order below (`row` 0, or a depth no 2..=[`PARTS`] divides).
/// `row`: the data bits of one OFDM symbol, so bit b of the block stands at place b % row of its symbol, low carriers first.
pub fn places(depth: usize, n: usize, row: usize) -> Option<Vec<usize>> {
    let parts = (2..=PARTS).rev().find(|q| depth % q == 0).filter(|_| row > 0)?;
    // the block's bytes from the lowest carriers to the highest (a byte is where its middle is) ...
    let mut by_hz: Vec<usize> = (0..depth * n).collect();
    by_hz.sort_by_key(|&b| ((b * 8 + 4) % row, b));
    // ... in equal parts, each with its own depth / parts codewords, interleaved in time as ever
    let (d, mut out) = (depth / parts, vec![0; depth * n]);
    for (q, part) in by_hz.chunks_mut(d * n).enumerate() {
        part.sort_unstable();
        for (k, &b) in part.iter().enumerate() {
            out[(q * d + k % d) * n + k / d] = b;
        }
    }
    Some(out)
}

/// [`interleave`] with every byte at its [`places`].
pub fn interleave_by(codewords: &[&[u8]], row: usize) -> Vec<u8> {
    let Some(at) = codewords.first().and_then(|c| places(codewords.len(), c.len(), row)) else { return interleave(codewords) };
    let mut out = vec![0; at.len()];
    for (&b, &to) in codewords.iter().copied().flatten().zip(&at) {
        out[to] = b;
    }
    out
}

/// D codewords of equal length -> one block (column by column).
/// Panics if the codewords differ in length (a programming error, as in numpy's reshape).
pub fn interleave(codewords: &[&[u8]]) -> Vec<u8> {
    let d = codewords.len();
    if d == 0 {
        return Vec::new();
    }
    let n = codewords[0].len();
    assert!(codewords.iter().all(|c| c.len() == n), "codewords of different lengths");
    let mut out = Vec::with_capacity(d * n);
    for col in 0..n {
        for cw in codewords {
            out.push(cw[col]);
        }
    }
    out
}

/// Inverse of [`interleave`]: a block -> `depth` codewords.
/// Panics if the block length is not a multiple of `depth` (as numpy's reshape).
pub fn deinterleave(data: &[u8], depth: usize) -> Vec<Vec<u8>> {
    assert!(depth > 0 && data.len() % depth == 0, "block length not a multiple of depth");
    let n = data.len() / depth;
    // Byte j of codeword i sits at j * depth + i.
    (0..depth).map(|i| (0..n).map(|j| data[j * depth + i]).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every byte has one place; the codewords of a part stay in their quarter of the band, spread over the whole block.
    #[test]
    fn each_codeword_in_its_part_of_the_band() {
        let (n, row) = (255, 1364); // room-move-qpsk
        for (depth, parts) in [(1, 1), (2, 2), (5, 1), (6, 3), (8, 4), (12, 4)] {
            let Some(at) = places(depth, n, row) else { assert_eq!(parts, 1, "{depth}"); continue };
            let mut all = at.clone();
            all.sort_unstable();
            assert!(all.iter().enumerate().all(|(i, &b)| i == b), "{depth}: not one place for each byte");
            for (c, bytes) in at.chunks(n).enumerate() {
                let q = c / (depth / parts);
                // (a byte over a symbol's edge counts by its middle; a last, part-filled symbol moves the edges a little)
                let (lo, hi) = (row * q / parts, row * (q + 1) / parts);
                assert!(bytes.iter().all(|&b| (lo.saturating_sub(row / 12)..=hi + row / 12).contains(&((b * 8 + 4) % row))), "{depth}: codeword {c}");
                assert!(bytes[0] * 8 < 2 * row && bytes[n - 1] * 8 > depth * n * 8 - 2 * row, "{depth}: codeword {c} not over the whole block");
            }
        }
        assert!(places(8, n, 0).is_none());
        let words: Vec<Vec<u8>> = (0..6u8).map(|c| (0..255u8).map(|i| i ^ (c * 40)).collect()).collect();
        let refs: Vec<&[u8]> = words.iter().map(|w| &w[..]).collect();
        let (block, at) = (interleave_by(&refs, row), places(6, n, row).unwrap());
        assert!(words.iter().flatten().zip(&at).all(|(&b, &to)| block[to] == b));
        assert_eq!(interleave_by(&refs, 0), interleave(&refs));
    }

    #[test]
    fn round_trip_and_order() {
        let a = [1u8, 2, 3];
        let b = [4u8, 5, 6];
        let block = interleave(&[&a, &b]);
        assert_eq!(block, vec![1, 4, 2, 5, 3, 6]);
        assert_eq!(deinterleave(&block, 2), vec![a.to_vec(), b.to_vec()]);
    }
}
