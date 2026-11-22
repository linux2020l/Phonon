"""Synchronization: the preamble that tells the receiver where the signal starts
and how far its frequency is shifted.

Preamble = up-chirp (800 -> 2000 Hz, 0.2 s) followed by a down-chirp
(2000 -> 800 Hz, 0.2 s). Both lie inside the narrow "common band" that every
channel type passes (DESIGN.md 4.2).

The receiver finds each chirp with a matched filter (cross-correlation with a
copy of it). A chirp's autocorrelation is one sharp peak, so timing is precise
even in noise.

Why TWO chirps: a chirp couples frequency and time. If the whole signal is
shifted by df Hz (SSB mistuning), an up-chirp looks exactly like the same chirp
arriving earlier by df / k seconds (k = sweep rate in Hz/s), and a down-chirp
looks like it arrives LATER by the same amount. With a single chirp, a 20 Hz
offset moved our timing by 3.3 ms - almost a whole 4 ms FSK symbol. With both:
  * the average of the two peak positions is the true timing (errors cancel),
  * half their difference gives df itself, which the demodulator then corrects.

In M1/M2 the preamble only gives timing and frequency offset. Later (M6) it will
be followed by a robust header with the bandwidth profile and modulation.
"""

from dataclasses import dataclass

import numpy as np
from scipy.signal import butter, chirp, correlate, sosfiltfilt
from scipy.signal.windows import tukey

CHIRP_SECONDS = 0.2
PREAMBLE_SECONDS = 2 * CHIRP_SECONDS
F_LOW = 800.0    # Hz
F_HIGH = 2000.0  # Hz
SWEEP_RATE = (F_HIGH - F_LOW) / CHIRP_SECONDS  # k, Hz per second

# Largest frequency offset we look for. Sets the search window for the second
# chirp: df = 300 Hz shifts each peak by 300 / 6000 = 50 ms.
MAX_OFFSET_HZ = 300.0

# Receiver input filter for the preamble search: the chirp band plus room for
# the frequency offset. Without it, wideband noise (e.g. 0..24 kHz from a sound
# card) lowers the correlation score and the preamble is "not found" even when
# the in-band SNR is fine.
SEARCH_BAND_HZ = (F_LOW - 100.0, F_HIGH + 100.0)


@dataclass(frozen=True)
class SyncResult:
    start: int             # sample index where the preamble begins
    score: float           # normalized correlation 0..1 (~1 clean, ~0 absent)
    freq_offset_hz: float  # estimated frequency shift of the received signal


def _chirp(sample_rate: int, f_start: float, f_end: float) -> np.ndarray:
    n = int(round(CHIRP_SECONDS * sample_rate))
    t = np.arange(n) / sample_rate
    x = chirp(t, f0=f_start, t1=t[-1], f1=f_end, method="linear", phi=-90)
    # Tukey window = flat middle, raised-cosine fade at both ends: no clicks.
    return x * tukey(n, alpha=0.1)


def make_preamble(sample_rate: int) -> np.ndarray:
    """Up-chirp followed by down-chirp (peak amplitude 1.0)."""
    return np.concatenate([_chirp(sample_rate, F_LOW, F_HIGH),
                           _chirp(sample_rate, F_HIGH, F_LOW)])


def _normalized_peak(samples, template, lo, hi):
    """Best match of template with start position in [lo, hi). Returns (pos, score)."""
    lo, hi = max(lo, 0), min(hi, len(samples) - len(template) + 1)
    if hi <= lo:
        return lo, 0.0
    region = samples[lo : hi + len(template) - 1]
    # mode="valid": only positions where the template fits; FFT = fast.
    corr = correlate(region, template, mode="valid", method="fft")
    # abs(): some radios invert polarity; an inverted chirp gives a negative
    # peak, which is just as good for timing.
    i = int(np.argmax(np.abs(corr)))
    seg = samples[lo + i : lo + i + len(template)]
    denom = np.linalg.norm(template) * np.linalg.norm(seg)
    return lo + i, float(abs(corr[i]) / denom) if denom > 0 else 0.0


def _sliding_scores(x: np.ndarray, template: np.ndarray) -> np.ndarray:
    """Normalized correlation |<x[i:i+n], t>| / (|x[i:i+n]| |t|) for every i."""
    n = len(template)
    corr = correlate(x, template, mode="valid", method="fft")
    energy = np.cumsum(np.concatenate([[0.0], x ** 2]))
    window_energy = energy[n:] - energy[:-n]
    # In (near) silence the energy is ~0 and |corr| / energy would explode
    # (found in M6: "scores" of 80-190 in the silent tail). A window must hold
    # a real signal: at least 1 % of the typical window energy.
    floor = 0.01 * np.median(window_energy[window_energy > 0]) if np.any(window_energy > 0) else 1.0
    scores = np.abs(corr) / (np.sqrt(np.maximum(window_energy, floor)) * np.linalg.norm(template))
    return np.minimum(scores, 1.0)  # rounding can push a perfect match a hair over 1


