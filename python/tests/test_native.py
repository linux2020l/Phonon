"""imgsound.native (the Rust core through ctypes) gives exactly what the Python code
gives. Skipped when the library is not built (python core/build_native.py)."""
import numpy as np
import pytest

from imgsound import ldpc, native

pytestmark = pytest.mark.skipif(not native.available(), reason="native core not built")
RNG = np.random.default_rng(7)


@pytest.mark.parametrize("name", sorted(ldpc.CODES))
def test_ldpc_native_equals_numpy(name):
    k = ldpc.CODES[name]
    msgs = [RNG.integers(0, 256, k // 8, dtype=np.uint8).tobytes() for _ in range(64)]
    bits = np.array([np.unpackbits(np.frombuffer(ldpc.encode(m, k), np.uint8)) for m in msgs])
    for sigma in (0.4, 0.8, 0.95, 2.0):
        llr = 2 * ((1 - 2.0 * bits) + sigma * RNG.standard_normal(bits.shape)) / sigma**2
        ref = ldpc.decode_python(llr, k)
        assert native.ldpc_decode(llr, k) == ref
        assert native.ldpc_decode(llr, k, threads=1) == ref       # threads change nothing
        assert ldpc.decode(llr, k) == ref                          # decode() uses native
        assert ldpc.decode(llr[3], k) == ref[3]                    # a single codeword


def test_switch_off(monkeypatch):
    monkeypatch.setenv("IMGSOUND_NATIVE", "0")
    native.reset()
    try:
        assert not native.available()
    finally:
        monkeypatch.delenv("IMGSOUND_NATIVE")
        native.reset()
    assert native.available()
