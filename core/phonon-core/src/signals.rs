//! Transmitter signals besides the OFDM blocks: 4-FSK (PROTOCOL 6.2, 5.2), the preamble
//! (4), the Doppler pilot (14) and the shift up to near ultrasound (13). Float math (sin,
//! cumsum): a port matches within float tolerance, checked against the vectors of
//! PROTOCOL 17 and by tests/test_spec.py.

use std::f64::consts::PI;

use crate::tables;

pub const FS: f64 = 48000.0;

/// 4-FSK parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct FskParams {
    pub baud: f64,
    pub base_freq: f64,
    pub spacing: f64,
    /// Frequency hop per symbol (k mod len), Hz; empty = none.
    pub hop: Vec<f64>,
}

impl FskParams {
    /// fsk4: 250 baud, tones 1000-1750 Hz.
    pub fn data() -> FskParams {
        FskParams { baud: 250.0, base_freq: 1000.0, spacing: 250.0, hop: vec![] }
    }

    /// The robust segment header (header-fsk4): 62.5 baud with frequency hopping.
    pub fn header() -> FskParams {
        FskParams { baud: 62.5, base_freq: 1000.0, spacing: 250.0, hop: vec![0.0, 62.5, 125.0, 187.5] }
    }

    pub fn samples_per_symbol(&self) -> usize {
        (FS / self.baud).round() as usize
    }

    pub fn samples_for_bytes(&self, n_bytes: usize) -> usize {
        n_bytes * 4 * self.samples_per_symbol()
    }
}

/// Gray mapping: 2-bit value -> tone index.
pub const GRAY: [usize; 4] = [0, 1, 3, 2];

/// Raised-cosine fade of `r` samples at both ends (no clicks).
fn fade(x: &mut [f64], r: usize) {
    for i in 0..r.min(x.len()) {
        let g = 0.5 - 0.5 * (PI * i as f64 / r as f64).cos();
        x[i] *= g;
        let n = x.len();
        x[n - 1 - i] *= g;
    }
}

/// Bytes -> continuous-phase 4-FSK (peak 1.0), 1 ms fades.
pub fn fsk_modulate(data: &[u8], p: &FskParams) -> Vec<f64> {
    let sps = p.samples_per_symbol();
    let mut out = Vec::with_capacity(data.len() * 4 * sps);
    // the phase is the running sum of the frequency (numpy cumsum: sequential)
    let mut acc = 0.0f64;
    let mut k = 0usize;
    for &byte in data {
        for shift in [6, 4, 2, 0] {
            let value = ((byte >> shift) & 3) as usize;
            let hop = if p.hop.is_empty() { 0.0 } else { p.hop[k % p.hop.len()] };
            let f = p.base_freq + p.spacing * GRAY[value] as f64 + hop;
            for _ in 0..sps {
                acc += f;
                out.push((2.0 * PI * acc / FS).sin());
            }
            k += 1;
        }
    }
    let ramp = (0.001 * FS) as usize;
    fade(&mut out, ramp);
    out
}

/// The on-air order of 4-FSK data blocks (fsk4, PROTOCOL 6.2): every block XORed with the
/// OFDM modems' scrambler from its first byte, then all as one continuous-phase signal.
/// Without it the zeros that fill a short content's last packet were a steady 1000 Hz tone
/// (11 of the 23 s of a six-letter message). The robust header is not scrambled.
pub fn fsk_modulate_blocks(blocks: &[Vec<u8>], p: &FskParams) -> Vec<f64> {
    let data: Vec<u8> = blocks.iter()
        .flat_map(|b| b.iter().zip(scrambler(b.len())).map(|(d, s)| d ^ s)).collect();
    fsk_modulate(&data, p)
}

/// Scrambler byte i = fmix32(i + 0xA5A5) & 0xFF, restarted every block.
pub fn scrambler(n: usize) -> Vec<u8> {
    (0..n).map(|i| (crate::hash::fmix32(i as u32 + 0xA5A5) & 0xFF) as u8).collect()
}

