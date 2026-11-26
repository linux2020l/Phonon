"""Custom band (header v5): "narrow-qpsk@1000-2000" = narrow-qpsk on the carriers inside 1000-2000 Hz."""

import dataclasses

import numpy as np
import pytest
from PIL import Image

from imgsound import channel, fec, header, image_codec, modem, pipeline, stream
from imgsound.image_codec import Layout

FS = 48000


def test_split_and_join():
    assert modem.split_band("narrow-qpsk@1000-2000") == ("narrow-qpsk", (1000, 2000))
    assert modem.split_band("air-16qam") == ("air-16qam", None)
    assert modem.with_band("narrow-qpsk", (1000, 2000)) == "narrow-qpsk@1000-2000"
    assert modem.with_band("fsk4", None) == "fsk4"
    for bad in ("narrow-qpsk@1000", "narrow-qpsk@a-b", "narrow-qpsk@1000-"):
        with pytest.raises(ValueError):
            modem.split_band(bad)


@pytest.mark.parametrize("band, ok", [((1000, 2000), True), ((300, 20000), True),
                                      ((400, 2600), True), ((1050, 2000), False),
                                      ((1100, 2600), False), ((300, 1900), False),
                                      ((1000, 1400), False), ((300, 20100), False),
                                      ((2000, 1000), False)])
def test_band_rules(band, ok):
    assert (modem.band_problem(band) == "") == ok


def test_modem_in_a_custom_band():
    m = modem.get_modem("narrow-qpsk@1000-2000")
    f = m.carriers * m.profile.spacing_hz
    assert m.name == "narrow-qpsk@1000-2000"
    assert f.min() >= 1000 and f.max() <= 2000
    assert m.profile.spacing_hz == modem.get_modem("narrow-qpsk").profile.spacing_hz
    # the bit rate follows the number of carriers
    full = modem.get_modem("narrow-qpsk")
    assert m.bit_rate / full.bit_rate == pytest.approx(len(m.carriers) / len(full.carriers), rel=0.05)
    assert modem.get_modem("narrow-qpsk@1000-2000") is m             # cached


@pytest.mark.parametrize("name", ["fsk4@1000-2000", "air-scan-analog@1000-2000",
                                  "narrow-qpsk@1100-2000", "nope-qpsk@1000-2000"])
def test_modems_that_take_no_such_band(name):
    with pytest.raises(ValueError):
        modem.get_modem(name)


def test_header_carries_the_band():
    lay = Layout(1, 320, 240, 1, 1)
    for name in ("narrow-qpsk@1000-2000", "air-16qam@300-12000", "narrow-qpsk", "fsk4"):
        h = header.Header(name, "ldpc12", 0, 4, 3, 7, 0xBEEF, lay)
        coded = header.encode(h)
        assert len(coded) == header.CODED_SIZE == 40
        assert header.decode(coded) == h


def _raw_header(modem_id, lo, hi, version=header.VERSION):
    fields = header._FIELDS.pack(version, modem_id, 3, 0, 4, 3, 0, 1, 1, 320, 240, 0x11, lo, hi, 0, 0, 0)
    return fec.encode_short(fields + header._CRC.pack(header._crc16(fields)), header.HEADER_PARITY)


def test_header_rejects_a_band_it_cannot_use():
    qpsk, fsk = header.MODEM_IDS.index("narrow-qpsk"), header.MODEM_IDS.index("fsk4")
    assert header.decode(_raw_header(qpsk, 10, 20)).modem == "narrow-qpsk@1000-2000"
    assert header.decode(_raw_header(qpsk, 11, 20)) is None      # misses the sync band
    assert header.decode(_raw_header(fsk, 10, 20)) is None       # fsk4 has fixed tones
    assert header.decode(_raw_header(qpsk, 10, 20, version=5)) is None


