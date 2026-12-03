"""E32: the room-* and air-* modems (and the echo canceller) in ~100 simulated rooms.

Until now every room test used a handful of measured impulse responses (run5, run11, the
five E25 mornings). This draws N seeded shoebox rooms with pyroomacoustics (image source
method, MIT licence; a test-only dependency, never imported by the protocol library):

    floor 3-8 m x 3-8 m, height 2.4-3.2 m, RT60 0.2-1.0 s (Sabine, uniform walls),
    speaker -> microphone 0.3-3 m (log-uniform), both >= 0.5 m from every wall.

Every modem's transmission (a fixed random payload) goes through each room's impulse
response, AWGN at each SNR (average reference, 3 kHz) and a 30 ppm clock error, and is
received by the Rust core's StreamReceiver (what the apps run), first with the late-echo
canceller off (PHONON_NO_ECHO=1, segment.rs echo_cancel_on), then, only where codewords
were still lost, with it on (where none were lost the canceller never runs, so both are
equal). Per room it also records the response's shape: measured RT60, direct-to-reverberant
ratio, and the energy later than each OFDM profile's cyclic prefix (8 / 20 / 45 ms), the
part the receiver cannot absorb.

    python experiments/e32_rooms.py                     # 100 rooms x 6 modems x 2 SNRs -> out/e32/results*
    python experiments/e32_rooms.py --rooms 20 --snr 35 # quicker
    python experiments/e32_rooms.py --modems room-bpsk narrow-qpsk --name NAME --workers 8
    python experiments/e32_rooms.py --report --name NAME   # only the tables + plot, from NAME.json

Not modelled: the speaker's and microphone's own frequency response (only the room),
movement, non-uniform walls, furniture. Not normative.
"""
from __future__ import annotations

import argparse
import dataclasses
import json
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

ROOT = HERE.parent.parent
OUT = ROOT / "out" / "e32"
FS = 48000
MODEMS = ["room-bpsk", "room-qpsk", "room-16qam", "air-16qam", "air-64qam", "narrow-qpsk"]
PREFIX_MS = {"narrow": 8, "air": 20, "room": 45}   # each OFDM profile's cyclic prefix
PAYLOAD_BYTES = 2000
PPM = 30.0
CHUNK = FS // 4          # fed to the receiver in 0.25 s pieces, as the apps feed it
MAX_IR_S = 2.0           # impulse responses cut here (RT60 <= 1 s: -60 dB long before)
SECONDS_PER_AIRTIME_S = 0.12   # rough cost of channel + receiver per second of audio, one core


# ---------------------------------------------------------------- rooms

def make_room(seed: int) -> dict:
    """One seeded shoebox room: its geometry and impulse response (strongest path = 1)."""
    import pyroomacoustics as pra
    rng = np.random.default_rng(seed)
    dims = np.array([rng.uniform(3, 8), rng.uniform(3, 8), rng.uniform(2.4, 3.2)])
    rt60 = rng.uniform(0.2, 1.0)
    # log-uniform distance: as many rooms at 0.3-1 m as at 1-3 m
    dist = float(np.exp(rng.uniform(np.log(0.3), np.log(3.0))))
    margin = 0.5
    for _ in range(1000):   # a speaker spot, then a direction that keeps the mic inside
        src = rng.uniform(margin, dims - margin)
        v = rng.normal(size=3)
        v[2] *= 0.3          # mostly horizontal, as a phone and a laptop on furniture
        mic = src + dist * v / np.linalg.norm(v)
        if np.all(mic >= margin) and np.all(mic <= dims - margin):
            break
    else:
        raise RuntimeError(f"room {seed}: no place for {dist:.2f} m")
    e_abs, max_order = pra.inverse_sabine(rt60, dims)
    room = pra.ShoeBox(dims, fs=FS, materials=pra.Material(e_abs), max_order=max_order,
                       air_absorption=True)
    room.add_source(src)
    room.add_microphone(mic)
    room.compute_rir()
    h = np.asarray(room.rir[0][0], dtype=np.float64)[: int(MAX_IR_S * FS)]
    h /= np.max(np.abs(h))
    return dict(seed=seed, dims=dims.round(2).tolist(), rt60_set=round(rt60, 3),
                dist=round(dist, 3), max_order=int(max_order), h=h)


def ir_shape(h: np.ndarray) -> dict:
    """RT60 measured (Schroeder), direct-to-reverberant ratio (+-2.5 ms around the
    strongest path) and the energy later than each profile's prefix, in dB of the total."""
    import pyroomacoustics as pra
    p = int(np.argmax(np.abs(h)))
    e = h ** 2
    total = e.sum()
    w = int(0.0025 * FS)
    direct = e[max(0, p - w): p + w].sum()
    out = dict(rt60=round(float(pra.experimental.measure_rt60(h, fs=FS, decay_db=30)), 3),
               drr_db=round(float(10 * np.log10(direct / max(total - direct, 1e-30))), 2))
    for prof, ms in PREFIX_MS.items():
        late = e[p + int(ms * FS / 1000):].sum()
        out[f"late_{prof}_db"] = round(float(10 * np.log10(max(late, 1e-30) / total)), 2)
    return out


