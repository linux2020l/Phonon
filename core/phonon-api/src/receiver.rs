//! A receiver: one listening (or file reading) session. Audio in, events out ([`RxEvent`]),
//! and what arrived: the picture's parts, a file, the lamps' state.
//!
//! Classic SSTV (sstv::Live) listens to the same audio next to the Phonon receiver: its
//! events come in the same queue; the picture so far is [`Receiver::sstv_png`].
//!
//! Threads: a shell feeds from a decoder thread and asks (file_info, the picture) from the
//! event callback on that thread or from another one. Each receiver has its own lock
//! (DECISIONS I1): one receiver decoding never makes another wait. The station's memory
//! of unfinished pictures is locked by the core only for the moment it is read or
//! changed. Events are taken one by one under the receiver's lock and handed to the shell
//! with the lock released (its callback may call back in).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use phonon_core as ic;
use ic::filedata::{FileData, OpenError};
use ic::header::Layout;
use ic::rx::{Event, Locked};
use ic::stream::StreamEvent;
use serde::Serialize;

use crate::pictures::LayoutInfo;
use crate::serde_bytes::{b64, b64_map, b64_partial};
use crate::station::SignatureInfo;
use crate::{invalid, Error, Result, Station, FS};

/// The picture of a stream of strips, by its codec: 3 AV1, 4 black and white.
enum Strips {
    Av1(ic::av1_picture::Assembler),
    Bilevel(ic::bilevel_picture::Assembler),
}

impl Strips {
    fn new(codec: u8, l: &Layout) -> Option<Strips> {
        let (w, h, n) = (l.width as usize, l.height as usize, l.rows as usize);
        if codec == ic::packet::CODEC_BILEVEL {
            ic::bilevel_picture::Assembler::new(w, h, n).map(Strips::Bilevel)
        } else {
            ic::av1_picture::Assembler::new(w, h, n).map(Strips::Av1)
        }
    }

    fn update(&mut self, stream: &[u8], known: &[bool]) -> ic::av1_picture::Picture {
        match self {
            Strips::Av1(a) => a.update(stream, known),
            Strips::Bilevel(a) => a.update(stream, known),
        }
    }
}

struct RxApp {
    rx: ic::stream::StreamReceiver,
    status: ic::rx_status::RxStatus,
    layout: Option<Layout>,
    objects: BTreeMap<u8, Vec<u8>>,
    /// obj -> (first bytes, length): parts received only partly
    partial: BTreeMap<u8, (Vec<u8>, u32)>,
    /// the content codec of the packets heard (PROTOCOL 8.1); 0: none yet
    codec: u8,
    /// a picture in strips (codecs 3, 4): obj -> which bytes of its `partial` entry are known (the
    /// entry then holds the whole object, unknown bytes 0)
    partial_known: BTreeMap<u8, Vec<bool>>,
    /// the assembler of a picture in strips (keeps what each strip decoded to, so a new look decodes
    /// only the strips that got bytes); None: not made yet, or lent to a decode
    strips: Option<Strips>,
    /// layout 5: the decoded preview (decoded once, when its object is complete)
    av1_preview: Option<ic::av1_picture::Picture>,
    /// layout 5, as of the last av1_picture: the first row not exact while the preview
    /// fills the rows below it (the line between them on screen); None: nothing to mark
    av1_front: Option<usize>,
    file: Option<FileData>,
    /// where the file was saved ("": not yet), and why the last try failed. One not saved is
    /// tried again at every look at it ([`Receiver::file_info`]): when the same file is heard
    /// again, or another folder was chosen
    saved: String,
    save_error: Option<String>,
    /// a save runs just now (outside the lock)
    saving: bool,
    /// the received content's number: +1 with every new layout (an open that ran without
    /// the lock keeps its result only for the content it started from, C6c)
    content: u64,
    /// +1 with every piece of an object (the video's player asks for the bytes only then)
    heard: u64,
    /// what opening this content gave, by passphrase (its digest; None = no passphrase):
    /// a wrong one is not tried again (Argon2id: seconds on a phone, C6c)
    failed: Vec<(Option<[u8; 32]>, OpenError)>,
    pending: VecDeque<Pending>,
    sstv: ic::sstv::Live,
    /// the SSTV picture being received or the last one done
    sstv_pic: Option<ic::sstv::Picture>,
    /// the lamps show SSTV (an SSTV event came after the last Phonon preamble)
    sstv_shown: bool,
    sstv_done: bool,
    /// when the SSTV picture ended (audio seconds): its lamps fade like Phonon's
    sstv_ended: Option<f64>,
    /// Settings -> "Classic SSTV too" (off: weak devices, false starts)
    sstv_on: bool,
    /// a WAV file being read piece by piece (P6): its decoder and 100 ms pieces
    wav: Option<(ic::wav::StreamDecoder, ic::wav::Pieces)>,
    /// the piece of live video being received; and has it been given to the player
    live_now: Option<Layout>,
    live_modem: String,
    /// how the last piece of it that was there ended: picture whole, share of codewords
    live_end: (Option<bool>, Option<f64>),
    /// the last block's points (one block's, replaced by the next)
    constellation: ConstellationView,
    /// the M-FSK block whose symbols fill the map as they arrive (its start), if any
    live_map: Option<i64>,
    /// this receiver is a station of the two-way link (link.rs)
    link: Option<crate::link::LinkApp>,
}

enum Pending {
    Phonon(StreamEvent),
    Sstv(ic::sstv::LiveEvent),
    Link(RxEvent),
}

/// What the receiver tells, in order. JSON: the fields of each kind ([`RxEvent::kind`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RxEvent {
    /// a preamble: where (seconds), how sure, the tuning offset, the header's summary
    /// (postamble: the header repeated at the END of a transmission, after its "done");
    /// band: the Hz the header's modem occupies, for the waterfall's zoom (None: no header)
    Preamble { t: f64, score: f64, df: f64, blip: &'static str, header: Option<String>, postamble: bool,
               band: Option<[f64; 2]>, /** of the two-way link this receiver is in */ link: bool },
    /// a new picture or file: its number of objects, file or picture, its size
    Layout { n: usize, file: bool, size: [u16; 2] },
    /// a packet decoded; margin: 0 decoded easily, 1 with some margin, 2 at the edge
    /// (phonon_core::rx::margin_class, mfsk_margin_class), -1 not known
    Packet { obj: u8, esi: u16, k: usize, block: i64, label: String, margin: i8 },
    CodewordFailed { block: i64 },
    /// what is kept of these objects, in place of what was shown of them: at the start what
    /// earlier transmissions left, later one object whose packets are cut otherwise (another FEC)
    Memory { packets: usize, cells: Vec<[usize; 2]>, rows: Vec<(u8, String, usize)> },
    /// a picture received complete before is heard again: skipped (nothing new)
    Repeat { image_id: u16 },
    /// an M-FSK block's start seen early (DESIGN E72), before anything decodes: its modem,
    /// where it starts and ends (seconds of audio, as `t` and now), the tuning offset, the
    /// Hz it occupies (the waterfall's zoom). A hint only: nothing decoded by `end` = it was
    /// nothing
    Hint { modem: String, t: f64, end: f64, df: f64, score: f64, band: Option<[f64; 2]> },
    /// a frame of the two-way link heard (EXPERIMENT): a line for the log; what it means says link.rs
    Link { text: String, snr_db: Option<f64> },
    /// the link wants something sent: Receiver::link_take, play it, Receiver::link_sent
    /// `data`: a content of ours (`id`: LinkItem), not a frame: `packets` of its `of` with `modem` (0: a short text)
    LinkSend { data: bool, id: u16, modem: String, packets: usize, of: usize },
    LinkState(crate::link::LinkView),
    LinkNews(crate::link::LinkNews),
    /// a line of the link's own log, `t`: seconds of audio (no names and no contents in it)
    LinkLog { t: f64, line: String },
    /// a part received partly
    Partial { obj: u8 },
    /// a part complete
    Object { obj: u8, label: String },
    /// an analog picture growing
    AnalogProgress { obj: u8 },
    Block {},
    /// an M-FSK block's symbols arrived: the map (constellation) grew
    Symbols {},
    /// the post-processing's progress
    Post { done: usize, total: usize },
    /// a piece of live video came or was lost (Receiver::live); new: the stream's first
    Live { id: u16, new: bool, blocks: usize, lost: usize },
    /// the transmission's end; damaged: all of it was put together, but it is not what was
    /// sent (ReceiveResult::damaged): nothing of it is given as received
    Done { ok: bool, complete: usize, n: usize, damaged: bool, text: String },
    SstvStart(SstvInfo),
    SstvProgress(SstvInfo),
    SstvDone(SstvInfo),
}

impl RxEvent {
    /// The event's name for the shells: "preamble", "layout", ..., "sstv_done".
    pub fn kind(&self) -> &'static str {
        match self {
            RxEvent::Preamble { .. } => "preamble",
            RxEvent::Layout { .. } => "layout",
            RxEvent::Packet { .. } => "packet",
            RxEvent::CodewordFailed { .. } => "codeword_failed",
            RxEvent::Memory { .. } => "memory",
            RxEvent::Repeat { .. } => "repeat",
            RxEvent::Hint { .. } => "hint",
            RxEvent::Link { .. } => "link",
            RxEvent::LinkSend { .. } => "link_send",
            RxEvent::LinkState(_) => "link_state",
            RxEvent::LinkNews(_) => "link_news",
            RxEvent::LinkLog { .. } => "link_log",
            RxEvent::Partial { .. } => "partial",
            RxEvent::Object { .. } => "object",
            RxEvent::AnalogProgress { .. } => "analog_progress",
            RxEvent::Block {} => "block",
            RxEvent::Symbols {} => "symbols",
            RxEvent::Post { .. } => "post",
            RxEvent::Live { .. } => "live",
            RxEvent::Done { .. } => "done",
            RxEvent::SstvStart(_) => "sstv_start",
            RxEvent::SstvProgress(_) => "sstv_progress",
            RxEvent::SstvDone(_) => "sstv_done",
        }
    }

    /// The event's fields as JSON.
    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("an event serializes")
    }
}

