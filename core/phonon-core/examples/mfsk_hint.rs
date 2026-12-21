//! DESIGN E72: the M-FSK early hint (ROADMAP 4). How high must the score of a block's first
//! two Costas arrays (mfsk::HINT_THRESHOLD) be to say "a block starts here" before the block
//! can decode, and how often does it fire falsely? Every hint above SCAN (a low threshold)
//! is collected; the tables count them at higher thresholds. (E72 also measured the first
//! array alone: no hint, ordinary sounds score up to 11.4 on it.)
//!
//!   cargo run --release -p phonon-core --example mfsk_hint -- noise 4     # (core/) 4 h white noise, ~1 min
//!   cargo run --release -p phonon-core --example mfsk_hint -- signal      # blocks at threshold +0..12 dB, ~5 min
//!   cargo run --release -p phonon-core --example mfsk_hint -- corpus      # the live recordings (377, 12.6 h), ~12 min
//!   cargo run --release -p phonon-core --example mfsk_hint -- absent      # the early end's probe, ~3 min
//!   cargo run --release -p phonon-core --example mfsk_hint -- zoomlag FILE.wav...  # when the zoom could come
//!   cargo run --release -p phonon-core --example mfsk_hint -- cpu         # CPU a second of audio, hints off / on, ~5 s
//!   ... -- --arrays 1 noise|signal|corpus  # DESIGN E73: the hint from the first array alone
//!
//! A hint is true when a block of its mode and kind starts within 2 symbols of it (signal:
//! the blocks sent; corpus: the blocks the receiver decoded in the same recording).

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use phonon_core::channel::{active_power, Channel, ChannelParams, Rng};
use phonon_core::mfsk::{self, Block, Hint, Live};
use phonon_core::wav;

const SR: f64 = 48000.0;
/// every hint above this is collected
const SCAN: f64 = 2.5;
/// The arrays the hint scores (`--arrays N`, DESIGN E73: 1 = the first alone; default 2)
static ARRAYS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2);

