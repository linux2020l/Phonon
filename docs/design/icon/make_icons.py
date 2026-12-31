"""Phonon's icon: an oscilloscope screen with a QAM constellation and a pulse.

Styles from one geometry (the author's favourites, 2026-11-28):
  full   (D4 "retro monitor"): dark phosphor screen, scanlines and noise in the BACKGROUND
         only; a clean glowing pulse and a 16QAM constellation (4 x 4) in front.
  line   (D "outline"): a ring, a dotted crosshair, the pulse and the 16 dots, one colour,
         no texture: Android's monochrome (themed) icon.
  small  for 16-32 px (taskbar, title bar): 4 big dots (QPSK) and a thick pulse, no ring,
         no texture: 16 dots cannot be told apart at that size.

Colours: LOOKS, the app's themes (Theme.kt, enum Look, the same names). The first is Phonon's own: the logo, the
installer, the shortcut. The user chooses the look, and "detailed" (the styles above by size) or "simple" (the
small style alone, at every size).

The pulse is a raised cosine (the pulse shape modems filter their symbols with): a wide main
lobe that passes over the inner dots of the 16QAM grid (like a live trace over the
constellation) and never touches the outer ones (checked below).

Writes, from the same numbers (Pillow + numpy; no SVG renderer needed):
  here:     phonon_full.svg / .png, phonon_line.svg / .png, phonon_small.svg / .png (vector
            sources and previews), preview_sizes.png (every style at 256 ... 16 px)
  Android:  apps/app/src/main/res: mipmap-*/ic_launcher.png (legacy), the adaptive icon
            (mipmap-*/ic_launcher_background.png + _foreground.png, the foreground inside the
            66/108 safe zone; mipmap-anydpi-v26/ic_launcher.xml), drawable/ic_launcher_monochrome.xml
            (Android 13+ themed icons: the line style) and drawable/ic_notify.xml (the
            notification's small icon: the small style); for the other looks and for "simple"
            ic_launcher_LOOK, ic_launcher_simple_LOOK (AndroidManifest.xml has an alias for each)
  PC:       apps/desktop/icon.ico (the installer's and the shortcut's icon: 16-32 px from
            the small style, 48-256 from the full one); apps/desktop/src/main/resources:
            phonon.png and icons/LOOK/ (the window's icon sets, full_N.png and small_N.png)
Run (from the repo root): python docs/design/icon/make_icons.py
"""
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).parent
ROOT = OUT.parents[2]
RES = ROOT / "apps" / "app" / "src" / "main" / "res"
PC = ROOT / "apps" / "desktop"
FG_K = 0.62                     # adaptive foreground / monochrome scale: the 66/108 safe zone
S = 1024                        # canvas
C = S / 2
# trace, glow, the screen's middle and edge, the plain tile, the screen's noise
LOOKS = {
    "phosphor": ((90, 255, 140), (40, 255, 110), (14, 44, 26), (3, 14, 9), (11, 21, 16), (4, 12, 6)),
    "xray": ((150, 214, 255), (60, 150, 255), (16, 46, 92), (3, 9, 24), (9, 20, 40), (4, 7, 12)),
    "amber": ((255, 184, 64), (255, 140, 20), (52, 32, 8), (16, 9, 2), (25, 17, 7), (11, 7, 3)),
    "plasma": ((226, 140, 255), (190, 60, 255), (48, 18, 66), (14, 5, 22), (24, 13, 32), (9, 4, 12)),
    "graphite": ((236, 240, 244), (150, 160, 172), (46, 50, 56), (14, 16, 18), (23, 25, 28), (8, 8, 8)),
}


def use(look):
    """What is drawn from here on is in this look's colours."""
    global PHOSPHOR, GLOW, BG_IN, BG_OUT, TILE, NOISE
    PHOSPHOR, GLOW, BG_IN, BG_OUT, TILE, NOISE = LOOKS[look]


use("phosphor")
RX = 230                        # tile corner radius


def rc(t, beta=0.5):
    """Raised-cosine pulse (sinc with roll-off beta)."""
    t = np.asarray(t, float)
    den = 1 - (2 * beta * t) ** 2
    safe = np.where(np.abs(den) < 1e-9, 1, den)
    return np.where(np.abs(den) < 1e-9, np.pi / 4 * np.sinc(1 / (2 * beta)), np.sinc(t) * np.cos(np.pi * beta * t) / safe)


