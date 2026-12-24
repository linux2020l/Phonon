//! Live recordings through the STREAMING receiver, as the apps hear them (stability plan P5):
//! a regression check on real sound for changes of the stream receiver (RULES 2,
//! docs/VERSIONS.md).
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
//!   cargo run --release -p phonon-core --example stream_regress -- run --whole OUT.json out/live/phone/live_LONG.wav
//!   cargo run --release -p phonon-core --example stream_regress -- compare A.json B.json
//!   cargo run --release -p phonon-core --example stream_regress -- sim ../out/regress/sim_NAME.json [SECONDS] [SEEDS]
//!
//! Long tests (stability plan P7): `sim OUT.json 1800 1 --only "air-1024qam snr+4 clean s1"`
//! runs the named cases only; a payload too big for one object (MAX_K symbols) goes as
//! tiles of an 8K picture (7680 x 4320), `--grid 15x15` sets the tiles; PHONON_SPOOL=DIR
//! keeps the raw audio in files there, as the apps do (else in memory). Memory:
//! PHONON_HEAP=1 prints every receiver step that allocates over 64 MB on top (a counting
//! allocator), PHONON_NO_RX=1 makes the audio without receiving it (the transmitter's
//! and the channel's own share of the process).
//!
//! `sim`: simulated transmissions instead of recordings (channel.rs): every modem of
//! MODEMS at SNRs around its need_db mark, clean / with short bursts / with one hole of
//! 1.5 s at a chosen place (odd seeds: the second segment's header, even seeds: inside the
//! first segment) / with an echo, 30 ppm clock error, random bytes of about SECONDS of airtime;
//! "payload_ok" checks the received bytes against the sent ones. Nothing in memory grows
//! with SECONDS except the receiver itself (the transmitter and the channel stream).
//!
//! The default recordings are python/phonon/recordings.py's DEFAULT_GLOBS: the recordings in
//! out/live and out/hwtest/runN, not the files that were played; one file under two names is
//! taken once. 126 of the 290 give no transmission (a room's background, SSTV on short waves,
//! formats of November 2026, false starts): they stay as a check for false alarms.
//!
//! A recording longer than half an hour goes in parts of 20 minutes, each to its own receiver
//! ("NAME.wav@20min"): one of 2.7 h alone held the whole run at 9 min, the others ready after 4.
//! --whole: in one piece, for hours of listening without a break (before a change of the stream
//! receiver's buffers, clocks or memory).
//!
//! `compare` prints every transmission whose outcome differs, the codewords lost and the SNR
//! per modem, and a verdict (exit code 1 = FAIL): the fountain code hides a small loss of
//! sensitivity from the outcomes, the counters show it. What it fails on: see `verdict`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use phonon_core::channel::{Channel, ChannelParams, Rng};
use phonon_core::header::Layout;
use phonon_core::packet::{CODEC_WEBP, MAX_K};
use phonon_core::picture::{LAYOUT_IMAGE, LAYOUT_RAW};
use phonon_core::store::{AudioStore, ChunkIo, SampleFormat};
use phonon_core::rx::Event;
use phonon_core::rx_status::need_db;
use phonon_core::segment::RxModem;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::tx::{self, TxParams};
use phonon_core::tx_stream::TxStream;
use phonon_core::wav;
use serde_json::{json, Value};

const SR: u32 = 48000;

