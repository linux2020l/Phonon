//! The modems the shells offer: the table (make_modem_table.py: the apps' texts, the
//! numbers from the core), classic SSTV's modes, rates and limits.

use std::sync::OnceLock;
use std::time::Instant;

use phonon_core as ic;
use ic::header::Layout;
use serde_json::Value;

use crate::{invalid, Result, FS, MORE_FRACTION};

/// The table (embedded; it never changes while the program runs).
pub(crate) fn table() -> &'static Value {
    static T: OnceLock<Value> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(include_str!("table.json")).expect("table.json is valid JSON"))
}

/// The table's row of a modem.
pub(crate) fn row(modem: &str) -> Option<&'static Value> {
    table()["modems"].get(modem)
}

pub fn is_analog(modem: &str) -> bool {
    ic::analog::is_analog(modem)
}

/// A classic SSTV mode ("sstv-pd-120"): no modem of ours, so not in the core's table.
pub fn is_sstv(modem: &str) -> bool {
    modem.starts_with("sstv-")
}

/// What the apps ask of a modem, one JSON object (the core's table, ic::modems, and the lists' own words from table.json):
/// "modems": name -> [kind, place, profile], the link's frames too; "not_offered": left out of the lists; "groups": the modems
/// that are one row with a switch.
pub fn properties() -> Value {
    use ic::modems::{Kind, Place};
    let modems: serde_json::Map<String, Value> = ic::modems::MODEMS.iter().chain(&ic::modems::FRAMES).map(|m| {
        let kind = match m.kind {
            Kind::Fsk4 => "fsk4", Kind::Ofdm => "ofdm", Kind::Mfsk => "mfsk", Kind::Repeated => "repeated",
            Kind::Analog => "analog", Kind::Neural => "neural",
        };
        let place = match m.place { Place::Radio => "radio", Place::Close => "close", Place::Ultra => "ultra" };
        (m.name.to_string(), serde_json::json!([kind, place, m.profile]))
    }).collect();
    serde_json::json!({ "modems": modems, "not_offered": table()["not_offered"], "groups": table()["groups"] })
}

/// The modems to offer, fastest first: (id, label).
pub fn choices() -> Vec<(String, String)> {
    serde_json::from_value(table()["choices"].clone()).unwrap_or_default()
}

/// One line about the modem (SSTV modes included).
pub fn info(modem: &str) -> Result<String> {
    if is_sstv(modem) {
        let m = sstv_mode(modem)?;
        return Ok(format!("Classic SSTV {} ({}): {}x{}, {:.0} s + 0.9 s VIS; {}",
                          m.name, m.family, m.width, m.height, m.seconds(),
                          "analog FM 1500-2300 Hz, read by MMSSTV, QSSTV, slowrx, Robot36. \
                           Not Phonon: no FEC, no packets"));
    }
    row(modem).map(|r| r["info"].as_str().unwrap_or("").to_string()).ok_or_else(|| invalid(format!("unknown modem {modem:?}")))
}

/// The table's text of a modem's field ("description", "info"); "" if none.
pub(crate) fn text(modem: &str, field: &str) -> &'static str {
    row(modem).and_then(|r| r[field].as_str()).unwrap_or("")
}

/// "Phonon v0.6.0 · TX-29 · RX-59 · LINK-1.1 · Rust core"
pub fn about() -> String {
    let t = table();
    format!("Phonon v{} · {} · {} · {} · Rust core", t["app_version"].as_str().unwrap_or("?"),
            t["tx_version"].as_str().unwrap_or("?"), t["rx_version"].as_str().unwrap_or("?"), ic::link::version())
}

/// "sstv-<key>" -> the SSTV mode.
pub fn sstv_mode(modem: &str) -> Result<&'static ic::sstv::Mode> {
    ic::sstv::get_mode(modem.trim_start_matches("sstv-")).ok_or_else(|| invalid(format!("unknown SSTV mode {modem:?}")))
}

/// The SSTV modes for the modem list: ("sstv-robot-36", "SSTV Robot 36  (37 s, 320x240)"),
/// by family as the table lists them.
pub fn sstv_choices() -> Vec<(String, String, String)> {
    // the family third: the apps' SSTV folders (Martin, Scottie, PD, ...)
    ic::sstv::modes().iter()
        .map(|m| (format!("sstv-{}", m.key), format!("SSTV {}  ({:.0} s, {}x{})", m.name, m.seconds() + 0.9, m.width, m.height),
                  m.family.to_string()))
        .collect()
}

