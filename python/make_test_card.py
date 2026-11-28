"""Generate a synthetic test image: samples/test_card.png (640x480; the tests and vectors
use it, keep it as it is) and, with --full, samples/test_card_full.png (1920x1080, the
largest size the apps send: for live tests of big pictures and cut-off transmissions;
a row scale on the left shows how far a partly received picture is exact).

Used instead of real photos so that no personal pictures end up in the repo.
It has smooth gradients, sharp edges and small text, which makes compression
artifacts and transmission errors easy to see.

Usage (from the python/ folder):
    python make_test_card.py          # samples/test_card.png
    python make_test_card.py --full   # samples/test_card_full.png
"""
import sys

from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

SAMPLES = Path(__file__).resolve().parent.parent / "samples"


def main(W: int = 640, H: int = 480, out: Path = SAMPLES / "test_card.png") -> None:
    k = H / 480                       # 1 for the small card: its drawing stays exactly as it was
    # Background: smooth colour gradient.
    x = np.linspace(0, 1, W)[None, :]
    y = np.linspace(0, 1, H)[:, None]
    rgb = np.stack([
        255 * x * np.ones_like(y),
        255 * y * np.ones_like(x),
        255 * (1 - x) * (1 - y),
    ], axis=-1).astype(np.uint8)
    img = Image.fromarray(rgb)
    d = ImageDraw.Draw(img)

    # Colour bars (like a TV test card): sharp edges between saturated colours.
    bars = [(255, 255, 255), (255, 255, 0), (0, 255, 255), (0, 255, 0),
            (255, 0, 255), (255, 0, 0), (0, 0, 255), (0, 0, 0)]
    bw = W // len(bars)
    for i, c in enumerate(bars):
        d.rectangle([i * bw, 0, (i + 1) * bw - 1, round(90 * k)], fill=c)

    # Circle and grid: fine geometry shows blur and blocking artifacts.
    r = 140 * k
    d.ellipse([W / 2 - r, H / 2 - r, W / 2 + r, H / 2 + r], outline="white", width=round(4 * k))
    step = round(40 * k)
    for gx in range(0, W, step):
        d.line([gx, round(300 * k), gx, H], fill=(40, 40, 40))
    for gy in range(round(300 * k), H, step):
        d.line([0, gy, W, gy], fill=(40, 40, 40))

    d.text((W / 2, H / 2), "IMAGE OVER SOUND", fill="white", anchor="mm",
           font_size=round(36 * k))
    d.text((W / 2, H / 2 + 40 * k), f"test card {W}x{H}", fill="white", anchor="mm",
           font_size=round(20 * k))
    if W > 640:
        full_extras(d, W, H, k)

    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out)
    print(f"Written: {out}")


def full_extras(d: ImageDraw.ImageDraw, W: int, H: int, k: float) -> None:
    """Big card only: a row scale on the left (a tick every 16 rows = one WebP macroblock
    row, a number every 64), fine lines (1-4 px) and small text to judge sharpness."""
    d.rectangle([0, round(90 * k), 70, H], fill=(0, 0, 0))
    for y in range(0, H, 16):
        long = y % 64 == 0
        d.line([0, y, 26 if long else 12, y], fill="white", width=2 if long else 1)
        if long and y >= 100:
            d.text((30, y), str(y), fill="white", anchor="lm", font_size=18)
    x0, y0 = W - 420, round(110 * k)
    for i, w in enumerate((1, 2, 3, 4)):            # line pairs: 1..4 px wide, as far apart
        for j in range(6):
            x = x0 + i * 100 + j * 2 * w
            d.rectangle([x, y0, x + w - 1, y0 + 120], fill="white")
        d.text((x0 + i * 100, y0 + 135), f"{w} px", fill="white", anchor="lm", font_size=18)
    for i, size in enumerate((12, 16, 20, 28)):
        d.text((x0, y0 + 190 + i * 40), f"{size} px: quick fox 0123456789", fill="white",
               anchor="lm", font_size=size)


if __name__ == "__main__":
    if "--full" in sys.argv:
        main(1920, 1080, SAMPLES / "test_card_full.png")
    else:
        main()
