//! The core against the test vectors of PROTOCOL.md 17 (python/tests/vectors.json,
//! computed by RUNNING the Python reference: python/tests/make_vectors.py). The inputs
//! here are the same as there; outputs are compared by length, first bytes and SHA-256.

use imgsound_core::{fountain, interleave, ldpc, packet, rs};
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
