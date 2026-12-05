"""E35: the neural picture modems (DeepJSCC, E27) on the narrow grid through a modelled FM
radio (E33), with the weights trained for air, no training (ROADMAP 2, step 1).

The question: do the existing networks (V1 = air_c16, V2 = air_h16; step 2 adds V2rf =
rf_h16, V2 fine-tuned for the radios) give a usable
picture over a radio, and how do they compare at the same airtime with what a radio
user has today (the narrow digital modems with WebP, classic SSTV)? Then decide: fine-tune
for narrow + FM (step 2) or go straight to the modem ids (step 3).

Parts (each writes out/e35/<part>.json; `report` reads them all):
  jscc     (ML venv: torch) each picture through each network: encoder -> the narrow
           OFDM grid (channel_t, as the core's analog / neural modems: pilots, PAPR clip
           14 dB, prefix) -> 30 ppm clock -> fm_rf / fm_rf_wide at a CNR -> the receiver
           of channel_t with and without the clock tracking (_track) -> decoder -> PSNR.
           Start of the block: by correlation with the sent audio (a genie start: the
           narrow preamble itself works down to 3 dB CNR, E33). References: the same
           networks on air without noise (their own ceiling) and on narrow without a radio.
  digital  (main venv) narrow-bpsk / -qpsk / -16qam at 1x, 2x, 4x the neural airtime T:
           the largest payload that fits, the best WebP quality that fits it (PSNR of the
           picture if complete), and whether a random payload of that size comes through
           the same links (the core's transmitter and stream receiver, as E33).
  sstv     (main venv) Robot 36 and PD 120 through the same links, the core's SSTV
           receiver; PSNR against the picture cropped to the mode's own size.
  report   tables + out/e35/grid_<link>.png (pictures to look at) + the colour bars' edge
           widths on the test card (the green bar, E27's observation: the baseline for
           step 2).

    $ml = "$env:USERPROFILE\\.venvs\\imgsound-ml\\Scripts\\python.exe"
    $py = "$env:USERPROFILE\\.venvs\\imgsound\\Scripts\\python.exe"
    & $ml lab/experiments/e35_narrow_ml.py --part jscc       # ~17 min, 8 processes
    & $py lab/experiments/e35_narrow_ml.py --part digital    # ~5 min
    & $py lab/experiments/e35_narrow_ml.py --part sstv       # ~5 min
    & $py lab/experiments/e35_narrow_ml.py --part report

Not normative: an experiment (DESIGN E35).
"""
from __future__ import annotations

import argparse
import dataclasses
import io
import json
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "e27_deepjscc"))

from phonon import ROOT  # noqa: E402

OUT = ROOT / "out" / "e35"
PICS = ROOT / "out" / "e27" / "equal_airtime" / "640x480"   # E27's five 640x480 pictures
PIC_NAMES = ["test_card", "0801", "0826", "0851", "0876"]
MODELS = {"V1": ROOT / "out" / "e27" / "air_c16" / "model.pt",
          "V2": ROOT / "out" / "e27" / "air_h16" / "model.pt",
          # step 2: V2 fine-tuned on narrow + fm_rf / fm_rf_wide, CNR 0-30, colour patches
          "V2rf": ROOT / "out" / "e27" / "rf_h16" / "model.pt"}
LINKS = ["fm_rf", "fm_rf_wide"]
CNRS = [0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 15.0, 20.0, 30.0]
SEEDS = [0, 1, 2]
PPM = 30.0
FS = 48000
LEAD_S, TAIL_S = 0.25, 0.5          # silence around a neural block (filters, squelch tail)
DIGITAL = ["narrow-bpsk", "narrow-qpsk", "narrow-16qam"]
BUDGETS = [1, 2, 4]                 # x the neural airtime
SSTV = ["sstv-robot-36", "sstv-pd-120"]
# A neural transmission's framing on narrow (PROTOCOL 12, with the robust header a radio
# needs, 5.2): preamble 0.39 s + header 2.56 s + meta frame in the header's kind 2.56 s +
# three 20 ms gaps + ~0.25 s tail. (Not a 1-byte digital transmission: that one carries
# a whole LDPC block, repair and interleaving, 12.5 s on narrow-bpsk.)
FRAMING_S = 0.39 + 2 * 2.56 + 3 * 0.02 + 0.25


