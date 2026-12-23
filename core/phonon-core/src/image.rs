//! The few picture operations the analog modem needs (done like Pillow, the PC tools'
//! library): RGB <-> YCbCr, PIL's BOX / BILINEAR resampling of one 8-bit plane,
//! PNG encoding. Not normative: the analog modem's on-air values are DCT coefficients of
//! these planes, so a ±1 level difference only changes the picture by that much.
//!
//! Resampling follows PIL's algorithm (libImaging/Resample.c): per output pixel the
//! filter's taps around its centre, normalised, in 22-bit fixed point, horizontal pass
//! first, rounded to 8 bits between the passes. The colour conversion uses the JPEG
//! formulas in floating point (PIL uses 6-bit tables: up to ~1 level apart).

/// Y, Cb, Cr planes (full resolution, 0..255) of an RGB picture (row-major RGB bytes).
pub fn rgb_to_ycbcr(rgb: &[u8], w: usize, h: usize) -> [Vec<u8>; 3] {
    let mut out = [vec![0u8; w * h], vec![0u8; w * h], vec![0u8; w * h]];
    for i in 0..w * h {
        let (r, g, b) = (rgb[3 * i] as f64, rgb[3 * i + 1] as f64, rgb[3 * i + 2] as f64);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let cb = 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b;
        let cr = 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b;
        out[0][i] = y.round().clamp(0.0, 255.0) as u8;
        out[1][i] = cb.round().clamp(0.0, 255.0) as u8;
        out[2][i] = cr.round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// RGB bytes from Y, Cb, Cr planes of the same size.
pub fn ycbcr_to_rgb(y: &[u8], cb: &[u8], cr: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 * y.len());
    for i in 0..y.len() {
        let (yy, b, r) = (y[i] as f64, cb[i] as f64 - 128.0, cr[i] as f64 - 128.0);
        for v in [yy + 1.402 * r, yy - 0.344136 * b - 0.714136 * r, yy + 1.772 * b] {
            out.push(v.round().clamp(0.0, 255.0) as u8);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub enum Filter {
    Box,
    Bilinear,
}

impl Filter {
    fn support(self) -> f64 {
        match self {
            Filter::Box => 0.5,
            Filter::Bilinear => 1.0,
        }
    }

    fn weight(self, x: f64) -> f64 {
        match self {
            Filter::Box => if x > -0.5 && x <= 0.5 { 1.0 } else { 0.0 },
            Filter::Bilinear => {
                let x = x.abs();
                if x < 1.0 { 1.0 - x } else { 0.0 }
            }
        }
    }
}

const PRECISION_BITS: u32 = 32 - 8 - 2;

/// PIL's precompute_coeffs + normalize_coeffs_8bpc: (first input index, fixed-point taps)
/// per output pixel.
fn coeffs(in_size: usize, out_size: usize, f: Filter) -> Vec<(usize, Vec<i32>)> {
    let scale = in_size as f64 / out_size as f64;
    let filterscale = scale.max(1.0);
    let support = f.support() * filterscale;
    let ss = 1.0 / filterscale;
    (0..out_size).map(|xx| {
        let center = (xx as f64 + 0.5) * scale;
        let xmin = ((center - support + 0.5) as i64).max(0) as usize; // C (int): toward zero
        let xmax = ((center + support + 0.5) as i64).min(in_size as i64) as usize;
        let w: Vec<f64> = (xmin..xmax).map(|x| f.weight((x as f64 - center + 0.5) * ss)).collect();
        let ww: f64 = w.iter().sum();
        let k = w.iter().map(|&v| {
            let v = if ww != 0.0 { v / ww } else { v };
            let s = v * (1u64 << PRECISION_BITS) as f64;
            if s < 0.0 { (-0.5 + s) as i32 } else { (0.5 + s) as i32 }
        }).collect();
        (xmin, k)
    }).collect()
}

fn clip8(v: i64) -> u8 {
    (v >> PRECISION_BITS).clamp(0, 255) as u8
}

/// PIL Image.resize of one 8-bit plane (w x h -> ow x oh) with BOX or BILINEAR.
pub fn resize(plane: &[u8], w: usize, h: usize, ow: usize, oh: usize, f: Filter) -> Vec<u8> {
    // horizontal pass (skipped if the width stays), rounded to 8 bits, then vertical
    let tmp: Vec<u8> = if ow != w {
        let k = coeffs(w, ow, f);
        let mut t = vec![0u8; ow * h];
        for y in 0..h {
            for (x, (x0, kk)) in k.iter().enumerate() {
                let mut acc: i64 = 1 << (PRECISION_BITS - 1);
                for (i, &c) in kk.iter().enumerate() {
                    acc += plane[y * w + x0 + i] as i64 * c as i64;
                }
                t[y * ow + x] = clip8(acc);
            }
        }
        t
    } else {
        plane.to_vec()
    };
    if oh == h {
        return tmp;
    }
    let k = coeffs(h, oh, f);
    let mut out = vec![0u8; ow * oh];
    for (y, (y0, kk)) in k.iter().enumerate() {
        for x in 0..ow {
            let mut acc: i64 = 1 << (PRECISION_BITS - 1);
            for (i, &c) in kk.iter().enumerate() {
                acc += tmp[(y0 + i) * ow + x] as i64 * c as i64;
            }
            out[y * ow + x] = clip8(acc);
        }
    }
    out
}

/// RGB bytes -> PNG file bytes. Err: no picture of this size can be (0 x 0, too few bytes).
pub fn png_rgb(rgb: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}
