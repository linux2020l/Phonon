"""Replay the saved live recordings with the current receiver: a regression check on real
sound (speaker -> room -> microphone), next to the simulator's tests.

Every recording is cut into its transmissions (a header with first_block 0 starts one) and
each transmission is decoded on its own, so a recording with eight test transmissions gives
eight results. Per transmission: complete or not, codewords lost (after the second pass),
codewords failed in the first pass (a finer measure: the second pass hides small changes),
and the block SNR (DemodResult.snr_db, median and minimum over the blocks).

    python live_regress.py run ../out/regress/NAME.json [GLOB ...]   # ~5-15 min, all cores
    python live_regress.py run ../out/regress/old.json --rev checkpoint-1024qam-live
    python live_regress.py run ../out/regress/core.json --core
    python live_regress.py compare ../out/regress/A.json ../out/regress/B.json

--core: the Rust core's receiver (phonon/rust_core.py, what the apps run) instead of the
Python reference; compare the two to see that the apps receive what the reference does.

--rev: the receiver of another commit or tag (its python/phonon, extracted once to
out/regress/rev/), e.g. a checkpoint (docs/VERSIONS.md). An older receiver reads only its
own header version: recordings made before header v7 need a receiver from before v7.
Receivers before 2026-11-27 report no per-block events: first-pass failures and SNR "-".

GLOBs are relative to the project root; the default is DEFAULT_GLOBS (every recording
under out/live/, not the transmitted test files). The recordings stay in out/ (never in
git); the JSON says which commit made it.
"""
from __future__ import annotations

import argparse
import functools
import json
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Recordings only: ab.wav, old_new.wav, levels.wav and voice_tx.wav in out/live are the
# files that were PLAYED, probe recordings have no transmission in them.
DEFAULT_GLOBS = ["out/live/live_*.wav", "out/live/phone/*live_*.wav",
                 "out/live/morning/rec*.wav", "out/live/ab_pilot/rec*.wav",
                 "out/live/ab_pilot/*_rec.wav"]
SKIP = ("probe", "_ir.wav")
SR = 48000
LEAD_S = 0.5            # audio kept before a transmission's first preamble
# The receiver's package: "phonon"; revisions before the rename (2026-11-28, the checkpoint
# tags among them) call it "imgsound". one_file sets it per revision.
PKG = "phonon"


def _mod(name: str):
    import importlib
    return importlib.import_module(f"{PKG}.{name}")


def _starts(x) -> list[int]:
    """Sample positions where a transmission begins (its first segment's preamble)."""
    pipeline, sync = _mod("pipeline"), _mod("sync")
    out = []
    for s in sync.find_all_preambles(x, SR):
        h, _ = pipeline._read_header(x, s, SR)
        if h is not None and not getattr(h, "postamble", False) and h.first_block == 0:
            out.append(s.start)
    return out


def _decode(x) -> dict:
    """One transmission: what the receiver made of it."""
    import numpy as np
    pipeline = _mod("pipeline")
    blocks = []

    def events(kind, **d):
        if kind == "block":
            blocks.append(d)
    t0 = time.perf_counter()
    try:
        r = pipeline.receive(x, events=events)
        res = dict(ok=bool(r.ok), modem=r.modem, fec=r.fec, depth=r.interleave_depth,
                   total=r.codewords_total, lost=r.codewords_failed,
                   objects=f"{sum(v is not None for v in r.objects.values())}/{len(r.objects)}")
    except pipeline.ReceiveError as e:
        res = dict(ok=False, error=str(e)[:90])
        n = re.search(r"in (\d+) codewords", str(e))   # "No valid packet in N codewords"
        if n:
            res["total"] = res["lost"] = int(n.group(1))
    res["first_fail"] = sum(b["n"] - b["ok"] for b in blocks)
    if not blocks and res.get("total"):
        res["first_fail"] = None      # a receiver without "block" events (before E21)
    snr = [b["snr_db"] for b in blocks if b.get("snr_db") is not None]
    res["snr_med"] = round(float(np.median(snr)), 1) if snr else None
    res["snr_min"] = round(float(np.min(snr)), 1) if snr else None
    res["seconds"] = round(time.perf_counter() - t0, 1)
    return res


def one_file(path: str, pkg: str | None = None, core: bool = False) -> list[tuple[str, dict]]:
    global PKG
    sys.path.insert(0, pkg or str(ROOT / "python"))   # before the first import of the package
    PKG = "imgsound" if pkg and (Path(pkg) / "imgsound").exists() else "phonon"
    audio_io = _mod("audio_io")
    if core:
        rust_core = _mod("rust_core")
        if not rust_core.enable():
            raise SystemExit("--core: the core's module is not built (maturin develop)")
    x, _ = audio_io.load_recording(path)
    name = Path(path).relative_to(ROOT / "out" / "live").as_posix()
    starts = _starts(x)
    if len(starts) <= 1:              # one transmission (or none found by its start)
        return [(name, dict(at_s=round(starts[0] / SR, 1) if starts else None) | _decode(x))]
    out = []
    lead = int(LEAD_S * SR)
    for i, s in enumerate(starts):
        end = starts[i + 1] - lead if i + 1 < len(starts) else len(x)
        out.append((f"{name}#{i}", dict(at_s=round(s / SR, 1)) | _decode(x[max(0, s - lead):end])))
    return out


def _git(*args) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True,
                          check=True).stdout.strip()


