//! Write the test vectors of PROTOCOL.md 17 (tests/vectors.json), computed by running the
//! core. Run after a DELIBERATE change of the on-air format, look at what it reports, and
//! commit the file with the change, PROTOCOL.md and DECISIONS.md:
//!
//!     cargo run --release -p phonon-core --example make_vectors
//!
//! It prints which vectors changed (none = the format is as before).

#[path = "../tests/common/make_vectors.rs"]
mod make_vectors;

fn main() {
    let path = make_vectors::path();
    let now = make_vectors::vectors();
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let before: serde_json::Value = serde_json::from_str(&text).expect("the old file is JSON");
            let diff = make_vectors::differences(&before, &now);
            if diff.is_empty() {
                println!("no vector changed");
            } else {
                println!("changed:\n{}", diff.join("\n"));
            }
        }
        Err(_) => println!("no file yet"),
    }
    std::fs::write(&path, make_vectors::to_text(&now)).expect("write the vectors");
    println!("wrote {}", path.display());
}
