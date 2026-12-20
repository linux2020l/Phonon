"""E75, live run 40 (fsk64 through three rooms): what separates a new tone from the previous
symbol's tail, measured on the recording with the sent symbols known.

    & $py lab/experiments/e75_live_tail.py tones RUN    per-tone gain spread; errors with genie
                                                        removals; the wrong picks' kind; the
                                                        echo profile from all symbols (~30 s)
    & $py lab/experiments/e75_live_tail.py window RUN   errors vs the FFT window's offset / shape
    & $py lab/experiments/e75_live_tail.py figure       the high-resolution spectrograms (sent /
                                                        recorded / both) into out/hwtest/run40/
RUN: run40 (the far bedroom) or run39 (the far room). Plain symbol-by-symbol picks, no BCJR.
"""
import sys
from pathlib import Path

import numpy as np
import soundfile as sf

ROOT = Path(__file__).resolve().parents[3]
HW = ROOT / "out" / "hwtest"
RUNS = {"run40": (HW / "run40/tx_fsk64.wav", HW / "run40/bedroom.wav", 23.78),
        "run39": (HW / "run39/tx_fsk64.wav", HW / "run39/live_20261220_111637.wav", 3.81)}
M, NS, K0 = 64, 1536, 16          # fsk64: 64 tones, 32 ms symbols at 48 kHz, tone 0 = bin 16 (500 Hz)
NSYM = 3 * 368                    # three long blocks


def pw(x, a, w=None):
    seg = x[a:a + NS]
    if len(seg) < NS:
        return np.zeros(M)
    return np.abs(np.fft.fft(seg * (1 if w is None else w)))[K0:K0 + M] ** 2


