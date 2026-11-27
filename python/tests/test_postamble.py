"""The postamble (PROTOCOL 3.5): a short transmission can be joined late, and the end
of a transmission is marked (REVIEW-2026-11-26, DECISIONS C4)."""
import numpy as np
import pytest

from imgsound import channel, header, pipeline, sync
from imgsound.stream import StreamReceiver

FS = 48000


def _short(modem, n=3000, seed=1):
    params = pipeline.ProtocolParams(modem=modem)
    payload = np.random.default_rng(seed).bytes(n)
    return params, payload, pipeline.transmit(payload, params=params)


@pytest.mark.parametrize("modem", ["air-qpsk", "narrow-bpsk"])
def test_short_transmission_has_a_postamble(modem):
    params, payload, tx = _short(modem, n=1000)
    found = sync.find_all_preambles(tx, FS)
    assert len(found) == 2                               # one segment + the postamble
    h, _ = pipeline._read_header(tx, found[-1], FS)
    assert h.postamble and h.first_block == 0
    # a single segment: its own kind (the blip says fast for the air kind too)
    assert found[-1].fast_header == bool(params.fast_header)


@pytest.mark.parametrize("modem", ["air-qpsk", "narrow-bpsk"])
def test_late_join_from_the_postamble(modem):
    """The recording starts after the only preamble + header: without the postamble
    nothing could be received; with it, everything after the cut is decoded."""
    params, payload, tx = _short(modem, n=1500)
    first = sync.find_all_preambles(tx, FS)[0]
    cut = first.start + pipeline._sync_samples(FS, params.fast_header) + 100
    rx = channel.add_noise(tx[cut:], 25, FS, np.random.default_rng(2))
    r = pipeline.receive(rx)
    assert r.symbols_received > 0
    assert r.syncs_found == 1 and r.headers_ok == 1      # the postamble alone


def test_postamble_can_be_switched_off():
    params = pipeline.ProtocolParams(modem="air-qpsk", postamble=False)
    tx = pipeline.transmit(b"x" * 2000, params=params)
    assert len(sync.find_all_preambles(tx, FS)) == 1
    assert abs(len(tx) / FS - params.airtime_s(2000)) < 0.01


def test_airtime_counts_the_postamble():
    for modem in ("air-16qam", "narrow-bpsk", "fsk4"):
        params = pipeline.ProtocolParams(modem=modem)
        tx = pipeline.transmit(b"y" * 3000, params=params)
        assert abs(len(tx) / FS - params.airtime_s(3000)) < 0.01, modem


def test_stream_joins_late_from_the_postamble():
    params, payload, tx = _short("air-qpsk", n=1500)
    first = sync.find_all_preambles(tx, FS)[0]
    cut = first.start + pipeline._sync_samples(FS, params.fast_header) + 100
    rx = np.concatenate([tx[cut:], np.zeros(FS)])
    done = []
    s = StreamReceiver(events=lambda kind, **d: done.append(d) if kind == "done" else None)
    for i in range(0, len(rx), 4800):
        s.feed(rx[i:i + 4800])
    s.flush()
    assert done and done[0]["result"] is not None and done[0]["result"].symbols_received > 0


def test_stream_ends_at_the_postamble():
    """A complete reception: "done" comes once, right after the postamble (not after a
    timeout), with the whole payload."""
    params, payload, tx = _short("air-qpsk", n=1500)
    done = []
    s = StreamReceiver(events=lambda kind, **d: done.append(d) if kind == "done" else None)
    for i in range(0, len(tx), 4800):
        s.feed(tx[i:i + 4800])
    s.flush()
    assert len(done) == 1 and done[0]["result"].ok and done[0]["result"].payload == payload


def test_lead_in_tone():
    params = pipeline.ProtocolParams(modem="narrow-bpsk", lead_in_s=0.5)
    tx = pipeline.transmit(b"z" * 800, params=params)
    found = sync.find_all_preambles(tx, FS)
    assert found[0].start == int(0.3 * FS) + int(0.5 * FS) + int(0.02 * FS)
    assert abs(len(tx) / FS - params.airtime_s(800)) < 0.01
    assert pipeline.receive(tx).payload == b"z" * 800
    with pytest.raises(ValueError):
        pipeline.transmit(b"z", params=pipeline.ProtocolParams(modem="ultra-bpsk", lead_in_s=0.5))
