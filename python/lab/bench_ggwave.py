"""ggwave against our modems: short and long text messages on the same simulated channels.

A test tool only, NOT part of our protocol. ggwave (github.com/ggerganov/ggwave, MIT, by
Georgi Gerganov) is the best-known "data over sound" library: multi-tone FSK with 1024-
sample frames (46.875 Hz bins), Reed-Solomon over GF(256), start / end markers, no CRC.
Install it only for this tool (it compiles with MSVC): pip install ggwave

    python lab/bench_ggwave.py check
        every system sends a 10 B and a 140 B text through no channel: all must decode.
    python lab/bench_ggwave.py run --channels ideal --refs average [--systems ...]
                               [--trials 20] [--ppm 30] [--jobs 0] [--out ../out/ggwave/NAME]
    python lab/bench_ggwave.py summarize A_points.csv [B_points.csv ...] --out ../out/ggwave/NAME
        the summary again from the points (several runs pooled): NAME.csv
    python lab/bench_ggwave.py plot A.csv [B.csv ...] --out ../out/ggwave/NAME
        net bit/s against the SNR at 90 %, one panel per (channel, reference): NAME.png

For every (channel, SNR reference, system, text length) the SNR where 90 % of the texts
arrive is searched in two passes: a coarse one (3 dB steps, --coarse-trials) finds the
region, a fine one (1 dB steps, --trials) measures it. Success = the exact bytes. ggwave
has no CRC: a text it delivers with wrong bytes is counted apart ("wrong").

Systems (ggwave's protocol ids in brackets):
  gg-normal / gg-fast / gg-fastest (0-2): 6 tones at once, 1875-6100 Hz, 9 / 6 / 3 frames
      per 3 bytes; gg-u-* (3-5): the same at 15-19.2 kHz; gg-dt-* (6-8): 2 tones at once,
      1125-2580 Hz, 1 byte per step; gg-mt-* (9-11): 1 tone, the same band.
  Ours: any modem name (fsk4, fsk16, fsk64, fsk256, narrow-bpsk, room-bpsk, ultra-bpsk ...).

ggwave's own limits, found here and in its source (ggwave.cpp):
  * gg-mt-* sends only a FIXED length known to both sides (payloadLength, at most 64 B):
    "Mono-tone protocols with variable length are not supported". Its long text is 64 B.
  * gg-dt-normal is broken in ggwave 0.4.3: with no noise at all only 2 of 30 random
    10-byte texts decode (also with the receiver listening to that protocol only), and
    140 B never (its 1823 frames are longer than the receiver's recording window, 1805
    frames). It is left out of the runs ("check" still shows it).
  * Its start / end markers are 16 tones at once in ONE 21 ms frame, each tone >= 3x its
    neighbour bin (soundMarkerThreshold): below ~0 dB they fail before the data does.
    "@m1.5" variants lower that threshold to show the data part (measured: ~2 dB better,
    DESIGN E61; 0 false texts in 120 s of noise even at 1.2: RS rejects garbage). The
    fixed-length set-up (MT) has no markers at all.
  * The receiver listens to all protocols at once (the library's default; the MT ones only
    in the fixed-length set-up), as an app using it would.

Our receiver needs no settings. Our text is compressed before it is sent; the test text is
random letters and digits (which compress only a little, as ggwave sends them as they are).
10 and 40 B take the minimum airtime (2 blocks / packets); 100 and 140 B one block more.
"<modem>@1cw" sends the text in one codeword (depth 1, no repair) instead of the
transmitter's minimum of two packets: what a short text costs with the second chance dropped.

Levels: every ggwave signal is scaled to the peak of our fsk4 signal (as compare.py does for
SSTV), so the "fm" channel's limiter treats both alike. SNR is in 3 kHz against the average
power (--refs average) or a sine with the same peak (--refs peak); with peak, ggwave's
6-tone signals (peak-to-average ~13 dB) pay for their peaks, FSK (3 dB) does not.

Channel "ultrasonic_wide" = "ultrasonic" (echoes, clock) with its band widened to
14.5-21 kHz: the model's 16.5 kHz lower edge would cut ggwave's ultrasound (15-19.2 kHz).

Writes <out>_points.csv (every SNR point) and <out>.csv (one row per system: airtime, net
bit/s, SNR at 90 %), prints the summary table.
"""

