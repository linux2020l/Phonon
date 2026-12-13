"""Our SSTV receiver's picture LIVE against its FINAL one, on the recordings of a
loopback_bench night (play --record-rx). A test tool only, not part of Phonon.

live = the last picture before the sstv_done event (what the app showed), final = the
picture after it (finish(): the lines not drawn yet, or every line again when the clock
wandered). Both are scored like the other programs in loopback_bench's sstv report
(aligned PSNR / SSIM). The SSTV night of 2026-12-13 (DESIGN E43) found finish() made 45
of 159 pictures worse than live with one straight-fit redraw; RX-25 keeps the live lines.

    & $py lab/sstv_live_vs_final.py sstv_s1 [--tag T] [--every N] [--only N]

Writes out/loopback/NAME/ours_live[_T]/{WAV}_live.png, {WAV}_final.png and
live_vs_final[_T].csv; prints the mean aligned SSIM (PSNR) per mode x channel x SNR. About
10 s per recording (a new receiver for each: nothing kept between points).
"""
import argparse
import csv
import json
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]   # python/
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "lab"))
from phonon import app  # noqa: E402
import loopback_bench as lb  # noqa: E402

STEP = 9600  # bytes fed at a time = 0.1 s of 16-bit mono at 48 kHz: a fine "just before done"


def live_and_final(wav: Path):
    """(live png bytes or None, final png bytes or None, sstv_done event or None)."""
    live = final = done = None
    with app.Receiver() as rx, open(wav, "rb") as f:
        def feed(data, end=False):
            nonlocal live, final, done
            ev = rx.wav_bytes(data, end=end)
            kinds = [k for k, _ in ev]
            if "sstv_done" in kinds:
                if done is None:   # the first picture only (one per WAV)
                    done = dict(ev[kinds.index("sstv_done")][1])
                    final = rx.call("sstv_png")
            elif done is None and ("sstv_progress" in kinds or "sstv_start" in kinds):
                live = rx.call("sstv_png")   # the newest snapshot so far
        while chunk := f.read(STEP):
            feed(chunk)
        feed(b"", end=True)
    return live, final, done


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("name")
    ap.add_argument("--only", type=int, default=0)
    ap.add_argument("--tag", default="", help="another output folder / csv (a changed receiver)")
    ap.add_argument("--every", type=int, default=1, help="every N-th point only")
    a = ap.parse_args()
    base = lb.OUT / a.name
    rows = [json.loads(l) for l in (base / "journal.jsonl").open()]
    refs = {"sstv_r36": base.parent / "sstv_refs" / "ref_r36_as_sent.png"}
    ref0 = base.parent / "sstv_refs" / "ref_640x496_pd120.png"
    out = base / ("ours_live" + (f"_{a.tag}" if a.tag else ""))
    out.mkdir(exist_ok=True)
    res = []
    for i, r in enumerate(rows[: a.only or None]):
        if i % a.every:
            continue
        wav = base / "rx_wav" / r["wav"]
        stem = Path(r["wav"]).stem
        lp, fp = out / f"{stem}_live.png", out / f"{stem}_final.png"
        if not (lp.exists() and fp.exists()):
            live, final, done = live_and_final(wav)
            if live: lp.write_bytes(live)
            if final: fp.write_bytes(final)
        ref = refs.get(r["source"], ref0)
        ql = lb.aligned_quality(lp, ref) if lp.exists() else None
        qf = lb.aligned_quality(fp, ref) if fp.exists() else None
        res.append({"index": i, "wav": r["wav"], "mode": r["source"], "channel": r["channel"],
                    "snr_db": r["snr_db"], "trial": r["trial"],
                    "live_psnr": ql and ql[0], "live_ssim": ql and ql[1],
                    "final_psnr": qf and qf[0], "final_ssim": qf and qf[1]})
        f = lambda q: f"{q[0]:5.1f}/{q[1]:.2f}" if q else "   -/-  "
        print(f"[{i + 1}/{len(rows)}] {r['source']:10s} {r['channel']:3s} {r['snr_db']:5g} "
              f"live {f(ql)}  final {f(qf)}", flush=True)
    with (base / f"live_vs_final{'_' + a.tag if a.tag else ''}.csv").open("w", newline="") as fh:
        w = csv.DictWriter(fh, fieldnames=list(res[0]))
        w.writeheader()
        w.writerows(res)
    print("\nmean aligned SSIM live -> final (PSNR dB live -> final)")
    for mode in dict.fromkeys(x["mode"] for x in res):
        for ch in dict.fromkeys(x["channel"] for x in res):
            cells = []
            for s in sorted({x["snr_db"] for x in res}):
                v = [x for x in res if x["mode"] == mode and x["channel"] == ch and x["snr_db"] == s
                     and x["live_ssim"] is not None and x["final_ssim"] is not None]
                if v:
                    m = lambda k: np.mean([x[k] for x in v])
                    cells.append(f"{s:g}: {m('live_ssim'):.2f}->{m('final_ssim'):.2f} "
                                 f"({m('live_psnr'):.1f}->{m('final_psnr'):.1f})")
            print(f"{mode:10s} {ch:3s} " + " | ".join(cells))
    return 0


if __name__ == "__main__":
    sys.exit(main())
