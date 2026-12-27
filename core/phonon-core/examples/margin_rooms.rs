//! The receiver's margin: does a change of the receiver cost sensitivity, and how many dB
//! (DESIGN E82, RULES 2)? The live recordings show whether a transmission completes; the
//! fountain code hides a loss of 0.5 dB from that, the codewords do not.
//!
//!   cargo run --release -p phonon-core --example margin -- quick ../out/regress/margin_NAME.json
//!   cargo run --release -p phonon-core --example margin -- db ../out/regress/db_NAME.json [MODEM ...]
//!   cargo run --release -p phonon-core --example margin -- compare A.json B.json
//!   cargo run --release -p phonon-core --example margin -- cal [PART OF A CASE'S NAME]
//!   cargo run --release -p phonon-core --example margin -- starts DB.json
//!
//! `quick` (~45 s, part of `verify`): codewords the FIRST pass decodes, for every OFDM modem in
//! plain noise, with a near and with a late echo (one modem per profile also at 1/30 of the
//! volume), and for single M-FSK blocks, each at an SNR where about 2/3 of them decode: there a
//! loss of 0.25-0.5 dB costs a quarter of them and more. The SNRs are margin_cal.json (next to
//! this file), made by `cal` on other noise than `quick` uses.
//!
//! `db` (~25 s a modem and channel; no modem named: all of them, ~50 min): the SNR where 10 % and 2 % of
//! the codewords are lost after the second pass, for the whole receiver: still, with an echo
//! and, for the modems with a Doppler pilot, on a phone moving +-5 cm at 1 Hz with one delay for all
//! paths ("moving") and in a hand in a room, where the paths move apart ("hand", DESIGN E87; the
//! others never decode there near their threshold). The SNR points lie on a fixed grid and the seeds
//! are fixed, so two runs differ by the receiver only and `compare` can pair them.
//!
//! `compare` works on two files of either kind and exits with 1 on a loss.
//!
//! Blind: `quick` sees nothing after the first pass, no header, no M-FSK detector or tracker, no
//! motion, no holes. There the recordings and the simulations (stream_regress) are the guard.
//! A change of the TRANSMITTER moves the signal itself: make a new baseline before and after.
//!
//! SNR: 3 kHz, average reference (channel.rs); 30 ppm of clock error everywhere.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use phonon_core::channel::{active_power, hand_in_a_room, Channel, ChannelParams, Rng, HAND_SWING_M};
use phonon_core::header::{Layout, MODEM_IDS};
use phonon_core::mfsk::{self, Block};
use phonon_core::packet::CODEC_WEBP;
use phonon_core::picture::LAYOUT_RAW;
use phonon_core::resample::read_sinc;
use phonon_core::rx::Event;
use phonon_core::rx_status::{has_pilot, need_db};
use phonon_core::segment::RxModem;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::tables::SINC_WIN;
use phonon_core::tx::{self, transmit_objects, TxParams};
use serde_json::{json, Map, Value};

const SR: usize = 48000;
const CLOCK_PPM: f64 = 30.0;
const RAW: Layout = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };

/// `f` of 0..n on all cores (PHONON_JOBS=N: on N), the results in order: they do not depend
/// on the number of threads, every piece of work has its own seeds.
fn on_all_cores<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let jobs = std::env::var("PHONON_JOBS").ok().and_then(|v| v.parse().ok()).filter(|&j: &usize| j > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let next = AtomicUsize::new(0);
    let out: Mutex<BTreeMap<usize, T>> = Mutex::new(BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.min(n) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n { break; }
                let r = f(i);
                out.lock().unwrap().insert(i, r);
            });
        }
    });
    out.into_inner().unwrap().into_values().collect()
}

fn ofdm_modems() -> Vec<&'static str> {
    MODEM_IDS.iter().flatten().copied()
        .filter(|m| matches!(RxModem::by_name(m), Some(RxModem::Ofdm(_))) && need_db(m, tx::default_fec(m)).is_some())
        .collect()
}

/// The modem's need_db mark (an SNR in its own band) as an SNR in 3 kHz.
fn mark_db(modem: &str) -> f64 {
    let band = match RxModem::by_name(modem) {
        Some(RxModem::Ofdm(o)) => o.carriers.len() as f64 * o.profile.spacing_hz(),
        _ => 3000.0,
    };
    need_db(modem, tx::default_fec(modem)).unwrap_or(10.0) + 10.0 * (band / 3000.0).log10()
}

/// Delay of an echo of 0.6 of the direct sound, inside every prefix.
const NEAR_ECHO_S: f64 = 0.0025;

/// A later echo, still inside the prefix of the modem's profile. Not a round part of a symbol:
/// an echo of exactly 20 or 40 ms puts whole symbols' pilots into a notch (audit a5).
fn late_echo_s(modem: &str) -> f64 {
    let profile = phonon_core::ofdm::split_name(modem).map_or(modem, |(p, _)| p);
    match profile { "narrow" => 0.0037, "ultra" => 0.0073, "ultra-room" => 0.0177, "room" | "air" => 0.0133, _ => 0.0087 }
}

