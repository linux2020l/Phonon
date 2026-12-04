//! Neural picture modems' framing (PROTOCOL 12.2, DESIGN E27, DECISIONS F3). Framed as the analog line scan (analog.rs) with keep = 0; the data cells
//! carry the encoder's latent values in sending order. The networks are not here: the
//! app layer (phonon-jni nets.rs) runs them and registers the decoder with `set_decoder`
//! (without one a received neural picture is grey).

use crate::analog;
use crate::header::Layout;
use crate::ofdm::OfdmModem;
pub use rustfft::num_complex::Complex64;
use std::sync::RwLock;

/// The neural modems: name and latent channels C (the model is in the name).
/// The newer model first (the author: it heads the list; both kept, neither is better everywhere).
pub const MODEMS: [(&str, usize); 2] = [("air-jscc-h16-ml", 16), ("air-jscc-c16-ml", 16)];
pub const NEURAL_KEEP: u8 = 0;
pub const PATCH: usize = 16;
pub const CLIP: f64 = 4.0;
pub const MIN_REL: f64 = 1e-3;
const PERM_KEY: u64 = 0xE27;
/// The largest neural picture (PROTOCOL: neural modems; DECISIONS): the "480p" box,
/// 854 x 480 cut to multiples of 16, either way round. The networks' memory and time grow
/// with the area (decoder ~0.5 GB and ~4.5 s on a PC at this size, 2.7 GB at 1080p: out of
/// memory = the app killed); a receiver treats a bigger one as invalid and never runs a
/// network on it.
pub const MAX_LONG: usize = 848;
pub const MAX_SHORT: usize = 480;

pub fn is_neural(modem: &str) -> bool {
    MODEMS.iter().any(|m| m.0 == modem)
}

pub fn channels(modem: &str) -> Option<usize> {
    MODEMS.iter().find(|m| m.0 == modem).map(|m| m.1)
}

/// The picture size sent: each side down to a multiple of 16 (at least 16).
pub fn fit_size(w: usize, h: usize) -> (usize, usize) {
    ((w / PATCH * PATCH).max(PATCH), (h / PATCH * PATCH).max(PATCH))
}

/// A neural picture of w x h may be sent and received (multiples of 16, at most 480p).
pub fn size_ok(w: usize, h: usize) -> bool {
    fit_size(w, h) == (w, h) && w.max(h) <= MAX_LONG && w.min(h) <= MAX_SHORT
}

pub fn n_values(modem: &str, w: usize, h: usize) -> usize {
    (w / PATCH) * (h / PATCH) * channels(modem).unwrap_or(16) / 2
}

/// The sending order (jscc.permutation): Fisher-Yates driven by xorshift32 seeded with
/// (0xE27 * 2654435761 + n) mod 2^32 (1 if 0).
pub fn permutation(n: usize) -> Vec<usize> {
    let mut p: Vec<usize> = (0..n).collect();
    let mut x = ((PERM_KEY * 2654435761 + n as u64) & 0xFFFF_FFFF) as u32;
    if x == 0 {
        x = 1;
    }
    for i in (1..n).rev() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let j = (x as usize) % (i + 1);
        p.swap(i, j);
    }
    p
}

/// The encoder's latent (C, h, w), row-major -> the values in sending order (power 1).
pub fn values_from_latent(lat: &[f32], c: usize) -> Vec<Complex64> {
    let per = lat.len() / c;
    let half = c / 2 * per;
    let z: Vec<Complex64> = (0..half).map(|k| Complex64::new(lat[k] as f64, lat[half + k] as f64)).collect();
    let p = (z.iter().map(|v| v.norm_sqr()).sum::<f64>() / z.len().max(1) as f64 + 1e-9).sqrt();
    let perm = permutation(z.len());
    perm.iter().map(|&k| z[k] / p).collect()
}

/// Received values + reliability in sending order -> the decoder's input (C + C/2, h, w).
pub fn decoder_input(z: &[Complex64], rel: &[f64], c: usize, h: usize, w: usize) -> Vec<f32> {
    let n = h * w * c / 2;
    let perm = permutation(n);
    let mut zz = vec![Complex64::new(0.0, 0.0); n];
    let mut rr = vec![MIN_REL; n];
    for (i, &k) in perm.iter().enumerate() {
        if i < z.len() {
            zz[k] = z[i];
            rr[k] = rel[i];
        }
    }
    let mut out = Vec::with_capacity(3 * n);
    out.extend(zz.iter().map(|v| v.re.clamp(-CLIP, CLIP) as f32));
    out.extend(zz.iter().map(|v| v.im.clamp(-CLIP, CLIP) as f32));
    out.extend(rr.iter().map(|r| r.max(MIN_REL).log10() as f32));
    out
}

/// Body symbols (training included) with room for n data cells.
pub fn body_symbols(nd: usize, n: usize) -> usize {
    let mut s = 1;
    while (s - (0..s).filter(|&q| analog::is_training(q)).count()) * nd < n {
        s += 1;
    }
    s
}

/// The meta frame and the body grid (n_sym x n_data): training known, then the values, then 0.
pub fn grid(m: &OfdmModem, values: &[Complex64]) -> (analog::Meta, Vec<Complex64>) {
    let nd = analog::n_data(m);
    let n_sym = body_symbols(nd, values.len());
    let mut g = Vec::with_capacity(n_sym * nd);
    let mut it = values.iter();
    for s in 0..n_sym {
        for c in 0..nd {
            g.push(if analog::is_training(s) {
                let (re, im) = analog::training_value(s, c);
                Complex64::new(re, im)
            } else {
                *it.next().unwrap_or(&Complex64::new(0.0, 0.0))
            });
        }
    }
    (analog::Meta { grey: false, n_sym: n_sym as u16, keep: NEURAL_KEEP, lam: [0; 18] }, g)
}

