"""Tests for the OFDM modem and for clock-drift tracking (both modems)."""

import dataclasses

import numpy as np
import pytest

from imgsound import channel, measure, pipeline
from imgsound.modem import MODEMS, get_modem

FS = 48000
OFDM = [m for m in MODEMS if m != "fsk4"]


@pytest.mark.parametrize("name", OFDM)
def test_block_roundtrip_with_timing_error(name):
    """Clean signal, block start misjudged within the profile's tolerance
    (-backoff ... +(prefix - backoff)): bit-exact, and the timing error is
    measured to within a sample."""
    m = get_modem(name)
    p = m.profile
    data = np.random.default_rng(0).bytes(1020)
    sig = np.concatenate([np.zeros(3000), m.modulate_block(data), np.zeros(3000)])
    for shift in (0, 40, -(p.backoff - 10), min(150, p.cp - p.backoff - 10)):
        r = m.demodulate_block(sig, 3000 - shift, len(data))
        assert r.data == data
        assert r.timing_offset == pytest.approx(shift, abs=1.0)


@pytest.mark.parametrize("name, snr_db", [("narrow-bpsk", 0), ("narrow-qpsk", 4), ("narrow-16qam", 12)])
def test_ber_within_1_5_db_of_theory(name, snr_db):
    """Implementation loss (pilot-based channel estimation) must stay small:
    the measured BER must be no worse than theory at 1.5 dB lower SNR.
    PAPR reduction is off here: its clipping noise is a separate, deliberate cost."""
    from imgsound.modem_ofdm import PROFILES, OfdmModem
    profile, _, modulation = name.partition("-")
    m = OfdmModem(PROFILES[profile], modulation, papr_db=None)
    rng = np.random.default_rng(1)
    data = rng.bytes(4080)
    x = np.concatenate([np.zeros(5000), 0.5 * m.modulate_block(data), np.zeros(5000)])
    y = channel.add_noise(x, snr_db, FS, rng)
    r = m.demodulate_block(y, 5000, len(data))
    ber = measure.count_bit_errors(data, r.data) / (len(data) * 8)
    assert m.theory_ber(snr_db) < ber < m.theory_ber(snr_db - 1.5)


@pytest.mark.parametrize("name", OFDM)
def test_pipeline_loopback(name):
    params = pipeline.ProtocolParams(modem=name)
    payload = np.random.default_rng(2).bytes(3000)
    r = pipeline.receive(pipeline.transmit(payload, params=params), params)
    assert r.ok and r.payload == payload


@pytest.mark.parametrize("model_name, snr", [("ssb", 15), ("acoustic", 20), ("fm", 15)])
def test_qpsk_through_channels(model_name, snr):
    """Frequency offset (ssb), echoes (acoustic), emphasis + limiter (fm)."""
    params = pipeline.ProtocolParams(modem="narrow-qpsk")
    r = measure.run_trial(channel.MODELS[model_name], snr, 3000, np.random.default_rng(3), params)
    assert r.image_ok


@pytest.mark.parametrize("modem", ["fsk4", "narrow-qpsk"])
@pytest.mark.parametrize("ppm", [-80, 50])
def test_clock_drift_is_tracked(modem, ppm):
    """Sound cards of two devices differ by tens of ppm. Before M5 the receiver
    lost the image already at 25 ppm. Now 4000-byte images must survive 50-80 ppm."""
    params = pipeline.ProtocolParams(modem=modem)
    model = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=ppm)
    r = measure.run_trial(model, 15.0, 4000, np.random.default_rng(4), params)
    assert r.image_ok


@pytest.mark.parametrize("name", OFDM)
def test_papr_reduction(name):
    """Default OFDM modems keep their peak-to-average ratio near the target,
    and the clipping noise must not break a clean round trip."""
    from imgsound.modem_ofdm import DEFAULT_PAPR_DB
    m = get_modem(name)
    data = np.random.default_rng(6).bytes(4080)
    x = m.modulate_block(data)
    papr_db = 20 * np.log10(np.max(np.abs(x)) / np.sqrt(np.mean(x ** 2)))
    assert papr_db < DEFAULT_PAPR_DB[m.modulation] + 1.0
    assert m.demodulate_block(np.concatenate([np.zeros(100), x]), 100, len(data)).data == data


def test_ofdm_is_much_faster():
    """The point of M5: airtime for the same image."""
    fsk = pipeline.ProtocolParams(modem="fsk4").airtime_s(4000)
    qpsk = pipeline.ProtocolParams(modem="narrow-qpsk").airtime_s(4000)
    qam16 = pipeline.ProtocolParams(modem="narrow-16qam").airtime_s(4000)
    assert qpsk < fsk / 4 and qam16 < fsk / 8
