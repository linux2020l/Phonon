"""Make the GitHub social preview (docs/design/social_preview.png, 1280x640).

GitHub shows this picture when a link to the repository is shared (Telegram, Reddit, forums).
It is uploaded by hand: repository Settings -> General -> Social preview (no API for it).

A transmission as a receiver's waterfall shows it becomes, packet by packet, the picture it carries.
No screenshot in it: those grow old with every new interface. The signal is real: the beginning of
air-bpsk (the pilot tone, the preamble, the OFDM block), 0-9 kHz upwards, time to the right.

Run from the repository root:  python docs/design/make_social_preview.py
Needs Pillow, numpy, the phonon package (its core makes the signal) and Windows' Bahnschrift.
"""
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "docs/design/social_preview.png"
W, H, K = 1280, 640, 2                       # drawn twice as large, then made smaller
PHOSPHOR = np.array([92, 255, 142.0])        # the icon's
DARK = np.array([4, 13, 9.0])
FG, DIM = (238, 250, 242), (150, 184, 163)
rng = np.random.default_rng(7)


def scene(w: int, h: int) -> np.ndarray:
    """An evening in the mountains with a radio mast: drawn here, so it is nobody's photo."""
    y, x = np.mgrid[0:h, 0:w].astype(float)
    y, x = y / h, x / h
    sky = np.array([[18, 28, 74], [92, 52, 128], [236, 98, 96], [255, 184, 92]], float)
    t = np.clip(y / 0.72, 0, 1) * 3
    i = np.minimum(t.astype(int), 2)
    img = sky[i] + (sky[i + 1] - sky[i]) * (t - i)[..., None]
    sx, sy = 0.52, 0.50
    r = np.hypot(x - sx, y - sy)
    img += np.exp(-(r / 0.16) ** 2)[..., None] * np.array([90, 70, 30.0])
    img = np.where((r < 0.075)[..., None], [255, 240, 196], img)
    for sx1, sy1 in rng.uniform([0, 0], [w / h, 0.26], (70, 2)):
        a = np.exp(-(np.hypot(x - sx1, y - sy1) / 0.0022) ** 2)[..., None]
        img = img * (1 - a) + 235 * a
    xs = np.arange(w) / h
    for base, amp, seed, near, far in [(0.60, 0.13, 1, (112, 62, 116), (196, 98, 110)), (0.72, 0.12, 5, (52, 38, 84), (96, 58, 104)), (0.86, 0.09, 9, (14, 20, 42), (28, 32, 60))]:
        g = np.random.default_rng(seed)
        ridge = np.full(w, base)
        for o in range(1, 8):
            pts = g.uniform(-1, 1, int(3 * 2 ** o) + 2)
            ridge += amp / 1.75 ** o * np.interp(xs * 2 ** o * 1.3, np.arange(len(pts)), pts)
        d = np.clip((y - ridge) / 0.25, 0, 1)[..., None]
        img = np.where((y > ridge)[..., None], np.array(far) * (1 - d) + np.array(near) * d, img)
    im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8))
    d = ImageDraw.Draw(im)
    mx, top, foot = 0.655 * h, 0.36 * h, 0.86 * h
    ink, lw = (10, 14, 32), max(2, h // 240)
    half = lambda v: h * (0.004 + 0.032 * (v - top) / (foot - top))
    d.line([(mx, top - 0.07 * h), (mx, top)], fill=ink, width=lw)
    for s in (-1, 1): d.line([(mx + s * half(top), top), (mx + s * half(foot), foot)], fill=ink, width=lw)
    vs = np.linspace(top, foot, 12)
    for a, b in zip(vs, vs[1:]):
        d.line([(mx - half(a), a), (mx + half(b), b)], fill=ink, width=max(1, lw // 2))
        d.line([(mx + half(a), a), (mx - half(b), b)], fill=ink, width=max(1, lw // 2))
    d.ellipse([mx - 0.007 * h, top - 0.083 * h, mx + 0.007 * h, top - 0.069 * h], fill=(255, 84, 72))
    return np.asarray(im, float)


def spectrum(w, h, f, t0, t1, lo, hi, n, rng_db):
    """0..1: the WAV's spectrum from t0 to t1 s, lo to hi Hz upwards."""
    with wave.open(str(f)) as v:
        rate, ch = v.getframerate(), v.getnchannels()
        x = np.frombuffer(v.readframes(int(rate * (t1 + 1))), np.int16).astype(float).reshape(-1, ch)[:, 0]
    pre = int(max(0, -t0) * rate) + n
    x = np.concatenate([np.zeros(pre), x, np.zeros(n)])
    at = np.linspace(t0 * rate, t1 * rate, w // 3).astype(int) + pre - n // 2
    N = 4 * n
    p = np.abs(np.fft.rfft(np.stack([x[a:a + n] * np.blackman(n) for a in at]), N, axis=1))[:, int(lo * N / rate): int(hi * N / rate)]
    db = 20 * np.log10(p.T[::-1] + 1e-9)
    db = np.clip((db - np.percentile(db, 99.95) + rng_db) / rng_db, 0, 1)
    return np.asarray(Image.fromarray((db * 255).astype(np.uint8)).resize((w, h), Image.BICUBIC), float) / 255


w, h = W * K, H * K
with tempfile.TemporaryDirectory() as tmp:
    f = Path(tmp) / "s.wav"
    subprocess.run([sys.executable, "tools/encode.py", "../samples/test_card.png", str(f), "--modem", "air-bpsk"], cwd=ROOT / "python", check=True, stdout=subprocess.DEVNULL)
    s = spectrum(w, h, f, -0.760, 2.193, 0, 9000, 2048, 40)
x = np.arange(w)[None, :] / w
img = DARK + (PHOSPHOR - DARK) * (s ** 1.35 * np.interp(x, [0, 0.28, 0.40, 0.51, 1], [0, 0.12, 0.6, 1, 1]))[..., None]
glow = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(5 * K))
img = np.clip(img + 0.35 * np.asarray(glow, float), 0, 255)

# the picture's packets: none on the left, all on the right
cell = 32 * K
pw = int(w * 0.44)
pic = scene(pw, h)
x0 = w - pw
grid = np.zeros((h, w))
for r in range(h // cell):
    for c in range(x0 // cell, w // cell + 1):
        u = (c * cell - x0) / pw
        if rng.uniform() < np.clip((u - 0.02) / 0.60, 0, 1) ** 1.25: grid[r * cell:(r + 1) * cell, c * cell:(c + 1) * cell] = 1
full = np.zeros((h, w, 3))
full[:, x0:] = pic
img = np.where(grid[..., None] > 0, full, img)
im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8))

# the words' ground
shade = np.interp(np.arange(w) / w, [0, 0.36, 0.50], [0.45, 0.35, 0])
im = Image.fromarray((np.asarray(im, float) * (1 - shade[None, :, None]) + DARK * shade[None, :, None]).astype(np.uint8))
d = ImageDraw.Draw(im)


def font(size: int, weight: str) -> ImageFont.FreeTypeFont:
    f = ImageFont.truetype("C:/Windows/Fonts/bahnschrift.ttf", size * K)
    f.set_variation_by_name(weight)
    return f


def text(xy, t, size, weight, fill):
    d.text((xy[0] * K, xy[1] * K), t, font=font(size, weight), fill=fill, anchor="ls")


icon = Image.open(ROOT / "docs/design/icon/phonon_full.png").convert("RGBA").resize((112 * K, 112 * K), Image.LANCZOS)
im.paste(icon, (64 * K, 92 * K), icon)
text((198, 178), "Phonon", 96, "Bold", FG)
text((64, 300), "Pictures, files", 58, "SemiBold", FG)
text((64, 366), "and chat by sound", 58, "SemiBold", tuple(int(v) for v in PHOSPHOR))
text((64, 436), "By radio, or from speaker to microphone.", 29, "Regular", DIM)
text((64, 476), "No internet, no mobile network.", 29, "Regular", DIM)
text((64, 566), "Android  \u00b7  Windows  \u00b7  open source", 27, "SemiBold", FG)
im.resize((W, H), Image.LANCZOS).save(OUT, optimize=True)
print(OUT, OUT.stat().st_size // 1024, "kB")
