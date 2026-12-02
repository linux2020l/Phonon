"""Doppler pilot: a steady tone sent with a transmission, followed by the
receiver to undo the time warp of a moving phone (2026-11-26).

Why: acoustic Doppler is a TIME WARP. A phone moving at v stretches or squeezes
time by v / 343 m/s (0.1 m/s = 290 ppm), so every frequency f shifts by f v / c
and the shift keeps changing as a hand moves. The receiver's one frequency
estimate per segment cannot follow it: live, ultra-bpsk lost packets only while
the phone moved; simulated, air-16qam broke from 0.03 m/s.

The pilot: A cos(2 pi P t) through the whole transmission (20 ms fades). The
received pilot's phase is phi(t) = -2 pi P D(t) + const, D(t) = the path's extra
delay (samples). PilotTracker follows it:
  1. mix the pilot to 0 Hz, stage 1 low-pass at 48 kHz (pass +-800 Hz, 70 dB
     from 1200 Hz), keep every 24th sample (2 kHz);
  2. stage 2 low-pass at 2 kHz (pass +-pass_hz, 70 dB from stop_hz: the nearest
     data carriers), keep every 2nd (1 kHz). A plain average before decimating
     let the carriers next to the pilot alias in (D wandered on a still phone);
  3. phase step per 1 ms sample -> D; a GATE: the pilot is there only while
     (a) its envelope is steady (a tone: E|v|^2 / E|v|^2... see _STEADY; noise
     through a narrow filter "breathes": Rayleigh, 4/pi - 1 = 0.27), (b) the
     phase steps are consistent (|mean of unit phase steps| > 0.95), (c) both
     for _CONFIRM ms in a row; else D holds still (no pilot: no warp, the audio
     passes unchanged). (b) alone opened on plain noise (a narrow filter makes
     noise a slowly turning phasor too); a power ratio against the stage-1 band
     failed for ultra, whose carriers lie 200 Hz from the pilot;
  4. D smoothed (Hann, +-40 ms): a hand moves D at a few Hz, the pilot's own
     noise jitters it at up to the stage-2 bandwidth.
Dewarper then reads the recording at t = s + D(s) for every transmitter time s
(windowed sinc, 32 taps): the output is the transmission as if the phone stood
still. ultra.Downconverter does the same in its baseband (plus the rotation the
shift down keeps).

Pilots: ultra 17.2 kHz (below its band); air 7 kHz, in a 150 Hz notch of the air
profile's carriers (modem_ofdm.PROFILES["air"].notch_hz): below a headset mic's
15 kHz cut-off, away from the preamble / headers (400-2600 Hz).
"""

from math import gcd

import numpy as np
from scipy.signal import firwin, kaiserord, oaconvolve

from . import native

FS = 48000
AIR_PILOT_HZ = 7000.0
PILOT_AMPLITUDE = 0.12        # before pipeline.AMPLITUDE; OFDM RMS 0.3: ~-11 dB of the signal
_D1, _D2 = 24, 2
_DEC = _D1 * _D2
_SMOOTH = 40                  # +-ms
_SMOOTH_W = np.hanning(2 * _SMOOTH + 3)[1:-1]
_SMOOTH_W /= _SMOOTH_W.sum()
_GATE = 0.95
_GATE_ALPHA = 0.05
_STEADY = 0.08                # E|v|^2 / (E|v|)^2 - 1 below this = a steady tone
_CV_ALPHA = 0.03              # ~30 ms averages for the envelope test
_CONFIRM = 100                # ms the pilot must be there before it counts (a harmonic of a
                              # header tone or a transient is not a pilot); its phase steps
                              # in those ms are then added afterwards (the preamble comes
                              # 0.3 s after the pilot starts and must already be dewarped)
# Holes (DESIGN E31): while the pilot is followed, a drop below _HOLE_IN x its level (into a
# hole; out of it above _HOLE_OUT x) is coasted on the mean step instead of measured (its
# phase is noise), then bridged: the turn measured across the hole, taken nearest to the
# predicted one. A hole longer than _HOLE_MAX ms is a new level or a fade: that level is
# taken, bridged if the pilot is above _HOLE_FLOOR x the old level.
_HOLE_IN = 0.7
_HOLE_OUT = 0.85
_HOLE_MAX = 50
_HOLE_FLOOR = 0.3
_LEVEL_ALPHA = 0.02           # the level and the mean step: ~50 ms averages while followed


def pilot(n: int, hz: float, amplitude: float = PILOT_AMPLITUDE) -> np.ndarray:
    """The pilot tone for n samples, 20 ms fades (no clicks)."""
    p = amplitude * np.cos(2 * np.pi * hz * np.arange(n) / FS)
    r = min(n // 2, int(0.02 * FS))
    ramp = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / max(r, 1))
    p[:r] *= ramp
    p[n - r:] *= ramp[::-1]
    return p


def _lowpass(atten, f_pass, f_stop, fs):
    n, beta = kaiserord(atten, (f_stop - f_pass) / (fs / 2))
    return firwin(n | 1, (f_pass + f_stop) / 2, window=("kaiser", beta), fs=fs)


