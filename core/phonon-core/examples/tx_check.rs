//! The transmitter's checks for the stability plan E (transmitters):
//!
//!   cargo run --release -p phonon-core --example tx_check -- hash OUT.txt
//!       one line per case (every digital modem x content x variant): the hash of the
//!       samples' bits and of the timeline. Two runs, before and after a transmitter
//!       change that must not change the audio, give the same file (`fc` / `diff`).
//!   cargo run --release -p phonon-core --example tx_check -- bench
//!       TxStream::new (the plan: what Send waits for) and reading the audio, timed
//!       for big contents; heap per case with PHONON_HEAP=1 is not counted here.
//!   cargo run --release -p phonon-core --example tx_check -- analog OUT.txt
//!       the analog line scan (E5): one hash line per picture case (the same file before
//!       and after a change that must not change the audio), then a 2048 x 2048 picture
//!       timed: encode, the signal, reading it, and the heap's peak above the start.
//!       A third argument WAV saves that picture's signal (for the receiver's memory:
//!       PHONON_HEAP=1 stream_regress run OUT.json WAV).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use phonon_core::header::{self, Layout};
use phonon_core::tx::{self, TxParams};
use phonon_core::tx_stream::TxStream;

/// FNV-1a over 64-bit words.
fn fnv(h: &mut u64, word: u64) {
    for b in word.to_le_bytes() {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

/// Counts the heap in use and its peak (for the analog case's memory).
struct Counting;
static HEAP: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { std::alloc::System.alloc(l) };
        let now = HEAP.fetch_add(l.size(), Ordering::Relaxed) + l.size();
        PEAK.fetch_max(now, Ordering::Relaxed);
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(p, l) };
        HEAP.fetch_sub(l.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn obj(n: usize, s: usize) -> Vec<u8> {
    // noise-like bytes (a pattern would make every codeword alike)
    let mut x = 0x2545_F491u32 ^ (s as u32).wrapping_mul(0x9E37_79B9);
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect()
}

fn hash(out: &str) {
    // (EXPERIMENT: cut evenly, the last object the rest: the header says no more, packet::Contents)
    let contents: Vec<(&str, Vec<Vec<u8>>, Layout)> = vec![
        ("raw", vec![obj(3000, 0)], Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 }),
        ("file", vec![obj(3734, 1), obj(3734, 2), obj(3732, 3)], Layout { mode: 3, width: 3, height: 0, cols: 1, rows: 1 }),
        ("hybrid", vec![obj(700, 4), obj(4000, 5), obj(4000, 6), obj(4000, 7), obj(3997, 8)],
         Layout { mode: 2, width: 640, height: 480, cols: 2, rows: 2 }),
        ("tiles", vec![obj(2600, 9), obj(2600, 10), obj(2600, 11), obj(2597, 12)],
         Layout { mode: 1, width: 640, height: 480, cols: 2, rows: 2 }),
        // a short text's size (one packet): the short-content policies (DECISIONS D3,
        // tx::one_codeword); since TX-21, listed after the older cases
        ("short", vec![obj(35, 13)], Layout { mode: 3, width: 1, height: 0, cols: 1, rows: 1 }),
    ];
    let modems: Vec<String> = header::MODEM_IDS.iter().flatten()
        .filter(|m| !phonon_core::analog::is_analog(m) && !phonon_core::jscc::is_neural(m)).map(|m| m.to_string()).collect();
    let mut lines = Vec::new();
    let mut case = |modem: &str, what: &str, refs: &[&[u8]], l: &Layout, variants: &[(usize, f64, bool, Option<&str>)]| {
        for &(more, lead, fm, fec) in variants {
            let mut p = TxParams::new(modem, fec, None, None).unwrap();
            p.lead_in_s = lead;
            p.fm_emphasis_comp = fm;
            let codec = if l.mode == 3 { 2 } else { 1 }; // a file, or WebP
            let s = TxStream::new(refs, l, codec, &p, more, tx::MORE_FRACTION).unwrap();
            let (sig, timeline) = s.collect().unwrap();
            let (mut hs, mut ht) = (0xCBF2_9CE4_8422_2325u64, 0xCBF2_9CE4_8422_2325u64);
            sig.iter().for_each(|x| fnv(&mut hs, x.to_bits()));
            for b in &timeline {
                for v in [b.start, b.end, b.block, b.segment] {
                    fnv(&mut ht, v as u64);
                }
                b.packets.iter().chain(&b.n_source).for_each(|&(o, e)| { fnv(&mut ht, o as u64); fnv(&mut ht, e as u64) });
            }
            let line = format!("{modem:22} {what:6} more {more} lead {lead} fm {fm:5} fec {:4} samples {:9} signal {hs:016x} timeline {ht:016x}",
                               fec.unwrap_or("auto"), sig.len());
            println!("{line}");
            lines.push(line);
        }
    };
    for modem in &modems {
        let ultra = modem.starts_with("ultra-");
        for (what, objs, l) in &contents {
            let refs: Vec<&[u8]> = objs.iter().map(|o| o.as_slice()).collect();
            // (more round, lead-in s, FM compensation, fec)
            let mut variants = vec![(0usize, 0.0, false, None), (1, 0.0, false, None)];
            if !ultra {
                variants.push((0, 1.5, true, None));
            }
            case(modem, what, &refs, l, &variants);
        }
    }
    // the M-FSK modems (not in MODEM_IDS; since TX-23, after the older lines): a one-packet
    // content (long block) and a text the apps send that fits a short record (short block,
    // PROTOCOL 19.5); the big contents would be hours of audio on fsk256. The ultrasonic
    // ones (TX-24, after them) without the lead-in / FM variant, as the ultra OFDM modems.
    let text = phonon_core::filedata::wrap("Привіт, світ".as_bytes(), "message.txt", true, false, false);
    let file1 = Layout { mode: 3, width: 1, height: 0, cols: 1, rows: 1 };
    for (modem, _, _) in phonon_core::mfsk::MODEMS {
        let mut variants = vec![(0usize, 0.0, false, None), (1, 0.0, false, None)];
        if !modem.starts_with("ultra-") {
            variants.push((0, 1.5, true, None));
        }
        for (what, o) in [("short", obj(35, 13)), ("text", text.clone())] {
            case(modem, what, &[&o], &file1, &variants);
        }
    }
    std::fs::write(out, lines.join("\n") + "\n").unwrap();
    eprintln!("{} cases -> {out}", lines.len());
}

fn bench() {
    // (modem, content bytes, FM compensation, seconds of audio to read)
    let cases = [("air-16qam", 8_000_000usize, false, 120.0), ("air-4096qam", 8_000_000, false, 120.0),
                 ("narrow-bpsk", 1_000_000, false, 120.0), ("narrow-bpsk", 1_000_000, true, 120.0),
                 ("ultra-qpsk", 1_000_000, false, 60.0), ("fsk4", 100_000, false, 120.0)];
    for (modem, size, fm, read_s) in cases {
        let p0 = TxParams::new(modem, None, None, None).unwrap();
        // a file of `size` bytes, cut as filedata cuts it (255 objects at most)
        let per = phonon_core::filedata::MAX_OBJECT_SYMBOLS * p0.symbol_size();
        let n = size.div_ceil(per);
        let objs: Vec<Vec<u8>> = (0..n).map(|i| obj(size.div_ceil(n).min(size - i * size.div_ceil(n)), i)).collect();
        let refs: Vec<&[u8]> = objs.iter().map(|o| o.as_slice()).collect();
        let l = Layout { mode: 3, width: n as u16, height: 0, cols: 1, rows: 1 };
        let mut p = p0.clone();
        p.fm_emphasis_comp = fm;
        let t = Instant::now();
        let mut s = TxStream::new(&refs, &l, 2, &p, 0, tx::MORE_FRACTION).unwrap();
        let new_s = t.elapsed().as_secs_f64();
        if let Some(k) = s.fm_scale() {
            // what Send costs when Build kept the FM rescaling (E2c)
            let t = Instant::now();
            let _ = TxStream::new_with_fm_scale(&refs, &l, 2, &p, 0, tx::MORE_FRACTION, Some(k)).unwrap();
            println!("{modem:12} with the build's FM scale: new {:.3} s", t.elapsed().as_secs_f64());
        }
        let total = s.total_samples() as f64 / 48000.0;
        let want = ((read_s * 48000.0) as usize).min(s.total_samples());
        let t = Instant::now();
        let mut got = 0;
        let mut longest = 0.0f64;
        while got < want {
            let t1 = Instant::now();
            let c = s.read(4800).unwrap();          // 100 ms pieces, as a player asks
            longest = longest.max(t1.elapsed().as_secs_f64());
            if c.is_empty() {
                break;
            }
            got += c.len();
        }
        let read = t.elapsed().as_secs_f64();
        println!("{modem:12} {:>6} kB fm {fm:5}: airtime {:7.1} min, new {new_s:6.3} s, read {:5.0}x real time ({:.1} s of audio), longest 100 ms read {:.1} ms",
                 size / 1000, total / 60.0, got as f64 / 48000.0 / read, got as f64 / 48000.0, longest * 1000.0);
    }
}

/// A test picture: smooth gradients plus a little noise (DCT detail in every segment).
fn picture(w: usize, h: usize) -> Vec<u8> {
    let mut x = 0x1234_5678u32;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for i in 0..w {
            for c in 0..3 {
                x ^= x << 13; x ^= x >> 17; x ^= x << 5;
                let v = (i * 255 / w.max(1) + y * 97 / h.max(1) + c * 60) % 256;
                rgb.push((v as i32 + (x % 17) as i32 - 8).clamp(0, 255) as u8);
            }
        }
    }
    rgb
}

