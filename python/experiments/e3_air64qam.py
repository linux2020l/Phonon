"""Experiment E3 (DESIGN 6.1): air-64qam "turbo" vs air-16qam.

air-64qam is NOT part of the protocol: it has no modem id on air. This script
appends it to header.MODEM_IDS / modem.MODEMS inside its own process only, so
that pipeline.transmit / receive can be used unchanged.

Run from python/:
    & $py experiments/e3_air64qam.py            # ~3-5 min, prints a table
    & $py experiments/e3_air64qam.py --wav ../out/hwtest/e3_air64qam_left.wav
                                                # also writes a live-test file

Cells: effective kbit/s of payload (codewords lost %); "net" = no loss.
Channels: ideal + AWGN at several SNRs (average, 3 kHz), and the run-11 room
measured to 21 kHz: "good" (reflections after 0.5 ms 8 dB weaker, like the
decoded run-11/12 recordings) and "bad" (as measured). 30 ppm everywhere.
"""
import sys
from concurrent.futures import ProcessPoolExecutor
from dataclasses import replace
from itertools import product
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from imgsound import audio_io, channel, header, modem, pipeline  # noqa: E402

ROOT = HERE.parents[1]
FS = 48000
for name in ("air-64qam",):                   # in-process registration only
    if name not in header.MODEM_IDS:
        header.MODEM_IDS.append(name)
        modem.MODEMS.append(name)

MODES = [("air-16qam", "ldpc23"), ("air-16qam", "ldpc"),
         ("air-64qam", "ldpc23"), ("air-64qam", "ldpc")]
AIR_S = 20


def channels():
    h = channel.load_impulse_response(ROOT / "out" / "hwtest" / "ir" / "run11_ir.wav")
    good = h.copy()
    p0 = int(np.argmax(np.abs(h)))
    good[p0 + 24:] *= 10 ** (-8 / 20)
    ideal = channel.MODELS["ideal"]
    out = {f"ideal {snr} dB": (ideal, snr) for snr in (25, 30, 35, 40)}
    out["good room 40 dB"] = (replace(ideal, impulse_response=good), 40)
    out["bad room 40 dB"] = (replace(ideal, impulse_response=h), 40)
    return out


def job(args):
    (name, fec), ch_name, trial = args
    p = pipeline.ProtocolParams(modem=name, fec=fec)
    rate = {"ldpc": 7 / 8, "ldpc23": 2 / 3, "ldpc12": 1 / 2}[fec]
    n = int(p.m.bit_rate * AIR_S / 8 * rate * 0.8)
    rng = np.random.default_rng(100 + trial)
    payload = rng.integers(0, 256, n, dtype=np.uint8).tobytes()
    tx = pipeline.transmit(payload, params=p)
    model, snr = channels()[ch_name]
    y = channel.clock_offset(channel.simulate(tx, model, FS, snr_db=snr, rng=rng), 30)
    net = n * 8 / (len(tx) / FS) / 1000
    try:
        r = pipeline.receive(y)
        loss = r.codewords_failed / max(r.codewords_total, 1)
    except pipeline.ReceiveError:
        loss = 1.0
    return name, fec, ch_name, net, loss


def main():
    if "--wav" in sys.argv:
        # Live-test file: the test card, air-16qam/ldpc23 then air-64qam/ldpc23 and
        # /ldpc, 3 s apart, left speaker. The phone app cannot decode air-64qam (no
        # modem id there): record with "Save audio", analyse on the PC with this
        # script's --check.
        from imgsound import image_codec
        layout, objs = image_codec.encode_layers(ROOT / "samples" / "test_card.png", "whole",
                                                 (1024, 768), 80, None)
        parts = [np.zeros(FS)]
        for name, fec in (("air-16qam", "ldpc23"), ("air-64qam", "ldpc23"), ("air-64qam", "ldpc")):
            parts += [pipeline.transmit_objects(objs, layout, params=pipeline.ProtocolParams(
                modem=name, fec=fec)), np.zeros(3 * FS)]
        out = Path(sys.argv[sys.argv.index("--wav") + 1])
        audio_io.write_wav(out, np.concatenate(parts), FS, "left")
        print(f"{out}: {sum(map(len, parts)) / FS:.1f} s, picture {sum(map(len, objs))} B")
        return
    if "--check" in sys.argv:
        x, _ = audio_io.load_recording(sys.argv[sys.argv.index("--check") + 1])
        from imgsound import sync
        starts = [s.start for s in sync.find_all_preambles(x, FS) if s.score > 0.3]
        for a, b in zip(starts, starts[1:] + [len(x)]):
            try:
                r = pipeline.receive(x[max(a - FS // 2, 0): b - FS // 4])
                print(f"{a / FS:6.1f} s {r.modem}/{r.fec}: {'OK' if r.ok else 'incomplete'}, "
                      f"lost {r.codewords_failed}/{r.codewords_total}")
            except pipeline.ReceiveError as e:
                print(f"{a / FS:6.1f} s: {e}")
        return
    trials = 2
    jobs = list(product(MODES, channels(), range(trials)))
    res = {}
    with ProcessPoolExecutor(max_workers=12) as ex:
        for name, fec, ch, net, loss in ex.map(job, jobs):
            res.setdefault((name, fec, ch), []).append((net, loss))
    chs = list(channels())
    print("30 ppm, 2 trials x ~20 s. Cells: effective kbit/s (codewords lost %)")
    print(f"{'mode':18s} {'net':>5s} " + " ".join(f"{c:>17s}" for c in chs))
    for name, fec in MODES:
        vals = [res[(name, fec, c)] for c in chs]
        net = np.mean([v[0] for v in vals[0]])
        cells = [f"{net * (1 - np.mean([l for _, l in v])):5.1f} ({100 * np.mean([l for _, l in v]):4.1f}%)"
                 for v in vals]
        print(f"{name + '/' + fec:18s} {net:5.1f} " + " ".join(f"{c:>17s}" for c in cells))


if __name__ == "__main__":
    main()
