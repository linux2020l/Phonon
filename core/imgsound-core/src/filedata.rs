//! Files, text and voice messages (python/imgsound/filedata.py, PROTOCOL 11.1): the
//! wrapped format and its cutting into objects. Sealed (crypto) and signed blobs are
//! recognised but not opened here yet: that comes with the Android port (CORE.md 11).
//!
//! Wrapped format (version 1, integers big-endian):
//!   0 version = 1 | 1 flags | 2 size (4) | 6 CRC-32 (4) | 10 N | 11 name (N) | content
//! flags: bit 0 zlib, bit 1 text, bit 2 voice, bit 3 picture.
//!
//! zlib: compressing is transmitter policy (only when smaller), not normative; the C
//! zlib behind flate2 here is the one Python's zlib module uses, so level 9 gives the
//! same bytes and the wrapped_file vector matches exactly.

use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use unicode_general_category::{get_general_category, GeneralCategory as G};
use unicode_normalization::UnicodeNormalization;

use crate::crc::crc32;

pub const VERSION: u8 = 1;
pub const FLAG_ZLIB: u8 = 1;
pub const FLAG_TEXT: u8 = 2;
pub const FLAG_VOICE: u8 = 4;
pub const FLAG_IMAGE: u8 = 8;
pub const MAX_NAME_BYTES: usize = 200;
pub const MAX_OBJECT_SYMBOLS: usize = 2048;
pub const MAX_OBJECTS: usize = 255;
pub const MAX_FILE_BYTES: u32 = 100_000_000;
pub const TEXT_NAME: &str = "message.txt";
const PREFIX: usize = 11;
/// first byte of a sealed (crypto.py) and of a signed (signing.py, v2) blob
pub const SEALED_MAGIC: u8 = 0x81;
pub const SIGNED_MAGIC: u8 = 0x83;

