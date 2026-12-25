//! The two-way link (link.rs, EXPERIMENT exp/two-way) with real sound: our transmitter, a channel, our receivers.
//!
//!   cargo run --release -p phonon-core --example link_audio -- latency             how long after the end the receiver has told
//!   cargo run --release -p phonon-core --example link_audio -- session SNR FADE_DB BYTES SEEDS [trace]
//!
//! Two stations on one time line, in steps of 0.1 s of sound; each hears the other (white noise, an SNR that wanders,
//! 30 ppm of clock error) or, while it sends, nothing. CPU time does not count: the receiver finishes its work in every
//! step. What a real app still needs and this file knows by itself: which object a transmission is (image_id -> n), and
//! the SNR of a frame.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use phonon_core::channel::{active_power, noise_sigma, Channel, ChannelParams, Rng};
use phonon_core::fountain::Decoder;
use phonon_core::header::Layout;
use phonon_core::link::{Config, Do, Frame, Station, Step, Tell};
use phonon_core::mfsk::{self, Block};
use phonon_core::packet::{make_image_id, CODEC_WEBP};
use phonon_core::picture::LAYOUT_RAW;
use phonon_core::rx::Event;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::tx::{more_part, transmit_objects, TxParams};

const SR: usize = 48000;
const STEP: usize = SR / 10;
const RAW: Layout = Layout { mode: LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
const LADDER: [(&str, f64); 5] = [("narrow-bpsk", -2.4), ("narrow-qpsk", 0.6), ("narrow-16qam", 8.1), ("narrow-64qam", 13.8), ("narrow-256qam", 18.6)];

fn ladder() -> Vec<Step> {
    LADDER.iter().map(|&(m, need_db)| {
        let p = TxParams::new(m, None, None, None).unwrap();
        let block_s = p.block_samples() as f64 / SR as f64;
        Step { modem: m.into(), fec: p.fec.clone(), need_db, symbol: p.symbol_size(), head_s: p.airtime_for_blocks(1, true) - block_s, block_s, per_block: p.depth }
    }).collect()
}

fn level(mut x: Vec<f64>, power: f64) -> Vec<f64> {
    x.iter_mut().for_each(|v| *v /= power.sqrt());
    x
}

/// A frame's sound, its mean power 1.
fn frame_sound(f: &Frame, sf: u32) -> Vec<f64> {
    let x = mfsk::modulate_block(&f.to_bytes(), sf, Block::Short).unwrap();
    let power = active_power(&x);
    level(x, power)
}

fn random_bytes(n: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng::new(seed);
    (0..n).map(|_| r.next_u64() as u8).collect()
}

fn hear(rx: &mut StreamReceiver, x: &[f64]) -> Vec<StreamEvent> {
    rx.feed(x);
    while rx.has_jobs() {
        while rx.running() { std::thread::sleep(std::time::Duration::from_micros(200)); }
        rx.feed(&[]);
    }
    rx.take_events()
}

/// `packets` new packets of `bytes`, after those numbered below `from`: (the sound, the next number). The data blocks' mean
/// power is 1, as the thresholds are measured (margin -- db); active_power counts the heads too, up to 2 dB more (E66).
fn burst(bytes: &[u8], step: &Step, packets: usize, from: usize) -> (Vec<f64>, usize) {
    let p = TxParams::new(&step.modem, Some(&step.fec), None, None).unwrap();
    let k = bytes.len().div_ceil(step.symbol);
    let fraction = (packets as f64 - 0.5) / k as f64;
    let mut more = 1;
    loop {
        let part = &more_part(&[bytes], &RAW, &p, more, fraction).unwrap()[0];
        let (first, n) = (part.first_esi.as_ref().unwrap()[0], part.n_packets.as_ref().unwrap()[0]);
        if first >= from {
            let sent = transmit_objects(&[bytes], &RAW, CODEC_WEBP, &p, more, fraction).unwrap();
            let (e, len) = sent.1.iter().fold((0.0, 0), |(e, len), b| (e + sent.0[b.start..b.end].iter().map(|v| v * v).sum::<f64>(), len + b.end - b.start));
            return (level(sent.0, e / len as f64), first + n + p.depth);
        }
        more += 1;
    }
}

fn latency() {
    println!("seconds of sound from the transmission's end until the receiver has told (less than 0: before it): median (largest) of 6 at 4 dB over the threshold");
    let l = ladder();
    let rows = on_all_cores(l.len() * 6, |i| {
        let (s, seed) = (&l[i / 6], i as u64 % 6);
        let data = random_bytes(s.symbol * s.per_block * 3 - 50, seed);
        let (mut x, _) = burst(&data, s, s.per_block * 4, 0);
        let end = x.len();
        x.resize(end + 12 * SR, 0.0);
        let y = Channel::run(ChannelParams { snr_db: Some(s.need_db + 4.0), signal_power: 1.0, clock_ppm: 30.0, seed: 100 + seed, ..Default::default() }, &x);
        let mut rx = StreamReceiver::new(true, false, None);
        let (mut packet, mut object, mut done, mut n) = (0.0, 0.0, 0.0, 0);
        for (j, piece) in y.chunks(STEP / 2).enumerate() {
            let t = ((j + 1) * STEP / 2) as f64 / SR as f64;
            for e in hear(&mut rx, piece) {
                match e {
                    StreamEvent::Rx(Event::Packet { .. }) => { packet = t; n += 1; }
                    StreamEvent::Rx(Event::Object { .. }) => object = t,
                    StreamEvent::Done(_) => done = t,
                    _ => {}
                }
            }
        }
        let end = end as f64 / SR as f64;
        [packet - end, object - end, done - end, n as f64]
    });
    for (i, s) in l.iter().enumerate() {
        let col = |c: usize| { let mut v: Vec<f64> = rows[i * 6..i * 6 + 6].iter().map(|r| r[c]).collect(); v.sort_by(|a, b| a.total_cmp(b)); (v[3], v[5]) };
        println!("{:14} last packet {:5.2} ({:5.2})   object {:5.2} ({:5.2})   'done' {:5.2} ({:5.2})   packets {:.0} of {}", s.modem,
                 col(0).0, col(0).1, col(1).0, col(1).1, col(2).0, col(2).1, col(3).0, s.per_block * 4);
    }
    for sf in [4, 6] {
        let v = on_all_cores(8, |i| {
            let mut x = vec![0.0; SR * 3 + i * 777];
            x.extend(frame_sound(&Frame::Ask { session: 77, n: i as u8 }, sf));
            let end = x.len();
            x.resize(end + 8 * SR, 0.0);
            let y = Channel::run(ChannelParams { snr_db: Some(if sf == 4 { -4.0 } else { -9.0 }), signal_power: 1.0, clock_ppm: 30.0, seed: i as u64, ..Default::default() }, &x);
            let mut live = mfsk::Live::new();
            for (j, piece) in y.chunks(STEP / 2).enumerate() {
                if live.feed(piece).iter().any(|f| f.block == Block::Short) { return ((j + 1) * STEP / 2) as f64 / SR as f64 - end as f64 / SR as f64; }
            }
            f64::NAN
        });
        println!("frame fsk{}: heard {:?} s after its end", 1 << sf, v.iter().map(|v| (v * 100.0).round() / 100.0).collect::<Vec<_>>());
    }
}

fn on_all_cores<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new((0..n).map(|_| None).collect::<Vec<Option<T>>>()));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n { return; }
                let v = f(i);
                out.lock().unwrap()[i] = Some(v);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|v| v.expect("every piece done")).collect()
}

