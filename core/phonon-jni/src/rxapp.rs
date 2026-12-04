//! The receive screen on the Rust core: a StreamReceiver, the lamps, and what arrived
//! (layout, objects, partly received parts, the file), as event JSON for Kotlin's
//! RxModel (and the Python CLI's phonon/app.py Receiver).
//!
//! Classic SSTV (sstv::Live) listens to the same audio next to the Phonon receiver: its
//! events ("sstv_start", "sstv_progress", "sstv_done") come in the same queue; the
//! picture so far is "sstv_png".
//!
//! Threads: Kotlin feeds from a decoder thread and asks (file_info, the picture) from the
//! event callback on that thread or from another one. Each receiver has its own lock
//! (DECISIONS I1): a call locks only the receiver it names, so one receiver decoding never
//! makes another wait. The World (the table of receivers and the memory of unfinished
//! pictures they share) is locked only to find a receiver, never while one works; the
//! shared memory is locked by the core only for the moment it is read or changed. Events
//! are taken one by one under the receiver's lock and handed to Kotlin with the lock
//! released (the callback calls back in).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use phonon_core as ic;
use ic::filedata::{FileData, OpenError};
use ic::header::Layout;
use ic::rx::{Event, Locked};
use ic::stream::StreamEvent;
use serde_json::{json, Value};

use crate::app::{self, Args, Out, Res, FS};

pub struct RxApp {
    rx: ic::stream::StreamReceiver,
    status: ic::rx_status::RxStatus,
    layout: Option<Layout>,
    objects: BTreeMap<u8, Vec<u8>>,
    /// obj -> (first bytes, length): parts received only partly
    partial: BTreeMap<u8, (Vec<u8>, u32)>,
    file: Option<FileData>,
    saved: String,
    /// the received content's number: +1 with every new layout (an open that ran without
    /// the lock keeps its result only for the content it started from, C6c)
    content: u64,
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
}

enum Pending {
    Phonon(StreamEvent),
    Sstv(ic::sstv::LiveEvent),
}

struct World {
    /// unfinished pictures by image_id, while the app runs (outlives a receiver: a later
    /// transmission completes them even after Stop / Listen)
    memory: Locked<ic::rx::RxMemory>,
    /// each receiver behind its own lock (a `Locked` clone is one more owner, not a copy)
    receivers: HashMap<i64, Locked<RxApp>>,
    next: i64,
}

/// Only to find, add or remove a receiver: never held while one works.
static WORLD: Mutex<Option<World>> = Mutex::new(None);

fn world() -> MutexGuard<'static, Option<World>> {
    let mut w = WORLD.lock().unwrap_or_else(|e| e.into_inner());
    if w.is_none() {
        *w = Some(World { memory: Locked::default(), receivers: HashMap::new(), next: 1 });
    }
    w
}

/// Receiver `h`, found under the World's lock, which is released at once.
fn receiver(h: i64) -> Result<Locked<RxApp>, String> {
    let g = world();
    g.as_ref().unwrap().receivers.get(&h).cloned().ok_or_else(|| "this receiver was closed".to_string())
}

/// `f` on receiver `h`, under that receiver's own lock only.
fn with<T>(h: i64, f: impl FnOnce(&mut RxApp) -> T) -> Result<T, String> {
    let r = receiver(h)?;
    let mut g = r.lock();
    Ok(f(&mut g))
}

pub fn new_receiver() -> i64 {
    let mut g = world();
    let w = g.as_mut().unwrap();
    let h = w.next;
    w.next += 1;
    let rx = ic::stream::StreamReceiver::new(true, true, Some(w.memory.clone()));
    w.receivers.insert(h, Locked::new(RxApp { rx, status: Default::default(), layout: None, objects: BTreeMap::new(),
                                  partial: BTreeMap::new(), file: None, saved: String::new(), content: 0, failed: vec![],
                                  pending: VecDeque::new(),
                                  sstv: ic::sstv::Live::new(true), sstv_pic: None,
                                  sstv_shown: false, sstv_done: false, sstv_ended: None, sstv_on: true, wav: None }));
    h
}

