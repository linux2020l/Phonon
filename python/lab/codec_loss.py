"""Picture codecs under lost symbols, at equal bytes (DESIGN E37 / E51).

The question: when a transmission ends before the fountain code completes the picture
(cut short, or symbols lost and no repair heard), what does each codec show? Every codec
gets the same byte budget (the bytes of AV1 in 4 strips at quality 60, the apps' default),
is cut into fountain symbols of the real size (156 bytes: narrow-16qam / air-16qam), and the
same symbols are lost for every codec. What the receiver shows is measured against the
original (PSNR on RGB; what is not known is mid-grey, as the apps show it).

Codecs:
- av1-4 / av1-1: codec 3 as sent today (4 strips / whole), shown by the core's own
  Assembler (core example av1_lab): each strip up to its first hole.
- av1-pre: a quarter-size AV1 thumbnail (PRE_SHARE of the bytes) first, then the picture
  in 4 strips with the rest: the exact rows of the picture, the thumbnail scaled up
  elsewhere once the thumbnail is complete.
- av1-pre-r: the same thumbnail as its own fountain object, padded to Kt symbols and sent
  with ceil(Kt * PRE_REPAIR) repair symbols before the picture: shown once any Kt of them
  arrived (the fountain's rare failures ignored).
- jpeg-rst: baseline JPEG (libjpeg via Pillow, 4:2:0) with a restart marker every RST_MCUS
  MCUs: an interval whose bytes all arrived decodes on its own (the DC predictor resets);
  a damaged one is grey. Assumes the receiver knows each interval's index (SSDV puts the
  MCU index in each packet; here the stream offset is known, RST n mod 8 is optimistic
  past 8 lost intervals). The header must arrive.
- j2k: JPEG 2000 (OpenJPEG; Pillow encodes, imagecodecs decodes), quality layers, LRCP:
  the receiver keeps the packets before the first hole (packet lengths from PLT) and
  decodes that prefix: the whole picture, coarser. The main header must arrive.
- jxl: JPEG XL (libjxl), whole or nothing here (the decoder used cannot show a prefix):
  only its quality at equal bytes.

Scenarios (symbols): cut short to 10..90 %; random loss 1..20 %; bursts (10 % lost, mean 4
symbols); 10 seeds for the random ones, the same symbols lost for every codec.

Needs: imagecodecs (pip; lab only), the core example built:
`cargo build --release -p phonon-core --example av1_lab` (core/).

Run (python/; ~2 min for 5 pictures):
`& $py lab/codec_loss.py PIC.png [PIC.png ...]`
Prints one table: mean PSNR shown per codec and scenario; files in ../out/codec_loss/.
"""

import io
import math
import os
import subprocess
import sys
from pathlib import Path

import imagecodecs
import numpy as np
from PIL import Image

SYMBOL = 156
QUALITY_AV1 = 60
RST_MCUS = 4
PRE_SHARE = float(os.environ.get("PRE_SHARE", 0.05))  # the thumbnail's share of the bytes
PRE_REPAIR = float(os.environ.get("PRE_REPAIR", 1.0))  # av1-pre-r: the thumbnail's repair symbols per source symbol
SEEDS = 10
CUTS = [0.1, 0.3, 0.5, 0.7, 0.9]
LOSSES = [0.01, 0.05, 0.1, 0.2]
OUT = Path(__file__).resolve().parents[2] / "out" / "codec_loss"
LAB = Path(os.environ.get("CARGO_TARGET_DIR", Path.home() / ".cargo-target" / "phonon")) / "release" / "examples" / "av1_lab.exe"


def psnr(a, b):
    m = np.mean((a.astype(np.float64) - b.astype(np.float64)) ** 2)
    return 10 * math.log10(255 ** 2 / max(m, 1e-9))


def search(make, budget, lo, hi, up=True, steps=10):
    """The largest output <= budget: make(q) grows with q when up, shrinks when not."""
    best = None
    for _ in range(steps):
        q = (lo + hi) / 2
        d = make(q)
        if len(d) <= budget:
            best = d
            lo, hi = (q, hi) if up else (lo, q)
        else:
            lo, hi = (lo, q) if up else (q, hi)
    return best if best is not None else make(lo if up else hi)