/// The preamble's Costas tones by slot, and the blip (PROTOCOL 4).
pub const COSTAS_TONES: [f64; 7] = [1425.0, 1010.0, 1595.0, 775.0, 1960.0, 1745.0, 1245.0];
pub const SLOT_SECONDS: f64 = 0.05;
pub const BLIP_GAP_SECONDS: f64 = 0.01;
pub const BLIP_SECONDS: f64 = 0.03;
pub const BLIP_HZ: (f64, f64) = (800.0, 2000.0);

/// The preamble (peak 1.0): Costas pattern (5 ms fades), 10 ms gap, the blip (up = the
/// robust header follows, down = the fast / air one).
pub fn preamble(fast_header: bool) -> Vec<f64> {
    let n = (SLOT_SECONDS * FS).round() as usize;
    let mut costas = Vec::with_capacity(7 * n);
    let mut acc = 0.0f64;
    for &f in &COSTAS_TONES {
        for _ in 0..n {
            acc += f;
            costas.push((2.0 * PI * acc / FS).sin());
        }
    }
    fade(&mut costas, (0.005 * FS) as usize);
    let nb = (BLIP_SECONDS * FS).round() as usize;
    let (f0, f1) = if fast_header { (BLIP_HZ.1, BLIP_HZ.0) } else { BLIP_HZ };
    let rate = (f1 - f0) / BLIP_SECONDS;
    let mut blip: Vec<f64> = (0..nb)
        .map(|i| {
            let t = i as f64 / FS;
            (2.0 * PI * (f0 * t + 0.5 * rate * t * t)).sin()
        })
        .collect();
    fade(&mut blip, (0.002 * FS) as usize);
    let gap = (BLIP_GAP_SECONDS * FS).round() as usize;
    let mut out = costas;
    out.extend(std::iter::repeat(0.0).take(gap));
    out.extend(blip);
    out
}

pub const MARK_SECONDS: f64 = 0.02;
pub const MARK_HZ: (f64, f64) = (1000.0, 16000.0);

/// The extreme modems' start mark, in the preamble's place (PROTOCOL 4.1; peak 1.0): a rising chirp over most of their band,
/// 2 ms fades. As long as a blip, but its time x band is 300: found by its shape alone. What of it the receiver's filter around
/// the pilot would take for the pilot is taken out ([`AIR_PILOT_HZ`] times 1, u, u^2 over its length, by least squares): it threw
/// the measured delay by 0.3 samples, a third of a turn at 16 kHz, 30 ms to either side (DESIGN E108). It keeps 99 % of its energy.
pub fn start_mark() -> Vec<f64> {
    let rate = (MARK_HZ.1 - MARK_HZ.0) / MARK_SECONDS;
    let mut x: Vec<f64> = (0..(MARK_SECONDS * FS).round() as usize).map(|i| {
        let t = i as f64 / FS;
        (2.0 * PI * (MARK_HZ.0 * t + 0.5 * rate * t * t)).sin()
    }).collect();
    fade(&mut x, (0.002 * FS) as usize);
    let n = x.len() as f64;
    let mut basis: Vec<Vec<f64>> = vec![];
    for (power, quarter) in [(0, 0.25), (0, 0.0), (1, 0.25), (1, 0.0), (2, 0.25), (2, 0.0)] {
        let mut b: Vec<f64> = (0..x.len()).map(|i| (2.0 * i as f64 / n - 1.0).powi(power)
            * (2.0 * PI * (AIR_PILOT_HZ * i as f64 / FS + quarter)).sin()).collect();
        // (each at a right angle to those before it: then one after another is all of them together)
        for o in &basis {
            let d: f64 = b.iter().zip(o).map(|(p, q)| p * q).sum();
            b.iter_mut().zip(o).for_each(|(p, q)| *p -= d * q);
        }
        let len = b.iter().map(|v| v * v).sum::<f64>().sqrt();
        b.iter_mut().for_each(|v| *v /= len);
        let d: f64 = x.iter().zip(&b).map(|(p, q)| p * q).sum();
        x.iter_mut().zip(&b).for_each(|(p, q)| *p -= d * q);
        basis.push(b);
    }
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter_mut().for_each(|v| *v /= peak);
    x
}

pub const AIR_PILOT_HZ: f64 = 7000.0;
pub const PILOT_AMPLITUDE: f64 = 0.12;

