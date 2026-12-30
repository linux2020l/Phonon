"""Two stations' logs of one link, laid over each other: did both ever speak at once, and what (docs/LINK.md 8, DECISIONS J26).

    & $py tools/link_logs.py PC_LOG PHONE_LOG         two logs of one link
    & $py tools/link_logs.py ../out/hwtest/run75      a folder with pc/ and phone/ (also pc/links): the logs that began together

The logs name each transmission and how long it sounded. The two clocks differ by some seconds: the offset is the one at which
the least of the sound overlaps, so an overlap named here is one that no offset explains. One under EDGE_S is the clocks' own error.
Exit 1 when both spoke at once.
"""

import re
import sys
from pathlib import Path

LINE = re.compile(r"(\d\d):(\d\d):(\d\d\.\d+)\s+\S+\s+(.*)")
PLAYED = re.compile(r"the speaker is quiet.*?([\d.]+) s of [\d.]+ s played")
NAME = re.compile(r"_(\d\d)-(\d\d)-(\d\d)\.txt$")
DAY_S = 86400.0
STEP_S = 0.05
MOST_S = 5.0          # the clocks differ by no more
EDGE_S = 0.3
TOGETHER_S = 60.0     # two logs of one link begin within this


def spoken(text):
    """What a log's station sent: (from, to, what), seconds of its day."""
    out, begun = [], None
    for line in text.splitlines():
        m = LINE.match(line)
        if not m:
            continue
        t = int(m[1]) * 3600 + int(m[2]) * 60 + float(m[3])
        # (a talk over midnight)
        if out and t < out[-1][1] - DAY_S / 2:
            t += DAY_S
        if re.match(r"(say|send) ", m[4]):
            begun = m[4]
        elif begun and (p := PLAYED.match(m[4])):
            out.append((t - float(p[1]), t, begun))
            begun = None
    return out


def overlaps(a, b, offset):
    """Where `a` and `b` (its clock `offset` behind) sound together: (seconds, of a, of b)."""
    out, j = [], 0
    for x in a:
        while j < len(b) and b[j][1] + offset <= x[0]:
            j += 1
        for y in b[j:]:
            if y[0] + offset >= x[1]:
                break
            out.append((min(x[1], y[1] + offset) - max(x[0], y[0] + offset), x, y))
    return out


def laid(a, b):
    """(the offset of b's clock at which they overlap least, the overlaps then)."""
    n = round(MOST_S / STEP_S)
    sums = [(sum(o[0] for o in overlaps(a, b, k * STEP_S)), k) for k in range(-n, n + 1)]
    least = min(sums)[0]
    fit = [k for s, k in sums if s < least + 0.02]
    offset = fit[len(fit) // 2] * STEP_S
    return offset, overlaps(a, b, offset)


def pairs(folder):
    """The logs under `folder` that began together."""
    def began(p):
        m = NAME.search(p.name)
        return int(m[1]) * 3600 + int(m[2]) * 60 + int(m[3]) if m else None

    def logs(side):
        return sorted(p for d in (folder / side, folder / side / "links") if d.is_dir() for p in d.glob("*.txt") if began(p) is not None)

    def apart(p, q):
        d = abs(began(p) - began(q))
        return min(d, DAY_S - d)

    phone = logs("phone")
    for p in logs("pc"):
        q = min(phone, key=lambda q: apart(p, q), default=None)
        if q and apart(p, q) < TOGETHER_S:
            yield p, q


def main(args):
    if not args or len(args) > 2:
        print(__doc__)
        return 2
    todo = list(pairs(Path(args[0]))) if len(args) == 1 else [(Path(args[0]), Path(args[1]))]
    if not todo:
        print("no two logs of one link here")
        return 2
    bad = 0
    for p, q in todo:
        a, b = (spoken(f.read_text(encoding="utf-8", errors="replace")) for f in (p, q))
        if not a or not b:
            print(f"{p.name}: one of the two sent nothing")
            continue
        offset, both = laid(a, b)
        real = [o for o in both if o[0] >= EDGE_S]
        bad += len(real)
        print(f"{p.name}: {len(a)} + {len(b)} transmissions, the second clock {offset:+.2f} s, both at once: {len(real)}")
        for s, x, y in real:
            t = max(x[0], y[0] + offset) % DAY_S
            print(f"   {int(t // 3600):02}:{int(t // 60) % 60:02}:{t % 60:04.1f}  {s:.1f} s\n      {x[2][:110]}\n      {y[2][:110]}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main(sys.argv[1:]))
