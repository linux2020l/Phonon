"""E77: is a room-ultra M-FSK worth it? The room block (E74: hopping over 4 tone groups + a
RAKE) moved into the ultra band, against ultra-fsk16 / -fsk64 / -fsk256, the core end to end.

The core has no room-ultra transmitter, but its ultra listener already searches the room
block (the same detectors as the audible one's): so room-fsk64 / room-fsk256's own audio is
shifted up 17 kHz here, as ultra-fsk* is made (PROTOCOL 13, 19.6), and the unchanged
receiver decodes it. "u-room64" = room-fsk64 shifted, and so on.

Channel: run 31's impulse responses of the ultra band (6_ultra_sweeps: laptop speaker ->
phone, devices included) touching / one room 2-3 m / three rooms; white noise at an SNR in
3 kHz (average power of the signal heard); "moving" = channel.moving_source +-5 cm at 1 Hz
(E66). A 100-character text = one long / room block. Threshold = the lowest SNR of the grid
from which every trial decodes.

    & $py lab/experiments/e77_room_ultra.py [TRIALS] > ../out/e77/run.txt
"""
import sys
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from scipy import signal as sps

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
import phonon_core as pc  # noqa: E402

FS = 48000
PLACES = {"touching": "touching", "2-3 m": "one_room_2-3_m", "3 rooms": "three_rooms"}
MODEMS = {"ultra-fsk16": 200.7, "ultra-fsk64": 73.4, "u-room64": 50.2, "ultra-fsk256": 23.9, "u-room256": 18.3}
SNRS = [-18, -15, -12, -9, -6, -3, 0, 6, 12, 20, 30]


def transmit(modem):
    from phonon import app
    text = "E77 room test: " + "".join(chr(65 + i % 26) for i in range(85))
    real = {"u-room64": "room-fsk64", "u-room256": "room-fsk256"}.get(modem, modem)
    app.set_file(text.encode(), "message.txt", real, text=True)
    app.build(real)
    x = np.frombuffer(b"".join(app.signal_pieces()), "<i2").astype(float) / 32768
    if real != modem:
        n = len(x)
        a = sps.hilbert(np.pad(x, (0, -n % 4800)))[:n]    # (a length the FFT likes)
        x = np.real(a * np.exp(2j * np.pi * 17000 * np.arange(n) / FS))
    return x


def load_ir(place):
    h = np.load(ROOT / "out/hwtest/run31" / f"ir_{PLACES[place]}_6_ultra_sweeps.npy").astype(float)
    i = int(np.argmax(np.abs(h)))
    h = h[max(0, i - 480):i + int(0.3 * FS)]            # 10 ms before the peak (three rooms: the
    return h / np.sqrt(np.sum(h ** 2))                  # strongest arrival is not the first)


def case(args):
    """One modem, place, motion and SNR: how many trials decode."""
    modem, place, moving, snr, trials = args
    from phonon import channel
    x = np.concatenate([np.zeros(int(0.7 * FS)), transmit(modem), np.zeros(int(1.5 * FS))])
    if moving:
        x = channel.moving_source(x, 0.05, 1.0, FS)
    y0 = sps.fftconvolve(x, load_ir(place))[:len(x)]
    on = np.abs(y0) > 0.01 * np.max(np.abs(y0))
    y0 /= 4 * np.sqrt(np.mean(y0[on] ** 2))
    ok = 0
    for t in range(trials):
        rng = np.random.default_rng([77, snr + 100, t])
        y = y0 + rng.normal(0, np.sqrt(8 / 16 / 10 ** (snr / 10)), len(y0))
        rx = pc.StreamReceiver(True, True, None)
        ev = []
        for i in range(0, len(y), 4800):
            rx.feed_bytes(np.ascontiguousarray(y[i:i + 4800], dtype="<f8").tobytes())
            ev += rx.take_events()
        rx.flush()
        ev += rx.take_events()
        ok += any(e[0] == "done" and e[1] is not None and e[1]["objects"].get(0) is not None for e in ev)
    return args, ok


def main():
    trials = int(sys.argv[1]) if len(sys.argv) > 1 else 4
    # (the slowest modems first; none can decode under its white-noise threshold, E60 / E74)
    low = {"ultra-fsk16": -9, "ultra-fsk64": -12, "u-room64": -15, "ultra-fsk256": -18, "u-room256": -18}
    jobs = [(m, p, mv, s, trials) for m in reversed(MODEMS) for p in PLACES for mv in (False, True)
            for s in SNRS if s >= low[m]]
    res = {}
    with Pool() as pool:
        for a, ok in pool.imap_unordered(case, jobs):
            res.setdefault(a[:3], {})[a[3]] = ok
    cols = [(p, mv) for p in PLACES for mv in (False, True)]
    print(f"threshold dB, SNR in 3 kHz (all {trials} trials decoded from it up; '-' = not even at +30)")
    print(f"{'modem':13s} net b/s | " + " | ".join(f"{p + (' moving' if mv else ''):>15s}" for p, mv in cols))
    for m, r in MODEMS.items():
        cells = []
        for c in cols:
            thr = None
            for s, ok in sorted(res[(m, *c)].items(), reverse=True):
                if ok < trials:
                    break
                thr = s
            cells.append(f"{'-' if thr is None else format(thr, '+d'):>15s}")
        print(f"{m:13s} {r:7.1f} | " + " | ".join(cells))
    print("\ndecoded per SNR (blank: not run)\n" + " " * 30 + "".join(f"{s:4d}" for s in SNRS))
    for (m, p, mv), g in sorted(res.items()):
        print(f"{m:13s}{p:9s}{'moving' if mv else 'still':8s}" + "".join(f"{g.get(s, ''):>4}" for s in SNRS))


if __name__ == "__main__":
    main()