/// The Doppler pilot tone for n samples, 20 ms fades.
pub fn pilot(n: usize, hz: f64, amplitude: f64) -> Vec<f64> {
    let mut p: Vec<f64> = (0..n).map(|i| amplitude * (2.0 * PI * hz * i as f64 / FS).cos()).collect();
    let r = (n / 2).min((0.02 * FS) as usize);
    for i in 0..r {
        let g = 0.5 - 0.5 * (PI * i as f64 / r.max(1) as f64).cos();
        p[i] *= g;
        p[n - r + (r - 1 - i)] *= g;
    }
    p
}

pub const ULTRA_SHIFT_HZ: f64 = 17000.0;
pub const ULTRA_PILOT_HZ: f64 = ULTRA_SHIFT_HZ + 200.0;

/// Near ultrasound TX: baseband (400-3400 Hz) -> 17.4-20.4 kHz plus the ultra pilot,
/// same length and timing: x * 2 cos(2 pi 17 kHz n / fs), the mirror removed by a
/// linear-phase high-pass whose delay is taken out.
pub fn ultra_shift_up(x: &[f64]) -> Vec<f64> {
    ultra_shift(x, true)
}

/// As [`ultra_shift_up`], the pilot only when `with_pilot` (the ultra M-FSK modems send
/// none: PROTOCOL 19.6).
pub fn ultra_shift(x: &[f64], with_pilot: bool) -> Vec<f64> {
    // 17 kHz / 48 kHz = 17 / 48: the mixer repeats every 48 samples exactly
    let mix: Vec<f64> = (0..48).map(|i| 2.0 * (2.0 * PI * ULTRA_SHIFT_HZ * i as f64 / FS).cos()).collect();
    let y: Vec<f64> = x.iter().enumerate().map(|(i, &v)| v * mix[i % 48]).collect();
    let h = &tables::ULTRA_HP;
    let d = (h.len() - 1) / 2;
    let n = x.len() as i64;
    let p = if with_pilot { pilot(x.len(), ULTRA_PILOT_HZ, PILOT_AMPLITUDE) } else { vec![0.0; x.len()] };
    // full convolution's samples d .. d + n (direct form; 261 taps)
    (0..n)
        .map(|o| {
            let c = o + d as i64; // index into the full convolution
            let lo = (c - (h.len() as i64 - 1)).max(0);
            let hi = c.min(n - 1);
            let mut acc = 0.0;
            for i in lo..=hi {
                acc += y[i as usize] * h[(c - i) as usize];
            }
            acc + p[o as usize]
        })
        .collect()
}

// --- 4-FSK receiver: tone magnitudes, hard and soft bits, quality per byte --------------

/// Tone index -> 2-bit value (inverse of GRAY).
pub const GRAY_INV: [usize; 4] = [0, 1, 3, 2];

/// |correlation| of every symbol with each of the 4 tones (n_bytes * 4 symbols), the
/// first symbol at `samples[0]`, hops from symbol index `first_symbol`. None = too short.
pub fn tone_magnitudes(samples: &[f64], n_bytes: usize, p: &FskParams, freq_offset_hz: f64,
                       first_symbol: usize) -> Option<Vec<[f64; 4]>> {
    let n_sym = n_bytes * 4;
    let sps = p.samples_per_symbol();
    if samples.len() < n_sym * sps {
        return None;
    }
    let mut out = Vec::with_capacity(n_sym);
    // reference tones per hop position (cos, -sin), as exp(-j 2 pi f n / fs)
    let hops: Vec<f64> = if p.hop.is_empty() { vec![0.0] } else { p.hop.clone() };
    let refs: Vec<Vec<[(f64, f64); 4]>> = hops.iter().map(|&h| {
        (0..sps).map(|n| {
            let mut r = [(0.0, 0.0); 4];
            for (t, rr) in r.iter_mut().enumerate() {
                let f = p.base_freq + p.spacing * t as f64 + h + freq_offset_hz;
                let ph = -2.0 * PI * f * n as f64 / FS;
                *rr = (ph.cos(), ph.sin());
            }
            r
        }).collect()
    }).collect();
    for k in 0..n_sym {
        let hi = if p.hop.is_empty() { 0 } else { (first_symbol + k) % p.hop.len() };
        let blk = &samples[k * sps..(k + 1) * sps];
        let mut acc = [(0.0f64, 0.0f64); 4];
        for (n, &x) in blk.iter().enumerate() {
            for t in 0..4 {
                acc[t].0 += x * refs[hi][n][t].0;
                acc[t].1 += x * refs[hi][n][t].1;
            }
        }
        out.push([0, 1, 2, 3].map(|t| (acc[t].0 * acc[t].0 + acc[t].1 * acc[t].1).sqrt()));
    }
    Some(out)
}

