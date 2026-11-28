"""The native core (Rust, core/imgsound-ffi) for the hot spots, through ctypes.

Optional: without the library everything runs in Python as before, with the same
results (tests/test_native.py checks that native == Python). ctypes is in the standard
library and needs no build per Python version, so the same mechanism works in the PC
venvs and in Chaquopy's Python on the phone (docs/CORE.md 11, stage 2b).

Where the library is looked for, first found wins:
  1. $IMGSOUND_NATIVE = a path to the library; "0" switches the native core off;
  2. next to this file: imgsound/_native/imgsound_ffi.dll (or .so), where
     `python core/build_native.py` puts the PC build;
  3. by bare name (libimgsound_ffi.so): on Android the app's own native libraries
     (jniLibs, built by the Gradle task from core/).

Ported so far: LDPC decoding (85-90 % of the receiver's time on dense QAM, profiled on
the 50 cm live recording 2026-11-28), then the soft / hard QAM demapper (next ~35 %),
the Doppler dewarper's sinc interpolation and the nearest-level search of the SNR estimate,
then the whole OFDM block receiver (modem_ofdm.OfdmModem.demodulate_block), then the
preamble search (sync.find_all_preambles) and the streaming Doppler dewarper
(doppler.Dewarper; ~25 % of the streaming receiver after the OFDM port) and the
ultra band's pilot tracker (doppler.PilotTracker in ultra.Downconverter).
"""
from __future__ import annotations

import ctypes
import os
import sys
from pathlib import Path

import numpy as np

ABI_VERSION = 5
_NAMES = {"win32": "imgsound_ffi.dll", "darwin": "libimgsound_ffi.dylib"}
_lib = None
_tried = False


def _candidates() -> list[str]:
    env = os.environ.get("IMGSOUND_NATIVE", "")
    if env == "0":
        return []
    name = _NAMES.get(sys.platform, "libimgsound_ffi.so")
    out = [env] if env else []
    out.append(str(Path(__file__).with_name("_native") / name))
    out.append(name)                      # the system's search path (Android: jniLibs)
    return out


def _load():
    """The library, or None (not built / switched off / another ABI version)."""
    global _lib, _tried
    if _tried:
        return _lib
    _tried = True
    for path in _candidates():
        try:
            lib = ctypes.CDLL(path)
        except OSError:
            continue
        lib.phonon_abi_version.restype = ctypes.c_uint32
        if lib.phonon_abi_version() != ABI_VERSION:
            continue
        lib.phonon_ldpc_decode.restype = ctypes.c_int32
        lib.phonon_ldpc_decode.argtypes = [
            ctypes.c_uint32, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p,
            ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint32]
        p = ctypes.c_void_p
        lib.phonon_soft_demap.restype = ctypes.c_int32
        lib.phonon_soft_demap.argtypes = [p, p, p, ctypes.c_size_t, p, ctypes.c_size_t, p,
                                          ctypes.c_size_t, p]
        lib.phonon_hard_demap.restype = ctypes.c_int32
        lib.phonon_hard_demap.argtypes = [p, p, ctypes.c_size_t, p, ctypes.c_size_t, p,
                                          ctypes.c_size_t, p]
        lib.phonon_read_sinc.restype = ctypes.c_int32
        lib.phonon_read_sinc.argtypes = [p, ctypes.c_size_t, p, ctypes.c_size_t, p, p]
        lib.phonon_nearest_level.restype = ctypes.c_int32
        lib.phonon_nearest_level.argtypes = [p, ctypes.c_size_t, p, ctypes.c_size_t, p]
        s = ctypes.c_char_p
        d = ctypes.c_double
        z = ctypes.c_size_t
        lib.phonon_ofdm_carriers.restype = ctypes.c_int64
        lib.phonon_ofdm_carriers.argtypes = [s, d, d, s, s, d]
        lib.phonon_ofdm_demodulate.restype = ctypes.c_int32
        lib.phonon_ofdm_demodulate.argtypes = [s, d, d, s, s, d, p, z, z, z, d, d, p, p, p,
                                               p, p, p, p, p, p, p]
        lib.phonon_find_preambles.restype = ctypes.c_int64
        lib.phonon_find_preambles.argtypes = [p, z, d, p, p, p, p, z]
        lib.phonon_dewarper_new.restype = p
        lib.phonon_dewarper_new.argtypes = [d]
        lib.phonon_dewarper_free.restype = None
        lib.phonon_dewarper_free.argtypes = [p]
        lib.phonon_dewarper_process.restype = ctypes.c_int64
        lib.phonon_dewarper_process.argtypes = [p, p, z]
        lib.phonon_dewarper_flush.restype = ctypes.c_int64
        lib.phonon_dewarper_flush.argtypes = [p]
        lib.phonon_dewarper_take.restype = ctypes.c_int32
        lib.phonon_dewarper_take.argtypes = [p, p]
        lib.phonon_dewarper_state.restype = ctypes.c_int32
        lib.phonon_dewarper_state.argtypes = [p]
        lib.phonon_tracker_new.restype = p
        lib.phonon_tracker_new.argtypes = [d, ctypes.c_int32]
        lib.phonon_tracker_free.restype = None
        lib.phonon_tracker_free.argtypes = [p]
        lib.phonon_tracker_process.restype = ctypes.c_int64
        lib.phonon_tracker_process.argtypes = [p, p, z]
        lib.phonon_tracker_track.restype = ctypes.c_int32
        lib.phonon_tracker_track.argtypes = [p, p, p, z]
        lib.phonon_tracker_forget_before.restype = ctypes.c_int64
        lib.phonon_tracker_forget_before.argtypes = [p, d]
        lib.phonon_tracker_state.restype = ctypes.c_int32
        lib.phonon_tracker_state.argtypes = [p]
        lib.phonon_tracker_latency.restype = ctypes.c_int64
        lib.phonon_tracker_latency.argtypes = [p]
        _lib = lib
        break
    return _lib


