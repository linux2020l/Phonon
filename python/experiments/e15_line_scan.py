"""E15: parallel line-scan analog (imgsound.scan, FM like SSTV, 12 channels) vs
the DCT analog air-analog (imgsound.analog) on acoustic paths.

Question: the DCT analog turned into "porridge" live (2026-11-26). Does the
line scan stay a picture where it fails, and at what airtime?

Systems (320x240 colour unless noted):
  dct q50 / dct q100      air-analog, 50 / 100 % of the coefficients (4.6 / 7.2 s)
  scan q1 / scan q50      air-scan, 1.5 / 2.75 ms per pixel (15.9 / 27.7 s)
  scan small q1           air-scan of a 216x162 picture, upscaled (~7.5 s: dct q100's airtime)
  ofdm scan               imgsound.oscan: the line scan over OFDM carriers (7.0 s)
Channels (all with a 30 ppm clock error): ideal at 10-40 dB; a headset mic
(band 100-15000 Hz); the simulator's "acoustic" model (500-7000 Hz, echoes);
measured rooms (hardware runs 5, 9 = 2 m, 11); a waved hand (moving echo); a
fast receiver AGC. PSNR against the original picture at 320x240 (both systems
lose their own share already without noise: 4:2:0 / dropped coefficients).

The candidates' code (imgsound/scan.py, imgsound/oscan.py) and the DCT analog
were removed after E15 (the winner became imgsound/analog.py); run this script
at commit f7fa25b:  git worktree add ../e15 f7fa25b, then from ../e15/python.

Run (from python/):  & $py experiments/e15_line_scan.py      (~4 min, all cores)
Writes out/e15/e15.csv, out/e15/e15.png (PSNR per channel) and example
pictures out/e15/pic_*.png.
"""

import csv
import dataclasses
import sys
import time
import types
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from imgsound import analog, channel, header, image_codec, oscan, pipeline, scan, sync  # noqa: E402

FS = 48000
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "out" / "e15"
IR = ROOT / "out" / "hwtest" / "ir"
IMAGES = {"card": ROOT / "samples" / "test_card.png"}
_photo = ROOT / "out" / "photos" / "pexels-kienvirak-4991338.jpg"   # local only (not in git)
if _photo.exists():
    IMAGES["photo"] = _photo
SYSTEMS = ["dct q50", "dct q100", "ofdm scan", "scan small q1", "scan q1", "scan q50"]
SEEDS = (1, 2)


def _ensure_ids():
    for name in ("air-scan", "air-oscan"):
        if name not in header.MODEM_IDS:      # this process only (until adopted)
            header.MODEM_IDS.append(name)


def channels():
    base = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=30)
    out = {f"ideal {s} dB": (base, s) for s in (10, 15, 20, 25, 30, 40)}
    head = dataclasses.replace(base, band_hz=(100.0, 15000.0), filter_order=8)
    out["headset mic 30 dB"] = (head, 30)
    out["headset mic 20 dB"] = (head, 20)
    ac = dataclasses.replace(channel.MODELS["acoustic"], clock_ppm=30)
    out["acoustic 30 dB"] = (ac, 30)
    for run in ("run5", "run9", "run11"):
        f = IR / f"{run}_ir.wav"
        if f.exists():
            out[f"room {run} 30 dB"] = (channel.measured_model(f, base), 30)
    out["waved hand 30 dB"] = (dataclasses.replace(base, moving_echo=(0.0005, 0.32, 0.10, 1.0)), 30)
    out["AGC fast 20 dB"] = (dataclasses.replace(base, agc=(0.002, 0.1)), 20)
    return out


def send(system, img_path):
    """-> (audio, picture size, reference picture 320x240)."""
    ref = image_codec._load(img_path, (320, 240))
    if system == "ofdm scan":
        sig, layout, _ = oscan.transmit(img_path, (320, 240), False, 50,
                                        types.SimpleNamespace(modem="air-oscan"))
    elif system.startswith("dct"):
        q = int(system.split("q")[1])
        sig, layout, _ = analog.transmit(img_path, (320, 240), False, q,
                                         pipeline.ProtocolParams(modem="air-analog"))
    else:
        q = int(system.split("q")[1])
        size = (216, 162) if "small" in system else (320, 240)
        sig, layout, _ = scan.transmit(img_path, size, False, q, types.SimpleNamespace(modem="air-scan"))
    return sig, ref


