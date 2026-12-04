"""E29: calibrate the receiver's "needs ~N dB" marks (rx_status.need_db) on live sound.

The marks were measured on AWGN (DESIGN E21). The author sees modems decode below them in
a room, so this replays every live recording through the apps' stream receiver
(phonon/recordings.py: every transmission on its own), and keeps every data block it reports: its displayed SNR
(DemodResult.snr_db) and how many of its codewords decoded in the FIRST pass (what the live
receiver shows). Per modulation + FEC rate it then finds:

    mark50   the SNR that best splits blocks with >= half their codewords decoded from
             those with fewer (fewest blocks on the wrong side): the live counterpart of the
             AWGN mark (codeword error rate 0.5);
    clean    the lowest SNR of a block with ALL codewords decoded;
    complete the lowest median SNR of a transmission that completed (after the second
             pass and the fountain code: what "Try harder" / repair can still pull out).

    python experiments/e29_snr_marks.py            # ~5-10 min on all cores -> out/e29/
    python experiments/e29_snr_marks.py --report   # only the tables, from out/e29/blocks.json

Runs on the Rust core's receiver (what the apps run). Recordings in a header older than the
receiver's cannot be read and give nothing. Not normative: display marks only.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from phonon import recordings  # noqa: E402

OUT = recordings.ROOT / "out" / "e29"
# the lab's recordings plus everything pulled from the phone app (recordings/ holds the
# full set; phone/*.wav are copies of some of them).
GLOBS = recordings.DEFAULT_GLOBS + ["out/live/phone/recordings/live_*.wav"]
STAMP = re.compile(r"live_\d{8}_\d{6}")
ORDER = ["bpsk", "qpsk", "16qam", "64qam", "256qam", "1024qam", "4096qam"]   # slowest first


def _files() -> list[str]:
    """Every recording once: copies of the same take (same live_DATE_TIME stamp) count once."""
    seen, out = set(), []
    for f in recordings.files(GLOBS):
        m = STAMP.search(f.name)
        key = m.group(0) if m else str(f)
        if key not in seen:
            seen.add(key)
            out.append(str(f))
    return out


def one_file(path: str) -> list[tuple[str, dict]]:
    """Every transmission of a recording: ok, modem, fec and its blocks (first pass)."""
    from phonon import audio_io
    x, _ = audio_io.load_recording(path)
    name = Path(path).relative_to(recordings.ROOT / "out" / "live").as_posix()
    out = []
    for i, t in enumerate(recordings.transmissions(x)):
        blocks = [dict(snr=b["snr_db"], ok=b["ok"], n=b["n"], modem=b["modem"], fec=b["fec"])
                  for b in t["blocks"]]
        res = dict(ok=t["ok"], modem=t.get("modem"), fec=t.get("fec"), blocks=blocks)
        if "error" in res:
            res["error"] = t["error"]
        out.append((f"{name}#{i}", res))
    return out


def run() -> dict:
    files = _files()
    print(f"{len(files)} recordings on {max(1, (os.cpu_count() or 2) - 1)} workers")
    t0, res = time.time(), {}
    with ProcessPoolExecutor(max(1, (os.cpu_count() or 2) - 1)) as ex:
        for i, items in enumerate(ex.map(one_file, files), 1):
            for k, v in items:
                res[k] = v
                if v["blocks"]:
                    print(f"[{i}/{len(files)} {time.time() - t0:4.0f} s] {k:44} "
                          f"{'OK ' if v['ok'] else 'no '}{v.get('modem') or '':16} "
                          f"{len(v['blocks'])} blocks", flush=True)
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "blocks.json").write_text(json.dumps(dict(commit=recordings.git("describe", "--always", "--dirty"),
                                                     results=res), indent=1))
    print(f"-> {OUT / 'blocks.json'} ({time.time() - t0:.0f} s)")
    return res


def _modulation(modem: str) -> str:
    """"air-1024qam-lo64@300-9000" -> "1024qam" (an uneven modem: its main modulation)."""
    parts = modem.split("@")[0].split("-")
    return parts[1] if len(parts) > 1 else parts[0]


def _split(points: list[tuple[float, bool]]) -> float | None:
    """The SNR that best separates good (True) from bad blocks: fewest on the wrong side,
    the middle of the best gap. None when there are no bad or no good blocks."""
    if not points or all(g for _, g in points) or not any(g for _, g in points):
        return None
    pts = sorted(points)
    best, at = None, None
    for i in range(len(pts) + 1):      # threshold between pts[i-1] and pts[i]
        wrong = sum(g for _, g in pts[:i]) + sum(not g for _, g in pts[i:])
        if best is None or wrong < best:
            lo = pts[i - 1][0] if i else pts[0][0] - 1
            hi = pts[i][0] if i < len(pts) else pts[-1][0] + 1
            best, at = wrong, (lo + hi) / 2
    return at


def report(res: dict) -> str:
    import phonon_core
    groups = defaultdict(lambda: dict(blocks=[], complete=[], failed=[], modems=set()))
    for v in res.values():
        bl = [b for b in v["blocks"] if b["snr"] is not None and b["modem"]]
        if not bl:
            continue
        for b in bl:
            g = groups[(_modulation(b["modem"]), b["fec"])]
            g["blocks"].append(b)
            g["modems"].add(b["modem"].split("@")[0])
        snrs = sorted(b["snr"] for b in bl)
        med = snrs[len(snrs) // 2]
        g = groups[(_modulation(bl[0]["modem"]), bl[0]["fec"])]
        (g["complete"] if v["ok"] else g["failed"]).append(med)
    order = ORDER
    lines = ["| modulation | FEC | blocks (good/bad) | AWGN mark | live mark50 | clean (lowest) "
             "| complete (lowest median) | transmissions ok/all | modems |",
             "|---|---|---|---|---|---|---|---|---|"]
    for (mod, fec), g in sorted(groups.items(), key=lambda kv: (order.index(kv[0][0])
                                                               if kv[0][0] in order else 99, kv[0][1])):
        pts = [(b["snr"], b["ok"] * 2 >= b["n"]) for b in g["blocks"]]
        good = sum(p[1] for p in pts)
        m50 = _split(pts)
        clean = min((b["snr"] for b in g["blocks"] if b["ok"] == b["n"]), default=None)
        comp = min(g["complete"], default=None)
        awgn = phonon_core.need_db(f"air-{mod}", fec)    # the AWGN mark of that modulation
        f = lambda x: "-" if x is None else f"{x:.1f}"
        lines.append(f"| {mod} | {fec} | {good}/{len(pts) - good} | {f(awgn)} | {f(m50)} | {f(clean)} "
                     f"| {f(comp)} | {len(g['complete'])}/{len(g['complete']) + len(g['failed'])} "
                     f"| {', '.join(sorted(g['modems']))} |")
    return "\n".join(lines)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--report", action="store_true", help="only the tables, from out/e29/blocks.json")
    a = ap.parse_args()
    res = json.loads((OUT / "blocks.json").read_text())["results"] if a.report else run()
    text = report(res)
    print(text)
    (OUT / "report.md").write_text(text + "\n")


if __name__ == "__main__":
    main()
