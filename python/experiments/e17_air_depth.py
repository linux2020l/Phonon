"""E17 (REVIEW-2026-11-26, D3): does a deeper interleaving depth let the air modes ride
out short dropouts (a notification sound, a hand over the mic: ~0.3 s)?

A codeword is spread over one block. air-16qam's default block (depth 24) is 11 OFDM
symbols = 1.1 s: a 0.3 s dropout erases ~27 % of every codeword's bits, beyond rate 2/3.
At depth 72 a block is ~3.2 s and the same dropout erases ~9 %. A long dropout (1 s) then
hits more codewords. The format already allows any depth (header byte): this is policy.

Channel: AWGN at an SNR the modem decodes cleanly + dropouts (Poisson, fixed length)
+ 30 ppm clock. Payload 20 kB (raw layout), default FEC and repair (20 %).
Measures, per (modem, depth, dropouts): pictures complete, codewords lost, airtime.
Results in DESIGN E17 were measured before E19 (modem_ofdm.DROPOUT_WEIGHTING "off");
the default is now "noise", so a rerun gives E19's numbers.

    python experiments/e17_air_depth.py            # ~18 min on 16 cores -> out/e17/
"""
import json
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from imgsound import channel, pipeline  # noqa: E402

OUT = Path(__file__).resolve().parents[2] / "out" / "e17"
MODEMS = {"air-qpsk": 12.0, "air-16qam": 22.0}           # SNR (dB, 3 kHz) of the test
FACTORS = (1, 2, 3, 4)                                   # x the default depth
DROPS = {"none": None, "0.3 s x 0.2/s": (0.2, 0.3), "0.3 s x 0.5/s": (0.5, 0.3),
         "1 s x 0.1/s": (0.1, 1.0)}
TRIALS = 8
PAYLOAD = 20_000


def trial(args):
    modem, depth, drop, seed = args
    params = pipeline.ProtocolParams(modem=modem, interleave_depth=depth)
    payload = np.random.default_rng(seed).bytes(PAYLOAD)
    tx = pipeline.transmit(payload, params=params)
    model = channel.ChannelModel("e17", dropouts=DROPS[drop], clock_ppm=30.0)
    rx = channel.simulate(tx, model, 48000, MODEMS[modem], np.random.default_rng(seed + 1))
    try:
        r = pipeline.receive(rx)
        ok, lost, total = r.ok, r.codewords_failed, r.codewords_total
    except pipeline.ReceiveError:
        ok, lost, total = False, 1, 1
    return modem, depth, drop, ok, lost, total, len(tx) / 48000


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    jobs = []
    for modem in MODEMS:
        d0 = pipeline.default_depth(modem, pipeline.default_fec(modem))
        for f in FACTORS:
            for drop in DROPS:
                for t in range(TRIALS):
                    jobs.append((modem, d0 * f, drop, 1000 + 17 * t))
    print(f"E17: {len(jobs)} trials on all cores (expected ~18 min on 16 cores)")
    t0 = time.time()
    rows = {}
    with ProcessPoolExecutor() as pool:
        for i, (modem, depth, drop, ok, lost, total, air) in enumerate(pool.map(trial, jobs)):
            r = rows.setdefault((modem, depth, drop), [0, 0, 0, 0, air])
            r[0] += ok
            r[1] += lost
            r[2] += total
            r[3] += 1
            if (i + 1) % 32 == 0:
                el = time.time() - t0
                print(f"  {i + 1}/{len(jobs)}  {el:.0f} s, ~{el / (i + 1) * (len(jobs) - i - 1):.0f} s left")
    print(f"\n{'modem':10} {'depth':>5} {'block s':>7} {'dropouts':14} {'complete':>9} "
          f"{'cw lost':>8} {'airtime s':>9}")
    table = []
    for (modem, depth, drop), (ok, lost, total, n, air) in sorted(rows.items()):
        p = pipeline.ProtocolParams(modem=modem, interleave_depth=depth)
        print(f"{modem:10} {depth:5d} {p.block_samples / 48000:7.2f} {drop:14} "
              f"{ok:4d}/{n:<4d} {100 * lost / max(total, 1):7.1f}% {air:9.1f}")
        table.append(dict(modem=modem, depth=depth, block_s=p.block_samples / 48000, drop=drop,
                          complete=ok, trials=n, cw_lost_pct=100 * lost / max(total, 1),
                          airtime_s=air))
    (OUT / "e17.json").write_text(json.dumps(table, indent=1), encoding="utf-8")
    print(f"\n-> {OUT / 'e17.json'}  ({time.time() - t0:.0f} s)")


if __name__ == "__main__":
    main()
