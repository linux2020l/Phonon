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

/// The table's row of a modem (a custom band: its base modem's row).
pub(crate) fn row(modem: &str) -> Option<&'static Value> {
    let base = modem.split('@').next().unwrap_or(modem);
    table()["modems"].get(base)
}

pub fn is_analog(modem: &str) -> bool {
    ic::analog::is_analog(modem)
}

/// The modems to offer, fastest first: (id, label).
pub fn choices() -> Vec<(String, String)> {
    serde_json::from_value(table()["choices"].clone()).unwrap_or_default()
}

/// The modem may be moved to a custom band (the OFDM modems).
pub fn takes_band(modem: &str) -> bool {
    row(modem).is_some_and(|r| r["band"] == true)
}

/// The modem moved to the band lo..hi Hz ("narrow-qpsk@1000-2000"); 0, 0 or a modem that
/// takes no band: the modem itself.
pub fn with_band(modem: &str, lo: i64, hi: i64) -> Result<String> {
    if (lo == 0 && hi == 0) || !takes_band(modem) {
        return Ok(modem.to_string());
    }
    let problem = ic::header::band_problem(lo as u32, hi as u32);
    if !problem.is_empty() {
        return Err(invalid(problem));
    }
    let name = format!("{modem}@{lo}-{hi}");
    ic::segment::RxModem::by_name(&name).ok_or_else(|| invalid(format!("{name}: this band cannot carry the modem")))?;
    Ok(name)
}

/// One line about the modem (SSTV modes included).
pub fn info(modem: &str) -> Result<String> {
    if modem.starts_with("sstv-") {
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

/// "Phonon v0.3.0 · TX-8 · RX-15 · Rust core"
pub fn about() -> String {
    let t = table();
    format!("Phonon v{} · {} · {} · Rust core", t["app_version"].as_str().unwrap_or("?"),
            t["tx_version"].as_str().unwrap_or("?"), t["rx_version"].as_str().unwrap_or("?"))
}

/// "sstv-<key>" -> the SSTV mode.
pub fn sstv_mode(modem: &str) -> Result<&'static ic::sstv::Mode> {
    ic::sstv::get_mode(modem.trim_start_matches("sstv-")).ok_or_else(|| invalid(format!("unknown SSTV mode {modem:?}")))
}

/// The SSTV modes for the modem list: ("sstv-robot-36", "SSTV Robot 36  (37 s, 320x240)"),
/// by family as the table lists them.
pub fn sstv_choices() -> Vec<(String, String)> {
    ic::sstv::modes().iter()
        .map(|m| (format!("sstv-{}", m.key), format!("SSTV {}  ({:.0} s, {}x{})", m.name, m.seconds() + 0.9, m.width, m.height)))
        .collect()
}

/// The picture size an SSTV mode sends: (width, height).
pub fn sstv_size(modem: &str) -> Result<(usize, usize)> {
    let m = sstv_mode(modem)?;
    Ok((m.width, m.height))
}

/// The modem's transmit parameters with its defaults.
pub fn params(modem: &str) -> Result<ic::tx::TxParams> {
    ic::tx::TxParams::new(modem, None, 32, None, None).ok_or_else(|| invalid(format!("unknown modem {modem:?}")))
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
    let p = params("room-16qam").expect("a known modem");
    let raw = Layout { mode: ic::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    let (sig, _) = ic::tx::transmit_objects(&[&payload], &raw, 0, &p, 0, MORE_FRACTION).expect("transmit");
    let r = ic::receiver::receive(&sig, true, false, None).result;
    let ok = r.as_ref().is_ok_and(|r| r.payload() == Some(&payload));
    let t1 = Instant::now();
    let sealed = ic::crypto::seal(b"test", "pw").map(|b| ic::crypto::open(&b, "pw"));
    let cok = matches!(sealed, Ok(Ok(ref v)) if v == b"test");
    format!("Rust core\nloopback {}: {}, {:.1} s of audio in {:.1} s\nencryption (Rust): {}, seal + open {:.2} s (2 key derivations)",
            p.modem, if ok { "OK" } else { "FAILED" }, sig.len() as f64 / FS, (t1 - t0).as_secs_f64(),
            if cok { "OK" } else { "FAILED" }, t1.elapsed().as_secs_f64())
}