import argparse
import csv
import dataclasses
import io
import os
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from phonon import app, audio_io, channel  # noqa: E402

FS = 48000
GG = {"gg-normal": 0, "gg-fast": 1, "gg-fastest": 2,
      "gg-u-normal": 3, "gg-u-fast": 4, "gg-u-fastest": 5,
      "gg-dt-normal": 6, "gg-dt-fast": 7, "gg-dt-fastest": 8,
      "gg-mt-normal": 9, "gg-mt-fast": 10, "gg-mt-fastest": 11}
SHORT, LONG = 10, 140
MT_LONG = 64              # ggwave's fixed-length maximum (kMaxLengthFixed)
LEAD_S, TAIL_S = 0.5, 1.0  # silence around every transmission (both systems alike)
THRESHOLD = 0.9

MODELS = dict(channel.MODELS)
MODELS["ultrasonic_wide"] = dataclasses.replace(
    channel.MODELS["ultrasonic"], name="ultrasonic_wide",
    description="ultrasonic with a 14.5-21 kHz band (fits ggwave's 15-19.2 kHz)",
    band_hz=(14500.0, 21000.0))

# What each channel carries by default: the systems whose band fits it.
DEFAULT_SYSTEMS = {
    "ideal": ["gg-normal", "gg-fast", "gg-fastest", "gg-dt-fast", "gg-dt-fastest",
              "gg-mt-normal", "gg-mt-fast", "gg-mt-fastest", "gg-normal@m1.5", "gg-fastest@m1.5",
              "gg-dt-fastest@m1.5",
              "fsk4", "fsk16", "fsk64", "fsk256", "narrow-bpsk", "room-bpsk"],
    "acoustic": ["gg-normal", "gg-fast", "gg-fastest", "gg-dt-fast", "gg-dt-fastest",
                 "gg-mt-normal", "gg-mt-fast", "gg-mt-fastest", "gg-normal@m1.5", "gg-fastest@m1.5",
                 "fsk4", "fsk16", "fsk64", "fsk256", "room-bpsk"],
    "fm": ["gg-dt-fast", "gg-dt-fastest", "gg-mt-normal", "gg-mt-fast",
           "gg-mt-fastest", "gg-dt-fastest@m1.5", "fsk4", "fsk16", "fsk64", "fsk256", "narrow-bpsk"],
    "ultrasonic_wide": ["gg-u-normal", "gg-u-fast", "gg-u-fastest", "gg-u-normal@m1.5", "ultra-bpsk"],
}


def lengths_for(system: str) -> list[int]:
    if not system.startswith("gg-"):
        return [SHORT, LONG]
    if system.startswith("gg-mt-"):
        return [SHORT, MT_LONG]
    if system == "gg-dt-normal":
        return [SHORT]
    return [SHORT, LONG]


def payload(n: int) -> bytes:
    """n bytes of plain text, the same for every system (a fixed seed)."""
    rng = np.random.default_rng(12345)
    return bytes(rng.choice(np.frombuffer(b"abcdefghijklmnopqrstuvwxyz0123456789 ", np.uint8), n))


def to_full_scale(y: np.ndarray) -> np.ndarray:
    """The received sound as a sound card with a well-set input gain records it: its peaks
    (99.99 % quantile) at 0.9 of full scale, the rest clipped. Without this, the noise of a
    low SNR (white up to 24 kHz: 8x the 3 kHz noise) would be clipped hard at +-1."""
    peak = np.quantile(np.abs(y), 0.9999)
    return np.clip(y * (0.9 / peak), -1, 1) if peak > 0 else y


# --- ggwave ----------------------------------------------------------------------------

def _gg():
    import ggwave
    ggwave.disableLog()
    return ggwave