fn with_echo(x: &[f64], delay_s: f64) -> Vec<f64> {
    let d = (delay_s * SR as f64) as usize;
    (0..x.len()).map(|i| x[i] + if i >= d { 0.6 * x[i - d] } else { 0.0 }).collect()
}

/// Every piece of `x` into the receiver, which waits for its own threads (as a file is read),
/// and every event to `take`.
fn listen(rx: &mut StreamReceiver, x: &[f64], mut take: impl FnMut(StreamEvent)) {
    rx.set_wait(true);
    for piece in x.chunks(SR / 5) {
        rx.feed(piece);
        while rx.has_jobs() {
            while rx.running() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            rx.feed(&[]);
        }
        rx.take_events().into_iter().for_each(&mut take);
    }
}

// ------------------------------------------------------------------ quick

/// Seconds of a quick case's transmission, and the codewords wanted of all its receptions.
const QUICK_S: f64 = 5.0;
const QUICK_CODEWORDS: usize = 24;
const MFSK_BLOCKS: u64 = 48;

/// "air-16qam echo", "sf6 long" ... : (modem, what the path does).
fn quick_cases() -> Vec<(String, &'static str)> {
    let mut v = vec![];
    for m in ofdm_modems() {
        for k in ["flat", "echo", "late"] { v.push((m.to_string(), k)); }
        if m.ends_with("-16qam") { v.push((m.to_string(), "quiet")); }
    }
    for sf in ["sf4", "sf6", "sf8"] {
        for k in ["long", "short"] { v.push((sf.to_string(), k)); }
    }
    v
}

/// Codewords (decoded in the first pass, sent) of one case at `snr` dB with noise no. `set`.
fn quick_case(modem: &str, kind: &str, snr: f64, set: u64) -> (usize, usize) {
    if let Some(sf) = modem.strip_prefix("sf") {
        return mfsk_blocks(sf.parse().unwrap(), if kind == "long" { Block::Long } else { Block::Short }, snr, set);
    }
    let p = TxParams::new(modem, None, None, None).unwrap();
    let mut n = 1000usize;
    for _ in 0..4 {
        let a = tx::airtime_objects(&[&vec![0u8; n]], &RAW, &p, 0, tx::MORE_FRACTION).unwrap();
        n = ((n as f64 * QUICK_S / a) as usize).clamp(64, 200_000);
    }
    let mut r = Rng::new(5 + set);
    let payload: Vec<u8> = (0..n).map(|_| r.next_u64() as u8).collect();
    let (mut dry, tl) = transmit_objects(&[&payload], &RAW, CODEC_WEBP, &p, 0, 0.0).unwrap();
    // it stops inside the last block: no end of the segment, so no second pass (minutes of CPU)
    if tl.len() > 1 {
        let last = &tl[tl.len() - 1];
        dry.truncate((last.start + last.end) / 2);
    }
    let mut x = vec![0.0; SR / 2];
    x.extend(match kind {
        "echo" => with_echo(&dry, NEAR_ECHO_S),
        "late" => with_echo(&dry, late_echo_s(modem)),
        "quiet" => dry.iter().map(|v| v / 30.0).collect(),
        _ => dry,
    });
    let power = active_power(&x);
    let (mut ok, mut all, mut run) = (0, 0, 0);
    // two receptions at least; more for a slow modem, whose few codewords would say nothing
    while run < 2 || (all < QUICK_CODEWORDS && run < 6) {
        let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power, clock_ppm: CLOCK_PPM,
                                             seed: 20 + run + 1000 * set, ..Default::default() }, &x);
        let mut rx = StreamReceiver::new(true, modem.starts_with("ultra"), None);
        listen(&mut rx, &y, |e| if let StreamEvent::Rx(Event::Block { ok: a, n, .. }) = e {
            ok += a;
            all += n;
        });
        run += 1;
    }
    (ok, all)
}

/// Single M-FSK blocks at a known place: (decoded, sent).
fn mfsk_blocks(sf: u32, b: Block, snr: f64, set: u64) -> (usize, usize) {
    let ok = (0..MFSK_BLOCKS).filter(|seed| {
        let mut r = Rng::new(900 + seed + 1000 * set);
        let msg: Vec<u8> = (0..b.message_bytes()).map(|_| r.next_u64() as u8).collect();
        let x = mfsk::modulate_block(&msg, sf, b).unwrap();
        let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: active_power(&x),
                                             seed: 100 + seed + 1000 * set, ..Default::default() }, &x);
        let l = 2.0 * mfsk::tones(sf) as f64;
        let powers = mfsk::block_powers(&mfsk::Baseband::all(&y), sf, b, |p| p * l, |_| 0.0);
        mfsk::decode_powers(&powers, sf, b).0.as_deref() == Some(msg.as_slice())
    }).count();
    (ok, MFSK_BLOCKS as usize)
}

fn cal_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/margin_cal.json")
}

