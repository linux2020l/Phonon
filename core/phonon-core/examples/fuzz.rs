//! Damaged and hostile input for every parser of the core that reads bytes from the air or from a file:
//! no input may panic, take minutes or ask for gigabytes (docs/RULES.md 1: a size read from the air is
//! not trusted before its cap). It found most of the parsing part of the audit of 2026-12.
//!
//! Run (from core/):
//!   cargo run --release -p phonon-core --example fuzz -- all              every target, a minute each
//!   cargo run --release -p phonon-core --example fuzz -- TARGET [--secs N] [--threads N] [--seed-base N]
//!   cargo run --release -p phonon-core --example fuzz -- TARGET --seed N  that one input again
//!
//! An input starts from a valid object of our own encoder and is damaged; the check sum is made right
//! again after it, or nearly all of them would end at the first gate ("depth" counts how far they
//! got). It is made from its seed alone, so a seed is a full bug report. Printed: the panics by
//! place, the slowest input and the largest peak of memory of one thread. Exit code 1: a panic, or a
//! picture row called exact that is not. Not a test: it finds something new only when it runs long;
//! what it finds becomes a test (tests/from_the_air.rs).
use phonon_core as ic;
use std::alloc::{GlobalAlloc, Layout as ALayout, System};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

thread_local! {
    static CUR: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static SEED: Cell<u64> = const { Cell::new(0) };
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
}
/// One allocation over this is reported and ends the program (the real app would try it).
const HUGE: usize = 3 << 30;
struct Counting;
fn note(n: isize) {
    let _ = CUR.try_with(|c| {
        c.set(c.get() + n);
        let _ = PEAK.try_with(|p| if c.get() > p.get() { p.set(c.get()) });
    });
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: ALayout) -> *mut u8 {
        if l.size() > HUGE {
            let s = SEED.try_with(|s| s.get()).unwrap_or(0);
            eprintln!("HUGE allocation: {} bytes, seed {s}", l.size());
            std::process::exit(77);
        }
        let p = unsafe { System.alloc(l) };
        if !p.is_null() { note(l.size() as isize) }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: ALayout) {
        unsafe { System.dealloc(p, l) };
        note(-(l.size() as isize));
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng { let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) ^ 0xD1B54A32D192ED03); r.u64(); r }
    pub fn u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize { if n == 0 { 0 } else { (self.u64() % n as u64) as usize } }
    pub fn chance(&mut self, p: f64) -> bool { (self.u64() >> 11) as f64 / (1u64 << 53) as f64 <= p }
    pub fn f(&mut self) -> f64 { (self.u64() >> 11) as f64 / (1u64 << 53) as f64 }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T { &v[self.below(v.len())] }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> { (0..n).map(|_| self.u64() as u8).collect() }
    /// A value liked by bugs: 0, 1, the ends, a power of two +-1, or anything.
    pub fn odd16(&mut self) -> u16 {
        match self.below(6) {
            0 => 0, 1 => 1, 2 => 0xFFFF,
            3 => (1u32 << self.below(17)).wrapping_sub(1) as u16,
            4 => (1u32 << self.below(16)) as u16,
            _ => self.u64() as u16,
        }
    }
    pub fn odd32(&mut self) -> u32 {
        match self.below(6) {
            0 => 0, 1 => 1, 2 => u32::MAX,
            3 => (1u64 << self.below(33)).wrapping_sub(1) as u32,
            4 => (1u64 << self.below(32)) as u32,
            _ => self.u64() as u32,
        }
    }
}
/// 1..8 mutations: a bit, a byte, a run overwritten, cut, repeated, removed, inserted.
fn mutate(r: &mut Rng, v: &mut Vec<u8>, head: usize) {
    for _ in 0..1 + r.below(8) {
        if v.is_empty() { v.extend(r.bytes(4)); continue; }
        let near = r.chance(0.5);
        let i = if near { r.below(v.len().min(head.max(1))) } else { r.below(v.len()) };
        match r.below(9) {
            0 | 1 => v[i] ^= 1 << r.below(8),
            2 => v[i] = r.u64() as u8,
            3 => v[i] = *r.pick(&[0, 1, 0x7F, 0x80, 0xFF, 0xFE]),
            4 => { let n = r.below(16).min(v.len() - i); let b = r.bytes(n); v[i..i + n].copy_from_slice(&b) }
            5 => { let n = v.len() - r.below(v.len().min(64)); v.truncate(n) }
            6 => { let n = (1 + r.below(32)).min(v.len() - i); let c = v[i..i + n].to_vec(); v.splice(i..i, c); }
            7 => { let n = (1 + r.below(16)).min(v.len() - i); v.drain(i..i + n); }
            _ => { let n = 1 + r.below(8); let b = r.bytes(n); v.splice(i..i, b); }
        }
    }
}

const NC: usize = 16;
pub struct Ctx { depth: [AtomicU64; NC] }
impl Ctx { fn hit(&self, i: usize) { self.depth[i].fetch_add(1, Relaxed); } }
type Target = fn(&mut Rng, &Ctx);