def test_retired_modem_ids_are_rejected():
    """acoustic-* (4-6), wide-* (7-9) and wide-64qam (16) were removed: their ids
    stay taken (never reused) and a header naming one is garbage."""
    retired = [i for i, name in enumerate(header.MODEM_IDS) if name is None]
    assert retired == [4, 5, 6, 7, 8, 9, 16, 18, 19]   # 18-19: the DCT analog (E15)
    assert header.MODEM_IDS.index("air-16qam") == 15                # nothing moved
    for i in retired:
        assert header.decode(_raw_header(i, 0, 0)) is None
    for gone in ("acoustic-qpsk", "wide-16qam", "wide-64qam"):
        with pytest.raises(ValueError):
            modem.get_modem(gone)


def test_header_kind_and_fallback_with_a_band():
    # narrower than the fast header's 400-2600 Hz: the robust header
    assert not pipeline.uses_fast_header("narrow-16qam@1000-2000")
    assert pipeline.uses_fast_header("narrow-16qam@400-2600")
    assert pipeline.uses_fast_header("air-qpsk@300-20000")
    assert pipeline.default_fec("narrow-16qam@1000-2000") == "ldpc23"
    assert pipeline.default_repair("air-qpsk@300-12000") == 0.2
    p = pipeline.params_from_spec("narrow-qpsk@1000-2000/ldpc23")
    assert (p.modem, p.fec) == ("narrow-qpsk@1000-2000", "ldpc23")


def _band_channel(lo, hi):
    """An SSB-like radio whose filter passes only lo..hi Hz."""
    return dataclasses.replace(channel.MODELS["ssb"], name=f"ssb{lo}-{hi}", band_hz=(lo, hi),
                               clock_ppm=30)


@pytest.mark.parametrize("name", ["narrow-qpsk@1000-2000", "narrow-16qam@1000-2000"])
def test_through_a_1000_2000_hz_radio(name):
    """The preamble loses its 775 Hz tone in such a filter; it must still be
    found, the robust header read and the data decoded. The receiver learns
    the band from the header (no settings)."""
    payload = np.random.default_rng(3).bytes(2500)
    tx = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem=name))
    rx = channel.simulate(tx, _band_channel(1000, 2000), FS, 20, np.random.default_rng(4))
    r = pipeline.receive(rx)
    assert r.ok and r.payload == payload and r.modem == name


def test_hybrid_preview_keeps_the_band():
    rng = np.random.default_rng(0)
    img = Image.fromarray(rng.integers(0, 255, (120, 160, 3), dtype=np.uint8))
    layout, objects = image_codec.encode_layers(img, "hybrid", (160, 120), 30, (1, 1))
    parts = pipeline._parts(objects, layout, pipeline.ProtocolParams(modem="narrow-16qam@1000-2000"))
    assert [p.modem for p, _, _ in parts] == ["narrow-qpsk@1000-2000", "narrow-16qam@1000-2000"]
    parts = pipeline._parts(objects, layout, pipeline.ProtocolParams(modem="narrow-bpsk@1000-2000"))
    assert [p.modem for p, _, _ in parts] == ["fsk4", "narrow-bpsk@1000-2000"]


def test_stream_receiver_with_a_band():
    rng = np.random.default_rng(5)
    img = Image.fromarray(rng.integers(0, 255, (120, 160, 3), dtype=np.uint8))
    layout, objects = image_codec.encode_layers(img, "whole", (160, 120), 30, None)
    tx = pipeline.transmit_objects(objects, layout,
                                   params=pipeline.ProtocolParams(modem="air-qpsk@1000-8000"))
    x = channel.add_noise(np.concatenate([np.zeros(FS), tx, np.zeros(FS)]), 25, FS, rng)
    events = []
    rx = stream.StreamReceiver(events=lambda kind, **d: events.append((kind, d)))
    for i in range(0, len(x), 9600):
        rx.feed(x[i: i + 9600])
    rx.flush()
    done = [d for k, d in events if k == "done"]
    assert len(done) == 1 and done[0]["result"].ok
    assert done[0]["result"].objects == dict(enumerate(objects))