/// A classic SSTV picture being received.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SstvInfo {
    pub mode: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub width: usize,
    pub height: usize,
    pub seconds: f64,
    pub rows: usize,
    pub vis: bool,
    pub offset_hz: f64,
    pub clock_ppm: f64,
    pub snr_db: Option<f64>,
    pub complete: bool,
    pub notes: Vec<String>,
}

/// The lamps, the SNR bar and the progress line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RxStatusView {
    /// SSTV: the lamps' own names (input, sync, VIS, mode, lines, picture)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<[&'static str; 6]>,
    pub input: &'static str,
    pub pilot: &'static str,
    pub preamble: &'static str,
    pub header: &'static str,
    pub data: &'static str,
    pub picture: &'static str,
    pub content: &'static str,
    pub pale: Vec<&'static str>,
    pub pilot_merged: bool,
    pub snr_db: Option<f64>,
    pub need_db: Option<f64>,
    pub modem: String,
    pub text: String,
    pub progress: String,
    /// the last lamp's fill while its content arrives, 0..1 (rx_status::Lamps); SSTV: 0
    pub picture_share: f64,
    /// an M-FSK block's start seen early, nothing decoded yet (DESIGN E72): its modem and
    /// the seconds until its block ends; None: no hint
    pub hint_modem: Option<String>,
    pub hint_in_s: Option<f64>,
    /// an M-FSK transmission: its last block heard (1-based) of how many, and the seconds
    /// left until its last block ends; None: not M-FSK, or nothing being received. Only
    /// block_no set: how many is not known yet (rx_status::Lamps::blocks)
    pub block_no: Option<u32>,
    pub blocks_total: Option<u32>,
    pub left_s: Option<f64>,
}

/// The last block's points, for the live constellation view (ofdm_rx::Constellation: the
/// scale). No points: none yet, or a modem without a constellation (FSK, analog, SSTV).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ConstellationView {
    pub modem: String,
    pub bpc: usize,
    pub snr_db: Option<f64>,
    pub points: Vec<i16>,
    /// how much the decoder trusts each point, 0 .. 255 (base64 in JSON): the view draws the weak ones pale
    #[serde(serialize_with = "b64")]
    pub trust: Vec<u8>,
    /// an M-FSK block's symbol map (no points then); None for the other modems
    pub symbols: Option<SymbolMapView>,
}

/// A decoded M-FSK block's symbols (phonon-core mfsk::SymbolMap): `levels` = per symbol its
/// `tones` cells, 0 .. 255 = the noise floor .. 30 dB above it (base64 in JSON); `sent` the
/// tone each symbol carried, `picked` the strongest one (they differ where the receiver's
/// hard decision was wrong and the code put it right).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct SymbolMapView {
    pub tones: usize,
    /// the block's symbols (the map's width); while it arrives `picked` has fewer, and
    /// `sent` none (known once it decodes)
    pub symbols: usize,
    #[serde(serialize_with = "b64")]
    pub levels: Vec<u8>,
    pub sent: Vec<u16>,
    pub picked: Vec<u16>,
    /// the first symbol of each Costas array (7 symbols each, known tones)
    pub arrays: Vec<u16>,
}

/// What arrived so far, for the shell's picture composer. JSON: the objects as base64.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Parts {
    pub layout: Option<LayoutInfo>,
    #[serde(serialize_with = "b64_map")]
    pub objects: BTreeMap<u8, Vec<u8>>,
    /// obj -> (first bytes, full length)
    #[serde(serialize_with = "b64_partial")]
    pub partial: BTreeMap<u8, (Vec<u8>, u32)>,
    /// the content is a file
    pub file: bool,
    /// the file is a picture (sent sealed or signed)
    pub file_image: bool,
}

/// What is known of a received file. Empty (every field None): not a file. The fields
/// present say how far it is: arriving (name, size, text, parts of n), locked (a
/// passphrase needed or wrong), bad, or complete (opened and saved).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct FileInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub complete: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrong: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bad: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sealed: Option<bool>,
    /// complete: the signature (null: not signed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<Option<SignatureInfo>>,
    /// a text message's text: complete, or (complete false) the text so far, unchecked; its
    /// first 256 kB
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// complete: `message` is only the text's start (all of it is in the saved file)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_cut: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crc_ok: Option<bool>,
    /// complete: where it was saved ("": not saved)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<String>,
    /// complete, but it could not be saved: why
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_error: Option<String>,
    /// parts received
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<usize>,
}

/// A receiver of a station (Station::receiver). A clone is the same receiver (one more
/// owner): its state goes when the last owner drops it (a feed on another thread finishes
/// first).
#[derive(Clone)]
pub struct Receiver {
    state: Locked<RxApp>,
    /// the video shown while it arrives; its lock never held while taking `state`'s
    film: Locked<Film>,
    /// live video: the frames that came, and the player that decodes them (this lock is held while a frame is decoded)
    live: Locked<ic::live::Watch>,
    shower: Locked<ic::live::Shower>,
    station: Station,
}

/// What is known of a live video ([`Receiver::live`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveView {
    /// another number: another stream
    pub id: u16,
    pub width: usize,
    pub height: usize,
    /// frames a second
    pub fps: u32,
    /// blocks that came, and that did not
    pub blocks: usize,
    pub lost: usize,
    /// seconds of frames here and not asked for yet
    pub waiting_s: f64,
    /// how much later than the promptest frame one may come: what a player holds back
    pub reserve_s: f64,
    /// what it comes by
    pub modem: String,
}

/// The video being shown: which bytes of which content the player has.
#[derive(Default)]
struct Film {
    content: u64,
    heard: u64,
    player: ic::video::Player,
}

/// What is known of the arriving video ([`Receiver::video`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VideoView {
    /// another number: another video
    pub content: u64,
    pub width: usize,
    pub height: usize,
    pub seconds: f64,
    /// seconds from its start that can be shown by now
    pub ready_s: f64,
    /// all of it is here
    pub whole: bool,
}

/// [`Receiver::video_next`]'s bytes.
pub(crate) fn next_frame(p: &mut ic::video::Player) -> Vec<u8> {
    p.next().map_or(vec![], frame_bytes)
}

fn frame_bytes(x: ic::video::Frame) -> Vec<u8> {
    let mut out = ((x.at_s * 1000.0).round() as u32).to_le_bytes().to_vec();
    [x.planes.width, x.planes.height].iter().for_each(|&v| out.extend((v as u16).to_le_bytes()));
    out.extend(x.planes.to_rgb());
    out
}

impl Receiver {
    pub(crate) fn new(station: Station, memory: Locked<ic::rx::RxMemory>) -> Receiver {
        let rx = ic::stream::StreamReceiver::new(true, true, Some(memory));
        Receiver { station, film: Locked::new(Film::default()), live: Default::default(), shower: Default::default(), state: Locked::new(RxApp {
            rx, status: Default::default(), layout: None, objects: BTreeMap::new(), partial: BTreeMap::new(), codec: 0, partial_known: BTreeMap::new(), strips: None, av1_preview: None, av1_front: None, file: None,
            saved: String::new(), save_error: None, saving: false, content: 0, heard: 0, failed: vec![], pending: VecDeque::new(), sstv: ic::sstv::Live::new(true),
            sstv_pic: None, sstv_shown: false, sstv_done: false, sstv_ended: None, sstv_on: true, wav: None,
                                                     live_now: None, live_modem: String::new(), live_end: (None, None), constellation: Default::default(), live_map: None, link: None }) }
    }

    /// `f` under this receiver's lock.
    fn with<T>(&self, f: impl FnOnce(&mut RxApp) -> T) -> T {
        let mut g = self.state.lock();
        f(&mut g)
    }

    /// `f` on the two-way link: (it, the seconds of audio fed, the memory of unfinished contents).
    pub(crate) fn with_link<T>(&self, f: impl FnOnce(&mut Option<crate::link::LinkApp>, f64, &Locked<ic::rx::RxMemory>) -> T) -> T {
        self.with(|r| {
            let (now, memory) = (r.now(), r.rx.memory.clone());
            f(&mut r.link, now, &memory)
        })
    }

    /// Decode these samples (48 kHz); their events wait for [`Self::next_event`].
    pub fn feed(&self, x: &[f64]) {
        self.with(|r| {
            // (our own transmission of the link: silence in its place, the time goes on)
            let own = r.link.as_ref().is_some_and(|l| l.deaf(r.now())).then(|| vec![0.0; x.len()]);
            let x = own.as_deref().unwrap_or(x);
            r.rx.set_link(r.link.as_ref().and_then(|l| l.session()));
            let seek = r.link.as_ref().and_then(|l| l.seek());
            let linked = seek.is_some();
            r.rx.set_seek(seek);
            r.rx.feed(x);
            r.gather();
            if r.sstv_on && !linked {
                r.sstv.feed(x);
                r.pending.extend(r.sstv.take_events().into_iter().map(Pending::Sstv));
            }
        })
    }

