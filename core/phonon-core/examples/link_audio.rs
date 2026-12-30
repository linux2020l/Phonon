//! The two-way link (link.rs, link_ear.rs, EXPERIMENT exp/two-way) with real sound: our transmitter, a channel, our receivers.
//!
//!   cargo run --release -p phonon-core --example link_audio -- levels              each step's power against a frame's, and what SNR the receiver says of it and of a frame
//!   cargo run --release -p phonon-core --example link_audio -- latency             how long after the end the receiver has told
//!   cargo run --release -p phonon-core --example link_audio -- frame               a frame alone: when it is seen to begin, when told
//!   cargo run --release -p phonon-core --example link_audio -- session KIND SNR FADE_DB BYTES SEEDS [trace] [room RT60]
//!
//! Two stations on one time line, in steps of 0.1 s of sound; each hears the other (white noise, an SNR that wanders,
//! 30 ppm of clock error) or, while it sends, silence, as the app gives it. A station knows only what the receiver's events
//! say (link_ear.rs). `room`: every sound comes with the echo of a room of that RT60, 1.5-3 m away (another one for every
//! seed). KIND: 0 radio (narrow), 1 air (room), 2 ultrasonic. CPU time does not count: the receiver finishes its work in every
//! step. The SNR is that of the ladder's data blocks (margin -- db has the thresholds so).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use phonon_core::channel::{noise_sigma, Channel, ChannelParams, Rng};
use phonon_core::header::Layout;
use phonon_core::link::{self, ladders, Config, Do, Frame, Station, Step, Tell, Way};
use phonon_core::link_ear::Ear;
use phonon_core::packet::{make_image_id, CODEC_FILE};
use phonon_core::picture::LAYOUT_FILE;
use phonon_core::rx::Event;
use phonon_core::stream::{StreamEvent, StreamReceiver};
use phonon_core::tx::TxParams;
use phonon_core::tx_stream::TxStream;

const SR: usize = 48000;
const STEP: usize = SR / 10;
/// The pause before a reply, as the app has it by air.
const PAUSE_S: f64 = 0.5;
/// A "text" of the sessions: objects of 0 bytes in frames, of 1 byte as the words of an object.
const TEXT: &str = "Привіт, як чути мене?";
const FILE: Layout = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };

fn random_bytes(n: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng::new(seed);
    (0..n).map(|_| r.next_u64() as u8).collect()
}

/// A file on air as the apps send it.
fn file(bytes: usize, seed: u64) -> Vec<u8> {
    phonon_core::filedata::wrap(&random_bytes(bytes, seed), "a.bin", false, false, false)
}

fn hear(rx: &mut StreamReceiver, x: &[f64]) -> Vec<StreamEvent> {
    rx.feed(x);
    while rx.has_jobs() {
        while rx.running() { std::thread::sleep(std::time::Duration::from_micros(200)); }
        rx.feed(&[]);
    }
    rx.take_events()
}

/// The session of the benches' bursts.
const SESSION: u16 = 77;

fn params(s: &Step, session: u16) -> TxParams {
    let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
    (p.end_sound, p.link) = (false, Some(session));
    p
}

fn frame_sound(f: &Frame) -> Vec<f64> {
    frame_in(f, Way::Fsk, false)
}

fn frame_in(f: &Frame, way: Way, ultra: bool) -> Vec<f64> {
    let p = TxParams::new(if ultra { "ultra-room-fsk16" } else { "fsk16" }, None, None, None).unwrap();
    f.receipt().map_or_else(|| TxStream::frame(f.to_bytes(), way, &p), |r| TxStream::receipt(r, way, false, &p)).unwrap().collect().unwrap().0
}

fn burst(bytes: &[u8], s: &Step, session: u16, first: usize, packets: usize, round: usize) -> TxStream {
    TxStream::burst(&[bytes], &FILE, CODEC_FILE, &params(s, session), &[], first, packets, round).unwrap()
}

/// The mean power of the data blocks.
fn block_power(s: &Step) -> f64 {
    let (x, on) = burst(&file(3000, 1), s, SESSION, 0, s.whole(s.per_block * 2), 0).collect().unwrap();
    let (e, n) = on.iter().fold((0.0, 0), |(e, n), b| (e + x[b.start..b.end].iter().map(|v| v * v).sum::<f64>(), n + b.end - b.start));
    e / n as f64
}

