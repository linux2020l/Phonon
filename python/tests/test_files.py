"""Files and text messages (phonon.filedata, codec CODEC_FILE): the wrapped
format, received-name safety, size limits, and the whole chain through the
simulator, the streaming receiver and the receiver memory ("send more")."""

import struct
import zlib

import numpy as np
import pytest

from phonon import channel, filedata, header, packets, pipeline, stream
from phonon.image_codec import LAYOUT_FILE, Layout

FS = 48000
P = pipeline.ProtocolParams(modem="room-qpsk")


def _send(objects, layout, params=P, **kw):
    return pipeline.transmit_objects(objects, layout, codec=packets.CODEC_FILE, params=params, **kw)


def test_wrapped_format_matches_an_independent_build():
    """The byte layout of the DOCUMENTED format, rebuilt here with struct
    (not with filedata's own code): what a port must produce."""
    data = b"abc" * 100
    w = filedata.wrap(data, "notes.txt", text=True)
    body = zlib.compress(data, 9)
    name = b"notes.txt"
    # version 2, flags = text, method 1 = zlib
    expect = (bytes([2, 0b10, 1]) + struct.pack(">II", len(data), zlib.crc32(data))
              + bytes([len(name)]) + name + body)
    assert w == expect
    f = filedata.unwrap(w)
    assert f.data == data and f.text and f.crc_ok and f.name == "notes.txt"


def test_version_1_files_are_still_read():
    """Version 1 (no method byte, flags bit 0 = zlib), as sent 2026-11-25 .. 11-28."""
    data = b"abc" * 100
    v1 = (bytes([1, 0b11]) + struct.pack(">II", len(data), zlib.crc32(data))
          + bytes([9]) + b"notes.txt" + zlib.compress(data, 9))
    f = filedata.unwrap(v1)
    assert f.data == data and f.text and f.crc_ok and f.name == "notes.txt"
    assert filedata.peek(v1) == ("notes.txt", len(data), True)
    stored = bytes([1, 0]) + struct.pack(">II", 3, zlib.crc32(b"xyz")) + bytes([1]) + b"a" + b"xyz"
    assert filedata.unwrap(stored).data == b"xyz"


def test_a_newer_method_or_version_says_update():
    """A compression method or format version this program lacks is refused with
    "update", never decoded as something else (PROTOCOL 11.1)."""
    w = bytearray(filedata.wrap(b"abc" * 100, "a.txt"))
    w[2] = 7                                       # a method from the future
    with pytest.raises(filedata.BadFile, match="method 7.*update"):
        filedata.unwrap(bytes(w))
    assert filedata.peek(bytes(w)) == ("a.txt", 300, False)   # the name is still readable
    w[0] = 3
    with pytest.raises(filedata.BadFile, match="version 3.*update"):
        filedata.unwrap(bytes(w))
    assert filedata.peek(bytes(w)) is None


def test_an_unknown_content_codec_is_not_decoded():
    """Packets in a codec this receiver lacks (a later picture codec, PROTOCOL 8.1) are
    dropped and the transmission reported as "a newer format: update", by the batch
    and the streaming receiver alike."""
    obj = np.random.default_rng(3).bytes(400)
    sig = pipeline.transmit_objects([obj], Layout(), codec=77, params=P)
    with pytest.raises(pipeline.ReceiveError, match=r"newer format \(codec 77\): update"):
        pipeline.receive(sig)
    done = []
    r = stream.StreamReceiver(events=lambda k, **d: done.append(d) if k == "done" else None,
                              ultra=False)
    r.feed(np.concatenate([sig, np.zeros(FS, np.float32)]))
    r.flush()
    assert done and done[0]["result"] is None and "codec 77" in done[0]["reason"]


def test_incompressible_content_is_sent_as_it_is():
    data = np.random.default_rng(1).bytes(5000)
    w = filedata.wrap(data, "photo.jpg")
    assert w[2] == filedata.METHOD_STORED and w.endswith(data)
    assert len(w) == len(data) + 12 + len("photo.jpg")


def test_damage_is_detected_and_size_is_bounded():
    data = b"hello world " * 1000
    w = bytearray(filedata.wrap(data, "a.txt"))
    w[-5] ^= 0xFF
    try:
        f = filedata.unwrap(bytes(w))
        assert not f.crc_ok
    except zlib.error:
        pass                                 # broken deflate stream: also not accepted
    # A prefix announcing less than the stream inflates to ("zip bomb"): never more
    # than announced + 1 comes out.
    bomb = zlib.compress(b"\0" * 10_000_000, 9)
    w = struct.pack(">BBBIIB", 2, 0, 1, 100, 0, 1) + b"x" + bomb
    f = filedata.unwrap(w)
    assert len(f.data) <= 101 and not f.crc_ok


