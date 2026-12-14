//! How many strips codec 3 should use by default (DESIGN E49, DECISIONS E9): the same
//! pictures as 1 / 4 / 8 strips at EQUAL bytes (the quality of 4 and 8 strips searched to
//! the bytes of 1 strip at quality 60, so the airtime is the same), each sent through the
//! same simulated channel (the same seed for every strip count: paired), received by the
//! batch receiver, and the picture shown measured: PSNR against the original, rows not
//! exact mid-grey (what the apps show).
//!
//! Channels: narrow-16qam (radio) and air-16qam (acoustic), SNR at the modem's need -1, 0,
//! +1 dB (in its own band, as stream_regress sim), clean / bursts / fades, 30 ppm clock.
//!
//! Run (core/; ~15 min on 16 threads for 5 pictures 640x480):
//! `cargo run --release -p phonon-core --example av1_strips -- PIC.png [PIC.png ...]`
//! Prints one line per case group: mean PSNR shown, pictures complete, rows shown, per N.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use phonon_core::av1_picture as ap;
use phonon_core::channel::{active_power, Channel, ChannelParams};
use phonon_core::header::Layout;
use phonon_core::packet::CODEC_AV1;
use phonon_core::picture::LAYOUT_STREAM;
use phonon_core::receiver;
use phonon_core::rx_status::need_db;
use phonon_core::segment::RxModem;
use phonon_core::tx::{self, TxParams};
use phonon_core::tx_stream::TxStream;

const STRIPS: [usize; 3] = [1, 4, 8];
const MODEMS: [&str; 2] = ["narrow-16qam", "air-16qam"];
const SNR_OFFSETS: [f64; 3] = [-1.0, 0.0, 1.0];
const DROPS: [(&str, Option<(f64, f64)>); 3] = [("clean", None), ("bursts", Some((1.0, 0.02))), ("fades", Some((1.0 / 45.0, 1.5)))];
const SEEDS: u64 = 3;