# ---------------------------------------------------------------- one case

_TX: dict = {}


def _tx(modem: str) -> tuple[np.ndarray, bytes]:
    if modem not in _TX:
        _TX[modem] = (np.load(OUT / "tx" / f"{modem}.npy", mmap_mode="r"),
                      (OUT / "tx" / "payload.bin").read_bytes())
    return _TX[modem]


def _receive(y: np.ndarray, payload: bytes, echo: bool) -> dict:
    """The core's stream receiver over y; complete = the payload came out byte-exact."""
    import phonon_core
    if echo:
        os.environ.pop("PHONON_NO_ECHO", None)
    else:
        os.environ["PHONON_NO_ECHO"] = "1"
    rx = phonon_core.StreamReceiver(True, False, None)
    done = []

    def take():
        done.extend(t for t in rx.take_events() if t[0] == "done")
    for i in range(0, len(y), CHUNK):
        rx.feed_bytes(np.ascontiguousarray(y[i: i + CHUNK], dtype="<f8").tobytes())
        take()
    rx.flush()
    take()
    results = [t[1] for t in done if t[1] is not None]
    if not results:
        return dict(complete=False, lost=None, total=None,
                    reason=next((t[2] for t in done if t[2]), "nothing found"))
    r = results[-1]
    return dict(complete=r["objects"].get(0) == payload, lost=int(r["codewords_failed"]),
                total=int(r["codewords_total"]), reason=None)


def run_case(room_seed: int, modem: str, snr: float) -> dict:
    from phonon import channel
    x, payload = _tx(modem)
    h = np.load(OUT / "irs" / f"{room_seed}.npy")   # computed once by _room_info
    model = dataclasses.replace(channel.MODELS["ideal"], impulse_response=h, clock_ppm=PPM)
    rng = np.random.default_rng([room_seed, MODEMS.index(modem), int(snr * 10)])
    y = channel.simulate(np.asarray(x), model, FS, snr_db=snr, rng=rng)
    off = _receive(y, payload, echo=False)
    # lost == 0: the canceller never runs, both equal; None (nothing received) or > 0: try it
    on = _receive(y, payload, echo=True) if off["lost"] != 0 else dict(off)
    return dict(room=room_seed, modem=modem, snr=snr, off=off, on=on)


# ---------------------------------------------------------------- main