def receive(system, y):
    s = sync.find_preamble(y, FS)
    if s.score < pipeline.MIN_PREAMBLE_SCORE:
        return None
    h, timing = pipeline._read_header(y, s, FS)
    if h is None:
        return None
    data = s.start + pipeline._sync_samples(FS, True) + int(round(np.clip(timing, -48, 48)))
    try:
        rx = (oscan.receive if system == "ofdm scan" else
              analog.receive if system.startswith("dct") else scan.receive)
        r = rx(y, data, h, s.freq_offset_hz)
    except (ValueError, analog.NeedMoreAudio, scan.NeedMoreAudio):
        return None
    return None if r is None else r[0]


def trial(args):
    _ensure_ids()
    system, img_name, ch_name, seed = args
    model, snr = channels()[ch_name]
    sig, ref = send(system, IMAGES[img_name])
    rng = np.random.default_rng(seed)
    y = channel.simulate(np.concatenate([np.zeros(FS // 3), sig, np.zeros(FS // 3)]), model, FS, snr, rng)
    pic = receive(system, y)
    q = image_codec.psnr(ref, pic.resize(ref.size, Image.Resampling.BICUBIC)) if pic else None
    if seed == SEEDS[0] and pic is not None:
        OUT.mkdir(parents=True, exist_ok=True)
        name = f"pic_{img_name}_{ch_name}_{system}".replace(" ", "_")
        pic.resize(ref.size, Image.Resampling.BICUBIC).save(OUT / f"{name}.png")
    return system, img_name, ch_name, seed, len(sig) / FS, q


def main():
    _ensure_ids()
    chs = list(channels())
    jobs = [(s, i, c, seed) for s in SYSTEMS for i in IMAGES for c in chs for seed in SEEDS]
    print(f"E15: {len(jobs)} trials ({len(SYSTEMS)} systems x {len(IMAGES)} pictures x "
          f"{len(chs)} channels x {len(SEEDS)} seeds), expected ~4 min on all cores", flush=True)
    t0 = time.time()
    with ProcessPoolExecutor() as ex:
        rows = list(ex.map(trial, jobs))
    OUT.mkdir(parents=True, exist_ok=True)
    with open(OUT / "e15.csv", "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["system", "picture", "channel", "seed", "airtime_s", "psnr_db"])
        w.writerows(rows)
    air = {s: np.mean([r[4] for r in rows if r[0] == s]) for s in SYSTEMS}
    print(f"\nmean PSNR dB over pictures and seeds (- = nothing received); {time.time() - t0:.0f} s")
    print(f"{'channel':22s}" + "".join(f"{s:>15s}" for s in SYSTEMS))
    print(f"{'airtime s':22s}" + "".join(f"{air[s]:15.1f}" for s in SYSTEMS))
    table = {}
    for c in chs:
        line = f"{c:22s}"
        for s in SYSTEMS:
            v = [r[5] for r in rows if r[0] == s and r[2] == c]
            ok = [x for x in v if x is not None]
            m = np.mean(ok) if ok else None
            table[(c, s)] = m
            line += f"{(f'{m:.1f}' if m is not None else '-'):>12s}" + (f" {len(ok)}/{len(v)}" if len(ok) < len(v) else "    ")
        print(line)
    _plot(chs, table)


def _plot(chs, table):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    fig, ax = plt.subplots(figsize=(11, 5))
    x = np.arange(len(chs))
    wbar = 0.8 / len(SYSTEMS)
    for j, s in enumerate(SYSTEMS):
        ax.bar(x + (j - len(SYSTEMS) / 2 + 0.5) * wbar, [table[(c, s)] or 0 for c in chs], wbar, label=s)
    ax.set_xticks(x, chs, rotation=35, ha="right")
    ax.set_ylabel("PSNR vs original, dB")
    ax.set_title("E15: line scan (FM, 12 channels) vs DCT analog")
    ax.legend()
    ax.grid(axis="y", alpha=0.3)
    fig.tight_layout()
    fig.savefig(OUT / "e15.png", dpi=110)


if __name__ == "__main__":
    main()
