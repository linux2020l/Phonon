//! Fractional-delay reading (Python: `doppler.read_sinc`): the Doppler dewarper reads
//! the recording at fractional sample positions with a windowed sinc of 32 taps.
//!
//! A receiver algorithm, so "equivalent" rather than bit-exact (ARCHITECTURE 2): sin() here and
//! in numpy may differ in the last bit (the comparison until 2026-12-04 allowed 1e-12).

pub const HALF: i64 = 16; // taps -15 ..= 16 around floor(pos)

/// numpy's sinc: sin(pi t) / (pi t), with t = 0 replaced by 1e-20 (= 1.0 in practice).
fn sinc(t: f64) -> f64 {
    let y = std::f64::consts::PI * if t == 0.0 { 1.0e-20 } else { t };
    y.sin() / y
}

/// out[i] = x interpolated at pos[i]; 0 where the 32 taps do not fit inside x.
/// `win` = the 32 window values (np.kaiser(32, 8.0), passed by the caller).
pub fn read_sinc(x: &[f64], pos: &[f64], win: &[f64; 32], out: &mut [f64]) {
    assert_eq!(pos.len(), out.len());
    let n = x.len() as i64;
    for (o, &p) in out.iter_mut().zip(pos) {
        let i0 = p.floor();
        let frac = p - i0;
        let i0 = i0 as i64;
        if i0 - HALF + 1 < 0 || i0 + HALF >= n {
            *o = 0.0;
            continue;
        }
        let mut acc = 0.0;
        for (k, tap) in (-HALF + 1..=HALF).enumerate() {
            acc += x[(i0 + tap) as usize] * (sinc(tap as f64 - frac) * win[k]);
        }
        *o = acc;
    }
}