    /// The end of the audio: what is still held is decoded.
    pub fn flush(&self) {
        self.with(|r| {
            r.rx.flush();
            r.pending.extend(r.rx.take_events().into_iter().map(Pending::Phonon));
            r.sstv.flush();
            r.pending.extend(r.sstv.take_events().into_iter().map(Pending::Sstv));
        })
    }

    /// The next waiting event, applied to the receiver's state.
    pub fn next_event(&self) -> Option<RxEvent> {
        self.with(|r| {
            while let Some(e) = r.pending.pop_front() {
                return Some(match e {
                    // (a piece of live video: only that it came, and the lamps)
                    Pending::Phonon(e) if r.is_live(&e) => match r.apply_live(e, &self.live) { Some(e) => e, None => continue },
                    Pending::Phonon(e) => r.apply(e),
                    Pending::Sstv(e) => r.apply_sstv(e),
                    Pending::Link(e) => e,
                });
            }
            None
        })
    }

    /// File mode (P6): while the receiver's work waits for one of its threads, wait (the
    /// receiver's lock released, so other calls, the UI's too, go on) and go on with
    /// feed(&[]); `deliver` takes the events after each step.
    pub(crate) fn catch_up(&self, deliver: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        loop {
            let (jobs, running) = self.with(|r| (r.rx.has_jobs(), r.rx.running()));
            if !jobs {
                return Ok(());
            }
            if running {
                std::thread::sleep(std::time::Duration::from_millis(2));
                continue;
            }
            self.with(|r| {
                r.rx.feed(&[]);
                r.gather();
            });
            deliver()?;
        }
    }

    /// The receiver reads a WAV file (P6): a file, not a microphone (StreamReceiver::set_wait),
    /// read from the start; `channel` of a stereo file (None: the louder in its first
    /// seconds). [`Self::wav_chunk`] calls it when not yet.
    pub fn wav_begin(&self, channel: Option<usize>) {
        self.with(|r| {
            r.rx.set_wait(true);
            r.wav = Some((ic::wav::StreamDecoder::new(FS as u32, channel), ic::wav::Pieces::new(FS as usize / 10)));
        })
    }

    fn feed_pieces(&self, pieces: Vec<Vec<f64>>, deliver: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        for piece in pieces {
            self.feed(&piece);
            deliver()?;
            self.catch_up(deliver)?;
        }
        Ok(())
    }

    /// The next bytes of a WAV file (any size): decoded and fed in 100 ms pieces, as a
    /// microphone gives them; the file is never whole in memory. `deliver` is called
    /// whenever events wait (it takes them with next_event).
    pub fn wav_chunk(&self, bytes: &[u8], deliver: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        if self.with(|r| r.wav.is_none()) {
            self.wav_begin(None);
        }
        let pieces = self.with(|r| -> Result<Vec<Vec<f64>>> {
            let (d, p) = r.wav.as_mut().unwrap();
            Ok(p.push(&d.push(bytes).map_err(invalid)?))
        })?;
        self.feed_pieces(pieces, deliver)
    }

    /// The end of the WAV file: the samples still held, then flush.
    pub fn wav_end(&self, deliver: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        let pieces = self.with(|r| -> Result<Vec<Vec<f64>>> {
            let Some((mut d, mut p)) = r.wav.take() else { return Ok(vec![]) };
            let mut out = p.push(&d.finish().map_err(invalid)?);
            out.extend(p.finish());
            Ok(out)
        })?;
        self.feed_pieces(pieces, deliver)?;
        self.flush();
        deliver()
    }

    /// A whole WAV file in memory: the same way, 64 kB at a time, its louder channel chosen
    /// over the whole file (as wav::read does).
    pub fn feed_wav(&self, data: &[u8], deliver: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        self.wav_begin(Some(ic::wav::louder_channel(data).map_err(invalid)?));
        for c in data.chunks(65536) {
            self.wav_chunk(c, deliver)?;
        }
        self.wav_end(deliver)
    }

    /// Classic SSTV next to Phonon on / off (Settings).
    pub fn detect_sstv(&self, on: bool) {
        self.with(|r| r.sstv_on = on)
    }

    /// The raw audio a post-processing may need goes to files in this folder, in the
    /// source's format ("i16" the recorder, "i24", "f32" a file), not to memory (stability
    /// plan P5). Before the first piece.
    pub fn spool(&self, dir: &Path, format: &str) -> Result<()> {
        let fmt = match format {
            "i16" => ic::store::SampleFormat::I16,
            "i24" => ic::store::SampleFormat::I24,
            _ => ic::store::SampleFormat::F32,
        };
        let io = crate::spool::FileChunks::new(dir).map_err(Error::Io)?;
        self.with(|r| r.rx.set_store(ic::store::AudioStore::new(fmt, Box::new(io))))?;
        Ok(())
    }

    /// A transmission (Phonon or SSTV) is being received.
    pub fn receiving(&self) -> bool {
        self.with(|r| r.rx.receiving() || r.sstv.receiving())
    }

    /// The classic SSTV picture being received (or the last one) as PNG; empty: none.
    pub fn sstv_png(&self) -> Vec<u8> {
        self.with(|r| r.sstv_pic.as_ref().map_or(vec![], |p| ic::image::png_rgb(&p.image, p.mode.width, p.mode.height).unwrap_or_default()))
    }

    /// The picture in strips (codec 3 AV1, codec 4 black and white) from what arrived so far: RGB with the exact rows, rows
    /// not known mid-grey; None: not such a picture, or nothing yet. Decoded without the
    /// receiver's lock (a strip is milliseconds, the whole picture tens: the decoder thread
    /// must not wait for it), only the strips that got bytes since the last look.
    /// Layout 5: the preview (object 0) is decoded once it is complete and fills the rows
    /// that are not exact yet (scaled up); `exact` still says which rows are the picture's.
    pub fn av1_picture(&self) -> Option<ic::av1_picture::Picture> {
        let (mut asm, stream, known, content, preview, preview_bytes) = self.with(|r| {
            let l = r.layout.filter(|l| ic::picture::is_stream(l.mode))?;
            let (stream, known) = r.av1_stream(&l)?;
            // (a second look while one runs makes its own: correct, only slower)
            let asm = r.strips.take().or_else(|| Strips::new(r.codec, &l))?;
            // the preview's bytes only while it is not decoded yet (decoded below, once)
            let preview_bytes = r.av1_preview.is_none().then(|| r.preview_bytes(&l)).flatten().map(|b| (b, l));
            Some((asm, stream, known, r.content, r.av1_preview.clone(), preview_bytes))
        })?;
        let mut pic = asm.update(&stream, &known);
        let preview = preview.or_else(|| {
            let (b, l) = preview_bytes?;
            let (pw, ph) = ic::av1_picture::preview_size(l.width as usize, l.height as usize);
            // a preview that does not decode is shown as none (the picture's rows still are)
            let p = ic::av1_picture::decode(&b, pw, ph, 1).ok()?;
            self.with(|r| if r.content == content { r.av1_preview = Some(p.clone()) });
            Some(p)
        });
        let mut front = None;
        if let Some(p) = &preview {
            if !pic.complete() {
                pic.fill_from_preview(p);
                front = pic.exact.iter().position(|&e| !e);
            }
        }
        self.with(|r| if r.content == content {
            r.av1_front = front;
            if r.strips.is_none() {
                r.strips = Some(asm);
            }
        });
        Some(pic)
    }

    /// Layout 5: the row where the picture's exact rows end and the preview shows below
    /// (as of the last [`Self::av1_picture`]); None: complete, no preview yet, or not layout 5.
    pub fn av1_front(&self) -> Option<usize> {
        self.with(|r| r.av1_front)
    }

    /// That picture as PNG (empty: none), [`Self::av1_picture`].
    pub fn av1_png(&self) -> Vec<u8> {
        self.av1_picture().map_or(vec![], |p| ic::image::png_rgb(&p.rgb, p.width, p.height).unwrap_or_default())
    }

    /// A received file's bytes (empty: none complete).
    pub fn file_bytes(&self) -> Vec<u8> {
        self.with(|r| r.file.as_ref().map_or(vec![], |f| f.data.clone()))
    }

    /// A received picture file that is an .avif or a .jb2 (a sealed or signed AV1 or
    /// black-and-white picture, DECISIONS E9, E12) as PNG, decoded by the core (the PC's Skia
    /// and older Androids have no AVIF decoder, none reads JBIG2). Empty: no complete file, or
    /// neither of them (the shell decodes it itself).
    pub fn file_avif_png(&self) -> Vec<u8> {
        // (the bytes copied under the lock, decoded without it)
        let data = self.with(|r| r.file.as_ref().filter(|f| f.image && (ic::av1_picture::is_avif(&f.data) || ic::jbig2::is_file(&f.data))).map(|f| f.data.clone()));
        data.and_then(|d| if ic::jbig2::is_file(&d) {
            let b = ic::jbig2::from_file(&d, ic::header::MAX_PIXELS as usize)?;
            Some((b.w, b.h, ic::bilevel_picture::to_rgb(&b)))
        } else {
            ic::av1_picture::decode_avif(&d)
        }).map_or(vec![], |(w, h, rgb)| ic::image::png_rgb(&rgb, w, h).unwrap_or_default())
    }

