//! The transmitter's tests. Each has its own Transmitter: they run in parallel (before
//! DECISIONS I2 the transmit state was one per process and they took turns).

use super::*;

fn file(t: &Transmitter, name: &str, modem: &str, data: &[u8]) {
    t.encode_file(data, name, false, modem, false).unwrap();
}

fn build(t: &Transmitter, o: BuildOptions) -> BuildReport {
    t.build(&o, &Station::new()).unwrap_or_else(|e| panic!("build: {e}"))
}

fn plain(modem: &str) -> BuildOptions {
    BuildOptions::new(modem)
}

fn build_sealed(t: &Transmitter, modem: &str, repair_pct: f64, passphrase: &str) -> Vec<Vec<u8>> {
    build(t, BuildOptions { repair_pct, passphrase: passphrase.into(), ..plain(modem) });
    t.tx().objects.clone()
}

/// C6a: building again with the same content and passphrase sends the same bytes (the
/// same image_id), whatever else changed; another passphrase or new content: new ones.
#[test]
fn sealed_content_kept_between_builds() {
    let t = Transmitter::new();
    let data: Vec<u8> = (0..5000u32).map(|i| (i * 13 % 251) as u8).collect();
    file(&t, "data.bin", "air-16qam", &data);
    let a = build_sealed(&t, "air-16qam", -1.0, "secret");
    assert!(ic::crypto::is_sealed(&a[0]));
    assert_eq!(build_sealed(&t, "air-16qam", 40.0, "secret"), a, "other repair: same sealed bytes");
    let other = build_sealed(&t, "air-16qam", -1.0, "other");
    assert_ne!(other, a, "another passphrase");
    assert!(!ic::crypto::is_sealed(&build_sealed(&t, "air-16qam", -1.0, "")[0]), "plain build");
    // (the cache holds the last sealed build: "other")
    assert_eq!(build_sealed(&t, "air-16qam", -1.0, "other"), other, "after a plain build");
    let id = |o: &Vec<Vec<u8>>| ic::packet::make_image_id(&o.iter().map(|v| v.as_slice()).collect::<Vec<_>>());
    assert_eq!(id(&build_sealed(&t, "air-16qam", 10.0, "other")), id(&other));
    file(&t, "data.bin", "air-16qam", &data);
    assert_ne!(build_sealed(&t, "air-16qam", -1.0, "other"), other, "new content: sealed again");
}

/// A signal being played plays to its end when new content is chosen and built
/// meanwhile (a picture's encoding finished after Build and Send: "signal_open first").
#[test]
fn new_content_does_not_stop_the_signal_being_played() {
    let t = Transmitter::new();
    let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
    file(&t, "a.bin", "air-16qam", &data);
    build(&t, plain("air-16qam"));
    let opened = t.open_signal("left", 0.8, false).unwrap();
    let mut got = t.read_signal(4800).unwrap().len() / 4;
    // other content, built: the player reads on
    file(&t, "b.bin", "narrow-bpsk", &data[..500]);
    got += t.read_signal(4800).unwrap().len() / 4;
    build(&t, plain("narrow-bpsk"));
    loop {
        let n = t.read_signal(48000).unwrap().len() / 4;
        if n == 0 {
            break;
        }
        got += n;
    }
    assert_eq!(got, opened.frames, "the first signal played to its end");
    // the next Send plays the new build
    assert_ne!(t.open_signal("left", 0.8, false).unwrap().frames, opened.frames);
}