def _fir(h, tail, x):
    """Overlap-save FIR: the same numbers as one long convolution."""
    z = np.concatenate([tail, x])
    return oaconvolve(z, h, mode="valid"), z[len(z) - len(tail):]


class PilotTracker:
    """Follows a pilot at `hz`; dt / dd = the delay track D (samples) at raw
    times (input sample numbers), smoothed, growing as audio comes in."""

    def __init__(self, hz: float, pass_hz: float, stop_hz: float):
        self.hz = hz
        period = FS // gcd(int(hz), FS)
        self._mix = np.exp(-2j * np.pi * hz * np.arange(period) / FS)
        self._h1 = _lowpass(70.0, 800.0, 1200.0, FS)
        self._h2 = _lowpass(70.0, pass_hz, stop_hz, FS / _D1)
        self._t1 = np.zeros(len(self._h1) - 1, complex)
        self._t2 = np.zeros(len(self._h2) - 1, complex)
        self._n = 0                      # input samples so far
        self._m = 0                      # 2 kHz samples so far
        self._last = None
        self._gate = 0j
        self._run = 0                    # 1 ms steps the pilot has been there in a row
        self._pending = []               # D steps of the current run, not yet applied
        self._m1 = 0.0                   # mean |v|
        self._m2 = 0.0                   # mean |v|^2
        self._raw_t, self._raw_d = [], []
        self.dt = [-1e9]
        self.dd = [0.0]
        self.active = False              # the gate has opened at least once
        self._level = 0.0                # the pilot's level while followed
        self._mean_inc = 0.0             # its mean step (samples per ms)
        self._hole = None                # in a hole: (last value before it, ms since, delay coasted)

    @property
    def locked(self) -> bool:
        """The pilot is being followed right now (a display; `active` = ever)."""
        return self._run >= _CONFIRM

    @property
    def latency(self) -> int:
        """Input samples from an input sample to the track value about it."""
        return (len(self._h1) - 1) // 2 + ((len(self._h2) - 1) // 2 + 2) * _D1 + (_SMOOTH + 2) * _DEC

    def process(self, x) -> None:
        n0 = self._n
        self._n += len(x)
        pm = x * self._mix[(n0 + np.arange(len(x))) % len(self._mix)]
        y, self._t1 = _fir(self._h1, self._t1, pm)            # y[i]: about input n0 + i - d1
        i = np.flatnonzero((n0 + np.arange(len(y))) % _D1 == 0)
        if not len(i):
            return
        m0 = self._m
        self._m += len(i)
        v2, self._t2 = _fir(self._h2, self._t2, y[i])         # v2[j]: about 2 kHz sample m0 + j - d2
        d1, d2 = (len(self._h1) - 1) // 2, (len(self._h2) - 1) // 2
        for j in np.flatnonzero((m0 + np.arange(len(v2))) % _D2 == 0):
            v = v2[j]
            t = (m0 + j - d2) * _D1 - d1
            d = self._raw_d[-1] if self._raw_d else 0.0
            a = abs(v)
            if self.active and self._run >= _CONFIRM:
                low = a < (_HOLE_OUT if self._hole is not None else _HOLE_IN) * self._level
                too_long = self._hole is not None and self._hole[1] >= _HOLE_MAX
                if low and not too_long:
                    before, steps, coasted = self._hole or (self._last if self._last is not None else v, 0, 0.0)
                    self._hole = (before, steps + 1, coasted + self._mean_inc)
                    d += self._mean_inc
                    self._push(t, d)
                    continue
                if too_long:
                    if a < _HOLE_FLOOR * self._level:
                        self._hole = None                        # no bridge: go on from here
                        self._last = v
                    self._level = a
                if self._hole is not None:
                    # the turn across the hole, the nearest to steps + 1 mean steps
                    before, steps, coasted = self._hole
                    self._hole = None
                    pred = -self._mean_inc * (steps + 1) * 2 * np.pi * self.hz / FS
                    dphi = np.angle(v * np.conj(before)) - pred
                    dphi -= np.round(dphi / (2 * np.pi)) * 2 * np.pi
                    d += -(pred + dphi) / (2 * np.pi * self.hz) * FS - coasted
                    self._last = v
                    self._push(t, d)
                    continue
            self._m1 += _CV_ALPHA * (a - self._m1)
            self._m2 += _CV_ALPHA * (a * a - self._m2)
            strong = (self._m2 > 1e-9                            # not digital silence
                      and self._m2 / max(self._m1 ** 2, 1e-30) - 1 < _STEADY)
            if self._last is not None and abs(v) > 0 and abs(self._last) > 0:
                step = v * np.conj(self._last)
                self._gate += _GATE_ALPHA * (step / abs(step) - self._gate)
                ok = strong and abs(self._gate) > _GATE
                self._run = self._run + 1 if ok else 0
                inc = -np.angle(step) / (2 * np.pi * self.hz) * FS
                if not ok:
                    self._pending = []
                elif self._run < _CONFIRM:
                    self._pending.append(inc)
                else:                                            # the pilot is there
                    if self._pending:                            # its first ms, afterwards
                        back = np.cumsum(self._pending)
                        n = min(len(back), len(self._raw_d))
                        for q in range(n):                       # still in the smoothing window
                            self._raw_d[len(self._raw_d) - n + q] += back[len(back) - n + q]
                        d = (self._raw_d[-1] if self._raw_d else 0.0)
                        self._pending = []
                    self.active = True
                    d += inc
                    self._mean_inc += _LEVEL_ALPHA * (inc - self._mean_inc)
                    self._level += _LEVEL_ALPHA * (a - self._level)
            self._last = v
            self._push(t, d)

    def _push(self, t, d) -> None:
        self._raw_t.append(t)
        self._raw_d.append(d)
        if len(self._raw_d) == 2 * _SMOOTH + 1:                 # smoothed value for the middle one
            self.dt.append(self._raw_t[_SMOOTH])
            self.dd.append(float(np.dot(_SMOOTH_W, self._raw_d)))
            del self._raw_t[0], self._raw_d[0]

    def forget_before(self, t: float) -> None:
        """Drop track values the consumer no longer needs (it has read up to t)."""
        k = int(np.searchsorted(self.dt, t)) - 2
        if k > 100:
            del self.dt[:k], self.dd[:k]