/// The picture size an SSTV mode sends: (width, height).
pub fn sstv_size(modem: &str) -> Result<(usize, usize)> {
    let m = sstv_mode(modem)?;
    Ok((m.width, m.height))
}

/// The modem's transmit parameters with its defaults.
pub fn params(modem: &str) -> Result<ic::tx::TxParams> {
    ic::tx::TxParams::new(modem, None, None, None).ok_or_else(|| invalid(format!("unknown modem {modem:?}")))
}

/// The largest one object (picture part) may be with this modem: MAX_K source symbols.
pub fn object_limit(modem: &str) -> Result<usize> {
    Ok(ic::packet::MAX_K * params(modem)?.symbol_size())
}

/// A modem's net data rate (bit/s) with its defaults: the airtime added by 100 kB more of a
/// file (random bytes, no compression), so preambles and headers do not count. Ranks the
/// modems by speed whatever is being sent (the Channel verdict; a small picture's airtime is
/// all overhead and ranks nothing).
pub fn net_rate(modem: &str) -> Result<f64> {
    let p = params(modem)?;
    let time = |n: usize| -> Result<f64> {
        let mut s = 0x2545_F491u32;
        let data: Vec<u8> = (0..n).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; s as u8 }).collect();
        let objects = ic::filedata::encode(&data, "rate.bin", p.symbol_size(), false, false, false,
                                           &ic::filedata::Seal { passphrase: None, signer: None })
            .map_err(|e| format!("{e:?}"))?;
        let l = Layout { mode: ic::picture::LAYOUT_FILE, width: objects.len() as u16, height: 0, cols: 1, rows: 1 };
        let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
        let st = ic::tx_stream::TxStream::new(&refs, &l, ic::packet::CODEC_FILE, &p, 0, MORE_FRACTION)
            .map_err(|e| e.to_string())?;
        Ok(st.total_samples() as f64 / FS)
    };
    let (a, b) = (time(50_000)?, time(150_000)?);
    Ok(100_000.0 * 8.0 / (b - a).max(1e-9))
}

/// Toolchain check: a transmit -> receive loopback and one seal + open.
pub fn self_test() -> String {
    let t0 = Instant::now();
    let payload: Vec<u8> = (0..1024).map(|i| (i % 256) as u8).collect();
    let p = params("air-16qam").expect("a known modem");
    let raw = Layout { mode: ic::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    let (sig, _) = ic::tx::transmit_objects(&[&payload], &raw, ic::packet::CODEC_WEBP, &p, 0, MORE_FRACTION).expect("transmit");
    let r = ic::receiver::receive(&sig, false, None).result;
    let ok = r.as_ref().is_ok_and(|r| r.payload() == Some(&payload));
    let t1 = Instant::now();
    let sealed = ic::crypto::seal(b"test", "pw").map(|b| ic::crypto::open(&b, "pw"));
    let cok = matches!(sealed, Ok(Ok(ref v)) if v == b"test");
    format!("Rust core\nloopback {}: {}, {:.1} s of audio in {:.1} s\nencryption (Rust): {}, seal + open {:.2} s (2 key derivations)",
            p.modem, if ok { "OK" } else { "FAILED" }, sig.len() as f64 / FS, (t1 - t0).as_secs_f64(),
            if cok { "OK" } else { "FAILED" }, t1.elapsed().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lists' words are about modems the core has, and every modem has its words.
    #[test]
    fn the_lists_name_the_cores_modems() {
        let known = |n: &str| ic::modems::MODEMS.iter().any(|m| m.name == n);
        for m in &ic::modems::MODEMS {
            assert!(row(m.name).is_some(), "{}: not in make_modem_table.py", m.name);
        }
        let p = properties();
        let not_offered: Vec<&str> = p["not_offered"].as_array().unwrap().iter().map(|m| m.as_str().unwrap()).collect();
        assert!(!not_offered.is_empty() && not_offered.iter().all(|m| known(m)), "{not_offered:?}");
        let grouped: Vec<&str> = p["groups"].as_array().unwrap().iter().flat_map(|g| g[2].as_array().unwrap())
            .map(|m| m[0].as_str().unwrap()).collect();
        assert!(!grouped.is_empty() && grouped.iter().all(|m| known(m) && !not_offered.contains(m)), "{grouped:?}");
        assert!(grouped.iter().enumerate().all(|(i, m)| !grouped[..i].contains(m)), "a modem in two groups");
        assert_eq!(p["modems"]["room-qpsk-x7"], serde_json::json!(["repeated", "close", "room"]));
    }
}
