//! Files, text and voice messages (PROTOCOL 11.1): the
//! wrapped format and its cutting into objects; sealed (crypto.rs) and signed
//! (signing.rs) blobs are opened by unwrap, made by encode.
//!
//! Wrapped format (version 2 since 2026-11-29, integers big-endian):
//!   0 version = 2 | 1 flags | 2 method | 3 size (4) | 7 CRC-32 (4) | 11 N | 12 name (N) | content
//! flags: bit 1 text, bit 2 voice, bit 3 picture (bit 0 and 4-7: 0). method: 0 stored,
//! 1 zlib; others reserved (an unknown one: "update"). Version 1 is still read: no method
//! byte, flags bit 0 = zlib.
//!
//! zlib: compressing is transmitter policy (only when smaller), not normative; the C
//! zlib behind flate2 here is the reference zlib, so level 9 gives the same bytes as any
//! zlib and the wrapped_file vector is exact.

use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use unicode_general_category::{get_general_category, GeneralCategory as G};
use unicode_normalization::UnicodeNormalization;

use crate::crc::crc32;
use crate::{crypto, signing};

pub const VERSION: u8 = 2;
/// version 1 only: the content is zlib (version 2: the method byte)
pub const FLAG_ZLIB_V1: u8 = 1;
pub const METHOD_STORED: u8 = 0;
pub const METHOD_ZLIB: u8 = 1;
pub const FLAG_TEXT: u8 = 2;
pub const FLAG_VOICE: u8 = 4;
pub const FLAG_IMAGE: u8 = 8;
pub const MAX_NAME_BYTES: usize = 200;
const MAX_NAME_CHARS: usize = 120;
pub const MAX_OBJECT_SYMBOLS: usize = 2048;
pub const MAX_OBJECTS: usize = 255;
pub const MAX_FILE_BYTES: u32 = 100_000_000;
pub const TEXT_NAME: &str = "message.txt";
const PREFIX: usize = 12;
const PREFIX_V1: usize = 11;
/// first byte of a sealed (crypto.rs) and of a signed (signing.rs, v2) blob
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
    /// it arrived encrypted (and the passphrase opened it)
    pub sealed: bool,
    /// signed: who, and whether valid
    pub signature: Option<signing::Signature>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BadFile {
    TooShort,
    /// another format version (newer = "update the program")
    Version(u8),
    /// a compression method this program lacks (newer: "update")
    Method(u8),
    TooLarge(u32),
    Damaged(String),
}

impl std::fmt::Display for BadFile {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            BadFile::TooShort => write!(f, "too short for a file"),
            BadFile::Version(v) => write!(f, "file format version {v} (this program reads 1 and {VERSION}{}",
                                          if *v > VERSION { "; update it)" } else { ")" }),
            BadFile::Method(m) => write!(f, "compressed with method {m}, newer than this program: update it"),
            BadFile::TooLarge(n) => write!(f, "a file of {n} bytes (at most {MAX_FILE_BYTES})"),
            BadFile::Damaged(w) => write!(f, "{w}"),
        }
    }
}

/// Why unwrap gives no file: the three errors filedata.unwrap raises.
#[derive(Debug, Clone, PartialEq)]
pub enum OpenError {
    /// sealed and no passphrase given (crypto.NeedPassphrase)
    NeedPassphrase,
    /// crypto.WrongPassphrase
    WrongPassphrase,
    Bad(BadFile),
}

impl From<BadFile> for OpenError {
    fn from(b: BadFile) -> Self {
        OpenError::Bad(b)
    }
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
    // (Windows: "CON .txt" is the device too, and so are COM and LPT with a superscript 1, 2 or 3)
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase()
        .replace('\u{b9}', "1").replace('\u{b2}', "2").replace('\u{b3}', "3");
    if name.is_empty() || RESERVED.contains(&stem.as_str()) {
        name = format!("received_{}", if name.is_empty() { "file.bin" } else { &name });
    }
    shorten(&name)
}

