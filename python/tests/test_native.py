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


@pytest.mark.parametrize("mod", ["bpsk", "qpsk", "16qam", "64qam", "256qam", "1024qam", "4096qam"])
def test_demappers_native_equal_numpy(mod, monkeypatch):
    """Soft and hard QAM demapping: noisy points of every modulation, native vs numpy."""
    from imgsound import modem_ofdm as mo
    cfg = mo.MODULATIONS[mod]
    bits = RNG.integers(0, 2, 3000 * cfg[0]).astype(np.uint8)
    z = mo._map_cfg(cfg, bits)
    # small and large noise (points far outside the constellation too), and exact levels
    sig = np.repeat([0.0, 0.05, 0.5, 3.0], len(z) // 4 + 1)[: len(z)]
    z = z + sig * (RNG.standard_normal(z.shape) + 1j * RNG.standard_normal(z.shape))
    w = RNG.uniform(0.1, 5, z.shape)
    soft, hard = mo._soft_demap_cfg(cfg, z, w), mo._demap_cfg(cfg, z)      # native
    monkeypatch.setenv("IMGSOUND_NATIVE", "0")
    native.reset()
    try:
        assert np.array_equal(soft, mo._soft_demap_cfg(cfg, z, w))         # numpy
        assert np.array_equal(hard, mo._demap_cfg(cfg, z))
    finally:
        monkeypatch.delenv("IMGSOUND_NATIVE")
        native.reset()


def test_read_sinc_native_close_to_numpy(monkeypatch):
    from imgsound import doppler
    x = RNG.standard_normal(20000)
    pos = np.sort(RNG.uniform(-50, 20050, 30000))
    pos[:5] = [100.0, 100.5, 15.0, 19983.0, 19984.0]                # integers, edges
    ours = doppler.read_sinc(x, pos)
    monkeypatch.setenv("IMGSOUND_NATIVE", "0")
    native.reset()
    try:
        ref = doppler.read_sinc(x, pos)
    finally:
        monkeypatch.delenv("IMGSOUND_NATIVE")
        native.reset()
    assert np.array_equal(ours == 0, ref == 0)                      # the same edges
    assert np.max(np.abs(ours - ref)) < 1e-12


def test_nearest_level_native_equals_numpy():
    levels = np.arange(-63.0, 64.0, 2.0)
    v = np.concatenate([RNG.uniform(-80, 80, 5000), levels, levels + 1.0])   # ties too
    ref = np.argmin(np.abs(v[:, None] - levels[None, :]), axis=1)
    assert np.array_equal(native.nearest_level(v, levels), ref)
    lv2 = np.array([1.0, -1.0])                                      # a descending table
    assert np.array_equal(native.nearest_level(v, lv2), np.argmin(np.abs(v[:, None] - lv2), axis=1))
