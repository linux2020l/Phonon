"""Another picture program (EasyPal / HamDRM, QSSTV, MMSSTV, KG-STV, VARA ...) through
our simulated channels, by a virtual audio cable. A test tool only, not part of Phonon.

Closed programs cannot be built into compare.py, but each has a sound card input and
output. With a virtual cable (VB-Audio "CABLE Input" and "CABLE In 16ch" = playback
devices, "CABLE Output" = the recording device that hears both), the program's own modem
goes through channel.py:

  1. record NAME      the program transmits into CABLE Input (its output device); this
                      records CABLE Output to out/loopback/NAME/tx.wav, from the first
                      sound until 3 s of silence. Once per program mode, by hand.
  2. play NAME ...    every channel x SNR x trial: tx.wav through channel.simulate (the
                      models and the PEAK SNR reference of compare.py, --ppm), played
                      into CABLE In 16ch with a gap; the program listens to CABLE Output
                      (its input device) and saves what it receives. A journal
                      (out/loopback/NAME/journal.jsonl) keeps each point's wall-clock start.
  3. check NAME DIR   files the program saved in DIR are matched to the points by their
                      modification time (a file belongs to the point playing, or in the
                      gap after it, when it was written): pictures received per SNR.

Real time: each point lasts as long as the transmission plus the gap. Only the virtual
cable is used: no speaker, no microphone. One cable is enough: record and play never run
at the same time. Usage (python/):

    & $py lab/loopback_bench.py devices
    & $py lab/loopback_bench.py record easypal_mode1
    & $py lab/loopback_bench.py play easypal_mode1 --channels fm ssb --snrs 0 4 8 --trials 3
    & $py lab/loopback_bench.py check easypal_mode1 "C:/.../EasyPal/Rx Pictures"
    & $py lab/loopback_bench.py check mmsstv_robot36 "C:/.../MMSSTV/History" --ref ../samples/test_card.png

A first play with --snrs 40 must give every picture: if not, the cable, the levels or the
program's settings are wrong, not the modem.
"""

import argparse
import dataclasses
import json
import queue
import sys
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from phonon import audio_io, channel  # noqa: E402

FS = 48000
OUT = Path(__file__).resolve().parents[2] / "out" / "loopback"
# VB-Cable has two playback ends, both heard at CABLE Output. The program transmits into
# "CABLE Input"; EasyPal keeps that end open and nobody else can open it (MME: "device
# unavailable", 2026-12-11), so the channel's audio goes into the other end.
PLAY_DEVICE = "CABLE In 16ch"
REC_DEVICE = "CABLE Output"     # what the program sends into CABLE Input
HOSTAPI = "Windows WASAPI"      # 48 kHz on this cable (MME / DirectSound show 44.1)
LEVEL_RMS = 0.1                 # -20 dBFS: a sound card input level with headroom


def find_device(name: str, output: bool) -> int:
    """The sounddevice index of the WASAPI device whose name starts with name."""
    import sounddevice as sd
    for i, d in enumerate(sd.query_devices()):
        api = sd.query_hostapis(d["hostapi"])["name"]
        chans = d["max_output_channels"] if output else d["max_input_channels"]
        if d["name"].startswith(name) and api == HOSTAPI and chans > 0:
            return i
    raise SystemExit(f"no {HOSTAPI} {'output' if output else 'input'} device '{name}' "
                     "(is the virtual cable installed? see 'devices')")


def devices() -> None:
    import sounddevice as sd
    for i, d in enumerate(sd.query_devices()):
        api = sd.query_hostapis(d["hostapi"])["name"]
        if api == HOSTAPI:
            print(f"{i:3d}  in {d['max_input_channels']}  out {d['max_output_channels']}  "
                  f"{d['default_samplerate']:.0f} Hz  {d['name']}")


