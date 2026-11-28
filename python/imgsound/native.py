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
the 50 cm live recording 2026-11-28).
"""
from __future__ import annotations

import ctypes
import os
import sys
from pathlib import Path

import numpy as np

ABI_VERSION = 1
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
