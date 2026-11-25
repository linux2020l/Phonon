"""Analog picture modems (imgsound.analog, experimental): the picture degrades
gracefully with noise instead of failing, the receiver needs no settings, and
it works through the batch and the streaming receiver."""

from pathlib import Path

import numpy as np
import pytest

from imgsound import analog, channel, image_codec, pipeline, stream

FS = 48000
CARD = Path(__file__).parents[2] / "samples" / "test_card.png"
REF = image_codec._load(CARD, (320, 240))


def _psnr(r, grey=False):
    ref = REF.convert("L").convert("RGB") if grey else REF
    return image_codec.psnr(ref, image_codec.decode_image(r.objects[0]))


def test_meta_packs_into_two_frames():
    m = analog.Meta(False, 1234, (10, 128, 250), ((200, 40, 50), (100, 3, 4), (90, 0, 255)),
                    tuple(range(-8, 8)) * 2)
    b = m.pack()
    assert len(b) == 2 * analog.META_SIZE
    assert analog.Meta.unpack(b) == m
    g = analog.Meta(True, 7, (99, 128, 128), ((1, 2, 3),))
    assert analog.Meta.unpack(g.pack()).params == ((1, 2, 3),) and analog.Meta.unpack(g.pack()).grey


@pytest.mark.parametrize("modem", analog.ANALOG_MODEMS)
def test_quality_falls_gracefully_with_noise(modem):
    """No noise: the picture equals the transmitter's preview. With noise it gets
    worse step by step, but there is always a picture (no cliff), also with a
    clock error (the receiver searches it with the training symbols)."""
    p = pipeline.ProtocolParams(modem=modem)
    sig, layout, preview = analog.transmit(CARD, (320, 240), False, 50, p)
    clean = pipeline.receive(np.concatenate([np.zeros(FS // 2), sig]))
    assert clean.ok and clean.modem == modem and clean.layout == layout
    assert image_codec.psnr(preview, image_codec.decode_image(clean.objects[0])) > 40
    got = []
    for snr in (35, 20, 10):
        y = channel.add_noise(np.concatenate([np.zeros(FS // 2), sig]), snr, FS, np.random.default_rng(1))
        r = pipeline.receive(channel.clock_offset(y, 30))
        assert r.ok and r.analog_snr_db is not None
        got.append(_psnr(r))
    assert got[0] > got[1] > got[2] > 10
    assert got[0] > 20


def test_more_detail_costs_airtime_and_gives_a_sharper_picture():
    p = pipeline.ProtocolParams(modem="air-analog")
    s1, _, p1 = analog.transmit(CARD, (320, 240), True, 20, p)
    s2, _, p2 = analog.transmit(CARD, (320, 240), True, 80, p)
    assert len(s2) > len(s1)
    grey = REF.convert("L").convert("RGB")
    assert image_codec.psnr(grey, p2) > image_codec.psnr(grey, p1) + 2


def test_streaming_receiver_decodes_analog():
    p = pipeline.ProtocolParams(modem="air-analog")
    sig, _, _ = analog.transmit(CARD, (320, 240), True, 30, p)
    x = channel.add_noise(np.concatenate([np.zeros(FS), sig, np.zeros(FS)]), 30, FS,
                          np.random.default_rng(2))
    events = []
    rx = stream.StreamReceiver(events=lambda kind, **d: events.append(kind))
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert len(rx.results) == 1 and rx.results[0].ok and rx.results[0].modem == "air-analog"
    assert _psnr(rx.results[0], grey=True) > 18
    assert "object" in events and events[-1] == "done"


def test_cut_off_analog_body_gives_no_result_but_no_crash():
    p = pipeline.ProtocolParams(modem="air-analog")
    sig, _, _ = analog.transmit(CARD, (320, 240), True, 30, p)
    rx = stream.StreamReceiver()
    x = np.concatenate([np.zeros(FS), sig[: len(sig) // 2]])
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert rx.results == [None]
