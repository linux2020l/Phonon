"""E66: the M-FSK modems in the ultra band (ultra-fsk16 / -fsk64 / -fsk256, PROTOCOL 19.6)
against ultra-bpsk, with the phone still and moving.

A 10 B text (bench_ggwave's payload: random letters and digits, so every M-FSK mode sends
it as ONE short block, PROTOCOL 19.5) through the simulator's `ultrasonic` channel (16.5-21
kHz, weak echoes) with a 30 ppm clock; "moving" adds channel.moving_source(+-5 cm at 1 Hz:
0.31 m/s, Doppler up to +-17 Hz at 19 kHz; DESIGN T9's test). Transmitter and receiver are
the apps' (phonon.app: build, then the Receiver, which listens to both bands). Success = the
exact bytes. 20 trials a point; the noise of trial t at an SNR is the same for every system.

    & $py lab/experiments/e66_ultra_fsk.py run [--trials 20] [--out ../out/e66/run.csv]
    & $py lab/experiments/e66_ultra_fsk.py pilot     # a stronger pilot (2x, 3x) on a moving phone

"pilot" adds an extra copy of the 17.2 kHz pilot (PROTOCOL 14's phase and fades) to the
ultra-fsk64 / -fsk256 signals: does the pilot's level limit them on a moving phone?
"""
import argparse
import csv
import dataclasses
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from phonon import channel  # noqa: E402
import bench_ggwave as bg    # noqa: E402

FS = 48000
MOVE = (0.05, 1.0)
SYSTEMS = {  # SNR grid (dB, 3 kHz, average reference) per system
    "ultra-fsk16": range(-11, 0), "ultra-fsk64": range(-15, -4), "ultra-fsk256": range(-21, -6),
    "ultra-bpsk": range(-4, 17, 2), "ultra-bpsk@1cw": range(-4, 17, 2),
}
PILOT_AMP = 0.12 * 0.5   # PROTOCOL 14's pilot amplitude, times AMPLITUDE


def model(moving: bool) -> channel.ChannelModel:
    m = dataclasses.replace(channel.MODELS["ultrasonic"], clock_ppm=30)
    return dataclasses.replace(m, moving_source=MOVE) if moving else m


def pilot(n: int, amp: float) -> np.ndarray:
    p = amp * np.cos(2 * np.pi * 17200 * np.arange(n) / FS)
    r = min(960, n // 2)
    w = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / r)
    p[:r] *= w
    p[-r:] *= w[::-1]
    return p


def point(system: str, moving: bool, snr: float, trials: int, boost: float = 1.0) -> dict:
    x, airtime = bg.ours_transmit(system, bg.payload(bg.SHORT))
    if boost != 1.0:
        x = x + pilot(len(x), (boost - 1.0) * PILOT_AMP)
    x = np.concatenate([np.zeros(FS), x, np.zeros(FS)])
    ok = 0
    for t in range(trials):
        rng = np.random.default_rng([7, int(round(snr * 10)) + 1000, t, moving])
        y = channel.simulate(x, model(moving), FS, snr, rng)
        ok += bg.payload(bg.SHORT) in bg.ours_receive(y)
    return dict(system=system, moving=moving, boost=boost, snr=snr, ok=ok, trials=trials,
                airtime=round(airtime, 3))


def run(plan, out: Path) -> None:
    rows = []
    with ProcessPoolExecutor() as pool:
        for r in pool.map(point, *zip(*plan)):
            print(r, flush=True)
            rows.append(r)
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    print(f"-> {out}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("what", choices=["run", "pilot"])
    ap.add_argument("--trials", type=int, default=20)
    ap.add_argument("--out", type=Path)
    a = ap.parse_args()
    if a.what == "run":
        plan = [(s, mv, float(v), a.trials) for s, grid in SYSTEMS.items() for mv in (False, True) for v in grid]
        run(plan, a.out or Path("../out/e66/run.csv"))
    else:
        plan = [(s, True, float(v), a.trials, k) for s, grid in [("ultra-fsk64", range(-14, -5)),
                                                                 ("ultra-fsk256", range(-17, -5))]
                for k in (1.0, 2.0, 3.0) for v in grid]
        run(plan, a.out or Path("../out/e66/pilot.csv"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
