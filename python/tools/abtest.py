"""Live A/B tests: one variable at a time, the variants interleaved (A B A B ...) so a slow
change of the room or the phone's placement hits both alike. LEFT speaker only (two
speakers make an echo that breaks dense QAM, DESIGN E16).

    python tools/abtest.py list                       # the plans, their variants and length
    python tools/abtest.py make depth                 # -> ../out/abtest/depth/plan.wav + plan.json
    python tools/abtest.py play depth                 # play it (left speaker), a few minutes
    python tools/abtest.py check depth REC.wav        # the phone's recording of it: per variant
    python tools/abtest.py loop depth                 # play AND record with this PC's microphone

The phone listens in the app's Receive tab with "Save audio" on; its recording (one file
for the whole plan) is fetched with adb pull or Telegram. `check` matches it to the plan
and prints, per row of the plan, each variant: complete, codewords lost, first-pass
failures and the median block SNR.

Everything is sent and received by the Rust core as the apps do it (DECISIONS I4): the
pictures are set with the apps' calls (phonon/app.py), random payloads go through the
core's transmitter (measure.transmit_payload), each cut of a recording through the apps'
stream receiver (phonon/recordings.py); analog and neural pictures through one of the
apps' receivers, with their networks from apps/models.

Plans (PLANS):
  "depth" air-1024qam interleaving depth 48 / 24 / 96, twice (E20 had one run only).
  "lo64"  air-1024qam vs the uneven air-1024qam-lo64 (DECISIONS B13), 0 and -3 dB, twice.
  "all"   every modem the apps offer once, fsk4 to air-4096qam, the ultra modems, the
          analog line scan and the neural modems (the test card), the digital ones with
          ~8 s of data at their default settings: the per-modem check before the protocol
          is frozen. Results with the measured net speed; analog and neural: PSNR against
          the sender's preview.
  "fast"  real pictures (`make fast --photo PHOTO`): air-16qam ... 1024QAM and lo64 a
          FullHD photo, air-4096qam 4K, the line-scan analog 720p and the neural modem
          480p (its networks' limit); 3 rounds.
  "slow"  the other modems with the test card, 640x480 twice; the slowest (fsk4 ...
          ultra-qpsk) 320x240 once.
  "lift"  the phone lifted vs flat on the desk, 6 rounds with a pause to move it.
  "papr"  the PAPR targets through a radio (DECISIONS B7): narrow-16qam 8 vs 7 dB,
          narrow-qpsk and narrow-bpsk 4 vs 6 dB, at 0 / -6 / -12 dB, twice (~13 min).
  "dense" the densest modems + 1024QAM / air controls at 0 / -6 / -12 dB (~6 min).
(The old-transmitter plan "tx1024" needed the Python twin of the protocol and went with it,
DECISIONS I4; its answer is in HARDWARE_TESTS run 15: the phone's placement, not the
transmitter.)
`check` cuts the recording by the plan's own timing (found by correlating the sound
envelopes once), so a transmission whose preamble was lost, an ultrasonic one or an
analog one is still found and judged on its own.
--gain-db shifts the whole file (a quieter or a louder path than the phone's).
"""
from __future__ import annotations

import argparse
import base64
import json
from pathlib import Path

import numpy as np

from phonon import ROOT, app, audio_io, measure, pictures, recordings

SR = 48000
OUT = ROOT / "out" / "abtest"
GAP_S = 4.0            # silence between transmissions (the receiver resets in between)
SEED = 42

# One transmission of a plan: (row, variant, modem, settings). Settings: "bytes" (a random
# payload of that size), "depth" (interleaving depth, None = default), "gain_db",
# "picture" + "size" (a picture, whole, at most that size), "analog" / "neural" (a
# picture sent as analog values), "silence_s" (a pause), "papr_db" (the data blocks' PAPR
# target instead of the modem's default; headers unchanged).


def _depth_plan():
    plan = []
    for _ in range(2):
        for d in (48, 24, 96):
            plan.append(("air-1024qam", f"depth {d}", "air-1024qam", {"depth": d, "bytes": 30000}))
    return plan


