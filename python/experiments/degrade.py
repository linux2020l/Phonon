"""How does the received PICTURE degrade with SNR, per image mode (M7)?

Usage (from python/):
    python experiments/degrade.py [--image ../samples/test_card.png] [--channel fm]
                      [--modem narrow-qpsk] [--modes whole tiles hybrid]
                      [--snr 10 13 16 19 22] [--trials 4] [--snr-ref peak] [--ppm 30]
                      [--out ../out/sweeps/degrade]

For every mode and SNR it sends the real picture through the simulated channel
several times and reports:
    full      share of trials where the complete picture arrived
    shown     share of trials where SOMETHING was shown (preview or >= 1 tile)
    coverage  mean fraction of the picture area received in full detail
    PSNR      mean quality of what was shown vs the original (dB; higher = better,
              ~30+ dB looks fine, ~20 dB clearly degraded); trials with nothing
              shown are left out
It also writes <out>.png: a contact sheet of what the receiver actually showed
(first trial of every mode x SNR), and <out>.csv with the numbers.
"""

import argparse
import csv
import dataclasses
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

# The phonon package is one folder up (python/), as in the other experiments.
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from phonon import channel, image_codec, pipeline  # noqa: E402
from phonon.modem import MODEMS

SECONDS_PER_AIRTIME_SECOND = 0.03


def run(args):
    ref_img = image_codec._load(args.image, image_codec.DEFAULT_MAX_SIZE)
    model = channel.MODELS[args.channel]
    if args.ppm:
        model = dataclasses.replace(model, clock_ppm=args.ppm)
    params = pipeline.ProtocolParams(modem=args.modem)

    encoded = {m: image_codec.encode_layers(ref_img, m) for m in args.modes}
    airtime = {m: pipeline.airtime_objects(objs, lay, params) for m, (lay, objs) in encoded.items()}
    total = sum(airtime.values()) * len(args.snr) * args.trials
    print(f"Plan: {len(args.modes)} modes x {len(args.snr)} SNR x {args.trials} trials, "
          f"{total / 60:.0f} min of audio. Expected run time: "
          f"~{total * SECONDS_PER_AIRTIME_SECOND / 60:.1f} min", flush=True)
    for m in args.modes:
        lay, objs = encoded[m]
        print(f"  {m:7s} {sum(len(o) for o in objs):5d} bytes in {len(objs)} object(s), "
              f"{airtime[m]:.1f} s on air", flush=True)

    rows, sheet = [], {}
    t0 = time.time()
    for m in args.modes:
        layout, objs = encoded[m]
        tx = pipeline.transmit_objects(objs, layout, params=params)
        for snr in args.snr:
            rng = np.random.default_rng(int(snr * 10) + 7)
            full = shown = 0
            cov, psnrs = [], []
            for t in range(args.trials):
                rx = channel.simulate(tx, model, params.sample_rate, snr, rng, args.snr_ref)
                pic = None
                try:
                    r = pipeline.receive(rx)
                    pic = image_codec.compose(r.layout, r.objects)
                except pipeline.ReceiveError:
                    pass
                if pic is not None:
                    shown += 1
                    full += pic.complete
                    cov.append(pic.coverage)
                    psnrs.append(image_codec.psnr(ref_img, pic.image))
                else:
                    cov.append(0.0)
                if t == 0:
                    sheet[(m, snr)] = pic.image if pic is not None else None
            row = {"mode": m, "snr_db": snr, "airtime_s": round(airtime[m], 1),
                   "full": full / args.trials, "shown": shown / args.trials,
                   "coverage": float(np.mean(cov)),
                   "psnr_db": float(np.mean(psnrs)) if psnrs else float("nan")}
            rows.append(row)
            print(f"  {m:7s} SNR {snr:5.1f} dB: full {row['full']:4.0%}  shown {row['shown']:4.0%}  "
                  f"coverage {row['coverage']:4.0%}  PSNR {row['psnr_db']:5.1f} dB  "
                  f"[{time.time() - t0:.0f} s]", flush=True)
    return rows, sheet, ref_img


def contact_sheet(sheet, modes, snrs, ref_img, path: Path, title: str):
    w, h = ref_img.size
    pad, label_w, top = 6, 70, 34
    W = label_w + len(snrs) * (w + pad) + pad
    H = top + len(modes) * (h + pad) + pad
    img = Image.new("RGB", (W, H), (252, 252, 251))
    d = ImageDraw.Draw(img)
    d.text((pad, 4), title, fill=(82, 81, 78))
    for i, snr in enumerate(snrs):
        d.text((label_w + i * (w + pad) + w // 2 - 20, 18), f"{snr:g} dB", fill=(11, 11, 11))
    for j, m in enumerate(modes):
        y = top + j * (h + pad)
        d.text((pad, y + h // 2 - 6), m, fill=(11, 11, 11))
        for i, snr in enumerate(snrs):
            x = label_w + i * (w + pad)
            pic = sheet.get((m, snr))
            if pic is None:
                d.rectangle([x, y, x + w - 1, y + h - 1], outline=(195, 194, 183))
                d.text((x + w // 2 - 30, y + h // 2 - 6), "nothing", fill=(137, 135, 129))
            else:
                img.paste(pic, (x, y))
    img.save(path)


def main() -> int:
    ap = argparse.ArgumentParser(description="Picture quality vs SNR per image mode")
    ap.add_argument("--image", type=Path, default=Path("../samples/test_card.png"))
    ap.add_argument("--channel", choices=channel.SNR_MODELS, default="fm")
    ap.add_argument("--modem", choices=MODEMS, default="narrow-qpsk")
    ap.add_argument("--modes", nargs="+", choices=image_codec.MODES, default=list(image_codec.MODES))
    ap.add_argument("--snr", nargs="+", type=float, default=[10, 13, 16, 19, 22])
    ap.add_argument("--trials", type=int, default=4)
    ap.add_argument("--snr-ref", choices=["average", "peak"], default="peak")
    ap.add_argument("--ppm", type=float, default=30.0)
    ap.add_argument("--out", type=Path, default=Path("../out/sweeps/degrade"))
    args = ap.parse_args()

    t0 = time.time()
    rows, sheet, ref_img = run(args)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.with_suffix(".csv").open("w", newline="") as f:
        wr = csv.DictWriter(f, fieldnames=list(rows[0]))
        wr.writeheader()
        wr.writerows(rows)
    title = (f"{args.channel}, {args.modem}, SNR ({args.snr_ref} ref., 3 kHz), "
             f"{args.ppm:g} ppm - what the receiver shows (first trial)")
    contact_sheet(sheet, args.modes, args.snr, ref_img, args.out.with_suffix(".png"), title)
    print(f"Done in {time.time() - t0:.0f} s. Written: {args.out.with_suffix('.csv')}, "
          f"{args.out.with_suffix('.png')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
