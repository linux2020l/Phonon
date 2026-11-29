"""E27 live: the trained DeepJSCC model over real sound (experiment, PC only, ML venv).

The transmission is framed like air-scan-analog (phonon/analog.py), so it reuses
everything that already works live there: preamble + fast header (modem id
air-scan-analog, the picture size in the layout), the meta frame, and a body of OFDM
symbols with a known training symbol every TRAIN_EVERY and blocks of BLOCK_SYMBOLS.
Only the data cells differ: they carry the encoder's complex latent values in sending
order (symbol by symbol, data cells ascending), not a line scan. The meta frame says
keep = 0 (a line scan has 1..32), so a line-scan receiver (the phone app) rejects it as
"meta frame lost" instead of drawing garbage. Not normative: an experiment.

Receiver: pipeline's preamble / header search on the dewarped audio (doppler.dewarp),
analog's clock search on the training symbols and its block demodulation with timing
tracking; the noise per carrier from the training symbols (as analog.Receiver._picture);
the decoder gets the equalized values and their reliability |H|^2 / N0 (unit power).

    $ml = "$env:USERPROFILE\\.venvs\\imgsound-ml\\Scripts\\python.exe"
    & $ml experiments/e27_deepjscc/live.py tx PICTURE.png OUT.wav       # -> OUT.wav (+ .json)
    & $ml experiments/e27_deepjscc/live.py rx REC.wav OUT.png --ref PICTURE.png   # PSNR vs the original
    & $ml experiments/e27_deepjscc/live.py loop PICTURE.png --snr 25    # sanity: TX -> simulator -> RX
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np
import torch
from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[1]))
from model import DeepJSCC                                         # noqa: E402
from phonon import analog, doppler, header, packets, pipeline, sync   # noqa: E402
from phonon.image_codec import LAYOUT_IMAGE, Layout              # noqa: E402

ROOT = HERE.parents[2]
# PHONON_JSCC_MODEL = a run name under out/e27 (equal_airtime.py --model sets it, so its
# worker processes load the same model).
import os                                                          # noqa: E402
MODEL = ROOT / "out" / "e27" / os.environ.get("PHONON_JSCC_MODEL", "air_c16") / "model.pt"
MODEM = "air-scan-analog"
FS = 48000
NEURAL_KEEP = 0            # the meta frame's keep field: 0 = DeepJSCC latents, not a line scan


def load_model(path: Path = MODEL, device: str = "cpu") -> DeepJSCC:
    ck = torch.load(path, map_location=device)
    a = ck["args"]
    m = DeepJSCC(a["c"], a["width"], a.get("arch", "conv"), a.get("blocks", 4)).to(device)
    m.load_state_dict(ck["model"])
    return m.eval()


def picture(path, device):
    a = np.asarray(Image.open(path).convert("RGB"), dtype=np.uint8)
    h, w = a.shape[0] // 16 * 16, a.shape[1] // 16 * 16
    return torch.from_numpy(a[:h, :w].copy()).to(device).permute(2, 0, 1)[None].float() / 255


def body_symbols(m, n_values: int) -> int:
    """Body symbols (training symbols included) with room for n_values data cells."""
    n = 1
    while True:
        is_train, _ = analog._training(n, m.n_data)
        if (n - is_train.sum()) * m.n_data >= n_values:
            return n
        n += 1


# --- transmitter ---------------------------------------------------------------------

def transmit(path, model: DeepJSCC, device="cpu"):
    """Picture -> (audio at pipeline.AMPLITUDE, info dict)."""
    img = picture(path, device)
    with torch.no_grad():
        z, shape = model.encode(img)
    z = z[0].cpu().numpy().astype(complex)
    m = analog.get_modem(MODEM)
    n_sym = body_symbols(m, len(z))
    is_train, known = analog._training(n_sym, m.n_data)
    grid = known.copy()
    cells = np.zeros(int((~is_train).sum()) * m.n_data, complex)
    cells[: len(z)] = z
    grid[~is_train] = cells.reshape(-1, m.n_data)
    meta = analog.Meta(False, n_sym, NEURAL_KEEP, (0,) * 18)
    H, W = img.shape[2], img.shape[3]
    layout = Layout(LAYOUT_IMAGE, W, H, 1, 1)
    image_id = packets.make_image_id(meta.pack(), z[:64].tobytes())
    h = header.Header(MODEM, "ldpc", 0, 1, 1, 0, image_id, layout)
    fast = pipeline.uses_fast_header(MODEM)
    gap = np.zeros(int(pipeline.GAP_S * FS))
    body, s0 = [], 0
    for nb in analog._blocks(n_sym):
        body.append(m.modulate_values(grid[s0:s0 + nb].ravel()))
        s0 += nb
    sig = np.concatenate([np.zeros(int(pipeline.LEAD_SILENCE_S * FS)), sync.make_preamble(FS, fast),
                          gap, header.modulate(h, fast), gap,
                          header.modulate_coded(analog._meta_coded(meta), fast), gap, *body,
                          np.zeros(int(pipeline.TAIL_SILENCE_S * FS))])
    sig = sig + pipeline.air_pilot(MODEM, len(sig))
    info = dict(width=W, height=H, n_values=len(z), n_sym=n_sym, seconds=round(len(sig) / FS, 3),
                body_s=round(n_sym * m.profile.symbol / FS, 3), ratio=f"1/{1536 / model.c:.0f}")
    return pipeline.AMPLITUDE * sig, info


# --- receiver --------------------------------------------------------------------------

class NotFound(Exception):
    pass


def receive_values(samples: np.ndarray):
    """Recording -> (layout, z (n_cells,), reliability (n_cells,), median SNR dB, clock ppm)."""
    x = doppler.dewarp(samples)
    syncs = [s for s in sync.find_all_preambles(x, FS) if s.score >= pipeline.MIN_PREAMBLE_SCORE]
    if not syncs:
        raise NotFound("no preamble")
    for s in syncs:
        h, timing = pipeline._read_header(x, s, FS)
        if h is not None and analog.is_analog(h.modem):
            break
    else:
        raise NotFound("no analog header")
    rx = pipeline.analog_receiver(s, h, timing)
    fast = pipeline.uses_fast_header(h.modem)
    raw, t = analog._meta_decode(x, rx.data_start, rx.df, fast)
    if raw is None:
        raise NotFound("meta frame lost")
    meta = analog.Meta.unpack(raw)
    if meta.keep != NEURAL_KEEP:
        raise NotFound(f"a line scan (keep {meta.keep}), not DeepJSCC")
    m = analog.get_modem(h.modem)
    sym = m.profile.symbol
    pos = rx.data_start + rx.step_len + int(round(np.clip(t, -48, 48)))
    is_train, known = analog._training(meta.n_sym, m.n_data)
    blocks = analog._blocks(meta.n_sym)
    if pos + meta.n_sym * sym > len(x):
        raise NotFound("the recording ends inside the body")
    ratio = analog._clock(x, pos, m, min(blocks[0], analog.CLOCK_SYMBOLS), rx.df, is_train, known)
    zs, hs = [], []
    for nb in blocks:
        z, h2, tt = m.demodulate_values(x, pos, nb, rx.df, ratio)
        zs.append(z)
        hs.append(h2)
        pos += nb * sym + int(round(np.clip(tt, -48, 48)))
    z, h2 = np.concatenate(zs), np.concatenate(hs)
    # noise per carrier from the training symbols, as analog.Receiver._picture
    n = meta.n_sym
    mask = m._pilot_mask(n)
    n_car = len(m.carriers)
    car_of = np.array([np.flatnonzero(~mask[s]) for s in range(n)])
    err = np.abs(z - known) ** 2 * h2
    acc = np.bincount(car_of[is_train].ravel(), err[is_train].ravel(), n_car)
    cnt = np.bincount(car_of[is_train].ravel(), None, n_car)
    k9 = np.ones(9)
    n0 = np.convolve(acc, k9, "same") / np.maximum(np.convolve(cnt, k9, "same"), 1)
    var = n0[car_of] / np.maximum(h2, 1e-12)              # complex noise variance per value
    rel = 1.0 / np.maximum(var, 1e-6)
    snr = float(np.median(10 * np.log10(rel[~is_train])))
    return h.layout, z[~is_train].ravel(), rel[~is_train].ravel(), snr, (1 / ratio - 1) * 1e6


def decode(layout, z, rel, model: DeepJSCC, device="cpu") -> np.ndarray:
    hh, ww = layout.height // 16, layout.width // 16
    n = hh * ww * model.c // 2
    zt = torch.as_tensor(z[:n][None], dtype=torch.complex64, device=device)
    rt = torch.as_tensor(rel[:n][None], dtype=torch.float32, device=device)
    with torch.no_grad():
        out = model.decode(zt, rt, (hh, ww))
    return (out[0].permute(1, 2, 0).clamp(0, 1).cpu().numpy() * 255).round().astype(np.uint8)


def psnr(a: np.ndarray, b: np.ndarray) -> float:
    mse = np.mean((a.astype(float) - b.astype(float)) ** 2)
    return float(10 * np.log10(255 ** 2 / max(mse, 1e-9)))


def receive(samples, model, ref=None, device="cpu") -> dict:
    layout, z, rel, snr, ppm = receive_values(samples)
    pic = decode(layout, z, rel, model, device)
    res = dict(ok=True, width=layout.width, height=layout.height, snr_db=round(snr, 1),
               clock_ppm=round(ppm, 1), picture=pic)
    if ref is not None:
        r = (picture(ref, "cpu")[0].permute(1, 2, 0).numpy() * 255).round().astype(np.uint8)
        res["psnr"] = round(psnr(pic, r), 2)
    return res


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("tx")
    a.add_argument("picture")
    a.add_argument("out")
    a = sub.add_parser("rx")
    a.add_argument("rec")
    a.add_argument("out")
    a.add_argument("--ref")
    a = sub.add_parser("loop")
    a.add_argument("picture")
    a.add_argument("--snr", type=float, default=25.0)
    a.add_argument("--ppm", type=float, default=30.0)
    ap.add_argument("--model", default=str(MODEL))
    args = ap.parse_args()
    model = load_model(Path(args.model))
    from phonon import audio_io
    if args.cmd == "tx":
        x, info = transmit(args.picture, model)
        audio_io.write_wav(args.out, x, FS)
        Path(args.out).with_suffix(".json").write_text(json.dumps(info, indent=1))
        print(json.dumps(info))
    elif args.cmd == "rx":
        x, _ = audio_io.load_recording(args.rec)
        try:
            r = receive(x, model, args.ref)
        except NotFound as e:
            print(json.dumps(dict(ok=False, error=str(e))))
            return
        Image.fromarray(r.pop("picture")).save(args.out)
        print(json.dumps(r))
    else:
        from phonon import channel
        x, info = transmit(args.picture, model)
        ir = ROOT / "out" / "hwtest" / "ir" / "run11_ir.wav"      # a measured room, if present
        mod = channel.measured_model(ir) if ir.exists() else channel.MODELS["ideal"]
        y = channel.simulate(channel.clock_offset(x, args.ppm), mod, FS, snr_db=args.snr,
                             rng=np.random.default_rng(1))
        r = receive(y, model, args.picture)
        Image.fromarray(r.pop("picture")).save(ROOT / "out" / "e27" / "live_loop.png")
        print(info, r)


if __name__ == "__main__":
    main()
