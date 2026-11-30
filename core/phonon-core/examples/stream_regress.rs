//! Live recordings through the STREAMING receiver, as the apps hear them (stability plan P5):
//! a regression check on real sound for changes of the stream receiver. Rust only (the
//! Python reference and its live_regress.py are legacy since 2026-11-30).
//!
//! Every recording is read as the app opens a file (P6: 64 kB at a time through
//! wav::StreamDecoder, the receiver in its file mode: set_wait) and fed to
//! `StreamReceiver` in 100 ms pieces; PHONON_REALTIME=1 feeds them at the pace of the
//! audio with the file mode off, as a microphone does. Every
//! every "done" is noted: where, complete or not, objects, codewords lost after the second
//! pass, first-pass failures (from the "block" events), median block SNR, and whether the
//! final batch pass gave it. Run from core/ (the paths are relative to the project root):
//!
//!   cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/stream_NAME.json
//!   cargo run --release -p phonon-core --example stream_regress -- run OUT.json out/live/live_2026*.wav
//!   cargo run --release -p phonon-core --example stream_regress -- compare A.json B.json
//!   cargo run --release -p phonon-core --example stream_regress -- sim ../out/regress/sim_NAME.json [SECONDS] [SEEDS]
//!
//! `sim`: simulated transmissions instead of recordings (channel.rs): every modem of
//! MODEMS at SNRs around its need_db mark, clean / with short bursts / with long fades
//! (whole preambles lost), 30 ppm clock error, random bytes of about SECONDS of airtime;
//! "payload_ok" checks the received bytes against the sent ones. Nothing in memory grows
//! with SECONDS except the receiver itself (the transmitter and the channel stream).
//!
//! The default recordings are those of live_regress.py (DEFAULT_GLOBS): the recordings in
//! out/live, not the files that were played. ~1-3 min on 16 cores for the 84 recordings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use phonon_core::channel::{Channel, ChannelParams, Rng};
use phonon_core::header::Layout;
use phonon_core::packet::CODEC_WEBP;
use phonon_core::picture::LAYOUT_RAW;
use phonon_core::rx::Event;
use phonon_core::rx_status::need_db;
use phonon_core::segment::RxModem;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::tx::{self, TxParams};
use phonon_core::tx_stream::TxStream;
use phonon_core::wav;
use serde_json::{json, Value};

const SR: u32 = 48000;
/// "send more" fraction (the apps' MORE_FRACTION; unused here: round 0)
const MORE: f64 = 0.3;
const DEFAULT_GLOBS: [&str; 5] = ["out/live/live_*.wav", "out/live/phone/*live_*.wav", "out/live/morning/rec*.wav",
                                  "out/live/ab_pilot/rec*.wav", "out/live/ab_pilot/*_rec.wav"];

fn root() -> PathBuf {
    // examples run with the crate's folder (core/phonon-core) as CARGO_MANIFEST_DIR
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Does `name` match `pat` ('*' = any run of characters, any number of them)?
fn matches(pat: &str, name: &str) -> bool {
    match pat.split_once('*') {
        None => pat == name,
        Some((pre, rest)) => name.starts_with(pre)
            && (0..=name.len() - pre.len()).any(|i| name.is_char_boundary(pre.len() + i)
                                             && matches(rest, &name[pre.len() + i..])),
    }
}

/// "dir/name-pattern" -> the files of dir whose name matches (no '*' in dir).
fn glob(pattern: &str) -> Vec<PathBuf> {
    let p = root().join(pattern);
    let (dir, name) = (p.parent().unwrap().to_path_buf(), p.file_name().unwrap().to_string_lossy().to_string());
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    let mut out: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|f| {
            let n = f.file_name().unwrap().to_string_lossy();
            f.is_file() && matches(&name, &n) && !n.contains("probe") && !n.ends_with("_ir.wav")
        })
        .collect();
    out.sort();
    out
}

