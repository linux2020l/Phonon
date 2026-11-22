"""Generate a synthetic test image: samples/test_card.png.

Used instead of real photos so that no personal pictures end up in the repo.
It has smooth gradients, sharp edges and small text, which makes compression
artifacts and transmission errors easy to see.

Usage (from the python/ folder):
    python make_test_card.py
"""

from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

W, H = 640, 480
OUT = Path(__file__).resolve().parent.parent / "samples" / "test_card.png"


def main() -> None:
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
        d.rectangle([i * bw, 0, (i + 1) * bw - 1, 90], fill=c)

    # Circle and grid: fine geometry shows blur and blocking artifacts.
    d.ellipse([W / 2 - 140, H / 2 - 140, W / 2 + 140, H / 2 + 140], outline="white", width=4)
    for gx in range(0, W, 40):
        d.line([gx, 300, gx, H], fill=(40, 40, 40))
    for gy in range(300, H, 40):
        d.line([0, gy, W, gy], fill=(40, 40, 40))

    d.text((W / 2, H / 2), "IMAGE OVER SOUND", fill="white", anchor="mm",
           font_size=36)
    d.text((W / 2, H / 2 + 40), "test card 640x480", fill="white", anchor="mm",
           font_size=20)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    img.save(OUT)
    print(f"Written: {OUT}")


if __name__ == "__main__":
    main()
