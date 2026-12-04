"""Measure a real audio path (speaker -> mic, radio, cable) with a probe signal.

Usage:
    python tools/probe.py make OUT.wav                 # write the probe (12.8 s)
    python tools/probe.py analyze REC.(wav|m4a|...)    # report + plot REC_probe.png

Play OUT.wav through the path under test at the SAME volume you will use for
real transmissions, record it (any format, any sample rate; start recording
before playback, stop after it), then analyze the recording. See
core/phonon-core/src/probe.rs for what is measured and how (the same code as the
apps' Channel screen).

Example:
    python tools/probe.py make ../out/hwtest/probe.wav
    python tools/probe.py analyze ../out/hwtest/rec_probe_1m.m4a
"""

import argparse
import sys
from pathlib import Path

import numpy as np

from phonon import audio_io, probe

INK, INK_2, MUTED = "#0b0b0b", "#52514e", "#898781"
GRID, AXIS, SURFACE = "#e1e0d9", "#c3c2b7", "#fcfcfb"


def print_report(r: probe.ProbeReport, rate_in: int) -> None:
    print(f"Input:     {rate_in} Hz{' (resampled to 48000)' if rate_in != 48000 else ''}, "
          f"peak {r.rec_peak_dbfs:+.1f} dBFS, noise {r.noise_dbfs_3k:+.1f} dBFS in 3 kHz")
    print(f"Sweep:     {r.sweep_hz[0]:.0f}-{r.sweep_hz[1]:.0f} Hz")
    print(f"Sync:      scores {r.sync_scores[0]:.2f} / {r.sync_scores[1]:.2f}, "
          f"clock {r.clock_ppm:+.1f} ppm, freq offset {r.freq_offset_hz:+.1f} Hz")
    steps = "  ".join(f"{tx:+.0f}->{dev:+.1f}" for tx, dev in zip(probe.STEPS_DB, r.steps_deviation_db))
    print(f"Linearity: level error per step (dB): {steps}")
    print(f"           distortion (THD) at full level {r.steps_thd_pct[-1]:.1f} %")
    print()
    print("Profile    band, Hz       SNR (peak, 3 kHz)  echo SIR  effective")
    for b in r.bands:
        print(f"  {b.name:9s} {b.band_hz[0]:5.0f}-{b.band_hz[1]:<6.0f} {b.snr_db:8.1f} dB"
              f"       {b.sir_db:6.1f} dB  {b.effective_db:6.1f} dB")
    print("  (SIR = echo energy inside the profile's cyclic prefix / outside it;"
          " effective = noise and echo combined)")
    if r.extra_bands:
        print("High bands (no profile yet; SIR with the air profile's prefix):")
        for b in r.extra_bands:
            print(f"  {b.name:9s} {b.band_hz[0]:5.0f}-{b.band_hz[1]:<6.0f} {b.snr_db:8.1f} dB"
                  f"       {b.sir_db:6.1f} dB  {b.effective_db:6.1f} dB")
    print()
    ok = r.suggest
    if ok:
        print("Try first:  " + ", ".join(f"{m} ({eff:.0f} >= {db:.0f} dB, run {run})"
                                         for m, eff, db, run in ok))
    else:
        print("Try first:  no mode has worked on a path this poor yet; try fsk4 anyway, "
              "then move closer / louder")
    print("            (effective SNR at which the mode worked in a real run, "
          "HARDWARE_TESTS.md; only a hint, decode.py decides)")
    for w in r.warnings:
        print(f"WARNING:   {w}")


