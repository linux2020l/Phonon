"""LDPC(2040,1784) with soft-decision decoding."""

import zlib

import numpy as np
import pytest

from imgsound import channel, ldpc, measure, pipeline
from imgsound.modem import get_modem


def test_code_structure():
    chk, var = ldpc.parity_check_edges()
    assert len(chk) == ldpc.N * ldpc.COL_WEIGHT
    assert np.bincount(var).tolist() == [3] * ldpc.N               # column weight 3
    deg = np.bincount(chk)
    assert deg.min() >= 23 and deg.max() <= 24                      # balanced rows
    # No 4-cycles: no two bits share two checks.
    seen = {}
    for c in range(ldpc.M):
        vs = var[chk == c]
        for i in range(len(vs)):
            for j in range(i + 1, len(vs)):
                seen[(vs[i], vs[j])] = seen.get((vs[i], vs[j]), 0) + 1
    assert max(seen.values()) == 1


def test_code_checksum():
    """Locks H against accidental changes: a port must build exactly this matrix.
    The value was computed by running this library's construction (a regression
    lock, NOT an independent check like the fountain test vector; a port written
    from the docstring would be that independent check)."""
    chk, var = ldpc.parity_check_edges()
    edges = np.stack([chk, var], axis=1).astype(">u2").tobytes()
    assert zlib.crc32(edges) == 910532646


def test_encode_gives_valid_codewords():
    chk, var = ldpc.parity_check_edges()
    rng = np.random.default_rng(0)
    for _ in range(5):
        msg = rng.bytes(ldpc.MESSAGE_BYTES)
        x = np.unpackbits(np.frombuffer(ldpc.encode(msg), np.uint8))
        assert not (np.bincount(chk, weights=x[var], minlength=ldpc.M) % 2).any()
        assert ldpc.decode(np.where(x == 0, 1.0, -1.0))[0] == msg


def test_beats_hard_decision_reed_solomon():
    """BPSK, AWGN at Eb/N0 = 4.5 dB: raw BER ~1.3 %, far beyond RS(255,223)
    (needs < ~0.5 %), but LDPC with soft bits decodes every codeword."""
    rng = np.random.default_rng(1)
    ebn0 = 10 ** (4.5 / 10)
    sigma = np.sqrt(1 / (2 * (ldpc.K / ldpc.N) * ebn0))
    msgs = [rng.bytes(ldpc.MESSAGE_BYTES) for _ in range(20)]
    bits = np.array([np.unpackbits(np.frombuffer(ldpc.encode(m), np.uint8)) for m in msgs]).astype(int)
    y = (1 - 2 * bits) + sigma * rng.standard_normal(bits.shape)
    assert np.mean((y < 0) != bits) > 0.008
    assert [d for d, _ in ldpc.decode(2 * y / sigma ** 2)] == msgs


def test_erased_bits_are_recovered():
    """10 % of the bits completely unknown (LLR 0, like a dropout), rest clean."""
    rng = np.random.default_rng(2)
    msg = rng.bytes(ldpc.MESSAGE_BYTES)
    x = np.unpackbits(np.frombuffer(ldpc.encode(msg), np.uint8))
    llr = np.where(x == 0, 4.0, -4.0)
    llr[rng.choice(ldpc.N, ldpc.N // 10, replace=False)] = 0.0
    assert ldpc.decode(llr)[0] == msg


@pytest.mark.parametrize("modem", ["fsk4", "narrow-qpsk", "narrow-16qam", "acoustic-bpsk"])
def test_pipeline_ldpc_roundtrip(modem):
    params = pipeline.ProtocolParams(modem=modem, fec="ldpc", rs_parity=0)
    payload = np.random.default_rng(3).bytes(2500)
    r = pipeline.receive(pipeline.transmit(payload, params=params))
    assert r.ok and r.payload == payload and r.fec == "ldpc"


def test_ldpc_works_where_rs_fails():
    """narrow-qpsk on the ideal channel at 7.2 dB average SNR (raw BER ~1.6 %):
    RS(255,223) loses every packet, LDPC gets the image through.

    Was 6.5 dB with the v2 header. The average-power SNR is taken over the whole
    transmission; the v3 header (constant-envelope FSK, 2.2 s per segment
    instead of 0.5 s) raises that average by ~0.7 dB, so the same noise level
    on the OFDM data now reads as 0.7 dB more "SNR"."""
    rng_rs, rng_ldpc = np.random.default_rng(4), np.random.default_rng(4)
    rs = pipeline.ProtocolParams(modem="narrow-qpsk", fec="rs")
    ld = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc", rs_parity=0)
    r_rs = measure.run_trial(channel.MODELS["ideal"], 7.2, 3000, rng_rs, rs)
    r_ld = measure.run_trial(channel.MODELS["ideal"], 7.2, 3000, rng_ldpc, ld)
    assert not r_rs.image_ok and r_ld.image_ok


def test_soft_bits_match_hard_decisions():
    rng = np.random.default_rng(5)
    for name in ("fsk4", "narrow-qpsk", "narrow-16qam"):
        m = get_modem(name)
        data = rng.bytes(1020)
        x = np.concatenate([np.zeros(3000), 0.5 * m.modulate_block(data), np.zeros(3000)])
        r = m.demodulate_block(channel.add_noise(x, 12, 48000, rng), 3000, len(data))
        assert np.array_equal((r.llr < 0).astype(np.uint8),
                              np.unpackbits(np.frombuffer(r.data, np.uint8)))