#[test]
fn no_size_limit_by_modem_speed() {
    // E1: 2 MB on narrow-qpsk (the old limit of the slow modems: 1 MB) builds; only the
    // protocol's 255 objects refuse, with the most this modem carries in the message
    let t = Transmitter::new();
    let mut x = 0x2545_F491u32;
    let data: Vec<u8> = (0..2_000_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
    let o = t.encode_file(&data, "big.bin", false, "narrow-qpsk", false).unwrap();
    assert!(!o.size_text.as_deref().unwrap().contains("LARGE"), "{:?}", o.size_text);
    assert!(build(&t, plain("narrow-qpsk")).airtime > 3600.0);
    // 64 MB of noise (zeros would shrink in zlib) > 62.67 MB = 255 x 2048 x 120 B
    let mut x = 1u32;
    let huge: Vec<u8> = (0..64_000_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
    let e = t.encode_file(&huge, "huge.bin", false, "narrow-qpsk", false).err().unwrap().to_string();
    assert!(e.contains("too large") && e.contains("62.67 MB"), "{e}");
}

/// E2c: a build with FM compensation keeps its rescaling for Send (no second pass
/// over the whole signal); a build without FM drops it. (The signal made with the
/// kept value is the same: tx_stream::tests::known_fm_scale_gives_the_same_signal.)
#[test]
fn send_reuses_the_builds_fm_scale() {
    let t = Transmitter::new();
    let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
    file(&t, "d.bin", "narrow-bpsk", &data);
    for fm in [true, false] {
        build(&t, BuildOptions { fm_comp: fm, ..plain("narrow-bpsk") });
        assert_eq!(t.tx().snapshot().fm_scale.is_some(), fm);
        assert!(!t.signal_pcm16("both", 0.8, false).unwrap().is_empty());
    }
}

/// E6: an SSTV build keeps no signal; what is read (the whole-signal call here) is the
/// SSTV transmitter's signal, sample for sample, and as long as the build said.
#[test]
fn sstv_is_streamed() {
    let t = Transmitter::new();
    let m = ic::sstv::get_mode("robot-36").unwrap();
    let rgb: Vec<u8> = (0..m.width * m.height * 3).map(|i| (i % 251) as u8).collect();
    t.set_sstv("sstv-robot-36", rgb.clone()).unwrap();
    let plan = build(&t, plain("sstv-robot-36"));
    assert!(t.tx().analog_signal.is_empty() && t.tx().sstv_built);
    let want = ic::sstv::transmit(&rgb, m, FS as u32, true);
    assert_eq!((plan.airtime * FS).round() as usize, want.len());
    let got = t.signal_pcm16("both", 0.8, false).unwrap();
    let pcm: Vec<f64> = want.iter().map(|v| *v as f64 * 0.8).collect();
    assert_eq!(got, crate::pcm16_stereo(&pcm, "both"));
}

#[test]
fn analog_is_streamed() {
    let t = Transmitter::new();
    let (w, h) = (96, 64);
    let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 13 % 251) as u8).collect();
    t.set_analog(rgb.clone(), w, h, false, 80).unwrap();
    let plan = build(&t, plain("air-analog"));
    assert!(t.tx().analog_signal.is_empty() && t.tx().analog_built);
    let enc = ic::analog::encode(&ic::analog::image_to_groups(&rgb, w, h, false), w, h, false, 80).unwrap();
    let id = ic::analog::image_id(&enc.meta, &rgb, w, h);
    let want = ic::analog::transmit(enc, w, h, id).0;
    assert_eq!((plan.airtime * FS).round() as usize, want.len());
    let got = t.signal_pcm16("both", 0.8, false).unwrap();
    let pcm: Vec<f64> = want.iter().map(|v| v * 0.8).collect();
    assert_eq!(got, crate::pcm16_stereo(&pcm, "both"));
    // the modem list's time is the built one, also in grey at another detail (it was
    // always colour at 50 %)
    for (grey, q) in [(false, 80), (true, 20)] {
        t.set_analog(rgb.clone(), w, h, grey, q).unwrap();
        let listed = t.airtime("air-analog").unwrap();
        let built = build(&t, plain("air-analog")).airtime;
        assert!((listed - built).abs() < 1e-3, "grey {grey} q {q}");
    }
    // a digital build after it plays the digital signal, not the analog one
    file(&t, "data.bin", "air-16qam", &[7u8; 3000]);
    build(&t, plain("air-16qam"));
    assert!(!t.tx().analog_built && t.tx().analog.is_none());
}

#[test]
fn airtime_and_readers() {
    let t = Transmitter::new();
    let data: Vec<u8> = (0..9000u32).map(|i| (i * 7 % 251) as u8).collect();
    for modem in ["air-16qam", "narrow-bpsk", "fsk4", "ultra-qpsk"] {
        file(&t, "data.bin", modem, &data);
        let listed = t.airtime(modem).unwrap();
        let built = build(&t, plain(modem)).airtime;
        assert!((listed - built).abs() < 1e-3, "{modem}: listed {listed} s, built {built} s");
    }
    // a player reads a piece, a save and a whole-signal call run, the player goes on
    let frames = t.open_signal("both", 0.8, false).unwrap().frames;
    let mut got = t.read_signal(4800).unwrap().len() / 4;
    let path = std::env::temp_dir().join(format!("phonon_c5a_{}.wav", std::process::id()));
    let saved = t.save_signal(&path, "both", 0.8, false).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), saved.bytes);
    assert_eq!(saved.bytes, 44 + 2 * frames as u64);
    let _ = std::fs::remove_file(&path);
    assert_eq!(t.signal_pcm16("both", 0.8, false).unwrap().len(), 4 * frames);
    loop {
        let n = t.read_signal(48000).unwrap().len() / 4;
        if n == 0 {
            break;
        }
        got += n;
    }
    assert_eq!(got, frames, "the player read the whole signal");
    // a save that cannot be written leaves nothing and says why
    let bad = std::env::temp_dir().join("phonon_no_such_dir").join("x.wav");
    assert!(matches!(t.save_signal(&bad, "both", 0.8, false), Err(crate::Error::Io(_))));
}

