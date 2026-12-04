//! The app's calls on the Rust core: by name, with JSON arguments and results (Core.kt;
//! the Python CLI's phonon/app.py makes the same calls). No JVM here (lib.rs is the JNI
//! glue), so the PC tests run it directly.
//!
//! What stays in Kotlin: pixels (decoding a photo, EXIF rotation, scaling, WebP, composing
//! the received tiles), audio devices, files the user picks. Kotlin asks `picture_plan`
//! for the sizes and tile borders, makes the WebP objects and hands them to
//! `set_picture`; everything else (packets, FEC, modem, encryption, signatures, receiver)
//! runs here.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use phonon_core as ic;
use ic::header::Layout;
use serde_json::{json, Value};

pub const FS: f64 = 48000.0;
/// "send more": each round adds this x K new repair symbols per object (pipeline)
pub const MORE_FRACTION: f64 = 0.3;

/// What a call gives Kotlin.
pub enum Out {
    Str(String),
    Bytes(Vec<u8>),
}

impl From<String> for Out {
    fn from(s: String) -> Self {
        Out::Str(s)
    }
}

pub type Res = Result<Out, String>;

// --- the modem table (make_modem_table.py: the apps' texts, the numbers from the core) -------

fn table() -> &'static Value {
    static T: OnceLock<Value> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(include_str!("table.json")).expect("table.json is valid JSON"))
}

/// The table's row of a modem (a custom band: its base modem's row).
fn row(modem: &str) -> Option<&'static Value> {
    let base = modem.split('@').next().unwrap_or(modem);
    table()["modems"].get(base)
}

fn is_analog(modem: &str) -> bool {
    ic::analog::is_analog(modem)
}

// --- arguments ------------------------------------------------------------------------

pub struct Args<'a>(pub &'a [Value]);

impl Args<'_> {
    fn str(&self, i: usize) -> Result<String, String> {
        match self.0.get(i) {
            Some(Value::String(s)) => Ok(s.clone()),
            Some(Value::Null) | None => Ok(String::new()),
            Some(v) => Ok(v.to_string()),
        }
    }
    fn f64(&self, i: usize) -> Result<f64, String> {
        self.0.get(i).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .ok_or_else(|| format!("argument {i}: a number"))
    }
    fn i64(&self, i: usize) -> Result<i64, String> {
        self.f64(i).map(|v| v as i64)
    }
    fn bool(&self, i: usize) -> bool {
        match self.0.get(i) {
            Some(Value::Bool(b)) => *b,
            Some(v) => v.as_f64().is_some_and(|x| x != 0.0),
            None => false,
        }
    }
}

// --- the transmit screen's state (android_bridge._tx) -----------------------------------

/// Which content the transmit state holds: every new Tx (set_picture, encode_file, ...: they
/// all start from Tx::default()) gets the next number. A build that ran without the lock
/// stores its result only if the content is still the one it started from.
#[derive(Clone, Copy, PartialEq)]
struct Generation(u64);