/// A recording as the app reads a file (P6): 64 kB at a time through the stream decoder,
/// in 100 ms pieces; never whole in memory. Err: not a WAV (seen in its first bytes).
fn file_pieces(path: &Path) -> Result<impl Iterator<Item = Vec<f64>>, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut dec = wav::StreamDecoder::new(SR, None);
    let mut pieces = wav::Pieces::new(SR as usize / 10);
    let mut queue: std::collections::VecDeque<Vec<f64>> = Default::default();
    let mut buf = vec![0u8; 65536];
    let mut ended = false;
    // the header is checked before the receiver starts
    let n = f.read(&mut buf).map_err(|e| e.to_string())?;
    queue.extend(pieces.push(&dec.push(&buf[..n])?));
    if n == 0 {
        dec.finish()?;
    }
    Ok(std::iter::from_fn(move || loop {
        if let Some(p) = queue.pop_front() {
            return Some(p);
        }
        if ended {
            return None;
        }
        // (a read error ends the file there, as its end would)
        let n = f.read(&mut buf).unwrap_or(0);
        if n == 0 {
            ended = true;
            queue.extend(pieces.push(&dec.finish().unwrap_or_default()));
            queue.extend(pieces.finish());
        } else {
            queue.extend(pieces.push(&dec.push(&buf[..n]).unwrap_or_default()));
        }
    }))
}

/// One recording through the stream receiver: its "done"s and the time it took.
fn one(path: &Path) -> Value {
    let t0 = Instant::now();
    let pieces = match file_pieces(path) {
        Ok(p) => p,
        Err(e) => return json!({"error": e}),
    };
    let mut n = 0usize;
    let (done, _, longest_feed, max_buf) = listen(pieces.inspect(|p| n += p.len()), None);
    let audio_s = n as f64 / SR as f64;
    let secs = t0.elapsed().as_secs_f64();
    json!({"audio_s": (audio_s * 10.0).round() / 10.0, "decode_s": (secs * 10.0).round() / 10.0,
           "realtime": (secs / audio_s.max(1e-9) * 1000.0).round() / 1000.0,
           "longest_feed_s": (longest_feed * 1000.0).round() / 1000.0,
           "max_buffer_s": (max_buf * 10.0).round() / 10.0, "done": done})
}

/// `trace NAME`: print every event of the one case traced (not used by run / sim).
static TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn trace_event(e: &StreamEvent) {
    let s = |x: i64| x as f64 / SR as f64;
    match e {
        StreamEvent::Rx(Event::Preamble { start, score, header, fast_header, .. }) => {
            let h = header.as_ref().map(|h| format!("blocks {}+{} round {} postamble {}", h.first_block, h.n_blocks,
                                                    h.round, h.postamble))
                .unwrap_or_else(|| "NO HEADER".into());
            println!("{:8.2} s  preamble score {score:.2} fast {fast_header:?}: {h}", s(*start));
        }
        StreamEvent::Rx(Event::Block { block, ok, n, snr_db, .. }) =>
            println!("           block {block:4}: {ok:3}/{n:3} ok  snr {snr_db:?}"),
        StreamEvent::Rx(Event::CodewordFailed { block, index }) => println!("           codeword failed: block {block} #{index}"),
        StreamEvent::Rx(Event::Packet { .. }) | StreamEvent::Rx(Event::Partial { .. }) => {}
        StreamEvent::Rx(Event::Object { obj, data }) => println!("           OBJECT {obj} complete ({} bytes)", data.len()),
        StreamEvent::Rx(other) => println!("           {other:?}"),
        StreamEvent::Post { done, total } => println!("           post-processing {done}/{total}"),
        StreamEvent::Done(d) => println!("DONE ok {:?} batch {} reason {:?} post {:?}",
                                         d.result.as_ref().map(|r| r.ok()), d.batch, d.reason, d.post),
        #[allow(unreachable_patterns)]
        _ => {}
    }
}

