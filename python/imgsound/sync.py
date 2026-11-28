"""Synchronization: the preamble that tells the receiver where a segment starts
and how far its frequency is shifted.

Preamble (since the hardware tests): a 7x7 COSTAS ARRAY, the sync pattern FT8
uses. 7 tones of SLOT_SECONDS = 50 ms each, continuous phase, peak 1.0:

    slot i (0..6) carries tone  TONE_HZ[COSTAS[i]]
    COSTAS  = 3 1 4 0 6 5 2
    TONE_HZ = 775 1010 1245 1425 1595 1745 1960   (Costas value 0..6)
    -> 1425 1010 1595 775 1960 1745 1245 Hz, 0.35 s,

followed by BLIP_GAP_SECONDS = 10 ms of silence and a BLIP: a fast linear
chirp 800 -> 2000 Hz in BLIP_SECONDS = 30 ms (2 ms fades). 0.39 s in total.
A siren glides slowly (around a second per sweep); 30 ms sounds like a short
"pew" at the end of the beeps.

Why the blip (hardware tests): 7 pure tones see a room at only 7 frequencies,
and the timing from them is poor there - on the recorded rooms the Costas
correlation is a forest of peaks of 0.8-1.0 within +-12 ms, its maximum 4 ms
early on one room and 10 ms late on another; the OFDM room profile needs the
segment start within ~2-3 ms. The blip covers the band continuously, so its
correlation peak is sharp (~1 ms) and is the direct sound, as with the earlier
chirp preamble.

The tones are NOT on a regular grid on purpose: with 200 Hz steps
(800, 1000, ... 2000) the timing correlation of the pattern has side lobes
every 5 ms that are 0.90 of the main peak, and in noise the receiver picked a
side lobe (5 ms wrong) in about half the trials at 0 dB. Each tone is moved by
up to 60 Hz; the offsets were chosen by a search for the lowest side lobe
(0.54) with tones >= 150 Hz apart and pairwise different offsets.

It replaced an up+down chirp pair (800 <-> 2000 Hz, 0.4 s), which sounds like
a siren - not acceptable for a signal repeated every ~12 s, often from a
loudspeaker, in a country under air-raid alerts. The Costas pattern sounds like
a short run of beeps and keeps what the chirps gave:
  * constant envelope (an FM radio's limiter has nothing to clip);
  * all tones inside the ~800-2000 Hz common band, spread over it, so a notch
    of a room's frequency response only takes one or two of the seven tones;
  * timing AND frequency offset from one pattern: a Costas array's defining
    property is that for ANY shift in time (whole slots) and frequency (whole
    tone steps) other than zero, at most ONE of the 7 tones lines up again
    (with the irregular tones even fewer line up exactly). So the detector has
    a single clear peak, also for frequency offsets beyond the tone spacing
    (we search +-MAX_OFFSET_HZ = 300 Hz).

Receiver, in two stages:
1. Coarse search (non-coherent, like FT8). The recording is band-limited and
   decimated to 6 kHz, cut into slot-long windows every 5 ms, and transformed
   (10 Hz bins). For every window position t and offset df on a 5 Hz grid:
       score = 1/7 * sum_i E(t + i*slot, tone_i + df) / E_band(t + i*slot)
   = in each slot, the share of the band energy that sits on the expected tone,
   averaged over the 7 slots: ~0.8 for a clean preamble, ~0.05 for noise, at
   most ~0.2 for our own data signals. Only energies are used, so the channel's
   phase (echoes) does not matter. Per slot, not the total share: with the
   total, a hypothesis 6 slots too early (6 slots in the silence before a
   transmission, 1 on a real tone) scored as high as the true position.
2. Refinement on the full 48 kHz signal, for each peak above the threshold:
   a) timing from the Costas part: correlation with the clean pattern, searched
      jointly over the frequency offset (+-8 Hz around the coarse one, then
      finer, down to 0.125 Hz) and the timing (+-10 ms around the coarse one,
      mildly weighted towards it). Exact on a plain noisy channel, but only
      within ~+-12 ms in a reverberant room (see above);
   b) frequency: the offset from (a) is biased by echoes, so the final offset
      comes from the phase turn within each tone (see _tone_turn);
   c) timing from the blip: matched filter (shifted by the offset) within
      +-BLIP_SEARCH_S of where (a) puts it. Its peak gives the start, if it
      stands out clearly from the rest of the window (BLIP_MIN_CONTRAST); at
      very low SNR it may not, and then (a) is kept - which is exact there.

Header kind (since header v4): the blip's DIRECTION tells which segment header
follows. Up (800 -> 2000 Hz) = the robust header (4-FSK, 2.56 s since v6), down
(2000 -> 800 Hz) = the fast header (OFDM, ~0.25 s), sent with the modes that
need a good channel anyway (pipeline.ProtocolParams.fast_header). The receiver
correlates with both and takes the stronger (SyncResult.fast_header); up and
down chirps barely correlate with each other. If neither stands out (very low
SNR) the kind is unknown (None) and the receiver tries both headers.

find_all_preambles() returns every preamble (one per segment); find_preamble()
the strongest.
"""

