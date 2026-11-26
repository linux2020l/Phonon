"""E12: 256QAM and 1024QAM on the air profile, for the audio cable (2026-11-26).

The author's idea ("by cable even 1024QAM should work") and the review's ("256QAM:
I and Q stay independent 16-PAMs, unlike the cross-shaped 128QAM"). The air
profile (300-20000 Hz, 12.5 Hz carriers) with 8 / 10 bits per carrier:
94.6 / 118.2 kbit/s raw, against 64QAM's 70.9.

Two limits are measured separately:
  * noise: SNR (in 3 kHz, as everywhere; a carrier of the 20 kHz air band sees
    ~8 dB less) from which every transmission decodes;
  * the transmitter's own clipping: OFDM peaks are clipped to a target PAPR
    (modem_ofdm.DEFAULT_PAPR_DB); the clipping noise is a floor no cable removes.
    So each dense mode is tried with PAPR targets 9 / 11 / 13 dB and unclipped.
Registered in-process only (no modem ids on air). 30 ppm clock error, 20 kB.

Run from python/:
    & $py experiments/e12_dense_qam.py               # ~10-20 min on 16 cores
Result: console table and out/e12/e12_dense_qam.txt (out/ is not in git).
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

# name: (modulation, PAPR target dB or None = no clipping)
DENSE = {
    "air-64qam": ("64qam", 9.0),
    "air-256qam-p9": ("256qam", 9.0), "air-256qam-p11": ("256qam", 11.0),
    "air-256qam-p13": ("256qam", 13.0), "air-256qam-nc": ("256qam", None),
    "air-1024qam-p11": ("1024qam", 11.0), "air-1024qam-p13": ("1024qam", 13.0),
    "air-1024qam-nc": ("1024qam", None),
}
for _name in DENSE:
    if _name not in header.MODEM_IDS:
        header.MODEM_IDS.append(_name)
        modem.MODEMS.append(_name)
_orig = modem._get_modem


def _get_modem(name, band):
    if name in DENSE and name != "air-64qam" and band is None:
        mod, papr = DENSE[name]
        m = modem_ofdm.OfdmModem(modem_ofdm.PROFILES["air"], mod, papr)
        m.name = name
        return m
    return _orig(name, band)


modem._get_modem = _get_modem

CONFIGS = [(n, f) for n in DENSE for f in ("ldpc23", "ldpc")]
SNRS = list(range(30, 73, 3))
# --quick: the main configs only, a coarser grid (~2 min instead of ~20)
QUICK = [("air-64qam", "ldpc23"), ("air-256qam-p11", "ldpc23"), ("air-256qam-nc", "ldpc23"),
         ("air-256qam-p11", "ldpc"), ("air-1024qam-p13", "ldpc23"), ("air-1024qam-nc", "ldpc23")]
QUICK_SNRS = list(range(33, 73, 6))


def trial(mod, fec, snr, seed, n_bytes):
    model = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=30)
    params = pipeline.ProtocolParams(modem=mod, fec=fec)
    rng = np.random.default_rng(seed)
    payload = rng.bytes(n_bytes)
    tx = pipeline.transmit(payload, params=params)
    rx = channel.simulate(tx, model, FS, snr, rng)
    try:
        r = pipeline.receive(rx)
        ok = bool(r.ok and r.payload == payload)
        failed = r.codewords_failed
    except pipeline.ReceiveError:
        ok, failed = False, -1
    return mod, fec, snr, ok, failed, len(tx) / FS


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--trials", type=int, default=4)
    ap.add_argument("--bytes", type=int, default=20000)
    ap.add_argument("--quick", action="store_true")
    args = ap.parse_args()
    global CONFIGS, SNRS
    if args.quick:
        CONFIGS, SNRS = QUICK, QUICK_SNRS
    jobs = [(m, f, s, 100 * t + 1) for m, f in CONFIGS for s in SNRS for t in range(args.trials)]
    workers = max(1, (os.cpu_count() or 2) - 1)
    print(f"{len(jobs)} transmissions of {args.bytes} B, {workers} processes. "
          f"Expected: 10-20 min.", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(trial, *j, args.bytes) for j in jobs]
        for i, f in enumerate(as_completed(futs), 1):
            m, fe, s, ok, failed, air = f.result()
            res.setdefault((m, fe), {}).setdefault(s, []).append((ok, failed, air))
            if i % 50 == 0 or i == len(jobs):
                el = time.time() - t0
                print(f"[{i}/{len(jobs)}] {el:4.0f} s, ~{el / i * (len(jobs) - i):4.0f} s left", flush=True)

    lines = [f"E12 dense QAM on the air profile ({time.strftime('%Y-%m-%d %H:%M')}): "
             f"{args.trials} x {args.bytes} B per point, ideal channel (cable) + 30 ppm. "
             "Per config: net kbit/s, SNR (3 kHz) from which all decode, and the codewords "
             "failed at the highest SNR (the clipping floor shows as failures that stay).", ""]
    lines.append(f"{'config':26} {'net kbit/s':>10} {'all from':>9} {'failed @top':>13}")
    for m, fe in CONFIGS:
        rows = res[(m, fe)]
        net = 8 * args.bytes / rows[SNRS[0]][0][2] / 1000
        first = next((s for s in SNRS if all(all(r[0] for r in rows[x]) for x in SNRS if x >= s)), None)
        top = sum(max(r[1], 0) for r in rows[SNRS[-1]])
        lines.append(f"{m + ' ' + fe:26} {net:10.1f} {(f'{first} dB' if first else 'never'):>9} {top:13d}")
    lines += ["", "Per SNR (decoded / trials):"]
    for (m, fe), rows in res.items():
        lines.append(f"{m + ' ' + fe:26} " + " ".join(f"{s}:{sum(r[0] for r in rows[s])}" for s in SNRS))
    text = "\n".join(lines)
    print("\n" + text)
    dest = ROOT / "out" / "e12"
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "e12_dense_qam.txt").write_text(text + "\n", encoding="utf-8")
    print(f"\nwritten {dest / 'e12_dense_qam.txt'} ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
