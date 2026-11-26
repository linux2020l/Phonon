"""M7: image modes (whole / tiles / hybrid), composition of partial receptions."""

import numpy as np
import pytest
from PIL import Image

from imgsound import channel, image_codec, pipeline
from imgsound.image_codec import LAYOUT_IMAGE, LAYOUT_PREVIEW, Layout


def make_picture(w=320, h=240) -> Image.Image:
    x = np.linspace(0, 255, w)[None, :]
    y = np.linspace(0, 255, h)[:, None]
    rgb = np.stack([x + 0 * y, y + 0 * x, 255 - (x + y) / 2], axis=-1).astype(np.uint8)
    return Image.fromarray(rgb)


PIC = make_picture()


def test_tile_boxes_cover_the_picture_exactly():
    lay = Layout(LAYOUT_IMAGE, 321, 239, 3, 2)
    boxes = lay.tile_boxes()
    assert len(boxes) == 6
    assert sum((r - l) * (b - t) for l, t, r, b in boxes) == 321 * 239
    assert boxes[0][:2] == (0, 0) and boxes[-1][2:] == (321, 239)


@pytest.mark.parametrize("mode, n_objects", [("whole", 1), ("tiles", 4), ("hybrid", 2)])
def test_encode_and_compose_complete(mode, n_objects):
    layout, objs = image_codec.encode_layers(PIC, mode)
    assert len(objs) == layout.n_objects == n_objects
    pic = image_codec.compose(layout, dict(enumerate(objs)))
    assert pic.complete and pic.coverage == 1.0
    assert image_codec.psnr(PIC, pic.image) > 30


def test_hybrid_without_picture_shows_the_preview():
    layout, objs = image_codec.encode_layers(PIC, "hybrid")
    pic = image_codec.compose(layout, {0: objs[0], 1: None})
    assert pic is not None and pic.has_preview and pic.coverage == 0 and not pic.complete
    assert pic.image.size == PIC.size
    assert image_codec.psnr(PIC, pic.image) > 20      # blurry, but clearly the picture


def test_tiles_with_one_missing():
    layout, objs = image_codec.encode_layers(PIC, "tiles", grid=(2, 2))
    received = dict(enumerate(objs))
    received[3] = None
    pic = image_codec.compose(layout, received)
    assert pic.coverage == pytest.approx(0.75, abs=0.01) and not pic.complete


def test_nothing_usable():
    layout, _ = image_codec.encode_layers(PIC, "tiles")
    assert image_codec.compose(layout, {}) is None


@pytest.mark.parametrize("mode", ["whole", "tiles", "hybrid"])
def test_pipeline_roundtrip_and_layout_in_header(mode):
    params = pipeline.ProtocolParams(modem="narrow-qpsk")
    layout, objs = image_codec.encode_layers(PIC, mode)
    r = pipeline.receive(pipeline.transmit_objects(objs, layout, params=params))
    assert r.layout == layout
    assert r.ok and [r.objects[i] for i in range(len(objs))] == objs


def test_preview_survives_what_the_picture_does_not():
    """The receiver hears only the first 55 % of a hybrid transmission: too few
    packets for the picture, but the (spread, strongly protected) preview is there."""
    params = pipeline.ProtocolParams(modem="narrow-qpsk")
    layout, objs = image_codec.encode_layers(PIC, "hybrid")
    tx = pipeline.transmit_objects(objs, layout, params=params)
    rx = channel.add_noise(tx[: int(0.55 * len(tx))], 15, 48000, np.random.default_rng(1))
    r = pipeline.receive(rx)
    assert r.objects[0] == objs[0] and r.objects[1] is None
    pic = image_codec.compose(r.layout, r.objects)
    assert pic.has_preview and not pic.complete


def test_portrait_pictures_use_a_turned_size_limit():
    """A phone screenshot (portrait) gets the 320x240 limit turned to 240x320."""
    from PIL import Image
    from imgsound import image_codec
    shot = Image.new("RGB", (1080, 2400), (40, 120, 200))
    layout, _ = image_codec.encode_layers(shot, "whole", (320, 240))
    assert (layout.width, layout.height) == (144, 320) == image_codec.sent_size((1080, 2400), (320, 240))
    land = Image.new("RGB", (1920, 1080))
    layout, _ = image_codec.encode_layers(land, "whole", (320, 240))
    assert (layout.width, layout.height) == (320, 180)
    small = Image.new("RGB", (100, 50))                  # never enlarged
    assert image_codec.sent_size(small.size, (320, 240)) == (100, 50)


@pytest.mark.parametrize("mode", ["whole", "hybrid"])
def test_grey_is_smaller_and_decodes_grey(mode):
    """Grey (E5): fewer bytes than colour, decodes as an RGB picture with R = G = B
    (the receiver needs no setting), and keeps the luma of the original."""
    _, colour = image_codec.encode_layers(PIC, mode)
    layout, grey = image_codec.encode_layers(PIC, mode, grey=True)
    assert sum(map(len, grey)) < sum(map(len, colour))
    pic = image_codec.compose(layout, dict(enumerate(grey)))
    rgb = np.asarray(pic.image).astype(int)
    assert np.abs(rgb[..., 0] - rgb[..., 1]).max() <= 2 and np.abs(rgb[..., 1] - rgb[..., 2]).max() <= 2
    assert image_codec.psnr(PIC.convert("L").convert("RGB"), pic.image) > 30


