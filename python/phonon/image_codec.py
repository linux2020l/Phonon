"""Image codec layer: image <-> one or more compressed objects (M7).

Image modes (DESIGN.md 3.6), chosen by the sender:

    whole   one WebP of the whole picture. Smallest. Nothing is shown until
            ~K packets have arrived, then the full image.
    tiles   the picture cut into cols x rows tiles, each its own WebP and its
            own fountain code. A lost tile is a hole (like a lost slice in
            drone video), the rest is shown. Costs +15 % (2x2) ... +60 %.
    strips  the picture cut into N horizontal strips (1 x N tiles), sent from the
            top down (since 2026-11-26, from LRPT / SSTV): the picture builds up
            like a scan, a cut-off transmission keeps whole strips from the top,
            a lost strip is a band. ~+8-15 % bytes for 4 strips.
    hybrid  a small preview (1/4 size, low quality, extra protection) first,
            then the picture (whole, or in a few tiles). Bad signal -> blurry
            preview + whatever arrived; good signal -> full image.

The receiver learns the mode from the segment header (Layout below). Object
numbering inside a transmission (part of the specification):

    RAW (0)      object 0 = opaque payload (used by tests and measurements)
    IMAGE (1)    objects 0 .. cols*rows-1 = tiles, row-major (1x1 = whole)
    PREVIEW (2)  object 0 = preview, objects 1 .. cols*rows = tiles (row-major)

Tile borders: x edge i = (2 i width + cols) // (2 cols), y edge j likewise (i * width /
cols rounded half up, in integers: not round(), which rounds half to even, REVIEW 2.4).
The preview is the picture resized to ceil(width / 4) x ceil(height / 4).

Sending order (transmitter only, Layout.send_order): the preview first, then the
tiles from the centre outwards, so a transmission cut off early still leaves the
preview and the middle of the picture (usually what matters); strips (1 x N) from the
top down.
"""

import io
import math
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from PIL import Image, ImageOps

# Size limits named like video resolutions (the author, 2026-11-28): "Np" is a box of
# N*16/9 x N (YouTube's widths), turned to the picture's orientation (fit_box), so the
# shorter side is at most N and the longer at most N*16/9; a picture is only ever made
# smaller. A 4:3 photo at 240p is 320x240 (Robot36 / Martin M1), at 720p 960x720.
# Transmitter policy only: the receiver reads the real size from the header. The core
# has the same table (picture.rs SIZE_PRESETS; tests/test_core_checks.py compares them).
SIZE_PRESETS = {"144p": (256, 144), "240p": (426, 240), "360p": (640, 360), "480p": (854, 480),
                "720p": (1280, 720), "1080p": (1920, 1080), "1440p": (2560, 1440),
                "2160p": (3840, 2160), "4320p": (7680, 4320)}
SIZE_NAMES = {"1440p": "2K", "2160p": "4K", "4320p": "8K"}    # shown next to these
DEFAULT_SIZE = "240p"
DEFAULT_MAX_SIZE = SIZE_PRESETS[DEFAULT_SIZE]
ORIGINAL_SIZE = (8192, 8192)   # "original": only the protocol's limits (limit_box) apply
DEFAULT_QUALITY = 50           # WebP quality 0..100; lower = smaller file
PREVIEW_SCALE = 4              # preview = 1/4 of width and height
PREVIEW_QUALITY = 20

LAYOUT_RAW, LAYOUT_IMAGE, LAYOUT_PREVIEW = 0, 1, 2
LAYOUT_FILE = 3      # a file (filedata.py): width = number of objects, not a picture
MODES = ("whole", "tiles", "strips", "hybrid")
STRIP_HEIGHT = 64     # default strips: about this many rows each (4 for 240 rows)


