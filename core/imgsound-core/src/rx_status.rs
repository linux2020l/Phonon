//! The receiver's lamps and SNR bar for a display (python/imgsound/rx_status.py, DESIGN
//! E21). Not normative: display only. Feed it every receiver event, poll lamps().
//!
//! Lamps: input, pilot, preamble, header, data, picture; each "off" | "ok" | "warn" | "bad".

use crate::rx::Event;

/// SNR (dB, as the block's snr_db) at the decoding threshold with each modulation's
/// default LDPC rate (BPSK / QPSK 1/2, the rest 2/3), measured 2026-11-27.
fn need_default(m: &str) -> Option<f64> {
    Some(match m {
        "bpsk" => -1.5,
        "qpsk" => 1.7,
        "16qam" => 9.2,
        "64qam" => 17.9,
        "256qam" => 24.0,
        "1024qam" => 30.1,
        "4096qam" => 36.0,
        _ => return None,
    })
}

/// Other code rates relative to rate 2/3 (unknown names: 0, as Python's .get(fec, 0.0)).
fn rate_db(fec: &str) -> f64 {
    match fec {
        "ldpc12" => -2.5,
        "ldpc" => 3.5,
        "rs" => 1.0,
        _ => 0.0,
    }
}

pub const DATA_OK: f64 = 0.9;
pub const DATA_WARN: f64 = 0.5;
pub const INPUT_SILENT_DB: f64 = -55.0;
pub const INPUT_CLIP_DB: f64 = -1.0;
pub const INPUT_HOT_DB: f64 = -3.0;

/// The modem name without its custom band.
fn base_name(modem: &str) -> &str {
    modem.split('@').next().unwrap_or(modem)
}

/// modem.base_modulation: "air-16qam" -> "16qam", an uneven modem -> its main one.
pub fn base_modulation(modem: &str) -> &str {
    let base = base_name(modem);
    if let Some((_, m, _, _)) = crate::ofdm::uneven(base) {
        return m;
    }
    match base.split_once('-') {
        Some((_, rest)) if !rest.is_empty() => rest,
        _ => base,
    }
}

/// What the modem + FEC needs to decode; None = no estimate (FSK, analog).
pub fn need_db(modem: &str, fec: &str) -> Option<f64> {
    let m = base_modulation(modem);
    let n = need_default(m)?;
    let default = if m == "bpsk" || m == "qpsk" { "ldpc12" } else { "ldpc23" };
    Some(n + rate_db(fec) - rate_db(default))
}

/// The lamps for the display (RxStatus.lamps).
#[derive(Debug, Clone, PartialEq)]
pub struct Lamps {
    pub input: &'static str,
    pub pilot: &'static str,
    pub preamble: &'static str,
    pub header: &'static str,
    pub data: &'static str,
    pub picture: &'static str,
    pub snr_db: Option<f64>,
    pub need_db: Option<f64>,
    pub modem: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct RxStatus {
    preamble: &'static str,
    header: &'static str,
    data: &'static str,
    picture: &'static str,
    snr_db: Option<f64>,
    need: Option<f64>,
    modem: String,
    block_text: String,
    finished: bool,
}

impl Default for RxStatus {
    fn default() -> Self {
        RxStatus { preamble: "off", header: "off", data: "off", picture: "off", snr_db: None, need: None,
                   modem: String::new(), block_text: String::new(), finished: false }
    }
}

impl RxStatus {
    /// Every receiver event, as it comes.
    pub fn event(&mut self, e: &Event) {
        match e {
            Event::Preamble { header, .. } => {
                let post = header.as_ref().is_some_and(|h| h.postamble);
                if self.finished && post {
                    return; // the END of the transmission just shown (its postamble)
                }
                if self.finished {
                    *self = RxStatus::default(); // the next transmission: start the row again
                }
                self.preamble = "ok";
                if header.is_some() {
                    self.header = "ok";
                } else if self.header != "ok" {
                    self.header = "bad"; // heard the start, could not read its header
                }
            }
            Event::Block { block, ok, n, snr_db, modem, fec } => {
                let share = *ok as f64 / (*n).max(1) as f64;
                self.data = if share >= DATA_OK { "ok" } else if share >= DATA_WARN { "warn" } else { "bad" };
                self.snr_db = *snr_db;
                self.modem = modem.clone();
                self.need = need_db(modem, fec);
                self.block_text = format!("block {block}: {ok}/{} codewords", (*n).max(1));
                if self.picture == "off" {
                    self.picture = "warn";
                }
            }
            Event::Packet { .. } | Event::Partial { .. } | Event::AnalogProgress { .. } => {
                if self.picture == "off" || self.picture == "bad" {
                    self.picture = "warn";
                }
            }
            _ => {}
        }
    }

    /// The "done" event: ok = Some(result.ok), None = no result.
    pub fn done(&mut self, ok: Option<bool>) {
        self.picture = if ok == Some(true) { "ok" } else { "bad" };
        self.finished = true;
    }

    pub fn input_state(peak_db: Option<f64>) -> &'static str {
        match peak_db {
            None => "off",
            Some(p) if p < INPUT_SILENT_DB => "off",
            Some(p) if p >= INPUT_CLIP_DB => "bad",
            Some(p) if p >= INPUT_HOT_DB => "warn",
            _ => "ok",
        }
    }

    pub fn lamps(&self, peak_db: Option<f64>, pilot_locked: bool) -> Lamps {
        Lamps { input: Self::input_state(peak_db), pilot: if pilot_locked { "ok" } else { "off" },
                preamble: self.preamble, header: self.header, data: self.data, picture: self.picture,
                snr_db: self.snr_db, need_db: self.need, modem: self.modem.clone(), text: self.text() }
    }

    /// One line under the bar: SNR, need, margin and the newest block.
    pub fn text(&self) -> String {
        let Some(snr) = self.snr_db else { return self.block_text.clone() };
        let mut s = format!("SNR {snr:.1} dB");
        if let Some(need) = self.need {
            s += &format!(" (needs ~{need:.0} for {}: margin {:+.1})", base_name(&self.modem), snr - need);
        }
        if !self.block_text.is_empty() {
            s += &format!("; {}", self.block_text);
        }
        s
    }
}
