//! The receiver's lamps and SNR bar for a display (DESIGN E21, E29). Not normative: display only. Feed it every receiver event (set_time before each),
//! poll lamps(); done() / stopped() end a transmission.
//!
//! Lamps: input, pilot, preamble, header, data, picture; each "off" | "ok" | "warn" | "bad".

use crate::rx::Event;

/// SNR (dB, as the block's snr_db) at the first-pass decoding threshold with each
/// modulation's default LDPC rate (BPSK / QPSK 1/2, the rest 2/3): live room recordings
/// (DESIGN E29, 2026-11-29) where they exist, else AWGN (E21).
fn need_default(m: &str) -> Option<f64> {
    Some(match m {
        "bpsk" => -1.5,
        "qpsk" => 1.7,
        "16qam" => 11.0,
        "64qam" => 19.0,
        "256qam" => 21.0,
        "1024qam" => 27.0,
        "4096qam" => 32.5,
        "16384qam" => 38.0,
        _ => return None,
    })
}

/// Other code rates relative to rate 2/3 (an unknown name: 0).
fn rate_db(fec: &str) -> f64 {
    match fec {
        "ldpc12" | "ldpc12-reg" => -2.5,
        "ldpc" | "ldpc-reg" => 3.5,
        _ => 0.0,
    }
}

pub const DATA_OK: f64 = 0.9;
pub const DATA_WARN: f64 = 0.5;
pub const INPUT_SILENT_DB: f64 = -55.0;
pub const INPUT_CLIP_DB: f64 = -1.0;
pub const INPUT_HOT_DB: f64 = -3.0;