/// At most MAX_NAME_CHARS characters and MAX_NAME_BYTES bytes, the extension (after the last dot, up
/// to 10 characters) kept. Bytes: the wrapped file's limit, and Android's file names hold 255
/// (a Cyrillic letter takes 2; the date and " (1)" come on top).
fn shorten(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES && name.chars().count() <= MAX_NAME_CHARS {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if name[i + 1..].chars().count() <= 10 => name.split_at(i),
        _ => (name, ""),
    };
    let chars = MAX_NAME_CHARS - ext.chars().count();
    let bytes = MAX_NAME_BYTES - ext.len();
    let end = stem.char_indices().map(|(i, c)| i + c.len_utf8()).take(chars).take_while(|&e| e <= bytes).last().unwrap_or(0);
    // (cut, it may end with a space or a dot: Windows drops them)
    format!("{}{ext}", stem[..end].trim_end_matches([' ', '.']))
}

/// Content -> the wrapped bytes (prefix + content, compressed if smaller).
pub fn wrap(data: &[u8], name: &str, text: bool, voice: bool, image: bool) -> Vec<u8> {
    let flags = (if text { FLAG_TEXT } else { 0 }) | (if voice { FLAG_VOICE } else { 0 })
        | (if image { FLAG_IMAGE } else { 0 });
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(9));
    enc.write_all(data).expect("writing to a Vec cannot fail");
    let packed = enc.finish().expect("writing to a Vec cannot fail");
    // (a video is shown while it arrives: never inside zlib, DECISIONS E15)
    let (method, body): (u8, &[u8]) = if packed.len() < data.len() && !crate::video::is_video(name) {
        (METHOD_ZLIB, &packed)
    } else {
        (METHOD_STORED, data)
    };
    // (at most MAX_NAME_BYTES; it was cut here, and a long Cyrillic name lost its extension)
    let clean = safe_name(name);
    let raw_name = clean.as_bytes();
    let mut out = vec![VERSION, flags, method];
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&crc32(data).to_be_bytes());
    out.push(raw_name.len() as u8);
    out.extend_from_slice(raw_name);
    out.extend_from_slice(body);
    out
}

/// Wrapped bytes (maybe sealed, maybe signed) -> FileData; never decompresses more
/// than announced (+1 to notice).
pub fn unwrap(wrapped: &[u8], passphrase: Option<&str>) -> Result<FileData, OpenError> {
    let sealed = crypto::is_sealed(wrapped);
    let mut opened;
    let mut wrapped = wrapped;
    if sealed {
        let pw = passphrase.filter(|p| !p.is_empty()).ok_or(OpenError::NeedPassphrase)?;
        opened = crypto::open(wrapped, pw).map_err(|e| match e {
            crypto::CryptoError::WrongPassphrase => OpenError::WrongPassphrase,
            crypto::CryptoError::Bad(w) => OpenError::Bad(BadFile::Damaged(w)),
            crypto::CryptoError::EmptyPassphrase => OpenError::NeedPassphrase,
        })?;
        wrapped = &opened;
    }
    let mut signature = None;
    if signing::is_signed(wrapped) {
        let (inner, sig) = signing::verify(wrapped).map_err(BadFile::Damaged)?;
        opened = inner;
        wrapped = &opened;
        signature = Some(sig);
    }
    let mut f = unwrap_plain(wrapped)?;
    f.sealed = sealed;
    f.signature = signature;
    Ok(f)
}

/// The prefix of a version 1 or 2 file (filedata._prefix).
struct Prefix {
    flags: u8,
    method: u8,
    size: u32,
    crc: u32,
    name_len: usize,
    /// bytes before the name
    head: usize,
}