/// File mode (P6), as the app does it with its lock released in between: while work
/// waits for a thread, wait for the thread, then go on with feed(&[]).
fn catch_up(rx: &mut StreamReceiver) {
    while rx.has_jobs() {
        while rx.running() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        rx.feed(&[]);
    }
}

/// Pieces of audio through a fresh stream receiver: its "done"s (with "payload_ok" when
/// the sent bytes are given), the seconds the receiver itself took, the longest single
/// feed and the longest band buffer (seconds of audio, stability plan 5.4).
fn listen(pieces: impl Iterator<Item = Vec<f64>>, expect: Option<&[u8]>) -> (Vec<Value>, f64, f64, f64) {
    let mut rx_s = 0.0;
    // the longest single feed (with its events): how long a call can block the app
    let mut longest_feed = 0.0f64;
    let mut max_buf = 0.0f64;
    let mut rx = StreamReceiver::new(true, true, None);
    // a file (P6): the receiver waits for its threads; in real time it must not (a mic)
    rx.set_wait(std::env::var("PHONON_REALTIME").is_err());
    // block events of the transmission now open, moved to its "done" when it ends
    let mut blocks: Vec<(usize, usize, Option<f64>)> = vec![];
    let mut done: Vec<Value> = vec![];
    let take = |rx: &mut StreamReceiver, done: &mut Vec<Value>, blocks: &mut Vec<(usize, usize, Option<f64>)>| {
        for e in rx.take_events() {
            if TRACE.load(Ordering::Relaxed) {
                trace_event(&e);
            }
            match e {
                StreamEvent::Rx(Event::Block { ok, n, snr_db, .. }) => blocks.push((ok, n, snr_db)),
                StreamEvent::Done(d) => {
                    let first_fail: usize = blocks.iter().map(|b| b.1 - b.0).sum();
                    let mut snr: Vec<f64> = blocks.iter().filter_map(|b| b.2).collect();
                    snr.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    let snr_med = snr.get(snr.len() / 2).map(|v| (v * 10.0).round() / 10.0);
                    let mut v = match &d.result {
                        Some(r) => json!({
                            "at_s": (r.preamble_start_s * 10.0).round() / 10.0,
                            "ok": r.ok(), "modem": r.modem, "fec": r.fec,
                            "objects": format!("{}/{}", r.objects.values().filter(|o| o.is_some()).count(), r.objects.len()),
                            "total": r.codewords_total, "lost": r.codewords_failed,
                            // how close to complete: distinct symbols vs the source symbols needed
                            "symbols": r.symbols_received, "k": r.k,
                            "first_fail": first_fail, "snr_med": snr_med, "batch": d.batch,
                        }),
                        None => json!({"ok": false, "reason": d.reason, "first_fail": first_fail, "batch": d.batch}),
                    };
                    let r2 = |x: f64| (x * 100.0).round() / 100.0;
                    v["post"] = json!({"windows": d.post.windows, "skipped": d.post.skipped,
                                       "secs": r2(d.post.secs), "longest_s": r2(d.post.longest_s),
                                       "objects_before": format!("{}/{}", d.post.objects_heard, d.post.objects_total),
                                       "missing_before": d.post.missing_before, "k_before": d.post.k_before,
                                       "declined": d.post.declined});
                    if let Some(want) = expect {
                        // complete AND the very bytes sent (a wrong "complete" would be a bug)
                        v["payload_ok"] = json!(d.result.as_ref().and_then(|r| r.payload()).is_some_and(|p| p == want));
                    }
                    done.push(v);
                    blocks.clear();
                }
                _ => {}
            }
        }
    };
    // PHONON_REALTIME=1: pieces at the pace of the audio, as a microphone gives them (the
    // longest feed then shows what blocks an app, not waits for threads that only a
    // replay faster than real time causes)
    let realtime = std::env::var("PHONON_REALTIME").is_ok();
    let (start, mut fed) = (Instant::now(), 0usize);
    for piece in pieces {
        if realtime {
            let due = std::time::Duration::from_secs_f64(fed as f64 / SR as f64);
            if let Some(w) = due.checked_sub(start.elapsed()) {
                std::thread::sleep(w);
            }
            fed += piece.len();
        }
        let t = Instant::now();
        rx.feed(&piece);
        if !realtime {
            catch_up(&mut rx);
        }
        take(&mut rx, &mut done, &mut blocks);
        let dt = t.elapsed().as_secs_f64();
        rx_s += dt;
        longest_feed = longest_feed.max(dt);
        max_buf = max_buf.max(rx.band_buffer_s());
    }
    let t = Instant::now();
    rx.flush();
    take(&mut rx, &mut done, &mut blocks);
    rx_s += t.elapsed().as_secs_f64();
    (done, rx_s, longest_feed, max_buf)
}

