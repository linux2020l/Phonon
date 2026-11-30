"""rust_core.enable(): the apps' calls (pipeline.receive, pipeline.transmit_objects,
stream.StreamReceiver) on the Rust core give what the Python reference gives, through
the library's own interface: the same results, the same events with the same keyword
arguments, the same errors. Skipped when the core's module is not built."""
import threading

import numpy as np
import pytest

from phonon import channel, pipeline, rust_core, stream
from phonon.image_codec import LAYOUT_PREVIEW, Layout

pytestmark = pytest.mark.skipif(not rust_core.available(), reason="phonon_core not built (maturin develop)")


@pytest.fixture
def core_on():
    rust_core.enable()
    yield
    rust_core.disable()


def _both(fn):
    """fn() with the reference, then with the core."""
    rust_core.disable()
    ref = fn()
    rust_core.enable()
    try:
        return ref, fn()
    finally:
        rust_core.disable()


def _same(a, b, path="", tol=1e-6):
    """Values equal, floats to tol, dataclasses / dicts / sequences field by field."""
    import dataclasses
    if dataclasses.is_dataclass(a):
        assert type(a) is type(b), path
        for f in dataclasses.fields(a):
            if f.name == "raw_blocks":
                # the core (b) keeps no demodulated blocks (stability plan 5.5): measurements only
                assert getattr(b, f.name) == {}, path
                continue
            _same(getattr(a, f.name), getattr(b, f.name), f"{path}.{f.name}", tol)
    elif isinstance(a, dict):
        assert a.keys() == b.keys(), path
        for k in a:
            _same(a[k], b[k], f"{path}[{k!r}]", tol)
    elif isinstance(a, (list, tuple)) and not isinstance(a, (bytes, str)):
        assert len(a) == len(b), path
        for i, (x, y) in enumerate(zip(a, b)):
            _same(x, y, f"{path}[{i}]", tol)
    elif isinstance(a, float) or isinstance(b, float):
        assert (a is None) == (b is None) and abs(a - b) <= tol * max(1, abs(a)), (path, a, b)
    else:
        assert a == b, (path, a, b)


def _png_events(ev):
    """Analog pictures are PNGs from two encoders: compare them by pixels."""
    import io
    from PIL import Image
    out = []
    for k, d in ev:
        d = dict(d)
        if isinstance(d.get("data"), bytes) and d["data"][1:4] == b"PNG":
            d["data"] = np.asarray(Image.open(io.BytesIO(d["data"])).convert("RGB"), float).round(-1).tolist()
        out.append((k, d))
    return out


def _receive(x, memory_pair=None):
    def run():
        ev = []
        mem = None if memory_pair is None else memory_pair[int(pipeline.USE_CORE)]
        try:
            r = pipeline.receive(x, events=lambda kind_, **d: ev.append((kind_, d)), memory=mem)
            return r, None, ev
        except Exception as e:                       # the same kind of error, the same text
            return None, (type(e).__name__, str(e)), ev
    return _both(run)


def _signals():
    rng = np.random.default_rng(31)
    data = bytes(rng.integers(0, 256, 4000, dtype=np.uint8))
    out = {"air-16qam": pipeline.transmit(data, params=pipeline.ProtocolParams(modem="air-16qam")),
           "narrow-qpsk rs": pipeline.transmit(data[:1500], params=pipeline.ProtocolParams(modem="narrow-qpsk", fec="rs")),
           "ultra-qpsk": pipeline.transmit(data[:800], params=pipeline.ProtocolParams(modem="ultra-qpsk"))}
    objs = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in (300, 2500, 2400)]
    out["hybrid"] = pipeline.transmit_objects(objs, Layout(LAYOUT_PREVIEW, 320, 240, 2, 1),
                                              params=pipeline.ProtocolParams(modem="air-16qam"))
    return {k: channel.add_noise(channel.clock_offset(np.concatenate([np.zeros(9000), v, np.zeros(9000)]), 25),
                                 22, 48000, rng) for k, v in out.items()}


def test_transmit_objects_same():
    """The signal (to float rounding) and the timeline."""
    rng = np.random.default_rng(32)
    objs = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in (300, 2500, 2400)]
    for layout, p, more in [(Layout(LAYOUT_PREVIEW, 320, 240, 2, 1), pipeline.ProtocolParams(modem="air-16qam"), 0),
                            (Layout(), pipeline.ProtocolParams(modem="narrow-bpsk", lead_in_s=1.0), 0),
                            (Layout(LAYOUT_PREVIEW, 320, 240, 2, 1), pipeline.ProtocolParams(modem="room-16qam"), 2)]:
        o = objs if layout.mode else objs[:1]

        def run():
            tl = []
            return pipeline.transmit_objects(o, layout, params=p, timeline=tl, more=more), tl
        (s1, t1), (s2, t2) = _both(run)
        assert len(s1) == len(s2) and np.max(np.abs(s1 - s2)) < 1e-9
        assert t1 == t2


def test_receive_same():
    """Results, events (keyword arguments included) and errors, on clean, RS, ultra and
    hybrid transmissions, a cut-off one and silence."""
    sig = _signals()
    cases = list(sig.values()) + [sig["hybrid"][: len(sig["hybrid"]) // 2], np.zeros(96000)]
    for x in cases:
        (r1, e1, ev1), (r2, e2, ev2) = _receive(x)
        assert e1 == e2
        _same(r1, r2)
        _same(_png_events(ev1), _png_events(ev2))


def test_receive_memory():
    """A picture heard half, then again: the memory completes it on both."""
    x = _signals()["hybrid"]
    mems = (pipeline.RxMemory(), pipeline.RxMemory())
    (r1, e1, _), (r2, e2, _) = _receive(x[: len(x) // 2], mems)
    assert e1 == e2
    _same(r1, r2)
    (r1, e1, ev1), (r2, e2, ev2) = _receive(x, mems)
    assert r1.ok and r1.earlier_packets > 0
    _same(r1, r2)
    _same(ev1, ev2)


def test_stream_same_and_threads():
    """StreamReceiver: made in this thread, fed in another (the GUI's Listener does it),
    with a memory: the same events and results as the reference."""
    x = np.concatenate([_signals()["air-16qam"], _signals()["hybrid"]])

    def run():
        ev = []
        rx = stream.StreamReceiver(events=lambda kind_, **d: ev.append((kind_, d)), memory=pipeline.RxMemory())

        def feed():
            for i in range(0, len(x), 4800):
                rx.feed(x[i:i + 4800])
            rx.flush()
        t = threading.Thread(target=feed)
        t.start()
        t.join()
        return ev, rx.results, rx.sources, rx.receiving
    (ev1, res1, src1, rcv1), (ev2, res2, src2, rcv2) = _both(run)
    assert type(stream.StreamReceiver()) is stream.StreamReceiver      # reference again
    assert src1 == src2 and rcv1 == rcv2 and len(res1) == 2 and res1[-1].ok
    _same(res1, res2)
    _same(ev1, ev2)


def test_switch(core_on):
    """enable() makes the core's receiver; PHONON_CORE=0 / disable() the reference."""
    assert type(stream.StreamReceiver()) is rust_core.StreamReceiver
    assert rust_core.label() == "Rust core"
    rust_core.disable()
    assert type(stream.StreamReceiver()) is stream.StreamReceiver