/// modem.base_modulation: "air-16qam" -> "16qam", an uneven modem -> its main one.
pub fn base_modulation(modem: &str) -> &str {
    let base = modem;
    if let Some((_, m, _)) = crate::ofdm::uneven(base) {
        return m;
    }
    match crate::ofdm::split_name(base) {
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

/// The same for the SNR shown (ofdm_rx::Constellation::snr_db): the even channel's, where half the codewords decode (run
/// 67: at 0.55, 0.705 and 0.905 of information per bit for the rates 1/2, 2/3 and 7/8). [`need_db`] stays with the block's
/// own snr_db, which the link's steps and the probe were measured with.
pub fn shown_need_db(modem: &str, fec: &str) -> Option<f64> {
    let (half, two_thirds, seven_eighths) = match base_modulation(modem) {
        "bpsk" => (-2.2, -0.2, 2.9),
        "qpsk" => (0.8, 2.8, 5.9),
        "16qam" => (6.1, 8.6, 12.3),
        "64qam" => (10.5, 13.5, 17.9),
        "256qam" => (14.5, 18.2, 23.4),
        "1024qam" => (18.3, 22.8, 28.8),
        "4096qam" => (22.0, 27.3, 34.2),
        "16384qam" => (25.5, 31.8, 39.7), // (computed the same way, not measured)
        _ => return None,
    };
    Some(match fec {
        "ldpc12" | "ldpc12-reg" => half,
        "ldpc" | "ldpc-reg" => seven_eighths,
        _ => two_thirds,
    })
}

/// After a transmission ends, its lamps keep their colour this long (seconds of audio) ...
pub const HOLD_S: f64 = 5.0;
/// ... then show it pale until this age, then go out: the display shows what happens NOW,
/// an old result only fading (the author, 2026-12-02).
pub const FADE_S: f64 = 20.0;
/// An M-FSK hint (Event::Hint) shows until its block's end and this much more: the block
/// decodes up to ~2.5 s after its end (its audio, 2 symbols scored after its start, the ~2 s
/// noise reference, mfsk::Detector); nothing by then = it was nothing.
pub const HINT_SLACK_S: f64 = 4.0;

/// What a lamp shows `age` seconds after its end (None: not ended): (state, pale).
pub fn faded(state: &'static str, age: Option<f64>) -> (&'static str, bool) {
    faded_after(state, age, HOLD_S)
}

/// The same with its own hold: the input and pilot lamps show what is heard NOW, so
/// they go pale at once when it stops (hold 0; the author, 2026-12-02).
pub fn faded_after(state: &'static str, age: Option<f64>, hold: f64) -> (&'static str, bool) {
    match age {
        None => (state, false),
        Some(a) if a < hold => (state, false),
        Some(a) if a < FADE_S => (state, state != "off"),
        Some(_) => ("off", false),
    }
}

/// The transmission carries a Doppler pilot: the air and extreme modems have it in their carrier
/// notch (room has the notch, left empty: ofdm.rs), the ultra OFDM modems always, no M-FSK modem
/// (tx_stream; PROTOCOL 19.6). Without one the display joins the pilot lamp to the input lamp while
/// such a transmission is received (the author, 2026-12-02).
pub fn has_pilot(modem: &str) -> bool {
    let b = modem;
    if crate::slow::is_slow(b) { return b.starts_with("ultra-"); }
    // (among a room's echoes it leads the receiver astray, DECISIONS B36: the modems for movement have none)
    if b.starts_with("ultra-move-") { return false; }
    !crate::mfsk::is_mfsk(b) && (b.starts_with("air-") || b.starts_with("ultra-") || crate::ofdm::is_extreme(b))
}

/// ok / warn / bad by the share of decoded codewords.
fn share_state(share: f64) -> &'static str {
    if share >= DATA_OK { "ok" } else if share >= DATA_WARN { "warn" } else { "bad" }
}

/// The lamps for the display (RxStatus.lamps).
#[derive(Debug, Clone, PartialEq)]
pub struct Lamps {
    pub input: &'static str,
    pub pilot: &'static str,
    pub preamble: &'static str,
    pub header: &'static str,
    pub data: &'static str,
    /// the last lamp (its name: `content`)
    pub picture: &'static str,
    /// what the last lamp stands for: picture | file | text | voice | encrypted
    pub content: &'static str,
    /// the lamps showing an ended transmission's result pale (HOLD_S .. FADE_S after it)
    pub pale: Vec<&'static str>,
    /// a transmission without a pilot is being received: the pilot lamp joins the input lamp
    pub pilot_merged: bool,
    pub snr_db: Option<f64>,
    pub need_db: Option<f64>,
    pub modem: String,
    pub text: String,
    /// what is arriving and how far: "720p · 960×720 — packets 68 of 134 needed"
    pub progress: String,
    /// how much of the last lamp's content has arrived, 0..1 in steps of 1/50 (its lamp
    /// fills as packets come; the author, 2026-12-14); 1 when complete
    pub picture_share: f64,
    /// an M-FSK block's start seen early (Event::Hint), nothing decoded yet: its modem and
    /// the seconds until its block ends ("fsk256 · block in 26 s")
    pub hint: Option<(String, f64)>,
    /// an M-FSK transmission being received: its last block heard (1-based), of how many,
    /// and the seconds left until its last block ends ("block 3 of 12 · ~4:10 left"). How
    /// many = 0: not known yet (it is in every fourth block's header part, PROTOCOL 19.3:
    /// a transmission of up to 3 blocks never tells it), and the seconds mean nothing
    pub blocks: Option<(u32, u32, f64)>,
}

/// A file being received: what its first bytes told (filedata::peek_flags).
#[derive(Debug, Clone, PartialEq)]
enum FileSeen { Unknown, Named(String, u32, u8), Sealed }

/// One object's packets so far (distinct ESIs), its K and whether it is solved.
#[derive(Debug, Clone, Default)]
struct ObjSeen { esis: std::collections::BTreeSet<u16>, k: usize, done: bool }

/// One lamp of a transmission: its state and, once that transmission has ended (or the
/// lamp showed something that ended at once, a stray preamble), when (audio seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lamp { state: &'static str, ended: Option<f64> }

impl Lamp {
    const OFF: Lamp = Lamp { state: "off", ended: None };

    fn on(state: &'static str) -> Lamp {
        Lamp { state, ended: None }
    }

    fn shown(&self, now: f64) -> (&'static str, bool) {
        faded(self.state, self.ended.map(|t| now - t))
    }

    /// Pale as soon as it ended (the input and pilot lamps).
    fn shown_now(&self, now: f64) -> (&'static str, bool) {
        faded_after(self.state, self.ended.map(|t| now - t), 0.0)
    }
}

/// The receiver's display state. Lamps input and pilot show the input NOW; preamble,
/// header, data and the last lamp show one transmission, from its first readable header
/// to its end ("done", or the receiver stopping without one: cut off), then its result
/// for HOLD_S, pale until FADE_S, then nothing. Time is the audio's (set_time), so a
/// recording opened from a file keeps its end state on the screen.
#[derive(Debug, Clone)]
pub struct RxStatus {
    /// what the input heard last (input level, pilot lock): when it goes quiet it holds,
    /// pales and goes out like the transmission's lamps (the author, 2026-12-02)
    input: Lamp,
    pilot: Lamp,
    preamble: Lamp,
    header: Lamp,
    data: Lamp,
    picture: Lamp,
    /// a transmission is being received (a readable header came) and has not ended
    active: bool,
    /// its modem, from the header (the pilot lamp)
    tx_modem: String,
    /// when it ended (done or cut off): a transmission without a pilot keeps the pilot lamp
    /// merged until its lamps are out (FADE_S), not only while it runs (the author, 2026-12-02)
    tx_ended: Option<f64>,
    /// audio seconds so far
    now: f64,
    /// every block's (ok, n) of this transmission, newest result per block: the data lamp
    /// of a transmission cut off without a "done"
    blocks: std::collections::BTreeMap<i64, (usize, usize)>,
    snr_db: Option<f64>,
    need: Option<f64>,
    modem: String,
    block_text: String,
    finished: bool,
    layout: Option<crate::header::Layout>,
    objects: std::collections::BTreeMap<u8, ObjSeen>,
    file: FileSeen,
    image_id: Option<u16>, // the transmission's picture / file (its header)
    /// an M-FSK hint while nothing is received: (modem, when its block ends, audio s)
    hint: Option<(String, f64)>,
    /// an M-FSK transmission: (last block heard, 1-based; of how many; when its last block
    /// ends, audio s)
    mfsk_blocks: Option<(u32, u32, f64)>,
}

impl Default for RxStatus {
    fn default() -> Self {
        RxStatus { input: Lamp::OFF, pilot: Lamp::OFF, preamble: Lamp::OFF, header: Lamp::OFF, data: Lamp::OFF, picture: Lamp::OFF, active: false,
                   tx_modem: String::new(), tx_ended: None, now: 0.0, blocks: Default::default(), snr_db: None, need: None,
                   modem: String::new(), block_text: String::new(), finished: false, layout: None,
                   objects: Default::default(), file: FileSeen::Unknown, image_id: None, hint: None, mfsk_blocks: None }
    }
}

impl RxStatus {
    /// The audio time now (seconds since the receiver started): before each event and poll.
    pub fn set_time(&mut self, now_s: f64) {
        self.now = now_s;
    }

    /// A transmission is being received (a readable header, no end yet).
    pub fn active(&self) -> bool {
        self.active
    }

    /// Every receiver event, as it comes.
    pub fn event(&mut self, e: &Event) {
        match e {
            Event::Preamble { header, .. } => match header {
                Some(h) => {
                    // the END of the transmission just shown (its postamble), or the rest of
                    // it: a long one's later segments (fountain repair) after its picture
                    // completed early. The receiver skips them (Event::Repeat); starting the
                    // row again here showed data off and, with nothing received, a red
                    // picture for a complete one (the author live 2026-12-14, 1080p
                    // narrow-16qam: complete after 3 of 4 segments)
                    if self.finished && (h.postamble || self.image_id == Some(h.image_id)) {
                        return;
                    }
                    // the next transmission: start the row again. Also when ANOTHER picture
                    // starts before the last one ended (cut off, or its end not heard): its
                    // lamps must not stay (the author, 2026-11-29)
                    if !self.active || self.image_id.is_some_and(|id| id != h.image_id) {
                        *self = RxStatus { now: self.now, input: self.input, pilot: self.pilot, ..RxStatus::default() };
                    }
                    self.active = true;
                    self.hint = None;
                    self.image_id = Some(h.image_id);
                    // M-FSK: one block a header, the next ones back to back (PROTOCOL 19)
                    if let Some(sf) = crate::mfsk::sf_of(&h.modem).filter(|_| !h.postamble) {
                        let b = crate::mfsk::block_of(&h.modem);
                        let secs = crate::mfsk::block_samples(sf, b) as f64 / crate::mfsk::SR;
                        let left = (h.total_blocks as f64 - h.first_block as f64 - 1.0).max(0.0) * secs;
                        self.mfsk_blocks = Some((h.first_block as u32 + 1, h.total_blocks as u32, self.now + left));
                    }
                    self.tx_modem = h.modem.clone();
                    self.preamble = Lamp::on("ok");
                    self.header = Lamp::on("ok");
                    if self.layout.is_none() {
                        self.layout = Some(h.layout);
                    }
                }
                None if self.active => {
                    // a segment of this transmission whose header could not be read
                    self.preamble = Lamp::on("ok");
                    if self.header.state != "ok" {
                        self.header = Lamp::on("bad");
                    }
                }
                None => {
                    // a start without a readable header while nothing is received (noise, an
                    // echo, a sender too new): shown and faded on its own; the last result
                    // stays on the other lamps (the author, 2026-12-02)
                    self.preamble = Lamp { state: "warn", ended: Some(self.now) };
                    self.header = Lamp { state: "bad", ended: Some(self.now) };
                }
            },
            Event::Block { block, ok, n, snr_db, modem, fec, view, .. } => {
                if !self.active {
                    return;
                }
                let n = (*n).max(1);
                self.data = Lamp::on(share_state(*ok as f64 / n as f64));
                self.blocks.insert(*block, (*ok, n));
                // (the shown SNR and its own need; an M-FSK block has only the measured one)
                self.snr_db = view.snr_db.or(*snr_db);
                self.modem = modem.clone();
                self.need = view.snr_db.and_then(|_| shown_need_db(modem, fec));
                self.block_text = format!("block {block}: {ok}/{n} codewords");
            }
            Event::Packet { .. } | Event::Partial { .. } | Event::AnalogProgress { .. } | Event::Object { .. } => {
                // the last lamp lights with the first PACKET, not with the first block: a
                // block of failed codewords brought nothing (the author, 2026-12-02)
                if self.active && self.picture.state == "off" {
                    self.picture = Lamp::on("warn");
                }
                if let Event::Packet { obj, esi, k, .. } = e {
                    let o = self.objects.entry(*obj).or_default();
                    o.esis.insert(*esi);
                    o.k = *k;
                }
                // a file's name and kind from its first bytes: a partly received first
                // object, or the whole one (a short message decodes at once, no partial)
                if let Event::Partial { obj: 0, data, .. } | Event::Object { obj: 0, data } = e {
                    if self.layout.is_some_and(|l| l.mode == crate::picture::LAYOUT_FILE) && self.file == FileSeen::Unknown {
                        self.file = match crate::filedata::peek_flags(data) {
                            Some((name, size, flags)) => FileSeen::Named(name, size, flags),
                            None if crate::crypto::is_sealed(data) => FileSeen::Sealed,
                            None => FileSeen::Unknown,
                        };
                    }
                }
                if let Event::Object { obj, .. } = e {
                    self.objects.entry(*obj).or_default().done = true;
                }
            }
            // what is kept of these objects, in place of what was counted: at the start what
            // earlier transmissions left, later one object whose packets are now another set
            // (another FEC: other packet numbers, another K; crate::whole)
            Event::Memory { note, .. } => for &(obj, k) in &note.k {
                let esis = note.known.iter().filter(|(o, _)| *o == obj).map(|&(_, esi)| esi).collect();
                self.objects.insert(obj, ObjSeen { esis, k, done: false });
            },
            Event::Layout(l) => self.layout = Some(*l),
            // a start seen, nothing readable yet: the preamble lamp amber until its block
            // decodes (a header: green) or its time is over (lamps(): fades)
            Event::Hint { modem, end, .. } if !self.active => {
                self.hint = Some((modem.clone(), *end as f64 / crate::mfsk::SR));
                self.preamble = Lamp::on("warn");
            }
            _ => {}
        }
    }

    /// The "done" event: ok = Some(result.ok), None = no result; share = the decoded part
    /// of the transmission's codewords (None: from the blocks seen). Ends the transmission.
    pub fn done(&mut self, ok: Option<bool>, share: Option<f64>) {
        let t = Some(self.now);
        self.picture = Lamp { state: if ok == Some(true) { "ok" } else { "bad" }, ended: t };
        let share = share.or_else(|| {
            let (ok, n) = self.blocks.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            (n > 0).then(|| ok as f64 / n as f64)
        });
        self.data = match share {
            Some(s) => Lamp { state: share_state(s), ended: t },
            None => Lamp { ended: t, ..self.data },
        };
        self.preamble.ended = t;
        self.header.ended = t;
        self.finished = true;
        self.active = false;
        self.tx_ended = t;
    }

    /// The receiver stopped receiving and no "done" came: the transmission was cut off.
    pub fn stopped(&mut self) {
        if self.active {
            self.done(None, None);
        }
    }

    /// What the last lamp stands for (Lamps.content): what the last transmission carried,
    /// also after its lamps went out, until a new one says otherwise (the author,
    /// 2026-12-02); "picture" before any.
    pub fn content(&self) -> &'static str {
        use crate::filedata::{FLAG_IMAGE, FLAG_TEXT, FLAG_VOICE};
        match self.layout {
            Some(l) if l.mode == crate::picture::LAYOUT_FILE => match &self.file {
                FileSeen::Named(_, _, f) if f & FLAG_TEXT != 0 => "text",
                FileSeen::Named(_, _, f) if f & FLAG_VOICE != 0 => "voice",
                FileSeen::Named(_, _, f) if f & FLAG_IMAGE != 0 => "picture",
                FileSeen::Sealed => "encrypted",
                _ => "file",
            },
            _ => "picture",
        }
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

    /// What the input hears now: a lamp that was lit and goes out starts its fade.
    fn hear(&mut self, peak_db: Option<f64>, pilot_locked: bool) {
        let now = self.now;
        let follow = |l: &mut Lamp, live: &'static str| {
            if live != "off" {
                *l = Lamp::on(live);
            } else if l.state != "off" && l.ended.is_none() {
                l.ended = Some(now);
            }
        };
        // a transmission being received IS heard, however quiet (the author, 2026-12-05: the
        // input lamp went out under the lit ones); None: not listening, a file
        let quiet = self.active && peak_db.is_some() && Self::input_state(peak_db) == "off";
        follow(&mut self.input, if quiet { "ok" } else { Self::input_state(peak_db) });
        follow(&mut self.pilot, if pilot_locked { "ok" } else { "off" });
    }

    /// The lamps now (the input's level and the pilot's lock as the receiver has them).
    pub fn lamps(&mut self, peak_db: Option<f64>, pilot_locked: bool) -> Lamps {
        self.hear(peak_db, pilot_locked);
        // a hint whose block did not decode in time: it was nothing (its lamp fades)
        if self.hint.as_ref().is_some_and(|h| self.now > h.1 + HINT_SLACK_S) {
            self.hint = None;
            self.preamble = Lamp { state: "warn", ended: Some(self.now) };
        }
        let pilot_merged = !self.tx_modem.is_empty() && !has_pilot(&self.tx_modem)
            && (self.active || self.tx_ended.is_some_and(|t| self.now - t < FADE_S));
        let mut pale = vec![];
        let mut show = |name: &'static str, l: &Lamp, hold: bool| {
            let (s, p) = if hold { l.shown(self.now) } else { l.shown_now(self.now) };
            if p {
                pale.push(name);
            }
            s
        };
        let input = show("input", &self.input, false);
        // (a tracker may hold on to a click of a sound without a pilot: such a lamp says nothing)
        let pilot = if pilot_merged { "off" } else { show("pilot", &self.pilot, false) };
        let preamble = show("preamble", &self.preamble, true);
        let header = show("header", &self.header, true);
        let data = show("data", &self.data, true);
        let picture = show("picture", &self.picture, true);
        Lamps { input, pilot,
                preamble, header, data, picture, content: self.content(), pale,
                pilot_merged,
                snr_db: self.snr_db, need_db: self.need, modem: self.modem.clone(), text: self.text(),
                progress: self.progress(), picture_share: self.share(),
                hint: self.hint.as_ref().map(|(m, end)| (m.clone(), (end - self.now).max(0.0))),
                blocks: self.mfsk_blocks.filter(|_| self.active).map(|(b, n, end)| (b, n, (end - self.now).max(0.0))) }
    }

    /// The share of the content received (Lamps.picture_share): packets of the parts seen
    /// (each counted up to its K) over the K of all parts, a part not seen yet counted with
    /// the seen parts' mean K. Rounded down to 1/50, so the lamp strip is drawn again at
    /// most 50 times per picture (it is skipped while nothing it shows changes).
    fn share(&self) -> f64 {
        if self.picture.state == "ok" {
            return 1.0;
        }
        let Some(l) = self.layout else { return 0.0 };
        if self.objects.is_empty() {
            return 0.0;
        }
        let got: usize = self.objects.values().map(|o| if o.done { o.k } else { o.esis.len().min(o.k) }).sum();
        let need: usize = self.objects.values().map(|o| o.k).sum();
        let unseen = crate::receiver::n_objects(&l).saturating_sub(self.objects.len());
        let need = need as f64 + unseen as f64 * need as f64 / self.objects.len() as f64;
        if need <= 0.0 {
            return 0.0;
        }
        ((got as f64 / need).min(1.0) * 50.0).floor() / 50.0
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
                FileSeen::Named(n, size, _) => format!("{n} · {}", crate::filedata::describe_size(*size as usize)),
                FileSeen::Sealed => "encrypted file".to_string(),
                FileSeen::Unknown => "file".to_string(),
            }
        } else if crate::receiver::is_live(&l) {
            return "live video".to_string();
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
            s += &format!(" (needs ~{need:.0} for {}: margin {:+.1})", self.modem, snr - need);
        }
        if !self.block_text.is_empty() {
            s += &format!("; {}", self.block_text);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::{Header, Layout};

    fn header(modem: &str, image_id: u16, mode: u8, postamble: bool) -> Header {
        Header { link: None, modem: modem.into(), fec: "ldpc23".into(), depth: 1, n_blocks: 1, first_block: 0,
                 image_id, layout: Layout { mode, width: 960, height: 720, cols: 1, rows: 1 },
                 total_blocks: 1, postamble, round: 0, rv: 0, carried: Default::default() }
    }

    fn preamble(h: Option<Header>) -> Event {
        Event::Preamble { start: 0, score: 1.0, freq_offset_hz: 0.0, header: h, newer: None, fast_header: None }
    }

    fn block(b: i64, ok: usize, n: usize) -> Event {
        Event::Block { block: b, ok, n, snr_db: Some(20.0), turns: None, modem: "air-16qam".into(), fec: "ldpc23".into(),
                       view: Default::default() }
    }

    fn packet() -> Event {
        Event::Packet { obj: 0, esi: 0, k: 4, block: 0, codec: 1, margin: Some(0) }
    }

    /// (preamble, header, data, picture) and the pale ones at time t
    fn at(s: &mut RxStatus, t: f64) -> (Vec<&'static str>, Vec<&'static str>) {
        s.set_time(t);
        let l = s.lamps(None, false);
        (vec![l.preamble, l.header, l.data, l.picture], l.pale)
    }

    fn hint(modem: &str, end_s: f64) -> Event {
        Event::Hint { modem: modem.into(), start: 0, end: (end_s * crate::mfsk::SR) as i64, freq_offset_hz: 0.0, score: 9.0 }
    }

    /// An M-FSK hint (DESIGN E72): the preamble lamp amber and "block in N s" counting down
    /// to its block's end; a header ends it (then the block count and the time left); with
    /// nothing decoded it goes HINT_SLACK_S after the block's end, its lamp fading.
    #[test]
    fn an_mfsk_hint_then_its_blocks() {
        let mut s = RxStatus::default();
        s.set_time(10.0);
        s.event(&hint("fsk256", 46.0));
        s.set_time(20.0);
        let l = s.lamps(None, false);
        assert_eq!((l.preamble, l.hint.clone()), ("warn", Some(("fsk256".to_string(), 26.0))));
        // its block decodes: block 1 of 3, two fsk256 long blocks (36.2 s each) left
        s.set_time(47.0);
        let mut h = header("fsk256", 9, 1, false);
        h.total_blocks = 3;
        s.event(&preamble(Some(h.clone())));
        let l = s.lamps(None, false);
        let secs = crate::mfsk::block_samples(8, crate::mfsk::Block::Long) as f64 / crate::mfsk::SR;
        assert_eq!((l.preamble, l.hint), ("ok", None));
        let b = l.blocks.unwrap();
        assert!(b.0 == 1 && b.1 == 3 && (b.2 - 2.0 * secs).abs() < 1e-6, "{b:?}");
        h.first_block = 1;
        s.set_time(47.0 + secs);
        s.event(&preamble(Some(h)));
        let b = s.lamps(None, false).blocks.unwrap();
        assert!(b.0 == 2 && b.1 == 3 && (b.2 - secs).abs() < 1e-6, "{b:?}");
        // the count not heard yet: the block's number alone (0 = of how many, unknown)
        let mut s2 = RxStatus::default();
        let mut h2 = header("fsk64", 10, 1, false);
        (h2.first_block, h2.total_blocks) = (1, 0);
        s2.event(&preamble(Some(h2)));
        assert_eq!(s2.lamps(None, false).blocks.map(|b| (b.0, b.1)), Some((2, 0)));
        // done: no block count
        s.done(Some(true), Some(1.0));
        assert_eq!(s.lamps(None, false).blocks, None);

        // a hint with nothing after it
        let mut s = RxStatus::default();
        s.set_time(1.0);
        s.event(&hint("fsk64", 13.0));
        s.set_time(13.0 + HINT_SLACK_S - 0.1);
        assert!(s.lamps(None, false).hint.is_some());
        s.set_time(13.0 + HINT_SLACK_S + 0.1);
        let l = s.lamps(None, false);
        assert_eq!((l.hint, l.preamble), (None, "warn"));
        s.set_time(13.0 + HINT_SLACK_S + FADE_S + 1.0);
        assert_eq!(s.lamps(None, false).preamble, "off");
        // a transmission being received: a hint (another band) changes nothing
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 7, 1, false))));
        s.event(&hint("fsk16", 5.0));
        assert_eq!(s.lamps(None, false).hint, None);
    }

    #[test]
    fn result_holds_then_pales_then_goes_out() {
        let mut s = RxStatus::default();
        s.set_time(1.0);
        s.event(&preamble(Some(header("air-16qam", 7, 1, false))));
        s.event(&block(0, 10, 10));
        s.event(&packet());
        s.set_time(10.0);
        s.done(Some(true), Some(1.0));
        assert_eq!(at(&mut s, 14.9), (vec!["ok", "ok", "ok", "ok"], vec![]));
        assert_eq!(at(&mut s, 16.0).1, vec!["preamble", "header", "data", "picture"]);
        assert_eq!(at(&mut s, 16.0).0, vec!["ok", "ok", "ok", "ok"]);
        assert_eq!(at(&mut s, 30.1), (vec!["off", "off", "off", "off"], vec![]));
        // its postamble after the end changes nothing
        s.set_time(10.5);
        s.event(&preamble(Some(header("air-16qam", 7, 1, true))));
        assert!(!s.active());
    }

    #[test]
    fn input_and_pilot_fade_like_the_others() {
        let mut s = RxStatus::default();
        s.set_time(1.0);
        let l = s.lamps(Some(-20.0), true);
        assert_eq!((l.input, l.pilot), ("ok", "ok"));
        s.set_time(2.0);
        let l = s.lamps(Some(-80.0), false); // quiet: pale at once, no hold
        assert_eq!((l.input, l.pilot), ("ok", "ok"));
        assert_eq!(l.pale, vec!["input", "pilot"]);
        s.set_time(20.5);
        let l = s.lamps(Some(-80.0), false);
        assert_eq!((l.input, l.pilot), ("ok", "ok"));
        assert_eq!(l.pale, vec!["input", "pilot"]);
        s.set_time(22.5);
        let l = s.lamps(Some(-80.0), false);
        assert_eq!((l.input, l.pilot), ("off", "off"));
        // a quiet transmission being received keeps the input lamp lit; at its end it pales
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        let l = s.lamps(Some(-80.0), false);
        assert_eq!((l.input, l.pilot, l.pale), ("ok", "off", vec![]));
        s.done(Some(true), Some(1.0));
        s.set_time(23.0);
        assert_eq!(s.lamps(Some(-80.0), false).pale, vec!["input"]);
        // heard again: lit at once; clipping shows as it is
        let l = s.lamps(Some(-0.5), false);
        assert_eq!(l.input, "bad");
    }

    #[test]
    fn last_lamp_waits_for_a_packet_not_a_block() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        s.event(&block(0, 0, 12));
        assert_eq!(at(&mut s, 0.0).0, vec!["ok", "ok", "bad", "off"]);
        s.event(&packet());
        assert_eq!(at(&mut s, 0.0).0[3], "warn");
    }

    #[test]
    fn cut_off_transmission_ends_red() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        s.event(&block(0, 12, 12));
        s.event(&block(1, 2, 12));
        s.event(&packet());
        s.set_time(8.0);
        s.stopped();
        // data: the whole transmission's share (14 / 24 = warn), not the last block's
        assert_eq!(at(&mut s, 9.0).0, vec!["ok", "ok", "warn", "bad"]);
        assert_eq!(at(&mut s, 29.0).0, vec!["off", "off", "off", "off"]);
    }

    #[test]
    fn stray_preamble_does_not_wipe_the_result() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        s.event(&packet());
        s.set_time(10.0);
        s.done(Some(true), Some(1.0));
        s.set_time(11.0);
        s.event(&preamble(None));
        assert_eq!(at(&mut s, 11.0).0, vec!["warn", "bad", "ok", "ok"]);
        // each fades on its own clock
        assert_eq!(at(&mut s, 15.5).1, vec!["data", "picture"]);
        assert_eq!(at(&mut s, 30.5).0, vec!["warn", "bad", "off", "off"]);
        assert_eq!(at(&mut s, 31.5).0, vec!["off", "off", "off", "off"]);
    }

    /// A long transmission whose picture completes before its last segment: that segment's
    /// header (same picture, not a postamble) keeps the result; a cut-off check after it
    /// (the receiver skips the segment, so nothing is being received) changes nothing.
    #[test]
    fn the_rest_of_a_complete_picture_keeps_its_result() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("narrow-16qam", 9, 1, false))));
        s.event(&block(0, 8, 8));
        s.event(&packet());
        s.set_time(10.0);
        s.done(Some(true), Some(1.0));
        s.set_time(11.0);
        s.event(&preamble(Some(header("narrow-16qam", 9, 1, false)))); // segment 4 of 4
        s.stopped();
        assert_eq!(at(&mut s, 11.0).0, vec!["ok", "ok", "ok", "ok"]);
        assert!(!s.active());
        // another picture starts the row again, as before
        s.event(&preamble(Some(header("narrow-16qam", 10, 1, false))));
        assert_eq!(at(&mut s, 12.0).0, vec!["ok", "ok", "off", "off"]);
    }

    /// The last lamp's fill: packets (each part counted up to its K) over K, in 1/50 steps;
    /// a repeated packet counts once; complete = 1.
    #[test]
    fn the_picture_lamp_fills_with_the_packets() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("narrow-16qam", 3, 1, false))));
        assert_eq!(s.lamps(None, false).picture_share, 0.0);
        for esi in [0u16, 1, 2, 2] {
            s.event(&Event::Packet { obj: 0, esi, k: 10, block: 0, codec: 1, margin: Some(0) });
        }
        assert_eq!(s.lamps(None, false).picture_share, 0.3);
        s.event(&Event::Packet { obj: 0, esi: 3, k: 7, block: 0, codec: 1, margin: Some(0) }); // (k as the core says)
        assert!((s.lamps(None, false).picture_share - 0.56).abs() < 1e-9); // 4 / 7 = 0.571 -> 0.56
        s.done(Some(true), Some(1.0));
        assert_eq!(s.lamps(None, false).picture_share, 1.0);
    }

    /// Packets of two sets of one object (another FEC: another K) are never counted together:
    /// the "memory" event starts the count again with what the set heard now has.
    #[test]
    fn a_new_set_of_packets_counts_from_its_own() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("narrow-16qam", 3, 1, false))));
        let kept = |known: std::ops::Range<u16>, k| Event::Memory { image_id: 3, note: crate::rx::MemoryNote {
            packets: known.len(), known: known.map(|e| (0, e)).collect(), k: vec![(0, k)] } };
        s.event(&kept(0..6, 10)); // kept from an earlier transmission: counted
        assert_eq!(s.lamps(None, false).picture_share, 0.6);
        s.event(&Event::Packet { obj: 0, esi: 6, k: 10, block: 0, codec: 1, margin: Some(0) });
        assert_eq!(s.lamps(None, false).picture_share, 0.7);
        s.event(&kept(0..0, 20));
        s.event(&Event::Packet { obj: 0, esi: 0, k: 20, block: 0, codec: 1, margin: Some(0) });
        assert!(s.progress().ends_with("packets 1 of 20 needed"), "{}", s.progress());
    }

    #[test]
    fn data_after_the_end_is_the_whole_transmission() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        s.event(&block(5, 0, 10)); // the last block failed ...
        s.done(Some(true), Some(0.95)); // ... but 95 % of all codewords decoded
        assert_eq!(at(&mut s, 0.0).0[2], "ok");
    }

    #[test]
    fn another_picture_starts_a_new_row() {
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        s.event(&block(0, 0, 10));
        s.event(&preamble(Some(header("air-16qam", 2, 1, false))));
        assert_eq!(at(&mut s, 0.0).0, vec!["ok", "ok", "off", "off"]);
    }

    #[test]
    fn pilot_merged_while_a_transmission_without_pilot_runs_and_fades() {
        let mut s = RxStatus::default();
        assert!(!s.lamps(None, false).pilot_merged);
        s.event(&preamble(Some(header("narrow-bpsk", 1, 1, false))));
        assert!(s.lamps(None, false).pilot_merged);
        // a tracker that took a click for a pilot does not show
        s.set_time(8.0);
        assert_eq!(s.lamps(None, true).pilot, "off");
        s.set_time(9.0);
        assert!(!s.lamps(None, false).pale.contains(&"pilot"));
        s.set_time(10.0);
        s.done(Some(true), None);
        // still merged while its lamps fade ...
        s.set_time(29.0);
        assert!(s.lamps(None, false).pilot_merged);
        // ... and back once they are out
        s.set_time(30.5);
        assert!(!s.lamps(None, false).pilot_merged);
        // a transmission with a pilot brings it back at once
        s.set_time(12.0);
        s.event(&preamble(Some(header("air-16qam", 2, 1, false))));
        assert!(!s.lamps(None, false).pilot_merged);
        for m in ["air-16qam", "air-1024qam-lo64", "ultra-16qam", "air-analog"] {
            let mut s = RxStatus::default();
            s.event(&preamble(Some(header(m, 1, 1, false))));
            assert!(!s.lamps(None, false).pilot_merged, "{m}");
        }
    }

    /// has_pilot agrees with the profiles: a modem with the notch (the pilot's place) inside its band
    /// has one, but room's (its notch stays empty).
    #[test]
    fn has_pilot_matches_the_profiles() {
        for name in crate::header::MODEM_IDS.iter().flatten() {
            let Some(m) = crate::ofdm::OfdmModem::by_name(name) else { continue };
            let in_band = m.profile.notch_hz.is_some_and(|(a, b)| {
                let c = (a + b) / 2.0;
                m.profile.band_hz.0 < c && c < m.profile.band_hz.1
            });
            if !name.starts_with("ultra-") {
                assert_eq!(has_pilot(name), in_band && !name.starts_with("room-"), "{name}");
            }
        }
        for (name, _, _) in crate::mfsk::MODEMS {
            assert_eq!(has_pilot(name), name.starts_with("ultra-qpsk-x"), "{name}: M-FSK sends no pilot");
        }
    }

    #[test]
    fn content_names_what_arrives() {
        use crate::picture::LAYOUT_FILE;
        let kinds = [(crate::filedata::wrap(b"CQ", "message.txt", true, false, false), "text"),
                     (crate::filedata::wrap(b"opus", "voice.ogg", false, true, false), "voice"),
                     (crate::filedata::wrap(b"webp", "photo.webp", false, false, true), "picture"),
                     (crate::filedata::wrap(&[7; 100], "report.pdf", false, false, false), "file"),
                     (crate::crypto::seal_with(b"x", "pw", 1, 13, &[1; crate::crypto::SALT_SIZE],
                                               &[2; crate::crypto::NONCE_SIZE]).unwrap(), "encrypted")];
        for (data, want) in kinds {
            let mut s = RxStatus::default();
            s.event(&preamble(Some(header("air-16qam", 1, LAYOUT_FILE, false))));
            assert_eq!(s.content(), "file"); // known as a file before its first bytes
            let mut whole = s.clone();
            s.event(&Event::Partial { obj: 0, data: data.clone(), length: 0, known: None });
            assert_eq!(s.content(), want);
            whole.event(&Event::Object { obj: 0, data });
            assert_eq!(whole.content(), want);
        }
        let mut s = RxStatus::default();
        assert_eq!(s.content(), "picture");
        s.event(&preamble(Some(header("air-16qam", 1, 1, false))));
        assert_eq!(s.content(), "picture");
        // the last kind stays after the lamps are out, until the next transmission
        let mut s = RxStatus::default();
        s.event(&preamble(Some(header("air-16qam", 1, LAYOUT_FILE, false))));
        s.event(&Event::Object { obj: 0, data: crate::filedata::wrap(b"CQ", "message.txt", true, false, false) });
        s.done(Some(true), None);
        s.set_time(60.0);
        assert_eq!(s.lamps(None, false).picture, "off");
        assert_eq!(s.content(), "text");
        s.event(&preamble(Some(header("air-16qam", 2, 1, false))));
        assert_eq!(s.content(), "picture");
    }
}
