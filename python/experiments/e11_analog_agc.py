"""E11: does a radio's AGC spoil the analog picture? (outside review, 2026-11-26)

The analog modems (imgsound/analog.py) send the picture's DCT coefficients as
carrier amplitudes. A receiver's AGC changes the gain with the signal's own
peaks (fast attack, slow release), so the received amplitudes no longer match
what was sent: the review's worry was brightness / contrast errors. The
receiver estimates each carrier's gain from training symbols, so slow gain
changes should be followed; fast ones within a block might not.

channel.ChannelModel.agc = (attack s, release s) on an SSB channel
(300-2700 Hz) and on HF moderate fading, for narrow-analog (PSNR of the
received picture against the transmitter's own preview) and, as a control,
the digital narrow-qpsk (decoded or not).

Run from python/:
    & $py experiments/e11_analog_agc.py               # ~5-10 min on 16 cores
Result: console table and out/e11/e11_analog_agc.txt (out/ is not in git).
"""

import argparse
import dataclasses
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from imgsound import analog, channel, image_codec, pipeline  # noqa: E402

FS = 48000
ROOT = Path(__file__).resolve().parents[2]
CARD = ROOT / "samples" / "test_card.png"
SNRS = [5, 10, 15, 20, 30]
AGCS = {"no AGC": None, "AGC fast (2 ms / 0.1 s)": (0.002, 0.1),
        "AGC slow (10 ms / 1 s)": (0.01, 1.0)}
CHANNELS = ["ssb", "hf_moderate"]
MODEMS = ["narrow-analog", "narrow-qpsk"]


def trial(ch, agc_name, mod, snr, seed):
    model = dataclasses.replace(channel.MODELS[ch], clock_ppm=30, agc=AGCS[agc_name])
    p = pipeline.ProtocolParams(modem=mod)
    if analog.is_analog(mod):
        sig, layout, preview = analog.transmit(CARD, (320, 240), False, 50, p)
    else:
        layout, objs = image_codec.encode_layers(CARD, "whole", (320, 240), 50)
        sig = pipeline.transmit_objects(objs, layout, params=p)
        preview = image_codec.decode_image(objs[0])
    rng = np.random.default_rng(seed)
    x = np.concatenate([np.zeros(FS // 2), sig, np.zeros(FS // 2)])
    y = channel.simulate(x, model, FS, snr, rng)
    try:
        r = pipeline.receive(y)
        pic = image_codec.decode_image(r.objects[0]) if r.objects.get(0) else None
    except pipeline.ReceiveError:
        pic = None
    q = image_codec.psnr(preview, pic) if pic is not None else None
    return ch, agc_name, mod, snr, q


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--trials", type=int, default=3)
    args = ap.parse_args()
    jobs = [(c, a, m, s, 100 * t + 9) for c in CHANNELS for a in AGCS for m in MODEMS
            for s in SNRS for t in range(args.trials)]
    workers = max(1, (os.cpu_count() or 2) - 1)
    print(f"{len(jobs)} transmissions, {workers} processes. Expected: 5-10 min.", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(trial, *j) for j in jobs]
        for i, f in enumerate(as_completed(futs), 1):
            c, a, m, s, q = f.result()
            res.setdefault((c, a, m), {}).setdefault(s, []).append(q)
            if i % 30 == 0 or i == len(jobs):
                el = time.time() - t0
                print(f"[{i}/{len(jobs)}] {el:4.0f} s, ~{el / i * (len(jobs) - i):4.0f} s left", flush=True)
    lines = [f"E11 analog picture under receiver AGC ({time.strftime('%Y-%m-%d %H:%M')}): "
             f"{args.trials} trials per point, 30 ppm. Cells: mean PSNR (dB) of the received "
             "picture vs the transmitter's preview; '-' = nothing; digital: picture or '-'.", ""]
    lines.append(f"{'channel / AGC / modem':52}" + "".join(f"{s:>9g}" for s in SNRS))
    for c in CHANNELS:
        for a in AGCS:
            for m in MODEMS:
                cells = []
                for s in SNRS:
                    qs = [q for q in res[(c, a, m)][s] if q is not None]
                    n = len(res[(c, a, m)][s])
                    cells.append(f"{np.mean(qs):5.1f}" + (f"({len(qs)}/{n})" if len(qs) < n else "")
                                 if qs else "-")
                lines.append(f"{c + ' / ' + a + ' / ' + m:52}" + "".join(f"{x:>9}" for x in cells))
    text = "\n".join(lines)
    print("\n" + text)
    dest = ROOT / "out" / "e11"
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "e11_analog_agc.txt").write_text(text + "\n", encoding="utf-8")
    print(f"\nwritten {dest / 'e11_analog_agc.txt'} ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
