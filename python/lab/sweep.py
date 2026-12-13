"""Measure BER, packet loss and image success versus SNR.

Usage:
    python lab/sweep.py [--channels ideal fm acoustic] [--configs fsk4:ldpc/4+20 qpsk:ldpc12/4+20]
                    [--snr-min -2] [--snr-max 12] [--snr-step 1] [--ppm 0]
                    [--trials 3] [--bytes 4000] [--seed 1] [--jobs 0] [--out ../out/sweeps/sweep]
                    [--ir ../out/hwtest/REC_ir.wav ...]   (measured channels)

--configs: protocol settings to compare, each "[MODEM:]FEC/DEPTH[+REPAIR%]":
    MODEM     fsk4 (default), bpsk, qpsk, 16qam (the OFDM variants)
    FEC       the core's LDPC codes: ldpc (rate 7/8), ldpc23, ldpc12
    ldpc/4    LDPC 7/8, 4 codewords interleaved, no fountain repair
    ldpc/4+20 same + 20 % fountain repair symbols (default)
    The raw BER (before FEC) is measured whatever the code: it compares the coded
    bytes sent with those demodulated.
--ppm: sound-card clock error between TX and RX, applied to every channel.
--snr-ref peak: SNR against the PEAK level (fair for peak-limited radios).

The Rust core sends and receives (measure.py, DECISIONS I4: what the apps run);
the channel models are channel.py's.

Writes <out>.csv (the numbers) and <out>.png (the plot), and prints a table
with the expected run time first and the remaining time on every line.
--bytes 4000 is roughly one 320x240 WebP image, so "image ok" is meaningful.
"""

import argparse
import csv
import dataclasses
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

import numpy as np

from phonon import channel, measure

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
# Channels made on the command line (--ssb-offsets, --ir) have no fixed colour:
# they take these in the order they are listed.
EXTRA_COLORS = ["#2a78d6", "#eb6834", "#1baf7a", "#eda100", "#e87ba4", "#008300", "#6250d6"]
# Second encoding: the protocol config is shown by line style.
CONFIG_STYLES = ["-", "--", ":", "-."]
INK, INK_2, MUTED = "#0b0b0b", "#52514e", "#898781"
GRID, AXIS, SURFACE = "#e1e0d9", "#c3c2b7", "#fcfcfb"

MODEM_ALIASES = {"fsk4": "fsk4", "bpsk": "narrow-bpsk", "qpsk": "narrow-qpsk", "16qam": "narrow-16qam"}

# Processing time per second of simulated audio, measured on the development PC.
# Only used for the estimate printed BEFORE the sweep starts; after that the
# remaining time is extrapolated from the actual progress.
SECONDS_PER_AIRTIME_SECOND = 0.1  # one process; measured 0.09-0.13 (2026-12-14, narrow, LDPC, fading channels)


def parse_config(text: str) -> measure.Config:
    """ "ldpc/4" -> 4-FSK, LDPC rate 7/8, depth 4, no repair symbols;
        "qpsk:ldpc12/4+20" -> OFDM QPSK, LDPC rate 1/2, 20 % fountain repair."""
    modem, _, text = text.rpartition(":")
    text, _, repair = text.partition("+")
    fec, depth = text.split("/")
    modem = MODEM_ALIASES.get(modem or "fsk4", modem)  # short alias or full modem name
    return measure.Config(modem=modem, fec=fec, depth=int(depth), repair=float(repair or 0) / 100)


def fmt_duration(seconds: float) -> str:
    seconds = int(round(seconds))
    return f"{seconds // 60} min {seconds % 60:02d} s" if seconds >= 60 else f"{seconds} s"


def _point(model, cfg_text, params, snr, trials, n_bytes, seed, i_snr, snr_ref):
    """One (channel, config, SNR) point: its trials and its CSV row. Runs in a worker
    process. Its noise comes from its own generator seeded by (seed, SNR index): every
    config and channel sees the same noise at the same SNR step (a fair comparison), and
    the result does not depend on which worker runs it or in what order."""
    rng = np.random.default_rng([seed, i_snr])
    res = [measure.run_trial(model, snr, n_bytes, rng, params, snr_ref) for _ in range(trials)]
    bits = sum(r.n_bits for r in res)
    errors = sum(r.bit_errors for r in res)
    cw_total = sum(r.codewords_total for r in res)
    cw_failed = sum(r.codewords_failed for r in res)
    ok = sum(r.image_ok for r in res) / trials
    return {
        "channel": model.name, "config": cfg_text, "label": params.info(n_bytes)["label"],
        "modem": params.modem, "airtime_s": round(params.info(n_bytes)["airtime_s"], 2),
        "snr_db": snr, "bit_errors": errors, "bits": bits, "ber": errors / bits,
        "codewords_total": cw_total, "codewords_failed": cw_failed,
        "cw_fail_rate": cw_failed / max(cw_total, 1), "image_ok_rate": ok,
    }


