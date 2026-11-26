"""E19 (after E17): erase the soft bits of the symbols inside a dropout.

E17 found that a deeper interleaving does NOT help the air modes ride out short dropouts:
it made things worse. The receiver already finds a muted symbol (its pilots below 0.4 x
the block's median level) and keeps it out of the channel average, but its soft bits
still go to the LDPC with their usual weight, as if they were good. modem_ofdm.
DROPOUT_WEIGHTING: "erase" sets them to 0 (the LDPC sees erasures, which a rate-2/3 code
can fill in; not enough: a symbol half inside a dropout passes the level test), "scale"
also lowers a partly hit symbol by its level^2, "noise" divides every symbol by its own
pilot scatter (the winner, now the default). Receiver only, no format change.

Same channel, payload, seeds and grid as E17 (whose numbers are the "off" column), for
depth factors 1-3.

    python experiments/e19_dropout_llr.py          # ~18 min on 16 cores -> out/e19/
"""
import json
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import e17_air_depth as e17  # noqa: E402
from imgsound import modem_ofdm, pipeline  # noqa: E402

OUT = Path(__file__).resolve().parents[2] / "out" / "e19"
VARIANTS = ("scale", "noise")
FACTORS = (1, 2, 3)


def trial(args):
    variant, modem, depth, drop, seed = args
    modem_ofdm.DROPOUT_WEIGHTING = variant          # this worker process only
    return (variant,) + e17.trial((modem, depth, drop, seed))


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    jobs = []
    for variant in VARIANTS:
        for modem in e17.MODEMS:
            d0 = pipeline.default_depth(modem, pipeline.default_fec(modem))
            for f in FACTORS:
                for drop in e17.DROPS:
                    for t in range(e17.TRIALS):
                        jobs.append((variant, modem, d0 * f, drop, 1000 + 17 * t))
    print(f"E19: {len(jobs)} trials on all cores (expected ~18 min on 16 cores)")
    t0 = time.time()
    rows = {}
    with ProcessPoolExecutor() as pool:
        for i, (variant, modem, depth, drop, ok, lost, total, air) in enumerate(pool.map(trial, jobs)):
            r = rows.setdefault((variant, modem, depth, drop), [0, 0, 0, 0])
            r[0] += ok
            r[1] += lost
            r[2] += total
            r[3] += 1
            if (i + 1) % 48 == 0:
                el = time.time() - t0
                print(f"  {i + 1}/{len(jobs)}  {el:.0f} s, ~{el / (i + 1) * (len(jobs) - i - 1):.0f} s left")
    print(f"\n{'variant':7} {'modem':10} {'depth':>5} {'dropouts':14} {'complete':>9} {'cw lost':>8}")
    table = []
    for (variant, modem, depth, drop), (ok, lost, total, n) in sorted(rows.items()):
        print(f"{variant:7} {modem:10} {depth:5d} {drop:14} {ok:4d}/{n:<4d} {100 * lost / max(total, 1):7.1f}%")
        table.append(dict(variant=variant, modem=modem, depth=depth, drop=drop, complete=ok,
                          trials=n, cw_lost_pct=100 * lost / max(total, 1)))
    (OUT / "e19.json").write_text(json.dumps(table, indent=1), encoding="utf-8")
    print(f"\n-> {OUT / 'e19.json'}  ({time.time() - t0:.0f} s)")


if __name__ == "__main__":
    main()