fn argmax4(m: &[f64; 4]) -> usize {
    let mut b = 0;
    for t in 1..4 {
        if m[t] > m[b] {
            b = t;
        }
    }
    b
}

/// (bytes, quality per byte, soft bits) from tone magnitudes.
pub fn fsk_decide(mags: &[[f64; 4]]) -> (Vec<u8>, Vec<f64>, Vec<f64>) {
    let n_bytes = mags.len() / 4;
    let tones: Vec<usize> = mags.iter().map(argmax4).collect();
    let strongest: Vec<f64> = mags.iter().zip(&tones).map(|(m, &t)| m[t]).collect();
    let med = crate::ofdm_rx::median(&strongest).max(1e-12);
    let mut data = vec![0u8; n_bytes];
    let mut quality = vec![f64::INFINITY; n_bytes];
    for (k, &t) in tones.iter().enumerate() {
        data[k / 4] |= (GRAY_INV[t] as u8) << (6 - 2 * (k % 4));
        quality[k / 4] = quality[k / 4].min(strongest[k] / med);
    }
    // soft bits: per bit (high, low), max energy among tones with bit 0 minus with bit 1
    let mut llr = Vec::with_capacity(mags.len() * 2);
    for m in mags {
        for shift in [1, 0] {
            let (mut z, mut o) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for t in 0..4 {
                let e = m[t] * m[t];
                if (GRAY_INV[t] >> shift) & 1 == 0 { z = z.max(e) } else { o = o.max(e) }
            }
            llr.push(z - o);
        }
    }
    (data, quality, llr)
}

pub const SEGMENT_BYTES: usize = 64;
const TRACK_GAIN: f64 = 0.5;
/// The share of a segment's timing error that goes into the drift per segment.
const DRIFT_GAIN: f64 = 0.25;

/// The 4-FSK block receiver (FskModem.demodulate_block): segments of 64 bytes, the first
/// searched +-48 samples (step 4), the next +-16 (step 2) around the place the timing so far
/// predicts: half of each error is taken at once, a quarter goes into the drift per segment. A clock
/// error is a steady drift (300 ppm: 15 samples a segment); without that second part the loop
/// lagged behind it and lost the block's end from ~100 ppm on (audit a1-9, DECISIONS B27).
/// Returns (data, quality, timing offset, llr) or None if the audio ends too early.
pub fn fsk_demodulate_block(samples: &[f64], start: usize, n_bytes: usize, p: &FskParams,
                            freq_offset_hz: f64) -> Option<(Vec<u8>, Vec<f64>, f64, Vec<f64>)> {
    let (mags, off) = fsk_block_magnitudes(samples, start, n_bytes, p, freq_offset_hz)?;
    let (mut data, mut quality, mut llr) = (Vec::new(), Vec::new(), Vec::new());
    for m in mags.chunks(SEGMENT_BYTES * 4) {
        let (d, q, l) = fsk_decide(m);
        data.extend(d);
        quality.extend(q);
        llr.extend(l);
    }
    Some((data, quality, off, llr))
}

/// ln I0(x), x >= 0 (Abramowitz & Stegun 9.8.1, 9.8.2: within 2e-7).
pub fn ln_i0(x: f64) -> f64 {
    if x < 3.75 {
        let t = (x / 3.75).powi(2);
        (1.0 + t * (3.5156229 + t * (3.0899424 + t * (1.2067492 + t * (0.2659732 + t * (0.0360768 + t * 0.0045813)))))).ln()
    } else {
        let t = 3.75 / x;
        let p = 0.39894228 + t * (0.01328592 + t * (0.00225319 + t * (-0.00157565 + t * (0.00916281
            + t * (-0.02057706 + t * (0.02635537 + t * (-0.01647633 + t * 0.00392377)))))));
        x + (p / x.sqrt()).ln()
    }
}