def _lo64_plan():
    """air-1024qam vs air-1024qam-lo64 (E23, B13), A B A B at the normal level and 3 dB
    lower (nearer the threshold, where the softer low band should matter)."""
    plan = []
    for g in (0, 0, -3, -3):
        for name in ("air-1024qam", "air-1024qam-lo64"):
            plan.append((f"{g:+d} dB", name, name, {"bytes": 30000, "gain_db": g}))
    return plan


def _dense_plan():
    """The densest modems (and 1024QAM / air controls) at 0, -6 and -12 dB, the levels taken
    in turn: are they limited by the speaker's distortion (better when quieter) or by the
    noise (worse)? Run 29 lost narrow-1024qam / *-4096qam at the usual volume."""
    names = ("narrow-1024qam", "narrow-4096qam", "room-4096qam", "ultra-4096qam",
             "room-1024qam", "ultra-1024qam", "air-4096qam")
    plan = []
    for name in names:
        for g in (0, -6, -12):
            plan.append((name, f"{g:+d} dB", name, {"bytes": _data_bytes(name), "gain_db": g}))
    return plan


DATA_S = 8.0          # "all": seconds of data per modem (plus preamble, header, repair)
TEST_CARD = ROOT / "samples" / "test_card.png"


def _data_bytes(name: str) -> int:
    """A payload of about DATA_S seconds for this modem at its default settings."""
    import phonon_core
    info = measure.Config(modem=name).info(1000)
    t = phonon_core.protocol_tables()
    rate = t["ldpc_codes"][info["fec"]] / t["ldpc_n"] if info["fec"] in t["ldpc_codes"] else 223 / 255
    return max(200, int(info["bit_rate"] * rate * DATA_S / 8 / (1 + info["repair"])))


def _all_plan():
    plan = []
    for name in reversed(app.modems()):            # slowest first
        if app.is_neural(name):
            plan.append(("all", name, name, {"neural": True}))
        elif app.is_analog(name):
            plan.append(("all", name, name, {"analog": True}))
        else:
            plan.append(("all", name, name, {"bytes": _data_bytes(name)}))
    return plan


# "fast" / "slow": real pictures, each modem with a picture of its class (the author's
# choice, 2026-11-27). The photo is the author's own (`make --photo`), scaled once into
# out/abtest/pics_src/ (never into the repo); the slow modems send the test card.
PICS = OUT / "pics_src"
PIC_SIZES = {"4k": (3840, 2160), "fhd": (1920, 1080), "720p": (1280, 720)}
CARD_SMALL, CARD_FULL = (320, 240), (640, 480)
NEURAL = "air-jscc-h16-ml"     # the newer neural modem (V2, E27); its networks' limit is 480p
NEURAL_SIZE = (854, 480)
_FAST = ["air-16qam", "air-64qam", "air-256qam", "air-1024qam", "air-1024qam-lo64"]
_MEDIUM = ["air-qpsk", "air-bpsk", "room-16qam", "room-qpsk", "narrow-16qam",
           "ultra-16qam", "ultra-64qam", "ultra-256qam"]
_SLOW = ["fsk4", "narrow-bpsk", "ultra-bpsk", "room-bpsk", "narrow-qpsk", "ultra-qpsk"]


def _pic(name: str, size, label: str, run: int, path: Path | None = None) -> tuple:
    return (f"{name} {label}", f"run {run}", name,
            {"picture": str(path or PICS / f"{label}.png"), "size": size})


def _fast_plan():
    """The fast digital modems (FullHD photo; 4096QAM 4K), the line-scan analog (720p) and
    the neural modem (480p): 3 rounds (the line scan 2: it is 65 s)."""
    plan = []
    for run in (1, 2, 3):
        plan += [_pic(n, PIC_SIZES["fhd"], "fhd", run) for n in _FAST]
        plan.append(_pic("air-4096qam", PIC_SIZES["4k"], "4k", run))
        if run <= 2:
            plan.append(("air-analog 720p", f"run {run}", "air-analog",
                         {"analog": True, "picture": str(PICS / "720p.png"), "size": PIC_SIZES["720p"]}))
        plan.append((f"{NEURAL} 480p", f"run {run}", NEURAL,
                     {"neural": True, "picture": str(PICS / "720p.png"), "size": NEURAL_SIZE}))
    return plan


