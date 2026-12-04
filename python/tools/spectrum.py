"""High-resolution spectrum of a recording: what the room, the speaker and the mic did.

    python tools/spectrum.py REC.wav [REC2.wav ...] [--from S] [--to S] [--out DIR]

For each recording, writes DIR/NAME.png (default out/fft/) with two panels:
  1. a spectrogram (8192-point FFT = 5.9 Hz bins, 50 % overlap), time downwards like
     the app's waterfall: fixed notches are vertical stripes;
  2. the average spectrum over the chosen time range (Welch, 65536 points = 0.73 Hz),
     in dB, so the depth and spacing of the notches can be read off.
Two or more files are also overlaid in DIR/compare.png (average spectra only).
--format svg|pdf also writes each average spectrum alone as a vector file, DIR/NAME_avg.svg
(.pdf), and the overlay as DIR/compare.svg (.pdf): sharp at any zoom, for reading notches.

A comb of notches spaced df apart means an echo whose path is c / df longer than the
direct one (343 m/s / 1500 Hz = 23 cm). Energy above the signal band, rising with the
volume, would mean distortion in the speaker.
"""
import argparse
import os
import sys

import numpy as np
from scipy import signal

from phonon.audio_io import load_recording

FS = 48000


def average_spectrum(x):
    """Welch average: long segments for fine frequency detail, Hann window."""
    nper = min(65536, len(x))
    f, p = signal.welch(x, FS, window="hann", nperseg=nper, noverlap=nper // 2)
    return f, 10 * np.log10(p + 1e-20)


def plot_one(path, x, out_png):
    import matplotlib
    matplotlib.use("Agg")  # no window, file only
    import matplotlib.pyplot as plt

    fig, (ax1, ax2) = plt.subplots(2, 1, figsize=(16, 10),
                                   gridspec_kw={"height_ratios": [3, 2]})
    f, t, s = signal.spectrogram(x, FS, window="hann", nperseg=8192, noverlap=4096)
    db = 10 * np.log10(s + 1e-20)
    top = np.percentile(db, 99.5)
    ax1.set_title(os.path.basename(path) + "  (8192-pt FFT, 5.9 Hz)")
    # frequency across, time downwards as in the app (origin="upper" + extent top = t[0])
    ax1.imshow(db.T, aspect="auto", origin="upper", cmap="magma",
               extent=[f[0], f[-1], t[-1], t[0]], vmin=top - 70, vmax=top)
    ax1.set_xlabel("Hz")
    ax1.set_ylabel("time, s")

    fa, pa = average_spectrum(x)
    ax2.plot(fa, pa, lw=0.5)
    ax2.set_xlim(0, FS / 2)
    ax2.set_ylim(pa.max() - 80, pa.max() + 3)
    ax2.set_xlabel("Hz")
    ax2.set_ylabel("dB")
    ax2.grid(True, alpha=0.3)
    ax2.set_title("average spectrum (Welch 65536 pt, 0.73 Hz)")
    fig.tight_layout()
    fig.savefig(out_png, dpi=110)
    plt.close(fig)
    return fa, pa


def plot_avg_vector(name, f, p, out_path):
    """The average spectrum alone, as a vector file (the spectrogram stays raster in the PNG)."""
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    fig, ax = plt.subplots(figsize=(16, 6))
    ax.plot(f, p, lw=0.4)
    ax.set_xlim(0, FS / 2)
    ax.set_ylim(p.max() - 80, p.max() + 3)
    ax.set_xlabel("Hz")
    ax.set_ylabel("dB")
    ax.grid(True, alpha=0.3)
    ax.set_title(name + "  average spectrum (Welch 65536 pt, 0.73 Hz)")
    fig.tight_layout()
    fig.savefig(out_path)
    plt.close(fig)


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--from", dest="t0", type=float, default=0.0, help="start, s")
    ap.add_argument("--to", dest="t1", type=float, default=None, help="end, s")
    ap.add_argument("--out", default=os.path.join("..", "out", "fft"))
    ap.add_argument("--format", default="png", choices=["png", "svg", "pdf"],
                    help="svg / pdf: also the average spectra as vector files")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)

    spectra = []
    for path in a.files:
        x, _ = load_recording(path)  # mono float at 48 kHz (+ the original rate), any format
        x = x[int(a.t0 * FS): None if a.t1 is None else int(a.t1 * FS)]
        name = os.path.splitext(os.path.basename(path))[0]
        png = os.path.join(a.out, name + ".png")
        spectra.append((name, *plot_one(path, x, png)))
        print("->", png)
        if a.format != "png":
            vec = os.path.join(a.out, f"{name}_avg.{a.format}")
            plot_avg_vector(name, *spectra[-1][1:], vec)
            print("->", vec)

    if len(spectra) > 1:
        import matplotlib.pyplot as plt
        fig, ax = plt.subplots(figsize=(16, 6))
        for name, f, p in spectra:
            ax.plot(f, p - p.max(), lw=0.5, label=name)  # each normalised to its peak
        ax.set_xlim(0, FS / 2)
        ax.set_ylim(-80, 3)
        ax.set_xlabel("Hz")
        ax.set_ylabel("dB re peak")
        ax.grid(True, alpha=0.3)
        ax.legend()
        fig.tight_layout()
        png = os.path.join(a.out, "compare.png")
        fig.savefig(png, dpi=110)
        print("->", png)
        if a.format != "png":
            vec = os.path.join(a.out, f"compare.{a.format}")
            fig.savefig(vec)
            print("->", vec)
    return 0


if __name__ == "__main__":
    sys.exit(main())
