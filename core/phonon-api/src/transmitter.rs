//! A transmitter: the content to send (a picture, an analog / neural / SSTV picture, a
//! file), its build (the transmission planned: airtime, packets), and the signal read in
//! pieces while it plays, or saved into a WAV file. A long transmission is never in
//! memory as a whole: the digital, analog and SSTV signals are streamed as they are read.
//!
//! Threads: every call may come from any thread. The state is behind one lock, held only
//! to copy things in or out, never for the long work (stability plan C5a: coding every
//! packet of a big picture takes seconds; holding the lock meanwhile made the player's
//! reads wait and the sound had gaps). That work runs on a copy (Snapshot, build's copies).

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use phonon_core as ic;
use ic::header::Layout;
use serde::Serialize;

use crate::modems::{is_analog, params, sstv_mode, text};
use crate::serde_bytes::b64;
use crate::{invalid, io, state, Result, Station, FS, MORE_FRACTION};

/// Which content the state holds: every new Tx (set_picture, encode_file, ...: they all
/// start from Tx::default()) gets the next number. A build that ran without the lock
/// stores its result only if the content is still the one it started from.
#[derive(Clone, Copy, PartialEq)]
struct Generation(u64);

impl Default for Generation {
    fn default() -> Self {
        // (a counter, not state: only "equal or not" matters, across every transmitter)
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Generation(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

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
    /// a picture in strips (codec 3 or 4, `codec`): its stream, its layout (cols = 1 here: the
    /// objects are cut at build, for the modem's symbol size, [`strip_objects`]) and, for
    /// layout 5, its preview's stream
    strips: Option<(Arc<Vec<u8>>, Layout, Option<Arc<Vec<u8>>>, u8)>,
    /// the AV1 picture's RGB and quality: sealed or signed, it is sent whole as an .avif
    /// file, encoded at build (only then)
    av1_rgb: Option<(Arc<Vec<u8>>, f32)>,
    /// the black-and-white picture as a whole .jb2 file: sealed or signed, it is sent so
    jb2: Option<Arc<Vec<u8>>>,
    /// a file: (data, name, text, voice)
    file_src: Option<(Vec<u8>, String, bool, bool)>,
    /// the same file wrapped, as it goes out when neither sealed nor signed
    file_plain: Option<Arc<Vec<u8>>>,
    /// what goes out as a file (the wrapped file; after a sealed or signed build that build's
    /// bytes, a picture's too), None: a picture's own objects go out. Uncut: the cut belongs to the
    /// modem and the error correction chosen ([`file_objects`]), so it is made at build
    file_on_air: Option<Arc<Vec<u8>>>,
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
    /// the signal being played (open_signal / read_signal); saving and the whole-signal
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
    fn stream(&self, more: bool) -> Result<ic::tx_stream::TxStream> {
        let p = self.params.as_ref().ok_or_else(|| state("build first"))?;
        let round = if more { self.more_round } else { 0 };
        if more && round == 0 {
            return Err(state("build Send more first"));
        }
        let refs: Vec<&[u8]> = self.objects.iter().map(|o| o.as_slice()).collect();
        // the build's FM rescaling (a "Send more" round is another signal: its own pass)
        let known = if round == 0 { self.fm_scale } else { None };
        Ok(ic::tx_stream::TxStream::new_with_fm_scale(&refs, &self.layout, self.codec, p, round, MORE_FRACTION, known)
            .map_err(|e| e.to_string())?)
    }

    /// A reader of the signal (call it WITHOUT the lock: see Snapshot).
    fn open(self, speaker: &str, level: f64, more: bool) -> Result<(Reader, usize)> {
        let (source, total) = if let (Some((key, rgb)), false) = (self.sstv.clone(), more) {
            let m = ic::sstv::get_mode(&key).ok_or_else(|| invalid("unknown SSTV mode"))?;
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
    fn read(&mut self, frames: usize) -> Result<Vec<f64>> {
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

fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

// --- the results ---------------------------------------------------------------------------

/// What setting the content gave: its size on air, its parts, and for the analog, neural
/// and SSTV pictures what is sent and a preview.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ContentSet {
    /// encode_file only: [0, 0]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig: Option<[usize; 2]>,
    /// the size sent: [width, height] (a file: [0, 0]; set_picture: none, the shell knows it)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent: Option<[usize; 2]>,
    /// bytes on air (0: an analog / neural / SSTV picture)
    pub bytes: usize,
    /// the parts: (label, bytes)
    pub parts: Vec<(String, usize)>,
    /// one line about it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_text: Option<String>,
    /// PNG of what a receiver sees with no noise (JSON: base64; a file: "")
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "opt_b64")]
    pub preview: Option<Vec<u8>>,
    /// set_picture_av1 only: the bytes of the same picture in black and white (codec 4, its
    /// defaults), when it looks like a document and they are at least 1.5 times fewer: the
    /// app offers that codec
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bilevel_bytes: Option<usize>,
}

fn opt_b64<S: serde::Serializer>(b: &Option<Vec<u8>>, s: S) -> std::result::Result<S::Ok, S::Error> {
    b64(b.as_deref().unwrap_or(&[]), s)
}

/// The neural picture's preview made later (set_neural with defer).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NeuralPreview {
    /// PNG (JSON: base64)
    #[serde(serialize_with = "b64")]
    pub preview: Vec<u8>,
    pub seconds: f64,
}

/// What to build: the build's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildOptions {
    pub modem: String,
    /// "" / "auto": the modem's default; else an LDPC code (ldpc, ldpc23, ldpc12)
    pub fec: String,
    pub depth: usize,
    /// repair packets, % of K; negative: the modem's default
    pub repair_pct: f64,
    /// FM pre-emphasis compensation (a radio's FM path)
    pub fm_comp: bool,
    /// "": not encrypted
    pub passphrase: String,
    /// signed with the station's key
    pub sign: bool,
    /// a tone before the signal for a radio's VOX, seconds (not for ultra)
    pub lead_in_s: f64,
    /// the end sound after an audible M-FSK transmission (on by default; core tx::end_sound)
    pub end_sound: bool,
    /// redundancy version of the codewords (PROTOCOL 7.2): 0 = the transmission itself;
    /// 1..3 = a repeat with other bits of the same code (5G NR codes only). No app UI yet.
    pub rv: u8,
}

impl BuildOptions {
    /// The modem's defaults: not encrypted, not signed.
    pub fn new(modem: &str) -> BuildOptions {
        BuildOptions { modem: modem.to_string(), fec: "auto".into(), depth: 0, repair_pct: -1.0,
                       fm_comp: false, passphrase: String::new(), sign: false, lead_in_s: 0.0, end_sound: true, rv: 0 }
    }
}

/// The transmission planned.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BuildReport {
    /// seconds on air
    pub airtime: f64,
    /// the lines the transmit screen shows
    pub text: String,
    /// per object: (obj, label, K source packets, N packets sent)
    pub rows: Vec<(usize, String, usize, usize)>,
    /// per block: (start s, end s, its packets [obj, esi])
    pub blocks: Vec<(f64, f64, Vec<[usize; 2]>)>,
    /// the interleaving depth used (codewords per block of the main part; "auto" resolved),
    /// 0 when nothing was planned: the transmit screen shows what "Auto" chose
    pub depth: usize,
}

