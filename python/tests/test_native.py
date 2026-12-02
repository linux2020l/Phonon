"""phonon.native (the Rust core through ctypes) gives what the Python code gives (LDPC:
the same or better, DECISIONS D1). Skipped when the library is not built (python core/build_native.py)."""
import numpy as np
import pytest

from phonon import ldpc, native

pytestmark = pytest.mark.skipif(not native.available(), reason="native core not built")
RNG = np.random.default_rng(7)


@pytest.mark.parametrize("name", sorted(ldpc.CODES))
def test_ldpc_native_not_worse_than_numpy(name):
    """The core decodes layered (DECISIONS D1): only the sent messages, at least as many
    codewords as numpy's flooding decoder; threads and the decode() entry change nothing."""
    k = ldpc.CODES[name]
    msgs = [RNG.integers(0, 256, k // 8, dtype=np.uint8).tobytes() for _ in range(64)]
    bits = np.array([np.unpackbits(np.frombuffer(ldpc.encode(m, k), np.uint8)) for m in msgs])
    for sigma in (0.4, 0.8, 0.95, 2.0):
        llr = 2 * ((1 - 2.0 * bits) + sigma * RNG.standard_normal(bits.shape)) / sigma**2
        ref = ldpc.decode_python(llr, k)
        ours = native.ldpc_decode(llr, k)
        assert all(m is None or m == sent for (m, _), sent in zip(ours, msgs)), sigma
        assert sum(m is not None for m, _ in ours) >= sum(m is not None for m, _ in ref), sigma
        assert native.ldpc_decode(llr, k, threads=1) == ours      # threads change nothing
        assert ldpc.decode(llr, k) == ours                         # decode() uses native
        assert ldpc.decode(llr[3], k) == ours[3]                   # a single codeword


def test_switch_off(monkeypatch):
    monkeypatch.setenv("PHONON_NATIVE", "0")
    native.reset()
    try:
        assert not native.available()
    finally:
        monkeypatch.delenv("PHONON_NATIVE")
        native.reset()
    assert native.available()


@pytest.mark.parametrize("mod", ["bpsk", "qpsk", "16qam", "64qam", "256qam", "1024qam", "4096qam"])
def test_demappers_native_equal_numpy(mod, monkeypatch):
    """Soft and hard QAM demapping: noisy points of every modulation, native vs numpy."""
    from phonon import modem_ofdm as mo
    cfg = mo.MODULATIONS[mod]
    bits = RNG.integers(0, 2, 3000 * cfg[0]).astype(np.uint8)
    z = mo._map_cfg(cfg, bits)
    # small and large noise (points far outside the constellation too), and exact levels
    sig = np.repeat([0.0, 0.05, 0.5, 3.0], len(z) // 4 + 1)[: len(z)]
    z = z + sig * (RNG.standard_normal(z.shape) + 1j * RNG.standard_normal(z.shape))
    w = RNG.uniform(0.1, 5, z.shape)
    soft, hard = mo._soft_demap_cfg(cfg, z, w), mo._demap_cfg(cfg, z)      # native
    monkeypatch.setenv("PHONON_NATIVE", "0")
    native.reset()
    try:
        assert np.array_equal(soft, mo._soft_demap_cfg(cfg, z, w))         # numpy
        assert np.array_equal(hard, mo._demap_cfg(cfg, z))
    finally:
        monkeypatch.delenv("PHONON_NATIVE")
        native.reset()


def test_read_sinc_native_close_to_numpy(monkeypatch):
    from phonon import doppler
    x = RNG.standard_normal(20000)
    pos = np.sort(RNG.uniform(-50, 20050, 30000))
    pos[:5] = [100.0, 100.5, 15.0, 19983.0, 19984.0]                # integers, edges
    ours = doppler.read_sinc(x, pos)
    monkeypatch.setenv("PHONON_NATIVE", "0")
    native.reset()
    try:
        ref = doppler.read_sinc(x, pos)
    finally:
        monkeypatch.delenv("PHONON_NATIVE")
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


def _air_recording(ppm=35.0, snr=20.0, n=2):
    """n air-16qam transmissions with gaps, a clock error and noise."""
    from phonon import channel, pipeline
    rng = np.random.default_rng(3)
    parts = [np.zeros(30000)]
    for i in range(n):
        data = rng.integers(0, 256, 3000 + 1000 * i, dtype=np.uint8).tobytes()
        parts += [pipeline.transmit(data, params=pipeline.ProtocolParams(modem="air-16qam")),
                  np.zeros(40000)]
    x = channel.clock_offset(np.concatenate(parts), ppm)
    return channel.add_noise(x, snr, 48000, rng)


def test_find_preambles_native_equals_python():
    """sync.find_all_preambles (native) vs the Python reference: same starts, header
    kinds, scores and offsets (to float rounding), on two transmissions and on noise."""
    from phonon import sync
    for x in (_air_recording(), _air_recording(snr=0.0),
              np.random.default_rng(1).standard_normal(200000)):
        ref = sync.find_all_preambles_python(x, 48000)
        ours = sync.find_all_preambles(x, 48000)
        assert [(r.start, r.fast_header) for r in ours] == [(r.start, r.fast_header) for r in ref]
        for a, b in zip(ours, ref):
            assert abs(a.score - b.score) < 1e-9 and abs(a.freq_offset_hz - b.freq_offset_hz) < 1e-9
    assert len(sync.find_all_preambles(_air_recording(), 48000)) == 4   # 2 x preamble + postamble


def test_dewarper_native_close_to_python():
    """The streaming dewarper (native) vs doppler.Dewarper, fed in uneven pieces: the
    same output lengths per call, values within 1e-9, the same pilot state."""
    from phonon import doppler
    x = _air_recording(n=1)
    ref, ours = doppler.Dewarper(), doppler.make_dewarper()
    assert isinstance(ours, native.FrontEnd)
    assert not ours.tracker.locked and not ours.tracker.active
    rng = np.random.default_rng(5)
    i = 0
    while i < len(x):
        step = int(rng.integers(1, 9000))
        a, b = ref.process(x[i:i + step]), ours.process(x[i:i + step])
        assert len(a) == len(b) and (not len(a) or np.max(np.abs(a - b)) < 1e-9)
        assert (ref.tracker.locked, ref.tracker.active) == (ours.tracker.locked, ours.tracker.active)
        i += step
    a, b = ref.flush(), ours.flush()
    assert len(a) == len(b) and np.max(np.abs(a - b)) < 1e-9
    assert ours.tracker.active
    assert np.max(np.abs(doppler.dewarp(x) - doppler.dewarp_python(x))) < 1e-9


def test_ultra_downconverter_native_equals_python():
    """ultra.Downconverter (native) vs the Python class, on an ultra transmission with a
    clock error, fed in uneven pieces: the same output lengths and samples within 1e-9,
    the same pilot state; to_baseband too."""
    from phonon import channel, pipeline, ultra
    rng = np.random.default_rng(11)
    tx = pipeline.transmit(rng.integers(0, 256, 2000, dtype=np.uint8).tobytes(),
                           params=pipeline.ProtocolParams(modem="ultra-qpsk"))
    x = channel.add_noise(channel.clock_offset(np.concatenate([np.zeros(20000), tx, np.zeros(20000)]), 40),
                          25, 48000, rng)
    ref, ours = ultra.Downconverter(), ultra.make_downconverter()
    assert isinstance(ours, native.FrontEnd)
    i = 0
    while i < len(x):
        step = int(rng.integers(1, 9000))
        a, b = ref.process(x[i:i + step]), ours.process(x[i:i + step])
        assert len(a) == len(b) and (not len(a) or np.max(np.abs(a - b)) < 1e-9)
        assert (ref.tracker.locked, ref.tracker.active) == (ours.tracker.locked, ours.tracker.active)
        i += step
    a, b = ref.flush(), ours.flush()
    assert len(a) == len(b) and np.max(np.abs(a - b)) < 1e-9 and ours.tracker.active
    assert np.max(np.abs(ultra.to_baseband(x) - ultra.to_baseband_python(x))) < 1e-9
