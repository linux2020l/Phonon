//! Bytes in the JSON results: base64 text (a picture's parts, a PNG preview). The Rust
//! caller gets the bytes themselves; only the JSON shells see base64.

use std::collections::BTreeMap;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::ser::{SerializeMap, Serializer};

pub fn b64<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&B64.encode(b))
}

/// {obj: base64}, the object numbers as JSON keys ("0", "1", ...)
pub fn b64_map<S: Serializer>(m: &BTreeMap<u8, Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
    let mut out = s.serialize_map(Some(m.len()))?;
    for (o, d) in m {
        out.serialize_entry(&o.to_string(), &B64.encode(d))?;
    }
    out.end()
}

/// {obj: [base64 of the first bytes, the full length]}
pub fn b64_partial<S: Serializer>(m: &BTreeMap<u8, (Vec<u8>, u32)>, s: S) -> Result<S::Ok, S::Error> {
    let mut out = s.serialize_map(Some(m.len()))?;
    for (o, (d, n)) in m {
        out.serialize_entry(&o.to_string(), &(B64.encode(d), n))?;
    }
    out.end()
}

/// EXPERIMENT: {obj: [base64 of the bytes with zeros in the holes, [[start, end], ...],
/// missing symbols, K]}
pub fn b64_damaged<S: Serializer>(m: &BTreeMap<u8, phonon_core::rx::Damaged>, s: S) -> Result<S::Ok, S::Error> {
    let mut out = s.serialize_map(Some(m.len()))?;
    for (o, d) in m {
        out.serialize_entry(&o.to_string(), &(B64.encode(&d.data), &d.missing, d.missing_symbols, d.k))?;
    }
    out.end()
}
