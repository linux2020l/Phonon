//! Packet layer (PROTOCOL 8): self-describing packets with a CRC.
//!
//! Format, all integers big-endian, total = packet size:
//! ```text
//! offset size field
//! 0      1    version   4
//! 1      1    codec     content codec (registry: PROTOCOL 8.1, below)
//! 2      2    image_id  the transmission
//! 4      1    obj       object number
//! 5      3    obj_len   object length in bytes (24 bit)
//! 8      2    esi       fountain symbol id
//! 10     ...  data      one fountain symbol
//! -4     4    crc       CRC-32 of everything before it
//! ```

use crate::crc::{crc32, crc32_update};

pub const VERSION: u8 = 4;
/// Content codec registry (PROTOCOL 8.1): 1 WebP picture objects, 2 a
/// wrapped file, 3 an AV1 picture in strips (layout 4, av1_picture.rs), 4 a black-and-white
/// picture in strips (layout 4, bilevel_picture.rs); 5-254 reserved for later codecs, 0 and
/// 255 never used. A receiver decodes only the ids it knows
/// (is_known_codec): others are dropped and reported as "a newer format: update"
/// (unknown_codec_text).
pub const CODEC_WEBP: u8 = 1;
pub const CODEC_FILE: u8 = 2;
pub const CODEC_AV1: u8 = 3;
pub const CODEC_BILEVEL: u8 = 4;

pub fn is_known_codec(codec: u8) -> bool {
    codec == CODEC_WEBP || codec == CODEC_FILE || is_strip_codec(codec)
}

/// A picture as one stream of strips (layouts 4, 5): a receiver shows it around its holes, so
/// it wants every known byte of an incomplete object, not only those before the first hole.
pub fn is_strip_codec(codec: u8) -> bool {
    codec == CODEC_AV1 || codec == CODEC_BILEVEL
}

/// What a receiver says about content in a codec it does not know.
pub fn unknown_codec_text(codec: u8) -> String {
    format!("content in a newer format (codec {codec}): update Phonon")
}
pub const HEADER_SIZE: usize = 10;
pub const CRC_SIZE: usize = 4;
pub const OVERHEAD: usize = HEADER_SIZE + CRC_SIZE;
pub const MAX_ESI: u32 = 0xFFFF;
pub const MAX_OBJ_LEN: u32 = 0xFF_FFFF;
/// Source symbols per object a receiver accepts (PROTOCOL 16.3): the fountain decoder
/// costs O(K^3), so a hostile sender must not make it allocate K x K.
pub const MAX_K: usize = 8192;

/// One received packet. `#[derive(...)]` asks the compiler to write the usual methods:
/// Debug = printable, Clone = copyable, PartialEq / Eq = comparable with `==`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub codec: u8,
    pub image_id: u16,
    pub obj: u8,
    pub obj_len: u32,
    pub esi: u16,
    pub data: Vec<u8>,
}

/// Why a packet could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildError {
    EsiOutOfRange(u32),
    ObjectTooLarge(u32),
}

/// Symbol bytes carried by one packet of `packet_size` bytes.
pub fn data_size(packet_size: usize) -> usize {
    packet_size - OVERHEAD
}

/// K = source symbols of an object of `obj_len` bytes (at least 1).
pub fn n_source(obj_len: usize, packet_size: usize) -> usize {
    obj_len.div_ceil(data_size(packet_size)).max(1)
}

/// 16-bit transmission id from the content: the same picture gives the same id.
pub fn make_image_id(objects: &[&[u8]]) -> u16 {
    let mut c = 0u32;
    for o in objects {
        c = crc32_update(c, o);
    }
    (c & 0xFFFF) as u16
}

pub fn build_packet(codec: u8, image_id: u16, obj: u8, obj_len: u32, esi: u32,
                    data: &[u8]) -> Result<Vec<u8>, BuildError> {
    build_packet_after(&[], codec, image_id, obj, obj_len, esi, data)
}

/// A packet behind `prefix` bytes in the same codeword (the M-FSK block header, mfsk.rs):
/// its CRC-32 runs over the prefix too, so it vouches for the whole message. Returned:
/// prefix + packet. An empty prefix = build_packet.
pub fn build_packet_after(prefix: &[u8], codec: u8, image_id: u16, obj: u8, obj_len: u32, esi: u32,
                          data: &[u8]) -> Result<Vec<u8>, BuildError> {
    if esi > MAX_ESI {
        return Err(BuildError::EsiOutOfRange(esi));
    }
    if obj_len > MAX_OBJ_LEN {
        return Err(BuildError::ObjectTooLarge(obj_len));
    }
    let mut p = Vec::with_capacity(prefix.len() + OVERHEAD + data.len());
    p.extend_from_slice(prefix);
    p.push(VERSION);
    p.push(codec);
    p.extend_from_slice(&image_id.to_be_bytes());
    p.push(obj);
    p.extend_from_slice(&obj_len.to_be_bytes()[1..]); // the low 3 of the 4 bytes
    p.extend_from_slice(&(esi as u16).to_be_bytes());
    p.extend_from_slice(data);
    let crc = crc32(&p);
    p.extend_from_slice(&crc.to_be_bytes());
    Ok(p)
}

/// The packet, or None if it is too short, the CRC is wrong or the version unknown.
/// (Input shorter than the header is simply invalid, not an error: the receiver parses
/// bytes from the air.)
pub fn parse_packet(raw: &[u8]) -> Option<Packet> {
    parse_packet_after(raw, 0)
}

/// The packet that starts at byte `prefix` of `raw`, its CRC-32 over the whole of `raw`
/// before it (build_packet_after). None as parse_packet.
pub fn parse_packet_after(raw: &[u8], prefix: usize) -> Option<Packet> {
    if raw.len() < prefix + OVERHEAD {
        return None;
    }
    let (all, crc) = raw.split_at(raw.len() - CRC_SIZE);
    // `?` on an Option: return None from this function if the conversion fails.
    if u32::from_be_bytes(crc.try_into().ok()?) != crc32(all) {
        return None;
    }
    let body = &all[prefix..];
    if body[0] != VERSION {
        return None;
    }
    Some(Packet {
        codec: body[1],
        image_id: u16::from_be_bytes([body[2], body[3]]),
        obj: body[4],
        obj_len: u32::from_be_bytes([0, body[5], body[6], body[7]]),
        esi: u16::from_be_bytes([body[8], body[9]]),
        data: body[HEADER_SIZE..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damage() {
        let p = build_packet(1, 0xBEEF, 2, 5000, 300, b"hello").unwrap();
        let got = parse_packet(&p).unwrap();
        assert_eq!((got.codec, got.image_id, got.obj, got.obj_len, got.esi),
                   (1, 0xBEEF, 2, 5000, 300));
        assert_eq!(got.data, b"hello");
        let mut bad = p.clone();
        bad[12] ^= 1;
        assert_eq!(parse_packet(&bad), None);
        assert_eq!(parse_packet(&p[..5]), None);
        assert_eq!(build_packet(1, 0, 0, 0, 70000, b""), Err(BuildError::EsiOutOfRange(70000)));
    }

    /// One wrong bit anywhere, the CRC's own 32 included, and the packet is refused.
    #[test]
    fn every_bit_of_a_packet_counts() {
        let p = build_packet(0, 7, 1, 100, 3, &[9; 40]).unwrap();
        assert!(parse_packet(&p).is_some());
        for bit in 0..8 * p.len() {
            let mut q = p.clone();
            q[bit / 8] ^= 1 << (bit % 8);
            assert!(parse_packet(&q).is_none(), "bit {bit} of {}", 8 * p.len());
        }
    }
}
