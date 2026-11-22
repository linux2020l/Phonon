"""Measure BER, packet loss and image success versus SNR.

Usage:
    python sweep.py [--channels ideal fm acoustic] [--configs 0/1 32/4]
                    [--snr-min -2] [--snr-max 12] [--snr-step 1]
                    [--trials 3] [--bytes 4000] [--seed 1] [--out ../out/sweep]

--configs: protocol settings to compare, each "RS_PARITY/DEPTH[e][+REPAIR%]":
    0/1       no FEC, no interleaving, no fountain repair
    32/1      RS(255,223), no interleaving
    32/4      RS(255,223), 4 codewords interleaved
    32/4e     same + erasure decoding in the receiver
    32/4e+20  same + 20 % fountain repair symbols (default)

Writes <out>.csv (the numbers) and <out>.png (the plot), and prints a table.
--bytes 4000 is roughly one 320x240 WebP image, so "image ok" is meaningful.
Runtime ~ channels x configs x SNR points x trials x ~1 s.
"""

import argparse
import csv
import sys
import time
from pathlib import Path

import numpy as np

from imgsound import channel, measure, pipeline
from imgsound.modem_fsk import FskParams

# Plot styling. Categorical colours in a FIXED order: a channel always keeps
# its colour, no matter which channels are selected on the command line.
CHANNEL_COLORS = {
    "ideal": "#2a78d6",      # blue
    "cable": "#eb6834",      # orange
    "fm": "#1baf7a",         # aqua
    "ssb": "#eda100",        # yellow
    "acoustic": "#e87ba4",   # magenta
    "fm_fading": "#008300",  # green
    "fm_mobile": "#6250d6",  # violet
}
# Second encoding: the protocol config is shown by line style.
CONFIG_STYLES = ["-", "--", ":", "-."]
INK, INK_2, MUTED = "#0b0b0b", "#52514e", "#898781"
GRID, AXIS, SURFACE = "#e1e0d9", "#c3c2b7", "#fcfcfb"


def parse_config(text: str) -> pipeline.ProtocolParams:
    """ "32/4" -> RS parity 32, depth 4, no erasures, no repair symbols;
        "32/4e+20" -> with erasures and 20 % fountain repair symbols."""
    text, _, repair = text.partition("+")
    erasures = text.endswith("e")
    parity, depth = (int(v) for v in text.rstrip("e").split("/"))
    return pipeline.ProtocolParams(FskParams(), parity, depth, erasures,
                                   float(repair or 0) / 100)


# Processing time per second of simulated audio, measured on the development PC.
# Only used for the estimate printed BEFORE the sweep starts; after that the
# remaining time is extrapolated from the actual progress.
SECONDS_PER_AIRTIME_SECOND = 0.028  # measured 0.018-0.031 depending on FEC and channel


def airtime_s(n_bytes: int, params: pipeline.ProtocolParams) -> float:
    """Approximate duration of one transmission (the cost of one trial)."""
    stream = params.n_symbols_sent(n_bytes) * 255
    return params.fsk.samples_for_bytes(stream) / params.fsk.sample_rate + 1.0


def fmt_duration(seconds: float) -> str:
    seconds = int(round(seconds))
    return f"{seconds // 60} min {seconds % 60:02d} s" if seconds >= 60 else f"{seconds} s"


def run_sweep(names, configs, snrs, trials, n_bytes, seed):
    # Every point costs roughly (trials x airtime); used for the time estimates.
    cost_per_point = {cfg_text: trials * airtime_s(n_bytes, params) for cfg_text, params in configs}
    total_cost = len(names) * len(snrs) * sum(cost_per_point.values())
    n_points = len(names) * len(snrs) * len(configs)
    print(f"Plan: {n_points} points x {trials} trials = {n_points * trials} transmissions, "
          f"{fmt_duration(total_cost)} of audio. Expected run time: "
          f"~{fmt_duration(total_cost * SECONDS_PER_AIRTIME_SECOND)}", flush=True)
    t0 = time.time()
    done_cost = 0.0

    rows = []
    for name in names:
        model = channel.MODELS[name]
        for cfg_text, params in configs:
            rng = np.random.default_rng(seed)  # same noise for every config: fair comparison
            for snr in snrs:
                res = [measure.run_trial(model, snr, n_bytes, rng, params) for _ in range(trials)]
                bits = sum(r.n_bits for r in res)
                errors = sum(r.bit_errors for r in res)
                cw_total = sum(r.codewords_total for r in res)
                cw_failed = sum(r.codewords_failed for r in res)
                ok = sum(r.image_ok for r in res) / trials
                rows.append({
                    "channel": name, "config": cfg_text, "label": params.label(),
                    "snr_db": snr, "bit_errors": errors, "bits": bits, "ber": errors / bits,
                    "codewords_total": cw_total, "codewords_failed": cw_failed,
                    "cw_fail_rate": cw_failed / cw_total, "image_ok_rate": ok,
                })
                done_cost += cost_per_point[cfg_text]
                elapsed = time.time() - t0
                left = elapsed / done_cost * (total_cost - done_cost)
                print(f"  {name:9s} {params.label():22s} SNR {snr:5.1f} dB   "
                      f"BER {errors / bits:8.2e}   packets lost {cw_failed / cw_total * 100:5.1f} %"
                      f"   image ok {ok * 100:5.1f} %   [left ~{fmt_duration(left)}]", flush=True)
    return rows


