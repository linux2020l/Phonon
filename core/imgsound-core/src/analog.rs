//! The analog picture modem's on-air tables (python/imgsound/analog.py, PROTOCOL 12):
//! the meta frame, the training symbols' known values and the body's block lengths.
//! The modem itself (line scan, DCT, power allocation, LLSE receiver) comes with the
//! rest of the receiver (CORE.md 8, step 8); these are the parts a port must reproduce
//! bit for bit, locked by the vectors analog_meta_frame / analog_training / analog_blocks.

use crate::crc::crc16_ccitt;
use crate::hash::fmix32;
use crate::header::{HEADER_PARITY, PAYLOAD_SIZE};
use crate::rs;

pub const TRAIN_EVERY: usize = 16;
pub const BLOCK_SYMBOLS: usize = 48;
const TRAIN_KEY: u32 = 0xE4E4E4E4;
/// meta frame payload before its CRC-16: the header's payload size minus the CRC
const FRAME_BYTES: usize = PAYLOAD_SIZE - 2; // 22
const META_BYTES: usize = 1 + 2 + 1 + 18;

/// The meta frame's fields (analog.Meta).
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub grey: bool,
    /// body symbols
    pub n_sym: u16,
    /// coefficients sent per 32-pixel segment, 1..=32
    pub keep: u8,
    /// 3 kinds x 6 bins: byte b = 8 (log2 variance + 4)
    pub lam: [u8; 18],
}

impl Meta {
    /// ">BHB18B": flags, n_sym big-endian, keep, the 18 variance bytes.
    pub fn pack(&self) -> Vec<u8> {
        let mut out = vec![self.grey as u8];
        out.extend_from_slice(&self.n_sym.to_be_bytes());
        out.push(self.keep);
        out.extend_from_slice(&self.lam);
        out
    }

    /// None if `b` is shorter than the packed fields.
    pub fn unpack(b: &[u8]) -> Option<Meta> {
        if b.len() < META_BYTES {
            return None;
        }
        let mut lam = [0u8; 18];
        lam.copy_from_slice(&b[4..22]);
        Some(Meta { grey: b[0] & 1 == 1, n_sym: u16::from_be_bytes([b[1], b[2]]), keep: b[3], lam })
    }
}

/// The coded meta frame (40 bytes): payload padded to 22 bytes, CRC-16-CCITT (init
/// 0xFFFF, big-endian), then shortened RS with the header's parity, as the header.
pub fn meta_coded(meta: &Meta) -> Vec<u8> {
    let mut payload = meta.pack();
    payload.resize(FRAME_BYTES, 0);
    let crc = crc16_ccitt(&payload, 0xFFFF);
    payload.extend_from_slice(&crc.to_be_bytes());
    rs::encode(&payload, HEADER_PARITY).expect("40 bytes fit one RS codeword")
}

/// Whether body symbol `s` is a training symbol.
pub fn is_training(s: usize) -> bool {
    s % TRAIN_EVERY == 0
}

/// Known QPSK value of data cell `c` of training symbol `s` as (re, im):
/// ((1 - 2 b0) + i (1 - 2 b1)) / sqrt 2, b0 / b1 = bits 0 / 1 of
/// fmix32(0xE4E4E4E4 ^ ((s << 12) | c)) (PROTOCOL 12). The key is taken to 32 bits, as
/// the reference's uint64 arithmetic masked to 32.
pub fn training_value(s: usize, c: usize) -> (f64, f64) {
    let key = (((s as u64) << 12) | c as u64) as u32;
    let v = fmix32(key ^ TRAIN_KEY);
    let r = std::f64::consts::FRAC_1_SQRT_2;
    ((1.0 - 2.0 * (v & 1) as f64) * r, (1.0 - 2.0 * ((v >> 1) & 1) as f64) * r)
}

/// Body block lengths (PROTOCOL 12): blocks of 48 symbols; the remainder its own block if
/// at least half a block, else added to the last one.
pub fn blocks(n_sym: usize) -> Vec<usize> {
    let (q, r) = (n_sym / BLOCK_SYMBOLS, n_sym % BLOCK_SYMBOLS);
    if q == 0 {
        return vec![r];
    }
    if r == 0 {
        return vec![BLOCK_SYMBOLS; q];
    }
    if 2 * r >= BLOCK_SYMBOLS {
        let mut v = vec![BLOCK_SYMBOLS; q];
        v.push(r);
        return v;
    }
    let mut v = vec![BLOCK_SYMBOLS; q - 1];
    v.push(BLOCK_SYMBOLS + r);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_round_trip() {
        let m = Meta { grey: true, n_sym: 1234, keep: 20, lam: [7; 18] };
        assert_eq!(Meta::unpack(&m.pack()), Some(m));
        assert_eq!(Meta::unpack(&[0; 5]), None);
    }

    #[test]
    fn blocks_cover_the_body() {
        for n in 1..500 {
            let b = blocks(n);
            assert_eq!(b.iter().sum::<usize>(), n);
            assert!(b[..b.len() - 1].iter().all(|&x| x == BLOCK_SYMBOLS));
        }
    }
}