/// What a station's own app holds besides its [`Station`]: the receivers and what they gave.
struct Side {
    st: Station,
    rx: StreamReceiver,
    live: mfsk::Live,
    /// the sound going out and where it is
    out: Option<(Vec<f64>, usize)>,
    /// our objects by their bytes' number in the test, and the next packet number of each
    objects: Vec<(Vec<u8>, usize)>,
    /// what is there of the partner's object, by image_id (the numbers alone, a byte for each packet: its rank)
    packets: BTreeMap<u16, Decoder>,
    whole: BTreeSet<u16>,
    /// the image_id heard last: packets and the object may come after the last block (the second pass, the end of the
    /// transmission)
    heard: Option<u16>,
    /// its last block is over, its object not told yet
    ended: bool,
    /// the burst being heard: image_id, its last block, SNRs of its blocks
    hearing: Option<(u16, i64, Vec<f64>)>,
    done: Vec<(f64, Tell)>,
}

/// One object of `bytes` from A to B: (seconds from the link to "delivered", bursts and frames sent) or None.
fn talk(snr: f64, fade_db: f64, bytes: usize, seed: u64, trace: bool) -> (Option<f64>, usize, usize, bool) {
    let l = ladder();
    let cfg = Config { ladder: l.clone(), turn_s: 1.0, frame_s: mfsk::block_samples(4, Block::Short) as f64 / SR as f64, decode_s: 1.7, burst_s: 45.0, extra: 0.1, margin_db: 2.0 };
    let side = |name: &str, s: u64| Side { st: Station::new(name, cfg.clone(), seed * 2 + s), rx: StreamReceiver::new(true, false, None), live: mfsk::Live::new(), out: None,
                                           objects: vec![], packets: BTreeMap::new(), whole: BTreeSet::new(), heard: None, ended: false, hearing: None, done: vec![] };
    let mut s = [side("A", 0), side("B", 1)];
    let mut r = Rng::new(seed ^ 0xA0D10);
    let turns: Vec<(f64, f64)> = (0..8).map(|_| ((0.3 + 1.4 * r.uniform()) / 12.0, r.uniform() * 6.283)).collect();
    let snr_at = |t: f64| snr + fade_db * turns.iter().map(|(w, a)| (w * t + a).sin()).sum::<f64>() / 2.0;
    let sigma = noise_sigma(1.0, 0.0); // noise fixed, the signal's level makes the SNR
    let content = random_bytes(bytes, seed);
    s[0].objects.push((content.clone(), 0));
    s[0].st.send(0.0, bytes);
    s[0].st.call(0.0, "B");
    let (mut linked, mut frames, mut bursts, mut card) = (None, 0, 0, f64::INFINITY);
    let ids: BTreeMap<u16, u8> = [(make_image_id(&[&content[..]]), 0)].into();
    for step in 0..(1800 * 10) {
        let now = step as f64 * 0.1;
        // what each sends in this step
        let mut sound = [None, None];
        for i in 0..2 {
            let side = &mut s[i];
            if side.out.as_ref().is_some_and(|o| o.1 >= o.0.len()) {
                side.out = None;
                side.st.sent(now);
            }
            if side.out.is_none() && side.st.due() <= now {
                for d in side.st.tick(now) {
                    if trace { println!("{now:7.1} {} -> {d:?}", side.st.name); }
                    match d {
                        Do::Tell(t) => side.done.push((now, t)),
                        Do::Send(f) => {
                            frames += 1;
                            side.out = Some((frame_sound(&f, 4), 0));
                        }
                        Do::Data { n, packets, step, .. } => {
                            bursts += 1;
                            let o = &mut side.objects[n as usize];
                            let (x, next) = burst(&o.0, &l[step as usize], packets, o.1);
                            o.1 = next;
                            // the clock error of the partner's sound card
                            side.out = Some((Channel::run(ChannelParams { clock_ppm: 30.0, ..Default::default() }, &x), 0));
                        }
                    }
                }
            }
            if let Some((x, at)) = &mut side.out {
                let g = 10f64.powf(snr_at(now) / 20.0);
                let mut piece: Vec<f64> = x[*at..(*at + STEP).min(x.len())].iter().map(|v| v * g).collect();
                piece.resize(STEP, 0.0);
                *at += STEP;
                sound[i] = Some(piece);
            }
        }
        // what each hears: nothing of anybody while it sends itself
        for i in 0..2 {
            let own = sound[i].is_some();
            let mut x = match (&sound[1 - i], own) { (Some(p), false) => p.clone(), _ => vec![0.0; STEP] };
            x.iter_mut().for_each(|v| *v += sigma * r.normal());
            let t = now + 0.1;
            let side = &mut s[i];
            let mut dos = vec![];
            for f in side.live.feed(&x) {
                if f.block == Block::Short {
                    if let Some(f) = Frame::parse(&f.message) { dos.extend(side.st.frame(t, &f, snr_at(t) + r.normal())); }
                }
            }
            let mut ended = false;
            for e in hear(&mut side.rx, &x) {
                match e {
                    StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) if ids.contains_key(&h.image_id) && !h.postamble => {
                        let step = l.iter().find(|s| s.modem == h.modem).expect("a modem of the ladder");
                        side.st.busy(t + (h.total_blocks - h.first_block) as f64 * step.block_s + 0.5);
                        // (packets of another size do not add to these)
                        let k = bytes.div_ceil(step.symbol);
                        if side.packets.get(&h.image_id).is_none_or(|d| d.k() != k) { side.packets.insert(h.image_id, Decoder::new(k, 1, h.image_id).unwrap()); }
                        side.heard = Some(h.image_id);
                        if side.hearing.is_none() { side.hearing = Some((h.image_id, h.total_blocks as i64 - 1, vec![])); }
                    }
                    StreamEvent::Rx(Event::Packet { esi, .. }) => if let Some(id) = side.heard { side.packets.get_mut(&id).unwrap().add(esi, &[0]); },
                    StreamEvent::Rx(Event::Object { data, .. }) => if let Some(id) = side.heard {
                        assert_eq!(data, content, "wrong bytes");
                        // (whole after a receipt that said "1 missing": the partner is told now, not after its next burst)
                        if side.whole.insert(id) && side.hearing.is_none() { side.hearing = Some((id, 0, vec![])); ended = true; }
                    },
                    // the last block: all is known now, nothing waits for the postamble
                    StreamEvent::Rx(Event::Block { block, snr_db, .. }) => if let Some((_, last, snrs)) = &mut side.hearing {
                        snrs.extend(snr_db);
                        ended |= block >= *last;
                    },
                    // it has this object whole and does not decode it again: the receipt was lost, it wants another
                    StreamEvent::Rx(Event::Repeat { image_id }) if ids.contains_key(&image_id) => {
                        side.whole.insert(image_id);
                        side.hearing.get_or_insert((image_id, 0, vec![]));
                        ended = true;
                    }
                    // (its end was not heard)
                    StreamEvent::Done(_) => ended = true,
                    _ => {}
                }
            }
            // (all packets there and no object yet: it comes with the end of the transmission)
            let waits = side.hearing.as_ref().is_some_and(|h| side.packets.get(&h.0).is_some_and(|d| d.rank() == d.k()) && !side.whole.contains(&h.0));
            side.ended |= ended && waits;
            if (ended || side.ended) && !waits {
                side.ended = false;
                if let Some((id, _, snrs)) = side.hearing.take() {
                    let d = &side.packets[&id];
                    let (have, k, missing) = (d.n_received(), d.k(), d.k() - d.rank());
                    // (a repeat of a whole object brings no packets)
                    let missing = if side.whole.contains(&id) { 0 } else { missing };
                    if trace { println!("{t:7.1} {} heard a burst: {have} packets of {k}, missing {missing}, SNR {snrs:.1?}", side.st.name); }
                    dos.extend(side.st.data(t, ids[&id], missing, &snrs));
                }
            }
            for d in dos {
                let Do::Tell(tell) = d else { panic!("only told") };
                if trace { println!("{t:7.1} {}    {tell:?}", side.st.name); }
                if let Tell::Ringing(_) = tell { card = t + 4.0; }
                if tell == Tell::Linked && linked.is_none() { linked = Some(t); }
                side.done.push((t, tell));
            }
        }
        if now >= card { s[1].st.answer(now); card = f64::INFINITY; }
        if let Some((t, tell)) = s[0].done.iter().find(|d| matches!(d.1, Tell::Delivered(_) | Tell::Lost | Tell::NoAnswer)) {
            let ok = matches!(tell, Tell::Delivered(_));
            return (ok.then(|| t - linked.unwrap_or(0.0)), bursts, frames, ok && s[1].whole.is_empty());
        }
    }
    (None, bursts, frames, false)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("latency") => latency(),
        Some("session") => {
            let (snr, fade, bytes, seeds): (f64, f64, usize, usize) = (a[1].parse().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap());
            if a.get(5).is_some() { println!("{:?}", talk(snr, fade, bytes, seeds as u64, true)); return; }
            let v = on_all_cores(seeds, |i| talk(snr, fade, bytes, i as u64, false));
            let mut t: Vec<f64> = v.iter().filter_map(|v| v.0).collect();
            t.sort_by(|a, b| a.total_cmp(b));
            println!("   seed:seconds {}", v.iter().enumerate().map(|(i, v)| format!("{i}:{:.0}", v.0.unwrap_or(f64::NAN))).collect::<Vec<_>>().join(" "));
            println!("SNR {snr}, fade {fade} dB, {bytes} bytes: {} of {seeds} delivered; median {:.0} s, longest {:.0} s; bursts {:.1}, frames {:.1} a session; told wrongly {}",
                     t.len(), t.get(t.len() / 2).unwrap_or(&f64::NAN), t.last().unwrap_or(&f64::NAN), v.iter().map(|v| v.1).sum::<usize>() as f64 / seeds as f64,
                     v.iter().map(|v| v.2).sum::<usize>() as f64 / seeds as f64, v.iter().filter(|v| v.3).count());
        }
        _ => println!("latency | session SNR FADE_DB BYTES SEEDS [trace]"),
    }
}