fn arrays() -> usize {
    ARRAYS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The thresholds tabulated: the first array alone reaches higher (the cap is 20, E72:
/// ordinary sounds up to 11.4 on it)
fn thrs() -> Vec<f64> {
    if arrays() == 1 { vec![8.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 18.0] }
    else { vec![3.0, 3.5, 4.0, 4.5, 5.0, 6.0, 7.0, 8.0, 10.0] }
}

fn kinds() -> Vec<(u32, Block)> {
    mfsk::SFS.iter().flat_map(|&sf| [(sf, Block::Long), (sf, Block::Short)]).collect()
}

fn name(sf: u32, b: Block) -> String {
    format!("fsk{:<3} {:5}", 1 << sf, if b == Block::Long { "long" } else { "short" })
}

fn header() -> String {
    format!("{:18}", "") + &thrs().iter().map(|t| format!("{t:>7.1}")).collect::<String>() + "     max"
}

/// Audio in 100 ms pieces through Live: (hints, blocks decoded as (sf, block, start)).
fn listen(pieces: impl Iterator<Item = Vec<f64>>) -> (Vec<Hint>, Vec<(u32, Block, i64)>, f64) {
    let mut live = Live::new();
    // one tier, at a low threshold: the tables count its hints at higher ones
    live.set_hint_tiers(&[(arrays(), SCAN)]);
    let (mut hints, mut found, mut n) = (Vec::new(), Vec::new(), 0usize);
    for p in pieces {
        n += p.len();
        found.extend(live.feed(&p).into_iter().map(|f| (f.sf, f.block, f.start)));
        hints.extend(live.take_hints());
    }
    found.extend(live.flush().into_iter().map(|f| (f.sf, f.block, f.start)));
    hints.extend(live.take_hints());
    (hints, found, n as f64 / SR)
}

fn is_true(h: &Hint, starts: &[(u32, Block, i64)]) -> bool {
    let tol = 2 * mfsk::samples_per_symbol(h.sf) as i64;
    starts.iter().any(|&(sf, b, s)| sf == h.sf && b == h.block && (s - h.start).abs() <= tol)
}

/// Per kind: false hints an hour at each threshold, and the largest.
fn rate_table(false_hints: &[Hint], hours: f64) {
    println!("{}", header());
    for (sf, b) in kinds() {
        let mine: Vec<f64> = false_hints.iter().filter(|h| h.sf == sf && h.block == b)
            .map(|h| h.score).collect();
        let mx = mine.iter().copied().fold(0.0, f64::max);
        println!("{:18}{}  {mx:6.2}", name(sf, b),
                 thrs().iter().map(|&t| format!("{:7.1}", mine.iter().filter(|&&s| s >= t).count() as f64 / hours))
                     .collect::<String>());
    }
}

fn noise(hours: f64) {
    let chunk_s = 600.0;
    let n = (hours * 3600.0 / chunk_s).ceil() as usize;
    println!("false hints an hour on white noise ({:.1} h; threshold {SCAN} scanned)", n as f64 * chunk_s / 3600.0);
    let parts: Vec<Vec<Hint>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..n).map(|i| s.spawn(move || {
            let mut r = Rng::new(7200 + i as u64);
            let total = (chunk_s * SR) as usize;
            let pieces = (0..total / 4800).map(move |_| (0..4800).map(|_| 0.1 * r.normal()).collect::<Vec<f64>>());
            listen(pieces).0
        })).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    rate_table(&parts.concat(), n as f64 * chunk_s / 3600.0);
}

/// Symbols as audio shifted by df Hz, phase running (as mfsk.rs's tests).
fn modulate_shifted(symbols: &[u16], sf: u32, df: f64) -> Vec<f64> {
    let m = mfsk::tones(sf);
    let ns = mfsk::samples_per_symbol(sf);
    let mut ph = 0.0f64;
    let mut out = Vec::with_capacity(symbols.len() * ns);
    for &s in symbols {
        let f = mfsk::FC + df + (s as f64 - m as f64 / 2.0) * mfsk::BAND_HZ / m as f64;
        for _ in 0..ns {
            out.push(ph.cos());
            ph = (ph + 2.0 * PI * f / SR) % (2.0 * PI);
        }
    }
    out
}

/// Two blocks back to back after `lead` s, 3 s after; noise and a 30 ppm clock.
fn trial(sf: u32, b: Block, snr_db: f64, seed: u64) -> (Vec<f64>, Vec<(u32, Block, i64)>) {
    let mut r = Rng::new(seed);
    let lead = 1.0 + 2.0 * r.uniform();
    let df = 400.0 * r.uniform() - 200.0;
    let mut x = vec![0.0; (lead * SR) as usize];
    let mut starts = Vec::new();
    for _ in 0..2 {
        let msg: Vec<u8> = (0..b.message_bytes()).map(|_| r.next_u64() as u8).collect();
        let sym = mfsk::frame_symbols(&mfsk::data_symbols(&msg, sf, b).unwrap(), sf, b);
        // (the receiver's clock runs 30 ppm off: the start it sees moves by as much)
        starts.push((sf, b, (x.len() as f64 * (1.0 + 30e-6)).round() as i64));
        x.extend(modulate_shifted(&sym, sf, df));
    }
    let power = active_power(&x);
    x.extend(vec![0.0; (3.0 * SR) as usize]);
    let y = Channel::run(ChannelParams { snr_db: Some(snr_db), signal_power: power, clock_ppm: 30.0, seed,
                                         ..Default::default() }, &x);
    (y, starts)
}

fn signal() {
    const N: usize = 20;
    // the first array alone: strong signals (a room or a cable is often 20-30 dB over)
    let ds = if arrays() == 1 { [6.0, 12.0, 18.0, 24.0, 30.0] } else { [0.0, 3.0, 6.0, 9.0, 12.0] };
    println!("blocks hinted: share of block starts with a true hint >= the threshold ({N} trials x 2 blocks a point)");
    println!("(threshold = the long / short block's decode threshold, E60 / E63; offset +-200 Hz, 30 ppm)");
    let (mut false_same, mut false_other): (Vec<Hint>, Vec<Hint>) = (Vec::new(), Vec::new());
    let mut hours = 0.0;
    for sf in mfsk::SFS {
        for b in [Block::Long, Block::Short] {
            let thr = match (sf, b) {
                (4, Block::Long) => -6.0, (6, Block::Long) => -11.0, (8, Block::Long) => -16.0,
                (4, _) => -7.5, (6, _) => -12.0, _ => -17.0,
            };
            for d in ds {
                let res: Vec<(Vec<Hint>, Vec<(u32, Block, i64)>, f64)> = std::thread::scope(|s| {
                    let hs: Vec<_> = (0..N).map(|i| s.spawn(move || {
                        let (y, starts) = trial(sf, b, thr + d, 1000 * sf as u64 + 100 * d as u64 + i as u64);
                        let (h, _, secs) = listen(y.chunks(4800).map(|c| c.to_vec()));
                        (h, starts, secs)
                    })).collect();
                    hs.into_iter().map(|h| h.join().unwrap()).collect()
                });
                // per block start: the best true hint's score (0: none)
                let mut best: Vec<f64> = Vec::new();
                for (h, starts, _) in &res {
                    for st in starts {
                        let tol = 2 * mfsk::samples_per_symbol(sf) as i64;
                        best.push(h.iter().filter(|x| x.sf == sf && x.block == b && (x.start - st.2).abs() <= tol)
                            .map(|x| x.score).fold(0.0, f64::max));
                    }
                }
                best.sort_by(f64::total_cmp);
                println!("{:18} {:+5.1} dB {}   median {:5.2}", name(sf, b), thr + d,
                         thrs().iter().map(|&t| format!("{:5.0}%", 100.0 * best.iter().filter(|&&s| s >= t).count() as f64
                                                                  / best.len() as f64)).collect::<String>(),
                         best[best.len() / 2]);
                for (h, starts, secs) in &res {
                    for x in h.iter().filter(|x| !is_true(x, starts)) {
                        if x.sf == sf { false_same.push(*x) } else { false_other.push(*x) }
                    }
                    hours += secs / 3600.0;
                }
            }
        }
    }
    println!("{}", header().replace(&format!("{:18}", ""), &format!("{:18}", "thresholds")));
    println!("\nfalse hints an hour inside these transmissions, {hours:.2} h; of the mode sent (its data, the other kind):");
    rate_table(&false_same, hours);
    println!("\nof the other modes (a mode's detector on another mode's signal):");
    rate_table(&false_other, hours);
}

/// Does `name` match `pat` ('*' = any run of characters)? (as stream_regress)
fn matches(pat: &str, name: &str) -> bool {
    match pat.split_once('*') {
        None => pat == name,
        Some((pre, rest)) => name.starts_with(pre)
            && (0..=name.len() - pre.len()).any(|i| name.is_char_boundary(pre.len() + i)
                                             && matches(rest, &name[pre.len() + i..])),
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// "dir/name-pattern" under the repository -> the files of dir whose name matches.
fn glob(pattern: &str) -> Vec<PathBuf> {
    let p = root().join(pattern);
    let (dir, pat) = (p.parent().unwrap().to_path_buf(), p.file_name().unwrap().to_string_lossy().to_string());
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|f| {
        let n = f.file_name().unwrap().to_string_lossy().to_string();
        f.is_file() && matches(&pat, &n) && !n.contains("probe") && !n.ends_with("_ir.wav")
    }).collect()
}

/// Every WAV under out/hwtest/run*/ (the live tests filed after analysis; M-FSK among them).
fn hwtest_runs() -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            let n = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                walk(&p, out);
            } else if n.ends_with(".wav") && !n.contains("probe") && !n.ends_with("_ir.wav") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(root().join("out/hwtest")) else { return out };
    for e in rd.filter_map(|e| e.ok()) {
        if e.file_name().to_string_lossy().starts_with("run") {
            walk(&e.path(), &mut out);
        }
    }
    out
}