def available() -> bool:
    return _load() is not None


def reset() -> None:
    """Look for the library again (tests switch it on / off with IMGSOUND_NATIVE)."""
    global _lib, _tried
    _lib, _tried = None, False


def ldpc_decode(llr: np.ndarray, k: int, threads: int = 0) -> list[tuple[bytes | None, int]]:
    """ldpc.decode on a (B, 2040) array, natively: [(message or None, iterations)]."""
    lib = _load()
    llr = np.ascontiguousarray(llr, dtype=np.float64)     # the C side reads doubles in a row
    b = llr.shape[0]
    mb = k // 8
    msg = np.zeros((b, mb), dtype=np.uint8)
    iters = np.zeros(b, dtype=np.uint32)
    ok = np.zeros(b, dtype=np.uint8)
    err = lib.phonon_ldpc_decode(k, llr.ctypes.data, b, msg.ctypes.data, iters.ctypes.data,
                                 ok.ctypes.data, threads)
    if err != 0:
        raise RuntimeError(f"native LDPC decoder failed (error {err})")
    return [(msg[i].tobytes() if ok[i] else None, int(iters[i])) for i in range(b)]


def _f64(a) -> np.ndarray:
    return np.ascontiguousarray(a, dtype=np.float64)


def _table(levels, gray):
    return _f64(levels), np.ascontiguousarray(gray, dtype=np.uint8)


def _axes(axes):
    re = _f64(axes[0])
    im = _f64(axes[1]) if len(axes) > 1 else None
    return re, im, (im.ctypes.data if im is not None else None)


def soft_demap(axes, w, levels, gray) -> np.ndarray:
    """modem_ofdm._soft_demap_cfg natively: axes = [I] or [I, Q] (divided by the scale),
    w = weights; returns the LLRs in the reference's order."""
    re, im, im_p = _axes(axes)
    w = _f64(w)
    lv, gr = _table(levels, gray)
    nbits = gr.shape[1]
    out = np.empty(len(re) * len(axes) * nbits)
    err = _load().phonon_soft_demap(re.ctypes.data, im_p, w.ctypes.data, len(re), lv.ctypes.data,
                                    len(lv), gr.ctypes.data, nbits, out.ctypes.data)
    if err != 0:
        raise RuntimeError(f"native soft demapper failed (error {err})")
    return out


