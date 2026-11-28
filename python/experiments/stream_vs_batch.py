"""ROADMAP 22, step 1: what does the live (streaming) receiver lose against the offline pass?

Every live recording is cut into its transmissions as live_regress.py does, and each one is
received three ways (Python reference, the same code the core runs):
  batch     pipeline.receive over the whole transmission ("Open recording", decode.py);
  stream    stream.StreamReceiver fed in 100 ms pieces, as the apps listen (its final batch
            pass sees only the last KEEP_S = 60 s);
  keep_all  the same, keeping all the audio for that final pass (ROADMAP 22's first option).
Per transmission: complete or not, source packets received / needed, and for the stream
whether the result came live or from its final batch pass. Then the transmissions batch
completes and stream does not, the cause hinted by the numbers.

    python experiments/stream_vs_batch.py                 # all live recordings (~15-30 min, all cores)
    python experiments/stream_vs_batch.py --limit 20      # the first 20 recordings (smoke test)
"""
from __future__ import annotations

import argparse
import json
import os
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import live_regress as lr                      # noqa: E402

ROOT = HERE.parents[1]
OUT = ROOT / "out" / "regress" / "stream_vs_batch.json"
PIECE = 4800                                   # 100 ms, as the apps' recorder blocks


def _summary(r) -> dict:
    if r is None:
        return dict(ok=False, got=0, k=0)
    return dict(ok=bool(r.ok), got=int(r.symbols_received), k=int(r.k),
                objects=f"{r.objects_complete}/{len(r.objects)}", lost=int(r.codewords_failed),
                total=int(r.codewords_total))


def _stream(x, keep_s: float) -> dict:
    from phonon import stream
    rx = stream.StreamReceiver(keep_s=keep_s, ultra=True)       # as the apps: both bands
    for i in range(0, len(x), PIECE):
        rx.feed(x[i:i + PIECE])
    rx.flush()
    # the transmission's result: the best one reported (a recording piece may also hold the
    # tail of the previous transmission: that one is never better than the real one)
    best, src = None, None
    for r, s in zip(rx.results, rx.sources):
        if r is not None and (best is None or (r.ok, r.symbols_received) > (best.ok, best.symbols_received)):
            best, src = r, s
    return _summary(best) | dict(source=src)


def _batch(x) -> dict:
    from phonon import pipeline
    try:
        return _summary(pipeline.receive(x))
    except pipeline.ReceiveError as e:
        return dict(ok=False, got=0, k=0, error=str(e)[:60])


def one_file(path: str) -> list[tuple[str, dict]]:
    sys.path.insert(0, str(ROOT / "python"))
    from phonon import audio_io
    x, _ = audio_io.load_recording(path)
    name = Path(path).relative_to(ROOT / "out" / "live").as_posix()
    starts = lr._starts(x)
    lead = int(lr.LEAD_S * lr.SR)
    parts = [(name, x)] if len(starts) <= 1 else [
        (f"{name}#{i}", x[max(0, s - lead):(starts[i + 1] - lead if i + 1 < len(starts) else len(x))])
        for i, s in enumerate(starts)]
    out = []
    for key, seg in parts:
        t0 = time.perf_counter()
        d = dict(seconds=round(len(seg) / lr.SR, 1), batch=_batch(seg), stream=_stream(seg, 60.0))
        # keep_all only differs when the transmission is longer than the 60 s kept
        d["keep_all"] = _stream(seg, len(seg) / lr.SR + 5) if len(seg) > 55 * lr.SR else d["stream"]
        d["cpu_s"] = round(time.perf_counter() - t0, 1)
        out.append((key, d))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--limit", type=int, default=0)
    a = ap.parse_args()
    files = sorted({str(f) for g in lr.DEFAULT_GLOBS for f in ROOT.glob(g)
                    if not any(k in f.name for k in lr.SKIP)})
    if a.limit:
        files = files[: a.limit]
    print(f"{len(files)} recordings on {os.cpu_count() - 4} workers", flush=True)
    res, t0 = {}, time.time()
    with ProcessPoolExecutor(max(1, os.cpu_count() - 4)) as ex:     # leave room for a GPU training
        for i, items in enumerate(ex.map(one_file, files), 1):
            for k, v in items:
                res[k] = v
            el = time.time() - t0
            print(f"[{i}/{len(files)}] {el:5.0f} s, ~{el / i * (len(files) - i):.0f} s left", flush=True)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(res, indent=1))
    report(res)


def report(res: dict):
    use = {k: v for k, v in res.items() if "no header" not in v["batch"].get("error", "")}
    n = len(use)
    for mode in ("batch", "stream", "keep_all"):
        ok = sum(v[mode]["ok"] for v in use.values())
        print(f"{mode:9} {ok}/{n} complete")
    live = sum(v["stream"]["ok"] and v["stream"].get("source") == "live" for v in use.values())
    print(f"stream complete already LIVE (no final pass needed): {live}")
    print("\nbatch complete, stream not:")
    for k, v in sorted(use.items()):
        b, s, ka = v["batch"], v["stream"], v["keep_all"]
        if b["ok"] and not s["ok"]:
            print(f"  {k:48} {v['seconds']:6.1f} s  batch {b['got']}/{b['k']}  stream {s['got']}/{s['k']} "
                  f"({s.get('source')})  keep_all {'OK' if ka['ok'] else f'{ka['got']}/{ka['k']}'}")
    print("\nstream complete, batch not:")
    for k, v in sorted(use.items()):
        if v["stream"]["ok"] and not v["batch"]["ok"]:
            print(f"  {k:48} {v['seconds']:6.1f} s  batch {v['batch'].get('got')}/{v['batch'].get('k')}")
    print("\nneither complete, but batch has more packets:")
    for k, v in sorted(use.items()):
        b, s = v["batch"], v["stream"]
        if not b["ok"] and not s["ok"] and b["got"] > s["got"]:
            print(f"  {k:48} batch {b['got']}/{b['k']}  stream {s['got']}/{s['k']}")


if __name__ == "__main__":
    main()
