"""E27: train DeepJSCC through the OFDM audio channel (channel_t.py) on the GPU.

Pictures: DIV2K (800 training + 100 validation photos, %USERPROFILE%\\datasets\\div2k,
outside OneDrive), downscaled by 2 once and kept in RAM (cache file next to them); random
256 x 256 crops with flips. Loss: mean squared error (= PSNR). Every --val-every steps:
PSNR at fixed SNRs on 24 validation crops and the test card, a checkpoint and a sample
picture in out/e27/NAME/.

    # ML venv (PyTorch + CUDA), from python/:
    $ml = "$env:USERPROFILE\\.venvs\\imgsound-ml\\Scripts\\python.exe"
    & $ml lab/experiments/e27_deepjscc/train.py --name air_c16 --profile air --kind air --c 16
    & $ml lab/experiments/e27_deepjscc/train.py --name fm_c32 --profile narrow --kind fm --c 32 --snr 0 30
    # E35 step 2: fine-tune V2 for the radios (narrow + RF link, CNR 0-30 dB, colour patches)
    & $ml lab/experiments/e27_deepjscc/train.py --name rf_h16 --init ../out/e27/air_h16/model.pt --profile narrow --kind fm_rf_mix --snr 0 30 --patches 0.3 --steps 8000 --lr 5e-5
    # the plan line says how long (it measures the first 50 steps)
"""
from __future__ import annotations

import argparse
import json
import math
import os
import sys
import time
from pathlib import Path

import numpy as np
import torch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from channel_t import OfdmChannel        # noqa: E402
from model import DeepJSCC               # noqa: E402
from phonon import ROOT                  # noqa: E402

DATA = Path(os.environ["USERPROFILE"]) / "datasets" / "div2k"
TEST_CARD = ROOT / "samples" / "test_card.png"