@pytest.mark.parametrize("sent, kept", [
    ("../../etc/passwd", "passwd"),
    ("C:\\Windows\\system32\\evil.dll", "evil.dll"),
    ("..", "received_file.bin"),
    (".bashrc", "bashrc"),
    ("con.txt", "received_con.txt"),
    ("звіт за листопад.pdf", "звіт за листопад.pdf"),
    ("a\x00b\x1b[31m.txt", "a_b_[31m.txt"),
    ('what?<>|*".txt', "what______.txt"),
    ("x" * 300 + ".zip", "x" * 116 + ".zip"),
])
def test_received_names_are_made_safe(sent, kept):
    assert filedata.safe_name(sent) == kept


def test_save_never_overwrites(tmp_path):
    f = filedata.FileData("a.txt", b"1", False, True)
    p1 = filedata.save(tmp_path, f)
    p2 = filedata.save(tmp_path, filedata.FileData("a.txt", b"2", False, True))
    assert p1.name == "a.txt" and p2.name == "a (1).txt"
    assert p1.read_bytes() == b"1" and p2.read_bytes() == b"2"


def test_only_the_protocol_limits_refuse():
    """No limit by modem speed (E1): 1.1 MB on narrow-qpsk (refused by the old 1 MB
    limit) is fine; only MAX_OBJECTS objects on air and MAX_FILE_BYTES of content refuse."""
    big = np.random.default_rng(2).bytes(1_100_000)
    lay, objs = filedata.encode(big, "big.bin", pipeline.ProtocolParams(modem="narrow-qpsk"))
    assert lay.mode == LAYOUT_FILE and lay.n_objects == len(objs) > 1
    sym = 16
    most = filedata.MAX_OBJECTS * filedata.MAX_OBJECT_SYMBOLS * sym
    assert len(filedata.split(bytes(most), sym)) == filedata.MAX_OBJECTS
    with pytest.raises(filedata.FileTooLarge):
        filedata.split(bytes(most + 1), sym)
    with pytest.raises(filedata.FileTooLarge):
        filedata.encode(bytes(filedata.MAX_FILE_BYTES + 1), "huge.bin", pipeline.ProtocolParams())


def test_big_file_is_split_into_objects_of_limited_k():
    p = pipeline.ProtocolParams(modem="air-16qam")
    data = np.random.default_rng(3).bytes(700_000)
    lay, objs = filedata.encode(data, "big.bin", p)
    k = [packets.n_source(len(o), p.packet_size) for o in objs]
    assert max(k) <= filedata.MAX_OBJECT_SYMBOLS and lay.width == len(objs)
    assert filedata.decode(lay, dict(enumerate(objs))).data == data
    assert filedata.decode(lay, {0: objs[0]}) is None          # not all there yet
    assert filedata.peek(objs[0]) == ("big.bin", len(data), False)


def test_header_carries_the_file_layout():
    lay = Layout(LAYOUT_FILE, 37, 0, 1, 1)
    h = header.Header("air-16qam", "ldpc23", 0, 4, 3, 0, 0x1234, lay)
    assert header.decode(header.encode(h)) == h
    assert lay.n_objects == 37 and lay.send_order() == list(range(37))


def test_file_through_the_simulator_with_several_objects(monkeypatch):
    """Several objects (the limit made small here so the test is fast), noise
    and a clock error: the file arrives bit-exact under its cleaned name."""
    monkeypatch.setattr(filedata, "MAX_OBJECT_SYMBOLS", 16)
    data = np.random.default_rng(4).bytes(3000)
    lay, objs = filedata.encode(data, "../secret/report.bin", P)
    assert len(objs) > 1
    x = _send(objs, lay)
    y = channel.clock_offset(channel.add_noise(x, 25, FS, np.random.default_rng(5)), 30)
    r = pipeline.receive(y)
    assert r.ok and r.codec == packets.CODEC_FILE and filedata.is_file(r.layout)
    f = filedata.decode(r.layout, r.objects)
    assert f.data == data and f.crc_ok and f.name == "report.bin" and not f.text


