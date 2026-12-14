//! dav1d through av1.rs: whole pictures, refusals, the size cap, Phonon's keep-partial
//! patch (the guard below) and random damage (never a crash). The AV1 streams are made
//! here by rav1e from samples/test_card.png (no binary AV1 file in the repository).

use phonon_core::av1::{decode, Layout, Planes};
use rav1e::prelude::*;

const W: usize = 640;
const H: usize = 480;

/// samples/test_card.png as YUV 4:4:4 (BT.601, full range). A synthetic gradient was
/// tried first: the decoder never noticed damage in it, and the guard tested nothing; on
/// the test card it notices ~40 % of lost packets (photos 10-45 %).
fn picture() -> [Vec<u8>; 3] {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/test_card.png");
    let mut r = png::Decoder::new(std::fs::File::open(path).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!((info.width as usize, info.height as usize), (W, H));
    let ch = buf.len() / (W * H);
    let mut planes = [vec![0u8; W * H], vec![0u8; W * H], vec![0u8; W * H]];
    for i in 0..W * H {
        let (r, g, b) = (buf[i * ch] as f32, buf[i * ch + 1] as f32, buf[i * ch + 2] as f32);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        for (k, v) in [y, (b - y) / 1.772 + 128.0, (r - y) / 1.402 + 128.0].into_iter().enumerate() {
            planes[k][i] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    planes
}

/// The picture as an AV1 still (raw OBUs), rav1e at speed 6, one thread, one tile.
fn stream() -> Vec<u8> {
    let cfg = Config::new().with_threads(1).with_encoder_config(EncoderConfig {
        width: W, height: H, bit_depth: 8, chroma_sampling: ChromaSampling::Cs444,
        pixel_range: PixelRange::Full, still_picture: true, quantizer: 100, min_quantizer: 100,
        bitrate: 0, speed_settings: SpeedSettings::from_preset(6), ..Default::default()
    });
    let mut ctx: Context<u8> = cfg.new_context().unwrap();
    let mut f = ctx.new_frame();
    for (k, src) in picture().iter().enumerate() {
        let mut p = f.planes[k].mut_slice(Default::default());
        for (r, row) in p.rows_iter_mut().take(H).enumerate() {
            row[..W].copy_from_slice(&src[r * W..(r + 1) * W]);
        }
    }
    ctx.send_frame(f).unwrap();
    ctx.flush();
    let mut out = Vec::new();
    loop {
        match ctx.receive_packet() {
            Ok(mut p) => out.append(&mut p.data),
            Err(EncoderStatus::Encoded) => continue,
            Err(EncoderStatus::LimitReached) => break,
            Err(e) => panic!("{e:?}"),
        }
    }
    out
}

/// Rows of Y equal in both pictures, counted from the top.
fn same_rows(a: &Planes, b: &Planes) -> usize {
    (0..a.height).take_while(|&r| a.y[r * a.width..(r + 1) * a.width] == b.y[r * b.width..(r + 1) * b.width]).count()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let m = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    10.0 * (255.0f64.powi(2) / m.max(1e-9)).log10()
}

/// A tiny deterministic generator for the damage tests.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn whole_picture_decodes() {
    let s = stream();
    let a = decode(&s, false, W * H).expect("a whole stream decodes");
    assert_eq!((a.width, a.height, a.layout), (W, H, Layout::I444));
    let q = psnr(&a.y, &picture()[0]);
    assert!(q > 28.0, "Y PSNR {q:.1} dB");
    eprintln!("stream {} B, Y PSNR {q:.1} dB", s.len());
    // (assert! rather than assert_eq!: a failure would print every pixel)
    assert!(decode(&s, false, W * H) == Some(a.clone()), "decoding is deterministic");
    assert!(decode(&s, true, W * H) == Some(a.clone()), "keep_partial changes nothing on a whole stream");
    assert_eq!(a.to_rgb().len(), W * H * 3);
}

#[test]
fn refuses_cleanly() {
    let s = stream();
    assert!(decode(&[], true, W * H).is_none(), "empty");
    let mut rng = Rng(7);
    let garbage: Vec<u8> = (0..2000).map(|_| rng.next() as u8).collect();
    assert!(decode(&garbage, true, W * H).is_none(), "random bytes");
    assert!(decode(&s[..s.len() / 2], true, W * H).is_none(), "a cut stream (its OBU sizes do not fit)");
    assert!(decode(&s, false, W * H - 1).is_none(), "larger than the cap");
}

/// GUARD of Phonon's dav1d patch (DECISIONS E8, core/third_party/dav1d/README.md): a
/// stream that dav1d refuses as damaged must still give a picture with keep_partial. If
/// this fails, dav1d was built without keep-partial.patch: rebuild it with build.py, never
/// drop the patch.
///
/// Not every damage is noticed by the decoder (lost bytes may parse as valid symbols and
/// give a picture with wrong rows: the caller finds the exact rows by two fillers, never
/// by the decoder's error), so the test looks among holes of lost packets (50 packets, the
/// first kept) for the ones refused without the flag: on photos 15-45 % of such holes.
#[test]
fn keep_partial_patch_is_in() {
    let s = stream();
    let whole = decode(&s, false, W * H).unwrap();
    let sym = s.len().div_ceil(50);
    let mut rng = Rng(99);
    let mut checked = 0;
    for _ in 0..100 {
        let mut d = s.clone();
        let k = 1 + rng.below(49);
        for b in &mut d[k * sym..((k + 1) * sym).min(s.len())] {
            *b = 0;
        }
        if decode(&d, false, W * H).is_some() {
            continue; // the decoder did not notice this damage
        }
        let part = decode(&d, true, W * H).expect(
            "dav1d without Phonon's keep-partial patch: run core/third_party/dav1d/build.py (README.md there)");
        assert_eq!((part.width, part.height), (W, H));
        assert!(same_rows(&part, &whole) < H, "a damaged frame cannot be whole");
        checked += 1;
    }
    assert!(checked >= 5, "only {checked} of 100 holes refused without keep_partial: the guard tests too little");
}

/// Random damage (zeros, a filler pattern, random bytes, 1-5 places) never crashes and
/// never gives a picture of another size.
#[test]
fn random_damage_never_crashes() {
    let s = stream();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut pictures = 0;
    for _ in 0..200 {
        let mut d = s.clone();
        for _ in 0..1 + rng.below(5) {
            let start = rng.below(d.len());
            let end = (start + 1 + rng.below(d.len() / 8)).min(d.len());
            let kind = rng.below(3);
            for (i, b) in d[start..end].iter_mut().enumerate() {
                *b = match kind {
                    0 => 0,
                    1 => if i % 4 == 0 { 0x5A } else { 0 },
                    _ => rng.next() as u8,
                };
            }
        }
        if let Some(p) = decode(&d, true, W * H) {
            assert_eq!((p.width, p.height), (W, H));
            pictures += 1;
        }
    }
    assert!(pictures > 0, "keep_partial gave no picture from 200 damaged streams");
}
