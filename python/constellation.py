"""What the OFDM receiver saw, point by point: which carriers a room (or a radio) spoils.

    python constellation.py NAME [NAME2 ...] [--tx N] [--dir DIR] [--format png|svg|pdf]

NAME is a recording (out/live/phone/live_X.wav) or its stem (live_X). First write its
dump with the Rust core (the receiver the apps run, first pass only):

    cd ../core
    cargo run --release -p phonon-core --example constellation -- out/live/phone/live_X.wav

That gives DIR/live_X.bin + .json (default DIR = out/constellation). For every
transmission with OFDM data blocks this writes DIR/live_X_txN.png (or .svg / .pdf):
  1. the constellation: every equalised data point, coloured by its carrier's frequency
     (dropout symbols, weight 0, left out);
  2. SNR per carrier, two ways: from the pilots (the receiver's own noise estimate,
     |H|^2 / pilot noise, not biased by decisions) and decision-directed (the scatter
     around the nearest constellation point; optimistic where decisions are wrong, so it
     saturates near the constellation's own spacing at low SNR);
  3. the channel |H| per carrier (median over the blocks): the room's notches;
  4. SNR per block in time (the receiver's own value) with the blocks whose first pass
     lost codewords in red.
Two or more recordings are also overlaid in DIR/compare_snr.png (pilot SNR per carrier).

SNR here is per carrier (Es/N0 of one carrier), the receiver's SNR bar subtracts a
profile bias (air: 2.1 dB) from the median of the same per-carrier values.
"""
import argparse
import json
import os
import sys

import numpy as np

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
FIELDS = 7  # z.re, z.im, ideal.re, ideal.im, weight, carrier index, dump index


def load(stem, folder):
    with open(os.path.join(folder, stem + ".json"), encoding="utf-8") as f:
        meta = json.load(f)
    rec = np.fromfile(os.path.join(folder, stem + ".bin"), dtype="<f4").reshape(-1, FIELDS)
    return meta, rec


def data_dumps(meta, tx):
    """The first-pass data blocks of transmission `tx`: the dumps of the main thread
    with the most points per bit set (the BPSK header blocks have bpc [1]), a retry of
    the same block (same start, right after it) counted once."""
    dumps = [(i, d) for i, d in enumerate(meta["dumps"]) if d["tx"] == tx and d["thread"] == "main"]
    if not dumps:
        return []
    top = max(max(d["bpc"]) for _, d in dumps)
    out = []
    for i, d in dumps:
        if max(d["bpc"]) != top:
            continue
        if out and out[-1][1]["start"] == d["start"]:
            continue  # the retry of the block just before
        out.append((i, d))
    return out


def per_carrier(meta, rec, dumps):
    """Arrays per carrier: Hz, pilot SNR dB, decision-directed SNR dB, |H| dB."""
    key = dumps[0][1]["carriers"]
    hz = np.array(meta["carriers_hz"][key])
    nc = len(hz)
    ids = np.array([i for i, _ in dumps])
    sel = np.isin(rec[:, 6].astype(np.int64), ids) & (rec[:, 4] > 0)
    r = rec[sel]
    z = r[:, 0] + 1j * r[:, 1]
    ideal = r[:, 2] + 1j * r[:, 3]
    car = r[:, 5].astype(np.int64)
    err = np.bincount(car, np.abs(z - ideal) ** 2, minlength=nc)
    sig = np.bincount(car, np.abs(ideal) ** 2, minlength=nc)
    cnt = np.bincount(car, minlength=nc)
    with np.errstate(divide="ignore", invalid="ignore"):
        dd = np.where(cnt > 0, 10 * np.log10(sig / np.maximum(err, 1e-30)), np.nan)
    h = np.array([d["h_db"] for _, d in dumps])
    noise = np.array([d["noise_db"] for _, d in dumps])
    # carriers without a pilot look have h = 0 (-300 dB): not data, leave them out
    h = np.where(h < -200, np.nan, h)
    h_med = np.nanmedian(h, axis=0)
    pilot = np.nanmedian(h - noise, axis=0)
    return hz, pilot, dd, h_med, z, car, ideal