/// None = too short; Err = another format version.
fn prefix(w: &[u8]) -> Result<Option<Prefix>, BadFile> {
    let Some(&version) = w.first() else { return Ok(None) };
    let (head, method_at) = match version {
        1 => (PREFIX_V1, None),
        VERSION => (PREFIX, Some(2)),
        v => return Err(BadFile::Version(v)),
    };
    if w.len() < head {
        return Ok(None);
    }
    let at = head - 9; // size (4), CRC (4), name length (1) end the prefix
    let flags = w[1];
    let method = match method_at {
        Some(i) => w[i],
        None => if flags & FLAG_ZLIB_V1 != 0 { METHOD_ZLIB } else { METHOD_STORED },
    };
    Ok(Some(Prefix {
        flags: if method_at.is_none() { flags & !FLAG_ZLIB_V1 } else { flags },
        method,
        size: u32::from_be_bytes(w[at..at + 4].try_into().unwrap()),
        crc: u32::from_be_bytes(w[at + 4..at + 8].try_into().unwrap()),
        name_len: w[at + 8] as usize,
        head,
    }))
}

fn unwrap_plain(wrapped: &[u8]) -> Result<FileData, BadFile> {
    let p = prefix(wrapped)?.ok_or(BadFile::TooShort)?;
    let (flags, size, crc) = (p.flags, p.size, p.crc);
    if p.method != METHOD_STORED && p.method != METHOD_ZLIB {
        return Err(BadFile::Method(p.method));
    }
    if size > MAX_FILE_BYTES {
        return Err(BadFile::TooLarge(size));
    }
    let start = (p.head + p.name_len).min(wrapped.len());
    let name = safe_name(&String::from_utf8_lossy(&wrapped[p.head..start]));
    let mut body = wrapped[start..].to_vec();
    if p.method == METHOD_ZLIB {
        let mut out = Vec::new();
        ZlibDecoder::new(&body[..]).take(size as u64 + 1).read_to_end(&mut out)
            .map_err(|e| BadFile::Damaged(e.to_string()))?;
        body = out;
    }
    let crc_ok = body.len() == size as usize && crc32(&body) == crc;
    Ok(FileData { name, data: body, text: flags & FLAG_TEXT != 0, crc_ok, voice: flags & FLAG_VOICE != 0,
                  image: flags & FLAG_IMAGE != 0, sealed: false, signature: None })
}

/// (name, size, text) from object 0 alone (filedata.peek); None for a sealed file.
pub fn peek(first_object: &[u8]) -> Option<(String, u32, bool)> {
    peek_flags(first_object).map(|(name, size, flags)| (name, size, flags & FLAG_TEXT != 0))
}

/// (name, size, flags: FLAG_TEXT / FLAG_VOICE / FLAG_IMAGE) from object 0 alone; None for
/// a sealed file. The receiver display names its last lamp by them (text, voice, ...).
pub fn peek_flags(first_object: &[u8]) -> Option<(String, u32, u8)> {
    let mut o = first_object;
    if signing::is_signed(o) && o.len() > 2 {
        o = signing::inner_offset(o).and_then(|i| o.get(i..)).unwrap_or(&[]);
    }
    let p = prefix(o).ok().flatten()?;
    if o.len() < p.head + p.name_len {
        return None;
    }
    let name = safe_name(&String::from_utf8_lossy(&o[p.head..p.head + p.name_len]));
    Some((name, p.size, p.flags))
}

/// Where the content of a file sent as it is (not compressed, signed or sealed) lies in the wrapped bytes, known from
/// object 0's start: (name, first byte, length). A video is shown from there while it arrives (video.rs).
pub fn stored_at(first_object: &[u8]) -> Option<(String, usize, usize)> {
    let (name, size, _) = peek_flags(first_object).filter(|_| !signing::is_signed(first_object))?;
    let p = prefix(first_object).ok().flatten().filter(|p| p.method == METHOD_STORED)?;
    Some((name, p.head + p.name_len, size as usize))
}