/// The heap in use and its peak since the last reset (P7: what one receiver step
/// allocates on top; every thread counts).
struct Counting;
static HEAP: AtomicUsize = AtomicUsize::new(0);
static HEAP_PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { std::alloc::System.alloc(l) };
        if !p.is_null() {
            let now = HEAP.fetch_add(l.size(), Ordering::Relaxed) + l.size();
            HEAP_PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(p, l) };
        HEAP.fetch_sub(l.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;
/// "send more" fraction (the apps' MORE_FRACTION; unused here: round 0)
const MORE: f64 = 0.3;
const DEFAULT_GLOBS: [&str; 6] = ["out/live/live_*.wav", "out/live/phone/*live_*.wav", "out/live/morning/rec*.wav",
                                  "out/live/ab_pilot/rec*.wav", "out/live/ab_pilot/*_rec.wav",
                                  "out/hwtest/run*/live_*.wav"];
/// Not recordings to receive: channel probes, their impulse responses, and the cuts "_C_" of
/// run 34's recording 181917 (it is there whole: its transmissions would count twice).
const SKIP: [&str; 3] = ["probe", "_ir.wav", "_C_"];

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

/// The files matching a pattern relative to the project root ('*' allowed in every part),
/// sorted, without those of SKIP.
fn glob(pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![root()];
    for part in pattern.split('/') {
        found = if part.contains('*') {
            found.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().filter_map(|e| e.ok()).map(|e| e.path())
                .filter(|f| matches(part, &f.file_name().unwrap().to_string_lossy())).collect()
        } else {
            found.iter().map(|d| d.join(part)).collect()
        };
    }
    found.retain(|f| f.is_file() && !SKIP.iter().any(|k| f.file_name().unwrap().to_string_lossy().contains(k)));
    found.sort();
    found
}

/// Every file once: of those with the very same bytes only the first stays (a recording filed
/// in out/hwtest may also lie in out/live). Only files of equal size are read.
fn without_copies(files: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    let mut out = vec![];
    for f in files {
        let same = by_size.entry(std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0)).or_default();
        if same.iter().any(|g| *g == f || std::fs::read(g).ok() == std::fs::read(&f).ok()) {
            continue;
        }
        same.push(f.clone());
        out.push(f);
    }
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

/// Recordings longer than this go in parts of PART_S.
const LONG_S: f64 = 1800.0;
const PART_S: usize = 1200;

/// One recording through the stream receiver (`part`: only its PART_S seconds number n): its
/// "done"s and the time it took.
fn one(path: &Path, part: Option<usize>) -> Value {
    let t0 = Instant::now();
    let pieces = match file_pieces(path) {
        // (pieces of 100 ms)
        Ok(p) => p.skip(part.unwrap_or(0) * PART_S * 10).take(part.map_or(usize::MAX, |_| PART_S * 10)),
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

/// The raw audio store's chunks as files in a folder (the apps' spool, P7).
struct DiskChunks(PathBuf);

impl ChunkIo for DiskChunks {
    fn append(&mut self, id: u64, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.0.join(format!("{id}.raw")))
            .map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())
    }

    fn read(&mut self, id: u64, offset: usize, len: usize) -> Result<Vec<u8>, String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(self.0.join(format!("{id}.raw"))).map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(offset as u64)).map_err(|e| e.to_string())?;
        let mut b = vec![0u8; len];
        let n = f.read(&mut b).map_err(|e| e.to_string())?;
        b.truncate(n);
        Ok(b)
    }

    fn remove(&mut self, id: u64) {
        let _ = std::fs::remove_file(self.0.join(format!("{id}.raw")));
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
fn listen(pieces: impl Iterator<Item = Vec<f64>>, expect: Option<&[Vec<u8>]>) -> (Vec<Value>, f64, f64, f64) {
    let mut rx_s = 0.0;
    // the longest single feed (with its events): how long a call can block the app
    let mut longest_feed = 0.0f64;
    let mut max_buf = 0.0f64;
    let mut rx = StreamReceiver::new(true, true, None);
    // PHONON_SPOOL=DIR: the raw audio in files, as the apps keep it (P7: memory measured
    // as an app has it)
    let spool = std::env::var("PHONON_SPOOL").ok().map(|d| {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(d).join(format!("rx{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&dir).expect("PHONON_SPOOL: cannot create the folder");
        rx.set_store(AudioStore::new(SampleFormat::F32, Box::new(DiskChunks(dir.clone())))).unwrap();
        dir
    });
    // a file (P6): the receiver waits for its threads; in real time it must not (a mic)
    rx.set_wait(std::env::var("PHONON_REALTIME").is_err());
    // block events of the transmission now open, moved to its "done" when it ends
    let mut blocks: Vec<(usize, usize, Option<f64>)> = vec![];
    let mut done: Vec<Value> = vec![];
    // analog pictures shown while they arrived (since the last "done")
    let previews = std::cell::Cell::new(0usize);
    let take = |rx: &mut StreamReceiver, done: &mut Vec<Value>, blocks: &mut Vec<(usize, usize, Option<f64>)>| {
        for e in rx.take_events() {
            if TRACE.load(Ordering::Relaxed) {
                trace_event(&e);
            }
            match e {
                StreamEvent::Rx(Event::Block { ok, n, snr_db, .. }) => blocks.push((ok, n, snr_db)),
                StreamEvent::Rx(Event::AnalogProgress { .. }) => previews.set(previews.get() + 1),
                StreamEvent::Done(d) => {
                    let first_fail: usize = blocks.iter().map(|b| b.1 - b.0).sum();
                    let first_total: usize = blocks.iter().map(|b| b.1).sum();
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
                            "first_fail": first_fail, "first_total": first_total, "snr_med": snr_med, "batch": d.batch,
                        }),
                        None => json!({"ok": false, "reason": d.reason, "first_fail": first_fail, "first_total": first_total,
                                       "batch": d.batch}),
                    };
                    let r2 = |x: f64| (x * 100.0).round() / 100.0;
                    v["post"] = json!({"windows": d.post.windows, "skipped": d.post.skipped,
                                       "secs": r2(d.post.secs), "longest_s": r2(d.post.longest_s),
                                       "objects_before": format!("{}/{}", d.post.objects_heard, d.post.objects_total),
                                       "missing_before": d.post.missing_before, "k_before": d.post.k_before,
                                       "declined": d.post.declined});
                    if let Some(r) = d.result.as_ref().filter(|r| r.fec == "analog") {
                        // the analog picture itself (its PNG's hash: any pixel changed shows),
                        // its SNR, and how many pictures were shown while it arrived
                        let mut h = 0xcbf2_9ce4_8422_2325u64;
                        for b in r.objects.get(&0).cloned().flatten().unwrap_or_default() {
                            h ^= b as u64;
                            h = h.wrapping_mul(0x0000_0100_0000_01B3);
                        }
                        v["picture"] = json!(format!("{h:016x}"));
                        v["analog_snr"] = json!(r.analog_snr_db.map(|x| (x * 100.0).round() / 100.0));
                        v["previews"] = json!(previews.get());
                    }
                    previews.set(0);
                    if let Some(want) = expect {
                        // complete AND the very bytes sent, every object (a wrong "complete"
                        // would be a bug)
                        v["payload_ok"] = json!(d.result.as_ref().is_some_and(|r| r.objects.len() == want.len()
                            && want.iter().enumerate().all(|(i, w)| r.objects.get(&i) == Some(&Some(w.clone())))));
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
    // PHONON_NO_RX=1: the audio is made but not received (P7: the transmitter's and the
    // channel's own memory, to tell the receiver's apart)
    if std::env::var("PHONON_NO_RX").is_ok() {
        // (the heap is reported here too: it is the share to subtract from a run with
        // the receiver)
        let mut heap_max = 0usize;
        for piece in pieces {
            heap_max = heap_max.max(HEAP.load(Ordering::Relaxed));
            drop(piece);
        }
        if std::env::var("PHONON_HEAP").is_ok() {
            eprintln!("heap without a receiver: at most {:.0} MB in use", heap_max as f64 / 1048576.0);
        }
        return (vec![], 0.0, 0.0, 0.0);
    }
    let (start, mut fed) = (Instant::now(), 0usize);
    let (mut heap_max, mut step_max, mut fed_s) = (0usize, 0usize, 0usize);
    for piece in pieces {
        if realtime {
            let due = std::time::Duration::from_secs_f64(fed as f64 / SR as f64);
            if let Some(w) = due.checked_sub(start.elapsed()) {
                std::thread::sleep(w);
            }
            fed += piece.len();
        }
        let t = Instant::now();
        let before = HEAP.load(Ordering::Relaxed);
        HEAP_PEAK.store(before, Ordering::Relaxed);
        rx.feed(&piece);
        if !realtime {
            catch_up(&mut rx);
        }
        let step = HEAP_PEAK.load(Ordering::Relaxed).saturating_sub(before);
        heap_max = heap_max.max(HEAP.load(Ordering::Relaxed));
        if step > 64 << 20 && std::env::var("PHONON_HEAP").is_ok() {
            eprintln!("heap step {:.0} MB at {:.1} s (heap {:.0} MB)", step as f64 / 1048576.0,
                      fed_s as f64 / SR as f64, HEAP.load(Ordering::Relaxed) as f64 / 1048576.0);
        }
        step_max = step_max.max(step);
        fed_s += piece.len();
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
    drop(rx);
    if std::env::var("PHONON_HEAP").is_ok() {
        eprintln!("heap: at most {:.0} MB in use; the largest step allocated {:.0} MB on top",
                  heap_max as f64 / 1048576.0, step_max as f64 / 1048576.0);
    }
    if let Some(dir) = spool {
        let _ = std::fs::remove_dir_all(dir);
    }
    (done, rx_s, longest_feed, max_buf)
}

// ------------------------------------------------------------------ simulated transmissions

/// What the path does to the signal besides the noise and the clock error. The hole's place is
/// chosen, not drawn: drawn ones (1.5 s every 45 s on average) missed 58 of 80 cases of 60 s.
#[derive(Clone, Copy, PartialEq)]
enum SimPath { Clean, Bursts, Hole, Echo }
const PATHS: [(&str, SimPath); 4] = [("clean", SimPath::Clean), ("bursts", SimPath::Bursts), ("hole", SimPath::Hole), ("echo", SimPath::Echo)];
/// Bursts: (a second on average, seconds each): flutter, clicks.
const BURSTS: (f64, f64) = (1.0, 0.02);
const HOLE_S: f64 = 1.5;
/// The echo: a weaker arrival, the strongest one 3 ms (144 samples) after it (DESIGN E79: the
/// preamble is found at the strongest, so air's FFT window must move). Total power 1.
const ECHO: (f64, f64, usize) = (0.514_495_755, 0.857_492_926, 144);

/// The path, fed in pieces: the hole and the echo (the bursts are channel.rs's own dropouts).
struct PathState { hole: std::ops::Range<usize>, echo: Option<std::collections::VecDeque<f64>>, at: usize }

impl PathState {
    /// `s`: the transmission, `lead`: samples of silence before it.
    fn new(c: &Case, s: &TxStream, lead: usize) -> PathState {
        let len = (HOLE_S * SR as f64) as usize;
        let t = s.timeline();
        let hole = match c.path {
            SimPath::Hole => {
                let second = t.iter().find(|b| b.segment == 1).map(|b| b.start);
                let start = match second {
                    // the end of the second segment's header, just before its first block
                    Some(start) if c.seed / 1000 % 2 == 1 => start.saturating_sub(len),
                    // 40 % into the first segment
                    _ => {
                        let end = t.iter().rfind(|b| b.segment == 0).map_or(0, |b| b.end);
                        t[0].start + (end - t[0].start) * 2 / 5
                    }
                };
                lead + start..lead + start + len
            }
            _ => 0..0,
        };
        PathState { hole, echo: (c.path == SimPath::Echo).then(|| vec![0.0; ECHO.2].into()), at: 0 }
    }

    fn process(&mut self, x: &[f64]) -> Vec<f64> {
        x.iter().map(|&v| {
            let mut y = if self.hole.contains(&self.at) { 0.0 } else { v };
            if let Some(late) = &mut self.echo {
                late.push_back(v);
                y = ECHO.0 * v + ECHO.1 * late.pop_front().unwrap();
            }
            self.at += 1;
            y
        }).collect()
    }
}
/// SNR relative to the modem's need_db mark IN ITS OWN BAND: below, at, above, well above.
/// (need_db is an in-band SNR; the channel's SNR is in 3 kHz, the project's reference:
/// a modem B Hz wide gets 10 log10(B / 3000) dB more in 3 kHz terms.)
const SNR_OFFSETS: [f64; 5] = [-2.0, 0.0, 2.0, 4.0, 10.0];
const MODEMS: [&str; 8] = ["air-16qam", "air-64qam", "air-256qam", "air-1024qam", "wide-room-16qam", "narrow-qpsk",
                           "ultra-64qam", "air-qpsk"];
const CLOCK_PPM: f64 = 30.0;

struct Case {
    name: String,
    modem: String,
    snr_db: f64,
    path: SimPath,
    seed: u64,
    seconds: f64,
    /// the tiles of an 8K picture (None: one raw object, or tiles when it does not fit)
    grid: Option<(u32, u32)>,
}

/// Random bytes whose transmission on `modem` lasts about `seconds`: one raw object, or
/// (too big for one object, or a grid asked for) the tiles of an 8K picture.
fn payload_for(p: &TxParams, seconds: f64, seed: u64, grid: Option<(u32, u32)>) -> (Layout, Vec<Vec<u8>>) {
    let raw = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    // the most one object carries (MAX_K source symbols), with room to spare
    let cap = MAX_K * 9 / 10 * p.symbol_size();
    let mut n = 4000usize;
    for _ in 0..4 {
        // (estimated as one object: tiles add a little per object)
        let a = tx::airtime_objects(&[&vec![0u8; n.min(cap)]], &raw, p, 0, MORE).unwrap_or(seconds)
            * (n as f64 / n.min(cap) as f64);
        // (up to the protocol's largest file, MAX_FILE_BYTES)
        n = ((n as f64 * seconds / a.max(1.0)) as usize).clamp(64, 100_000_000);
    }
    let mut r = Rng::new(seed);
    let bytes: Vec<u8> = (0..n).map(|_| r.next_u64() as u8).collect();
    let (cols, rows) = match grid {
        Some(g) => g,
        None if n <= cap => return (raw, vec![bytes]),
        None => {
            let k = n.div_ceil(cap) as u32;
            let c = (k as f64).sqrt().ceil() as u32;
            (c, k.div_ceil(c))
        }
    };
    let l = Layout { mode: LAYOUT_IMAGE, width: 7680, height: 4320, cols: cols as u8, rows: rows as u8 };
    let per = n.div_ceil((cols * rows) as usize);
    (l, bytes.chunks(per).map(|c| c.to_vec()).collect())
}

/// One simulated transmission: built in pieces, through the channel, into the receiver.
fn sim_one(c: &Case) -> Value {
    let t0 = Instant::now();
    let p = TxParams::new(&c.modem, None, None, None).unwrap();
    let (layout, objects) = payload_for(&p, c.seconds, c.seed, c.grid);
    let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
    // codec WebP: what a picture is sent as (the receiver does not decode it, it hands the bytes on)
    let stream = || TxStream::new(&refs, &layout, CODEC_WEBP, &p, 0, MORE).unwrap();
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
    let mut ch = Channel::new(ChannelParams { snr_db: Some(c.snr_db), signal_power: power,
                                              dropouts: (c.path == SimPath::Bursts).then_some(BURSTS), clock_ppm: CLOCK_PPM, clock_wander: None, seed: c.seed });
    // the receiver hears 2 s of noise before and after (it must find the start itself)
    let lead = vec![0.0; 2 * SR as usize];
    let mut s = stream();
    let mut path = PathState::new(c, &s, lead.len());
    let mut audio = 0usize;
    let mut tail_done = false;
    let pieces = std::iter::from_fn(|| {
        if audio == 0 {
            audio += lead.len();
            return Some(ch.process(&path.process(&lead)));
        }
        match s.read(SR as usize / 10) {
            Ok(x) if !x.is_empty() => { audio += x.len(); Some(ch.process(&path.process(&x))) }
            _ if !tail_done => {
                tail_done = true;
                let mut y = ch.process(&path.process(&lead));
                y.extend(ch.flush());
                Some(y)
            }
            _ => None,
        }
    });
    // (the channel's output comes in its own piece sizes; the receiver gets them as they come)
    let (done, rx_s, longest_feed, max_buf) = listen(pieces, Some(&objects));
    let audio_s = (audio + lead.len()) as f64 / SR as f64;
    json!({"modem": c.modem, "snr_db": c.snr_db, "bytes": objects.iter().map(|o| o.len()).sum::<usize>(),
           "objects_sent": objects.len(), "audio_s": (audio_s * 10.0).round() / 10.0,
           "decode_s": (rx_s * 10.0).round() / 10.0, "realtime": (rx_s / audio_s * 1000.0).round() / 1000.0,
           "total_s": (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0,
           "longest_feed_s": (longest_feed * 1000.0).round() / 1000.0,
           "max_buffer_s": (max_buf * 10.0).round() / 10.0, "done": done})
}

fn sim(out: &str, seconds: f64, seeds: u64, only: &[String], grid: Option<(u32, u32)>) {
    // --only: those cases (any modem, not only those of MODEMS: the name's first word)
    let mut cases = if only.is_empty() {
        sim_cases(seconds, seeds, &MODEMS)
    } else {
        // one entry per modem: sim_cases makes every case of each listed modem, so a modem
        // named by several --only gave each of its cases that many times (18x for 18 names)
        let mut modems: Vec<&str> = only.iter().filter_map(|n| n.split(' ').next()).collect();
        modems.sort();
        modems.dedup();
        sim_cases(seconds, seeds, &modems).into_iter().filter(|c| only.contains(&c.name)).collect()
    };
    if only.len() > cases.len() {
        eprintln!("--only: {} of {} cases found", cases.len(), only.len());
    }
    for c in cases.iter_mut() {
        c.grid = grid;
    }
    run_cases(out, cases.len(), |i| (cases[i].name.clone(), sim_one(&cases[i])));
}

/// One simulated case with every event printed (the same case as in `sim`).
fn trace(name: &str, seconds: f64, seeds: u64) {
    if name.ends_with(".wav") {
        // a recording: every event of it
        TRACE.store(true, Ordering::Relaxed);
        let v = one(&root().join(name), None);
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
            for (pname, path) in PATHS {
                for seed in 1..=seeds {
                    let snr_db = ((need + off) * 10.0).round() / 10.0;
                    cases.push(Case { name: format!("{m} snr{off:+} {pname} s{seed}"), modem: m.to_string(), snr_db,
                                      path, seed: seed * 1000 + (off * 10.0) as u64, seconds, grid: None });
                }
            }
        }
    }
    cases
}

/// Run n jobs on all cores; print each, write the JSON.
fn run_cases(out: &str, n: usize, job: impl Fn(usize) -> (String, Value) + Sync) {
    // PHONON_JOBS=N: N recordings at a time (1 for clean stage times with PHONON_PROFILE)
    let threads = std::env::var("PHONON_JOBS").ok().and_then(|v| v.parse::<usize>().ok()).filter(|&j| j > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)).min(n.max(1));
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
    if phonon_core::profile::on() {
        print_profile(audio, dec);
    }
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

fn run(out: &str, patterns: &[String], whole: bool) {
    let pats: Vec<String> = if patterns.is_empty() { DEFAULT_GLOBS.iter().map(|s| s.to_string()).collect() }
                            else { patterns.to_vec() };
    // (in the patterns' order: of two copies the one in out/live stays, with its name)
    let mut files = without_copies(pats.iter().flat_map(|p| glob(p)).collect());
    // the biggest first: the threads finish together
    files.sort_by_key(|f| std::cmp::Reverse(std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)));
    // (16-bit mono at 48 kHz, as the apps save: 96 kB a second; close enough for others)
    let seconds = |f: &PathBuf| std::fs::metadata(f).map_or(0.0, |m| m.len() as f64 / 96_000.0);
    let jobs: Vec<(PathBuf, Option<usize>)> = files.into_iter().flat_map(|f| {
        let s = seconds(&f);
        if whole || s <= LONG_S { vec![(f, None)] }
        else { (0..(s / PART_S as f64).ceil() as usize).map(|n| (f.clone(), Some(n))).collect() }
    }).collect();
    let out_dir = root().join("out");
    run_cases(out, jobs.len(), |i| {
        let (f, part) = &jobs[i];
        // "phone/live_X.wav" of out/live, "hwtest/run24/live_X.wav"; never a path of this machine
        let name = f.strip_prefix(out_dir.join("live")).or_else(|_| f.strip_prefix(&out_dir))
            .map_or_else(|_| f.file_name().unwrap().to_string_lossy(), |n| n.to_string_lossy());
        let at = part.map_or(String::new(), |n| format!("@{}min", n * PART_S / 60));
        (name.replace('\\', "/") + &at, one(f, *part))
    });
}

/// The counters of the transmissions of one modem (or of all) in the two runs.
#[derive(Default, Clone)]
struct Tally { n: usize, first: [u64; 2], lost: [u64; 2], snr: Vec<f64> }

impl Tally {
    fn add(&mut self, a: &Value, b: &Value) {
        self.n += 1;
        for (i, d) in [a, b].iter().enumerate() {
            self.first[i] += d["first_fail"].as_u64().unwrap_or(0);
            self.lost[i] += d["lost"].as_u64().unwrap_or(0);
        }
        if let (Some(x), Some(y)) = (a["snr_med"].as_f64(), b["snr_med"].as_f64()) {
            self.snr.push(y - x);
        }
    }

    /// Mean change of the transmissions' median SNR, dB.
    fn snr_change(&self) -> f64 {
        self.snr.iter().sum::<f64>() / self.snr.len().max(1) as f64
    }

    fn line(&self) -> String {
        let pct = |v: [u64; 2]| if v[0] == v[1] { String::new() }
                                else { format!(" ({:+.1} %)", 100.0 * (v[1] as f64 / v[0].max(1) as f64 - 1.0)) };
        format!("{:>4} transmissions, first pass lost {} -> {}{}, after the second {} -> {}{}, SNR {:+.2} dB", self.n,
                self.first[0], self.first[1], pct(self.first), self.lost[0], self.lost[1], pct(self.lost), self.snr_change())
    }
}

/// More codewords lost by this share, and by at least this many, is a loss (a change that does
/// nothing moves them by under 1 %, 0.5 dB by 15-26 %: notes of 2026-12-22, DESIGN E82).
const LOSS_LIMIT: f64 = 0.03;
const LOSS_LEAST: u64 = 20;
const SNR_LIMIT_DB: f64 = 0.1;

/// Why B is not as good as A (empty: it is).
fn verdict(all: &Tally, hopeless: &Tally, diff: usize, ok: [usize; 2], wrong_bytes: usize) -> Vec<String> {
    let mut why = vec![];
    if ok[1] < ok[0] {
        why.push(format!("fewer complete ({} -> {})", ok[0], ok[1]));
    }
    if wrong_bytes > 0 {
        why.push(format!("{wrong_bytes} complete with wrong bytes"));
    }
    for (what, [a, b]) in [("first pass", all.first), ("after the second pass", all.lost),
                           ("after the second pass where the first lost over half", hopeless.lost)] {
        let limit = LOSS_LEAST.max((LOSS_LIMIT * a as f64) as u64);
        if b > a + limit {
            why.push(format!("more codewords lost, {what} ({a} -> {b})"));
        } else if diff == 0 && a > b + limit {
            // the same packets out of fewer lost codewords: the counter is wrong, not the receiver better
            why.push(format!("lost codewords, {what}, fell with nothing received differently ({a} -> {b})"));
        }
    }
    if all.snr_change().abs() > SNR_LIMIT_DB {
        why.push(format!("the SNR reads {:+.2} dB", all.snr_change()));
    }
    why
}

/// What a change of the receiver did: every transmission whose outcome differs, the counters
/// per modem, the verdict. False: FAIL.
fn compare(a: &str, b: &str) -> bool {
    let load = |p: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap() };
    let (ja, jb) = (load(a), load(b));
    println!("A {} {}  ->  B {} {}", a, ja["commit"], b, jb["commit"]);
    let empty = serde_json::Map::new();
    let (ra, rb) = (ja["results"].as_object().unwrap_or(&empty), jb["results"].as_object().unwrap_or(&empty));
    // the outcome: complete, objects, fountain symbols collected (the counters of codewords
    // are judged as sums, below; the batch flag is bookkeeping)
    let key = |d: &Value| format!("ok={} objects={} symbols={}/{}{}", d["ok"], d["objects"], d["symbols"], d["k"],
                                  d.get("reason").map_or(String::new(), |r| format!(" {r}")));
    let info = |d: &Value| format!("   (lost={} first_fail={} batch={}{})", d["lost"], d["first_fail"], d["batch"],
                                   d.get("picture").map_or(String::new(), |p| format!(" picture={p} snr={} previews={}",
                                                                                     d["analog_snr"], d["previews"])));
    // an analog picture differs when both runs recorded its hash and they disagree
    let picture = |d: &Value| d.get("picture").cloned();
    let (mut same, mut diff, mut ok, mut wrong_bytes) = (0, 0, [0, 0], 0);
    let mut modems: BTreeMap<String, Tally> = BTreeMap::new();
    let (mut all, mut hopeless) = (Tally::default(), Tally::default());
    for (which, x, y) in [("A", ra, rb), ("B", rb, ra)] {
        let only: Vec<&String> = x.keys().filter(|n| !y.contains_key(*n)).collect();
        if !only.is_empty() {
            println!("not compared, only in {which}: {} ({} ...)", only.len(), only[0]);
        }
    }
    for (name, va) in ra {
        let Some(vb) = rb.get(name) else { continue };
        let done = |v: &Value| v["done"].as_array().cloned().unwrap_or_default();
        let (da, db) = (done(va), done(vb));
        for (i, d) in [&da, &db].iter().enumerate() {
            ok[i] += d.iter().filter(|d| d["ok"] == true).count();
        }
        wrong_bytes += db.iter().filter(|d| d["ok"] == true && d.get("payload_ok").is_some_and(|p| p == false)).count();
        for i in 0..da.len().max(db.len()) {
            let (x, y) = (da.get(i).map(key), db.get(i).map(key));
            let (pa, pb) = (da.get(i).and_then(picture), db.get(i).and_then(picture));
            let same_picture = pa.is_none() || pb.is_none() || pa == pb;
            if x == y && same_picture {
                same += 1;
            } else {
                diff += 1;
                println!("{name}#{i}
   A {}{}
   B {}{}", x.unwrap_or("-".into()), da.get(i).map(info).unwrap_or_default(),
                         y.unwrap_or("-".into()), db.get(i).map(info).unwrap_or_default());
            }
            // the counters, where the two runs heard the same transmissions
            if da.len() == db.len() {
                let (x, y) = (&da[i], &db[i]);
                // one whose first pass lost over half says little of the margin, and a dozen such
                // hold two thirds of all the lost codewords: apart
                let total = x["first_total"].as_u64().or(x["total"].as_u64()).unwrap_or(0);
                if x["modem"].is_null() || 2 * x["first_fail"].as_u64().unwrap_or(0) > total {
                    hopeless.add(x, y);
                } else {
                    all.add(x, y);
                    modems.entry(x["modem"].as_str().unwrap_or("?").to_string()).or_default().add(x, y);
                }
            }
        }
    }
    println!("\ncodewords and SNR (modems with a change):");
    for (m, t) in &modems {
        if t.first[0] != t.first[1] || t.lost[0] != t.lost[1] || t.snr.iter().any(|d| *d != 0.0) {
            println!("  {m:<18} {}", t.line());
        }
    }
    println!("  {:<18} {}", "ALL", all.line());
    println!("  {:<18} {}", "over half lost", hopeless.line());
    println!("{same} the same, {diff} different; complete: A {}, B {}", ok[0], ok[1]);
    let why = verdict(&all, &hopeless, diff, ok, wrong_bytes);
    println!("verdict: {}", if why.is_empty() { "OK, no loss seen".to_string() } else { format!("FAIL: {}", why.join("; ")) });
    why.is_empty()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("run") if args.len() >= 3 && args[1] == "--whole" => run(&args[2], &args[3..], true),
        Some("run") if args.len() >= 2 => run(&args[1], &args[2..], false),
        Some("compare") if args.len() == 3 => {
            if !compare(&args[1], &args[2]) {
                std::process::exit(1);
            }
        }
        // trace "air-qpsk snr+2 clean s1" [SECONDS] [SEEDS]: one sim case, every event;
        // trace out/live/REC.wav: one recording, every event
        Some("trace") if args.len() >= 2 => {
            let seconds = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(60.0);
            let seeds = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(2);
            trace(&args[1], seconds, seeds)
        }
        Some("sim") if args.len() >= 2 => {
            // sim OUT.json [SECONDS per transmission, default 60] [SEEDS, default 1]
            //     [--only "CASE NAME"]... [--grid CxR]
            let pos: Vec<&String> = args[2..].iter().take_while(|a| !a.starts_with("--")).collect();
            let seconds = pos.first().and_then(|v| v.parse().ok()).unwrap_or(60.0);
            let seeds = pos.get(1).and_then(|v| v.parse().ok()).unwrap_or(1);
            let (mut only, mut grid) = (vec![], None);
            let mut i = 2 + pos.len();
            while i + 1 < args.len() {
                match args[i].as_str() {
                    "--only" => only.push(args[i + 1].clone()),
                    "--grid" => {
                        grid = args[i + 1].split_once('x')
                            .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)));
                        // the header holds 4 bits each (picture.rs checks the same): 15x17
                        // went out as 15x1 without a word
                        if !grid.is_some_and(|(c, r): (u32, u32)| (1..=15).contains(&c) && (1..=15).contains(&r)) {
                            eprintln!("--grid CxR: 1 to 15 tiles each way");
                            std::process::exit(2);
                        }
                    }
                    a => eprintln!("unknown option {a}"),
                }
                i += 2;
            }
            sim(&args[1], seconds, seeds, &only, grid)
        }
        _ => eprintln!("usage: stream_regress run [--whole] OUT.json [GLOB ...] | sim OUT.json [SECONDS] [SEEDS] [--only CASE]... [--grid CxR] | compare A.json B.json"),
    }
}

