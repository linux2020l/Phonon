//! How many codewords a phone in a hand loses, room by room (EXPERIMENT: pilots 1/6 against 1/4).
//!   hand_rooms ROOMS SWING_CM MODEM SNR[,SNR...] [MODEM SNRS ...]
use phonon_core as ic;
use ic::channel::{hand_in_a_room, Channel, ChannelParams, Rng};
use ic::header::Layout;
use ic::rx::Event;
use ic::stream::{StreamEvent, StreamReceiver};
use ic::tx::{transmit_objects, TxParams};

const SR: usize = 48_000;
const LEVEL: f64 = 0.03;

/// The sound, and the codewords in it (a block that nobody finds is lost too).
fn transmission(modem: &str, bytes: usize) -> (Vec<f64>, usize) {
    let raw = Layout { mode: ic::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    let p = TxParams::new(modem, None, None, Some(0.0)).unwrap();
    let mut r = Rng::new(7);
    let payload: Vec<u8> = (0..bytes).map(|_| r.next_u64() as u8).collect();
    let (sig, tl) = transmit_objects(&[&payload], &raw, ic::packet::CODEC_WEBP, &p, 0, 0.0).unwrap();
    let blocks: Vec<f64> = tl.iter().flat_map(|b| sig[b.start..b.end].iter().copied()).collect();
    let g = LEVEL / (blocks.iter().map(|v| v * v).sum::<f64>() / blocks.len() as f64).sqrt();
    let mut x = vec![0.0; SR];
    x.extend(sig.iter().map(|v| v * g));
    x.extend(vec![0.0; 2 * SR]);
    (x, tl.len() * p.depth)
}

fn hear(x: &[f64]) -> (usize, usize) {
    let mut rx = StreamReceiver::new(true, true, None);
    rx.set_wait(true);
    let (mut ok, mut all) = (0, 0);
    let mut take = |rx: &mut StreamReceiver| for e in rx.take_events() {
        if let StreamEvent::Rx(Event::Block { ok: o, n, .. }) = e { (ok, all) = (ok + o, all + n) }
    };
    for piece in x.chunks(SR / 5) {
        rx.feed(piece);
        rx.settle();
        take(&mut rx);
    }
    rx.flush();
    take(&mut rx);
    (ok, all)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (rooms, swing): (u64, f64) = (a[0].parse().unwrap(), a[1].parse::<f64>().unwrap() / 100.0);
    for m in a[2..].chunks(2) {
        // (about 10 s of blocks)
        let (x, sent) = &transmission(&m[0], if m[0].starts_with("narrow") { 1_500 } else if m[0].contains("16qam") { 8_000 } else { 4_000 });
        for snr in m[1].split(',').map(|v| v.parse::<f64>().unwrap()) {
            let lost: Vec<f64> = std::thread::scope(|s| {
                let t: Vec<_> = (1..=rooms).map(|seed| s.spawn(move || {
                    let h = hand_in_a_room(x, swing, seed);
                    let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: LEVEL * LEVEL, clock_ppm: 30.0, seed: 90 + seed, ..Default::default() }, &h);
                    let (ok, all) = hear(&y);
                    100.0 * (1.0 - ok as f64 / (*sent).max(all) as f64)
                })).collect();
                t.into_iter().map(|t| t.join().unwrap()).collect()
            });
            let mut by = lost.clone();
            by.sort_by(f64::total_cmp);
            let bad = lost.iter().filter(|&&v| v > 30.0).count();
            println!("{:<14} {snr:>5} dB: lost {:5.1} % on average, median {:5.1}, rooms over 30 % lost: {bad} of {rooms} | {}", m[0],
                     lost.iter().sum::<f64>() / rooms as f64, by[by.len() / 2], lost.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>().join(" "));
        }
    }
}