_HALF = 16
_TAPS = np.arange(-_HALF + 1, _HALF + 1)
_WIN = np.kaiser(2 * _HALF, 8.0)


def read_sinc(x: np.ndarray, pos: np.ndarray) -> np.ndarray:
    """x at fractional positions (windowed sinc, 32 taps; 0 outside x).
    In the native core when it is there (phonon.native)."""
    if native.available():
        return native.read_sinc(x, pos, _WIN)
    out = np.zeros(len(pos))
    i0 = np.floor(pos).astype(int)
    frac = pos - i0
    ok = (i0 - _HALF + 1 >= 0) & (i0 + _HALF < len(x))
    for a in range(0, int(ok.sum()), 1 << 14):
        sel = np.flatnonzero(ok)[a: a + (1 << 14)]
        idx = i0[sel, None] + _TAPS[None, :]
        w = np.sinc(_TAPS[None, :] - frac[sel, None]) * _WIN[None, :]
        out[sel] = np.sum(x[idx] * w, axis=1)
    return out


class Dewarper:
    """Audio in pieces -> the same audio with the pilot's time warp undone.
    Output sample s = transmitter time s; it comes out ~0.1 s after input sample
    s arrived. Without a pilot the output is the input, sample for sample."""

    def __init__(self, hz: float = AIR_PILOT_HZ, pass_hz: float = 25.0, stop_hz: float = 70.0):
        self.tracker = PilotTracker(hz, pass_hz, stop_hz)
        self._x = np.zeros(0)
        self._base = 0                   # input sample number of _x[0]
        self._s = 0                      # next output sample

    def process(self, x) -> np.ndarray:
        x = np.asarray(x, dtype=np.float64)
        if not len(x):
            return np.zeros(0)
        self.tracker.process(x)
        self._x = np.concatenate([self._x, x])
        dt, dd = np.asarray(self.tracker.dt), np.asarray(self.tracker.dd)
        x_end = self._base + len(self._x) - 1
        s_end = int(min(dt[-1], x_end - np.abs(dd[-200:]).max() - _HALF - 1))
        if s_end < self._s:
            return np.zeros(0)
        s = np.arange(self._s, s_end + 1)
        if not self.tracker.active:                              # no pilot yet: pass through
            out = self._x[s - self._base]
            d_min = 0.0
        else:
            d = np.interp(s, dt, dd)
            out = read_sinc(self._x, s + d - self._base)
            d_min = float(d.min())
        self._s = s_end + 1
        self.tracker.forget_before(self._s - 1)
        drop = int(np.floor(self._s + d_min)) - _HALF - 8 - self._base
        if drop > 0:
            self._x = self._x[drop:]
            self._base += drop
        return out

    def flush(self) -> np.ndarray:
        return self.process(np.zeros(2 * self.tracker.latency + 4 * _HALF + 256))


def make_dewarper(hz: float = AIR_PILOT_HZ):
    """A streaming Dewarper with the default (air) filters: the native core's when it
    is there (phonon.native; same process / flush / tracker.locked / tracker.active,
    output within 1e-9 of this module's), else the Python class above (the reference)."""
    if native.available():
        return native.FrontEnd("dewarp", hz)
    return Dewarper(hz)


def dewarp(samples: np.ndarray, hz: float = AIR_PILOT_HZ) -> np.ndarray:
    """A whole recording, dewarped (same length). Without a pilot: unchanged.
    In the native core when it is there; dewarp_python is the reference."""
    return _dewarp_with(make_dewarper(hz), samples)


def dewarp_python(samples: np.ndarray, hz: float = AIR_PILOT_HZ) -> np.ndarray:
    return _dewarp_with(Dewarper(hz), samples)


def _dewarp_with(d, samples: np.ndarray) -> np.ndarray:
    out = np.concatenate([d.process(samples), d.flush()])
    if len(out) < len(samples):
        out = np.concatenate([out, np.zeros(len(samples) - len(out))])
    return out[: len(samples)]
