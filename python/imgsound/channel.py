"""Channel simulator: imitates what a radio, acoustic or cable path does to audio.

Processing chain (each stage is skipped if the model does not use it):

    TX radio:  pre-emphasis -> soft limiter -> TX band-pass
    "air":     echoes or a measured impulse response -> HF fading (Watterson)
               -> frequency offset
    RX radio:  de-emphasis -> + noise -> RX band-pass

Why in this order:
* The limiter sits AFTER pre-emphasis, as in a real FM transmitter (the deviation
  limiter). So high audio frequencies, boosted by pre-emphasis, clip first.
  This is exactly the trap for OFDM with a high peak-to-average ratio.
* Noise is added AFTER de-emphasis. In real FM the discriminator noise rises
  with frequency (parabolic spectrum), and de-emphasis roughly flattens it.
  Adding white noise after de-emphasis is a simple approximation of that result.

SNR convention: signal power / noise power **in a 3 kHz bandwidth**. This is the
usual amateur-radio convention (codec2/FreeDV use it too), so our numbers can be
compared with theirs. Signal power is measured over the active part of the
signal only (silence before/after it is not counted).

These are simple models meant to catch gross problems early. They do not
replace tests over real radios.
"""

from dataclasses import dataclass, field, replace
from pathlib import Path

import numpy as np
from scipy import signal as sps
from scipy.fft import next_fast_len

NOISE_REF_BW_HZ = 3000.0


@dataclass(frozen=True)
class ChannelModel:
    name: str
    description: str = ""
    band_hz: tuple[float, float] | None = None  # band-pass edges (TX and RX)
    filter_order: int = 4                        # Butterworth order per edge
    emphasis_tau_s: float | None = None          # pre/de-emphasis time constant
    limiter_level: float | None = None           # soft-clip level (full scale = 1.0)
    echoes: tuple[tuple[float, float], ...] = () # (delay seconds, relative gain)
    freq_offset_hz: float = 0.0                  # shift of the whole spectrum
    dropouts: tuple[float, float] | None = None  # (events per second, duration s)
    clock_ppm: float = 0.0                       # RX sound card clock error vs TX
    # A MOVING reflector (a hand waved near the speaker or the mic), see
    # add_moving_echo: (mean extra delay s, relative gain, motion amplitude m,
    # motion frequency Hz).
    moving_echo: tuple[float, float, float, float] | None = None
    # The speaker or the mic itself MOVES (a phone in a hand): the whole signal
    # is time-warped, see moving_source: (amplitude m, motion frequency Hz).
    moving_source: tuple[float, float] | None = None
    # A MEASURED impulse response (probe.py / hwtest.py write one per recording),
    # applied in the "air" stage. compare=False: numpy arrays do not support ==.
    impulse_response: np.ndarray | None = field(default=None, compare=False, repr=False)
    # HF ionospheric path (Watterson model, see watterson): (differential delay s,
    # Doppler / frequency spread Hz) of two equal, independently fading paths.
    hf_fading: tuple[float, float] | None = None
    # Receiver AGC (automatic gain control), see agc(): (attack s, release s).
    # SSB receivers: fast ~(0.002, 0.1), slow ~(0.01, 1.0).
    agc: tuple[float, float] | None = None


