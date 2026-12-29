//! Receptions a fault of the receiver lost (audit of 2026-12), through the live receiver, one test for
//! each: the soft bits' weights (RX-55, DECISIONS B26), a foreign tone
//! near the air pilot (RX-57, B28), a phone in a hand (RX-58, B29). Fixed seeds; the SNRs are in 3 kHz, average
//! reference, and lie where the fault lost much and the right receiver little.

use phonon_core as ic;
use ic::channel::{hand_in_a_room, Channel, ChannelParams, Rng, HAND_SWING_M};
use ic::header::Layout;
use ic::packet::CODEC_WEBP;
use ic::rx::{BlockParams, Event, RxState};
use ic::segment::{RxModem, SegmentDecoder};
use ic::stream::{StreamEvent, StreamReceiver};
use ic::tx::{transmit_objects, TxParams};

const SR: usize = 48_000;
const RAW: Layout = Layout { mode: ic::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
/// A microphone's level (rms) in the live recordings.
const LEVEL: f64 = 0.03;

/// `bytes` random bytes by `modem`, its blocks' mean level LEVEL, silence around it.
fn transmission(modem: &str, bytes: usize) -> Vec<f64> {
    transmission_of(modem, bytes, None)
}

/// The same with a depth of the block.
fn transmission_of(modem: &str, bytes: usize, depth: Option<usize>) -> Vec<f64> {
    let p = TxParams::new(modem, None, depth, Some(0.0)).unwrap();
    let mut r = Rng::new(7);
    let payload: Vec<u8> = (0..bytes).map(|_| r.next_u64() as u8).collect();
    let (sig, tl) = transmit_objects(&[&payload], &RAW, CODEC_WEBP, &p, 0, 0.0).unwrap();
    let blocks: Vec<f64> = tl.iter().flat_map(|b| sig[b.start..b.end].iter().copied()).collect();
    let g = LEVEL / (blocks.iter().map(|v| v * v).sum::<f64>() / blocks.len() as f64).sqrt();
    let mut x = vec![0.0; SR + if modem.starts_with("air-") { later(&p) } else { 0 }];
    x.extend(sig.iter().map(|v| v * g));
    x.extend(vec![0.0; 2 * SR]);
    x
}

/// What the start of 0.12 s is shorter than the air one (DECISIONS B51), as silence before it: the blocks meet the noise and
/// the movement these tests were made with.
fn later(p: &TxParams) -> usize {
    (ic::receiver::sync_samples(ic::header::Kind::Air) - ic::receiver::sync_samples(p.header_kind())) as usize
}

/// With an echo of 0.6 of the direct sound `ms` later.
fn in_an_echo(x: &[f64], ms: f64) -> Vec<f64> {
    let d = (ms * SR as f64 / 1000.0) as usize;
    (0..x.len()).map(|i| x[i] + if i >= d { 0.6 * x[i - d] } else { 0.0 }).collect()
}

/// `power`: the signal's, that the SNR is counted from.
fn noisy(x: &[f64], power: f64, snr_db: f64, seed: u64) -> Vec<f64> {
    Channel::run(ChannelParams { snr_db: Some(snr_db), signal_power: power, clock_ppm: 30.0, seed, ..Default::default() }, x)
}

/// Heard by the live receiver: (codewords decoded in the first pass, codewords, complete at the last "done").
fn hear(sounds: &[Vec<f64>]) -> (usize, usize, bool) {
    let mut rx = StreamReceiver::new(true, false, None);
    rx.set_wait(true);
    let (mut ok, mut all, mut complete) = (0, 0, false);
    let mut take = |rx: &mut StreamReceiver| for e in rx.take_events() {
        match e {
            StreamEvent::Rx(Event::Block { ok: o, n, .. }) => (ok, all) = (ok + o, all + n),
            StreamEvent::Done(d) => complete = d.result.is_some_and(|r| r.ok()),
            _ => {}
        }
    };
    for piece in sounds.concat().chunks(SR / 5) {
        rx.feed(piece);
        rx.settle();
        take(&mut rx);
    }
    rx.flush();
    take(&mut rx);
    (ok, all, complete)
}

/// air-1024qam-lo64 carries 64QAM and 1024QAM in one codeword: soft bits of both in one unit (the
/// 64QAM ones were 12 dB too weak, that is nearly erased).
#[test]
fn two_modulations_in_one_codeword() {
    let x = transmission("air-1024qam-lo64", 40_000);
    let (ok, all, _) = hear(&[noisy(&x, LEVEL * LEVEL, 31.6, 70)]);
    assert!(all > 150 && 100 * ok > 75 * all, "{ok} of {all} codewords");
}

/// The extreme modems 1.5 dB above where they lose a third in a quiet place without an echo (examples/margin_cal.json): the
/// loading, the few pilots, the tone's tracker.
#[test]
fn the_extreme_modems_at_a_speaker() {
    for (modem, snr) in [("extreme-4096qam", 44.25), ("extreme-16384qam", 48.25)] {
        let x = transmission(modem, 80_000);
        let (ok, all, _) = hear(&[noisy(&x, LEVEL * LEVEL, snr, 71)]);
        assert!(all > 300 && 100 * ok > 97 * all, "{modem}: {ok} of {all} codewords");
    }
}

/// The same transmission twice, each too weak alone, at one SNR but 10 dB apart in volume: together
/// they are enough whichever is louder (weighed by the volume, the second copy counted for nothing).
#[test]
fn a_repeat_at_another_volume() {
    let x = &transmission("narrow-qpsk", 400);
    let copy = |gain: f64, seed: u64| -> Vec<f64> { noisy(x, LEVEL * LEVEL, -1.2, seed).iter().map(|v| v * gain).collect() };
    std::thread::scope(|s| {
        s.spawn(|| for seed in [80, 81] {
            assert!(!hear(&[copy(1.0, seed)]).2, "seed {seed}: enough alone, this shows nothing");
        });
        for gain in [1.0, 10f64.sqrt(), 0.1f64.sqrt()] {
            s.spawn(move || assert!(hear(&[copy(1.0, 80), copy(gain, 81)]).2, "the second copy {:+.0} dB", 20.0 * gain.log10()));
        }
    });
}

/// A steady tone 15 dB under the signal, on one carrier of narrow: the others keep their own noise.
#[test]
fn a_whistle_inside_narrow() {
    let mut x = transmission("narrow-64qam", 4_000);
    let a = LEVEL * 2f64.sqrt() * 10f64.powf(-15.0 / 20.0);
    x.iter_mut().enumerate().for_each(|(i, v)| *v += a * (std::f64::consts::TAU * 1230.0 * i as f64 / SR as f64).cos());
    let (ok, all, complete) = hear(&[noisy(&x, LEVEL * LEVEL, 16.0, 90)]);
    assert!(complete && 100 * ok > 95 * all, "{ok} of {all} codewords");
}

/// A block of 5 symbols (a depth the user chose; the pilots repeat every 4) in an echo of 13 ms: two of
/// the five symbols were erased, at any SNR. (Until 2026-12-24 room-64qam's default block.)
#[test]
fn a_short_block_in_an_echo() {
    let name = "air-64qam";
    let RxModem::Ofdm(m) = RxModem::by_name(name).unwrap() else { unreachable!() };
    let depth = 32;
    assert_eq!(m.n_symbols(depth * ic::ldpc::CODEWORD_BYTES), 5, "the test needs 5");
    let x = in_an_echo(&transmission_of(name, 300, Some(depth)), 13.3);
    let (ok, all, complete) = hear(&[noisy(&x, LEVEL * LEVEL * 1.36, 34.0, 95)]);
    assert!(complete && ok == all, "{ok} of {all} codewords");
}

/// Room and air in the echo they are made for: 40 ms late, inside their 45 ms prefix. narrow, with 8 ms,
/// does not decode it at any SNR.
#[test]
fn a_late_echo_in_the_room_modems() {
    let run = |modem: &str, snr: f64| {
        let x = in_an_echo(&transmission(modem, 6_000), 39.7);
        hear(&[noisy(&x, LEVEL * LEVEL * 1.36, snr, 96)])
    };
    std::thread::scope(|s| {
        for (modem, snr) in [("room-bpsk", 6.0), ("room-qpsk", 10.0), ("air-qpsk", 16.0), ("air-16qam", 25.0), ("air-64qam", 32.0), ("air-1024qam-lo64", 40.0)] {
            s.spawn(move || {
                let (ok, all, complete) = run(modem, snr);
                assert!(complete && 100 * ok > 90 * all, "{modem}: {ok} of {all} codewords");
            });
        }
        s.spawn(|| assert!(!run("narrow-16qam", 40.0).2, "narrow-16qam received it: the test shows nothing"));
    });
}

/// A block given a slightly wrong clock, that decodes more than half of it: the rest is taken from the
/// try without that clock.
#[test]
fn a_slightly_wrong_clock_costs_nothing() {
    let name = "air-1024qam";
    let modem = std::sync::Arc::new(RxModem::by_name(name).unwrap());
    let p = TxParams::new(name, None, None, Some(0.0)).unwrap();
    let mut r = Rng::new(3);
    let payload: Vec<u8> = (0..4 * p.depth * p.symbol_size()).map(|_| r.next_u64() as u8).collect();
    let (sig, mut tl) = transmit_objects(&[&payload], &RAW, CODEC_WEBP, &p, 0, 0.0).unwrap();
    let sig = [vec![0.0; later(&p)], sig].concat();
    tl.iter_mut().for_each(|b| (b.start, b.end) = (b.start + later(&p), b.end + later(&p)));
    let block = BlockParams { fec: ic::ldpc::name_of(&p.fec).unwrap(), depth: p.depth, rv: 0,
                              contents: ic::packet::Contents { codec: CODEC_WEBP, first: None, n: 1, rest: payload.len() as u32 }, row: 0 };
    // a receiver without a clock error; only the estimate it is given is wrong. (32.75 dB: near the
    // threshold. Far above it the channel estimate of RX-58 follows a wrong clock and loses nothing)
    let power = sig[tl[0].start..tl[0].end].iter().map(|v| v * v).sum::<f64>() / (tl[0].end - tl[0].start) as f64;
    let x = Channel::run(ChannelParams { snr_db: Some(32.75), signal_power: power, clock_ppm: 0.0, seed: 5, ..Default::default() }, &sig);
    let start = tl[0].start as i64;
    let good = |ratio: Option<f64>| {
        let d = modem.demodulate(&x, start, block.block_bytes(), 0.0, ratio, None).unwrap();
        ic::rx::fec_decode_block(&d.llr, &block, 1).iter().filter(|c| c.0.is_some()).count()
    };
    assert_eq!(good(None), p.depth);
    let ratio = (2..60).map(|k| 1.0 + 0.5e-6 * k as f64).find(|&q| good(Some(q)) < p.depth).expect("a clock that loses some");
    assert!(2 * good(Some(ratio)) >= p.depth, "{} of {} left", good(Some(ratio)), p.depth);
    let id = ic::packet::make_image_id(&[&payload]);
    let mut dec = SegmentDecoder::new(modem.clone(), block, id, start, 1, 0, 0.0, Some(ratio), None);
    let mut st = RxState::default();
    dec.step(&x, &mut st);
    assert_eq!((st.total, st.failed), (p.depth, 0));
}

/// A steady tone 30 Hz beside the air pilot, 10 or 20 dB under the signal: the receiver followed it as if it
/// were the transmission's own and stretched the band, for the modems that have no pilot.
#[test]
fn a_foreign_tone_near_the_pilot() {
    let tone = |x: &[f64], db: f64| -> Vec<f64> {
        let a = LEVEL * 2f64.sqrt() * 10f64.powf(db / 20.0);
        x.iter().enumerate().map(|(i, v)| v + a * (std::f64::consts::TAU * 7030.0 * i as f64 / SR as f64).cos()).collect()
    };
    std::thread::scope(|s| for (modem, bytes, snr, tone_db) in [
            ("narrow-qpsk", 1_500, 6.0, -10.0), ("narrow-64qam", 2_000, 20.0, -20.0),
            ("room-qpsk", 1_500, 12.0, -20.0), ("fsk4", 400, 6.0, -10.0)] {
        s.spawn(move || {
            let x = noisy(&tone(&transmission(modem, bytes), tone_db), LEVEL * LEVEL, snr, 60);
            assert!(hear(&[x.clone()]).2, "{modem}");
            if modem == "narrow-64qam" {
                // ... and the next one, that has a pilot of its own, is followed again: a clock error
                // of 30 ppm and a phone that moves 5 cm to and fro every 2 s
                let air = transmission("air-16qam", 6_000);
                let moving: Vec<f64> = (0..air.len()).map(|i| {
                    let p = i as f64 + 0.05 / 343.0 * SR as f64 * (std::f64::consts::PI * i as f64 / SR as f64).sin();
                    let k = p.floor().max(0.0) as usize;
                    let f = p - k as f64;
                    air.get(k).copied().unwrap_or(0.0) * (1.0 - f) + air.get(k + 1).copied().unwrap_or(0.0) * f
                }).collect();
                let (_, _, complete) = hear(&[x, noisy(&moving, LEVEL * LEVEL, 25.0, 61)]);
                assert!(complete, "air-16qam after it");
            }
        });
    });
}

/// A phone in a hand: the room's echoes change against each other within 0.1 - 0.2 s above ~10 kHz. Averaged
/// over +-1.2 s their channel was wrong; crate::wiener reads from the pilots how fast it changes (DECISIONS B29).
/// Without that estimate 144 of the 216 come. (Until 2026-12-27 air-16qam at half the swing: with symbols of 160 ms it gets
/// 162 of 288 there, DECISIONS B41.)
#[test]
fn a_phone_in_a_hand() {
    let x = transmission("air-qpsk", 8_000);
    let (mut ok, mut all) = (0, 0);
    for seed in 1..=3 {
        let (o, n, _) = hear(&[noisy(&hand_in_a_room(&x, 2.0 * HAND_SWING_M, seed), LEVEL * LEVEL, 34.0, 90 + seed)]);
        println!("room {seed}: {o} of {n} codewords");
        (ok, all) = (ok + o, all + n);
    }
    assert!(all > 150 && 100 * ok > 95 * all, "{ok} of {all} codewords");
}

/// A block that was lost is read once more without the 7 kHz pilot's delay, then decoded in rounds: among echoes the
/// pilot's phase turns more than the band moves (DECISIONS B36, B37). Before, 61 of 96 and 23 of 72 words were lost here.
#[test]
fn a_small_movement_in_a_room() {
    std::thread::scope(|t| for (modem, swing_m) in [("air-16qam", 0.005)] {
        t.spawn(move || {
            let x = noisy(&hand_in_a_room(&transmission(modem, 8_000), swing_m, 2), LEVEL * LEVEL, 34.0, 92);
            let mut rx = StreamReceiver::new(true, false, None);
            rx.set_wait(true);
            let (mut first, mut all, mut lost) = (0, 0, 0);
            let mut take = |rx: &mut StreamReceiver| for e in rx.take_events() {
                match e {
                    StreamEvent::Rx(Event::Block { ok, n, .. }) => (first, all) = (first + ok, all + n),
                    StreamEvent::Rx(Event::CodewordFailed { .. }) => lost += 1,
                    _ => {}
                }
            };
            for piece in x.chunks(SR / 5) {
                rx.feed(piece);
                rx.settle();
                take(&mut rx);
            }
            rx.flush();
            take(&mut rx);
            assert!(all >= 72 && all - first > 20, "{modem}: {first} of {all} in the first pass: not the case meant");
            assert_eq!(lost, 0, "{modem}");
        });
    });
}

/// The middle of a room: four sounds of like strength over 26 ms, each from its own side with its own echoes, a phone that
/// swings. (In `hand_in_a_room` alone the direct sound leads, and room-qpsk stands a swing of 5 cm.)
fn amid_the_echoes(x: &[f64], swing_m: f64, seed: u64) -> Vec<f64> {
    let parts: Vec<Vec<f64>> = std::thread::scope(|t| {
        let all: Vec<_> = [(0.0, 0.5), (9.3, 0.6), (17.1, 0.5), (25.9, 0.38)].into_iter().enumerate().map(|(k, (ms, gain))| t.spawn(move || {
            let mut y = vec![0.0; (ms * SR as f64 / 1000.0) as usize];
            y.extend(x.iter().take(x.len() - y.len()).map(|v| v * gain));
            hand_in_a_room(&y, swing_m, 10 * seed + k as u64)
        })).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    });
    (0..x.len()).map(|i| parts.iter().map(|p| p[i]).sum()).collect()
}

/// The settings for a phone that moves (DECISIONS B38), in twice a hand's usual swing: room-firm comes whole; of room-move's three
/// parts of the band the lowest comes whole, not a bit of each codeword and so nothing; room-qpsk, their neighbour, is lost.
#[test]
fn modems_for_a_phone_that_moves() {
    std::thread::scope(|t| for (modem, least, most) in [("room-firm-qpsk", 0.9, 1.0), ("room-move-qpsk", 0.33, 1.0), ("room-qpsk", 0.0, 0.1)] {
        t.spawn(move || {
            let (ok, all, _) = hear(&[noisy(&amid_the_echoes(&transmission(modem, 3_000), 2.0 * HAND_SWING_M, 2), LEVEL * LEVEL, 30.0, 93)]);
            let share = ok as f64 / all.max(1) as f64;
            assert!(all >= 28 && (least..=most).contains(&share), "{modem}: {ok} of {all} codewords");
        });
    });
}
