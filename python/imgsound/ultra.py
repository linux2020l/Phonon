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
0.5 Hz, 290 ppm = 4.9 Hz). A steady one the preamble's frequency estimate
absorbs; a CHANGING one (a phone in a hand) broke the packets live, so a
Doppler pilot tone runs with the transmission and the receiver undoes the
time warp it measures (below: "Doppler pilot").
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

_PERIOD = 48                                       # samples per mixer cycle (17/48)
assert SHIFT_HZ * _PERIOD % SAMPLE_RATE == 0     # whole cycles: the table is exact
_MIX = 2 * np.cos(2 * np.pi * SHIFT_HZ * np.arange(_PERIOD) / SAMPLE_RATE)


def is_ultra(modem: str) -> bool:
    """A near-ultrasonic modem (its name, with or without a band suffix)."""
    return modem.startswith("ultra-")


# --- Doppler pilot (since 2026-11-26) ---------------------------------------------------
# A steady tone at PILOT_HZ = 17.2 kHz (just below the band) runs through the whole
# transmission. A phone moving in a hand stretches and squeezes time: at 19 kHz
# 0.1 m/s is a 5.5 Hz shift, and it keeps changing, which the per-segment frequency
# estimate cannot follow (live: ultra-bpsk lost packets only while the phone moved).
# The receiver follows the pilot's phase: phi(t) = -2 pi PILOT_HZ D(t) + const,
# D(t) = the path's extra delay. It then undoes the warp on the baseband: the
# rotation SHIFT * D first (the part of the Doppler shift the shift down kept),
# then it reads the baseband at t = s + D(s) for every transmitter time s
# (cubic interpolation; the baseband is ~7x oversampled). The sync, headers and
# OFDM then see a still phone.
PILOT_HZ = SHIFT_HZ + 200
PILOT_AMPLITUDE = 0.12            # baseband scale (OFDM RMS 0.3): ~-11 dB of the signal power
_P_PERIOD = 120                   # 17200 / 48000 = 43 / 120
assert PILOT_HZ * _P_PERIOD % SAMPLE_RATE == 0
# Pilot filter in two stages: the band's lowest carriers are only 200 Hz above the
# pilot, so a plain average before decimating let them alias into it (D wandered by
# 5 samples on a still phone). Stage 1 at 48 kHz: pass +-800 Hz, stop from 1200 Hz
# (70 dB), keep every 24th sample (2 kHz); stage 2 at 2 kHz: pass +-60 Hz (a hand
# moves the pilot by < 30 Hz), stop from 150 Hz (the carriers), keep every 2nd (1 kHz).
_D1, _D2 = 24, 2
_DEC = _D1 * _D2
_PLP1 = firwin(*(lambda nb: (nb[0] | 1, 1000))(kaiserord(70.0, 400 / (SAMPLE_RATE / 2))),
               fs=SAMPLE_RATE)
_PLP2 = firwin(*(lambda nb: (nb[0] | 1, 100))(kaiserord(70.0, 90 / (SAMPLE_RATE / _D1 / 2))),
               fs=SAMPLE_RATE / _D1)
_PLP = _PLP2                      # (kept for the flush length)
# The delay track itself is smoothed (Hann, +-_SMOOTH ms): a hand changes it at a few
# Hz, while the pilot's noise jitters it at up to 100 Hz (at 6 dB SNR that jitter
# alone cost ultra-bpsk its picture: the shift down turns D into a rotation of
# 2 pi 17 kHz D).
_SMOOTH = 40
_SMOOTH_W = np.hanning(2 * _SMOOTH + 3)[1:-1]
_SMOOTH_W /= _SMOOTH_W.sum()
_GATE = 0.95                      # pilot phase steps this consistent = the pilot is there
_GATE_ALPHA = 0.05


