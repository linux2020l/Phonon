//! The API by name, with JSON arguments and results: what the JNI layer (Kotlin's Core.kt)
//! and phonon-py (the Python CLI's phonon/app.py) call. A [`Session`] is one shell's
//! station, its transmitters and its receivers by handle; each binding keeps one.
//!
//! A call: its name, its arguments as a JSON array, byte arguments ("blobs": a file, a
//! picture's parts). Its result: text (JSON, or a plain answer such as "True") or bytes.
//! The JSON results are the typed results of this crate serialized (serde): a renamed
//! field changes them here, in one place, where the contract test of the shells sees it
//! (DECISIONS I2, option A).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use phonon_core as ic;
use ic::header::Layout;
use ic::link::Mark;
use serde::Serialize;
use serde_json::Value;

use crate::link::LinkSettings;
use crate::transmitter::BuildOptions;
use crate::{modems, pictures, probe, Receiver, Station, Transmitter};

/// What a call gives the shell.
pub enum Out {
    Str(String),
    Bytes(Vec<u8>),
}

impl From<String> for Out {
    fn from(s: String) -> Self {
        Out::Str(s)
    }
}

impl From<&str> for Out {
    fn from(s: &str) -> Self {
        Out::Str(s.to_string())
    }
}

pub type Res = Result<Out, String>;

/// A typed result as its JSON.
fn js<T: Serialize>(v: &T) -> Out {
    Out::Str(serde_json::to_string(v).expect("a result serializes"))
}

fn yes_no(b: bool) -> Out {
    (if b { "True" } else { "False" }).into()
}

/// A call's arguments (a JSON array), read leniently as the shells send them: a missing
/// or null string is "", a number may come as text, a bool as a number.
pub struct Args<'a>(pub &'a [Value]);

impl Args<'_> {
    pub fn str(&self, i: usize) -> Result<String, String> {
        match self.0.get(i) {
            Some(Value::String(s)) => Ok(s.clone()),
            Some(Value::Null) | None => Ok(String::new()),
            Some(v) => Ok(v.to_string()),
        }
    }
    pub fn f64(&self, i: usize) -> Result<f64, String> {
        self.0.get(i).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .ok_or_else(|| format!("argument {i}: a number"))
    }
    pub fn i64(&self, i: usize) -> Result<i64, String> {
        self.f64(i).map(|v| v as i64)
    }
    /// A number that fits the field it goes into (a width of 70000 went out as 4464).
    pub fn field<T: TryFrom<i64>>(&self, i: usize) -> Result<T, String> {
        let v = self.i64(i)?;
        T::try_from(v).map_err(|_| format!("argument {i}: {v} is out of range"))
    }
    pub fn bool(&self, i: usize) -> bool {
        match self.0.get(i) {
            Some(Value::Bool(b)) => *b,
            Some(v) => v.as_f64().is_some_and(|x| x != 0.0),
            None => false,
        }
    }
}

/// One shell's station, transmitters and receivers.
pub struct Session {
    station: Station,
    /// the transmitter of the calls without a handle (the Python CLI: one content, one
    /// transmission, then the process ends)
    tx: Transmitter,
    /// the transmitters by handle (the apps: one for the Transmit screen, one for the
    /// queue); locked only to find, add or remove one, as the receivers
    transmitters: Mutex<HashMap<i64, Arc<Transmitter>>>,
    /// the receivers by handle; locked only to find, add or remove one, never while one
    /// works (DECISIONS I1)
    receivers: Mutex<HashMap<i64, Receiver>>,
    next: AtomicI64,
    /// the video being encoded (one at a time)
    film: Mutex<Option<ic::video::Encoder>>,
    /// the camera being sent (one at a time)
    camera: Mutex<Option<std::sync::Arc<Camera>>>,
}

struct Camera {
    sender: ic::live::Sender,
    speaker: String,
    level: f64,
}

