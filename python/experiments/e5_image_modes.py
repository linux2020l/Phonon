"""Experiment E5 (DESIGN 6.1): how many bytes does colour cost?

For every picture in out/photos/ (not in git) and three size limits: WebP
bytes and quality of
  colour   the current mode (WebP lossy, image_codec.DEFAULT_QUALITY)
  grey     the same, luma only
  coarseC  chroma at 1/4 resolution before WebP ("fewer colour bits")
  pal16 / pal64   lossless WebP of a 16 / 64 colour palette
Quality: PSNR of the luma (detail) and of RGB (colour) against the picture
scaled to the same size. Grey has no colour, so its RGB PSNR shows what is lost.

Run from python/:  & $py experiments/e5_image_modes.py     (~1 min)
"""
import io
import sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from imgsound import image_codec  # noqa: E402

ROOT = HERE.parents[1]
Q = image_codec.DEFAULT_QUALITY


def webp(img: Image.Image, **kw) -> tuple[int, Image.Image]:
    b = io.BytesIO()
    img.save(b, "WEBP", method=6, **kw)
    return len(b.getvalue()), Image.open(io.BytesIO(b.getvalue())).convert("RGB")


def psnr(a: np.ndarray, b: np.ndarray) -> float:
    mse = np.mean((a.astype(float) - b.astype(float)) ** 2)
    return 99.0 if mse == 0 else 10 * np.log10(255 ** 2 / mse)


def luma(img: Image.Image) -> np.ndarray:
    return np.asarray(img.convert("L"))


def main():
    files = sorted(p for p in (ROOT / "out" / "photos").iterdir() if p.is_file())
    print(f"WebP quality {Q}. Cells: bytes (% of colour), luma PSNR / RGB PSNR dB")
    for i, f in enumerate(files, 1):
        src = Image.open(f).convert("RGB")
        for box in ((320, 240), (640, 480), (1024, 768)):
            ref = src.copy()
            ref.thumbnail(image_codec.fit_box(src.size, box) if hasattr(image_codec, "fit_box") else box,
                          Image.LANCZOS)
            y, cb, cr = ref.convert("YCbCr").split()
            small = lambda c: c.resize((max(1, ref.width // 4), max(1, ref.height // 4)),
                                       Image.BOX).resize(ref.size, Image.BICUBIC)
            variants = {
                "colour": webp(ref, quality=Q),
                "grey": webp(ref.convert("L"), quality=Q),
                "coarseC": webp(Image.merge("YCbCr", (y, small(cb), small(cr))).convert("RGB"), quality=Q),
                "pal16": webp(ref.quantize(16).convert("RGB"), lossless=True),
                "pal64": webp(ref.quantize(64).convert("RGB"), lossless=True),
            }
            base = variants["colour"][0]
            ra, la = np.asarray(ref), luma(ref)
            cells = []
            for name, (n, img) in variants.items():
                cells.append(f"{name} {n:6d} ({100 * n / base:3.0f}%) "
                             f"{psnr(la, luma(img)):4.1f}/{psnr(ra, np.asarray(img)):4.1f}")
            print(f"photo {i} {ref.width}x{ref.height}: " + " | ".join(cells))


if __name__ == "__main__":
    main()
