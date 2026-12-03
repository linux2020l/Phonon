//! The core against the test vectors of PROTOCOL.md 17 (python/tests/vectors.json,
//! computed by RUNNING the Python reference: python/tests/make_vectors.py). The inputs
//! here are the same as there; outputs are compared by length, first bytes and SHA-256.

use phonon_core::header::{self, Header, Kind, Layout};
use phonon_core::{analog, filedata, fountain, interleave, ldpc, ofdm, packet, rs, signals};
use sha2::{Digest, Sha256};

fn vectors() -> serde_json::Value {
    // CARGO_MANIFEST_DIR = core/phonon-core, set by cargo when it builds the test.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../python/tests/vectors.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read vectors.json")).unwrap()
}

/// MSG of make_vectors.py: bytes(range(256)) * 4.
fn msg() -> Vec<u8> {
    (0..1024).map(|i| (i % 256) as u8).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn check(name: &str, out: &[u8]) {
    let all = vectors();
    let v = &all[name];
    assert_eq!(out.len() as u64, v["len"].as_u64().unwrap(), "{name}: length");
    assert_eq!(hex(&out[..out.len().min(16)]), v["head"].as_str().unwrap(), "{name}: first bytes");
    assert_eq!(hex(&Sha256::digest(out)), v["sha256"].as_str().unwrap(), "{name}: sha256");
}

#[test]
fn packet_vector() {
    let m = msg();
    check("packet", &packet::build_packet(1, 0xBEEF, 2, 5000, 300, &m[..113]).unwrap());
}

#[test]
fn fountain_repair_symbol_vector() {
    let src = fountain::split_source(&msg(), 113);
    check("fountain_repair_symbol", &fountain::encode_symbol(&src, 0xBEEF, 40));
}

#[test]
fn rs_codeword_vector() {
    check("rs_codeword", &rs::encode(&msg()[..223], 32).unwrap());
}

#[test]
fn interleaved_block_vector() {
    let m = msg();
    let cws: Vec<Vec<u8>> = (0..4).map(|i| rs::encode(&m[i * 223..(i + 1) * 223], 32).unwrap()).collect();
    let refs: Vec<&[u8]> = cws.iter().map(|c| c.as_slice()).collect();
    check("interleaved_block", &interleave::interleave(&refs));
}

#[test]
fn ldpc_vectors() {
    for name in ["ldpc", "ldpc23", "ldpc12"] {
        let k = ldpc::k_of(name).unwrap();
        let c = ldpc::code(k).unwrap();
        check(&format!("ldpc_{name}"), &c.encode(&msg()[..k / 8]).unwrap());
    }
}

/// make_vectors._signal: the samples rounded to 2^-24 as int32 (numpy rounds half to
/// even), hashed; the first 4 values to 1e-9.
fn check_signal(name: &str, x: &[f64]) {
    let all = vectors();
    let v = &all[name];
    assert_eq!(x.len() as u64, v["len"].as_u64().unwrap(), "{name}: length");
    for (i, h) in v["head"].as_array().unwrap().iter().enumerate() {
        assert!((x[i] - h.as_f64().unwrap()).abs() < 1e-9, "{name}: sample {i}");
    }
    let q: Vec<u8> = x.iter()
        .flat_map(|&s| ((s * (1u64 << 24) as f64).round_ties_even() as i32).to_le_bytes())
        .collect();
    assert_eq!(hex(&Sha256::digest(&q)), v["sha256"].as_str().unwrap(), "{name}: sha256");
}

#[test]
fn ofdm_vectors() {
    let m = msg();
    for (name, modem) in [("ofdm_narrow_bpsk", "narrow-bpsk"), ("ofdm_narrow_qpsk", "narrow-qpsk"),
                          ("ofdm_narrow_16qam", "narrow-16qam"), ("ofdm_room_qpsk", "room-qpsk"),
                          ("ofdm_air_16qam", "air-16qam"), ("ofdm_air_1024qam", "air-1024qam"),
                          ("ofdm_ultra_qpsk", "ultra-qpsk")] {
        // the vectors are made WITHOUT PAPR reduction (papr_db None)
        let (p, md) = modem.split_once('-').unwrap();
        let o = ofdm::OfdmModem::new(ofdm::profile(p).unwrap(), ofdm::modulation(md).unwrap(), None, None);
        check_signal(name, &o.modulate_block(&m[..510]));
    }
    // the uneven modem with its default PAPR (1024QAM: none)
    let lo64 = ofdm::OfdmModem::by_name("air-1024qam-lo64").unwrap();
    check_signal("ofdm_air_1024qam_lo64", &lo64.modulate_block(&m[..510]));
}

#[test]
fn signal_vectors() {
    let m = msg();
    check_signal("fsk4_block", &signals::fsk_modulate(&m[..64], &signals::FskParams::data()));
    check_signal("preamble_robust", &signals::preamble(false));
    check_signal("preamble_fast", &signals::preamble(true));
    check_signal("pilot_air", &signals::pilot(4800, signals::AIR_PILOT_HZ, signals::PILOT_AMPLITUDE));
    let base: Vec<f64> = (0..4800).map(|i| {
        let t = i as f64 / 48000.0;
        0.3 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin() + 0.2 * (2.0 * std::f64::consts::PI * 2500.0 * t).sin()
    }).collect();
    check_signal("ultra_shift_up", &signals::ultra_shift_up(&base));
}

/// make_vectors.py's header: Header("air-16qam", "ldpc23", 0, 24, 7, 14, 0xBEEF,
/// Layout(2, 320, 240, 2, 3), 30, postamble=True, round=2)
fn vector_header() -> Header {
    Header { modem: "air-16qam".into(), fec: "ldpc23".into(), rs_parity: 0, depth: 24, n_blocks: 7,
             first_block: 14, image_id: 0xBEEF,
             layout: Layout { mode: 2, width: 320, height: 240, cols: 2, rows: 3 },
             total_blocks: 30, postamble: true, round: 2 }
}

#[test]
fn header_vectors() {
    let h = vector_header();
    let coded = header::encode(&h).unwrap();
    check("header", &coded);
    check_signal("header_fsk4", &header::modulate(&h, Kind::Robust).unwrap());
    check("header_air_block", &header::air_block(&coded));
    // the air header's block as air BPSK WITHOUT PAPR reduction, as the other OFDM vectors
    let m = ofdm::OfdmModem::new(ofdm::profile("air").unwrap(), ofdm::modulation("bpsk").unwrap(), None, None);
    check_signal("header_air", &m.modulate_block(&header::air_block(&coded)));
}

/// PROTOCOL 5 "Which": every modem's header kind as the reference has it.
#[test]
fn header_kind_vector() {
    let all = vectors();
    let kinds = all["header_kind"].as_object().unwrap();
    assert!(kinds.len() > 20, "the vector lists every modem");
    for (name, k) in kinds {
        let want = match k.as_str().unwrap() {
            "air" => Kind::Air,
            "fast" => Kind::Fast,
            _ => Kind::Robust,
        };
        assert_eq!(phonon_core::receiver::header_kind(name), want, "{name}");
    }
}

#[test]
fn wrapped_file_vector() {
    let data = b"hello, world
".repeat(20);
    check("wrapped_file", &filedata::wrap(&data, "hello.txt", true, false, false));
}

#[test]
fn analog_meta_frame_vector() {
    let mut lam = [0u8; 18];
    for (i, b) in lam.iter_mut().enumerate() {
        *b = 40 + i as u8; // tuple(range(40, 58))
    }
    let meta = analog::Meta { grey: false, n_sym: 56, keep: 32, lam };
    check("analog_meta_frame", &analog::meta_coded(&meta));
}

#[test]
fn analog_training_vector() {
    // the training symbols of a 64-symbol body with 1173 data cells: all real parts,
    // symbol after symbol, then all imaginary parts (make_vectors.py)
    let (n_sym, n_data) = (64, 1173);
    let vals: Vec<(f64, f64)> = (0..n_sym).filter(|&s| analog::is_training(s))
        .flat_map(|s| (0..n_data).map(move |c| analog::training_value(s, c)))
        .collect();
    let x: Vec<f64> = vals.iter().map(|v| v.0).chain(vals.iter().map(|v| v.1)).collect();
    check_signal("analog_training", &x);
}

#[test]
fn analog_blocks_vector() {
    let all = vectors();
    let v = &all["analog_blocks"];
    for (n, want) in v["n_sym"].as_array().unwrap().iter().zip(v["blocks"].as_array().unwrap()) {
        let want: Vec<usize> = want.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
        assert_eq!(analog::blocks(n.as_u64().unwrap() as usize), want);
    }
}