def plot_tx(stem, meta, rec, tx, out_path):
    import matplotlib
    matplotlib.use("Agg")  # no window, file only
    import matplotlib.pyplot as plt

    dumps = data_dumps(meta, tx)
    t = meta["transmissions"][tx] if tx < len(meta["transmissions"]) else {}
    hz, pilot, dd, h_med, z, car, ideal = per_carrier(meta, rec, dumps)

    fig = plt.figure(figsize=(20, 11))
    grid = fig.add_gridspec(2, 6)
    title = (f"{stem}  tx {tx}: {t.get('modem')}  "
             f"{'complete' if t.get('ok') else 'NOT complete'}, codewords lost {t.get('lost')}/{t.get('total')}  "
             f"({len(dumps)} first-pass blocks)")
    fig.suptitle(title)

    ax = fig.add_subplot(grid[0, 0:2])
    rng = np.random.default_rng(0)  # a fixed sample of the points: the same picture every run
    pick = rng.choice(len(z), min(len(z), 300_000), replace=False) if len(z) else []
    sc = ax.scatter(z.real[pick], z.imag[pick], c=hz[car[pick]], s=0.2, cmap="turbo", linewidths=0,
                    vmin=hz.min(), vmax=hz.max())
    ax.set_aspect("equal")
    lim = np.percentile(np.abs(np.concatenate([z.real, z.imag])), 99.9) * 1.05 if len(z) else 1
    ax.set_xlim(-lim, lim)
    ax.set_ylim(-lim, lim)
    ax.set_title("equalised data points (colour = carrier Hz)")
    fig.colorbar(sc, ax=ax, label="Hz")

    # the corner zoomed in, every point: with dense QAM the whole square hides the grid,
    # here one sees whether the points still sit on their own spots
    ax = fig.add_subplot(grid[0, 2:4])
    levels = np.unique(np.round(ideal.real, 5)) if len(z) else np.array([0.0, 1.0])
    step = np.min(np.diff(levels)) if len(levels) > 1 else 1.0
    top = levels.max()
    c0, c1 = top - 7.5 * step, top + 1.5 * step  # the 8 x 8 outermost points of the corner
    box = (z.real > c0) & (z.real < c1) & (z.imag > c0) & (z.imag < c1)
    ax.scatter(z.real[box], z.imag[box], c=hz[car[box]], s=0.8, cmap="turbo", linewidths=0,
               vmin=hz.min(), vmax=hz.max())
    corner = levels[levels > c0]
    gx, gy = np.meshgrid(corner, corner)
    ax.plot(gx.ravel(), gy.ravel(), "k+", ms=6, mew=0.8)
    ax.set_xlim(c0, c1)
    ax.set_ylim(c0, c1)
    ax.set_aspect("equal")
    ax.set_title(f"top-right corner (+ = ideal points), {int(box.sum())} points")

    ax = fig.add_subplot(grid[0, 4:6])
    ax.plot(hz, pilot, lw=0.8, label="from pilots (|H|² / pilot noise)")
    ax.plot(hz, dd, lw=0.8, alpha=0.7, label="decision-directed (EVM)")
    ax.axhline(np.nanmedian(pilot), color="k", lw=0.6, ls="--",
               label=f"median pilot SNR {np.nanmedian(pilot):.1f} dB")
    ax.set_xlabel("Hz")
    ax.set_ylabel("SNR per carrier, dB")
    ax.grid(True, alpha=0.3)
    ax.legend(fontsize=8)
    ax.set_title("SNR per carrier")

    ax = fig.add_subplot(grid[1, 0:3])
    ax.plot(hz, h_med - np.nanmax(h_med), lw=0.8)
    ax.set_xlabel("Hz")
    ax.set_ylabel("|H|, dB (0 = strongest carrier)")
    ax.grid(True, alpha=0.3)
    ax.set_title("channel per carrier (median over blocks)")

    ax = fig.add_subplot(grid[1, 3:6])
    ts = [d["fed_s"] for _, d in dumps]
    ax.plot(ts, [d["snr_db"] if d["snr_db"] is not None else np.nan for _, d in dumps], ".-", lw=0.6, ms=3,
            label="block SNR (receiver)")
    bad = [b for b in meta["blocks"] if b["tx"] == tx and b["ok"] < b["n"]]
    if bad:
        ax.plot([b["fed_s"] for b in bad], [b["snr_db"] if b["snr_db"] is not None else np.nan for b in bad],
                "rx", ms=5, label=f"first pass lost codewords ({len(bad)} blocks)")
    ax.set_xlabel("audio fed, s (the block was read by then)")
    ax.set_ylabel("dB")
    ax.grid(True, alpha=0.3)
    ax.legend(fontsize=8)
    ax.set_title("SNR per block")

    fig.tight_layout()
    fig.savefig(out_path, dpi=110)
    plt.close(fig)
    return hz, pilot


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("names", nargs="+", help="recordings or their stems")
    ap.add_argument("--tx", type=int, help="only this transmission (0 = the first)")
    ap.add_argument("--dir", default=os.path.join(ROOT, "out", "constellation"))
    ap.add_argument("--format", default="png", choices=["png", "svg", "pdf"])
    a = ap.parse_args()
    curves = []
    for name in a.names:
        stem = os.path.splitext(os.path.basename(name))[0]
        if not os.path.exists(os.path.join(a.dir, stem + ".json")):
            print(f"{stem}: no dump in {a.dir}; first run the constellation example (see --help)")
            continue
        meta, rec = load(stem, a.dir)
        txs = [a.tx] if a.tx is not None else range(len(meta["transmissions"]) + 1)
        for tx in txs:
            dumps = data_dumps(meta, tx)
            if not dumps or max(dumps[0][1]["bpc"]) < 2 and a.tx is None:
                continue  # no OFDM data (FSK, analog without blocks, or a header only)
            out = os.path.join(a.dir, f"{stem}_tx{tx}.{a.format}")
            hz, pilot = plot_tx(stem, meta, rec, tx, out)
            modem = meta["transmissions"][tx]["modem"] if tx < len(meta["transmissions"]) else "?"
            curves.append((f"{stem} tx{tx} {modem}", hz, pilot))
            print(f"{stem} tx {tx} ({modem}): median pilot SNR {np.nanmedian(pilot):.1f} dB, "
                  f"carriers below median-10 dB: {int(np.sum(pilot < np.nanmedian(pilot) - 10))}/{len(hz)} -> {out}")
    if len(curves) > 1:
        import matplotlib
        matplotlib.use("Agg")
        import matplotlib.pyplot as plt
        fig, ax = plt.subplots(figsize=(16, 7))
        for label, hz, pilot in curves:
            ax.plot(hz, pilot, lw=0.7, label=label)
        ax.set_xlabel("Hz")
        ax.set_ylabel("SNR per carrier (pilots), dB")
        ax.grid(True, alpha=0.3)
        ax.legend(fontsize=8)
        fig.tight_layout()
        out = os.path.join(a.dir, f"compare_snr.{a.format}")
        fig.savefig(out, dpi=110)
        print("->", out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