from dataclasses import dataclass

import numpy as np
from scipy.signal import correlate, resample_poly

from . import native

COSTAS = (3, 1, 4, 0, 6, 5, 2)
SLOT_SECONDS = 0.05
TONE_HZ = (775.0, 1010.0, 1245.0, 1425.0, 1595.0, 1745.0, 1960.0)  # by Costas value
COSTAS_SECONDS = len(COSTAS) * SLOT_SECONDS
TONES = tuple(TONE_HZ[c] for c in COSTAS)                           # by slot
BLIP_GAP_SECONDS = 0.01
BLIP_SECONDS = 0.03
BLIP_HZ = (800.0, 2000.0)
PREAMBLE_SECONDS = COSTAS_SECONDS + BLIP_GAP_SECONDS + BLIP_SECONDS  # 0.39 s

BLIP_SEARCH_S = 0.012     # +- around the Costas estimate
BLIP_MIN_CONTRAST = 2.5   # blip peak / RMS of the matched filter output in the window

# Largest frequency offset we look for (SSB mistuning).
MAX_OFFSET_HZ = 300.0

# Coarse search parameters (see the module docstring).
_DECIM = 8                # 48 kHz -> 6 kHz
_HOP = 30                 # 5 ms at 6 kHz
_PAD = 2                  # zero padding: 10 Hz bins for a 50 ms window
_DF_STEP = 5.0            # Hz
_BAND = (min(TONE_HZ) - MAX_OFFSET_HZ - 50.0, max(TONE_HZ) + MAX_OFFSET_HZ + 50.0)

# A preamble needs this coarse score. Noise, a steady tone, a slow sweep and our
# own data signals stay at or below ~0.2 (tests/test_channel.py); a clean
# preamble scores ~0.8, one with 3 of its 7 tones destroyed still ~0.45.
DETECT_THRESHOLD = 0.3


@dataclass(frozen=True)
class SyncResult:
    start: int             # sample index where the preamble begins
    score: float           # coarse score 0..1 (share of band energy on the 7 tones)
    freq_offset_hz: float  # estimated frequency shift of the received signal
    fast_header: bool | None = None  # blip down = fast header; None = blip not clear
    # A postamble moved to its segment's start (pipeline._place_postambles): the SENT
    # samples from that start to the postamble, whose real place is start + span.
    span: int | None = None


def _pattern(sample_rate: int, offset_hz: float = 0.0, analytic: bool = False) -> np.ndarray:
    """The Costas pattern (continuous phase), optionally shifted in frequency."""
    n = int(round(SLOT_SECONDS * sample_rate))
    f = np.repeat(np.array(TONES) + offset_hz, n)
    phase = 2 * np.pi * np.cumsum(f) / sample_rate
    return np.exp(1j * phase) if analytic else np.sin(phase)


def _fade(x: np.ndarray, seconds: float, sample_rate: int) -> np.ndarray:
    """Raised-cosine fade in and out (no clicks)."""
    r = int(seconds * sample_rate)
    ramp = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / r)
    x[:r] *= ramp
    x[-r:] *= ramp[::-1]
    return x


def _blip(sample_rate: int, offset_hz: float = 0.0, analytic: bool = False,
          down: bool = False) -> np.ndarray:
    """The blip: linear chirp BLIP_HZ[0] -> BLIP_HZ[1] in BLIP_SECONDS (down:
    BLIP_HZ[1] -> BLIP_HZ[0]), starting at phase 0 (sin), 2 ms fades;
    optionally shifted in frequency."""
    n = int(round(BLIP_SECONDS * sample_rate))
    t = np.arange(n) / sample_rate
    f0, f1 = (BLIP_HZ[1], BLIP_HZ[0]) if down else BLIP_HZ
    rate = (f1 - f0) / BLIP_SECONDS
    phase = 2 * np.pi * ((f0 + offset_hz) * t + 0.5 * rate * t ** 2)
    x = np.exp(1j * phase) if analytic else np.sin(phase)
    return _fade(x, 0.002, sample_rate)


def make_preamble(sample_rate: int, fast_header: bool = False) -> np.ndarray:
    """The preamble (peak amplitude 1.0): Costas pattern (5 ms fades), gap, blip
    (up = the robust header follows, down = the fast one)."""
    return np.concatenate([_fade(_pattern(sample_rate), 0.005, sample_rate),
                           np.zeros(int(round(BLIP_GAP_SECONDS * sample_rate))),
                           _blip(sample_rate, down=fast_header)])