/// Close receiver `h`. Its state goes when the last call still using it ends (a feed on
/// another thread finishes first); never under the World's lock, as dropping a receiver
/// waits for its threads.
pub fn free(h: i64) {
    let r = world().as_mut().unwrap().receivers.remove(&h);
    drop(r);
}

/// Decode these samples; their events wait in `pending` (next_event).
pub fn feed(h: i64, x: &[f64]) -> Result<(), String> {
    with(h, |r| {
        r.rx.feed(x);
        r.pending.extend(r.rx.take_events().into_iter().map(Pending::Phonon));
        if r.sstv_on {
            r.sstv.feed(x);
            r.pending.extend(r.sstv.take_events().into_iter().map(Pending::Sstv));
        }
    })
}

pub fn flush(h: i64) -> Result<(), String> {
    with(h, |r| {
        r.rx.flush();
        r.pending.extend(r.rx.take_events().into_iter().map(Pending::Phonon));
        r.sstv.flush();
        r.pending.extend(r.sstv.take_events().into_iter().map(Pending::Sstv));
    })
}

/// The next waiting event, applied to the state: (kind, JSON) for the listener.
pub fn next_event(h: i64) -> Result<Option<(String, String)>, String> {
    with(h, |r| r.pending.pop_front().map(|e| match e {
        Pending::Phonon(e) => r.apply(e),
        Pending::Sstv(e) => r.apply_sstv(e),
    }))
}

/// 16-bit mono little-endian PCM -> samples.
pub fn pcm16(data: &[u8]) -> Vec<f64> {
    data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0).collect()
}

/// File mode (P6): while the receiver's work waits for one of its threads, wait (the
/// receiver's lock released, so other calls, the UI's too, go on) and go on with feed(&[]);
/// the events after each step are delivered.
fn catch_up(h: i64, deliver: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
    loop {
        let (jobs, running) = with(h, |r| (r.rx.has_jobs(), r.rx.running()))?;
        if !jobs {
            return Ok(());
        }
        if running {
            std::thread::sleep(std::time::Duration::from_millis(2));
            continue;
        }
        with(h, |r| {
            r.rx.feed(&[]);
            r.pending.extend(r.rx.take_events().into_iter().map(Pending::Phonon));
        })?;
        deliver()?;
    }
}

/// The receiver reads a WAV file (P6): a file, not a microphone (StreamReceiver::set_wait),
/// read from the start; `channel` of a stereo file (None: the louder in its first
/// seconds). Called by wav_chunk when not yet.
pub fn wav_begin(h: i64, channel: Option<usize>) -> Result<(), String> {
    with(h, |r| {
        r.rx.set_wait(true);
        r.wav = Some((ic::wav::StreamDecoder::new(FS as u32, channel), ic::wav::Pieces::new(FS as usize / 10)));
    })
}

fn feed_pieces(h: i64, pieces: Vec<Vec<f64>>, deliver: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
    for piece in pieces {
        feed(h, &piece)?;
        deliver()?;
        catch_up(h, deliver)?;
    }
    Ok(())
}

/// The next bytes of a WAV file (any size): decoded and fed in 100 ms pieces, as a
/// microphone gives them; the file is never whole in memory.
pub fn wav_chunk(h: i64, bytes: &[u8], deliver: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
    if with(h, |r| r.wav.is_none())? {
        wav_begin(h, None)?;
    }
    let pieces = with(h, |r| -> Result<Vec<Vec<f64>>, String> {
        let (d, p) = r.wav.as_mut().unwrap();
        Ok(p.push(&d.push(bytes)?))
    })??;
    feed_pieces(h, pieces, deliver)
}

