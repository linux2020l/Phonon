//! What the OFDM receiver saw, point by point: a recording through the streaming receiver
//! (file mode, as stream_regress and the apps' "Open recording" read it), with every
//! demodulated block's equalised data points written out (ofdm_rx::set_block_dump).
//! python/tools/constellation.py draws them: the constellation coloured by frequency, SNR / EVM
//! per carrier, SNR per block in time. Diagnostics only; the receiver is not changed.
//!
//! Run from core/ (paths relative to the project root, or absolute):
//!
//!   cargo run --release -p phonon-core --example constellation -- out/live/phone/REC.wav [REC2.wav ...] [--out DIR] [--all]
//!
//! Only the first pass is written unless --all: the second pass and post-processing read
//! the same blocks again (with an echo canceller and channel priors), ~4x the data.
//!
//! For each recording, DIR/NAME.bin (default DIR = out/constellation) holds one record of
//! 7 little-endian f32 per data point:
//!     z.re, z.im, ideal.re, ideal.im, weight, carrier index, dump index
//! (ideal = the nearest constellation point: a hard decision), and DIR/NAME.json the dumps:
//! which transmission (0, 1, ... = the receiver's "done"s in order, listed under
//! "transmissions"), thread ("main" = the first pass; "phonon-second" = the segment's
//! second pass, "phonon-post" = post-processing), audio seconds fed when it was made,
//! profile, block start, SNR, |H| and pilot noise per carrier (dB), the carriers' Hz.

use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use phonon_core::ofdm_rx::{set_block_dump, BlockDump};
use phonon_core::rx::Event;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::wav;
use serde_json::{json, Value};

const SR: u32 = 48000;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// A recording read as the app reads a file: 64 kB at a time, in 100 ms pieces.
fn file_pieces(path: &Path) -> Result<Vec<Vec<f64>>, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut dec = wav::StreamDecoder::new(SR, None);
    let mut pieces = wav::Pieces::new(SR as usize / 10);
    let mut out = vec![];
    let mut buf = vec![0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            out.extend(pieces.push(&dec.finish()?));
            out.extend(pieces.finish());
            return Ok(out);
        }
        out.extend(pieces.push(&dec.push(&buf[..n])?));
    }
}

/// What the sink collects while one recording plays.
struct Dumps {
    bin: BufWriter<std::fs::File>,
    meta: Vec<Value>,
    /// carriers' Hz by profile (and band: the carrier count tells a custom band apart)
    carriers: BTreeMap<String, Vec<f64>>,
}

fn db(v: f64) -> f64 {
    (10.0 * v.max(1e-30).log10() * 100.0).round() / 100.0
}