def run_sweep(names, configs, snrs, trials, n_bytes, seed, ppm, snr_ref="average", models=None,
              jobs=0):
    """jobs: worker processes (0 = one per CPU core). The points are independent, so they
    run in parallel; the rows come back in the plan's order whatever order they finish in."""
    models = models or channel.MODELS
    jobs = jobs or os.cpu_count() or 1
    # Every point costs roughly (trials x airtime); used for the time estimates.
    cost = {c: trials * p.info(n_bytes)["airtime_s"] for c, p in configs}
    total_cost = len(names) * len(snrs) * sum(cost.values())
    n_points = len(names) * len(snrs) * len(configs)
    print(f"Plan: {n_points} points x {trials} trials = {n_points * trials} transmissions, "
          f"{fmt_duration(total_cost)} of audio on {jobs} processes. Expected run time: "
          f"~{fmt_duration(total_cost * SECONDS_PER_AIRTIME_SECOND / jobs)}", flush=True)
    for c, p in configs:
        info = p.info(n_bytes)
        print(f"  {c:16s} {info['label']}: {info['bit_rate']:.0f} bit/s raw, "
              f"{info['airtime_s']:.1f} s per {n_bytes}-byte image", flush=True)
    t0 = time.time()
    done_cost = 0.0

    plan = []
    for name in names:
        model = dataclasses.replace(models[name], clock_ppm=ppm) if ppm else models[name]
        for cfg_text, params in configs:
            for i_snr, snr in enumerate(snrs):
                plan.append((model, cfg_text, params, snr, trials, n_bytes, seed, i_snr, snr_ref))
    rows = [None] * len(plan)
    # Processes, not threads: most of a trial is Python (the channel model), which one
    # process runs on one core only.
    with ProcessPoolExecutor(max_workers=jobs) as pool:
        futures = {pool.submit(_point, *args): i for i, args in enumerate(plan)}
        for fut in as_completed(futures):
            i = futures[fut]
            row = rows[i] = fut.result()
            done_cost += cost[row["config"]]
            left = (time.time() - t0) / done_cost * (total_cost - done_cost)
            print(f"  {row['channel']:9s} {row['config']:14s} SNR {row['snr_db']:5.1f} dB   "
                  f"BER {row['ber']:8.2e}   packets lost {row['cw_fail_rate'] * 100:5.1f} %   "
                  f"image ok {row['image_ok_rate'] * 100:5.1f} %   [left ~{fmt_duration(left)}]",
                  flush=True)
    return rows


def write_csv(rows, path: Path):
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)


