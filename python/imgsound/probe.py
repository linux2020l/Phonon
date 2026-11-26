"""Channel probe: a test signal that measures a real audio path.

Play the probe WAV through the path under test (speaker -> mic, radio, cable),
record it, and analyze() the recording. The report tells WHY a transmission
does or does not decode on that path:

  * frequency response and the usable band -> which OFDM profile fits;
  * SNR in 3 kHz per profile band, PEAK reference (as in the M5-M7 tables):
    the probe has the same peak level as a real transmission (pipeline.AMPLITUDE),
    so the numbers hold for the same volume settings;
  * echo energy that arrives later than each profile's cyclic prefix can absorb
    (inter-symbol interference, an SNR ceiling that more volume cannot fix);
  * clock error (ppm) between the two devices, frequency offset;
  * linearity of the level (AGC / compressor / limiter) and harmonic distortion;
  * clipping of the recording.

Probe layout (all tones at peak 0.5, times from the start of the file):

  0.0 s   1.0 s silence  (lead-in: speakers and Bluetooth wake up)
  1.0 s   preamble A     (sync.make_preamble, 0.4 s: timing reference)
  1.4 s   2.0 s silence  (noise floor; the first 0.5 s is skipped: reverb of A)
  3.4 s   4.0 s exponential sweep 100 -> 22000 Hz (frequency + impulse response;
                 16000 Hz in probes made before 2026-11-25, still understood)
  7.4 s   1.0 s silence  (the impulse response rings out)
  8.4 s   5 x 0.5 s 1 kHz tone at -24, -18, -12, -6, 0 dB (level steps)
  10.9 s  0.5 s silence
  11.4 s  preamble B     (with A: clock error)
  11.8 s  1.0 s silence

Impulse response: the received sweep divided by the sent one in the frequency
domain (regularized deconvolution). With an exponential sweep, harmonic
distortion lands at NEGATIVE delays (k-th harmonic at -T*ln(k)/ln(f2/f1)), so it
does not pollute the linear impulse response we look at.
The probe format is a measurement tool, not part of the on-air protocol.
"""

from dataclasses import dataclass, field

import numpy as np
from scipy import signal as sps
from scipy.fft import irfft, next_fast_len, rfft

from . import channel, pipeline, sync

FS = 48000
AMPLITUDE = pipeline.AMPLITUDE          # same peak as a real transmission
P_REF = AMPLITUDE ** 2 / 2              # power of a sine with that peak (peak reference)

LEAD_S = 1.0
NOISE_S, NOISE_SKIP_S = 2.0, 0.5
SWEEP_S, SWEEP_F = 4.0, (100.0, 22000.0)
# Probes made before 2026-11-25 (hardware runs 1-10, their hwtest files) swept
# only to 16 kHz. analyze() finds out which sweep a recording holds, so old
# recordings still give the same results.
LEGACY_SWEEP_F = (100.0, 16000.0)

# Bands above the current profiles, reported for information only (no profile
# uses them yet): is there anything usable above 15 kHz on this path? Their echo
# SIR is computed with the `air` profile's prefix (the wide profile's until 2026-11-26).
CANDIDATE_BANDS = [("15-18k", (15000.0, 18000.0)), ("18-20k", (18000.0, 20000.0)),
                   ("20-21.3k", (20000.0, 21300.0)), ("wide20", (300.0, 20000.0))]
RING_S = 1.0
STEP_S, STEP_FREQ, STEPS_DB = 0.5, 1000.0, (-24.0, -18.0, -12.0, -6.0, 0.0)
GAP_S, TAIL_S = 0.5, 1.0

# Positions relative to the start of preamble A, in seconds (the receiver only
# knows where A is, so everything is measured from there).
_PRE = sync.PREAMBLE_SECONDS
T_NOISE = _PRE + NOISE_SKIP_S
T_SWEEP = _PRE + NOISE_S
T_STEPS = T_SWEEP + SWEEP_S + RING_S
T_B = T_STEPS + len(STEPS_DB) * STEP_S + GAP_S
PREAMBLE_A_S = LEAD_S   # where preamble A starts in the probe file

# Which profile tolerates how much echo: an OFDM FFT window starts `backoff`
# samples before the prefix ends, so echoes up to cp - backoff after the main
# path (and pre-echoes up to backoff before it) cause no interference.
# Values from modem_ofdm.PROFILES (imported lazily below to avoid a cycle).
PROFILE_COLORS = {"narrow": "#1baf7a", "room": "#e87ba4", "air": "#eb6834", "ultra": "#7b6be8"}

