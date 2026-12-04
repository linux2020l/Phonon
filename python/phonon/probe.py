"""Channel probe: a test signal that measures a real audio path, run by the Rust core
(core/phonon-core/src/probe.rs, the same code as the apps' Channel screen; DECISIONS I4).

Play the probe WAV through the path under test (speaker -> mic, radio, cable), record
it, and analyze() the recording. The report tells WHY a transmission does or does not
decode on that path:

  * frequency response and the usable band -> which OFDM profile fits;
  * SNR in 3 kHz per profile band, PEAK reference: the probe has the same peak level as
    a real transmission, so the numbers hold for the same volume settings;
  * echo energy that arrives later than each profile's cyclic prefix can absorb
    (inter-symbol interference, an SNR ceiling that more volume cannot fix);
  * clock error (ppm) between the two devices, frequency offset;
  * linearity of the level (AGC / compressor / limiter) and harmonic distortion;
  * clipping of the recording.

The probe's layout and the method are in probe.rs's module comment. This module only
turns the core's answer into a report object for probe.py and hwtest.py (and writes the
impulse response for channel.py). The probe format is a measurement tool, not part of
the on-air protocol.
"""
from __future__ import annotations

from types import SimpleNamespace

import numpy as np
import phonon_core as _core

_INFO = _core.probe_info()
FS = int(_INFO["fs"])
AMPLITUDE = _INFO["amplitude"]                 # the same peak as a real transmission
P_REF = AMPLITUDE ** 2 / 2                     # a full-level sine's power: the SNR reference
PREAMBLE_A_S = _INFO["preamble_a_s"]           # where preamble A starts in the probe file
STEPS_DB = list(_INFO["steps_db"])             # the level steps, dB re full level
GUARD_MS = dict(_INFO["guard_ms"])             # per profile: echo it absorbs (prefix - backoff)
PROFILE_COLORS = {"narrow": "#1baf7a", "room": "#e87ba4", "air": "#eb6834", "ultra": "#7b6be8"}

_ARRAYS = ("freqs", "response_db", "noise_psd", "snr_density_db", "ir_t_ms", "ir_db",
           "impulse_response")


class ProbeError(Exception):
    """The recording holds no probe that can be measured (e.g. not found)."""


class ProbeReport(SimpleNamespace):
    """The core's report: start, clock_ratio, clock_ppm, freq_offset_hz, sync_scores,
    rec_peak_dbfs, clipped_samples, noise_dbfs_3k, freqs / response_db / noise_psd /
    snr_density_db (numpy), ir_t_ms / ir_db, bands and extra_bands (name, band_hz,
    snr_db, sir_db, effective_db), sweep_hz, steps_rx_db, steps_thd_pct, warnings,
    suggest [(MODEM/FEC, effective SNR, SNR it worked at live, run)], impulse_response."""

    @property
    def steps_deviation_db(self) -> list[float]:
        return [rx - tx for rx, tx in zip(self.steps_rx_db, STEPS_DB)]


def make_probe() -> np.ndarray:
    """The probe signal (mono, 48 kHz, peak AMPLITUDE, 12.8 s)."""
    return np.asarray(_core.probe_make())


def analyze(x) -> ProbeReport:
    """Measure a recording of the probe (48 kHz mono; it may start early)."""
    try:
        d = _core.probe_analyze(np.asarray(x, dtype=np.float64).tolist())
    except ValueError as e:
        raise ProbeError(str(e)) from None
    for k in _ARRAYS:
        d[k] = np.asarray(d[k])
    d["sweep_hz"] = tuple(d["sweep_hz"])
    d["bands"] = [SimpleNamespace(**b) for b in d["bands"]]
    d["extra_bands"] = [SimpleNamespace(**b) for b in d["extra_bands"]]
    return ProbeReport(**d)


def save_impulse_response(path, report: ProbeReport) -> None:
    """Write the measured impulse response as a 48 kHz WAV (peak 0.9; 16 bit covers its
    ~60 dB range). channel.load_impulse_response() reads it back."""
    from . import audio_io
    h = report.impulse_response
    audio_io.write_wav(path, 0.9 * h / np.max(np.abs(h)), FS)