def test_text_message_live_and_completed_by_send_more():
    """A text message heard half, then a "send more" round: the streaming
    receiver completes it from both (RxMemory), as for pictures."""
    rng = np.random.default_rng(7)      # varied text: compresses only ~2x (a long message)
    msg = "".join(rng.choice(list("абвгґдеєжзиіїйклмнопрстуфхцчшщьюя ,.!0123456789"), 1500))
    lay, objs = filedata.encode_text(msg, P)
    assert P.n_blocks(sum(map(len, objs))) >= 4
    first = _send(objs, lay)
    more = _send(objs, lay, more=1, more_fraction=0.6)
    half = np.concatenate([first[: len(first) // 2], np.zeros(FS)])
    x = channel.add_noise(np.concatenate([np.zeros(FS), half, np.zeros(3 * FS), more,
                                          np.zeros(FS)]), 25, FS, np.random.default_rng(6))
    events = []
    rx = stream.StreamReceiver(events=lambda kind, **d: events.append((kind, d)))
    for i in range(0, len(x), 4800):
        rx.feed(x[i: i + 4800])
    rx.flush()
    assert len(rx.results) == 2 and not rx.results[0].ok and rx.results[1].ok
    assert rx.results[1].earlier_packets > 0
    f = filedata.decode(rx.results[1].layout, rx.results[1].objects)
    assert f.text and f.message == msg and f.name == filedata.TEXT_NAME
    # a file's "partial" events: only its first source symbols, enough to show its name early
    partial = [d for k, d in events if k == "partial"]
    assert partial and len(partial) <= 2 * pipeline.FILE_PARTIALS and all(d["obj"] == 0 for d in partial)
    assert filedata.peek(partial[0]["data"])[0] == filedata.TEXT_NAME


def test_decode_py_saves_into_a_new_folder(tmp_path):
    """decode.py REC ../out/received/ on a first run: the folder does not exist
    yet; it is created (a path without an extension is a folder), not taken as
    a file name with the file written next to it (found by the author)."""
    import decode
    lay, objs = filedata.encode(b"payload", "a.bin", P)
    r = pipeline.receive(_send(objs, lay))
    assert decode.save_file(r, tmp_path / "received") == 0
    assert (tmp_path / "received" / "a.bin").read_bytes() == b"payload"
    assert decode.save_file(r, tmp_path / "x.bin") == 0          # a file path: next to it
    assert (tmp_path / "a.bin").exists()


def _speechlike(seconds, fs=48000, seed=0):
    """A voiced buzz with formants, syllable-rate envelope and a little noise."""
    rng = np.random.default_rng(seed)
    t = np.arange(int(seconds * fs)) / fs
    env = np.sin(2 * np.pi * 3.5 * t) ** 2
    tone = (np.sign(np.sin(2 * np.pi * 130 * t)) * 0.2 + 0.5 * np.sin(2 * np.pi * 700 * t)
            + 0.3 * np.sin(2 * np.pi * 1900 * t))
    return 0.25 * env * tone + 0.005 * rng.normal(size=len(t))


def test_voice_is_small_ogg_opus_and_plays_back():
    """voice.encode: Ogg/Opus at ~6 kbit/s (~0.8 kB per second), decodes to audio
    of the same length with the same level."""
    from phonon import voice
    x = _speechlike(10.0)
    data = voice.encode(x, 48000)
    assert voice.is_voice_file(data)
    assert 5_000 < len(data) < 10_500                       # 10 s at ~6-8 kbit/s
    y = voice.decode(data, 48000)
    assert abs(len(y) - len(x)) < 0.1 * 48000
    rms = lambda a: float(np.sqrt(np.mean(a ** 2)))  # noqa: E731
    assert rms(y) == pytest.approx(rms(x), rel=0.3)


def test_voice_message_through_the_simulator():
    """A voice message is a file with FLAG_VOICE: the receiver knows to offer Play."""
    from phonon import voice
    data = voice.encode(_speechlike(4.0, seed=1), 48000)
    layout, objects = filedata.encode_voice(data, P, name="voice_test.opus")
    tx = pipeline.transmit_objects(objects, layout, codec=packets.CODEC_FILE, params=P)
    r = pipeline.receive(channel.add_noise(tx, 25, 48000, np.random.default_rng(2)))
    f = filedata.decode(r.layout, r.objects)
    assert f.voice and not f.text and f.crc_ok and f.data == data and f.name == "voice_test.opus"
    assert not filedata.unwrap(filedata.wrap(b"x", "a.bin")).voice
