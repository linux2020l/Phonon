//! Packet layer (PROTOCOL 8): packets with a CRC.
//!
//! EXPERIMENT (the next format): the segment header says the codec, the transmission and every object's length
//! ([`Contents`]), so an OFDM or fsk4 packet carries only object (1), esi (2), data and the CRC-32 (4): 7 bytes instead of
//! 14. The CRC is still that of the whole packet below, so it vouches for the header's part too. An M-FSK or slow OFDM
//! block has no header: its packet is the whole one.
//!
//! Whole packet, all integers big-endian, total = packet size:
//! ```text
//! offset size field
//! 0      1    version   5
//! 1      1    codec     content codec (registry: PROTOCOL 8.1, below)
//! 2      2    image_id  the transmission
//! 4      1    obj       object number
//! 5      3    obj_len   object length in bytes (24 bit)
//! 8      2    esi       fountain symbol id
//! 10     ...  data      one fountain symbol
//! -4     4    crc       CRC-32 of everything before it
//! ```

use crate::crc::{crc32, crc32_update};

/// (5: the repair packets' coefficients are bytes, fountain.rs. It is under the CRC of the packets without it too, so a
/// receiver of another version drops them all instead of making a wrong file of them)
pub const VERSION: u8 = 5;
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
/// Of the whole packet (M-FSK).
pub const WHOLE_OVERHEAD: usize = HEADER_SIZE + CRC_SIZE;
/// Of a packet whose segment has a header: object, esi, CRC.
pub const OVERHEAD: usize = 3 + CRC_SIZE;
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

/// What a segment header says of the transmission's objects, so that its packets need not. The objects are one byte
/// string cut into `n` equal pieces (the last one the rest: filedata::split_refs), after a first one of its own
/// length (a preview).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contents {
    pub codec: u8,
    /// the preview's length; None: this layout has none
    pub first: Option<u32>,
    /// the other objects: how many, bytes together
    pub n: u16,
    pub rest: u32,
}

impl Contents {
    /// No header: the packets say it themselves (M-FSK).
    pub const NONE: Contents = Contents { codec: 0, first: None, n: 1, rest: 0 };

    pub fn obj_len(&self, obj: u8) -> Option<u32> {
        let i = match self.first {
            Some(len) if obj == 0 => return Some(len),
            Some(_) => obj as u32 - 1,
            None => obj as u32,
        };
        if i >= self.n as u32 { return None; }
        let step = self.rest.div_ceil(self.n as u32);
        let from = i as u64 * step as u64;
        // (no bytes at all: one empty object)
        if from >= self.rest as u64 && i > 0 { return None; }
        Some((self.rest as u64 - from).min(step as u64) as u32)
    }
}

/// Symbol bytes carried by one packet of `packet_size` bytes.
pub fn data_size(packet_size: usize) -> usize {
    packet_size - OVERHEAD
}

/// K = source symbols of an object of `obj_len` bytes (at least 1).
pub fn n_source(obj_len: usize, symbol_size: usize) -> usize {
    obj_len.div_ceil(symbol_size).max(1)
}

/// 16-bit transmission id from the content: the same picture gives the same id.
pub fn make_image_id(objects: &[&[u8]]) -> u16 {
    let mut c = 0u32;
    for o in objects {
        c = crc32_update(c, o);
    }
    (c & 0xFFFF) as u16
}

/// A packet as an OFDM or fsk4 block carries it: the whole one without what the header says.
pub fn build_packet(codec: u8, image_id: u16, obj: u8, obj_len: u32, esi: u32,
                    data: &[u8]) -> Result<Vec<u8>, BuildError> {
    let whole = build_packet_after(&[], codec, image_id, obj, obj_len, esi, data)?;
    Ok([&whole[4..5], &whole[8..]].concat())
}

