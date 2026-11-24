"""One-file hardware test: the probe and a transmission per modem, back to back.

The point is a simple procedure: play ONE file through the path under test,
record it in ONE go, analyze it with ONE command.

Test file layout:

    probe (12.8 s) | gap | modem 1 | gap | modem 2 | ... | gap

The receiver (pipeline.receive) assumes one transmission per recording, so
check() cuts the recording into sections first. It knows where each section
is from the schedule written next to the test WAV (a small JSON file):
positions are measured from the probe's preamble A, scaled by the clock ratio
the probe measured, plus a margin of MARGIN_S on both sides. The gap is longer
than twice the margin, so a cut never contains a neighbouring transmission.
The schedule is a test-tool format, not part of the on-air protocol.
"""

import json
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from . import image_codec, pipeline, probe

FS = probe.FS
GAP_S = 3.0
MARGIN_S = 1.0

# Default set for ACOUSTIC tests: MODEM or MODEM/FEC (pipeline.params_from_spec).
# Since run 5: the low-rate LDPC codes (ldpc12 = rate 1/2), with the rate-7/8
# acoustic-qpsk as the link to the earlier runs. fsk4 is left out: its 4 ms
# symbols drown in room echoes (hardware tests) and it takes 114 s; add it for
# radio tests with `hwtest.py make --modems ... fsk4`.
MODEMS = ["room-16qam/ldpc12", "acoustic-16qam/ldpc12", "acoustic-qpsk/ldpc12",
          "room-qpsk/ldpc12", "acoustic-bpsk/ldpc12", "narrow-qpsk/ldpc12", "acoustic-qpsk"]


def build(image: Path, modems=MODEMS) -> tuple[np.ndarray, dict]:
    """Test signal + schedule (sample positions of every section in the file)."""
    layout, objects = image_codec.encode_layers(image, "whole", image_codec.DEFAULT_MAX_SIZE,
                                                image_codec.DEFAULT_QUALITY, None)
    parts = [probe.make_probe()]
    sections = []
    pos = len(parts[0])
    for m in modems:
        tx = pipeline.transmit_objects(objects, layout, params=pipeline.params_from_spec(m))
        gap = np.zeros(int(GAP_S * FS))
        parts += [gap, tx]
        sections.append({"modem": m, "start": pos + len(gap), "length": len(tx)})
        pos += len(gap) + len(tx)
    parts.append(np.zeros(int(GAP_S * FS)))
    schedule = {"version": 1, "sample_rate": FS, "image": str(image),
                "image_bytes": sum(len(o) for o in objects),
                "probe_start": int(probe.PREAMBLE_A_S * FS), "sections": sections}
    return np.concatenate(parts), schedule


def save_schedule(path: Path, schedule: dict) -> None:
    path.write_text(json.dumps(schedule, indent=2))


def load_schedule(path: Path) -> dict:
    return json.loads(path.read_text())


@dataclass
class SectionResult:
    modem: str
    ok: bool                 # the whole picture arrived intact
    found: bool              # a header was decoded at all
    codewords_ok: int = 0
    codewords_total: int = 0
    objects_complete: int = 0
    objects_total: int = 0
    picture: object = None   # image_codec.compose() result, or None
    error: str = ""


def check(x: np.ndarray, schedule: dict) -> tuple[probe.ProbeReport, list[SectionResult]]:
    """Analyze a recording of the test file: probe report + one result per modem.

    Raises probe.ProbeError if the probe cannot be found (then nothing can be
    located: the recording must contain the start of the test file).
    """
    # The probe comes first, so search only the first part of the recording:
    # the transmissions use the same preamble and must not be mistaken for it.
    # (The recording may start a while before playback; allow 60 s of that.)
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
            results.append(SectionResult(sec["modem"], False, False,
                                         error="recording ends before this section"))
            continue
        try:
            r = pipeline.receive(cut)
        except pipeline.ReceiveError as e:
            results.append(SectionResult(sec["modem"], False, False, error=str(e)))
            continue
        results.append(SectionResult(
            sec["modem"], bool(r.ok), True,
            r.codewords_total - r.codewords_failed, r.codewords_total,
            r.objects_complete, len(r.objects),
            image_codec.compose(r.layout, r.objects)))
    return report, results
