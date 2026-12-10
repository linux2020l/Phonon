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
    // 60 MB of noise (zeros would shrink in zlib) > 59.01 MB = 255 x 2048 x 113 B
    let mut x = 1u32;
    let huge: Vec<u8> = (0..60_000_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
    let e = t.encode_file(&huge, "huge.bin", false, "narrow-qpsk", false).err().unwrap().to_string();
    assert!(e.contains("too large") && e.contains("59.01 MB"), "{e}");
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
