"""Synchronization: the preamble that tells the receiver where the signal starts.

The preamble is a linear chirp (frequency sweep) from 800 Hz to 2000 Hz, i.e.
inside the narrow "common band" that every channel type passes (DESIGN.md 4.2).

The receiver finds it with a matched filter: cross-correlate the recording with
a copy of the chirp and take the position of the largest peak. A chirp is used
because its autocorrelation is a single sharp peak (time-bandwidth product
0.2 s x 1200 Hz = 240), so timing is precise even with noise, and it is fairly
tolerant to a small frequency offset.

In M1 the preamble only gives timing. Later (M6) it will be followed by a
robust header that tells the receiver the bandwidth profile and modulation.
"""

import numpy as np
from scipy.signal import chirp, correlate
from scipy.signal.windows import tukey

PREAMBLE_SECONDS = 0.2
PREAMBLE_F0 = 800.0    # Hz, start of sweep
PREAMBLE_F1 = 2000.0   # Hz, end of sweep


def make_preamble(sample_rate: int) -> np.ndarray:
    """Return the preamble waveform (peak amplitude 1.0)."""
    n = int(round(PREAMBLE_SECONDS * sample_rate))
    t = np.arange(n) / sample_rate
    x = chirp(t, f0=PREAMBLE_F0, t1=t[-1], f1=PREAMBLE_F1, method="linear", phi=-90)
    # Tukey window = flat in the middle, raised-cosine fade at both ends.
    # Soft edges avoid clicks (wideband splatter) when the chirp starts/stops.
    return x * tukey(n, alpha=0.1)


def find_preamble(samples: np.ndarray, sample_rate: int) -> tuple[int, float]:
    """Locate the preamble in a recording.

    Returns (start_index, score):
      start_index - sample index where the preamble begins
      score       - normalized correlation 0..1 at the peak. ~1.0 for a clean
                    signal, lower with noise/distortion, near 0 if absent.
    """
    template = make_preamble(sample_rate)
    if len(samples) < len(template):
        raise ValueError("Recording is shorter than the preamble")

    # mode="valid": only positions where the template fits completely.
    # method="fft": fast even for minutes of audio.
    corr = correlate(samples, template, mode="valid", method="fft")

    # abs(): some radios invert the audio polarity; an inverted chirp gives a
    # large *negative* peak, which is just as good for timing.
    start = int(np.argmax(np.abs(corr)))

    segment = samples[start : start + len(template)]
    denom = np.linalg.norm(template) * np.linalg.norm(segment)
    score = float(abs(corr[start]) / denom) if denom > 0 else 0.0
    return start, score