def _gg_params(system: str, n: int) -> dict:
    p = _gg().getDefaultParameters()
    # MT needs the fixed-length set-up on both sides; everything else is variable length.
    p["payloadLength"] = n if system.startswith("gg-mt-") else -1
    # "gg-normal@m1.5": the receiver's start / end marker threshold (default 3.0) lowered
    # to 1.5, to see what ggwave's data part can do when its marker is not the limit.
    if "@m" in system:
        p["soundMarkerThreshold"] = float(system.split("@m")[1])
    return p


def _gg_id(system: str) -> int:
    return GG[system.split("@")[0]]


def gg_transmit(system: str, data: bytes) -> np.ndarray:
    gg = _gg()
    for i in range(12):
        gg.txToggleProtocol(i, 1)
    inst = gg.init(_gg_params(system, len(data)))
    try:
        w = gg.encode(data, protocolId=_gg_id(system), volume=50, instance=inst)
    finally:
        gg.free(inst)
    return np.frombuffer(w, np.float32).astype(np.float64)


def gg_receive(system: str, y: np.ndarray, n: int) -> list[bytes]:
    """Every text the receiver delivered, fed 1024 samples at a time like a sound card."""
    gg = _gg()
    for i in range(12):
        gg.rxToggleProtocol(i, 1)
    inst = gg.init(_gg_params(system, n))
    out = []
    try:
        x = to_full_scale(y).astype(np.float32)
        for i in range(0, len(x), 1024):
            r = gg.decode(inst, x[i:i + 1024].tobytes())
            if r is not None:
                out.append(bytes(r))
    finally:
        gg.free(inst)
    return out


# --- ours ------------------------------------------------------------------------------

def ours_transmit(system: str, data: bytes) -> tuple[np.ndarray, float]:
    modem, _, variant = system.partition("@")
    app.set_file(data, "message.txt", modem, text=True)
    if variant == "1cw":     # one codeword: depth 1, no repair packet
        airtime = app.build(modem, depth=1, repair_pct=0.0)["airtime"]
    elif variant:
        raise ValueError(f"unknown variant {system}")
    else:
        airtime = app.build(modem)["airtime"]
    x = np.concatenate([np.frombuffer(p, "<i2") for p in app.signal_pieces()])
    return x.astype(np.float64) / 32768, airtime


def ours_receive(y: np.ndarray) -> list[bytes]:
    buf = io.BytesIO()
    audio_io.write_wav(buf, to_full_scale(y), FS)
    d = buf.getvalue()
    with app.Receiver() as rx, tempfile.TemporaryDirectory() as tmp:
        for i in range(0, len(d), app.CHUNK):
            rx.wav_bytes(d[i:i + app.CHUNK])
        rx.wav_bytes(b"", end=True)
        # a folder is given so the text is opened (and saved there), never in the cwd
        f = rx.file_info(tmp, "")
        if f.get("complete") and f.get("crc_ok"):
            return [Path(f["saved"]).read_bytes()]
    return []


# --- one trial -------------------------------------------------------------------------

_cache: dict = {}


def signal(system: str, n: int) -> tuple[np.ndarray, float]:
    """(padded TX audio, the system's own airtime), made once per worker process."""
    key = (system, n)
    if key not in _cache:
        data = payload(n)
        if system.startswith("gg-"):
            if "fsk4_peak" not in _cache:
                _cache["fsk4_peak"] = np.max(np.abs(ours_transmit("fsk4", payload(LONG))[0]))
            x = gg_transmit(system, data)
            x = x / np.max(np.abs(x)) * _cache["fsk4_peak"]
            airtime = len(x) / FS
        else:
            x, airtime = ours_transmit(system, data)
        x = np.concatenate([np.zeros(int(LEAD_S * FS)), x, np.zeros(int(TAIL_S * FS))])
        _cache[key] = (x, airtime)
    return _cache[key]


