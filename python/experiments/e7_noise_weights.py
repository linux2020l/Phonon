"""E7: soft-bit weights per carrier (outside review, 2026-11-26).

The OFDM receiver weights each carrier's soft bits by |H|^2, i.e. it assumes
the same noise on every carrier. In a room that is not true (fan noise on the
low carriers, clipping, late echo), so a strong but noisy carrier hands the
LDPC over-confident bits. modem_ofdm.NOISE_WEIGHTING = "pilot" estimates the
noise per carrier from the pilots' scatter around the channel estimate (the
default since this experiment); "off" is the old weighting. A third,
decision-directed estimate ("dd") lost badly on HF fading and was removed.
Results (2026-11-26): DESIGN 6.1 E7.

Paired comparison: the same transmissions (seeds) decoded with "off",
"pilot" and "dd". Per scenario and SNR: transmissions decoded / trials and
codewords failed in total (first + second pass result as the receiver reports).

Scenarios: white noise (control: must not get worse), coloured noise (white +
a band 15 dB above it: 2100-2600 Hz for narrow, 6-12 kHz for air), measured room impulse
responses (hardware runs 9 and 11), HF poor fading. The coloured band is kept
outside the preamble / header band (775-2000 Hz): it is the carriers' weights
under test, not the synchronisation (a fan below 1 kHz killed the preamble).

Run from python/:
    & $py experiments/e7_noise_weights.py               # ~10-15 min on 16 cores
Result: console table and out/e7/e7_noise_weights.txt (out/ is not in git).
"""

import argparse
import dataclasses
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

import numpy as np
from scipy.signal import butter, sosfilt

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from imgsound import channel, modem_ofdm, pipeline  # noqa: E402

FS = 48000
ROOT = Path(__file__).resolve().parents[2]
IR = ROOT / "out" / "hwtest" / "ir"
MODES = ["off", "pilot"]   # "dd" (decision directed) was tried on 2026-11-26 and removed

# name: (channel model, modem, SNR grid, coloured band or None)
SCENARIOS = {
    "awgn narrow-qpsk": ("ideal", "narrow-qpsk", [1, 2, 3, 4], None),
    "fm narrow-qpsk": ("fm", "narrow-qpsk", [6, 8, 10, 12], None),
    "band narrow-qpsk": ("ideal", "narrow-qpsk", [2, 4, 6, 8], (2100, 2600)),
    "band air-16qam": ("ideal", "air-16qam", [20, 23, 26, 29], (6000, 12000)),
    "room9 room-qpsk": ("ir:run9_ir.wav", "room-qpsk", [6, 9, 12, 15], None),
    "room11 air-16qam": ("ir:run11_ir.wav", "air-16qam", [28, 31, 34, 37], None),
    "room11+band air-qpsk": ("ir:run11_ir.wav", "air-qpsk", [20, 24, 28, 32], (6000, 12000)),
    "hf_poor narrow-qpsk": ("hf_poor", "narrow-qpsk", [9, 12, 15, 18], None),
}


def _model(name: str) -> channel.ChannelModel:
    if name.startswith("ir:"):
        return channel.measured_model(IR / name[3:])
    return dataclasses.replace(channel.MODELS[name], clock_ppm=30)


def _band_noise(n: int, rng, level: float, band) -> np.ndarray:
    """White noise of sigma `level` band-passed to `band` (4th order)."""
    sos = butter(4, band, "bandpass", fs=FS, output="sos")
    return sosfilt(sos, rng.normal(0.0, level, n))


def trial(scenario: str, snr: float, seed: int, n_bytes: int):
    ch, modem, _, band = SCENARIOS[scenario]
    params = pipeline.ProtocolParams(modem=modem)
    rng = np.random.default_rng(seed)
    payload = rng.bytes(n_bytes)
    tx = pipeline.transmit(payload, params=params)
    rx = channel.simulate(tx, _model(ch), FS, snr, rng)
    if band:
        # white noise sigma at this SNR (channel.add_noise: SNR in 3 kHz) x 5.6 (= +15 dB density)
        sig = channel.active_power(tx)
        sigma = np.sqrt(sig / 10 ** (snr / 10) / 3000 * FS / 2)
        rx = rx + _band_noise(len(rx), rng, 10 ** (15 / 20) * sigma, band)
    out = {}
    for mode in MODES:
        modem_ofdm.NOISE_WEIGHTING = mode
        try:
            r = pipeline.receive(rx)
            out[mode] = (bool(r.ok and r.payload == payload), r.codewords_failed, r.codewords_total)
        except pipeline.ReceiveError:
            out[mode] = (False, -1, 0)
    return scenario, snr, out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--trials", type=int, default=6)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--scenarios", nargs="+", default=list(SCENARIOS))
    args = ap.parse_args()
    jobs = [(s, snr, 1000 * t + 11) for s in args.scenarios for snr in SCENARIOS[s][2]
            for t in range(args.trials)]
    workers = max(1, (os.cpu_count() or 2) - 1)
    print(f"{len(jobs)} transmissions x {len(MODES)} weightings, {workers} processes. "
          f"Expected: 10-15 min.", flush=True)
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(workers) as ex:
        futs = [ex.submit(trial, s, snr, seed, args.bytes) for s, snr, seed in jobs]
        for i, f in enumerate(as_completed(futs), 1):
            s, snr, out = f.result()
            res.setdefault((s, snr), []).append(out)
            if i % 20 == 0 or i == len(jobs):
                el = time.time() - t0
                print(f"[{i}/{len(jobs)}] {el:4.0f} s, ~{el / i * (len(jobs) - i):4.0f} s left", flush=True)

    lines = [f"E7 soft-bit weights ({time.strftime('%Y-%m-%d %H:%M')}): {args.trials} trials of "
             f"{args.bytes} B per point, 30 ppm; cells: decoded / trials, codewords failed (sum).", ""]
    lines.append(f"{'scenario':22} {'SNR':>4} " + "".join(f"{m:>16}" for m in MODES))
    for s in args.scenarios:
        for snr in SCENARIOS[s][2]:
            rows = res[(s, snr)]
            cells = []
            for m in MODES:
                ok = sum(r[m][0] for r in rows)
                failed = sum(max(r[m][1], 0) for r in rows)
                cells.append(f"{ok}/{len(rows)}, {failed:5d}")
            lines.append(f"{s:22} {snr:4g} " + "".join(f"{c:>16}" for c in cells))
    text = "\n".join(lines)
    print("\n" + text)
    dest = ROOT / "out" / "e7"
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "e7_noise_weights.txt").write_text(text + "\n", encoding="utf-8")
    print(f"\nwritten {dest / 'e7_noise_weights.txt'} ({time.time() - t0:.0f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