    /// The video that is arriving or has arrived (core video.rs), as far as it can be shown; None: no such thing.
    pub fn video(&self) -> Option<VideoView> {
        let (content, heard) = self.with(|r| (r.content, r.heard));
        // (the bytes copied under the receiver's lock, looked at without it)
        let old = { let f = self.film.lock(); (f.content, f.heard) != (content, heard) };
        let bytes = old.then(|| self.with(|r| r.video_bytes().map(|b| (r.content, r.heard, b))));
        let mut f = self.film.lock();
        match bytes {
            Some(None) => { *f = Film::default(); return None; }
            Some(Some((content, heard, (data, known)))) => {
                if f.content != content { *f = Film { content, ..Film::default() }; }
                f.heard = heard;
                f.player.update(data, known);
            }
            None => {}
        }
        let h = f.player.head()?;
        Some(VideoView { content, width: h.width, height: h.height, seconds: h.seconds(), ready_s: f.player.ready_s(), whole: f.player.whole() })
    }

    /// The next frame of what [`Self::video`] saw: its time (ms, u32), width and height (u16; all little-endian), then RGB.
    /// Empty: none yet.
    pub fn video_next(&self) -> Vec<u8> { next_frame(&mut self.film.lock().player) }

    pub fn video_rewind(&self) { self.film.lock().player.rewind(); }

    /// The live video heard last (core live.rs); None: none.
    pub fn live(&self) -> Option<LiveView> {
        let modem = self.with(|r| r.live_modem.clone());
        let w = self.live.lock();
        let (width, height, fps) = w.head?;
        Some(LiveView { id: w.id?, width, height, fps, blocks: w.blocks, lost: w.lost, waiting_s: w.waiting_s(), reserve_s: w.reserve_s, modem })
    }

    /// Its next frame, as [`Self::video_next`] gives one; the time counts from the first piece heard, lost ones too.
    pub fn live_next(&self) -> Vec<u8> {
        self.shower.lock().next(|| self.live.next_shot()).map_or(vec![], frame_bytes)
    }

    /// The last block's points (asked for only while a view shows them).
    pub fn constellation(&self) -> ConstellationView {
        self.with(|r| r.constellation.clone())
    }

    /// What arrived so far.
    pub fn parts(&self) -> Parts {
        self.with(|r| Parts { layout: r.layout.as_ref().map(LayoutInfo::of), objects: r.objects.clone(),
                              partial: r.partial.clone(), file: r.is_file(),
                              file_image: r.file.as_ref().is_some_and(|f| f.image) })
    }

    /// The lamps now; level_db: the input level (below -119: not listening).
    pub fn status(&self, level_db: f64) -> RxStatusView {
        self.with(|r| r.status_view(level_db))
    }

    /// The words that came with the two-way link's picture (picture::joined_caption); "": none, or not here yet.
    pub fn picture_caption(&self) -> String {
        self.with(|r| {
            let joined = r.layout.as_ref().is_some_and(ic::picture::is_joined).then(|| r.joined()).flatten();
            joined.and_then(|(d, k)| ic::picture::joined_caption(&d, &k)).unwrap_or_default()
        })
    }

    /// What is known of a file; once complete it is opened (with the passphrase if sealed)
    /// and saved into dir. Opening (Argon2id for a sealed file: 1-3 s on a phone;
    /// decompressing) runs WITHOUT the receiver's lock, so feeding the live audio and the
    /// other calls go on meanwhile (stability C6c): the bytes are copied out under the
    /// lock, opened, and the result is kept under the lock again if the receiver still has
    /// the same content.
    pub fn file_info(&self, dir: &Path, passphrase: &str) -> FileInfo {
        if let Some((joined, content)) = self.with(|r| r.open_job(passphrase)) {
            let result = ic::filedata::unwrap(&joined, Some(passphrase));
            self.with(|r| r.opened(content, passphrase, result));
        }
        // written without the lock too (a slow disk, a folder in a network)
        if let Some((name, data, content)) = self.with(|r| r.save_job()) {
            let saved = save(dir, &name, &data);
            self.with(|r| r.save_done(content, saved));
        }
        let info = self.with(|r| r.file_info(passphrase));
        // the signature against the station's trusted keys (read without the receiver's lock)
        match info {
            (mut fi, Some(sig)) => {
                fi.signature = Some(Some(self.station.signature(&sig)));
                fi
            }
            (fi, None) => fi,
        }
    }
}

impl RxApp {
    /// Audio seconds fed so far: the lamps' clock (a file read fast keeps its end state).
    fn now(&self) -> f64 {
        self.rx.store().end() as f64 / FS
    }

    /// The core's events go to the shell's queue, past the two-way link.
    fn gather(&mut self) {
        let events = self.rx.take_events();
        let now = self.now();
        let news = self.link.as_mut().map(|l| l.step(now, &events, &self.rx.memory)).unwrap_or_default();
        self.pending.extend(events.into_iter().map(Pending::Phonon));
        self.pending.extend(news.into_iter().map(Pending::Link));
    }

    fn is_file(&self) -> bool {
        self.layout.is_some_and(|l| l.mode == ic::picture::LAYOUT_FILE)
    }

    fn label(&self, obj: usize) -> String {
        ic::picture::object_label(self.layout.as_ref(), obj)
    }

    fn status_view(&mut self, level: f64) -> RxStatusView {
        let now = self.now();
        self.status.set_time(now);
        // cut off: the receiver stopped, no "done" came and none waits in the queue
        if self.status.active() && self.pending.is_empty() && !self.rx.receiving() {
            self.status.stopped();
        }
        let l = self.status.lamps((level > -119.0).then_some(level), self.rx.pilot_locked());
        if let (true, Some(p)) = (self.sstv_shown, &self.sstv_pic) {
            // SSTV: input, sync pulses, VIS (warn: mode from the pulses), mode, lines, picture;
            // after its end the lamps (not input) hold, pale and go out like Phonon's
            let m = p.mode;
            let picture = if !self.sstv_done { "off" } else if p.rows >= m.height { "ok" } else { "warn" };
            let age = self.sstv_ended.map(|t| now - t);
            // (input fades by what it heard, as with Phonon)
            // while a picture's lines arrive it is heard, however quiet
            let hearing = !self.sstv_done && level > -119.0 && (l.input == "off" || l.pale.contains(&"input"));
            let mut pale: Vec<&'static str> = l.pale.iter().filter(|n| **n == "input" && !hearing).cloned().collect();
            let mut f = |name: &'static str, s: &'static str| {
                let (s, p) = ic::rx_status::faded(s, age);
                if p {
                    pale.push(name);
                }
                s
            };
            let lamps = [f("pilot", if p.syncs > 0 { "ok" } else { "off" }), f("preamble", if p.vis { "ok" } else { "warn" }),
                         f("header", "ok"), f("data", if p.rows > 0 { "ok" } else { "off" }), f("picture", picture)];
            return RxStatusView {
                labels: Some(["input", "sync", "VIS", "mode", "lines", "picture"]),
                input: if hearing { "ok" } else { l.input }, pilot: lamps[0], preamble: lamps[1], header: lamps[2], data: lamps[3], picture: lamps[4],
                content: "picture", pale, pilot_merged: false,
                snr_db: p.snr_db.is_finite().then_some(p.snr_db), need_db: None, modem: format!("SSTV {}", m.name),
                text: format!("SSTV {}{}, tuning {:+.0} Hz, clock {:+.0} ppm", m.name,
                              if p.vis { "" } else { " (no VIS: found by its sync pulses)" }, p.offset_hz, p.clock_ppm),
                progress: format!("{} · {}×{} — rows {} of {}", m.name, m.width, m.height, p.rows, m.height),
                picture_share: 0.0, hint_modem: None, hint_in_s: None, block_no: None, blocks_total: None, left_s: None,
            };
        }
        RxStatusView { labels: None, input: l.input, pilot: l.pilot, preamble: l.preamble, header: l.header, data: l.data,
                       picture: l.picture, content: l.content, pale: l.pale, pilot_merged: l.pilot_merged,
                       snr_db: l.snr_db, need_db: l.need_db, modem: l.modem, text: l.text, progress: l.progress,
                       picture_share: l.picture_share,
                       hint_modem: l.hint.as_ref().map(|h| h.0.clone()), hint_in_s: l.hint.as_ref().map(|h| h.1),
                       block_no: l.blocks.map(|b| b.0), blocks_total: l.blocks.filter(|b| b.1 > 0).map(|b| b.1),
                       left_s: l.blocks.filter(|b| b.1 > 0).map(|b| b.2) }
    }

    /// An SSTV event; the picture itself through sstv_png.
    fn apply_sstv(&mut self, e: ic::sstv::LiveEvent) -> RxEvent {
        use ic::sstv::LiveEvent;
        let (kind, p) = match e {
            LiveEvent::Start(p) => (0, p),
            LiveEvent::Progress(p) => (1, p),
            LiveEvent::Done(p) => (2, p),
        };
        let m = p.mode;
        let info = SstvInfo { mode: m.key, name: m.name, family: m.family, width: m.width, height: m.height,
                              seconds: m.seconds(), rows: p.rows, vis: p.vis, offset_hz: p.offset_hz, clock_ppm: p.clock_ppm,
                              snr_db: p.snr_db.is_finite().then_some(p.snr_db), complete: p.rows >= m.height,
                              notes: p.notes.clone() };
        self.sstv_pic = Some(p);
        // (one found by its sync pulses only may be noise: the last points stay)
        if kind == 0 && info.vis {
            self.constellation = ConstellationView::default();
        }
        self.sstv_shown = true;
        self.sstv_done = kind == 2;
        self.sstv_ended = self.sstv_done.then(|| self.now());
        match kind {
            0 => RxEvent::SstvStart(info),
            1 => RxEvent::SstvProgress(info),
            _ => RxEvent::SstvDone(info),
        }
    }