# --- stage 1: coarse search ---------------------------------------------------

def _coarse_scores(samples: np.ndarray, sample_rate: int):
    """Score over (window position, offset). Returns (scores, best df per
    position, hop in input samples)."""
    fs = sample_rate // _DECIM
    x = resample_poly(samples, 1, _DECIM)        # FIR anti-alias, delay compensated
    slot = int(round(SLOT_SECONDS * fs))         # 300 samples
    n_win = (len(x) - slot) // _HOP + 1
    if n_win < len(COSTAS) * slot // _HOP + 1:
        return None
    idx = np.arange(n_win)[:, None] * _HOP + np.arange(slot)[None, :]
    nfft = slot * _PAD
    spec = np.abs(np.fft.rfft(x[idx] * np.hanning(slot), nfft, axis=1)) ** 2
    freqs = np.fft.rfftfreq(nfft, 1 / fs)
    band = (freqs >= _BAND[0]) & (freqs <= _BAND[1])
    e_band = spec[:, band].sum(axis=1)
    # Energy of a tone = its bin +-1 (the Hann main lobe), so a residual offset
    # between the 5 Hz grid points loses nothing.
    e_tone = spec + np.roll(spec, 1, axis=1) + np.roll(spec, -1, axis=1)

    step = slot // _HOP                          # windows per slot
    n_pos = n_win - (len(COSTAS) - 1) * step
    dfs = np.arange(-MAX_OFFSET_HZ, MAX_OFFSET_HZ + 1e-9, _DF_STEP)
    scores = np.zeros((n_pos, len(dfs)))
    bin_hz = fs / nfft
    for i, tone in enumerate(TONES):
        rows = slice(i * step, i * step + n_pos)
        bins = np.round((tone + dfs) / bin_hz).astype(int)
        # Digital silence: 0 / 0 -> 0 (the floor only avoids the division).
        scores += e_tone[rows][:, bins] / np.maximum(e_band[rows], 1e-30)[:, None]
    scores /= len(TONES)
    best = scores.argmax(axis=1)
    return scores[np.arange(n_pos), best], dfs[best], _HOP * _DECIM


def _peaks(score: np.ndarray, threshold: float, min_distance: int) -> list[int]:
    """Local maxima above threshold, at least min_distance apart (strongest wins)."""
    cand = np.flatnonzero(score > threshold)
    chosen: list[int] = []
    for i in cand[np.argsort(-score[cand])]:
        if all(abs(i - c) >= min_distance for c in chosen):
            chosen.append(int(i))
    return sorted(chosen)


# --- stage 2: refinement --------------------------------------------------------

def _refine(samples: np.ndarray, sample_rate: int, t0: float,
            df0: float) -> tuple[int, float, bool | None]:
    """Exact start (samples), offset (Hz) and header kind near a coarse (t0, df0).

    Joint search: correlation with the clean pattern for offsets df0 +- 8 Hz in
    1 Hz steps (the coarse offset can be 5 Hz off), then +-1 Hz in 0.125 Hz
    steps around the best; lags within +-10 ms of t0; the best (lag, offset)
    wins. Both
    must be found together: over the 0.35 s pattern an offset error of 1.5 Hz
    is half a turn of phase, which flattens the main correlation peak until a
    side lobe wins (measured: a separate per-tone frequency estimate was off by
    1-3 Hz at -6 dB, and the timing then 5 ms wrong in ~1 of 4 cases).
    """
    n = int(round(COSTAS_SECONDS * sample_rate))
    reach = int(0.010 * sample_rate)
    lo = max(int(round(t0)) - reach, 0)
    hi = min(int(round(t0)) + reach, len(samples) - n)
    if hi <= lo:                       # (not reached: the coarse search needs the whole pattern)
        return int(round(t0)), float(df0), None
    seg = samples[lo: hi + n]
    lag = np.arange(lo, hi + 1)
    # Mild preference for the coarse estimate (side lobes reach 0.54 of the peak).
    weight = 1 - 0.3 * np.abs(lag - t0) / reach
    best = (-1.0, lo, float(df0))
    for grid in (np.arange(-8.0, 8.0 + 1e-9, 1.0), np.arange(-1.0, 1.0 + 1e-9, 0.125)):
        centre = best[2]
        for df in centre + grid:
            corr = np.abs(correlate(seg, _pattern(sample_rate, df, analytic=True),
                                    mode="valid", method="fft")) * weight
            k = int(np.argmax(corr))
            if corr[k] > best[0]:
                best = (float(corr[k]), int(lag[k]), float(df))
    start, df = best[1], best[2]
    df += _tone_turn(samples, sample_rate, start, df)
    start, fast = _blip_timing(samples, sample_rate, start, df)
    return start, df, fast