/// The end of the WAV file: the samples still held, then flush.
pub fn wav_end(h: i64, deliver: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
    let pieces = with(h, |r| -> Result<Vec<Vec<f64>>, String> {
        let Some((mut d, mut p)) = r.wav.take() else { return Ok(vec![]) };
        let mut out = p.push(&d.finish()?);
        out.extend(p.finish());
        Ok(out)
    })??;
    feed_pieces(h, pieces, deliver)?;
    flush(h)?;
    deliver()
}

/// A whole WAV file in memory (the old screens): the same way, 64 kB at a time, its
/// louder channel chosen over the whole file (as wav::read does).
pub fn feed_wav(h: i64, data: &[u8], deliver: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
    wav_begin(h, Some(ic::wav::louder_channel(data)?))?;
    for c in data.chunks(65536) {
        wav_chunk(h, c, deliver)?;
    }
    wav_end(h, deliver)
}

/// A whole WAV file: (samples at 48 kHz in 100 ms pieces).
pub fn wav_pieces(data: &[u8]) -> Result<Vec<Vec<f64>>, String> {
    let (x, rate) = ic::wav::read(data)?;
    let x = ic::wav::resample(&x, rate, FS as u32);
    Ok(x.chunks(FS as usize / 10).map(|c| c.to_vec()).collect())
}

pub fn call(h: i64, name: &str, a: &Args) -> Res {
    if name == "file_info" {
        let dir = a.0.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
        let pw = a.0.get(1).and_then(|v| v.as_str()).unwrap_or("").to_string();
        return file_info(h, &dir, &pw).map(Out::Str);
    }
    with(h, |r| match name {
        "detect_sstv" => {
            r.sstv_on = a.0.first().and_then(|v| v.as_bool()).unwrap_or(true);
            Ok(Out::Str(String::new()))
        }
        "spool" => {
            // spool(folder, format): the raw audio a post-processing may need goes to files
            // in this folder, in the source's format ("i16" the recorder, "f32" a file),
            // not to memory (stability plan P5). Before the first piece.
            let dir = a.0.first().and_then(|v| v.as_str()).ok_or("spool: no folder")?;
            let fmt = match a.0.get(1).and_then(|v| v.as_str()).unwrap_or("i16") {
                "i16" => ic::store::SampleFormat::I16,
                "i24" => ic::store::SampleFormat::I24,
                _ => ic::store::SampleFormat::F32,
            };
            let io = crate::spool::FileChunks::new(Path::new(dir))?;
            r.rx.set_store(ic::store::AudioStore::new(fmt, Box::new(io)))?;
            Ok(Out::Str(String::new()))
        }
        "receiving" => Ok(Out::Str(if r.rx.receiving() || r.sstv.receiving() { "True" } else { "False" }.into())),
        "sstv_png" => Ok(Out::Bytes(r.sstv_pic.as_ref().map_or(vec![], |p| {
            ic::image::png_rgb(&p.image, p.mode.width, p.mode.height)
        }))),
        "status_json" => {
            let level = a.0.first().and_then(|v| v.as_f64()).unwrap_or(-120.0);
            let now = r.now();
            r.status.set_time(now);
            // cut off: the receiver stopped, no "done" came and none waits in the queue
            if r.status.active() && r.pending.is_empty() && !r.rx.receiving() {
                r.status.stopped();
            }
            let l = r.status.lamps((level > -119.0).then_some(level), r.rx.pilot_locked());
            if let (true, Some(p)) = (r.sstv_shown, &r.sstv_pic) {
                // SSTV: input, sync pulses, VIS (warn: mode from the pulses), mode, lines, picture;
                // after its end the lamps (not input) hold, pale and go out like Phonon's
                let m = p.mode;
                let picture = if !r.sstv_done { "off" } else if p.rows >= m.height { "ok" } else { "warn" };
                let age = r.sstv_ended.map(|t| now - t);
                // (input fades by what it heard, as with Phonon)
                let mut pale: Vec<&str> = l.pale.iter().filter(|n| **n == "input").cloned().collect();
                let mut f = |name: &'static str, s: &'static str| {
                    let (s, p) = ic::rx_status::faded(s, age);
                    if p {
                        pale.push(name);
                    }
                    s
                };
                let lamps = [f("pilot", if p.syncs > 0 { "ok" } else { "off" }), f("preamble", if p.vis { "ok" } else { "warn" }),
                             f("header", "ok"), f("data", if p.rows > 0 { "ok" } else { "off" }), f("picture", picture)];
                return Ok(Out::Str(json!({
                    "labels": ["input", "sync", "VIS", "mode", "lines", "picture"],
                    "input": l.input, "pilot": lamps[0], "preamble": lamps[1], "header": lamps[2],
                    "data": lamps[3], "picture": lamps[4], "content": "picture", "pale": pale, "pilot_merged": false,
                    "snr_db": if p.snr_db.is_finite() { json!(p.snr_db) } else { Value::Null },
                    "need_db": Value::Null, "modem": format!("SSTV {}", m.name),
                    "text": format!("SSTV {}{}, tuning {:+.0} Hz, clock {:+.0} ppm", m.name,
                                    if p.vis { "" } else { " (no VIS: found by its sync pulses)" },
                                    p.offset_hz, p.clock_ppm),
                    "progress": format!("{} · {}×{} — rows {} of {}", m.name, m.width, m.height, p.rows, m.height)
                }).to_string()));
            }
            Ok(Out::Str(json!({"input": l.input, "pilot": l.pilot, "preamble": l.preamble, "header": l.header,
                               "data": l.data, "picture": l.picture, "content": l.content, "pale": l.pale,
                               "pilot_merged": l.pilot_merged, "snr_db": l.snr_db, "need_db": l.need_db,
                               "modem": l.modem, "text": l.text, "progress": l.progress}).to_string()))
        }
        "file_bytes" => Ok(Out::Bytes(r.file.as_ref().map_or(vec![], |f| f.data.clone()))),
        "parts" => {
            let mut v = app::parts_json(r.layout.as_ref(), &r.objects, &r.partial);
            v["file"] = json!(r.is_file());
            v["file_image"] = json!(r.file.as_ref().is_some_and(|f| f.image));
            Ok(Out::Str(v.to_string()))
        }
        _ => Err(format!("no such receiver call: {name}")),
    })?
}