MODELS: dict[str, ChannelModel] = {
    "ideal": ChannelModel(
        "ideal", "no distortion, only noise (for checking against theory)"),
    "cable": ChannelModel(
        "cable", "USB-C audio cable: AC coupling + anti-alias roll-off",
        band_hz=(100.0, 16000.0), filter_order=2),
    "fm": ChannelModel(
        "fm", "NBFM radio: 300-2800 Hz, 750 us emphasis, deviation limiter",
        band_hz=(300.0, 2800.0), emphasis_tau_s=750e-6, limiter_level=0.4),
    "fm_fading": ChannelModel(
        "fm_fading", "fm + short signal dropouts (mobile flutter, squelch): 0.2/s x 150 ms",
        band_hz=(300.0, 2800.0), emphasis_tau_s=750e-6, limiter_level=0.4,
        dropouts=(0.2, 0.15)),
    "fm_mobile": ChannelModel(
        "fm_mobile", "fm + frequent long dropouts (driving, obstacles): 0.5/s x 300 ms",
        band_hz=(300.0, 2800.0), emphasis_tau_s=750e-6, limiter_level=0.4,
        dropouts=(0.5, 0.3)),
    "ssb": ChannelModel(
        "ssb", "SSB HF: 300-2700 Hz, 20 Hz tuning offset",
        band_hz=(300.0, 2700.0), freq_offset_hz=20.0),
    # HF skywave, 100-1000+ km (Watterson two-path model, ITU-R F.1487 / CCIR 520
    # conditions; the same as codec2's ch tool --mpg / --mpp / --mpd):
    "hf_good": ChannelModel(
        "hf_good", "SSB HF, CCIR good / ITU quiet: 2 fading paths, 0.5 ms apart, 0.1 Hz spread",
        band_hz=(300.0, 2700.0), hf_fading=(0.5e-3, 0.1)),
    "hf_moderate": ChannelModel(
        "hf_moderate", "SSB HF, CCIR moderate: 2 fading paths, 1 ms apart, 0.5 Hz spread",
        band_hz=(300.0, 2700.0), hf_fading=(1e-3, 0.5)),
    "hf_poor": ChannelModel(
        "hf_poor", "SSB HF, CCIR poor / ITU disturbed: 2 fading paths, 2 ms apart, 1 Hz spread",
        band_hz=(300.0, 2700.0), hf_fading=(2e-3, 1.0)),
    "hf_disturbed": ChannelModel(
        "hf_disturbed", "SSB HF, worse than CCIR poor (codec2 'mpd'): 4 ms apart, 2 Hz spread",
        band_hz=(300.0, 2700.0), hf_fading=(4e-3, 2.0)),
    "acoustic": ChannelModel(
        "acoustic", "phone speaker -> mic at close range: 500-7000 Hz, room echoes",
        band_hz=(500.0, 7000.0),
        echoes=((0.0015, 0.4), (0.006, 0.25), (0.015, 0.1))),
    # Near ultrasound (the ultra-* modems): a phone speaker and mic roll off above
    # ~20 kHz; air absorbs a little more, echoes are weaker than in "acoustic".
    "ultrasonic": ChannelModel(
        "ultrasonic", "speaker -> mic, near ultrasound: 16.5-21 kHz, room echoes",
        band_hz=(16500.0, 21000.0),
        echoes=((0.0015, 0.3), (0.006, 0.15), (0.015, 0.05))),
}


# --- individual stages ------------------------------------------------------

# Upper corner of the pre-emphasis: well above the audio band. Needed only to
# make the filter realizable (a pure "+6 dB/oct forever" filter does not exist).
_EMPHASIS_UPPER_HZ = 12000.0


def _emphasis_ba(tau_s: float, fs: int, inverse: bool) -> tuple[np.ndarray, np.ndarray]:
    """Digital pre-emphasis filter (b, a): +6 dB/octave above 1/(2*pi*tau).

    Analog prototype H(s) = (1 + s*tau) / (1 + s*tau2), converted with the
    bilinear transform. Normalized to 0 dB at 1 kHz: radios set the deviation
    with a 1 kHz tone. De-emphasis (inverse=True) is the exact inverse filter,
    so pre + de together are transparent when nothing happens in between.
    """
    tau2 = 1.0 / (2 * np.pi * _EMPHASIS_UPPER_HZ)
    b, a = sps.bilinear([tau_s, 1.0], [tau2, 1.0], fs)
    _, h = sps.freqz(b, a, worN=[1000.0], fs=fs)
    b = b / abs(h[0])
    return (a, b) if inverse else (b, a)


def emphasis(x: np.ndarray, tau_s: float, fs: int, inverse: bool = False) -> np.ndarray:
    b, a = _emphasis_ba(tau_s, fs, inverse)
    return sps.lfilter(b, a, x)


def soft_limit(x: np.ndarray, level: float) -> np.ndarray:
    """Soft clipper: linear for small signals, saturates smoothly at +-level."""
    return level * np.tanh(x / level)


def bandpass(x: np.ndarray, band_hz: tuple[float, float], fs: int, order: int) -> np.ndarray:
    # Causal filter (sosfilt, not filtfilt): real radios are causal, so their
    # group delay and its variation across the band are part of the channel.
    sos = sps.butter(order, band_hz, btype="bandpass", fs=fs, output="sos")
    return sps.sosfilt(sos, x)