def load(run):
    txf, rxf, r0 = RUNS[run]
    tx, sr = sf.read(txf)
    tx = tx[:, 0] if tx.ndim > 1 else tx
    rx, _ = sf.read(rxf)
    on = int(np.argmax(np.abs(tx) > 0.05 * np.abs(tx).max()))
    a0 = max(range(on - NS // 2, on + NS // 2, NS // 64), key=lambda s: pw(tx, s).max() / (pw(tx, s).sum() + 1e-30))
    true = np.array([np.argmax(pw(tx, a0 + k * NS)) for k in range(NSYM)])
    b = int(r0 * sr)
    b += max(range(-NS, NS + 1, NS // 16), key=lambda d: sum(pw(rx, b + d + k * NS)[true[k]] for k in range(0, NSYM, 7)))
    return tx, rx, sr, a0, b, true


def tones(run):
    tx, rx, sr, a0, b, true = load(run)
    P = np.array([pw(rx, b + k * NS) for k in range(NSYM)])
    ser = lambda D: 100 * np.mean(np.argmax(D, 1) != true)
    H = np.array([np.mean(P[true == s, s]) if np.any(true == s) else 1 for s in range(M)])
    print("per-tone gain (dB vs median): min %.1f, 10%% %.1f, 90%% %.1f, max %.1f"
          % tuple(10 * np.log10(np.percentile(H, [0, 10, 90, 100]) / np.median(H))))
    print(f"symbol errors: plain {ser(P):.0f} %, each tone over its own gain {ser(P / H):.0f} %")
    for depth in (1, 2, 3, 5, 8):
        Q = P.copy()
        for d in range(1, depth + 1):
            Q[d:][np.arange(NSYM - d), true[:-d]] = 0
        print(f"the previous {depth} TRUE tones left out (genie): {ser(Q):.0f} %")
    Pp = np.vstack([np.zeros((1, M)), P[:-1]])
    print(f"P[n] - P[n-1] (the rise): {ser(P - Pp):.0f} %")
    prof = [np.median([P[k + d, true[k]] / P[k, true[k]] for k in range(NSYM - d)
                       if all(true[k + j] != true[k] for j in range(1, d + 1))]) for d in range(6)]
    print("echo profile from all symbols:", " ".join(f"{10 * np.log10(v):.1f}" for v in prof), "dB")
    pick = np.argmax(P, 1)
    err = np.where(pick != true)[0]
    prev = np.mean([k > 0 and pick[k] == true[k - 1] for k in err])
    print(f"wrong picks that are the previous symbol's tone: {100 * prev:.0f} %")


def window(run):
    tx, rx, sr, a0, b, true = load(run)
    def ser(off, w=None):
        P = np.array([pw(rx, b + off + k * NS, w) for k in range(NSYM)])
        return 100 * np.mean(np.argmax(P, 1) != true)
    print("offset ms:", "  ".join(f"{o:+d}: {ser(int(o * sr / 1000)):.0f} %" for o in (-8, -4, 0, 2, 4, 6, 8, 12)))
    n = np.arange(NS) / NS
    for name, w in [("ramp up", n), ("ramp^2", n ** 2), ("last 3/4", (n >= .25) * 1.0), ("last 1/2", (n >= .5) * 1.0)]:
        print(f"{name:10s}", "  ".join(f"{o:+d} ms: {ser(int(o * sr / 1000), w):.0f} %" for o in (0, 2, 4)))


def figure():
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    tx, rx, sr, a0, b, true_all = load("run40")
    out = HW / "run40"
    first, n = 100, 94                       # data symbols 100..193 of block 0 (~3 s)
    true = true_all[first:first + n]
    pick = np.array([int(np.argmax(pw(rx, b + k * NS))) for k in range(first, first + n)])
    f_tone = 500 + np.arange(M) * 2000 / M
    hop, pad, f_lo, f_hi = 96, 8, 440, 2530  # 2 ms hops, 8x zero-padding (3.9 Hz a pixel)

    def spec(x, a):
        seg = x[a + (first - 2) * NS: a + (first + n + 2) * NS]
        freqs = np.fft.rfftfreq(NS * pad, 1 / sr)
        sel = (freqs >= f_lo) & (freqs <= f_hi)
        cols = [np.abs(np.fft.rfft(seg[i:i + NS] * np.hanning(NS), NS * pad))[sel] ** 2
                for i in range(0, len(seg) - NS, hop)]
        S = 10 * np.log10(np.array(cols).T + 1e-20)
        t = (np.arange(S.shape[1]) * hop + NS / 2) / NS - 2   # window centres, in symbols
        return S, t, freqs[sel]

    def draw(ax, S, t, f, title, marks):
        top = np.percentile(S, 99.9)
        im = ax.imshow(S, aspect="auto", origin="lower", cmap="inferno", vmin=top - 45, vmax=top,
                       extent=[t[0], t[-1], f[0], f[-1]], interpolation="nearest")
        for k in range(n + 1):
            ax.axvline(k, color="#40e0ff", lw=2.2, alpha=0.95)
        for s in range(M):
            ax.axhline(f_tone[s], color="white", lw=0.25, alpha=0.18)
        ok = np.where(pick == true)[0] if marks == "both" else np.arange(n)
        ax.scatter(ok + 0.5, f_tone[true[ok]], s=900, facecolors="none", edgecolors="#00ff66", linewidths=4, zorder=5)
        if marks == "both":
            bad = np.where(pick != true)[0]
            ax.scatter(bad + 0.5, f_tone[true[bad]], s=900, facecolors="none", edgecolors="#2f7bff", linewidths=5, zorder=5)
            ax.scatter(bad + 0.5, f_tone[pick[bad]], s=700, marker="X", facecolors="#ff2a2a", edgecolors="white",
                       linewidths=1.5, zorder=6)
        ax.set_xticks(np.arange(0, n, 2) + 0.5)
        ax.set_xticklabels([str(k) for k in range(0, n, 2)], fontsize=11)
        ax.set_yticks(f_tone[::2])
        ax.set_yticklabels([f"{s}  {f_tone[s]:.0f} Hz" for s in range(0, M, 2)], fontsize=10)
        ax.set_xlim(-0.6, n + 0.6)
        ax.set_ylim(f_lo, f_hi)
        ax.set_xlabel("symbol (32 ms; cyan = symbol boundaries; a pixel column = a 32 ms window centred there, 2 ms steps)", fontsize=14)
        ax.set_ylabel("tone and frequency (white lines = the 64 tones, 31.25 Hz apart)", fontsize=14)
        ax.set_title(title, fontsize=20)
        plt.colorbar(im, ax=ax, pad=0.01).set_label("dB (45 dB range)", fontsize=13)

    legend = ("GREEN circle = sent tone (recording: the receiver decoded it right).   BLUE circle = sent tone the receiver "
              "MISSED.   RED X (same column as the blue circle) = the tone the receiver picked instead.\n"
              f"Receiver = plain symbol by symbol (strongest tone in each 32 ms window), no BCJR.  Wrong: {int(np.sum(pick != true))} of {n}.")
    Sc, tc, fc = spec(tx, a0)
    Sr, tr, fr = spec(rx, b)
    for name, panels in [("fft_clean.png", [(Sc, tc, fc, "fsk64 as transmitted, data symbols 100-193 of block 0", "sent")]),
                         ("fft_three_rooms.png", [(Sr, tr, fr, "the same symbols through three rooms (far bedroom, run 40)", "sent")]),
                         ("fft_three_rooms_marked.png", [(Sr, tr, fr, "through three rooms; legend below", "both")]),
                         ("fft_compare.png", [(Sc, tc, fc, "TOP: as transmitted", "sent"),
                                              (Sr, tr, fr, "BOTTOM: through three rooms (far bedroom, run 40), time-aligned", "both")])]:
        fig, axes = plt.subplots(len(panels), 1, figsize=(48, 20 if len(panels) == 1 else 38), dpi=100, sharex=True, squeeze=False)
        for ax, (S, t, f, title, marks) in zip(axes[:, 0], panels):
            draw(ax, S, t, f, title, marks)
        if any(p[4] == "both" for p in panels):
            fig.text(0.5, 0.006, legend, ha="center", va="bottom", fontsize=20, bbox=dict(facecolor="white", edgecolor="black", pad=10))
            plt.tight_layout(rect=(0, 0.06 if len(panels) == 1 else 0.035, 1, 1))
        else:
            plt.tight_layout()
        plt.savefig(out / name)
        plt.close()
        print("wrote", out / name)


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "tones"
    if cmd == "figure":
        figure()
    else:
        {"tones": tones, "window": window}[cmd](sys.argv[2] if len(sys.argv) > 2 else "run40")