impl RxApp {
    /// Audio seconds fed so far: the lamps' clock (a file read fast keeps its end state).
    fn now(&self) -> f64 {
        self.rx.store().end() as f64 / FS
    }

    fn is_file(&self) -> bool {
        self.layout.is_some_and(|l| l.mode == ic::picture::LAYOUT_FILE)
    }

    fn label(&self, obj: usize) -> String {
        ic::picture::object_label(self.layout.as_ref(), obj)
    }

    /// An SSTV event: (kind, JSON); the picture itself through "sstv_png".
    fn apply_sstv(&mut self, e: ic::sstv::LiveEvent) -> (String, String) {
        use ic::sstv::LiveEvent;
        let (kind, p) = match e {
            LiveEvent::Start(p) => ("sstv_start", p),
            LiveEvent::Progress(p) => ("sstv_progress", p),
            LiveEvent::Done(p) => ("sstv_done", p),
        };
        let m = p.mode;
        let out = json!({"mode": m.key, "name": m.name, "family": m.family, "width": m.width,
                         "height": m.height, "seconds": m.seconds(), "rows": p.rows, "vis": p.vis,
                         "offset_hz": p.offset_hz, "clock_ppm": p.clock_ppm,
                         "snr_db": if p.snr_db.is_finite() { json!(p.snr_db) } else { Value::Null },
                         "complete": p.rows >= m.height, "notes": p.notes});
        self.sstv_pic = Some(p);
        self.sstv_shown = true;
        self.sstv_done = kind == "sstv_done";
        self.sstv_ended = self.sstv_done.then(|| self.now());
        (kind.to_string(), out.to_string())
    }