fn quick(out: &str) {
    let t0 = Instant::now();
    let cal: Value = serde_json::from_str(&std::fs::read_to_string(cal_path()).expect("margin_cal.json: run `cal`")).unwrap();
    let cases = quick_cases();
    // PHONON_MARGIN_SHIFT=-0.5: every case at 0.5 dB less, what a receiver 0.5 dB worse would show
    let shift: f64 = std::env::var("PHONON_MARGIN_SHIFT").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let got = on_all_cores(cases.len(), |i| {
        let (m, k) = &cases[i];
        let snr = cal[format!("{m} {k}")].as_f64().unwrap_or_else(|| panic!("{m} {k} is not in margin_cal.json: run `cal`"));
        quick_case(m, k, snr + shift, 0)
    });
    let results: Map<String, Value> = cases.iter().zip(&got).map(|((m, k), r)| (format!("{m} {k}"), json!([r.0, r.1]))).collect();
    save(out, "quick", Value::Object(results));
    let (ok, all) = got.iter().fold((0, 0), |s, r| (s.0 + r.0, s.1 + r.1));
    println!("{} cases, {ok} of {all} codewords, {:.0} s -> {out}", cases.len(), t0.elapsed().as_secs_f64());
}

/// The SNR of every quick case, on a grid of 0.25 dB: where the share decoded is nearest to
/// 2/3, on noise sets 1 and 2 (`quick` uses set 0). A curve that is not monotone (room-4096qam
/// in an echo) gets the nearest of the points tried.
fn calibrate(part: &str) {
    let t0 = Instant::now();
    let cases: Vec<(String, &str)> = quick_cases().into_iter().filter(|(m, k)| format!("{m} {k}").contains(part)).collect();
    let snrs = on_all_cores(cases.len(), |i| {
        let (m, k) = &cases[i];
        let (low, high) = match m.as_str() {
            "sf4" => (-14.0, -4.0), "sf6" => (-19.0, -9.0), "sf8" => (-24.0, -14.0),
            _ => (mark_db(m) - 4.0, mark_db(m) + 28.0),
        };
        let mut seen: Vec<(i64, f64)> = vec![]; // (quarters of a dB, share)
        let (mut a, mut b) = ((4.0 * low) as i64, (4.0 * high) as i64);
        while b - a > 1 {
            let q = (a + b) / 2;
            let r: Vec<(usize, usize)> = [1, 2].iter().map(|&s| quick_case(m, k, q as f64 / 4.0, s)).collect();
            let share = (r[0].0 + r[1].0) as f64 / (r[0].1 + r[1].1).max(1) as f64;
            seen.push((q, share));
            if share < 2.0 / 3.0 { a = q } else { b = q }
        }
        *seen.iter().min_by(|x, y| (x.1 - 2.0 / 3.0).abs().total_cmp(&(y.1 - 2.0 / 3.0).abs())).unwrap()
    });
    let mut j: Map<String, Value> = std::fs::read_to_string(cal_path()).ok().map_or_else(Map::new, |s| serde_json::from_str(&s).unwrap());
    // (all anew: a case no longer in the table goes; the starts of `db` stay)
    j.retain(|k, _| !part.is_empty() || k.starts_with("db "));
    for ((m, k), (q, share)) in cases.iter().zip(&snrs) {
        if (share - 2.0 / 3.0).abs() > 0.25 {
            println!("{m} {k}: {:.0} % at the nearest point", 100.0 * share);
        }
        j.insert(format!("{m} {k}"), json!(*q as f64 / 4.0));
    }
    std::fs::write(cal_path(), serde_json::to_string_pretty(&j).unwrap() + "\n").unwrap();
    println!("{} cases, {:.0} s -> {}", cases.len(), t0.elapsed().as_secs_f64(), cal_path().display());
}

// ------------------------------------------------------------------ db

const SEEDS: usize = 8;
/// The grid of SNR points, dB.
const STEP: f64 = 0.3;
/// Codewords wanted at a point (all seeds together); a slow modem gets fewer, MAX_S long.
const DB_CODEWORDS: usize = 800;
const MIN_S: f64 = 4.0;
const MAX_S: f64 = 24.0;
/// The input level the recordings have (rms).
const LEVEL: f64 = 0.03;

/// A phone moving `metres` either way `hz` times a second: the sound's delay changes.
fn moving(x: &[f64], metres: f64, hz: f64) -> Vec<f64> {
    let n = x.len();
    let pos: Vec<f64> = (0..n).map(|i| {
        let shift = metres * (2.0 * std::f64::consts::PI * hz * i as f64 / SR as f64).sin();
        (i as f64 + shift / 343.0 * SR as f64).clamp(40.0, n as f64 - 40.0)
    }).collect();
    let mut y = vec![0.0; n];
    read_sinc(x, &pos, &SINC_WIN, &mut y);
    y
}

/// A transmission of `db` at LEVEL, silence around it, and its codewords.
struct Signal { x: Vec<f64>, sent: usize }