fn levels() {
    let f = frame_sound(&Frame::Bye { session: 1 });
    let on: Vec<f64> = f.iter().copied().filter(|v| *v != 0.0).collect();
    let frame = on.iter().map(|v| v * v).sum::<f64>() / on.len() as f64;
    println!("a frame: {:.2} s of sound in all, mean power {:.4}", f.len() as f64 / SR as f64, frame);
    for (kind, l) in ladders().iter().enumerate() {
        for s in l {
            let p = block_power(s);
            println!("  kind {kind} {:16} need {:5.1} dB (as a frame), {:5.0} bytes/s, a block {:5.2} s of {:2} packets, head {:.2} s, power against a frame's {:+.2} dB", s.modem, s.need_db,
                     (s.per_block * s.symbol) as f64 / s.block_s, s.block_s, s.per_block, s.head_s, 10.0 * (p / frame).log10());
        }
    }
    println!("SNR the receiver says of a block (Step::best_db: with no noise at all; Step::band_db: the rest of the difference), at a true one in 3 kHz of");
    let (all, true_db) = (ladders().concat(), [f64::INFINITY, 40.0, 30.0, 20.0, 15.0, 10.0, 5.0]);
    let told = on_all_cores(all.len() * true_db.len(), |i| {
        let (s, snr) = (&all[i / true_db.len()], true_db[i % true_db.len()]);
        let mut x = vec![0.0; SR * 2];
        x.extend(burst(&file(30000, 1), s, SESSION, 0, s.per_block * ((6.0 / s.block_s) as usize).max(3), 0).collect().unwrap().0);
        x.resize(x.len() + 4 * SR, 0.0);
        let y = Channel::run(ChannelParams { snr_db: snr.is_finite().then_some(snr), signal_power: block_power(s), clock_ppm: 30.0, seed: 1, ..Default::default() }, &x);
        let mut rx = StreamReceiver::new(true, s.modem.starts_with("ultra"), None);
        rx.set_link(Some(SESSION));
        let mut v: Vec<f64> = y.chunks(STEP).flat_map(|c| hear(&mut rx, c)).filter_map(|e| match e { StreamEvent::Rx(Event::Block { snr_db, .. }) => snr_db, _ => None }).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
    });
    println!("  {:16}{}   on the frames' scale (true: 3 kHz less the level)", "", true_db.iter().map(|v| format!("{v:6.0}")).collect::<String>());
    for (s, t) in all.iter().zip(told.chunks(true_db.len())) {
        println!("  {:16}{}   {}", s.modem, t.iter().map(|v| format!("{v:6.1}")).collect::<String>(),
                 t.iter().zip(true_db).map(|(v, d)| format!("{:5.1} ({:4.1})", s.on_frames_scale(*v), d - s.level_db)).collect::<Vec<_>>().join(" "));
    }
    println!("SNR the receiver says of a frame (true: mean of 8, smallest, largest)");
    for snr in [-6.0, -3.0, 0.0, 3.0, 6.0, 10.0, 15.0, 20.0, 25.0] {
        let v = on_all_cores(8, |i| {
            let mut x = vec![0.0; SR * 3 + i * 777];
            x.extend(frame_sound(&Frame::Ask { session: 77, id: i as u16 * 911, silent: 9 }));
            x.resize(x.len() + 5 * SR, 0.0);
            let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: frame, clock_ppm: 30.0, seed: i as u64, ..Default::default() }, &x);
            let mut rx = StreamReceiver::new(true, false, None);
            y.chunks(STEP).flat_map(|c| hear(&mut rx, c)).find_map(|e| match e { StreamEvent::Rx(Event::Link { snr_db, .. }) => snr_db, _ => None })
        });
        let v: Vec<f64> = v.into_iter().flatten().collect();
        println!("  {snr:5.1}: {:5.1} {:5.1} {:5.1}  ({} of 8 heard)", v.iter().sum::<f64>() / v.len().max(1) as f64, v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max), v.len());
    }
}

