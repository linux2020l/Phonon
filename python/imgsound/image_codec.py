"""Image codec layer: image <-> compressed bytes.

M1 uses WebP via Pillow. The codec is a replaceable layer: the frame header
carries a codec ID (see framing.py), so AVIF / JPEG XL can be added later.
"""

import io
from pathlib import Path

from PIL import Image, ImageOps

DEFAULT_MAX_SIZE = (320, 240)  # same target resolution as Robot36 / Martin M1
DEFAULT_QUALITY = 50           # WebP quality 0..100; lower = smaller file


def encode_image(
    source: str | Path | Image.Image,
    max_size: tuple[int, int] = DEFAULT_MAX_SIZE,
    quality: int = DEFAULT_QUALITY,
) -> tuple[bytes, tuple[int, int]]:
    """Load (or take) an image, shrink it to fit max_size, compress to WebP.

    Returns (webp_bytes, (width, height)) of the encoded image.
    The aspect ratio is preserved; the image is never enlarged.
    """
    img = source if isinstance(source, Image.Image) else Image.open(source)

    # Phone photos are often stored sideways with an EXIF "rotate me" flag.
    # exif_transpose applies that rotation so the image is upright.
    img = ImageOps.exif_transpose(img)
    img = img.convert("RGB")  # drop alpha / palette modes; WebP lossy wants RGB
    img.thumbnail(max_size, Image.Resampling.LANCZOS)  # in-place, keeps aspect

    buf = io.BytesIO()
    # method=6 = slowest but best compression. Images are tiny, so speed is fine.
    img.save(buf, format="WEBP", quality=quality, method=6)
    return buf.getvalue(), img.size


def decode_image(data: bytes) -> Image.Image:
    """Decode compressed image bytes back into a Pillow image."""
    img = Image.open(io.BytesIO(data))
    img.load()  # force actual decoding now, so errors appear here
    return img