def build_tx(n_bytes: int) -> dict:
    from phonon import pipeline, rust_core
    rust_core.enable()   # the core's transmitter (the apps'); falls back to the reference
    (OUT / "tx").mkdir(parents=True, exist_ok=True)
    payload = np.random.default_rng(32).integers(0, 256, n_bytes, dtype=np.uint8).tobytes()
    (OUT / "tx" / "payload.bin").write_bytes(payload)
    airtime = {}
    for m in MODEMS:
        x = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem=m))
        x = np.concatenate([x, np.zeros(FS // 2)])   # room tail + receiver flush
        np.save(OUT / "tx" / f"{m}.npy", x.astype(np.float64))
        airtime[m] = len(x) / FS
    return airtime


def report(res: dict) -> str:
    rows = res["cases"]
    rooms = {r["seed"]: r for r in res["rooms"]}
    snrs = sorted({c["snr"] for c in rows})
    lines = [f"E32: {len(rooms)} rooms, payload {res['payload_bytes']} B, {PPM:.0f} ppm, "
             f"SNR average in 3 kHz", "",
             "complete (of rooms)       echo off -> on      codewords lost off -> on"]
    for m in MODEMS:
        for s in snrs:
            cs = [c for c in rows if c["modem"] == m and c["snr"] == s]
            if not cs:
                continue
            n_off = sum(c["off"]["complete"] for c in cs)
            n_on = sum(c["on"]["complete"] for c in cs)
            l_off = sum(c["off"]["lost"] or 0 for c in cs)
            l_on = sum(c["on"]["lost"] or 0 for c in cs)
            miss = sum(c["on"]["lost"] is None for c in cs)
            lines.append(f"  {m:12s} {s:4.0f} dB   {n_off:3d} -> {n_on:3d} / {len(cs):3d}"
                         f"      {l_off:6d} -> {l_on:6d}" + (f"   ({miss} not found)" if miss else ""))
    # what separates the failures: the late energy beyond the modem's own prefix
    lines += ["", "failures (echo on) by late energy beyond the modem's prefix, highest SNR:"]
    s = snrs[-1]
    for m in MODEMS:
        key = f"late_{m.split('-')[0]}_db"
        ok = [rooms[c["room"]][key] for c in rows if c["modem"] == m and c["snr"] == s and c["on"]["complete"]]
        bad = [rooms[c["room"]][key] for c in rows if c["modem"] == m and c["snr"] == s and not c["on"]["complete"]]
        lines.append(f"  {m:12s} complete {len(ok):3d}: late {_span(ok)}   failed {len(bad):3d}: late {_span(bad)}")
    return "\n".join(lines)


def _span(v: list) -> str:
    return f"{min(v):6.1f} .. {max(v):6.1f} dB" if v else "       -        "


def plot(res: dict, path: Path) -> None:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    rooms = {r["seed"]: r for r in res["rooms"]}
    snrs = sorted({c["snr"] for c in res["cases"]})
    fig, axes = plt.subplots(len(snrs), len(MODEMS), figsize=(3.2 * len(MODEMS), 3.0 * len(snrs)),
                             sharex=True, sharey=True, squeeze=False)
    for i, s in enumerate(snrs):
        for j, m in enumerate(MODEMS):
            ax = axes[i][j]
            for c in res["cases"]:
                if c["modem"] != m or c["snr"] != s:
                    continue
                r = rooms[c["room"]]
                if c["off"]["complete"]:
                    st = dict(marker="o", color="tab:green")
                elif c["on"]["complete"]:   # saved by the echo canceller
                    st = dict(marker="s", color="tab:blue")
                else:
                    st = dict(marker="x", color="tab:red")
                ax.scatter(r["rt60"], r["dist"], s=18, **st)
            ax.set_yscale("log")
            ax.set_title(f"{m}, {s:.0f} dB", fontsize=9)
            if i == len(snrs) - 1:
                ax.set_xlabel("RT60 measured (s)")
            if j == 0:
                ax.set_ylabel("distance (m)")
            ax.grid(alpha=0.3)
    fig.suptitle("E32 rooms: o complete, square = only with the echo canceller, x failed", fontsize=10)
    fig.tight_layout()
    fig.savefig(path, dpi=110)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--rooms", type=int, default=100)
    ap.add_argument("--snr", type=float, nargs="+", default=[20.0, 35.0])
    ap.add_argument("--bytes", type=int, default=PAYLOAD_BYTES)
    ap.add_argument("--workers", type=int, default=os.cpu_count())
    ap.add_argument("--modems", nargs="+", default=MODEMS, choices=MODEMS)
    ap.add_argument("--name", default="results", help="file stem in out/e32/ (NAME.json, NAME_summary.txt, NAME_rooms.png)")
    ap.add_argument("--report", action="store_true", help="only the tables + plot from NAME.json")
    a = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    if a.report:
        res = json.loads((OUT / f"{a.name}.json").read_text())
    else:
        t0 = time.time()
        airtime = build_tx(a.bytes)
        seeds = list(range(1, a.rooms + 1))
        audio_s = len(seeds) * len(a.snr) * sum(airtime[m] for m in a.modems)
        est = audio_s * SECONDS_PER_AIRTIME_S / max(a.workers, 1)
        print(f"Plan: {len(seeds)} rooms x {len(a.modems)} modems x {len(a.snr)} SNRs = "
              f"{len(seeds) * len(a.modems) * len(a.snr)} receptions, {audio_s / 60:.0f} min of audio "
              f"({', '.join(f'{m} {airtime[m]:.1f} s' for m in a.modems)}); "
              f"expected ~{est / 60:.0f} min on {a.workers} workers (+ the echo-on reruns)", flush=True)
        (OUT / "irs").mkdir(exist_ok=True)
        # the rooms first, on at most 4 processes (each may need a few GB, see _room_info)
        with ProcessPoolExecutor(min(a.workers, 4)) as ex:
            rooms = list(ex.map(_room_info, seeds))
        print(f"  rooms ready ({time.time() - t0:.0f} s): RT60 measured "
              f"{min(r['rt60'] for r in rooms):.2f}-{max(r['rt60'] for r in rooms):.2f} s", flush=True)
        with ProcessPoolExecutor(a.workers) as ex:
            futs = [ex.submit(run_case, s, m, snr) for s in seeds for m in a.modems for snr in a.snr]
            cases = []
            for k, f in enumerate(as_completed(futs), 1):
                cases.append(f.result())
                if k % 50 == 0 or k == len(futs):
                    el = time.time() - t0
                    print(f"  {k}/{len(futs)} done, {el / 60:.1f} min, left ~"
                          f"{el / k * (len(futs) - k) / 60:.1f} min", flush=True)
        cases.sort(key=lambda c: (c["modem"], c["snr"], c["room"]))
        res = dict(payload_bytes=a.bytes, ppm=PPM, snrs=a.snr, airtime_s=airtime, rooms=rooms,
                   cases=cases, run_s=round(time.time() - t0, 1))
        (OUT / f"{a.name}.json").write_text(json.dumps(res, indent=1))
    text = report(res)
    print(text)
    (OUT / f"{a.name}_summary.txt").write_text(text + "\n")
    plot(res, OUT / f"{a.name}_rooms.png")
    print(f"-> {OUT / (a.name + '_summary.txt')}, {OUT / (a.name + '_rooms.png')}")
    return 0


def _room_info(seed: int) -> dict:
    """A room's geometry and shape; its impulse response saved for the receptions. Once
    per room: the image source method needs a lot of memory for an RT60 of 1 s (orders up
    to ~140), so the receptions must not recompute it (the first version did, and 16
    processes ran out of memory together)."""
    r = make_room(seed)
    h = r.pop("h")
    np.save(OUT / "irs" / f"{seed}.npy", h)
    return r | ir_shape(h)


if __name__ == "__main__":
    sys.exit(main())
