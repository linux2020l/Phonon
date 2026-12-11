"""Compare our protocol with SSTV and codec2 data modes on the same simulated channels.

Usage:
    python lab/compare.py [--image ../samples/test_card.png] [--channels fm ssb acoustic]
                      [--ir ../out/hwtest/ir/run5_ir.wav] [--snrs 0 4 8 12 16 20 25 30]
                      [--trials 2] [--ppm 30] [--out ../out/compare/compare]
                      [--systems ours sstv codec2]

For every channel and SNR the same picture is sent by
  * our protocol, with the modems that fit that channel (MODEMS_FOR), and
  * SSTV Robot36 (320x240, 36 s) and Martin M1 (320x256, 114 s), the common
    analog modes at the same resolution as our default 320x240, and
  * (with --systems ... cofdmtv) COFDMTV modes 6-13 (aicodix, bench_cofdmtv.py;
    build its tools once) carrying the SAME WebP bytes in one 5380-byte frame, and
  * (with --systems ... codec2) the codec2 / FreeDATA data modes DATAC0/1/3
    carrying the SAME WebP bytes as ours (bench_codec2.py; needs libcodec2).
    "codec2" = one pass delivered every frame; "c2arq" = the airtime an ideal
    ARQ would need (airtime / fraction of frames received; needs a return
    channel, which a broadcast does not have).
The result is the picture quality (PSNR vs the source at 320x240, dB) and the
airtime. Our receiver gives either the whole picture (its PSNR is the WebP
coding loss, the same at every SNR) or nothing; SSTV always gives a picture
whose quality falls with the SNR, or nothing if its VIS header is not heard.

SSTV is judged twice from the same received signal:
  * "sstv":  the real decoder of the `sstv` package (VIS header auto-detected).
    It is weak: it loses sync already at ~15 dB, where e.g. MMSSTV still works.
  * "ideal": an ideal SSTV receiver (sstv_bound): perfect timing, only the noise
    on the tone frequency counts. No real receiver can be better, so if ours
    beats this bound, it beats SSTV.

SNR is quoted against the PEAK level (channel.peak_reference_power) in 3 kHz:
a radio limits the peak, and SSTV is a constant-envelope signal. The SSTV
signal is scaled to the same peak as our 4-FSK transmission before the channel,
so the FM limiter treats both alike. Every channel gets the clock error --ppm.

SSTV encode/decode: the `sstv` package (Rust `sstv` crate, MIT). It is a test
tool only, not a dependency of the protocol: pip install sstv.

Writes <out>.csv and prints one table per channel. A run takes ~10-20 min with
the defaults (printed at the start, from the measured speed of the first point).
"""

import argparse
import csv
import dataclasses
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image

import phonon_core

from phonon import app, channel, pictures

import bench_codec2
import bench_cofdmtv

FS = 48000
REF_SIZE = (320, 240)    # what every system must deliver: SSTV's picture size
SEND_LIMIT = (426, 240)  # the apps' 240p size limit: a 4:3 picture is sent at 320 x 240

# Our modems per channel: the ones whose band fits it (narrow-* and fsk4 for
# radio, air-* / room-* for speaker -> microphone; acoustic-* until 2026-11-26).
RADIO = ["fsk4", "narrow-bpsk", "narrow-qpsk"]
ACOUSTIC = ["air-bpsk", "air-qpsk", "room-qpsk"]
MODEMS_FOR = {"fm": RADIO, "fm_fading": RADIO, "ssb": RADIO, "cable": RADIO,
              "acoustic": ACOUSTIC}

SSTV_MODES = {"robot36": ("ROBOT_36", 36), "martin1": ("MARTIN_1", 114)}


def reference(image: Path) -> Image.Image:
    """The source picture at exactly 320x240 (what every system should deliver)."""
    return Image.open(image).convert("RGB").resize(REF_SIZE, Image.Resampling.LANCZOS)


# --- our protocol -----------------------------------------------------------

def ours_tx(image: Path, spec: str) -> np.ndarray:
    """ "narrow-qpsk" (default FEC) or "narrow-qpsk/ldpc12": the picture as the apps send
    it (whole, 240p, quality 50), by the core's transmitter."""
    modem, fec = app.split_spec(spec)
    info = app.set_picture(pictures.open_upright(image), modem, "whole", None, SEND_LIMIT)
    lay = info["layout"]
    sig, _ = phonon_core.transmit_objects_bytes(
        info["objects"], (lay["mode"], lay["width"], lay["height"], lay["cols"], lay["rows"]),
        1, modem, fec=fec)
    return np.frombuffer(sig, dtype="<f8").copy()


