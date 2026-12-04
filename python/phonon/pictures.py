"""The picture work of the command-line tools, with Pillow: what the apps do in Kotlin
(android/shared/.../Pictures.kt). A photo upright, scaled to the sent size, grey, WebP; the
received parts composed into the best picture that can be shown.

The NUMBERS (the sent size, the tile borders, the preview size, the object order) come
from the core (app.picture_plan / the receiver's "parts" JSON), so the sender and the
receiver agree on them whatever program made the pixels. How a pixel is scaled or
compressed is the sender's own business: the format is standard WebP.
"""
from __future__ import annotations

import io
import math

import numpy as np
from PIL import Image, ImageOps

LAYOUT_RAW, LAYOUT_IMAGE, LAYOUT_PREVIEW, LAYOUT_FILE = 0, 1, 2, 3
DEFAULT_QUALITY = 50           # WebP quality 0..100; lower = smaller file
GREY = (128, 128, 128)


def open_upright(path) -> Image.Image:
    """A picture as RGB, turned upright (phone photos are often stored sideways with an
    EXIF "rotate me" flag)."""
    return ImageOps.exif_transpose(Image.open(path)).convert("RGB")


def scale(img: Image.Image, size: tuple[int, int]) -> Image.Image:
    """img at exactly `size` (LANCZOS: sharp, no aliasing when made smaller)."""
    size = (int(size[0]), int(size[1]))
    return img if img.size == size else img.resize(size, Image.Resampling.LANCZOS)


def cover_crop(img: Image.Image, size: tuple[int, int]) -> Image.Image:
    """img scaled to cover `size` and centre-cropped to it (classic SSTV: a fixed size)."""
    w, h = size
    k = max(w / img.width, h / img.height)
    sw, sh = max(w, math.ceil(img.width * k)), max(h, math.ceil(img.height * k))
    big = scale(img, (sw, sh))
    x, y = (sw - w) // 2, (sh - h) // 2
    return big.crop((x, y, x + w, y + h))


def webp(img: Image.Image, quality: int) -> bytes:
    buf = io.BytesIO()
    # method=6: the slowest, best compression (pictures are small: speed is fine)
    img.save(buf, format="WEBP", quality=int(quality), method=6)
    return buf.getvalue()


def rgb_bytes(img: Image.Image) -> bytes:
    """Row-major RGB bytes (what the core's set_sstv / set_analog / set_neural take)."""
    return img.convert("RGB").tobytes()


def decode_image(data: bytes) -> Image.Image:
    """Compressed picture bytes (WebP, PNG, ...) -> an RGB picture."""
    img = Image.open(io.BytesIO(data))
    img.load()  # decode now, so errors show here
    return img.convert("RGB")


# decode_partial: the second decode's filler has a random non-zero byte every
# PARTIAL_STEPS[i]-th byte (zeros between). Measured on 5 pictures x 95 cut points: a dense
# random filler finds the boundary within 7 rows but libwebp refuses it near the end of the
# file (random bits read past the data); every 16th byte is refused less but is off by up
# to 16 rows. Hence: try 4, then 16, and keep a margin of one macroblock row.
PARTIAL_STEPS = (4, 16)
PARTIAL_MARGIN_ROWS = 16


