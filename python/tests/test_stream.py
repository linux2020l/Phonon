"""Streaming receiver (imgsound.stream): the audio fed in pieces, as from a
microphone, must give the same pictures as pipeline.receive on the whole
recording, and report them as they arrive."""

import numpy as np
import pytest
from PIL import Image

from imgsound import channel, image_codec, pipeline, stream

FS = 48000


def _feed(rx, x, rng, lo=2000, hi=12000):
    """Feed x in random pieces (a sound card delivers 10-250 ms at a time)."""
    i = 0
    while i < len(x):
        n = int(rng.integers(lo, hi))
        rx.feed(x[i: i + n])
        i += n


def _picture(mode="whole", grid=None, seed=0, size=(160, 120)):
    rng = np.random.default_rng(seed)
    img = Image.fromarray(rng.integers(0, 255, (size[1], size[0], 3), dtype=np.uint8))
    return image_codec.encode_layers(img, mode, size, 30, grid)


def _with_silence(x, rng, before=1.0, after=1.0, snr=25):
    y = np.concatenate([np.zeros(int(before * FS)), x, np.zeros(int(after * FS))])
    return channel.add_noise(y, snr, FS, rng)


@pytest.mark.parametrize("modem, mode, grid", [("room-16qam", "whole", None),
                                               ("narrow-qpsk", "tiles", (2, 2)),
                                               ("air-qpsk", "hybrid", (1, 1))])
def test_stream_equals_batch(modem, mode, grid):
    layout, objects = _picture(mode, grid)
    tx = pipeline.transmit_objects(objects, layout, params=pipeline.ProtocolParams(modem=modem))
    rng = np.random.default_rng(1)
    x = _with_silence(tx, rng)
    events = []
    rx = stream.StreamReceiver(events=lambda kind, **d: events.append((kind, d)))
    _feed(rx, x, rng)
    rx.flush()
    done = [d for k, d in events if k == "done"]
    assert rx.sources == ["live"]          # decoded while listening, no rescue needed
    assert len(done) == 1 and done[0]["result"] is not None and done[0]["result"].ok
    assert done[0]["result"].objects == pipeline.receive(x).objects == dict(enumerate(objects))
    # every object was reported before the end, as it completed
    kinds = [k for k, _ in events]
    assert kinds.count("object") == len(objects)
    assert kinds.index("done") > max(i for i, k in enumerate(kinds) if k == "object")


def test_two_pictures_back_to_back_and_noise_only():
    """Silence, picture A, silence, picture B: two "done" results; the receiver
    keeps listening in between and reports nothing from noise alone."""
    rng = np.random.default_rng(2)
    a = _picture(seed=1)
    b = _picture(seed=2)
    p = pipeline.ProtocolParams(modem="room-qpsk")
    x = np.concatenate([np.zeros(FS), pipeline.transmit_objects(a[1], a[0], params=p),
                        np.zeros(2 * FS), pipeline.transmit_objects(b[1], b[0], params=p),
                        np.zeros(FS)])
    rx = stream.StreamReceiver()
    _feed(rx, channel.add_noise(x, 25, FS, rng), rng)
    rx.flush()
    assert [r.objects[0] for r in rx.results] == [a[1][0], b[1][0]]
    assert rx.sources == ["live", "live"]
    quiet = stream.StreamReceiver(keep_s=5)
    _feed(quiet, channel.add_noise(np.zeros(20 * FS), 0, FS, rng), rng, 20000, 40000)
    quiet.flush()
    assert quiet.results == []
    assert all(b.buf.n < 8 * FS for b in quiet.bands)       # memory stays bounded (both bands)