def _peaks(scores: np.ndarray, threshold: float, min_distance: int) -> list[int]:
    """Positions of local maxima above threshold, at least min_distance apart
    (strongest first wins)."""
    candidates = np.flatnonzero(scores > threshold)
    chosen: list[int] = []
    for i in candidates[np.argsort(-scores[candidates])]:
        if all(abs(i - c) >= min_distance for c in chosen):
            chosen.append(int(i))
    return sorted(chosen)


# A lone chirp (its partner not found) needs a higher score to count. Random
# noise-like signals (OFDM data) reach ~0.3 against one chirp now and then over
# a long recording; a matching up+down PAIR at the right distance does not.
SINGLE_CHIRP_THRESHOLD = 0.5


def find_all_preambles(samples: np.ndarray, sample_rate: int,
                       threshold: float = 0.3) -> list[SyncResult]:
    """Every preamble in a recording (M6: one per segment), in time order.

    Each chirp is searched on its own. A preamble counts if both chirps are
    found at the right distance (each above `threshold`), or if one chirp alone
    is clearly there (above SINGLE_CHIRP_THRESHOLD; its partner may have been
    destroyed by a fade). With both, timing and frequency offset come from the
    pair as in find_preamble(); with one, the offset is taken as 0.
    """
    up = _chirp(sample_rate, F_LOW, F_HIGH)
    down = _chirp(sample_rate, F_HIGH, F_LOW)
    n = len(up)
    if len(samples) < 2 * n:
        return []
    sos = butter(4, SEARCH_BAND_HZ, btype="bandpass", fs=sample_rate, output="sos")
    x = sosfiltfilt(sos, samples)

    s_up, s_down = _sliding_scores(x, up), _sliding_scores(x, down)
    # Preambles are at least ~1 s apart (preamble + header + a block); peaks
    # closer than one chirp are the same preamble.
    ups = _peaks(s_up, threshold, n)
    downs = _peaks(s_down, threshold, n)
    margin = int(2 * MAX_OFFSET_HZ / SWEEP_RATE * sample_rate)

    results: list[SyncResult] = []
    used_downs: set[int] = set()
    for pu in ups:
        match = [pd for pd in downs if abs(pd - n - pu) <= margin and pd not in used_downs]
        if match:
            pd = max(match, key=lambda q: s_down[q])
            used_downs.add(pd)
            d = (pd - n - pu) / 2
            results.append(SyncResult(int(round(pu + d)), float((s_up[pu] + s_down[pd]) / 2),
                                      d / sample_rate * SWEEP_RATE))
        elif s_up[pu] >= SINGLE_CHIRP_THRESHOLD:
            results.append(SyncResult(pu, float(s_up[pu]), 0.0))
    for pd in downs:  # down-chirps whose up-chirp was destroyed
        if (pd not in used_downs and s_down[pd] >= SINGLE_CHIRP_THRESHOLD
                and all(abs(r.start - (pd - n)) > n for r in results)):
            results.append(SyncResult(pd - n, float(s_down[pd]), 0.0))
    return sorted(results, key=lambda r: r.start)


def find_preamble(samples: np.ndarray, sample_rate: int) -> SyncResult:
    """Locate the preamble and estimate the frequency offset."""
    up = _chirp(sample_rate, F_LOW, F_HIGH)
    down = _chirp(sample_rate, F_HIGH, F_LOW)
    n = len(up)
    if len(samples) < 2 * n:
        raise ValueError("Recording is shorter than the preamble")

    # Zero-phase filtering (forward + backward): removes out-of-band noise
    # WITHOUT delaying the signal, so the timing estimate stays unbiased.
    sos = butter(4, SEARCH_BAND_HZ, btype="bandpass", fs=sample_rate, output="sos")
    samples = sosfiltfilt(sos, samples)

    # Search for each chirp independently over the whole recording, so that
    # one chirp destroyed by a fade or a click does not take the other with it.
    p_up, s_up = _normalized_peak(samples, up, 0, len(samples))
    p_down, s_down = _normalized_peak(samples, down, 0, len(samples))

    # Consistent pair: the down-chirp starts n samples after the up-chirp,
    # give or take the shift the largest allowed frequency offset can cause.
    margin = int(2 * MAX_OFFSET_HZ / SWEEP_RATE * sample_rate)
    if abs(p_down - n - p_up) <= margin:
        # Offset df shifts the up peak by -d and the down peak by +d samples,
        # where d = df / k * fs. Average -> true start, difference -> df.
        d = (p_down - n - p_up) / 2
        return SyncResult(start=int(round(p_up + d)), score=(s_up + s_down) / 2,
                          freq_offset_hz=d / sample_rate * SWEEP_RATE)

    # Inconsistent: one chirp was probably destroyed (or this is just noise).
    # Trust the stronger one alone. Its timing is then biased by any frequency
    # offset, which we cannot measure any more, so we assume df = 0.
    if s_up >= s_down:
        return SyncResult(start=p_up, score=s_up, freq_offset_hz=0.0)
    return SyncResult(start=p_down - n, score=s_down, freq_offset_hz=0.0)