def point(chan: str, ppm: float, ref: str, system: str, n: int, snr: float | None,
          trials: int, seed: int) -> dict:
    """One (channel, system, length, SNR) point. The noise of trial t at a given SNR comes
    from (seed, SNR, t): every system sees the same noise draws (a fair comparison)."""
    model = dataclasses.replace(MODELS[chan], clock_ppm=ppm) if ppm else MODELS[chan]
    x, airtime = signal(system, n)
    want = payload(n)
    ok = wrong = 0
    for t in range(trials):
        rng = np.random.default_rng([seed, int(round((snr or 0) * 10)) + 1000, t])
        y = channel.simulate(x, model, FS, snr, rng, snr_reference=ref)
        got = gg_receive(system, y, n) if system.startswith("gg-") else ours_receive(y)
        if want in got:
            ok += 1
        elif got:
            wrong += 1
    return {"channel": chan, "ref": ref, "system": system, "bytes": n, "airtime_s": round(airtime, 3),
            "snr_db": snr, "trials": trials, "ok": ok, "wrong": wrong}


# --- the search ------------------------------------------------------------------------

def run_points(plan, jobs):
    rows = []
    with ProcessPoolExecutor(max_workers=jobs) as pool:
        futs = [pool.submit(point, *p) for p in plan]
        for i, f in enumerate(as_completed(futs), 1):
            r = f.result()
            rows.append(r)
            if i % max(1, len(plan) // 20) == 0 or i == len(plan):
                print(f"  {i}/{len(plan)} points", flush=True)
    return rows


def threshold(rows) -> tuple[float | None, int]:
    """(SNR where the success rate reaches 90 %, points above it that fall below 90 %).

    The trials of both passes at one SNR are pooled. The threshold is the lowest SNR with
    >= 90 % whose next measured point is >= 90 % too, interpolated linearly with the point
    below it; a lone dip further up (4 coarse trials, or a real high-SNR failure) does not
    hide it, but is counted. None: never 90 % twice in a row."""
    pooled: dict = {}
    for r in rows:
        k = float(r["snr_db"])
        ok, n = pooled.get(k, (0, 0))
        pooled[k] = (ok + int(r["ok"]), n + int(r["trials"]))
    pts = sorted((k, ok / n) for k, (ok, n) in pooled.items())
    for i, (s1, p1) in enumerate(pts):
        if p1 >= THRESHOLD and (i + 1 == len(pts) or pts[i + 1][1] >= THRESHOLD):
            dips = sum(p < THRESHOLD for _, p in pts[i + 1:])
            if i == 0:
                return s1, dips   # already above at the lowest point measured: a bound only
            s0, p0 = pts[i - 1]
            return s0 + (THRESHOLD - p0) / (p1 - p0) * (s1 - s0), dips
    return None, 0


def summarize(allrows) -> list[dict]:
    keys = []
    for x in allrows:
        k = (x["channel"], x["ref"], x["system"], int(x["bytes"]))
        if k not in keys:
            keys.append(k)
    summary = []
    for k in keys:
        mine = [x for x in allrows if (x["channel"], x["ref"], x["system"], int(x["bytes"])) == k]
        air = float(mine[0]["airtime_s"])
        thr, dips = threshold(mine)
        summary.append({"channel": k[0], "ref": k[1], "system": k[2], "bytes": k[3], "airtime_s": air,
                        "net_bit_s": round(k[3] * 8 / air, 1),
                        "snr90_db": None if thr is None else round(thr, 1), "dips_above": dips,
                        "wrong": sum(int(x["wrong"]) for x in mine),
                        "trials": sum(int(x["trials"]) for x in mine)})
    return summary


def write_summary(summary, out) -> None:
    with open(f"{out}.csv", "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(summary[0]))
        w.writeheader()
        w.writerows(summary)
    print(f"\n{'channel':16s} {'ref':8s} {'system':20s} {'bytes':>5s} {'airtime':>8s} "
          f"{'bit/s':>7s} {'SNR90':>6s} {'dips':>4s} {'wrong':>9s}")
    for x in summary:
        thr = "-" if x["snr90_db"] is None else f"{x['snr90_db']:.1f}"
        print(f"{x['channel']:16s} {x['ref']:8s} {x['system']:20s} {x['bytes']:5d} "
              f"{x['airtime_s']:7.2f}s {x['net_bit_s']:7.1f} {thr:>6s} {x['dips_above']:4d} "
              f"{x['wrong']:4d}/{x['trials']}")


def main_summarize(paths: list[Path], out: Path) -> int:
    """The summary of one or more points CSVs (e.g. a run and its re-run of a few systems)."""
    rows = []
    for path in paths:
        with open(path) as f:
            rows += list(csv.DictReader(f))
    write_summary(summarize(rows), out)
    print(f"\nWritten {out}.csv")
    return 0


def main_run(a) -> int:
    jobs = a.jobs or os.cpu_count() or 1
    combos = []
    for chan in a.channels:
        systems = a.systems or DEFAULT_SYSTEMS.get(chan, [])
        for ref in a.refs:
            for s in systems:
                for n in (a.lengths or lengths_for(s)):
                    combos.append((chan, ref, s, n))
    coarse = np.arange(a.snr_min, a.snr_max + 0.01, 3.0)
    t0 = time.time()
    print(f"Coarse pass: {len(combos)} systems x {len(coarse)} SNRs x {a.coarse_trials} trials "
          f"on {jobs} processes", flush=True)
    plan = [(c, a.ppm, r, s, n, float(snr), a.coarse_trials, a.seed)
            for (c, r, s, n) in combos for snr in coarse]
    rows = run_points(plan, jobs)
    print(f"  coarse done in {time.time() - t0:.0f} s", flush=True)
    # Fine pass: 1 dB steps from 4 dB below the first coarse point with >= 75 %.
    plan = []
    for (c, r, s, n) in combos:
        mine = sorted((x for x in rows if (x["channel"], x["ref"], x["system"], x["bytes"]) == (c, r, s, n)),
                      key=lambda x: x["snr_db"])
        hit = [x["snr_db"] for x in mine if x["ok"] / x["trials"] >= 0.75]
        if not hit:
            print(f"  {c} {r} {s} {n} B: never >= 75 % up to {a.snr_max} dB", flush=True)
            continue
        # up to the first coarse point with every trial through (at least 2 dB above): 4
        # lucky coarse trials must not end the fine pass below the 90 % region
        full = [x["snr_db"] for x in mine if x["snr_db"] >= hit[0] and x["ok"] == x["trials"]]
        top = max(hit[0] + 2, full[0] if full else hit[0] + 2)
        for snr in np.arange(hit[0] - 4, top + 0.01, 1.0):
            plan.append((c, a.ppm, r, s, n, float(snr), a.trials, a.seed + 1))
    print(f"Fine pass: {len(plan)} points x {a.trials} trials", flush=True)
    fine = run_points(plan, jobs)
    print(f"  done in {time.time() - t0:.0f} s", flush=True)

    a.out.parent.mkdir(parents=True, exist_ok=True)
    allrows = rows + fine
    with open(f"{a.out}_points.csv", "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(allrows[0]))
        w.writeheader()
        w.writerows(sorted(allrows, key=lambda x: (x["channel"], x["ref"], x["system"], x["bytes"], x["snr_db"])))
    write_summary(summarize(allrows), a.out)
    print(f"\nWritten {a.out}.csv and {a.out}_points.csv ({time.time() - t0:.0f} s)")
    return 0


def main_check() -> int:
    bad = 0
    for s in list(GG) + ["fsk4", "fsk16", "fsk64", "fsk256", "narrow-bpsk", "room-bpsk",
                         "air-bpsk", "ultra-bpsk"]:
        for n in lengths_for(s):
            r = point("ideal", 0.0, "average", s, n, None, 1, 1)
            good = r["ok"] == 1
            known = s == "gg-dt-normal"   # broken in ggwave 0.4.3 (module docstring)
            bad += not good and not known
            state = "OK" if good else "FAILED (known: ggwave 0.4.3)" if known else "FAILED"
            print(f"  {s:14s} {n:4d} B  {r['airtime_s']:6.2f} s  {state}")
    print("all decoded" if not bad else f"{bad} FAILED")
    return 1 if bad else 0


def main_plot(paths: list[Path], out: Path) -> int:
    """One PNG of summary CSVs: net bit/s (log) against the SNR at 90 %, one panel per
    (channel, reference). Ours blue, ggwave orange; circle = 10 B, square = the long text;
    a thin line joins a system's two lengths. Up and left is better."""
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    rows = []
    for path in paths:
        with open(path) as f:
            # the "@m" variants stay in the tables: on the plot they only crowd ggwave's labels
            rows += [r for r in csv.DictReader(f) if r["snr90_db"] and "@" not in r["system"]]
    panels = sorted({(r["channel"], r["ref"]) for r in rows})
    fig, axes = plt.subplots(1, len(panels), figsize=(6.4 * len(panels), 5.2), squeeze=False)
    blue, orange, ink, grid = "#257de0", "#f47230", "#333333", "#dddddd"
    for ax, (chan, ref) in zip(axes[0], panels):
        mine = [r for r in rows if (r["channel"], r["ref"]) == (chan, ref)]
        placed: list[tuple[float, float]] = []   # label positions (dB, log10 bit/s) so far
        for system in sorted({r["system"] for r in mine}):
            pts = sorted(((float(r["snr90_db"]), float(r["net_bit_s"]), int(r["bytes"]))
                          for r in mine if r["system"] == system), key=lambda t: t[2])
            color = orange if system.startswith("gg-") else blue
            ax.plot([q[0] for q in pts], [q[1] for q in pts], "-", color=color, lw=1, alpha=0.5)
            for x, y, n in pts:
                ax.plot(x, y, "o" if n == SHORT else "s", ms=8, color=color, mec="white", mew=2)
            x, y, _ = pts[-1]
            # a label closer than ~1.5 dB / 0.06 decade to one already placed moves down a line
            dy = 3
            while any(abs(x - px) < 1.5 and abs(np.log10(y) - py) < 0.06 + (3 - dy) / 200 for px, py in placed):
                dy -= 11
                if dy < -40:
                    break
            placed.append((x, np.log10(y) + (dy - 3) / 200))
            ax.annotate(system, (x, y), xytext=(6, dy), textcoords="offset points", fontsize=8, color=ink)
        ax.set_yscale("log")
        ax.set_xlabel(f"SNR at 90 % of texts, dB in 3 kHz ({ref})", color=ink)
        ax.set_ylabel("net bit/s (text bytes x 8 / airtime)", color=ink)
        ax.set_title(f"{chan}, clock {30:.0f} ppm", color=ink)
        ax.grid(True, which="both", color=grid, lw=0.6)
        for side in ("top", "right"):
            ax.spines[side].set_visible(False)
    from matplotlib.lines import Line2D
    handles = [Line2D([], [], ls="", marker="o", color=blue, ms=8, label="ours"),
               Line2D([], [], ls="", marker="o", color=orange, ms=8, label="ggwave"),
               Line2D([], [], ls="", marker="o", color="grey", ms=8, label="10 B text"),
               Line2D([], [], ls="", marker="s", color="grey", ms=8, label="140 B (MT: 64 B)")]
    axes[0][0].legend(handles=handles, loc="lower right", fontsize=8, frameon=False)
    fig.tight_layout()
    out.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(out, dpi=110)
    print(f"Written {out}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("what", choices=["check", "run", "plot", "summarize"])
    ap.add_argument("csv", nargs="*", type=Path, help="plot: summary CSVs; summarize: points CSVs")
    ap.add_argument("--channels", nargs="+", default=["ideal"], choices=list(MODELS))
    ap.add_argument("--refs", nargs="+", default=["average"], choices=["average", "peak"])
    ap.add_argument("--systems", nargs="+", default=None)
    ap.add_argument("--lengths", nargs="+", type=int, default=None,
                    help="text lengths in bytes (default: each system's own, lengths_for)")
    ap.add_argument("--snr-min", type=float, default=-24)
    ap.add_argument("--snr-max", type=float, default=27)
    ap.add_argument("--coarse-trials", type=int, default=4)
    ap.add_argument("--trials", type=int, default=20)
    ap.add_argument("--ppm", type=float, default=30.0)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--jobs", type=int, default=0)
    ap.add_argument("--out", type=Path, default=Path("../out/ggwave/ggwave"))
    a = ap.parse_args()
    if a.what == "summarize":
        return main_summarize(a.csv, a.out)
    if a.what == "plot":
        return main_plot(a.csv, a.out.with_suffix(".png"))
    return main_check() if a.what == "check" else main_run(a)


if __name__ == "__main__":
    sys.exit(main())
