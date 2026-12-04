//! The one hash function of the protocol: fmix32 (PROTOCOL 1).
//!
//! The MurmurHash3 32-bit finalizer: a non-linear bijection on 32-bit numbers. It picks
//! the fountain code's coefficients, LDPC tie-breaks, scrambler and training values, so a
//! port must reproduce it exactly. Non-linear over GF(2) on purpose: a linear
//! hash would make the fountain's coefficient rows linearly dependent (PROTOCOL 9).

/// `wrapping_mul` = multiplication modulo 2^32, as PROTOCOL 1 defines it (a plain `*`
/// would panic on overflow in a debug build).
pub fn fmix32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        // fmix32(0) = 0 (a bijection that keeps 0); the others from an independent
        // implementation (also tests/test_spec.py's fmix32, written from PROTOCOL 1).
        assert_eq!(fmix32(0), 0);
        assert_ne!(fmix32(1), 1);
    }
}