    /// android_bridge.Receiver._event
    fn apply(&mut self, e: StreamEvent) -> (String, String) {
        let (kind, out): (&str, Value) = match e {
            // the post-processing's progress (the UI shows it later; unknown kinds are ignored)
            StreamEvent::Post { done, total } => ("post", json!({"done": done, "total": total})),
            StreamEvent::Done(d) => {
                self.status.set_time(self.now());
                // the data lamp after the end: the share of ALL the transmission's codewords
                let share = d.result.as_ref().filter(|r| r.codewords_total > 0)
                    .map(|r| r.codewords_total.saturating_sub(r.codewords_failed) as f64 / r.codewords_total as f64);
                self.status.done(d.result.as_ref().map(|r| r.ok()), share);
                let out = match d.result {
                    Some(r) => {
                        for (&o, v) in &r.objects {
                            if let Some(v) = v {
                                self.objects.insert(o as u8, v.clone());
                            }
                        }
                        self.partial = r.partial.iter().filter(|(o, _)| !self.objects.contains_key(&(**o as u8)))
                            .map(|(&o, p)| (o as u8, p.clone())).collect();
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
                        if !r.ok() {
                            text += ". Kept: the next transmission of this picture (again, Send more, a beacon) adds what is missing";
                        }
                        json!({"ok": r.ok(), "complete": r.objects.values().filter(|v| v.is_some()).count(),
                               "n": ic::receiver::n_objects(&r.layout), "text": text})
                    }
                    None => json!({"ok": false, "complete": 0, "n": 0, "text": d.reason}),
                };
                ("done", out)
            }
            StreamEvent::Rx(ev) => {
                self.status.set_time(self.now());
                self.status.event(&ev);
                match ev {
                    Event::Preamble { start, score, freq_offset_hz, header, newer, fast_header } => {
                        self.sstv_shown = false;           // the lamps show Phonon again
                        let text = match &header {
                            None => newer.map(|n| format!("NEWER protocol ({n}): update the app")),
                            Some(h) => Some(format!("{}, {}, depth {}, {}", h.modem, h.fec, h.depth, ic::tx::segment_label(h))),
                        };
                        let blip = match fast_header { Some(true) => "fast", Some(false) => "robust", None => "?" };
                        ("preamble", json!({"t": start as f64 / FS, "score": score, "df": freq_offset_hz, "blip": blip,
                                            "header": text}))
                    }
                    Event::Layout(l) => {
                        self.layout = Some(l);
                        self.objects.clear();
                        self.partial.clear();
                        self.file = None;
                        self.saved.clear();
                        self.content += 1;
                        self.failed.clear();
                        ("layout", json!({"n": ic::receiver::n_objects(&l), "file": l.mode == ic::picture::LAYOUT_FILE,
                                          "size": [l.width, l.height]}))
                    }
                    Event::Packet { obj, esi, k, block } =>
                        ("packet", json!({"obj": obj, "esi": esi, "k": k, "block": block, "label": self.label(obj as usize)})),
                    Event::CodewordFailed { block, .. } => ("codeword_failed", json!({"block": block})),
                    Event::Memory { note, .. } => ("memory", json!({
                        "packets": note.packets,
                        "cells": note.known.iter().map(|&(o, e)| [o as usize, e as usize]).collect::<Vec<_>>(),
                        "rows": note.k.iter().map(|&(o, k)| json!([o, self.label(o as usize), k])).collect::<Vec<_>>()})),
                    Event::Partial { obj, data, length } => {
                        if !self.objects.contains_key(&obj) {
                            self.partial.insert(obj, (data, length));
                        }
                        ("partial", json!({"obj": obj}))
                    }
                    Event::Object { obj, data } => {
                        self.objects.insert(obj, data);
                        ("object", json!({"obj": obj, "label": self.label(obj as usize)}))
                    }
                    Event::AnalogProgress { obj, data } => {
                        self.objects.insert(obj, data);
                        ("analog_progress", json!({"obj": obj}))
                    }
                    Event::Block { .. } => ("block", json!({})),
                }
            }
        };
        (kind.to_string(), out.to_string())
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
    /// other call opened it meanwhile; an opened file is saved into dir.
    fn opened(&mut self, content: u64, passphrase: &str, result: Result<FileData, OpenError>, dir: &str) {
        if content != self.content || self.file.is_some() {
            return;
        }
        match result {
            Ok(f) => {
                self.saved = save(Path::new(dir), &f).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                self.file = Some(f);
            }
            Err(e) => self.failed.push((digest(passphrase), e)),
        }
    }

    /// android_bridge.Receiver.file_info's answer from what is known now.
    fn file_json(&self, passphrase: &str) -> String {
        let Some(l) = self.layout.filter(|l| l.mode == ic::picture::LAYOUT_FILE) else { return "{}".into() };
        let n = ic::receiver::n_objects(&l);
        let sealed = self.objects.get(&0).is_some_and(|o| ic::crypto::is_sealed(o));
        let have = self.objects.len();
        if self.file.is_none() {
            match self.failure(passphrase) {
                Some(e @ (OpenError::NeedPassphrase | OpenError::WrongPassphrase)) => {
                    return json!({"complete": false, "locked": true, "sealed": true,
                                  "wrong": *e == OpenError::WrongPassphrase, "parts": have, "n": n}).to_string();
                }
                Some(OpenError::Bad(b)) => {
                    return json!({"complete": false, "bad": b.to_string(), "sealed": sealed, "parts": have, "n": n}).to_string();
                }
                None => {}
            }
        }
        let Some(f) = &self.file else {
            let info = self.objects.get(&0).and_then(|o| ic::filedata::peek(o));
            return json!({"complete": false, "name": info.as_ref().map_or("", |i| i.0.as_str()),
                          "size": info.as_ref().map_or(0, |i| i.1), "text": info.as_ref().is_some_and(|i| i.2),
                          "sealed": sealed, "parts": have, "n": n}).to_string();
        };
        json!({"complete": true, "name": f.name, "size": f.data.len(), "text": f.text, "voice": f.voice,
               "image": f.image, "sealed": f.sealed, "signature": f.signature.as_ref().map(app::signature_json),
               "message": if f.text { String::from_utf8_lossy(&f.data).into_owned() } else { String::new() },
               "crc_ok": f.crc_ok, "saved": self.saved}).to_string()
    }
}

/// The passphrase's digest (crypto::passphrase_digest; None: no passphrase).
fn digest(passphrase: &str) -> Option<[u8; 32]> {
    (!passphrase.is_empty()).then(|| ic::crypto::passphrase_digest(passphrase))
}

/// android_bridge.Receiver.file_info: what is known of a file; once complete it is opened
/// (with the passphrase if sealed) and saved into dir. Opening (Argon2id for a sealed
/// file: 1-3 s on a phone; decompressing) runs WITHOUT the receiver's lock, so feeding the
/// live audio and the other calls go on meanwhile (stability C6c): the bytes are copied
/// out under the lock, opened, and the result is kept under the lock again if the
/// receiver still has the same content.
fn file_info(h: i64, dir: &str, passphrase: &str) -> Result<String, String> {
    if let Some((joined, content)) = with(h, |r| r.open_job(passphrase))? {
        let result = ic::filedata::unwrap(&joined, Some(passphrase));
        with(h, |r| r.opened(content, passphrase, result, dir))?;
    }
    with(h, |r| r.file_json(passphrase))
}

/// filedata.save: into dir under its clean name, never overwriting ("name (1).ext").
fn save(dir: &Path, f: &FileData) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = ic::filedata::safe_name(&f.name);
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
    std::fs::write(&path, &f.data)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A receiver holding a whole sealed file, as if it had been received.
    fn receiver_with_sealed(pw: &str) -> i64 {
        let seal = ic::filedata::Seal { passphrase: Some(pw), signer: None };
        let objects = ic::filedata::encode(b"meet at noon", "note.txt", 64, true, false, false, &seal).unwrap();
        let h = new_receiver();
        with(h, |r| {
            r.layout = Some(Layout { mode: ic::picture::LAYOUT_FILE, width: objects.len() as u16, height: 0,
                                     cols: 1, rows: 1 });
            r.content += 1;
            r.objects = objects.into_iter().enumerate().map(|(i, o)| (i as u8, o)).collect();
        }).unwrap();
        h
    }