/// DECISIONS I2: two transmitters are independent: one's content, build and signal being
/// played do not touch the other's (before I2 there was one per process).
#[test]
fn two_transmitters_are_independent() {
    let (a, b) = (Transmitter::new(), Transmitter::new());
    file(&a, "a.bin", "air-16qam", &[1u8; 4000]);
    file(&b, "b.bin", "narrow-bpsk", &[2u8; 300]);
    let ra = build(&a, plain("air-16qam"));
    assert!(matches!(b.open_signal("both", 1.0, false), Err(crate::Error::State(_))), "b was not built");
    let rb = build(&b, plain("narrow-bpsk"));
    assert_ne!(ra.airtime, rb.airtime);
    let fa = a.open_signal("both", 1.0, false).unwrap().frames;
    let fb = b.open_signal("both", 1.0, false).unwrap().frames;
    assert_eq!(fa, (ra.airtime * FS).round() as usize);
    assert_eq!(fb, (rb.airtime * FS).round() as usize);
}

/// Phonon's own transmission is never taken for an SSTV picture: this text message in
/// narrow-bpsk (the Kotlin lamp test's) once started a false Martin M2: the SSTV detector
/// passed two short windows of the robust 4-FSK header while the "leader" held no
/// 1900 Hz tone (sstv::find_vis, LEADER_MIN_TONE, 2026-12-11).
#[test]
fn own_text_transmission_is_not_sstv() {
    let t = Transmitter::new();
    t.encode_file(b"CQ de N0CALL", "message.txt", true, "narrow-bpsk", false).unwrap();
    build(&t, plain("narrow-bpsk"));
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    // the left channel of the 16-bit stereo frames
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let bb = phonon_core::sstv::Baseband::new(&x, 48000);
    assert_eq!(phonon_core::sstv::find_vis(&bb, 0.0), vec![], "an SSTV leader in Phonon's own signal");
}

/// Codec 3 end to end through the API: set_picture_av1 -> build -> the signal -> a
/// receiver -> its AV1 picture, exact and equal to the stream decoded at the sender.
#[test]
fn av1_picture_through_the_api() {
    let (w, h) = (128usize, 96usize);
    // (a gradient with a diagonal: something for the encoder to code)
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| {
        let (x, y) = (i % w, i / w);
        [(x * 2) as u8, (y * 2) as u8, if x == y { 255 } else { 40 }]
    }).collect();
    let t = Transmitter::new();
    let set = t.set_picture_av1(&rgb, w, h, 60.0, 2, false).unwrap();
    assert!(set.bytes > 0 && set.preview.as_ref().is_some_and(|p| !p.is_empty()), "{set:?}");
    assert!(t.airtime("air-16qam").unwrap() > 0.0);
    build(&t, plain("air-16qam"));
    {
        let tx = t.tx(); // (one guard: a second t.tx() in the same statement would wait for ever)
        assert_eq!((tx.codec, tx.layout.mode, tx.layout.rows), (phonon_core::packet::CODEC_AV1, 4, 2));
    }
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let r = Station::new().receiver();
    r.feed(&x);
    r.feed(&vec![0.0; 48000]);
    r.flush();
    while r.next_event().is_some() {}
    let pic = r.av1_picture().expect("an AV1 picture");
    assert!(pic.complete(), "rows exact: {}", pic.exact.iter().filter(|&&e| e).count());
    let sent = phonon_core::av1_picture::decode(&t.tx().objects.concat(), w, h, 2).unwrap();
    assert_eq!(pic.rgb, sent.rgb);
    assert!(!r.av1_png().is_empty());
}