fn latency() {
    println!("seconds of sound from the transmission's end until the receiver has told, a burst with a part of its object: median (largest) of 6 at 4 dB over the threshold");
    for (kind, l) in ladders().iter().enumerate() {
        let rows = on_all_cores(l.len() * 6, |i| {
            let (s, seed) = (&l[i / 6], i as u64 % 6);
            let data = file(s.symbol * s.per_block * 4, seed);
            let (mut x, _) = burst(&data, s, SESSION, 0, s.per_block * if s.least > 1 { 3 } else { 2 }, 0).collect().unwrap();
            let end = x.len();
            x.resize(end + 12 * SR, 0.0);
            let y = Channel::run(ChannelParams { snr_db: Some(s.need_db + s.level_db + 4.0), signal_power: block_power(s), clock_ppm: 30.0, seed: 100 + seed, ..Default::default() }, &x);
            let mut rx = StreamReceiver::new(true, kind == 2, None);
            rx.set_link(Some(SESSION));
            let (mut packet, mut block, mut done, mut n) = (0.0, 0.0, 0.0, 0);
            for (j, piece) in y.chunks(STEP / 2).enumerate() {
                let t = ((j + 1) * STEP / 2) as f64 / SR as f64;
                for e in hear(&mut rx, piece) {
                    match e {
                        StreamEvent::Rx(Event::Packet { .. }) => { packet = t; n += 1; }
                        StreamEvent::Rx(Event::Block { .. }) => block = t,
                        StreamEvent::Done(_) => done = t,
                        _ => {}
                    }
                }
            }
            let end = end as f64 / SR as f64;
            [packet - end, block - end, done - end, n as f64]
        });
        for (i, s) in l.iter().enumerate() {
            let col = |c: usize| { let mut v: Vec<f64> = rows[i * 6..i * 6 + 6].iter().map(|r| r[c]).collect(); v.sort_by(|a, b| a.total_cmp(b)); (v[3], v[5]) };
            println!("kind {kind} {:16} last packet {:5.2} ({:5.2})   last block {:5.2} ({:5.2})   'done' {:5.2} ({:5.2})   packets {:.0} of {}", s.modem,
                     col(0).0, col(0).1, col(1).0, col(1).1, col(2).0, col(2).1, col(3).0, s.per_block * if s.least > 1 { 3 } else { 2 });
        }
    }
    frames_told();
}