// ------------------------------------------------------------------ simulated transmissions

/// Dropout profiles: none; short bursts (flutter, clicks); long fades that can take a
/// whole preamble or header (1.5 s every 45 s on average).
const DROPS: [(&str, Option<(f64, f64)>); 3] = [("clean", None), ("bursts", Some((1.0, 0.02))), ("fades", Some((1.0 / 45.0, 1.5)))];
/// SNR relative to the modem's need_db mark IN ITS OWN BAND: below, at, above, well above.
/// (need_db is an in-band SNR; the channel's SNR is in 3 kHz, the project's reference:
/// a modem B Hz wide gets 10 log10(B / 3000) dB more in 3 kHz terms.)
const SNR_OFFSETS: [f64; 5] = [-2.0, 0.0, 2.0, 4.0, 10.0];
const MODEMS: [&str; 8] = ["air-16qam", "air-64qam", "air-256qam", "air-1024qam", "room-16qam", "narrow-qpsk",
                           "ultra-64qam", "air-qpsk"];
const CLOCK_PPM: f64 = 30.0;

struct Case {
    name: String,
    modem: String,
    snr_db: f64,
    drops: Option<(f64, f64)>,
    seed: u64,
    seconds: f64,
}

/// Random bytes whose transmission on `modem` lasts about `seconds`.
fn payload_for(p: &TxParams, seconds: f64, seed: u64) -> Vec<u8> {
    let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    let mut n = 4000usize;
    for _ in 0..4 {
        let a = tx::airtime_objects(&[&vec![0u8; n]], &raw, p, 0, MORE).unwrap_or(seconds);
        n = ((n as f64 * seconds / a.max(1.0)) as usize).clamp(64, 4_000_000);
    }
    let mut r = Rng::new(seed);
    (0..n).map(|_| r.next_u64() as u8).collect()
}

