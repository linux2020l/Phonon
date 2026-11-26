"""E9: does the segment header fail before the data? (outside review, 2026-11-26)

The header is Reed-Solomon RS(40,24) with hard decisions (+ erasures), sent as
the robust 4-FSK header (2.56 s) or the fast OFDM BPSK one (0.24 s). A soft-
decoded code (polar, convolutional + Viterbi) would gain ~2-3 dB, but it only
matters if the header is what fails first. Measured here, per channel / modem
/ SNR: the share of preambles found, of headers read (of the segments sent),
and of transmissions whose data decoded completely. Segments of 10 s instead
of 30 s, so each transmission has several headers.

Output per scenario: the SNR from which >= 90 % of the headers decode and
from which >= 90 % of the transmissions decode, and the margin between them
(positive = the header holds on below the data's threshold).

Run from python/:
    & $py experiments/e9_header_margin.py          # ~10-15 min on 16 cores
Result: console table and out/e9/e9_header_margin.txt (out/ is not in git).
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
from imgsound import channel, pipeline, sync  # noqa: E402

FS = 48000
ROOT = Path(__file__).resolve().parents[2]
IR = ROOT / "out" / "hwtest" / "ir"

# name: (channel, modem, SNR grid, SNR reference)
SCENARIOS = {
    "awgn fsk4": ("ideal", "fsk4", list(range(-12, 7, 2)), "average"),
    "fm fsk4 (peak)": ("fm", "fsk4", list(range(-9, 10, 2)), "peak"),
    "fm narrow-bpsk (peak)": ("fm", "narrow-bpsk", list(range(-8, 13, 2)), "peak"),
    "ssb narrow-qpsk": ("ssb", "narrow-qpsk", list(range(-12, 9, 2)), "average"),
    "ssb narrow-16qam (fast hdr)": ("ssb", "narrow-16qam", list(range(-6, 15, 2)), "average"),
    "hf_moderate narrow-bpsk": ("hf_moderate", "narrow-bpsk", list(range(-9, 13, 3)), "average"),
    "hf_poor narrow-bpsk": ("hf_poor", "narrow-bpsk", list(range(-6, 16, 3)), "average"),
    "room9 room-bpsk": ("ir:run9_ir.wav", "room-bpsk", list(range(-6, 19, 3)), "average"),
    "room9 air-qpsk (fast hdr)": ("ir:run9_ir.wav", "air-qpsk", list(range(0, 37, 4)), "average"),
    "room11 air-16qam (fast hdr)": ("ir:run11_ir.wav", "air-16qam", list(range(5, 41, 3)), "average"),
}


def _model(name):
    if name.startswith("ir:"):
        return dataclasses.replace(channel.measured_model(IR / name[3:]), clock_ppm=30)
    return dataclasses.replace(channel.MODELS[name], clock_ppm=30)


def trial(scenario, snr, seed, n_bytes):
    pipeline.SYNC_INTERVAL_S = 10.0              # more headers per transmission
    ch, modem, _, ref = SCENARIOS[scenario]
    params = pipeline.ProtocolParams(modem=modem)
    rng = np.random.default_rng(seed)
    payload = rng.bytes(n_bytes)
    timeline = []
    tx = pipeline.transmit_objects([payload], pipeline.Layout(), params=params, timeline=timeline)
    n_seg = len({b.segment for b in timeline})
    rx = channel.simulate(tx, _model(ch), FS, snr, rng, ref)
    found = sync.find_all_preambles(rx, FS)
    headers = 0
    for s in found:
        h, _ = pipeline._read_header(rx, s, FS)
        headers += h is not None
    try:
        r = pipeline.receive(rx)
        ok = bool(r.ok and r.payload == payload)
    except pipeline.ReceiveError:
        ok = False
    return scenario, snr, n_seg, min(len(found), n_seg), min(headers, n_seg), ok


def _from(rows_by_snr, snrs, key, share=0.9):
    """Lowest SNR from which the share stays >= `share` at every SNR above."""
    def frac(s):
        rows = rows_by_snr[s]
        if key == "data":
            return sum(r[3] for r in rows) / len(rows)
        i = {"sync": 1, "header": 2}[key]
        return sum(r[i] for r in rows) / max(sum(r[0] for r in rows), 1)
    return next((s for s in snrs if all(frac(x) >= share for x in snrs if x >= s)), None)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--trials", type=int, default=6)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--scenarios", nargs="+", default=list(SCENARIOS))
    args = ap.parse_args()
    jobs = [(s, snr, 1000 * t + 3) for s in args.scenarios for snr in SCENARIOS[s][2]
            for t in range(args.trials)]
    workers = max(1, (os.cpu_count() or 2) - 1)
    print(f"{len(jobs)} transmissions, {workers} processes. Expected: 10-15 min.", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(trial, s, snr, seed, args.bytes) for s, snr, seed in jobs]
        for i, f in enumerate(as_completed(futs), 1):
            s, snr, *row = f.result()
            res.setdefault(s, {}).setdefault(snr, []).append(tuple(row))
            if i % 25 == 0 or i == len(jobs):
                el = time.time() - t0
                print(f"[{i}/{len(jobs)}] {el:4.0f} s, ~{el / i * (len(jobs) - i):4.0f} s left", flush=True)

    lines = [f"E9 header vs data ({time.strftime('%Y-%m-%d %H:%M')}): {args.trials} trials of "
             f"{args.bytes} B per point, 10 s segments, 30 ppm. Columns: SNR (dB) from which "
             ">= 90 % of the preambles are found / headers read / transmissions decode; "
             "margin = data - header.", ""]
    lines.append(f"{'scenario':30} {'sync':>6} {'header':>7} {'data':>6} {'margin':>7}")
    for s in args.scenarios:
        snrs = SCENARIOS[s][2]
        a, b, c = (_from(res[s], snrs, k) for k in ("sync", "header", "data"))
        fmt = lambda x: f"{x:g}" if x is not None else "never"  # noqa: E731
        margin = f"{c - b:+g}" if b is not None and c is not None else "?"
        lines.append(f"{s:30} {fmt(a):>6} {fmt(b):>7} {fmt(c):>6} {margin:>7}")
    lines += ["", "Per SNR: preambles found / headers read / segments sent, transmissions decoded:"]
    for s in args.scenarios:
        cells = []
        for snr in SCENARIOS[s][2]:
            rows = res[s][snr]
            n = sum(r[0] for r in rows)
            cells.append(f"{snr:g}:{sum(r[1] for r in rows)}/{sum(r[2] for r in rows)}/{n},"
                         f"{sum(r[3] for r in rows)}")
        lines.append(f"{s:30} " + " ".join(cells))
    text = "\n".join(lines)
    print("\n" + text)
    dest = ROOT / "out" / "e9"
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "e9_header_margin.txt").write_text(text + "\n", encoding="utf-8")
    print(f"\nwritten {dest / 'e9_header_margin.txt'} ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
