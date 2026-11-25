"""HF study: which modem gets a picture through an HF skywave channel, at what SNR.

Channels (imgsound.channel): "ssb" (no fading, 300-2700 Hz, 20 Hz mistuning) and
the Watterson two-path fading models hf_good / hf_moderate / hf_poor /
hf_disturbed (ITU-R F.1487 / CCIR 520 conditions, as codec2's --mpg/--mpp/--mpd).

For every (channel, modem): random payloads of --bytes (like a compressed
picture) with the modem's default settings, 30 ppm clock error, mean SNR in
3 kHz; success = the whole payload decoded. SNR steps up from --snr-min; once
two steps in a row decode every trial, higher SNRs are assumed to as well.

Fading makes this a probability, not a threshold: at 0.1 Hz spread (hf_good)
the channel stays in one state for ~10 s, so a short transmission either gets
through whole or sits in a fade 10-15 dB below the mean SNR. Hence several
trials per point and "the SNR from which >= 90 % of transmissions decode".

Run from python/:
    & $py experiments/hf_study.py                       # ~10-20 min on 16 cores
    & $py experiments/hf_study.py --snr-ref peak        # SNR against the TX peak (PEP)

Result: a table in the console and out/hf/hf_study[_peak].txt (out/ is not in git).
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
from imgsound import channel, measure, pipeline  # noqa: E402

CHANNELS = ["ssb", "hf_good", "hf_moderate", "hf_poor", "hf_disturbed"]
MODEMS = ["fsk4", "narrow-bpsk", "narrow-qpsk", "narrow-16qam"]


def study(ch: str, modem: str, snrs, trials: int, n_bytes: int, ppm: float, ref: str):
    model = channel.MODELS[ch]
    if ppm:
        model = dataclasses.replace(model, clock_ppm=ppm)
    params = pipeline.ProtocolParams(modem=modem)
    out, clean_steps = {}, 0
    for snr in snrs:
        if clean_steps >= 2:
            out[snr] = trials                      # assumed (two clean steps below)
            continue
        ok = sum(measure.run_trial(model, snr, n_bytes, np.random.default_rng(1000 * t + 7),
                                   params, ref).image_ok for t in range(trials))
        out[snr] = ok
        clean_steps = clean_steps + 1 if ok == trials else 0
    return ch, modem, out


def _from(out: dict, snrs, trials: int, share: float = 0.9):
    """Lowest SNR from which every point decoded >= share of the trials."""
    return next((s for s in snrs if all(out[x] >= share * trials for x in snrs if x >= s)), None)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--snr-min", type=float, default=-3)
    ap.add_argument("--snr-max", type=float, default=27)
    ap.add_argument("--snr-step", type=float, default=3)
    ap.add_argument("--trials", type=int, default=8)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--ppm", type=float, default=30.0)
    ap.add_argument("--snr-ref", choices=["average", "peak"], default="average")
    ap.add_argument("--channels", nargs="+", default=CHANNELS)
    ap.add_argument("--modems", nargs="+", default=MODEMS)
    args = ap.parse_args()
    snrs = list(np.round(np.arange(args.snr_min, args.snr_max + 1e-9, args.snr_step), 1))
    jobs = [(c, m) for c in args.channels for m in args.modems]
    workers = max(1, min(len(jobs), (os.cpu_count() or 2) - 1))
    print(f"{len(jobs)} channel x modem pairs, SNR {snrs[0]}..{snrs[-1]} dB, {args.trials} trials "
          f"of {args.bytes} B, {args.ppm:g} ppm, SNR ref {args.snr_ref}; {workers} processes. "
          f"Expected: 20-40 min (fsk4 has ~100 s of audio per 4 kB).", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(study, c, m, snrs, args.trials, args.bytes, args.ppm, args.snr_ref)
                for c, m in jobs]
        for i, f in enumerate(as_completed(futs), 1):
            c, m, out = f.result()
            res[(c, m)] = out
            first = _from(out, snrs, args.trials)
            print(f"[{i}/{len(jobs)} {time.time() - t0:5.0f} s] {c:13} {m:13} "
                  + (f">= 90 % from {first:g} dB" if first is not None else "never >= 90 %"),
                  flush=True)

    lines = [f"HF study ({time.strftime('%Y-%m-%d %H:%M')}): {args.bytes} B payloads, "
             f"{args.trials} trials, {args.ppm:g} ppm, mean SNR in 3 kHz ({args.snr_ref} ref).",
             "Cells: lowest SNR (dB) from which >= 90 % of the trials decoded (at every SNR "
             "above it too); in brackets the airtime for the payload.", ""]
    air = {m: pipeline.ProtocolParams(modem=m).airtime_s(args.bytes) for m in args.modems}
    lines.append(f"{'channel':14}" + "".join(f"{m + f' ({air[m]:.0f} s)':>22}" for m in args.modems))
    for c in args.channels:
        cells = []
        for m in args.modems:
            out = res[(c, m)]
            first = _from(out, snrs, args.trials)
            cells.append(f"{first:>20.0f} " if first is not None else f"{'> ' + str(snrs[-1]):>21}")
        lines.append(f"{c:14}" + " ".join(cells))
    lines += ["", "Per SNR (decoded / trials):"]
    for (c, m), out in sorted(res.items()):
        lines.append(f"{c:13} {m:13} " + " ".join(f"{s:g}:{out[s]}" for s in snrs))
    text = "\n".join(lines)
    print("\n" + text)
    dest = Path(__file__).resolve().parents[2] / "out" / "hf"
    dest.mkdir(parents=True, exist_ok=True)
    name = "hf_study" + ("_peak" if args.snr_ref == "peak" else "") + ".txt"
    (dest / name).write_text(text + "\n", encoding="utf-8")
    print(f"\nwritten {dest / name}  ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