/// The most text [`preview_text`] gives: the display's, not the file's limit (a size read
/// from the air is not trusted before its cap, RULES 1).
pub const PREVIEW_MAX_BYTES: usize = 256 * 1024;

/// The text so far of a text message whose object 0 is known only from its start (the
/// contiguous source symbols received, rx.rs quick_prefix): the content stored or
/// inflated as far as the bytes go (zlib is a stream: its start inflates alone), cut at
/// the last whole UTF-8 character, at most PREVIEW_MAX_BYTES. Unchecked: the file's CRC-32
/// comes with its end, so the display marks it as arriving. None: not a text message, a
/// sealed one, an unknown method, or nothing of the text yet.
pub fn preview_text(prefix_bytes: &[u8]) -> Option<String> {
    let mut o = prefix_bytes;
    if signing::is_signed(o) && o.len() > 2 {
        o = o.get(signing::inner_offset(o)?..)?;
    }
    let p = prefix(o).ok().flatten()?;
    if p.flags & FLAG_TEXT == 0 {
        return None;
    }
    let body = o.get(p.head + p.name_len..)?;
    // never more than the file says it has, nor than the display takes
    let cap = (p.size as usize).min(PREVIEW_MAX_BYTES);
    let mut text = match p.method {
        METHOD_STORED => body[..body.len().min(cap)].to_vec(),
        METHOD_ZLIB => {
            // flate2's low-level stream: it inflates what the input holds and stops at its end
            // without an error (a truncated stream is not damage here, only "not yet")
            let mut z = flate2::Decompress::new(true);
            // (it writes only into the vector's free capacity: grown 64 kB at a time, until
            // the cap, or until a call moves nothing: the input's end, or damage)
            let mut out: Vec<u8> = Vec::new();
            while out.len() < cap {
                out.reserve((cap - out.len()).min(64 * 1024));
                let before = (z.total_in(), out.len());
                let rest = &body[(z.total_in() as usize).min(body.len())..];
                if z.decompress_vec(rest, &mut out, flate2::FlushDecompress::None).is_err()
                    || (z.total_in(), out.len()) == before {
                    break;
                }
            }
            out.truncate(cap);
            out
        }
        _ => return None,
    };
    // a character cut by the end of the bytes so far waits for the next ones
    let ok = match std::str::from_utf8(&text) {
        Ok(_) => text.len(),
        Err(e) => e.valid_up_to(),
    };
    text.truncate(ok);
    (!text.is_empty()).then(|| String::from_utf8(text).expect("cut at a valid boundary"))
}

/// A received text message as the display gets it: (its text, whether it was cut). At most
/// PREVIEW_MAX_BYTES, at a whole character: 10 kB on air can be 10 MB of text, asked for at every
/// look (audit a2-8). The file saved has all of it.
pub fn shown_text(data: &[u8]) -> (String, bool) {
    if data.len() <= PREVIEW_MAX_BYTES {
        return (String::from_utf8_lossy(data).into_owned(), false);
    }
    // (a UTF-8 character's later bytes are 10xxxxxx: back to where one begins, 3 at most)
    let end = (PREVIEW_MAX_BYTES - 3..=PREVIEW_MAX_BYTES).rev().find(|&i| data[i] & 0xC0 != 0x80).unwrap_or(PREVIEW_MAX_BYTES);
    (String::from_utf8_lossy(&data[..end]).into_owned(), true)
}