/// jscc.values_digest: the first 64 values, re / im interleaved, x 64 rounded, as int8.
pub fn values_digest(values: &[Complex64]) -> Vec<u8> {
    values.iter().take(64).flat_map(|v| [v.re, v.im])
        .map(|q| ((q * 64.0).round_ties_even().clamp(-128.0, 127.0) as i8) as u8).collect()
}

/// Values in sending order -> (signal, Layout) (jscc.transmit).
pub fn transmit(modem: &str, values: &[Complex64], w: usize, h: usize) -> Result<(Vec<f64>, Layout), String> {
    if is_neural(modem) && !size_ok(w, h) {
        return Err(format!("a neural picture is at most {MAX_LONG}x{MAX_SHORT} (480p), not {w}x{h}"));
    }
    if !is_neural(modem) || fit_size(w, h) != (w, h) || values.len() != n_values(modem, w, h) {
        return Err(format!("{} values do not fit a {w}x{h} picture of {modem}", values.len()));
    }
    let m = analog::modem();
    let (meta, g) = grid(&m, values);
    let image_id = crate::packet::make_image_id(&[&meta.pack(), &values_digest(values)]);
    let enc = analog::Encoded { meta, grid: g, preview_groups: vec![] };
    Ok(analog::transmit_as(modem, enc, w, h, image_id))
}

/// The airtime of a w x h picture (jscc.airtime).
pub fn airtime(modem: &str, w: usize, h: usize) -> f64 {
    let m = analog::modem();
    let (w, h) = fit_size(w, h);
    let n = body_symbols(analog::n_data(&m), n_values(modem, w, h));
    analog::frame_seconds(modem) + n as f64 * m.profile.symbol() as f64 / 48000.0
}

/// The decoder network: (modem, decoder input (C + C/2, h, w), h, w) -> picture (3, 16h, 16w) in 0..1.
pub type Decoder = fn(&str, &[f32], usize, usize) -> Option<Vec<f32>>;

static DECODER: RwLock<Option<Decoder>> = RwLock::new(None);

pub fn set_decoder(d: Option<Decoder>) {
    *DECODER.write().unwrap() = d;
}

/// The received picture as RGB bytes: the decoder on the values (grey without one).
pub fn picture(modem: &str, w: usize, h: usize, values: &[Complex64], rel: &[f64]) -> Vec<u8> {
    if !size_ok(w, h) {
        return vec![128; 3 * w * h]; // (never a network on a picture this big)
    }
    let (hh, ww) = (h / PATCH, w / PATCH);
    let dec = *DECODER.read().unwrap();
    let out = dec.and_then(|d| d(modem, &decoder_input(values, rel, channels(modem).unwrap_or(16), hh, ww), hh, ww));
    match out {
        Some(img) if img.len() == 3 * w * h => {
            let plane = w * h;
            let mut rgb = vec![0u8; 3 * plane];
            for i in 0..plane {
                for c in 0..3 {
                    rgb[3 * i + c] = (img[c * plane + i].clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
            rgb
        }
        _ => vec![128; 3 * w * h],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The order's first values, as the trained networks expect them (they were trained
    /// with this permutation: a change breaks the models).
    #[test]
    fn permutation_vector() {
        assert_eq!(&permutation(1000)[..8], &[861, 153, 111, 223, 775, 509, 24, 831]);
        assert_eq!(permutation(5), vec![3, 4, 2, 1, 0]);
    }

    /// The 480p limit (PROTOCOL: neural modems): either orientation, multiples of 16.
    #[test]
    fn size_limit() {
        assert!(size_ok(848, 480) && size_ok(480, 848) && size_ok(16, 16));
        assert!(!size_ok(864, 480) && !size_ok(848, 496) && !size_ok(1280, 720) && !size_ok(850, 480));
        assert!(transmit("air-jscc-c16-ml", &[], 1280, 720).is_err());
        assert_eq!(picture("air-jscc-c16-ml", 1280, 720, &[], &[]), vec![128; 3 * 1280 * 720]);
    }

    #[test]
    fn latent_round_trip() {
        let (c, h, w) = (16, 3, 4);
        let lat: Vec<f32> = (0..c * h * w).map(|i| ((i * 37 % 23) as f32 - 11.0) / 5.0).collect();
        let v = values_from_latent(&lat, c);
        let d = decoder_input(&v, &vec![100.0; v.len()], c, h, w);
        let per = h * w;
        let p = (v.iter().map(|x| x.norm_sqr()).sum::<f64>() / v.len() as f64).sqrt();
        assert!((p - 1.0).abs() < 1e-6);
        let scale = ((0..c / 2 * per).map(|k| (lat[k] as f64).powi(2) + (lat[c / 2 * per + k] as f64).powi(2))
            .sum::<f64>() / (c / 2 * per) as f64).sqrt();
        for k in 0..c / 2 * per {
            assert!((d[k] as f64 - (lat[k] as f64 / scale).clamp(-4.0, 4.0)).abs() < 1e-5);
        }
        assert!(d[c * per..].iter().all(|&r| (r - 2.0).abs() < 1e-6));
    }
}
