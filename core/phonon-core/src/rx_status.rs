//! The receiver's lamps and SNR bar for a display (python/phonon/rx_status.py, DESIGN
//! E21). Not normative: display only. Feed it every receiver event, poll lamps().
//!
//! Lamps: input, pilot, preamble, header, data, picture; each "off" | "ok" | "warn" | "bad".

use crate::rx::Event;

/// SNR (dB, as the block's snr_db) at the first-pass decoding threshold with each
/// modulation's default LDPC rate (BPSK / QPSK 1/2, the rest 2/3): live room recordings
/// (DESIGN E29, 2026-11-29) where they exist, else AWGN (E21). Same table as rx_status.py.
fn need_default(m: &str) -> Option<f64> {
    Some(match m {
        "bpsk" => -1.5,
        "qpsk" => 1.7,
        "16qam" => 11.0,
        "64qam" => 19.0,
        "256qam" => 21.0,
        "1024qam" => 27.0,
        "4096qam" => 32.5,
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
    /// what is arriving and how far: "720p · 960×720 — packets 68 of 134 needed"
    pub progress: String,
}

/// A file being received: what its first bytes told (filedata::peek).
#[derive(Debug, Clone, PartialEq)]
enum FileSeen { Unknown, Named(String, u32), Sealed }

/// One object's packets so far (distinct ESIs), its K and whether it is solved.
#[derive(Debug, Clone, Default)]
struct ObjSeen { esis: std::collections::BTreeSet<u16>, k: usize, done: bool }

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
    layout: Option<crate::header::Layout>,
    objects: std::collections::BTreeMap<u8, ObjSeen>,
    file: FileSeen,
    image_id: Option<u16>, // the transmission's picture / file (its header)
}

impl Default for RxStatus {
    fn default() -> Self {
        RxStatus { preamble: "off", header: "off", data: "off", picture: "off", snr_db: None, need: None,
                   modem: String::new(), block_text: String::new(), finished: false, layout: None,
                   objects: Default::default(), file: FileSeen::Unknown, image_id: None }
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
                // the next transmission: start the row again. Also when ANOTHER picture starts
                // before the last one ended (no done: cut off, or its end not heard): its
                // lamps must not stay (the author, 2026-11-29)
                let new_id = header.as_ref().map(|h| h.image_id);
                if self.finished || (new_id.is_some() && self.image_id.is_some() && new_id != self.image_id) {
                    *self = RxStatus::default();
                }
                if new_id.is_some() {
                    self.image_id = new_id;
                }
                self.preamble = "ok";
                if let (None, Some(h)) = (&self.layout, header) {
                    self.layout = Some(h.layout);
                }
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
                match e {
                    Event::Packet { obj, esi, k, .. } => {
                        let o = self.objects.entry(*obj).or_default();
                        o.esis.insert(*esi);
                        o.k = *k;
                    }
                    Event::Partial { obj: 0, data, .. }
                        if self.layout.is_some_and(|l| l.mode == crate::picture::LAYOUT_FILE)
                            && self.file == FileSeen::Unknown => {
                        self.file = match crate::filedata::peek(data) {
                            Some((name, size, _)) => FileSeen::Named(name, size),
                            None if crate::crypto::is_sealed(data) => FileSeen::Sealed,
                            None => FileSeen::Unknown,
                        };
                    }
                    _ => {}
                }
            }
            Event::Object { obj, .. } => self.objects.entry(*obj).or_default().done = true,
            Event::Layout(l) => self.layout = Some(*l),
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
                snr_db: self.snr_db, need_db: self.need, modem: self.modem.clone(), text: self.text(),
                progress: self.progress() }
    }

    /// What is arriving and how far (RxStatus.progress): the picture's size as a preset
    /// name ("720p · 960×720") or the file's name and size, then the packets against the
    /// K of the parts seen so far ("packets 68 of 134 needed", "parts 2 of 5"), or
    /// "complete". Empty before the first header.
    pub fn progress(&self) -> String {
        use crate::picture::{size_name, LAYOUT_FILE};
        let Some(l) = self.layout else { return String::new() };
        let mut out = if l.mode == LAYOUT_FILE {
            match &self.file {
                FileSeen::Named(n, size) => format!("{n} · {}", crate::filedata::describe_size(*size as usize)),
                FileSeen::Sealed => "encrypted file".to_string(),
                FileSeen::Unknown => "file".to_string(),
            }
        } else {
            let (w, h) = (l.width as u32, l.height as u32);
            match size_name(w, h) {
                Some(n) => format!("{n} · {w}×{h}"),
                None => format!("{w}×{h} · {:.1} Mpx", (w as f64) * (h as f64) / 1e6),
            }
        };
        if self.objects.is_empty() {
            return out;
        }
        let n_obj = crate::receiver::n_objects(&l);
        let done = self.objects.values().filter(|o| o.done).count();
        if done >= n_obj {
            out += " — complete";
            return out;
        }
        let got: usize = self.objects.values().map(|o| if o.done { o.k } else { o.esis.len().min(o.k) }).sum();
        let need: usize = self.objects.values().map(|o| o.k).sum();
        out += &format!(" — packets {got} of {need} needed");
        if n_obj > 1 {
            out += &format!(", parts {done} of {n_obj}");
        }
        out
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