fn signal(modem: &str, seed: u64) -> Signal {
    let p = TxParams::new(modem, None, None, Some(0.0)).unwrap();
    let (block_s, is_mfsk) = (p.block_samples() as f64 / SR as f64, mfsk::is_mfsk(modem));
    let per_block = if is_mfsk { 1 } else { p.depth };
    let seconds = ((DB_CODEWORDS / SEEDS) as f64 / per_block as f64 * block_s).clamp(MIN_S, MAX_S);
    // (M-FSK has one codeword a block: six at least, however long they are)
    let blocks = ((seconds / block_s).ceil() as usize).max(if is_mfsk { 6 } else { 3 });
    let mut r = Rng::new(100_000 + seed);
    let bytes = (blocks * per_block * p.symbol_size()).saturating_sub(p.symbol_size() / 2);
    let payload: Vec<u8> = (0..bytes).map(|_| r.next_u64() as u8).collect();
    let (sig, tl) = transmit_objects(&[&payload], &RAW, CODEC_WEBP, &p, 0, 0.0).unwrap();
    // the SNR refers to the data blocks' mean power
    let (mut e, mut n) = (0.0, 0);
    for b in &tl {
        e += sig[b.start..b.end].iter().map(|v| v * v).sum::<f64>();
        n += b.end - b.start;
    }
    let gain = LEVEL / (e / n as f64).sqrt();
    let mut x = vec![0.0; SR];
    x.extend(sig.iter().map(|v| v * gain));
    x.extend(vec![0.0; 2 * SR]);
    Signal { x, sent: tl.len() * per_block }
}

/// The room of the path "hand" (channel::hand_in_a_room).
const HAND_SEED: u64 = 1;

/// NIGHT: a measured room (X_ROOMS/r1.f32 ...: 48 kHz, 10 ms before the strongest arrival), the listener swinging once a second.
/// Every 0.25 ms of the response comes from one of 16 directions at random, the direct sound (+-1 ms) from one.
fn in_room(x: &[f64], no: &str, swing: f64) -> Vec<f64> {
    use rustfft::{num_complex::Complex64 as C, FftPlanner};
    let raw = std::fs::read(format!("{}/r{no}.f32", std::env::var("X_ROOMS").unwrap())).unwrap();
    let h: Vec<f64> = raw.chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64).collect();
    let dirs = if swing > 0.0 { 16 } else { 1 };
    let mut r = Rng::new(7);
    let top = (0..h.len()).max_by(|&a, &b| h[a].abs().total_cmp(&h[b].abs())).unwrap();
    let side: Vec<usize> = (0..h.len() / 12 + 1).map(|_| (r.uniform() * dirs as f64) as usize % dirs).collect();
    let n = (x.len() + h.len() + 64).next_power_of_two();
    let mut p = FftPlanner::<f64>::new();
    let (f, b) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
    let mut spec: Vec<C> = x.iter().map(|&v| C::new(v, 0.0)).collect(); spec.resize(n, C::new(0.0, 0.0)); f.process(&mut spec);
    let mut out = vec![0.0; x.len()];
    for d in 0..dirs {
        let mut g = vec![C::new(0.0, 0.0); n];
        for (i, &v) in h.iter().enumerate() { if (if i.abs_diff(top) <= 48 { dirs / 4 } else { side[i / 12] }) == d { g[i] = C::new(v, 0.0); } }
        f.process(&mut g);
        for (a, s) in g.iter_mut().zip(&spec) { *a *= s / n as f64; }
        b.process(&mut g);
        let y: Vec<f64> = g[..x.len()].iter().map(|c| c.re).collect();
        let cos = if dirs == 1 { 0.0 } else { 2.0 * d as f64 / (dirs - 1) as f64 - 1.0 };
        if dirs == 1 { out = y; continue; }
        let pos: Vec<f64> = (0..x.len()).map(|i| i as f64 - swing * cos / 343.0 * SR as f64 * (std::f64::consts::TAU * i as f64 / SR as f64).sin()).collect();
        let mut z = vec![0.0; x.len()];
        read_sinc(&y, &pos, &SINC_WIN, &mut z);
        out.iter_mut().zip(&z).for_each(|(o, v)| *o += v);
    }
    let e = |v: &[f64]| v.iter().map(|a| a * a).sum::<f64>();
    let g = (e(x) / e(&out)).sqrt();
    out.iter().map(|v| v * g).collect()
}