def write_csv(rows, path: Path):
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)


def plot(rows, names, configs, n_bytes, trials, path: Path):
    import matplotlib
    matplotlib.use("Agg")  # draw to a file, no window needed
    import matplotlib.pyplot as plt

    fig, (ax_ber, ax_cw, ax_ok) = plt.subplots(1, 3, figsize=(15, 5), facecolor=SURFACE)
    snr_all = sorted({r["snr_db"] for r in rows})
    xs = np.linspace(min(snr_all), max(snr_all), 200)

    for ci, (cfg_text, params) in enumerate(configs):
        ls = CONFIG_STYLES[ci % len(CONFIG_STYLES)]
        for name in names:
            pts = [r for r in rows if r["channel"] == name and r["config"] == cfg_text]
            x = np.array([r["snr_db"] for r in pts])
            color = CHANNEL_COLORS.get(name, INK_2)
            style = dict(color=color, lw=2, ls=ls, marker="o", ms=4)
            label = f"{name}  {params.label()}"
            ber = np.array([r["ber"] for r in pts])
            cw = np.array([r["cw_fail_rate"] for r in pts])
            # Zero cannot be drawn on a log axis: leave a gap there.
            if ci == 0:  # raw BER does not depend on the FEC config
                ax_ber.plot(x, np.where(ber > 0, ber, np.nan), **style)
            ax_cw.plot(x, np.where(cw > 0, cw, np.nan), **style)
            ax_ok.plot(x, [r["image_ok_rate"] * 100 for r in pts], label=label, **style)
        # Theory (ideal channel) for each config.
        ax_cw.plot(xs, measure.theory_codeword_failure(xs, params.rs_parity), color=MUTED,
                   lw=1.2, ls=ls)

    ax_ber.plot(xs, measure.theory_ber_4fsk(xs), color=MUTED, lw=1.2, ls="--")

    ax_ber.set_yscale("log")
    ax_ber.set_ylim(1e-6, 0.6)
    ax_ber.set_title("Raw bit error rate (before FEC)", color=INK, loc="left", fontsize=11)
    ax_ber.set_ylabel("BER", color=INK_2)
    ax_cw.set_yscale("log")
    ax_cw.set_ylim(1e-3, 1.5)
    ax_cw.set_title("Packets lost (codeword not decodable)", color=INK, loc="left", fontsize=11)
    ax_cw.set_ylabel("fraction lost", color=INK_2)
    ax_ok.set_ylim(-3, 103)
    ax_ok.set_title(f"Image received intact ({n_bytes} B)", color=INK, loc="left", fontsize=11)
    ax_ok.set_ylabel("success, %", color=INK_2)

    for ax in (ax_ber, ax_cw, ax_ok):
        ax.set_facecolor(SURFACE)
        ax.set_xlabel("SNR in 3 kHz, dB", color=INK_2)
        ax.grid(True, which="major", color=GRID, lw=0.8)
        ax.tick_params(colors=MUTED, labelcolor=INK_2)
        for side in ("top", "right"):
            ax.spines[side].set_visible(False)
        for side in ("left", "bottom"):
            ax.spines[side].set_color(AXIS)

    handles, labels = ax_ok.get_legend_handles_labels()
    handles.append(plt.Line2D([], [], color=MUTED, lw=1.2))
    labels.append("theory, ideal channel (grey)")
    fig.legend(handles, labels, loc="lower center", ncol=min(4, len(labels)), frameon=False,
               fontsize=9, labelcolor=INK_2)
    fig.suptitle(f"4-FSK 500 bit/s  -  {trials} trials per point", color=INK_2,
                 fontsize=10, x=0.01, ha="left")
    n_legend_rows = -(-len(labels) // 4)
    fig.tight_layout(rect=(0, 0.05 * n_legend_rows + 0.02, 1, 1))
    fig.savefig(path, dpi=120, facecolor=SURFACE)
    plt.close(fig)


def main() -> int:
    ap = argparse.ArgumentParser(description="BER / packet loss / image success vs SNR")
    ap.add_argument("--channels", nargs="+", choices=channel.MODELS,
                    default=list(channel.MODELS))
    ap.add_argument("--configs", nargs="+", default=["32/4e+20"],
                    help='protocol configs "RS_PARITY/DEPTH[e][+REPAIR%%]", e.g. 0/1 32/4 32/4e+20')
    ap.add_argument("--snr-min", type=float, default=-2)
    ap.add_argument("--snr-max", type=float, default=12)
    ap.add_argument("--snr-step", type=float, default=1)
    ap.add_argument("--trials", type=int, default=3)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out", type=Path, default=Path("../out/sweep"))
    args = ap.parse_args()

    configs = [(c, parse_config(c)) for c in args.configs]
    snrs = list(np.arange(args.snr_min, args.snr_max + 1e-9, args.snr_step).round(2))
    t0 = time.time()
    rows = run_sweep(args.channels, configs, snrs, args.trials, args.bytes, args.seed)

    args.out.parent.mkdir(parents=True, exist_ok=True)
    csv_path, png_path = args.out.with_suffix(".csv"), args.out.with_suffix(".png")
    write_csv(rows, csv_path)
    plot(rows, args.channels, configs, args.bytes, args.trials, png_path)
    print(f"Done in {time.time() - t0:.0f} s. Written: {csv_path}, {png_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
