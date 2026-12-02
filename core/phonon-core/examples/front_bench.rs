//! The receiver's per-audio work on one core (stability plan B3a): the two front ends
//! (audible band: pilot tracker + dewarper; ultra band: shift down) and the idle
//! preamble search as the stream receiver runs it (every HOP_S over the last preamble
//! length + HOP_S). Prints milliseconds of work per second of audio.
//!
//!     cargo run --release -p phonon-core --example front_bench -- out/live/phone/REC.wav [SECONDS]
//!
//! (the path from the repository root; default 120 s from the start of the recording)

use std::time::Instant;

use phonon_core::doppler::{Dewarper, PilotTracker};
use phonon_core::signals::{AIR_PILOT_HZ, ULTRA_PILOT_HZ};
use phonon_core::stream::HOP_S;
use phonon_core::sync::{find_all_preambles, preamble_seconds, DETECT_THRESHOLD};
use phonon_core::ultra::Downconverter;
use phonon_core::wav;

const SR: f64 = 48000.0;
const PIECE: usize = 4800; // 100 ms, as the apps feed

fn per_s(t: Instant, audio_s: f64) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0 / audio_s
}

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = std::env::args().nth(1).expect("a WAV path");
    let seconds: f64 = std::env::args().nth(2).and_then(|a| a.parse().ok()).unwrap_or(120.0);
    let bytes = std::fs::read(root.join(&path)).expect("read the WAV");
    let (x, rate) = wav::read(&bytes).expect("a WAV");
    let x = if rate == 48000 { x } else { wav::resample(&x, rate, 48000) };
    let x = &x[..x.len().min((seconds * SR) as usize)];
    let audio_s = x.len() as f64 / SR;
    println!("{path}: {audio_s:.1} s of audio, fed in {PIECE}-sample pieces; ms of work per s of audio");

    let t = Instant::now();
    let mut tr = PilotTracker::new(AIR_PILOT_HZ, false);
    x.chunks(PIECE).for_each(|c| tr.process(c));
    println!("  audible pilot tracker          {:8.2}", per_s(t, audio_s));
    let t = Instant::now();
    let mut dw = Dewarper::new(AIR_PILOT_HZ);
    let audible: Vec<f64> = x.chunks(PIECE).flat_map(|c| dw.process(c)).collect();
    println!("  audible dewarper (incl. tracker){:7.2}", per_s(t, audio_s));

    let t = Instant::now();
    let mut tr = PilotTracker::new(ULTRA_PILOT_HZ, true);
    x.chunks(PIECE).for_each(|c| tr.process(c));
    println!("  ultra pilot tracker            {:8.2}", per_s(t, audio_s));
    let t = Instant::now();
    let mut dc = Downconverter::new();
    let ultra: Vec<f64> = x.chunks(PIECE).flat_map(|c| dc.process(c)).collect();
    println!("  ultra downconverter (incl. tracker){:4.2}", per_s(t, audio_s));

    // the idle search: every HOP_S, the audio from the last searched point (end minus
    // one preamble) to the end
    let pre = (preamble_seconds() * SR).round() as usize;
    let hop = (HOP_S * SR) as usize;
    for (name, band) in [("audible", &audible), ("ultra", &ultra)] {
        let t = Instant::now();
        let mut calls = 0;
        let mut found = 0;
        let mut end = hop;
        while end <= band.len() {
            let lo = end.saturating_sub(pre + hop);
            found += find_all_preambles(&band[lo..end], DETECT_THRESHOLD).len();
            calls += 1;
            end += hop;
        }
        let idle = per_s(t, audio_s);
        let t = Instant::now();
        let once = find_all_preambles(band, DETECT_THRESHOLD).len();
        println!("  {name:7} idle search  {idle:8.2}  ({calls} calls of {:.2} s, {found} hits)   one pass over all: {:6.2} ({once} hits)",
                 (pre + hop) as f64 / SR, per_s(t, audio_s));
    }
    println!("  (preamble {:.2} s, hop {HOP_S} s)", pre as f64 / SR);
}
