"""Live recordings in the lab: find them, and decode every transmission in one with the
core's stream receiver (the apps' receiver; DECISIONS I4). Used by abtest.py and E29.

The regression check of the receiver on live sound is core/examples/stream_regress.rs
(docs/COMMANDS.md); this module is for tools that need the per-block details in Python.

    files(GLOBS)            the recordings under out/live/ and out/hwtest/ (the played test files left out)
    transmissions(x)        one dict per transmission the receiver finished (see below)
"""
from __future__ import annotations

import subprocess
from pathlib import Path

import numpy as np
import phonon_core as _core

from . import ROOT

SR = 48000
CHUNK = SR // 10            # fed in 100 ms pieces, as a microphone gives them
# Recordings only: ab.wav, old_new.wav, levels.wav and voice_tx.wav in out/live are the
# files that were PLAYED; probe recordings have no transmission in them.
DEFAULT_GLOBS = ["out/live/live_*.wav", "out/live/phone/*live_*.wav",
                 "out/live/morning/rec*.wav", "out/live/ab_pilot/rec*.wav",
                 "out/live/ab_pilot/*_rec.wav", "out/hwtest/run*/live_*.wav"]
# (as stream_regress.rs: "_C_" = cuts of a recording that is there whole)
SKIP = ("probe", "_ir.wav", "_C_")


def files(globs=DEFAULT_GLOBS) -> list[Path]:
    """The recordings matching these globs (relative to the project root), sorted."""
    return sorted({f for g in globs for f in ROOT.glob(g) if not any(k in f.name for k in SKIP)})


def git(*args) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True,
                          check=True).stdout.strip()


def transmissions(x: np.ndarray) -> list[dict]:
    """Every transmission in a recording (48 kHz mono), in order, as the apps' receiver
    finished it (no memory between them: each is judged on its own). Per transmission:
      at_s       where its first preamble was heard (None: no header read)
      ok         every object complete
      modem, fec, depth, total, lost    (codewords: all, failed after the second pass)
      objects    "complete/all"; result: the core's result dict (objects, layout, ...)
      blocks     [{block, ok, n, snr_db, modem, fec}]: the first pass, block by block
      first_fail codewords failed in the first pass (a finer measure than lost)
      snr_med, snr_min   of the blocks' SNR
      error      why nothing was received (then ok False and no result)
    """
    rx = _core.StreamReceiver(True, True, None)
    out, blocks = [], []

    def take():
        for t in rx.take_events():
            if t[0] == "block":
                _, block, ok, n, snr, modem, fec = t
                blocks.append(dict(block=block, ok=ok, n=n, snr_db=snr, modem=modem, fec=fec))
            elif t[0] == "done":
                out.append(_summary(t[1], t[2], blocks[:]))
                blocks.clear()

    for i in range(0, len(x), CHUNK):
        rx.feed_bytes(np.ascontiguousarray(x[i:i + CHUNK], dtype="<f8").tobytes())
        take()
    rx.flush()
    take()
    return out


def _summary(r: dict | None, reason: str, blocks: list[dict]) -> dict:
    snr = [b["snr_db"] for b in blocks if b["snr_db"] is not None]
    d = dict(blocks=blocks, first_fail=sum(b["n"] - b["ok"] for b in blocks),
             snr_med=round(float(np.median(snr)), 1) if snr else None,
             snr_min=round(float(np.min(snr)), 1) if snr else None)
    if r is None:
        return dict(at_s=None, ok=False, error=(reason or "nothing found")[:90], **d)
    objs = r["objects"]
    return dict(at_s=round(r["preamble_start_s"], 1), ok=all(v is not None for v in objs.values()),
                modem=r["modem"], fec=r["fec"], depth=r["interleave_depth"],
                total=r["codewords_total"], lost=r["codewords_failed"],
                objects=f"{sum(v is not None for v in objs.values())}/{len(objs)}", result=r, **d)