// ------------------------------------------------------------------ header
const HL: &[&str] = &["tried", "decoded", "modem built", "analog", "raw layout", "stream layout"];
/// The header's fields (header.rs), whatever they say, with a right CRC.
#[derive(Clone)]
struct Fields { v: [u32; 18] }
const BITS: [u32; 18] = [3, 1, 7, 2, 2, 4, 8, 16, 16, 16, 4, 13, 13, 4, 4, 3, 13, 23];
const MODEM_ID: usize = 2;
const FEC: usize = 3;
const DEPTH: usize = 5;
const N_BLOCKS: usize = 6;
const FIRST: usize = 7;
const TOTAL: usize = 8;
const ID: usize = 9;
const KIND: usize = 10;
const WIDTH: usize = 11;
const HEIGHT: usize = 12;
const PREVIEW: usize = 16;
const REST: usize = 17;
fn code_header(f: &Fields) -> Vec<u8> {
    let bits: Vec<u8> = f.v.iter().zip(BITS).flat_map(|(&v, n)| (0..n).rev().map(move |i| (v >> i) as u8 & 1)).collect();
    ic::polar::encode(&bits, 0).chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | b)).collect()
}
fn random_fields(r: &mut Rng) -> Fields {
    let mut f = Fields { v: std::array::from_fn(|i| r.u64() as u32 & ((1 << BITS[i]) - 1)) };
    if r.chance(0.95) { f.v[0] = ic::header::VERSION as u32; }
    if r.chance(0.95) { f.v[MODEM_ID] = loop { let i = r.below(128); if ic::header::modem_name(i).is_some() { break i as u32 } }; }
    f.v[FEC] = r.below(3) as u32;
    if r.chance(0.8) { f.v[4] = 0; }
    f.v[FIRST] = r.odd16() as u32;
    f.v[TOTAL] = if r.chance(0.7) { 0 } else { r.odd16() as u32 };
    if r.chance(0.9) { f.v[KIND] = r.below(ic::header::KINDS.len()) as u32; }
    if r.chance(0.5) { f.v[WIDTH] = r.below(2000) as u32; f.v[HEIGHT] = r.below(2000) as u32; }
    if r.chance(0.6) { f.v[PREVIEW] = r.below(3) as u32 * 100; f.v[REST] = r.below(20_000) as u32; }
    f
}
fn t_header(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let n = random_fields(r);
    let mut coded = code_header(&n);
    for _ in 0..r.below(12) { let i = r.below(coded.len() * 8); coded[i / 8] ^= 1 << (i % 8); }
    let mut newer = vec![];
    let Some(h) = ic::header::decode(&coded, &mut newer) else { return };
    c.hit(1);
    use ic::receiver::*;
    let kind = header_kind(&h.modem);
    let _ = (n_objects(&h.layout), on_air_band_hz(&h.modem), sync_samples(kind), ic::tx::segment_label(&h));
    if ic::analog::is_analog(&h.modem) { c.hit(3); }
    if h.layout.mode == 0 { c.hit(4) }
    if ic::picture::is_stream(h.layout.mode) { c.hit(5); let _ = ic::av1_picture::Assembler::new(h.layout.width as usize, h.layout.height as usize, h.layout.rows as usize); }
    if let (Some(p), Some(m)) = (PartParams::from_header(&h, true), ic::segment::RxModem::by_name(&h.modem)) {
        c.hit(2);
        let b = p.blocks_per_segment(&m);
        let _ = p.block_samples(&m) * b;
        let bs = p.block_samples(&m);
        assert!(bs > 0);
        let d = ic::segment::SegmentDecoder::new(std::sync::Arc::new(m), p.block, h.image_id, 0, h.n_blocks as usize, h.first_block as i64, 0.0, None, None);
        let _ = d.earliest();
        let _ = h.n_blocks as i64 * bs + (h.first_block as i64) * bs;
    }
}

