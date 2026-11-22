"""Tests for packets, Reed-Solomon FEC and interleaving."""

import numpy as np
import pytest

from imgsound import fec, packets


def corrupt(data: bytes, positions) -> bytes:
    b = bytearray(data)
    for p in positions:
        b[p] ^= 0xA5
    return bytes(b)


# --- packets -----------------------------------------------------------------

def test_packet_roundtrip():
    data = bytes(range(209))
    raw = packets.build_packet(packets.CODEC_WEBP, 0xBEEF, 3, 4000, 77, data)
    assert len(raw) == 223
    p = packets.parse_packet(raw)
    assert (p.codec, p.image_id, p.obj, p.obj_len, p.esi, p.data) == (1, 0xBEEF, 3, 4000, 77, data)


def test_packet_crc_detects_corruption():
    raw = packets.build_packet(packets.CODEC_WEBP, 1, 0, 100, 0, bytes(209))
    assert packets.parse_packet(corrupt(raw, [100])) is None


# --- Reed-Solomon ------------------------------------------------------------

def test_rs_corrects_up_to_t_errors():
    rng = np.random.default_rng(2)
    msg = rng.bytes(223)
    cw = fec.encode(msg, 32)
    bad = corrupt(cw, rng.choice(255, 16, replace=False))  # t = 32/2 = 16
    decoded, n_fixed = fec.decode(bad, 32)
    assert decoded == msg and n_fixed == 16


def test_rs_too_many_errors_never_returns_wrong_packet():
    """Beyond t, RS fails or (rarely) miscorrects - the CRC must catch the latter."""
    rng = np.random.default_rng(3)
    for esi in range(25):
        pkt = packets.build_packet(packets.CODEC_WEBP, 7, 0, 5000, esi, rng.bytes(209))
        cw = fec.encode(pkt, 32)
        bad = corrupt(cw, rng.choice(255, 40, replace=False))
        decoded, _ = fec.decode(bad, 32)
        if decoded is not None:
            assert packets.parse_packet(decoded) is None or decoded == pkt


def test_rs_erasures_repair_twice_as_much():
    """30 bad bytes: too many as unknown errors (t=16), fine as known erasures (<=32)."""
    rng = np.random.default_rng(5)
    msg = rng.bytes(223)
    pos = rng.choice(255, 30, replace=False)
    bad = corrupt(fec.encode(msg, 32), pos)
    assert fec.decode(bad, 32)[0] is None
    assert fec.decode(bad, 32, erasures=pos)[0] == msg


def test_rs_wrong_erasures_fall_back_to_errors_only():
    """Erasure hints that point to the wrong places must not make things worse."""
    rng = np.random.default_rng(6)
    msg = rng.bytes(223)
    bad = corrupt(fec.encode(msg, 32), [3, 50, 100])
    assert fec.decode(bad, 32, erasures=list(range(200, 240)))[0] == msg  # 40 > parity


def test_no_fec_is_passthrough():
    msg = bytes(range(255))
    assert fec.encode(msg, 0) == msg
    assert fec.decode(msg, 0) == (msg, 0)


# --- interleaving ------------------------------------------------------------

def test_interleave_roundtrip():
    cws = [bytes([i]) * 255 for i in range(4)]
    block = fec.interleave(cws)
    assert block[:8] == bytes([0, 1, 2, 3, 0, 1, 2, 3])  # column by column
    assert fec.deinterleave(block, 4) == cws


@pytest.mark.parametrize("depth, expect_all_ok", [(1, False), (4, True)])
def test_interleaving_spreads_a_burst(depth, expect_all_ok):
    """A 40-byte burst kills one codeword (40 > 16), but spread over 4 codewords
    it is only 10 errors each, which RS(255,223) fixes."""
    rng = np.random.default_rng(4)
    msgs = [rng.bytes(223) for _ in range(4)]
    cws = [fec.encode(m, 32) for m in msgs]
    stream = b"".join(fec.interleave(cws[i : i + depth]) for i in range(0, 4, depth))
    stream = corrupt(stream, range(300, 340))  # 40 consecutive bad bytes
    rx = [cw for i in range(0, 4, depth)
          for cw in fec.deinterleave(stream[i * 255 : (i + depth) * 255], depth)]
    decoded = [fec.decode(cw, 32)[0] for cw in rx]
    assert (decoded == msgs) == expect_all_ok