impl Default for Generation {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Generation(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

/// The transmit state, behind one lock (tx()). Stability plan C5a: the lock is held only to
/// copy things in or out, never for the long work (coding every packet of a big picture
/// takes seconds; holding the lock meanwhile made signal_read wait while the sound played,
/// and the transmission had gaps): that work runs on a copy (Snapshot, build's copies).
#[derive(Default)]
struct Tx {
    generation: Generation,
    layout: Layout,
    objects: Vec<Vec<u8>>,
    codec: u8,
    /// the content before encryption / signing: (layout, objects, codec)
    plain: Option<(Layout, Vec<Vec<u8>>, u8)>,
    /// the whole picture as one WebP (sent as a file when sealed or signed)
    whole_webp: Option<Vec<u8>>,
    /// a file: (data, name, text, voice)
    file_src: Option<(Vec<u8>, String, bool, bool)>,
    /// an analog picture, encoded once when chosen (E5)
    analog: Option<AnalogSrc>,
    /// the last build was this analog picture: its signal is made while read (E5)
    analog_built: bool,
    /// a classic SSTV picture: (mode key, RGB at the mode's size); played like analog
    sstv: Option<(String, Vec<u8>)>,
    /// the last build was this SSTV picture: its signal is made while read (E6)
    sstv_built: bool,
    /// a neural picture: (modem, the encoder's values in sending order, width, height)
    neural: Option<(String, Vec<ic::jscc::Complex64>, usize, usize)>,
    /// a neural picture's whole signal (at most 480p: a few seconds); the others are not
    /// kept: they are streamed (digital: ic::tx_stream from objects + params, analog:
    /// ic::analog::AnalogStream, SSTV: ic::sstv::SstvStream) when played or saved
    /// (shared, not copied, by the readers playing or saving it)
    analog_signal: Arc<Vec<f64>>,
    /// the "Send more" round built last (0 = none)
    more_round: usize,
    params: Option<ic::tx::TxParams>,
    /// the FM compensation's rescaling of the last build's signal (E2c: Send reuses it
    /// instead of a pass over the whole signal; None: FM off)
    fm_scale: Option<f64>,
    /// the signal being played (signal_open / signal_read); saving and the whole-signal
    /// calls read their own
    reader: Option<Reader>,
    /// the content sealed and / or signed by the last such build, and what it was made
    /// from (C6a). Sealing takes a fresh random salt and nonce, signing the time: sealing
    /// again would give other bytes, another image_id, and a receiver could not complete
    /// a copy it got partly from the build before. A build with the same content,
    /// passphrase and signer takes these bytes again.
    sealed: Option<(SealKey, Arc<Vec<u8>>)>,
}

/// An analog picture to send: encoded (DCT, gains, the symbol grid; ~50 MB for the
/// largest, 4 megapixels) when chosen, so a build and every Send only stream it out (E5).
#[derive(Clone)]
struct AnalogSrc {
    enc: Arc<ic::analog::Encoded>,
    image_id: u16,
    w: usize,
    h: usize,
    grey: bool,
    quality: u32,
}

/// What sealed content was made from: the content (its Generation), the passphrase (a
/// digest, never the passphrase itself), the signer (callsign, public key).
#[derive(Clone, PartialEq)]
struct SealKey {
    generation: Generation,
    passphrase: Option<[u8; 32]>,
    signer: Option<(String, [u8; 32])>,
}

/// What a signal is made from, copied out of Tx (cheap: the coded content, not the audio)
/// so that making it runs without the lock (the plan is quick since E2a, but the FM
/// compensation pass of a long signal still takes seconds).
struct Snapshot {
    layout: Layout,
    objects: Vec<Vec<u8>>,
    codec: u8,
    params: Option<ic::tx::TxParams>,
    fm_scale: Option<f64>,
    more_round: usize,
    analog_signal: Arc<Vec<f64>>,
    /// a built SSTV picture: (mode key, RGB)
    sstv: Option<(String, Vec<u8>)>,
    /// a built analog picture
    analog: Option<AnalogSrc>,
}

/// A signal being read in pieces: the digital stream, or a place in the analog signal.
struct Reader {
    source: Source,
    speaker: String,
    level: f64,
}

enum Source {
    Stream(Box<ic::tx_stream::TxStream>),
    Analog(Arc<Vec<f64>>, usize),
    AnalogStream(Box<ic::analog::AnalogStream>),
    Sstv(Box<ic::sstv::SstvStream>),
}

impl Tx {
    /// New content (a picture, a file, ...): everything goes, but a signal being played
    /// plays on. Its reader has its own copy of what it plays (C5a); dropping it made the
    /// player's next read fail ("signal_open first") when a picture's encoding finished
    /// after Build and Send had been pressed (2026-12-02, the author).
    fn replace(&mut self, new: Tx) {
        let reader = self.reader.take();
        *self = new;
        self.reader = reader;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { layout: self.layout, objects: self.objects.clone(), codec: self.codec, params: self.params.clone(),
                   fm_scale: self.fm_scale, more_round: self.more_round, analog_signal: self.analog_signal.clone(),
                   sstv: if self.sstv_built { self.sstv.clone() } else { None },
                   analog: if self.analog_built { self.analog.clone() } else { None } }
    }
}

impl Snapshot {
    /// The digital signal of the last build (more = its "Send more" round), as a stream.
    fn stream(&self, more: bool) -> Result<ic::tx_stream::TxStream, String> {
        let p = self.params.as_ref().ok_or("build first")?;
        let round = if more { self.more_round } else { 0 };
        if more && round == 0 {
            return Err("build Send more first".into());
        }
        let refs: Vec<&[u8]> = self.objects.iter().map(|o| o.as_slice()).collect();
        // the build's FM rescaling (a "Send more" round is another signal: its own pass)
        let known = if round == 0 { self.fm_scale } else { None };
        ic::tx_stream::TxStream::new_with_fm_scale(&refs, &self.layout, self.codec, p, round, MORE_FRACTION, known)
            .map_err(|e| e.to_string())
    }

    /// A reader of the signal (call it WITHOUT the lock: see Snapshot).
    fn open(self, speaker: &str, level: f64, more: bool) -> Result<(Reader, usize), String> {
        let (source, total) = if let (Some((key, rgb)), false) = (self.sstv.clone(), more) {
            let m = ic::sstv::get_mode(&key).ok_or("unknown SSTV mode")?;
            let s = ic::sstv::SstvStream::new(rgb, m, FS as u32, true);
            let n = s.total_samples();
            (Source::Sstv(Box::new(s)), n)
        } else if let (Some(a), false) = (self.analog.clone(), more) {
            let s = ic::analog::AnalogStream::new(ic::analog::MODEM, a.enc, a.w, a.h, a.image_id);
            let n = s.total_samples();
            (Source::AnalogStream(Box::new(s)), n)
        } else if self.params.is_none() && !self.analog_signal.is_empty() && !more {
            let n = self.analog_signal.len();
            (Source::Analog(self.analog_signal, 0), n)
        } else {
            let s = self.stream(more)?;
            let n = s.total_samples();
            (Source::Stream(Box::new(s)), n)
        };
        Ok((Reader { source, speaker: speaker.to_string(), level }, total))
    }
}

impl Reader {
    /// Up to `frames` samples (scaled by the level); empty at the end.
    fn read(&mut self, frames: usize) -> Result<Vec<f64>, String> {
        let x = match &mut self.source {
            Source::Stream(s) => s.read(frames).map_err(|e| e.to_string())?,
            Source::Sstv(s) => s.read(frames).into_iter().map(|v| v as f64).collect(),
            Source::AnalogStream(s) => s.read(frames),
            Source::Analog(sig, pos) => {
                let end = (*pos + frames).min(sig.len());
                let v = sig[*pos..end].to_vec();
                *pos = end;
                v
            }
        };
        Ok(x.into_iter().map(|v| v * self.level).collect())
    }
}

/// A reader of the current signal, made without holding the lock.
fn open_reader(speaker: &str, level: f64, more: bool) -> Result<(Reader, usize), String> {
    let snap = tx().snapshot();
    snap.open(speaker, level, more)
}

/// 16-bit stereo PCM, little endian, L R interleaved; "left" / "right" silences the other side.
fn pcm16_stereo(x: &[f64], speaker: &str) -> Vec<u8> {
    let (l, r) = (speaker == "both" || speaker == "left", speaker == "both" || speaker == "right");
    let mut out = Vec::with_capacity(x.len() * 4);
    for &v in x {
        let p = ic::wav::pcm16(v).to_le_bytes();
        out.extend_from_slice(if l { &p } else { &[0, 0] });
        out.extend_from_slice(if r { &p } else { &[0, 0] });
    }
    out
}

fn tx() -> std::sync::MutexGuard<'static, Tx> {
    static TX: OnceLock<Mutex<Tx>> = OnceLock::new();
    TX.get_or_init(|| Mutex::new(Tx::default())).lock().unwrap_or_else(|e| e.into_inner())
}

fn home() -> Result<PathBuf, String> {
    HOME.lock().unwrap().clone().ok_or_else(|| "set_home was not called".to_string())
}

static HOME: Mutex<Option<PathBuf>> = Mutex::new(None);

fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

/// One call by name (android_bridge's function names). blobs: byte arguments.
pub fn call(name: &str, a: &Args, blobs: &[Vec<u8>]) -> Res {
    match name {
        // the PC's Explorer dialogs (dialogs.rs): the path, "" = cancelled
        "dialog_open" => crate::dialogs::open(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "dialog_open_many" => crate::dialogs::open_many(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "dialog_save" => crate::dialogs::save(&a.str(0)?, &a.str(1)?).map(Out::Str),
        "dialog_folder" => crate::dialogs::folder(&a.str(0)?, &a.str(1)?).map(Out::Str),
        // neural modems (nets.rs, jscc): jscc_load(name; blobs = [ONNX]) once per network
        // ("h16_enc", "h16_dec", "c16_enc", "c16_dec"); jscc_loaded(name) -> "True" / "False";
        // set_neural(modem, w, h; blobs = [RGB]) as set_analog
        "jscc_load" => {
            crate::nets::load(&a.str(0)?, blobs.first().ok_or("the model's bytes are missing")?)?;
            ic::jscc::set_decoder(Some(crate::nets::decode));
            Ok("ok".to_string().into())
        }
        "jscc_loaded" => Ok((if crate::nets::loaded(&a.str(0)?) { "True" } else { "False" }).to_string().into()),
        "set_neural" => set_neural(a, blobs).map(Out::Str),
        "neural_preview" => neural_preview().map(Out::Str),
        "loopback_devices" => crate::loopback::devices().map(Out::Str),
        "loopback_start" => crate::loopback::start(&a.str(0)?).map(Out::Str),
        "loopback_read" => crate::loopback::read().map(Out::Bytes),
        "loopback_stop" => { crate::loopback::stop(); Ok("ok".to_string().into()) }
        "window_caption" => Ok(crate::window::set_caption(a.bool(0), a.i64(1)? as u32, a.i64(2)? as u32).to_string().into()),
        "about" => Ok(format!("Phonon v{} · {} · {} · Rust core", table()["app_version"].as_str().unwrap_or("?"),
                              table()["tx_version"].as_str().unwrap_or("?"),
                              table()["rx_version"].as_str().unwrap_or("?")).into()),
        "self_test" => Ok(self_test().into()),
        "modem_choices" => Ok(table()["choices"].to_string().into()),
        "takes_band" => Ok((if row(&a.str(0)?).is_some_and(|r| r["band"] == true) { "True" } else { "False" }).to_string().into()),
        "modem_with_band" => modem_with_band(&a.str(0)?, a.i64(1)?, a.i64(2)?).map(Out::Str),
        "airtime" => airtime(&a.str(0)?).map(|s| Out::Str(format!("{s:.3}"))),
        "sstv_choices" => Ok(sstv_choices().into()),
        "sstv_size" => {
            let m = sstv_mode(&a.str(0)?)?;
            Ok(json!([m.width, m.height]).to_string().into())
        }
        "set_sstv" => set_sstv(&a.str(0)?, blobs).map(Out::Str),
        "modem_info" if a.str(0)?.starts_with("sstv-") => {
            let m = sstv_mode(&a.str(0)?)?;
            Ok(Out::Str(format!("Classic SSTV {} ({}): {}x{}, {:.0} s + 0.9 s VIS; {}",
                                m.name, m.family, m.width, m.height, m.seconds(),
                                "analog FM 1500-2300 Hz, read by MMSSTV, QSSTV, slowrx, Robot36. \
                                 Not Phonon: no FEC, no packets")))
        }
        "modem_info" => row(&a.str(0)?).map(|r| Out::Str(r["info"].as_str().unwrap_or("").to_string()))
            .ok_or_else(|| format!("unknown modem {:?}", a.str(0).unwrap_or_default())),
        "set_home" => {
            *HOME.lock().unwrap() = Some(PathBuf::from(a.str(0)?));
            Ok(Out::Str(String::new()))
        }
        "key_info" => Ok(key_info().into()),
        "make_key" => make_key(&a.str(0)?).map(Out::Str),
        "trust_key" => trust_key(&a.str(0)?).map(Out::Str),
        "trusted_keys" => Ok(trusted_keys().into()),
        // the largest one object (picture part) may be with this modem: MAX_K source symbols
        "object_limit" => params(&a.str(0)?).map(|p| Out::Str((ic::packet::MAX_K * p.symbol_size()).to_string())),
        "net_rate" => net_rate(&a.str(0)?).map(|v| Out::Str(format!("{v:.1}"))),
        "probe_pcm16" => Ok(Out::Bytes(probe_pcm16(&a.str(0)?, a.f64(1)?))),
        "probe_analyze" => probe_report(&crate::rxapp::pcm16(blobs.first().ok_or("no recording")?)).map(Out::Str),
        "probe_analyze_wav" => {
            let (x, rate) = ic::wav::read(blobs.first().ok_or("no recording")?)?;
            probe_report(&ic::wav::resample(&x, rate, FS as u32)).map(Out::Str)
        }
        "untrust_key" => untrust_key(&a.str(0)?).map(Out::Str),
        "picture_plan" => picture_plan(a).map(Out::Str),
        "set_picture" => set_picture(a, blobs).map(Out::Str),
        "set_analog" => set_analog(a, blobs).map(Out::Str),
        "size_presets" => Ok(size_presets().into()),
        "encode_file" => encode_file(a, blobs).map(Out::Str),
        "build" => build(a).map(Out::Str),
        "build_more" => build_more(a.i64(0)? as usize).map(Out::Str),
        "signal_pcm16" => signal_pcm16(&a.str(0)?, a.f64(1)?, a.bool(2)).map(Out::Bytes),
        "signal_wav" => {
            // (its own reader: a signal being played goes on)
            let (mut r, _) = open_reader("both", a.f64(1).unwrap_or(1.0), false)?;
            let mut x = Vec::new();
            loop {
                let c = r.read(1 << 16)?;
                if c.is_empty() {
                    break;
                }
                x.extend(c);
            }
            Ok(Out::Bytes(ic::wav::write(&x, FS as u32, &a.str(0)?)))
        }
        // The signal in pieces (a long transmission is never in memory as a whole):
        // signal_open(speaker, level, more) -> {"frames", "seconds"}; signal_read(frames) ->
        // PCM16 stereo bytes (empty: the end); signal_save(path, speaker, level, more) -> {"bytes"}.
        "signal_open" => {
            let (r, total) = open_reader(&a.str(0)?, a.f64(1)?, a.bool(2))?;
            tx().reader = Some(r);
            Ok(json!({"frames": total, "seconds": total as f64 / FS}).to_string().into())
        }
        "signal_read" => {
            // (under the lock, but one piece only: ~1 ms for 100 ms of sound)
            let mut t = tx();
            let r = t.reader.as_mut().ok_or("signal_open first")?;
            let x = r.read(a.i64(0)?.max(0) as usize)?;
            let speaker = r.speaker.clone();
            if x.is_empty() {
                t.reader = None;
            }
            Ok(Out::Bytes(pcm16_stereo(&x, &speaker)))
        }
        "signal_save" => signal_save(&a.str(0)?, &a.str(1)?, a.f64(2)?, a.bool(3)).map(Out::Str),
        _ => Err(format!("no such call: {name}")),
    }
}

fn modem_with_band(modem: &str, lo: i64, hi: i64) -> Result<String, String> {
    if (lo == 0 && hi == 0) || !row(modem).is_some_and(|r| r["band"] == true) {
        return Ok(modem.to_string());
    }
    let problem = ic::header::band_problem(lo as u32, hi as u32);
    if !problem.is_empty() {
        return Err(problem);
    }
    let name = format!("{modem}@{lo}-{hi}");
    ic::segment::RxModem::by_name(&name).ok_or_else(|| format!("{name}: this band cannot carry the modem"))?;
    Ok(name)
}

// --- keys (signing.rs's key files, in the app's private storage) --------------------------

fn key_info() -> String {
    let Ok(h) = home() else { return "{}".into() };
    match std::fs::read_to_string(h.join("signing_key")).ok().and_then(|t| ic::signing::Signer::parse(&t).ok()) {
        Some(s) => json!({"callsign": s.callsign, "fingerprint": ic::signing::fingerprint(&s.public_key()),
                          "line": s.line()}).to_string(),
        None => "{}".into(),
    }
}

fn make_key(callsign: &str) -> Result<String, String> {
    if key_info() != "{}" {
        return Err("there is a key already".into());
    }
    let s = ic::signing::Signer::new(callsign)?;
    let h = home()?;
    std::fs::create_dir_all(&h).map_err(|e| e.to_string())?;
    std::fs::write(h.join("signing_key"), s.file_text()).map_err(|e| e.to_string())?;
    Ok(key_info())
}

fn keyring() -> ic::signing::KeyRing {
    home().ok().and_then(|h| std::fs::read_to_string(h.join("trusted_keys.txt")).ok())
        .and_then(|t| ic::signing::KeyRing::parse(&t).ok()).unwrap_or_default()
}

/// The trusted keys (the Keys screen): [{"callsign", "fingerprint", "line"}], by callsign.
fn trusted_keys() -> String {
    let list: Vec<_> = keyring().keys.iter().flat_map(|(call, keys)| keys.iter().map(move |k| json!({
        "callsign": call, "fingerprint": ic::signing::fingerprint(k),
        "line": format!("{call} {}", ic::signing::key_text(k))}))).collect();
    serde_json::Value::Array(list).to_string()
}

/// Remove one trusted key ("CALLSIGN KEY", as trusted_keys gives it): the file's other lines
/// (comments too) stay as they are. Returns the callsign.
fn untrust_key(line: &str) -> Result<String, String> {
    let mut one = ic::signing::KeyRing::default();
    let (call, text) = one.add(line)?;
    let path = home()?.join("trusted_keys.txt");
    let old = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let kept: Vec<&str> = old.lines().filter(|l| {
        let body = l.split('#').next().unwrap().trim();
        // the same key in any spelling of the line (case of the callsign, spaces)
        ic::signing::KeyRing::default().add(body).map_or(true, |(_, t)| t != text)
    }).collect();
    let mut out = kept.join("\n");
    if !out.is_empty() { out.push('\n'); }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(call)
}

fn trust_key(line: &str) -> Result<String, String> {
    use std::io::Write;
    let mut ring = keyring();
    let before = ring.keys.values().map(|v| v.len()).sum::<usize>();
    let (call, text) = ring.add(line)?;
    if ring.keys.values().map(|v| v.len()).sum::<usize>() == before {
        return Ok(call);                 // already trusted: not written twice
    }
    let h = home()?;
    std::fs::create_dir_all(&h).map_err(|e| e.to_string())?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(h.join("trusted_keys.txt"))
        .map_err(|e| e.to_string())?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(call)
}

fn signer() -> Result<ic::signing::Signer, String> {
    let t = std::fs::read_to_string(home()?.join("signing_key"))
        .map_err(|_| "no signing key yet: make one first".to_string())?;
    ic::signing::Signer::parse(&t)
}

/// _signature_json: the status against the trusted keys, for the receive screen.
pub fn signature_json(sig: &ic::signing::Signature) -> Value {
    let (st, text) = keyring().describe(sig);
    json!({"status": st, "text": text, "callsign": sig.callsign, "time": sig.when(),
           "line": format!("{} {}", sig.callsign, ic::signing::key_text(&sig.public_key))})
}

// --- transmit -----------------------------------------------------------------------------

fn layout_json(l: &Layout) -> Value {
    use ic::picture as p;
    json!({"mode": l.mode, "width": l.width, "height": l.height, "cols": l.cols, "rows": l.rows,
           "first_tile": p::first_tile_obj(l), "n_objects": ic::receiver::n_objects(l),
           "boxes": p::tile_boxes(l).iter().map(|b| [b.0, b.1, b.2, b.3]).collect::<Vec<_>>(),
           "preview": [p::preview_size(l).0, p::preview_size(l).1],
           "labels": (0..ic::receiver::n_objects(l)).map(|o| p::object_label(Some(l), o)).collect::<Vec<_>>()})
}

/// picture_plan(image_w, image_h, mode, cols, rows, max_w, max_h): the sent size and the
/// layout encode_layers would make (Kotlin then scales, cuts and compresses). cols = 0: the
/// mode's own grid (tiles 2x2, hybrid 1x1, strips about STRIP_HEIGHT rows each).
/// size_presets(): the size limits to offer, smallest first, then "original": JSON
/// {"default": "240p", "sizes": [{"name", "label" ("2160p (4K)"), "box": [w, h]}...]}.
fn size_presets() -> String {
    let mut sizes: Vec<Value> = ic::picture::SIZE_PRESETS.iter().map(|(n, short, b)| json!({
        "name": n, "label": if short.is_empty() { n.to_string() } else { format!("{n} ({short})") },
        "box": [b.0, b.1]})).collect();
    let o = ic::picture::ORIGINAL_SIZE;
    sizes.push(json!({"name": "original", "label": "original size", "box": [o.0, o.1]}));
    json!({"default": ic::picture::DEFAULT_SIZE, "sizes": sizes}).to_string()
}

fn picture_plan(a: &Args) -> Result<String, String> {
    let (iw, ih) = (a.i64(0)? as u32, a.i64(1)? as u32);
    let mode = a.str(2)?;
    let grid = if mode == "whole" || a.i64(3)? == 0 { None } else { Some((a.i64(3)? as u32, a.i64(4)? as u32)) };
    let (w, h) = ic::picture::thumbnail_size((iw, ih), (a.i64(5)? as u32, a.i64(6)? as u32));
    let l = ic::picture::plan(&mode, w, h, grid)?;
    Ok(json!({"sent": [w, h], "layout": layout_json(&l), "preview_quality": ic::picture::PREVIEW_QUALITY}).to_string())
}

fn layout_of(a: &Args, i: usize) -> Result<Layout, String> {
    Ok(Layout { mode: a.i64(i)? as u8, width: a.i64(i + 1)? as u16, height: a.i64(i + 2)? as u16,
                cols: a.i64(i + 3)? as u8, rows: a.i64(i + 4)? as u8 })
}

/// set_picture(mode, width, height, cols, rows; blobs = the objects in object order, then
/// the whole picture as one WebP): the picture to send. JSON: bytes and parts.
fn set_picture(a: &Args, blobs: &[Vec<u8>]) -> Result<String, String> {
    let l = layout_of(a, 0)?;
    let n = ic::receiver::n_objects(&l);
    if blobs.len() != n + 1 {
        return Err(format!("{n} objects + the whole picture expected, got {}", blobs.len()));
    }
    let objects = blobs[..n].to_vec();
    let mut t = tx();
    let parts: Vec<Value> = objects.iter().enumerate()
        .map(|(o, b)| json!([ic::picture::object_label(Some(&l), o), b.len()])).collect();
    let bytes: usize = objects.iter().map(|o| o.len()).sum();
    t.replace(Tx { layout: l, objects: objects.clone(), codec: ic::packet::CODEC_WEBP,
              plain: Some((l, objects, ic::packet::CODEC_WEBP)), whole_webp: Some(blobs[n].clone()), ..Tx::default() });
    Ok(json!({"bytes": bytes, "parts": parts}).to_string())
}

/// analog.preview's note.
fn analog_note(w: usize, h: usize, grey: bool, quality: u32) -> String {
    let secs = ic::analog::airtime(w, h, grey, quality).unwrap_or(0.0);
    format!("analog line scan: {}/{} of each segment's detail ({}), {secs:.1} s on air",
            ic::analog::keep_for(quality), ic::analog::SEG, if grey { "grey" } else { "colour" })
}

/// set_analog(width, height, grey, quality; blobs = [RGB bytes at that size]): an analog
/// picture to send. JSON as encode_picture's: sent size, note, the preview (PNG, base64:
/// what a receiver sees with no noise).
fn set_analog(a: &Args, blobs: &[Vec<u8>]) -> Result<String, String> {
    let (w, h, grey, q) = (a.i64(0)? as usize, a.i64(1)? as usize, a.bool(2), a.i64(3)? as u32);
    let rgb = blobs.first().ok_or("the picture's RGB bytes are missing")?.clone();
    if rgb.len() != w * h * 3 {
        return Err("RGB size does not match".into());
    }
    // encoded once, here (a build only streams it out: E5)
    let mut enc = ic::analog::encode(&ic::analog::image_to_groups(&rgb, w, h, grey), w, h, grey, q).map_err(|e| e.to_string())?;
    let preview = ic::image::png_rgb(&ic::analog::picture_from_groups(&enc.preview_groups, w, h, grey), w, h);
    enc.preview_groups = Vec::new(); // (as big as the grid, needed only for the preview)
    let image_id = ic::analog::image_id(&enc.meta, &rgb, w, h);
    drop(rgb);
    let src = AnalogSrc { enc: Arc::new(enc), image_id, w, h, grey, quality: q };
    let mut t = tx();
    t.replace(Tx { layout: Layout { mode: ic::picture::LAYOUT_IMAGE, width: w as u16, height: h as u16, cols: 1, rows: 1 },
              analog: Some(src), ..Tx::default() });
    Ok(json!({"sent": [w, h], "bytes": 0, "parts": [], "size_text": analog_note(w, h, grey, q),
              "preview": B64.encode(preview)}).to_string())
}

/// neural_preview(): the neural picture's preview, the decoder on the encoder's values
/// without noise (E4a), made without the lock, for the app's preview thread. JSON
/// {"preview": PNG base64, "seconds"}. The app checks that its content did not change
/// meanwhile (this decodes the values the core held when called).
fn neural_preview() -> Result<String, String> {
    let (modem, values, w, h) = tx().neural.clone().ok_or("no neural picture")?;
    let t0 = std::time::Instant::now();
    let preview = ic::jscc::picture(&modem, w, h, &values, &vec![1e4; values.len()]);
    Ok(json!({"preview": B64.encode(ic::image::png_rgb(&preview, w, h)), "seconds": t0.elapsed().as_secs_f64()}).to_string())
}

/// set_neural(modem, width, height[, defer_preview]; blobs = [RGB at that size]): a neural
/// picture. The picture is centre-cropped to multiples of 16, the encoder network turns it
/// into values; the preview is the decoder on those values without noise (what a receiver
/// sees at a high SNR). JSON as set_analog's. defer_preview (stability plan E4a): the
/// preview is the cropped picture itself, and neural_preview makes the decoder's later:
/// it is 2/3 of the time (480p: ~3.5 s on a PC, 3-5x that on a phone), and Send waited
/// for it.
fn set_neural(a: &Args, blobs: &[Vec<u8>]) -> Result<String, String> {
    let (modem, w, h, defer) = (a.str(0)?, a.i64(1)? as usize, a.i64(2)? as usize, a.bool(3));
    let rgb = blobs.first().ok_or("the picture's RGB bytes are missing")?;
    if rgb.len() != w * h * 3 || !ic::jscc::is_neural(&modem) {
        return Err("RGB size does not match, or not a neural modem".into());
    }
    let (fw, fh) = ic::jscc::fit_size(w, h);
    if !ic::jscc::size_ok(fw, fh) {
        // (the networks' memory grows with the area: a bigger one could kill the app)
        return Err(format!("a neural picture is at most {}x{} (480p): choose 480p or smaller, not {fw}x{fh}",
                           ic::jscc::MAX_LONG, ic::jscc::MAX_SHORT));
    }
    let (x0, y0) = ((w - fw.min(w)) / 2, (h - fh.min(h)) / 2);
    let plane = fw * fh;
    let mut img = vec![0f32; 3 * plane];
    for y in 0..fh {
        for x in 0..fw {
            let (sx, sy) = ((x0 + x).min(w - 1), (y0 + y).min(h - 1));
            for c in 0..3 {
                img[c * plane + y * fw + x] = rgb[(sy * w + sx) * 3 + c] as f32 / 255.0;
            }
        }
    }
    // (deferred preview: the picture as cropped, RGB; the network takes img itself)
    let cropped: Option<Vec<u8>> = defer.then(|| (0..fw * fh * 3).map(|i| (img[(i % 3) * plane + i / 3] * 255.0).round() as u8).collect());
    let net = crate::nets::net_of(&modem);
    let t0 = std::time::Instant::now();
    let (_, lat) = crate::nets::run(&format!("{net}_enc"), [1, 3, fh, fw], img)?;
    let values = ic::jscc::values_from_latent(&lat, ic::jscc::channels(&modem).unwrap_or(16));
    let te = t0.elapsed().as_secs_f64();
    let preview = if defer {
        // the picture as cropped (the network's own preview: neural_preview)
        cropped.unwrap_or_default()
    } else {
        ic::jscc::picture(&modem, fw, fh, &values, &vec![1e4; values.len()])
    };
    let secs = ic::jscc::airtime(&modem, fw, fh);
    // V2 = the newer model (h16), V1 = the older (c16): the names the app shows
    let ver = if net == "h16" { "V2" } else { "V1" };
    let times = if defer { format!("encoder {te:.1} s on this device") }
                else { format!("encoder {te:.1} s, preview {:.1} s on this device", t0.elapsed().as_secs_f64() - te) };
    let note = format!("neural picture {ver} ({net}, DeepJSCC): {fw}x{fh},{secs:.1} s on air; the quality falls \
                        gradually with noise ({times})");
    let mut t = tx();
    t.replace(Tx { layout: Layout { mode: ic::picture::LAYOUT_IMAGE, width: fw as u16, height: fh as u16, cols: 1, rows: 1 },
              neural: Some((modem.clone(), values, fw, fh)), ..Tx::default() });
    Ok(json!({"sent": [fw, fh], "bytes": 0, "parts": [], "size_text": note,
              "preview": B64.encode(ic::image::png_rgb(&preview, fw, fh))}).to_string())
}

/// Seconds on air of the content set last (set_picture / encode_file) with `modem` and its
/// default settings, without building the sound: the transmit list shows it for every modem
/// (ROADMAP 21, airtime for THIS picture). SSTV: the mode's fixed time; analog: its own
/// formula, for the analog picture set last (its grey / detail), else for the digital
/// picture's size at the default detail.
fn airtime(modem: &str) -> Result<f64, String> {
    if modem.starts_with("sstv-") {
        return Ok(sstv_mode(modem)?.seconds() + 0.91);
    }
    let t = tx();
    if ic::jscc::is_neural(modem) {
        let (w, h) = (t.layout.width as usize, t.layout.height as usize);
        if w == 0 || h == 0 || t.layout.mode != ic::picture::LAYOUT_IMAGE {
            return Err("neural modems carry pictures only".into());
        }
        return Ok(ic::jscc::airtime(modem, w, h));
    }
    if is_analog(modem) {
        // the analog picture set last: with its own grey / detail (what Build will send);
        // a digital picture: its size at the default detail
        if let Some(a) = &t.analog {
            return ic::analog::airtime(a.w, a.h, a.grey, a.quality).ok_or_else(|| "no picture".to_string());
        }
        let (w, h) = (t.layout.width as usize, t.layout.height as usize);
        return ic::analog::airtime(w, h, false, 50).ok_or_else(|| "no picture".to_string());
    }
    if t.objects.is_empty() {
        return Err("nothing to send yet".into());
    }
    let p = params(modem)?;
    let refs: Vec<&[u8]> = t.objects.iter().map(|o| o.as_slice()).collect();
    // from the plan only (the packet order), nothing coded: milliseconds, where the whole
    // signal's plan took seconds for a big picture, for every modem of the list, under the
    // lock (stability plan C5a; equal to the signal's length: tx_stream's test)
    ic::tx::airtime_objects(&refs, &t.layout, &p, 0, MORE_FRACTION).map_err(|e| e.to_string())
}

/// "sstv-<key>" -> the SSTV mode.
fn sstv_mode(modem: &str) -> Result<&'static ic::sstv::Mode, String> {
    ic::sstv::get_mode(modem.trim_start_matches("sstv-")).ok_or_else(|| format!("unknown SSTV mode {modem:?}"))
}

/// The SSTV modes for the modem list: [["sstv-robot-36", "SSTV Robot 36  (37 s, 320x240)"], ...],
/// by family as the table lists them.
fn sstv_choices() -> String {
    let v: Vec<Value> = ic::sstv::modes().iter()
        .map(|m| json!([format!("sstv-{}", m.key),
                        format!("SSTV {}  ({:.0} s, {}x{})", m.name, m.seconds() + 0.9, m.width, m.height)]))
        .collect();
    Value::Array(v).to_string()
}

/// set_sstv("sstv-<key>"; blobs = [RGB at the mode's size]): kept for build.
fn set_sstv(modem: &str, blobs: &[Vec<u8>]) -> Result<String, String> {
    let m = sstv_mode(modem)?;
    let rgb = blobs.first().ok_or("the picture's RGB bytes are missing")?.clone();
    if rgb.len() != m.width * m.height * 3 {
        return Err("RGB size does not match the SSTV mode".into());
    }
    let preview = ic::image::png_rgb(&rgb, m.width, m.height);
    let mut t = tx();
    t.replace(Tx { layout: Layout { mode: ic::picture::LAYOUT_IMAGE, width: m.width as u16, height: m.height as u16,
                               cols: 1, rows: 1 },
              sstv: Some((m.key.to_string(), rgb)), ..Tx::default() });
    Ok(json!({"sent": [m.width, m.height], "bytes": 0, "parts": [],
              "size_text": format!("SSTV {}: {}x{}, {:.1} s on air", m.name, m.width, m.height, m.seconds() + 0.91),
              "preview": B64.encode(preview)}).to_string())
}

fn params(modem: &str) -> Result<ic::tx::TxParams, String> {
    ic::tx::TxParams::new(modem, None, 32, None, None).ok_or_else(|| format!("unknown modem {modem:?}"))
}

/// encode_file(name, is_text, modem, is_voice; blobs = [data]).
fn encode_file(a: &Args, blobs: &[Vec<u8>]) -> Result<String, String> {
    use ic::filedata::describe_size;
    let (name, is_text, modem, is_voice) = (a.str(0)?, a.bool(1), a.str(2)?, a.bool(3));
    let mut data = blobs.first().ok_or("the file's bytes are missing")?.clone();
    if is_voice {
        data = ic::ogg::compact_ogg(&data); // Android's recorder: one Ogg page per packet
    }
    let p = params(if is_analog(&modem) { "air-16qam" } else { &modem })?;
    let objects = ic::filedata::encode(&data, &name, p.symbol_size(), is_text, is_voice, false,
                                       &ic::filedata::Seal { passphrase: None, signer: None })
        .map_err(|e| e.to_string())?;
    let on_air: usize = objects.iter().map(|o| o.len()).sum();
    let what = if is_text { "Text message".to_string() } else if is_voice { "Voice message".to_string() }
               else { ic::filedata::safe_name(&name) };
    let mut text = format!("{what}: {}, on air {}{}, {} part(s)", describe_size(data.len()), describe_size(on_air),
                           if on_air < data.len() { " (zlib)" } else { "" }, objects.len());
    // (no size limit by modem speed any more, E1: the app warns of a long airtime itself)
    if is_analog(&modem) {
        text += "\nThe analog modems carry pictures only: choose a digital modem.";
    }
    let l = Layout { mode: ic::picture::LAYOUT_FILE, width: objects.len() as u16, height: 0, cols: 1, rows: 1 };
    let mut t = tx();
    t.replace(Tx { layout: l, objects: objects.clone(), codec: ic::packet::CODEC_FILE,
              plain: Some((l, objects, ic::packet::CODEC_FILE)), file_src: Some((data, name, is_text, is_voice)),
              ..Tx::default() });
    Ok(json!({"orig": [0, 0], "sent": [0, 0], "bytes": on_air, "parts": [], "size_text": text, "preview": ""}).to_string())
}

/// build(modem, fec, rs_parity, depth, repair_pct, fm_comp, passphrase, sign, lead_in_s).
fn build(a: &Args) -> Result<String, String> {
    let modem = a.str(0)?;
    let fec = a.str(1)?;
    let rs_parity = if fec == "rs" { a.i64(2)? as u8 } else { 0 };
    let depth = a.i64(3)?.max(0) as usize;
    let repair_pct = a.f64(4)?;
    let (fm_comp, passphrase, sign) = (a.bool(5), a.str(6)?, a.bool(7));
    let lead_in = a.f64(8).unwrap_or(0.0);
    // The content, copied: the work below (coding every packet, sealing, an analog or SSTV
    // signal) runs without the lock; `store` keeps the result only if the content is still
    // the same (stability plan C5a).
    let (generation, sstv, neural, analog_src, plain, whole_webp, file_src, sealed_before) = {
        let t = tx();
        (t.generation, t.sstv.clone(), t.neural.clone(), t.analog.clone(), t.plain.clone(), t.whole_webp.clone(),
         t.file_src.clone(), t.sealed.clone())
    };
    let store = |f: &mut dyn FnMut(&mut Tx)| -> Result<(), String> {
        let mut t = tx();
        if t.generation != generation {
            return Err("the picture or file changed while building: build again".into());
        }
        t.sstv_built = false; // (set again by an SSTV build)
        t.analog_built = false; // (and by an analog one)
        f(&mut t);
        t.more_round = 0;
        // (a signal being played plays on: its reader has its own copy; the next Send
        // opens the new build)
        Ok(())
    };
    // a neural signal: kept whole (its pictures are small: 480p at most)
    let store_signal = |sig: Vec<f64>| {
        let mut sig = Some(sig);
        store(&mut |t: &mut Tx| {
            t.analog_signal = Arc::new(sig.take().unwrap_or_default());
            t.params = None;
            t.fm_scale = None;
        })
    };
    if modem.starts_with("sstv-") {
        let m = sstv_mode(&modem)?;
        let (key, rgb) = sstv.filter(|(k, _)| k == m.key).ok_or("choose the picture again for this SSTV mode")?;
        let m = ic::sstv::get_mode(&key).ok_or("unknown SSTV mode")?;
        // made while it is read (E6): a slow mode is minutes of audio
        let secs = ic::sstv::SstvStream::new(rgb, m, FS as u32, true).total_samples() as f64 / FS;
        store(&mut |t: &mut Tx| {
            t.analog_signal = Arc::default();
            t.params = None;
            t.fm_scale = None;
            t.sstv_built = true;
        })?;
        return Ok(json!({"airtime": secs, "rows": [], "blocks": [],
                         "text": format!("Airtime {secs:.1} s\nClassic SSTV {} ({}), {}x{}, VIS {:#x}\n{}",
                                         m.name, m.family, m.width, m.height, m.vis,
                                         "Analog FM 1500-2300 Hz: MMSSTV, QSSTV, slowrx, Robot36 receive it")})
            .to_string());
    }
    let analog = is_analog(&modem);
    if (!passphrase.is_empty() || sign) && analog {
        return Err("the analog modems cannot be encrypted or signed: choose a digital modem".into());
    }
    if ic::jscc::is_neural(&modem) {
        let (m, values, w, h) = neural.filter(|n| n.0 == modem)
            .ok_or("the neural modems carry pictures only: choose a picture (again, for this modem)")?;
        let (sig, _) = ic::jscc::transmit(&m, &values, w, h)?;
        let secs = sig.len() as f64 / FS;
        store_signal(sig)?;
        let desc = row(&modem).and_then(|r| r["info"].as_str()).unwrap_or("");
        return Ok(json!({"airtime": secs, "rows": [], "blocks": [],
                         "text": format!("Airtime {secs:.1} s\nNeural picture {w}x{h}\n{desc}")}).to_string());
    }
    if analog {
        let a = analog_src.ok_or("the analog modems carry pictures only: choose a picture")?;
        let (w, h, grey, q) = (a.w, a.h, a.grey, a.quality);
        // made while it is read (E5): the build only measures it
        let secs = ic::analog::AnalogStream::new(ic::analog::MODEM, a.enc, w, h, a.image_id).total_samples() as f64 / FS;
        store(&mut |t: &mut Tx| {
            t.analog_signal = Arc::default();
            t.params = None;
            t.fm_scale = None;
            t.analog_built = true;
        })?;
        let desc = row(&modem).and_then(|r| r["description"].as_str()).unwrap_or("");
        return Ok(json!({"airtime": secs, "rows": [], "blocks": [],
                         "text": format!("Airtime {secs:.1} s\n{}\n{desc}", analog_note(w, h, grey, q))}).to_string());
    }
    let mut p = ic::tx::TxParams::new(&modem, if fec.is_empty() || fec == "auto" { None } else { Some(&fec) },
                                      rs_parity, Some(depth), if repair_pct < 0.0 { None } else { Some(repair_pct / 100.0) })
        .ok_or_else(|| format!("unknown modem or FEC: {modem}, {fec}"))?;
    p.fm_emphasis_comp = fm_comp;
    p.lead_in_s = if modem.starts_with("ultra-") { 0.0 } else { lead_in };
    let s = if sign { Some(signer()?) } else { None };
    let (mut layout, mut objects, mut codec) = plain.ok_or("nothing to send: choose a picture or a file")?;
    let mut sealed_now = None;
    if !passphrase.is_empty() || s.is_some() {
        // always from the plain content (a build without encryption after one with); the
        // bytes sealed before when nothing they were made from changed (C6a)
        let key = SealKey { generation, passphrase: (!passphrase.is_empty()).then(|| ic::crypto::passphrase_digest(&passphrase)),
                            signer: s.as_ref().map(|s| (s.callsign.clone(), s.public_key())) };
        let blob = match sealed_before.filter(|(k, _)| *k == key) {
            Some((_, blob)) => blob,
            None => {
                let seal = ic::filedata::Seal { passphrase: key.passphrase.map(|_| passphrase.as_str()),
                                                signer: s.as_ref().map(|s| (s, now())) };
                Arc::new(if codec == ic::packet::CODEC_WEBP {
                    let webp = whole_webp.ok_or("the whole picture is missing")?;
                    ic::filedata::seal_wrapped(&webp, "picture.webp", false, false, true, &seal)
                } else {
                    let (data, name, text, voice) = file_src.ok_or("the file is missing")?;
                    ic::filedata::seal_wrapped(&data, &name, text, voice, false, &seal)
                }.map_err(|e| e.to_string())?)
            }
        };
        objects = ic::filedata::cut(&blob, p.symbol_size()).map_err(|e| e.to_string())?;
        layout = Layout { mode: ic::picture::LAYOUT_FILE, width: objects.len() as u16, height: 0, cols: 1, rows: 1 };
        codec = ic::packet::CODEC_FILE;
        sealed_now = Some((key, blob));
    }
    let payload: usize = objects.iter().map(|o| o.len()).sum();
    let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
    // the plan only: the audio is streamed when played or saved (signal_open / signal_save)
    let stream = ic::tx_stream::TxStream::new(&refs, &layout, codec, &p, 0, MORE_FRACTION).map_err(|e| e.to_string())?;
    let airtime = stream.total_samples() as f64 / FS;
    let timeline = stream.timeline();
    let (mut k_of, mut n_of) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::<usize, usize>::new());
    for b in timeline {
        for &(obj, esi) in &b.packets {
            if let Some(&(_, k)) = b.n_source.iter().find(|(o, _)| *o == obj) {
                k_of.insert(obj, k);
            }
            let n = n_of.entry(obj).or_insert(0);
            *n = (*n).max(esi + 1);
        }
    }
    let mut modems: Vec<&str> = vec![];
    for b in timeline {
        if modems.last() != Some(&b.modem.as_str()) {
            modems.push(&b.modem);
        }
    }
    let segments = timeline.last().map_or(0, |b| b.segment + 1);
    let text = format!("Airtime {airtime:.1} s ({:.0} bit/s of {})\n{}{}\n{segments} segment(s), {} blocks, {} packets ({} source)",
                       payload as f64 * 8.0 / airtime, if codec == ic::packet::CODEC_FILE { "content" } else { "picture" },
                       if modems.len() > 1 { format!("parts: {}\n", modems.join(" then ")) } else { String::new() },
                       p.label(), timeline.len(), n_of.values().sum::<usize>(), k_of.values().sum::<usize>());
    let rows: Vec<Value> = k_of.iter().map(|(&o, &k)| json!([o, ic::picture::object_label(Some(&layout), o), k, n_of[&o]])).collect();
    let blocks: Vec<Value> = timeline.iter().map(|b| json!([b.start as f64 / FS, b.end as f64 / FS,
        b.packets.iter().map(|&(o, e)| [o, e]).collect::<Vec<_>>()])).collect();
    let fm_scale = stream.fm_scale();
    drop(stream);
    let mut kept = Some((layout, objects, codec, p, sealed_now));
    store(&mut |t: &mut Tx| {
        let (layout, objects, codec, p, sealed_now) = kept.take().expect("stored once");
        if sealed_now.is_some() {
            t.sealed = sealed_now; // (a plain build keeps it: sealing again later reuses it)
        }
        t.layout = layout;
        t.objects = objects;
        t.codec = codec;
        t.analog_signal = Arc::default();
        t.params = Some(p);
        t.fm_scale = fm_scale;
    })?;
    Ok(json!({"airtime": airtime, "text": text, "rows": rows, "blocks": blocks}).to_string())
}

/// A "Send more" round: its airtime from the plan (no packet coded: this runs on the app's
/// UI thread; the signal is made when played).
fn build_more(rnd: usize) -> Result<String, String> {
    let mut t = tx();
    let p = t.params.clone().ok_or("build first")?;
    let refs: Vec<&[u8]> = t.objects.iter().map(|o| o.as_slice()).collect();
    let secs = ic::tx::airtime_objects(&refs, &t.layout, &p, rnd, MORE_FRACTION).map_err(|e| e.to_string())?;
    t.more_round = rnd;
    Ok(json!({"airtime": secs, "text": format!("Send more round {rnd}: {secs:.1} s of new packets ({:.0}% of K)",
                                               MORE_FRACTION * 100.0)}).to_string())
}

/// The whole signal as 16-bit stereo PCM (AudioTrack). Kept for the old screens: a long
/// transmission is read with signal_open / signal_read instead.
fn signal_pcm16(speaker: &str, level: f64, more: bool) -> Result<Vec<u8>, String> {
    // (its own reader, without the lock: a signal being played goes on)
    let (mut r, total) = open_reader(speaker, level, more)?;
    let mut out = Vec::with_capacity(total * 4);
    loop {
        let x = r.read(1 << 16)?;
        if x.is_empty() {
            break;
        }
        out.extend(pcm16_stereo(&x, speaker));
    }
    Ok(out)
}

/// The signal into a WAV file, piece by piece (ic::wav::write's format: mono for "both",
/// else stereo with one side silent). JSON {"bytes", "seconds"}. Its own reader, without
/// the lock (stability plan C5a: saving an hour of sound held it for the whole save, so
/// Send waited silently); a failed save leaves no half-written file.
fn signal_save(path: &str, speaker: &str, level: f64, more: bool) -> Result<String, String> {
    use std::io::Write;
    let (mut r, total) = open_reader(speaker, level, more)?;
    let ch: usize = if speaker == "both" { 1 } else { 2 };
    // a WAV file counts its bytes in 32 bits: at most 4 GB (12 h mono, 6 h stereo)
    let n = u32::try_from(total * ch * 2).ok().filter(|n| *n <= u32::MAX - 36).ok_or_else(|| {
        format!("{:.1} h of sound is too long for a WAV file (at most 4 GB)", total as f64 / FS / 3600.0)
    })?;
    let mut head = ic::wav::write(&[], FS as u32, speaker);
    head[4..8].copy_from_slice(&(36 + n).to_le_bytes());
    head[40..44].copy_from_slice(&n.to_le_bytes());
    let mut write = || -> Result<(), String> {
        let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?);
        f.write_all(&head).map_err(|e| e.to_string())?;
        loop {
            let x = r.read(1 << 16)?;
            if x.is_empty() {
                break;
            }
            f.write_all(&ic::wav::write(&x, FS as u32, speaker)[44..]).map_err(|e| e.to_string())?;
        }
        f.flush().map_err(|e| e.to_string())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    Ok(json!({"bytes": 44 + n as u64, "seconds": total as f64 / FS}).to_string())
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

/// For the receiver: the picture's parts as JSON for Kotlin's composer.
pub fn parts_json(layout: Option<&Layout>, objects: &std::collections::BTreeMap<u8, Vec<u8>>,
                  partial: &std::collections::BTreeMap<u8, (Vec<u8>, u32)>) -> Value {
    json!({"layout": layout.map(layout_json),
           "objects": objects.iter().map(|(o, d)| (o.to_string(), Value::String(B64.encode(d)))).collect::<serde_json::Map<_, _>>(),
           "partial": partial.iter().map(|(o, (d, n))| (o.to_string(), json!([B64.encode(d), n]))).collect::<serde_json::Map<_, _>>()})
}

// ---------------------------------------------------------------- the channel test (Channel screen)

/// The probe (ic::probe::make_probe, 12.8 s) as PCM16 stereo for the chosen speaker, at a level.
fn probe_pcm16(speaker: &str, level: f64) -> Vec<u8> {
    let x: Vec<f64> = ic::probe::make_probe().iter().map(|v| v * level).collect();
    pcm16_stereo(&x, speaker)
}

/// A recording of the probe -> the Channel screen's JSON: the path (response, noise, echo,
/// clock, level) and, per modem, the SNR its band measured against what it needs
/// (rx_status::need_db, the same marks as the receive SNR bar; E29).
fn probe_report(x: &[f64]) -> Result<String, String> {
    let r = ic::probe::analyze(x)?;
    let band = |b: &ic::probe::BandResult| json!({"name": b.name, "lo": b.band_hz.0, "hi": b.band_hz.1,
        "snr": b.snr_db, "sir": b.sir_db, "eff": b.effective_db});
    // the response on ~240 log-spaced points (enough for a plot, small for the screen)
    let mut resp = vec![];
    if r.freqs.len() > 1 {
        let (lo, hi) = (100f64.max(r.freqs[1]), r.sweep_hz.1);
        for k in 0..240 {
            let f = lo * (hi / lo).powf(k as f64 / 239.0);
            let i = r.freqs.partition_point(|&v| v < f).min(r.freqs.len() - 1);
            if r.response_db[i].is_finite() {
                resp.push(json!([r.freqs[i], r.response_db[i]]));
            }
        }
    }
    let mut modems = vec![];
    if let Some(table) = table()["modems"].as_object() {
        for (id, row) in table {
            if row["analog"].as_bool() == Some(true) {
                continue;
            }
            let profile = id.split('-').next().unwrap_or("");
            let Some(b) = r.bands.iter().find(|b| b.name == profile) else { continue };
            let Some(need) = ic::rx_status::need_db(id, ic::tx::default_fec(id)) else { continue };
            modems.push(json!({"id": id, "profile": profile, "need": need, "eff": b.effective_db,
                               "margin": b.effective_db - need}));
        }
    }
    Ok(json!({"clock_ppm": r.clock_ppm, "freq_offset_hz": r.freq_offset_hz, "peak_dbfs": r.rec_peak_dbfs,
              "clipped": r.clipped_samples, "noise_dbfs_3k": r.noise_dbfs_3k,
              "bands": r.bands.iter().map(band).collect::<Vec<_>>(),
              "extra_bands": r.extra_bands.iter().map(band).collect::<Vec<_>>(),
              "response": resp, "warnings": r.warnings, "modems": modems}).to_string())
}

/// A modem's net data rate (bit/s) with its defaults: the airtime added by 100 kB more of a
/// file (random bytes, no compression), so preambles and headers do not count. Ranks the
/// modems by speed whatever is being sent (the Channel verdict; a small picture's airtime is
/// all overhead and ranks nothing).
fn net_rate(modem: &str) -> Result<f64, String> {
    let p = params(modem)?;
    let time = |n: usize| -> Result<f64, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, args: Value, blobs: &[Vec<u8>]) -> Out {
        let v = args.as_array().unwrap().clone();
        call(name, &Args(&v), blobs).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn text(o: Out) -> String {
        match o {
            Out::Str(s) => s,
            Out::Bytes(_) => panic!("text expected"),
        }
    }

    fn bytes(o: Out) -> Vec<u8> {
        match o {
            Out::Bytes(b) => b,
            Out::Str(s) => panic!("bytes expected, got {s}"),
        }
    }

    /// Stability plan C5a, one test (the transmit state is one per process): the modem
    /// list's airtime (from the plan) == the built signal's; saving a WAV or making the
    /// whole signal while a signal is being played leaves the player reading on.
    /// The tests share the one transmit state (tx()): one at a time.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn build_sealed(modem: &str, repair_pct: f64, passphrase: &str) -> Vec<Vec<u8>> {
        run("build", json!([modem, "auto", 32, 0, repair_pct, false, passphrase, false, 0.0]), &[]);
        tx().objects.clone()
    }

    /// C6a: building again with the same content and passphrase sends the same bytes (the
    /// same image_id), whatever else changed; another passphrase or new content: new ones.
    #[test]
    fn sealed_content_kept_between_builds() {
        let _s = serial();
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 13 % 251) as u8).collect();
        run("encode_file", json!(["data.bin", false, "air-16qam", false]), &[data.clone()]);
        let a = build_sealed("air-16qam", -1.0, "secret");
        assert!(ic::crypto::is_sealed(&a[0]));
        assert_eq!(build_sealed("air-16qam", 40.0, "secret"), a, "other repair: same sealed bytes");
        let other = build_sealed("air-16qam", -1.0, "other");
        assert_ne!(other, a, "another passphrase");
        assert!(!ic::crypto::is_sealed(&build_sealed("air-16qam", -1.0, "")[0]), "plain build");
        // (the cache holds the last sealed build: "other")
        assert_eq!(build_sealed("air-16qam", -1.0, "other"), other, "after a plain build");
        let id = |o: &Vec<Vec<u8>>| ic::packet::make_image_id(&o.iter().map(|v| v.as_slice()).collect::<Vec<_>>());
        assert_eq!(id(&build_sealed("air-16qam", 10.0, "other")), id(&other));
        run("encode_file", json!(["data.bin", false, "air-16qam", false]), &[data]);
        assert_ne!(build_sealed("air-16qam", -1.0, "other"), other, "new content: sealed again");
    }

    /// A signal being played plays to its end when new content is chosen and built
    /// meanwhile (a picture's encoding finished after Build and Send: "signal_open first").
    #[test]
    fn new_content_does_not_stop_the_signal_being_played() {
        let _s = serial();
        let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        run("encode_file", json!(["a.bin", false, "air-16qam", false]), &[data.clone()]);
        run("build", json!(["air-16qam", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[]);
        let opened: Value = serde_json::from_str(&text(run("signal_open", json!(["left", 0.8, false]), &[]))).unwrap();
        let frames = opened["frames"].as_u64().unwrap() as usize;
        let mut got = bytes(run("signal_read", json!([4800]), &[])).len() / 4;
        // other content, built: the player reads on
        run("encode_file", json!(["b.bin", false, "narrow-bpsk", false]), &[data[..500].to_vec()]);
        got += bytes(run("signal_read", json!([4800]), &[])).len() / 4;
        run("build", json!(["narrow-bpsk", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[]);
        loop {
            let n = bytes(run("signal_read", json!([48000]), &[])).len() / 4;
            if n == 0 {
                break;
            }
            got += n;
        }
        assert_eq!(got, frames, "the first signal played to its end");
        // the next Send plays the new build
        let next: Value = serde_json::from_str(&text(run("signal_open", json!(["left", 0.8, false]), &[]))).unwrap();
        assert_ne!(next["frames"], opened["frames"]);
    }

    #[test]
    fn no_size_limit_by_modem_speed() {
        // E1: 2 MB on narrow-qpsk (the old limit of the slow modems: 1 MB) builds; only the
        // protocol's 255 objects refuse, with the most this modem carries in the message
        let _s = serial();
        let mut x = 0x2545_F491u32;
        let data: Vec<u8> = (0..2_000_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
        let o: Value = serde_json::from_str(&text(run("encode_file", json!(["big.bin", false, "narrow-qpsk", false]), &[data])))
            .unwrap();
        assert!(!o["size_text"].as_str().unwrap().contains("LARGE"), "{}", o["size_text"]);
        let plan: Value = serde_json::from_str(&text(run("build", json!(["narrow-qpsk", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[])))
            .unwrap();
        assert!(plan["airtime"].as_f64().unwrap() > 3600.0);
        // 60 MB of noise (zeros would shrink in zlib) > 59.01 MB = 255 x 2048 x 113 B
        let mut x = 1u32;
        let huge: Vec<u8> = (0..60_000_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
        let v = json!(["huge.bin", false, "narrow-qpsk", false]);
        let e = call("encode_file", &Args(v.as_array().unwrap()), &[huge]).err().unwrap();
        assert!(e.contains("too large") && e.contains("59.01 MB"), "{e}");
    }

    /// E2c: a build with FM compensation keeps its rescaling for Send (no second pass
    /// over the whole signal); a build without FM drops it. (The signal made with the
    /// kept value is the same: tx_stream::tests::known_fm_scale_gives_the_same_signal.)
    #[test]
    fn send_reuses_the_builds_fm_scale() {
        let _s = serial();
        let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        run("encode_file", json!(["d.bin", false, "narrow-bpsk", false]), &[data]);
        for fm in [true, false] {
            run("build", json!(["narrow-bpsk", "auto", 32, 0, -1.0, fm, "", false, 0.0]), &[]);
            let snap = tx().snapshot();
            assert_eq!(snap.fm_scale.is_some(), fm);
            let n = bytes(run("signal_pcm16", json!(["both", 0.8, false]), &[])).len();
            assert!(n > 0);
        }
    }

    /// E6: an SSTV build keeps no signal; what is read (the whole-signal call here) is the
    /// SSTV transmitter's signal, sample for sample, and as long as the build said.
    #[test]
    fn sstv_is_streamed() {
        let _s = serial();
        let m = ic::sstv::get_mode("robot-36").unwrap();
        let rgb: Vec<u8> = (0..m.width * m.height * 3).map(|i| (i % 251) as u8).collect();
        run("set_sstv", json!(["sstv-robot-36"]), &[rgb.clone()]);
        let plan: Value = serde_json::from_str(&text(run("build", json!(["sstv-robot-36", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[])))
            .unwrap();
        assert!(tx().analog_signal.is_empty() && tx().sstv_built);
        let want = ic::sstv::transmit(&rgb, m, FS as u32, true);
        assert_eq!((plan["airtime"].as_f64().unwrap() * FS).round() as usize, want.len());
        let got = bytes(run("signal_pcm16", json!(["both", 0.8, false]), &[]));
        let pcm: Vec<f64> = want.iter().map(|v| *v as f64 * 0.8).collect();
        assert_eq!(got, pcm16_stereo(&pcm, "both"));
    }

    #[test]
    fn analog_is_streamed() {
        let _s = serial();
        let (w, h) = (96, 64);
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 13 % 251) as u8).collect();
        run("set_analog", json!([w, h, false, 80]), &[rgb.clone()]);
        let plan: Value = serde_json::from_str(&text(run("build", json!(["air-analog", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[])))
            .unwrap();
        assert!(tx().analog_signal.is_empty() && tx().analog_built);
        let enc = ic::analog::encode(&ic::analog::image_to_groups(&rgb, w, h, false), w, h, false, 80).unwrap();
        let id = ic::analog::image_id(&enc.meta, &rgb, w, h);
        let want = ic::analog::transmit(enc, w, h, id).0;
        assert_eq!((plan["airtime"].as_f64().unwrap() * FS).round() as usize, want.len());
        let got = bytes(run("signal_pcm16", json!(["both", 0.8, false]), &[]));
        let pcm: Vec<f64> = want.iter().map(|v| v * 0.8).collect();
        assert_eq!(got, pcm16_stereo(&pcm, "both"));
        // the modem list's time is the built one, also in grey at another detail (it was
        // always colour at 50 %)
        for (grey, q) in [(false, 80), (true, 20)] {
            run("set_analog", json!([w, h, grey, q]), &[rgb.clone()]);
            let listed: f64 = text(run("airtime", json!(["air-analog"]), &[])).parse().unwrap();
            let plan: Value = serde_json::from_str(&text(run("build", json!(["air-analog", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[])))
                .unwrap();
            assert!((listed - plan["airtime"].as_f64().unwrap()).abs() < 1e-3, "grey {grey} q {q}");
        }
        // a digital build after it plays the digital signal, not the analog one
        run("encode_file", json!(["data.bin", false, "air-16qam", false]), &[vec![7u8; 3000]]);
        run("build", json!(["air-16qam", "auto", 32, 0, -1.0, false, "", false, 0.0]), &[]);
        assert!(!tx().analog_built && tx().analog.is_none());
    }

    #[test]
    fn airtime_and_readers() {
        let _s = serial();
        let data: Vec<u8> = (0..9000u32).map(|i| (i * 7 % 251) as u8).collect();
        for modem in ["air-16qam", "narrow-bpsk", "fsk4", "ultra-qpsk"] {
            run("encode_file", json!(["data.bin", false, modem, false]), &[data.clone()]);
            let listed: f64 = text(run("airtime", json!([modem]), &[])).parse().unwrap();
            let plan: Value = serde_json::from_str(&text(run("build", json!([modem, "auto", 32, 0, -1.0, false, "", false, 0.0]), &[])))
                .unwrap();
            let built = plan["airtime"].as_f64().unwrap();
            assert!((listed - built).abs() < 1e-3, "{modem}: listed {listed} s, built {built} s");
        }
        // a player reads a piece, a save and a whole-signal call run, the player goes on
        let opened: Value = serde_json::from_str(&text(run("signal_open", json!(["both", 0.8, false]), &[]))).unwrap();
        let frames = opened["frames"].as_u64().unwrap() as usize;
        let mut got = bytes(run("signal_read", json!([4800]), &[])).len() / 4;
        let path = std::env::temp_dir().join(format!("phonon_c5a_{}.wav", std::process::id()));
        let saved: Value = serde_json::from_str(&text(run("signal_save", json!([path.to_str().unwrap(), "both", 0.8, false]), &[])))
            .unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), saved["bytes"].as_u64().unwrap());
        assert_eq!(saved["bytes"].as_u64().unwrap(), 44 + 2 * frames as u64);
        let _ = std::fs::remove_file(&path);
        assert_eq!(bytes(run("signal_pcm16", json!(["both", 0.8, false]), &[])).len(), 4 * frames);
        loop {
            let n = bytes(run("signal_read", json!([48000]), &[])).len() / 4;
            if n == 0 {
                break;
            }
            got += n;
        }
        assert_eq!(got, frames, "the player read the whole signal");
        // a save that cannot be written leaves nothing and says why
        let bad = std::env::temp_dir().join("phonon_no_such_dir").join("x.wav");
        let v = json!([bad.to_str().unwrap(), "both", 0.8, false]);
        assert!(call("signal_save", &Args(v.as_array().unwrap()), &[]).is_err());
    }
}
