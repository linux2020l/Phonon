"""measure.py on the Rust core (DECISIONS I4 step 2): the numbers sweep.py plots."""

import numpy as np
import pytest

pytest.importorskip("phonon_core")

from phonon import channel, measure  # noqa: E402


@pytest.mark.parametrize("cfg", [
    measure.Config("fsk4", "rs", 32, 4, 0.2, True),
    measure.Config("narrow-qpsk", "ldpc", 0, 4, 0.2, False),
])
def test_clean_channel_no_errors(cfg):
    """No noise: the payload arrives with every codeword decoded. An OFDM modem's PAPR
    clipping noise may flip a rare raw bit even here (TX-10, DECISIONS B7), so its raw BER is
    only bounded; FSK has no clipping and stays exact."""
    r = measure.run_trial(channel.MODELS["ideal"], None, 3000, np.random.default_rng(1), cfg)
    assert r.image_ok and r.n_bits > 0
    if cfg.modem == "fsk4":
        assert r.bit_errors == 0
    else:
        assert r.bit_errors / r.n_bits < 1e-4, (r.bit_errors, r.n_bits)
    assert r.codewords_failed == 0 and r.codewords_total > 0


def test_fsk4_ber_matches_theory():
    """Ideal channel at 0 dB: the raw BER of the core's 4-FSK is the theory's
    (CLAUDE.md: if not, the measurement is wrong, not the theory)."""
    cfg = measure.Config("fsk4", "rs", 32, 4, 0.2, True)
    r = measure.run_trial(channel.MODELS["ideal"], 0.0, 8000, np.random.default_rng(2), cfg)
    assert r.n_bits > 50_000
    assert r.bit_errors / r.n_bits == pytest.approx(float(measure.theory_ber(0.0, "fsk4")), rel=0.25)


def test_failed_trial_still_has_raw_ber():
    """Far below what LDPC rate 7/8 needs: no image, but the blocks were demodulated,
    so the BER is a measurement (not the 0.5 of 'nothing heard')."""
    cfg = measure.Config("narrow-qpsk", "ldpc", 0, 4, 0.2, False)
    r = measure.run_trial(channel.MODELS["ideal"], 2.0, 3000, np.random.default_rng(3), cfg)
    assert not r.image_ok
    assert r.codewords_failed == r.codewords_total > 0
    assert 0.01 < r.bit_errors / r.n_bits < 0.4


def test_info_and_params_like():
    """info() comes from the core; ProtocolParams-like settings give the same Config."""
    info = measure.Config("narrow-qpsk", "ldpc", 0, 4, 0.2, False).info(4000)
    assert info["label"].startswith("narrow-qpsk, LDPC(")
    assert info["fec"] == "ldpc" and info["depth"] == 4 and info["repair"] == 0.2
    assert 10 < info["airtime_s"] < 60 and info["bit_rate"] > 1000

    class Params:   # the fields of pipeline.ProtocolParams that Config.of reads
        modem, fec, rs_parity, interleave_depth, repair_fraction, use_erasures = "fsk4", "rs", 32, 4, 0.2, True
    assert measure.Config.of(Params()) == measure.Config("fsk4", "rs", 32, 4, 0.2, True)


@pytest.mark.parametrize("name, snr_db", [("narrow-bpsk", 0), ("narrow-qpsk", 4), ("narrow-16qam", 12)])
def test_ofdm_ber_within_1_5_db_of_theory(name, snr_db):
    """The core's OFDM block on the ideal channel: implementation loss (pilot-based
    channel estimation) must stay small, the measured BER no worse than theory at 1.5 dB
    lower SNR (CLAUDE.md: if not, the measurement is wrong, not the theory). PAPR
    reduction off: its clipping noise is a separate, deliberate cost."""
    import phonon_core as core
    rng = np.random.default_rng(1)
    data = rng.bytes(4080)
    x = np.concatenate([np.zeros(5000), 0.5 * np.asarray(core.ofdm_modulate_block(name, data, False)), np.zeros(5000)])
    y = channel.add_noise(x, snr_db, measure.SAMPLE_RATE, rng)
    got = core.ofdm_demodulate_block(name, y.tolist(), 5000, len(data))
    ber = measure.count_bit_errors(data, got) / (len(data) * 8)
    assert measure.theory_ber(snr_db, name) < ber < measure.theory_ber(snr_db - 1.5, name)