def test_late_join_and_multi_segment(monkeypatch):
    """Several segments (10 s segments for a short test); the receiver starts
    listening 30 % into the transmission. The live pass decodes from the first
    preamble it hears; the final batch pass adds the blocks before it."""
    monkeypatch.setattr(pipeline, "SYNC_INTERVAL_S", 10.0)
    rng = np.random.default_rng(3)
    layout, objects = _picture(size=(320, 240), seed=3)
    p = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc", repair_fraction=0.6)
    tx = pipeline.transmit_objects(objects, layout, params=p)
    x = channel.add_noise(np.concatenate([tx[int(0.3 * len(tx)):], np.zeros(FS)]), 20, FS, rng)
    rx = stream.StreamReceiver()
    _feed(rx, x, rng)
    rx.flush()
    assert len(rx.results) == 1 and rx.results[0].ok
    assert rx.results[0].objects[0] == objects[0]


def test_late_join_needs_the_blocks_before_the_first_preamble(monkeypatch):
    """Listening starts at block 1 (block 0 is lost for good). 8 repair packets
    (K = 168): with blocks 1-2, which played before the first preamble the
    receiver heard, there are K + 4 packets; without them K - 4. The live pass
    cannot place those blocks (no preamble yet); the final batch pass does."""
    monkeypatch.setattr(pipeline, "SYNC_INTERVAL_S", 10.0)
    rng = np.random.default_rng(4)
    layout, objects = _picture(size=(320, 240), seed=4)
    p = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc", repair_fraction=0.045)
    timeline = []
    tx = pipeline.transmit_objects(objects, layout, params=p, timeline=timeline)
    assert len(timeline) * p.interleave_depth == 168 + 8 and timeline[3].segment == 1
    cut = timeline[1].start            # start listening at block 1 of segment 0
    x = channel.add_noise(np.concatenate([tx[cut:], np.zeros(FS)]), 20, FS, rng)
    rx = stream.StreamReceiver()
    _feed(rx, x, rng)
    rx.flush()
    assert rx.results[0] is not None and rx.results[0].ok, rx.sources
    assert rx.sources == ["batch"]


def test_lost_preamble_inside_a_transmission(monkeypatch):
    """Segment 2's preamble and header destroyed, no repair: the live pass
    decodes that segment at its predicted place."""
    monkeypatch.setattr(pipeline, "SYNC_INTERVAL_S", 10.0)
    rng = np.random.default_rng(5)
    layout, objects = _picture(size=(320, 240), seed=5)
    p = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc", repair_fraction=0.0)
    timeline = []
    tx = pipeline.transmit_objects(objects, layout, params=p, timeline=timeline)
    seg1 = next(b for b in timeline if b.segment == 1)
    sync_len = pipeline._sync_samples(FS)
    tx[seg1.start - sync_len: seg1.start] = 0.0          # preamble + header of segment 1
    rx = stream.StreamReceiver()
    _feed(rx, _with_silence(tx, rng), rng)
    rx.flush()
    assert rx.results[0] is not None and rx.results[0].ok, rx.sources
    assert rx.sources == ["live"]


def test_wav_writer_keeps_what_was_heard(tmp_path):
    """audio_io.WavWriter, as the live receivers use it: pieces written as they
    arrive (float and raw PCM16) give one WAV with exactly those samples, and
    the file is readable BEFORE close() (the app may be killed mid-session)."""
    from imgsound import audio_io
    rng = np.random.default_rng(3)
    x = np.clip(rng.normal(0, 0.2, FS), -1, 1)
    path = tmp_path / "live.wav"
    w = audio_io.WavWriter(path, FS)
    w.write(x[: FS // 2])
    w.write_pcm16(np.round(x[FS // 2:] * 32767).astype("<i2").tobytes())
    before_close, rate = audio_io.read_wav(path)
    assert rate == FS and len(before_close) == FS
    w.close()
    y, _ = audio_io.read_wav(path)
    # 16-bit rounding, plus the usual write x32767 / read /32768 scale mismatch
    assert np.max(np.abs(y - x)) < 1e-4
    assert w.seconds == pytest.approx(1.0)