def psnr(a: np.ndarray, b: np.ndarray) -> float:
    """Two pictures as float arrays 0..1, same shape."""
    mse = float(np.mean((a.astype(np.float64) - b.astype(np.float64)) ** 2))
    return 10 * np.log10(1.0 / max(mse, 1e-12))


def load_pic(name: str) -> np.ndarray:
    from PIL import Image
    return np.asarray(Image.open(PICS / f"{name}.png").convert("RGB"), dtype=np.float32) / 255


def link_model(link: str):
    from phonon import channel
    return dataclasses.replace(channel.MODELS[link], clock_ppm=PPM)


def audio_snr_db(y: np.ndarray, clean: np.ndarray) -> float:
    """As E33: the same audio without RF noise is the signal; SNR in 3 kHz."""
    from phonon import channel
    noise = np.mean((y - clean) ** 2) * 3000.0 / 2500.0
    return float(10 * np.log10(channel.active_power(clean) / max(noise, 1e-30)))


# ============================================================== jscc (ML venv)

_W: dict = {}


def _worker_init():
    import torch
    torch.set_num_threads(1)


def _jscc_state(model_name: str):
    """Per process: the network, the narrow channel, the sent values and audio per picture."""
    if model_name not in _W:
        import torch
        from channel_t import OfdmChannel
        from model import load_model
        m = load_model(MODELS[model_name])
        ch = OfdmChannel("narrow", "fm", 14.0, device="cpu")
        sent = {}
        with torch.no_grad():
            for p in PIC_NAMES:
                img = torch.as_tensor(load_pic(p)).permute(2, 0, 1)[None]
                z, shape = m.encode(img)
                x = ch.transmit(z)[0].numpy().astype(np.float64)
                x = np.concatenate([np.zeros(int(LEAD_S * FS)), x, np.zeros(int(TAIL_S * FS))])
                sent[p] = (z.shape[1], shape, x)
        _W[model_name] = (m, ch, sent)
    return _W[model_name]