def plot(r: probe.ProbeReport, title: str, path: Path) -> bool:
    import matplotlib
    matplotlib.use("Agg")  # draw to a file, no window needed
    import matplotlib.pyplot as plt

    fig, (ax_f, ax_ir, ax_lin) = plt.subplots(
        1, 3, figsize=(15, 4.8), facecolor=SURFACE, gridspec_kw={"width_ratios": [1.6, 1.2, 0.8]})

    # 1. SNR across frequency: where is the channel usable?
    top = r.sweep_hz[1] / 1.03          # highest frequency the sweep measured
    m = (r.freqs >= 100) & (r.freqs <= top)
    # Smooth over ~1/6 octave for readability (the raw 5 Hz bins are noisy).
    f, snr = r.freqs[m], r.snr_density_db[m]
    lin = 10 ** (snr / 10)
    smooth = np.array([np.mean(lin[(f >= fc / 1.06) & (f <= fc * 1.06)]) for fc in f])
    ax_f.plot(f, 10 * np.log10(smooth), color=INK, lw=1.6)
    # Each profile's band as a bar along the bottom, labelled with its result.
    trans = ax_f.get_xaxis_transform()  # x in data units, y in axes fraction
    for b, y in zip(r.bands, (0.04, 0.15, 0.26, 0.37)):
        color = probe.PROFILE_COLORS[b.name]
        ax_f.plot(b.band_hz, (y, y), color=color, lw=5, solid_capstyle="butt", transform=trans)
        ax_f.annotate(f"{b.name}: {b.effective_db:.0f} dB effective", xy=(b.band_hz[0], y),
                      xycoords=trans, xytext=(0, 5), textcoords="offset points",
                      color=color, fontsize=9, va="bottom")
    ax_f.set_xscale("log")
    ax_f.set_xlim(100, top)
    ax_f.set_ylim(bottom=max(ax_f.get_ylim()[0], -30))
    ax_f.set_title("SNR per frequency (peak ref., as if in 3 kHz)", color=INK, loc="left", fontsize=11)
    ax_f.set_xlabel("frequency, Hz", color=INK_2)
    ax_f.set_ylabel("dB", color=INK_2)

    # 2. Impulse response: how long do the echoes last?
    ax_ir.plot(r.ir_t_ms, r.ir_db, color=INK, lw=1.0)
    for (name, guard_ms), y in zip(probe.GUARD_MS.items(), (0.97, 0.90, 0.83, 0.76)):
        ax_ir.axvline(guard_ms, color=probe.PROFILE_COLORS[name], lw=1.4, ls="--")
        ax_ir.annotate(f"{name} prefix", xy=(guard_ms, y), xycoords=("data", "axes fraction"),
                       color=probe.PROFILE_COLORS[name], fontsize=9, va="top", ha="left",
                       xytext=(3, 0), textcoords="offset points")
    ax_ir.set_ylim(-60, 3)
    ax_ir.set_xlim(r.ir_t_ms[0], r.ir_t_ms[-1])
    ax_ir.set_title("Impulse response (energy)", color=INK, loc="left", fontsize=11)
    ax_ir.set_xlabel("delay after the main path, ms", color=INK_2)
    ax_ir.set_ylabel("dB re peak", color=INK_2)

    # 3. Level linearity: AGC / limiter bend this line.
    tx = np.array(probe.STEPS_DB)
    ax_lin.plot(tx, tx, color=MUTED, lw=1.2, ls="--")
    ax_lin.plot(tx, r.steps_rx_db, color=INK, lw=1.6, marker="o", ms=5)
    ax_lin.set_title("Level: received vs sent", color=INK, loc="left", fontsize=11)
    ax_lin.set_xlabel("sent, dB re full probe level", color=INK_2)
    ax_lin.set_ylabel("received, dB", color=INK_2)

    for ax in (ax_f, ax_ir, ax_lin):
        ax.set_facecolor(SURFACE)
        ax.grid(True, which="major", color=GRID, lw=0.8)
        ax.tick_params(colors=MUTED, labelcolor=INK_2)
        for side in ("top", "right"):
            ax.spines[side].set_visible(False)
        for side in ("left", "bottom"):
            ax.spines[side].set_color(AXIS)
    fig.suptitle(f"{title}   clock {r.clock_ppm:+.0f} ppm", color=INK_2, fontsize=10, x=0.01, ha="left")
    fig.tight_layout()
    try:
        fig.savefig(path, dpi=120, facecolor=SURFACE)
        return True
    except OSError as e:  # e.g. the old PNG is open in a viewer or locked by OneDrive
        print(f"WARNING:   could not write {path} ({e.strerror}); close it and run again")
        return False
    finally:
        plt.close(fig)


def main() -> int:
    ap = argparse.ArgumentParser(description="Probe a real audio channel")
    sub = ap.add_subparsers(dest="cmd", required=True)
    mk = sub.add_parser("make", help="write the probe WAV")
    mk.add_argument("out_wav", type=Path)
    mk.add_argument("--speaker", choices=audio_io.SPEAKERS, default="both",
                    help="both: mono (default); left/right: the other channel silent")
    an = sub.add_parser("analyze", help="analyze a recording of the probe")
    an.add_argument("recording", type=Path)
    an.add_argument("--plot", type=Path, default=None, help="plot file (default: REC_probe.png)")
    args = ap.parse_args()

    if args.cmd == "make":
        args.out_wav.parent.mkdir(parents=True, exist_ok=True)
        x = probe.make_probe()
        audio_io.write_wav(args.out_wav, x, probe.FS, args.speaker)
        print(f"Written:   {args.out_wav} ({len(x) / probe.FS:.1f} s, peak {probe.AMPLITUDE})")
        return 0

    x, rate_in = audio_io.load_recording(args.recording, probe.FS)
    try:
        r = probe.analyze(x)
    except probe.ProbeError as e:
        print(f"ERROR: {e}")
        return 2
    print_report(r, rate_in)
    out = args.plot or args.recording.with_name(args.recording.stem + "_probe.png")
    if plot(r, args.recording.name, out):
        print(f"Plot:      {out}")
    ir_path = args.recording.with_name(args.recording.stem + "_ir.wav")
    probe.save_impulse_response(ir_path, r)
    print(f"Impulse:   {ir_path}  (for simulate.py / sweep.py --ir)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
