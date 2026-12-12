"""lab/loopback_bench.py's bookkeeping, without sound: the folder watcher (events.csv and
the copies in rx/), check's counting from an event log and decode's table (decode.py
replaced by a stand-in). Everything in pytest's
tmp_path: no cable, no speaker, none of the user's folders (RULES 1).
"""
import csv
import os
import sys

from phonon import ROOT

sys.path.insert(0, str(ROOT / "python" / "lab"))
import loopback_bench as lb  # noqa: E402


def set_mtime(path, t):
    os.utime(path, (t, t))


def test_watcher_logs_new_and_rewritten_files_and_copies_received(tmp_path):
    done, part = tmp_path / "Autosave", tmp_path / "Corrupt"
    done.mkdir()
    part.mkdir()
    (done / "old.bin").write_bytes(b"there before")   # not an event
    events, rx = tmp_path / "events.csv", tmp_path / "rx"
    w = lb.Watcher([done, part], events, rx, period_s=3600)   # polled by hand below
    with w:
        (part / "a.bin").write_bytes(b"12")
        set_mtime(part / "a.bin", 1000.0)
        w.poll()
        w.poll()                                          # no change: no second row
        (part / "a.bin").write_bytes(b"1234")             # the program rewrites it
        set_mtime(part / "a.bin", 1001.0)
        (done / "a.bin").write_bytes(b"1234")
        set_mtime(done / "a.bin", 1001.5)
        w.poll()
        (done / "a.bin").write_bytes(b"1234")             # received again, overwritten
        set_mtime(done / "a.bin", 1200.0)
    # __exit__ polled once more and saw the last write
    with events.open(encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    # sorted: within one poll the rows follow the folders' order, not the times
    assert sorted((r["unix_time"], r["folder"], r["name"], r["size"]) for r in rows) == [
        ("1000.000", "Corrupt", "a.bin", "2"),
        ("1001.000", "Corrupt", "a.bin", "4"),
        ("1001.500", "Autosave", "a.bin", "4"),
        ("1200.000", "Autosave", "a.bin", "4"),
    ]
    assert sorted(p.name for p in rx.iterdir()) == ["1001.500_a.bin", "1200.000_a.bin"]


def test_event_outcomes_received_partial_nothing():
    rows = [{"start": 100.0, "seconds": 40, "channel": "fm", "snr_db": 10.0},
            {"start": 180.0, "seconds": 40, "channel": "fm", "snr_db": 10.0},
            {"start": 260.0, "seconds": 40, "channel": "fm", "snr_db": 12.0}]
    events = [(150.0, "Corrupt", "a.bin"), (151.0, "Autosave", "a.bin"),   # point 1
              (200.0, "Corrupt", "b.bin"),                              # point 2
              (500.0, "Autosave", "c.bin")]                             # after the last window
    got = [o for _, o in lb.event_outcomes(rows, events, "Autosave")]
    assert got == ["received", "partial", "nothing"]


def test_decode_outcomes_per_channel_and_snr_only_recorded_rows(tmp_path):
    rows = [{"channel": "fm", "snr_db": 8.0, "wav": "a.wav"},
            {"channel": "fm", "snr_db": 8.0, "wav": "b.wav"},
            {"channel": "ssb", "snr_db": 6.0, "wav": "c.wav"},
            {"channel": "ssb", "snr_db": 6.0}]                 # an EasyPal point: no wav
    seen = []

    def run(path):                                             # stands in for decode.py
        seen.append(path)
        return path.name != "b.wav"

    got = lb.decode_outcomes(rows, tmp_path, run)
    assert got == {("fm", 8.0): [True, False], ("ssb", 6.0): [True]}
    assert seen == [tmp_path / "a.wav", tmp_path / "b.wav", tmp_path / "c.wav"]


def test_read_events_accepts_a_byte_order_mark(tmp_path):
    p = tmp_path / "events.csv"
    p.write_text("unix_time,folder,name,size\n1.5,Autosave,\"x y.bin\",3\n", encoding="utf-8-sig")
    assert lb.read_events(p) == [(1.5, "Autosave", "x y.bin")]