    /// The stream of a picture in strips as far as known: its objects in order, (bytes, known). An
    /// object not heard at all is a gap as long as the longest one heard (the strips' start
    /// marks find their places again: av1_picture). Layout 5: the stream is objects 1..
    /// (object 0 is the preview). None: nothing of the stream heard.
    fn av1_stream(&self, l: &Layout) -> Option<(Vec<u8>, Vec<bool>)> {
        if ic::picture::is_joined(l) {
            // (one object: the stream comes after the preview; before the first packet nothing says where)
            let (d, k) = self.joined()?;
            let at = ic::picture::joined_at(&d, &k)?.1.min(d.len());
            return Some((d[at..].to_vec(), k[at..].to_vec()));
        }
        let n = ic::receiver::n_objects(l);
        let first = u8::from(l.mode == ic::picture::LAYOUT_STREAM_PREVIEW);
        let gap = self.objects.iter().filter(|(&o, _)| o >= first).map(|(_, d)| d.len())
            .chain(self.partial.iter().filter(|(&o, _)| o >= first).map(|(_, p)| p.1 as usize)).max();
        // a complete preview alone is already a picture to show (no rows exact)
        let gap = gap.or_else(|| (first == 1 && self.objects.contains_key(&0)).then_some(0))?;
        let (mut stream, mut known) = (Vec::new(), Vec::new());
        for o in first..n as u8 {
            if let Some(d) = self.objects.get(&o) {
                stream.extend_from_slice(d);
                known.resize(stream.len(), true);
            } else if let (Some((d, _)), Some(k)) = (self.partial.get(&o), self.partial_known.get(&o)) {
                stream.extend_from_slice(d);
                known.extend_from_slice(k);
            } else {
                // (a prefix without a mask, or nothing: treated as nothing)
                let len = self.partial.get(&o).map_or(gap, |p| p.1 as usize);
                stream.resize(stream.len() + len, 0);
                known.resize(stream.len(), false);
            }
        }
        Some((stream, known))
    }

    /// A video's bytes so far and which of them are known.
    fn video_bytes(&self) -> Option<(Vec<u8>, Vec<bool>)> {
        use ic::video::{is_video, MAX_BYTES};
        if let Some(f) = &self.file {
            return (is_video(&f.name) && f.data.len() <= MAX_BYTES).then(|| (f.data.clone(), vec![true; f.data.len()]));
        }
        let l = self.layout.filter(|l| l.mode == ic::picture::LAYOUT_FILE)?;
        let first = self.objects.get(&0).or(self.partial.get(&0).map(|p| &p.0))?;
        let (name, at, len) = ic::filedata::stored_at(first)?;
        if !is_video(&name) || len > MAX_BYTES { return None; }
        // (every object as long as the first, the last one shorter: filedata::split)
        let step = self.objects.get(&0).map_or_else(|| self.partial[&0].1 as usize, |o| o.len());
        let (mut data, mut known) = (vec![0; at + len], vec![false; at + len]);
        for o in 0..ic::receiver::n_objects(&l) {
            let from = (o * step).min(data.len());
            let mut put = |d: &[u8], k: Option<&Vec<bool>>| {
                let n = d.len().min(data.len() - from);
                data[from..from + n].copy_from_slice(&d[..n]);
                match k {
                    Some(k) => (0..n.min(k.len())).for_each(|i| known[from + i] = k[i]),
                    None => known[from..from + n].fill(true),
                }
            };
            if let Some(d) = self.objects.get(&(o as u8)) { put(d, None) }
            else if let Some((d, _)) = self.partial.get(&(o as u8)) { put(d, self.partial_known.get(&(o as u8))) }
        }
        Some((data.split_off(at), known.split_off(at)))
    }

    /// The two-way link's one object of a picture and its preview, as far as known.
    fn joined(&self) -> Option<(Vec<u8>, Vec<bool>)> {
        if let Some(d) = self.objects.get(&0) { return Some((d.clone(), vec![true; d.len()])); }
        Some((self.partial.get(&0)?.0.clone(), self.partial_known.get(&0)?.clone()))
    }

    /// The preview's bytes, once they are all here.
    fn preview_bytes(&self, l: &Layout) -> Option<Vec<u8>> {
        if l.mode != ic::picture::LAYOUT_STREAM_PREVIEW { return None; }
        if !ic::picture::is_joined(l) { return self.objects.get(&0).cloned(); }
        let (d, k) = self.joined()?;
        let (from, to) = ic::picture::joined_at(&d, &k)?;
        (to > from && to <= d.len() && k[from..to].iter().all(|k| *k)).then(|| d[from..to].to_vec())
    }

