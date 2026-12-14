//! The rate / quality curve of codec 3's encoder (DESIGN E49): each picture as an AV1
//! stream (whole and 4 strips) at qualities 10..95, decoded, PSNR against the original.
//! One CSV line per point: `picture,strips,quality,bytes,psnr`. Compared with WebP's curve
//! (libwebp, as the apps send it) by python's Pillow at the same PSNR.
//!
//! Run (core/; ~1 min for 5 pictures 640x480):
//! `cargo run --release -p phonon-core --example av1_curve -- PIC.png [PIC.png ...] > av1.csv`

use phonon_core::av1_picture as ap;

fn load(p: &str) -> (Vec<u8>, usize, usize) {
    let mut r = png::Decoder::new(std::fs::File::open(p).unwrap()).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    let (w, h) = (i.width as usize, i.height as usize);
    let ch = buf.len() / (w * h);
    ((0..w * h).flat_map(|k| [buf[k * ch], buf[k * ch + 1], buf[k * ch + 2]]).collect(), w, h)
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let m = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    10.0 * (255.0f64.powi(2) / m.max(1e-9)).log10()
}

fn main() {
    println!("picture,strips,quality,bytes,psnr");
    for (i, p) in std::env::args().skip(1).enumerate() {
        let (rgb, w, h) = load(&p);
        for n in [1usize, 4] {
            for q in (10..=95).step_by(5) {
                let s = ap::encode(&rgb, w, h, q as f32, n, 8).unwrap();
                let d = ap::decode(&s, w, h, n).unwrap();
                println!("{i},{n},{q},{},{:.3}", s.len(), psnr(&d.rgb, &rgb));
            }
        }
    }
}