def record(name: str, max_s: float, silence_s: float, threshold_dbfs: float) -> None:
    """Record CABLE Output from the first sound to silence_s of quiet, piece by piece
    into the WAV (never whole in memory)."""
    import sounddevice as sd
    dev = find_device(REC_DEVICE, output=False)
    path = OUT / name / "tx.wav"
    path.parent.mkdir(parents=True, exist_ok=True)
    q: queue.Queue = queue.Queue(maxsize=200)   # bounded: ~20 s of 0.1 s pieces
    thr = 10 ** (threshold_dbfs / 20)
    started, quiet, written = False, 0.0, 0.0
    print("waiting for the program to transmit into CABLE Input ...", flush=True)
    with audio_io.WavWriter(path, FS) as w, sd.InputStream(
            device=dev, samplerate=FS, channels=2, blocksize=FS // 10,
            callback=lambda data, *_: q.put_nowait(data[:, 0].copy())):
        while written < max_s:
            piece = q.get(timeout=5)
            loud = float(np.max(np.abs(piece))) > thr
            if not started:
                if not loud:
                    continue
                started = True
                print("transmission started, recording ...", flush=True)
            w.write(piece)
            written += len(piece) / FS
            quiet = 0.0 if loud else quiet + len(piece) / FS
            if quiet >= silence_s:
                break
    print(f"{path}: {written:.1f} s")


def play(name: str, channels: list[str], snrs: list[float], trials: int, ppm: float,
         gap_s: float, seed: int, also: list[str] = ()) -> None:
    """also: more recordings (other files, the same mode) taken in turn with name's, so
    two neighbouring points never send the same file. EasyPal can complete a file from
    the segments of several transmissions of it (its BSR / fix): the same file again and
    again would let it add up segments across points, which no other system here gets."""
    import sounddevice as sd
    sources = [name, *also]
    pad = np.zeros(int(2 * FS))   # 2 s of channel noise before and after: the receiver
    sigs = []                     # hears noise, not digital silence, around it
    for src in sources:
        x, rate = audio_io.read_wav(OUT / src / "tx.wav")
        if rate != FS:
            x = audio_io.resample(x, rate, FS)
        sigs.append(np.concatenate([pad, x, pad]))
    find_device(PLAY_DEVICE, output=True)   # fail early if the cable is missing
    points = [(c, s, t) for c in channels for s in snrs for t in range(trials)]
    point_s = max(len(x) for x in sigs) / FS + gap_s
    print(f"{len(points)} points x {point_s:.0f} s = {len(points) * point_s / 60:.0f} min", flush=True)
    rng = np.random.default_rng(seed)
    journal = OUT / name / "journal.jsonl"
    with journal.open("a") as jf:
        for k, (cname, snr, trial) in enumerate(points):
            model = channel.MODELS[cname]
            if ppm:
                model = dataclasses.replace(model, clock_ppm=ppm)
            src = k % len(sources)
            rx = channel.simulate(sigs[src], model, FS, snr, rng, "peak")
            rx = np.clip(rx * (LEVEL_RMS / (np.sqrt(np.mean(rx ** 2)) + 1e-12)), -1, 1)
            t0 = time.time()
            jf.write(json.dumps({"start": t0, "channel": cname, "snr_db": snr, "trial": trial,
                                 "seconds": len(rx) / FS, "ppm": ppm,
                                 "source": sources[src]}) + "\n")
            jf.flush()
            print(f"[{k + 1}/{len(points)}] {cname} SNR {snr:g} dB trial {trial + 1} "
                  f"{sources[src]}  "
                  f"(~{(len(points) - k) * point_s / 60:.0f} min left)", flush=True)
            # Windows renumbers devices when one appears (a remote session's monitor did,
            # 2026-12-11): PortAudio's list is reread and the cable found by NAME for
            # every point, so a stale number can never point at the speakers.
            sd._terminate()
            sd._initialize()
            dev = find_device(PLAY_DEVICE, output=True)
            sd.play(np.stack([rx, rx], axis=1).astype(np.float32), FS, device=dev)
            sd.wait()
            time.sleep(gap_s)


