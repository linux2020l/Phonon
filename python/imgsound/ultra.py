"""Near-ultrasonic transmissions (modems ultra-*, EXPERIMENTAL since 2026-11-26).

Idea: a TRANSVERTER, as on a radio. The whole transmission (preamble, segment
header and data) is built exactly as for an audible narrow-band modem, in the
"baseband" 400-3400 Hz, and then moved up by SHIFT_HZ = 17000 Hz into
17400-20400 Hz, where most adults hear nothing. The receiver moves the
recording back down and runs the normal receiver on it. So the sync, the
headers, the OFDM modem and the FEC are the proven ones, unchanged; only this
module is new. The header's modem id ("ultra-qpsk", ...) tells the receiver
that it read the segment from the shifted copy (pipeline._read_header).

Spectrum, both directions (single sideband, upper: no mirror image):

    baseband    400 ........ 3400 Hz      (preamble 775-2000, fast header 400-2600)
    on air    17400 ....... 20400 Hz      (preamble 17775-19000)

TX (shift_up): x * 2cos(2 pi SHIFT n / fs) gives the wanted copy at f + SHIFT
(17.4-20.4 kHz) and a mirror at SHIFT - f (13.6-16.6 kHz, audible); a
linear-phase FIR high-pass (HP_TAPS, Kaiser) removes the mirror. The gap
between them is only 800 Hz (16.6 -> 17.4 kHz), hence the long filter.

RX (Downconverter): the same high-pass first (it keeps speech and music below
~16.6 kHz from folding into the baseband), then x * 2cos(...) moves 17.4-20.4
kHz to 400-3400 Hz, and a short low-pass removes the copy at 2 SHIFT + f
(aliased to 10.6-14 kHz at 48 kHz). Stateful (filter memories, the mixer's
phase from the absolute sample count), so a stream fed in pieces gives the same
samples as the whole recording; pipeline.receive and stream.StreamReceiver use
the same class. Both filters are linear-phase: no in-band distortion, only a
constant delay of DELAY samples (~3.6 ms), which looks like a later start.

The mixer: SHIFT / fs = 17000 / 48000 = 17 / 48, so cos(2 pi * 17 n / 48)
repeats every 48 samples: a 48-entry table, indexed by n mod 48, exact.

Clock error / Doppler: a sample clock off by e (or a phone moving at v: e =
v / 343 m/s, 0.1 m/s = 290 ppm) scales every frequency; after the shift down
the baseband sees the same scaling PLUS a common offset SHIFT * e (30 ppm =
0.5 Hz, 290 ppm = 4.9 Hz), which the preamble's frequency estimate absorbs
(it searches +-300 Hz). A changing speed (a waved hand) is the real limit,
as for the air modes.
"""

import numpy as np
from scipy.signal import firwin, kaiserord, oaconvolve

SAMPLE_RATE = 48000
SHIFT_HZ = 17000
BASEBAND_HZ = (400, 3400)          # = modem_ofdm.PROFILES["ultra"].band_hz
ON_AIR_HZ = (BASEBAND_HZ[0] + SHIFT_HZ, BASEBAND_HZ[1] + SHIFT_HZ)

# High-pass: stop the mirror (<= 16.6 kHz), pass the band (>= 17.4 kHz).
_HP_STOP, _HP_PASS = SHIFT_HZ - BASEBAND_HZ[0], SHIFT_HZ + BASEBAND_HZ[0]
_HP_ATTEN_DB = 70.0


def _design_hp() -> np.ndarray:
    n, beta = kaiserord(_HP_ATTEN_DB, (_HP_PASS - _HP_STOP) / (SAMPLE_RATE / 2))
    n |= 1                                  # odd: a type I FIR can be a high-pass
    return firwin(n, SHIFT_HZ, window=("kaiser", beta), pass_zero=False, fs=SAMPLE_RATE)


def _design_lp() -> np.ndarray:
    # band <= 3.4 kHz, the unwanted copy >= 10.6 kHz: a wide transition, few taps
    n, beta = kaiserord(_HP_ATTEN_DB, (10600 - 4000) / (SAMPLE_RATE / 2))
    return firwin(n | 1, 7000, window=("kaiser", beta), fs=SAMPLE_RATE)


HP = _design_hp()
LP = _design_lp()
HP_TAPS, LP_TAPS = len(HP), len(LP)
DELAY = (HP_TAPS - 1) // 2 + (LP_TAPS - 1) // 2   # RX delay, samples

_PERIOD = 48                                       # samples per mixer cycle (17/48)
assert SHIFT_HZ * _PERIOD % SAMPLE_RATE == 0     # whole cycles: the table is exact
_MIX = 2 * np.cos(2 * np.pi * SHIFT_HZ * np.arange(_PERIOD) / SAMPLE_RATE)


def is_ultra(modem: str) -> bool:
    """A near-ultrasonic modem (its name, with or without a band suffix)."""
    return modem.startswith("ultra-")


def shift_up(x: np.ndarray) -> np.ndarray:
    """TX: a baseband transmission (400-3400 Hz) -> on air (17.4-20.4 kHz), same
    length and timing (the FIR's delay is taken out), same power."""
    x = np.asarray(x, dtype=np.float64)
    y = x * np.resize(_MIX, len(x))
    d = (HP_TAPS - 1) // 2
    return oaconvolve(y, HP)[d: d + len(x)]


class Downconverter:
    """RX: on-air audio (17.4-20.4 kHz) -> baseband (400-3400 Hz), in pieces.
    The output is DELAY samples late (constant).

    The filters run as FFT convolutions over the new piece plus the last
    taps - 1 input samples (overlap-save): the same numbers as one long
    convolution, ~20x cheaper than a direct-form filter of ~270 taps (this
    runs on every sample a phone hears)."""

    def __init__(self):
        self._hp = np.zeros(HP_TAPS - 1)   # last inputs of each filter
        self._lp = np.zeros(LP_TAPS - 1)
        self._n = 0                        # samples processed (the mixer's phase)

    @staticmethod
    def _fir(h, tail, x):
        z = np.concatenate([tail, x])
        return oaconvolve(z, h, mode="valid"), z[len(z) - len(tail):]

    def process(self, x) -> np.ndarray:
        x = np.asarray(x, dtype=np.float64)
        if not len(x):
            return x
        y, self._hp = self._fir(HP, self._hp, x)
        # the high-pass delayed the signal by its half length: mix with the phase
        # it had then, so the result is the baseband merely delayed (not rotated)
        y = y * _MIX[(self._n - (HP_TAPS - 1) // 2 + np.arange(len(x))) % _PERIOD]
        self._n += len(x)
        y, self._lp = self._fir(LP, self._lp, y)
        return y


def to_baseband(samples: np.ndarray) -> np.ndarray:
    """A whole recording -> baseband (Downconverter in one piece)."""
    return Downconverter().process(samples)