    fn info(h: i64, pw: &str) -> Value {
        let dir = std::env::temp_dir().join(format!("phonon_c6c_{}", std::process::id()));
        let v = serde_json::from_str(&file_info(h, dir.to_str().unwrap(), pw).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        v
    }

    /// C6c: a wrong passphrase is answered from memory the second time (no Argon2id); the
    /// right one opens the file; while a file is being opened, the receiver is not locked.
    #[test]
    fn file_opened_without_the_lock() {
        let h = receiver_with_sealed("right");
        let v = info(h, "");
        assert_eq!((v["locked"].as_bool(), v["wrong"].as_bool()), (Some(true), Some(false)), "{v}");
        let v = info(h, "wrong");
        assert_eq!((v["locked"].as_bool(), v["wrong"].as_bool()), (Some(true), Some(true)), "{v}");
        assert!(with(h, |r| r.open_job("wrong").is_none()).unwrap(), "a wrong passphrase is not tried twice");
        assert_eq!(info(h, "wrong")["wrong"].as_bool(), Some(true));
        assert_eq!(with(h, |r| r.failed.len()).unwrap(), 2, "(none and wrong)");

        // the right passphrase on another thread; meanwhile the receiver's lock is free
        let start = std::time::Instant::now();
        let opener = std::thread::spawn(move || info(h, "right"));
        let mut longest_wait = std::time::Duration::ZERO;
        while !opener.is_finished() {
            let t = std::time::Instant::now();
            with(h, |r| r.file.is_none()).unwrap();
            longest_wait = longest_wait.max(t.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let opening = start.elapsed();
        let v = opener.join().unwrap();
        assert_eq!((v["complete"].as_bool(), v["message"].as_str()), (Some(true), Some("meet at noon")), "{v}");
        // (Argon2id with 64 MiB takes far longer than a lock held for copying a few bytes)
        assert!(longest_wait * 4 < opening, "the lock was held while opening: waited {longest_wait:?} of {opening:?}");
        free(h);
    }
    /// DECISIONS I1: a receiver at work (here its lock held for 2 s, as a long feed holds
    /// it) never makes a call on another receiver wait, and closing the busy one returns
    /// at once (its state goes when the work ends). With the former single World lock
    /// both calls below waited the whole 2 s.
    #[test]
    fn a_busy_receiver_never_blocks_another() {
        use std::time::{Duration, Instant};
        let (a, b) = (new_receiver(), new_receiver());
        let busy = receiver(a).unwrap();
        let (started, is_busy) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let _g = busy.lock();
            started.send(()).unwrap();
            std::thread::sleep(Duration::from_secs(2));
        });
        is_busy.recv().unwrap();
        let t = Instant::now();
        feed(b, &vec![0.0; FS as usize / 10]).unwrap();
        with(b, |r| r.rx.receiving()).unwrap();
        let other = t.elapsed();
        let t = Instant::now();
        free(a);
        let closing = t.elapsed();
        assert!(other < Duration::from_millis(500), "another receiver waited {other:?}");
        assert!(closing < Duration::from_millis(500), "closing the busy receiver waited {closing:?}");
        assert!(with(a, |_| ()).is_err(), "a closed receiver is gone");
        holder.join().unwrap();
        free(b);
    }
}