/// One simulated transmission: built in pieces, through the channel, into the receiver.
fn sim_one(c: &Case) -> Value {
    let t0 = Instant::now();
    let p = TxParams::new(&c.modem, None, 0, None, None).unwrap();
    let payload = payload_for(&p, c.seconds, c.seed);
    let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    // codec WebP: what a picture is sent as (the receiver does not decode it, it hands the bytes on)
    let stream = || TxStream::new(&[&payload], &raw, CODEC_WEBP, &p, 0, MORE).unwrap();
    // the clean signal's active power (channel::active_power, streamed: peak, then the
    // energy between the first and the last sample above 1 % of it)
    let mut peak = 0.0f64;
    let mut s = stream();
    while let Ok(x) = s.read(SR as usize) {
        if x.is_empty() { break; }
        peak = x.iter().fold(peak, |m, v| m.max(v.abs()));
    }
    let (mut first, mut last, mut i, mut e, mut e_last) = (None, 0u64, 0u64, 0.0, 0.0);
    let mut s = stream();
    while let Ok(x) = s.read(SR as usize) {
        if x.is_empty() { break; }
        for v in x {
            if v.abs() > 0.01 * peak {
                first.get_or_insert(i);
                last = i;
            }
            if first.is_some() {
                e += v * v;
                if last == i { e_last = e; }
            }
            i += 1;
        }
    }
    let power = e_last / (last + 1 - first.unwrap_or(0)) as f64;
    let mut ch = Channel::new(ChannelParams { snr_db: Some(c.snr_db), signal_power: power, dropouts: c.drops,
                                              clock_ppm: CLOCK_PPM, seed: c.seed });
    // the receiver hears 2 s of noise before and after (it must find the start itself)
    let lead = vec![0.0; 2 * SR as usize];
    let mut s = stream();
    let mut audio = 0usize;
    let mut tail_done = false;
    let pieces = std::iter::from_fn(|| {
        if audio == 0 {
            audio += lead.len();
            return Some(ch.process(&lead));
        }
        match s.read(SR as usize / 10) {
            Ok(x) if !x.is_empty() => { audio += x.len(); Some(ch.process(&x)) }
            _ if !tail_done => {
                tail_done = true;
                let mut y = ch.process(&lead);
                y.extend(ch.flush());
                Some(y)
            }
            _ => None,
        }
    });
    // (the channel's output comes in its own piece sizes; the receiver gets them as they come)
    let (done, rx_s, longest_feed, max_buf) = listen(pieces, Some(&payload));
    let audio_s = (audio + lead.len()) as f64 / SR as f64;
    json!({"modem": c.modem, "snr_db": c.snr_db, "bytes": payload.len(), "audio_s": (audio_s * 10.0).round() / 10.0,
           "decode_s": (rx_s * 10.0).round() / 10.0, "realtime": (rx_s / audio_s * 1000.0).round() / 1000.0,
           "total_s": (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0,
           "longest_feed_s": (longest_feed * 1000.0).round() / 1000.0,
           "max_buffer_s": (max_buf * 10.0).round() / 10.0, "done": done})
}

fn sim(out: &str, seconds: f64, seeds: u64) {
    let cases = sim_cases(seconds, seeds, &MODEMS);
    run_cases(out, cases.len(), |i| (cases[i].name.clone(), sim_one(&cases[i])));
}

/// One simulated case with every event printed (the same case as in `sim`).
fn trace(name: &str, seconds: f64, seeds: u64) {
    if name.ends_with(".wav") {
        // a recording: every event of it
        TRACE.store(true, Ordering::Relaxed);
        let v = one(&root().join(name));
        println!("{}", serde_json::to_string_pretty(&v["done"]).unwrap());
        return;
    }
    // any modem, not only those of MODEMS: the name's first word
    let modem = name.split(' ').next().unwrap_or("");
    let Some(c) = sim_cases(seconds, seeds, &[modem]).into_iter().find(|c| c.name == name) else {
        eprintln!("no case {name:?}");
        return;
    };
    println!("{} at {} dB (3 kHz), {} s", c.name, c.snr_db, c.seconds);
    TRACE.store(true, Ordering::Relaxed);
    let v = sim_one(&c);
    println!("{}", serde_json::to_string_pretty(&v["done"]).unwrap());
}

fn sim_cases(seconds: f64, seeds: u64, modems: &[&str]) -> Vec<Case> {
    let mut cases = Vec::new();
    for &m in modems {
        let need = need_db(m, tx::default_fec(m)).unwrap_or(10.0);
        let bw = match RxModem::by_name(m) {
            Some(RxModem::Ofdm(o)) => o.carriers.len() as f64 * o.profile.spacing_hz(),
            _ => 3000.0,
        };
        let need = need + 10.0 * (bw / 3000.0).log10();
        for off in SNR_OFFSETS {
            for (dname, drops) in DROPS {
                for seed in 1..=seeds {
                    let snr_db = ((need + off) * 10.0).round() / 10.0;
                    cases.push(Case { name: format!("{m} snr{off:+} {dname} s{seed}"), modem: m.to_string(), snr_db,
                                      drops, seed: seed * 1000 + (off * 10.0) as u64, seconds });
                }
            }
        }
    }
    cases
}

/// Run n jobs on all cores; print each, write the JSON.
fn run_cases(out: &str, n: usize, job: impl Fn(usize) -> (String, Value) + Sync) {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(n.max(1));
    println!("{n} jobs on {threads} threads");
    let next = AtomicUsize::new(0);
    let results: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n { break; }
                let (name, v) = job(i);
                let d = v["done"].as_array().cloned().unwrap_or_default();
                let ok = d.iter().filter(|x| x["ok"] == true).count();
                println!("{:>5.0} s  {name}: {ok}/{} complete, {} s of audio, receiver {} s", t0.elapsed().as_secs_f64(),
                         d.len(), v["audio_s"], v["decode_s"]);
                results.lock().unwrap().insert(name, v);
            });
        }
    });
    write_results(out, results.into_inner().unwrap(), t0);
}

