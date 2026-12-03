"""E33: the narrow modems over a modelled FM radio link (RF noise, VOX, squelch tail).

Until now "fm" was an audio-domain model: emphasis, limiter, band-pass and WHITE audio
noise. A real FM receiver below its threshold (~10 dB CNR) does something else: the
discriminator clicks (impulses), and a VOX-keyed transmitter loses the start of the sound.
channel.radio_link models both (fm_rf: 2.5 kHz deviation, 11 kHz IF; fm_rf_wide: 5 kHz,
16 kHz). Received by the Rust core's StreamReceiver (what the apps run).

Part A, "cnr": for each modem with and without --fm-comp, on both links, the CNR at which
the transmission comes through complete. Each case also measures the AUDIO SNR the
link produced (the same audio without RF noise as the reference, noise in 300-2800 Hz,
quoted in 3 kHz), to tie the CNR to the SNR numbers of the earlier sweeps.

Part B, "vox": VOX attack 50-300 ms (hang 0.5 s, squelch tail 0.15 s), lead-in tone 0-0.5 s
(ProtocolParams.lead_in_s, PROTOCOL 3.1), at a high CNR: how much lead-in the VOX needs.
It also lists each transmission's longest pause, which would unkey a VOX with a shorter hang.

    python experiments/e33_radio.py                    # both parts -> out/e33/
    python experiments/e33_radio.py --part cnr --seeds 2
    python experiments/e33_radio.py --report           # tables + plot from out/e33/results.json

All cases: payload 1000 random bytes, 30 ppm clock error. Not normative.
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
OUT = ROOT / "out" / "e33"
FS = 48000
MODEMS = ["fsk4", "narrow-bpsk", "narrow-qpsk", "narrow-16qam"]
LINKS = ["fm_rf", "fm_rf_wide"]
CNRS = [float(c) for c in range(0, 23)]          # dB in the IF bandwidth
ATTACKS_MS = [50, 100, 200, 300]
LEAD_INS_S = [0.0, 0.1, 0.2, 0.3, 0.5]
VOX_HANG_S = 0.5
VOX_CNR = 30.0
PAYLOAD_BYTES = 1000
PPM = 30.0
CHUNK = FS // 4                    # fed to the receiver in 0.25 s pieces, as the apps feed it
SECONDS_PER_AIRTIME_S = 0.04       # rough cost of channel + receiver per second of audio, one core


# ---------------------------------------------------------------- transmissions

def tx_name(modem: str, comp: bool, lead_in_s: float) -> str:
    return f"{modem}{'_comp' if comp else ''}_lead{int(round(lead_in_s * 1000))}"


def build_tx(variants: list[tuple[str, bool, float]]) -> dict:
    """Every (modem, fm-comp, lead-in) transmission once, by the core's transmitter."""
    from phonon import pipeline, rust_core
    rust_core.enable()
    (OUT / "tx").mkdir(parents=True, exist_ok=True)
    payload = np.random.default_rng(33).integers(0, 256, PAYLOAD_BYTES, dtype=np.uint8).tobytes()
    (OUT / "tx" / "payload.bin").write_bytes(payload)
    airtime = {}
    for modem, comp, lead in variants:
        p = pipeline.ProtocolParams(modem=modem, fm_emphasis_comp=comp, lead_in_s=lead)
        x = pipeline.transmit(payload, params=p)
        x = np.concatenate([x, np.zeros(FS // 2)])     # squelch tail + receiver flush
        name = tx_name(modem, comp, lead)
        np.save(OUT / "tx" / f"{name}.npy", x.astype(np.float64))
        airtime[name] = len(x) / FS
    return airtime


_TX: dict = {}


def _tx(name: str) -> tuple[np.ndarray, bytes]:
    if name not in _TX:
        _TX[name] = (np.load(OUT / "tx" / f"{name}.npy"), (OUT / "tx" / "payload.bin").read_bytes())
    return _TX[name]


def longest_pause_s(x: np.ndarray) -> float:
    """The longest run below the VOX threshold between the first and the last sound."""
    from phonon import channel
    loud = np.flatnonzero(np.abs(x) > channel.VOX_THRESHOLD)
    if len(loud) < 2:
        return 0.0
    return float(np.max(np.diff(loud)) - 1) / FS


# ---------------------------------------------------------------- one case

def _receive(y: np.ndarray, payload: bytes) -> dict:
    """The core's stream receiver over y; complete = the payload came out byte-exact."""
    import phonon_core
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


def audio_snr_db(y: np.ndarray, clean: np.ndarray) -> float:
    """SNR of the link's audio output in 3 kHz: the same audio without RF noise is the
    signal, the difference (already in the radio's 300-2800 Hz band) the noise."""
    from phonon import channel
    noise = np.mean((y - clean) ** 2) * 3000.0 / 2500.0
    return float(10 * np.log10(channel.active_power(clean) / max(noise, 1e-30)))


def run_cnr(name: str, link: str, cnr: float, seed: int) -> dict:
    from phonon import channel
    x, payload = _tx(name)
    model = dataclasses.replace(channel.MODELS[link], clock_ppm=PPM)
    clean = channel.simulate(x, model, FS, rng=np.random.default_rng(0))
    rng = np.random.default_rng([seed, int(cnr * 10), LINKS.index(link), sum(map(ord, name))])
    y = channel.simulate(x, model, FS, rng=rng, cnr_db=cnr)
    return dict(part="cnr", tx=name, link=link, cnr=cnr, seed=seed,
                audio_snr=round(audio_snr_db(y, clean), 2), **_receive(y, payload))


def run_vox(name: str, attack_ms: int, seed: int) -> dict:
    from phonon import channel
    x, payload = _tx(name)
    model = dataclasses.replace(channel.MODELS["fm_rf"], clock_ppm=PPM,
                                vox=(attack_ms / 1000, VOX_HANG_S))
    rng = np.random.default_rng([seed, attack_ms, sum(map(ord, name))])
    y = channel.simulate(x, model, FS, rng=rng, cnr_db=VOX_CNR)
    return dict(part="vox", tx=name, attack_ms=attack_ms, seed=seed, **_receive(y, payload))


# ---------------------------------------------------------------- report

def _split(name: str) -> tuple[str, bool, float]:
    base, lead = name.rsplit("_lead", 1)
    comp = base.endswith("_comp")
    return base.removesuffix("_comp"), comp, int(lead) / 1000


def report(res: dict) -> str:
    lines = [f"E33: payload {res['payload_bytes']} B, {PPM:.0f} ppm, core StreamReceiver", ""]
    cnr = [c for c in res["cases"] if c["part"] == "cnr"]
    if cnr:
        seeds = sorted({c["seed"] for c in cnr})
        lines += [f"Part A: complete of {len(seeds)} seeds per CNR (dB in the IF bandwidth); "
                  "threshold = lowest CNR from which all are complete;",
                  "audio SNR at that CNR (3 kHz, average)", ""]
        cnrs = sorted({c["cnr"] for c in cnr})
        for link in LINKS:
            lines.append(f"{link}:   CNR " + " ".join(f"{v:3.0f}" for v in cnrs)
                         + "   threshold   audio SNR")
            for m in MODEMS:
                for comp in (False, True):
                    name = tx_name(m, comp, 0.0)
                    row = {v: [c["complete"] for c in cnr if c["tx"] == name and c["link"] == link
                               and c["cnr"] == v] for v in cnrs}
                    if not any(row.values()):
                        continue
                    th = next((v for v in cnrs if all(all(row[w]) and row[w] for w in cnrs if w >= v)), None)
                    snr = [c["audio_snr"] for c in cnr if c["tx"] == name and c["link"] == link
                           and c["cnr"] == th]
                    cells = " ".join(f"{sum(row[v]):3d}" for v in cnrs)
                    lines.append(f"  {m + (' comp' if comp else ''):17s} {cells}   "
                                 + (f"{th:5.0f} dB   {np.mean(snr):5.1f} dB" if th is not None else "  none"))
            lines.append("")
    vox = [c for c in res["cases"] if c["part"] == "vox"]
    if vox:
        seeds = sorted({c["seed"] for c in vox})
        attacks = sorted({c["attack_ms"] for c in vox})
        lines += [f"Part B: VOX (hang {VOX_HANG_S} s, squelch tail 0.15 s), fm_rf at CNR {VOX_CNR:.0f} dB; "
                  f"complete of {len(seeds)} seeds", "",
                  "  modem          lead-in   attack " + " ".join(f"{a:4d}" for a in attacks) + " ms"]
        for m in MODEMS:
            for lead in LEAD_INS_S:
                name = tx_name(m, False, lead)
                cells = [sum(c["complete"] for c in vox if c["tx"] == name and c["attack_ms"] == a)
                         for a in attacks]
                lines.append(f"  {m:14s} {lead:5.1f} s          " + " ".join(f"{v:4d}" for v in cells))
        lines += ["", "Longest pause inside each transmission (a VOX with a shorter hang unkeys there):"]
        for name, p in sorted(res.get("pauses_s", {}).items()):
            lines.append(f"  {name:28s} {p * 1000:6.0f} ms")
    return "\n".join(lines)


def plot(res: dict, path: Path) -> None:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    cnr = [c for c in res["cases"] if c["part"] == "cnr"]
    if not cnr:
        return
    cnrs = sorted({c["cnr"] for c in cnr})
    fig, axes = plt.subplots(1, len(LINKS), figsize=(6.0 * len(LINKS), 4.2), sharey=True)
    for ax, link in zip(axes, LINKS):
        for k, m in enumerate(MODEMS):
            for comp in (False, True):
                name = tx_name(m, comp, 0.0)
                frac = [np.mean([c["complete"] for c in cnr if c["tx"] == name and c["link"] == link
                                 and c["cnr"] == v] or [np.nan]) for v in cnrs]
                ax.plot(cnrs, frac, marker="o", ms=3, color=f"C{k}", ls="--" if comp else "-",
                        label=m + (" + fm-comp" if comp else ""))
        ax.set_title(f"{link} ({res['links'][link]})", fontsize=9)
        ax.set_xlabel("CNR in the IF bandwidth (dB)")
        ax.grid(alpha=0.3)
    axes[0].set_ylabel("complete (fraction of seeds)")
    axes[-1].legend(fontsize=7, loc="lower right")
    fig.suptitle("E33: narrow modems over a modelled FM link (30 ppm, core receiver)", fontsize=10)
    fig.tight_layout()
    fig.savefig(path, dpi=110)


# ---------------------------------------------------------------- main

def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--part", choices=["cnr", "vox", "both"], default="both")
    ap.add_argument("--seeds", type=int, default=5, help="seeds per CNR point (part B: 2)")
    ap.add_argument("--workers", type=int, default=os.cpu_count())
    ap.add_argument("--name", default="results", help="file stem in out/e33/")
    ap.add_argument("--report", action="store_true", help="only the tables + plot from NAME.json")
    a = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    if a.report:
        res = json.loads((OUT / f"{a.name}.json").read_text())
    else:
        from phonon import channel
        t0 = time.time()
        variants = [(m, comp, 0.0) for m in MODEMS for comp in (False, True)]
        variants += [(m, False, lead) for m in MODEMS for lead in LEAD_INS_S if lead]
        airtime = build_tx(variants)
        jobs = []
        if a.part in ("cnr", "both"):
            jobs += [(run_cnr, (tx_name(m, comp, 0.0), link, v, s), airtime[tx_name(m, comp, 0.0)])
                     for m in MODEMS for comp in (False, True) for link in LINKS
                     for v in CNRS for s in range(a.seeds)]
        if a.part in ("vox", "both"):
            jobs += [(run_vox, (tx_name(m, False, lead), att, s), airtime[tx_name(m, False, lead)])
                     for m in MODEMS for lead in LEAD_INS_S for att in ATTACKS_MS for s in range(2)]
        audio_s = sum(j[2] for j in jobs)
        est = audio_s * SECONDS_PER_AIRTIME_S / max(a.workers, 1)
        print(f"Plan: {len(jobs)} receptions, {audio_s / 60:.0f} min of audio "
              f"({', '.join(f'{m} {airtime[tx_name(m, False, 0.0)]:.1f} s' for m in MODEMS)}); "
              f"expected ~{est / 60:.1f} min on {a.workers} workers", flush=True)
        cases = []
        with ProcessPoolExecutor(a.workers) as ex:
            futs = [ex.submit(fn, *args) for fn, args, _ in jobs]
            for k, f in enumerate(as_completed(futs), 1):
                cases.append(f.result())
                if k % 100 == 0 or k == len(futs):
                    el = time.time() - t0
                    print(f"  {k}/{len(futs)} done, {el / 60:.1f} min, left ~"
                          f"{el / k * (len(futs) - k) / 60:.1f} min", flush=True)
        pauses = {tx_name(m, comp, lead): round(longest_pause_s(_tx(tx_name(m, comp, lead))[0]), 4)
                  for m, comp, lead in variants}
        res = dict(payload_bytes=PAYLOAD_BYTES, ppm=PPM, airtime_s=airtime, pauses_s=pauses,
                   links={k: channel.MODELS[k].description for k in LINKS},
                   cases=sorted(cases, key=lambda c: json.dumps(c, sort_keys=True)),
                   run_s=round(time.time() - t0, 1))
        (OUT / f"{a.name}.json").write_text(json.dumps(res, indent=1))
    text = report(res)
    print(text)
    (OUT / f"{a.name}_summary.txt").write_text(text + "\n")
    plot(res, OUT / f"{a.name}_cnr.png")
    print(f"-> {OUT / (a.name + '_summary.txt')}, {OUT / (a.name + '_cnr.png')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