def psnr(path: Path, ref: Path) -> float | None:
    """PSNR (dB) of a saved picture against the reference scaled to its size; None if
    the file is not a picture. SSTV always gives a picture, so its quality is the
    measure, not whether a file appeared."""
    from PIL import Image
    try:
        a = np.asarray(Image.open(path).convert("RGB"), float)
    except Exception:   # not a picture (a log, a partial file): no quality to measure
        return None
    b = np.asarray(Image.open(ref).convert("RGB").resize(a.shape[1::-1], Image.LANCZOS), float)
    mse = float(np.mean((a - b) ** 2))
    return 99.0 if mse == 0 else 10 * np.log10(255 ** 2 / mse)


def check(name: str, folder: Path, ref: Path | None = None) -> None:
    rows = [json.loads(line) for line in (OUT / name / "journal.jsonl").open()]
    rows.sort(key=lambda r: r["start"])
    files = sorted((p.stat().st_mtime, p) for p in folder.iterdir() if p.is_file())
    got, quality = {}, {}
    for i, r in enumerate(rows):
        end = rows[i + 1]["start"] if i + 1 < len(rows) else r["start"] + r["seconds"] + 60
        hit = [p for t, p in files if r["start"] <= t < end]
        key = (r["channel"], r["snr_db"])
        got.setdefault(key, []).append(bool(hit))
        if ref is not None and hit:
            q = psnr(hit[-1], ref)   # the last file written for this point
            if q is not None:
                quality.setdefault(key, []).append(q)
    snrs = sorted({s for _, s in got})
    print(f"pictures received (of trials), {name}, peak SNR in 3 kHz")
    print(f"  {'channel':14s} " + " ".join(f"{s:>5g}" for s in snrs))
    for c in dict.fromkeys(c for c, _ in got):
        cells = [got.get((c, s)) for s in snrs]
        print(f"  {c:14s} " + " ".join(f"{sum(v)}/{len(v)}".rjust(5) if v else "    -" for v in cells))
    if ref is not None:
        print(f"mean PSNR (dB) of the pictures received, against {ref.name}")
        for c in dict.fromkeys(c for c, _ in got):
            cells = [quality.get((c, s)) for s in snrs]
            print(f"  {c:14s} " + " ".join(f"{np.mean(v):5.1f}" if v else "    -" for v in cells))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("devices")
    r = sub.add_parser("record")
    r.add_argument("name")
    r.add_argument("--max-s", type=float, default=900)
    r.add_argument("--silence-s", type=float, default=3)
    r.add_argument("--threshold-dbfs", type=float, default=-50)
    p = sub.add_parser("play")
    p.add_argument("name")
    p.add_argument("--channels", nargs="+", default=["fm"], choices=channel.SNR_MODELS)
    p.add_argument("--snrs", nargs="+", type=float, default=[40])
    p.add_argument("--trials", type=int, default=1)
    p.add_argument("--ppm", type=float, default=30)
    p.add_argument("--gap-s", type=float, default=8)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--also", nargs="*", default=[], help="more recordings of other files, "
                   "taken in turn (see play)")
    c = sub.add_parser("check")
    c.add_argument("name")
    c.add_argument("folder", type=Path)
    c.add_argument("--ref", type=Path, help="the picture sent: PSNR of each received one "
                   "(for SSTV programs, which always give a picture)")
    a = ap.parse_args()
    if a.cmd == "devices":
        devices()
    elif a.cmd == "record":
        record(a.name, a.max_s, a.silence_s, a.threshold_dbfs)
    elif a.cmd == "play":
        play(a.name, a.channels, a.snrs, a.trials, a.ppm, a.gap_s, a.seed, a.also)
    else:
        check(a.name, a.folder, a.ref)
    return 0


if __name__ == "__main__":
    sys.exit(main())
