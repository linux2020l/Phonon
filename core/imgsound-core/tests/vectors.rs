//! The core against the test vectors of PROTOCOL.md 17 (python/tests/vectors.json,
//! computed by RUNNING the Python reference: python/tests/make_vectors.py). The inputs
//! here are the same as there; outputs are compared by length, first bytes and SHA-256.

use imgsound_core::{fountain, interleave, ldpc, ofdm, packet, rs};
use sha2::{Digest, Sha256};

fn vectors() -> serde_json::Value {
    // CARGO_MANIFEST_DIR = core/imgsound-core, set by cargo when it builds the test.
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