/// A packet behind `prefix` bytes in the same codeword (the M-FSK block header, mfsk.rs):
/// its CRC-32 runs over the prefix too, so it vouches for the whole message. Returned:
/// prefix + the whole packet.
pub fn build_packet_after(prefix: &[u8], codec: u8, image_id: u16, obj: u8, obj_len: u32, esi: u32,
                          data: &[u8]) -> Result<Vec<u8>, BuildError> {
    if esi > MAX_ESI {
        return Err(BuildError::EsiOutOfRange(esi));
    }
    if obj_len > MAX_OBJ_LEN {
        return Err(BuildError::ObjectTooLarge(obj_len));
    }
    let mut p = Vec::with_capacity(prefix.len() + WHOLE_OVERHEAD + data.len());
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

/// The packet of a segment whose header says `c` and `image_id`, or None if it is too short, the CRC is wrong (also:
/// it is of another transmission) or there is no such object. (Input too short is simply invalid, not an error: the
/// receiver parses bytes from the air.)
pub fn parse_packet(raw: &[u8], c: &Contents, image_id: u16) -> Option<Packet> {
    if raw.len() < OVERHEAD {
        return None;
    }
    let len = c.obj_len(raw[0]).filter(|&l| l <= MAX_OBJ_LEN)?.to_be_bytes();
    let mut whole = Vec::with_capacity(raw.len() + WHOLE_OVERHEAD - OVERHEAD);
    whole.extend_from_slice(&[VERSION, c.codec]);
    whole.extend_from_slice(&image_id.to_be_bytes());
    whole.extend_from_slice(&[raw[0], len[1], len[2], len[3]]);
    whole.extend_from_slice(&raw[1..]);
    parse_packet_after(&whole, 0)
}

/// The packet that starts at byte `prefix` of `raw`, its CRC-32 over the whole of `raw`
/// before it (build_packet_after). None if it is too short, the CRC is wrong or the version unknown.
pub fn parse_packet_after(raw: &[u8], prefix: usize) -> Option<Packet> {
    if raw.len() < prefix + WHOLE_OVERHEAD {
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

    const C: Contents = Contents { codec: 1, first: Some(700), n: 3, rest: 14_000 };

    #[test]
    fn round_trip_and_damage() {
        // objects 1, 2: ceil(14000 / 3) = 4667 bytes, object 3 the rest
        assert_eq!((0..5).map(|o| C.obj_len(o)).collect::<Vec<_>>(), [Some(700), Some(4667), Some(4667), Some(4666), None]);
        let p = build_packet(1, 0xBEEF, 2, 4667, 300, b"hello").unwrap();
        assert_eq!(p.len(), 5 + OVERHEAD);
        let got = parse_packet(&p, &C, 0xBEEF).unwrap();
        assert_eq!((got.codec, got.image_id, got.obj, got.obj_len, got.esi), (1, 0xBEEF, 2, 4667, 300));
        assert_eq!(got.data, b"hello");
        assert_eq!(parse_packet(&p[..5], &C, 0xBEEF), None);
        assert_eq!(build_packet(1, 0, 0, 0, 70000, b""), Err(BuildError::EsiOutOfRange(70000)));
    }

    /// What the header says is under the CRC too: another transmission, codec or length, and the packet is refused.
    #[test]
    fn the_headers_part_counts() {
        let p = build_packet(1, 0xBEEF, 2, 4667, 300, b"hello").unwrap();
        assert!(parse_packet(&p, &C, 0xBEEF).is_some());
        assert!(parse_packet(&p, &C, 0xBEEE).is_none());
        for c in [Contents { codec: 2, ..C }, Contents { rest: 14_003, ..C }, Contents { n: 4, ..C }, Contents { n: 1, ..C }, Contents { first: None, ..C }] {
            assert!(parse_packet(&p, &c, 0xBEEF).is_none() || c.obj_len(2) == Some(4667), "{c:?}");
        }
        // (the preview's length is not this packet's)
        assert!(parse_packet(&p, &Contents { first: Some(9), ..C }, 0xBEEF).is_some());
    }

    /// The objects' lengths as filedata::split_refs cuts them; numbers from the air that fit nothing give None.
    #[test]
    fn lengths_as_they_are_cut() {
        for (len, symbol) in [(0usize, 100), (1, 100), (204_800, 100), (204_801, 100), (1_000_000, 113), (5_000_000, 120)] {
            let bytes = vec![0u8; len];
            let cut = crate::filedata::split_refs(&bytes, symbol).unwrap();
            let c = Contents { codec: 2, first: None, n: cut.len() as u16, rest: len as u32 };
            for (o, piece) in cut.iter().enumerate() { assert_eq!(c.obj_len(o as u8), Some(piece.len() as u32), "{len} bytes, object {o}"); }
            assert_eq!(c.obj_len(cut.len() as u8), None);
        }
        let odd = Contents { codec: 2, first: None, n: 255, rest: 3 };
        assert_eq!((odd.obj_len(2), odd.obj_len(3), odd.obj_len(254)), (Some(1), None, None));
        assert_eq!(Contents { rest: u32::MAX, n: 2, ..odd }.obj_len(1), Some(u32::MAX / 2));
    }

    /// One wrong bit anywhere, the CRC's own 32 included, and the packet is refused.
    #[test]
    fn every_bit_of_a_packet_counts() {
        let c = Contents { codec: 1, first: None, n: 2, rest: 200 };
        let p = build_packet(1, 7, 1, 100, 3, &[9; 40]).unwrap();
        assert!(parse_packet(&p, &c, 7).is_some());
        for bit in 0..8 * p.len() {
            let mut q = p.clone();
            q[bit / 8] ^= 1 << (bit % 8);
            assert!(parse_packet(&q, &c, 7).is_none(), "bit {bit} of {}", 8 * p.len());
        }
    }
}