fn one(path: &Path, out_dir: &Path, all: bool) -> Result<(), String> {
    let pieces = file_pieces(path)?;
    let stem = path.file_stem().unwrap().to_string_lossy().to_string();
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let bin_path = out_dir.join(format!("{stem}.bin"));
    let file = std::fs::File::create(&bin_path).map_err(|e| e.to_string())?;
    let dumps = Arc::new(Mutex::new(Dumps { bin: BufWriter::new(file), meta: vec![], carriers: BTreeMap::new() }));
    // the transmission now open (= "done"s seen so far) and the audio fed so far
    let tx_now = Arc::new(AtomicUsize::new(0));
    let fed = Arc::new(AtomicUsize::new(0));
    {
        let (dumps, tx_now, fed) = (dumps.clone(), tx_now.clone(), fed.clone());
        set_block_dump(Some(Box::new(move |b: &BlockDump| {
            let thread = std::thread::current().name().unwrap_or("?").to_string();
            if !all && thread != "main" {
                return;
            }
            let mut d = dumps.lock().unwrap();
            let idx = d.meta.len();
            let key = format!("{}/{}", b.profile, b.carriers.len());
            d.carriers.entry(key.clone()).or_insert_with(|| {
                b.carriers.iter().map(|&k| k as f64 * SR as f64 / b.fft_size as f64).collect()
            });
            for i in 0..b.z.len() {
                let rec = [b.z[i].re, b.z[i].im, b.ideal[i].re, b.ideal[i].im, b.weights[i],
                           b.pos_car[i] as f64, idx as f64];
                for v in rec {
                    d.bin.write_all(&(v as f32).to_le_bytes()).unwrap();
                }
            }
            let mut bpc: Vec<usize> = b.carrier_bpc.clone();
            bpc.sort();
            bpc.dedup();
            d.meta.push(json!({
                "tx": tx_now.load(Ordering::SeqCst),
                "thread": thread,
                "fed_s": (fed.load(Ordering::SeqCst) as f64 / SR as f64 * 100.0).round() / 100.0,
                "carriers": key, "bpc": bpc, "start": b.start, "n_sym": b.n_sym,
                "n_points": b.z.len(), "snr_db": b.snr_db.map(|v| (v * 100.0).round() / 100.0),
                "h_db": b.channel.iter().map(|c| db(c.norm_sqr())).collect::<Vec<_>>(),
                "noise_db": b.pilot_noise.iter().map(|&v| db(v)).collect::<Vec<_>>(),
            }));
        })));
    }

    let mut rx = StreamReceiver::new(true, true, None);
    rx.set_wait(true); // file mode: deterministic, the receiver waits for its threads
    let mut transmissions: Vec<Value> = vec![];
    let mut blocks: Vec<Value> = vec![];
    let mut take = |rx: &mut StreamReceiver, fed_s: f64| {
        for e in rx.take_events() {
            match e {
                StreamEvent::Rx(Event::Block { block, ok, n, snr_db, .. }) => blocks.push(json!({
                    "tx": tx_now.load(Ordering::SeqCst), "block": block, "ok": ok, "n": n, "snr_db": snr_db,
                    "fed_s": (fed_s * 100.0).round() / 100.0})),
                StreamEvent::Done(d) => {
                    transmissions.push(match &d.result {
                        Some(r) => json!({"modem": r.modem, "ok": r.ok(),
                                          "at_s": (r.preamble_start_s * 10.0).round() / 10.0,
                                          "lost": r.codewords_failed, "total": r.codewords_total}),
                        None => json!({"modem": null, "ok": false, "reason": d.reason}),
                    });
                    tx_now.fetch_add(1, Ordering::SeqCst);
                }
                _ => {}
            }
        }
    };
    for piece in &pieces {
        fed.fetch_add(piece.len(), Ordering::SeqCst);
        rx.feed(piece);
        while rx.has_jobs() {
            while rx.running() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            rx.feed(&[]);
        }
        take(&mut rx, fed.load(Ordering::SeqCst) as f64 / SR as f64);
    }
    rx.flush();
    take(&mut rx, fed.load(Ordering::SeqCst) as f64 / SR as f64);
    drop(rx);
    set_block_dump(None);

    let mut d = dumps.lock().unwrap();
    d.bin.flush().map_err(|e| e.to_string())?;
    let json_path = out_dir.join(format!("{stem}.json"));
    let v = json!({"file": path.to_string_lossy(), "record": ["z_re", "z_im", "ideal_re", "ideal_im", "weight", "carrier", "dump"],
                   "carriers_hz": d.carriers, "transmissions": transmissions, "blocks": blocks, "dumps": d.meta});
    std::fs::write(&json_path, serde_json::to_string(&v).unwrap()).map_err(|e| e.to_string())?;
    println!("{}: {} transmissions, {} blocks dumped -> {}", path.display(), transmissions.len(), d.meta.len(),
             json_path.display());
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out_dir = root().join("out/constellation");
    let mut files = vec![];
    let mut all = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--all" {
            all = true;
            i += 1;
        } else if args[i] == "--out" && i + 1 < args.len() {
            out_dir = root().join(&args[i + 1]);
            i += 2;
        } else {
            files.push(root().join(&args[i]));
            i += 1;
        }
    }
    if files.is_empty() {
        eprintln!("usage: constellation REC.wav [REC2.wav ...] [--out DIR] [--all]");
        std::process::exit(2);
    }
    let mut failed = false;
    for f in &files {
        if let Err(e) = one(f, &out_dir, all) {
            eprintln!("{}: {e}", f.display());
            failed = true;
        }
    }
    std::process::exit(failed as i32);
}