fn load(p: &str) -> (Vec<u8>, usize, usize) {
    let mut r = png::Decoder::new(std::fs::File::open(p).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    let (w, h) = (i.width as usize, i.height as usize);
    let ch = buf.len() / (w * h);
    ((0..w * h).flat_map(|k| [buf[k * ch], buf[k * ch + 1], buf[k * ch + 2]]).collect(), w, h)
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let m = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    10.0 * (255.0f64.powi(2) / m.max(1e-9)).log10()
}

/// The stream with n strips closest to `target` bytes without going over (quality searched).
fn at_bytes(rgb: &[u8], w: usize, h: usize, n: usize, target: usize) -> Vec<u8> {
    let (mut lo, mut hi) = (1.0f32, 100.0f32);
    let mut best = ap::encode(rgb, w, h, lo, n, 1).unwrap();
    for _ in 0..8 {
        let q = (lo + hi) / 2.0;
        let s = ap::encode(rgb, w, h, q, n, 1).unwrap();
        if s.len() <= target { best = s; lo = q } else { hi = q }
    }
    best
}

/// The picture shown after a reception: what the receiver kept, assembled as the API does
/// (an object not heard: a gap as long as the longest heard).
fn shown(r: &receiver::ReceiveResult, n_obj: usize, w: usize, h: usize, n: usize) -> ap::Picture {
    let gap = r.objects.values().flatten().map(|o| o.len()).chain(r.partial.values().map(|p| p.1 as usize)).max().unwrap_or(0);
    let (mut s, mut k) = (Vec::new(), Vec::new());
    for o in 0..n_obj {
        if let Some(Some(d)) = r.objects.get(&o) {
            s.extend_from_slice(d);
            k.resize(s.len(), true);
        } else if let (Some((d, _)), Some(m)) = (r.partial.get(&o), r.partial_known.get(&o)) {
            s.extend_from_slice(d);
            k.extend_from_slice(m);
        } else {
            s.resize(s.len() + gap, 0);
            k.resize(s.len(), false);
        }
    }
    ap::Assembler::new(w, h, n).unwrap().update(&s, &k)
}

struct Job {
    pic: usize,
    modem: &'static str,
    off: f64,
    drop: usize,
    seed: u64,
}

fn main() {
    let pics: Vec<(Vec<u8>, usize, usize)> = std::env::args().skip(1).map(|p| load(&p)).collect();
    assert!(!pics.is_empty(), "give PNG pictures");
    // the streams: [picture][strip count]
    let streams: Vec<Vec<Vec<u8>>> = pics.iter().map(|(rgb, w, h)| {
        let one = ap::encode(rgb, *w, *h, 60.0, 1, 1).unwrap();
        let t = one.len();
        STRIPS.iter().map(|&n| if n == 1 { one.clone() } else { at_bytes(rgb, *w, *h, n, t) }).collect()
    }).collect();
    for (i, s) in streams.iter().enumerate() {
        let (rgb, w, h) = &pics[i];
        let line: Vec<String> = s.iter().zip(STRIPS).map(|(st, n)| {
            let p = ap::decode(st, *w, *h, n).unwrap();
            format!("N={n}: {} B {:.2} dB", st.len(), psnr(&p.rgb, rgb))
        }).collect();
        println!("picture {i}: {}", line.join(", "));
    }
    let mut jobs = Vec::new();
    for pic in 0..pics.len() {
        for modem in MODEMS {
            for off in SNR_OFFSETS {
                for drop in 0..DROPS.len() {
                    for seed in 1..=SEEDS {
                        jobs.push(Job { pic, modem, off, drop, seed });
                    }
                }
            }
        }
    }
    // (modem, drop, off, N) -> (sum of PSNR, complete, rows shown, count)
    let results: Mutex<BTreeMap<(&str, usize, i64, usize), (f64, usize, f64, usize)>> = Mutex::new(BTreeMap::new());
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    println!("{} channels x {} strip counts on {threads} threads", jobs.len(), STRIPS.len());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(j) = jobs.get(i) else { break };
                let (rgb, w, h) = &pics[j.pic];
                let p = TxParams::new(j.modem, None, None, None).unwrap();
                let need = need_db(j.modem, tx::default_fec(j.modem)).unwrap_or(10.0);
                let bw = match RxModem::by_name(j.modem) {
                    Some(RxModem::Ofdm(o)) => o.carriers.len() as f64 * o.profile.spacing_hz(),
                    _ => 3000.0,
                };
                let snr = need + 10.0 * (bw / 3000.0).log10() + j.off;
                for (si, &n) in STRIPS.iter().enumerate() {
                    let stream = &streams[j.pic][si];
                    let objects = phonon_core::filedata::split(stream, p.symbol_size()).unwrap();
                    let l = Layout { mode: LAYOUT_STREAM, width: *w as u16, height: *h as u16, cols: objects.len() as u8,
                                     rows: n as u8 };
                    let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
                    let (sig, _) = TxStream::new(&refs, &l, CODEC_AV1, &p, 0, tx::MORE_FRACTION).unwrap().collect().unwrap();
                    let mut x = vec![0.0; 48000];
                    x.extend_from_slice(&sig);
                    x.extend(vec![0.0; 48000]);
                    // the same channel for every strip count (seed by case, not by N)
                    let seed = j.seed * 1000 + j.pic as u64 * 100 + (j.off * 10.0 + 50.0) as u64 + j.drop as u64 * 7;
                    let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: active_power(&sig),
                                                         dropouts: DROPS[j.drop].1, clock_ppm: 30.0, clock_wander: None,
                                                         seed }, &x);
                    let (ps, ok, rows) = match receiver::receive(&y, false, None).result {
                        Ok(r) => {
                            let pic = shown(&r, objects.len(), *w, *h, n);
                            let rows = pic.exact.iter().filter(|&&e| e).count() as f64 / *h as f64;
                            (psnr(&pic.rgb, rgb), pic.complete(), rows)
                        }
                        _ => (psnr(&vec![128; rgb.len()], rgb), false, 0.0),
                    };
                    let mut res = results.lock().unwrap();
                    let e = res.entry((j.modem, j.drop, (j.off * 10.0) as i64, n)).or_insert((0.0, 0, 0.0, 0));
                    e.0 += ps;
                    e.1 += usize::from(ok);
                    e.2 += rows;
                    e.3 += 1;
                }
            });
        }
    });
    println!("modem         channel  snr   | N=1: PSNR shown, complete, rows | N=4 | N=8");
    let res = results.into_inner().unwrap();
    let mut keys: Vec<_> = res.keys().map(|k| (k.0, k.1, k.2)).collect();
    keys.dedup();
    let mut total: BTreeMap<usize, (f64, usize, f64, usize)> = BTreeMap::new();
    for (m, d, o) in keys {
        let cells: Vec<String> = STRIPS.iter().map(|&n| {
            let (s, ok, rows, c) = res[&(m, d, o, n)];
            let t = total.entry(n).or_insert((0.0, 0, 0.0, 0));
            *t = (t.0 + s, t.1 + ok, t.2 + rows, t.3 + c);
            format!("{:6.2} dB {:2}/{:2} {:3.0} %", s / c as f64, ok, c, rows / c as f64 * 100.0)
        }).collect();
        println!("{m:13} {:7} {:+.0}    | {}", DROPS[d].0, o as f64 / 10.0, cells.join(" | "));
    }
    let cells: Vec<String> = total.iter().map(|(n, (s, ok, rows, c))|
        format!("N={n}: {:.2} dB, {ok}/{c} complete, rows {:.0} %", s / *c as f64, rows / *c as f64 * 100.0)).collect();
    println!("all: {}", cells.join("; "));
}