/// PHONON_PROFILE=1 (stability plan B0): where the receiver's time went, summed over every
/// recording and thread. "per audio s" = seconds of work per second of audio; "share" =
/// of the receiver's own time (decode_s: the feeds and flushes, the waits for threads
/// included). Containers include the leaves called inside them.
fn print_profile(audio: f64, dec: f64) {
    let r = phonon_core::profile::report();
    println!("\nPROFILE ({audio:.0} s of audio, receiver {dec:.1} s; times summed over threads)");
    println!("  {:<40} {:>10} {:>10} {:>12} {:>8}", "stage", "seconds", "calls", "per audio s", "share");
    for (i, (name, secs, calls)) in r.stages.iter().enumerate() {
        if i == phonon_core::profile::CONTAINERS {
            println!("  -- leaves (inside the above) --");
        }
        println!("  {:<40} {:>10.2} {:>10} {:>12.5} {:>7.1}%", name, secs, calls, secs / audio.max(1e-9),
                 100.0 * secs / dec.max(1e-9));
    }
    for (k, label) in ["decoded", "failed"].iter().enumerate() {
        let (n, it, secs) = r.codewords[k];
        println!("  LDPC codewords {label:<8} {n:>9}, mean {:.1} iterations, {:.1} us each, {secs:.2} s in all",
                 it as f64 / (n.max(1)) as f64, 1e6 * secs / (n.max(1)) as f64);
    }
    // B1: when do codewords decode, and what would each early-stop rule have cost
    let total: u64 = r.decoded_at.iter().sum();
    let last = r.decoded_at.iter().rposition(|&n| n > 0).unwrap_or(0);
    let late = |from: usize| r.decoded_at[from..].iter().sum::<u64>();
    println!("  decoded at iteration: latest {last}; after 10: {}, after 15: {}, after 20: {}, after 25: {}, \
              after 30: {}, after 40: {} (of {total})", late(11), late(16), late(21), late(26), late(31), late(41));
    let hist: Vec<String> = r.decoded_at.iter().enumerate().skip(1).filter(|(_, &n)| n > 0)
        .map(|(i, n)| format!("{i}:{n}")).collect();
    println!("  histogram {}", hist.join(" "));
    println!("  {:<10} {:>14} {:>16}", "rule", "decoded lost", "LDPC work left");
    for (name, lost, iters, now) in &r.rules {
        println!("  {name:<10} {lost:>14} {:>15.1}%", 100.0 * *iters as f64 / (*now).max(1) as f64);
    }
    // B1a: per code and iteration T, the highest unsatisfied share among codewords that
    // still decoded later (the lowest SAFE threshold), and how much LDPC work a stop at
    // T with that threshold x 1.25 (the margin) would save on the failed codewords
    let all_now: u64 = r.per_code.iter().map(|p| p.2).sum();
    for &(checks, failed, iters) in &r.per_code {
        println!("  code with {checks} checks: {failed} failed codewords, {iters} iterations ({:.1}% of all LDPC work)",
                 100.0 * iters as f64 / all_now.max(1) as f64);
        println!("    {:>4} {:>14} {:>28} {:>28}", "T", "decoded max %", "no margin: failed stopped", "x1.25: failed stopped");
        for (c, t, max_u, hist) in r.at.iter().filter(|a| a.0 == checks) {
            let max_pct = 100.0 * *max_u as f64 / *c as f64;
            // whole-percent bins: stop if the bin is >= thr (a bin above the decoded max)
            let col = |thr: usize| {
                let stopped: u64 = hist.iter().skip(thr.min(101)).sum();
                let left = iters as f64 - stopped as f64 * (50 - t) as f64;
                format!("{:>5.1}% (work {:>5.1}%)", 100.0 * stopped as f64 / failed.max(1) as f64,
                        100.0 * left / iters.max(1) as f64)
            };
            println!("    {t:>4} {max_pct:>13.1}% {:>28} {:>28}", col(max_pct.floor() as usize + 1),
                     col((1.25 * max_pct).ceil() as usize));
        }
    }
    let [[rd, rdi], [rf, rfi]] = r.repeats;
    println!("  repeated inputs (the very same LLRs decoded again): {rd} decoded ({rdi} iterations), {rf} failed \
              ({rfi} iterations = {:.1}% of all LDPC work)", 100.0 * rfi as f64 / all_now.max(1) as f64);
}