def add_echoes(x: np.ndarray, echoes, fs: int) -> np.ndarray:
    """Direct path + delayed, attenuated copies (a crude room model)."""
    h = np.zeros(int(round(max(d for d, _ in echoes) * fs)) + 1)
    h[0] = 1.0
    for delay_s, gain in echoes:
        h[int(round(delay_s * fs))] += gain
    return sps.fftconvolve(x, h)[: len(x)]


SPEED_OF_SOUND = 343.0   # m/s, air at ~20 C


def add_moving_echo(x: np.ndarray, delay_s: float, gain: float, amplitude_m: float,
                    motion_hz: float, fs: int) -> np.ndarray:
    """Direct path + one echo from a reflector that moves back and forth.

    Models a hand waved near the speaker or the microphone. The reflector
    moves sinusoidally by +-amplitude_m along the reflection path, so the echo's
    path length changes by twice that (there and back):

        delay(t) = delay_s + 2 * amplitude_m * sin(2*pi*motion_hz*t) / c

    The echo is x read at t - delay(t) (linear interpolation; the delay changes
    by far less than a sample per sample). A changing delay IS the Doppler
    shift: f * 2v/c, with the hand's peak speed v = 2*pi*motion_hz*amplitude_m.
    Example: 10 cm at 1 Hz = 0.63 m/s, shift up to 55 Hz at 15 kHz, 11 Hz at 3 kHz.
    For OFDM worse than the shift itself: the echo's phase turns once every
    lambda/2 of hand movement (1.1 cm at 15 kHz), so the channel changes faster
    than a per-block channel estimate follows.
    """
    t = np.arange(len(x)) / fs
    delay = delay_s + 2 * amplitude_m * np.sin(2 * np.pi * motion_hz * t) / SPEED_OF_SOUND
    echo = np.interp(t - delay, t, x, left=0.0, right=0.0)
    return x + gain * echo


def moving_source(x: np.ndarray, amplitude_m: float, motion_hz: float, fs: int) -> np.ndarray:
    """The whole path gets longer and shorter: the phone moves back and forth by
    +-amplitude_m at motion_hz (a hand holding it). y(t) = x(t - d(t) / c),
    d(t) = amplitude_m * sin(2 pi motion_hz t): every frequency shifts by
    f * v / c (acoustic Doppler) and the timing wobbles. Peak speed
    v = 2 pi motion_hz amplitude_m: 5 cm at 1 Hz = 0.31 m/s, 18 Hz at 20 kHz.

    Windowed-sinc interpolation (32 taps, Kaiser): exact enough at 20 kHz,
    where the linear interpolation of add_moving_echo would itself be the
    error (-25 dB at 19 kHz)."""
    t = np.arange(len(x))
    pos = t - amplitude_m * np.sin(2 * np.pi * motion_hz * t / fs) / SPEED_OF_SOUND * fs
    half = 16
    taps = np.arange(-half + 1, half + 1)
    win = np.kaiser(2 * half, 8.0)
    xp = np.concatenate([np.zeros(half), x, np.zeros(half)])
    y = np.empty(len(x))
    for a in range(0, len(x), 1 << 15):
        pk = pos[a: a + (1 << 15)]
        i0 = np.floor(pk).astype(int)
        frac = pk - i0
        idx = i0[:, None] + taps[None, :] + half
        w = np.sinc(taps[None, :] - frac[:, None]) * win[None, :]
        y[a: a + len(pk)] = np.sum(xp[np.clip(idx, 0, len(xp) - 1)] * w, axis=1)
    return y


# Band over which the path's power gain is averaged: the band every compared
# system uses (our profiles, codec2, SSTV). A laptop speaker's response rises
# 7-10 dB above 6 kHz, where no signal is; counting that (a broadband sum of
# h^2) shifted every measured-room threshold up by ~8 dB.
GAIN_BAND_HZ = (300.0, 6000.0)


def propagation_gain(model: "ChannelModel", fs: int) -> float:
    """Power gain of the path's echoes and impulse response: mean |H(f)|^2 over
    GAIN_BAND_HZ.

    A property of the channel, the same for every signal; 1 for a path without
    echoes (the echo model's mean over a wide band is 1 + sum of gain^2).
    Used to refer the TX peak to the receiver for the peak SNR.
    """
    h = np.zeros(1)
    h[0] = 1.0
    if model.echoes:
        h = np.zeros(int(round(max(d for d, _ in model.echoes) * fs)) + 1)
        h[0] = 1.0
        for delay_s, gain in model.echoes:
            h[int(round(delay_s * fs))] += gain
    if model.impulse_response is not None:
        h = sps.fftconvolve(h, model.impulse_response)
    if len(h) == 1:
        return float(h[0] ** 2)
    spec = np.abs(np.fft.rfft(h, max(fs, len(h)))) ** 2   # >= 1 Hz resolution
    f = np.fft.rfftfreq(max(fs, len(h)), 1 / fs)
    band = (f >= GAIN_BAND_HZ[0]) & (f <= GAIN_BAND_HZ[1])
    return float(spec[band].mean())