def hard_demap(axes, levels, gray) -> np.ndarray:
    """modem_ofdm._demap_cfg natively: the Gray bits of the nearest levels (uint8)."""
    re, im, im_p = _axes(axes)
    lv, gr = _table(levels, gray)
    nbits = gr.shape[1]
    out = np.empty(len(re) * len(axes) * nbits, dtype=np.uint8)
    err = _load().phonon_hard_demap(re.ctypes.data, im_p, len(re), lv.ctypes.data, len(lv),
                                    gr.ctypes.data, nbits, out.ctypes.data)
    if err != 0:
        raise RuntimeError(f"native hard demapper failed (error {err})")
    return out


def read_sinc(x, pos, win) -> np.ndarray:
    """doppler.read_sinc natively (equal to ~1e-16: sin() may differ in the last bit)."""
    x, pos, win = _f64(x), _f64(pos), _f64(win)
    assert len(win) == 32
    out = np.empty(len(pos))
    err = _load().phonon_read_sinc(x.ctypes.data, len(x), pos.ctypes.data, len(pos),
                                   win.ctypes.data, out.ctypes.data)
    if err != 0:
        raise RuntimeError(f"native read_sinc failed (error {err})")
    return out


def nearest_level(v, levels) -> np.ndarray:
    """np.argmin(np.abs(v[:, None] - levels[None, :]), axis=1) natively."""
    v, lv = _f64(v), _f64(levels)
    out = np.empty(len(v), dtype=np.uint32)
    err = _load().phonon_nearest_level(v.ctypes.data, len(v), lv.ctypes.data, len(lv),
                                       out.ctypes.data)
    if err != 0:
        raise RuntimeError(f"native nearest_level failed (error {err})")
    return out


def ofdm_demodulate(spec, samples, start, n_bytes, freq_offset_hz, clock_ratio, channel_prior,
                    n_carriers, n_samples):
    """OfdmModem.demodulate_block natively. spec = (profile, lo, hi, modulation, edge,
    edge_hz) from OfdmModem._native_spec(); n_samples = the block's length in samples.
    Returns the fields of modem.DemodResult as a tuple, or raises ValueError (audio too short)."""
    seg = samples[start: start + n_samples]
    if len(seg) < n_samples:
        raise ValueError("Audio ends too early for this block")
    seg = _f64(seg)
    prof, lo, hi, mod, edge, edge_hz = spec
    nc = n_carriers
    data = np.zeros(n_bytes, np.uint8)
    quality = np.zeros(n_bytes)
    llr = np.zeros(8 * n_bytes)
    ch_re, ch_im, looks = np.zeros(nc), np.zeros(nc), np.zeros(nc)
    sc = np.zeros(3)
    pr = pi = pl = None
    if channel_prior is not None:
        h, lk = channel_prior
        h = np.asarray(h, complex)
        pr, pi, pl = _f64(h.real), _f64(h.imag), _f64(lk)
    ptr = lambda a: a.ctypes.data if a is not None else None
    err = _load().phonon_ofdm_demodulate(
        prof.encode(), lo, hi, mod.encode(), edge.encode() if edge else None, edge_hz,
        seg.ctypes.data, len(seg), 0, n_bytes, float(freq_offset_hz),
        float("nan") if clock_ratio is None else float(clock_ratio), ptr(pr), ptr(pi), ptr(pl),
        data.ctypes.data, quality.ctypes.data, llr.ctypes.data, ch_re.ctypes.data,
        ch_im.ctypes.data, looks.ctypes.data, sc.ctypes.data)
    if err == -4:
        raise ValueError("Audio ends too early for this block")
    if err != 0:
        raise RuntimeError(f"native OFDM demodulator failed (error {err})")
    snr = None if np.isnan(sc[2]) else float(sc[2])
    return (data.tobytes(), quality, float(sc[0]), llr, float(sc[1]), ch_re + 1j * ch_im, looks, snr)