/// A "Send more" round planned.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MoreReport {
    pub airtime: f64,
    pub text: String,
    /// per block of the round: (start s, end s, its packets [obj, esi]), as BuildReport's
    /// (the transmit screen's packet strip follows the round with them)
    pub blocks: Vec<(f64, f64, Vec<[usize; 2]>)>,
}

/// A signal opened for reading.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SignalInfo {
    pub frames: usize,
    pub seconds: f64,
}

/// A signal saved into a WAV file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SavedSignal {
    pub bytes: u64,
    pub seconds: f64,
}

// --- the transmitter -------------------------------------------------------------------------

#[derive(Default)]
pub struct Transmitter {
    state: Mutex<Tx>,
}

/// A picture's stream of strips cut into objects for `symbol_size` (as a file's bytes,
/// filedata::split: at most 2048 symbols each, nearly equal) and its layout (cols = their
/// number; the header has 4 bits for it, PROTOCOL 10.1); layout 5: the preview as object 0
/// before them (PROTOCOL 10.2).
fn strip_objects(stream: &[u8], l: Layout, preview: Option<&[u8]>, symbol_size: usize) -> Result<(Layout, Vec<Vec<u8>>)> {
    let objects = ic::filedata::split(stream, symbol_size).filter(|o| o.len() <= 15)
        .ok_or_else(|| invalid(format!("the picture ({} bytes) is too big for this modem: lower its quality or size",
                                       stream.len())))?;
    let l = Layout { cols: objects.len() as u8, ..l };
    Ok((l, preview.map(|p| p.to_vec()).into_iter().chain(objects).collect()))
}

/// A file's bytes (wrapped, maybe signed or sealed) cut into objects for `symbol_size`
/// (PROTOCOL 11.1: at most 2048 symbols each), and the layout.
fn file_objects(bytes: &[u8], symbol_size: usize) -> Result<(Layout, Vec<Vec<u8>>)> {
    let objects = ic::filedata::cut(bytes, symbol_size).map_err(|e| e.to_string())?;
    Ok((file_layout(objects.len()), objects))
}

/// The layout of a file of `n` objects (filedata::cut gives at most 255).
pub(crate) fn file_layout(n: usize) -> Layout {
    Layout { mode: ic::picture::LAYOUT_FILE, width: n as u16, height: 0, cols: 1, rows: 1 }
}

impl Transmitter {
    pub fn new() -> Transmitter {
        Transmitter::default()
    }

    fn tx(&self) -> MutexGuard<'_, Tx> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A reader of the current signal, made without holding the lock.
    fn open_reader(&self, speaker: &str, level: f64, more: bool) -> Result<(Reader, usize)> {
        let snap = self.tx().snapshot();
        snap.open(speaker, level, more)
    }

    /// A picture to send: `layout` (from picture_plan), its objects in object order, the
    /// whole picture as one WebP (sent as a file when sealed or signed).
    /// EXPERIMENT (the next format): the header says only how many tiles and their bytes together, so they go
    /// equally long, filled up with zeros (a WebP file says its own length, a decoder stops there).
    pub fn set_picture(&self, l: Layout, mut objects: Vec<Vec<u8>>, whole_webp: Vec<u8>) -> Result<ContentSet> {
        if let Some(why) = l.problem() {
            return Err(invalid(why));
        }
        let n = ic::receiver::n_objects(&l);
        if objects.len() != n {
            return Err(invalid(format!("{n} objects + the whole picture expected, got {}", objects.len() + 1)));
        }
        let tiles = &mut objects[usize::from(l.mode == ic::picture::LAYOUT_PREVIEW)..];
        let longest = tiles.iter().map(|o| o.len()).max().unwrap_or(0);
        tiles.iter_mut().for_each(|o| o.resize(longest, 0));
        let parts: Vec<(String, usize)> = objects.iter().enumerate()
            .map(|(o, b)| (ic::picture::object_label(Some(&l), o), b.len())).collect();
        let bytes: usize = objects.iter().map(|o| o.len()).sum();
        self.tx().replace(Tx { layout: l, objects: objects.clone(), codec: ic::packet::CODEC_WEBP,
                               plain: Some((l, objects, ic::packet::CODEC_WEBP)), whole_webp: Some(whole_webp),
                               ..Tx::default() });
        Ok(ContentSet { bytes, parts, ..ContentSet::default() })
    }