thread_local! { static FADE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
/// NIGHT: short wave (Watterson): two paths `delay` s apart, each fading on its own (complex Gaussian, a Gaussian spectrum `spread` Hz
/// wide, 2 sigma). Another fading for every signal.
fn fading(x: &[f64], delay: f64, spread: f64) -> Vec<f64> {
    use rustfft::{num_complex::Complex64 as C, FftPlanner};
    let n = x.len().next_power_of_two() * 2;
    let mut p = FftPlanner::<f64>::new();
    let (f, b) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
    let mut a: Vec<C> = x.iter().map(|&v| C::new(v, 0.0)).collect(); a.resize(n, C::new(0.0, 0.0)); f.process(&mut a);
    for (i, c) in a.iter_mut().enumerate() { *c *= if i == 0 || i >= n / 2 { 0.0 } else { 2.0 / n as f64 }; }
    b.process(&mut a);
    // the same fading in time for every modem and pattern with this seed: a sum of 48 turning vectors, 100 values a second
    let mut r = Rng::new(77 + FADE.with(|s| s.get()));
    let mut gain = || -> Vec<C> {
        let w: Vec<(f64, f64)> = (0..48).map(|_| (std::f64::consts::TAU * r.normal() * spread / 2.0, std::f64::consts::TAU * r.uniform())).collect();
        let g: Vec<C> = (0..x.len() / 480 + 2).map(|i| w.iter().map(|&(o, p)| C::from_polar(1.0 / 96f64.sqrt(), p + o * i as f64 / 100.0)).sum()).collect();
        (0..x.len()).map(|i| { let q = i as f64 / 480.0; let k = q as usize; g[k] * (1.0 - q.fract()) + g[k + 1] * q.fract() }).collect()
    };
    let (g1, g2) = (gain(), gain()); let d = (delay * SR as f64) as usize;
    let out: Vec<f64> = (0..x.len()).map(|i| (g1[i] * a[i] + if i >= d { g2[i] * a[i - d] } else { C::new(0.0, 0.0) }).re).collect();
    let s = 1.0;
    out.iter().map(|v| v * s).collect()
}

/// What the path does to it.
fn on_path(x: &[f64], kind: &str) -> Vec<f64> {
    if let Some(k) = kind.strip_prefix("hf") { let (d, f) = if k == "poor" { (2e-3, 1.0) } else { (1e-3, 0.5) }; return fading(x, d, f); }
    if let Some(k) = kind.strip_prefix('r') { return in_room(x, &k[..1], match &k[1..] { "hand" => HAND_SWING_M, "swing" => 0.05, _ => 0.0 }); }
    match kind {
        "echo" => with_echo(x, NEAR_ECHO_S),
        "moving" => moving(x, 0.05, 1.0),
        "hand" => hand_in_a_room(x, HAND_SWING_M, HAND_SEED),
        _ => x.to_vec(),
    }
}

/// Through the noise and the whole receiver: codewords [sent, lost in the first pass, lost
/// after the second]. A block or a segment never found counts as lost.
fn db_case(s: &Signal, kind: &str, snr: f64, seed: u64) -> [usize; 3] {
    let power = LEVEL * LEVEL * if kind == "echo" { 1.0 + 0.6 * 0.6 } else { 1.0 };
    let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: power, clock_ppm: CLOCK_PPM,
                                         seed: 300_000 + seed, ..Default::default() }, &s.x);
    let mut rx = StreamReceiver::new(true, true, None);
    // block -> (decoded in the first pass, codewords, failed for good)
    let mut blocks: BTreeMap<usize, (usize, usize, usize)> = BTreeMap::new();
    let mut take = |e: StreamEvent| match e {
        StreamEvent::Rx(Event::Block { block, ok, n, .. }) => { blocks.entry(block as usize).or_insert((ok, n, 0)); }
        StreamEvent::Rx(Event::CodewordFailed { block, .. }) => {
            if let Some(b) = blocks.get_mut(&(block as usize)) { b.2 += 1; }
        }
        _ => {}
    };
    listen(&mut rx, &y, &mut take);
    rx.flush();
    rx.take_events().into_iter().for_each(&mut take);
    let sent = s.sent;
    let first: usize = blocks.values().map(|b| b.0).sum();
    let last: usize = blocks.values().map(|b| b.1.saturating_sub(b.2)).sum();
    [sent, sent.saturating_sub(first), sent.saturating_sub(last)]
}

/// SNR in steps of the grid -> per seed [sent, lost 1, lost 2].
type Curve = BTreeMap<i64, Vec<[usize; 3]>>;

/// The share lost at a point (`which` 1: first pass, 2: after the second), of these seeds.
fn share(rows: &[[usize; 3]], which: usize, seeds: &[usize]) -> f64 {
    let sum = |i: usize| seeds.iter().map(|&s| rows[s][i]).sum::<usize>() as f64;
    // (a quarter of a codeword where none is lost: its logarithm is wanted)
    sum(which).max(0.25) / sum(0).max(1.0)
}

/// The SNR where the share lost falls to `level`, between two points of the curve.
fn threshold(c: &Curve, which: usize, level: f64, seeds: &[usize]) -> Option<f64> {
    let mut above: Option<(i64, f64)> = None;
    for (&q, rows) in c.iter().rev() {
        let y = share(rows, which, seeds);
        if y >= level {
            let (q1, y1) = above?;
            return Some(STEP * (q as f64 + (q1 - q) as f64 * (y.ln() - level.ln()) / (y.ln() - y1.ln()).max(1e-9)));
        }
        above = Some((q, y));
    }
    None
}

/// NIGHT: X_PATHS = still,echo,r1,r2hand,...
fn paths() -> Vec<&'static str> {
    std::env::var("X_PATHS").unwrap().split(',').map(|s| &*Box::leak(s.to_string().into_boxed_str())).collect()
}