/// Why encode refuses. Only the protocol's limits refuse (stability plan E1, 2026-12-02): the content
/// a receiver opens at most, and the objects a transmission carries at most. There is no
/// limit by modem speed any more: the transmitter streams, a long airtime is the app's
/// warning (DECISIONS E7).
#[derive(Debug, Clone, PartialEq)]
pub enum EncodeError {
    /// the content's bytes: over MAX_FILE_BYTES, a receiver would not open it
    ContentTooLarge(usize),
    /// the bytes on air (wrapped, maybe sealed) and the most that fit in MAX_OBJECTS
    /// objects of MAX_OBJECT_SYMBOLS symbols of this symbol size
    TooManyObjects { bytes: usize, most: usize },
    EmptyPassphrase,
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            EncodeError::ContentTooLarge(n) => write!(f, "too large: {}; a receiver opens at most {}",
                                                      describe_size(*n), describe_size(MAX_FILE_BYTES as usize)),
            EncodeError::TooManyObjects { bytes, most } => write!(f, "too large: {} on air; this modem's packets carry at most {}",
                                                                  describe_size(*bytes), describe_size(*most)),
            EncodeError::EmptyPassphrase => write!(f, "an empty passphrase"),
        }
    }
}

/// The most bytes on air that fit in one transmission with this symbol size (255 objects
/// of 2048 symbols: 59 MB for BPSK / QPSK packets, 81 MB for 16QAM and denser).
pub fn capacity(symbol_size: usize) -> usize {
    MAX_OBJECTS * MAX_OBJECT_SYMBOLS * symbol_size
}

/// What to put around the content (filedata.encode's options).
pub struct Seal<'a> {
    pub passphrase: Option<&'a str>,
    /// (signer, signing time in Unix seconds)
    pub signer: Option<(&'a signing::Signer, u32)>,
}

/// filedata.encode without the size limit check (check_limit=False, the app's way):
/// the wrapped bytes, signed, then sealed, cut into objects for symbol_size.
pub fn encode(data: &[u8], name: &str, symbol_size: usize, text: bool, voice: bool, image: bool, seal: &Seal)
              -> Result<Vec<Vec<u8>>, EncodeError> {
    cut(&seal_wrapped(data, name, text, voice, image, seal)?, symbol_size)
}

/// The first half of [`encode`]: the wrapped bytes, signed, then sealed (a fresh random
/// salt and nonce, a signing time: every call gives other bytes, so the app keeps the
/// result while nothing changes, stability C6a).
pub fn seal_wrapped(data: &[u8], name: &str, text: bool, voice: bool, image: bool, seal: &Seal)
                    -> Result<Vec<u8>, EncodeError> {
    if data.len() > MAX_FILE_BYTES as usize {
        return Err(EncodeError::ContentTooLarge(data.len()));
    }
    let mut wrapped = wrap(data, name, text, voice, image);
    if let Some((s, when)) = seal.signer {
        wrapped = signing::sign(&wrapped, s, when);
    }
    if let Some(pw) = seal.passphrase.filter(|p| !p.is_empty()) {
        wrapped = crypto::seal(&wrapped, pw).map_err(|_| EncodeError::EmptyPassphrase)?;
    }
    Ok(wrapped)
}

/// The second half of [`encode`]: the wrapped bytes cut into objects for symbol_size.
pub fn cut(wrapped: &[u8], symbol_size: usize) -> Result<Vec<Vec<u8>>, EncodeError> {
    Ok(cut_refs(wrapped, symbol_size)?.into_iter().map(|c| c.to_vec()).collect())
}

/// [`cut`] without copying (the airtime of a file asks only for the sizes, for every modem).
pub fn cut_refs(wrapped: &[u8], symbol_size: usize) -> Result<Vec<&[u8]>, EncodeError> {
    split_refs(wrapped, symbol_size)
        .ok_or(EncodeError::TooManyObjects { bytes: wrapped.len(), most: capacity(symbol_size) })
}

/// filedata.describe_size
pub fn describe_size(n: usize) -> String {
    if n < 1000 { format!("{n} B") } else if n < 1_000_000 { format!("{:.1} kB", n as f64 / 1000.0) }
    else { format!("{:.2} MB", n as f64 / 1e6) }
}