# style geometry: dots (centre offsets in units), unit, dot radius, pulse (half span,
# time scale, height), trace width
STYLES = {
    "full": dict(levels=(-3, -1, 1, 3), unit=95, dot=26, span=420, s=136, a=300, w=22),
    "line": dict(levels=(-3, -1, 1, 3), unit=80, dot=25, span=360, s=114, a=255, w=29),
    "small": dict(levels=(-1, 1), unit=190, dot=72, span=400, s=95, a=300, w=66),
}


def dots(st, k=1.0):
    u = st["unit"]
    return [(C + i * u * k, C + j * u * k) for j in st["levels"] for i in st["levels"]]


def pulse(st, k=1.0, n=600):
    xs = np.linspace(-st["span"], st["span"], n)
    y = rc(xs / st["s"]) * np.cos(np.pi * xs / (2 * st["span"])) ** 0.5   # tails go flat
    return [(C + x * k, C - st["a"] * v * k) for x, v in zip(xs, y)]


def clearance(st):
    """Smallest gap (px) between the trace's edge and an OUTER dot's edge (the wide pulse
    may cross the inner ring of dots, like a real trace over the constellation; the author
    chose that over a narrow ECG-like pulse, 2026-11-28)."""
    p = np.array(pulse(st, n=4000))
    m = max(st["levels"])
    outer = [(C + i * st["unit"], C + j * st["unit"]) for j in st["levels"] for i in st["levels"]
             if m in (abs(i), abs(j))]
    return min(np.min(np.hypot(p[:, 0] - x, p[:, 1] - y)) - st["dot"] - st["w"] / 2 for x, y in outer)


for _name, _st in STYLES.items():
    assert clearance(_st) > 6, (_name, clearance(_st))


# --- SVG ------------------------------------------------------------------------------------

def _path(points):
    return "M" + " L".join(f"{x:.1f},{y:.1f}" for x, y in points)


def _hex(c):
    return "#%02x%02x%02x" % c


def _shapes(st, colour, k=1.0):
    d = "".join(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{st["dot"] * k:.1f}"/>' for x, y in dots(st, k))
    return (f'<g fill="{colour}">{d}</g><path d="{_path(pulse(st, k))}" fill="none" stroke="{colour}" '
            f'stroke-width="{st["w"] * k:.1f}" stroke-linecap="round" stroke-linejoin="round"/>')


def svg_background(rx=RX):
    lines = "".join(f'<rect x="0" y="{y}" width="{S}" height="3" fill="#000" opacity="0.28"/>'
                    for y in range(0, S, 9))
    return f"""<defs>
  <radialGradient id="scr" cx="50%" cy="45%" r="70%">
    <stop offset="0" stop-color="{_hex(BG_IN)}"/><stop offset="1" stop-color="{_hex(BG_OUT)}"/></radialGradient>
  <filter id="noise"><feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="2" seed="7"/>
    <feColorMatrix values="0 0 0 0 0.35  0 0 0 0 1  0 0 0 0 0.5  0 0 0 0.16 0"/></filter>
  <clipPath id="tile"><rect width="{S}" height="{S}" rx="{rx}"/></clipPath>
</defs>
<g clip-path="url(#tile)">
  <rect width="{S}" height="{S}" fill="url(#scr)"/>
  <rect width="{S}" height="{S}" filter="url(#noise)"/>
  {lines}
  <path d="M{C},60 V{S - 60} M60,{C} H{S - 60}" stroke="{_hex(PHOSPHOR)}" stroke-width="3" opacity="0.22"/>
</g>"""


def svg_foreground(k=1.0):
    return f"""<defs><filter id="glow" x="-20%" y="-20%" width="140%" height="140%">
  <feGaussianBlur stdDeviation="{14 * k:.1f}" result="b"/>
  <feMerge><feMergeNode in="b"/><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter></defs>
<g filter="url(#glow)">{_shapes(STYLES["full"], _hex(PHOSPHOR), k)}</g>"""


def svg_line(colour="#5aff8c", k=1.0, tile=True):
    ring_r, w = 430 * k, 38 * k
    cross = (f'<path d="M{C},{C - ring_r + w} V{C + ring_r - w} M{C - ring_r + w},{C} H{C + ring_r - w}" '
             f'stroke="{colour}" stroke-width="{12 * k:.1f}" stroke-dasharray="0.1 {26 * k:.1f}" '
             f'stroke-linecap="round"/>')
    back = f'<rect width="{S}" height="{S}" rx="{RX}" fill="{_hex(TILE)}"/>' if tile else ""
    return (back + f'<circle cx="{C}" cy="{C}" r="{ring_r:.1f}" fill="none" stroke="{colour}" stroke-width="{w:.1f}"/>'
            + cross + _shapes(STYLES["line"], colour, k))


def svg_small():
    return f'<rect width="{S}" height="{S}" rx="{RX}" fill="{_hex(TILE)}"/>' + _shapes(STYLES["small"], _hex(PHOSPHOR))


def write_svg(name, body):
    (OUT / name).write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {S} {S}" '
                            f'width="{S}" height="{S}">\n{body}\n</svg>\n', encoding="utf-8")


