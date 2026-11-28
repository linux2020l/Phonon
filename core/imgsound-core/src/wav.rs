//! WAV files as bytes, and sample-rate conversion (python/imgsound/audio_io.py: read_wav,
//! write_wav, resample). Not normative; the same numbers as the reference so a file
//! opened on the phone decodes as it does on the PC.

use std::f64::consts::PI;

/// read_wav: (mono samples in -1..1, sample rate). 8-bit unsigned, 16 / 24 / 32-bit
/// integer and 32 / 64-bit float; a stereo file gives its louder channel.
pub fn read(data: &[u8]) -> Result<(Vec<f64>, u32), String> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut fmt, mut body) = (None, None);
    let mut pos = 12;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = (pos + 8 + size).min(data.len());
        match id {
            b"fmt " => fmt = Some(&data[pos + 8..end]),
            b"data" => body = Some(&data[pos + 8..end]),
            _ => {}
        }
        pos = pos + 8 + size + (size & 1);
    }
    let (fmt, body) = (fmt.ok_or("WAV without fmt")?, body.ok_or("WAV without data")?);
    if fmt.len() < 16 {
        return Err("bad WAV fmt chunk".into());
    }
    let mut tag = u16::from_le_bytes([fmt[0], fmt[1]]);
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]).max(1) as usize;
    let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
    let bits = u16::from_le_bytes([fmt[14], fmt[15]]) as usize;
    if tag == 0xFFFE && fmt.len() >= 26 {
        tag = u16::from_le_bytes([fmt[24], fmt[25]]); // WAVE_FORMAT_EXTENSIBLE: the sub-format
    }
    let width = bits / 8;
    if width == 0 {
        return Err("bad WAV sample size".into());
    }
    let sample = |b: &[u8]| -> Result<f64, String> {
        Ok(match (tag, width) {
            (1, 1) => (b[0] as f64 - 128.0) / 128.0,
            (1, 2) => i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0,
            (1, 3) => (i32::from_le_bytes([0, b[0], b[1], b[2]])) as f64 / 2147483648.0,
            (1, 4) => i32::from_le_bytes(b.try_into().unwrap()) as f64 / 2147483648.0,
            (3, 4) => f32::from_le_bytes(b.try_into().unwrap()) as f64,
            (3, 8) => f64::from_le_bytes(b.try_into().unwrap()),
            _ => return Err(format!("unsupported WAV format {tag}, {bits} bits")),
        })
    };
    let frame = width * channels;
    let n = body.len() / frame;
    let mut chans = vec![Vec::with_capacity(n); channels];
    for f in 0..n {
        for (c, ch) in chans.iter_mut().enumerate() {
            let o = f * frame + c * width;
            ch.push(sample(&body[o..o + width])?);
        }
    }
    // the louder channel (energy of the raw values: the same choice as the reference)
    let best = (0..channels).max_by(|&a, &b| {
        let e = |c: usize| chans[c].iter().map(|v| v * v).sum::<f64>();
        e(a).partial_cmp(&e(b)).unwrap().then(b.cmp(&a))
    }).unwrap_or(0);
    Ok((chans.swap_remove(best), rate))
}

/// write_wav: 16-bit PCM, mono ("both") or stereo with one side silent ("left" / "right").
pub fn write(samples: &[f64], rate: u32, speaker: &str) -> Vec<u8> {
    let ch: u16 = if speaker == "both" { 1 } else { 2 };
    let n = samples.len() * ch as usize * 2;
    let mut out = Vec::with_capacity(44 + n);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * ch as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(ch * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(n as u32).to_le_bytes());
    for &v in samples {
        let p = pcm16(v);
        match speaker {
            "left" => { out.extend_from_slice(&p.to_le_bytes()); out.extend_from_slice(&[0, 0]); }
            "right" => { out.extend_from_slice(&[0, 0]); out.extend_from_slice(&p.to_le_bytes()); }
            _ => out.extend_from_slice(&p.to_le_bytes()),
        }
    }
    out
}

/// round(clip(v, -1, 1) * 32767) as numpy does it (round half to even).
pub fn pcm16(v: f64) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round_ties_even() as i16
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Modified Bessel function I0 (power series; converges for the window's arguments).
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    let q = x * x / 4.0;
    loop {
        term *= q / (k * k);
        sum += term;
        if term < sum * 1e-17 {
            return sum;
        }
        k += 1.0;
    }
}

/// resample (scipy.signal.resample_poly with its defaults): up / down by the reduced
/// ratio, FIR = firwin(2 * 10 * max + 1, 1 / max, kaiser 5.0) * up, output aligned to
/// the input, length ceil(n * up / down).
pub fn resample(x: &[f64], rate_in: u32, rate_out: u32) -> Vec<f64> {
    if rate_in == rate_out {
        return x.to_vec();
    }
    let g = gcd(rate_in, rate_out);
    let (up, down) = ((rate_out / g) as usize, (rate_in / g) as usize);
    let n_in = x.len();
    let n_out = (n_in * up).div_ceil(down);
    let max_rate = up.max(down);
    let half = 10 * max_rate;
    let taps = 2 * half + 1;
    let fc = 1.0 / max_rate as f64;
    let alpha = half as f64;
    let i0b = bessel_i0(5.0);
    let mut h: Vec<f64> = (0..taps).map(|i| {
        let m = i as f64 - alpha;
        let sinc = if m == 0.0 { 1.0 } else { (PI * fc * m).sin() / (PI * fc * m) };
        let r = 2.0 * i as f64 / (taps - 1) as f64 - 1.0;
        fc * sinc * bessel_i0(5.0 * (1.0 - r * r).max(0.0).sqrt()) / i0b
    }).collect();
    let s: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v = *v / s * up as f64);
    // zero padding in front so that output sample 0 is at the filter's centre
    let pre = down - half % down;
    let mut hp = vec![0.0; pre];
    hp.extend_from_slice(&h);
    let remove = (half + pre) / down;
    // y[k] = sum_j hp[j] * u[k down - j], u = x upsampled by up (zeros between)
    (0..n_out).map(|i| {
        let k = (remove + i) * down;
        // j = k - m up for input sample m: j in 0..hp.len()
        let m_hi = (k / up).min(n_in.saturating_sub(1));
        let m_lo = (k + 1).saturating_sub(hp.len()).div_ceil(up);
        let mut acc = 0.0;
        if n_in > 0 && m_lo <= m_hi {
            for m in m_lo..=m_hi {
                acc += hp[k - m * up] * x[m];
            }
        }
        acc
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip() {
        let x: Vec<f64> = (0..100).map(|i| (i as f64 * 0.1).sin() * 0.5).collect();
        for sp in ["both", "left", "right"] {
            let (y, r) = read(&write(&x, 48000, sp)).unwrap();
            assert_eq!(r, 48000);
            assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-4));
        }
    }

    #[test]
    fn resample_keeps_a_tone() {
        let x: Vec<f64> = (0..44100).map(|i| (2.0 * PI * 1000.0 * i as f64 / 44100.0).sin()).collect();
        let y = resample(&x, 44100, 48000);
        assert_eq!(y.len(), 48000);
        for (i, v) in y.iter().enumerate().take(47000).skip(1000) {
            assert!((v - (2.0 * PI * 1000.0 * i as f64 / 48000.0).sin()).abs() < 1e-3);
        }
    }
}
