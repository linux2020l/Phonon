"""Live A/B tests: one variable at a time, the variants interleaved (A B A B ...) so a slow
change of the room or the phone's placement hits both alike. LEFT speaker only (two
speakers make an echo that breaks dense QAM, DESIGN E16).

    python abtest.py list                       # the plans, their variants and length
    python abtest.py make clip                  # -> ../out/abtest/clip/plan.wav + plan.json
    python abtest.py play clip                  # play it (left speaker), ~4-6 min
    python abtest.py check clip REC.wav         # the phone's recording of it: per variant
    python abtest.py loop clip                  # play AND record with this PC's microphone

The phone listens in the app's Receive tab with "Save audio" on; its recording (one file
for the whole plan) is fetched with adb pull or Telegram. `check` cuts it into the
transmissions (as live_regress.py), matches them to the plan in order and prints, per
row of the plan, each variant: complete, codewords lost, first-pass failures and the
median block SNR.

Plans (PLANS):
  "clip"  the PAPR targets of DECISIONS B7's proposal against today's. Far above the
          threshold both decode everything, and the block SNR is no judge either: a
          lower target puts more clipping noise on the carriers (a lower SNR ceiling,
          still far above what the modulation needs) and ~1 dB more power on them. So
          each pair is played at 4 levels around its expected threshold (rows); the
          better variant still decodes one level lower, or loses fewer codewords there.
  "depth" air-1024qam interleaving depth 48 / 24 / 96, twice (E20 had one run only).
--gain-db shifts the whole file (a quieter or a louder path than the phone's).
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from imgsound import audio_io, modem, modem_ofdm, pipeline  # noqa: E402

SR = 48000
OUT = Path(__file__).resolve().parent.parent / "out" / "abtest"
GAP_S = 4.0            # silence between transmissions (the receiver resets in between)
SEED = 42

# One transmission of a plan: (row, variant, modem, settings). Settings: "papr" (dB) for
# that modulation, "depth" (interleaving depth, None = default), "gain_db", "bytes".
_BYTES = {"air-qpsk": 4000, "air-16qam": 8000, "air-64qam": 12000, "air-256qam": 16000,
          "air-1024qam": 30000}


def _clip_plan():
    # Levels (dB below the normal output): the expected threshold from the morning's
    # live SNR at full level (~30 dB per carrier unclipped, more for a lower target)
    # and rx_status' needs, +-6 dB; the phone's placement moves it by a few dB.
    pairs = [("air-qpsk", 6.0, 4.0, (-20, -24, -28, -32)),
             ("air-16qam", 8.0, 6.0, (-11, -15, -19, -23)),
             ("air-64qam", 9.0, 7.0, (-2, -6, -10, -14)),
             ("air-256qam", 11.0, 9.0, (0, -3, -6, -9))]
    plan = []
    for name, now, new, levels in pairs:
        for g in levels:                          # loud to quiet, A B at each level
            row = f"{name} {g:+d} dB"
            plan.append((row, f"papr {now:g} (now)", name, {"papr": now, "gain_db": g}))
            plan.append((row, f"papr {new:g} (B7)", name, {"papr": new, "gain_db": g}))
    return plan


def _depth_plan():
    plan = []
    for _ in range(2):
        for d in (48, 24, 96):
            plan.append(("air-1024qam", f"depth {d}", "air-1024qam", {"depth": d}))
    return plan


PLANS = {"clip": _clip_plan, "depth": _depth_plan}


def _transmit(name: str, settings: dict) -> np.ndarray:
    return _transmit_at(name, settings) * 10 ** (settings.get("gain_db", 0.0) / 20)


def _transmit_at(name: str, settings: dict) -> np.ndarray:
    payload = np.random.default_rng(SEED).bytes(settings.get("bytes", _BYTES[name]))
    params = pipeline.ProtocolParams(modem=name, interleave_depth=settings.get("depth"))
    if "papr" not in settings:
        return pipeline.transmit(payload, params=params)
    # The PAPR target is transmitter policy (PROTOCOL 6.3): change the default for this
    # modulation, build the modem again (get_modem caches it), and put everything back.
    mod = modem.split_band(name)[0].split("-", 1)[1]
    old = modem_ofdm.DEFAULT_PAPR_DB[mod]
    modem_ofdm.DEFAULT_PAPR_DB[mod] = settings["papr"]
    modem._get_modem.cache_clear()
    try:
        return pipeline.transmit(payload, params=params)
    finally:
        modem_ofdm.DEFAULT_PAPR_DB[mod] = old
        modem._get_modem.cache_clear()


def make(plan_name: str) -> Path:
    folder = OUT / plan_name
    folder.mkdir(parents=True, exist_ok=True)
    gap = np.zeros(int(GAP_S * SR))
    parts, items, t = [gap], [], GAP_S
    for row, variant, name, settings in PLANS[plan_name]():
        x = _transmit(name, settings)
        assert np.max(np.abs(x)) <= 1.0
        items.append(dict(row=row, variant=variant, modem=name, at_s=round(t, 1),
                          seconds=round(len(x) / SR, 1)))
        print(f"{t:6.1f} s  {row:20} {variant:16} ({len(x) / SR:.1f} s)")
        parts += [x, gap]
        t += len(x) / SR + GAP_S
    full = np.concatenate(parts)
    audio_io.write_wav(folder / "plan.wav", full, SR, speaker="left")
    (folder / "plan.json").write_text(json.dumps(items, indent=1))
    print(f"total {len(full) / SR / 60:.1f} min -> {folder / 'plan.wav'} (left speaker only)")
    return folder


def _load_plan(plan_name: str):
    folder = OUT / plan_name
    if not (folder / "plan.json").exists():
        make(plan_name)
    return folder, json.loads((folder / "plan.json").read_text())


def _stereo(plan_name: str, gain_db: float):
    folder, items = _load_plan(plan_name)
    x, _ = audio_io.load_recording(folder / "plan.wav")       # mono: the left channel
    x = x * 10 ** (gain_db / 20)
    if np.max(np.abs(x)) > 1.0:
        raise SystemExit(f"--gain-db {gain_db:+g} would clip the loudest transmission")
    return folder, np.stack([x, np.zeros_like(x)], axis=1).astype(np.float32)   # LEFT only


def play(plan_name: str, device=None, gain_db: float = 0.0) -> None:
    import sounddevice as sd
    _, stereo = _stereo(plan_name, gain_db)
    print(f"playing {len(stereo) / SR / 60:.1f} min, left speaker, {gain_db:+g} dB ...", flush=True)
    sd.play(stereo, SR, device=device)
    sd.wait()
    print("played")


def loop(plan_name: str, device=None, gain_db: float = 0.0) -> None:
    """Play on this PC and record its own microphone at the same time (a laptop's
    speaker -> its microphone: a real acoustic path, but ONE clock for both: no clock
    error, and a short path partly through the case)."""
    import sounddevice as sd
    folder, stereo = _stereo(plan_name, gain_db)
    print(f"playing + recording {len(stereo) / SR / 60:.1f} min, {gain_db:+g} dB ...", flush=True)
    rec = sd.playrec(stereo, SR, channels=1, device=device)
    sd.wait()
    path = folder / f"loop_rec{gain_db:+g}dB.wav"
    audio_io.write_wav(path, rec[:, 0].astype(np.float64), SR)
    print(f"recorded -> {path}, peak {20 * np.log10(np.max(np.abs(rec)) + 1e-12):.1f} dBFS")
    check(plan_name, path)


def check(plan_name: str, rec_path: Path) -> None:
    import live_regress as lr
    folder, items = _load_plan(plan_name)
    x, _ = audio_io.load_recording(rec_path)
    starts = lr._starts(x)
    print(f"{len(starts)} transmissions found, {len(items)} in the plan")
    if len(starts) != len(items):
        print("  (not the same: matched by order, check the modem column; a transmission\n"
              "   whose first preamble or header was lost is missing and shifts the rest)")
    lead = int(lr.LEAD_S * SR)
    rows = []
    for i, s in enumerate(starts[: len(items)]):
        end = starts[i + 1] - lead if i + 1 < len(starts) else len(x)
        r = lr._decode(x[max(0, s - lead):end])
        it = items[i]
        mismatch = "" if r.get("modem", it["modem"]) == it["modem"] else f"  <== heard {r['modem']}"
        print(f"{s / SR:6.1f} s  {it['row']:20} {it['variant']:16} {lr._fmt(r)}{mismatch}",
              flush=True)
        rows.append((it["row"], it["variant"], r))
    print("\nper row and variant: complete / codewords lost / first-pass failures / SNR")
    variants = list(dict.fromkeys(v for _, v, _ in rows))
    for row in dict.fromkeys(rw for rw, _, _ in rows):
        cells = []
        for v in variants:
            rs = [r for rw, vv, r in rows if rw == row and vv == v]
            if not rs:
                continue
            snr = [r["snr_med"] for r in rs if r.get("snr_med") is not None]
            lost = sum(r["lost"] if "lost" in r else r["first_fail"] for r in rs)
            cells.append(f"{v}: {sum(r['ok'] for r in rs)}/{len(rs)} {lost:4} "
                         f"{sum(r['first_fail'] for r in rs):4} "
                         + (f"{np.mean(snr):5.1f}" if snr else "    -"))
        print(f"  {row:20} " + "  |  ".join(cells))


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("list")
    for c in ("make", "play", "loop"):
        a = sub.add_parser(c)
        a.add_argument("plan", choices=sorted(PLANS))
        if c != "make":
            a.add_argument("--device", default=None, help="sounddevice id or name")
            a.add_argument("--gain-db", type=float, default=0.0,
                           help="shift the whole file (<= 0 for the louder plans)")
    a = sub.add_parser("check")
    a.add_argument("plan", choices=sorted(PLANS))
    a.add_argument("rec", type=Path)
    args = ap.parse_args()
    if getattr(args, "device", None) is not None and args.device.isdigit():
        args.device = int(args.device)
    if args.cmd == "list":
        for k, f in PLANS.items():
            items = f()
            print(f"{k}: {len(items)} transmissions; variants "
                  + ", ".join(dict.fromkeys(v for _, v, _, _ in items)))
    elif args.cmd == "make":
        make(args.plan)
    elif args.cmd == "play":
        play(args.plan, args.device, args.gain_db)
    elif args.cmd == "loop":
        loop(args.plan, args.device, args.gain_db)
    else:
        check(args.plan, args.rec)


if __name__ == "__main__":
    main()