// ------------------------------------------------------------------ packets -> objects
const PL: &[&str] = &["packets", "taken", "objects known", "partial events", "result made", "prefix"];
fn wild_contents(r: &mut Rng) -> ic::packet::Contents {
    ic::packet::Contents { codec: r.below(6) as u8, first: r.chance(0.3).then(|| r.below(8192) as u32), n: *r.pick(&[1, 2, 3, 15, 255]),
                           rest: if r.chance(0.7) { r.below(100_000) as u32 } else { r.odd32() } }
}
fn t_packets(r: &mut Rng, c: &Ctx) {
    use ic::rx::*;
    let fecs = ["ldpc", "ldpc23", "ldpc12", "ldpc-reg", "ldpc12-reg"];
    let mut p = BlockParams { fec: ic::ldpc::name_of(r.pick(&fecs)).unwrap(), depth: 1 + r.below(8), rv: 0,
                              contents: wild_contents(r), row: *r.pick(&[0, 1364, 1, 60]) };
    let mut st = RxState::default();
    st.listening = r.chance(0.9);
    st.current_params = Some(ic::receiver::PartParams { live: false, kind: ic::header::Kind::Short, modem: "air-16qam".into(), fec: p.fec.into(), block: p });
    let id = r.u64() as u16;
    // real objects, whose symbols may come whole, mixed with single wild packets
    let real: Vec<(u8, u8, Vec<u8>)> = (0..r.below(4)).map(|_| {
        let codec = r.below(6) as u8;
        let n = *r.pick(&[1usize, 2, 3, 4, 5, 100, 1000, 5000]);
        let mut b = if codec == 2 { ic::filedata::wrap(&r.bytes(n), "a.txt", r.chance(0.5), r.chance(0.2), false) } else { r.bytes(n) };
        if r.chance(0.3) { b[0] = *r.pick(&[0x81, 0x83, 1, 2]) }
        if r.chance(0.3) { b.truncate(1 + r.below(12)) }
        (r.below(5) as u8, codec, b)
    }).collect();
    for _ in 0..1 + r.below(80) {
        if r.chance(0.02) { p = BlockParams { fec: ic::ldpc::name_of(r.pick(&fecs)).unwrap(), ..p }; }
        let size = p.symbol_size();
        c.hit(0);
        let raw = if !real.is_empty() && r.chance(0.8) {
            let (obj, codec, b) = r.pick(&real).clone();
            // (the header of its own transmission: one object)
            p.contents = ic::packet::Contents { codec, first: None, n: 1, rest: b.len() as u32 };
            let obj = if r.chance(0.9) { 0 } else { obj };
            let src = ic::fountain::split_source(&b, size);
            let esi = if r.chance(0.7) { r.below(src.len() + 1) as u16 } else { r.u64() as u16 };
            ic::packet::build_packet(codec, id, obj, b.len() as u32, esi as u32, &ic::fountain::encode_symbol(&src, id, esi)).unwrap()
        } else {
            let len = match r.below(4) { 0 => r.below(5) as u32, 1 => r.odd32() & 0xFF_FFFF, 2 => (size * (8190 + r.below(5))) as u32 & 0xFF_FFFF, _ => r.below(20_000) as u32 };
            let d = if r.chance(0.8) { r.bytes(size) } else { vec![0; size] };
            // (what the header says of the object, now and then something else)
            let obj = if r.chance(0.7) { r.below(3) as u8 } else { r.u64() as u8 };
            let (codec, len) = if r.chance(0.9) { (p.contents.codec, p.contents.obj_len(obj).map_or(len, |l| l & 0xFF_FFFF)) } else { (r.below(7) as u8, len) };
            ic::packet::build_packet(codec, id, obj, len, r.odd16() as u32, &d).unwrap()
        };
        if RxState::codeword_usable(Some(&raw), &p, id) && st.add_codeword(Some(&raw), r.below(50) as i64 - 1, &p, id, r.below(1000) as i64) { c.hit(1); }
        for e in std::mem::take(&mut st.events) {
            match e { Event::Object { .. } => c.hit(2), Event::Partial { .. } => c.hit(3), _ => {} }
        }
    }
    if st.objects.is_empty() { return }
    let l = ic::header::Layout { mode: r.below(6) as u8, width: r.odd16().max(1), height: r.odd16(), cols: 1 + r.below(15) as u8, rows: 1 + r.below(15) as u8 };
    if l.mode == 3 && l.width > 255 { return }
    st.all_complete(ic::receiver::n_objects(&l));
    for o in st.objects.values_mut() { let _ = (o.masked(false), o.quick_prefix()); if o.prefix().is_some() { c.hit(5) } }
    let s = ic::receiver::Sync { start: 0, score: 1.0, freq_offset_hz: 0.0, fast_header: None, span: None, short: false };
    let main = st.main_params.clone().or(st.current_params.clone()).unwrap();
    let _ = ic::receiver::make_result(&mut st, &l, id, 1, 1, &s, &main);
    c.hit(4);
}