def test_tiles_one_after_another_survive_a_cut_off():
    """Tiles are sent one after another, centre first: a transmission heard only
    for its first 60 % still gives the middle tiles. With the old order (all
    tiles' packets spread over the whole transmission) it gives none."""
    from PIL import Image
    noisy = Image.fromarray(np.random.default_rng(7).integers(0, 255, (240, 320, 3), dtype=np.uint8))
    layout, objs = image_codec.encode_layers(noisy, "tiles", quality=30, grid=(3, 3))
    # several packets per tile (a 1-2 packet tile survives any order: nothing to show)
    assert min(len(o) for o in objs) > 5 * 200
    assert layout.send_order()[:5] == [4, 1, 7, 3, 5]          # centre, then the cross
    got = {}
    for sequential in (True, False):
        params = pipeline.ProtocolParams(modem="room-qpsk", sequential=sequential)
        tx = pipeline.transmit_objects(objs, layout, params=params)
        rx = channel.add_noise(np.concatenate([tx[: int(0.6 * len(tx))], np.zeros(48000)]),
                               25, 48000, np.random.default_rng(2))
        r = pipeline.receive(rx)
        got[sequential] = [o for o, d in r.objects.items() if d is not None]
    assert 4 in got[True] and len(got[True]) >= 3                # centre + more
    assert got[False] == []


def test_partial_file_shows_its_exact_top_rows():
    """decode_partial: the first 60 % of a WebP file give its top rows exactly
    (the rows reported exact are identical to the full decode); too little data
    gives nothing."""
    from pathlib import Path
    data, _ = image_codec.encode_image(Path(__file__).parents[2] / "samples" / "test_card.png")
    full = np.asarray(image_codec.decode_image(data)).astype(int)
    img, rows = image_codec.decode_partial(data[: int(0.6 * len(data))], len(data))
    assert 0 < rows < full.shape[0]
    assert np.array_equal(np.asarray(img).astype(int)[:rows], full[:rows])
    assert image_codec.decode_partial(data[:20], len(data)) is None


@pytest.mark.parametrize("mode", ["whole", "hybrid"])
def test_cut_off_transmission_still_shows_the_top(mode):
    """A transmission heard for its first 65 %: no complete picture, but the
    received start of the file gives the top of it (hybrid: over the preview)."""
    from PIL import Image
    noisy = Image.fromarray(np.random.default_rng(8).integers(0, 255, (240, 320, 3), dtype=np.uint8))
    layout, objs = image_codec.encode_layers(noisy, mode, quality=30)
    tx = pipeline.transmit_objects(objs, layout, params=pipeline.ProtocolParams(modem="room-qpsk"))
    rx = channel.add_noise(np.concatenate([tx[: int(0.65 * len(tx))], np.zeros(48000)]),
                           25, 48000, np.random.default_rng(3))
    r = pipeline.receive(rx)
    main = layout.first_tile_obj
    assert r.objects[main] is None and main in r.partial
    pic = image_codec.compose(r.layout, r.objects, r.partial)
    assert pic.partial and not pic.complete and 0.2 < pic.coverage < 1
    assert pic.has_preview == (mode == "hybrid")
    full = np.asarray(image_codec.decode_image(objs[main])).astype(int)
    rows = int(pic.coverage * layout.height)
    assert np.array_equal(np.asarray(pic.image).astype(int)[:rows], full[:rows])


def test_progressive_partial_events_while_receiving():
    """While a picture arrives, "partial" events report the growing start of its
    file (every ~10 % of K); each one shows more exact rows than the one before."""
    from PIL import Image
    from imgsound import stream
    noisy = Image.fromarray(np.random.default_rng(9).integers(0, 255, (240, 320, 3), dtype=np.uint8))
    layout, objs = image_codec.encode_layers(noisy, "whole", quality=30)
    tx = pipeline.transmit_objects(objs, layout, params=pipeline.ProtocolParams(modem="room-qpsk"))
    events = []
    rx = stream.StreamReceiver(events=lambda kind, **d: events.append((kind, d)))
    x = channel.add_noise(np.concatenate([np.zeros(48000), tx, np.zeros(48000)]), 25, 48000,
                          np.random.default_rng(4))
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    parts = [d for k, d in events if k == "partial"]
    assert len(parts) >= 5
    lengths = [len(d["data"]) for d in parts]
    assert lengths == sorted(lengths) and lengths[-1] < len(objs[0])
    rows = [r[1] if (r := image_codec.decode_partial(d["data"], d["length"])) else 0 for d in parts]
    assert rows[-1] > rows[len(rows) // 2] > 0
    kinds = [k for k, _ in events]
    assert kinds.index("object") > max(i for i, k in enumerate(kinds) if k == "partial")


def test_strips_are_sent_top_down_and_received():
    """Strips (ROADMAP 13b): 1 x N tiles, top down; a cut-off keeps the top strips."""
    from imgsound import image_codec, pipeline
    from PIL import Image
    img = Image.radial_gradient("L").convert("RGB").resize((320, 240))
    layout, objs = image_codec.encode_layers(img, "strips")
    assert (layout.cols, layout.rows) == (1, 4) and layout.mode == image_codec.LAYOUT_IMAGE
    assert layout.send_order() == [0, 1, 2, 3]
    assert [b[1] for b in layout.tile_boxes()] == [0, 60, 120, 180]
    params = pipeline.ProtocolParams(modem="air-qpsk")
    r = pipeline.receive(pipeline.transmit_objects(objs, layout, params=params))
    assert r.ok and r.layout == layout
    assert image_codec.compose(layout, r.objects).complete
    hybrid, hobjs = image_codec.encode_layers(img, "hybrid", grid=(1, 3))
    assert hybrid.send_order() == [0, 1, 2, 3]        # preview, then strips top down