#[derive(Debug, Clone, PartialEq)]
pub struct FileData {
    pub name: String,
    pub data: Vec<u8>,
    pub text: bool,
    /// size and CRC-32 as announced
    pub crc_ok: bool,
    pub voice: bool,
    pub image: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BadFile {
    TooShort,
    /// another format version (newer = "update the program")
    Version(u8),
    TooLarge(u32),
    Damaged(String),
    /// sealed or signed: opened by the Python layer for now
    NotYet(&'static str),
}

const RESERVED: [&str; 22] = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5",
                              "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4",
                              "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];

/// Unicode category C* (control, format, surrogate, private use, unassigned).
fn is_other(c: char) -> bool {
    matches!(get_general_category(c), G::Control | G::Format | G::Surrogate | G::PrivateUse | G::Unassigned)
}

/// A name safe to create on Windows, Linux and Android (filedata.safe_name): NFC, the
/// last path component, control / reserved characters -> '_', no leading or trailing
/// dots and spaces, not a Windows device name, at most 120 characters.
pub fn safe_name(name: &str) -> String {
    let name: String = name.nfc().collect();
    let last = name.rsplit(['\\', '/']).next().unwrap_or("");
    let cleaned: String = last.chars()
        .map(|c| if is_other(c) || "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let mut name = cleaned.trim_matches([' ', '.']).to_string();
    let stem = name.split('.').next().unwrap_or("").to_uppercase();
    if name.is_empty() || RESERVED.contains(&stem.as_str()) {
        name = format!("received_{}", if name.is_empty() { "file.bin" } else { &name });
    }
    let chars: Vec<char> = name.chars().collect();
    if chars.len() > 120 {
        // Python rpartition("."): the extension after the last dot
        name = match name.rfind('.') {
            Some(i) if name[i + 1..].chars().count() <= 10 => {
                let ext = &name[i + 1..];
                let keep = 120 - ext.chars().count() - 1;
                let stem: String = name[..i].chars().take(keep).collect();
                format!("{stem}.{ext}")
            }
            _ => chars[..120].iter().collect(),
        };
    }
    name
}

/// Content -> the wrapped bytes (prefix + content, compressed if smaller).
pub fn wrap(data: &[u8], name: &str, text: bool, voice: bool, image: bool) -> Vec<u8> {
    let mut flags = (if text { FLAG_TEXT } else { 0 }) | (if voice { FLAG_VOICE } else { 0 })
        | (if image { FLAG_IMAGE } else { 0 });
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(9));
    enc.write_all(data).expect("writing to a Vec cannot fail");
    let packed = enc.finish().expect("writing to a Vec cannot fail");
    let body: &[u8] = if packed.len() < data.len() {
        flags |= FLAG_ZLIB;
        &packed
    } else {
        data
    };
    // at most 200 bytes, not cutting a character (Python: decode(errors="ignore"))
    let clean = safe_name(name);
    let mut cut = clean.len().min(MAX_NAME_BYTES);
    while !clean.is_char_boundary(cut) {
        cut -= 1;
    }
    let raw_name = &clean.as_bytes()[..cut];
    let mut out = vec![VERSION, flags];
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&crc32(data).to_be_bytes());
    out.push(raw_name.len() as u8);
    out.extend_from_slice(raw_name);
    out.extend_from_slice(body);
    out
}

/// Wrapped bytes -> FileData; never decompresses more than announced (+1 to notice).
pub fn unwrap(wrapped: &[u8]) -> Result<FileData, BadFile> {
    match wrapped.first() {
        Some(&SEALED_MAGIC) => return Err(BadFile::NotYet("sealed")),
        Some(&SIGNED_MAGIC) => return Err(BadFile::NotYet("signed")),
        _ => {}
    }
    if wrapped.len() < PREFIX {
        return Err(BadFile::TooShort);
    }
    let (version, flags) = (wrapped[0], wrapped[1]);
    let size = u32::from_be_bytes(wrapped[2..6].try_into().unwrap());
    let crc = u32::from_be_bytes(wrapped[6..10].try_into().unwrap());
    let n = wrapped[10] as usize;
    if version != VERSION {
        return Err(BadFile::Version(version));
    }
    if size > MAX_FILE_BYTES {
        return Err(BadFile::TooLarge(size));
    }
    let start = (PREFIX + n).min(wrapped.len());
    let name = safe_name(&String::from_utf8_lossy(&wrapped[PREFIX..start]));
    let mut body = wrapped[start..].to_vec();
    if flags & FLAG_ZLIB != 0 {
        let mut out = Vec::new();
        ZlibDecoder::new(&body[..]).take(size as u64 + 1).read_to_end(&mut out)
            .map_err(|e| BadFile::Damaged(e.to_string()))?;
        body = out;
    }
    let crc_ok = body.len() == size as usize && crc32(&body) == crc;
    Ok(FileData { name, data: body, text: flags & FLAG_TEXT != 0, crc_ok, voice: flags & FLAG_VOICE != 0,
                  image: flags & FLAG_IMAGE != 0 })
}

/// Wrapped bytes -> objects of at most MAX_OBJECT_SYMBOLS symbols, nearly equal
/// (n = ceil(len / (2048 symbol bytes)), step = ceil(len / n)). None: more than 255.
pub fn split(wrapped: &[u8], symbol_size: usize) -> Option<Vec<Vec<u8>>> {
    let per = MAX_OBJECT_SYMBOLS * symbol_size;
    let n = wrapped.len().div_ceil(per).max(1);
    if n > MAX_OBJECTS {
        return None;
    }
    if wrapped.is_empty() {
        return Some(vec![vec![]]);
    }
    let step = wrapped.len().div_ceil(n);
    Some(wrapped.chunks(step).map(|c| c.to_vec()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_unwrap() {
        for data in [b"hello, world\n".repeat(20), vec![1, 2, 3]] {
            let w = wrap(&data, "dir/hello.txt", true, false, false);
            let f = unwrap(&w).unwrap();
            assert_eq!((f.name.as_str(), f.data, f.text, f.crc_ok), ("hello.txt", data, true, true));
        }
        assert_eq!(unwrap(&[2; 20]), Err(BadFile::Version(2)));
        assert_eq!(unwrap(&[0x81, 1]), Err(BadFile::NotYet("sealed")));
    }

    #[test]
    fn names() {
        assert_eq!(safe_name("../../CON.txt"), "received_CON.txt");
        assert_eq!(safe_name(" .hidden. "), "hidden");
        assert_eq!(safe_name("a<b>c\u{7}.txt"), "a_b_c_.txt");
        assert_eq!(safe_name(""), "received_file.bin");
        assert_eq!(safe_name("Фото.jpg"), "Фото.jpg");
    }
}
