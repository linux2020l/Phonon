//! The channel test (the Channel screen): the probe signal (ic::probe::make_probe, 12.8 s)
//! and what a recording of it says about the path, per modem against what it needs.

use phonon_core as ic;
use serde::Serialize;

use crate::modems::table;
use crate::Result;

/// The probe as PCM16 stereo for the chosen speaker ("both", "left", "right"), at a level.
pub fn probe_pcm16(speaker: &str, level: f64) -> Vec<u8> {
    let x: Vec<f64> = ic::probe::make_probe().iter().map(|v| v * level).collect();
    crate::pcm16_stereo(&x, speaker)
}

/// One band of the path: the SNR, the echo's SIR, the two together.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Band {
    pub name: String,
    pub lo: f64,
    pub hi: f64,
    pub snr: f64,
    pub sir: f64,
    pub eff: f64,
}

/// A modem's SNR measured in its band against what it needs (rx_status::need_db: the same
/// marks as the receive SNR bar; E29).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModemMargin {
    pub id: String,
    pub profile: String,
    pub need: f64,
    pub eff: f64,
    pub margin: f64,
}

/// What a recording of the probe says.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProbeView {
    pub clock_ppm: f64,
    pub freq_offset_hz: f64,
    pub peak_dbfs: f64,
    pub clipped: usize,
    pub noise_dbfs_3k: f64,
    pub bands: Vec<Band>,
    pub extra_bands: Vec<Band>,
    /// the response on ~240 log-spaced points: (Hz, dB)
    pub response: Vec<(f64, f64)>,
    pub warnings: Vec<String>,
    pub modems: Vec<ModemMargin>,
}

/// A recording of the probe (48 kHz) -> what it says.
pub fn analyze(x: &[f64]) -> Result<ProbeView> {
    let r = ic::probe::analyze(x)?;
    let band = |b: &ic::probe::BandResult| Band { name: b.name.clone(), lo: b.band_hz.0, hi: b.band_hz.1,
                                                   snr: b.snr_db, sir: b.sir_db, eff: b.effective_db };
    // the response on ~240 log-spaced points (enough for a plot, small for the screen)
    let mut response = vec![];
    if r.freqs.len() > 1 {
        let (lo, hi) = (100f64.max(r.freqs[1]), r.sweep_hz.1);
        for k in 0..240 {
            let f = lo * (hi / lo).powf(k as f64 / 239.0);
            let i = r.freqs.partition_point(|&v| v < f).min(r.freqs.len() - 1);
            if r.response_db[i].is_finite() {
                response.push((r.freqs[i], r.response_db[i]));
            }
        }
    }
    let mut modems = vec![];
    if let Some(rows) = table()["modems"].as_object() {
        for (id, row) in rows {
            if row["analog"].as_bool() == Some(true) {
                continue;
            }
            // (the probe measures by band: "ultra-room" is ultra's, "room-move" room's)
            let profile = ic::modems::profile(id).split('-').next().unwrap_or("");
            let Some(b) = r.bands.iter().find(|b| b.name == profile) else { continue };
            let Some(need) = ic::rx_status::need_db(id, ic::tx::default_fec(id)) else { continue };
            modems.push(ModemMargin { id: id.clone(), profile: profile.to_string(), need, eff: b.effective_db,
                                      margin: b.effective_db - need });
        }
    }
    Ok(ProbeView { clock_ppm: r.clock_ppm, freq_offset_hz: r.freq_offset_hz, peak_dbfs: r.rec_peak_dbfs,
                   clipped: r.clipped_samples, noise_dbfs_3k: r.noise_dbfs_3k,
                   bands: r.bands.iter().map(band).collect(), extra_bands: r.extra_bands.iter().map(band).collect(),
                   response, warnings: r.warnings.clone(), modems })
}

/// A WAV file of the probe (any rate) -> what it says.
pub fn analyze_wav(wav: &[u8]) -> Result<ProbeView> {
    let (x, rate) = ic::wav::read(wav).map_err(crate::invalid)?;
    analyze(&ic::wav::resample(&x, rate, crate::FS as u32))
}