def load_impulse_response(path: str | Path) -> np.ndarray:
    """Read an impulse response WAV (as written by probe.save_impulse_response),
    scaled so that the strongest path has gain 1 (like the echo model)."""
    from . import audio_io
    h, fs = audio_io.read_wav(path)
    if fs != 48000:
        raise ValueError(f"{path}: impulse response must be 48 kHz, not {fs}")
    return h / np.max(np.abs(h))


def measured_model(path: str | Path, base: ChannelModel | None = None) -> ChannelModel:
    """A channel that is `base` (default: ideal) + a measured impulse response.

    The measured response already contains the band limits, echoes and
    reverberation of the real path, so the base model's own echoes are dropped.
    """
    base = base or MODELS["ideal"]
    return replace(base, name=f"ir:{Path(path).stem}", echoes=(),
                   description=f"{base.name} + measured impulse response {Path(path).name}",
                   impulse_response=load_impulse_response(path))


def fading_gain(n: int, spread_hz: float, fs: int, rng: np.random.Generator,
                rate_hz: float = 100.0) -> np.ndarray:
    """A complex Rayleigh fading gain g(t), n samples at fs, E|g|^2 = 1.

    Complex white Gaussian noise at a low rate (rate_hz, far above the spread)
    filtered to a Gaussian Doppler spectrum whose "frequency spread" is
    2 sigma = spread_hz (the CCIR / ITU definition), then interpolated to fs.
    The filter is normalized by its energy, so the EXPECTED power is 1 (a
    single realization fades: that is the point).
    """
    m = int(np.ceil(n / fs * rate_hz)) + 4
    size = next_fast_len(max(m, 16 * int(rate_hz / max(spread_hz, 1e-3))))  # >> 1/spread
    w = rng.normal(size=size) + 1j * rng.normal(size=size)
    f = np.fft.fftfreq(size, 1 / rate_hz)
    sigma = spread_hz / 2
    h = np.exp(-f ** 2 / (4 * sigma ** 2))          # sqrt of exp(-f^2 / (2 sigma^2))
    h *= np.sqrt(size / (2 * np.sum(h ** 2)))       # E|g|^2 = 1 (w has power 2)
    g = np.fft.ifft(np.fft.fft(w) * h)[:m]
    t_low = np.arange(m) / rate_hz
    t = np.arange(n) / fs
    return np.interp(t, t_low, g.real) + 1j * np.interp(t, t_low, g.imag)


def watterson(x: np.ndarray, delay_s: float, spread_hz: float, fs: int,
              rng: np.random.Generator) -> np.ndarray:
    """HF ionospheric channel (Watterson, Juroshek, Bensema 1970; ITU-R F.1487):
    two paths of equal mean power, delay_s apart, each multiplied by its own
    independent Rayleigh fading gain (fading_gain). Works on the analytic
    signal (the fading is a complex gain on the RF carrier, i.e. on every audio
    frequency of an SSB signal alike). Mean power is kept.

    What it does to a modem: the two paths interfere, so the response has
    notches every 1/delay_s (1 kHz at 1 ms) that move as the gains change; the
    whole band fades for ~1/spread s at a time (deep fades of 10-20 dB, a few %
    of the time); the channel changes within a few 100 ms at 1 Hz spread.
    """
    n = len(x)
    a = sps.hilbert(x, N=next_fast_len(n))[:n]
    d = int(round(delay_s * fs))
    a2 = np.concatenate([np.zeros(d, complex), a[: n - d]])
    g1, g2 = fading_gain(n, spread_hz, fs, rng), fading_gain(n, spread_hz, fs, rng)
    return np.real((g1 * a + g2 * a2) / np.sqrt(2))