def _blip_timing(samples: np.ndarray, sample_rate: int, start: int,
                 df: float) -> tuple[int, bool | None]:
    """Preamble start from the blip, searched near the Costas estimate `start`,
    and its direction (True = down = fast header; None = no clear blip)."""
    at = start + int(round((COSTAS_SECONDS + BLIP_GAP_SECONDS) * sample_rate))
    reach = int(BLIP_SEARCH_S * sample_rate)
    n = int(round(BLIP_SECONDS * sample_rate))
    lo, hi = max(at - reach, 0), min(at + reach, len(samples) - n)
    if hi <= lo:
        return start, None
    best = None  # (peak, contrast ok, lag, down)
    for down in (False, True):
        ref = _blip(sample_rate, df, analytic=True, down=down)
        corr = np.abs(correlate(samples[lo: hi + n], ref, mode="valid", method="fft"))
        k = int(np.argmax(corr))
        clear = corr[k] >= BLIP_MIN_CONTRAST * np.sqrt(np.mean(corr ** 2))
        if best is None or corr[k] > best[0]:
            best = (float(corr[k]), clear, k, down)
    if not best[1]:
        return start, None              # blip not clear (very low SNR): keep Costas
    return start + (lo + best[2] - at), best[3]


def _tone_turn(samples: np.ndarray, sample_rate: int, start: int, df: float) -> float:
    """Residual frequency offset (Hz) from the phase turn WITHIN each tone.

    The joint search above finds the timing well, but its offset is biased by
    echoes: every tone gets its own phase from the channel, and because the
    tones follow each other in time, a wrong offset (a phase ramp in time) can
    partly line those phases up (measured on recorded rooms: 3-4 Hz off on a
    path with no offset at all - fatal for 12.5 Hz carriers). Within ONE tone
    the channel phase is constant, so the turn between the first and the second
    half of each slot (middle 90 %) depends on the offset only. Measured on the
    four recorded rooms: 0.05-0.45 Hz (was 3-4 Hz). Skipping the start of each
    slot (where the previous tone still reverberates) did not help and doubled
    the noise.
    """
    slot = int(round(SLOT_SECONDS * sample_rate))
    half = int(0.45 * slot)
    n = np.arange(2 * half)
    turn = 0j
    for i, tone in enumerate(TONES):
        a = start + i * slot + (slot - 2 * half) // 2
        if a < 0 or a + 2 * half > len(samples):
            continue
        z = samples[a: a + 2 * half] * np.exp(-2j * np.pi * (tone + df) * n / sample_rate)
        turn += z[half:].sum() * np.conj(z[:half].sum())
    return float(np.angle(turn) / (2 * np.pi * half / sample_rate)) if abs(turn) > 0 else 0.0


def _vertex(score: np.ndarray, i: int) -> float:
    """Sub-window position of a peak: vertex of the parabola through i-1, i, i+1."""
    if 0 < i < len(score) - 1:
        d = score[i - 1] - 2 * score[i] + score[i + 1]
        if d < 0:
            return 0.5 * (score[i - 1] - score[i + 1]) / d
    return 0.0


def find_all_preambles(samples: np.ndarray, sample_rate: int,
                       threshold: float = DETECT_THRESHOLD) -> list[SyncResult]:
    """Every preamble in a recording (one per segment), in time order.
    In the native core when it is there (48 kHz only: its filters are tables for that
    rate); find_all_preambles_python is the reference."""
    if sample_rate == 48000 and native.available():
        return [SyncResult(*r) for r in native.find_preambles(samples, threshold)]
    return find_all_preambles_python(samples, sample_rate, threshold)


def find_all_preambles_python(samples: np.ndarray, sample_rate: int,
                              threshold: float = DETECT_THRESHOLD) -> list[SyncResult]:
    samples = np.asarray(samples, dtype=np.float64)
    coarse = _coarse_scores(samples, sample_rate)
    if coarse is None:
        return []
    score, dfs, hop = coarse
    # Preambles are seconds apart; within one preamble length it is the same one.
    min_dist = int(PREAMBLE_SECONDS * sample_rate / hop)
    results = []
    for i in _peaks(score, threshold, min_dist):
        start, df, fast = _refine(samples, sample_rate, (i + _vertex(score, i)) * hop, dfs[i])
        results.append(SyncResult(start, float(score[i]), df, fast))
    return results


def find_preamble(samples: np.ndarray, sample_rate: int) -> SyncResult:
    """The strongest preamble in the recording (raises ValueError if none)."""
    samples = np.asarray(samples, dtype=np.float64)
    coarse = _coarse_scores(samples, sample_rate)
    if coarse is None:
        raise ValueError("Recording is shorter than the preamble")
    score, dfs, hop = coarse
    i = int(np.argmax(score))
    start, df, fast = _refine(samples, sample_rate, (i + _vertex(score, i)) * hop, dfs[i])
    return SyncResult(start, float(score[i]), df, fast)
