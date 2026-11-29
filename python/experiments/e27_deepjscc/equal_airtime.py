"""E27 part 2: DeepJSCC (air_c16) vs our digital air modems and the analog line scan at
EQUAL AIRTIME, on the same simulated channels (experiment, PC only, ML venv).

The question (ROADMAP 19): is the learned analog modem worth having next to the digital
one? A digital transmission gives the whole WebP picture or (below its cliff) only what
arrived; DeepJSCC and the line scan always give a picture whose quality falls with the
SNR. At the same airtime, which gives the better picture at which SNR?

Systems, every one a complete transmission (silence, preamble, header, body):
  jscc            the trained air_c16 (C = 16: 1/96 of the picture's values); its airtime
                  T is fixed by the picture size and sets the budget for the others;
  air-qpsk/16qam/64qam xK   our digital modems (default FEC, 10 % repair, whole picture),
                  the best WebP quality whose transmission fits K * T (K = 1, 2, 4);
  scan xK         air-scan-analog with the best quality (% of DCT coefficients) fitting K * T.
Channels: ideal (AWGN), the measured rooms touching and 50 cm (out/hwtest/ir, E28), all
with a 30 ppm clock error. SNR: average power in 3 kHz (all systems are OFDM with the same
clipping, so the reference does not favour one of them).
Result: PSNR vs the original at --size (640x480 default). A failed reception counts with what a receiver
would show: a digital picture's received top rows (partial WebP) on grey, else mid-grey.

    $ml = "$env:USERPROFILE\\.venvs\\imgsound-ml\\Scripts\\python.exe"
    & $ml experiments/e27_deepjscc/equal_airtime.py            # plan + run -> out/e27/equal_airtime/
    & $ml experiments/e27_deepjscc/equal_airtime.py --quick    # 2 pictures, fewer SNRs (smoke test)
"""
from __future__ import annotations

import argparse
import csv
import io
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[1]))
ROOT = HERE.parents[2]
OUT = ROOT / "out" / "e27" / "equal_airtime"
DIV2K = Path(os.environ["USERPROFILE"]) / "datasets" / "div2k" / "DIV2K_valid_HR"
SIZE = (640, 480)
FS = 48000
DIGITAL = ["air-qpsk", "air-16qam", "air-64qam"]
BUDGETS = [1, 2, 4]
CHANNELS = ["ideal", "touch", "50cm"]