def ours_rx(rx: np.ndarray, ref: Image.Image) -> float | None:
    """PSNR of the received picture, or None if no complete picture arrived (the core's
    receiver)."""
    d, _, _ = phonon_core.receive_bytes(np.ascontiguousarray(rx, dtype="<f8").tobytes(), False, None)
    if d is None or not all(v is not None for v in d["objects"].values()):
        return None
    return pictures.psnr(ref, pictures.decode_image(d["objects"][0]))


# --- SSTV -------------------------------------------------------------------

def sstv_tx(ref: Image.Image, mode_name: str, peak: float) -> np.ndarray:
    import sstv  # test tool only (see the module docstring)
    mode = getattr(sstv.Mode, SSTV_MODES[mode_name][0])
    w, h = mode.image_width, mode.image_height
    canvas = Image.new("RGB", (w, h), (0, 0, 0))   # Martin M1 is 320x256: pad at the bottom
    canvas.paste(ref, (0, 0))
    x = sstv.encode(canvas, mode, FS).astype(float)
    x *= peak / np.max(np.abs(x))
    gap = np.zeros(FS // 2)
    return np.concatenate([gap, x, gap])


def _inst_freq(x: np.ndarray, lowpass_hz: float) -> np.ndarray:
    """Instantaneous frequency (Hz) of the SSTV tone, smoothed to the pixel rate."""
    from scipy.signal import butter, hilbert, sosfiltfilt
    x = channel.bandpass(x, (1000.0, 2600.0), FS, 4)
    z = hilbert(x)
    f = np.angle(z[1:] * np.conj(z[:-1])) * FS / (2 * np.pi)
    return sosfiltfilt(butter(2, lowpass_hz, fs=FS, output="sos"), f)


# Pixel duration of the luminance scan (s): Robot36 320 px in 88 ms, Martin M1
# 320 px in 146.4 ms. The ideal receiver low-passes the frequency to half the
# pixel rate: the best possible trade between noise and sharpness.
PIXEL_S = {"robot36": 0.088 / 320, "martin1": 0.1464 / 320}


def sstv_bound(rx: np.ndarray, tx: np.ndarray, mode_name: str, ppm: float,
               format_psnr: float) -> float:
    """PSNR an IDEAL SSTV receiver would get: an upper bound for any real one.

    It knows where every pixel is (genie timing: the clock error is undone
    exactly, the channel delay found by correlation with the sent signal), so
    it has no sync errors at all. The pixel error is the difference between
    the received and the sent tone frequency during the picture lines (800 Hz
    = black..white = 255 levels), after the same filtering on both. Added to it
    is the loss of the format itself (format_psnr: chroma subsampling etc.,
    measured by decoding the clean signal).
    """
    if ppm:
        rx = channel.clock_offset(rx, -ppm)[: len(tx)]
    rx = np.pad(rx, (0, max(0, len(tx) - len(rx))))
    lp = 0.5 / PIXEL_S[mode_name]
    f_tx, f_rx = _inst_freq(tx, lp), _inst_freq(rx, lp)
    # Channel delay (filters, echoes): lag of the best match of the two tracks.
    seg = slice(FS, FS + 10 * FS)
    best = max(range(0, int(0.02 * FS)),
               key=lambda d: np.dot(f_tx[seg] - 1900, f_rx[seg.start + d: seg.stop + d] - 1900))
    f_rx = np.roll(f_rx, -best)
    video = (f_tx > 1450) & (f_tx < 2350)           # picture lines, not the 1200 Hz sync
    err = (np.clip(f_rx, 1500, 2300) - f_tx)[video] * 255 / 800
    mse = np.mean(err ** 2) + 255 ** 2 / 10 ** (format_psnr / 10)
    return float(10 * np.log10(255 ** 2 / mse))


def sstv_rx(rx: np.ndarray, ref: Image.Image) -> float | None:
    """PSNR of what an SSTV receiver shows (VIS header auto-detected), or None."""
    import sstv
    # The decoder wants a sound-card-like level: scale so that the peaks are at
    # 0.9 of full scale and clip the rare noise spikes above.
    x = rx / max(np.quantile(np.abs(rx), 0.9999), 1e-12) * 0.9
    pcm = (np.clip(x, -1, 1) * 32767).astype(np.int16)
    pics = sstv.decode(pcm, FS)
    if not pics:
        return None
    pic = pics[0].convert("RGB").crop((0, 0) + REF_SIZE)
    return pictures.psnr(ref, pic)


# --- the comparison ---------------------------------------------------------

def systems_for(name: str, systems=("ours", "sstv"), ours_override=None):
    out = []
    if "ours" in systems:
        ours = MODEMS_FOR.get(name, ACOUSTIC if name.startswith("ir:") else RADIO)
        if ours_override:  # {"radio": [...], "acoustic": [...]}
            ours = ours_override["radio" if ours is RADIO else "acoustic"]
        out += [("ours", m) for m in ours]
    if "sstv" in systems:
        out += [("sstv", m) for m in SSTV_MODES]
    if "codec2" in systems:
        out += [("codec2", m) for m in bench_codec2.MODES]
    if "cofdmtv" in systems:
        out += [("cofdmtv", m) for m in bench_cofdmtv.MODES]
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--image", type=Path, default=Path("../samples/test_card.png"))
    ap.add_argument("--channels", nargs="*", default=["fm", "ssb", "acoustic"])
    ap.add_argument("--ir", nargs="*", type=Path, default=[],
                    help="measured impulse responses (probe.py output) as extra channels")
    ap.add_argument("--snrs", nargs="*", type=float, default=[0, 4, 8, 12, 16, 20, 25, 30])
    ap.add_argument("--trials", type=int, default=2)
    ap.add_argument("--ppm", type=float, default=30.0)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out", type=Path, default=Path("../out/compare/compare"))
    ap.add_argument("--systems", nargs="*", default=["ours", "sstv"],
                    choices=["ours", "sstv", "codec2", "cofdmtv"])
    ap.add_argument("--radio", nargs="*", help="our modes for radio channels, "
                    "MODEM or MODEM/FEC (e.g. narrow-qpsk/ldpc12); default: RADIO")
    ap.add_argument("--acoustic", nargs="*", help="our modes for acoustic channels "
                    "(acoustic, ir:*); default: ACOUSTIC")
    a = ap.parse_args()

    models = {n: channel.MODELS[n] for n in a.channels}
    for p in a.ir:
        m = channel.measured_model(p)
        models[m.name] = m

    ref = reference(a.image)
    # Transmit signals once; the FSK peak sets the SSTV level (see docstring).
    override = None
    if a.radio or a.acoustic:
        override = {"radio": a.radio or RADIO, "acoustic": a.acoustic or ACOUSTIC}

    def systems(name):
        return systems_for(name, a.systems, override)

    tx = {}
    for name in models:
        for kind, sysname in systems(name):
            if (kind, sysname) not in tx and kind == "ours":
                tx[kind, sysname] = ours_tx(a.image, sysname)
    peak = np.max(np.abs(tx.get(("ours", "fsk4"), ours_tx(a.image, "fsk4"))))
    format_psnr = {}
    if "sstv" in a.systems:
        for m in SSTV_MODES:
            tx["sstv", m] = sstv_tx(ref, m, peak)
        # Loss of each SSTV format itself (no channel): part of the ideal bound.
        format_psnr = {m: sstv_rx(tx["sstv", m], ref) for m in SSTV_MODES}
    # codec2 carries exactly our WebP bytes, so a complete picture has our PSNR.
    webp = app.set_picture(pictures.open_upright(a.image), "fsk4", "whole", None, SEND_LIMIT)["objects"][0]
    webp_psnr = pictures.psnr(ref, pictures.decode_image(webp))
    if "codec2" in a.systems:
        for m in bench_codec2.MODES:
            x, _ = bench_codec2.transmit(webp, m)
            tx["codec2", m] = x * peak / np.max(np.abs(x))
    # COFDMTV carries the same WebP bytes too, in one 5380-byte frame (zero padded).
    if "cofdmtv" in a.systems:
        for m in bench_cofdmtv.MODES:
            x = bench_cofdmtv.transmit(webp, m)
            tx["cofdmtv", m] = x * peak / np.max(np.abs(x))
    airtime = {k: len(v) / FS for k, v in tx.items()}

    total_audio = sum(airtime[s] for n in models for s in systems(n)) * len(a.snrs) * a.trials
    print(f"Plan: {len(models)} channels x {len(a.snrs)} SNRs x {a.trials} trials, "
          f"{total_audio / 60:.0f} min of audio. Run time estimate after the first point.",
          flush=True)

    rows = []
    t0, done_audio = time.time(), 0.0
    for name, model in models.items():
        model = dataclasses.replace(model, clock_ppm=a.ppm) if a.ppm else model
        print(f"\n=== {name}: {model.description}", flush=True)
        for kind, sysname in systems(name):
            rng = np.random.default_rng(a.seed)   # same noise sequence for every system
            for snr in a.snrs:
                # One received signal per trial; for SSTV it is judged twice: by
                # the real decoder ("sstv") and by the ideal receiver ("ideal").
                results: dict[str, list] = {}
                for _ in range(a.trials):
                    sig = tx[kind, sysname]
                    rx = channel.simulate(sig, model, FS, snr, rng, "peak")
                    if kind == "ours":
                        results.setdefault("ours", []).append(ours_rx(rx, ref))
                    elif kind == "codec2":
                        n_ok, n = bench_codec2.receive(rx, webp, sysname)
                        results.setdefault("codec2", []).append(webp_psnr if n_ok == n else None)
                        results.setdefault("c2arq", []).append(n_ok / n)
                    elif kind == "cofdmtv":
                        ok = bench_cofdmtv.receive(rx, webp, sysname)
                        results.setdefault("cofdmtv", []).append(webp_psnr if ok else None)
                    else:
                        results.setdefault("sstv", []).append(sstv_rx(rx, ref))
                        results.setdefault("ideal", []).append(
                            sstv_bound(rx, sig, sysname, a.ppm, format_psnr[sysname]))
                    done_audio += airtime[kind, sysname]
                left = (time.time() - t0) / done_audio * (total_audio - done_audio)
                for label, res in results.items():
                    row = {"channel": name, "system": label, "mode": sysname,
                           "airtime_s": round(airtime[kind, sysname], 1), "snr_db": snr,
                           "received": 0.0, "psnr_db": "", "arq_airtime_s": ""}
                    if label == "c2arq":   # fraction of frames received, per trial
                        frac = float(np.mean(res))
                        row["received"] = round(frac, 3)
                        if frac > 0:
                            row["arq_airtime_s"] = round(airtime[kind, sysname] / frac, 1)
                        shown = f"frames {frac * 100:5.1f} %"
                    else:
                        got = [r for r in res if r is not None]
                        row["received"] = len(got) / a.trials
                        if got:
                            row["psnr_db"] = round(float(np.mean(got)), 1)
                        shown = f"{np.mean(got):5.1f} dB" if got else "   none "
                    rows.append(row)
                    print(f"  {label:5s} {sysname:20s} {airtime[kind, sysname]:6.1f} s  "
                          f"SNR {snr:4.0f} dB  picture {len(got)}/{a.trials}  PSNR {shown}   "
                          f"[left ~{left / 60:.0f} min]", flush=True)

    a.out.parent.mkdir(parents=True, exist_ok=True)
    with a.out.with_suffix(".csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    print_tables(rows, a.snrs, a.trials)
    print(f"\nCSV: {a.out.with_suffix('.csv')}")
    return 0


def print_tables(rows, snrs, trials):
    """One table per channel: PSNR (dB) of the picture per SNR, '-' = no picture."""
    for name in dict.fromkeys(r["channel"] for r in rows):
        print(f"\n{name}: PSNR of the received picture (dB), peak SNR in 3 kHz; "
              f"'-' = no picture, '*' = only some of the {trials} trials; "
              f"c2arq: airtime with ideal ARQ")
        print(f"  {'system':28s} {'airtime':>8s} " + " ".join(f"{s:>6.0f}" for s in snrs))
        for key in dict.fromkeys((r["system"], r["mode"]) for r in rows if r["channel"] == name):
            sel = [r for r in rows if r["channel"] == name and (r["system"], r["mode"]) == key]
            cells = []
            for r in sel:
                if r["system"] == "c2arq":   # cell = airtime with ideal ARQ, seconds
                    c = "-" if r["arq_airtime_s"] == "" else f"{r['arq_airtime_s']:.0f}s"
                    cells.append(f"{c:>6s}")
                    continue
                c = "-" if r["psnr_db"] == "" else f"{r['psnr_db']:.1f}"
                cells.append(f"{c + ('*' if 0 < r['received'] < 1 else ''):>6s}")
            print(f"  {key[0] + ' ' + key[1]:28s} {sel[0]['airtime_s']:7.1f}s " + " ".join(cells))


if __name__ == "__main__":
    sys.exit(main())
