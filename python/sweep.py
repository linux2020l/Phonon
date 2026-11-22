"""Measure BER and image success rate versus SNR for several channel models.

Usage:
    python sweep.py [--channels ideal fm ssb] [--snr-min -2] [--snr-max 12]
                    [--snr-step 1] [--trials 3] [--bytes 4000] [--seed 1]
                    [--out ../out/sweep]

Writes <out>.csv (the numbers) and <out>.png (the plot), and prints a table.
--bytes 4000 is roughly one 320x240 WebP image, so "image ok" is meaningful.
Runtime grows with channels x SNR points x trials x bytes (~1 s per trial).
"""

import argparse
import csv
import sys
import time
from pathlib import Path

import numpy as np

from imgsound import channel, measure

# Plot styling. Categorical colours in a FIXED order: a channel always keeps
# its colour, no matter which channels are selected on the command line.
CHANNEL_COLORS = {
    "ideal": "#2a78d6",     # blue
    "cable": "#eb6834",     # orange
    "fm": "#1baf7a",        # aqua
    "ssb": "#eda100",       # yellow
    "acoustic": "#e87ba4",  # magenta
}
INK, INK_2, MUTED = "#0b0b0b", "#52514e", "#898781"
GRID, AXIS, SURFACE = "#e1e0d9", "#c3c2b7", "#fcfcfb"


def run_sweep(names, snrs, trials, n_bytes, seed):
    """Returns a list of dict rows: channel, snr_db, ber, image_ok_rate."""
    rng = np.random.default_rng(seed)
    rows = []
    for name in names:
        model = channel.MODELS[name]
        for snr in snrs:
            results = [measure.run_trial(model, snr, n_bytes, rng) for _ in range(trials)]
            errors = sum(r.bit_errors for r in results)
            bits = sum(r.n_bits for r in results)
            ok = sum(r.image_ok for r in results) / trials
            rows.append({"channel": name, "snr_db": snr, "bit_errors": errors,
                         "bits": bits, "ber": errors / bits, "image_ok_rate": ok})
            print(f"  {name:9s} SNR {snr:5.1f} dB   BER {errors / bits:9.2e}   "
                  f"image ok {ok * 100:5.1f} %", flush=True)
    return rows


def write_csv(rows, path: Path):
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)


def plot(rows, names, n_bytes, trials, path: Path):
    import matplotlib
    matplotlib.use("Agg")  # draw to a file, no window needed
    import matplotlib.pyplot as plt

    fig, (ax_ber, ax_ok) = plt.subplots(1, 2, figsize=(11, 4.6), facecolor=SURFACE)

    snr_all = sorted({r["snr_db"] for r in rows})
    floor = 1.0 / (trials * (n_bytes + 14) * 8)  # smallest BER we can measure

    for name in names:
        pts = [r for r in rows if r["channel"] == name]
        x = np.array([r["snr_db"] for r in pts])
        ber = np.array([r["ber"] for r in pts])
        ok = np.array([r["image_ok_rate"] for r in pts]) * 100
        color = CHANNEL_COLORS.get(name, INK_2)
        # Zero errors cannot be drawn on a log axis: leave a gap there.
        ax_ber.plot(x, np.where(ber > 0, ber, np.nan), color=color, lw=2,
                    marker="o", ms=4, label=name)
        ax_ok.plot(x, ok, color=color, lw=2, marker="o", ms=4, label=name)

    # Theory for the ideal channel: the check that simulator + demodulator are right.
    xs = np.linspace(min(snr_all), max(snr_all), 200)
    ax_ber.plot(xs, measure.theory_ber_4fsk(xs), color=MUTED, lw=1.5, ls="--",
                label="theory (AWGN)")
    ax_ber.axhline(floor, color=AXIS, lw=1, ls=":")
    ax_ber.text(min(snr_all), floor, " measurement floor", color=MUTED,
                fontsize=8, va="bottom")

    ax_ber.set_yscale("log")
    ax_ber.set_ylim(floor / 3, 0.6)
    ax_ber.set_title("Bit error rate (modem only)", color=INK, loc="left", fontsize=11)
    ax_ber.set_ylabel("BER", color=INK_2)
    ax_ok.set_ylim(-3, 103)
    ax_ok.set_title(f"Image received intact ({n_bytes} B, no FEC)", color=INK,
                    loc="left", fontsize=11)
    ax_ok.set_ylabel("success, %", color=INK_2)

    for ax in (ax_ber, ax_ok):
        ax.set_facecolor(SURFACE)
        ax.set_xlabel("SNR in 3 kHz, dB", color=INK_2)
        ax.grid(True, which="major", color=GRID, lw=0.8)
        ax.tick_params(colors=MUTED, labelcolor=INK_2)
        for side in ("top", "right"):
            ax.spines[side].set_visible(False)
        for side in ("left", "bottom"):
            ax.spines[side].set_color(AXIS)
    ax_ber.legend(frameon=False, fontsize=9, labelcolor=INK_2)

    fig.suptitle(f"4-FSK, 500 bit/s  -  {trials} trials per point", color=INK_2,
                 fontsize=10, x=0.01, ha="left")
    fig.tight_layout()
    fig.savefig(path, dpi=130, facecolor=SURFACE)
    plt.close(fig)


def main() -> int:
    ap = argparse.ArgumentParser(description="BER / image success vs SNR")
    ap.add_argument("--channels", nargs="+", choices=channel.MODELS,
                    default=list(channel.MODELS))
    ap.add_argument("--snr-min", type=float, default=-2)
    ap.add_argument("--snr-max", type=float, default=12)
    ap.add_argument("--snr-step", type=float, default=1)
    ap.add_argument("--trials", type=int, default=3)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out", type=Path, default=Path("../out/sweep"))
    args = ap.parse_args()

    snrs = list(np.arange(args.snr_min, args.snr_max + 1e-9, args.snr_step).round(2))
    t0 = time.time()
    rows = run_sweep(args.channels, snrs, args.trials, args.bytes, args.seed)

    args.out.parent.mkdir(parents=True, exist_ok=True)
    csv_path, png_path = args.out.with_suffix(".csv"), args.out.with_suffix(".png")
    write_csv(rows, csv_path)
    plot(rows, args.channels, args.bytes, args.trials, png_path)
    print(f"Done in {time.time() - t0:.0f} s. Written: {csv_path}, {png_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