def _checkout(rev: str) -> tuple[str, str]:
    """(folder holding that revision's package, its name for the JSON). The package is
    python/phonon, or python/imgsound before the rename."""
    sha = _git("rev-parse", "--short", f"{rev}^{{commit}}")
    folder = ROOT / "out" / "regress" / "rev" / sha
    name = "phonon" if subprocess.run(["git", "cat-file", "-e", f"{sha}:python/phonon"], cwd=ROOT,
                                      capture_output=True).returncode == 0 else "imgsound"
    if not (folder / name).exists():
        folder.mkdir(parents=True, exist_ok=True)
        tar = folder / "src.tar"
        _git("archive", "-o", str(tar), sha, f"python/{name}")
        import tarfile
        with tarfile.open(tar) as t:
            for m in t.getmembers():               # python/phonon/x.py -> phonon/x.py
                m.name = m.name.split("/", 1)[1] if "/" in m.name else m.name
                if hasattr(tarfile, "data_filter"):   # Python 3.12+ / 3.10.12+: no odd paths
                    t.extract(m, folder, filter="data")
                else:
                    t.extract(m, folder)
        tar.unlink()
    return str(folder), f"{rev} ({sha})" if rev != sha else sha


def run(out: Path, globs: list[str], rev: str | None = None, core: bool = False) -> None:
    files = sorted({str(f) for g in globs for f in ROOT.glob(g)
                    if not any(k in f.name for k in SKIP)})
    pkg, commit = _checkout(rev) if rev else (None, _git("describe", "--always", "--dirty", "--exclude", "*"))
    base = Path(pkg or ROOT / "python")
    vfile = next((base / n / "versions.py" for n in ("phonon", "imgsound") if (base / n).exists()),
                 base / "phonon" / "versions.py")
    m = re.search(r'RX_VERSION = "([^"]+)"', vfile.read_text()) if vfile.exists() else None
    commit += f" {m.group(1)}" if m else ""          # receiver version (docs/VERSIONS.md)
    commit += " core" if core else ""
    print(f"{len(files)} recordings, {os.cpu_count()} cores, receiver {commit}")
    t0 = time.time()
    res = {}
    with ProcessPoolExecutor(max(1, (os.cpu_count() or 2) - 1)) as ex:
        for i, items in enumerate(ex.map(functools.partial(one_file, pkg=pkg, core=core), files), 1):
            for k, v in items:
                res[k] = v
                print(f"[{i}/{len(files)} {time.time() - t0:5.0f} s] {k:44} {_fmt(v)}", flush=True)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(dict(commit=commit, results=res), indent=1))
    print(_totals(res), f"\n-> {out} ({commit}, {time.time() - t0:.0f} s)")


def _fmt(d: dict) -> str:
    first = "-" if d["first_fail"] is None else d["first_fail"]
    if "error" in d:
        return f"ERR {d['error'][:34]:34} 1st {first:<4}"
    snr = f"{d['snr_med']:5.1f}" if d["snr_med"] is not None else "    -"
    return (f"{'OK ' if d['ok'] else 'no '}{(d['modem'] or '')[:12]:12} lost {d['lost']:4}/"
            f"{d['total']:<4} 1st {first:<4} SNR {snr}")


def _unreadable(d: dict) -> bool:
    """No header could be read: a recording in another header version than the
    receiver's (before / after v7, 2026-11-26). Left out of the totals."""
    return "but no header" in d.get("error", "")


def _totals(res: dict) -> str:
    use = [d for d in res.values() if not _unreadable(d)]
    ok = sum(d["ok"] for d in use)
    # a transmission without one valid packet: all its codewords lost
    lost = sum(d.get("lost", d["first_fail"] or 0) for d in use)   # older JSON: no "lost"
    first = sum(d["first_fail"] or 0 for d in use)
    return (f"{ok}/{len(use)} complete, {lost} codewords lost, {first} first-pass failures"
            f" ({len(res) - len(use)} with no readable header: older formats, not counted)")


def compare(a_path: Path, b_path: Path) -> None:
    a, b = (json.loads(p.read_text()) for p in (a_path, b_path))
    print(f"A = {a['commit']}   B = {b['commit']}")
    ra, rb = a["results"], b["results"]
    key = lambda d: (d["ok"], d.get("lost", d["first_fail"]), d["first_fail"])  # older JSON: no "lost" on errors
    changed = 0
    for k in sorted(set(ra) | set(rb)):
        x, y = ra.get(k), rb.get(k)
        if x is None or y is None or key(x) != key(y):
            changed += 1
            print(f"{k:44} | {_fmt(x) if x else '-':62} | {_fmt(y) if y else '-'}")
    print(f"{changed} transmissions differ")
    print("A:", _totals(ra))
    print("B:", _totals(rb))


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("out", type=Path)
    r.add_argument("globs", nargs="*", default=DEFAULT_GLOBS)
    r.add_argument("--rev", help="commit or tag whose receiver to use (default: this one)")
    r.add_argument("--core", action="store_true", help="the Rust core's receiver (as the apps)")
    c = sub.add_parser("compare")
    c.add_argument("a", type=Path)
    c.add_argument("b", type=Path)
    args = ap.parse_args()
    if args.cmd == "run":
        run(args.out, args.globs, args.rev, args.core)
    else:
        compare(args.a, args.b)


if __name__ == "__main__":
    main()
