"""LDPC codes (2040 bits; rates 7/8, 2/3, 1/2) with soft-decision decoding."""

import zlib

import numpy as np
import pytest

from imgsound import channel, ldpc, measure, pipeline
from imgsound.modem import get_modem


@pytest.mark.parametrize("name", list(ldpc.CODES))
def test_code_structure(name):
    k = ldpc.CODES[name]
    chk, var = ldpc.parity_check_edges(k)
    assert len(chk) == ldpc.N * ldpc.COL_WEIGHT
    assert np.bincount(var).tolist() == [3] * ldpc.N               # column weight 3
    deg = np.bincount(chk)
    assert deg.max() - deg.min() <= 1                               # balanced rows
    assert len(ldpc._encoder(k)[1]) == k                            # full rank: k free bits
    # No 4-cycles: no two bits share two checks.
    seen = {}
    for c in range(ldpc.N - k):
        vs = var[chk == c]
        for i in range(len(vs)):
            for j in range(i + 1, len(vs)):
                seen[(vs[i], vs[j])] = seen.get((vs[i], vs[j]), 0) + 1
    assert max(seen.values()) == 1


# CRC-32 of the (check, variable) edge list of every code, big-endian uint16 pairs.
CODE_CRC = {"ldpc": 910532646, "ldpc23": 3336934336, "ldpc12": 2569699003}


@pytest.mark.parametrize("name", list(ldpc.CODES))
def test_code_checksum(name):
    """Locks H against accidental changes: a port must build exactly these matrices.
    The values were computed by running this library's construction (a regression
    lock, NOT an independent check like the fountain test vector; a port written
    from the docstring would be that independent check). The rate-7/8 value is the
    one from before the lower rates were added: that code did not change."""
    chk, var = ldpc.parity_check_edges(ldpc.CODES[name])
    edges = np.stack([chk, var], axis=1).astype(">u2").tobytes()
    assert zlib.crc32(edges) == CODE_CRC[name]


@pytest.mark.parametrize("name", list(ldpc.CODES))
def test_encode_gives_valid_codewords(name):
    k = ldpc.CODES[name]
    chk, var = ldpc.parity_check_edges(k)
    rng = np.random.default_rng(0)
    for _ in range(5):
        msg = rng.bytes(ldpc.message_bytes(k))
        x = np.unpackbits(np.frombuffer(ldpc.encode(msg, k), np.uint8))
        assert not (np.bincount(chk, weights=x[var], minlength=ldpc.N - k) % 2).any()
        assert ldpc.decode(np.where(x == 0, 1.0, -1.0), k)[0] == msg


@pytest.mark.parametrize("name, ebn0_db", [("ldpc23", 2.7), ("ldpc12", 2.2)])
def test_low_rates_on_awgn(name, ebn0_db):
    """BPSK on AWGN, 30 codewords: rate 2/3 decodes all at Eb/N0 2.7 dB, rate 1/2
    at 2.2 dB (measured: all decode from 2.5 / 2.0 dB; rate 7/8 needs 4.0 dB).
    Per channel symbol that is 4.4 dB less SNR for rate 1/2 than for 7/8."""
    k = ldpc.CODES[name]
    rng = np.random.default_rng(7)
    sigma = np.sqrt(1 / (2 * (k / ldpc.N) * 10 ** (ebn0_db / 10)))
    msgs = [rng.bytes(ldpc.message_bytes(k)) for _ in range(30)]
    bits = np.array([np.unpackbits(np.frombuffer(ldpc.encode(m, k), np.uint8))
                     for m in msgs]).astype(int)
    y = (1 - 2 * bits) + sigma * rng.standard_normal(bits.shape)
    assert [d for d, _ in ldpc.decode(2 * y / sigma ** 2, k)] == msgs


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


@pytest.mark.parametrize("modem, code", [("fsk4", "ldpc"), ("narrow-qpsk", "ldpc"),
                                         ("narrow-16qam", "ldpc"), ("acoustic-bpsk", "ldpc"),
                                         ("narrow-qpsk", "ldpc12"), ("acoustic-qpsk", "ldpc23")])
def test_pipeline_ldpc_roundtrip(modem, code):
    params = pipeline.ProtocolParams(modem=modem, fec=code, rs_parity=0)
    payload = np.random.default_rng(3).bytes(2500)
    r = pipeline.receive(pipeline.transmit(payload, params=params))
    assert r.ok and r.payload == payload and r.fec == code


def test_rate_half_works_where_rate_seven_eighths_fails():
    """narrow-qpsk on the fm model at 10 dB peak SNR, 30 ppm (raw BER ~8 %): the
    rate-7/8 code loses every packet, rate 1/2 gets the picture through."""
    import dataclasses
    model = dataclasses.replace(channel.MODELS["fm"], clock_ppm=30)
    r78 = measure.run_trial(model, 10, 3000, np.random.default_rng(8),
                            pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc"), "peak")
    r12 = measure.run_trial(model, 10, 3000, np.random.default_rng(8),
                            pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc12"), "peak")
    assert not r78.image_ok and r12.image_ok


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