# Lowest EFFECTIVE SNR (noise and echo combined, as this probe reports it) of
# the mode's profile at which the mode delivered the whole picture in a real
# hardware run (docs/HARDWARE_TESTS.md), fastest mode first: (MODEM/FEC, probe
# band, dB rounded down to 0.5, run). Measured points, not thresholds: a mode
# may well work lower.
# Until run 6 this was a table of simulator thresholds, but the simulator's
# numbers already include the echoes, which the effective SNR counts again:
# it suggested only fsk4 for a path on which all seven modes then decoded.
# Only a hint for what to try first; the real test is decode.py.
KNOWN_WORKING_DB = [
    ("room-16qam/ldpc", "room", 21.5, 7),          # 6.5 s (v4); run 7 at the code's limit
    ("room-16qam/ldpc23", "room", 21.5, 7),
    ("room-16qam/ldpc12", "room", 21.5, 6),
    ("room-qpsk", "room", 19.5, 5),
    ("narrow-qpsk/ldpc12", "narrow", 13.0, 6),
    ("fsk4", "narrow", 7.5, 2),
]

IR_S = 0.3  # length of the impulse response kept for the simulator (from 5 ms before the peak)

NFFT = 9600  # 5 Hz bins for the frequency response and the noise spectrum


def _sec(t: float) -> int:
    return int(round(t * FS))


def _sweep(band: tuple[float, float] = SWEEP_F) -> np.ndarray:
    f1, f2 = band
    t = np.arange(_sec(SWEEP_S)) / FS
    rate = np.log(f2 / f1) / SWEEP_S
    x = np.sin(2 * np.pi * f1 / rate * (np.exp(rate * t) - 1))
    return AMPLITUDE * x * sps.windows.tukey(len(x), 0.01)  # 20 ms fades, no clicks


def _tone(amp: float) -> np.ndarray:
    t = np.arange(_sec(STEP_S)) / FS
    return amp * np.sin(2 * np.pi * STEP_FREQ * t) * sps.windows.tukey(len(t), 0.04)


def make_probe() -> np.ndarray:
    """The probe signal (mono float, 48 kHz, peak AMPLITUDE)."""
    pre = AMPLITUDE * sync.make_preamble(FS)
    silence = lambda s: np.zeros(_sec(s))
    steps = [_tone(AMPLITUDE * 10 ** (db / 20)) for db in STEPS_DB]
    x = np.concatenate([silence(LEAD_S), pre, silence(NOISE_S), _sweep(SWEEP_F), silence(RING_S),
                        *steps, silence(GAP_S), pre, silence(TAIL_S)])
    return x


# --- analysis -----------------------------------------------------------------

@dataclass
class BandResult:
    name: str
    band_hz: tuple[float, float]
    snr_db: float           # peak reference, in 3 kHz, from response + noise floor
    sir_db: float           # useful echo energy / energy outside the prefix window
    effective_db: float     # both combined (noise and ISI add up)


@dataclass
class ProbeReport:
    start: int                            # sample where preamble A begins in the recording
    clock_ratio: float                    # recording samples per sent sample
    clock_ppm: float                      # same sign as simulate.py --ppm
    freq_offset_hz: float
    sync_scores: tuple[float, float]
    rec_peak_dbfs: float
    clipped_samples: int
    noise_dbfs_3k: float                  # noise power in 3 kHz around 1-4 kHz, dBFS
    freqs: np.ndarray = field(repr=False)        # Hz
    response_db: np.ndarray = field(repr=False)  # |H|^2 in dB (rx / tx)
    noise_psd: np.ndarray = field(repr=False)    # one-sided, per Hz
    snr_density_db: np.ndarray = field(repr=False)  # SNR in 3 kHz if the whole band were like f
    ir_t_ms: np.ndarray = field(repr=False)
    ir_db: np.ndarray = field(repr=False)        # wideband impulse response envelope, dB re peak
    bands: list[BandResult] = field(default_factory=list)
    sweep_hz: tuple[float, float] = SWEEP_F       # the sweep found in the recording
    extra_bands: list[BandResult] = field(default_factory=list)  # CANDIDATE_BANDS it covers
    steps_rx_db: list[float] = field(default_factory=list)   # rx level re the 0 dB step
    steps_thd_pct: list[float] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)
    impulse_response: np.ndarray | None = field(default=None, repr=False)  # IR_S long, for --ir

    @property
    def steps_deviation_db(self) -> list[float]:
        return [rx - tx for rx, tx in zip(self.steps_rx_db, STEPS_DB)]