/// Codec 3 cut short: a receiver that heard only the first half of the signal shows the
/// rows it is sure of, each equal to the sent picture's row, and no others.
#[test]
fn av1_picture_cut_short() {
    let (w, h) = (128usize, 192usize);
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| {
        let (x, y) = (i % w, i / w);
        [(x * 2) as u8, y as u8, ((x ^ y) & 0xFF) as u8]
    }).collect();
    let t = Transmitter::new();
    t.set_picture_av1(&rgb, w, h, 80.0, 3, false).unwrap();
    // depth 1: a block is one codeword, so half the signal is half the packets
    build(&t, BuildOptions { depth: 1, ..plain("air-16qam") });
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let r = Station::new().receiver();
    r.feed(&x[..x.len() / 2]);
    r.feed(&vec![0.0; 3 * 48000]);
    r.flush();
    let mut partials = 0;
    while let Some(e) = r.next_event() {
        partials += usize::from(e.kind() == "partial");
    }
    let pic = r.av1_picture().expect("an AV1 picture");
    let sent = phonon_core::av1_picture::decode(&t.tx().objects.concat(), w, h, 3).unwrap();
    let exact = pic.exact.iter().filter(|&&e| e).count();
    assert!(partials > 0 && exact > 0 && !pic.complete(), "partial events {partials}, exact rows {exact}");
    let w3 = w * 3;
    for y in (0..h).filter(|&y| pic.exact[y]) {
        assert_eq!(pic.rgb[y * w3..(y + 1) * w3], sent.rgb[y * w3..(y + 1) * w3], "row {y} marked exact");
    }
}

/// Layout 5 end to end: the preview is object 0 (a quarter-size stream of one strip, small,
/// with its own repair), the picture follows; received whole, the picture is the sender's.
#[test]
fn av1_picture_with_preview_through_the_api() {
    let (w, h) = (128usize, 96usize);
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| {
        let (x, y) = (i % w, i / w);
        [(x * 2) as u8, (y * 2) as u8, if x == y { 255 } else { 40 }]
    }).collect();
    let t = Transmitter::new();
    let set = t.set_picture_av1(&rgb, w, h, 60.0, 2, true).unwrap();
    assert_eq!(set.parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["preview", "picture"], "{set:?}");
    build(&t, plain("air-16qam"));
    let objects = {
        let tx = t.tx();
        assert_eq!((tx.codec, tx.layout.mode, tx.layout.rows, tx.layout.cols), (phonon_core::packet::CODEC_AV1, 5, 2, 1));
        tx.objects.clone()
    };
    assert_eq!(objects.len(), 2);
    // the preview: a valid stream of one strip at a quarter size, a few % of the picture
    let (pw, ph) = phonon_core::av1_picture::preview_size(w, h);
    assert!(phonon_core::av1_picture::decode(&objects[0], pw, ph, 1).unwrap().complete());
    assert!(objects[0].len() < objects[1].len() / 4, "preview {} B, picture {} B", objects[0].len(), objects[1].len());
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let r = Station::new().receiver();
    r.feed(&x);
    r.feed(&vec![0.0; 48000]);
    r.flush();
    while r.next_event().is_some() {}
    let pic = r.av1_picture().expect("an AV1 picture");
    assert!(pic.complete());
    assert_eq!(pic.rgb, phonon_core::av1_picture::decode(&objects[1], w, h, 2).unwrap().rgb);
}

/// A preview over the header's 8191 bytes at the lowest quality (a detailed 8K picture's; found by the author, 2026-12-29: "unknown
/// modem "preview's bytes 15515 does not fit the header"", and no sending): the picture goes without one.
#[test]
fn a_preview_too_large_for_the_header_is_left_out() {
    // noise in cells of 4 x 4, so that a quarter size keeps all of it
    let (w, h) = (1920usize, 1920usize);
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| {
        let cell = ((i % w / 4) + (i / w / 4) * w) as u32;
        [0, 1, 2].map(|c| phonon_core::hash::fmix32(cell * 3 + c) as u8)
    }).collect();
    assert!(phonon_core::av1_picture::encode_preview(&rgb, w, h, 100).unwrap().len() > phonon_core::header::MAX_FIRST as usize);
    let t = Transmitter::new();
    let set = t.set_picture_av1(&rgb, w, h, 1.0, 1, true).unwrap();
    assert_eq!(set.parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["picture"]);
    build(&t, plain("air-4096qam"));
    assert_eq!(t.tx().layout.mode, 4);
}