// ------------------------------------------------------------------ the wrapped file
const FL: &[&str] = &["tried", "opened", "crc ok", "signed valid", "signed invalid", "sealed opened", "wrong passphrase", "peek", "preview", "bad"];
fn t_file(r: &mut Rng, c: &Ctx) {
    use ic::filedata::*;
    c.hit(0);
    let n = *r.pick(&[0usize, 1, 2, 10, 100, 1000, 20_000]);
    let data = if r.chance(0.5) { r.bytes(n) } else { let mut s = "Привіт line ".repeat(n / 8 + 1).into_bytes(); s.truncate(n); s };
    let name = *r.pick(&["a.txt", "", "message.txt", "..\\..\\x.exe", "Привіт.jpg", "CON", "a:b.txt"]);
    let mut w = wrap(&data, name, r.chance(0.6), r.chance(0.2), r.chance(0.2));
    if r.chance(0.7) { mutate(r, &mut w, 30) }
    if r.chance(0.2) && w.len() > 8 { let i = r.below(4); let v = r.odd32().to_be_bytes(); w[3..7].copy_from_slice(&v); w[2] = i as u8; }
    if r.chance(0.4) {
        let sg = ic::signing::Signer::from_seed("TEST1", &[7; 32]).unwrap();
        w = ic::signing::sign(&w, &sg, r.odd32());
        if r.chance(0.5) { mutate(r, &mut w, 40) }
        if r.chance(0.1) { w.truncate(r.below(8)) }
    }
    if r.chance(0.05) {
        w = ic::crypto::seal_with(&w, "pw", 1, 13, &[1; 16], &[2; 24]).unwrap();
        if r.chance(0.5) { mutate(r, &mut w, 44); if w.len() > 3 { w[2] = w[2].min(2); if w[3] > 14 && w[3] < 27 { w[3] = 13 } } }
    }
    if peek_flags(&w).is_some() { c.hit(7) }
    if preview_text(&w).is_some() { c.hit(8) }
    let cut = r.below(w.len() + 1);
    let _ = (preview_text(&w[..cut]), peek_flags(&w[..cut]));
    match unwrap(&w, Some("pw")) {
        Ok(f) => {
            c.hit(1);
            if f.crc_ok { c.hit(2) }
            if f.sealed { c.hit(5) }
            match f.signature { Some(s) if s.valid => c.hit(3), Some(s) => { c.hit(4); let _ = (s.when(), s.fingerprint()); } _ => {} }
            check_name(&f.name);
        }
        Err(OpenError::WrongPassphrase) => c.hit(6),
        Err(_) => c.hit(9),
    }
}
/// What filedata::safe_name promises of a received name.
fn check_name(n: &str) {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    assert!(!n.is_empty() && !n.starts_with('.'), "NAME empty or starts with a dot");
    assert!(!n.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*']), "NAME path or reserved character");
    assert!(!n.chars().any(hidden), "NAME control or bidi character");
    assert!(n.chars().count() <= 120 && n.len() <= 200, "NAME over 120 characters or 200 bytes");
    assert!(!n.ends_with([' ', '.']), "NAME ends with a space or a dot");
    let stem = n.split('.').next().unwrap().trim_end().to_uppercase();
    let port = |p: &str| stem.strip_prefix(p).is_some_and(|d| d.chars().count() == 1 && "123456789\u{b9}\u{b2}\u{b3}".contains(d));
    assert!(!["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) && !port("COM") && !port("LPT"), "NAME is a Windows device");
}
const NL: &[&str] = &["names"];
fn t_name(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let atoms = ["..", ".", " ", "/", "\\", ":", "CON", "nul", "COM1", "COM\u{b9}", "LPT\u{b3}", "CONIN$", "a", "файл", "\u{202E}", "\u{200F}", "gpj", ".exe", ".txt", "\u{0}", "\n", "\u{FFFD}",
                 "\u{1F600}", "e\u{301}", "\u{3000}", "\u{A0}", "~1", "%2F", "\u{FF0F}", "\u{2215}", "::$DATA", "x".repeat(200).leak(), "ї".repeat(130).leak()];
    let mut s = String::new();
    for _ in 0..1 + r.below(7) { s.push_str(r.pick(&atoms)); }
    check_name(&ic::filedata::safe_name(&s));
}

// ------------------------------------------------------------------ av1
fn card(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 3);
    for y in 0..h { for x in 0..w { v.extend_from_slice(&[(x * 5 + y) as u8, (y * 3) as u8 ^ (x as u8 & 0x30), ((x / 8 + y / 8) % 2 * 200) as u8]) } }
    v
}
static AV1: std::sync::OnceLock<Vec<(usize, usize, usize, Vec<u8>, Vec<u8>)>> = std::sync::OnceLock::new();
fn av1_set() -> &'static Vec<(usize, usize, usize, Vec<u8>, Vec<u8>)> {
    AV1.get_or_init(|| [(96, 128, 2), (160, 200, 3), (64, 60, 1)].iter().map(|&(w, h, n)| {
        let s = ic::av1_picture::encode(&card(w, h), w, h, 60.0, n, 1).unwrap();
        let t = ic::av1_picture::decode(&s, w, h, n).unwrap();
        (w, h, n, s, t.rgb)
    }).collect())
}
static WRONG_SEEDS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
const AL: &[&str] = &["tried", "exact rows > 0", "holes only", "rows exact in holes", "ROWS WRONG", "avif decoded", "strip start moved", "pictures with a wrong exact row"];
fn t_av1(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let (w, h, n, s, truth) = r.pick(av1_set());
    let mut a = ic::av1_picture::Assembler::new(*w, *h, *n).unwrap();
    let mut s = s.clone();
    let holes_only = r.chance(0.5);
    if !holes_only {
        mutate(r, &mut s, 60);
        if r.chance(0.3) && s.len() > 40 {
            // another strip's start mark, anywhere
            let at = r.below(s.len() - 6);
            let i = r.below(*n) as u8;
            s[at..at + 6].copy_from_slice(&[0x12, 0, 0x7A, 2, i, *n as u8]);
            c.hit(6);
        }
    }
    let mut known = vec![r.chance(0.3); s.len()];
    for _ in 0..1 + r.below(4) {
        // symbols of 100 bytes arrive or are lost
        for q in known.chunks_mut(1 + r.below(150)) { if r.chance(0.6) { q.fill(true) } }
        let mut d = s.clone();
        for (b, k) in d.iter_mut().zip(&known) { if !*k { *b = r.u64() as u8 } }
        let p = a.update(&d, &known);
        let ex = p.exact.iter().filter(|&&e| e).count();
        if ex > 0 { c.hit(1) }
        if holes_only {
            let mut wrong = vec![];
            c.hit(2);
            let w3 = w * 3;
            for (y, &e) in p.exact.iter().enumerate() {
                if e { c.hit(3); if p.rgb[y * w3..(y + 1) * w3] != truth[y * w3..(y + 1) * w3] { c.hit(4); wrong.push(y); } }
            }
            if !wrong.is_empty() {
                c.hit(7);
                WRONG_SEEDS.lock().unwrap().push(SEED.with(|x| x.get()));
            }
        }
    }
}
static AVIF: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
fn t_avif(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let mut v = AVIF.get_or_init(|| ic::av1_picture::encode_avif(&card(96, 64), 96, 64, 50.0).unwrap()).clone();
    mutate(r, &mut v, 300);
    if let Some((w, h, rgb)) = ic::av1_picture::decode_avif(&v) { c.hit(5); assert_eq!(rgb.len(), w * h * 3); }
}

// ------------------------------------------------------------------ bilevel
const BL: &[&str] = &["tried", "rows exact", "file decoded", "decode_rows"];
static BIL: std::sync::OnceLock<(ic::jbig2::Bitmap, Vec<u8>, Vec<u8>)> = std::sync::OnceLock::new();
fn t_jbig2(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let (w, h, n) = (200usize, 150usize, 3usize);
    let (b, s, f) = BIL.get_or_init(|| {
        let b = ic::bilevel_picture::threshold(&card(w, h), w, h, ic::bilevel_picture::Threshold::default());
        let s = ic::bilevel_picture::encode(&b, n).unwrap();
        let f = ic::jbig2::to_file(&b);
        (b, s, f)
    });
    let _ = b;
    let mut v = f.clone();
    mutate(r, &mut v, 40);
    if let Some(b) = ic::jbig2::from_file(&v, 1 << 25) { c.hit(2); let _ = ic::bilevel_picture::to_rgb(&b); }
    let mut s = s.clone();
    if r.chance(0.8) { mutate(r, &mut s, 40) }
    let mut a = ic::bilevel_picture::Assembler::new(w, h, n).unwrap();
    let mut known = vec![r.chance(0.3); s.len()];
    for _ in 0..1 + r.below(3) {
        for q in known.chunks_mut(1 + r.below(60)) { if r.chance(0.6) { q.fill(true) } }
        let p = a.update(&s, &known);
        if p.exact.iter().any(|&e| e) { c.hit(1) }
    }
    let nn = r.below(400);
    let d = r.bytes(nn);
    let _ = ic::jbig2::decode_rows(&d, 1 + r.below(300), 1 + r.below(200));
    c.hit(3);
}

// ------------------------------------------------------------------ wav
const WL: &[&str] = &["tried", "read ok", "stream samples"];
fn t_wav(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let n = r.below(3000);
    let x: Vec<f64> = (0..n).map(|i| (i as f64 * 0.1).sin()).collect();
    let mut v = ic::wav::write(&x, 48000, r.pick(&["both", "left", "right"]));
    // the fmt fields, each often a hard value
    if r.chance(0.7) {
        v[20..22].copy_from_slice(&(*r.pick(&[1u16, 3, 0xFFFE, 2])).to_le_bytes());
        let ch = if r.chance(0.5) { 1 + r.below(8) as u16 } else { r.odd16() };
        v[22..24].copy_from_slice(&ch.to_le_bytes());
        v[34..36].copy_from_slice(&(*r.pick(&[8u16, 16, 24, 32, 64, 0, 7, 65535])).to_le_bytes());
    }
    let rate = *r.pick(&[8000u32, 11025, 44100, 48000, 96000, 384000, 47999, 0, 1, 3999, 4_000_000, u32::MAX]);
    v[24..28].copy_from_slice(&rate.to_le_bytes());
    if r.chance(0.3) { v[40..44].copy_from_slice(&r.odd32().to_le_bytes()) }
    if r.chance(0.3) { let k = r.odd32().to_le_bytes(); v.splice(12..12, [b'L', b'I', b'S', b'T', k[0], k[1], k[2], k[3]]); }
    if r.chance(0.3) { let i = 44 + r.below(v.len() - 43); let m = v.len(); if i < m { for b in v[i..].iter_mut() { *b = r.u64() as u8 } } }
    if ic::wav::read(&v).is_ok() { c.hit(1) }
    let _ = ic::wav::louder_channel(&v);
    let mut d = ic::wav::StreamDecoder::new(48000, if r.chance(0.5) { None } else { Some(r.below(3)) });
    let step = 1 + r.below(500);
    let mut got = 0;
    for b in v.chunks(step) { match d.push(b) { Ok(x) => got += x.len(), Err(_) => return } }
    if let Ok(x) = d.finish() { got += x.len() }
    if got > 0 { c.hit(2) }
}

// ------------------------------------------------------------------ M-FSK messages
const ML: &[&str] = &["tried", "block", "record text", "newer", "layout"];
fn t_mfsk(r: &mut Rng, c: &Ctx) {
    use ic::mfsk::*;
    c.hit(0);
    let mut d = Description::default();
    let mut obj0 = None;
    for _ in 0..1 + r.below(8) {
        let h = BlockHeader { block_no: r.u64() as u16, last: r.chance(0.2), round: r.u64() as u8, part: [r.u64() as u8, r.u64() as u8] };
        let mut m = build_message(&h, r.below(5) as u8, r.u64() as u16, r.u64() as u8, r.odd32() & 0xFF_FFFF, r.odd16() as u32, &r.bytes(SYMBOL_BYTES)).unwrap();
        if r.chance(0.3) { let i = r.below(m.len() - 4); m[i] = r.u64() as u8; let n = m.len(); let k = ic::crc::crc32(&m[..n - 4]).to_be_bytes(); m[n - 4..].copy_from_slice(&k); }
        match parse_message(&m) {
            Some(Message::Block(h, p)) => { c.hit(1); d.add(h.block_no, h.part); obj0 = Some(p.obj_len) }
            Some(Message::Newer(_)) => c.hit(3),
            None => {}
        }
    }
    if let Some(l) = d.layout().and_then(|l| l.ok()).or_else(|| file_layout(&d, obj0)) {
        c.hit(4);
        assert!(ic::receiver::n_objects(&l) <= 255, "over 255 objects");
    }
    let mut b = r.bytes(24);
    let k = ic::crc::crc16_ccitt(&b[..22], 0xFFFF).to_be_bytes();
    b[22..].copy_from_slice(&k);
    match parse_record(&b) { Some(Record::Text(_)) => c.hit(2), Some(_) => c.hit(3), None => {} }
}

// ------------------------------------------------------------------ whole signals
const SL: &[&str] = &["tried", "headers read", "packet events", "objects", "done", "done with result", "analog progress", "repeat", "layout", "mfsk rows/hints"];
/// A codeword with this packet (right CRC, right FEC).
fn codeword(fec: &str, pkt: &[u8]) -> Vec<u8> { ic::ldpc::code_of(fec).unwrap().encode(pkt).unwrap() }
fn sync(out: &mut Vec<f64>, coded: &[u8], kind: ic::header::Kind) {
    if kind == ic::header::Kind::Short {
        out.extend(ic::signals::start_mark());
        return out.extend(ic::header::modulate_coded(coded, kind));
    }
    out.extend(ic::signals::preamble(kind != ic::header::Kind::Robust));
    out.extend(vec![0.0; 960]);
    out.extend(ic::header::modulate_coded(coded, kind));
    out.extend(vec![0.0; 960]);
}
fn feed(x: &[f64], ultra: bool, r: &mut Rng, c: &Ctx) {
    use ic::rx::Event;
    use ic::stream::*;
    let mut rx = StreamReceiver::new(true, ultra, None);
    if r.chance(0.5) { rx.set_wait(true) }
    let mut st = ic::rx_status::RxStatus::default();
    let mut take = |rx: &mut StreamReceiver, c: &Ctx| for e in rx.take_events() {
        match e {
            StreamEvent::Rx(e) => {
                st.event(&e);
                match e {
                    Event::Preamble { header: Some(_), .. } => c.hit(1), Event::Packet { .. } => c.hit(2), Event::Object { .. } => c.hit(3),
                    Event::AnalogProgress { .. } => c.hit(6), Event::Repeat { .. } => c.hit(7), Event::Layout(_) => c.hit(8),
                    Event::Hint { .. } | Event::SymbolRows { .. } => c.hit(9), _ => {}
                }
            }
            StreamEvent::Done(d) => { c.hit(4); if d.result.is_some() { c.hit(5) } st.done(d.result.as_ref().map(|r| r.ok()), None) }
            _ => {}
        }
        let _ = (st.lamps(Some(-10.0), true), st.progress(), st.text());
    };
    for p in x.chunks(4800) { rx.feed(p); take(&mut rx, c); }
    rx.flush();
    take(&mut rx, c);
}
/// Segments of random headers (right CRC) and random but sound packets, silence, noise.
fn t_air(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let mut x = vec![0.0; 12000];
    let ids = [r.u64() as u16, r.u64() as u16];
    let modems: [(u8, &str); 6] = [(15, "air-16qam"), (13, "air-bpsk"), (2, "narrow-qpsk"), (3, "narrow-16qam"), (17, "air-64qam"), (20, "air-256qam")];
    for _ in 0..1 + r.below(4) {
        let id = *r.pick(&ids);
        let &(mid, name) = r.pick(&modems);
        let mut f = random_fields(r);
        f.v[MODEM_ID] = mid as u32;
        f.v[ID] = id as u32;
        if r.chance(0.7) { f.v[DEPTH] = r.below(3) as u32; f.v[N_BLOCKS] = r.below(4) as u32; f.v[FIRST] = 0; f.v[TOTAL] = 0; }
        let kind = ic::receiver::header_kind(name);
        let coded = code_header(&f);
        sync(&mut x, &coded, kind);
        let Some(fec) = ic::header::FEC_SENT.get(f.v[FEC] as usize).copied() else { continue };
        let Some(m) = ic::ofdm::OfdmModem::by_name(name) else { continue };
        let p = ic::rx::BlockParams { fec: ic::ldpc::name_of(fec).unwrap(), depth: ic::header::DEPTHS[f.v[DEPTH] as usize].min(4) as usize, rv: 0,
                                      contents: ic::header::decode(&coded, &mut vec![]).map_or(ic::packet::Contents::NONE, |h| h.carried.contents(&h.layout)), row: m.words_row() };
        for _ in 0..r.below(4) {
            let cws: Vec<Vec<u8>> = (0..p.depth).map(|_| {
                let len = match r.below(4) { 0 => 1 + r.below(5) as u32, 1 => r.odd32() & 0xFF_FFFF, _ => r.below(2000) as u32 };
                let mut d = r.bytes(p.symbol_size());
                if r.chance(0.5) { d[0] = *r.pick(&[1, 2, 0x81, 0x83]) }
                let obj = r.below(3) as u8;
                let (codec, len) = if r.chance(0.9) { (p.contents.codec, p.contents.obj_len(obj).map_or(len, |l| l & 0xFF_FFFF)) } else { (r.below(5) as u8, len) };
                let pk = ic::packet::build_packet(codec, id, obj, len, r.below(3) as u32, &d).unwrap();
                codeword(fec, &pk)
            }).collect();
            let refs: Vec<&[u8]> = cws.iter().map(|v| v.as_slice()).collect();
            x.extend(m.modulate_block(&ic::interleave::interleave_by(&refs, p.row)));
        }
        if r.chance(0.5) { let n = r.below(40_000); let a = r.f() * 0.2; x.extend((0..n).map(|_| 0.0).collect::<Vec<f64>>()); for v in x.iter_mut().rev().take(n) { *v = a * (r.f() - 0.5) } }
    }
    x.extend(vec![0.0; 48000 + r.below(100_000)]);
    x.iter_mut().for_each(|v| *v *= 0.3);
    feed(&x, false, r, c);
}
/// An analog header with any size, a meta frame that fits it (as a hostile sender would
/// compute it) or not, and a body of noise.
fn t_analog(r: &mut Rng, c: &Ctx) {
    use ic::analog::*;
    c.hit(0);
    let mut x = vec![0.0; 12000];
    let name = *r.pick(&["air-analog", "air-analog", "air-jscc-c16-ml", "air-jscc-h16-ml"]);
    let mid = ic::header::MODEM_IDS.iter().position(|m| *m == Some(name)).unwrap() as u8;
    let mut f = random_fields(r);
    f.v[MODEM_ID] = mid as u32;
    let small = |r: &mut Rng| *r.pick(&[0u16, 1, 2, 3, 16, 31, 32, 33, 48, 64]);
    let (w, h) = if r.chance(0.8) { (small(r), small(r)) } else { (r.odd16(), r.odd16()) };
    // (nearly always the one layout an analog body has: a whole picture)
    if r.chance(0.9) { f.v[0] = ic::header::VERSION as u32; f.v[KIND] = 1; f.v[13] = 0; f.v[14] = 0; }
    f.v[WIDTH] = (w as u32).wrapping_sub(1) & 0x1FFF;
    f.v[HEIGHT] = (h as u32).wrapping_sub(1) & 0x1FFF;
    let kind = ic::receiver::header_kind(name);
    sync(&mut x, &code_header(&f), kind);
    let m = modem();
    let grey = r.chance(0.5);
    let neural = ic::jscc::is_neural(name);
    let keep = if neural { 0 } else { 1 + r.below(32) as u8 };
    // n_sym as the receiver will compute it, for small pictures
    let n_sym = if (w as usize) * (h as usize) > 1 << 16 { r.odd16() as usize } else if neural {
        ic::jscc::body_symbols(n_data(&m), ic::jscc::n_values(name, w as usize, h as usize))
    } else {
        let (ng, kinds) = layout(w as usize, h as usize, grey);
        let st = ng.div_ceil(4);
        let need = |fronts: usize, ch: usize| ng.div_ceil(fronts).div_ceil(ch / fronts) * kinds.len() * keep as usize;
        let _ = st;
        n_symbols(&m, need(FRONTS, N_CHANNELS)).unwrap_or(9)
    };
    let meta = Meta { grey, n_sym: n_sym as u16, keep, lam: std::array::from_fn(|_| r.u64() as u8) };
    x.extend(ic::header::modulate_coded(&meta_coded(&meta), kind));
    x.extend(vec![0.0; 960]);
    let body = (n_sym.min(400) + 4) * m.profile.symbol();
    let a = r.f() * 0.3;
    x.extend((0..body).map(|_| a * (r.f() - 0.5)));
    x.extend(vec![0.0; 48000]);
    x.iter_mut().for_each(|v| *v *= 0.3);
    feed(&x, false, r, c);
}
/// Short / long fsk16 blocks with any sound message.
fn t_mfskair(r: &mut Rng, c: &Ctx) {
    use ic::mfsk::*;
    c.hit(0);
    let mut x = vec![0.0; 24000];
    let id = r.u64() as u16;
    for _ in 0..1 + r.below(3) {
        if r.chance(0.5) {
            let mut b = r.bytes(24);
            if r.chance(0.7) { b[0] = (b[0] & 0x20) | r.below(22) as u8 }
            let k = ic::crc::crc16_ccitt(&b[..22], 0xFFFF).to_be_bytes();
            b[22..].copy_from_slice(&k);
            x.extend(modulate_block(&b, 4, Block::Short).unwrap());
        } else {
            let no = r.below(5) as u16;
            let h = BlockHeader { block_no: no, last: r.chance(0.2), round: r.below(2) as u8, part: if r.chance(0.5) { [3, 0x11] } else { [r.u64() as u8, r.u64() as u8] } };
            let mut d = r.bytes(SYMBOL_BYTES);
            if r.chance(0.5) { d[0] = *r.pick(&[1, 2, 0x81, 0x83]) }
            let len = *r.pick(&[0u32, 1, 3, 4, 5, 100, 108, 200, 0xFF_FFFF]);
            let m = build_message(&h, r.below(5) as u8, id, r.below(2) as u8, len, r.below(3) as u32, &d).unwrap();
            x.extend(modulate_block(&m, 4, Block::Long).unwrap());
        }
        if r.chance(0.5) { x.extend(vec![0.0; r.below(96_000)]) }
    }
    x.extend(vec![0.0; 48000]);
    x.iter_mut().for_each(|v| *v *= 0.3);
    feed(&x, false, r, c);
}
/// Audio a file can hold but a microphone never gives: NaN, infinity, 1e300, DC, clicks,
/// in place of parts of a good signal.
fn t_wild(r: &mut Rng, c: &Ctx) {
    c.hit(0);
    let p = ic::tx::TxParams::new(r.pick(&["air-16qam", "narrow-qpsk", "fsk4", "fsk16"]), None, None, None).unwrap();
    let l = ic::header::Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 };
    let d = r.bytes(300);
    let (mut x, _) = ic::tx::transmit_objects(&[&d], &l, 1, &p, 0, 0.3).unwrap();
    for _ in 0..1 + r.below(4) {
        let i = r.below(x.len());
        let top = *r.pick(&[1usize, 100, 48000]); let n = (1 + r.below(top)).min(x.len() - i);
        let v = *r.pick(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300, 1.0, 1e-310, 0.0]);
        x[i..i + n].fill(v);
    }
    feed(&x, r.chance(0.3), r, c);
}
const VL: &[&str] = &["tried", "start", "progress", "done"];
/// Classic SSTV: a real picture's signal cut, repeated, stretched, with another VIS inside.
fn t_sstv(r: &mut Rng, c: &Ctx) {
    use ic::sstv::*;
    c.hit(0);
    let quick: Vec<&'static Mode> = modes().iter().filter(|m| m.seconds() < 40.0).collect();
    let mut x: Vec<f32> = vec![0.0; r.below(30_000)];
    for _ in 0..1 + r.below(2) {
        let m = *r.pick(&quick);
        let rgb = card(m.width, m.height);
        let mut y = transmit(&rgb, m, 48000, r.chance(0.8));
        for _ in 0..r.below(4) {
            let i = r.below(y.len());
            let n = (1 + r.below(100_000)).min(y.len() - i);
            match r.below(4) {
                0 => { y.drain(i..i + n); }
                1 => { let q = y[i..i + n].to_vec(); y.splice(i..i, q); }
                2 => y[i..i + n].fill(0.0),
                _ => { y.truncate(i); }
            }
            if y.is_empty() { y.push(0.0) }
        }
        x.extend(y);
    }
    let mut l = Live::new(true);
    let take = |l: &mut Live| for e in l.take_events() { match e { LiveEvent::Start(_) => c.hit(1), LiveEvent::Progress(_) => c.hit(2), LiveEvent::Done(_) => c.hit(3) } };
    for p in x.chunks(4800) { l.feed(&p.iter().map(|&v| v as f64).collect::<Vec<_>>()); take(&mut l) }
    l.flush();
    take(&mut l);
}

