"""The apps on the Rust core: pipeline.receive, pipeline.transmit_objects and
stream.StreamReceiver run in core/ (the `phonon_core` module, built with maturin)
instead of in Python, with the same arguments, results and events.

The library stays on the Python reference by default (tests, experiments, measurements:
Python is where the protocol is changed and studied). The apps switch the core on at
start with enable(): only live_regress.py with --core is left (the other
tools use the apps' calls, app.py, or the core directly: recordings.py, measure.py). (The tests
that compared the core with the reference went on 2026-12-04, tag
python-reference-last; this module goes with DECISIONS I4.) PHONON_CORE=0 keeps
everything in Python.

Differences an app may notice:
- pipeline.receive reports its events at the end, not while it decodes (the core
  returns them together); the live receiver (StreamReceiver) is unchanged.
- a ReceiveError from the core carries no raw_blocks (measurements: measure.py uses
  phonon_core.receive_measured, which returns them).
- pipeline.RxMemory: the core keeps its own copy of the unfinished pictures (in the
  memory object, attribute _core), used whenever that memory is passed to the core.
"""
from __future__ import annotations

import os

import numpy as np

from . import header, pipeline, sync
from .image_codec import Layout

try:
    import phonon_core as _core
except ImportError:            # not built (maturin develop): everything stays in Python
    _core = None

_NEED_MORE = "analog picture: the recording ends inside its body"


def available() -> bool:
    """The core is built with what the apps need, and not switched off."""
    return (_core is not None and hasattr(_core, "StreamReceiver") and hasattr(_core, "receive_bytes")
            and os.environ.get("PHONON_CORE", "1") != "0")


def enable() -> bool:
    """Run the apps' protocol on the core from now on (if available). Returns whether it is."""
    pipeline.USE_CORE = available()
    return pipeline.USE_CORE


def disable() -> None:
    pipeline.USE_CORE = False


def label() -> str:
    """For an app's status line."""
    return "Rust core" if pipeline.USE_CORE else "Python reference"


# --- conversions -------------------------------------------------------------------------

def _memory(memory):
    if memory is None:
        return None
    m = getattr(memory, "_core", None)
    if m is None:
        m = memory._core = _core.RxMemory()
    return m


def _samples(x) -> bytes:
    return np.ascontiguousarray(x, dtype="<f8").tobytes()


def _layout(t) -> Layout:
    return Layout(*t)


def _event(t: tuple) -> tuple[str, dict]:
    """A core event tuple -> (kind, the keyword arguments pipeline emits)."""
    kind = t[0]
    if kind == "preamble":
        _, start, score, df, h, newer, fast = t
        return kind, {"sync": sync.SyncResult(start, score, df, fast),
                      "header": None if h is None else header.decode(h), "newer": newer}
    if kind == "layout":
        return kind, {"layout": _layout(t[1])}
    if kind == "memory":
        _, image_id, packets, known, k = t
        return kind, {"image_id": image_id, "packets": packets, "known": [tuple(x) for x in known],
                      "k": dict(k)}
    names = {"packet": ("obj", "esi", "k", "block"), "object": ("obj", "data"),
             "partial": ("obj", "data", "length"), "analog_progress": ("obj", "data"),
             "block": ("block", "ok", "n", "snr_db", "modem", "fec"),
             "codeword_failed": ("block", "index")}[kind]
    return kind, dict(zip(names, t[1:]))


def _result(d: dict) -> pipeline.ReceiveResult:
    objects = dict(d["objects"])
    return pipeline.ReceiveResult(
        payload=objects.get(0) if len(objects) == 1 else None, objects=objects,
        layout=_layout(d["layout"]), codec=d["codec"], image_id=d["image_id"],
        payload_len=d["payload_len"], modem=d["modem"], fec=d["fec"], rs_parity=d["rs_parity"],
        interleave_depth=d["interleave_depth"], k=d["k"], symbols_received=d["symbols_received"],
        source_missing=list(d["source_missing"]), codewords_total=d["codewords_total"],
        codewords_failed=d["codewords_failed"], bytes_corrected=d["bytes_corrected"],
        syncs_found=d["syncs_found"], headers_ok=d["headers_ok"],
        preamble_start_s=d["preamble_start_s"], preamble_score=d["preamble_score"],
        freq_offset_hz=d["freq_offset_hz"], timing_drift=d["timing_drift"],
        raw_blocks=dict(d["raw_blocks"]), earlier_packets=d["earlier_packets"],
        analog_snr_db=d["analog_snr_db"], partial=dict(d["partial"]))


# --- the three calls -----------------------------------------------------------------------

def receive(samples, params=None, events=None, memory=None) -> pipeline.ReceiveResult:
    """pipeline.receive on the core."""
    use_erasures = params.use_erasures if params is not None else True
    d, err, evs = _core.receive_bytes(_samples(samples), use_erasures, events is not None, _memory(memory))
    if events is not None:
        for t in evs:
            kind, kw = _event(t)
            events(kind, **kw)
    if err is not None:
        if err == _NEED_MORE:
            from . import analog
            raise analog.NeedMoreAudio
        raise pipeline.ReceiveError(err)
    return _result(d)


def transmit_objects(objects, layout, codec, params, timeline=None, more=0,
                     more_fraction=pipeline.MORE_FRACTION) -> np.ndarray:
    """pipeline.transmit_objects on the core."""
    p = params
    sig, tl = _core.transmit_objects_bytes(
        [bytes(o) for o in objects], (layout.mode, layout.width, layout.height, layout.cols, layout.rows),
        codec, p.modem, fec=p.fec, rs_parity=p.rs_parity, depth=p.interleave_depth, repair=p.repair_fraction,
        robust_preview=p.robust_preview, sequential=p.sequential, postamble=p.postamble,
        lead_in_s=p.lead_in_s, fm_emphasis_comp=p.fm_emphasis_comp, more=more, more_fraction=more_fraction)
    if timeline is not None:
        timeline.extend(pipeline.BlockOnAir(s, e, b, seg, m, tuple(tuple(x) for x in pk), dict(ns))
                        for s, e, b, seg, m, pk, ns in tl)
    return np.frombuffer(sig, dtype="<f8").copy()


class StreamReceiver:
    """stream.StreamReceiver on the core: feed / flush / receiving / pilot_locked, events
    as the reference emits them, results and sources ("live" / "batch") as it keeps them.
    May be made in one thread and fed in another (the GUI does)."""

    def __init__(self, events=None, sample_rate: int = 48000, keep_s=None, memory=None, ultra: bool = True):
        if sample_rate != 48000:
            raise ValueError("the core receives at 48 kHz")
        self.emit = events
        self.memory = memory if memory is not None else pipeline.RxMemory()
        self.results = []
        self.sources = []
        self._rx = _core.StreamReceiver(True, ultra, _memory(self.memory))

    def _deliver(self) -> None:
        for t in self._rx.take_events():
            if t[0] == "done":
                _, d, reason, batch = t
                r = None if d is None else _result(d)
                self.results.append(r)
                self.sources.append("batch" if batch else "live")
                if self.emit is not None:
                    self.emit("done", result=r, reason=reason)
            elif self.emit is not None:
                kind, kw = _event(t)
                self.emit(kind, **kw)

    def feed(self, samples) -> None:
        self._rx.feed_bytes(_samples(samples))
        self._deliver()

    def flush(self) -> None:
        self._rx.flush()
        self._deliver()

    @property
    def receiving(self) -> bool:
        return self._rx.receiving

    @property
    def pilot_locked(self) -> bool:
        return self._rx.pilot_locked