/// Layout 5 cut short: the preview (sent first, with repair) arrived, the picture did not
/// all: the rows that are not exact show the preview scaled up (near the picture, not
/// grey) and the exact rows stay the picture's own.
#[test]
fn av1_picture_with_preview_cut_short() {
    let (w, h) = (256usize, 384usize);
    // smooth (a preview can only show what a quarter size keeps)
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| {
        let (x, y) = (i % w, i / w);
        [x as u8, (y / 2) as u8, ((x + y) / 4) as u8]
    }).collect();
    let t = Transmitter::new();
    t.set_picture_av1(&rgb, w, h, 80.0, 3, true).unwrap();
    build(&t, BuildOptions { depth: 1, ..plain("air-16qam") });
    let objects = t.tx().objects.clone();
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let r = Station::new().receiver();
    r.feed(&x[..x.len() / 2]);
    r.feed(&vec![0.0; 3 * 48000]);
    r.flush();
    while r.next_event().is_some() {}
    let pic = r.av1_picture().expect("an AV1 picture");
    let sent = phonon_core::av1_picture::decode(&objects[1], w, h, 3).unwrap();
    assert!(!pic.complete(), "the cut lost nothing: {} B preview, {} B picture", objects[0].len(), objects[1].len());
    // the line on screen: where the exact rows end (the preview below)
    assert_eq!(r.av1_front(), pic.exact.iter().position(|&e| !e));
    let w3 = w * 3;
    let mut far = 0u64;
    let mut n = 0u64;
    for y in 0..h {
        let row = &pic.rgb[y * w3..(y + 1) * w3];
        if pic.exact[y] {
            assert_eq!(row, &sent.rgb[y * w3..(y + 1) * w3], "row {y} marked exact");
        } else {
            far += row.iter().zip(&rgb[y * w3..(y + 1) * w3]).map(|(a, b)| (*a as i64 - *b as i64).unsigned_abs()).sum::<u64>();
            n += w3 as u64;
        }
    }
    assert!(n > 0);
    // mid-grey would be ~50 away on average here; the preview scaled up a few
    assert!(far / n < 12, "rows not exact: {} away from the picture on average", far / n);
}

/// A sealed AV1 picture goes whole as a real .avif inside the sealed file; the receiver
/// opens it with the passphrase and the core decodes the .avif (DECISIONS E9).
#[test]
fn av1_picture_sealed_as_avif() {
    let (w, h) = (96usize, 64usize);
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 2) as u8, (i / w * 3) as u8, 90]).collect();
    let t = Transmitter::new();
    t.set_picture_av1(&rgb, w, h, 70.0, 4, true).unwrap();
    build(&t, BuildOptions { passphrase: "pw".into(), ..plain("air-16qam") });
    assert_eq!(t.tx().codec, phonon_core::packet::CODEC_FILE);
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let r = Station::new().receiver();
    r.feed(&x);
    r.feed(&vec![0.0; 48000]);
    r.flush();
    while r.next_event().is_some() {}
    let dir = std::env::temp_dir().join(format!("phonon_av1_sealed_{}", std::process::id()));
    let info = r.file_info(&dir, "pw");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((info.complete, info.image, info.name.as_deref()), (Some(true), Some(true), Some("picture.avif")), "{info:?}");
    assert!(phonon_core::av1_picture::is_avif(&r.file_bytes()));
    let png = r.file_avif_png();
    assert!(!png.is_empty(), "the core decodes the received .avif");
    let (dw, dh, back) = phonon_core::av1_picture::decode_avif(&r.file_bytes()).unwrap();
    assert_eq!((dw, dh), (w, h));
    let err = back.iter().zip(&rgb).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
    assert!(err < 40, "a decoded pixel {err} away from the original");
}

/// Black specks and boxes on paper that gets darker to the right, as RGB (specks: without
/// them the picture is a few packets, and a cut signal still has them all).
fn document(w: usize, h: usize) -> Vec<u8> {
    (0..w * h).flat_map(|i| {
        let (x, y) = (i % w, i / w);
        let paper = 230 - 100 * x / w;
        [(if (x / 3 + y / 5) % 8 == 0 || (x * 7919 ^ y * 10473) % 13 == 0 { paper / 3 } else { paper }) as u8; 3]
    }).collect()
}

