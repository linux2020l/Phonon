//! The test vectors of PROTOCOL.md 17, computed by RUNNING the core (never typed in).
//! Shared by the check (`tests/vectors.rs`: the core still gives `tests/vectors.json`) and
//! the writer (`examples/make_vectors.rs`: after a deliberate format change), so the two
//! can never compute them differently. Since 2026-12-04 the core makes them (DECISIONS I4;
//! before, a Python script did, with the same inputs and the same file format).
//!
//! Each vector: the inputs are fixed here; the output is stored as its SHA-256 plus its
//! first bytes / samples, so a port can see where it differs. Bytes: `{sha256, len, head}`
//! with the first 16 bytes as hex. Signals: the samples rounded to 2^-24 as int32 (ties to
//! even), hashed: far coarser than float noise (~1e-16), far finer than any real
//! difference; `head` = the first 4 samples rounded to 9 decimals.

// (each user takes the parts it needs: the test does not write, the writer does not compare)
#![allow(dead_code)]

use phonon_core::header::{self, Carried, Header, Kind, Layout};
use phonon_core::link::{self, Frame};
use phonon_core::{analog, filedata, fountain, interleave, ldpc, mfsk, ofdm, packet, receiver, signals, slow};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// The fixed byte pattern: bytes(range(256)) * 4.
pub fn msg() -> Vec<u8> {
    (0..1024).map(|i| (i % 256) as u8).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn bytes(b: &[u8]) -> Value {
    json!({"sha256": hex(&Sha256::digest(b)), "len": b.len(), "head": hex(&b[..b.len().min(16)])})
}

/// A number rounded to 9 decimals as Python's round(x, 9) does it: through the correctly
/// rounded decimal text, not x * 1e9 (which rounds twice).
fn round9(x: f64) -> f64 {
    format!("{x:.9}").parse().unwrap()
}

fn signal(x: &[f64]) -> Value {
    let q: Vec<u8> = x.iter()
        .flat_map(|&s| ((s * (1u64 << 24) as f64).round_ties_even() as i32).to_le_bytes())
        .collect();
    json!({"sha256": hex(&Sha256::digest(&q)), "len": x.len(),
           "head": x.iter().take(4).map(|&v| round9(v)).collect::<Vec<_>>()})
}

/// The header of the vectors: air-16qam, ldpc23, depth 24, 7 blocks from block 14,
/// image 0xBEEF, a 320x240 picture in 2 x 3 tiles, 30 blocks in all, postamble, round 2,
/// redundancy version 2.
pub fn vector_header() -> Header {
    Header { link: None, modem: "air-16qam".into(), fec: "ldpc23".into(), depth: 24, n_blocks: 7,
             first_block: 14, image_id: 0xBEEF,
             layout: Layout { mode: 2, width: 320, height: 240, cols: 2, rows: 3 },
             total_blocks: 30, postamble: true, round: 2, rv: 2,
             carried: Carried { codec: packet::CODEC_WEBP, first: 700, rest: 30_000 } }
}

/// An OFDM modem WITHOUT PAPR reduction (as every OFDM vector but the uneven one).
fn bare_ofdm(profile: &str, modulation: &str) -> ofdm::OfdmModem {
    ofdm::OfdmModem::new(ofdm::data_profile(profile, modulation).unwrap(), ofdm::modulation(modulation).unwrap(), None, &[])
}

/// Every vector by name (a sorted map, as the file stores them).
pub fn vectors() -> Value {
    let m = msg();
    let mut v = Map::new();
    let mut put = |name: &str, x: Value| {
        v.insert(name.to_string(), x);
    };

    // (two objects of different lengths: the CRC runs over the joined bytes, no padding)
    put("image_id", bytes(&packet::make_image_id(&[&m[..300], &m[300..500]]).to_be_bytes()));
    put("packet", bytes(&packet::build_packet(1, 0xBEEF, 2, 5000, 300, &m[..113]).unwrap()));
    let h = vector_header();
    let coded = header::encode(&h).unwrap();
    put("header", bytes(&coded));
    // the 5G NR codes (sent) and the regular ones (received only), DECISIONS D1
    for name in ldpc::NAMES {
        let k = ldpc::k_of(name).unwrap();
        put(&format!("ldpc_{name}"), bytes(&ldpc::code_of(name).unwrap().encode(&m[..k / 8]).unwrap()));
        // the redundancy versions of repeats (PROTOCOL 7.2, DECISIONS D5); rv 0 is the above
        if let Some(full) = ldpc::full_of(name) {
            for rv in 1..4 {
                put(&format!("ldpc_{name}_rv{rv}"), bytes(&full.encode_rv(&m[..k / 8], rv).unwrap()));
            }
        }
    }
    // the short M-FSK block's code (ldpc_nr::SHORT192, K 192, 576 bits sent: 72 bytes), not a
    // packet code (no FEC id): 24 message bytes
    put("ldpc_short192", bytes(&ldpc::short_code().encode(&m[..24]).unwrap()));
    // 4 LDPC 7/8 codewords (223 message bytes each); RS(255,223) until 2026-12-10 (DECISIONS D1)
    let ldpc78 = ldpc::code_of("ldpc").unwrap();
    let cws: Vec<Vec<u8>> = (0..4).map(|i| ldpc78.encode(&m[i * 223..(i + 1) * 223]).unwrap()).collect();
    let refs: Vec<&[u8]> = cws.iter().map(|c| c.as_slice()).collect();
    put("interleaved_block", bytes(&interleave::interleave(&refs)));
    // the same codewords by frequency (7.3), as in a block of room-move-qpsk
    let row = ofdm::OfdmModem::by_name("room-move-qpsk").unwrap().words_row();
    put("interleaved_block_by_hz", bytes(&interleave::interleave_by(&refs, row)));
    put("fountain_repair_symbol",
        bytes(&fountain::encode_symbol(&fountain::split_source(&m, 113), 0xBEEF, 40)));
    // more than MAX_K_BYTES source symbols: coefficients of one bit (2100 symbols of 4 bytes; byte i = fmix32(i) mod 256)
    let big: Vec<u8> = (0..8400).map(|i| phonon_core::hash::fmix32(i) as u8).collect();
    put("fountain_repair_symbol_bits",
        bytes(&(3000..3008).flat_map(|esi| fountain::encode_symbol(&fountain::split_source(&big, 4), 0xBEEF, esi)).collect::<Vec<u8>>()));

    for (profile, mods) in [("narrow", &["bpsk", "qpsk", "16qam"][..]), ("room", &["qpsk"][..]), ("air", &["16qam"][..]),
                            ("air80", &["1024qam"][..]), ("ultra", &["qpsk"][..]), ("ultra-room", &["qpsk"][..]),
                            ("room-move", &["qpsk"][..]), ("room-firm", &["qpsk"][..]), ("ultra-move", &["bpsk"][..])] {
        for md in mods {
            put(&format!("ofdm_{}_{md}", profile.replace('-', "_")), signal(&bare_ofdm(profile, md).modulate_block(&m[..510])));
        }
    }
    // the uneven modem with its default PAPR setting (1024QAM: none)
    let lo64 = ofdm::OfdmModem::by_name("air-1024qam-lo64").unwrap();
    put("ofdm_air_1024qam_lo64", signal(&lo64.modulate_block(&m[..510])));
    // the extreme ones without PAPR reduction, two symbols of each
    for md in ["4096qam", "16384qam"] {
        let mut o = ofdm::OfdmModem::by_name(&format!("extreme-{md}")).unwrap();
        o.papr_db = None;
        put(&format!("ofdm_extreme_{md}"), signal(&o.modulate_block(&m.repeat(5))));
    }

    put("fsk4_block", signal(&signals::fsk_modulate_blocks(&[m[..64].to_vec()], &signals::FskParams::data())));
    put("header_fsk4", signal(&header::modulate(&h, Kind::Robust).unwrap()));
    // the air header: its block (copies + zeros), and that block as BPSK of the old air shape (unturned)
    let air_block = header::repeated_block(&coded, Kind::Air);
    put("header_air_block", bytes(&air_block));
    put("header_air", signal(&bare_ofdm("air80", "bpsk").unturned().modulate_block(&air_block)));
    let ultra_block = header::repeated_block(&coded, Kind::Ultra);
    put("header_ultra_block", bytes(&ultra_block));
    put("header_ultra", signal(&bare_ofdm("ultra-room", "bpsk").unturned().modulate_block(&ultra_block)));
    let short_block = header::repeated_block(&coded, Kind::Short);
    put("header_short_block", bytes(&short_block));
    put("header_short", signal(&bare_ofdm("air80", "bpsk").unturned().modulate_block(&short_block)));
    // the same header in the two-way link of session 0x1234 (header::link_mask)
    put("header_coded_link", bytes(&header::encode(&Header { link: Some(0x1234), ..vector_header() }).unwrap()));
    put("preamble_robust", signal(&signals::preamble(false)));
    put("preamble_fast", signal(&signals::preamble(true)));
    put("start_mark", signal(&signals::start_mark()));
    put("wrapped_file", bytes(&filedata::wrap(&b"hello, world\n".repeat(20), "hello.txt", true, false, false)));

    // codec 3 (PROTOCOL 10.1): a 64x48 picture in 2 strips of 24 rows at quality 60. The
    // stream is the reference encoder's (rav1e through ravif: another encoder version may
    // give other bytes, which is not a format change); the strips' places and the decoded
    // 4:4:4 planes are what a port must reproduce from those bytes.
    let rgb: Vec<u8> = (0..64 * 48).flat_map(|i| {
        let (x, y) = (i % 64, i / 64);
        [(x * 4) as u8, (y * 5) as u8, ((x ^ y) * 4) as u8]
    }).collect();
    let stream = phonon_core::av1_picture::encode(&rgb, 64, 48, 60.0, 2, 1).unwrap();
    put("av1_stream_64x48_2", bytes(&stream));
    let strips = phonon_core::av1_picture::split(&stream, 2).unwrap();
    put("av1_strips_64x48_2", json!(strips.iter().map(|&(a, n)| [a, n]).collect::<Vec<_>>()));
    let planes: Vec<Value> = strips.iter().map(|&(a, n)| {
        let p = phonon_core::av1::decode(&stream[a..a + n], false, 64 * 24).unwrap();
        assert_eq!((p.width, p.height, p.layout), (64, 24, phonon_core::av1::Layout::I444));
        json!({"y": bytes(&p.y), "u": bytes(&p.u), "v": bytes(&p.v)})
    }).collect();
    put("av1_planes_64x48_2", json!(planes));
    // layout 5 (PROTOCOL 10.2): the same picture with a preview. The header of it (layout
    // byte 5, grid = 1 object << 4 | 2 strips), and the preview (object 0): a stream of one
    // strip at ceil(64/4) x ceil(48/4) = 16 x 12 (its strip is 16 x 16: 10.1 pads to 8 rows;
    // the reference encoder's bytes, as above), with its decoded planes.
    let hp = Header { layout: Layout { mode: 5, width: 64, height: 48, cols: 1, rows: 2 },
                      carried: Carried { codec: packet::CODEC_AV1, first: 400, rest: 9_000 }, ..vector_header() };
    put("header_stream_preview", bytes(&header::encode(&hp).unwrap()));
    let pre = phonon_core::av1_picture::encode_preview(&rgb, 64, 48, 400).unwrap();
    put("av1_preview_16x12", bytes(&pre));
    let p = phonon_core::av1::decode(&pre, false, 16 * 16).unwrap();
    assert_eq!((p.width, p.height, p.layout), (16, 16, phonon_core::av1::Layout::I444));
    put("av1_preview_planes_16x12", json!({"y": bytes(&p.y), "u": bytes(&p.u), "v": bytes(&p.v)}));

    // codec 4 (PROTOCOL 10.3): a 61x45 black-and-white picture (x ^ y, every 8 x 8 block of it
    // inverted in turn) in 2 strips of 24 and 21 rows: its pixels row after row (1 = black),
    // its stream, and the same picture as the .jb2 file a sealed one is sent as. The coder
    // has no freedom: an encoder that follows T.88 Annex E gives these bytes.
    let mut bw = phonon_core::jbig2::Bitmap::new(61, 45);
    for (i, p) in bw.px.iter_mut().enumerate() {
        let (x, y) = (i % 61, i / 61);
        *p = (((x ^ y) % 7 == 0) ^ ((x / 8 + y / 8) % 3 == 0)) as u8;
    }
    put("bilevel_pixels_61x45", bytes(&bw.px));
    put("bilevel_stream_61x45_2", bytes(&phonon_core::bilevel_picture::encode(&bw, 2).unwrap()));
    put("bilevel_file_61x45", bytes(&phonon_core::jbig2::to_file(&bw)));

    let mut lam = [0u8; 18];
    for (i, b) in lam.iter_mut().enumerate() {
        *b = 40 + i as u8;
    }
    put("analog_meta_frame", bytes(&analog::meta_coded(&analog::Meta { grey: false, n_sym: 56, keep: 32, lam })));
    // the training values of a 64-symbol body with 1173 data cells: all real parts, symbol
    // after symbol, then all imaginary parts
    let (n_sym, n_data) = (64, 1173);
    let vals: Vec<(f64, f64)> = (0..n_sym).filter(|&s| analog::is_training(s))
        .flat_map(|s| (0..n_data).map(move |c| analog::training_value(s, c)))
        .collect();
    let x: Vec<f64> = vals.iter().map(|v| v.0).chain(vals.iter().map(|v| v.1)).collect();
    put("analog_training", signal(&x));
    let n_syms = [56usize, 72, 120, 168, 250];
    put("analog_blocks", json!({"n_sym": n_syms,
                                "blocks": n_syms.iter().map(|&n| analog::blocks(n)).collect::<Vec<_>>()}));

    let base: Vec<f64> = (0..4800).map(|i| {
        let t = i as f64 / 48000.0;
        0.3 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin() + 0.2 * (2.0 * std::f64::consts::PI * 2500.0 * t).sin()
    }).collect();
    put("ultra_shift_up", signal(&signals::ultra_shift_up(&base)));
    put("pilot_air", signal(&signals::pilot(4800, signals::AIR_PILOT_HZ, signals::PILOT_AMPLITUDE)));

    // live video (PROTOCOL 10.5): block 301 of stream 76, the end of a frame, a key frame and one after it, the rest nothing; the
    // header of piece 299 (from 0), 3 such blocks
    let live = |n: u16, key, len| phonon_core::live::frame_bytes(n, key, 192, 108, 8, 3.4, &vec![n as u8; len]).unwrap();
    let row = [&live(511, false, 90)[60..], &live(512, true, 200), &live(513, false, 40)].concat();
    let block = phonon_core::live::block_bytes(301, 34, &row, 400);
    put("live_block", bytes(&block));
    let hl = Header { first_block: 0, total_blocks: 3, n_blocks: 3, layout: Layout { mode: phonon_core::picture::LAYOUT_LIVE, width: 300, height: 77, cols: 1, rows: 3 },
                      carried: Carried { codec: packet::CODEC_FILE, first: 0, rest: 3 * block.len() as u32 }, ..vector_header() };
    put("header_live", bytes(&header::encode(&hl).unwrap()));

    // the M-FSK modems (PROTOCOL 19, experimental): one block's 127 message bytes (header C
    // of block 14 of a round of the vector header's transmission: last, round 2, part 2 of
    // its description = the width), their frame's tone numbers per SF (u16 big-endian) and
    // the fsk16 block's audio
    let vh = vector_header();
    let desc = mfsk::description(&vh.layout, vh.total_blocks);
    let bh = mfsk::BlockHeader { block_no: 14, last: true, round: 2, part: [desc[4], desc[5]] };
    put("mfsk_description", bytes(&desc));
    let msg = mfsk::build_message(&bh, 1, 0xBEEF, 2, 5000, 300, &m[..mfsk::SYMBOL_BYTES]).unwrap();
    put("mfsk_message", bytes(&msg));
    let long = mfsk::Block::Long;
    // (the ultrasonic names send the same symbols: the audible ones only; the room ones
    // their own block, below; the slow OFDM has no tones: its own vectors at the end)
    for &(name, sf, _) in mfsk::MODEMS.iter().filter(|m| !m.0.starts_with("ultra-") && mfsk::block_of(m.0) == long) {
        let syms = mfsk::frame_symbols(&mfsk::data_symbols(&msg, sf, long).unwrap(), sf, long);
        put(&format!("{name}_symbols"), bytes(&syms.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
    }
    put("fsk16_block", signal(&mfsk::modulate_block(&msg, 4, long).unwrap()));
    // the room block (PROTOCOL 19.7): the same message's frame on each room modem, the
    // room-fsk64 block's audio
    let room = mfsk::Block::Room;
    for &(name, sf, _) in mfsk::MODEMS.iter().filter(|m| mfsk::is_room(m.0) && !m.0.starts_with("ultra-")) {
        let syms = mfsk::frame_symbols(&mfsk::data_symbols(&msg, sf, room).unwrap(), sf, room);
        put(&format!("{name}_symbols"), bytes(&syms.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
    }
    let syms = mfsk::frame_symbols(&mfsk::data_symbols(&msg, 4, room).unwrap(), 4, room);
    put("ultra-room-fsk16_symbols", bytes(&syms.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
    put("room_fsk64_block", signal(&mfsk::modulate_block(&msg, 6, room).unwrap()));
    // the same block as ultra-room-fsk64 sends it: shifted up as 13 says, without the pilot
    put("ultra_room_fsk64_block", signal(&signals::ultra_shift(&mfsk::modulate_block(&msg, 6, room).unwrap(), false)));

    // the short M-FSK block (PROTOCOL 19.5): KOI8-U's upper half as UTF-8 text, a record in
    // each charset (the transmitter's choice: UTF-8 if it fits, else KOI8-U), the KOI8-U
    // record's frame per SF and its fsk16 audio
    let upper: Vec<u8> = (0x80..=0xFFu8).collect();
    put("koi8u_upper", bytes(mfsk::koi8u_decode(&upper).as_bytes()));
    put("mfsk_record_utf8", bytes(&mfsk::build_record("Привіт, 73!").unwrap()));
    let rec = mfsk::build_record("Їжак Ґава є: Phonon").unwrap();
    put("mfsk_record_koi8u", bytes(&rec));
    let short = mfsk::Block::Short;
    for &(name, sf, _) in mfsk::MODEMS.iter().filter(|m| !m.0.starts_with("ultra-") && mfsk::block_of(m.0) == long) {
        let syms = mfsk::frame_symbols(&mfsk::data_symbols(&rec, sf, short).unwrap(), sf, short);
        put(&format!("{name}_short_symbols"), bytes(&syms.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
    }
    put("fsk16_short_block", signal(&mfsk::modulate_block(&rec, 4, short).unwrap()));
    // the ultrasonic variant (PROTOCOL 19.6): the short block shifted up as 13 says, without
    // the pilot, as ultra-fsk64 sends it; and the short room block, as ultra-room-fsk16 does (19.7)
    put("ultra_fsk64_short_block", signal(&signals::ultra_shift(&mfsk::modulate_block(&rec, 6, short).unwrap(), false)));
    put("ultra_room_fsk16_short_block", signal(&signals::ultra_shift(&mfsk::modulate_block(&rec, 4, mfsk::Block::RoomShort).unwrap(), false)));

    // the slow OFDM (PROTOCOL 20): the same long message, without PAPR reduction; the ultrasonic one in the baseband
    put("mfsk_message_link", bytes(&mfsk::sealed(msg.clone(), 0x1234)));
    put("room_qpsk_x3_block", signal(&slow::modulate_block_plain(&msg, 104).unwrap()));
    put("ultra_qpsk_x3_block", signal(&slow::modulate_block_plain(&msg, 114).unwrap()));
    // the two-way link (LINK.md): a frame of each type in session 0x1234, the receipt in both blocks of the air
    let s = 0x1234;
    let mut map = |f: Frame, name: &str| { let r = f.to_bytes(); put(&format!("link_frame_{name}"), bytes(&r)); r };
    map(Frame::Call { session: s, kind: link::KIND_AIR, pause: 1, closes: 2, last: true, from: "Оля".into(), to: "Петро".into() }, "call");
    map(Frame::Rings { session: s, from: "Петро".into() }, "rings");
    map(Frame::Answer { session: s, step: 5, pause: 0, closes: 1, want: true, from: "Петро".into() }, "answer");
    map(Frame::Ask { session: s, id: 0xBEEF, silent: 12 }, "ask");
    let here = link::packet_map(200, |i| !(120..150).contains(&i));
    let receipt = map(Frame::Receipt { session: s, id: 0xBEEF, missing: 37, symbol: 120, step: 5, moves: phonon_core::link::Moves::Slowly, want: true, last: false, more: true, map: here }, "receipt");
    map(Frame::Text { session: s, n: 7, part: 1, last: true, more: false, letters: mfsk::koi8u_encode("як справи?").unwrap() }, "text");
    let texts = [(200u8, "Перше".to_string()), (201, "друге".to_string()), (203, "a third one".to_string())];
    put("link_texts_object", bytes(link::texts_object(&texts).as_bytes()));
    put("room_qpsk_x7_block", signal(&slow::modulate_block_plain(&receipt, 105).unwrap()));
    let hop = mfsk::Block::RoomShort;
    for (sf, name) in [(6, "link_frame_room_symbols"), (4, "link_frame_room16_symbols")] {
        let syms = mfsk::frame_symbols(&mfsk::data_symbols(&receipt, sf, hop).unwrap(), sf, hop);
        put(name, bytes(&syms.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
    }

    // "all of it is here" in half the time: its message, the blocks' symbols, the slow OFDM's audio (5 symbols, 4, 5 by ultrasound)
    let whole = Frame::Receipt { session: s, id: 0xBEEF, missing: 0, symbol: 0, step: 5, moves: phonon_core::link::Moves::Slowly, want: true, last: false, more: false, map: link::NO_MAP };
    let whole = mfsk::receipt_message(whole.receipt().unwrap());
    put("link_receipt", bytes(&whole));
    for (sf, b, name) in [(4, mfsk::Block::Receipt, "link_receipt_symbols"), (4, mfsk::Block::RoomReceipt, "link_receipt_room16_symbols"), (6, mfsk::Block::RoomReceipt, "link_receipt_room_symbols")] {
        let syms = mfsk::frame_symbols(&mfsk::data_symbols(&whole, sf, b).unwrap(), sf, b);
        put(name, bytes(&syms.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>()));
    }
    for (sf, name) in [(106, "link_receipt_qpsk5_block"), (107, "link_receipt_qpsk4_block"), (116, "link_receipt_ultra_qpsk5_block"), (117, "link_receipt_ultra_qpsk4_block")] {
        put(name, signal(&slow::modulate_block_plain(&whole, sf).unwrap()));
    }

    // PROTOCOL 5 "Which": the header kind of every digital modem (the analog and neural
    // ones send the air header by their own rule)
    let names: Vec<String> = header::MODEM_IDS.iter().flatten()
        .filter(|n| !analog::is_analog(n)).map(|n| n.to_string()).collect();
    let kinds: Map<String, Value> = names.into_iter().map(|n| {
        let k = match receiver::header_kind(&n) {
            Kind::Air => "air",
            Kind::Ultra => "ultra",
            Kind::Short => "short",
            Kind::Fast => "fast",
            Kind::Robust => "robust",
        };
        (n, json!(k))
    }).collect();
    put("header_kind", Value::Object(kinds));
    Value::Object(v)
}

/// Where the vectors live (core/phonon-core/tests/vectors.json).
pub fn path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("vectors.json")
}

/// The file's text: as Python's json.dumps(indent=1, sort_keys=True), one newline at the end.
pub fn to_text(v: &Value) -> String {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    serde::Serialize::serialize(v, &mut ser).unwrap();
    String::from_utf8(out).unwrap() + "\n"
}

/// The differences between two vector sets, one line each ("" = the same). The first
/// samples ("head" of a signal) may differ by float noise (< 1e-12): they are hints for a
/// port; the hash is the check.
pub fn differences(want: &Value, got: &Value) -> Vec<String> {
    fn walk(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                    match (x.get(k), y.get(k)) {
                        (Some(p), Some(q)) => walk(&format!("{path}/{k}"), p, q, out),
                        (Some(_), None) => out.push(format!("{path}/{k}: missing")),
                        (None, _) => out.push(format!("{path}/{k}: new")),
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (p, q)) in x.iter().zip(y).enumerate() {
                    walk(&format!("{path}[{i}]"), p, q, out);
                }
            }
            (Value::Number(p), Value::Number(q)) if p.is_f64() || q.is_f64() => {
                let (p, q) = (p.as_f64().unwrap(), q.as_f64().unwrap());
                if (p - q).abs() >= 1e-12 {
                    out.push(format!("{path}: {p} != {q}"));
                }
            }
            _ if a == b => {}
            _ => out.push(format!("{path}: {a} != {b}")),
        }
    }
    let mut out = Vec::new();
    walk("", want, got, &mut out);
    out
}
