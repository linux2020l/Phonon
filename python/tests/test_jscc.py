"""Neural picture modems' framing (phonon/jscc.py; DESIGN E27, DECISIONS F3): the sending
order, the signal, and a round trip through a simulated room in which the decoder's input
must carry the encoder's latent back in place. No network here: a fake latent in, the
decoder hook catches what a network would get."""
import numpy as np
import pytest

from phonon import channel, jscc, pipeline

# computed by running jscc.permutation (the Rust core checks the same: jscc.rs)
PERM_1000_HEAD = [861, 153, 111, 223, 775, 509, 24, 831]
PERM_5 = [3, 4, 2, 1, 0]


def test_permutation_vector():
    p = jscc.permutation(1000)
    assert sorted(p) == list(range(1000))
    assert list(p[:8]) == PERM_1000_HEAD
    assert list(jscc.permutation(5)) == PERM_5


def test_values_and_decoder_input_are_inverse():
    rng = np.random.default_rng(1)
    lat = rng.normal(size=(16, 3, 4)).astype(np.float32)
    v = jscc.values_from_latent(lat)
    assert abs(np.mean(np.abs(v) ** 2) - 1) < 1e-6
    d = jscc.decoder_input(v, np.full(len(v), 100.0), 16, 3, 4)
    scale = np.sqrt(np.mean(lat[:8] ** 2 + lat[8:] ** 2))
    assert np.allclose(d[:8], np.clip(lat[:8] / scale, -4, 4), atol=1e-6)
    assert np.allclose(d[8:16], np.clip(lat[8:] / scale, -4, 4), atol=1e-6)
    assert np.allclose(d[16:], 2.0)                                   # log10(100)


@pytest.mark.parametrize("modem", list(jscc.MODEMS))
def test_round_trip_through_a_room(modem, monkeypatch):
    w, h = 320, 240
    rng = np.random.default_rng(2)
    lat = rng.normal(size=(16, h // 16, w // 16)).astype(np.float32)
    v = jscc.values_from_latent(lat)
    x, layout = jscc.transmit(v, w, h, modem)
    assert abs(len(x) / 48000 - jscc.airtime(modem, w, h)) < 0.05
    seen = {}

    def decoder(m, inp):
        seen["m"], seen["inp"] = m, inp
        return np.full((3, h, w), 0.5, np.float32)

    monkeypatch.setattr(jscc, "DECODER", decoder)
    y = channel.simulate(channel.clock_offset(x, 30.0), channel.MODELS["ideal"], 48000, snr_db=35,
                         rng=np.random.default_rng(3))
    r = pipeline.receive(y)
    assert r.ok and r.layout.width == w and r.layout.height == h and r.modem == modem
    assert seen["m"] == modem
    want = jscc.decoder_input(v, np.full(len(v), 1e4), 16, h // 16, w // 16)
    got = seen["inp"]
    err = np.sqrt(np.mean((got[:16] - want[:16]) ** 2))
    assert err < 0.2, err                       # 35 dB in 3 kHz (~0.1 measured: per-carrier SNR + the PAPR clip)
    assert np.median(got[16:]) > 1.0            # and the receiver says they are reliable


def test_a_line_scan_receiver_rejects_a_wrong_keep():
    """A neural header whose meta frame says a line scan (keep > 0) is garbage: lost."""
    from phonon import analog
    m = analog.get_modem("air-jscc-c16-ml")
    from phonon.image_codec import Layout
    meta = analog.Meta(False, 10, 5, (0,) * 18)
    assert analog._expected_symbols(m, Layout(1, 320, 240, 1, 1), meta, "air-jscc-c16-ml") == -1