/// Codec 4 end to end through the API, received whole, and cut short: only exact rows shown.
#[test]
fn bilevel_picture_through_the_api() {
    use phonon_core::bilevel_picture::{decode, Threshold};
    let (w, h) = (160usize, 200usize);
    let t = Transmitter::new();
    let set = t.set_picture_bilevel(&document(w, h), w, h, Threshold::default(), 4).unwrap();
    assert!(set.bytes > 0 && set.preview.as_ref().is_some_and(|p| !p.is_empty()), "{set:?}");
    assert!(t.airtime("air-16qam").unwrap() > 0.0);
    build(&t, BuildOptions { depth: 1, ..plain("air-16qam") });
    let sent = {
        let tx = t.tx();
        assert_eq!((tx.codec, tx.layout.mode, tx.layout.rows), (phonon_core::packet::CODEC_BILEVEL, 4, 4));
        decode(&tx.objects.concat(), w, h, 4).unwrap()
    };
    assert!(sent.rgb.contains(&0) && sent.rgb.contains(&255));
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    for part in [x.len(), x.len() * 6 / 10] {
        let r = Station::new().receiver();
        r.feed(&x[..part]);
        r.feed(&vec![0.0; 3 * 48000]);
        r.flush();
        while r.next_event().is_some() {}
        let pic = r.av1_picture().expect("a black-and-white picture");
        assert_eq!(pic.complete(), part == x.len());
        let exact = pic.exact.iter().filter(|&&e| e).count();
        assert!(exact > 0, "no rows from {part} of {} samples", x.len());
        for y in (0..h).filter(|&y| pic.exact[y]) {
            assert_eq!(pic.rgb[y * w * 3..(y + 1) * w * 3], sent.rgb[y * w * 3..(y + 1) * w * 3], "row {y}");
        }
        assert!(!r.av1_png().is_empty());
    }
}

/// A sealed black-and-white picture goes whole as a .jb2 inside the sealed file (DECISIONS E12).
#[test]
fn bilevel_picture_sealed_as_jb2() {
    use phonon_core::bilevel_picture::{threshold, Threshold};
    let (w, h) = (96usize, 64usize);
    let rgb = document(w, h);
    let t = Transmitter::new();
    t.set_picture_bilevel(&rgb, w, h, Threshold::default(), 4).unwrap();
    build(&t, BuildOptions { passphrase: "pw".into(), ..plain("air-16qam") });
    assert_eq!(t.tx().codec, phonon_core::packet::CODEC_FILE);
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    let r = Station::new().receiver();
    r.feed(&x);
    r.feed(&vec![0.0; 48000]);
    r.flush();
    while r.next_event().is_some() {}
    let dir = std::env::temp_dir().join(format!("phonon_jb2_sealed_{}", std::process::id()));
    let info = r.file_info(&dir, "pw");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((info.complete, info.image, info.name.as_deref()), (Some(true), Some(true), Some("picture.jb2")), "{info:?}");
    assert_eq!(phonon_core::jbig2::from_file(&r.file_bytes(), w * h), Some(threshold(&rgb, w, h, Threshold::default())));
    assert!(!r.file_avif_png().is_empty(), "the core shows the received .jb2");
}

/// The M-FSK family through the API (step 2b-2): a text with fsk16 -> its airtime -> the
/// signal -> a receiver -> the same bytes, its preamble's band 500-2500 Hz for the waterfall,
/// no "repeat" after it.
/// fsk16 only: fsk64 / fsk256 blocks last 12 / 36 s, and the core's tests cover them.
#[test]
fn mfsk_text_through_the_api() {
    let data = b"CQ de N0CALL via fsk16".to_vec();
    let t = Transmitter::new();
    t.encode_file(&data, "message.txt", true, "fsk16", false).unwrap();
    let air = t.airtime("fsk16").unwrap();
    build(&t, plain("fsk16"));
    let pcm = t.signal_pcm16("both", 0.8, false).unwrap();
    let x: Vec<f64> = pcm.chunks_exact(4).map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    // the airtime the list shows is the signal's length (within the lead-in and fades)
    assert!((x.len() as f64 / 48000.0 - air).abs() < 0.5, "airtime {air} s, signal {} s", x.len() as f64 / 48000.0);
    let r = Station::new().receiver();
    r.feed(&x);
    r.feed(&vec![0.0; 48000]);
    r.flush();
    let mut bands = vec![];
    while let Some(e) = r.next_event() {
        // its repair block after "done" is no repeat (RX-37: the apps said "Already received")
        assert_ne!(e.kind(), "repeat");
        if let crate::receiver::RxEvent::Preamble { band: Some(b), .. } = e {
            bands.push(b);
        }
    }
    assert!(!bands.is_empty() && bands.iter().all(|b| *b == [500.0, 2500.0]), "{bands:?}");
    // the file unpacked as the apps do it (file_info), then its bytes
    let dir = std::env::temp_dir().join(format!("phonon_mfsk_text_{}", std::process::id()));
    let info = r.file_info(&dir, "");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((info.complete, info.text), (Some(true), Some(true)), "{info:?}");
    assert_eq!(r.file_bytes(), data);
}

