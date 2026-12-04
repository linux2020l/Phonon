"""One-file hardware test: the probe and a transmission per modem, back to back.

The point is a simple procedure: play ONE file through the path under test, record it
in ONE go, analyze it with ONE command.

Test file layout:

    probe (12.8 s) | gap | modem 1 | gap | modem 2 | ... | gap

check() cuts the recording into sections, so each modem is judged on its own. It knows
where each section is from the schedule written next to the test WAV (a small JSON
file): positions are measured from the probe's preamble A, scaled by the clock ratio the
probe measured, plus a margin of MARGIN_S on both sides. The gap is longer than twice
the margin, so a cut never contains a neighbouring transmission. The schedule is a
test-tool format, not part of the on-air protocol.

Sending and receiving are the apps' calls on the core (app.py): the picture is set once,
each section is a build with that modem and FEC, streamed into the WAV piece by piece;
each cut goes through one of the apps' receivers.
"""
from __future__ import annotations

import io
import json
import wave
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from . import app, audio_io, pictures, probe

FS = probe.FS
GAP_S = 3.0
MARGIN_S = 1.0
PIECE = 48000                     # samples read from the core at a time

# Default set for ACOUSTIC tests: MODEM or MODEM/FEC. Since run 7: the speed ceiling.
# Run 6 decoded every mode at rate 1/2 with a wide margin (16QAM raw BER 0.7-2.2 %), so
# the 16QAM modes are sent with all three code rates (ldpc = 7/8, ldpc23 = 2/3,
# ldpc12 = 1/2), fastest first, plus the fastest QPSK modes (rate 7/8) as the fallback.
# fsk4 is left out: its 4 ms symbols drown in room echoes and it takes 114 s; add it for
# radio tests with `hwtest.py make --modems ... fsk4`. Since 2026-11-26: air for close
# range, room for a distance.
MODEMS = ["air-16qam/ldpc", "room-16qam/ldpc", "air-16qam/ldpc23",
          "room-16qam/ldpc23", "air-16qam/ldpc12", "room-16qam/ldpc12",
          "air-qpsk/ldpc", "room-qpsk/ldpc"]


def split_spec(spec: str) -> tuple[str, str | None]:
    """"MODEM/FEC" or "MODEM" -> (modem, fec or None); ValueError if unknown."""
    modem, _, fec = spec.partition("/")
    if modem not in app.modems() or app.is_analog(modem) or app.is_neural(modem):
        raise ValueError(f"{modem!r}: not one of the digital modems ({', '.join(app.modems())})")
    if fec and fec not in app.fec_names():
        raise ValueError(f"{fec!r}: FEC is one of {', '.join(app.fec_names())}")
    return modem, fec or None


class _Writer:
    """A 16-bit WAV written piece by piece: mono for "both", else stereo with the other
    channel silent (a laptop plays it from ONE speaker: two make a comb filter, run 5)."""

    def __init__(self, path: Path, speaker: str):
        if speaker not in audio_io.SPEAKERS:
            raise ValueError(f"speaker must be one of {audio_io.SPEAKERS}")
        path.parent.mkdir(parents=True, exist_ok=True)
        self.speaker, self.n = speaker, 0
        self.w = wave.open(str(path), "wb")
        self.w.setnchannels(1 if speaker == "both" else 2)
        self.w.setsampwidth(2)
        self.w.setframerate(FS)

    def pcm(self, mono: np.ndarray) -> None:
        """int16 mono samples."""
        if self.speaker != "both":
            st = np.zeros((len(mono), 2), np.int16)
            st[:, audio_io.SPEAKERS.index(self.speaker) - 1] = mono
            mono = st
        self.w.writeframes(np.ascontiguousarray(mono, "<i2").tobytes())
        self.n += len(mono)

    def floats(self, x: np.ndarray) -> None:
        self.pcm(np.round(np.clip(x, -1, 1) * 32767).astype(np.int16))

    def close(self) -> None:
        self.w.close()


def build(image: Path, modems=MODEMS, out: Path = Path("hwtest.wav"), speaker: str = "left") -> dict:
    """Write the test WAV to `out` (never whole in memory) and return its schedule."""
    specs = [(m, *split_spec(m)) for m in modems]
    info = app.set_picture(pictures.open_upright(image), specs[0][1])
    w = _Writer(out, speaker)
    sections = []
    try:
        w.floats(probe.make_probe())
        for spec, modem, fec in specs:
            app.build(modem, fec)
            w.pcm(np.zeros(int(GAP_S * FS), np.int16))
            start = w.n
            app.call("signal_open", "both", 1.0, False)
            while piece := app.call("signal_read", PIECE):
                # stereo L R from the core, both sides equal: one of them
                w.pcm(np.frombuffer(piece, "<i2").reshape(-1, 2)[:, 0])
            sections.append({"modem": spec, "start": start, "length": w.n - start})
        w.pcm(np.zeros(int(GAP_S * FS), np.int16))
    finally:
        w.close()
    return {"version": 1, "sample_rate": FS, "image": str(image), "image_bytes": info["bytes"],
            "probe_start": int(probe.PREAMBLE_A_S * FS), "sections": sections, "seconds": w.n / FS}


def save_schedule(path: Path, schedule: dict) -> None:
    path.write_text(json.dumps(schedule, indent=2))


def load_schedule(path: Path) -> dict:
    return json.loads(path.read_text())


@dataclass
class SectionResult:
    modem: str
    ok: bool                 # the whole picture arrived intact
    found: bool              # a transmission was heard at all
    text: str = ""           # the receiver's line (modem, FEC, codewords, ...) or the error
    picture: object = None   # pictures.Composed, or None


def receive(cut: np.ndarray) -> tuple[bool, bool, str, object]:
    """One section through one of the apps' receivers: (ok, found, text, picture)."""
    buf = io.BytesIO()
    audio_io.write_wav(buf, cut, FS)
    found, ok, text, pic = False, False, "nothing received", None
    with app.Receiver() as rx:
        for kind, e in rx.wav_bytes(buf.getvalue(), end=True):
            if kind == "layout":
                found = True
            elif kind == "done":
                ok, text = bool(e["ok"]), e["text"]
                parts = rx.parts()
                if parts["layout"]:
                    pic = pictures.compose(parts["layout"], parts["objects"], parts["partial"])
    return ok, found, text, pic


def check(x: np.ndarray, schedule: dict) -> tuple[probe.ProbeReport, list[SectionResult]]:
    """Analyze a recording of the test file: probe report + one result per modem.

    Raises probe.ProbeError if the probe cannot be found (then nothing can be located:
    the recording must contain the start of the test file).
    """
    # The probe comes first, so search only the first part of the recording: the
    # transmissions use the same preamble and must not be mistaken for it. (The
    # recording may start a while before playback; allow 60 s of that.)
    head = x[: int((60 + len(probe.make_probe()) / FS) * FS)]
    report = probe.analyze(head)
    results = []
    for sec in schedule["sections"]:
        # Where this section lies in the recording, with a margin on both sides.
        start = report.start + (sec["start"] - schedule["probe_start"]) * report.clock_ratio
        lo = max(int(start - MARGIN_S * FS), 0)
        hi = int(start + (sec["length"] + MARGIN_S * FS) * report.clock_ratio)
        cut = x[lo:hi]
        if len(cut) < sec["length"] // 2:
            results.append(SectionResult(sec["modem"], False, False, "recording ends before this section"))
            continue
        results.append(SectionResult(sec["modem"], *receive(cut)))
    return report, results
