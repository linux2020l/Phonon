"""E78: where do the ultra and room OFDM modems stand in measured rooms, and is it the echo?

The core end to end (the apps' transmitter -> a measured impulse response -> white noise ->
the stream receiver), a 1000-byte file. ultra-*: run 31's ultrasonic responses; room-*:
run 31's low-band ones divided by "touching"'s (E74: they carry the probe's own tilt) and
run 30's at 1 m. "cut": the same response with everything later than the profile's prefix
removed: what the modem would do if the late echo were gone (the most any longer prefix or
echo canceller can win). Threshold = the lowest SNR (3 kHz, average) from which every
trial decodes.

    & $py lab/experiments/e78_room_ofdm.py [TRIALS] > ../out/e78/run.txt

"prefix": the ultra modems with another prefix / symbol length, still and moving (+-5 cm at
1 Hz, E66). Needs a core whose ofdm::profile() reads PHONON_X_ultra=cp,backoff,fft (a
throwaway build, not in the repository: DESIGN E78), first on PYTHONPATH.

    & $py lab/experiments/e78_room_ofdm.py prefix [TRIALS] > ../out/e78/prefix.txt
"""
import os
import sys
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from scipy import signal as sps

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import phonon_core as pc  # noqa: E402

FS = 48000
SNRS = [-6, -3, 0, 3, 6, 9, 12, 16, 20, 25, 30, 40]
MODEMS = {"ultra": ["ultra-bpsk", "ultra-qpsk", "ultra-16qam"], "room": ["room-bpsk", "room-qpsk", "room-16qam"]}
PLACES = {"ultra": ["touching", "2-3 m", "3 rooms"], "room": ["1 m", "2-3 m", "3 rooms"]}
# the part of the prefix after the receiver's window start (cp - backoff), ms: PROTOCOL 6.3
PREFIX_MS = {"ultra": 12.0, "room": 42.0}


def room_ir(place):
    """The room band's response, 0.6-6.3 kHz, energy 1; 10 ms before the strongest arrival."""
    import soundfile as sf
    if place == "1 m":
        h, _ = sf.read(ROOT / "out/hwtest/run30/probe_100cm_ir.wav")
    else:
        n = 1 << 16
        d = ROOT / "out/hwtest/run31"
        name = {"2-3 m": "one_room_2-3_m", "3 rooms": "three_rooms"}[place]
        H = np.fft.rfft(np.load(d / f"ir_{name}_7_low_probe.npy").astype(float), n)
        T = np.fft.rfft(np.load(d / "ir_touching_7_low_probe.npy").astype(float), n)
        f = np.fft.rfftfreq(n, 1 / FS)
        band = (f > 600) & (f < 6300)
        G = np.where(band, H * np.conj(T) / (np.abs(T) ** 2 + 1e-3 * np.max(np.abs(T[band])) ** 2), 0)
        h = np.roll(np.fft.irfft(G, n), 4800)       # (room for what comes before the peak)
    h = np.asarray(h, float)
    i = int(np.argmax(np.abs(h)))
    return h[max(0, i - 480):i + int(0.3 * FS)]


def load_ir(fam, place):
    if fam == "ultra":
        import e77_room_ultra as e77
        h = e77.load_ir(place)
    else:
        h = room_ir(place)
    return h / np.sqrt(np.sum(h ** 2))


def case(args):
    modem, place, cut, snr, trials, *more = args
    variant, moving = more or (None, False)
    if variant:
        os.environ["PHONON_X_ultra"] = variant
    from phonon import app, channel
    fam = modem.split("-")[0]
    data = np.random.default_rng(78).integers(0, 256, 1000, dtype=np.uint8).tobytes()
    app.set_file(data, "e78.bin", modem)
    app.build(modem)
    x = np.frombuffer(b"".join(app.signal_pieces()), "<i2").astype(float) / 32768
    x = np.concatenate([np.zeros(int(0.7 * FS)), x, np.zeros(FS)])
    if moving:
        x = channel.moving_source(x, 0.05, 1.0, FS)
    h = load_ir(fam, place)
    if cut:
        h = h.copy()
        h[int(np.argmax(np.abs(h))) + int(PREFIX_MS[fam] / 1000 * FS):] = 0
    y0 = sps.fftconvolve(x, h)[:len(x)]
    on = np.abs(y0) > 0.01 * np.max(np.abs(y0))
    y0 /= 8 * np.sqrt(np.mean(y0[on] ** 2))
    ok = 0
    for t in range(trials):
        rng = np.random.default_rng([78, snr + 100, t])
        y = y0 + rng.normal(0, np.sqrt(8 / 64 / 10 ** (snr / 10)), len(y0))
        rx = pc.StreamReceiver(True, True, None)
        ev = []
        for i in range(0, len(y), 4800):
            rx.feed_bytes(np.ascontiguousarray(y[i:i + 4800], dtype="<f8").tobytes())
            ev += rx.take_events()
        rx.flush()
        ev += rx.take_events()
        ok += any(e[0] == "done" and e[1] is not None and e[1]["objects"].get(0) is not None for e in ev)
    return args, ok, len(x) / FS


