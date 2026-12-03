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
  "lo64"  air-1024qam vs the uneven air-1024qam-lo64 (DECISIONS B13), 0 and -3 dB, twice.
  "all"   every modem once, fsk4 to air-4096qam, the ultra modems and the analog line
          scan (the test card), each with ~8 s of data at its default settings: the
          per-modem check before the protocol is frozen. Results with the measured net
          speed; analog: PSNR against the sender's preview.
  "fast"  real pictures (`make fast --photo PHOTO`): air-16qam ... 1024QAM and lo64 a
          FullHD photo, air-4096qam 4K, the line-scan analog and the DeepJSCC analog
          (E27, experiments/e27_deepjscc/live.py, needs the ML venv) 720p; 3 rounds.
  "slow"  the other modems with the test card, 640x480 twice; the slowest (fsk4 ...
          ultra-qpsk) 320x240 once.
  "tx1024" air-1024qam's transmitter of 11-26 (TX-1) vs today's with and without the
          7 kHz pilot, 8 rounds (0 / -3 dB); each decoded by its own receiver(s).
`check` cuts the recording by the plan's own timing (found by correlating the sound
envelopes once), so a transmission whose preamble was lost, an ultrasonic one or an
analog one is still found and judged on its own.
--gain-db shifts the whole file (a quieter or a louder path than the phone's).
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from phonon import audio_io, modem, modem_ofdm, pipeline  # noqa: E402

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


def _lo64_plan():
    """air-1024qam vs air-1024qam-lo64 (E23, B13), A B A B at the normal level and 3 dB
    lower (nearer the threshold, where the softer low band should matter)."""
    plan = []
    for g in (0, 0, -3, -3):
        for name in ("air-1024qam", "air-1024qam-lo64"):
            plan.append((f"{g:+d} dB", name, name, {"bytes": 30000, "gain_db": g}))
    return plan


DATA_S = 8.0          # "all": seconds of data per modem (plus preamble, header, repair)
TEST_CARD = Path(__file__).resolve().parent.parent / "samples" / "test_card.png"


def _all_plan():
    from phonon import analog, header, jscc, ldpc
    plan = []
    for name in header.MODEM_IDS:
        if name is None:
            continue
        # the neural modems need their networks (not in this venv): analog.is_analog is
        # true for them too, and analog.transmit sent a line scan under a neural header
        if jscc.is_neural(name):
            continue
        if analog.is_analog(name):
            plan.append(("all", name, name, {"analog": True}))
            continue
        p = pipeline.ProtocolParams(modem=name)
        rate = ldpc.CODES[p.fec] / ldpc.N if p.fec in ldpc.CODES else 223 / 255
        nbytes = int(modem.get_modem(name).bit_rate * rate * DATA_S / 8 / (1 + p.repair_fraction))
        plan.append(("all", name, name, {"bytes": max(200, nbytes)}))
    return plan


# "fast" / "slow": real pictures, each modem with a picture of its class (the author's
# choice, 2026-11-27). The photo is the author's own (`make --photo`), scaled once into
# out/abtest/pics_src/ (never into the repo); the slow modems send the test card.
PICS = OUT / "pics_src"
PIC_SIZES = {"4k": (3840, 2160), "fhd": (1920, 1080), "720p": (1280, 720)}
CARD_SMALL, CARD_FULL = (320, 240), (640, 480)
NEURAL = "deepjscc"     # E27's model over real sound (experiments/e27_deepjscc/live.py, ML venv)
_FAST = ["air-16qam", "air-64qam", "air-256qam", "air-1024qam", "air-1024qam-lo64"]
_MEDIUM = ["air-qpsk", "air-bpsk", "room-16qam", "room-qpsk", "narrow-16qam",
           "ultra-16qam", "ultra-64qam", "ultra-256qam"]
_SLOW = ["fsk4", "narrow-bpsk", "ultra-bpsk", "room-bpsk", "narrow-qpsk", "ultra-qpsk"]


def _pic(name: str, size, label: str, run: int, path: Path | None = None) -> tuple:
    return (f"{name} {label}", f"run {run}", name,
            {"picture": str(path or PICS / f"{label}.png"), "size": size})


def _fast_plan():
    """The fast digital modems (FullHD photo; 4096QAM 4K), the line-scan analog and the
    DeepJSCC analog (720p): 3 rounds (the line scan 2: it is 65 s)."""
    plan = []
    for run in (1, 2, 3):
        plan += [_pic(n, PIC_SIZES["fhd"], "fhd", run) for n in _FAST]
        plan.append(_pic("air-4096qam", PIC_SIZES["4k"], "4k", run))
        if run <= 2:
            plan.append(("air-analog 720p", f"run {run}", "air-analog",
                         {"analog": True, "picture": str(PICS / "720p.png"), "size": PIC_SIZES["720p"]}))
        plan.append((f"{NEURAL} 720p", f"run {run}", NEURAL,
                     {"neural": True, "picture": str(PICS / "720p.png")}))
    return plan


def _slow_plan():
    """The other modems with the test card: 640x480 twice; the slowest (up to ultra-qpsk)
    320x240 once."""
    plan = []
    for run in (1, 2):
        plan += [_pic(n, CARD_FULL, "card", run, TEST_CARD) for n in _MEDIUM]
    plan += [_pic(n, CARD_SMALL, "card320", 1, TEST_CARD) for n in _SLOW]
    return plan


OLD_TX = "checkpoint-1024qam-live"     # TX-1: the first live 1024QAM (header v6, no pilot)
RX8 = "826be92"                        # RX-8: the receiver before the echo canceller
RX9 = "3047b0e"                        # TX-4 / RX-9: header v7 (before the air header, E28)


def _tx1024_plan():
    """Why does air-1024qam pass worse than on 11-26 (the author, 2026-11-27)? The sent
    audio then (TX-1) against TX-4 (7 kHz pilot + notch, header v7), TX-4 without the
    pilot and TX-5 (the air header, v8), in turn, 4 rounds at the normal level and 4 at
    -3 dB. Each is decoded by its own receiver(s): TX-1 by TX-1's (header v6), TX-4 by
    RX-9 and RX-8 (with and without the echo canceller), TX-5 by this one. Every old
    one is built and decoded from its git revision. Repeat the plan often: the results
    add up."""
    plan = []
    for g in (0, 0, 0, 0, -3, -3, -3, -3):
        row = f"{g:+d} dB"
        plan.append((row, "TX-1 (11-26)", "air-1024qam",
                     {"bytes": 30000, "gain_db": g, "rev": OLD_TX, "rx": [OLD_TX]}))
        plan.append((row, "TX-4 pilot", "air-1024qam",
                     {"bytes": 30000, "gain_db": g, "rev": RX9, "rx": [RX9, RX8]}))
        plan.append((row, "TX-4 no pilot", "air-1024qam",
                     {"bytes": 30000, "gain_db": g, "rev": RX9, "no_pilot": True, "rx": [RX9, RX8]}))
        plan.append((row, "TX-5 air header", "air-1024qam",
                     {"bytes": 30000, "gain_db": g, "rx": [None]}))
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


PLANS = {"clip": _clip_plan, "depth": _depth_plan, "all": _all_plan, "lo64": _lo64_plan,
         "fast": _fast_plan, "slow": _slow_plan, "tx1024": _tx1024_plan, "lift": _lift_plan}


def _rev_python(rev: str, code: str, *args: str) -> str:
    """Run `code` with another revision's phonon package first on sys.path (extracted
    once by live_regress); returns its stdout."""
    import subprocess
    import live_regress as lr
    pkg, _ = lr._checkout(rev)
    here = str(Path(__file__).resolve().parent)
    pre = f"import sys; sys.path.insert(0, {pkg!r}); sys.path.insert(1, {here!r})\n"
    p = subprocess.run([sys.executable, "-c", pre + code, *args], capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(p.stderr.strip()[-400:])
    return p.stdout


_OLD_TX_CODE = """
import numpy as np
from phonon import pipeline
payload = np.random.default_rng(int(sys.argv[2])).bytes(int(sys.argv[3]))
if sys.argv[5] == "1":                      # no 7 kHz pilot
    pipeline.air_pilot = lambda modem, n: np.zeros(n)
x = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem=sys.argv[4]))
np.save(sys.argv[1], x)
"""

_REV_RX_CODE = """
import json, numpy as np
import live_regress as lr
print(json.dumps(lr._decode(np.load(sys.argv[1]))))
"""


def _decode_rev(piece: np.ndarray, rev: str, folder: Path) -> dict:
    tmp = folder / f"_piece_{rev}.npy"
    np.save(tmp, piece)
    try:
        return json.loads(_rev_python(rev, _REV_RX_CODE, str(tmp)).strip().splitlines()[-1])
    except (RuntimeError, ValueError, IndexError) as e:
        return dict(ok=False, error=str(e)[-90:], first_fail=None)
    finally:
        tmp.unlink(missing_ok=True)


def _ml_python() -> str:
    import os
    return str(Path(os.environ["USERPROFILE"]) / ".venvs" / "imgsound-ml" / "Scripts" / "python.exe")


LIVE_NEURAL = Path(__file__).resolve().parent / "experiments" / "e27_deepjscc" / "live.py"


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


def _transmit(name: str, settings: dict, folder: Path | None = None) -> np.ndarray:
    if "silence_s" in settings:                 # a pause in the plan (nothing sent)
        return np.zeros(int(settings["silence_s"] * SR))
    if settings.get("neural"):
        import subprocess
        out = folder / f"{NEURAL}_tx.wav"
        if not out.exists():
            subprocess.run([_ml_python(), str(LIVE_NEURAL), "tx", settings["picture"], str(out)],
                           check=True)
        x, _ = audio_io.load_recording(out)
        return x
    if settings.get("analog"):
        from phonon import analog
        x, _, preview = analog.transmit(settings.get("picture", TEST_CARD),
                                        max_size=settings.get("size", (320, 240)),
                                        params=pipeline.ProtocolParams(modem=name))
        if folder is not None:                  # what the receiver is compared with
            preview.save(folder / f"{name}_preview.png")
        return x
    if "picture" in settings:                   # a real picture (WebP, default quality)
        from phonon import image_codec
        layout, objects = image_codec.encode_layers(Path(settings["picture"]), "whole",
                                                    settings["size"])
        settings["bytes"] = len(objects[0])
        return pipeline.transmit_objects(objects, layout, params=pipeline.ProtocolParams(modem=name))
    return _transmit_at(name, settings) * 10 ** (settings.get("gain_db", 0.0) / 20)


def _transmit_at(name: str, settings: dict) -> np.ndarray:
    nbytes = settings["bytes"] if "bytes" in settings else _BYTES[name]
    if "rev" in settings:                       # another revision's transmitter, as it was
        np_ = "1" if settings.get("no_pilot") else "0"
        tmp = OUT / f"_tx_{settings['rev']}_{name}_{nbytes}_{np_}.npy"
        if not tmp.exists():
            _rev_python(settings["rev"], _OLD_TX_CODE, str(tmp), str(SEED), str(nbytes), name, np_)
        return np.load(tmp)
    payload = np.random.default_rng(SEED).bytes(nbytes)
    params = pipeline.ProtocolParams(modem=name, interleave_depth=settings.get("depth"))
    if settings.get("no_pilot"):                # today's transmitter without the 7 kHz pilot
        keep = pipeline.air_pilot
        pipeline.air_pilot = lambda modem, n: np.zeros(n)
        try:
            return pipeline.transmit(payload, params=params)
        finally:
            pipeline.air_pilot = keep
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
        x = _transmit(name, settings, folder)
        assert np.max(np.abs(x)) <= 1.0
        items.append(dict(row=row, variant=variant, modem=name, at_s=round(t, 3),
                          seconds=round(len(x) / SR, 3), bytes=settings.get("bytes"))
                     | ({"rx": settings["rx"]} if "rx" in settings else {}))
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


def check(plan_name: str, rec_path: Path) -> None:
    import live_regress as lr
    folder, items = _load_plan(plan_name)
    x, _ = audio_io.load_recording(rec_path)
    plan_x, _ = audio_io.load_recording(folder / "plan.wav")
    off = _offset_s(plan_x, x)
    print(f"the plan starts {off:.2f} s into the recording ({len(x) / SR:.0f} s long)")
    rows = []
    for it in items:
        a = int((it["at_s"] + off - 1.0) * SR)
        b = int((it["at_s"] + off + it["seconds"] + 1.5) * SR)
        if a < 0 or b > len(x):
            print(f"  {it['row']:20} {it['variant']:16} not in the recording")
            continue
        piece = x[a:b]
        if it["modem"] == "silence":
            continue
        if it["modem"] == NEURAL:
            r = _neural_check(piece, folder, it)
            print(f"{it['at_s'] + off:6.1f} s  {it['row']:20} {it['variant']:16} {r['note']}", flush=True)
            rows.append((it["row"], it["variant"], r))
            continue
        if it.get("rx"):                        # each receiver named in the plan (None = this one)
            for rev in it["rx"]:
                r = lr._decode(piece) if rev is None else _decode_rev(piece, rev, folder)
                v = f"{it['variant']} / RX {'now' if rev is None else ({OLD_TX: 'TX-1', RX8: 'RX-8', RX9: 'RX-9'}.get(rev, rev))}"
                print(f"{it['at_s'] + off:6.1f} s  {it['row']:8} {v:32} {lr._fmt(r)}", flush=True)
                rows.append((it["row"], v, r))
            continue
        r = lr._decode(piece)
        extra = ""
        if r.get("ok") is not None and it.get("bytes") and r["ok"]:
            extra = f"  net {it['bytes'] * 8 / it['seconds'] / 1000:.1f} kbit/s"
        if it["modem"].endswith("analog"):
            r = _analog_check(piece, folder / f"{it['modem']}_preview.png") | r
            extra = r.get("note", "")
        mismatch = "" if r.get("modem", it["modem"]) == it["modem"] else f"  <== heard {r['modem']}"
        print(f"{it['at_s'] + off:6.1f} s  {it['row']:20} {it['variant']:16} {lr._fmt(r)}{extra}{mismatch}",
              flush=True)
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


def _neural_check(piece: np.ndarray, folder: Path, it: dict) -> dict:
    """DeepJSCC: the piece through the E27 receiver in the ML venv (PSNR vs the original)."""
    import subprocess
    tag = f"{it['row']}_{it['variant']}_{it['at_s']:.0f}".replace(" ", "_")
    rec, png = folder / f"rx_{tag}.wav", folder / f"rx_{tag}.png"
    audio_io.write_wav(rec, piece, SR)
    ref = PICS / "720p.png"
    p = subprocess.run([_ml_python(), str(LIVE_NEURAL), "rx", str(rec), str(png), "--ref", str(ref)],
                       capture_output=True, text=True)
    try:
        r = json.loads(p.stdout.strip().splitlines()[-1])
    except (ValueError, IndexError):
        r = dict(ok=False, error=(p.stderr.strip().splitlines() or ["?"])[-1][:90])
    rec.unlink(missing_ok=True)
    note = (f"OK  PSNR {r['psnr']:.1f} dB, value SNR {r['snr_db']:.1f} dB, clock {r['clock_ppm']:+.0f} ppm"
            f" -> {png.name}" if r.get("ok") else f"FAILED: {r.get('error')}")
    return dict(ok=bool(r.get("ok")), total=0, lost=0, first_fail=None, snr_med=None, note=note)


def _analog_check(piece: np.ndarray, preview: Path) -> dict:
    """An analog picture: PSNR against the sender's preview, the training SNR."""
    try:
        r = pipeline.receive(piece)
    except pipeline.ReceiveError as e:
        return dict(ok=False, error=str(e)[:90], first_fail=None)
    psnr = _psnr(r.objects[0], preview) if r.objects.get(0) else None
    note = (f"  PSNR {psnr:.1f} dB" if psnr is not None else "") + (
        f", training SNR {r.analog_snr_db:.1f} dB" if r.analog_snr_db is not None else "")
    return dict(ok=r.objects.get(0) is not None, modem=r.modem, total=0, lost=0,
                first_fail=None, snr_med=None, note=note)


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
