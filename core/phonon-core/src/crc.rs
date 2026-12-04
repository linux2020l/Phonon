//! Checksums (PROTOCOL 1): CRC-32 (the zlib one) for packets and files, CRC-16/CCITT-FALSE
//! for the segment header and the analog meta frame.

/// Table for CRC-32 (IEEE 802.3, reflected polynomial 0xEDB88320), built at compile time:
/// `const fn` runs in the compiler, so the table costs nothing at run time.
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// CRC-32 as `zlib.crc32(data, start)`: `start` = the CRC of the data before (0 to begin),
/// so a long input can be checked in pieces.
pub fn crc32_update(start: u32, data: &[u8]) -> u32 {
    let mut c = !start;
    for &b in data {
        c = CRC32_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// CRC-32 of `data` (`zlib.crc32(data)`).
pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

/// CRC-16-CCITT as `binascii.crc_hqx(data, init)`: polynomial 0x1021, not reflected,
/// no final XOR. The protocol uses init 0xFFFF (PROTOCOL 5).
pub fn crc16_ccitt(data: &[u8], init: u16) -> u16 {
    let mut c = init;
    for &b in data {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_check_values() {
        // The "check" values of the CRC catalogue: the CRC of the ASCII digits 1-9.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc16_ccitt(b"123456789", 0xFFFF), 0x29B1);   // CRC-16/CCITT-FALSE
        // in pieces = at once
        assert_eq!(crc32_update(crc32(b"1234"), b"56789"), crc32(b"123456789"));
    }
}