def plot(rows, names, configs, n_bytes, trials, ppm, path: Path, snr_ref="average"):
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
            color = CHANNEL_COLORS.get(name) or EXTRA_COLORS[names.index(name) % len(EXTRA_COLORS)]
            style = dict(color=color, lw=2, ls=ls, marker="o", ms=4)
            label = f"{name}  {cfg_text}  ({params.info(n_bytes)['airtime_s']:.0f} s/image)"
            ber = np.array([r["ber"] for r in pts])
            cw = np.array([r["cw_fail_rate"] for r in pts])
            # Zero cannot be drawn on a log axis: leave a gap there.
            ax_ber.plot(x, np.where(ber > 0, ber, np.nan), **style)
            ax_cw.plot(x, np.where(cw > 0, cw, np.nan), **style)
            ax_ok.plot(x, [r["image_ok_rate"] * 100 for r in pts], label=label, **style)
        # Theory (ideal AWGN channel) for this config's modem's raw BER. The
        # formulas use the AVERAGE power; with the peak reference they only hold
        # for constant-envelope FSK (peak reference = average for a sine).
        if snr_ref == "average" or params.modem == "fsk4":
            ax_ber.plot(xs, measure.theory_ber(xs, params.modem), color=MUTED, lw=1.2, ls=ls)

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
        ax.set_xlabel(f"SNR in 3 kHz, dB ({snr_ref} power reference)", color=INK_2)
        ax.grid(True, which="major", color=GRID, lw=0.8)
        ax.tick_params(colors=MUTED, labelcolor=INK_2)
        for side in ("top", "right"):
            ax.spines[side].set_visible(False)
        for side in ("left", "bottom"):
            ax.spines[side].set_color(AXIS)

    handles, labels = ax_ok.get_legend_handles_labels()
    handles.append(plt.Line2D([], [], color=MUTED, lw=1.2))
    labels.append("theory, ideal channel (grey, same line style)")
    fig.legend(handles, labels, loc="lower center", ncol=min(3, len(labels)), frameon=False,
               fontsize=9, labelcolor=INK_2)
    clock = f"  -  clock error {ppm:g} ppm" if ppm else ""
    fig.suptitle(f"{trials} trials per point{clock}", color=INK_2,
                 fontsize=10, x=0.01, ha="left")
    n_legend_rows = -(-len(labels) // 3)
    fig.tight_layout(rect=(0, 0.05 * n_legend_rows + 0.02, 1, 1))
    fig.savefig(path, dpi=120, facecolor=SURFACE)
    plt.close(fig)


def main() -> int:
    ap = argparse.ArgumentParser(description="BER / packet loss / image success vs SNR")
    ap.add_argument("--channels", nargs="+", choices=channel.SNR_MODELS,
                    default=list(channel.SNR_MODELS))   # RF models (CNR): experiments/e33_radio.py
    ap.add_argument("--configs", nargs="+", default=["fsk4:ldpc/4+20"],
                    help='"[MODEM:]FEC/DEPTH[+REPAIR%%]", e.g. ldpc/4+20 qpsk:ldpc12/4+20')
    ap.add_argument("--snr-min", type=float, default=-2)
    ap.add_argument("--snr-max", type=float, default=12)
    ap.add_argument("--snr-step", type=float, default=1)
    ap.add_argument("--ppm", type=float, default=0.0, help="TX/RX clock error, ppm")
    ap.add_argument("--snr-ref", choices=["average", "peak"], default="average",
                    help="SNR relative to mean power, or to a sine with the same peak "
                         "(fair for peak-limited radios: FM deviation, DAC full scale)")
    ap.add_argument("--ir", type=Path, nargs="+", default=[],
                    help="measured impulse responses (REC_ir.wav): each adds a channel "
                         "'ir:NAME' = ideal + that response")
    ap.add_argument("--ssb-offsets", type=float, nargs="+", default=[],
                    help="mistuned SSB: each offset (Hz) adds a channel 'ssb2300:+OFFSET' = "
                         "a 300-2300 Hz filter + that tuning offset; replaces --channels")
    ap.add_argument("--trials", type=int, default=3)
    ap.add_argument("--bytes", type=int, default=4000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--jobs", type=int, default=0,
                    help="worker processes, one point each (default 0 = one per CPU core)")
    ap.add_argument("--out", type=Path, default=Path("../out/sweeps/sweep"))
    args = ap.parse_args()

    configs = [(c, parse_config(c)) for c in args.configs]
    snrs = list(np.arange(args.snr_min, args.snr_max + 1e-9, args.snr_step).round(2))
    t0 = time.time()
    models = dict(channel.MODELS)
    if args.ssb_offsets:
        # A narrow SSB receiver filter (the WebSDR of HARDWARE_TESTS run 22), tuned off by
        # each offset. Order 8: crystal / DSP SSB filters are much steeper than order 4.
        # The 0 Hz channel through the SAME filter is the reference, so the threshold
        # shift shows the offset alone, not the narrower band.
        args.channels = []
        for off in args.ssb_offsets:
            m = channel.ChannelModel(f"ssb2300:{off:+.0f}",
                                     f"SSB 300-2300 Hz filter, {off:+.0f} Hz tuning offset",
                                     band_hz=(300.0, 2300.0), filter_order=8,
                                     freq_offset_hz=off)
            models[m.name] = m
            args.channels.append(m.name)
    for path in args.ir:
        m = channel.measured_model(path)
        models[m.name] = m
        args.channels.append(m.name)
    rows = run_sweep(args.channels, configs, snrs, args.trials, args.bytes, args.seed, args.ppm,
                     args.snr_ref, models, args.jobs)

    args.out.parent.mkdir(parents=True, exist_ok=True)
    csv_path, png_path = args.out.with_suffix(".csv"), args.out.with_suffix(".png")
    write_csv(rows, csv_path)
    plot(rows, args.channels, configs, args.bytes, args.trials, args.ppm, png_path, args.snr_ref)
    print(f"Done in {fmt_duration(time.time() - t0)}. Written: {csv_path}, {png_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