fn db(out: &str, wanted: &[String]) {
    let t0 = Instant::now();
    let all: Vec<String> = if wanted.is_empty() {
        ofdm_modems().into_iter().chain(["fsk4", "fsk16", "fsk64", "fsk256"]).map(|m| m.to_string()).collect()
    } else {
        wanted.to_vec()
    };
    if let Some(m) = all.iter().find(|m| TxParams::new(m, None, None, None).is_none()) {
        eprintln!("no modem {m:?}");
        std::process::exit(2);
    }
    let cases: Vec<(String, &str)> = all.iter().flat_map(|m| paths().into_iter().map(|k| (m.clone(), k))).collect();
    let mut curves: Vec<Curve> = vec![Curve::new(); cases.len()];
    // where to start: the last known threshold (`starts`), else a guess from the marks. It saves
    // time only: the points lie on the grid wherever the search begins
    let cal: Value = std::fs::read_to_string(cal_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let start = |m: &str, k: &str| cal[format!("db {m} {k}")].as_f64().unwrap_or_else(|| match m {
        "fsk4" => -2.0, "fsk16" => -6.0, "fsk64" => -11.0, "fsk256" => -16.0,
        // (the whole receiver needs ~1.5 dB less than a first block on its own)
        _ => cal[format!("{m} {}", if k == "echo" { k } else { "flat" })].as_f64().unwrap_or_else(|| mark_db(m)) - 1.5,
    });
    let first: Vec<i64> = cases.iter().map(|(m, k)| (start(m, k) / STEP).round() as i64).collect();
    let seeds: Vec<usize> = (0..SEEDS).collect();
    // every round asks for the points each curve still needs, all of them on all cores: up
    // until under 2 % is lost, down until over 10 % is
    loop {
        let mut points: Vec<(usize, i64)> = vec![];
        for (i, c) in curves.iter().enumerate() {
            let (Some((&low, a)), Some((&high, b))) = (c.first_key_value(), c.last_key_value()) else {
                points.extend([(i, first[i] - 1), (i, first[i]), (i, first[i] + 1)]);
                continue;
            };
            if share(a, 2, &seeds) < 0.1 { points.push((i, low - 1)); }
            // (18 dB above the start and still losing: this path is not for this modem)
            // (>=: `threshold` needs a point UNDER 2 %; at exactly 16 of 800 lost it said "LOST")
            if share(b, 2, &seeds) >= 0.02 && high - first[i] < (18.0 / STEP) as i64 {
                // far from it: two points at once, and wide steps while everything is lost
                let wide = match share(b, 2, &seeds) { y if y > 0.9 => 5, y if y > 0.3 => 3, _ => 1 };
                points.extend([(i, high + wide), (i, high + wide + 1)]);
            }
            // a gap a wide step left where the thresholds are
            for ((&q1, y1), (&q2, y2)) in c.iter().zip(c.iter().skip(1)) {
                if q2 - q1 > 1 && share(y1, 2, &seeds) >= 0.02 && share(y2, 2, &seeds) < 0.1 {
                    points.push((i, (q1 + q2) / 2));
                }
            }
        }
        if points.is_empty() { break; }
        // one job: a case and a seed at all its points, so that the signal (a third of the time)
        // is made and led through the path once
        let mut by_case: BTreeMap<usize, Vec<i64>> = BTreeMap::new();
        for &(i, q) in &points { by_case.entry(i).or_default().push(q); }
        let by_case: Vec<(usize, Vec<i64>)> = by_case.into_iter().collect();
        let got = on_all_cores(by_case.len() * SEEDS, |j| {
            let ((i, qs), seed) = (&by_case[j / SEEDS], (j % SEEDS) as u64);
            let (modem, kind) = &cases[*i];
            let mut s = signal(modem, seed);
            FADE.with(|f| f.set(seed));
            s.x = on_path(&s.x, kind);
            qs.iter().map(|&q| db_case(&s, kind, q as f64 * STEP, seed)).collect::<Vec<_>>()
        });
        for (k, (i, qs)) in by_case.iter().enumerate() {
            for (n, &q) in qs.iter().enumerate() {
                curves[*i].insert(q, (0..SEEDS).map(|seed| got[k * SEEDS + seed][n]).collect());
            }
        }
        println!("{:>5.0} s  {} points", t0.elapsed().as_secs_f64(), points.len());
    }
    let mut j = Map::new();
    println!("{:<26} {:>9} {:>9} {:>14}   (dB in 3 kHz; codewords lost)", "", "10 %", "2 %", "first pass 10 %");
    let show = |v: Option<f64>| v.map_or("none".to_string(), |v| format!("{v:.2}"));
    for ((m, k), c) in cases.iter().zip(&curves) {
        let t = |which, level| threshold(c, which, level, &seeds);
        println!("{:<26} {:>9} {:>9} {:>14}", format!("{m} {k}"), show(t(2, 0.1)), show(t(2, 0.02)), show(t(1, 0.1)));
        j.insert(format!("{m} {k}"), json!(c.iter().map(|(q, r)| (q.to_string(), json!(r))).collect::<Map<_, _>>()));
    }
    save(out, "db", Value::Object(j));
    println!("{} cases, {:.0} s -> {out}", cases.len(), t0.elapsed().as_secs_f64());
}

/// The thresholds of a `db` file into margin_cal.json, where the next `db` starts looking.
fn starts(path: &str) {
    let j = load(path);
    let mut cal: Map<String, Value> = serde_json::from_str(&std::fs::read_to_string(cal_path()).unwrap()).unwrap();
    let all: Vec<usize> = (0..SEEDS).collect();
    for (name, v) in j["results"].as_object().unwrap() {
        match threshold(&curve(v), 2, 0.1, &all) {
            // (the first grid point above it: with its two neighbours it holds 10 % and mostly 2 %)
            Some(t) => { cal.insert(format!("db {name}"), json!((100.0 * STEP * (t / STEP).ceil()).round() / 100.0)); }
            None => println!("{name}: no threshold"),
        }
    }
    std::fs::write(cal_path(), serde_json::to_string_pretty(&cal).unwrap() + "\n").unwrap();
}

// ------------------------------------------------------------------ files, compare

fn curve(v: &Value) -> Curve {
    v.as_object().unwrap().iter().map(|(q, r)| (q.parse().unwrap(), serde_json::from_value(r.clone()).unwrap())).collect()
}

fn save(out: &str, kind: &str, results: Value) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let git = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(&root).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let j = json!({"kind": kind, "commit": git(&["rev-parse", "--short", "HEAD"]),
                   "core_changed": !git(&["status", "--porcelain", "core"]).is_empty(), "results": results});
    std::fs::write(out, serde_json::to_string(&j).unwrap()).unwrap();
}