@dataclass(frozen=True)
class Layout:
    """How the received objects form the picture. Sent in every segment header."""
    mode: int = LAYOUT_RAW
    width: int = 0
    height: int = 0
    cols: int = 1
    rows: int = 1

    @property
    def n_tiles(self) -> int:
        return self.cols * self.rows

    @property
    def first_tile_obj(self) -> int:
        return 1 if self.mode == LAYOUT_PREVIEW else 0

    @property
    def n_objects(self) -> int:
        if self.mode == LAYOUT_RAW:
            return 1
        if self.mode == LAYOUT_FILE:
            return max(1, self.width)
        return self.n_tiles + (1 if self.mode == LAYOUT_PREVIEW else 0)

    def tile_boxes(self) -> list[tuple[int, int, int, int]]:
        """(left, top, right, bottom) of every tile, row-major."""
        xs = [(2 * i * self.width + self.cols) // (2 * self.cols) for i in range(self.cols + 1)]
        ys = [(2 * j * self.height + self.rows) // (2 * self.rows) for j in range(self.rows + 1)]
        return [(xs[i], ys[j], xs[i + 1], ys[j + 1])
                for j in range(self.rows) for i in range(self.cols)]

    def send_order(self) -> list[int]:
        """Object numbers in the order they are sent (one after another, see
        pipeline.schedule): the preview, then tiles by the distance of their
        centre from the picture's centre (ties: row-major). A file: in order."""
        if self.mode == LAYOUT_FILE:
            return list(range(self.n_objects))
        first = self.first_tile_obj
        if self.cols == 1 and self.rows > 1:           # strips: top down, like a scan
            return list(range(first)) + [first + i for i in range(self.n_tiles)]
        cx, cy = self.width / 2, self.height / 2
        dist = [((l + r) / 2 - cx) ** 2 + ((t + b) / 2 - cy) ** 2
                for l, t, r, b in self.tile_boxes()]
        tiles = sorted(range(self.n_tiles), key=lambda i: (round(dist[i], 6), i))
        return list(range(first)) + [first + i for i in tiles]

    @property
    def preview_size(self) -> tuple[int, int]:
        return (-(-self.width // PREVIEW_SCALE), -(-self.height // PREVIEW_SCALE))


def size_name(width: int, height: int) -> str | None:
    """The name a received picture is shown with: the smallest preset whose box (turned to
    the picture) holds it, by its short name if it has one ("4K"), else "720p"; None above
    8K. A 960x720 photo sent as 720p is "720p"; a 640x480 one is "480p" whatever was chosen."""
    for name, box in SIZE_PRESETS.items():
        bw, bh = fit_box((width, height), box)
        if width <= bw and height <= bh:
            return SIZE_NAMES.get(name, name)
    return None


def size_label(name: str) -> str:
    """'2160p (4K)', '720p'."""
    return f"{name} ({SIZE_NAMES[name]})" if name in SIZE_NAMES else name


def _load(source: str | Path | Image.Image, max_size, grey: bool = False) -> Image.Image:
    img = source if isinstance(source, Image.Image) else Image.open(source)
    # Phone photos are often stored sideways with an EXIF "rotate me" flag.
    img = ImageOps.exif_transpose(img).convert("RGB")
    img.thumbnail(limit_box(img.size, max_size), Image.Resampling.LANCZOS)  # in place, keeps aspect
    # Grey: luma only. WebP still stores 4:2:0 chroma, but a flat one costs almost
    # nothing, so a photo shrinks by 11-30 % (DESIGN 6.1, E5). The receiver needs
    # nothing new: it just decodes a WebP whose colour happens to be grey.
    return img.convert("L") if grey else img


def fit_box(image_size: tuple[int, int], max_size: tuple[int, int]) -> tuple[int, int]:
    """The size limit turned to the picture's orientation: a 320x240 limit is
    240x320 for a portrait picture (a phone screenshot 1080x2400 then becomes
    144x320, not a 108x240 sliver)."""
    portrait_img = image_size[1] > image_size[0]
    portrait_box = max_size[1] > max_size[0]
    return tuple(max_size) if portrait_img == portrait_box else (max_size[1], max_size[0])


def limit_box(image_size: tuple[int, int], max_size: tuple[int, int]) -> tuple[int, int]:
    """fit_box within what the header can carry (PROTOCOL 16: each side at most
    header.MAX_SIDE, width x height at most header.MAX_PIXELS): an "original size" 50 Mpx
    photo is sent at the largest size that fits (about 6690 x 5018 for 4:3). The cap only
    changes the box when it binds, so every smaller limit gives exactly what it did."""
    from . import header
    bx, by = fit_box(image_size, max_size)
    bx, by = min(bx, header.MAX_SIDE), min(by, header.MAX_SIDE)
    w, h = image_size
    s = min(1.0, bx / w, by / h)
    if w * h * s * s > header.MAX_PIXELS:
        k = math.sqrt(header.MAX_PIXELS / (w * h))
        bx, by = max(1, math.floor(w * k)), max(1, math.floor(h * k))
    return bx, by


def sent_size(image_size: tuple[int, int], max_size: tuple[int, int]) -> tuple[int, int]:
    """The size a picture of image_size is sent at (only ever made smaller)."""
    bw, bh = limit_box(image_size, max_size)
    scale = min(1.0, bw / image_size[0], bh / image_size[1])
    return max(1, round(image_size[0] * scale)), max(1, round(image_size[1] * scale))


def _webp(img: Image.Image, quality: int) -> bytes:
    buf = io.BytesIO()
    # method=6 = slowest but best compression. Images are tiny, so speed is fine.
    img.save(buf, format="WEBP", quality=quality, method=6)
    return buf.getvalue()


def encode_image(
    source: str | Path | Image.Image,
    max_size: tuple[int, int] = DEFAULT_MAX_SIZE,
    quality: int = DEFAULT_QUALITY,
    grey: bool = False,
) -> tuple[bytes, tuple[int, int]]:
    """Load (or take) an image, shrink it to fit max_size, compress to one WebP.

    Returns (webp_bytes, (width, height)). The aspect ratio is preserved;
    the image is never enlarged.
    """
    img = _load(source, max_size, grey)
    return _webp(img, quality), img.size


def encode_layers(
    source: str | Path | Image.Image,
    mode: str = "whole",
    max_size: tuple[int, int] = DEFAULT_MAX_SIZE,
    quality: int = DEFAULT_QUALITY,
    grid: tuple[int, int] | None = None,
    grey: bool = False,
) -> tuple[Layout, list[bytes]]:
    """Encode a picture for one of MODES. Returns (layout, objects in object order).

    grid = (cols, rows): default 2x2 for "tiles", 1x1 (whole picture) for "hybrid",
    1 x N for "strips" (N = default_strips(height); strips always have 1 column).
    grey = send luma only (smaller; the receiver needs no setting).
    """
    if mode not in MODES:
        raise ValueError(f"mode must be one of {MODES}")
    img = _load(source, max_size, grey)
    w, h = img.size
    if mode == "whole":
        return Layout(LAYOUT_IMAGE, w, h, 1, 1), [_webp(img, quality)]

    if mode == "strips":
        cols, rows = 1, (grid[1] if grid else default_strips(h))
    else:
        cols, rows = grid or ((2, 2) if mode == "tiles" else (1, 1))
    if not (1 <= cols <= 15 and 1 <= rows <= 15):
        raise ValueError("grid must be 1..15 x 1..15")
    layout = Layout(LAYOUT_PREVIEW if mode == "hybrid" else LAYOUT_IMAGE, w, h, cols, rows)
    tiles = [_webp(img.crop(box), quality) for box in layout.tile_boxes()]
    if mode in ("tiles", "strips"):
        return layout, tiles
    preview = img.resize(layout.preview_size, Image.Resampling.LANCZOS)
    return layout, [_webp(preview, PREVIEW_QUALITY)] + tiles


def default_strips(height: int) -> int:
    """Strips for a picture of this height: ~STRIP_HEIGHT rows each, 2 .. 15."""
    return max(2, min(15, (height + STRIP_HEIGHT // 2) // STRIP_HEIGHT))


def decode_image(data: bytes) -> Image.Image:
    """Decode compressed image bytes back into a Pillow image."""
    img = Image.open(io.BytesIO(data))
    img.load()  # force actual decoding now, so errors appear here
    return img.convert("RGB")


# decode_partial: the second decode's filler has a random non-zero byte every
# PARTIAL_STEPS[i]-th byte (zeros between). Measured on 5 pictures x 95 cut
# points: a dense random filler finds the boundary within 7 rows but libwebp
# refuses it near the end of the file (random bits read past the data); every
# 16th byte is refused less but is off by up to 16 rows. Hence: try 4, then 16,
# and keep a margin of one macroblock row.
PARTIAL_STEPS = (4, 16)
PARTIAL_MARGIN_ROWS = 16


def decode_partial(prefix: bytes, total_len: int) -> tuple[Image.Image, int] | None:
    """A picture from the first bytes of its file only (a transmission cut off).

    WebP (VP8) codes the picture top to bottom in 16-pixel rows, so the start
    of the file holds the top of the picture. The decoder needs a file of the
    full length (the length is in every packet): the missing end is filled
    with zeros. Which rows came from real data? Decode again with different
    fillers: rows that come out the same every time were decided by the
    received bytes alone; from the first row that differs on, the filler
    decides. Minus a margin (see PARTIAL_STEPS), these rows are exact.

    The rows below are not noise: with zeros the decoder only predicts them
    from the rows above (smooth colour); compose shows that part dimmed.
    Returns (picture decoded with zeros, number of exact rows), or None (too
    little data, or the decoder refuses it).
    """
    missing = total_len - len(prefix)
    if missing <= 0 or not prefix:
        return None
    try:
        base = decode_image(prefix + bytes(missing))
    except Exception:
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
            except Exception:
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


@dataclass
class Composed:
    image: Image.Image
    complete: bool          # every tile arrived
    coverage: float         # fraction of the picture area covered by received tiles
    has_preview: bool       # the preview arrived (hybrid only)
    partial: bool = False   # some tile is shown from a partly received file (top rows only)


def compose(layout: Layout, objects: dict[int, bytes | None],
            partial: dict | None = None) -> Composed | None:
    """Build the best picture from whatever objects arrived (None = nothing to show).

    Background: the preview, scaled up (hybrid), or mid grey. On top: every
    tile that arrived. A tile that arrived but does not decode counts as lost.
    partial: obj -> (first bytes of its file, file length) for objects that did
    not arrive completely (ReceiveResult.partial): their exact top rows are
    shown; below them the preview if there is one, else the decoder's
    prediction, dimmed (decode_partial).
    """
    if layout.mode in (LAYOUT_RAW, LAYOUT_FILE):
        return None
    canvas = Image.new("RGB", (layout.width, layout.height), (128, 128, 128))
    has_preview = False
    if layout.mode == LAYOUT_PREVIEW and objects.get(0):
        try:
            canvas = decode_image(objects[0]).resize((layout.width, layout.height),
                                                     Image.Resampling.BICUBIC)
            has_preview = True
        except Exception:
            pass

    covered = 0
    any_partial = False
    boxes = layout.tile_boxes()
    for t, box in enumerate(boxes):
        obj = layout.first_tile_obj + t
        data = objects.get(obj)
        tile = None
        if data:
            try:
                tile = decode_image(data)
            except Exception:
                pass
        if tile is not None:
            canvas.paste(tile, box[:2])
            covered += (box[2] - box[0]) * (box[3] - box[1])
            continue
        if partial and obj in partial:
            got = decode_partial(*partial[obj])
            if got is None:
                continue
            img, rows = got
            w, h = img.size
            if not has_preview and rows < h:       # the prediction, dimmed toward grey
                grey = Image.new("RGB", img.size, (128, 128, 128))
                canvas.paste(Image.blend(img, grey, 0.6), box[:2])
            canvas.paste(img.crop((0, 0, w, rows)), box[:2])
            covered += (box[2] - box[0]) * rows
            any_partial = True

    if covered == 0 and not has_preview:
        return None
    area = layout.width * layout.height
    return Composed(canvas, covered == area, covered / area, has_preview, any_partial)


def psnr(a: Image.Image, b: Image.Image) -> float:
    """Peak signal-to-noise ratio between two pictures of the same size, dB."""
    x = np.asarray(a, dtype=float)
    y = np.asarray(b.resize(a.size), dtype=float)
    mse = np.mean((x - y) ** 2)
    return float("inf") if mse == 0 else 10 * np.log10(255 ** 2 / mse)
