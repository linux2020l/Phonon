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
                      Right for programs that save every reception under a new name
                      (MMSSTV); see --watch for those that overwrite (EasyPal).

play --record-rx: OUR modems through the same path. Phonon's receiver keeps unfinished
pictures across transmissions, so a listening app would let a weak trial grow from the
earlier ones (EasyPal cannot: an unfair advantage). Instead, while each point plays, CABLE
Output is recorded to out/loopback/NAME/rx_wav/KKKK.wav (piece by piece), and decode NAME
then runs tools/decode.py on each WAV separately (no memory between trials): received =
exit code 0 (every CRC right). Same channel, same cable, same real time as EasyPal.

play --watch DIR ... (the program's "received" folder first, then any "partial" folders):
one background thread looks at the folders once a second and logs every new or rewritten
file to out/loopback/NAME/events.csv (unix_time = the file's modification time, folder,
name, size); each new file in the first folder is also copied to out/loopback/NAME/rx/.
EasyPal needs it: it overwrites a file of the same name, so its folders keep only the
last reception of each file. check NAME --events counts from that log: received (a write
in the received folder), partial (only writes elsewhere: EasyPal's Corrupt holds the file
being assembled, rewritten every second, and a "BSR" request when it stays incomplete),
nothing. check ... --sent FILE ... compares the copies in rx/ with the files sent, byte
for byte.

Real time: each point lasts as long as the transmission plus the gap. Only the virtual
cable is used: no speaker, no microphone. One cable is enough: record and play never run
at the same time. Nothing heavy on the computer meanwhile: a simulation on 8 of 16
threads during an EasyPal grid (2026-12-11) broke receptions that pass unloaded.
Usage (python/):

    & $py lab/loopback_bench.py devices
    & $py lab/loopback_bench.py record easypal_mode1
    & $py lab/loopback_bench.py play easypal_mode1 --channels fm ssb --snrs 0 4 8 --trials 3
    & $py lab/loopback_bench.py check easypal_mode1 "C:/.../EasyPal/Rx Pictures"
    & $py lab/loopback_bench.py check mmsstv_robot36 "C:/.../MMSSTV/History" --ref ../samples/test_card.png
    & $py lab/loopback_bench.py play easypal_B_16 --also easypal_B_16_b easypal_B_16_c --gap-s 44 `
        --watch "$env:APPDATA/EasyPal/Autosave" "$env:APPDATA/EasyPal/Corrupt" ...
    & $py lab/loopback_bench.py check easypal_B_16 --events --sent ../out/loopback/test_card.bin ...
    & $py lab/loopback_bench.py play ours_qpsk --channels fm ssb --snrs 6 8 10 --trials 3 `
        --gap-s 2 --record-rx
    & $py lab/loopback_bench.py decode ours_qpsk
    # the SSTV night (four modes recorded from MMSSTV, every receiver at once, weak first):
    & $py lab/loopback_bench.py play sstv_s1 --also sstv_m1 sstv_pd120 sstv_r36 --each `
        --snr-first --channels fm ssb --snrs 0 3 6 9 12 15 20 25 30 --trials 2 --gap-s 10 --record-rx
    #   with --watch FOLDERS of every program: each new picture is copied to rx/w{i}_{folder}
    & $py lab/loopback_bench.py sstv sstv_s1 --ref ../samples/test_card.png --ours `
        --programs mmsstv=../out/loopback/sstv_s1/rx/w0_History ...

A first play with --snrs 40 must give every picture: if not, the cable, the levels or the
program's settings are wrong, not the modem.
"""

import argparse
import csv
import dataclasses
import json
import queue
import shutil
import sys
import threading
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
# PortAudio's "high" latency (larger buffers) for every stream: with the default ("low")
# the cable lost ~10 ms of audio about once per 38 s recording (exact zeros, 2026-12-12:
# 12 of 84 of our points failed only through the cable, each with a gap inside the
# transmission), and EasyPal's grids had the same drops. Latency costs nothing here.
LATENCY = "high"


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
            device=dev, samplerate=FS, channels=2, blocksize=FS // 10, latency=LATENCY,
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


EVENT_FIELDS = ["unix_time", "folder", "name", "size"]


class Watcher:
    """Logs every new or rewritten file in dirs to events (CSV, EVENT_FIELDS) and copies
    each new or rewritten file of dirs[0] (the program's "received" folder) to rx_dir;
    copy_all: of every folder, folder i's to rx_dir/w{i}_{its name} (several programs at
    once: MMSSTV rewrites its Hist*.bmp in a ring, a night would keep only the last).

    One thread for the whole run, polling once a second: only a directory listing and
    each file's size and time, so it takes no CPU from the program decoding in real time.
    Files already there at the start are not events. Use as a context manager: the thread
    stops and the log is closed at the end, also on an error or Ctrl+C."""

    def __init__(self, dirs: list[Path], events: Path, rx_dir: Path, period_s: float = 1.0,
                 copy_all: bool = False):
        self.dirs, self.events, self.rx_dir, self.period_s = dirs, events, rx_dir, period_s
        self.copy_all = copy_all
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, daemon=True)

    def _scan(self) -> dict[tuple[int, str], tuple[int, int]]:
        """(folder index, file name) -> (modification time in ns, size)."""
        seen = {}
        for i, d in enumerate(self.dirs):
            try:
                paths = list(d.iterdir())
            except OSError:   # a folder briefly locked: the next poll sees it
                continue
            for p in paths:
                try:
                    if p.is_file():
                        st = p.stat()
                        seen[(i, p.name)] = (st.st_mtime_ns, st.st_size)
                except OSError:   # deleted between the listing and the look
                    pass
        return seen

    def poll(self) -> None:
        """One look at the folders: log (and copy) what changed since the last one. A
        file that cannot be copied yet (the program still writing it) is not marked seen,
        so the next poll tries again; its event is logged only with a good copy."""
        for key, (mtime_ns, size) in self._scan().items():
            if self._seen.get(key) == (mtime_ns, size):
                continue
            i, fname = key
            t = mtime_ns / 1e9
            if i == 0 or self.copy_all:
                # (the time in the name: the file's own time, whatever the copy's)
                dest = self.rx_dir / f"w{i}_{self.dirs[i].name}" if self.copy_all else self.rx_dir
                try:
                    shutil.copyfile(self.dirs[i] / fname, dest / f"{t:.3f}_{fname}")
                except OSError:
                    continue
            self._writer.writerow([f"{t:.3f}", self.dirs[i].name, fname, size])
            self._log.flush()
            self._seen[key] = (mtime_ns, size)

    def _run(self) -> None:
        while not self._stop.wait(self.period_s):
            self.poll()

    def __enter__(self) -> "Watcher":
        self.rx_dir.mkdir(parents=True, exist_ok=True)
        if self.copy_all:
            for i, d in enumerate(self.dirs):
                (self.rx_dir / f"w{i}_{d.name}").mkdir(exist_ok=True)
        new = not self.events.exists()
        self._log = self.events.open("a", newline="", encoding="utf-8")
        self._writer = csv.writer(self._log)
        if new:
            self._writer.writerow(EVENT_FIELDS)
        self._seen = self._scan()
        self._thread.start()
        return self

    def __exit__(self, *exc) -> None:
        self._stop.set()
        self._thread.join()
        self.poll()   # what the program wrote during the last second
        self._log.close()


def play_and_record(sig: np.ndarray, play_dev: int, rec_dev: int, path: Path) -> None:
    """Play sig into play_dev and record rec_dev meanwhile into the WAV at path, piece by
    piece (never whole in memory), until 1 s after the playback ends."""
    import sounddevice as sd
    q: queue.Queue = queue.Queue(maxsize=400)   # bounded: ~40 s of 0.1 s pieces
    path.parent.mkdir(parents=True, exist_ok=True)
    # put_nowait raises queue.Full in the callback if the writer ever stalls: the error
    # shows (sounddevice prints it) instead of pieces silently missing from the WAV
    with audio_io.WavWriter(path, FS) as w, sd.InputStream(
            device=rec_dev, samplerate=FS, channels=2, blocksize=FS // 10, latency=LATENCY,
            callback=lambda data, *_: q.put_nowait(data[:, 0].copy())):
        sd.play(np.stack([sig, sig], axis=1).astype(np.float32), FS, device=play_dev,
                latency=LATENCY)
        end = time.time() + len(sig) / FS + 1.0
        while time.time() < end:
            try:
                w.write(q.get(timeout=0.5))
            except queue.Empty:   # no piece in 0.5 s: look at the clock again
                pass
        sd.wait()
        while not q.empty():      # what arrived after the last look
            w.write(q.get_nowait())


def play(name: str, channels: list[str], snrs: list[float], trials: int, ppm: float,
         gap_s: float, seed: int, also: list[str] = (), watch: list[Path] = (),
         record_rx: bool = False, each: bool = False, snr_first: bool = False) -> None:
    """also: more recordings (other files, the same mode) taken in turn with name's.
    each: every recording (name's and also's) is played at every channel x SNR x trial,
    each point as long as its own recording (the SSTV night: four modes of different
    lengths; without it a point lasts as long as the longest). snr_first: the points
    ordered by SNR first (weakest first, then channel, trial, recording), so a run that
    stops early has every channel at the weak levels; else by channel first.
    EasyPal silently drops a file it received less than ~3.5 min before (no write at all,
    2026-12-11: sent at 30 dB 2 min after a reception, nothing; 3.3 min after, received),
    so the same file must not come back sooner than ~4 min: with 3 recordings, a point
    (transmission + ~4 s of padding + gap) of >= 80 s. It does not add up segments
    across transmissions (20 dB: the same file 4 times 1/4, three files in turn 3/4).
    watch: folders to log during the run (see the module docstring and Watcher)."""
    if watch:
        with Watcher(list(watch), OUT / name / "events.csv", OUT / name / "rx", copy_all=each):
            play(name, channels, snrs, trials, ppm, gap_s, seed, also, record_rx=record_rx,
                 each=each, snr_first=snr_first)
        return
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
    if snr_first:
        cells = [(c, s, t) for s in snrs for c in channels for t in range(trials)]
    else:
        cells = [(c, s, t) for c in channels for s in snrs for t in range(trials)]
    if each:
        points = [(c, s, t, src) for c, s, t in cells for src in range(len(sources))]
        seconds = [len(sigs[src]) / FS + gap_s for *_, src in points]
    else:
        # taken in turn; a point lasts as long as the longest recording
        points = [(c, s, t, k % len(sources)) for k, (c, s, t) in enumerate(cells)]
        seconds = [max(len(x) for x in sigs) / FS + gap_s] * len(points)
    print(f"{len(points)} points, {sum(seconds) / 60:.0f} min", flush=True)
    rng = np.random.default_rng(seed)
    journal = OUT / name / "journal.jsonl"
    with journal.open("a") as jf:
        for k, (cname, snr, trial, src) in enumerate(points):
            model = channel.MODELS[cname]
            if ppm:
                model = dataclasses.replace(model, clock_ppm=ppm)
            rx = channel.simulate(sigs[src], model, FS, snr, rng, "peak")
            rx = np.clip(rx * (LEVEL_RMS / (np.sqrt(np.mean(rx ** 2)) + 1e-12)), -1, 1)
            t0 = time.time()
            row = {"start": t0, "channel": cname, "snr_db": snr, "trial": trial,
                   "seconds": len(rx) / FS, "ppm": ppm, "source": sources[src]}
            if record_rx:
                # the start time in the name: a second run never overwrites the first's
                row["wav"] = f"{t0:.0f}_{k:04d}.wav"
            jf.write(json.dumps(row) + "\n")
            jf.flush()
            print(f"[{k + 1}/{len(points)}] {cname} SNR {snr:g} dB trial {trial + 1} "
                  f"{sources[src]}  "
                  f"(~{sum(seconds[k:]) / 60:.0f} min left)", flush=True)
            # Windows renumbers devices when one appears (a remote session's monitor did,
            # 2026-12-11): PortAudio's list is reread and the cable found by NAME for
            # every point, so a stale number can never point at the speakers.
            sd._terminate()
            sd._initialize()
            dev = find_device(PLAY_DEVICE, output=True)
            if record_rx:
                play_and_record(rx, dev, find_device(REC_DEVICE, output=False),
                                OUT / name / "rx_wav" / row["wav"])
            else:
                sd.play(np.stack([rx, rx], axis=1).astype(np.float32), FS, device=dev,
                        latency=LATENCY)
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


def point_windows(rows: list[dict]) -> list[tuple[dict, float, float]]:
    """Each journal point with its time window: from its start to the next point's
    (a file written during the transmission or in the gap after it belongs to it)."""
    rows = sorted(rows, key=lambda r: r["start"])
    return [(r, r["start"], rows[i + 1]["start"] if i + 1 < len(rows)
             else r["start"] + r["seconds"] + 60) for i, r in enumerate(rows)]


def read_events(path: Path) -> list[tuple[float, str, str]]:
    """events.csv -> (time, folder, file name). utf-8-sig: an older log written by
    PowerShell starts with a byte-order mark."""
    with path.open(encoding="utf-8-sig", newline="") as f:
        return [(float(e["unix_time"]), e["folder"], e["name"]) for e in csv.DictReader(f)]


def event_outcomes(rows: list[dict], events: list[tuple[float, str, str]],
                   received: str) -> list[tuple[dict, str]]:
    """Each point -> "received" (a write in the received folder in its window),
    "partial" (writes only in other folders) or "nothing"."""
    out = []
    for r, t0, t1 in point_windows(rows):
        folders = {f for t, f, _ in events if t0 <= t < t1}
        out.append((r, "received" if received in folders else "partial" if folders else "nothing"))
    return out


def print_table(title: str, cells: dict[tuple[str, float], list], fmt) -> None:
    snrs = sorted({s for _, s in cells})
    print(title)
    print(f"  {'channel':14s} " + " ".join(f"{s:>5g}" for s in snrs))
    for c in dict.fromkeys(c for c, _ in cells):
        print(f"  {c:14s} " + " ".join(fmt(cells[(c, s)]).rjust(5) if (c, s) in cells
                                       else "    -" for s in snrs))


def check(name: str, folder: Path | None, ref: Path | None = None,
          events: Path | None = None, received: str = "Autosave",
          sent: list[Path] = ()) -> None:
    rows = [json.loads(line) for line in (OUT / name / "journal.jsonl").open()]
    got, partial, quality = {}, {}, {}
    if events is not None:
        for r, outcome in event_outcomes(rows, read_events(events), received):
            key = (r["channel"], r["snr_db"])
            got.setdefault(key, []).append(outcome == "received")
            partial.setdefault(key, []).append(outcome == "partial")
    else:
        files = sorted((p.stat().st_mtime, p) for p in folder.iterdir() if p.is_file())
        for r, t0, t1 in point_windows(rows):
            hit = [p for t, p in files if t0 <= t < t1]
            key = (r["channel"], r["snr_db"])
            got.setdefault(key, []).append(bool(hit))
            if ref is not None and hit:
                q = psnr(hit[-1], ref)   # the last file written for this point
                if q is not None:
                    quality.setdefault(key, []).append(q)
    count = lambda v: f"{sum(v)}/{len(v)}"
    print_table(f"pictures received (of trials), {name}, peak SNR in 3 kHz", got, count)
    if events is not None:
        print_table("partial: the program started to assemble the file but did not finish",
                    partial, count)
    if quality:
        print_table(f"mean PSNR (dB) of the pictures received, against {ref.name}", quality,
                    lambda v: f"{np.mean(v):.1f}")
    if sent:
        # Received copies (play --watch) against the files sent: a program that saves a
        # wrong file would otherwise count as a reception.
        want = {p.read_bytes() for p in sent}
        copies = sorted((OUT / name / "rx").glob("*")) if (OUT / name / "rx").exists() else []
        bad = [p.name for p in copies if p.read_bytes() not in want]
        print(f"received copies in rx/: {len(copies)}, identical to a file sent: "
              f"{len(copies) - len(bad)}" + (f"; differ: {', '.join(bad)}" if bad else ""))


def decode_outcomes(rows: list[dict], wav_dir: Path, run) -> dict[tuple[str, float], list[bool]]:
    """(channel, SNR) -> received per trial, for the journal rows recorded with
    --record-rx; run(wav_path) -> True when that recording decodes alone."""
    got: dict[tuple[str, float], list[bool]] = {}
    for r in rows:
        if "wav" in r:
            got.setdefault((r["channel"], r["snr_db"]), []).append(run(wav_dir / r["wav"]))
    return got


def decode(name: str) -> None:
    """Each recording of play --record-rx through tools/decode.py on its own (a new
    process: nothing kept between trials); received = exit code 0."""
    import subprocess
    import tempfile
    rows = [json.loads(line) for line in (OUT / name / "journal.jsonl").open()]
    tool = Path(__file__).resolve().parents[1] / "tools" / "decode.py"

    def run(wav: Path) -> bool:
        with tempfile.TemporaryDirectory() as tmp:
            # a file name, not the folder: decode.py reads a dot in a folder name as an
            # extension (our modems send a picture: .png)
            done = subprocess.run([sys.executable, str(tool), str(wav), str(Path(tmp) / "rx.png")],
                                  capture_output=True, text=True)
        print(f"  {wav.name}: {'ok' if done.returncode == 0 else 'not received'}", flush=True)
        return done.returncode == 0

    got = decode_outcomes(rows, OUT / name / "rx_wav", run)
    print_table(f"pictures received (of trials), {name}, peak SNR in 3 kHz", got,
                lambda v: f"{sum(v)}/{len(v)}")


def ssim(path: Path, ref: Path) -> float | None:
    """SSIM (scikit-image, RGB, the reference scaled to the picture's size) of a saved
    picture; None if the file is not a picture. With PSNR: PSNR punishes every pixel's
    error alike, SSIM follows what the eye sees (structure, contrast)."""
    from PIL import Image
    from skimage.metrics import structural_similarity
    try:
        a = np.asarray(Image.open(path).convert("RGB"))
    except Exception:   # not a picture
        return None
    b = np.asarray(Image.open(ref).convert("RGB").resize(a.shape[1::-1], Image.LANCZOS))
    return float(structural_similarity(a, b, channel_axis=2, data_range=255))


# The aligned SSTV quality: programs place the picture a few pixels apart (MMSSTV and
# RX-SSTV sit 2-4 px off at 40 dB, RX-SSTV stamps its name into the bottom rows), and a
# plain per-pixel PSNR punishes a 3 px shift like heavy noise. So the best shift within
# ALIGN_PX is found first and both measures are taken on the overlap without the
# bottom STAMP_ROWS, the same for every receiver.
ALIGN_PX = 16
STAMP_ROWS = 16


def aligned_quality(path: Path, ref: Path) -> tuple[float, float, int, int] | None:
    """(PSNR, SSIM, dx, dy) of a saved picture against the reference scaled to its size,
    at the shift (dx, dy) that fits best; None if the file is not a picture."""
    from PIL import Image
    from skimage.metrics import structural_similarity
    try:
        a = np.asarray(Image.open(path).convert("RGB"), float)
    except Exception:   # not a picture
        return None
    b = np.asarray(Image.open(ref).convert("RGB").resize(a.shape[1::-1], Image.LANCZOS), float)
    h, w = a.shape[0] - STAMP_ROWS, a.shape[1]
    a, b = a[:h], b[:h]
    m = ALIGN_PX

    def overlap(dx: int, dy: int):
        # the received picture's pixel (y, x) against the reference's (y - dy, x - dx)
        return (a[max(dy, 0):h + min(dy, 0), max(dx, 0):w + min(dx, 0)],
                b[max(-dy, 0):h + min(-dy, 0), max(-dx, 0):w + min(-dx, 0)])
    ga, gb = a.mean(axis=2), b.mean(axis=2)
    best = min(((np.mean((ga[max(dy, 0):h + min(dy, 0), max(dx, 0):w + min(dx, 0)]
                          - gb[max(-dy, 0):h + min(-dy, 0), max(-dx, 0):w + min(-dx, 0)]) ** 2), dx, dy)
                for dx in range(-m, m + 1) for dy in range(-m, m + 1)))
    _, dx, dy = best
    x, y = overlap(dx, dy)
    mse = float(np.mean((x - y) ** 2))
    q = 99.0 if mse == 0 else 10 * np.log10(255 ** 2 / mse)
    s = float(structural_similarity(x.astype(np.uint8), y.astype(np.uint8), channel_axis=2, data_range=255))
    return q, s, dx, dy


def decode_sstv(name: str) -> Path:
    """Our receiver on each recording of play --record-rx (tools/decode.py --sstv, a new
    process each: nothing kept between points): the picture goes to ours/WAVNAME.png,
    partial pictures too (as the other programs save theirs). Already decoded: skipped."""
    import subprocess
    tool = Path(__file__).resolve().parents[1] / "tools" / "decode.py"
    out = OUT / name / "ours"
    out.mkdir(parents=True, exist_ok=True)
    for wav in sorted((OUT / name / "rx_wav").glob("*.wav")):
        png = out / (wav.stem + ".png")
        if not png.exists():
            done = subprocess.run([sys.executable, str(tool), str(wav), str(png), "--sstv"],
                                  capture_output=True, text=True)
            print(f"  {wav.name}: exit {done.returncode}, {'picture' if png.exists() else 'none'}", flush=True)
    return out


def sstv_report(name: str, programs: list[str], ref: Path, ours: bool, ref_for: list[str] = ()) -> None:
    """The SSTV night: per receiver (LABEL=FOLDER of a program; "ours" from the WAVs),
    recording (mode) and channel x SNR: pictures received (a picture file in the point's
    window), mean PSNR and SSIM of those. Every point's numbers also go to
    out/loopback/NAME/sstv.csv. ref_for: MODE=FILE, the picture a mode really sent when the
    transmitter changed it (MMSSTV crops a 320 x 240 picture for Robot 36 to its own frame)."""
    rows = [json.loads(line) for line in (OUT / name / "journal.jsonl").open()]
    refs = {m: Path(f) for m, f in (x.split("=", 1) for x in ref_for)}
    folders = [(lab, Path(f)) for lab, f in (x.split("=", 1) for x in programs)]
    if ours:
        folders.append(("ours", decode_sstv(name)))
    pictures = (".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp")
    out_rows = []
    for label, folder in folders:
        def when(p: Path) -> float:
            # a Watcher copy carries the program's write time in its name
            head = p.name.split("_", 1)[0]
            try:
                return float(head)
            except ValueError:
                return p.stat().st_mtime
        files = sorted((when(p), p) for p in folder.iterdir()
                       if p.is_file() and p.suffix.lower() in pictures)
        by_wav = {p.stem: p for _, p in files} if label == "ours" else {}
        for r, t0, t1 in point_windows(rows):
            if label == "ours":
                hit = by_wav.get(Path(r.get("wav", "")).stem)
            else:
                hits = [p for t, p in files if t0 <= t < t1]
                hit = hits[-1] if hits else None   # the last picture written for this point
            mref = refs.get(r.get("source", name), ref)
            q = (psnr(hit, mref), ssim(hit, mref)) if hit else (None, None)
            al = aligned_quality(hit, mref) if hit else None
            out_rows.append({"receiver": label, "mode": r.get("source", name), "channel": r["channel"],
                             "snr_db": r["snr_db"], "trial": r["trial"], "file": hit.name if hit else "",
                             "psnr": al[0] if al else None, "ssim": al[1] if al else None,
                             "dx": al[2] if al else None, "dy": al[3] if al else None,
                             "psnr_raw": q[0], "ssim_raw": q[1]})
    with (OUT / name / "sstv.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(out_rows[0]))
        w.writeheader()
        w.writerows(out_rows)
    for mode in dict.fromkeys(x["mode"] for x in out_rows):
        for label, _ in folders:
            sel = [x for x in out_rows if x["mode"] == mode and x["receiver"] == label]
            got: dict = {}
            for x in sel:
                got.setdefault((x["channel"], x["snr_db"]), []).append(x)
            print(f"\n=== {mode} / {label} ===")
            print_table("pictures (of trials)", got, lambda v: f"{sum(bool(x['file']) for x in v)}/{len(v)}")
            mean = lambda key: lambda v: (f"{np.mean(q):.{1 if key == 'psnr' else 2}f}"
                                          if (q := [x[key] for x in v if x[key] is not None]) else "-")
            print_table("mean PSNR (dB) of the pictures, aligned", got, mean("psnr"))
            print_table("mean SSIM of the pictures, aligned", got, mean("ssim"))
    print(f"\nevery point: {OUT / name / 'sstv.csv'}")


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
    p.add_argument("--watch", nargs="+", type=Path, default=[], help="folders to log during "
                   "the run, the program's received folder first (events.csv, rx/)")
    p.add_argument("--record-rx", action="store_true", help="record CABLE Output during "
                   "each point to rx_wav/ (our modems; then: decode NAME)")
    p.add_argument("--each", action="store_true", help="every recording at every point, "
                   "each as long as its own (see play)")
    p.add_argument("--snr-first", action="store_true", help="points ordered by SNR first, "
                   "weakest first (see play)")
    s = sub.add_parser("sstv")
    s.add_argument("name")
    s.add_argument("--programs", nargs="*", default=[], help="LABEL=FOLDER of each program's "
                   "saved pictures (matched by modification time)")
    s.add_argument("--ref", type=Path, required=True, help="the picture sent")
    s.add_argument("--ref-for", nargs="*", default=[], help="MODE=FILE: another reference "
                   "for one recording (see sstv_report)")
    s.add_argument("--ours", action="store_true", help="also our receiver, from rx_wav/ "
                   "(play --record-rx)")
    d = sub.add_parser("decode")
    d.add_argument("name")
    c = sub.add_parser("check")
    c.add_argument("name")
    c.add_argument("folder", type=Path, nargs="?", help="the program's received folder "
                   "(matched by modification time; not with --events)")
    c.add_argument("--ref", type=Path, help="the picture sent: PSNR of each received one "
                   "(for SSTV programs, which always give a picture)")
    c.add_argument("--events", type=Path, nargs="?", const=True, help="count from an event "
                   "log instead: out/loopback/NAME/events.csv, or the file given")
    c.add_argument("--received", default="Autosave", help="the event log's received folder")
    c.add_argument("--sent", type=Path, nargs="+", default=[], help="the files sent: the "
                   "copies in rx/ are compared with them byte for byte")
    a = ap.parse_args()
    if a.cmd == "devices":
        devices()
    elif a.cmd == "record":
        record(a.name, a.max_s, a.silence_s, a.threshold_dbfs)
    elif a.cmd == "play":
        play(a.name, a.channels, a.snrs, a.trials, a.ppm, a.gap_s, a.seed, a.also, a.watch,
             a.record_rx, a.each, a.snr_first)
    elif a.cmd == "decode":
        decode(a.name)
    elif a.cmd == "sstv":
        sstv_report(a.name, a.programs, a.ref, a.ours, a.ref_for)
    else:
        events = OUT / a.name / "events.csv" if a.events is True else a.events
        if (events is None) == (a.folder is None):
            ap.error("check needs either a folder or --events")
        check(a.name, a.folder, a.ref, events, a.received, a.sent)
    return 0


if __name__ == "__main__":
    sys.exit(main())
