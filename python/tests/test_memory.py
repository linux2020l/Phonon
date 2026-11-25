"""Receiver memory and "send more" (pipeline.RxMemory, transmit_objects(more=r)).

A picture heard only partly is kept by its image_id; a later transmission of the
same picture (sent again, or a "send more" round with new repair symbols)
completes it. Any K distinct packets solve an object (fountain code), so the
packets of different transmissions simply add up.
"""

import numpy as np
from PIL import Image

from imgsound import channel, image_codec, pipeline, stream

FS = 48000
P = pipeline.ProtocolParams(modem="room-qpsk")


def _picture(seed=0, mode="whole"):
    rng = np.random.default_rng(seed)
    img = Image.fromarray(rng.integers(0, 255, (120, 160, 3), dtype=np.uint8))
    return image_codec.encode_layers(img, mode, (160, 120), 30, (1, 1) if mode != "whole" else None)


def _esis(objects, layout, more, fraction=pipeline.MORE_FRACTION):
    tl = []
    pipeline.transmit_objects(objects, layout, params=P, timeline=tl, more=more,
                              more_fraction=fraction)
    return {pk for b in tl for pk in b.packets}


def test_more_rounds_send_only_new_symbols():
    for mode in ("whole", "hybrid"):
        layout, objects = _picture(mode=mode)
        rounds = [_esis(objects, layout, r) for r in range(4)]
        for i in range(4):
            for j in range(i):
                assert not rounds[i] & rounds[j], (mode, i, j)
        k = {o: -(-len(b) // P.symbol_size) for o, b in enumerate(objects)}
        for o in k:   # a round: ceil(0.3 K) repair symbols per object (+ padding to blocks)
            n = sum(1 for ob, _ in rounds[1] if ob == o)
            assert int(np.ceil(0.3 * k[o])) <= n < int(np.ceil(0.3 * k[o])) + P.interleave_depth
            assert all(esi >= k[o] for ob, esi in rounds[1] if ob == o)   # repair only


def _half(x):
    """The first half of a transmission: the receiver heard the start (header)
    but the rest was lost (switched off, out of range)."""
    return np.concatenate([x[: len(x) // 2], np.zeros(FS)])


def test_memory_completes_with_a_more_round():
    layout, objects = _picture()
    rng = np.random.default_rng(1)
    first = pipeline.transmit_objects(objects, layout, params=P)
    more = pipeline.transmit_objects(objects, layout, params=P, more=1, more_fraction=0.6)
    assert len(more) < 0.75 * len(first)

    mem = pipeline.RxMemory()
    r1 = pipeline.receive(channel.add_noise(_half(first), 25, FS, rng), memory=mem)
    assert not r1.ok and r1.symbols_received > 0
    assert mem.packets(r1.image_id) == r1.symbols_received

    alone = pipeline.receive(channel.add_noise(more, 25, FS, rng))   # without the memory
    assert not alone.ok
    events = []
    r2 = pipeline.receive(channel.add_noise(more, 25, FS, rng), memory=mem,
                          events=lambda kind, **d: events.append((kind, d)))
    assert r2.ok and r2.objects == dict(enumerate(objects))
    assert r2.earlier_packets == r1.symbols_received
    mem_ev = [d for k, d in events if k == "memory"]
    assert len(mem_ev) == 1 and mem_ev[0]["packets"] == r1.symbols_received
    assert len(mem_ev[0]["known"]) == r1.symbols_received and set(mem_ev[0]["k"]) == {0}
    assert mem.packets(r1.image_id) == 0          # complete: forgotten


def test_memory_keeps_a_few_pictures_only():
    mem = pipeline.RxMemory()
    for i in range(pipeline.RxMemory.MAX_IMAGES + 3):
        mem.state(i).objects[0] = None             # something remembered
    assert len(mem._states) == pipeline.RxMemory.MAX_IMAGES
    assert 0 not in mem._states and pipeline.RxMemory.MAX_IMAGES + 2 in mem._states


def test_stream_receiver_remembers_between_transmissions():
    """Live: half a picture, silence, then a "send more" round: the second
    transmission completes the picture from the packets of the first."""
    layout, objects = _picture(seed=3)
    rng = np.random.default_rng(2)
    first = pipeline.transmit_objects(objects, layout, params=P)
    more = pipeline.transmit_objects(objects, layout, params=P, more=1, more_fraction=0.6)
    x = channel.add_noise(np.concatenate([np.zeros(FS), _half(first), np.zeros(3 * FS), more,
                                          np.zeros(FS)]), 25, FS, rng)
    rx = stream.StreamReceiver()
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert len(rx.results) == 2
    assert not rx.results[0].ok
    assert rx.results[1].ok and rx.results[1].objects == dict(enumerate(objects))
    assert rx.results[1].earlier_packets > 0


def test_beacon_late_joiner(monkeypatch):
    """A beacon repeats the same transmission. A receiver that joins in the middle
    keeps the packets from the first header it hears (headers come every
    SYNC_INTERVAL_S) to the end; the next repeat brings the beginning it missed.
    Neither piece alone is a picture."""
    monkeypatch.setattr(pipeline, "SYNC_INTERVAL_S", 3.0)   # a long transmission, in short
    layout, objects = _picture(seed=4)
    rng = np.random.default_rng(3)
    tx = pipeline.transmit_objects(objects, layout, params=P)
    n = len(tx)
    pieces = [tx[int(0.45 * n):], np.zeros(2 * FS), tx[: int(0.6 * n)], np.zeros(3 * FS)]
    x = channel.add_noise(np.concatenate(pieces), 25, FS, rng)
    rx = stream.StreamReceiver()
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert len(rx.results) == 2 and not rx.results[0].ok
    assert rx.results[1].ok and rx.results[1].objects == dict(enumerate(objects))
    assert rx.results[1].earlier_packets > 0
    alone = pipeline.receive(channel.add_noise(np.concatenate(pieces[2:]), 25, FS, rng))
    assert not alone.ok