/// A frame on air: when the receiver says that something begins (Event::Hint: the partner must not start over it), and
/// when it has told the frame.
fn frames_told() {
    for (ultra, way, snr) in [(true, Way::Qpsk, -5.0), (true, Way::Qpsk, 0.0), (true, Way::Hop16, -7.0), (true, Way::Hop16, -5.0), (true, Way::Hop16, 0.0), (true, Way::Hop64, -10.0), (true, Way::Hop64, -5.0), (true, Way::Hop64, 0.0)].into_iter().chain([(Way::Fsk, -6.0), (Way::Fsk, -4.0), (Way::Fsk, 0.0), (Way::Qpsk, -4.0), (Way::Qpsk, 0.0), (Way::Hop16, -7.0), (Way::Hop16, -5.0), (Way::Hop16, 0.0), (Way::Hop16, 15.0), (Way::Hop64, -12.0), (Way::Hop64, -10.0), (Way::Hop64, -8.0), (Way::Hop64, -5.0), (Way::Hop64, 0.0)].map(|(w, s)| (false, w, s))) {
        let v = on_all_cores(16, |i| {
            let mut x = vec![0.0; SR * 3 + i * 777];
            let start = x.len() as f64 / SR as f64;
            x.extend(frame_in(&Frame::Ask { session: 77, id: i as u16, silent: 9 }, way, ultra));
            let end = x.len() as f64 / SR as f64;
            x.resize(x.len() + 6 * SR, 0.0);
            let y = Channel::run(ChannelParams { snr_db: Some(snr), signal_power: block_power(&ladders()[0][0]), clock_ppm: 30.0, seed: i as u64, ..Default::default() }, &x);
            let mut rx = StreamReceiver::new(true, ultra, None);
            rx.set_link(Some(77)); // (as in a link: a frame of repeated QPSK is told as soon as the tone ends)
            let (mut hint, mut told) = (f64::NAN, f64::NAN);
            for (j, piece) in y.chunks(STEP / 2).enumerate() {
                let t = ((j + 1) * STEP / 2) as f64 / SR as f64;
                for e in hear(&mut rx, piece) {
                    if hint.is_nan() && matches!(e, StreamEvent::Rx(Event::Hint { .. })) { hint = t - start; }
                    if told.is_nan() && matches!(e, StreamEvent::Rx(Event::Link { .. })) { told = t - end; }
                }
            }
            (hint, told)
        });
        let col = |f: &dyn Fn(&(f64, f64)) -> f64| { let mut c: Vec<f64> = v.iter().map(f).filter(|v| !v.is_nan()).collect(); c.sort_by(|a, b| a.total_cmp(b)); (c.len(), c.get(c.len() / 2).copied().unwrap_or(f64::NAN), c.last().copied().unwrap_or(f64::NAN)) };
        let (h, t) = (col(&|v| v.0), col(&|v| v.1));
        println!("{:13} at {snr} dB: seen to begin {} of 16, {:.2} s after its start (longest {:.2}); told {} of 16, {:.2} s after its end (longest {:.2})", way.modem(ultra), h.0, h.1, h.2, t.0, t.1, t.2);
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

/// What a station's own app holds besides its [`Station`].
struct Side {
    st: Station,
    rx: StreamReceiver,
    ear: Ear,
    /// the sound going out and where it is
    out: Option<(Vec<f64>, usize)>,
    /// its objects by id; the next packet of each by their size, and the bursts sent
    objects: BTreeMap<u16, Vec<u8>>,
    next: BTreeMap<(u16, usize), usize>,
    bursts: usize,
    /// received whole
    got: Vec<Vec<u8>>,
    done: Vec<(f64, Tell)>,
}

/// A room: the direct sound and 1/8 to 1/2 of its energy again as noise that falls 60 dB in `rt60` seconds, from 3 ms on.
fn room(x: &[f64], rt60: f64, seed: u64) -> Vec<f64> {
    let mut r = Rng::new(seed ^ 0x2004);
    let tail: Vec<f64> = (0..(rt60 * SR as f64) as usize).map(|i| if i < 144 { 0.0 } else { r.normal() * 10f64.powf(-3.0 * i as f64 / (rt60 * SR as f64)) }).collect();
    let g = ((0.125 + 0.375 * r.uniform()) / tail.iter().map(|v| v * v).sum::<f64>()).sqrt();
    let h: Vec<f64> = tail.iter().enumerate().map(|(i, v)| if i == 0 { 1.0 } else { v * g }).collect();
    through(x, &h)
}

/// x through the impulse response h.
fn through(x: &[f64], h: &[f64]) -> Vec<f64> {
    use rustfft::{num_complex::Complex64, FftPlanner};
    let n = (x.len() + h.len()).next_power_of_two();
    let mut p = FftPlanner::new();
    let spectrum = |v: &mut dyn Iterator<Item = f64>, p: &mut FftPlanner<f64>| {
        let mut z: Vec<Complex64> = v.map(|v| Complex64::new(v, 0.0)).collect();
        z.resize(n, Complex64::default());
        p.plan_fft_forward(n).process(&mut z);
        z
    };
    let s = spectrum(&mut h.iter().copied(), &mut p);
    let mut z = spectrum(&mut x.iter().copied(), &mut p);
    z.iter_mut().zip(&s).for_each(|(a, b)| *a *= b);
    p.plan_fft_inverse(n).process(&mut z);
    z[..x.len() + h.len()].iter().map(|v| v.re / n as f64).collect()
}

struct Talk { seconds: Option<f64>, bursts: usize, frames: usize, wrong: bool }

/// One object of `bytes` from A to B; seconds: from the link to "delivered".
fn talk(kind: u8, snr: f64, fade_db: f64, bytes: usize, seed: u64, trace: bool, rt60: f64, echo: &[f64]) -> Talk {
    let l = ladders()[kind as usize].clone();
    let cfg = Config { ladders: ladders(), ways: if std::env::args().any(|v| v == "fsk") { vec![[Way::Fsk; 3]; 2] } else { link::ways() }, turn_s: PAUSE_S, lead_s: 0.0, frame_s: frame_sound(&Frame::Bye { session: 1 }).len() as f64 / SR as f64, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
    let side = |name: &str, s: u64| Side { st: Station::new(name, cfg.clone(), seed * 2 + s), rx: StreamReceiver::new(true, kind == link::KIND_ULTRA, None), ear: Ear::default(), out: None,
                                           objects: BTreeMap::new(), next: BTreeMap::new(), bursts: 0, got: vec![], done: vec![] };
    let mut s = [side("A", 0), side("B", 1)];
    let mut r = Rng::new(seed ^ 0xA0D10);
    let turns: Vec<(f64, f64)> = (0..8).map(|_| ((0.3 + 1.4 * r.uniform()) / 12.0, r.uniform() * 6.283)).collect();
    let snr_at = |t: f64| snr + fade_db * turns.iter().map(|(w, a)| (w * t + a).sin()).sum::<f64>() / 2.0;
    // the noise is fixed (for the ladder's third step), the signal's level makes the SNR
    let sigma = noise_sigma(block_power(&l[2]), 0.0);
    let content = if bytes == 1 { phonon_core::filedata::wrap(link::texts_object(&[(7, TEXT.into())]).as_bytes(), "0000.txt", true, false, false) } else { file(bytes, seed) };
    let id = if bytes == 0 { link::text_id(7) } else { make_image_id(&[&content[..]]) };
    s[0].objects.insert(id, content.clone());
    if bytes == 0 { s[0].st.send_text(0.0, id); } else if bytes == 1 { s[0].st.send_words(0.0, id, content.len(), false); } else { s[0].st.send(0.0, id, content.len(), false); }
    s[0].st.call(0.0, "B", kind);
    let (mut linked, mut frames, mut bursts, mut card) = (None, 0, 0, f64::INFINITY);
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
                        Do::Send(f, way) => {
                            frames += 1;
                            side.out = Some((frame_in(&f, way, kind == link::KIND_ULTRA), 0));
                        }
                        Do::Text { way, .. } => {
                            bursts += 1;
                            let f: Vec<_> = link::text_frames(side.st.session(), 7, TEXT, 2).unwrap().iter().map(|f| f.to_bytes()).collect();
                            side.out = Some((TxStream::frames(&f, way, &TxParams::new(if kind == link::KIND_ULTRA { "ultra-room-fsk16" } else { "fsk16" }, None, None, None).unwrap()).unwrap().collect().unwrap().0, 0));
                        }
                        // (a session here has one object: nobody has a text to send beside another's)
                        Do::SendText(..) => unreachable!("one object in a session"),
                        Do::Data { id, packets, step, fresh } => {
                            bursts += 1;
                            let st = &l[step as usize];
                            let next = side.next.entry((id, st.symbol)).or_insert(0);
                            if fresh { *next = 0; }
                            let x = burst(&side.objects[&id], st, side.st.session(), *next, packets, side.bursts).collect().unwrap().0;
                            *next += packets;
                            side.bursts += 1;
                            // the clock error of the partner's sound card
                            side.out = Some((Channel::run(ChannelParams { clock_ppm: 30.0, ..Default::default() }, &x), 0));
                        }
                    }
                }
            }
            if let (Some((x, 0)), true) = (&mut side.out, rt60 > 0.0) { *x = room(x, rt60, seed); }
            if let (Some((x, 0)), false) = (&mut side.out, echo.is_empty()) { *x = through(x, echo); }
            if let Some((x, at)) = &mut side.out {
                let g = 10f64.powf(snr_at(now) / 20.0);
                let mut piece: Vec<f64> = x[*at..(*at + STEP).min(x.len())].iter().map(|v| v * g).collect();
                piece.resize(STEP, 0.0);
                *at += STEP;
                sound[i] = Some(piece);
            }
        }
        // what each hears: silence while it sends itself
        for i in 0..2 {
            let own = sound[i].is_some();
            let mut x = match (&sound[1 - i], own) { (Some(p), false) => p.clone(), _ => vec![0.0; STEP] };
            if !own { x.iter_mut().for_each(|v| *v += sigma * r.normal()); }
            let t = now + 0.1;
            let side = &mut s[i];
            side.rx.set_link(side.st.linked_session());
            side.rx.set_seek(side.st.seek());
            let ev = hear(&mut side.rx, &x);
            for e in &ev {
                match e {
                    StreamEvent::Rx(Event::Object { data, .. }) => side.got.push(data.clone()),
                    StreamEvent::Rx(Event::Link { frame, snr_db, .. }) if trace => println!("{t:7.1} {} heard {frame:?} at {:.1} dB, true {:.1}", side.st.name, snr_db.unwrap_or(f64::NAN), snr_at(t - 2.0)),
                    StreamEvent::Rx(Event::Repeat { .. }) | StreamEvent::Done(_) if trace => println!("{t:7.1} {} {}", side.st.name, if matches!(e, StreamEvent::Done(_)) { "transmission over" } else { "again" }),
                    _ => {}
                }
            }
            let memory = side.rx.memory.clone();
            for d in side.ear.hear(t, &ev, &memory, &mut side.st) {
                let Do::Tell(tell) = d else { panic!("only told") };
                if trace { println!("{t:7.1} {}    {tell:?}", side.st.name); }
                if let Tell::Ringing(_) = tell { card = t + 4.0; }
                if matches!(tell, Tell::Linked(_)) && linked.is_none() { linked = Some(t); }
                side.done.push((t, tell));
            }
        }
        if now >= card { s[1].st.answer(now); card = f64::INFINITY; }
        if let Some((t, tell)) = s[0].done.iter().find(|d| matches!(d.1, Tell::Delivered(_) | Tell::Lost | Tell::NoAnswer)) {
            let ok = matches!(tell, Tell::Delivered(_));
            return Talk { seconds: ok.then(|| t - linked.unwrap_or(0.0)), bursts, frames, wrong: ok && if bytes == 0 { s[1].ear.text(id) != Some(TEXT) } else { !s[1].got.contains(&content) } };
        }
    }
    Talk { seconds: None, bursts, frames, wrong: false }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("levels") => levels(),
        Some("latency") => latency(),
        Some("frame") => frames_told(),
        Some("session") => {
            let (kind, snr, fade, bytes, seeds): (u8, f64, f64, usize, usize) = (a[1].parse().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap(), a[5].parse().unwrap());
            // a room's measured impulse response (48 kHz f32), instead of a synthetic one
            let echo: Vec<f64> = a.iter().position(|v| v == "echo").map_or(vec![], |i| std::fs::read(&a[i + 1]).expect("the echo's file").chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64).collect());
            let rt60: f64 = a.iter().position(|v| v == "room").map_or(0.0, |i| a[i + 1].parse().unwrap());
            if a.get(6).is_some_and(|v| v == "trace") { println!("{:?} s", talk(kind, snr, fade, bytes, seeds as u64, true, rt60, &echo).seconds); return; }
            let v = on_all_cores(seeds, |i| talk(kind, snr, fade, bytes, i as u64, false, rt60, &echo));
            let mut t: Vec<f64> = v.iter().filter_map(|v| v.seconds).collect();
            t.sort_by(|a, b| a.total_cmp(b));
            println!("   seed:seconds {}", v.iter().enumerate().map(|(i, v)| format!("{i}:{:.0}", v.seconds.unwrap_or(f64::NAN))).collect::<Vec<_>>().join(" "));
            println!("kind {kind}, SNR {snr}, fade {fade} dB, room {rt60} s, {bytes} bytes: {} of {seeds} delivered; median {:.1} s, longest {:.1} s; bursts {:.1}, frames {:.1} a session; told wrongly {}",
                     t.len(), t.get(t.len() / 2).unwrap_or(&f64::NAN), t.last().unwrap_or(&f64::NAN), v.iter().map(|v| v.bursts).sum::<usize>() as f64 / seeds as f64,
                     v.iter().map(|v| v.frames).sum::<usize>() as f64 / seeds as f64, v.iter().filter(|v| v.wrong).count());
        }
        _ => println!("levels | latency | frame | session KIND SNR FADE_DB BYTES SEEDS [trace] [room RT60 | echo FILE] [fsk: frames of one kind]"),
    }
}