fn write_results(out: &str, all: BTreeMap<String, Value>, t0: Instant) {
    let commit = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).current_dir(root())
        .output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let dirty = std::process::Command::new("git").args(["status", "--porcelain", "core"]).current_dir(root())
        .output().ok().is_some_and(|o| !o.stdout.is_empty());
    let n_ok: usize = all.values().map(|v| v["done"].as_array().map_or(0, |d| d.iter().filter(|x| x["ok"] == true).count())).sum();
    let n: usize = all.values().map(|v| v["done"].as_array().map_or(0, |d| d.len())).sum();
    let bad: usize = all.values().map(|v| v["done"].as_array().map_or(0, |d| d.iter()
        .filter(|x| x["ok"] == true && x.get("payload_ok").is_some_and(|p| p == false)).count())).sum();
    let audio: f64 = all.values().filter_map(|v| v["audio_s"].as_f64()).sum();
    let dec: f64 = all.values().filter_map(|v| v["decode_s"].as_f64()).sum();
    println!("{n_ok}/{n} transmissions complete{}; {audio:.0} s of audio, receiver {dec:.0} s ({:.3} s per s); {:.0} s",
             if bad > 0 { format!(", {bad} COMPLETE WITH WRONG BYTES") } else { String::new() },
             dec / audio.max(1e-9), t0.elapsed().as_secs_f64());
    // the post-processing (5.3b): what it cost in all and the longest single window
    let posts: Vec<&Value> = all.values().filter_map(|v| v["done"].as_array()).flatten()
        .filter_map(|d| d.get("post")).collect();
    let (pw, ps): (u64, u64) = posts.iter().fold((0, 0), |(w, s), p| {
        (w + p["windows"].as_u64().unwrap_or(0), s + p["skipped"].as_u64().unwrap_or(0))
    });
    let psecs: f64 = posts.iter().filter_map(|p| p["secs"].as_f64()).sum();
    let longest = all.iter().flat_map(|(name, v)| v["done"].as_array().into_iter().flatten()
        .filter_map(move |d| Some((d.get("post")?["longest_s"].as_f64()?, name.as_str(), d["modem"].as_str().unwrap_or("?")))))
        .fold((0.0, "", ""), |m, x| if x.0 > m.0 { x } else { m });
    let declined = posts.iter().filter(|p| p["declined"] == true).count();
    println!("post-processing: {pw} windows decoded, {ps} skipped, {declined} transmissions declined, {psecs:.0} s; longest window {:.1} s ({}, {})", longest.0, longest.2, longest.1);
    let lf = all.iter().filter_map(|(n, v)| Some((v["longest_feed_s"].as_f64()?, n.as_str())))
        .fold((0.0, ""), |m, x| if x.0 > m.0 { x } else { m });
    println!("longest single feed: {:.3} s ({})", lf.0, lf.1);
    let mb = all.iter().filter_map(|(n, v)| Some((v["max_buffer_s"].as_f64()?, v["audio_s"].as_f64()?, n.as_str())))
        .fold((0.0, 0.0, ""), |m, x| if x.0 > m.0 { x } else { m });
    println!("longest band buffer: {:.1} s of audio ({}, {:.0} s long)", mb.0, mb.2, mb.1);
    let j = json!({"commit": commit, "core_changed": dirty, "results": all});
    std::fs::write(out, serde_json::to_string_pretty(&j).unwrap()).unwrap();
    println!("-> {out}");
}

