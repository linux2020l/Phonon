"""Analog picture modems (imgsound.analog, experimental): the picture degrades
gracefully with noise instead of failing, the receiver needs no settings, and
it works through the batch and the streaming receiver."""

from pathlib import Path

import numpy as np
import pytest

import dataclasses

from imgsound import analog, channel, header, image_codec, pipeline, stream

FS = 48000
CARD = Path(__file__).parents[2] / "samples" / "test_card.png"
REF = image_codec._load(CARD, (320, 240))


def _psnr(r, grey=False):
    ref = REF.convert("L").convert("RGB") if grey else REF
    return image_codec.psnr(ref, image_codec.decode_image(r.objects[0]))


def test_meta_fits_one_header_sized_frame():
    m = analog.Meta(False, 1234, 17, tuple(range(100, 118)))
    assert len(m.pack()) <= header.PAYLOAD_SIZE - 2
    assert analog.Meta.unpack(m.pack()) == m


def test_row_groups_round_trip():
    """Picture -> row groups (luma sum / difference, chroma) -> picture: only the
    4:2:0 chroma and the rounding differ; odd sizes too."""
    for size in ((320, 240), (101, 77)):
        img = REF.resize(size)
        back = analog._picture(analog._groups(img, False), *size, False)
        assert back.size == size and image_codec.psnr(img, back) > 25   # 4:2:0 on sharp colour edges
        g = analog._picture(analog._groups(img, True), *size, True)
        assert image_codec.psnr(img.convert("L").convert("RGB"), g) > 45


@pytest.mark.parametrize("modem", analog.ANALOG_MODEMS)
def test_quality_falls_gracefully_with_noise(modem):
    """No noise: the picture equals the transmitter's preview. With noise it gets
    worse step by step, but there is always a picture (no cliff), also with a
    clock error (the receiver searches it with the training symbols)."""
    p = pipeline.ProtocolParams(modem=modem)
    sig, layout, preview = analog.transmit(CARD, (320, 240), False, 50, p)
    clean = pipeline.receive(np.concatenate([np.zeros(FS // 2), sig]))
    assert clean.ok and clean.modem == modem and clean.layout == layout
    assert image_codec.psnr(preview, image_codec.decode_image(clean.objects[0])) > 28   # PAPR clipping
    got = []
    # SNR relative to the BODY (the picture): the whole signal's mean power also counts
    # the header and meta frame, whose share changed with header v8 (0.8 s each). Body
    # SNR 31 / 16 / 6 dB = what 35 / 20 / 10 dB of the whole signal were before v8.
    body = sig[-int(1.5 * FS):-int(0.3 * FS)]
    shift_db = 10 * np.log10(channel.active_power(sig) / channel.active_power(body))
    for snr in (31, 16, 6):
        y = channel.add_noise(np.concatenate([np.zeros(FS // 2), sig]), snr + shift_db, FS,
                              np.random.default_rng(1))
        r = pipeline.receive(channel.clock_offset(y, 30))
        assert r.ok and r.analog_snr_db is not None
        got.append(_psnr(r))
    assert got[0] > got[1] > got[2] > 10
    assert got[0] > 20


def test_more_detail_costs_airtime_and_gives_a_sharper_picture():
    p = pipeline.ProtocolParams(modem="air-scan-analog")
    s1, _, p1 = analog.transmit(CARD, (320, 240), True, 20, p)
    s2, _, p2 = analog.transmit(CARD, (320, 240), True, 80, p)
    assert len(s2) > len(s1)
    grey = REF.convert("L").convert("RGB")
    assert image_codec.psnr(grey, p2) > image_codec.psnr(grey, p1) + 2


def test_streaming_receiver_decodes_analog():
    p = pipeline.ProtocolParams(modem="air-scan-analog")
    sig, _, _ = analog.transmit(CARD, (320, 240), True, 30, p)
    x = channel.add_noise(np.concatenate([np.zeros(FS), sig, np.zeros(FS)]), 30, FS,
                          np.random.default_rng(2))
    events = []
    rx = stream.StreamReceiver(events=lambda kind, **d: events.append(kind))
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert len(rx.results) == 1 and rx.results[0].ok and rx.results[0].modem == "air-scan-analog"
    assert _psnr(rx.results[0], grey=True) > 18
    assert "object" in events and events[-1] == "done"


def test_cut_off_analog_body_gives_no_result_but_no_crash():
    p = pipeline.ProtocolParams(modem="air-scan-analog")
    sig, _, _ = analog.transmit(CARD, (320, 240), True, 30, p)
    rx = stream.StreamReceiver()
    x = np.concatenate([np.zeros(FS), sig[: len(sig) // 2]])
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert rx.results == [None]


def test_a_lost_band_costs_lines_not_the_picture():
    """The reason for the line scan (E15): a path that passes only up to 7 kHz
    (a third of the carriers) still gives a picture; the lost channels' rows are
    filled from their neighbours. The DCT analog gave ~11 dB PSNR (porridge)."""
    p = pipeline.ProtocolParams(modem="air-scan-analog")
    sig, _, _ = analog.transmit(CARD, (320, 240), False, 100, p)
    model = dataclasses.replace(channel.MODELS["ideal"], band_hz=(100.0, 7000.0), filter_order=8,
                                clock_ppm=30)
    y = channel.simulate(np.concatenate([np.zeros(FS // 2), sig]), model, FS, 30,
                         np.random.default_rng(3))
    r = pipeline.receive(y)
    assert r.ok and _psnr(r) > 17


def test_picture_grows_in_several_places_while_it_arrives():
    """Live display: the streaming receiver shows the analog picture as it
    arrives ("analog_progress"), in FRONTS strips at once (rows not received yet
    are grey), and the last progress picture is not the final one."""
    import io
    from PIL import Image
    p = pipeline.ProtocolParams(modem="air-scan-analog")
    sig, _, _ = analog.transmit(CARD, (640, 480), True, 100, p)
    x = channel.add_noise(np.concatenate([np.zeros(FS // 2), sig, np.zeros(FS // 2)]), 35, FS,
                          np.random.default_rng(4))
    frames = []
    rx = stream.StreamReceiver(events=lambda kind, **d: frames.append((kind, d.get("data"))))
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    progress = [np.asarray(Image.open(io.BytesIO(d)).convert("L"), float)
                for k, d in frames if k == "analog_progress"]
    assert len(progress) >= 3 and rx.results[0].ok
    first = progress[0]
    grey_rows = np.all(np.abs(first - 128) < 2, axis=1)
    assert 0.2 < grey_rows.mean() < 0.95                 # partly there, partly not yet
    # received rows lie in every strip (several fronts), not only at the top
    h = len(first)
    strips = [~grey_rows[f * h // analog.FRONTS:(f + 1) * h // analog.FRONTS] for f in range(analog.FRONTS)]
    assert all(s.any() for s in strips)