/// Bytes zlib cannot shorten.
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x2545_F491u32;
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect()
}

/// Audit a3-R1: a plain file is cut for the error correction chosen (PROTOCOL 11.1: at most 2048
/// symbols in an object), as a sealed one; the airtime list counts that same cut, before and after
/// a build with another code; the file is received whole.
#[test]
fn a_file_is_cut_for_the_code_chosen() {
    let t = Transmitter::new();
    let data = noise(280_000);
    file(&t, "data.bin", "air-4096qam", &data);
    // (symbols of 156, 113 and 209 bytes; the default, a stronger and a weaker code)
    for (fec, parts) in [("ldpc12", 2), ("auto", 1), ("ldpc", 1), ("ldpc12", 2)] {
        let listed = t.airtime_with("air-4096qam", fec, 0, -1.0).unwrap();
        let r = build(&t, BuildOptions { fec: fec.into(), ..plain("air-4096qam") });
        assert!((listed - r.airtime).abs() < 1e-3, "{fec}: listed {listed} s, built {} s", r.airtime);
        assert_eq!(r.rows.len(), parts, "{fec}");
        assert!(r.rows.iter().all(|row| row.2 <= ic::filedata::MAX_OBJECT_SYMBOLS), "{fec}: {:?}", r.rows);
        assert_eq!(t.tx().layout.width as usize, parts, "{fec}");
    }
    let mut x: Vec<f64> = t.signal_pcm16("both", 0.8, false).unwrap().chunks_exact(4)
        .map(|f| i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0).collect();
    x.extend(vec![0.0; 48_000]);
    let r = Station::new().receiver();
    r.feed(&x);
    r.flush();
    while r.next_event().is_some() {}
    // (file_info opens the file and saves it: into a folder of this test's own)
    let dir = std::env::temp_dir().join(format!("phonon_cut_{}", std::process::id()));
    r.file_info(&dir, "");
    let saved = std::fs::read(dir.join("data.bin"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(r.file_bytes() == data && saved.unwrap() == data, "the file came whole");
}

/// Audit a3-4: a file of more blocks than the header counts is refused with words, by the build and
/// by the airtime list; a longer block carries it.
#[test]
fn too_many_blocks_are_refused_with_words() {
    let t = Transmitter::new();
    file(&t, "data.bin", "ultra-4096qam", &noise(4_000_000));
    let o = |depth| BuildOptions { fec: "ldpc12".into(), depth, repair_pct: 100.0, ..plain("ultra-4096qam") };
    let e = t.build(&o(1), &Station::new()).unwrap_err().to_string();
    assert!(e.contains("at most 65535") && e.contains("longer block"), "{e}");
    assert_eq!(t.airtime_with("ultra-4096qam", "ldpc12", 1, 100.0).unwrap_err().to_string(), e);
    assert!(build(&t, o(4)).airtime > 3600.0);
}

/// Audit a3-4: pictures no receiver takes (PROTOCOL 16.3) are refused when they are chosen.
#[test]
fn impossible_pictures_are_refused() {
    let t = Transmitter::new();
    let tile = |width, height| Layout { mode: 1, width, height, cols: 1, rows: 1 };
    for l in [tile(8193, 10), tile(8000, 8000), tile(0, 0), Layout { mode: 9, ..tile(64, 48) }] {
        assert!(t.set_picture(l, vec![vec![1; 50]], vec![1; 50]).is_err(), "{l:?}");
    }
    assert!(t.set_picture(tile(64, 48), vec![vec![1; 50]], vec![1; 50]).is_ok());
    assert!(t.set_analog(vec![0; 8193 * 16 * 3], 8193, 16, true, 50).is_err());
}