def _pilot(n: int) -> np.ndarray:
    p = PILOT_AMPLITUDE * np.cos(2 * np.pi * PILOT_HZ * np.arange(n) / SAMPLE_RATE)
    r = min(n // 2, int(0.02 * SAMPLE_RATE))               # 20 ms fades: no clicks
    ramp = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / max(r, 1))
    p[:r] *= ramp
    p[n - r:] *= ramp[::-1]
    return p


def shift_up(x: np.ndarray) -> np.ndarray:
    """TX: a baseband transmission (400-3400 Hz) -> on air (17.4-20.4 kHz) plus the
    Doppler pilot, same length and timing (the FIR's delay is taken out)."""
    x = np.asarray(x, dtype=np.float64)
    y = x * np.resize(_MIX, len(x))
    d = (HP_TAPS - 1) // 2
    return oaconvolve(y, HP)[d: d + len(x)] + _pilot(len(x))


_DZ = (HP_TAPS - 1) // 2 + (LP_TAPS - 1) // 2    # the complex baseband's filter delay
_CMIX = np.exp(-2j * np.pi * SHIFT_HZ * np.arange(_PERIOD) / SAMPLE_RATE)
_PMIX = np.exp(-2j * np.pi * PILOT_HZ * np.arange(_P_PERIOD) / SAMPLE_RATE)