def _slow_plan():
    """The other modems with the test card: 640x480 twice; the slowest (up to ultra-qpsk)
    320x240 once."""
    plan = []
    for run in (1, 2):
        plan += [_pic(n, CARD_FULL, "card", run, TEST_CARD) for n in _MEDIUM]
    plan += [_pic(n, CARD_SMALL, "card320", 1, TEST_CARD) for n in _SLOW]
    return plan


LIFT_PAUSE_S = 15.0


def _lift_plan():
    """The phone's placement (2026-11-27): flat on the desk, its microphone hole lost
    15-20 dB at 5-12 kHz; lifted (a charging cable under its bottom edge, the hole
    aimed at the speaker) 4096QAM passed. 6 rounds, lifted / flat in turn, with
    LIFT_PAUSE_S of silence between rounds for the author to move the phone."""
    plan = []
    for rnd in range(6):
        place = "lifted" if rnd % 2 == 0 else "flat"
        if rnd:
            plan.append(("pause", f"move -> {place}", "silence", {"silence_s": LIFT_PAUSE_S}))
        for name in ("air-16qam", "air-256qam", "air-1024qam", "air-1024qam-lo64", "air-4096qam"):
            plan.append((name, place, name, {"bytes": 30000}))
    return plan


# "papr": (modem, today's target, the other one): TX-10's choices against their alternative.
PAPR_PAIRS = (("narrow-16qam", 8.0, 7.0), ("narrow-qpsk", 4.0, 6.0), ("narrow-bpsk", 4.0, 6.0))


def _papr_plan():
    """The PAPR targets through a radio (DECISIONS B7, HARDWARE_TESTS 4): each modem with
    TX-10's target and its alternative, A B at 0 / -6 / -12 dB (one level should land
    near the threshold), twice; ~8 s of data each, the same payload in both variants.
    The receiver's echo canceller re-modulates with the default target, so the other
    variant's echo estimate is slightly off: negligible through a radio (no room echo)."""
    plan = []
    for _ in range(2):
        for g in (0, -6, -12):
            for name, today, other in PAPR_PAIRS:
                n = _data_bytes(name)
                for t in (today, other):
                    plan.append((f"{name} {g:+d} dB", f"papr {t:g}", name,
                                 {"bytes": n, "gain_db": g, "papr_db": t}))
    return plan


PLANS = {"depth": _depth_plan, "all": _all_plan, "lo64": _lo64_plan,
         "fast": _fast_plan, "slow": _slow_plan, "lift": _lift_plan, "papr": _papr_plan,
         "dense": _dense_plan}


