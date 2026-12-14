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
