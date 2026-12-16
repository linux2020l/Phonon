"""Black-and-white test documents for core/bilevel-lab, as P4 .pbm files.

    & $py lab/bilevel_pictures.py ../out/bilevel                (python/) synthetic ones, ~5 s
    & $py lab/bilevel_pictures.py ../out/bilevel photo1.jpg ... and real photographs

Synthetic: a text page, a scheme, a map, each clean and as a "photo" (uneven light, blur,
sensor noise, JPEG). A photo becomes black and white in two ways, to compare: `otsu` = one
threshold for the whole picture, `local` = a threshold from each pixel's neighbourhood
(Bradley and Roth 2007: black when 15 % darker than the mean around it).
"""

import io
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont, ImageOps

TEXT = ("Частота 433,075 МГц, канал 1. Зустріч о 14:30 біля мосту, далі маршрутом на північ. "
        "The quick brown fox jumps over the lazy dog 0123456789. Перевірити антену, живлення "
        "7,4 В, запасні акумулятори та кабель. Відстань 12,6 км, азимут 284 градуси. ")
LONG_SIDE = 1600        # a real photo is shrunk to this: an A4 page at ~140 dpi


def font(size):
    for name in ("arial.ttf", "DejaVuSans.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    raise SystemExit("no Arial or DejaVu Sans font")


def text_page(w=1240, h=1754, size=24):
    im = Image.new("L", (w, h), 255)
    d, f = ImageDraw.Draw(im), font(size)
    words = (TEXT * 60).split()
    np.random.default_rng(1).shuffle(words)
    y, i = 90, 0
    while y < h - 110:
        line = ""
        while i < len(words) and d.textlength(line + words[i], f) < w - 200:
            line += words[i] + " "
            i += 1
        d.text((100, y), line, 0, f)
        y += int(size * 1.4)
    return im


def scheme(w=1024, h=768):
    im = Image.new("L", (w, h), 255)
    d, f, rng = ImageDraw.Draw(im), font(18), np.random.default_rng(2)
    for r in range(5):
        for c in range(6):
            x, y = 40 + c * 165, 40 + r * 145
            d.rectangle((x, y, x + 95, y + 60), outline=0, width=2)
            d.text((x + 10, y + 18), f"R{r}{c} {rng.integers(10, 99)}k", 0, f)
            d.line((x + 95, y + 30, x + 165, y + 30), fill=0, width=2)
            d.line((x + 47, y + 60, x + 47, y + 145), fill=0, width=2)
    return im


def contour_map(w=1024, h=768):
    rng, z = np.random.default_rng(3), np.zeros((h, w))
    yy, xx = np.mgrid[:h, :w]
    for _ in range(25):
        z += rng.uniform(-1, 1) * np.exp(-((xx - rng.uniform(0, w)) ** 2 + (yy - rng.uniform(0, h)) ** 2)
                                         / (2 * rng.uniform(50, 180) ** 2))
    level, edge = np.floor(z * 10), np.zeros((h, w), bool)
    edge[:, 1:] |= level[:, 1:] != level[:, :-1]
    edge[1:] |= level[1:] != level[:-1]
    im = Image.fromarray(np.where(edge, 0, 255).astype(np.uint8))
    d, f = ImageDraw.Draw(im), font(18)
    for k in range(25):
        d.text((int(rng.uniform(0, w - 90)), int(rng.uniform(0, h - 25))), f"Село {k}", 0, f)
    return im


def as_photo(im):
    """A phone's photo of the page: light falling off to one corner, blur, noise, JPEG."""
    w, h = im.size
    yy, xx = np.mgrid[:h, :w]
    light = 0.95 - 0.55 * (0.6 * xx / w + 0.4 * yy / h)
    paper = np.asarray(im.filter(ImageFilter.GaussianBlur(0.9)), float) * 0.8 + 35
    a = paper * light + np.random.default_rng(4).normal(0, 4, (h, w))
    o = io.BytesIO()
    Image.fromarray(a.clip(0, 255).astype(np.uint8)).save(o, "JPEG", quality=85)
    return Image.open(o).convert("L")


def otsu(im):
    """The threshold that splits the histogram into the two most separate groups."""
    n = np.bincount(np.asarray(im).ravel(), minlength=256).astype(float)
    below, total = np.cumsum(n), n.sum()
    s = np.cumsum(n * np.arange(256))
    with np.errstate(divide="ignore", invalid="ignore"):
        between = (s[-1] * below / total - s) ** 2 / (below * (total - below))
    return np.asarray(im) <= np.nanargmax(between)


def local(im, dark=0.15):
    """Bradley: the mean of a square 1/8 of the width around each pixel, by a summed table."""
    a = np.asarray(im, float)
    h, w = a.shape
    r = max(w // 16, 1)
    table = np.pad(a.cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    y0, y1 = np.clip(np.arange(h) - r, 0, h), np.clip(np.arange(h) + r + 1, 0, h)
    x0, x1 = np.clip(np.arange(w) - r, 0, w), np.clip(np.arange(w) + r + 1, 0, w)
    area = np.outer(y1 - y0, x1 - x0)
    total = table[y1][:, x1] - table[y0][:, x1] - table[y1][:, x0] + table[y0][:, x0]
    return a * area < total * (1 - dark)


def save(folder, name, black):
    Image.fromarray(np.where(black, 0, 255).astype(np.uint8)).convert("1", dither=0).save(folder / f"{name}.pbm")
    print(f"{name:18}{black.shape[1]:>5}x{black.shape[0]:<5} black {black.mean():6.1%}")


def main():
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    folder = Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    for name, im in (("text", text_page()), ("scheme", scheme()), ("map", contour_map())):
        save(folder, name, np.asarray(im) < 128)
        photo = as_photo(im)
        photo.save(folder / f"{name}-photo.png")
        save(folder, f"{name}-photo-otsu", otsu(photo))
        save(folder, f"{name}-photo-local", local(photo))
    for path in map(Path, sys.argv[2:]):
        im = ImageOps.exif_transpose(Image.open(path)).convert("L")
        im.thumbnail((LONG_SIDE, LONG_SIDE), Image.LANCZOS)
        im.save(folder / f"{path.stem}-grey.png")
        save(folder, f"{path.stem}-otsu", otsu(im))
        save(folder, f"{path.stem}-local", local(im))


if __name__ == "__main__":
    main()