    /// An AV1 picture to send (codec 3, av1_picture): RGB at w x h, quality 1..100 (the
    /// encoder's scale; no size search), `strips` strips (1..15: more = a lost piece costs
    /// fewer rows, the bytes grow a little). Encoded once, here (all cores, a strip each);
    /// the preview is the stream decoded. `preview`: layout 5, a quarter-size picture of
    /// ~2.5 % of the bytes sent first with as much again in repair (PROTOCOL 10.2, DESIGN
    /// E51: something to show when the transmission does not complete).
    pub fn set_picture_av1(&self, rgb: &[u8], w: usize, h: usize, quality: f32, strips: usize, preview: bool)
                           -> Result<ContentSet> {
        if rgb.len() != w * h * 3 {
            return Err(invalid("RGB size does not match"));
        }
        let mode = if preview { ic::picture::LAYOUT_STREAM_PREVIEW } else { ic::picture::LAYOUT_STREAM };
        let problem = ic::header::layout_problem(mode, w as u32, h as u32);
        if !problem.is_empty() || !ic::av1_picture::strips_valid(h, strips) || !(1.0..=100.0).contains(&quality) {
            return Err(invalid(format!("an AV1 picture {w}x{h} in {strips} strips at quality {quality}: {problem}")));
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let stream = ic::av1_picture::encode(rgb, w, h, quality, strips, threads).map_err(invalid)?;
        let pic = ic::av1_picture::decode(&stream, w, h, strips).map_err(invalid)?;
        let pre = if preview {
            // (the header has 13 bits for its length)
            let target = ((stream.len() as f64 * ic::av1_picture::PREVIEW_SHARE).ceil() as usize).min(ic::header::MAX_FIRST as usize);
            Some(ic::av1_picture::encode_preview(rgb, w, h, target).map_err(invalid)?)
                // (a detailed 8K picture's is over it even at the lowest quality: the picture goes without one)
                .filter(|p| p.len() <= ic::header::MAX_FIRST as usize)
        } else {
            None
        };
        let mode = if pre.is_some() { mode } else { ic::picture::LAYOUT_STREAM };
        let l = Layout { mode, width: w as u16, height: h as u16, cols: 1, rows: strips as u8 };
        let stream_len = stream.len();
        let bytes = stream_len + pre.as_ref().map_or(0, |p| p.len());
        // (one look over the pixels; the second encoding, milliseconds, only for a document)
        let bilevel_bytes = if ic::bilevel_picture::looks_like_document(rgb, w, h) {
            let n = if ic::av1_picture::strips_valid(h, 8) { 8 } else { 1 };
            let b = ic::bilevel_picture::threshold(rgb, w, h, ic::bilevel_picture::Threshold::default());
            Some(ic::bilevel_picture::encode(&b, n).map_err(invalid)?.len()).filter(|bw| bw * 3 <= bytes * 2)
        } else {
            None
        };
        let mut parts = Vec::new();
        if let Some(p) = &pre {
            parts.push(("preview".to_string(), p.len()));
        }
        parts.push(("picture".to_string(), stream.len()));
        let with = pre.as_ref().map_or(String::new(), |p| format!(" + preview {}", ic::filedata::describe_size(p.len())));
        self.tx().replace(Tx { layout: l, codec: ic::packet::CODEC_AV1,
                               strips: Some((Arc::new(stream), l, pre.map(Arc::new), ic::packet::CODEC_AV1)),
                               av1_rgb: Some((Arc::new(rgb.to_vec()), quality)), ..Tx::default() });
        Ok(ContentSet { sent: Some([w, h]), bytes, parts,
                        size_text: Some(format!("AV1 picture {w}x{h}, {strips} strip(s), quality {quality:.0}: {}{with}",
                                                ic::filedata::describe_size(stream_len))),
                        preview: Some(ic::image::png_rgb(&pic.rgb, w, h)?), bilevel_bytes, ..ContentSet::default() })
    }

    /// A black-and-white picture to send (codec 4, bilevel_picture): RGB at w x h made black
    /// and white by `t`, lossless from there; `strips` as [`Self::set_picture_av1`]. The
    /// preview is the stream decoded.
    pub fn set_picture_bilevel(&self, rgb: &[u8], w: usize, h: usize, t: ic::bilevel_picture::Threshold, strips: usize)
                               -> Result<ContentSet> {
        if rgb.len() != w * h * 3 {
            return Err(invalid("RGB size does not match"));
        }
        let mode = ic::picture::LAYOUT_STREAM;
        let problem = ic::header::layout_problem(mode, w as u32, h as u32);
        if !problem.is_empty() || !ic::av1_picture::strips_valid(h, strips) || !(1..=50).contains(&t.dark) {
            return Err(invalid(format!("a black-and-white picture {w}x{h} in {strips} strips at {} %: {problem}", t.dark)));
        }
        let b = ic::bilevel_picture::threshold(rgb, w, h, t);
        let stream = ic::bilevel_picture::encode(&b, strips).map_err(invalid)?;
        let pic = ic::bilevel_picture::decode(&stream, w, h, strips).map_err(invalid)?;
        let l = Layout { mode, width: w as u16, height: h as u16, cols: 1, rows: strips as u8 };
        let bytes = stream.len();
        self.tx().replace(Tx { layout: l, codec: ic::packet::CODEC_BILEVEL,
                               strips: Some((Arc::new(stream), l, None, ic::packet::CODEC_BILEVEL)),
                               jb2: Some(Arc::new(ic::jbig2::to_file(&b))), ..Tx::default() });
        Ok(ContentSet { sent: Some([w, h]), bytes, parts: vec![("picture".to_string(), bytes)],
                        size_text: Some(format!("Black-and-white picture {w}x{h}, {strips} strip(s): {}",
                                                ic::filedata::describe_size(bytes))),
                        preview: Some(ic::image::png_rgb(&pic.rgb, w, h)?), ..ContentSet::default() })
    }

    /// An analog picture to send: RGB bytes at w x h; grey; quality = the detail kept, %.
    pub fn set_analog(&self, rgb: Vec<u8>, w: usize, h: usize, grey: bool, quality: u32) -> Result<ContentSet> {
        if rgb.len() != w * h * 3 {
            return Err(invalid("RGB size does not match"));
        }
        let problem = ic::header::layout_problem(ic::picture::LAYOUT_IMAGE, w as u32, h as u32);
        if !problem.is_empty() {
            return Err(invalid(problem));
        }
        // encoded once, here (a build only streams it out: E5)
        let mut enc = ic::analog::encode(&ic::analog::image_to_groups(&rgb, w, h, grey), w, h, grey, quality)
            .map_err(|e| e.to_string())?;
        let preview = ic::image::png_rgb(&ic::analog::picture_from_groups(&enc.preview_groups, w, h, grey), w, h)?;
        enc.preview_groups = Vec::new(); // (as big as the grid, needed only for the preview)
        let image_id = ic::analog::image_id(&enc.meta, &rgb, w, h);
        drop(rgb);
        let src = AnalogSrc { enc: Arc::new(enc), image_id, w, h, grey, quality };
        self.tx().replace(Tx { layout: Layout { mode: ic::picture::LAYOUT_IMAGE, width: w as u16, height: h as u16, cols: 1, rows: 1 },
                               analog: Some(src), ..Tx::default() });
        Ok(ContentSet { sent: Some([w, h]), size_text: Some(analog_note(w, h, grey, quality)), preview: Some(preview),
                        ..ContentSet::default() })
    }

    /// A neural picture (RGB at w x h). The picture is centre-cropped to multiples of 16,
    /// the encoder network turns it into values; the preview is the decoder on those
    /// values without noise (what a receiver sees at a high SNR). defer_preview (stability
    /// plan E4a): the preview is the cropped picture itself, and [`Self::neural_preview`]
    /// makes the decoder's later: it is 2/3 of the time (480p: ~3.5 s on a PC, 3-5x that
    /// on a phone), and Send waited for it.
    pub fn set_neural(&self, modem: &str, rgb: &[u8], w: usize, h: usize, defer_preview: bool) -> Result<ContentSet> {
        if rgb.len() != w * h * 3 || !ic::jscc::is_neural(modem) {
            return Err(invalid("RGB size does not match, or not a neural modem"));
        }
        let (fw, fh) = ic::jscc::fit_size(w, h);
        if !ic::jscc::size_ok(fw, fh) {
            // (the networks' memory grows with the area: a bigger one could kill the app)
            return Err(invalid(format!("a neural picture is at most {}x{} (480p): choose 480p or smaller, not {fw}x{fh}",
                                       ic::jscc::MAX_LONG, ic::jscc::MAX_SHORT)));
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
        let cropped: Option<Vec<u8>> = defer_preview
            .then(|| (0..fw * fh * 3).map(|i| (img[(i % 3) * plane + i / 3] * 255.0).round() as u8).collect());
        let net = crate::nets::net_of(modem);
        let t0 = std::time::Instant::now();
        let (_, lat) = crate::nets::run(&format!("{net}_enc"), [1, 3, fh, fw], img)?;
        let values = ic::jscc::values_from_latent(&lat, ic::jscc::channels(modem).unwrap_or(16));
        let te = t0.elapsed().as_secs_f64();
        let preview = if defer_preview {
            cropped.unwrap_or_default()
        } else {
            ic::jscc::picture(modem, fw, fh, &values, &vec![1e4; values.len()])
        };
        let secs = ic::jscc::airtime(modem, fw, fh);
        // V2 = the newer model (h16), V1 = the older (c16): the names the app shows
        let ver = if net == "h16" { "V2" } else { "V1" };
        let times = if defer_preview { format!("encoder {te:.1} s on this device") }
                    else { format!("encoder {te:.1} s, preview {:.1} s on this device", t0.elapsed().as_secs_f64() - te) };
        let note = format!("neural picture {ver} ({net}, DeepJSCC): {fw}x{fh},{secs:.1} s on air; the quality falls \
                            gradually with noise ({times})");
        self.tx().replace(Tx { layout: Layout { mode: ic::picture::LAYOUT_IMAGE, width: fw as u16, height: fh as u16, cols: 1, rows: 1 },
                               neural: Some((modem.to_string(), values, fw, fh)), ..Tx::default() });
        Ok(ContentSet { sent: Some([fw, fh]), size_text: Some(note),
                        preview: Some(ic::image::png_rgb(&preview, fw, fh)?), ..ContentSet::default() })
    }

    /// The neural picture's preview: the decoder on the encoder's values without noise
    /// (E4a), made without the lock. The shell checks that its content did not change
    /// meanwhile (this decodes the values the transmitter held when called).
    pub fn neural_preview(&self) -> Result<NeuralPreview> {
        let (modem, values, w, h) = self.tx().neural.clone().ok_or_else(|| state("no neural picture"))?;
        let t0 = std::time::Instant::now();
        let preview = ic::jscc::picture(&modem, w, h, &values, &vec![1e4; values.len()]);
        Ok(NeuralPreview { preview: ic::image::png_rgb(&preview, w, h)?, seconds: t0.elapsed().as_secs_f64() })
    }

    /// A classic SSTV picture ("sstv-<key>"; RGB at the mode's size), kept for build.
    pub fn set_sstv(&self, modem: &str, rgb: Vec<u8>) -> Result<ContentSet> {
        let m = sstv_mode(modem)?;
        if rgb.len() != m.width * m.height * 3 {
            return Err(invalid("RGB size does not match the SSTV mode"));
        }
        let preview = ic::image::png_rgb(&rgb, m.width, m.height)?;
        self.tx().replace(Tx { layout: Layout { mode: ic::picture::LAYOUT_IMAGE, width: m.width as u16, height: m.height as u16,
                                                cols: 1, rows: 1 },
                               sstv: Some((m.key.to_string(), rgb)), ..Tx::default() });
        Ok(ContentSet { sent: Some([m.width, m.height]),
                        size_text: Some(format!("SSTV {}: {}x{}, {:.1} s on air", m.name, m.width, m.height, m.seconds() + 0.91)),
                        preview: Some(preview), ..ContentSet::default() })
    }

    /// A file (or a text, or a voice message: an Ogg Opus file) to send with `modem`.
    pub fn encode_file(&self, data: &[u8], name: &str, is_text: bool, modem: &str, is_voice: bool) -> Result<ContentSet> {
        use ic::filedata::describe_size;
        let data = if is_voice { ic::ogg::compact_ogg(data) } else { data.to_vec() }; // Android's recorder: one Ogg page per packet
        let p = params(if is_analog(modem) { "air-16qam" } else { modem })?;
        let wrapped = Arc::new(ic::filedata::seal_wrapped(&data, name, is_text, is_voice, false,
                                                          &ic::filedata::Seal { passphrase: None, signer: None })
            .map_err(|e| e.to_string())?);
        // (the parts with this modem's own code; a build cuts for the code chosen then)
        let n_parts = ic::filedata::cut_refs(&wrapped, p.symbol_size()).map_err(|e| e.to_string())?.len();
        let on_air = wrapped.len();
        let what = if is_text { "Text message".to_string() } else if is_voice { "Voice message".to_string() }
                   else { ic::filedata::safe_name(name) };
        let mut text = format!("{what}: {}, on air {}{}, {} part(s)", describe_size(data.len()), describe_size(on_air),
                               if on_air < data.len() { " (zlib)" } else { "" }, n_parts);
        // (no size limit by modem speed any more, E1: the app warns of a long airtime itself)
        if is_analog(modem) {
            text += "\nThe analog modems carry pictures only: choose a digital modem.";
        }
        self.tx().replace(Tx { layout: file_layout(n_parts), codec: ic::packet::CODEC_FILE,
                               file_plain: Some(wrapped.clone()), file_on_air: Some(wrapped),
                               file_src: Some((data, name.to_string(), is_text, is_voice)), ..Tx::default() });
        Ok(ContentSet { orig: Some([0, 0]), sent: Some([0, 0]), bytes: on_air, size_text: Some(text), preview: Some(vec![]),
                        ..ContentSet::default() })
    }

    /// Seconds on air of the content set last with `modem` and its default settings,
    /// without building the sound: the transmit list shows it for every modem (ROADMAP
    /// 21). SSTV: the mode's fixed time; analog: its own formula, for the analog picture
    /// set last (its grey / detail), else for the digital picture's size at the default
    /// detail.
    pub fn airtime(&self, modem: &str) -> Result<f64> {
        self.airtime_with(modem, "auto", 0, -1.0)
    }

    /// [`airtime`](Self::airtime) with the build's own choices, read as `build` reads them:
    /// `fec` "" / "auto" = the modem's own, `depth` 0 = auto, `repair_pct` < 0 = auto. The
    /// transmit list shows the chosen modem's time with them (the author, 2026-12-20: a
    /// changed FEC did not change the list).
    pub fn airtime_with(&self, modem: &str, fec: &str, depth: usize, repair_pct: f64) -> Result<f64> {
        if modem.starts_with("sstv-") {
            return Ok(sstv_mode(modem)?.seconds() + 0.91);
        }
        let t = self.tx();
        if ic::jscc::is_neural(modem) {
            let (w, h) = (t.layout.width as usize, t.layout.height as usize);
            if w == 0 || h == 0 || t.layout.mode != ic::picture::LAYOUT_IMAGE {
                return Err(invalid("neural modems carry pictures only"));
            }
            return Ok(ic::jscc::airtime(modem, w, h));
        }
        if is_analog(modem) {
            if let Some(a) = &t.analog {
                return ic::analog::airtime(a.w, a.h, a.grey, a.quality).ok_or_else(|| state("no picture"));
            }
            let (w, h) = (t.layout.width as usize, t.layout.height as usize);
            return ic::analog::airtime(w, h, false, 50).ok_or_else(|| state("no picture"));
        }
        let p = ic::tx::TxParams::new(modem, if fec.is_empty() || fec == "auto" { None } else { Some(fec) }, Some(depth),
                                      if repair_pct < 0.0 { None } else { Some(repair_pct / 100.0) })
            .ok_or_else(|| invalid(format!("unknown modem or FEC: {modem}, {fec}")))?;
        // a picture in strips: its objects for this modem's symbol size
        let strips = match &t.strips {
            Some((stream, l, pre, _)) => Some(strip_objects(stream, *l, pre.as_deref().map(|v| v.as_slice()), p.symbol_size())?),
            None => None,
        };
        let (layout, refs): (Layout, Vec<&[u8]>) = match (&strips, &t.file_on_air) {
            (Some((l, o)), _) => (*l, o.iter().map(|v| v.as_slice()).collect()),
            // a file: cut for this modem and code, as build cuts it (slices: nothing copied)
            (None, Some(bytes)) => {
                let refs = ic::filedata::cut_refs(bytes, p.symbol_size()).map_err(|e| e.to_string())?;
                (file_layout(refs.len()), refs)
            }
            (None, None) => (t.layout, t.objects.iter().map(|v| v.as_slice()).collect()),
        };
        if refs.is_empty() {
            return Err(state("nothing to send yet"));
        }
        // from the plan only (the packet order), nothing coded: milliseconds, where the whole
        // signal's plan took seconds for a big picture, for every modem of the list, under the
        // lock (stability plan C5a; equal to the signal's length: tx_stream's test)
        Ok(ic::tx::airtime_objects(&refs, &layout, &p, 0, MORE_FRACTION).map_err(|e| e.to_string())?)
    }

    /// Plan the transmission of the content set last (the audio is streamed when played or
    /// saved). `station`: its key signs (o.sign).
    pub fn build(&self, o: &BuildOptions, station: &Station) -> Result<BuildReport> {
        let modem = o.modem.as_str();
        let lead_in = o.lead_in_s;
        // The content, copied: the work below (coding every packet, sealing, an analog or SSTV
        // signal) runs without the lock; `store` keeps the result only if the content is still
        // the same (stability plan C5a).
        let (generation, sstv, neural, analog_src, plain, whole_webp, file_src, file_plain, sealed_before, strips, av1_rgb, jb2) = {
            let t = self.tx();
            (t.generation, t.sstv.clone(), t.neural.clone(), t.analog.clone(), t.plain.clone(), t.whole_webp.clone(),
             t.file_src.clone(), t.file_plain.clone(), t.sealed.clone(), t.strips.clone(), t.av1_rgb.clone(), t.jb2.clone())
        };
        let store = |f: &mut dyn FnMut(&mut Tx)| -> Result<()> {
            let mut t = self.tx();
            if t.generation != generation {
                return Err(state("the picture or file changed while building: build again"));
            }
            t.sstv_built = false; // (set again by an SSTV build)
            t.analog_built = false; // (and by an analog one)
            f(&mut t);
            t.more_round = 0;
            // (a signal being played plays on: its reader has its own copy; the next Send
            // opens the new build)
            Ok(())
        };
        let empty = |airtime: f64, text: String| BuildReport { airtime, text, rows: vec![], blocks: vec![], depth: 0 };
        if modem.starts_with("sstv-") {
            let m = sstv_mode(modem)?;
            let (key, rgb) = sstv.filter(|(k, _)| k == m.key).ok_or_else(|| state("choose the picture again for this SSTV mode"))?;
            let m = ic::sstv::get_mode(&key).ok_or_else(|| invalid("unknown SSTV mode"))?;
            // made while it is read (E6): a slow mode is minutes of audio
            let secs = ic::sstv::SstvStream::new(rgb, m, FS as u32, true).total_samples() as f64 / FS;
            store(&mut |t: &mut Tx| {
                t.analog_signal = Arc::default();
                t.params = None;
                t.fm_scale = None;
                t.sstv_built = true;
            })?;
            return Ok(empty(secs, format!("Airtime {secs:.1} s\nClassic SSTV {} ({}), {}x{}, VIS {:#x}\n{}",
                                          m.name, m.family, m.width, m.height, m.vis,
                                          "Analog FM 1500-2300 Hz: MMSSTV, QSSTV, slowrx, Robot36 receive it")));
        }
        let analog = is_analog(modem);
        if (!o.passphrase.is_empty() || o.sign) && analog {
            return Err(invalid("the analog modems cannot be encrypted or signed: choose a digital modem"));
        }
        if ic::jscc::is_neural(modem) {
            let (m, values, w, h) = neural.filter(|n| n.0 == modem)
                .ok_or_else(|| state("the neural modems carry pictures only: choose a picture (again, for this modem)"))?;
            let (sig, _) = ic::jscc::transmit(&m, &values, w, h)?;
            let secs = sig.len() as f64 / FS;
            // a neural signal: kept whole (its pictures are small: 480p at most)
            let mut sig = Some(sig);
            store(&mut |t: &mut Tx| {
                t.analog_signal = Arc::new(sig.take().unwrap_or_default());
                t.params = None;
                t.fm_scale = None;
            })?;
            return Ok(empty(secs, format!("Airtime {secs:.1} s\nNeural picture {w}x{h}\n{}", text(modem, "info"))));
        }
        if analog {
            let a = analog_src.ok_or_else(|| state("the analog modems carry pictures only: choose a picture"))?;
            let (w, h, grey, q) = (a.w, a.h, a.grey, a.quality);
            // made while it is read (E5): the build only measures it
            let secs = ic::analog::AnalogStream::new(ic::analog::MODEM, a.enc, w, h, a.image_id).total_samples() as f64 / FS;
            store(&mut |t: &mut Tx| {
                t.analog_signal = Arc::default();
                t.params = None;
                t.fm_scale = None;
                t.analog_built = true;
            })?;
            return Ok(empty(secs, format!("Airtime {secs:.1} s\n{}\n{}", analog_note(w, h, grey, q), text(modem, "description"))));
        }
        let fec = o.fec.as_str();
        let mut p = ic::tx::TxParams::new(modem, if fec.is_empty() || fec == "auto" { None } else { Some(fec) },
                                          Some(o.depth), if o.repair_pct < 0.0 { None } else { Some(o.repair_pct / 100.0) })
            .ok_or_else(|| invalid(format!("unknown modem or FEC: {modem}, {fec}")))?;
        p.fm_emphasis_comp = o.fm_comp;
        p.lead_in_s = if modem.starts_with("ultra-") { 0.0 } else { lead_in };
        p.end_sound = o.end_sound;
        p.set_rv(o.rv).map_err(invalid)?;
        let s = if o.sign { Some(station.signer()?) } else { None };
        // a picture in strips and a file: cut here, for the symbol size of the code chosen (until
        // TX-28 a plain file kept the cut for the modem's own code: with a stronger one its objects
        // had up to 2828 symbols, over the 2048 of PROTOCOL 11.1; audit a3-R1)
        let plain = match (strips, &file_plain) {
            (Some((stream, l, pre, codec)), _) => {
                let (l, objects) = strip_objects(&stream, l, pre.as_deref().map(|v| v.as_slice()), p.symbol_size())?;
                Some((l, objects, codec))
            }
            (None, Some(bytes)) => {
                let (l, objects) = file_objects(bytes, p.symbol_size())?;
                Some((l, objects, ic::packet::CODEC_FILE))
            }
            (None, None) => plain,
        };
        let (mut layout, mut objects, mut codec) = plain.ok_or_else(|| state("nothing to send: choose a picture or a file"))?;
        let mut sealed_now = None;
        let mut file_on_air = file_plain;
        let passphrase = o.passphrase.as_str();
        if !passphrase.is_empty() || s.is_some() {
            // always from the plain content (a build without encryption after one with); the
            // bytes sealed before when nothing they were made from changed (C6a)
            let key = SealKey { generation, passphrase: (!passphrase.is_empty()).then(|| ic::crypto::passphrase_digest(passphrase)),
                                signer: s.as_ref().map(|s| (s.callsign.clone(), s.public_key())) };
            let blob = match sealed_before.filter(|(k, _)| *k == key) {
                Some((_, blob)) => blob,
                None => {
                    let seal = ic::filedata::Seal { passphrase: key.passphrase.map(|_| passphrase),
                                                    signer: s.as_ref().map(|s| (s, now())) };
                    Arc::new(if codec == ic::packet::CODEC_WEBP {
                        let webp = whole_webp.ok_or_else(|| state("the whole picture is missing"))?;
                        ic::filedata::seal_wrapped(&webp, "picture.webp", false, false, true, &seal)
                    } else if codec == ic::packet::CODEC_AV1 {
                        // whole (a sealed file arrives whole or not at all: strips would buy
                        // nothing), as a real .avif any viewer opens (DECISIONS E9)
                        let (rgb, q) = av1_rgb.ok_or_else(|| state("the AV1 picture is missing"))?;
                        let avif = ic::av1_picture::encode_avif(&rgb, layout.width as usize, layout.height as usize, q)
                            .map_err(invalid)?;
                        ic::filedata::seal_wrapped(&avif, "picture.avif", false, false, true, &seal)
                    } else if codec == ic::packet::CODEC_BILEVEL {
                        // whole too, as a .jb2 (DECISIONS E12)
                        let jb2 = jb2.ok_or_else(|| state("the black-and-white picture is missing"))?;
                        ic::filedata::seal_wrapped(&jb2, "picture.jb2", false, false, true, &seal)
                    } else {
                        let (data, name, text, voice) = file_src.ok_or_else(|| state("the file is missing"))?;
                        ic::filedata::seal_wrapped(&data, &name, text, voice, false, &seal)
                    }.map_err(|e| e.to_string())?)
                }
            };
            (layout, objects) = file_objects(&blob, p.symbol_size())?;
            codec = ic::packet::CODEC_FILE;
            file_on_air = Some(blob.clone());
            sealed_now = Some((key, blob));
        }
        let payload: usize = objects.iter().map(|o| o.len()).sum();
        let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
        // the plan only: the audio is streamed when played or saved (open_signal / save_signal)
        let stream = ic::tx_stream::TxStream::new(&refs, &layout, codec, &p, 0, MORE_FRACTION).map_err(|e| e.to_string())?;
        let airtime = stream.total_samples() as f64 / FS;
        let sent = ic::tx::sent_params(&refs, &layout, &p); // (a short content: a shallower block)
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
                           sent.label(), timeline.len(), n_of.values().sum::<usize>(), k_of.values().sum::<usize>());
        let rows = k_of.iter().map(|(&o, &k)| (o, ic::picture::object_label(Some(&layout), o), k, n_of[&o])).collect();
        let blocks = timeline.iter().map(|b| (b.start as f64 / FS, b.end as f64 / FS,
                                              b.packets.iter().map(|&(o, e)| [o, e]).collect())).collect();
        let fm_scale = stream.fm_scale();
        let depth = sent.depth;
        drop(stream);
        let mut kept = Some((layout, objects, codec, p, sealed_now, file_on_air));
        store(&mut |t: &mut Tx| {
            let (layout, objects, codec, p, sealed_now, file_on_air) = kept.take().expect("stored once");
            if sealed_now.is_some() {
                t.sealed = sealed_now; // (a plain build keeps it: sealing again later reuses it)
            }
            t.layout = layout;
            t.objects = objects;
            t.file_on_air = file_on_air;
            t.codec = codec;
            t.analog_signal = Arc::default();
            t.params = Some(p);
            t.fm_scale = fm_scale;
        })?;
        Ok(BuildReport { airtime, text, rows, blocks, depth })
    }

    /// A "Send more" round: its airtime and its blocks from the plan (no packet coded:
    /// quick; the signal is made when played).
    pub fn build_more(&self, round: usize) -> Result<MoreReport> {
        // the content copied, the plan made without the lock (RULES 1; as open_reader)
        let (generation, layout, objects, codec, p) = {
            let t = self.tx();
            (t.generation, t.layout, t.objects.clone(), t.codec, t.params.clone().ok_or_else(|| state("build first"))?)
        };
        let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
        // the plan only (the packets of each block and where it is on air). A known FM
        // rescaling skips its pass over the whole signal: it scales the samples, not where
        // the blocks are (the played round makes its own, Tx::stream)
        let stream = ic::tx_stream::TxStream::new_with_fm_scale(&refs, &layout, codec, &p, round, MORE_FRACTION, Some(1.0))
            .map_err(|e| e.to_string())?;
        let secs = stream.total_samples() as f64 / FS;
        let blocks = stream.timeline().iter().map(|b| (b.start as f64 / FS, b.end as f64 / FS,
                                                       b.packets.iter().map(|&(o, e)| [o, e]).collect())).collect();
        let mut t = self.tx();
        if t.generation != generation {
            return Err(state("the picture or file changed: build again"));
        }
        t.more_round = round;
        Ok(MoreReport { airtime: secs, text: format!("Send more round {round}: {secs:.1} s of new packets ({:.0}% of K)",
                                                     MORE_FRACTION * 100.0), blocks })
    }

    /// Open the built signal for playing (more: the "Send more" round) on `speaker`
    /// ("both", "left", "right") at `level`. A signal still being played is replaced.
    pub fn open_signal(&self, speaker: &str, level: f64, more: bool) -> Result<SignalInfo> {
        let (r, total) = self.open_reader(speaker, level, more)?;
        self.tx().reader = Some(r);
        Ok(SignalInfo { frames: total, seconds: total as f64 / FS })
    }

    /// The next `frames` of the signal being played as PCM16 stereo bytes; empty: the end.
    pub fn read_signal(&self, frames: usize) -> Result<Vec<u8>> {
        // (under the lock, but one piece only: ~1 ms for 100 ms of sound)
        let mut t = self.tx();
        let r = t.reader.as_mut().ok_or_else(|| state("signal_open first"))?;
        let x = r.read(frames)?;
        let speaker = r.speaker.clone();
        if x.is_empty() {
            t.reader = None;
        }
        Ok(crate::pcm16_stereo(&x, &speaker))
    }

    /// The content as ONE object, for the two-way link (Receiver::link_content): its layout, bytes, codec.
    /// `caption`: words that go in front of a picture.
    pub(crate) fn one_object(&self, caption: &str) -> Result<(Layout, Arc<Vec<u8>>, u8)> {
        let t = self.tx();
        match (&t.strips, &t.file_plain) {
            (Some((stream, l, None, codec)), _) if caption.is_empty() => Ok((*l, stream.clone(), *codec)),
            // (without a preview, as every black-and-white one: its length is 0)
            (Some((stream, l, preview, codec)), _) => {
                let preview = preview.as_ref().map_or(&[][..], |p| p);
                let joined = ic::picture::join_preview(caption, preview, stream)
                    .ok_or_else(|| invalid(format!("a caption has at most {} bytes", ic::picture::CAPTION_MAX)))?;
                Ok((Layout { mode: ic::picture::LAYOUT_STREAM_PREVIEW, cols: 0, ..*l }, Arc::new(joined), *codec))
            }
            (_, Some(_)) if !caption.is_empty() => Err(invalid("a caption goes with a picture")),
            (None, Some(bytes)) => Ok((file_layout(1), bytes.clone(), ic::packet::CODEC_FILE)),
            _ => Err(state("the link takes a picture in strips, or a file")),
        }
    }

    /// `stream` instead of a built signal, to be read with [`Self::read_signal`].
    pub(crate) fn play(&self, stream: ic::tx_stream::TxStream, speaker: &str, level: f64) -> SignalInfo {
        let frames = stream.total_samples();
        self.tx().reader = Some(Reader { source: Source::Stream(Box::new(stream)), speaker: speaker.to_string(), level });
        SignalInfo { frames, seconds: frames as f64 / FS }
    }

    /// The whole signal as 16-bit stereo PCM. A long transmission is read with
    /// open_signal / read_signal instead. Its own reader: a signal being played goes on.
    pub fn signal_pcm16(&self, speaker: &str, level: f64, more: bool) -> Result<Vec<u8>> {
        let (mut r, total) = self.open_reader(speaker, level, more)?;
        let mut out = Vec::with_capacity(total * 4);
        loop {
            let x = r.read(1 << 16)?;
            if x.is_empty() {
                break;
            }
            out.extend(crate::pcm16_stereo(&x, speaker));
        }
        Ok(out)
    }

    /// The whole signal as a WAV file in memory (ic::wav::write's format for `speaker`).
    pub fn signal_wav(&self, speaker: &str, level: f64) -> Result<Vec<u8>> {
        let (mut r, _) = self.open_reader("both", level, false)?;
        let mut x = Vec::new();
        loop {
            let c = r.read(1 << 16)?;
            if c.is_empty() {
                break;
            }
            x.extend(c);
        }
        Ok(ic::wav::write(&x, FS as u32, speaker))
    }

    /// The signal into a WAV file, piece by piece (ic::wav::write's format: mono for "both",
    /// else stereo with one side silent). Its own reader, without the lock (stability plan
    /// C5a: saving an hour of sound held it for the whole save, so Send waited silently); a
    /// failed save leaves no half-written file.
    pub fn save_signal(&self, path: &Path, speaker: &str, level: f64, more: bool) -> Result<SavedSignal> {
        use std::io::Write;
        let (mut r, total) = self.open_reader(speaker, level, more)?;
        let ch: usize = if speaker == "both" { 1 } else { 2 };
        // a WAV file counts its bytes in 32 bits: at most 4 GB (12 h mono, 6 h stereo)
        let n = u32::try_from(total * ch * 2).ok().filter(|n| *n <= u32::MAX - 36).ok_or_else(|| {
            invalid(format!("{:.1} h of sound is too long for a WAV file (at most 4 GB)", total as f64 / FS / 3600.0))
        })?;
        let mut head = ic::wav::write(&[], FS as u32, speaker);
        head[4..8].copy_from_slice(&(36 + n).to_le_bytes());
        head[40..44].copy_from_slice(&n.to_le_bytes());
        let mut write = || -> Result<()> {
            let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| io(format!("{}: {e}", path.display())))?);
            f.write_all(&head).map_err(io)?;
            loop {
                let x = r.read(1 << 16)?;
                if x.is_empty() {
                    break;
                }
                f.write_all(&ic::wav::write(&x, FS as u32, speaker)[44..]).map_err(io)?;
            }
            f.flush().map_err(io)
        };
        if let Err(e) = write() {
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
        Ok(SavedSignal { bytes: 44 + n as u64, seconds: total as f64 / FS })
    }
}

/// analog.preview's note.
fn analog_note(w: usize, h: usize, grey: bool, quality: u32) -> String {
    let secs = ic::analog::airtime(w, h, grey, quality).unwrap_or(0.0);
    format!("analog line scan: {}/{} of each segment's detail ({}), {secs:.1} s on air",
            ic::analog::keep_for(quality), ic::analog::SEG, if grey { "grey" } else { "colour" })
}

#[cfg(test)]
mod tests;
