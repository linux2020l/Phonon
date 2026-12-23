//! Codec 3 (av1_picture.rs): strips, the stream's form, whole and partial pictures. The
//! key property: a row marked exact equals the whole picture's row, whatever is lost.

use phonon_core::av1_picture::{decode, encode, split, strip_height, strips_valid, Assembler, ROW_MARGIN};

const W: usize = 640;
const H: usize = 480;

fn test_card() -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/test_card.png");
    let mut r = png::Decoder::new(std::fs::File::open(path).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!((info.width as usize, info.height as usize), (W, H));
    let ch = buf.len() / (W * H);
    (0..W * H).flat_map(|i| [buf[i * ch], buf[i * ch + 1], buf[i * ch + 2]]).collect()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let m = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    10.0 * (255.0f64.powi(2) / m.max(1e-9)).log10()
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn strip_geometry() {
    assert_eq!(strip_height(480, 1), 480);
    assert_eq!(strip_height(480, 4), 120);
    assert_eq!(strip_height(480, 8), 64); // 8 * ceil(60 / 8)
    assert_eq!(strip_height(100, 3), 40);
    assert!(strips_valid(480, 8)); // 7 * 64 = 448 < 480
    assert!(!strips_valid(100, 15)); // 14 * 8 = 112: the last strips would be only filling
    assert!(!strips_valid(480, 0) && !strips_valid(480, 16));
}

#[test]
fn stream_form_and_whole_picture() {
    let rgb = test_card();
    let s = encode(&rgb, W, H, 60.0, 4, 4).unwrap();
    assert_eq!(s, encode(&rgb, W, H, 60.0, 4, 1).unwrap(), "the same bytes whatever the threads");
    let strips = split(&s, 4).unwrap();
    for (i, &(at, _)) in strips.iter().enumerate() {
        assert_eq!(&s[at..at + 6], &[0x12, 0x00, 0x7A, 0x02, i as u8, 4]);
    }
    assert!(split(&s, 3).is_err(), "a wrong strip count is refused");
    let p = decode(&s, W, H, 4).unwrap();
    let q = psnr(&p.rgb, &rgb);
    eprintln!("4 strips at quality 60: {} B, PSNR {q:.1} dB", s.len());
    assert!(q > 30.0);
    // one strip = the whole picture as one AV1 still
    let one = encode(&rgb, W, H, 60.0, 1, 1).unwrap();
    assert!(decode(&one, W, H, 1).unwrap().complete());
}

/// Holes of lost packets (symbols of 200 bytes): every row marked exact equals the whole
/// picture; a hole costs only the rest of its own strip; the strips below are whole.
#[test]
fn exact_rows_are_exact() {
    let rgb = test_card();
    let n = 4;
    let s = encode(&rgb, W, H, 60.0, n, 4).unwrap();
    let whole = decode(&s, W, H, n).unwrap();
    let strips = split(&s, n).unwrap();
    let sh = strip_height(H, n);
    let sym = 200;
    let k = s.len().div_ceil(sym);
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let (mut shown, mut total) = (0usize, 0usize);
    for trial in 0..60 {
        let mut known = vec![true; s.len()];
        let lost: Vec<usize> = (0..1 + trial % 3).map(|_| rng.below(k)).collect();
        for &p in &lost {
            for b in &mut known[p * sym..((p + 1) * sym).min(s.len())] {
                *b = false;
            }
        }
        let mut d = s.clone();
        for (b, &kn) in d.iter_mut().zip(&known) {
            if !kn {
                *b = 0xEE; // whatever the receiver holds there
            }
        }
        let p = Assembler::new(W, H, n).unwrap().update(&d, &known);
        for y in 0..H {
            if p.exact[y] {
                assert_eq!(p.rgb[y * W * 3..(y + 1) * W * 3], whole.rgb[y * W * 3..(y + 1) * W * 3],
                           "trial {trial}: row {y} marked exact but differs");
            }
        }
        // a strip without a lost byte is whole
        for (i, &(at, len)) in strips.iter().enumerate() {
            if known[at..at + len].iter().all(|&x| x) {
                assert!((i * sh..((i + 1) * sh).min(H)).all(|y| p.exact[y]), "trial {trial}: strip {i} untouched but not shown");
            }
        }
        shown += p.exact.iter().filter(|&&e| e).count();
        total += H;
    }
    eprintln!("60 trials, 1-3 lost packets of {k}: {:.0} % of the rows shown (margin {ROW_MARGIN})",
              100.0 * shown as f64 / total as f64);
}

/// Audit a2-11: one lost packet that begins in a strip's headers. Both decodes then gave the same
/// flat grey (holes at 22, 23 and 28 bytes), which was shown as exact.
#[test]
fn a_hole_in_a_strips_headers_shows_nothing_of_it() {
    let rgb = test_card();
    for q in [30.0, 45.0, 57.0, 75.0] {
        let s = encode(&rgb, W, H, q, 4, 4).unwrap();
        let whole = decode(&s, W, H, 4).unwrap();
        for (i, &(at, _)) in split(&s, 4).unwrap().iter().enumerate() {
            for hole in 20..30 {
                for len in [64, 113, 156] {
                    let mut known = vec![true; s.len()];
                    let end = (at + hole + len).min(s.len());
                    known[at + hole..end].fill(false);
                    let p = Assembler::new(W, H, 4).unwrap().update(&s, &known);
                    for y in (0..H).filter(|&y| p.exact[y]) {
                        assert_eq!(p.rgb[y * W * 3..(y + 1) * W * 3], whole.rgb[y * W * 3..(y + 1) * W * 3],
                                   "quality {q}, strip {i}, {len} bytes lost at {hole}: row {y} marked exact but differs");
                    }
                }
            }
        }
    }
}

/// Audit a2-10: a stream whose strips stand in the wrong order: no picture of them, no panic.
#[test]
fn strips_out_of_order() {
    let strip = |i: u8| [vec![0x12, 0, 0x7A, 2, i, 2], vec![0xFF; 40]].concat();
    let s = [strip(1), strip(0)].concat();
    for lost in [None, Some(50)] {
        let known: Vec<bool> = (0..s.len()).map(|i| Some(i) != lost).collect();
        let p = Assembler::new(64, 64, 2).unwrap().update(&s, &known);
        assert!(p.exact.iter().all(|&e| !e));
    }
}

/// The same bytes again decode nothing new; more bytes never lose rows already shown.
#[test]
fn updates_only_grow() {
    let rgb = test_card();
    let s = encode(&rgb, W, H, 60.0, 4, 4).unwrap();
    let mut a = Assembler::new(W, H, 4).unwrap();
    let mut known = vec![false; s.len()];
    let mut before = 0;
    for step in 1..=10 {
        let upto = s.len() * step / 10;
        for k in &mut known[..upto] {
            *k = true;
        }
        let p = a.update(&s, &known);
        let rows = p.exact.iter().filter(|&&e| e).count();
        assert!(rows >= before, "step {step}: {rows} rows, were {before}");
        before = rows;
    }
    assert_eq!(before, H, "every byte known: the whole picture");
    assert!(Assembler::new(W, H, 16).is_none() && Assembler::new(0, H, 4).is_none());
}

/// Layout 5's preview (PROTOCOL 10.2): a quarter on each side (rounded up), a stream of one
/// strip within the byte target, and when shown it fills only the rows not exact, close to
/// the picture (scaled up from a quarter size).
#[test]
fn preview_of_layout_5() {
    use phonon_core::av1_picture::{downscale, encode_preview, preview_size};
    assert_eq!(preview_size(640, 480), (160, 120));
    assert_eq!(preview_size(641, 3), (161, 1));
    let rgb = test_card();
    let small = downscale(&rgb, W, H);
    assert_eq!(small.len(), 160 * 120 * 3);
    // a 4 x 4 block of one colour stays that colour
    let flat = vec![200u8; 8 * 8 * 3];
    assert!(downscale(&flat, 8, 8).iter().all(|&v| v == 200));
    let stream = encode(&rgb, W, H, 60.0, 4, 4).unwrap();
    let target = stream.len() * 25 / 1000;
    let pre = encode_preview(&rgb, W, H, target).unwrap();
    // within the target, or quality 1 when even that is over (this busy card: ~4.6 %)
    let least = encode_preview(&rgb, W, H, 0).unwrap();
    assert!(pre.len() <= target || pre == least, "{} B over the target {target} B", pre.len());
    let roomy = encode_preview(&rgb, W, H, 2000).unwrap();
    assert!(roomy.len() <= 2000 && roomy.len() > least.len());
    let p = decode(&pre, 160, 120, 1).unwrap();
    // the picture with only its first strip: the rest filled from the preview
    let s = strip_height(H, 4);
    let first = split(&stream, 4).unwrap()[1].0;
    let mut known = vec![false; stream.len()];
    known[..first].iter_mut().for_each(|k| *k = true);
    let mut pic = Assembler::new(W, H, 4).unwrap().update(&stream, &known);
    let before = pic.clone();
    pic.fill_from_preview(&p);
    assert_eq!(pic.exact, before.exact);
    let w3 = W * 3;
    assert!(pic.exact[..s].iter().all(|&e| e) && !pic.exact[s]);
    assert_eq!(pic.rgb[..s * w3], before.rgb[..s * w3], "exact rows changed");
    let grey = psnr(&before.rgb[s * w3..], &rgb[s * w3..]);
    let filled = psnr(&pic.rgb[s * w3..], &rgb[s * w3..]);
    assert!(filled > grey + 5.0, "rows below the strip: grey {grey:.1} dB, from the preview {filled:.1} dB");
}