fn load(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// False: B lost something.
fn compare(a: &str, b: &str) -> bool {
    let (ja, jb) = (load(a), load(b));
    println!("A {a} {}  ->  B {b} {}", ja["commit"], jb["commit"]);
    assert_eq!(ja["kind"], jb["kind"], "one is of `quick`, the other of `db`");
    let (ra, rb) = (ja["results"].as_object().unwrap(), jb["results"].as_object().unwrap());
    let bad = if ja["kind"] == "db" { compare_db(ra, rb) } else { compare_quick(ra, rb) };
    println!("verdict: {}", if bad.is_empty() { "OK, no loss seen".to_string() } else { format!("FAIL: {}", bad.join("; ")) });
    bad.is_empty()
}

/// One modem may lose this share of its codewords, all together that (a change of 0.02 dB
/// moves the sum by up to 3 % and no modem by a quarter; 0.5 dB in one modem moves it by more).
const MODEM_LIMIT: f64 = 0.25;
const SUM_LIMIT: f64 = 0.08;

fn compare_quick(ra: &Map<String, Value>, rb: &Map<String, Value>) -> Vec<String> {
    // per modem, and "ALL OFDM" / "ALL M-FSK": codewords decoded in A and B; cases worse, better
    let mut sums: BTreeMap<String, [u64; 4]> = BTreeMap::new();
    for (name, va) in ra {
        let Some(vb) = rb.get(name) else { println!("{name}: only in A"); continue };
        if va[1] != vb[1] {
            println!("{name}: {} codewords heard in A, {} in B (a header lost, or another transmitter)", va[1], vb[1]);
        }
        let (x, y) = (va[0].as_u64().unwrap_or(0), vb[0].as_u64().unwrap_or(0));
        let modem = name.split(' ').next().unwrap();
        for k in [modem, if modem.starts_with("sf") { "ALL M-FSK" } else { "ALL OFDM" }] {
            let s = sums.entry(k.to_string()).or_default();
            s[0] += x;
            s[1] += y;
            s[2] += (y < x) as u64;
            s[3] += (y > x) as u64;
        }
    }
    let mut bad = vec![];
    for (k, [x, y, worse, better]) in &sums {
        let change = *y as f64 / (*x).max(1) as f64 - 1.0;
        let all = k.starts_with("ALL");
        if x != y || all {
            println!("  {k:<18} {x:>5} -> {y:>5} codewords ({:+.1} %), cases worse {worse}, better {better}", 100.0 * change);
        }
        if change < -(if all { SUM_LIMIT } else { MODEM_LIMIT }) {
            bad.push(format!("{k} {:+.0} %", 100.0 * change));
        }
    }
    bad
}

/// A threshold may move by this much, dB, and no more; beyond it, it is a loss when it is
/// one for most choices of the seeds too.
const DB_LIMIT: f64 = 0.02;

fn compare_db(ra: &Map<String, Value>, rb: &Map<String, Value>) -> Vec<String> {
    let mut bad = vec![];
    println!("{:<26} {:>28} {:>28}   (dB in 3 kHz: A -> B, gain, its 68 % range over the seeds)", "", "10 % lost", "2 % lost");
    for (name, va) in ra {
        let Some(vb) = rb.get(name) else { continue };
        let (ca, cb) = (curve(va), curve(vb));
        let all: Vec<usize> = (0..SEEDS).collect();
        let mut line = format!("{name:<26}");
        for (level, words) in [(0.1, "10 %"), (0.02, "2 %")] {
            let (x, y) = (threshold(&ca, 2, level, &all), threshold(&cb, 2, level, &all));
            let (Some(x), Some(y)) = (x, y) else {
                if x.is_some() { bad.push(format!("{name}: {words} is not reached any more")); }
                line += &format!(" {:>28}", if x.is_none() && y.is_none() { "none" } else if x.is_none() { "none -> reached" } else { "LOST" });
                continue;
            };
            // the same resampled seeds for both: the noise they share falls out
            let mut r = Rng::new(1);
            let mut gains: Vec<f64> = (0..400).filter_map(|_| {
                let s: Vec<usize> = all.iter().map(|_| (r.next_u64() % SEEDS as u64) as usize).collect();
                Some(threshold(&ca, 2, level, &s)? - threshold(&cb, 2, level, &s)?)
            }).collect();
            gains.sort_by(f64::total_cmp);
            let at = |p: f64| gains.get((p * gains.len() as f64) as usize).copied().unwrap_or(0.0);
            line += &format!(" {x:>6.2} {y:>6.2} {:+.2} ({:+.2} {:+.2})", x - y, at(0.16), at(0.84));
            if x - y < -DB_LIMIT && at(0.84) < 0.0 {
                bad.push(format!("{name} {:+.2} dB at {words}", x - y));
            }
        }
        println!("{line}");
    }
    bad
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("quick") if args.len() == 2 => quick(&args[1]),
        // NIGHT: points MODEM PATH SNR,SNR SEEDS: the share of codewords lost at fixed SNRs
        // slow MODEM PATH SNRS SEEDS: the front end and the slow OFDM's detector alone (X_TONE=0: no Doppler removal)
        Some("slow") => {
            let snrs: Vec<f64> = args[3].split(',').map(|v| v.parse().unwrap()).collect();
            let (modem, kind): (&str, &str) = (&args[1], &args[2]);
            let ultra = modem.starts_with("ultra");
            let r = on_all_cores(args[4].parse().unwrap(), |i| {
                let mut s = signal(modem, i as u64);
                FADE.with(|f| f.set(i as u64));
                s.x = on_path(&s.x, kind);
                snrs.iter().map(|&q| {
                    let y = Channel::run(ChannelParams { snr_db: Some(q), signal_power: LEVEL * LEVEL, clock_ppm: CLOCK_PPM, seed: 300_000 + i as u64, ..Default::default() }, &s.x);
                    let mut front = phonon_core::ultra::Downconverter::new();
                    let mut d = phonon_core::slow::Detector::new(ultra);
                    let mut found = vec![];
                    for c in y.chunks(SR / 5) { found.extend(if ultra { let z = front.process(c); d.feed(&z) } else { d.feed(c) }); }
                    if ultra { let z = front.flush(); found.extend(d.feed(&z)); }
                    found.extend(d.flush());
                    let got: Vec<usize> = found.iter().map(|f| u16::from_be_bytes([f.message[0], f.message[1]]) as usize).collect();
                    (s.sent, (0..s.sent).filter(|b| !got.contains(b)).collect::<Vec<_>>(), found.iter().map(|f| f.score).collect::<Vec<_>>())
                }).collect::<Vec<_>>()
            });
            for (k, q) in snrs.iter().enumerate() {
                let (n, l) = r.iter().fold((0, 0), |a, v| (a.0 + v[k].0, a.1 + v[k].1.len()));
                let mut low: Vec<f64> = r.iter().flat_map(|v| v[k].2.clone()).collect();
                low.sort_by(f64::total_cmp);
                low.truncate(6);
                println!("{modem} {kind} {q} dB: scores from {low:.1?}; lost {l} of {n} = {:.1} %  {:?}", 100.0 * l as f64 / n as f64, r.iter().take(6).map(|v| v[k].1.clone()).collect::<Vec<_>>());
            }
        }
        Some("points") => {
            let snrs: Vec<f64> = args[3].split(',').map(|v| v.parse().unwrap()).collect();
            let kind: &str = &args[2];
            let r = on_all_cores(args[4].parse().unwrap(), |i| {
                let mut s = signal(&args[1], i as u64);
                FADE.with(|f| f.set(i as u64));
                s.x = on_path(&s.x, kind);
                snrs.iter().map(|&q| db_case(&s, kind, q, i as u64)).collect::<Vec<_>>()
            });
            print!("{} {kind}:", args[1]);
            for (k, q) in snrs.iter().enumerate() {
                let (n, l): (usize, usize) = r.iter().fold((0, 0), |a, v| (a.0 + v[k][0], a.1 + v[k][2]));
                print!("  {q} dB {:.1} %", 100.0 * l as f64 / n as f64);
            }
            println!();
        }
        Some("db") if args.len() >= 2 => db(&args[1], &args[2..]),
        Some("cal") => calibrate(args.get(1).map_or("", |s| s.as_str())),
        Some("starts") if args.len() == 2 => starts(&args[1]),
        Some("compare") if args.len() == 3 => {
            if !compare(&args[1], &args[2]) {
                std::process::exit(1);
            }
        }
        _ => eprintln!("usage: margin quick OUT.json | db OUT.json [MODEM ...] | compare A.json B.json | cal [PART] | starts DB.json"),
    }
}
