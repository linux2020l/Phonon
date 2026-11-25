"""E8: a faster constant-envelope mode for FM radios (outside review, 2026-11-26).

fsk4 (4-FSK, 250 baud, tones 1000-1750 Hz) is the robust FM mode, but slow:
0.5 kbit/s raw, ~107 s for a 4 kB picture. OFDM loses ~5 dB to it against the
TX peak (PAPR). Question: does a faster 4-FSK keep fsk4's robustness through
an FM radio (emphasis, limiter) at 2-2.4x the speed?

Candidates, registered in-process only (no modem id on air): orthogonal tones
(spacing = baud), all inside an FM radio's 300-2800 Hz:
    fsk4-500   500 baud, tones  750 / 1250 / 1750 / 2250 Hz   1.0 kbit/s raw
    fsk4-600   600 baud, tones  700 / 1300 / 1900 / 2500 Hz   1.2 kbit/s raw
against fsk4 and narrow-bpsk / narrow-qpsk, each with LDPC 7/8 (fsk4's
default) and 1/2. SNR against the TX PEAK (what a deviation-limited FM radio
sees), 30 ppm, 4 kB payloads; the SNR from which >= 90 % decode.

Run from python/:
    & $py experiments/e8_fast_fsk.py               # ~20-30 min on 16 cores
Result: console table and out/e8/e8_fast_fsk.txt (out/ is not in git).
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
from imgsound import channel, header, measure, modem, modem_fsk, pipeline  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
FAST_FSK = {
    "fsk4-500": modem_fsk.FskParams(baud=500.0, base_freq=750.0, spacing=500.0),
    "fsk4-600": modem_fsk.FskParams(baud=600.0, base_freq=700.0, spacing=600.0),
}
# In-process registration (also in every worker: this runs at import).
for _name in FAST_FSK:
    if _name not in header.MODEM_IDS:
        header.MODEM_IDS.append(_name)
        modem.MODEMS.append(_name)
_orig = modem._get_modem


def _get_modem(name, band):
    if name in FAST_FSK and band is None:
        p = FAST_FSK[name]
        return modem_fsk.FskModem(p, name, f"4-FSK {p.baud:g} baud, tones {p.base_freq:g}-"
                                           f"{p.base_freq + 3 * p.spacing:g} Hz (E8)")
    return _orig(name, band)


modem._get_modem = _get_modem

CONFIGS = [("fsk4", "ldpc"), ("fsk4-500", "ldpc"), ("fsk4-500", "ldpc12"),
           ("fsk4-600", "ldpc"), ("fsk4-600", "ldpc12"),
           ("narrow-bpsk", "ldpc12"), ("narrow-qpsk", "ldpc12")]
CHANNELS = ["fm", "fm_fading", "ssb"]


def study(ch, mod, fec, snrs, trials, n_bytes):
    model = dataclasses.replace(channel.MODELS[ch], clock_ppm=30.0)
    params = pipeline.ProtocolParams(modem=mod, fec=fec)
    out, clean = {}, 0
    for snr in snrs:
        if clean >= 2:
            out[snr] = trials
            continue
        ok = sum(measure.run_trial(model, snr, n_bytes, np.random.default_rng(1000 * t + 5),
                                   params, "peak").image_ok for t in range(trials))
        out[snr] = ok
        clean = clean + 1 if ok == trials else 0
    return ch, mod, fec, out


def _from(out, snrs, trials, share=0.9):
    return next((s for s in snrs if all(out[x] >= share * trials for x in snrs if x >= s)), None)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--trials", type=int, default=8)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--snr-min", type=float, default=0)
    ap.add_argument("--snr-max", type=float, default=27)
    ap.add_argument("--snr-step", type=float, default=3)
    args = ap.parse_args()
    snrs = list(np.round(np.arange(args.snr_min, args.snr_max + 1e-9, args.snr_step), 1))
    jobs = [(c, m, f) for c in CHANNELS for m, f in CONFIGS]
    workers = max(1, min(len(jobs), (os.cpu_count() or 2) - 1))
    print(f"{len(jobs)} channel x config pairs, peak SNR {snrs[0]}..{snrs[-1]} dB, "
          f"{args.trials} trials; {workers} processes. Expected: 20-30 min.", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(study, c, m, f, snrs, args.trials, args.bytes) for c, m, f in jobs]
        for i, fu in enumerate(as_completed(futs), 1):
            c, m, f, out = fu.result()
            res[(c, m, f)] = out
            first = _from(out, snrs, args.trials)
            print(f"[{i}/{len(jobs)} {time.time() - t0:5.0f} s] {c:10} {m:12} {f:7} "
                  + (f">= 90 % from {first:g} dB" if first is not None else "never"), flush=True)

    air = {(m, f): pipeline.ProtocolParams(modem=m, fec=f).airtime_s(args.bytes) for m, f in CONFIGS}
    lines = [f"E8 fast FSK ({time.strftime('%Y-%m-%d %H:%M')}): {args.bytes} B, {args.trials} trials, "
             "30 ppm, SNR against the TX PEAK in 3 kHz; cells: lowest SNR from which >= 90 % "
             "decode (and every SNR above).", ""]
    lines.append(f"{'config':22} {'airtime':>8}" + "".join(f"{c:>12}" for c in CHANNELS))
    for m, f in CONFIGS:
        cells = []
        for c in CHANNELS:
            first = _from(res[(c, m, f)], snrs, args.trials)
            cells.append(f"{first:>9g} dB" if first is not None else f"{'never':>12}")
        lines.append(f"{m + ' ' + f:22} {air[(m, f)]:7.0f}s" + "".join(cells))
    lines += ["", "Per SNR (decoded / trials):"]
    for (c, m, f), out in sorted(res.items()):
        lines.append(f"{c:10} {m:12} {f:7} " + " ".join(f"{s:g}:{out[s]}" for s in snrs))
    text = "\n".join(lines)
    print("\n" + text)
    dest = ROOT / "out" / "e8"
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "e8_fast_fsk.txt").write_text(text + "\n", encoding="utf-8")
    print(f"\nwritten {dest / 'e8_fast_fsk.txt'} ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