def pictures(n: int) -> list[tuple[str, Image.Image]]:
    """The test card + n-1 DIV2K validation photos, centre-cropped to 4:3, 640x480."""
    out = [("test_card", Image.open(ROOT / "samples" / "test_card.png").convert("RGB").resize(SIZE))]
    files = sorted(DIV2K.glob("*.png"))
    for f in files[:: max(1, len(files) // max(n - 1, 1))][: n - 1]:
        im = Image.open(f).convert("RGB")
        w, h = im.size
        cw, ch = min(w, h * 4 // 3), min(h, w * 3 // 4)
        l, t = (w - cw) // 2, (h - ch) // 2
        out.append((f.stem, im.crop((l, t, l + cw, t + ch)).resize(SIZE, Image.Resampling.LANCZOS)))
    return out


def channel_model(name):
    from phonon import channel
    if name == "ideal":
        return channel.MODELS["ideal"]
    return channel.measured_model(ROOT / "out" / "hwtest" / "ir" / f"pos_{name}_ir.wav")


# --- transmitters ----------------------------------------------------------------------

def tx_jscc(img: Image.Image, model):
    import live
    buf = io.BytesIO()
    img.save(buf, "PNG")
    buf.seek(0)
    sig, info = live.transmit(buf, model)
    return sig


def tx_digital(img, modem, quality):
    from phonon import image_codec, pipeline
    layout, objects = image_codec.encode_layers(img, "whole", SIZE, quality, None)
    p = pipeline.params_from_spec(modem)
    sig = pipeline.transmit_objects(objects, layout, params=p)
    return sig, image_codec.psnr(img, image_codec.decode_image(objects[0]))


def tx_scan(img, quality):
    from phonon import analog, pipeline
    sig, _, preview = analog.transmit(img, SIZE, False, quality, pipeline.ProtocolParams(modem="air-scan-analog"))
    return sig


def fit(make, budget_s, lo, hi):
    """The highest quality in [lo, hi] whose signal is at most budget_s long (bisection;
    the length grows with the quality). None if even lo does not fit."""
    if len(make(lo)[0]) / FS > budget_s:
        return None
    while lo < hi:
        mid = (lo + hi + 1) // 2
        if len(make(mid)[0]) / FS <= budget_s:
            lo = mid
        else:
            hi = mid - 1
    return lo


# --- receivers -------------------------------------------------------------------------

def grey():
    return Image.new("RGB", SIZE, (128, 128, 128))


def rx_digital(y):
    from phonon import image_codec, pipeline
    try:
        r = pipeline.receive(y)
    except Exception:
        return grey(), False
    pic = image_codec.compose(r.layout, r.objects, r.partial) if r.layout else None
    if pic is None or pic.image is None:
        return grey(), False
    im = pic.image.convert("RGB")
    if im.size != SIZE:
        im = im.resize(SIZE)
    return im, r.ok


def rx_scan(y):
    from phonon import pipeline
    try:
        r = pipeline.receive(y)
    except Exception:
        return grey(), False
    if not r.ok:
        return grey(), False
    return Image.open(io.BytesIO(r.objects[0])).convert("RGB").resize(SIZE), True


_MODEL = None


def rx_jscc(y):
    import live
    global _MODEL
    if _MODEL is None:
        _MODEL = live.load_model()
    try:
        layout, z, rel, snr, ppm = live.receive_values(y)
    except Exception:
        return grey(), False
    pic = live.decode(layout, z, rel, _MODEL)
    return Image.fromarray(pic).resize(SIZE), True


# --- one channel point (a worker) ------------------------------------------------------

def run_point(job):
    import torch
    torch.set_num_threads(1)
    from phonon import channel, image_codec
    name, img, chan, snr, seed, signals = job
    global SIZE
    SIZE = img.size
    model = channel_model(chan)
    rows = []
    for (system, budget), (sig, kind) in signals.items():
        rng = np.random.default_rng(seed)
        y = channel.simulate(sig, model, FS, snr, rng, "average")
        rx = {"jscc": rx_jscc, "digital": rx_digital, "scan": rx_scan}[kind](y)
        rows.append(dict(picture=name, channel=chan, snr=snr, system=system, budget=budget,
                         airtime=round(len(sig) / FS, 2), ok=int(rx[1]),
                         psnr=round(image_codec.psnr(img, rx[0]), 2)))
    return rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pictures", type=int, default=5)
    ap.add_argument("--snrs", type=float, nargs="*", default=[5, 10, 15, 20, 25, 30, 40])
    ap.add_argument("--channels", nargs="*", default=CHANNELS)
    ap.add_argument("--quick", action="store_true")
    ap.add_argument("--size", default="640x480", help="WxH of every picture (4:3)")
    ap.add_argument("--model", default="air_c16", help="the DeepJSCC run under out/e27")
    ap.add_argument("--workers", type=int, default=max(1, (os.cpu_count() or 2) - 1))
    a = ap.parse_args()
    if a.quick:
        a.pictures, a.snrs = 2, [10, 25, 40]
    global SIZE, OUT
    SIZE = tuple(int(v) for v in a.size.split("x"))
    OUT = OUT / a.size if a.model == "air_c16" else OUT / f"{a.model}_{a.size}"
    os.environ["PHONON_JSCC_MODEL"] = a.model     # before live is imported, workers inherit it
    OUT.mkdir(parents=True, exist_ok=True)
    import live
    model = live.load_model()

    t0 = time.time()
    jobs, plan = [], []
    for pi, (name, img) in enumerate(pictures(a.pictures)):
        img.save(OUT / f"{name}.png")
        sig = tx_jscc(img, model)
        T = len(sig) / FS
        signals = {("jscc", 1): (sig, "jscc")}
        line = [f"{name}: jscc {T:.2f} s"]
        for k in BUDGETS:
            for modem in DIGITAL:
                q = fit(lambda q: tx_digital(img, modem, q), k * T, 1, 95)
                if q is None:
                    line.append(f"{modem} x{k}: no fit")
                    continue
                s, coded = tx_digital(img, modem, q)
                signals[(f"{modem} q{q} ({coded:.1f} dB)", k)] = (s, "digital")
                line.append(f"{modem} x{k}: q{q} {coded:.1f} dB")
            q = fit(lambda q: (tx_scan(img, q),), k * T, 1, 100)
            if q is None:
                line.append(f"scan x{k}: no fit")
            else:
                signals[(f"scan q{q}", k)] = (tx_scan(img, q), "scan")
                line.append(f"scan x{k}: q{q}")
        plan.append("; ".join(line))
        for ci, chan in enumerate(a.channels):
            for si, snr in enumerate(a.snrs):
                jobs.append((name, img, chan, snr, 1000 * pi + 100 * ci + si, signals))
    print("\n".join(plan), flush=True)
    print(f"signals built in {time.time() - t0:.0f} s; {len(jobs)} channel points x "
          f"~{len(jobs[0][5])} systems on {a.workers} workers", flush=True)

    rows, t1 = [], time.time()
    with ProcessPoolExecutor(a.workers) as ex:
        for i, r in enumerate(ex.map(run_point, jobs), 1):
            rows += r
            el = time.time() - t1
            print(f"  {i}/{len(jobs)}  {el:.0f} s, ~{el / i * (len(jobs) - i):.0f} s left", flush=True)
    with open(OUT / "results.csv", "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    summary(rows, a.snrs, a.channels)


def summary(rows, snrs, channels):
    """Mean PSNR over the pictures per system and SNR, one table per channel and budget."""
    def family(s):
        return s.split(" q")[0]
    for chan in channels:
        for k in BUDGETS:
            fams = sorted({family(r["system"]) for r in rows if r["budget"] == k or r["system"] == "jscc"},
                          key=lambda s: (s != "jscc", s))
            print(f"\n{chan}, budget x{k} (jscc at x1): mean PSNR dB (complete / all)")
            print("| system | " + " | ".join(f"{s:g}" for s in snrs) + " |")
            print("|---" * (len(snrs) + 1) + "|")
            for fam in fams:
                cells = []
                for snr in snrs:
                    rs = [r for r in rows if r["channel"] == chan and r["snr"] == snr
                          and family(r["system"]) == fam and (r["budget"] == k or fam == "jscc")]
                    if rs:
                        cells.append(f"{np.mean([r['psnr'] for r in rs]):.1f} ({sum(r['ok'] for r in rs)}/{len(rs)})")
                    else:
                        cells.append("-")
                print(f"| {fam} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    main()