/// Wrapped bytes -> objects of at most MAX_OBJECT_SYMBOLS symbols, nearly equal
/// (n = ceil(len / (2048 symbol bytes)), step = ceil(len / n)). None: more than 255.
pub fn split(wrapped: &[u8], symbol_size: usize) -> Option<Vec<Vec<u8>>> {
    Some(split_refs(wrapped, symbol_size)?.into_iter().map(|c| c.to_vec()).collect())
}

/// [`split`] without copying.
pub fn split_refs(wrapped: &[u8], symbol_size: usize) -> Option<Vec<&[u8]>> {
    let per = MAX_OBJECT_SYMBOLS * symbol_size;
    let n = wrapped.len().div_ceil(per).max(1);
    if n > MAX_OBJECTS {
        return None;
    }
    if wrapped.is_empty() {
        return Some(vec![wrapped]);
    }
    let step = wrapped.len().div_ceil(n);
    Some(wrapped.chunks(step).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text message's start, cut anywhere, gives a start of its text (never more, never a
    /// broken character), growing with the bytes, the whole text at the end: compressed
    /// (zlib) and stored, Cyrillic (2-byte characters) and ASCII; not a text: None.
    #[test]
    fn preview_text_grows() {
        // varied lines (a text repeated 40 times compresses to its Huffman tables alone)
        let long: String = (0..300).map(|i| format!("рядок {i}: Привіт {} Hello 73\n", i * 7919 % 1000)).collect();
        for text in [long.as_str(), "hi"] {
            let w = wrap(text.as_bytes(), TEXT_NAME, true, false, false);
            assert_eq!(w[2], if text.len() > 2 { METHOD_ZLIB } else { METHOD_STORED });
            let mut last = 0;
            for n in 0..=w.len() {
                let p = preview_text(&w[..n]).unwrap_or_default();
                assert!(text.starts_with(&p), "cut at {n}: {p:?}");
                assert!(p.len() >= last, "cut at {n}: shrank");
                last = p.len();
            }
            assert_eq!(preview_text(&w).as_deref(), Some(text));
        }
        // compressed, the text shows long before its end (zlib streams)
        let w = wrap(long.as_bytes(), TEXT_NAME, true, false, false);
        assert!(preview_text(&w[..w.len() / 2]).unwrap().len() > long.len() / 4);
        assert_eq!(preview_text(&wrap(b"not text", "a.bin", false, false, false)), None);
        assert_eq!(preview_text(&[0x81, 1, 2, 3]), None);
    }

    #[test]
    fn wrap_unwrap() {
        for data in [b"hello, world\n".repeat(20), vec![1, 2, 3]] {
            let w = wrap(&data, "dir/hello.txt", true, false, false);
            let f = unwrap(&w, None).unwrap();
            assert_eq!((f.name.as_str(), f.data, f.text, f.crc_ok), ("hello.txt", data, true, true));
        }
        assert_eq!(unwrap(&[3; 20], None), Err(OpenError::Bad(BadFile::Version(3))));
        assert_eq!(unwrap(&[0x81, 1], None), Err(OpenError::NeedPassphrase));
    }

    /// The only size refusals left (E1): over 255 objects of 2048 symbols on air, and
    /// content over MAX_FILE_BYTES. A small symbol size keeps the test's buffer small.
    #[test]
    fn only_the_protocol_limits_refuse() {
        let sym = 16;
        let most = capacity(sym);
        assert_eq!(cut(&vec![7; most], sym).unwrap().len(), MAX_OBJECTS);
        assert_eq!(cut(&vec![7; most + 1], sym), Err(EncodeError::TooManyObjects { bytes: most + 1, most }));
        let big = vec![0; MAX_FILE_BYTES as usize + 1];
        let seal = Seal { passphrase: None, signer: None };
        assert_eq!(seal_wrapped(&big, "a.bin", false, false, false, &seal), Err(EncodeError::ContentTooLarge(big.len())));
        // 5 MB on air: refused by the old limit of the slow modems (1 MB), fine now
        let sym = 113;          // BPSK / QPSK packets
        assert_eq!(cut(&vec![1; 5_000_000], sym).unwrap().len(), 5_000_000usize.div_ceil(MAX_OBJECT_SYMBOLS * sym));
    }

    #[test]
    fn version_1_is_read_and_a_newer_method_says_update() {
        // version 1: no method byte, flags bit 0 = zlib
        let data = b"abc".repeat(100);
        let mut v1 = vec![1, FLAG_ZLIB_V1 | FLAG_TEXT];
        v1.extend_from_slice(&(data.len() as u32).to_be_bytes());
        v1.extend_from_slice(&crc32(&data).to_be_bytes());
        v1.push(5);
        v1.extend_from_slice(b"a.txt");
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(9));
        enc.write_all(&data).unwrap();
        v1.extend_from_slice(&enc.finish().unwrap());
        let f = unwrap(&v1, None).unwrap();
        assert_eq!((f.name.as_str(), &f.data, f.text, f.crc_ok), ("a.txt", &data, true, true));
        assert_eq!(peek(&v1), Some(("a.txt".to_string(), 300, true)));
        let mut w = wrap(&data, "a.txt", false, false, false);
        w[2] = 7;
        assert_eq!(unwrap(&w, None), Err(OpenError::Bad(BadFile::Method(7))));
        assert_eq!(peek(&w), Some(("a.txt".to_string(), 300, false)));
    }

    #[test]
    fn names() {
        assert_eq!(safe_name("../../CON.txt"), "received_CON.txt");
        assert_eq!(safe_name(" .hidden. "), "hidden");
        assert_eq!(safe_name("a<b>c\u{7}.txt"), "a_b_c_.txt");
        assert_eq!(safe_name(""), "received_file.bin");
        assert_eq!(safe_name("Фото.jpg"), "Фото.jpg");
        for n in ["CON .txt", "com\u{b9}.txt", "LPT\u{b3}", "nul"] {
            assert_eq!(safe_name(n), format!("received_{n}"));
        }
        assert_eq!(safe_name("COM\u{b9}0.txt"), "COM\u{b9}0.txt");
    }

    /// Audit a2-9: a long name keeps its extension, fits Android's 255 bytes with a date in front,
    /// and does not end with a space. The same name comes out of the wrapped file: it was cut
    /// there a second time, without its extension.
    #[test]
    fn long_names() {
        let cut = |n: &str| {
            let s = safe_name(n);
            assert!(s.len() <= MAX_NAME_BYTES && s.chars().count() <= MAX_NAME_CHARS, "{s}");
            assert_eq!(safe_name(&s), s);
            assert_eq!(unwrap(&wrap(b"x", n, false, false, false), None).unwrap().name, s);
            s
        };
        assert_eq!(cut(&format!("{}.pdf", "ї".repeat(106))), format!("{}.pdf", "ї".repeat(98)));
        assert_eq!(cut(&format!("{}.jpeg", "x".repeat(300))), format!("{}.jpeg", "x".repeat(115)));
        assert_eq!(cut(&"\u{1F600}".repeat(120)), "\u{1F600}".repeat(50));
        assert_eq!(cut(&format!("{} b.txt", "a".repeat(115))), format!("{}.txt", "a".repeat(115)));
        assert_eq!(cut(&format!("{}.{}", "a".repeat(119), "b".repeat(20))), "a".repeat(119));
        let whole = format!("{}.txt", "ї".repeat(98));
        assert_eq!(cut(&whole), whole);
    }

    /// A backslash is a folder separator on Windows: nothing before one stays in a name.
    #[test]
    fn names_with_a_backslash() {
        for n in [r"..\..\evil.txt", r"C:\Users\Public\evil.txt", r"a/b\evil.txt", r"x\..\../evil.txt"] {
            assert_eq!(safe_name(n), "evil.txt", "{n}");
        }
    }
}