/// The 4-FSK symbols' LLRs (log P(0) / P(1), 2 a symbol) for one short frame, whose noise and tone level are
/// taken from it as a whole: a tone's likelihood is I0(2 sqrt(E Es) / sigma^2). fsk_decide's difference of energies
/// is its limit in strong noise; for a header's polar code this is the better one.
pub fn fsk_soft(mags: &[[f64; 4]]) -> Vec<f64> {
    let e: Vec<[f64; 4]> = mags.iter().map(|m| m.map(|v| v * v)).collect();
    let n = e.len().max(1) as f64;
    let top = |v: &[f64; 4]| v.iter().cloned().fold(0.0, f64::max);
    let noise = (e.iter().map(|v| v.iter().sum::<f64>() - top(v)).sum::<f64>() / (3.0 * n)).max(1e-30);
    let tone = (e.iter().map(top).sum::<f64>() / n - noise).max(1e-3 * noise);
    let mut llr = Vec::with_capacity(e.len() * 2);
    for v in &e {
        let m = v.map(|x| ln_i0(2.0 * (x * tone).sqrt() / noise));
        let of = |bit: usize, value: usize| {
            let l: Vec<f64> = (0..4).filter(|&t| GRAY_INV[t] >> bit & 1 == value).map(|t| m[t]).collect();
            l[0].max(l[1]) + (-(l[0] - l[1]).abs()).exp().ln_1p()
        };
        llr.extend([of(1, 0) - of(1, 1), of(0, 0) - of(0, 1)]);
    }
    llr
}

/// The tones' magnitudes of a block, 4 symbols a byte, and its timing offset (fsk_demodulate_block).
pub fn fsk_block_magnitudes(samples: &[f64], start: usize, n_bytes: usize, p: &FskParams,
                            freq_offset_hz: f64) -> Option<(Vec<[f64; 4]>, f64)> {
    let need = |n: usize| p.samples_for_bytes(n);
    let best = |seg_start: usize, n: usize, around: i64, search: &[i64], k0: usize| -> Option<i64> {
        let mut best_off = None;
        let mut best_score = -1.0;
        for &o in search {
            let off = around + o;
            let s = seg_start as i64 + off;
            if s < 0 || s as usize + need(n) > samples.len() {
                continue;
            }
            let mags = tone_magnitudes(&samples[s as usize..], n, p, freq_offset_hz, k0)?;
            let score: f64 = mags.iter().map(|m| m[argmax4(m)]).sum();
            if score > best_score {
                best_off = Some(off);
                best_score = score;
            }
        }
        best_off
    };
    let first_search: Vec<i64> = (-48..=48).step_by(4).collect();
    let track_search: Vec<i64> = (-16..=16).step_by(2).collect();
    let mut drift = 0.0;
    let mut all = Vec::with_capacity(n_bytes * 4);
    let mut off: Option<i64> = None;
    let mut first = 0;
    while first < n_bytes {
        let n = SEGMENT_BYTES.min(n_bytes - first);
        let seg_start = start + need(first);
        let k0 = first * 4;
        off = Some(match off {
            None => best(seg_start, n, 0, &first_search, k0)?,
            Some(o) => {
                let o = o + f64::round_ties_even(drift) as i64;
                let error = (best(seg_start, n, o, &track_search, k0)? - o) as f64;
                drift += DRIFT_GAIN * error;
                o + (TRACK_GAIN * error).round_ties_even() as i64
            }
        });
        let s = (seg_start as i64 + off.unwrap()) as usize;
        all.extend(tone_magnitudes(&samples[s..], n, p, freq_offset_hz, k0)?);
        first += SEGMENT_BYTES;
    }
    Some((all, off.unwrap_or(0) as f64))
}