class Downconverter:
    """RX: on-air audio (17.4-20.4 kHz) -> baseband (400-3400 Hz), in pieces, with
    the Doppler of a moving phone removed (the pilot above). Output sample s is
    the transmitter's time s (no constant delay); it comes out ~45 ms after the
    input sample s arrived (filters, pilot tracking, the warp's lookahead).
    Without a pilot (no ultra signal, old recordings) the warp stays still: a
    plain shift down. Deterministic: pieces of any size give the same samples as
    the whole recording.

    The filters run as FFT convolutions over the new piece plus the last
    taps - 1 input samples (overlap-save): the same numbers as one long
    convolution, ~20x cheaper than a direct-form filter of ~270 taps."""

    def __init__(self):
        self._hp = np.zeros(HP_TAPS - 1)
        self._lp = np.zeros(LP_TAPS - 1, complex)
        self._p1 = np.zeros(len(_PLP1) - 1, complex)
        self._p2 = np.zeros(len(_PLP2) - 1, complex)
        self._n = 0                         # input samples so far
        self._m = 0                         # 2 kHz samples so far
        self._z = np.zeros(0, complex)      # complex baseband: _z[i] is raw time i - _DZ + _zbase
        self._zbase = 0
        self._dt = [-1e9]                   # times (raw samples) of the delay track
        self._dd = [0.0]                    # delay D there, in samples
        self._last = None                   # last pilot phasor
        self._raw_t, self._raw_d = [], []   # the track before smoothing
        self._gate = 0j
        self._s = 0                         # next output sample (transmitter time)

    @staticmethod
    def _fir(h, tail, x):
        z = np.concatenate([tail, x])
        return oaconvolve(z, h, mode="valid"), z[len(z) - len(tail):]

    def _track(self, x, n0):
        """Pilot phase -> delay track (D at raw times)."""
        pm = x * _PMIX[(n0 + np.arange(len(x))) % _P_PERIOD]
        y, self._p1 = self._fir(_PLP1, self._p1, pm)           # y[i] is about input n0 + i - d1
        i = np.flatnonzero((n0 + np.arange(len(y))) % _D1 == 0)
        if not len(i):
            return
        m0 = self._m
        self._m += len(i)
        v2, self._p2 = self._fir(_PLP2, self._p2, y[i])        # v2[j] is about 2 kHz sample m0 + j - d2
        d1, d2 = (len(_PLP1) - 1) // 2, (len(_PLP2) - 1) // 2
        for j in np.flatnonzero((m0 + np.arange(len(v2))) % _D2 == 0):
            v = v2[j]
            t = (m0 + j - d2) * _D1 - d1                         # raw time this value is about
            d = self._raw_d[-1] if self._raw_d else 0.0
            if self._last is not None and abs(v) > 0 and abs(self._last) > 0:
                step = v * np.conj(self._last)
                self._gate += _GATE_ALPHA * (step / abs(step) - self._gate)
                if abs(self._gate) > _GATE:                       # the pilot is there
                    d -= np.angle(step) / (2 * np.pi * PILOT_HZ) * SAMPLE_RATE
            self._last = v
            self._raw_t.append(t)
            self._raw_d.append(d)
            if len(self._raw_d) == 2 * _SMOOTH + 1:           # smoothed value for the middle one
                self._dt.append(self._raw_t[_SMOOTH])
                self._dd.append(float(np.dot(_SMOOTH_W, self._raw_d)))
                del self._raw_t[0], self._raw_d[0]

    def process(self, x) -> np.ndarray:
        x = np.asarray(x, dtype=np.float64)
        if not len(x):
            return np.zeros(0)
        n0 = self._n
        self._n += len(x)
        self._track(x, n0)
        y, self._hp = self._fir(HP, self._hp, x)
        y = y * _CMIX[(n0 - (HP_TAPS - 1) // 2 + np.arange(len(x))) % _PERIOD]
        y, self._lp = self._fir(LP, self._lp, y)
        self._z = np.concatenate([self._z, y])
        return self._emit()

    def _emit(self) -> np.ndarray:
        dt, dd = np.asarray(self._dt), np.asarray(self._dd)
        z_end = self._zbase + len(self._z) - _DZ - 3            # last raw time with 2 samples after it
        s_end = int(min(dt[-1], z_end - np.abs(dd[-200:]).max() - 2))
        if s_end < self._s:
            return np.zeros(0)
        s = np.arange(self._s, s_end + 1, dtype=float)
        d = np.interp(s, dt, dd)
        rot = np.exp(2j * np.pi * SHIFT_HZ * d / SAMPLE_RATE)   # undo the kept Doppler rotation
        out = 2 * np.real(self._read(s + d) * rot)
        self._s = s_end + 1
        keep_from = int(np.floor(self._s + d.min() - 8)) + _DZ - self._zbase   # forget what no
        if keep_from > 0:                                                       # later output needs
            self._z = self._z[keep_from:]
            self._zbase += keep_from
        if len(self._dt) > 4000:
            self._dt, self._dd = self._dt[-1000:], self._dd[-1000:]
        return out

    def _read(self, t):
        """Complex baseband at raw times t (cubic Lagrange interpolation)."""
        f = t + _DZ - self._zbase
        i = np.floor(f).astype(int)
        u = f - i
        out = np.zeros(len(t), complex)
        ok = (i >= 1) & (i + 2 < len(self._z))
        i, u = i[ok], u[ok]
        z = self._z
        out[ok] = (z[i - 1] * (-u * (u - 1) * (u - 2) / 6) + z[i] * ((u + 1) * (u - 1) * (u - 2) / 2)
                   + z[i + 1] * (-(u + 1) * u * (u - 2) / 2) + z[i + 2] * ((u + 1) * u * (u - 1) / 6))
        return out

    def flush(self) -> np.ndarray:
        """The rest, at the end of a recording (zeros after it)."""
        return self.process(np.zeros(_DZ + len(_PLP1) + (len(_PLP2) + 4) * _D1
                                     + (_SMOOTH + 2) * _DEC + 256))


DELAY = 0      # output sample s = transmitter time s (the Downconverter removes its delay)


def to_baseband(samples: np.ndarray) -> np.ndarray:
    """A whole recording -> baseband (Downconverter in one piece), same length."""
    d = Downconverter()
    out = np.concatenate([d.process(samples), d.flush()])
    if len(out) < len(samples):
        out = np.concatenate([out, np.zeros(len(samples) - len(out))])
    return out[: len(samples)]