def _start(y: np.ndarray, x: np.ndarray) -> int:
    """Where the sent audio begins in y: the peak of their correlation (first 2 s)."""
    import scipy.signal as sps
    n = min(len(x), 2 * FS)
    c = sps.correlate(y[: n + FS // 4], x[:n], mode="valid", method="fft")
    return int(np.argmax(np.abs(c)))


def _decode(m, ch, y: np.ndarray, n: int, shape, delay: int, track: bool) -> np.ndarray:
    import torch
    with torch.no_grad():
        zr, rel = ch.receive(torch.as_tensor(y, dtype=torch.float32)[None], n, delay, track=track)
        out = m.decode(zr, rel, shape).float().clamp(0, 1)
    return out[0].permute(1, 2, 0).numpy()


def jscc_case(model_name: str, pic: str, link: str, cnr: float | None, seed: int, keep: bool) -> dict:
    """One picture, one network, one link and CNR (None: no RF noise), one seed: both
    receivers on the same received audio."""
    from phonon import channel
    m, ch, sent = _jscc_state(model_name)
    n, shape, x = sent[pic]
    rng = np.random.default_rng([seed, int(999 if cnr is None else cnr * 10), LINKS.index(link), PIC_NAMES.index(pic)])
    y = channel.simulate(x, link_model(link), FS, rng=rng, cnr_db=cnr)
    clean = channel.simulate(x, link_model(link), FS, rng=np.random.default_rng(0), cnr_db=None)
    d = _start(y, x) + int(LEAD_S * FS)
    ref = load_pic(pic)
    res = dict(model=model_name, pic=pic, link=link, cnr=cnr, seed=seed,
               audio_snr=audio_snr_db(y, clean) if cnr is not None else None)
    for track in (False, True):
        out = _decode(m, ch, y, n, shape, d, track)
        res["psnr_track" if track else "psnr_plain"] = psnr(out, ref)
        if keep and track:
            np.save(OUT / "pics" / f"{model_name}_{pic}_{link}_{cnr}_{seed}.npy", (out * 255).astype(np.uint8))
    return res


def ref_case(model_name: str, pic: str, where: str) -> dict:
    """The networks' own ceiling: on air at 40 dB (where="air"), and on narrow without a
    radio at 40 dB (where="narrow")."""
    import torch
    from channel_t import OfdmChannel
    m, _, _ = _jscc_state(model_name)
    ch = OfdmChannel(where, "fm", 14.0, device="cpu")
    ref = load_pic(pic)
    with torch.no_grad():
        img = torch.as_tensor(ref).permute(2, 0, 1)[None]
        z, shape = m.encode(img)
        x = ch.transmit(z)
        # 40 dB of white noise in 3 kHz, as E27's "ideal 40 dB": with no noise at all the
        # reliability input leaves the range the networks were trained on (10-45 dB) and
        # the picture gets worse, not better
        from phonon import channel
        n0 = float((x ** 2).mean()) / (10 ** 4.0 * channel.NOISE_REF_BW_HZ)
        g = torch.Generator().manual_seed(PIC_NAMES.index(pic))
        y = torch.nn.functional.pad(x + torch.randn(x.shape, generator=g) * (n0 * FS / 2) ** 0.5, (48, 0))
        zr, rel = ch.receive(y, z.shape[1], 48)
        out = m.decode(zr, rel, shape).float().clamp(0, 1)[0].permute(1, 2, 0).numpy()
    np.save(OUT / "pics" / f"{model_name}_{pic}_ref_{where}.npy", (out * 255).astype(np.uint8))
    return dict(model=model_name, pic=pic, where=where, psnr=psnr(out, ref),
                body_s=ch.airtime_s(z.shape[1]), values=int(z.shape[1]))


def _run(fn, args):
    return fn(*args)


def part_jscc(workers: int) -> None:
    (OUT / "pics").mkdir(parents=True, exist_ok=True)
    refs = [(ref_case, (mn, p, w)) for mn in MODELS for p in PIC_NAMES for w in ("air", "narrow")]
    cases = [(jscc_case, (mn, p, link, cnr, s, s == 0))
             for mn in MODELS for p in PIC_NAMES for link in LINKS for cnr in [None] + CNRS
             for s in (SEEDS if cnr is not None else [0])]
    print(f"E35 jscc: {len(refs)} references + {len(cases)} cases on {workers} processes "
          f"(~{len(cases) * 3 / workers / 60:.0f} min)", flush=True)
    t0 = time.time()
    out = {"refs": [], "cases": []}
    with ProcessPoolExecutor(workers, initializer=_worker_init) as ex:
        for r in ex.map(_run, *zip(*refs)):
            out["refs"].append(r)
        for i, r in enumerate(ex.map(_run, *zip(*cases), chunksize=4)):
            out["cases"].append(r)
            if (i + 1) % 50 == 0:
                print(f"  {i + 1}/{len(cases)}  {time.time() - t0:.0f} s", flush=True)
    (OUT / "jscc.json").write_text(json.dumps(out, indent=1))
    print(f"done in {time.time() - t0:.0f} s -> {OUT / 'jscc.json'}")


# ============================================================== digital (main venv)

def _airtime(n: int, modem: str) -> float:
    from phonon import measure
    return len(measure.transmit_payload(bytes(n), modem)) / FS


def _fit_bytes(modem: str, budget_s: float) -> int:
    """The largest payload whose transmission fits budget_s (0: not even one byte)."""
    if _airtime(1, modem) > budget_s:
        return 0
    lo, hi = 1, 2
    while _airtime(hi, modem) <= budget_s:
        lo, hi = hi, hi * 2
    while hi - lo > 1:
        mid = (lo + hi) // 2
        lo, hi = (mid, hi) if _airtime(mid, modem) <= budget_s else (lo, mid)
    return lo


def _best_webp(pic: str, n: int) -> tuple[int | None, float | None, int]:
    """(quality, PSNR, bytes) of the best WebP of the picture within n bytes."""
    from PIL import Image
    from phonon import pictures
    img = Image.open(PICS / f"{pic}.png").convert("RGB")
    best = (None, None, 0)
    for q in range(1, 101):
        b = pictures.webp(img, q)
        if len(b) > n:
            break
        out = np.asarray(Image.open(io.BytesIO(b)).convert("RGB"), dtype=np.float32) / 255
        best = (q, psnr(out, load_pic(pic)), len(b))
    return best


def digital_case(modem: str, n: int, link: str, cnr: float, seed: int) -> dict:
    from phonon import channel, measure
    import e33_radio
    payload = np.random.default_rng([n, seed]).integers(0, 256, n, dtype=np.uint8).tobytes()
    x = np.concatenate([measure.transmit_payload(payload, modem), np.zeros(FS // 2)])
    rng = np.random.default_rng([seed, int(cnr * 10), LINKS.index(link), n])
    y = channel.simulate(x, link_model(link), FS, rng=rng, cnr_db=cnr)
    r = e33_radio._receive(y, payload)
    return dict(modem=modem, bytes=n, link=link, cnr=cnr, seed=seed, complete=bool(r["complete"]))


def part_digital(workers: int) -> None:
    js = json.loads((OUT / "jscc.json").read_text())
    body = max(r["body_s"] for r in js["refs"] if r["where"] == "narrow")
    overhead = FRAMING_S
    T = body + overhead
    print(f"E35 digital: neural body {body:.2f} s + framing ~{overhead:.2f} s = T {T:.2f} s", flush=True)
    sizes, webps, cases = {}, [], []
    for modem in DIGITAL:
        for k in BUDGETS:
            n = _fit_bytes(modem, k * T)
            sizes[f"{modem}@{k}"] = n
            for p in PIC_NAMES:
                q, ps, b = _best_webp(p, n) if n else (None, None, 0)
                webps.append(dict(modem=modem, budget=k, pic=p, bytes=n, quality=q, psnr=ps, webp_bytes=b))
            if n and any(w["quality"] is not None for w in webps[-len(PIC_NAMES):]):
                cases += [(digital_case, (modem, n, link, cnr, s)) for link in LINKS for cnr in CNRS for s in SEEDS]
    print(f"  sizes {sizes}; {len(cases)} channel cases on {workers} processes", flush=True)
    t0 = time.time()
    with ProcessPoolExecutor(workers) as ex:
        res = list(ex.map(_run, *zip(*cases), chunksize=2))
    (OUT / "digital.json").write_text(json.dumps(dict(T=T, body=body, overhead=overhead, sizes=sizes,
                                                      webp=webps, cases=res), indent=1))
    print(f"done in {time.time() - t0:.0f} s")


# ============================================================== sstv (main venv)

def _sstv_audio(mode: str, pic: str) -> tuple[np.ndarray, np.ndarray]:
    """(audio, the reference picture at the mode's size) by the core's SSTV transmitter."""
    from PIL import Image
    from phonon import app, pictures
    img = Image.open(PICS / f"{pic}.png").convert("RGB")
    size = tuple(app.call_json("sstv_size", mode))
    app.set_picture(img, mode)
    app.build(mode)
    pcm = b"".join(app.signal_pieces())
    x = np.frombuffer(pcm, "<i2").astype(np.float64) / 32768
    ref = np.asarray(pictures.cover_crop(img, size), dtype=np.float32) / 255
    return x, ref


def _wav(y: np.ndarray) -> bytes:
    import wave
    b = io.BytesIO()
    with wave.open(b, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(FS)
        w.writeframes((np.clip(y, -1, 1) * 32767).astype("<i2").tobytes())
    return b.getvalue()


def sstv_case(mode: str, pic: str, link: str, cnr: float | None) -> dict:
    from PIL import Image
    from phonon import app, channel, pictures
    x, ref = _sstv_audio(mode, pic)
    x = np.concatenate([np.zeros(FS // 4), x, np.zeros(FS // 2)])
    rng = np.random.default_rng([int(999 if cnr is None else cnr * 10), LINKS.index(link), PIC_NAMES.index(pic)])
    y = channel.simulate(x, link_model(link), FS, rng=rng, cnr_db=cnr)
    res = dict(mode=mode, pic=pic, link=link, cnr=cnr, airtime=len(x) / FS, psnr=None, rows=0)
    with app.Receiver() as rx:
        for kind, e in rx.wav_bytes(_wav(y), end=True):
            if kind == "sstv_done":
                out = np.asarray(pictures.decode_image(rx.call("sstv_png")).convert("RGB"), dtype=np.float32) / 255
                if out.shape == ref.shape:
                    res.update(psnr=psnr(out, ref), rows=int(e["rows"]))
                    if pic == "test_card":
                        Image.fromarray((out * 255).astype(np.uint8)).save(OUT / "pics" / f"{mode}_{link}_{cnr}.png")
    return res


def part_sstv(workers: int) -> None:
    (OUT / "pics").mkdir(parents=True, exist_ok=True)
    cases = [(sstv_case, (mode, p, link, cnr)) for mode in SSTV for p in PIC_NAMES for link in LINKS
             for cnr in [None] + CNRS]
    print(f"E35 sstv: {len(cases)} cases on {workers} processes", flush=True)
    t0 = time.time()
    with ProcessPoolExecutor(workers) as ex:
        res = list(ex.map(_run, *zip(*cases)))
    (OUT / "sstv.json").write_text(json.dumps(res, indent=1))
    print(f"done in {time.time() - t0:.0f} s")


# ============================================================== report

def bar_edges(img: np.ndarray) -> dict:
    """10-90 % width (px) of the test card's colour-bar edges: the 7 between the 8 bars
    (rows 20-70) and each bar's bottom edge against the gradient under it (columns +-20
    around its centre, y ~ 90)."""
    names = ["white", "yellow", "cyan", "green", "magenta", "red", "blue", "black"]
    ref = load_pic("test_card")

    def width(prof: np.ndarray, a: np.ndarray, b: np.ndarray) -> float:
        d = b - a
        t = (prof - a) @ d / max(float(d @ d), 1e-9)          # 0 at one side, 1 at the other
        t = np.clip(t, 0, 1)
        i10, i90 = np.argmax(t > 0.1), np.argmax(t > 0.9)
        return float(abs(i90 - i10)) if t[-1] > 0.9 and t[0] < 0.1 else float("nan")

    out = {}
    for i in range(7):
        x = 80 * (i + 1)
        prof = img[20:70, x - 20: x + 20].mean(axis=0)
        rp = ref[20:70, x - 20: x + 20].mean(axis=0)
        out[f"{names[i]}|{names[i + 1]}"] = width(prof, rp[0], rp[-1])
    for i in range(8):
        c = 80 * i + 40
        prof = img[70:110, c - 20: c + 20].mean(axis=1)
        rp = ref[70:110, c - 20: c + 20].mean(axis=1)
        out[f"{names[i]}_bottom"] = width(prof, rp[0], rp[-1])
    return out


def part_report() -> None:
    from PIL import Image
    lines = []
    js = json.loads((OUT / "jscc.json").read_text())
    refs = js["refs"]
    body = max(r["body_s"] for r in refs if r["where"] == "narrow")
    lines.append(f"E35: 640x480, {len(PIC_NAMES)} pictures, {len(SEEDS)} seeds, {PPM:.0f} ppm; "
                 f"neural body on narrow {body:.2f} s ({refs[0]['values']} values)")
    lines.append("")
    lines.append("Ceiling, mean PSNR dB:  air 40 dB | narrow 40 dB, no radio | narrow + radio, no RF noise (plain / tracked)")
    cases = js["cases"]
    for mn in MODELS:
        air = np.mean([r["psnr"] for r in refs if r["model"] == mn and r["where"] == "air"])
        nar = np.mean([r["psnr"] for r in refs if r["model"] == mn and r["where"] == "narrow"])
        row = f"  {mn}: {air:.1f} | {nar:.1f}"
        for link in LINKS:
            c = [r for r in cases if r["model"] == mn and r["link"] == link and r["cnr"] is None]
            row += f" | {link} {np.mean([r['psnr_plain'] for r in c]):.1f} / {np.mean([r['psnr_track'] for r in c]):.1f}"
        lines.append(row)
    for link in LINKS:
        lines.append("")
        snr = {cnr: np.mean([r["audio_snr"] for r in cases if r["link"] == link and r["cnr"] == cnr]) for cnr in CNRS}
        lines.append(f"{link}: mean PSNR dB by CNR (audio SNR in 3 kHz below)")
        lines.append("  CNR        " + "".join(f"{c:>7.0f}" for c in CNRS))
        lines.append("  audio SNR  " + "".join(f"{snr[c]:>7.1f}" for c in CNRS))
        for mn in MODELS:
            for key, lab in (("psnr_plain", "plain"), ("psnr_track", "tracked")):
                v = [np.mean([r[key] for r in cases if r["model"] == mn and r["link"] == link and r["cnr"] == c]) for c in CNRS]
                lines.append(f"  {mn} {lab:<8}" + "".join(f"{x:>7.1f}" for x in v))
            v = [np.mean([r["psnr_track"] for r in cases if r["model"] == mn and r["link"] == link
                          and r["cnr"] == c and r["pic"] == "test_card"]) for c in CNRS]
            lines.append(f"  {mn} card    " + "".join(f"{x:>7.1f}" for x in v))
    if (OUT / "digital.json").exists():
        dg = json.loads((OUT / "digital.json").read_text())
        lines += ["", f"Digital at k x T (T = {dg['T']:.2f} s = body {dg['body']:.2f} + framing ~{dg['overhead']:.2f}): "
                  "payload, mean WebP PSNR when complete, share complete by CNR"]
        for link in LINKS:
            lines.append(f"  {link}  CNR " + "".join(f"{c:>6.0f}" for c in CNRS))
            for modem in DIGITAL:
                for k in BUDGETS:
                    n = dg["sizes"][f"{modem}@{k}"]
                    w = [x for x in dg["webp"] if x["modem"] == modem and x["budget"] == k]
                    ps = [x["psnr"] for x in w if x["psnr"] is not None]
                    head = f"    {modem:<13}{k}x {n:>6} B "
                    if not ps:
                        lines.append(head + "does not fit")
                        continue
                    share = [np.mean([x["complete"] for x in dg["cases"] if x["modem"] == modem and x["bytes"] == n
                                      and x["link"] == link and x["cnr"] == c]) for c in CNRS]
                    lines.append(head + f"{np.mean(ps):5.1f} dB ({len(ps)}/{len(w)} fit) " + "".join(f"{s:>6.2f}" for s in share))
    if (OUT / "sstv.json").exists():
        ss = json.loads((OUT / "sstv.json").read_text())
        lines += ["", "SSTV (PSNR against the picture at the mode's own size; airtime)"]
        for link in LINKS:
            lines.append(f"  {link}  CNR      clean" + "".join(f"{c:>6.0f}" for c in CNRS))
            for mode in SSTV:
                v = []
                for c in [None] + CNRS:
                    p = [x["psnr"] for x in ss if x["mode"] == mode and x["link"] == link and x["cnr"] == c]
                    v.append(np.mean(p) if p and all(q is not None for q in p) else float("nan"))
                air = next(x["airtime"] for x in ss if x["mode"] == mode)
                lines.append(f"    {mode:<14}{air:5.0f} s" + "".join(f"{x:>6.1f}" for x in v))
    # the colour bars' edges on the test card
    lines += ["", "Test card colour-bar edges, 10-90 % width in px (sent card: 1-2 px)"]
    edges = {"sent": bar_edges(load_pic("test_card"))}
    for mn in MODELS:
        for where in ("air", "narrow"):
            edges[f"{mn} {where}"] = bar_edges(np.load(OUT / "pics" / f"{mn}_test_card_ref_{where}.npy") / 255.0)
        f = OUT / "pics" / f"{mn}_test_card_fm_rf_15.0_0.npy"
        if f.exists():
            edges[f"{mn} fm_rf 15 dB"] = bar_edges(np.load(f) / 255.0)
    keys = list(edges["sent"])
    lines.append("  " + " " * 18 + "".join(f"{k[:13]:>14}" for k in keys))
    for name, e in edges.items():
        lines.append(f"  {name:<18}" + "".join(f"{e[k]:>14.0f}" for k in keys))
    text = "\n".join(lines)
    (OUT / "report.txt").write_text(text, encoding="utf-8")
    print(text)
    # pictures to look at: the test card + one photo, V1 / V2 by CNR, tracked receiver, seed 0
    for link in LINKS:
        rows = []
        for pic in ("test_card", "0801"):
            for mn in MODELS:
                tiles = [np.load(OUT / "pics" / f"{mn}_{pic}_ref_air.npy")]
                for c in (4.0, 8.0, 15.0, 30.0):
                    f = OUT / "pics" / f"{mn}_{pic}_{link}_{c}_0.npy"
                    tiles.append(np.load(f) if f.exists() else np.zeros_like(tiles[0]))
                rows.append(np.concatenate([t[::2, ::2] for t in tiles], axis=1))
        Image.fromarray(np.concatenate(rows, axis=0)).save(OUT / f"grid_{link}.png")
    print(f"\npictures: {OUT}\\grid_fm_rf.png, grid_fm_rf_wide.png (rows: the card, then the photo, one per network; "
          "columns: air ceiling, CNR 4, 8, 15, 30 dB)")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--part", required=True, choices=["jscc", "digital", "sstv", "report"])
    # at most 8: each process holds every network (~0.7 GB with three), 16 ran out of
    # memory on the author's 32 GB PC
    ap.add_argument("--workers", type=int, default=min(os.cpu_count() or 1, 8))
    a = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    {"jscc": lambda: part_jscc(a.workers), "digital": lambda: part_digital(a.workers),
     "sstv": lambda: part_sstv(a.workers), "report": part_report}[a.part]()


if __name__ == "__main__":
    main()