# ---- AV1 (the core) ----

def av1_encode(png, q, n, tag):
    p = OUT / f"{tag}.bin"
    subprocess.run([str(LAB), "encode", str(png), f"{q}", str(n), str(p)], check=True, capture_output=True)
    return p.read_bytes()


# ---- JPEG with restart markers ----

def jpeg_encode(img, q):
    b = io.BytesIO()
    img.save(b, "JPEG", quality=int(round(q)), restart_marker_blocks=RST_MCUS, optimize=True)
    return b.getvalue()


def jpeg_intervals(d):
    """(end of the header, [(start, end) of each restart interval, end past its RST]), from the full stream."""
    sos = d.find(b"\xff\xda")
    start = sos + 2 + int.from_bytes(d[sos + 2:sos + 4], "big")
    iv, i, s = [], start, start
    while i < len(d) - 1:
        if d[i] == 0xFF and (0xD0 <= d[i + 1] <= 0xD7 or d[i + 1] == 0xD9):
            iv.append((s, i + 2))
            s = i + 2
        i += 1
    return start, iv


def jpeg_show(d, known, full, w, h):
    head, iv = jpeg_intervals(d)
    if not known[:head].all():
        return np.full_like(full, 128)
    out = full.copy()
    mcus_x = math.ceil(w / 16)
    for k, (s, e) in enumerate(iv):
        if known[s:e].all():
            continue
        for m in range(k * RST_MCUS, (k + 1) * RST_MCUS):
            y, x = divmod(m, mcus_x)
            out[y * 16:(y + 1) * 16, x * 16:(x + 1) * 16] = 128
    return out


# ---- JPEG 2000 ----

def j2k_encode(img, rate):
    b = io.BytesIO()
    img.save(b, "JPEG2000", no_jp2=True, quality_mode="rates", irreversible=True, progression="LRCP", plt=True,
             quality_layers=[rate * 16, rate * 8, rate * 4, rate * 2, rate])
    return b.getvalue()


def j2k_show(d, known, w, h):
    sot = d.find(b"\xff\x90")
    sod = d.find(b"\xff\x93", sot)
    first = min(np.flatnonzero(~known), default=len(d))
    if first < sod + 2:
        return np.full((h, w, 3), 128, np.uint8)
    lens, i = [], sot
    while (i := d.find(b"\xff\x58", i, sod)) >= 0:
        ln, v = int.from_bytes(d[i + 2:i + 4], "big"), 0
        for byte in d[i + 5:i + 2 + ln]:
            v = (v << 7) | (byte & 0x7F)
            if not byte & 0x80:
                lens.append(v)
                v = 0
        i += 2 + ln
    end = sod + 2
    for ln in lens:
        if end + ln > first:
            break
        end += ln
    if end == sod + 2:  # not one whole packet
        return np.full((h, w, 3), 128, np.uint8)
    b = bytearray(d[:end])
    b[sot + 6:sot + 10] = b"\0\0\0\0"  # Psot = 0: the tile-part runs to the end
    try:
        return imagecodecs.jpeg2k_decode(bytes(b) + b"\xff\xd9")
    except imagecodecs.Jpeg2kError:
        J2K_FAILS[0] += 1
        return np.full((h, w, 3), 128, np.uint8)


J2K_FAILS = [0]


# ---- scenarios ----

def masks(k):
    """[(scenario, seed or None, symbols known)] for a stream of k symbols; the same symbols for every codec."""
    out = []
    for f in CUTS:
        m = np.zeros(k, bool)
        m[:round(f * k)] = True
        out.append((f"cut {f:.0%}", None, m))
    for p in LOSSES:
        for s in range(SEEDS):
            out.append((f"loss {p:.0%}", s, np.random.default_rng(1000 + s).random(4096)[:k] >= p))
    for s in range(SEEDS):
        r, m, lost = np.random.default_rng(2000 + s), np.ones(4096, bool), False
        for i in range(4096):  # Gilbert: mean burst 4 symbols, 10 % lost
            lost = r.random() < (0.75 if lost else 0.1 / 0.9 * 0.25)
            m[i] = not lost
        out.append(("bursts 10%", s, m[:k]))
    return out