class ProbeError(Exception):
    pass


def _find_ab(x: np.ndarray):
    """Preambles A and B: the EARLIEST pair whose distance matches the layout
    (+-1000 ppm). Earliest, not strongest: in a hwtest recording transmissions
    with the same preamble follow the probe, and two of their segment preambles
    could happen to be ~10.4 s apart too."""
    found = sync.find_all_preambles(x, FS)
    nominal = _sec(T_B)
    for i, a in enumerate(found):
        for b in found[i + 1:]:
            if abs((b.start - a.start) / nominal - 1) < 1e-3:
                return a, b
    if found:  # only one preamble heard: no clock measurement, assume 0 ppm
        return max(found, key=lambda r: r.score), None
    raise ProbeError("no preamble found: is this a recording of the probe? "
                     "Check the volume and that the whole probe was recorded.")


def _tone_amplitude(x: np.ndarray, freq: float) -> float:
    """Amplitude of a sine at `freq` in x (least squares on cos + sin)."""
    t = np.arange(len(x)) / FS
    basis = np.stack([np.cos(2 * np.pi * freq * t), np.sin(2 * np.pi * freq * t)], axis=1)
    coef, *_ = np.linalg.lstsq(basis, x, rcond=None)
    return float(np.hypot(*coef))


def _ir_window() -> np.ndarray:
    """NFFT-long window for the impulse response: 2 ms fade-in (the peak sits at
    5 ms and must not be attenuated), flat, 20 ms fade-out."""
    w = np.ones(NFFT)
    up, down = _sec(0.002), _sec(0.02)
    w[:up] = np.sin(np.pi / 2 * np.arange(up) / up) ** 2
    w[-down:] = np.cos(np.pi / 2 * np.arange(down) / down) ** 2
    return w


def _band_taper(f: np.ndarray, f_lo: float, f_hi: float, edge: float = 200.0) -> np.ndarray:
    """1 inside the band, raised-cosine edges `edge` Hz wide, 0 outside.

    A brick-wall mask would make the band-limited impulse response ring like a
    sinc (decaying only as 1/t), which would look like late echo energy. The
    ringing lasts ~1/edge: 200 Hz -> ~5 ms, well inside every guard interval.
    """
    w = np.clip(np.minimum(f - (f_lo - edge / 2), (f_hi + edge / 2) - f) / edge, 0, 1)
    return np.sin(np.pi / 2 * w) ** 2


def _profiles():
    from . import modem_ofdm
    return modem_ofdm.PROFILES