# --- raster previews (Pillow, 4x supersampled) ---------------------------------------------------

SS = 4


def _canvas():
    return Image.new("RGBA", (S * SS, S * SS), (0, 0, 0, 0))


def _disc(d, x, y, r, colour):
    d.ellipse([(x - r) * SS, (y - r) * SS, (x + r) * SS, (y + r) * SS], fill=colour)


def _stroke(d, points, width, colour):
    """A smooth thick line: discs stamped along it (Pillow's wide polylines show joints)."""
    p = np.array(points)
    seg = np.hypot(*np.diff(p, axis=0).T)
    t = np.concatenate([[0], np.cumsum(seg)])
    for s in np.arange(0, t[-1], 1.0):
        _disc(d, np.interp(s, t, p[:, 0]), np.interp(s, t, p[:, 1]), width / 2, colour)


def _shapes_raster(d, st, colour, k=1.0):
    for x, y in dots(st, k):
        _disc(d, x, y, st["dot"] * k, colour)
    _stroke(d, pulse(st, k), st["w"] * k, colour)


def _mask():
    m = Image.new("L", (S * SS, S * SS), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, S * SS - 1, S * SS - 1], RX * SS, fill=255)
    return m


def raster_background():
    """The screen: gradient, noise and scanlines (background only), a faint crosshair."""
    n = S * SS
    yy, xx = np.mgrid[0:n, 0:n] / n
    r = np.clip(np.hypot(xx - 0.5, yy - 0.45) / 0.7, 0, 1)[..., None]
    img = np.array(BG_IN) * (1 - r) + np.array(BG_OUT) * r
    rng = np.random.default_rng(7)
    noise = rng.normal(0, 1, (n // 3 + 1, n // 3 + 1)).repeat(3, 0).repeat(3, 1)[:n, :n, None]
    img = img + noise * np.array(NOISE)                     # noise: background only
    img[(np.arange(n) // SS) % 9 < 3] *= 0.72                     # scanlines
    bg = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).convert("RGBA")
    d = ImageDraw.Draw(bg)
    faint = PHOSPHOR + (60,)
    d.line([(C * SS, 60 * SS), (C * SS, (S - 60) * SS)], fill=faint, width=3 * SS)
    d.line([(60 * SS, C * SS), ((S - 60) * SS, C * SS)], fill=faint, width=3 * SS)
    return bg


def raster_foreground(k=1.0):
    """The glowing trace and dots on a transparent canvas (supersampled size)."""
    fg = _canvas()
    _shapes_raster(ImageDraw.Draw(fg), STYLES["full"], PHOSPHOR, k)
    glow = fg.filter(ImageFilter.GaussianBlur(14 * k * SS))
    tint = Image.new("RGBA", fg.size, GLOW + (0,))
    tint.putalpha(glow.getchannel("A"))
    return Image.alpha_composite(Image.alpha_composite(tint, tint), fg)


def raster_full():
    out = Image.alpha_composite(raster_background(), raster_foreground())
    out.putalpha(_mask())
    return out.resize((S, S), Image.LANCZOS)


def raster_line(colour=None, tile=True):
    colour = colour or PHOSPHOR
    im = _canvas()
    d = ImageDraw.Draw(im)
    if tile:
        d.rounded_rectangle([0, 0, S * SS - 1, S * SS - 1], RX * SS, fill=TILE + (255,))
    ring_r, w = 430, 38
    d.ellipse([(C - ring_r) * SS, (C - ring_r) * SS, (C + ring_r) * SS, (C + ring_r) * SS], outline=colour, width=w * SS)
    for t in np.arange(C - ring_r + w, C + ring_r - w + 1, 26):
        for x, y in ((C, t), (t, C)):
            _disc(d, x, y, 6, colour)
    _shapes_raster(d, STYLES["line"], colour)
    return im.resize((S, S), Image.LANCZOS)


def raster_small():
    im = _canvas()
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([0, 0, S * SS - 1, S * SS - 1], RX * SS, fill=TILE + (255,))
    _shapes_raster(d, STYLES["small"], PHOSPHOR)
    return im.resize((S, S), Image.LANCZOS)


def preview(rows):
    sizes = [256, 128, 64, 48, 32, 24, 16]
    pad = 24
    w = sum(sizes) + pad * (len(sizes) + 1)
    band_h = len(rows) * (256 + pad) + pad
    sheet = Image.new("RGBA", (w, 2 * band_h), (0, 0, 0, 0))
    for band, bgc in enumerate([(236, 238, 240, 255), (28, 30, 34, 255)]):
        y0 = band * band_h
        ImageDraw.Draw(sheet).rectangle([0, y0, w, y0 + band_h], fill=bgc)
        for row, icon in enumerate(rows):
            x = pad
            for s in sizes:
                sheet.alpha_composite(icon.resize((s, s), Image.LANCZOS),
                                      (x, y0 + pad + row * (256 + pad) + (256 - s) // 2))
                x += s + pad
    return sheet


# --- Android vector drawables (plain shapes, so the themed / notification icons stay sharp) ---

def _circle(x, y, r):
    return f"M{x - r:.1f},{y:.1f}a{r:.1f},{r:.1f} 0 1,0 {2 * r:.1f},0a{r:.1f},{r:.1f} 0 1,0 {-2 * r:.1f},0Z"


def _vector(paths, dp):
    """A VectorDrawable on the 1024 canvas; paths = (pathData, fill or None, stroke width)."""
    body = []
    for data, fill, width in paths:
        paint = (f'android:fillColor="{fill}"' if width is None else
                 f'android:strokeColor="{fill}" android:strokeWidth="{width:.1f}" '
                 f'android:strokeLineCap="round" android:strokeLineJoin="round"')
        body.append(f'    <path {paint}\n        android:pathData="{data}" />')
    return (f'<?xml version="1.0" encoding="utf-8"?>\n<!-- Generated by docs/design/icon/make_icons.py: '
            f'do not edit by hand. -->\n<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
            f'    android:width="{dp}dp" android:height="{dp}dp"\n'
            f'    android:viewportWidth="{S}" android:viewportHeight="{S}">\n' + "\n".join(body) + "\n</vector>\n")


def _vector_shapes(st, colour, k=1.0):
    dts = "".join(_circle(x, y, st["dot"] * k) for x, y in dots(st, k))
    return [(dts, colour, None), (_path(pulse(st, k, n=160)), colour, st["w"] * k)]


def vector_monochrome():
    """The line style at the safe-zone scale; Android tints it with the theme's colour."""
    k, col = FG_K, "#FF000000"
    ring_r, w = 430 * k, 38 * k
    ticks = "".join(_circle(x, y, 6 * k) for t in np.arange(C - ring_r + w, C + ring_r - w + 1, 26 * k)
                    for x, y in ((C, t), (t, C)))
    return _vector([(_circle(C, C, ring_r), col, w), (ticks, col, None)] + _vector_shapes(STYLES["line"], col, k), 108)


def vector_notify():
    """The small style in white: the status bar shows only its shape."""
    return _vector(_vector_shapes(STYLES["small"], "#FFFFFFFF"), 24)


DENSITIES = {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}


def write_android(full):
    bg = raster_background().resize((S, S), Image.LANCZOS)
    fg = raster_foreground(FG_K).resize((S, S), Image.LANCZOS)
    for name, f in DENSITIES.items():
        d = RES / f"mipmap-{name}"
        d.mkdir(parents=True, exist_ok=True)
        full.resize((round(48 * f),) * 2, Image.LANCZOS).save(d / "ic_launcher.png")
        n = round(108 * f)
        bg.convert("RGB").resize((n, n), Image.LANCZOS).save(d / "ic_launcher_background.png")
        fg.resize((n, n), Image.LANCZOS).save(d / "ic_launcher_foreground.png")
    (RES / "mipmap-anydpi-v26").mkdir(exist_ok=True)
    (RES / "mipmap-anydpi-v26" / "ic_launcher.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n<!-- Generated by docs/design/icon/make_icons.py. -->\n'
        '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
        '    <background android:drawable="@mipmap/ic_launcher_background" />\n'
        '    <foreground android:drawable="@mipmap/ic_launcher_foreground" />\n'
        '    <monochrome android:drawable="@drawable/ic_launcher_monochrome" />\n'
        '</adaptive-icon>\n', encoding="utf-8")
    (RES / "drawable").mkdir(exist_ok=True)
    (RES / "drawable" / "ic_launcher_monochrome.xml").write_text(vector_monochrome(), encoding="utf-8")
    (RES / "drawable" / "ic_notify.xml").write_text(vector_notify(), encoding="utf-8")


ADAPTIVE = ('<?xml version="1.0" encoding="utf-8"?>\n<!-- Generated by docs/design/icon/make_icons.py. -->\n'
            '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
            '    <background android:drawable="{}" />\n    <foreground android:drawable="{}" />\n'
            '    <monochrome android:drawable="{}" />\n</adaptive-icon>\n')


def write_android_look(look, full, small):
    """The icons a user can choose beside the first: bitmaps of the highest density alone, Android makes the smaller ones."""
    big, xml, draw = RES / "mipmap-xxxhdpi", RES / "mipmap-anydpi-v26", RES / "drawable"
    small.resize((192, 192), Image.LANCZOS).save(big / f"ic_launcher_simple_{look}.png", optimize=True)
    (draw / f"ic_simple_{look}_bg.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n<!-- Generated by docs/design/icon/make_icons.py. -->\n'
        f'<shape xmlns:android="http://schemas.android.com/apk/res/android"><solid android:color="{_hex(TILE)}" /></shape>\n', encoding="utf-8")
    (draw / f"ic_simple_{look}_fg.xml").write_text(_vector(_vector_shapes(STYLES["small"], _hex(PHOSPHOR), FG_K), 108), encoding="utf-8")
    (xml / f"ic_launcher_simple_{look}.xml").write_text(
        ADAPTIVE.format(f"@drawable/ic_simple_{look}_bg", f"@drawable/ic_simple_{look}_fg", "@drawable/ic_simple_mono"), encoding="utf-8")
    if look == "phosphor":
        return
    full.resize((192, 192), Image.LANCZOS).save(big / f"ic_launcher_{look}.png", optimize=True)
    raster_background().resize((432, 432), Image.LANCZOS).convert("RGB").save(big / f"ic_launcher_{look}_background.webp", quality=92)   # (a PNG of the noise: 220 kB each)
    raster_foreground(FG_K).resize((432, 432), Image.LANCZOS).save(big / f"ic_launcher_{look}_foreground.png", optimize=True)
    (xml / f"ic_launcher_{look}.xml").write_text(
        ADAPTIVE.format(f"@mipmap/ic_launcher_{look}_background", f"@mipmap/ic_launcher_{look}_foreground", "@drawable/ic_launcher_monochrome"),
        encoding="utf-8")


def write_pc_look(look, full, small):
    """A window's icon set (title bar 16-24 px, taskbar 24-48 px by the display scale): Windows picks the nearest
    size, so the title bar gets the small style, sharp."""
    d = PC / "src" / "main" / "resources" / "icons" / look
    d.mkdir(parents=True, exist_ok=True)
    for s in (16, 20, 24, 32, 40, 48, 64, 128, 256):
        small.resize((s, s), Image.LANCZOS).save(d / f"small_{s}.png", optimize=True)
        if s > 40:
            full.resize((s, s), Image.LANCZOS).save(d / f"full_{s}.png", optimize=True)


def write_pc(full, small):
    """icon.ico: the small style where 16 dots would blur (16-32 px), the full one above."""
    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [(small if s <= 32 else full).resize((s, s), Image.LANCZOS) for s in sizes]
    frames[-1].save(PC / "icon.ico", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    res = PC / "src" / "main" / "resources"     # the Compose PC app's window icon
    res.mkdir(parents=True, exist_ok=True)
    frames[-1].save(res / "phonon.png")


if __name__ == "__main__":
    write_svg("phonon_full.svg", svg_background() + svg_foreground())
    write_svg("phonon_line.svg", svg_line())
    write_svg("phonon_small.svg", svg_small())
    full, line, small = raster_full(), raster_line(), raster_small()
    for name, im in (("full", full), ("line", line), ("small", small)):
        im.save(OUT / f"phonon_{name}.png")
    preview([full, line, small]).save(OUT / "preview_sizes.png")
    write_android(full)
    write_pc(full, small)
    (RES / "drawable" / "ic_simple_mono.xml").write_text(_vector(_vector_shapes(STYLES["small"], "#FF000000", FG_K), 108), encoding="utf-8")
    for look in LOOKS:
        use(look)
        full, small = raster_full(), raster_small()
        write_android_look(look, full, small)
        write_pc_look(look, full, small)
    print("clearance (px):", {k: round(clearance(v), 1) for k, v in STYLES.items()})
    print("written to", OUT, RES, PC)
