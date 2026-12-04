//! The core against the test vectors of PROTOCOL.md 17 (tests/vectors.json). The vectors
//! are computed by the core itself (tests/common/make_vectors.rs, written to the file by
//! `cargo run --release -p phonon-core --example make_vectors`), so this test says: the
//! on-air format has not changed since the file was written. A failure means it did: if
//! on purpose, rewrite the file and update PROTOCOL.md and DECISIONS.md in the same commit;
//! if not, it is a bug. The independent check of the format against PROTOCOL.md's text is
//! python/tests/test_spec.py.

#[path = "common/make_vectors.rs"]
mod make_vectors;

#[test]
fn the_core_still_gives_the_stored_vectors() {
    let path = make_vectors::path();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
    let diff = make_vectors::differences(&stored, &make_vectors::vectors());
    assert!(diff.is_empty(), "the on-air format changed:\n{}", diff.join("\n"));
}

#[test]
fn every_modem_has_a_header_kind() {
    // (a modem added to header::MODEM_IDS shows up in the vector: it fails above until the
    // file is rewritten, so a new modem cannot slip past PROTOCOL 5 "Which")
    let v = make_vectors::vectors();
    assert!(v["header_kind"].as_object().unwrap().len() > 20);
}