def bytes_known(sym, n):
    return np.repeat(sym, SYMBOL)[:n] if len(sym) * SYMBOL >= n else np.zeros(n, bool)


def main():
    pics = [Path(p) for p in sys.argv[1:]]
    assert pics, "give PNG pictures"
    assert LAB.exists(), f"build the core example first: {LAB}"
    OUT.mkdir(parents=True, exist_ok=True)
    codecs = ["av1-4", "av1-1", "av1-pre", "av1-pre-r", "jpeg-rst", "j2k", "jxl"]
    rows = {}  # (scenario, codec) -> [psnr]
    jobs, pending = [], []

    def av1_job(stream_path, known, w, h, n, tag):
        """Queue the core's Assembler on (stream, known); returns the output file: RGB + exact rows."""
        (OUT / f"{tag}.mask").write_bytes(known.astype(np.uint8).tobytes())
        jobs.append("\t".join([str(stream_path), str(OUT / f"{tag}.mask"), str(w), str(h), str(n), str(OUT / f"{tag}.rgb")]))
        return OUT / f"{tag}.rgb"

    def read_shown(f, w, h):
        b = f.read_bytes()
        return np.frombuffer(b[:w * h * 3], np.uint8).reshape(h, w, 3), np.frombuffer(b[w * h * 3:], np.uint8) != 0

    for pi, png in enumerate(pics):
        img = Image.open(png).convert("RGB")
        a = np.asarray(img)
        h, w = a.shape[:2]
        av4 = av1_encode(png, QUALITY_AV1, 4, f"p{pi}_av1-4")
        budget = len(av4)
        # av1-pre: a quarter-size AV1 thumbnail (~PRE_SHARE of the bytes) sent first, then
        # the picture in 4 strips with the rest; shown: the exact rows of the picture, the
        # thumbnail scaled up elsewhere once it is complete.
        tw, th = w // 4, h // 4
        img.resize((tw, th), Image.LANCZOS).save(OUT / f"p{pi}_thumb.png")
        thumb = search(lambda q: av1_encode(OUT / f"p{pi}_thumb.png", q, 1, f"p{pi}_thumb"), PRE_SHARE * budget, 1, 100, steps=8)
        (OUT / f"p{pi}_thumb.bin").write_bytes(thumb)
        main4 = search(lambda q: av1_encode(png, q, 4, f"p{pi}_main"), budget - len(thumb), 1, 100, steps=8)
        (OUT / f"p{pi}_main.bin").write_bytes(main4)
        kt = math.ceil(len(thumb) / SYMBOL)
        main_r = search(lambda q: av1_encode(png, q, 4, f"p{pi}_mainr"), budget - (kt + math.ceil(kt * PRE_REPAIR)) * SYMBOL,
                        1, 100, steps=8)
        (OUT / f"p{pi}_mainr.bin").write_bytes(main_r)
        streams = {
            "av1-4": av4,
            "av1-1": search(lambda q: av1_encode(png, q, 1, f"p{pi}_av1-1"), budget, 1, 100, steps=8),
            "av1-pre": thumb + main4,
            # its symbols: the thumbnail padded to Kt symbols, R repair, then the picture
            "av1-pre-r": bytes(SYMBOL * (kt + math.ceil(kt * PRE_REPAIR))) + main_r,
            "jpeg-rst": search(lambda q: jpeg_encode(img, q), budget, 1, 95),
            "j2k": search(lambda r: j2k_encode(img, r), budget, 2, 400, up=False),
            "jxl": search(lambda dist: imagecodecs.jpegxl_encode(a, distance=dist, effort=7), budget, 0.1, 15, up=False),
        }
        (OUT / f"p{pi}_av1-1.bin").write_bytes(streams["av1-1"])
        full_jpeg = np.asarray(Image.open(io.BytesIO(streams["jpeg-rst"])).convert("RGB"))
        print(f"{png.name}: budget {budget} B; " + ", ".join(
            f"{c} {len(s)} B" for c, s in streams.items()) + f" (thumbnail {len(thumb)} B)", flush=True)
        for c in codecs:
            k = math.ceil(len(streams[c]) / SYMBOL)
            for scen, seed, sym in [("whole", None, np.ones(k, bool))] + masks(k):
                known = bytes_known(sym, len(streams[c]))
                key = (scen, c)
                d = streams[c]
                tag = f"p{pi}_{c}_{scen.replace(' ', '_').replace('%', '')}_{seed}"
                if c in ("av1-4", "av1-1"):
                    f = av1_job(OUT / f"p{pi}_{c}.bin", known, w, h, int(c[-1]), tag)
                    pending.append((key, a, lambda f=f, w=w, h=h: read_shown(f, w, h)[0]))
                    continue
                if c == "av1-pre":
                    t = len(thumb)
                    fm = av1_job(OUT / f"p{pi}_main.bin", known[t:], w, h, 4, tag)
                    ft = av1_job(OUT / f"p{pi}_thumb.bin", np.ones(t, bool), tw, th, 1, tag + "_t") if known[:t].all() else None

                    def pre(fm=fm, ft=ft, w=w, h=h, tw=tw, th=th):
                        rgb, exact = read_shown(fm, w, h)
                        if ft is None:
                            return rgb
                        up = np.asarray(Image.fromarray(read_shown(ft, tw, th)[0]).resize((w, h), Image.BICUBIC))
                        return np.where(exact[:, None, None], rgb, up)
                    pending.append((key, a, pre))
                    continue
                if c == "av1-pre-r":
                    # thumbnail as its own object: Kt source + R repair symbols first, then the picture
                    kt = math.ceil(len(thumb) / SYMBOL)
                    r = math.ceil(kt * PRE_REPAIR)
                    t_ok = sym[:kt + r].sum() >= kt  # any Kt of its symbols (fountain; 2^-m failures ignored)
                    fm = av1_job(OUT / f"p{pi}_mainr.bin", bytes_known(sym[kt + r:], len(main_r)), w, h, 4, tag)
                    ft = av1_job(OUT / f"p{pi}_thumb.bin", np.ones(len(thumb), bool), tw, th, 1, tag + "_t") if t_ok else None

                    def pre_r(fm=fm, ft=ft, w=w, h=h, tw=tw, th=th):
                        rgb, exact = read_shown(fm, w, h)
                        if ft is None:
                            return rgb
                        up = np.asarray(Image.fromarray(read_shown(ft, tw, th)[0]).resize((w, h), Image.BICUBIC))
                        return np.where(exact[:, None, None], rgb, up)
                    pending.append((key, a, pre_r))
                    continue
                if c == "jpeg-rst":
                    shown = jpeg_show(d, known, full_jpeg, w, h)
                elif c == "j2k":
                    shown = j2k_show(d, known, w, h)
                else:
                    shown = imagecodecs.jpegxl_decode(d) if known.all() else np.full_like(a, 128)
                rows.setdefault(key, []).append(psnr(shown, a))
    (OUT / "jobs.txt").write_text("\n".join(jobs) + "\n")
    subprocess.run([str(LAB), "show", str(OUT / "jobs.txt")], check=True)
    for key, a, shown in pending:
        rows.setdefault(key, []).append(psnr(shown(), a))
    for f in [*OUT.glob("*.mask"), *OUT.glob("*.rgb")]:
        f.unlink()
    scens = list(dict.fromkeys(s for s, _ in rows))
    print(f"\nmean PSNR shown (dB), {len(pics)} pictures, symbol {SYMBOL} B, equal bytes; "
          f"j2k prefixes OpenJPEG refused: {J2K_FAILS[0]}")
    print(f"{'scenario':12}" + "".join(f"{c:>10}" for c in codecs))
    for s in scens:
        print(f"{s:12}" + "".join(f"{np.mean(rows[(s, c)]):10.2f}" for c in codecs))


if __name__ == "__main__":
    main()