fn run(out: &str, patterns: &[String]) {
    let pats: Vec<String> = if patterns.is_empty() { DEFAULT_GLOBS.iter().map(|s| s.to_string()).collect() }
                            else { patterns.to_vec() };
    let mut files: Vec<PathBuf> = pats.iter().flat_map(|p| glob(p)).collect();
    files.sort();
    files.dedup();
    // the biggest first: the threads finish together
    files.sort_by_key(|f| std::cmp::Reverse(std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)));
    let live = root().join("out/live");
    run_cases(out, files.len(), |i| {
        let f = &files[i];
        (f.strip_prefix(&live).unwrap_or(f).to_string_lossy().replace('\\', "/"), one(f))
    });
}

/// What a change of the receiver did: every transmission whose outcome differs.
fn compare(a: &str, b: &str) {
    let load = |p: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap() };
    let (ja, jb) = (load(a), load(b));
    println!("A {} {}  ->  B {} {}", a, ja["commit"], b, jb["commit"]);
    let empty = serde_json::Map::new();
    let (ra, rb) = (ja["results"].as_object().unwrap_or(&empty), jb["results"].as_object().unwrap_or(&empty));
    // the outcome: complete, objects, fountain symbols collected (the counters of codewords
    // and the batch flag are shown, but they are bookkeeping, not what was received)
    let key = |d: &Value| format!("ok={} objects={} symbols={}/{}{}", d["ok"], d["objects"], d["symbols"], d["k"],
                                  d.get("reason").map_or(String::new(), |r| format!(" {r}")));
    let info = |d: &Value| format!("   (lost={} first_fail={} batch={})", d["lost"], d["first_fail"], d["batch"]);
    let (mut same, mut diff, mut ok_a, mut ok_b) = (0, 0, 0, 0);
    let mut names: Vec<&String> = ra.keys().chain(rb.keys()).collect();
    names.sort();
    names.dedup();
    for name in names {
        let da = ra.get(name).and_then(|v| v["done"].as_array()).cloned().unwrap_or_default();
        let db = rb.get(name).and_then(|v| v["done"].as_array()).cloned().unwrap_or_default();
        ok_a += da.iter().filter(|d| d["ok"] == true).count();
        ok_b += db.iter().filter(|d| d["ok"] == true).count();
        for i in 0..da.len().max(db.len()) {
            let (x, y) = (da.get(i).map(key), db.get(i).map(key));
            if x == y {
                same += 1;
            } else {
                diff += 1;
                println!("{name}#{i}
   A {}{}
   B {}{}", x.unwrap_or("-".into()), da.get(i).map(info).unwrap_or_default(),
                         y.unwrap_or("-".into()), db.get(i).map(info).unwrap_or_default());
            }
        }
    }
    println!("{same} the same, {diff} different; complete: A {ok_a}, B {ok_b}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("run") if args.len() >= 2 => run(&args[1], &args[2..]),
        Some("compare") if args.len() == 3 => compare(&args[1], &args[2]),
        // trace "air-qpsk snr+2 clean s1" [SECONDS] [SEEDS]: one sim case, every event;
        // trace out/live/REC.wav: one recording, every event
        Some("trace") if args.len() >= 2 => {
            let seconds = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(60.0);
            let seeds = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(2);
            trace(&args[1], seconds, seeds)
        }
        Some("sim") if args.len() >= 2 => {
            // sim OUT.json [SECONDS per transmission, default 60] [SEEDS, default 1]
            let seconds = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(60.0);
            let seeds = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(1);
            sim(&args[1], seconds, seeds)
        }
        _ => eprintln!("usage: stream_regress run OUT.json [GLOB ...] | sim OUT.json [SECONDS] [SEEDS] | compare A.json B.json"),
    }
}