/// The analog signal as the apps send it (one function, so the bench and the hash see
/// the same path before and after E5).
fn analog_signal(rgb: &[u8], w: usize, h: usize, grey: bool, q: u32) -> Vec<f64> {
    use phonon_core::analog;
    let enc = analog::encode(&analog::image_to_groups(rgb, w, h, grey), w, h, grey, q).unwrap();
    let id = analog::image_id(&enc.meta, rgb, w, h);
    analog::transmit(enc, w, h, id).0
}

fn analog(out: &str, wav: Option<&str>) {
    use phonon_core::analog;
    let mut lines = vec![];
    for (w, h, grey, q) in [(64, 48, false, 100), (33, 17, true, 37), (640, 480, false, 50), (100, 75, true, 100),
                            (320, 240, false, 1), (47, 200, false, 80)] {
        let rgb = picture(w, h);
        let sig = analog_signal(&rgb, w, h, grey, q);
        let mut hs = 0xcbf2_9ce4_8422_2325u64;
        for v in &sig {
            fnv(&mut hs, v.to_bits());
        }
        lines.push(format!("{w}x{h} grey {grey} q {q}: {} samples, {hs:016x}", sig.len()));
    }
    std::fs::write(out, lines.join("
") + "
").unwrap();
    println!("{}", lines.join("
"));
    let (w, h, q) = (2048, 2048, 100);
    let rgb = picture(w, h);
    let base = HEAP.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let t = Instant::now();
    let enc = analog::encode(&analog::image_to_groups(&rgb, w, h, false), w, h, false, q).unwrap();
    let id = analog::image_id(&enc.meta, &rgb, w, h);
    let t_enc = t.elapsed().as_secs_f64();
    let enc_peak = PEAK.load(Ordering::Relaxed) - base;
    let kept = HEAP.load(Ordering::Relaxed) - base;
    // as the apps send it since E5: the encoded picture kept, the signal read in 100 ms
    // pieces as a player asks (the whole signal is never made)
    let enc = std::sync::Arc::new(enc);
    PEAK.store(HEAP.load(Ordering::Relaxed), Ordering::Relaxed);
    let t = Instant::now();
    let mut s = analog::AnalogStream::new(analog::MODEM, enc.clone(), w, h, id);
    let t_new = t.elapsed().as_secs_f64();
    let (mut got, mut longest) = (0usize, 0.0f64);
    let t = Instant::now();
    loop {
        let t1 = Instant::now();
        let c = s.read(4800);
        longest = longest.max(t1.elapsed().as_secs_f64());
        if c.is_empty() {
            break;
        }
        got += c.len();
    }
    let t_read = t.elapsed().as_secs_f64();
    let stream_peak = PEAK.load(Ordering::Relaxed) - base;
    drop(s);
    // the whole signal at once (transmit), for comparison
    let enc = std::sync::Arc::try_unwrap(enc).ok().unwrap();
    PEAK.store(HEAP.load(Ordering::Relaxed), Ordering::Relaxed);
    let t = Instant::now();
    let (sig, _) = analog::transmit(enc, w, h, id);
    let t_sig = t.elapsed().as_secs_f64();
    let sig_peak = PEAK.load(Ordering::Relaxed) - base;
    println!("{w}x{h} colour q {q}: {:.1} s of audio; encode {t_enc:.2} s (peak +{} MB, kept {} MB)",
             sig.len() as f64 / 48000.0, enc_peak >> 20, kept >> 20);
    println!("  streamed: new {:.1} ms, read {:.0}x real time, longest 100 ms read {:.1} ms, peak +{} MB (incl. the kept picture)",
             t_new * 1000.0, got as f64 / 48000.0 / t_read, longest * 1000.0, stream_peak >> 20);
    println!("  whole signal: {t_sig:.2} s (peak +{} MB)", sig_peak >> 20);
    if let Some(path) = wav {
        std::fs::write(path, phonon_core::wav::write(&sig, 48000, "both")).unwrap();
        println!("  saved {path}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("hash") if args.len() == 2 => hash(&args[1]),
        Some("bench") => bench(),
        Some("analog") if args.len() >= 2 => analog(&args[1], args.get(2).map(|s| s.as_str())),
        _ => eprintln!("usage: tx_check hash OUT.txt | bench | analog OUT.txt [WAV]"),
    }
}