def decode_partial(prefix: bytes, total_len: int) -> tuple[Image.Image, int] | None:
    """A picture from the first bytes of its file only (a transmission cut off).

    WebP (VP8) codes the picture top to bottom in 16-pixel rows, so the start of the file
    holds the top of the picture. The decoder needs a file of the full length (the length
    is in every packet): the missing end is filled with zeros. Which rows came from real
    data? Decode again with different fillers: rows that come out the same every time were
    decided by the received bytes alone; from the first row that differs on, the filler
    decides. Minus a margin (PARTIAL_STEPS), these rows are exact. The rows below are the
    decoder's prediction from the rows above (smooth colour): compose shows them dimmed.
    Returns (picture decoded with zeros, number of exact rows), or None.
    """
    missing = total_len - len(prefix)
    if missing <= 0 or not prefix:
        return None
    try:
        base = decode_image(prefix + bytes(missing))
    except Exception:          # libwebp refuses too short a start: nothing to show
        return None
    a = np.asarray(base, dtype=np.int16)
    others = []
    rng = np.random.default_rng(0x1A5)
    for step in PARTIAL_STEPS:
        for _ in range(4):
            tail = np.zeros(missing, np.uint8)
            tail[::step] = rng.integers(1, 256, len(tail[::step]), dtype=np.uint8)
            try:
                b = decode_image(prefix + tail.tobytes())
            except Exception:  # this filler is refused: try the next one
                continue
            if b.size == base.size:
                others.append(np.asarray(b, dtype=np.int16))
            if len(others) == 2:
                break
        if len(others) == 2:
            break
    if not others:
        return None
    rows = a.shape[0]
    for b in others:
        differ = np.flatnonzero(np.abs(a - b).max(axis=(1, 2)) > 0)
        rows = min(rows, int(differ[0]) if len(differ) else a.shape[0])
    if rows < a.shape[0]:
        rows = max(0, rows - PARTIAL_MARGIN_ROWS)
    return (base, rows) if rows > 0 else None


class Composed:
    """compose()'s result: the picture and how much of it arrived."""

    def __init__(self, image: Image.Image, coverage: float, has_preview: bool, partial: bool):
        self.image = image
        self.coverage = coverage          # share of the area in full detail
        self.complete = coverage >= 1.0
        self.has_preview = has_preview    # the preview arrived (hybrid only)
        self.partial = partial            # some part shown from its first bytes only


def compose(layout: dict, objects: dict[int, bytes],
            partial: dict[int, tuple[bytes, int]] | None = None) -> Composed | None:
    """The best picture from the parts that arrived (Pictures.compose in the apps).

    layout: the core's layout JSON (mode, width, height, first_tile, boxes, preview).
    Background: the preview scaled up (hybrid), or mid grey; on top every tile that
    decodes; a part that arrived only partly shows its exact top rows (below them the
    preview, or the decoder's guess dimmed toward grey). None = nothing to show.
    """
    if layout["mode"] in (LAYOUT_RAW, LAYOUT_FILE):
        return None
    w, h = layout["width"], layout["height"]
    canvas = Image.new("RGB", (w, h), GREY)
    has_preview = False
    if layout["mode"] == LAYOUT_PREVIEW and objects.get(0):
        try:
            canvas = decode_image(objects[0]).resize((w, h), Image.Resampling.BICUBIC)
            has_preview = True
        except Exception:      # a preview that does not decode counts as lost
            pass
    covered, any_partial = 0, False
    for t, (left, top, right, bottom) in enumerate(layout["boxes"]):
        obj = layout["first_tile"] + t
        tile = None
        if objects.get(obj):
            try:
                tile = decode_image(objects[obj])
            except Exception:  # a part that does not decode counts as lost
                tile = None
        if tile is not None:
            canvas.paste(tile, (left, top))
            covered += (right - left) * (bottom - top)
            continue
        if partial and obj in partial:
            got = decode_partial(*partial[obj])
            if got is None:
                continue
            img, rows = got
            if not has_preview and rows < img.height:      # the guess, dimmed toward grey
                canvas.paste(Image.blend(img, Image.new("RGB", img.size, GREY), 0.6), (left, top))
            canvas.paste(img.crop((0, 0, img.width, rows)), (left, top))
            covered += (right - left) * rows
            any_partial = True
    if covered == 0 and not has_preview:
        return None
    return Composed(canvas, covered / (w * h), has_preview, any_partial)


def psnr(a: Image.Image, b: Image.Image) -> float:
    """Peak signal-to-noise ratio between two pictures (b scaled to a's size), dB."""
    x = np.asarray(a.convert("RGB"), dtype=float)
    y = np.asarray(b.convert("RGB").resize(a.size), dtype=float)
    mse = np.mean((x - y) ** 2)
    return float("inf") if mse == 0 else float(10 * np.log10(255 ** 2 / mse))