fn delay(name: &str) -> Result<ic::live::Delay, String> { ic::live::Delay::named(name).ok_or_else(|| "short, usual or long".into()) }

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Session {
        Session { station: Station::new(), tx: Transmitter::new(), transmitters: Mutex::new(HashMap::new()),
                  receivers: Mutex::new(HashMap::new()), next: AtomicI64::new(1), film: Mutex::new(None), camera: Mutex::new(None) }
    }

    /// The camera on air, for one call: sound, frames and the encoder have locks of their own, none waits here for another.
    fn live(&self) -> Result<std::sync::Arc<Camera>, String> { self.camera().clone().ok_or_else(|| "no camera is on".into()) }

    fn camera(&self) -> std::sync::MutexGuard<'_, Option<std::sync::Arc<Camera>>> {
        self.camera.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn station(&self) -> &Station {
        &self.station
    }

    /// A new transmitter, with no content yet: its handle.
    pub fn tx_new(&self) -> i64 {
        let h = self.next.fetch_add(1, Ordering::Relaxed);
        self.transmitters.lock().unwrap_or_else(|e| e.into_inner()).insert(h, Arc::new(Transmitter::new()));
        h
    }

    /// Close transmitter `h`: its content and signal go when the last call using it ends.
    pub fn tx_free(&self, h: i64) {
        let t = self.transmitters.lock().unwrap_or_else(|e| e.into_inner()).remove(&h);
        drop(t);
    }

    /// One call on transmitter `h` by name. blobs: the byte arguments.
    pub fn tx_call(&self, h: i64, name: &str, a: &Args, blobs: &[Vec<u8>]) -> Res {
        self.transmit(&*self.transmitter(h)?, name, a, blobs)
    }

    fn transmitter(&self, h: i64) -> Result<Arc<Transmitter>, String> {
        self.transmitters.lock().unwrap_or_else(|e| e.into_inner()).get(&h).cloned()
            .ok_or_else(|| "this transmitter was closed".to_string())
    }

    /// A new receiver of the station: its handle.
    pub fn rx_new(&self) -> i64 {
        let h = self.next.fetch_add(1, Ordering::Relaxed);
        self.receivers.lock().unwrap_or_else(|e| e.into_inner()).insert(h, self.station.receiver());
        h
    }

    /// Close receiver `h`. Its state goes when the last call still using it ends (a feed on
    /// another thread finishes first); never under the table's lock, as dropping a receiver
    /// waits for its threads.
    pub fn rx_free(&self, h: i64) {
        let r = self.receivers.lock().unwrap_or_else(|e| e.into_inner()).remove(&h);
        drop(r);
    }

    /// Receiver `h` (found under the table's lock, which is released at once).
    pub fn receiver(&self, h: i64) -> Result<Receiver, String> {
        self.receivers.lock().unwrap_or_else(|e| e.into_inner()).get(&h).cloned()
            .ok_or_else(|| "this receiver was closed".to_string())
    }

    /// The next waiting event of receiver `h`: (kind, JSON).
    pub fn rx_next_event(&self, h: i64) -> Result<Option<(String, String)>, String> {
        Ok(self.receiver(h)?.next_event().map(|e| (e.kind().to_string(), e.json())))
    }

    /// One call on receiver `h` by name.
    pub fn rx_call(&self, h: i64, name: &str, a: &Args) -> Res {
        let r = self.receiver(h)?;
        match name {
            "file_info" => Ok(js(&r.file_info(Path::new(&a.str(0)?), &a.str(1)?))),
            "detect_sstv" => {
                r.detect_sstv(a.0.first().and_then(|v| v.as_bool()).unwrap_or(true));
                Ok("".into())
            }
            "spool" => {
                // spool(folder, format): before the first piece
                let dir = a.0.first().and_then(|v| v.as_str()).ok_or("spool: no folder")?;
                r.spool(Path::new(dir), a.0.get(1).and_then(|v| v.as_str()).unwrap_or("i16"))?;
                Ok("".into())
            }
            "receiving" => Ok(yes_no(r.receiving())),
            "sstv_png" => Ok(Out::Bytes(r.sstv_png())),
            "av1_png" => Ok(Out::Bytes(r.av1_png())),
            // the row between the exact rows and the preview below them (-1: none), after av1_png
            "av1_front" => Ok(js(&r.av1_front().map_or(-1, |y| y as i64))),
            "picture_caption" => Ok(js(&r.picture_caption())),
            "file_avif_png" => Ok(Out::Bytes(r.file_avif_png())),
            "status_json" => Ok(js(&r.status(a.0.first().and_then(|v| v.as_f64()).unwrap_or(-120.0)))),
            "file_bytes" => Ok(Out::Bytes(r.file_bytes())),
            "video" => Ok(js(&r.video())),
            "video_next" => Ok(Out::Bytes(r.video_next())),
            "live" => Ok(js(&r.live())),
            "live_next" => Ok(Out::Bytes(r.live_next())),
            "video_rewind" => {
                r.video_rewind();
                Ok("".into())
            }
            "parts" => Ok(js(&r.parts())),
            // the two-way link (link.rs, EXPERIMENT); all but take answer the link's view
            // link_open(name, pause_s, lead_in_s, hand, fm_comp, closes, rings, receipts, waits)
            "link_open" => Ok(js(&r.link_open(LinkSettings { name: a.str(0)?, pause_s: a.f64(1)?, lead_in_s: a.f64(2)?, hand: a.bool(3), fm_comp: a.bool(4), closes: a.field(5)?, rings: a.bool(6), receipts: a.field(7)?, waits: a.field(8)? })?)),
            "link_close" => {
                r.link_close();
                Ok("".into())
            }
            "link_view" => Ok(js(&r.link_view()?)),
            // link_call(to, kind)
            "link_call" => Ok(js(&r.link_call(&a.str(0)?, a.field(1)?)?)),
            "link_call_again" => Ok(js(&r.link_call_again()?)),
            "link_answer" => Ok(js(&r.link_answer()?)),
            "link_ignore" => Ok(js(&r.link_ignore()?)),
            "link_end" => Ok(js(&r.link_end()?)),
            "link_drop" => Ok(js(&r.link_drop(a.field(0)?)?)),
            "link_again" => Ok(js(&r.link_again(a.field(0)?)?)),
            "link_tell" => Ok(js(&r.link_tell(&a.str(0)?)?)),
            "link_test" => Ok(js(&r.link_test()?)),
            "link_text" => Ok(js(&r.link_text(&a.str(0)?)?)),
            // link_content(transmitter, label, caption, begun); link_take(transmitter, speaker, level) -> the signal, to be read from it
            "link_content" => Ok(js(&r.link_content(&*self.transmitter(a.i64(0)?)?, &a.str(1)?, &a.str(2)?, a.bool(3))?)),
            "link_take" => Ok(js(&r.link_take(&*self.transmitter(a.i64(0)?)?, &a.str(1)?, a.f64(2)?)?)),
            // link_behind(seconds of sound recorded and not fed yet)
            "link_behind" => {
                r.link_behind(a.f64(0)?);
                Ok("".into())
            }
            // link_sent(seconds of sound recorded and not fed yet)
            "link_sent" => Ok(js(&r.link_sent(a.f64(0)?)?)),
            "constellation" => Ok(js(&r.constellation())),
            _ => Err(format!("no such receiver call: {name}")),
        }
    }

    /// One call by name that needs no handle: the station, the tables, the probe. A
    /// transmitter's call without a handle goes to the session's own one.
    pub fn call(&self, name: &str, a: &Args, blobs: &[Vec<u8>]) -> Res {
        let blob = |what: &str| blobs.first().ok_or_else(|| what.to_string());
        Ok(match name {
            // neural modems (nets.rs): jscc_load(name; blobs = [ONNX]) once per network
            // ("h16_enc", "h16_dec", "c16_enc", "c16_dec"); jscc_loaded(name) -> "True" / "False"
            "jscc_load" => {
                crate::nets::load(&a.str(0)?, blob("the model's bytes are missing")?)?;
                "ok".into()
            }
            "jscc_loaded" => yes_no(crate::nets::loaded(&a.str(0)?)),
            "about" => modems::about().into(),
            "self_test" => modems::self_test().into(),
            "modem_choices" => js(&modems::choices()),
            "modem_properties" => js(&modems::properties()),
            // the FEC "auto" picks for a modem ("" for one without: SSTV, analog, neural)
            "default_fec" => {
                let m = a.str(0)?;
                (if ic::tx::TxParams::new(&m, None, None, None).is_some() { ic::tx::default_fec(&m) } else { "" }).into()
            }
            "sstv_choices" => js(&modems::sstv_choices()),
            "sstv_size" => js(&modems::sstv_size(&a.str(0)?)?),
            "modem_info" => modems::info(&a.str(0)?)?.into(),
            "set_home" => {
                self.station.set_home(a.str(0)?);
                "".into()
            }
            "key_info" => self.station.key().map_or_else(|| "{}".into(), |k| js(&k)),
            "make_key" => js(&self.station.make_key(&a.str(0)?)?),
            "trust_key" => self.station.trust_key(&a.str(0)?)?.into(),
            "trust_another_key" => self.station.trust_another_key(&a.str(0)?)?.into(),
            "key_conflict" => self.station.key_conflict(&a.str(0)?).unwrap_or_default().into(),
            "untrust_key" => self.station.untrust_key(&a.str(0)?)?.into(),
            "trusted_keys" => js(&self.station.trusted_keys()),
            "key_problem" => js(&self.station.key_problem()),
            "object_limit" => modems::object_limit(&a.str(0)?)?.to_string().into(),
            "net_rate" => format!("{:.1}", modems::net_rate(&a.str(0)?)?).into(),
            "probe_pcm16" => Out::Bytes(probe::probe_pcm16(&a.str(0)?, a.f64(1)?)),
            "probe_analyze" => js(&probe::analyze(&crate::pcm16(blob("no recording")?))?),
            "probe_analyze_wav" => js(&probe::analyze_wav(blob("no recording")?)?),
            // picture_plan(image_w, image_h, mode, cols, rows, max_w, max_h); cols 0: the mode's grid
            "picture_plan" => {
                let cols = a.i64(3).unwrap_or(0);
                let grid = if cols == 0 { None } else { Some((cols as u32, a.i64(4)? as u32)) };
                js(&pictures::picture_plan((a.i64(0)? as u32, a.i64(1)? as u32), &a.str(2)?, grid,
                                           (a.i64(5)? as u32, a.i64(6)? as u32))?)
            }
            // (EXPERIMENT exp/two-way: words that say something of an earlier message, phonon_core::link::Mark)
            "link_mark" => {
                let mark = match a.str(0)?.as_str() { "reply" => Mark::Reply, "edit" => Mark::Edit, "delete" => Mark::Delete, "soon" => Mark::Soon, "clear" => Mark::Clear, "ask" => Mark::Ask, m => return Err(format!("unknown mark {m}")) };
                js(&phonon_core::link::marked(mark, a.field(1)?, a.bool(2), &a.str(3)?))
            }
            "link_unmark" => {
                let text = a.str(0)?;
                let (mark, words) = phonon_core::link::unmark(&text);
                let (what, re, own) = mark.map_or(("", 0, false), |(m, re, own)| (match m { Mark::Reply => "reply", Mark::Edit => "edit", Mark::Delete => "delete", Mark::Cancel => "cancel", Mark::Soon => "soon", Mark::Clear => "clear", Mark::Ask => "ask", Mark::Tell => "tell" }, re, own));
                js(&serde_json::json!({ "mark": what, "re": re, "own": own, "text": words }))
            }
            "size_presets" => js(&pictures::size_presets()),
            // a video to send as a file (core video.rs): video_shape(width, height, bit/s, "usual" / "sharp" / "smooth") -> [width, height, frames a second];
            // video_begin(width, height, frames a second, bit/s), video_push(; blobs = [RGB]), video_finish() -> the .ivf file
            "video_shape" => js(&ic::video::shape(a.field::<u16>(0)?.into(), a.field::<u16>(1)?.into(), a.f64(2)?,
                                                   ic::video::Look::named(&a.str(3)?).ok_or("usual, sharp or smooth")?)),
            "video_begin" => {
                let e = ic::video::Encoder::new(a.field(0)?, a.field(1)?, a.field(2)?, a.field(3)?)?;
                *self.film.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                "".into()
            }
            "video_push" => {
                self.film.lock().unwrap_or_else(|e| e.into_inner()).as_mut().ok_or("no video is begun")?.push(blob("the frame's RGB bytes are missing")?)?;
                "".into()
            }
            // live video (core live.rs): live_open(modem, the camera's width, height, look, delay, speaker, level) -> what it makes of it;
            // `fps` times a second live_push(; blobs = [RGB of that size]), or with an encoder of the device's own live_number() -> the
            // frame's number (-1: leave it out) and live_coded(number, key; blobs = [AV1]); live_read(frames) -> PCM16 stereo (empty: the
            // end, after live_finish); live_state; live_close
            "live_plan" => js(&ic::live::Plan::of(&a.str(0)?, delay(&a.str(1)?)?).map(|p| serde_json::json!({ "bit_rate": p.rate() * 8.0, "delay_s": p.delay_s() }))),
            "live_open" => {
                let id = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()) / 100 % ic::live::NUMBERS as u128) as u16;
                let s = ic::live::Sender::new(&a.str(0)?, a.field::<u16>(1)?.into(), a.field::<u16>(2)?.into(),
                                              ic::video::Look::named(&a.str(3)?).ok_or("usual, sharp or smooth")?, delay(&a.str(4)?)?, id)?;
                let (coder_rate, key_frames) = s.orders();
                let out = js(&serde_json::json!({ "width": s.width, "height": s.height, "fps": s.fps, "delay_s": s.plan().delay_s(),
                                                  "bit_rate": s.plan().rate() * 8.0, "coder_rate": coder_rate as u32, "key_frames": key_frames }));
                let c = std::sync::Arc::new(Camera { sender: s, speaker: a.str(5)?, level: a.f64(6)? });
                let old = self.camera().replace(c);
                drop(old);          // (its thread is waited for: not under the lock)
                out
            }
            "live_push" => { self.live()?.sender.push(blob("the frame's RGB bytes are missing")?)?; "".into() }
            "live_number" => js(&self.live()?.sender.number().map_or(-1, i32::from)),
            "live_coded" => { self.live()?.sender.put((a.field::<u16>(0)?, a.bool(1), blob("the frame's bytes are missing")?.to_vec()))?; "".into() }
            "live_read" => {
                let c = self.live()?;
                let x: Vec<f64> = c.sender.read(a.field::<u32>(0)?.min(48_000) as usize).iter().map(|&v| v as f64 * c.level).collect();
                Out::Bytes(crate::pcm16_stereo(&x, &c.speaker))
            }
            "live_state" => js(&self.camera().as_ref().map(|c| { let (sent, dropped) = c.sender.counts(); serde_json::json!({ "sent": sent, "dropped": dropped }) })),
            "live_finish" => { if let Ok(c) = self.live() { c.sender.finish()?; } "".into() }
            "live_close" => { let c = self.camera().take(); drop(c); "".into() }
            "video_finish" => {
                let e = self.film.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or("no video is begun")?;
                Out::Bytes(e.finish()?)
            }
            // the first frame of a whole .ivf file, as a receiver's "video_next" gives it
            "video_first" => {
                let data = blob("the video's bytes are missing")?.clone();
                let known = vec![true; data.len()];
                let mut p = ic::video::Player::default();
                p.update(data, known);
                Out::Bytes(crate::receiver::next_frame(&mut p))
            }
            _ => return self.transmit(&self.tx, name, a, blobs),
        })
    }

    /// The transmitter's calls by name, on `tx`.
    fn transmit(&self, tx: &Transmitter, name: &str, a: &Args, blobs: &[Vec<u8>]) -> Res {
        let blob = |what: &str| blobs.first().ok_or_else(|| what.to_string());
        Ok(match name {
            // set_neural(modem, w, h[, defer_preview]; blobs = [RGB at that size])
            "set_neural" => js(&tx.set_neural(&a.str(0)?, blob("the picture's RGB bytes are missing")?,
                                              a.i64(1)? as usize, a.i64(2)? as usize, a.bool(3))?),
            "neural_preview" => js(&tx.neural_preview()?),
            // airtime(modem[, fec, depth, repair_pct]): without the three, the modem's defaults
            "airtime" => format!("{:.3}", tx.airtime_with(&a.str(0)?, &a.str(1)?, a.i64(2).unwrap_or(0).max(0) as usize,
                                                          a.f64(3).unwrap_or(-1.0))?).into(),
            // set_sstv("sstv-<key>"; blobs = [RGB at the mode's size])
            "set_sstv" => js(&tx.set_sstv(&a.str(0)?, blob("the picture's RGB bytes are missing")?.clone())?),
            // set_picture(mode, width, height, cols, rows; blobs = the objects in object
            // order, then the whole picture as one WebP)
            "set_picture" => {
                let l = Layout { mode: a.field(0)?, width: a.field(1)?, height: a.field(2)?, cols: a.field(3)?, rows: a.field(4)? };
                let n = ic::receiver::n_objects(&l);
                if blobs.len() != n + 1 {
                    return Err(format!("{n} objects + the whole picture expected, got {}", blobs.len()));
                }
                js(&tx.set_picture(l, blobs[..n].to_vec(), blobs[n].clone())?)
            }
            // set_picture_av1(width, height, quality, strips, preview; blobs = [RGB at that size])
            "set_picture_av1" => js(&tx.set_picture_av1(blob("the picture's RGB bytes are missing")?, a.i64(0)? as usize,
                                                        a.i64(1)? as usize, a.f64(2)? as f32, a.i64(3)?.max(0) as usize,
                                                        a.bool(4))?),
            // set_picture_bilevel(width, height, dark %, clean, strips; blobs = [RGB at that size])
            "set_picture_bilevel" => {
                let t = ic::bilevel_picture::Threshold { dark: a.i64(2)?.clamp(0, 100) as u32, clean: a.bool(3) };
                js(&tx.set_picture_bilevel(blob("the picture's RGB bytes are missing")?, a.i64(0)? as usize,
                                           a.i64(1)? as usize, t, a.i64(4)?.max(0) as usize)?)
            }
            // set_analog(width, height, grey, quality; blobs = [RGB at that size])
            "set_analog" => js(&tx.set_analog(blob("the picture's RGB bytes are missing")?.clone(), a.i64(0)? as usize,
                                              a.i64(1)? as usize, a.bool(2), a.i64(3)? as u32)?),
            // encode_file(name, is_text, modem, is_voice; blobs = [data])
            "encode_file" => js(&tx.encode_file(blob("the file's bytes are missing")?, &a.str(0)?, a.bool(1), &a.str(2)?,
                                                a.bool(3))?),
            // build(modem, fec, depth, repair_pct, fm_comp, passphrase, sign, lead_in_s, rv, end_sound)
            // (end_sound left out: on, the default)
            "build" => {
                let o = BuildOptions { modem: a.str(0)?, fec: a.str(1)?,
                                       depth: a.i64(2)?.max(0) as usize, repair_pct: a.f64(3)?, fm_comp: a.bool(4),
                                       passphrase: a.str(5)?, sign: a.bool(6), lead_in_s: a.f64(7).unwrap_or(0.0),
                                       rv: a.i64(8).unwrap_or(0).clamp(0, 255) as u8,
                                       end_sound: a.0.get(9).is_none() || a.bool(9) };
                js(&tx.build(&o, &self.station)?)
            }
            "build_more" => js(&tx.build_more(a.i64(0)? as usize)?),
            "signal_pcm16" => Out::Bytes(tx.signal_pcm16(&a.str(0)?, a.f64(1)?, a.bool(2))?),
            // signal_wav(speaker, level): the whole signal as a WAV file
            "signal_wav" => Out::Bytes(tx.signal_wav(&a.str(0)?, a.f64(1).unwrap_or(1.0))?),
            // The signal in pieces (a long transmission is never in memory as a whole):
            // signal_open(speaker, level, more) -> {"frames", "seconds"}; signal_read(frames) ->
            // PCM16 stereo bytes (empty: the end); signal_save(path, speaker, level, more) -> {"bytes", "seconds"}.
            "signal_open" => js(&tx.open_signal(&a.str(0)?, a.f64(1)?, a.bool(2))?),
            "signal_read" => Out::Bytes(tx.read_signal(a.i64(0)?.max(0) as usize)?),
            "signal_save" => js(&tx.save_signal(Path::new(&a.str(0)?), &a.str(1)?, a.f64(2)?, a.bool(3))?),
            _ => return Err(format!("no such call: {name}")),
        })
    }
}

/// A shell's arguments as text (a JSON array, or one value) -> the list.
pub fn parse_args(text: &str) -> Result<Vec<Value>, String> {
    if text.is_empty() {
        return Ok(vec![]);
    }
    match serde_json::from_str(text).map_err(|e| e.to_string())? {
        Value::Array(v) => Ok(v),
        v => Ok(vec![v]),
    }
}

#[cfg(test)]
mod tests;