def load_set(split: str):
    """List of uint8 (H, W, 3) arrays, half resolution; cached as one .npy of objects."""
    from PIL import Image
    cache = DATA / f"cache_{split}_half.npy"
    if cache.exists():
        return list(np.load(cache, allow_pickle=True))
    folder = DATA / f"DIV2K_{split}_HR"
    files = sorted(folder.glob("*.png"))
    if not files:
        return []
    out = []
    for i, f in enumerate(files):
        im = Image.open(f).convert("RGB")
        im = im.resize((im.width // 2, im.height // 2), Image.LANCZOS)
        out.append(np.asarray(im, dtype=np.uint8))
        if i % 100 == 0:
            print(f"  caching {split}: {i}/{len(files)}", flush=True)
    arr = np.empty(len(out), dtype=object)
    arr[:] = out
    np.save(cache, arr, allow_pickle=True)
    return out


def test_card():
    from PIL import Image
    a = np.asarray(Image.open(TEST_CARD).convert("RGB"), dtype=np.uint8)
    h, w = a.shape[0] // 16 * 16, a.shape[1] // 16 * 16
    return a[:h, :w]


def batch(images, n, crop, rng, device, patches: float = 0.0):
    out = np.empty((n, crop, crop, 3), dtype=np.uint8)
    for i in range(n):
        im = images[rng.integers(len(images))]
        y = rng.integers(0, im.shape[0] - crop + 1)
        x = rng.integers(0, im.shape[1] - crop + 1)
        c = im[y:y + crop, x:x + crop]
        if rng.random() < 0.5:
            c = c[:, ::-1]
        if rng.random() < 0.5:
            c = c[::-1]
        out[i] = c
        if rng.random() < patches:
            out[i] = colour_patches(out[i], rng)
    t = torch.from_numpy(out).to(device)
    return t.permute(0, 3, 1, 2).float() / 255


# saturated colours with sharp edges (E27's observation, E35: the green / magenta edges
# blur by 8-24 px; DIV2K has few of them, so the networks learned them least)
PATCH_COLOURS = np.array([[255, 255, 255], [255, 255, 0], [0, 255, 255], [0, 255, 0], [255, 0, 255],
                          [255, 0, 0], [0, 0, 255], [0, 0, 0]], dtype=np.uint8)


def colour_patches(c: np.ndarray, rng) -> np.ndarray:
    """2-6 axis-aligned rectangles of the test card's bar colours on a crop."""
    c = c.copy()
    h, w = c.shape[:2]
    for _ in range(rng.integers(2, 7)):
        y0, x0 = rng.integers(0, h - 16), rng.integers(0, w - 16)
        y1, x1 = y0 + rng.integers(16, h // 2), x0 + rng.integers(16, w // 2)
        c[y0:y1, x0:x1] = PATCH_COLOURS[rng.integers(len(PATCH_COLOURS))]
    return c


def psnr(a, b):
    mse = ((a - b) ** 2).mean(dim=(1, 2, 3)).clamp(min=1e-10)
    return 10 * torch.log10(1 / mse)


MIN_SYMBOLS = 8      # as air's min_block_symbols: every carrier sees >= 2 pilot looks


def group_size(ch, n: int, batch: int) -> int:
    """How many pictures share one transmission so it has >= MIN_SYMBOLS OFDM symbols
    (a 256 x 256 crop alone is 2 symbols of air, where half the carriers see no pilot:
    the channel would be guessed from neighbours, wrong in a reverberant room)."""
    for g in range(1, batch + 1):
        if batch % g == 0 and ch.n_symbols(g * n) >= MIN_SYMBOLS:
            return g
    return batch


def through(model, ch, img, snr):
    if isinstance(ch, list):                     # several links: one per call, at random
        ch = ch[int(torch.randint(len(ch), (1,)))]
    """Pictures -> encoder -> (grouped) OFDM audio -> channel -> receiver -> decoder."""
    from model import permutation
    with torch.autocast("cuda", dtype=torch.bfloat16, enabled=img.is_cuda):
        z, shape = model.encode(img)
    B, n = z.shape
    g = group_size(ch, n, B)
    perm = permutation(g * n, z.device)          # spread each picture over the whole group
    zz = z.reshape(B // g, g * n)[:, perm]
    y = ch.channel(ch.transmit(zz), snr.reshape(B // g, g)[:, 0])
    zr, rel = ch.receive(y, g * n, track=ch.kind.startswith("fm_rf"))
    inv = torch.argsort(perm)
    zr, rel = zr[:, inv].reshape(B, n), rel[:, inv].reshape(B, n)
    with torch.autocast("cuda", dtype=torch.bfloat16, enabled=img.is_cuda):
        return model.decode(zr, rel, shape).float()


def validate(model, ch, val, card, snrs, device):
    model.eval()
    res = {}
    with torch.no_grad():
        for s in snrs:
            p = []
            for i in range(0, len(val), 8):
                img = val[i:i + 8]
                out = through(model, ch, img, torch.full((len(img),), float(s), device=device))
                p.append(psnr(out, img))
            c = through(model, ch, card, torch.full((1,), float(s), device=device))
            res[s] = (float(torch.cat(p).mean()), float(psnr(c, card)[0]), c)
    model.train()
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--name", required=True)
    ap.add_argument("--profile", default="air")
    ap.add_argument("--kind", default="air", choices=["air", "fm", "fm_rf", "fm_rf_wide", "fm_rf_mix"],
                    help="fm_rf*: the RF radio link (E35), --snr is then the CNR; fm_rf_mix: both links")
    ap.add_argument("--init", default=None, help="start from these weights (a model.pt; its c / width / arch)")
    ap.add_argument("--patches", type=float, default=0.0, help="share of crops with saturated colour patches")
    ap.add_argument("--c", type=int, default=16, help="latent channels: C/2 complex values per 16x16 patch")
    ap.add_argument("--width", type=int, default=160)
    ap.add_argument("--arch", default="conv", choices=["conv", "hybrid"],
                    help="conv = air_c16's; hybrid = windowed attention at 1/8 and 1/16 (ROADMAP 23)")
    ap.add_argument("--blocks", type=int, default=4, help="hybrid: attention blocks per stage")
    ap.add_argument("--resume", action="store_true",
                    help="continue out/e27/NAME from its last checkpoint (same command line + --resume)")
    ap.add_argument("--papr", type=float, default=14.0, help="TX PAPR target dB (air-analog: 14)")
    ap.add_argument("--snr", type=float, nargs=2, default=(10.0, 45.0), help="training SNR range (dB in 3 kHz)")
    ap.add_argument("--crop", type=int, default=256)
    ap.add_argument("--batch", type=int, default=16)
    ap.add_argument("--steps", type=int, default=30000)
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--val-every", type=int, default=1000)
    ap.add_argument("--seed", type=int, default=1)
    args = ap.parse_args()

    device = "cuda" if torch.cuda.is_available() else "cpu"
    torch.backends.cudnn.benchmark = True
    torch.manual_seed(args.seed)
    rng = np.random.default_rng(args.seed)
    out = ROOT / "out" / "e27" / args.name
    out.mkdir(parents=True, exist_ok=True)
    (out / "args.json").write_text(json.dumps(vars(args), indent=1))

    train = load_set("train")
    valid = load_set("valid")
    if not train:
        print("no DIV2K found: training on the test card only (smoke test)")
        train = valid = [test_card()] * 4
    rv = np.random.default_rng(123)
    val = batch(valid, 24, args.crop, rv, device)
    card = torch.from_numpy(test_card().copy()).to(device).permute(2, 0, 1)[None].float() / 255

    kinds = ["fm_rf", "fm_rf_wide"] if args.kind == "fm_rf_mix" else [args.kind]
    chs = [OfdmChannel(args.profile, k, args.papr, device=device, seed=args.seed + i) for i, k in enumerate(kinds)]
    ch = chs[0] if len(chs) == 1 else chs
    if args.init:                                # fine-tuning: the network of those weights
        init = torch.load(ROOT / "python" / args.init if not Path(args.init).is_absolute() else args.init,
                          map_location=device)
        a0 = init["args"]
        args.c, args.width, args.arch, args.blocks = a0["c"], a0["width"], a0.get("arch", "conv"), a0.get("blocks", 4)
    model = DeepJSCC(args.c, args.width, args.arch, args.blocks).to(device)
    if args.init and not args.resume:
        model.load_state_dict(init["model"])
    (out / "args.json").write_text(json.dumps(vars(args), indent=1))   # with the network's own shape
    opt = torch.optim.Adam(model.parameters(), lr=args.lr)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, args.steps, eta_min=args.lr / 20)
    first, log, run = 1, [], 0.0
    ckpt = out / "checkpoint.pt"
    if args.resume and ckpt.exists():
        # Pause / resume (ROADMAP 23): everything that makes the next step what it would
        # have been: weights, Adam's moments, the learning-rate schedule, the random states.
        st = torch.load(ckpt, map_location=device, weights_only=False)
        model.load_state_dict(st["model"])
        opt.load_state_dict(st["opt"])
        sched.load_state_dict(st["sched"])
        rng.bit_generator.state = st["np_rng"]
        torch.set_rng_state(st["torch_rng"].cpu())
        if device == "cuda" and st.get("cuda_rng") is not None:
            torch.cuda.set_rng_state(st["cuda_rng"].cpu())
        first, log, run = st["step"] + 1, st["log"], st["run"]
        print(f"resumed at step {first} of {args.steps}", flush=True)

    def save_checkpoint(step):
        torch.save({"model": model.state_dict(), "opt": opt.state_dict(), "sched": sched.state_dict(),
                    "np_rng": rng.bit_generator.state, "torch_rng": torch.get_rng_state(),
                    "cuda_rng": torch.cuda.get_rng_state() if device == "cuda" else None,
                    "step": step, "log": log, "run": run, "args": vars(args)}, ckpt.with_suffix(".tmp"))
        ckpt.with_suffix(".tmp").replace(ckpt)        # never a half-written checkpoint
    pause_file = out / "PAUSE"
    pause_file.unlink(missing_ok=True)
    n_card = card.shape[2] // 16 * card.shape[3] // 16 * args.c // 2
    n_crop = (args.crop // 16) ** 2 * args.c // 2
    print(f"{args.name}: {args.profile}/{args.kind}, C={args.c} (ratio 1/{1536 / args.c:.0f}), "
          f"{sum(p.numel() for p in model.parameters()) / 1e6:.2f} M parameters; "
          f"airtime: test card {card.shape[3]}x{card.shape[2]} {chs[0].airtime_s(n_card):.2f} s, "
          f"{args.crop}x{args.crop} {chs[0].airtime_s(n_crop):.2f} s", flush=True)
    snrs = [args.snr[0], (args.snr[0] + args.snr[1]) / 2, args.snr[1]]
    def train_step(step):
        nonlocal run
        img = batch(train, args.batch, args.crop, rng, device, args.patches)
        snr = torch.empty(args.batch, device=device).uniform_(*args.snr)
        loss = ((through(model, ch, img, snr) - img) ** 2).mean()
        opt.zero_grad(set_to_none=True)
        loss.backward()
        torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
        opt.step()
        sched.step()
        run = 0.98 * run + 0.02 * loss.item() if step > 1 else loss.item()
        if step == first + 49:
            per = (time.time() - t0) / 50
            print(f"plan: {args.steps} steps x {per * 1000:.0f} ms = ~{args.steps * per / 60:.0f} min "
                  f"(+ validation)", flush=True)
        if step % args.val_every == 0 or step == args.steps:
            res = validate(model, ch, val, card, snrs, device)
            el = time.time() - t0
            line = (f"step {step:6} train PSNR {10 * math.log10(1 / max(run, 1e-10)):5.2f}  "
                    + "  ".join(f"SNR {s:4.0f}: {v[0]:5.2f} / card {v[1]:5.2f}" for s, v in res.items())
                    + f"   {el / 60:5.1f} min, ~{el / (step - first + 1) * (args.steps - step) / 60:.0f} min left")
            print(line, flush=True)
            log.append({"step": step, **{str(s): v[:2] for s, v in res.items()}})
            (out / "log.json").write_text(json.dumps(log, indent=1))
            torch.save({"model": model.state_dict(), "args": vars(args), "step": step}, out / "model.pt")
            save_checkpoint(step)
            from PIL import Image
            pics = [res[s][2][0].permute(1, 2, 0).clamp(0, 1).cpu().numpy() for s in snrs]
            Image.fromarray((np.concatenate([card[0].permute(1, 2, 0).cpu().numpy()] + pics, axis=1)
                             * 255).astype(np.uint8)).save(out / "card.png")

    t0 = time.time()
    step = first - 1
    try:
        for step in range(first, args.steps + 1):
            train_step(step)
            if pause_file.exists():
                print(f"PAUSE file: paused after step {step}; continue with the same command + --resume", flush=True)
                save_checkpoint(step)
                pause_file.unlink(missing_ok=True)
                return
    except KeyboardInterrupt:
        print(f"Ctrl+C: paused after step {step}; continue with the same command + --resume", flush=True)
        save_checkpoint(step)
        return


if __name__ == "__main__":
    main()