def main():
    trials = int(sys.argv[1]) if len(sys.argv) > 1 else 4
    print("late energy (after the prefix), dB of the total:")
    for fam in MODEMS:
        for p in PLACES[fam]:
            h = load_ir(fam, p)
            i = int(np.argmax(np.abs(h)))
            cells = [10 * np.log10(np.sum(h[i + int(ms / 1000 * FS):] ** 2) + 1e-9) for ms in (12, 20, 30, 42, 60, 90)]
            print(f"  {fam:6s}{p:9s} after 12 / 20 / 30 / 42 / 60 / 90 ms: " + " ".join(f"{c:6.1f}" for c in cells))
    jobs = [(m, p, c, s, trials) for f in MODEMS for m in MODEMS[f] for p in PLACES[f] for c in (False, True) for s in SNRS]
    res, air = {}, {}
    with Pool() as pool:
        for a, ok, secs in pool.imap_unordered(case, jobs):
            res.setdefault(a[:3], {})[a[3]] = ok
            air[a[0]] = secs - 1.7
    print(f"\ndecoded of {trials} per SNR, and the threshold\n{'':46s}" + "".join(f"{s:4d}" for s in SNRS))
    for f in MODEMS:
        for m in MODEMS[f]:
            for p in PLACES[f]:
                for c in (False, True):
                    g = res[(m, p, c)]
                    thr = None
                    for s in reversed(SNRS):
                        if g[s] < trials:
                            break
                        thr = s
                    print(f"{m:12s}{air[m]:5.1f} s  {p:9s}{'late echo cut' if c else 'as measured':16s}"
                          + "".join(f"{g[s]:4d}" for s in SNRS) + f"   {'-' if thr is None else format(thr, '+d')}")


# cp, backoff, fft in samples: today's (16 / 4 / 40 ms), room's numbers (45 / 3 / 80), between
VARIANTS = {"16 + 40 ms": "768,192,1920", "32 + 40 ms": "1536,192,1920", "32 + 80 ms": "1536,192,3840",
            "45 + 80 ms": "2160,144,3840"}


def prefix(trials):
    snrs = [3, 6, 9, 12, 16, 20, 25, 30]
    jobs = [(m, p, False, s, trials, v, mv) for m in MODEMS["ultra"] for v in VARIANTS.values()
            for p, mv in (("2-3 m", False), ("3 rooms", False), ("2-3 m", True)) for s in snrs]
    res, air = {}, {}
    with Pool() as pool:
        for a, ok, secs in pool.imap_unordered(case, jobs):
            res[(a[0], a[5], a[1], a[6], a[3])] = ok
            air[(a[0], a[5])] = secs - 1.7
    print(f"decoded of {trials} per SNR {snrs}, then the threshold")
    for m in MODEMS["ultra"]:
        for name, v in VARIANTS.items():
            cells = []
            for p, mv in (("2-3 m", False), ("3 rooms", False), ("2-3 m", True)):
                g = [res[(m, v, p, mv, s)] for s in snrs]
                thr = None
                for s, ok in zip(reversed(snrs), reversed(g)):
                    if ok < trials:
                        break
                    thr = s
                cells.append(f"{p + (' moving' if mv else ''):13s}{''.join(map(str, g))} {'-' if thr is None else format(thr, '+d'):>4s}")
            print(f"{m:12s} {name:11s}{air[(m, v)]:5.1f} s | " + " | ".join(cells))


if __name__ == "__main__":
    if sys.argv[1:2] == ["prefix"]:
        prefix(int(sys.argv[2]) if len(sys.argv) > 2 else 3)
    else:
        main()
