//! Live recordings through the STREAMING receiver, as the apps hear them (stability plan P5):
//! a regression check on real sound for changes of the stream receiver. Rust only (the
//! Python reference and its live_regress.py are legacy since 2026-11-30).
//!
//! Every recording is fed to `StreamReceiver` in 100 ms pieces, like a microphone, and
//! every "done" is noted: where, complete or not, objects, codewords lost after the second
//! pass, first-pass failures (from the "block" events), median block SNR, and whether the
//! final batch pass gave it. Run from core/ (the paths are relative to the project root):
//!
//!   cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/stream_NAME.json
//!   cargo run --release -p phonon-core --example stream_regress -- run OUT.json out/live/live_2026*.wav
//!   cargo run --release -p phonon-core --example stream_regress -- compare A.json B.json
//!
//! The default recordings are those of live_regress.py (DEFAULT_GLOBS): the recordings in
//! out/live, not the files that were played. ~1-3 min on 16 cores for the 84 recordings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use phonon_core::rx::Event;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::wav;
use serde_json::{json, Value};

const SR: u32 = 48000;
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

/// One recording through the stream receiver: its "done"s and the time it took.
fn one(path: &Path) -> Value {
    let t0 = Instant::now();
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let (x, rate) = match wav::read(&bytes) {
        Ok(r) => r,
        Err(e) => return json!({"error": e}),
    };
    drop(bytes);
    let x = wav::resample(&x, rate, SR);
    let mut rx = StreamReceiver::new(true, true, None);
    // block events of the transmission now open, moved to its "done" when it ends
    let mut blocks: Vec<(usize, usize, Option<f64>)> = vec![];
    let mut done: Vec<Value> = vec![];
    let take = |rx: &mut StreamReceiver, done: &mut Vec<Value>, blocks: &mut Vec<(usize, usize, Option<f64>)>| {
        for e in rx.take_events() {
            match e {
                StreamEvent::Rx(Event::Block { ok, n, snr_db, .. }) => blocks.push((ok, n, snr_db)),
                StreamEvent::Done(d) => {
                    let first_fail: usize = blocks.iter().map(|b| b.1 - b.0).sum();
                    let mut snr: Vec<f64> = blocks.iter().filter_map(|b| b.2).collect();
                    snr.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    let snr_med = snr.get(snr.len() / 2).map(|v| (v * 10.0).round() / 10.0);
                    let v = match &d.result {
                        Some(r) => json!({
                            "at_s": (r.preamble_start_s * 10.0).round() / 10.0,
                            "ok": r.ok(), "modem": r.modem, "fec": r.fec,
                            "objects": format!("{}/{}", r.objects.values().filter(|o| o.is_some()).count(), r.objects.len()),
                            "total": r.codewords_total, "lost": r.codewords_failed,
                            "first_fail": first_fail, "snr_med": snr_med, "batch": d.batch,
                        }),
                        None => json!({"ok": false, "reason": d.reason, "first_fail": first_fail, "batch": d.batch}),
                    };
                    done.push(v);
                    blocks.clear();
                }
                _ => {}
            }
        }
        rx.results.clear(); // (the stream keeps every result otherwise: P5 notes it)
    };
    for piece in x.chunks(SR as usize / 10) {
        rx.feed(piece);
        take(&mut rx, &mut done, &mut blocks);
    }
    rx.flush();
    take(&mut rx, &mut done, &mut blocks);
    let audio_s = x.len() as f64 / SR as f64;
    let secs = t0.elapsed().as_secs_f64();
    json!({"audio_s": (audio_s * 10.0).round() / 10.0, "decode_s": (secs * 10.0).round() / 10.0,
           "realtime": (secs / audio_s.max(1e-9) * 1000.0).round() / 1000.0, "done": done})
}

fn run(out: &str, patterns: &[String]) {
    let pats: Vec<String> = if patterns.is_empty() { DEFAULT_GLOBS.iter().map(|s| s.to_string()).collect() }
                            else { patterns.to_vec() };
    let mut files: Vec<PathBuf> = pats.iter().flat_map(|p| glob(p)).collect();
    files.sort();
    files.dedup();
    // the biggest first: the threads finish together
    files.sort_by_key(|f| std::cmp::Reverse(std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)));
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(files.len().max(1));
    println!("{} recordings on {threads} threads", files.len());
    let next = AtomicUsize::new(0);
    let results: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());
    let live = root().join("out/live");
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(f) = files.get(i) else { break };
                let v = one(f);
                let name = f.strip_prefix(&live).unwrap_or(f).to_string_lossy().replace('\\', "/");
                let n_ok = v["done"].as_array().map_or(0, |d| d.iter().filter(|x| x["ok"] == true).count());
                let n = v["done"].as_array().map_or(0, |d| d.len());
                println!("{:>5.0} s  {name}: {n_ok}/{n} complete, {} s of audio in {} s", t0.elapsed().as_secs_f64(),
                         v["audio_s"], v["decode_s"]);
                results.lock().unwrap().insert(name, v);
            });
        }
    });
    let commit = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).current_dir(root())
        .output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let dirty = std::process::Command::new("git").args(["status", "--porcelain", "core"]).current_dir(root())
        .output().ok().is_some_and(|o| !o.stdout.is_empty());
    let all = results.into_inner().unwrap();
    let n_ok: usize = all.values().map(|v| v["done"].as_array().map_or(0, |d| d.iter().filter(|x| x["ok"] == true).count())).sum();
    let n: usize = all.values().map(|v| v["done"].as_array().map_or(0, |d| d.len())).sum();
    let audio: f64 = all.values().filter_map(|v| v["audio_s"].as_f64()).sum();
    let dec: f64 = all.values().filter_map(|v| v["decode_s"].as_f64()).sum();
    println!("{n_ok}/{n} transmissions complete; {audio:.0} s of audio in {dec:.0} s of decoding ({:.3} s per s); {:.0} s",
             dec / audio.max(1e-9), t0.elapsed().as_secs_f64());
    let j = json!({"commit": commit, "core_changed": dirty, "results": all});
    std::fs::write(out, serde_json::to_string_pretty(&j).unwrap()).unwrap();
    println!("-> {out}");
}

/// What a change of the receiver did: every transmission whose outcome differs.
fn compare(a: &str, b: &str) {
    let load = |p: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap() };
    let (ja, jb) = (load(a), load(b));
    println!("A {} {}  ->  B {} {}", a, ja["commit"], b, jb["commit"]);
    let empty = serde_json::Map::new();
    let (ra, rb) = (ja["results"].as_object().unwrap_or(&empty), jb["results"].as_object().unwrap_or(&empty));
    let key = |d: &Value| format!("ok={} objects={} lost={} first_fail={} batch={}{}", d["ok"], d["objects"], d["lost"],
                                  d["first_fail"], d["batch"], d.get("reason").map_or(String::new(), |r| format!(" {r}")));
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
                println!("{name}#{i}\n   A {}\n   B {}", x.unwrap_or("-".into()), y.unwrap_or("-".into()));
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
        _ => eprintln!("usage: stream_regress run OUT.json [GLOB ...] | compare A.json B.json"),
    }
}