const TARGETS: &[(&str, Target, &[&str])] = &[
    ("header", t_header, HL), ("packets", t_packets, PL), ("file", t_file, FL), ("name", t_name, NL), ("av1", t_av1, AL),
    ("avif", t_avif, AL), ("jbig2", t_jbig2, BL), ("wav", t_wav, WL), ("mfsk", t_mfsk, ML), ("air", t_air, SL),
    ("analog", t_analog, SL), ("mfskair", t_mfskair, SL), ("wild", t_wild, SL), ("sstv", t_sstv, VL),
];

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().is_some_and(|x| x == "all") {
        // (each in a process of its own: an input that ends one does not hide the other targets)
        let bad: Vec<&str> = TARGETS.iter().map(|t| t.0).filter(|&t| {
            a[0] = t.into();
            !std::process::Command::new(std::env::current_exe().unwrap()).args(&a).status().is_ok_and(|s| s.success())
        }).collect();
        println!("{}", if bad.is_empty() { "all targets: OK".into() } else { format!("FAILED: {}", bad.join(", ")) });
        std::process::exit(!bad.is_empty() as i32);
    }
    let opt = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)).and_then(|v| v.parse::<u64>().ok());
    let Some(&(name, f, labels)) = TARGETS.iter().find(|t| Some(t.0) == a.first().map(|s| s.as_str())) else {
        println!("a target: all, {}", TARGETS.iter().map(|t| t.0).collect::<Vec<_>>().join(", "));
        std::process::exit(2);
    };
    let ctx = Ctx { depth: std::array::from_fn(|_| AtomicU64::new(0)) };
    if let Some(s) = opt("--seed") {
        SEED.with(|x| x.set(s));
        let t = Instant::now();
        f(&mut Rng::new(s), &ctx);
        println!("{name} seed {s}: no panic, {:.3} s, peak {:.1} MB", t.elapsed().as_secs_f64(), PEAK.with(|p| p.get()) as f64 / 1e6);
        for (i, l) in labels.iter().enumerate() { println!("  {l}: {}", ctx.depth[i].load(Relaxed)) }
        return;
    }
    let secs = opt("--secs").unwrap_or(60);
    let threads = opt("--threads").unwrap_or(std::thread::available_parallelism().map_or(8, |n| n.get() as u64 / 2).max(1));
    let base = opt("--seed-base").unwrap_or(1);
    std::panic::set_hook(Box::new(|i| {
        let msg = i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let at = i.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg: String = msg.chars().take(110).collect();
        // (another thread of the receiver may be the one that fell: say so)
        let who = std::thread::current().name().unwrap_or("").to_string();
        let text = if who.starts_with("fuzz") { format!("{at} {msg}") } else { format!("{at} [{who}] {msg}") };
        LAST.with(|l| *l.borrow_mut() = text.clone());
        if !who.starts_with("fuzz") { eprintln!("PANIC ON A HELPER THREAD: {text}") }
    }));
    let next = AtomicU64::new(base);
    let panics: Mutex<BTreeMap<String, (u64, u64)>> = Mutex::new(BTreeMap::new());
    let slow = Mutex::new((Duration::ZERO, 0u64));
    let big = Mutex::new((0isize, 0u64));
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for th in 0..threads {
            let (next, panics, slow, big, ctx) = (&next, &panics, &slow, &big, &ctx);
            std::thread::Builder::new().name(format!("fuzz{th}")).spawn_scoped(s, move || {
                while t0.elapsed().as_secs() < secs {
                    let seed = next.fetch_add(1, Relaxed);
                    SEED.with(|x| x.set(seed));
                    CUR.with(|x| x.set(0));
                    PEAK.with(|x| x.set(0));
                    let t = Instant::now();
                    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut Rng::new(seed), ctx)));
                    let dt = t.elapsed();
                    if ok.is_err() {
                        let k = LAST.with(|l| l.borrow().clone());
                        // numbers in a message would make a class of each input
                        let k: String = k.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>();
                        let at = LAST.with(|l| l.borrow().split(' ').next().unwrap_or("").to_string());
                        let mut p = panics.lock().unwrap();
                        let e = p.entry(format!("{at}  {k}")).or_insert((seed, 0));
                        e.1 += 1;
                        e.0 = e.0.min(seed);
                    }
                    { let mut m = slow.lock().unwrap(); if dt > m.0 { *m = (dt, seed) } }
                    { let pk = PEAK.with(|x| x.get()); let mut m = big.lock().unwrap(); if pk > m.0 { *m = (pk, seed) } }
                }
            }).unwrap();
        }
    });
    let n = next.load(Relaxed) - base;
    println!("{name}: {n} inputs in {:.0} s, seeds {base}..{}, debug checks {}", t0.elapsed().as_secs_f64(), base + n, cfg!(debug_assertions));
    for (i, l) in labels.iter().enumerate() { println!("  depth  {l}: {}", ctx.depth[i].load(Relaxed)) }
    let s = slow.lock().unwrap();
    println!("  slowest {:.3} s (seed {})", s.0.as_secs_f64(), s.1);
    let b = big.lock().unwrap();
    println!("  largest peak {:.1} MB (seed {})", b.0 as f64 / 1e6, b.1);
    let mut ws = WRONG_SEEDS.lock().unwrap().clone();
    ws.sort();
    ws.dedup();
    if !ws.is_empty() { println!("  wrong exact rows: {} seeds, first {:?}", ws.len(), &ws[..ws.len().min(12)]) }
    let p = panics.lock().unwrap();
    println!("  panics: {} kinds", p.len());
    for (k, (seed, n)) in p.iter() { println!("  PANIC x{n} first seed {seed}: {k}") }
    std::process::exit((!p.is_empty() || !ws.is_empty()) as i32);
}