def make_pictures(photo: Path) -> None:
    """The author's photo scaled to 4K / FullHD / 720p (16:9 crop of the middle)."""
    from PIL import Image, ImageOps
    PICS.mkdir(parents=True, exist_ok=True)
    im = ImageOps.exif_transpose(Image.open(photo)).convert("RGB")
    w, h = im.size
    if w * 9 > h * 16:                         # wider than 16:9: cut the sides
        nw = h * 16 // 9
        im = im.crop(((w - nw) // 2, 0, (w - nw) // 2 + nw, h))
    else:                                      # taller: cut top and bottom
        nh = w * 9 // 16
        im = im.crop((0, (h - nh) // 2, w, (h - nh) // 2 + nh))
    for label, size in PIC_SIZES.items():
        im.resize(size, Image.Resampling.LANCZOS).save(PICS / f"{label}.png")
        print(f"  {label}: {size[0]}x{size[1]} -> {PICS / (label + '.png')}")


def _transmit(name: str, settings: dict, folder: Path):
    """The pieces of one transmission's sound (float, -1..1), made by the core; settings
    may gain "bytes" (the picture's size) on the way."""
    gain = 10 ** (settings.get("gain_db", 0.0) / 20)
    if "silence_s" in settings:                 # a pause in the plan (nothing sent)
        yield np.zeros(int(settings["silence_s"] * SR))
        return
    if "picture" in settings or settings.get("analog") or settings.get("neural"):
        img = pictures.open_upright(settings.get("picture", TEST_CARD))
        size = settings.get("size", NEURAL_SIZE if settings.get("neural") else (320, 240))
        info = app.set_picture(img, name, "whole", None, size)
        if info.get("preview"):                 # analog / neural: what the receiver is compared with
            (folder / f"{name}_preview.png").write_bytes(base64.b64decode(info["preview"]))
        else:
            settings["bytes"] = len(info["objects"][0])
        app.build(name)
        for pcm in app.signal_pieces(SR):
            yield np.frombuffer(pcm, "<i2") / 32767 * gain
        return
    payload = np.random.default_rng(SEED).bytes(settings["bytes"])
    yield measure.transmit_payload(payload, name, depth=settings.get("depth"),
                                   papr_db=settings.get("papr_db")) * gain


def make(plan_name: str) -> Path:
    """The plan's WAV (left speaker only), written piece by piece, and its timing."""
    folder = OUT / plan_name
    folder.mkdir(parents=True, exist_ok=True)
    gap = np.zeros(int(GAP_S * SR))
    items = []
    with audio_io.WavWriter(folder / "plan.wav", SR, speaker="left") as w:
        w.write(gap)
        for row, variant, name, settings in PLANS[plan_name]():
            start = w.frames
            for x in _transmit(name, settings, folder):
                if np.max(np.abs(x), initial=0) > 1.0:
                    raise SystemExit(f"{row} {variant}: louder than full scale (gain_db too high)")
                w.write(x)
            seconds = (w.frames - start) / SR
            items.append(dict(row=row, variant=variant, modem=name, at_s=round(start / SR, 3),
                              seconds=round(seconds, 3), bytes=settings.get("bytes")))
            print(f"{start / SR:6.1f} s  {row:20} {variant:16} ({seconds:.1f} s)")
            w.write(gap)
        total = w.seconds
    (folder / "plan.json").write_text(json.dumps(items, indent=1))
    print(f"total {total / 60:.1f} min -> {folder / 'plan.wav'} (left speaker only)")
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


def _envelope(x: np.ndarray, hop: int = 480) -> np.ndarray:
    """RMS per 10 ms (log), for finding where the plan starts in a recording."""
    n = len(x) // hop
    e = np.sqrt(np.mean(x[: n * hop].reshape(n, hop) ** 2, axis=1))
    return np.log10(e + 1e-6)


def _offset_s(plan: np.ndarray, rec: np.ndarray) -> float:
    """Seconds by which the plan is late in the recording (envelope cross-correlation;
    10 ms resolution, enough: every slice keeps a second of margin)."""
    a, b = _envelope(plan), _envelope(rec)
    a, b = a - a.mean(), b - b.mean()
    n = 1 << int(np.ceil(np.log2(len(a) + len(b))))
    c = np.fft.irfft(np.fft.rfft(b, n) * np.conj(np.fft.rfft(a, n)), n)
    lag = int(np.argmax(c[: len(b)]))          # the recording may start before the plan
    return lag * 0.01


def _psnr(png: bytes, preview_path: Path) -> float | None:
    from io import BytesIO
    from PIL import Image
    if not preview_path.exists():
        return None
    a = np.asarray(Image.open(BytesIO(png)).convert("RGB"), float)
    b = np.asarray(Image.open(preview_path).convert("RGB").resize(a.shape[1::-1]), float)
    mse = np.mean((a - b) ** 2)
    return float(10 * np.log10(255 ** 2 / max(mse, 1e-9)))


def _decode(piece: np.ndarray) -> dict:
    """One cut of the recording through the apps' stream receiver: its transmission (the
    first one that was read, if the cut holds more than one)."""
    t = recordings.transmissions(piece)
    return next((r for r in t if "error" not in r), t[0] if t else
                dict(ok=False, error="nothing found", first_fail=None, snr_med=None))


def _fmt(d: dict) -> str:
    first = "-" if d["first_fail"] is None else d["first_fail"]
    if "error" in d:
        return f"ERR {d['error'][:34]:34} 1st {first:<4}"
    snr = f"{d['snr_med']:5.1f}" if d["snr_med"] is not None else "    -"
    return (f"{'OK ' if d['ok'] else 'no '}{(d['modem'] or '')[:12]:12} lost {d['lost']:4}/"
            f"{d['total']:<4} 1st {first:<4} SNR {snr}")


def _picture_check(piece: np.ndarray, preview: Path) -> dict:
    """An analog or neural picture through one of the apps' receivers (with the neural
    networks): PSNR against the sender's preview, and the receiver's line."""
    import io
    buf = io.BytesIO()
    audio_io.write_wav(buf, piece, SR)
    app.load_nets("dec")
    r = dict(ok=False, error="nothing received", first_fail=None, snr_med=None)
    with app.Receiver() as rx:
        for kind, e in rx.wav_bytes(buf.getvalue(), end=True):
            if kind == "done":
                png = rx.parts()["objects"].get(0)
                psnr = _psnr(png, preview) if png else None
                note = (f"  PSNR {psnr:.1f} dB" if psnr is not None else "") + \
                    "  " + " / ".join(e.get("text", "").splitlines()[:1])
                r = dict(ok=bool(png), modem=None, total=0, lost=0, first_fail=None, snr_med=None,
                         note=note)
    return r


def check(plan_name: str, rec_path: Path) -> None:
    folder, items = _load_plan(plan_name)
    x, _ = audio_io.load_recording(rec_path)
    plan_x, _ = audio_io.load_recording(folder / "plan.wav")
    off = _offset_s(plan_x, x)
    del plan_x
    print(f"the plan starts {off:.2f} s into the recording ({len(x) / SR:.0f} s long)")
    rows = []
    for it in items:
        if it["modem"] == "silence":
            continue
        a = int((it["at_s"] + off - 1.0) * SR)
        b = int((it["at_s"] + off + it["seconds"] + 1.5) * SR)
        if a < 0 or b > len(x):
            print(f"  {it['row']:20} {it['variant']:16} not in the recording")
            continue
        piece = x[a:b]
        if app.is_analog(it["modem"]) or app.is_neural(it["modem"]):
            r = _picture_check(piece, folder / f"{it['modem']}_preview.png")
            line = ("OK " if r["ok"] else "no ") + r.get("note", r.get("error", ""))
        else:
            r = _decode(piece)
            line = _fmt(r)
            if r["ok"] and it.get("bytes"):
                line += f"  net {it['bytes'] * 8 / it['seconds'] / 1000:.1f} kbit/s"
            if r.get("modem", it["modem"]) != it["modem"]:
                line += f"  <== heard {r['modem']}"
        print(f"{it['at_s'] + off:6.1f} s  {it['row']:20} {it['variant']:16} {line}", flush=True)
        rows.append((it["row"], it["variant"], r))
    if len({rw for rw, _, _ in rows}) == len(rows) or plan_name == "all":
        return
    print("\nper row and variant: complete / codewords lost / first-pass failures / SNR")
    variants = list(dict.fromkeys(v for _, v, _ in rows))
    for row in dict.fromkeys(rw for rw, _, _ in rows):
        cells = []
        for v in variants:
            rs = [r for rw, vv, r in rows if rw == row and vv == v]
            if not rs:
                continue
            snr = [r["snr_med"] for r in rs if r.get("snr_med") is not None]
            lost = sum(r["lost"] if "lost" in r else (r["first_fail"] or 0) for r in rs)
            cells.append(f"{v}: {sum(r['ok'] for r in rs)}/{len(rs)} {lost:4} "
                         f"{sum(r['first_fail'] or 0 for r in rs):4} "
                         + (f"{np.mean(snr):5.1f}" if snr else "    -"))
        print(f"  {row:20} " + "  |  ".join(cells))


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("list")
    for c in ("make", "play", "loop"):
        a = sub.add_parser(c)
        a.add_argument("plan", choices=sorted(PLANS))
        if c == "make":
            a.add_argument("--photo", type=Path, default=None,
                           help="fast plan: a photo of yours, scaled to 4K / FullHD / 720p once")
        else:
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
        if args.photo:
            make_pictures(args.photo)
        if args.plan == "fast" and not (PICS / "720p.png").exists():
            raise SystemExit("the fast plan needs pictures: make fast --photo YOUR_PHOTO.jpg")
        make(args.plan)
    elif args.cmd == "play":
        play(args.plan, args.device, args.gain_db)
    elif args.cmd == "loop":
        loop(args.plan, args.device, args.gain_db)
    else:
        check(args.plan, args.rec)


if __name__ == "__main__":
    main()
