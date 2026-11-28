//! The core against the test vectors of PROTOCOL.md 17 (python/tests/vectors.json,
//! computed by RUNNING the Python reference: python/tests/make_vectors.py). The inputs
//! here are the same as there; outputs are compared by length, first bytes and SHA-256.

use imgsound_core::{fountain, packet};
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
