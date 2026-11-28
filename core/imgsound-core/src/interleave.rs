//! Block interleaving (Python: `fec.interleave` / `fec.deinterleave`, PROTOCOL 7).
//!
//! D equal-length codewords are sent column by column: byte 0 of every codeword, then
//! byte 1 of every codeword, ... A burst of lost bytes is then spread over D codewords.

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

    #[test]
    fn round_trip_and_order() {
        let a = [1u8, 2, 3];
        let b = [4u8, 5, 6];
        let block = interleave(&[&a, &b]);
        assert_eq!(block, vec![1, 4, 2, 5, 3, 6]);
        assert_eq!(deinterleave(&block, 2), vec![a.to_vec(), b.to_vec()]);
    }
}
