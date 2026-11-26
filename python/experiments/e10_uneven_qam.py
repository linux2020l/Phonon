"""E10: uneven modulation across the band for air (outside review, 2026-11-26).

The live error budget (DESIGN E3, the 4K recording) put the worst carriers at
the band edges (0.3-4 and 14-20 kHz: speaker and microphone roll-off); the
middle had 20-26 dB. Idea (Wi-Fi 8 "unequal modulation"): denser QAM in the
clean middle, sparser at the edges, on every transmission (the transmitter
cannot know the channel: one-way). modem_ofdm.OfdmModem(edge_modulation,
core_hz) does it; registered in-process only here (no modem id on air):

    air-m64e16     64QAM in 4-14 kHz, 16QAM outside      59.3 kbit/s raw
    air-m64e16w    64QAM in 2-16 kHz, 16QAM outside
    air-m16eq      16QAM in 4-14 kHz, QPSK outside        (more robust air-16qam)

against air-16qam (47.3 kbit/s raw) and air-64qam (70.9). Codes as given.
Metric per SNR: transmissions decoded (of --trials) and the net picture rate
(payload bits / airtime) of the decoded ones; the best rate over the grid
shows which mode a sender should pick for that channel.

Run from python/:
    & $py experiments/e10_uneven_qam.py               # ~10-20 min on 16 cores
Result: console table and out/e10/e10_uneven_qam.txt (out/ is not in git).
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
from imgsound import channel, header, modem, modem_ofdm, pipeline  # noqa: E402

FS = 48000
ROOT = Path(__file__).resolve().parents[2]
IR = ROOT / "out" / "hwtest" / "ir"

UNEVEN = {   # name: (core modulation, edge modulation, core band Hz)
    "air-m64e16": ("64qam", "16qam", (4000, 14000)),
    "air-m64e16w": ("64qam", "16qam", (2000, 16000)),
    "air-m16eq": ("16qam", "qpsk", (4000, 14000)),
}
for _name in UNEVEN:          # in-process registration (runs in every worker too)
    if _name not in header.MODEM_IDS:
        header.MODEM_IDS.append(_name)
        modem.MODEMS.append(_name)
_orig = modem._get_modem


def _get_modem(name, band):
    if name in UNEVEN and band is None:
        core, edge, hz = UNEVEN[name]
        m = modem_ofdm.OfdmModem(modem_ofdm.PROFILES["air"], core,
                                 modem_ofdm.DEFAULT_PAPR_DB[core], edge, hz)
        m.name = name
        m.description = f"air, {core} in {hz[0]}-{hz[1]} Hz, {edge} outside (E10)"
        return m
    return _orig(name, band)


modem._get_modem = _get_modem

CONFIGS = [("air-16qam", "ldpc23"), ("air-m16eq", "ldpc23"), ("air-m64e16", "ldpc23"),
           ("air-m64e16w", "ldpc23"), ("air-64qam", "ldpc23"), ("air-m64e16", "ldpc")]
# name: (channel, SNR grid)
SCENARIOS = {
    "awgn": ("ideal", [18, 21, 24, 27, 30, 33]),
    "room11": ("ir:run11_ir.wav", [27, 30, 33, 36, 39, 42]),
    "room5": ("ir:run5_ir.wav", [27, 30, 33, 36, 39, 42]),
}


def _model(name):
    if name.startswith("ir:"):
        return dataclasses.replace(channel.measured_model(IR / name[3:]), clock_ppm=30)
    return dataclasses.replace(channel.MODELS[name], clock_ppm=30)


def trial(scen, mod, fec, snr, seed, n_bytes):
    ch, _ = SCENARIOS[scen]
    params = pipeline.ProtocolParams(modem=mod, fec=fec)
    rng = np.random.default_rng(seed)
    payload = rng.bytes(n_bytes)
    tx = pipeline.transmit(payload, params=params)
    rx = channel.simulate(tx, _model(ch), FS, snr, rng)
    try:
        r = pipeline.receive(rx)
        ok = bool(r.ok and r.payload == payload)
    except pipeline.ReceiveError:
        ok = False
    return scen, mod, fec, snr, ok, len(tx) / FS


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--trials", type=int, default=6)
    ap.add_argument("--bytes", type=int, default=20000)
    ap.add_argument("--scenarios", nargs="+", default=list(SCENARIOS))
    args = ap.parse_args()
    jobs = [(s, m, f, snr, 1000 * t + 17) for s in args.scenarios for m, f in CONFIGS
            for snr in SCENARIOS[s][1] for t in range(args.trials)]
    workers = max(1, (os.cpu_count() or 2) - 1)
    print(f"{len(jobs)} transmissions of {args.bytes} B, {workers} processes. "
          f"Expected: 10-20 min.", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(trial, *j, args.bytes) for j in jobs]
        for i, f in enumerate(as_completed(futs), 1):
            s, m, fe, snr, ok, air = f.result()
            res.setdefault((s, m, fe), {}).setdefault(snr, []).append((ok, air))
            if i % 50 == 0 or i == len(jobs):
                el = time.time() - t0
                print(f"[{i}/{len(jobs)}] {el:4.0f} s, ~{el / i * (len(jobs) - i):4.0f} s left", flush=True)

    lines = [f"E10 uneven modulation ({time.strftime('%Y-%m-%d %H:%M')}): {args.trials} trials of "
             f"{args.bytes} B, 30 ppm. Cells: decoded/trials @ net kbit/s (payload / airtime).", ""]
    for s in args.scenarios:
        snrs = SCENARIOS[s][1]
        lines.append(f"{s}:")
        lines.append(f"  {'config':22}" + "".join(f"{x:>12g}" for x in snrs))
        for m, fe in CONFIGS:
            cells = []
            for snr in snrs:
                rows = res[(s, m, fe)][snr]
                ok = sum(r[0] for r in rows)
                kbps = 8 * args.bytes / rows[0][1] / 1000
                cells.append(f"{ok}/{len(rows)}@{kbps:4.1f}")
            lines.append(f"  {m + ' ' + fe:22}" + "".join(f"{c:>12}" for c in cells))
        lines.append("")
    text = "\n".join(lines)
    print("\n" + text)
    dest = ROOT / "out" / "e10"
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "e10_uneven_qam.txt").write_text(text + "\n", encoding="utf-8")
    print(f"written {dest / 'e10_uneven_qam.txt'} ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
