"""tools/link_logs.py: both stations at once are found whatever the clocks say, and a talk by turns has none."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import link_logs  # noqa: E402


def log(sounds, clock):
    out = []
    for t, s, what in sounds:
        for at, words in ((t, what), (t + s, f"the speaker is quiet at {t + s:.2f}, {s:.1f} s of {s:.1f} s played")):
            at = (at + clock) % 86400
            out.append(f"{int(at // 3600):02}:{int(at // 60) % 60:02}:{at % 60:06.3f}   100.00  {words}")
    return "\n".join(out)


def talk(turns, start):
    """By turns, 0.6 s between two."""
    a, b, t = [], [], start
    for i in range(turns):
        s = 2.0 + i % 3
        (b if i % 2 else a).append((t, s, f"say receipt {i:04x}" if i % 2 else f"send {i:04x}"))
        t += s + 0.6
    return a, b, t


def test_by_turns_and_at_once():
    for start in (3600.0, 86400.0 - 30.0):          # (one over midnight)
        for clock in (-1.3, 0.0, 2.1):
            a, b, end = talk(20, start)
            offset, both = link_logs.laid(link_logs.spoken(log(a, 0.0)), link_logs.spoken(log(b, clock)))
            assert abs(offset + clock) < 0.7 and not [o for o in both if o[0] >= link_logs.EDGE_S]
            # a second receipt, and the other's text over it
            b += [(end, 2.0, "say receipt e08c")]
            a += [(end + 1.0, 2.0, "send fe49")]
            _, both = link_logs.laid(link_logs.spoken(log(a, 0.0)), link_logs.spoken(log(b, clock)))
            both = [o for o in both if o[0] >= link_logs.EDGE_S]
            assert [(o[1][2], o[2][2]) for o in both] == [("send fe49", "say receipt e08c")]


def test_a_folder(tmp_path, capsys):
    a, b, _ = talk(6, 3600.0)
    for side, sounds, name in (("pc", a, "2026-01-01_01-00-00.txt"), ("phone", b, "2026-01-01_01-00-05.txt")):
        (tmp_path / side).mkdir()
        (tmp_path / side / name).write_text(log(sounds, 0.0), encoding="utf-8")
    assert link_logs.main([str(tmp_path)]) == 0
    assert "both at once: 0" in capsys.readouterr().out