def analyze(x: np.ndarray) -> ProbeReport:
    """Measure the channel from a recording of make_probe() (mono, 48 kHz)."""
    x = np.asarray(x, dtype=np.float64)
    x = x - np.mean(x)  # a DC offset would show up as low-frequency "noise"
    warnings: list[str] = []
    a, b = _find_ab(x)

    # Clock: the recording's time axis is stretched by `ratio` against the TX.
    if b is not None:
        ratio = (b.start - a.start) / _sec(T_B)
        freq_offset = (a.freq_offset_hz + b.freq_offset_hz) / 2
        scores = (a.score, b.score)
    else:
        ratio, freq_offset, scores = 1.0, a.freq_offset_hz, (a.score, 0.0)
        warnings.append("only one preamble found: clock error not measured (assumed 0)")
    # channel.clock_offset(ppm) gives ratio 1 / (1 + ppm*1e-6): same sign here.
    clock_ppm = (1 / ratio - 1) * 1e6
    pos = lambda t: a.start + int(round(t * FS * ratio))

    # The clock error is NOT undone by resampling: over the 4 s sweep 30 ppm is
    # ~6 samples of drift. That only tilts the phase of H, not its magnitude, and
    # blurs the impulse response by 0.1 ms, negligible against 4-20 ms prefixes.
    # (Checked: resampling by the measured ratio first changed the result by < 0.05 dB.)

    # Recording level.
    peak = float(np.max(np.abs(x)))
    clipped = int(np.sum(np.abs(x) >= 0.98 * max(peak, 1e-12))) if peak >= 0.95 else 0
    if peak >= 0.95 and clipped > 10:
        warnings.append(f"recording clips ({clipped} samples at full scale): turn the volume down")

    # Noise floor (one-sided PSD, per Hz).
    noise = x[pos(T_NOISE): pos(T_NOISE + NOISE_S - NOISE_SKIP_S)]
    if len(noise) < NFFT:
        raise ProbeError("recording ends too early (noise section missing)")
    freqs, noise_psd = sps.welch(noise, FS, nperseg=NFFT)
    noise_psd = np.maximum(noise_psd, 1e-20)

    # Impulse response by regularized deconvolution of the sweep.
    guard = _sec(0.05)  # start a bit early: acoustic delay + timing error
    s0 = pos(T_SWEEP) - guard
    seg = x[s0: s0 + guard + _sec(SWEEP_S + RING_S)]
    if s0 < 0 or len(seg) < guard + _sec(SWEEP_S + RING_S):
        raise ProbeError("recording ends too early (sweep section missing)")
    n = next_fast_len(len(seg) + _sec(SWEEP_S))
    R = rfft(seg, n)
    fbin = np.fft.rfftfreq(n, 1 / FS)

    def deconvolve(band):
        S = rfft(_sweep(band), n)
        excited = (fbin >= band[0] * 1.2) & (fbin <= band[1] / 1.03)
        # Regularization (avoids dividing by ~0) relative to the WEAKEST excited
        # bin: an exponential sweep has 1/f energy, 23 dB less at 22 kHz than at
        # 100 Hz, so a fraction of the maximum would bias the top of the band down.
        eps = 1e-3 * np.min(np.abs(S[excited]) ** 2)
        H = R * np.conj(S) / (np.abs(S) ** 2 + eps)
        H[~excited] = 0  # the sweep did not excite these
        return H, irfft(H, n)

    # Which sweep does the recording hold? Deconvolved with the right one, the
    # impulse response is a sharp peak; with the wrong one (other end frequency)
    # it is smeared over the whole sweep. Peak / median of |h| tells them apart.
    def sharpness(h):
        a = np.abs(h[: _sec(1.0)])
        return float(a.max() / max(np.median(a), 1e-20))

    tried = [(band, *deconvolve(band)) for band in (SWEEP_F, LEGACY_SWEEP_F)]
    sweep_band, H, h = max(tried, key=lambda t: sharpness(t[2]))
    if sweep_band != SWEEP_F:
        warnings.append(f"old probe (sweep to {sweep_band[1]:.0f} Hz): nothing is measured "
                        "above that; make a new probe for the high bands")
    p = int(np.argmax(np.abs(h[: _sec(1.0)])))

    # Frequency response from a 200 ms window of the impulse response: keeps the
    # direct sound and the reverb an OFDM symbol sees, drops the noise beyond.
    lo = max(p - _sec(0.005), 0)
    win = h[lo: lo + NFFT] * _ir_window()
    Hw2 = np.abs(rfft(win, NFFT)) ** 2  # same 5 Hz grid as `freqs`
    response_db = 10 * np.log10(np.maximum(Hw2, 1e-20))
    snr_density = Hw2 * P_REF / (noise_psd * channel.NOISE_REF_BW_HZ)
    snr_density_db = 10 * np.log10(np.maximum(snr_density, 1e-20))

    # Per profile: SNR over its band, and echo energy outside its prefix window.
    def band_result(name, band_hz, cp, backoff):
        f_lo, f_hi = band_hz
        m = (freqs >= f_lo) & (freqs <= f_hi)
        snr = 10 * np.log10(np.mean(Hw2[m]) * P_REF / (np.mean(noise_psd[m]) * channel.NOISE_REF_BW_HZ))
        hb = irfft(H * _band_taper(fbin, f_lo, f_hi), n)
        e = hb ** 2
        pb = int(np.argmax(e[: _sec(1.0)]))
        floor = np.mean(e[pb + _sec(0.5): pb + _sec(0.9)])  # deconvolution noise per sample
        ok_lo, ok_hi = pb - backoff, pb + cp - backoff
        useful = np.sum(e[max(ok_lo, 0): ok_hi])
        late = (np.sum(e[max(pb - _sec(0.02), 0): max(ok_lo, 0)]) + np.sum(e[ok_hi: pb + _sec(0.4)])
                - floor * (_sec(0.42) - cp))
        sir = 10 * np.log10(useful / max(late, useful * 1e-5))  # capped at 50 dB
        eff = -10 * np.log10(10 ** (-snr / 10) + 10 ** (-sir / 10))
        return BandResult(name, band_hz, float(snr), float(sir), float(eff))

    profiles = _profiles()
    # the ultra profile's band is its baseband; on air it is 17 kHz higher (imgsound.ultra)
    from . import ultra
    bands = [band_result(name, ultra.ON_AIR_HZ if name == "ultra" else prof.band_hz,
                         prof.cp, prof.backoff) for name, prof in profiles.items()]
    air = profiles["air"]
    extra = [band_result(name, band, air.cp, air.backoff) for name, band in CANDIDATE_BANDS
             if band[1] <= sweep_band[1] / 1.03]

    # Impulse response envelope for the plot (wideband, dB re its peak).
    # The impulse response for the simulator (simulate.py / sweep.py --ir):
    # 5 ms before the main path, IR_S in total, 20 ms fade-out at the end.
    ir = h[np.clip(p - _sec(0.005) + np.arange(_sec(IR_S)), 0, n - 1)].copy()
    ir[-_sec(0.02):] *= np.cos(np.pi / 2 * np.arange(_sec(0.02)) / _sec(0.02)) ** 2

    # Envelope via the analytic signal: one smooth curve instead of the
    # carrier-frequency wiggles of h itself.
    t_ir = np.arange(-_sec(0.005), _sec(0.1))
    env = np.abs(sps.hilbert(h[np.clip(p + t_ir, 0, n - 1)])) ** 2
    ir_db = 10 * np.log10(np.maximum(env / env.max(), 1e-8))

    # Level steps: amplitude and harmonics of each 1 kHz step (middle 0.3 s).
    amps, thd = [], []
    for i in range(len(STEPS_DB)):
        t0 = T_STEPS + i * STEP_S + 0.1
        seg_s = x[pos(t0): pos(t0 + 0.3)]
        if len(seg_s) < _sec(0.29):
            raise ProbeError("recording ends too early (level steps missing)")
        a1 = _tone_amplitude(seg_s, STEP_FREQ)
        harm = [_tone_amplitude(seg_s, k * STEP_FREQ) for k in range(2, 6)]
        amps.append(a1)
        thd.append(100 * float(np.sqrt(np.sum(np.square(harm)))) / max(a1, 1e-12))
    steps_rx_db = [20 * np.log10(max(v, 1e-12) / amps[-1]) for v in amps]
    dev = [rx - tx for rx, tx in zip(steps_rx_db, STEPS_DB)]
    if max(abs(d) for d in dev) > 2.0:
        warnings.append("level is not linear (AGC / compressor / limiter in the path): "
                        "the noise measured in the silence may be pumped up by the AGC")
    if thd[-1] > 5.0:
        warnings.append(f"distortion {thd[-1]:.0f} % at full level: the speaker or a "
                        "limiter overloads, turn the volume down")

    m = (freqs >= 1000) & (freqs <= 4000)
    noise_dbfs = 10 * np.log10(np.mean(noise_psd[m]) * channel.NOISE_REF_BW_HZ)

    return ProbeReport(
        start=int(a.start), clock_ratio=float(ratio), clock_ppm=float(clock_ppm), freq_offset_hz=float(freq_offset),
        sync_scores=tuple(float(s) for s in scores),
        rec_peak_dbfs=float(20 * np.log10(max(peak, 1e-12))), clipped_samples=clipped,
        noise_dbfs_3k=float(noise_dbfs), freqs=freqs, response_db=response_db,
        noise_psd=noise_psd, snr_density_db=snr_density_db,
        ir_t_ms=t_ir / FS * 1000, ir_db=ir_db, bands=bands,
        sweep_hz=sweep_band, extra_bands=extra,
        steps_rx_db=steps_rx_db, steps_thd_pct=thd, warnings=warnings, impulse_response=ir)


def suggest_modems(report: ProbeReport) -> list[tuple[str, float, float, int]]:
    """(modem, effective SNR of its band, SNR it worked at before, run) for every
    mode whose band is at least as good as in the run where it worked, fastest
    first (KNOWN_WORKING_DB)."""
    eff = {b.name: b.effective_db for b in report.bands}
    return [(m, eff[band], db, run) for m, band, db, run in KNOWN_WORKING_DB
            if band in eff and eff[band] >= db]


def save_impulse_response(path, report: ProbeReport) -> None:
    """Write the measured impulse response as a 48 kHz WAV (peak 0.9; 16 bit
    covers its ~60 dB range). channel.load_impulse_response() reads it back."""
    from . import audio_io
    h = report.impulse_response
    audio_io.write_wav(path, 0.9 * h / np.max(np.abs(h)), FS)
