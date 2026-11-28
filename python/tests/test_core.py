"""The Rust core (core/, docs/CORE.md) against the Python reference, on random inputs:
every function the core has so far must give exactly what imgsound gives. Skipped when
the core's Python module is not built (from core/: maturin develop --release -m
imgsound-py/Cargo.toml, into this venv)."""
import binascii
import zlib

import numpy as np
import pytest

from imgsound import fec, fountain, packets

core = pytest.importorskip("imgsound_core")
RNG = np.random.default_rng(2026)


def _bytes(n):
    return RNG.integers(0, 256, n, dtype=np.uint8).tobytes()


def test_fmix32():
    for h in [0, 1, 0xFFFFFFFF, *RNG.integers(0, 2**32, 2000, dtype=np.uint64).tolist()]:
        assert core.fmix32(h) == fountain.fmix32(h)


def test_crcs():
    for n in (0, 1, 7, 255, 1000):
        d = _bytes(n)
        assert core.crc32(d) == zlib.crc32(d)
        assert core.crc32(d, 12345) == zlib.crc32(d, 12345)
        assert core.crc16_ccitt(d, 0xFFFF) == binascii.crc_hqx(d, 0xFFFF)
        assert core.crc16_ccitt(d, 0) == binascii.crc_hqx(d, 0)


@pytest.mark.parametrize("depth", [1, 4, 24, 48])
def test_interleave(depth):
    cws = [_bytes(255) for _ in range(depth)]
    block = fec.interleave(cws)
    assert core.interleave(cws) == block
    assert core.deinterleave(block, depth) == fec.deinterleave(block, depth)


def test_packets():
    for _ in range(200):
        codec, iid, obj = int(RNG.integers(1, 3)), int(RNG.integers(0, 2**16)), int(RNG.integers(0, 256))
        obj_len, esi = int(RNG.integers(0, 2**24)), int(RNG.integers(0, 2**16))
        data = _bytes(int(RNG.integers(0, 300)))
        raw = packets.build_packet(codec, iid, obj, obj_len, esi, data)
        assert core.build_packet(codec, iid, obj, obj_len, esi, data) == raw
        p = packets.parse_packet(raw)
        assert core.parse_packet(raw) == (p.codec, p.image_id, p.obj, p.obj_len, p.esi, p.data)
        bad = bytearray(raw)
        bad[int(RNG.integers(0, len(raw)))] ^= 1 << int(RNG.integers(0, 8))
        assert core.parse_packet(bytes(bad)) is None is packets.parse_packet(bytes(bad))
    with pytest.raises(ValueError):
        core.build_packet(1, 0, 0, 0, 70000, b"")
    assert core.parse_packet(b"\x04\x01") is None          # too short: invalid, no crash


@pytest.mark.parametrize("k", [1, 2, 31, 32, 33, 63, 64, 65, 100, 300])
def test_fountain_coefficients(k):
    for esi in [0, k - 1, k, k + 1, *RNG.integers(0, 2**16, 50).tolist()]:
        iid = int(RNG.integers(0, 2**16))
        assert core.fountain_coefficients(iid, esi, k) == fountain.coefficients(iid, esi, k).tolist()


def test_fountain_encode_symbol():
    for _ in range(50):
        payload = _bytes(int(RNG.integers(1, 5000)))
        size, iid = int(RNG.integers(20, 240)), int(RNG.integers(0, 2**16))
        esi = int(RNG.integers(0, 400))
        ref = fountain.encode_symbol(fountain.split_source(payload, size), iid, esi)
        assert core.fountain_encode_symbol(payload, size, iid, esi) == ref


@pytest.mark.parametrize("received", [0.5, 0.9, 1.0, 1.1])
def test_fountain_decoder(received):
    """Random losses: the same symbols recovered (also a partial result) as Python."""
    for trial in range(5):
        payload, size, iid = _bytes(int(RNG.integers(500, 20000))), 113, int(RNG.integers(0, 2**16))
        src = fountain.split_source(payload, size)
        k = len(src)
        esis = RNG.choice(int(1.5 * k) + 10, int(received * k) + 1, replace=False)
        ref, ours = fountain.Decoder(k, size, iid), core.FountainDecoder(k, size, iid)
        for e in esis.tolist():
            sym = fountain.encode_symbol(src, iid, e)
            ref.add(e, sym)
            ours.add(e, sym)
        r_src, r_known = ref.solve()
        o_src, o_known = ours.solve()
        assert o_known == r_known.tolist()
        assert o_src == [row.tobytes() for row in r_src]


def test_fountain_decoder_limits():
    with pytest.raises(ValueError):
        core.FountainDecoder(packets.MAX_K + 1, 113, 0)