/// [`fsk_demodulate_block`] of a data block, the scrambler taken off the bytes and the LLRs
/// (a flipped bit's LLR changes its sign).
pub fn fsk_demodulate_data(samples: &[f64], start: usize, n_bytes: usize, p: &FskParams,
                           freq_offset_hz: f64) -> Option<(Vec<u8>, Vec<f64>, f64, Vec<f64>)> {
    let (mut data, quality, off, mut llr) = fsk_demodulate_block(samples, start, n_bytes, p, freq_offset_hz)?;
    for (i, s) in scrambler(n_bytes).into_iter().enumerate() {
        data[i] ^= s;
        for (bit, l) in llr[i * 8..i * 8 + 8].iter_mut().enumerate() {
            if s >> (7 - bit) & 1 == 1 {
                *l = -*l;
            }
        }
    }
    Some((data, quality, off, llr))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// fsk4 follows a clock error up to what the receiver accepts (MAX_CLOCK_PPM), at 5 dB: one
    /// block of 16 segments; before the drift was followed, 300 ppm lost its second half.
    #[test]
    fn fsk4_follows_the_clock() {
        let p = FskParams::data();
        let data: Vec<u8> = (0..1020u32).map(|i| (i * 37 + 11) as u8).collect();
        for ppm in [0.0, 150.0, -150.0, 300.0, -300.0] {
            let mut x = vec![0.0; 4800];
            x.extend(fsk_modulate_blocks(&[data.clone()], &p));
            x.extend(vec![0.0; 9600]);
            let y = crate::channel::Channel::run(crate::channel::ChannelParams {
                snr_db: Some(5.0), signal_power: crate::channel::active_power(&x), clock_ppm: ppm, seed: 4, ..Default::default() }, &x);
            let start = (4800.0 * (1.0 - ppm * 1e-6)).round() as usize;
            let got = fsk_demodulate_data(&y, start, data.len(), &p, 0.0).unwrap().0;
            let wrong = got.iter().zip(&data).filter(|(a, b)| a != b).count();
            assert!(wrong < 10, "{ppm} ppm: {wrong} of {} bytes wrong", data.len());
        }
    }

    /// A block of zeros is no steady tone, and the LLRs' signs agree with the bytes.
    #[test]
    fn fsk_data_is_scrambled() {
        let p = FskParams::data();
        let zeros = vec![0u8; 255];
        let x = fsk_modulate_blocks(&[zeros.clone(), zeros.clone()], &p);
        assert_eq!(x.len(), p.samples_for_bytes(510));
        for start in [0, p.samples_for_bytes(255)] {
            let raw = fsk_demodulate_block(&x, start, 255, &p, 0.0).unwrap().0;
            let mut symbols = raw.iter().flat_map(|b| [b >> 6, b >> 4 & 3, b >> 2 & 3, b & 3]);
            let (mut longest, mut run, mut last) = (0, 0, 9);
            for v in &mut symbols {
                run = if v == last { run + 1 } else { 1 };
                last = v;
                longest = longest.max(run);
            }
            assert!(longest <= 10, "{longest} equal symbols in a row");
            let (d, _, _, llr) = fsk_demodulate_data(&x, start, 255, &p, 0.0).unwrap();
            assert_eq!(d, zeros);
            let sign = fsk_demodulate_block(&x, start, 255, &p, 0.0).unwrap().3;
            let of_zero = sign.iter().zip(raw.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1)))
                .find(|(_, b)| *b == 0).unwrap().0.signum();
            assert!(llr.iter().all(|l| l.signum() == of_zero), "every bit is a zero again");
        }
    }

    #[test]
    fn fsk_loopback_with_delay() {
        for p in [FskParams::data(), FskParams::header()] {
            let data: Vec<u8> = (0..150u32).map(|i| (i * 13 + 5) as u8).collect();
            let mut x = vec![0.0; 37];
            x.extend(fsk_modulate(&data, &p));
            x.extend(vec![0.0; 500]);
            let (d, q, _, llr) = fsk_demodulate_block(&x, 0, data.len(), &p, 0.0).unwrap();
            assert_eq!(d, data);
            assert!(q.iter().all(|&v| v > 0.5));
            assert_eq!(llr.len(), data.len() * 8);
        }
    }
}