    /// Does this event belong to a piece of live video?
    fn is_live(&mut self, e: &StreamEvent) -> bool {
        match e {
            StreamEvent::Rx(Event::Layout(l)) => self.live_now = ic::receiver::is_live(l).then_some(*l),
            StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) if ic::receiver::is_live(&h.layout) => { self.live_modem = h.modem.clone(); return false; }
            StreamEvent::Rx(Event::Preamble { .. } | Event::Block { .. } | Event::CodewordFailed { .. } | Event::Hint { .. } | Event::Link { .. } | Event::SymbolRows { .. }) => return false,
            _ => {}
        }
        self.live_now.is_some()
    }

    /// What was received before stays as it is: the player gets the piece, the lamps their event.
    fn apply_live(&mut self, e: StreamEvent, watch: &Locked<ic::live::Watch>) -> Option<RxEvent> {
        self.status.set_time(self.now());
        let l = self.live_now?;
        match e {
            StreamEvent::Rx(Event::Object { ref data, .. }) => {
                let mut w = watch.lock();
                let new = w.add(&l, data);
                let out = RxEvent::Live { id: l.height - 1, new, blocks: w.blocks, lost: w.lost };
                drop(w);
                if let StreamEvent::Rx(e) = &e { self.status.event(e); }
                Some(out)
            }
            StreamEvent::Rx(e) => { self.status.event(&e); None }
            StreamEvent::Done(d) => {
                // (a piece that was only expected, and nothing came: the stream ended with the one before)
                let r = d.result.as_ref();
                if r.is_none_or(|r| r.headers_ok > 0 || r.codewords_failed < r.codewords_total) {
                    self.live_end = (r.map(|r| r.ok()), r.filter(|r| r.codewords_total > 0)
                        .map(|r| (r.codewords_total - r.codewords_failed.min(r.codewords_total)) as f64 / r.codewords_total as f64));
                }
                self.status.done(self.live_end.0, self.live_end.1);
                self.live_now = None;
                None
            }
            StreamEvent::Post { .. } => None,
        }
    }

    fn apply(&mut self, e: StreamEvent) -> RxEvent {
        match e {
            StreamEvent::Post { done, total } => RxEvent::Post { done, total },
            StreamEvent::Done(d) => {
                self.status.set_time(self.now());
                // the data lamp after the end: the share of ALL the transmission's codewords
                let share = d.result.as_ref().filter(|r| r.codewords_total > 0)
                    .map(|r| r.codewords_total.saturating_sub(r.codewords_failed) as f64 / r.codewords_total as f64);
                self.status.done(d.result.as_ref().map(|r| r.ok()), share);
                match d.result {
                    Some(r) => {
                        self.codec = r.codec;
                        if r.damaged {
                            self.objects.clear(); // (all but the last were announced before the check)
                        }
                        for (&o, v) in &r.objects {
                            if let Some(v) = v {
                                self.objects.insert(o as u8, v.clone());
                            }
                        }
                        self.partial = r.partial.iter().filter(|(o, _)| !self.objects.contains_key(&(**o as u8)))
                            .map(|(&o, p)| (o as u8, p.clone())).collect();
                        self.partial_known = r.partial_known.iter().filter(|(o, _)| self.partial.contains_key(&(**o as u8)))
                            .map(|(&o, k)| (o as u8, k.clone())).collect();
                        let total = r.codewords_total;
                        let mut text = format!("{}, {}, depth {}; {} preambles, {} headers, codewords {}/{total}, offset {:+.2} Hz",
                                               r.modem, r.fec, r.interleave_depth, r.syncs_found, r.headers_ok,
                                               total - r.codewords_failed, r.freq_offset_hz);
                        if let Some(snr) = r.analog_snr_db {
                            text += &format!("; analog, carrier SNR {snr:.1} dB");
                        }
                        if r.earlier_packets > 0 {
                            text += &format!("; {} packets kept from an earlier transmission", r.earlier_packets);
                        }
                        if r.damaged {
                            text += ". The parts do not add up to what was sent: packets of another transmission are among them. \
                                     Kept: send it again";
                        } else if !r.ok() {
                            text += ". Kept: the next transmission of this picture (again, Send more, a beacon) adds what is missing";
                        }
                        RxEvent::Done { ok: r.ok(), complete: r.objects.values().filter(|v| v.is_some()).count(),
                                        n: ic::receiver::n_objects(&r.layout), damaged: r.damaged, text }
                    }
                    None => RxEvent::Done { ok: false, complete: 0, n: 0, damaged: false, text: d.reason },
                }
            }
            StreamEvent::Rx(ev) => {
                self.status.set_time(self.now());
                self.status.event(&ev);
                match ev {
                    Event::Preamble { start, score, freq_offset_hz, header, newer, fast_header } => {
                        self.sstv_shown = false; // the lamps show Phonon again
                        // another modem: the last one's points are not its own
                        if let Some(h) = header.as_ref().filter(|h| h.modem != self.constellation.modem) {
                            self.constellation = ConstellationView { modem: h.modem.clone(), ..Default::default() };
                        }
                        let text = match &header {
                            None => newer.map(|n| format!("NEWER protocol ({n}): update the app")),
                            Some(h) => Some(format!("{}, {}, depth {}, {}", h.modem, h.fec, h.depth, ic::tx::segment_label(h))),
                        };
                        let (postamble, link) = header.as_ref().map_or((false, false), |h| (h.postamble, h.link.is_some()));
                        let band = header.as_ref().and_then(|h| ic::receiver::on_air_band_hz(&h.modem)).map(|(lo, hi)| [lo, hi]);
                        let blip = match fast_header { Some(true) => "fast", Some(false) => "robust", None => "?" };
                        RxEvent::Preamble { t: start as f64 / FS, score, df: freq_offset_hz, blip, header: text, postamble, band, link }
                    }
                    Event::Layout(l) => {
                        self.layout = Some(l);
                        self.objects.clear();
                        self.partial.clear();
                        self.partial_known.clear();
                        self.codec = 0;
                        self.strips = None;
                        self.av1_preview = None;
                        self.av1_front = None;
                        self.file = None;
                        self.saved.clear();
                        self.save_error = None;
                        self.saving = false;
                        self.content += 1;
                        self.failed.clear();
                        RxEvent::Layout { n: ic::receiver::n_objects(&l), file: l.mode == ic::picture::LAYOUT_FILE,
                                          size: [l.width, l.height] }
                    }
                    Event::Packet { obj, esi, k, block, codec, margin } => {
                        self.codec = codec;
                        RxEvent::Packet { obj, esi, k, block, label: self.label(obj as usize),
                                          margin: margin.map_or(-1, |m| m as i8) }
                    }
                    Event::CodewordFailed { block, .. } => RxEvent::CodewordFailed { block },
                    Event::Memory { note, .. } => RxEvent::Memory {
                        packets: note.packets,
                        cells: note.known.iter().map(|&(o, e)| [o as usize, e as usize]).collect(),
                        rows: note.k.iter().map(|&(o, k)| (o, self.label(o as usize), k)).collect() },
                    Event::Repeat { image_id, .. } => RxEvent::Repeat { image_id },
                    Event::Link { frame, snr_db, .. } => RxEvent::Link { text: format!("{frame:?}"), snr_db },
                    Event::Hint { modem, start, end, freq_offset_hz, score } => {
                        let band = ic::receiver::on_air_band_hz(&modem).map(|(lo, hi)| [lo, hi]);
                        RxEvent::Hint { modem, t: start as f64 / FS, end: end as f64 / FS, df: freq_offset_hz, score, band }
                    }
                    Event::Partial { obj, data, length, known } => {
                        if !self.objects.contains_key(&obj) {
                            self.partial.insert(obj, (data, length));
                            self.heard += 1;
                            match known {
                                Some(k) => self.partial_known.insert(obj, k),
                                None => self.partial_known.remove(&obj),
                            };
                        }
                        RxEvent::Partial { obj }
                    }
                    Event::Object { obj, data } => {
                        self.objects.insert(obj, data);
                        self.heard += 1;
                        RxEvent::Object { obj, label: self.label(obj as usize) }
                    }
                    Event::AnalogProgress { obj, data } => {
                        self.objects.insert(obj, data);
                        RxEvent::AnalogProgress { obj }
                    }
                    Event::SymbolRows { modem, start, symbols, tones, arrays, first, levels, picked } => {
                        // a new block: its map starts empty, the whole width known
                        if self.live_map != Some(start) {
                            self.live_map = Some(start);
                            self.constellation = ConstellationView { modem, symbols: Some(SymbolMapView {
                                tones, symbols, arrays, ..Default::default() }), ..Default::default() };
                        }
                        // (rows after a gap, or of a map the block replaced, are dropped)
                        if let Some(m) = self.constellation.symbols.as_mut().filter(|m| m.sent.is_empty() && m.picked.len() == first) {
                            m.levels.extend(levels);
                            m.picked.extend(picked);
                        }
                        RxEvent::Symbols {}
                    }
                    Event::Block { modem, snr_db, view, .. } => {
                        self.live_map = None;
                        let symbols = view.symbols.map(|m| SymbolMapView { tones: m.tones, symbols: m.sent.len(), levels: m.levels, sent: m.sent,
                                                                               picked: m.picked, arrays: m.arrays });
                        self.constellation = ConstellationView { modem, bpc: view.bpc, snr_db: view.snr_db.or(snr_db), points: view.points, trust: view.trust, symbols };
                        RxEvent::Block {}
                    }
                }
            }
        }
    }

    /// The whole file's bytes and the content's number, if it is complete, not opened yet,
    /// and this passphrase has not failed on it before.
    fn open_job(&self, passphrase: &str) -> Option<(Vec<u8>, u64)> {
        let l = self.layout.filter(|l| l.mode == ic::picture::LAYOUT_FILE)?;
        let n = ic::receiver::n_objects(&l);
        if self.file.is_some() || !(0..n).all(|i| self.objects.contains_key(&(i as u8)))
            || self.failure(passphrase).is_some() {
            return None;
        }
        Some(((0..n).flat_map(|i| self.objects[&(i as u8)].iter().copied()).collect(), self.content))
    }

    fn failure(&self, passphrase: &str) -> Option<&OpenError> {
        let d = digest(passphrase);
        self.failed.iter().find(|(k, _)| *k == d).map(|(_, e)| e)
    }

    /// What opening content number `content` gave: kept if it is still this content and no
    /// other call opened it meanwhile.
    fn opened(&mut self, content: u64, passphrase: &str, result: std::result::Result<FileData, OpenError>) {
        if content != self.content || self.file.is_some() {
            return;
        }
        match result {
            Ok(f) => (self.file, self.heard) = (Some(f), self.heard + 1),
            Err(e) => self.failed.push((digest(passphrase), e)),
        }
    }

    /// The opened file's (name, bytes) while it is not saved anywhere; None: saved, or
    /// another call is saving it now.
    fn save_job(&mut self) -> Option<(String, Vec<u8>, u64)> {
        let f = self.file.as_ref().filter(|_| self.saved.is_empty() && !self.saving)?;
        self.saving = true;
        Some((f.name.clone(), f.data.clone(), self.content))
    }

    fn save_done(&mut self, content: u64, saved: std::io::Result<PathBuf>) {
        if content != self.content {
            return; // (another content came meanwhile)
        }
        self.saving = false;
        match saved {
            Ok(p) => (self.saved, self.save_error) = (p.to_string_lossy().into_owned(), None),
            Err(e) => self.save_error = Some(e.to_string()),
        }
    }

    /// What is known now, and the signature to describe (outside this lock).
    fn file_info(&self, passphrase: &str) -> (FileInfo, Option<ic::signing::Signature>) {
        let Some(l) = self.layout.filter(|l| l.mode == ic::picture::LAYOUT_FILE) else { return (FileInfo::default(), None) };
        let n = ic::receiver::n_objects(&l);
        let sealed = self.objects.get(&0).is_some_and(|o| ic::crypto::is_sealed(o));
        let have = self.objects.len();
        if self.file.is_none() {
            match self.failure(passphrase) {
                Some(e @ (OpenError::NeedPassphrase | OpenError::WrongPassphrase)) => {
                    return (FileInfo { complete: Some(false), locked: Some(true), sealed: Some(true),
                                       wrong: Some(*e == OpenError::WrongPassphrase), parts: Some(have), n: Some(n),
                                       ..FileInfo::default() }, None);
                }
                Some(OpenError::Bad(b)) => {
                    return (FileInfo { complete: Some(false), bad: Some(b.to_string()), sealed: Some(sealed),
                                       parts: Some(have), n: Some(n), ..FileInfo::default() }, None);
                }
                None => {}
            }
        }
        let Some(f) = &self.file else {
            let info = self.objects.get(&0).and_then(|o| ic::filedata::peek(o));
            // a text message's text so far: object 0 whole, or its start received in order
            // (the "partial" events of rx.rs); unchecked until the file's CRC comes
            let first = self.objects.get(&0).or(self.partial.get(&0).map(|p| &p.0));
            let preview = first.and_then(|o| ic::filedata::preview_text(o)).map(|t| ic::link::texts_shown(&t));
            let info = info.or_else(|| first.and_then(|o| ic::filedata::peek(o)));
            return (FileInfo { complete: Some(false), name: Some(info.as_ref().map_or(String::new(), |i| i.0.clone())),
                               size: Some(info.as_ref().map_or(0, |i| i.1 as usize)),
                               text: Some(info.as_ref().is_some_and(|i| i.2)), sealed: Some(sealed), parts: Some(have),
                               n: Some(n), message: preview, ..FileInfo::default() }, None);
        };
        let (message, cut) = if f.text { ic::filedata::shown_text(&f.data) } else { Default::default() };
        (FileInfo { complete: Some(true), name: Some(f.name.clone()), size: Some(f.data.len()), text: Some(f.text),
                    voice: Some(f.voice), image: Some(f.image), sealed: Some(f.sealed), signature: Some(None),
                    message: Some(ic::link::texts_shown(&message)), message_cut: Some(cut),
                    crc_ok: Some(f.crc_ok), saved: Some(self.saved.clone()), save_error: self.save_error.clone(),
                    ..FileInfo::default() },
         f.signature.clone())
    }
}

/// The passphrase's digest (crypto::passphrase_digest; None: no passphrase).
fn digest(passphrase: &str) -> Option<[u8; 32]> {
    (!passphrase.is_empty()).then(|| ic::crypto::passphrase_digest(passphrase))
}