def find_preambles(samples, threshold: float) -> list[tuple[int, float, float, bool | None]]:
    """sync.find_all_preambles at 48 kHz natively: [(start, score, offset Hz, fast or None)]."""
    x = _f64(samples)
    cap = 16
    while True:
        st, sc = np.zeros(cap, np.uint64), np.zeros(cap)
        df, kind = np.zeros(cap), np.zeros(cap, np.int8)
        n = _load().phonon_find_preambles(x.ctypes.data, len(x), float(threshold), st.ctypes.data,
                                          sc.ctypes.data, df.ctypes.data, kind.ctypes.data, cap)
        if n < 0:
            raise RuntimeError(f"native preamble search failed (error {n})")
        if n <= cap:
            break
        cap = n                            # more preambles than room: once more, big enough
    return [(int(st[i]), float(sc[i]), float(df[i]), None if kind[i] < 0 else bool(kind[i]))
            for i in range(n)]


class _PilotState:
    """What callers read from Dewarper.tracker (the receiver's lamp, stream.pilot_locked)."""

    def __init__(self, owner):
        self._owner = owner

    @property
    def locked(self) -> bool:
        return bool(self._owner._state() & 1)

    @property
    def active(self) -> bool:
        return bool(self._owner._state() & 2)


class Dewarper:
    """doppler.Dewarper (air pilot filters) in the core: the same process / flush and
    tracker.locked / tracker.active. The Rust object lives until this one is collected."""

    def __init__(self, hz: float):
        self._lib = _load()                # kept: the module's _lib may be reset meanwhile
        self._h = self._lib.phonon_dewarper_new(float(hz))
        if not self._h:
            raise RuntimeError("native dewarper could not be created")
        self.tracker = _PilotState(self)

    def _state(self) -> int:
        return self._lib.phonon_dewarper_state(self._h)

    def _take(self, n: int) -> np.ndarray:
        if n < 0:
            raise RuntimeError(f"native dewarper failed (error {n})")
        out = np.zeros(n)
        if n:
            self._lib.phonon_dewarper_take(self._h, out.ctypes.data)
        return out

    def process(self, x) -> np.ndarray:
        x = _f64(x)
        return self._take(self._lib.phonon_dewarper_process(self._h, x.ctypes.data, len(x)))

    def flush(self) -> np.ndarray:
        return self._take(self._lib.phonon_dewarper_flush(self._h))

    def __del__(self):
        h, self._h = getattr(self, "_h", None), None
        if h:
            self._lib.phonon_dewarper_free(h)


class PilotTracker:
    """doppler.PilotTracker in the core, for ultra.Downconverter: process, dt / dd (numpy
    copies of the delay track, refreshed after process / forget_before), forget_before,
    latency, locked, active. `ultra` picks the loop filters (ultra 55 / 145 Hz, else air
    25 / 70 Hz), the only two the core has tables for."""

    def __init__(self, hz: float, ultra: bool):
        self._lib = _load()
        self._h = self._lib.phonon_tracker_new(float(hz), 1 if ultra else 0)
        if not self._h:
            raise RuntimeError("native pilot tracker could not be created")
        self.hz = hz
        self.latency = int(self._lib.phonon_tracker_latency(self._h))
        self._read(1)

    def _read(self, n: int) -> None:
        if n < 0:
            raise RuntimeError(f"native pilot tracker failed (error {n})")
        self.dt, self.dd = np.zeros(n), np.zeros(n)
        if self._lib.phonon_tracker_track(self._h, self.dt.ctypes.data, self.dd.ctypes.data, n):
            raise RuntimeError("native pilot tracker: track length mismatch")

    def process(self, x) -> None:
        x = _f64(x)
        self._read(self._lib.phonon_tracker_process(self._h, x.ctypes.data, len(x)))

    def forget_before(self, t: float) -> None:
        self._read(self._lib.phonon_tracker_forget_before(self._h, float(t)))

    @property
    def locked(self) -> bool:
        return bool(self._lib.phonon_tracker_state(self._h) & 1)

    @property
    def active(self) -> bool:
        return bool(self._lib.phonon_tracker_state(self._h) & 2)

    def __del__(self):
        h, self._h = getattr(self, "_h", None), None
        if h:
            self._lib.phonon_tracker_free(h)