/// A recording in 100 ms pieces through the stream decoder (never whole in memory).
fn file_pieces(path: &Path) -> Option<impl Iterator<Item = Vec<f64>>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut dec = wav::StreamDecoder::new(SR as u32, None);
    let mut pieces = wav::Pieces::new(4800);
    let mut queue: std::collections::VecDeque<Vec<f64>> = Default::default();
    let mut buf = vec![0u8; 65536];
    let mut ended = false;
    Some(std::iter::from_fn(move || loop {
        if let Some(p) = queue.pop_front() {
            return Some(p);
        }
        if ended {
            return None;
        }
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

fn corpus() {
    // E60's corpus, then the live tests since (out/hwtest/run*)
    let globs = ["out/live/live_*.wav", "out/live/phone/*live_*.wav", "out/live/morning/rec*.wav",
                 "out/live/ab_pilot/rec*.wav", "out/live/ab_pilot/*_rec.wav"];
    let mut files: Vec<PathBuf> = globs.iter().flat_map(|g| glob(g)).chain(hwtest_runs()).collect();
    files.sort();
    files.dedup();
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    println!("the live corpus: {} recordings, {threads} threads", files.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<(PathBuf, Vec<Hint>, Vec<Hint>, f64)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads).map(|_| s.spawn(|| {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(path) = files.get(i) else { break };
                let Some(p) = file_pieces(path) else { continue };
                let (h, found, secs) = listen(p);
                let (t, f): (Vec<Hint>, Vec<Hint>) = h.into_iter().partition(|x| is_true(x, &found));
                mine.push((path.clone(), t, f, secs));
            }
            mine
        })).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let trues: usize = results.iter().map(|r| r.1.len()).sum();
    println!("{trues} true hints (a decoded block's start)");
    // recordings with no M-FSK block decoded: every hint there is false; with M-FSK, a
    // "false" hint may be a block that did not decode (E70's tests at the threshold)
    for (title, with) in [("recordings with no M-FSK block decoded", false), ("recordings with M-FSK blocks", true)] {
        let group: Vec<&(PathBuf, Vec<Hint>, Vec<Hint>, f64)> = results.iter().filter(|r| !r.1.is_empty() == with).collect();
        let hours: f64 = group.iter().map(|r| r.3).sum::<f64>() / 3600.0;
        let falses: Vec<Hint> = group.iter().flat_map(|r| r.2.clone()).collect();
        println!("\n{title}: {} files, {hours:.2} h; false hints an hour:", group.len());
        rate_table(&falses, hours);
        let mut top: Vec<(f64, String)> = group.iter().flat_map(|r| r.2.iter().map(|h| {
            (h.score, format!("{:5.2} {} at {:7.2} s  {}", h.score, name(h.sf, h.block), h.start as f64 / SR,
                              r.0.strip_prefix(root()).unwrap_or(&r.0).display()))
        })).collect();
        top.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("the 12 strongest:");
        for t in top.iter().take(12) {
            println!("  {}", t.1);
        }
    }
}

/// The early end (ROADMAP 4): the probe's score (the first two arrays where the next block
/// would start, Detector::probe) where a block IS (the second of two back to back) and where
/// none is (after the last one: noise only). A score under the end threshold ends the
/// transmission at once: a block there must never score so low.
fn absent() {
    const N: usize = 40;
    let thrs = [1.5, 1.8, 2.0, 2.2, 2.5, 3.0];
    println!("probe scores, {N} trials a point: share UNDER each threshold (a block: must be 0; none: should be ~100 %)");
    println!("{:28}{}     min / max", "", thrs.iter().map(|t| format!("{t:>6.1}")).collect::<String>());
    for sf in mfsk::SFS {
        let thr = match sf { 4 => -6.0, 6 => -11.0, _ => -16.0 };
        let len = mfsk::block_samples(sf, Block::Long);
        for d in [-3.0, -1.0, 0.0, 3.0, 10.0] {
            let res: Vec<(f64, f64)> = std::thread::scope(|s| {
                let hs: Vec<_> = (0..N).map(|i| s.spawn(move || {
                    let mut r = Rng::new(5000 + 100 * sf as u64 + i as u64);
                    let lead = 1.0 + 2.0 * r.uniform();
                    let df = 400.0 * r.uniform() - 200.0;
                    let mut x = vec![0.0; (lead * SR) as usize];
                    let mut starts = Vec::new();
                    for _ in 0..2 {
                        let msg: Vec<u8> = (0..Block::Long.message_bytes()).map(|_| r.next_u64() as u8).collect();
                        let sym = mfsk::frame_symbols(&mfsk::data_symbols(&msg, sf, Block::Long).unwrap(), sf, Block::Long);
                        starts.push((x.len() as f64 * (1.0 + 30e-6)).round() as i64);
                        x.extend(modulate_shifted(&sym, sf, df));
                    }
                    let after = (x.len() as f64 * (1.0 + 30e-6)).round() as i64;
                    let power = active_power(&x);
                    x.extend(vec![0.0; (0.4 * len as f64 + 4.0 * SR) as usize]);
                    let y = Channel::run(ChannelParams { snr_db: Some(thr + d), signal_power: power, clock_ppm: 30.0,
                                                         seed: 9000 + i as u64, ..Default::default() }, &x);
                    let mut live = Live::new();
                    live.probe(sf, starts[1], df, Block::Long);
                    live.probe(sf, after, df, Block::Long);
                    let mut got = Vec::new();
                    for c in y.chunks(4800) {
                        live.feed(c);
                        got.extend(live.take_probes());
                    }
                    live.flush();
                    got.extend(live.take_probes());
                    let at = |st: i64| got.iter().find(|p| p.start == st).map_or(f64::NAN, |p| p.score);
                    (at(starts[1]), at(after))
                })).collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for (what, v) in [("a block", res.iter().map(|r| r.0).collect::<Vec<_>>()),
                              ("none", res.iter().map(|r| r.1).collect::<Vec<_>>())] {
                let mn = v.iter().copied().fold(f64::INFINITY, f64::min);
                let mx = v.iter().copied().fold(0.0, f64::max);
                println!("fsk{:<3} {:+5.1} dB {:8}  {}   {mn:5.2} / {mx:5.2}", 1 << sf, thr + d, what,
                         thrs.iter().map(|&t| format!("{:5.0}%", 100.0 * v.iter().filter(|&&x| x < t).count() as f64 / N as f64))
                             .collect::<String>());
            }
        }
    }
}

/// The apps' zoom comes with the first hint or header of a transmission. For each
/// recording (fed in 100 ms pieces through the stream receiver, as the apps do): every
/// such event's start (where the signal is) and when it came (audio fed), the lag between.
fn zoomlag(files: &[String]) {
    use phonon_core::rx::Event;
    use phonon_core::stream::{StreamEvent, StreamReceiver};
    for f in files {
        let Some(pieces) = file_pieces(Path::new(f)) else { println!("{f}: not read"); continue };
        let mut rx = StreamReceiver::new(true, true, None);
        let mut fed = 0usize;
        let mut open = false;
        println!("{f}");
        for p in pieces {
            rx.feed(&p);
            fed += p.len();
            for e in rx.take_events() {
                let now = fed as f64 / SR;
                match e {
                    StreamEvent::Rx(Event::Hint { modem, start, score, .. }) =>
                        println!("  {now:7.2} s  hint     {modem:10} start {:7.2} s  lag {:5.2} s  score {score:.2}", start as f64 / SR, now - start as f64 / SR),
                    StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) if !open => {
                        open = true;
                        println!("  {now:7.2} s  header   {:10} start {:7.2} s  lag {:5.2} s  (block {})", h.modem,
                                 start as f64 / SR, now - start as f64 / SR, h.first_block);
                    }
                    StreamEvent::Done(_) => {
                        open = false;
                        println!("  {now:7.2} s  done");
                    }
                    _ => {}
                }
            }
        }
    }
}

/// CPU time of listening (all three modes) per second of audio, hints off / on.
fn cpu() {
    let mut r = Rng::new(5);
    let x: Vec<f64> = (0..(120.0 * SR) as usize).map(|_| 0.1 * r.normal()).collect();
    for on in [false, true, false, true] {
        let mut live = Live::new();
        live.set_hint_tiers(if on { &mfsk::HINT_TIERS } else { &[] });
        let t = std::time::Instant::now();
        for p in x.chunks(4800) {
            live.feed(p);
            live.take_hints();
        }
        println!("hints {}: {:.2} ms of CPU a second of audio", if on { "on " } else { "off" },
                 t.elapsed().as_secs_f64() * 1000.0 / 120.0);
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--arrays") {
        let n = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(2);
        ARRAYS.store(n, std::sync::atomic::Ordering::Relaxed);
        args.drain(i..(i + 2).min(args.len()));
    }
    match args.first().map(|s| s.as_str()) {
        Some("noise") => noise(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(4.0)),
        Some("signal") => signal(),
        Some("corpus") => corpus(),
        Some("cpu") => cpu(),
        Some("absent") => absent(),
        Some("zoomlag") => zoomlag(&args[1..]),
        _ => eprintln!("usage: mfsk_hint noise [HOURS] | signal | corpus"),
    }
}