def agc(x: np.ndarray, fs: int, attack_s: float, release_s: float, block_s: float = 0.001) -> np.ndarray:
    """Receiver AGC: the gain follows the signal's peak envelope, rising peaks
    are caught within `attack_s`, falling ones let go over `release_s`, and the
    gain keeps that envelope at a constant level. As in a radio, it acts on
    signal + noise together and makes the received level change with the
    signal's own peaks: what an analog body (amplitudes = picture) must survive.
    Envelope per `block_s` (peak of |x|), smoothed by a one-pole filter with the
    attack / release time constants, gain interpolated back to every sample."""
    x = np.asarray(x, dtype=np.float64)
    n = max(1, int(round(block_s * fs)))
    m = -(-len(x) // n)
    peaks = np.abs(np.concatenate([x, np.zeros(m * n - len(x))])).reshape(m, n).max(axis=1)
    a_up = 1 - np.exp(-block_s / attack_s)
    a_dn = 1 - np.exp(-block_s / release_s)
    env = np.empty(m)
    e = peaks[0]
    for i, p in enumerate(peaks):              # one step per block: fast enough
        e += (a_up if p > e else a_dn) * (p - e)
        env[i] = e
    floor = 1e-3 * max(float(env.max()), 1e-12)   # no infinite gain in silence
    gain = 0.5 / np.maximum(env, floor)
    t = (np.arange(m) + 0.5) * n
    return x * np.interp(np.arange(len(x)), t, gain)


def frequency_shift(x: np.ndarray, offset_hz: float, fs: int) -> np.ndarray:
    """Shift every frequency component by offset_hz (as SSB mistuning does).

    Make the analytic signal (only positive frequencies, via the Hilbert
    transform), multiply by a complex exponential, take the real part.
    """
    n = len(x)
    analytic = sps.hilbert(x, N=next_fast_len(n))[:n]  # padded length = fast FFT
    t = np.arange(n) / fs
    return np.real(analytic * np.exp(2j * np.pi * offset_hz * t))


def add_dropouts(x: np.ndarray, rate_per_s: float, duration_s: float, fs: int,
                 rng: np.random.Generator) -> np.ndarray:
    """Mute the signal for duration_s at random moments (on average rate_per_s).

    Models burst errors: mobile flutter/fading, a squelch closing, a click.
    The number of events is Poisson-distributed, the positions uniform.
    """
    y = x.copy()
    n_events = rng.poisson(rate_per_s * len(x) / fs)
    width = int(duration_s * fs)
    for start in rng.integers(0, max(1, len(x) - width), n_events):
        y[start : start + width] = 0.0
    return y


def clock_offset(x: np.ndarray, ppm: float) -> np.ndarray:
    """Resample as if the receiver's sound card clock were off by `ppm`.

    Two independent devices (phone, PC, USB dongle) typically differ by
    20-100 ppm. 50 ppm at 48 kHz = 2.4 samples per second, i.e. 240 samples
    over a 100 s transmission - more than a whole 4-FSK symbol. A receiver
    that does not track timing drifts out of the symbols.

    Band-limited resampling (FFT, scipy.signal.resample), like a real sound
    card's. Until 2026-11-25 this was LINEAR interpolation, which dulls and
    distorts the top of the band with a fractional delay that sweeps over time:
    harmless below 6 kHz, but at 15-20 kHz it broke air-64qam completely (254
    of 256 codewords lost at 15 ppm, 0 with this) and made the high profiles
    look worse than they are. The signal is zero-padded to a fast FFT length
    first; the resulting ratio is off by < 1e-7 (0.1 ppm).
    """
    ratio = 1.0 + ppm * 1e-6
    n_out = int(len(x) / ratio)
    m = next_fast_len(len(x))
    y = sps.resample(np.concatenate([x, np.zeros(m - len(x))]), int(round(m / ratio)))
    return y[:n_out]


def active_power(x: np.ndarray) -> float:
    """Mean power over the part of x where the signal is present."""
    peak = np.max(np.abs(x))
    if peak == 0:
        return 0.0
    idx = np.flatnonzero(np.abs(x) > 0.01 * peak)
    return float(np.mean(x[idx[0] : idx[-1] + 1] ** 2))


def add_noise(x: np.ndarray, snr_db: float, fs: int, rng: np.random.Generator,
              signal_power: float | None = None) -> np.ndarray:
    """Add white Gaussian noise so that SNR in a 3 kHz bandwidth equals snr_db.

    signal_power: reference power; measured from x if not given.
    """
    if signal_power is None:
        signal_power = active_power(x)
    # N0 = one-sided noise power spectral density (power per Hz).
    n0 = signal_power / (10 ** (snr_db / 10) * NOISE_REF_BW_HZ)
    # White noise spread over 0..fs/2 has total power N0 * fs/2 = sigma^2.
    sigma = np.sqrt(n0 * fs / 2)
    return x + rng.normal(0.0, sigma, len(x))


# --- the whole channel ------------------------------------------------------

def peak_reference_power(x: np.ndarray) -> float:
    """Power of a sine wave with the same peak as x (99.99th percentile of |x|).

    A radio limits the PEAK (FM deviation, PEP). Signals with a high
    peak-to-average ratio (OFDM) then get less average power than a constant
    envelope signal (FSK) at the same setting. Quoting SNR against this
    reference compares modems as a peak-limited transmitter would.
    """
    peak = np.quantile(np.abs(x[np.abs(x) > 0]), 0.9999) if np.any(x) else 0.0
    return peak ** 2 / 2


def simulate(
    x: np.ndarray,
    model: ChannelModel,
    fs: int,
    snr_db: float | None = None,
    rng: np.random.Generator | None = None,
    snr_reference: str = "average",
) -> np.ndarray:
    """Pass audio x through the channel model. snr_db=None means no noise.

    snr_reference: "average" - SNR relative to the signal's mean power (default);
                   "peak"    - relative to a sine with the same peak (see
                               peak_reference_power) AT THE TRANSMITTER output,
                               times the path's power gain (propagation_gain):
                               fair for peak-limited transmitters.
    """
    rng = rng if rng is not None else np.random.default_rng()
    y = np.asarray(x, dtype=np.float64)

    # TX radio
    if model.emphasis_tau_s:
        y = emphasis(y, model.emphasis_tau_s, fs)
    if model.limiter_level:
        y = soft_limit(y, model.limiter_level)
    if model.band_hz:
        y = bandpass(y, model.band_hz, fs, model.filter_order)
    # The peak limit is at the TRANSMITTER (FM deviation, PEP, a speaker or DAC
    # at full scale), so the peak reference is taken here, before the path.
    # Measured after the echoes / room response instead, it charged every
    # signal for peaks the path itself creates: a frequency-selective path
    # undoes the TX peak reduction (OFDM 5.5 -> 13-14 dB peak-to-average in the
    # measured run-5 room, fsk4 2.9 -> 8.5 dB), i.e. ~8 dB more noise for OFDM
    # that a real transmitter would not cause.
    tx_peak_power = peak_reference_power(y) if snr_reference == "peak" else 0.0

    # propagation
    if model.echoes:
        y = add_echoes(y, model.echoes, fs)
    if model.impulse_response is not None:
        y = sps.fftconvolve(y, model.impulse_response)[: len(y)]
    if model.moving_echo:
        y = add_moving_echo(y, *model.moving_echo, fs)
    if model.moving_source:
        y = moving_source(y, *model.moving_source, fs)
    # Fading: the SNR is the MEAN SNR (as in every HF modem test), so the signal
    # power is taken before the fades; measured after them, a transmission that
    # happens to fall into a fade would get its noise lowered with it.
    pre_fading_power = active_power(y) if model.hf_fading else None
    if model.hf_fading:
        y = watterson(y, *model.hf_fading, fs, rng)
    if model.freq_offset_hz:
        y = frequency_shift(y, model.freq_offset_hz, fs)

    # Signal power for the SNR is measured BEFORE dropouts, so that a channel
    # with dropouts is compared with the same noise level as one without.
    if snr_reference == "peak":
        # TX peak scaled by the path's broadband power gain: the same noise
        # level for every signal with the same TX peak (as at a real receiver).
        signal_power = tx_peak_power * propagation_gain(model, fs)
    else:
        signal_power = (pre_fading_power if pre_fading_power is not None
                        else active_power(y) if model.dropouts else None)
    if model.dropouts:
        y = add_dropouts(y, *model.dropouts, fs, rng)

    # RX radio
    if model.emphasis_tau_s:
        y = emphasis(y, model.emphasis_tau_s, fs, inverse=True)
    if snr_db is not None:
        y = add_noise(y, snr_db, fs, rng, signal_power)
    if model.band_hz:
        y = bandpass(y, model.band_hz, fs, model.filter_order)
    if model.agc:
        y = agc(y, fs, *model.agc)
    if model.clock_ppm:
        y = clock_offset(y, model.clock_ppm)  # the RX sound card samples it

    return y