/// Into dir under its clean name, never overwriting ("name (1).ext").
fn save(dir: &Path, name: &str, data: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = ic::filedata::safe_name(name);
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name.as_str(), ""),
    };
    let mut path = dir.join(&name);
    let mut i = 1;
    while path.exists() {
        path = dir.join(format!("{stem} ({i}){ext}"));
        i += 1;
    }
    crate::write_whole(&path, data)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A receiver holding a whole sealed file, as if it had been received.
    fn receiver_with_sealed(pw: &str) -> Receiver {
        let seal = ic::filedata::Seal { passphrase: Some(pw), signer: None };
        let objects = ic::filedata::encode(b"meet at noon", "note.txt", 64, true, false, false, &seal).unwrap();
        let r = Station::new().receiver();
        r.with(|r| {
            r.layout = Some(Layout { mode: ic::picture::LAYOUT_FILE, width: objects.len() as u16, height: 0, cols: 1, rows: 1 });
            r.content += 1;
            r.objects = objects.into_iter().enumerate().map(|(i, o)| (i as u8, o)).collect();
        });
        r
    }

    fn info(r: &Receiver, pw: &str) -> FileInfo {
        let dir = std::env::temp_dir().join(format!("phonon_c6c_{}_{}", std::process::id(), pw));
        let v = r.file_info(&dir, pw);
        let _ = std::fs::remove_dir_all(&dir);
        v
    }

    /// Another file received by `r`: `name` with `data`, its CRC damaged on request.
    fn hold(r: &Receiver, name: &str, data: &[u8], wrong_crc: bool) {
        let mut w = ic::filedata::wrap(data, name, false, false, false);
        if wrong_crc {
            *w.last_mut().unwrap() ^= 1; // (the file's bytes stand last)
        }
        r.with(|r| {
            r.apply(StreamEvent::Rx(Event::Layout(Layout { mode: ic::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 })));
            r.objects.insert(0, w);
        });
    }

    /// Audit a5-10: a file never replaces another of its name, a new one is never shown as the
    /// one before, a wrong CRC is shown as wrong, and nothing half-written stays.
    #[test]
    fn received_files_are_saved_side_by_side() {
        let dir = std::env::temp_dir().join(format!("phonon_saved_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r = Station::new().receiver();
        for (data, name, crc_ok) in [(&b"one"[..], "a.bin", true), (b"two!", "a (1).bin", true), (b"three", "a (2).bin", false)] {
            hold(&r, "a.bin", data, !crc_ok);
            for _ in 0..2 {
                let f = r.file_info(&dir, ""); // (asked again: saved once)
                assert_eq!((f.size, f.crc_ok, f.save_error), (Some(data.len()), Some(crc_ok), None));
                assert_eq!(f.saved.as_deref(), Some(&*dir.join(name).to_string_lossy()));
            }
            assert_eq!(std::fs::read(dir.join(name)).unwrap() == data, crc_ok);
        }
        assert_eq!(std::fs::read(dir.join("a.bin")).unwrap(), b"one");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit a4-4: the folder is gone (a stick pulled out): said, the bytes stay at hand, and the
    /// next look, with a folder that works, saves the file.
    #[test]
    fn a_file_that_could_not_be_saved_is_told_and_tried_again() {
        let dir = std::env::temp_dir().join(format!("phonon_unsaved_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let in_the_way = dir.join("folder");
        std::fs::write(&in_the_way, "a file where the folder should be").unwrap();
        let r = Station::new().receiver();
        hold(&r, "a.bin", b"one", false);
        let f = r.file_info(&in_the_way, "");
        assert_eq!((f.complete, f.saved.as_deref()), (Some(true), Some("")));
        assert!(f.save_error.is_some_and(|e| !e.is_empty()));
        assert_eq!(r.file_bytes(), b"one");
        std::fs::remove_file(&in_the_way).unwrap();
        let f = r.file_info(&in_the_way, "");
        assert_eq!((f.saved, f.save_error), (Some(in_the_way.join("a.bin").to_string_lossy().into_owned()), None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A text message still arriving: its text so far (from object 0's start received in
    /// order, the "partial" events) with complete false; nothing of it yet: no message.
    #[test]
    fn a_text_so_far() {
        let text: String = (0..200).map(|i| format!("line {i} Привіт\n")).collect();
        let w = ic::filedata::wrap(text.as_bytes(), ic::filedata::TEXT_NAME, true, false, false);
        let r = Station::new().receiver();
        let set = |n: usize| r.with(|r| {
            r.layout = Some(Layout { mode: ic::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 });
            r.partial.insert(0, (w[..n].to_vec(), w.len() as u32));
        });
        set(20);
        let f = info(&r, "");
        assert_eq!((f.complete, f.message.as_deref()), (Some(false), None));
        set(w.len() * 2 / 3);
        let f = info(&r, "");
        let m = f.message.unwrap();
        assert!(!m.is_empty() && text.starts_with(&m) && m.len() < text.len());
        assert_eq!((f.complete, f.text, f.name.as_deref()), (Some(false), Some(true), Some(ic::filedata::TEXT_NAME)));
    }

    /// C6c: a wrong passphrase is answered from memory the second time (no Argon2id); the
    /// right one opens the file; while a file is being opened, the receiver is not locked.
    #[test]
    fn file_opened_without_the_lock() {
        let r = receiver_with_sealed("right");
        let v = info(&r, "");
        assert_eq!((v.locked, v.wrong), (Some(true), Some(false)), "{v:?}");
        let v = info(&r, "wrong");
        assert_eq!((v.locked, v.wrong), (Some(true), Some(true)), "{v:?}");
        assert!(r.with(|r| r.open_job("wrong").is_none()), "a wrong passphrase is not tried twice");
        assert_eq!(info(&r, "wrong").wrong, Some(true));
        assert_eq!(r.with(|r| r.failed.len()), 2, "(none and wrong)");

        // the right passphrase on another thread; meanwhile the receiver's lock is free
        let start = std::time::Instant::now();
        let other = r.clone();
        let opener = std::thread::spawn(move || info(&other, "right"));
        let mut longest_wait = std::time::Duration::ZERO;
        while !opener.is_finished() {
            let t = std::time::Instant::now();
            r.with(|r| r.file.is_none());
            longest_wait = longest_wait.max(t.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let opening = start.elapsed();
        let v = opener.join().unwrap();
        assert_eq!((v.complete, v.message.as_deref()), (Some(true), Some("meet at noon")), "{v:?}");
        // (Argon2id with 64 MiB takes far longer than a lock held for copying a few bytes)
        assert!(longest_wait * 4 < opening, "the lock was held while opening: waited {longest_wait:?} of {opening:?}");
    }

    /// DECISIONS I1: a receiver at work (here its lock held for 2 s, as a long feed holds
    /// it) never makes a call on another receiver of the same station wait.
    #[test]
    fn a_busy_receiver_never_blocks_another() {
        use std::time::{Duration, Instant};
        let station = Station::new();
        let (a, b) = (station.receiver(), station.receiver());
        let busy = a.state.clone();
        let (started, is_busy) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let _g = busy.lock();
            started.send(()).unwrap();
            std::thread::sleep(Duration::from_secs(2));
        });
        is_busy.recv().unwrap();
        let t = Instant::now();
        b.feed(&vec![0.0; FS as usize / 10]);
        b.receiving();
        let other = t.elapsed();
        let t = Instant::now();
        drop(a);
        let closing = t.elapsed();
        assert!(other < Duration::from_millis(500), "another receiver waited {other:?}");
        assert!(closing < Duration::from_millis(500), "closing the busy receiver waited {closing:?}");
        holder.join().unwrap();
    }

    /// A transmission whose packets are all there but are not the content its image_id was made
    /// from (PROTOCOL 8): the end says "damaged", nothing is announced or saved as received.
    #[test]
    fn a_damaged_file_is_not_given_as_received() {
        let (modem, fec) = ("air-16qam", ic::ldpc::name_of("ldpc23").unwrap());
        let layout = Layout { mode: ic::picture::LAYOUT_FILE, width: 2, height: 0, cols: 1, rows: 1 };
        let size = ic::rx::BlockParams { fec, depth: 1, rv: 0, contents: ic::packet::Contents::NONE, row: 0 }.symbol_size();
        let mut w = ic::filedata::wrap(b"meet at noon", "note.txt", true, false, false);
        w.resize(2 * size, 0); // (two objects of one packet)
        let parts: Vec<&[u8]> = w.chunks(size).collect();
        let right = ic::packet::make_image_id(&parts);
        for id in [right, right ^ 1] {
            let h = ic::header::Header { link: None, modem: modem.into(), fec: "ldpc23".into(), depth: 1, n_blocks: 2, first_block: 0, image_id: id,
                                         layout, total_blocks: 2, postamble: false, round: 0, rv: 0,
                                         carried: ic::header::Carried::of(&layout, ic::packet::CODEC_FILE, &parts).unwrap() };
            let kind = ic::receiver::header_kind(modem);
            let mut x = vec![0.0; 24_000];
            assert_eq!(kind, ic::header::Kind::Short);
            x.extend(ic::signals::start_mark());
            x.extend(ic::header::modulate(&h, kind).unwrap());
            for (o, part) in parts.iter().enumerate() {
                let packet = ic::packet::build_packet(ic::packet::CODEC_FILE, id, o as u8, size as u32, 0, part).unwrap();
                let codeword = ic::ldpc::code_of(fec).unwrap().encode(&packet).unwrap();
                x.extend(ic::ofdm::OfdmModem::by_name(modem).unwrap().modulate_block(&ic::interleave::interleave(&[&codeword])));
            }
            x.extend(vec![0.0; 96_000]);
            let r = Station::new().receiver();
            for piece in x.chunks(4_800) {
                r.feed(piece);
            }
            r.flush();
            let ev: Vec<RxEvent> = std::iter::from_fn(|| r.next_event()).collect();
            let done: Vec<(bool, bool, usize)> = ev.iter().filter_map(|e| match e {
                RxEvent::Done { ok, damaged, complete, .. } => Some((*ok, *damaged, *complete)),
                _ => None,
            }).collect();
            let objects = ev.iter().filter(|e| matches!(e, RxEvent::Object { .. })).count();
            // (the first object is announced as it comes, the last only after the check)
            let (f, kept) = (info(&r, ""), r.parts().objects.len());
            if id == right {
                assert_eq!((done, objects, kept, f.complete), (vec![(true, false, 2)], 2, 2, Some(true)));
            } else {
                assert_eq!((done, objects, kept, f.complete), (vec![(false, true, 0)], 1, 0, Some(false)));
            }
        }
    }

    /// Audit a2-8: 10 kB on air can be 10 MB of text. The app gets the first 256 kB, cut at a whole
    /// letter, and is told so; the file on disk has all of it.
    #[test]
    fn a_huge_text_is_cut_for_the_screen_only() {
        let dir = std::env::temp_dir().join(format!("phonon_text_{}", std::process::id()));
        for (text, cut) in [("\u{457}".repeat(200_000), true), (format!("a{}", "\u{457}".repeat(200_000)), true), ("short".into(), false)] {
            let r = Station::new().receiver();
            r.with(|r| {
                r.layout = Some(Layout { mode: ic::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 });
                r.content += 1;
                r.objects = [(0, ic::filedata::wrap(text.as_bytes(), "long.txt", true, false, false))].into();
            });
            let f = r.file_info(&dir, "");
            let saved = std::fs::read(f.saved.unwrap()).unwrap();
            let shown = f.message.unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!((f.message_cut, saved == text.as_bytes()), (Some(cut), true));
            assert!(text.starts_with(&shown) && shown.len() <= 256 * 1024 && (cut || shown == text), "{} bytes shown", shown.len());
            assert!(!cut || shown.len() > 256 * 1024 - 4);
        }
    }

    /// The JSON shapes the shells read: an empty FileInfo is {}, an event its fields only.
    #[test]
    fn json_shapes() {
        assert_eq!(serde_json::to_string(&FileInfo::default()).unwrap(), "{}");
        assert_eq!(RxEvent::Block {}.json(), "{}");
        assert_eq!(RxEvent::Partial { obj: 3 }.json(), r#"{"obj":3}"#);
        let done = RxEvent::Done { ok: true, complete: 1, n: 1, damaged: false, text: "x".into() };
        assert_eq!((done.kind(), done.json().as_str()), ("done", r#"{"ok":true,"complete":1,"n":1,"damaged":false,"text":"x"}"#));
    }

    /// Three files as audio, received one after another into a folder: the sender's name cannot
    /// lead out of the folder, an equal name does not overwrite, a wrong content CRC is not
    /// shown as right, and at a new transmission's start the file before it is gone.
    #[test]
    fn received_files_on_disk() {
        // the name climbs one folder up, and one up is `top`, which is this test's own
        let top = std::env::temp_dir().join(format!("phonon_files_{}", std::process::id()));
        let dir = top.join("received");
        std::fs::create_dir_all(&dir).unwrap();
        let hostile = r"x\..\..\evil.txt";
        let audio = |text: &str, spoil: bool| {
            // wrap() itself cleans a name, so a harmless one of the same length is replaced after it
            let harmless = "n".repeat(hostile.len());
            let mut w = ic::filedata::wrap(text.as_bytes(), &harmless, false, false, false);
            let at = w.windows(hostile.len()).position(|v| v == harmless.as_bytes()).unwrap();
            w[at..at + hostile.len()].copy_from_slice(hostile.as_bytes());
            if spoil {
                w[at - 2] ^= 1; // the last byte of the content's CRC-32
            }
            let objects: Vec<&[u8]> = w.chunks(w.len().div_ceil(w.len().div_ceil(40))).collect(); // (cut evenly)
            let l = Layout { mode: ic::picture::LAYOUT_FILE, width: objects.len() as u16, height: 0, cols: 1, rows: 1 };
            let p = ic::tx::TxParams::new("air-16qam", None, None, None).unwrap();
            ic::tx::transmit_objects(&objects, &l, ic::packet::CODEC_FILE, &p, 0, ic::tx::MORE_FRACTION).unwrap().0
        };
        let r = Station::new().receiver();
        let mut crc = vec![];
        let mut stale = false;
        for (text, spoil) in [("the first file, forty or more bytes long, 0123456789", false),
                              ("another content under the same name, also long, 98765", false),
                              ("the third one is spoiled: its checksum does not match", true)] {
            let mut x = vec![0.0; 24_000];
            x.extend(audio(text, spoil));
            x.extend(vec![0.0; 96_000]);
            for piece in x.chunks(4_800) {
                r.feed(piece);
                while let Some(e) = r.next_event() {
                    if e.kind() == "layout" {
                        let v = r.file_info(&dir, "");
                        stale |= v.complete == Some(true) && v.crc_ok.is_some();
                    }
                }
            }
            r.flush();
            crc.push(r.file_info(&dir, "").crc_ok);
        }
        let mut files: Vec<String> = vec![];
        for d in [&top, &dir] {
            for f in std::fs::read_dir(d).unwrap().flatten().filter(|f| f.path().is_file()) {
                files.push(f.path().strip_prefix(&top).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
        // (removed before the asserts, so a failure leaves nothing behind)
        let _ = std::fs::remove_dir_all(&top);
        assert!(files.iter().all(|f| f.starts_with("received/")), "outside its folder: {files:?}");
        assert!(files.iter().filter(|f| f.ends_with(".txt")).count() >= 2, "overwritten: {files:?}");
        assert!(!stale, "an old file shown for a new transmission");
        assert_eq!(crc[..2], [Some(true), Some(true)]);
        assert_ne!(crc[2], Some(true), "a wrong CRC passes for right");
    }
}

#[cfg(test)]
mod live_tests {
    use crate::json::{Args, Out, Session};

    /// A camera sent through the calls the apps use, heard through theirs; what was received before stays.
    #[test]
    fn a_camera_from_call_to_call() {
        let s = Session::new();
        let call = |name: &str, a: &str, blobs: &[Vec<u8>]| {
            let a: Vec<serde_json::Value> = serde_json::from_str(a).unwrap();
            s.call(name, &Args(&a), blobs).unwrap()
        };
        let text = |o: Out| match o { Out::Str(t) => t, _ => panic!("no text") };
        let v: serde_json::Value = serde_json::from_str(&text(call("live_open", r#"["air-16qam",1280,720,"usual","short","both",0.8]"#, &[]))).unwrap();
        let (w, h) = (v["width"].as_u64().unwrap() as usize, v["height"].as_u64().unwrap() as usize);
        let (fps, keys) = (v["fps"].as_u64().unwrap() as usize, v["key_frames"].as_u64().unwrap() as usize);
        assert!(v["coder_rate"].as_f64().unwrap() < v["bit_rate"].as_f64().unwrap() && v["delay_s"].as_f64().unwrap() < 3.5);
        let (mut sound, n) = (vec![], 5 * fps);
        let mut read = |frames: usize| {
            let Out::Bytes(b) = call("live_read", &format!("[{frames}]"), &[]) else { panic!() };
            sound.extend(b.chunks(4).map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0));
            !b.is_empty()
        };
        for i in 0..n {
            call("live_push", "[]", &[vec![(40 + 2 * i) as u8; w * h * 3]]);
            read(48_000 / fps);
        }
        call("live_finish", "[]", &[]);
        while read(4800) {}
        let sent: serde_json::Value = serde_json::from_str(&text(call("live_state", "[]", &[]))).unwrap();
        let blocks = sent["sent"].as_u64().unwrap() as usize;
        assert!(blocks >= 5 && sent["dropped"] == 0, "{sent}");
        // a device's own encoder: the number, then the frame
        assert_eq!(text(call("live_number", "[]", &[])), n.to_string());
        call("live_coded", &format!("[{n},{}]", n % keys == 0), &[vec![1, 2, 3]]);
        call("live_close", "[]", &[]);
        let a: Vec<serde_json::Value> = vec![100.into()];
        assert!(s.call("live_read", &Args(&a), &[]).is_err());
        let rx = s.station().receiver();
        let mut kinds = vec![];
        for c in sound.chunks(4800).chain([&vec![0.0; 48_000][..]]) {
            rx.feed(c);
            while let Some(e) = rx.next_event() { kinds.push(e.kind()); }
        }
        rx.flush();
        while let Some(e) = rx.next_event() { kinds.push(e.kind()); }
        assert_eq!(kinds.iter().filter(|k| **k == "live").count(), blocks, "{kinds:?}");
        // (the last piece's header told of blocks that did not follow)
        assert!(kinds.iter().all(|k| ["preamble", "block", "live", "codeword_failed"].contains(k)), "{kinds:?}");
        let l = rx.live().unwrap();
        assert_eq!((l.width, l.height, l.blocks, l.lost), (w, h, blocks, 0));
        let mut frames = 0;
        loop { let f = rx.live_next(); if f.is_empty() { break; } assert_eq!(f.len(), 8 + 3 * w * h); frames += 1; }
        assert_eq!((frames, rx.live().unwrap().waiting_s), (n, 0.0));
    }
}
