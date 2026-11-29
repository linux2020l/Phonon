"""Receiver limits (PROTOCOL 16.3): numbers from the air never drive an unbounded
allocation, and a file the receiver cannot open raises one error type
(REVIEW-2026-11-26, section 3)."""
import struct
import zlib

import numpy as np
import pytest

from phonon import analog, crypto, fec, filedata, header, packets, pipeline
from phonon.image_codec import Layout


def _coded(layout, version=header.VERSION):
    h = header.Header("narrow-bpsk", "ldpc12", 0, 4, 1, 0, 7, layout)
    raw = bytearray(header.encode(h)[: header.PAYLOAD_SIZE])
    raw[0] = version
    raw[22:24] = struct.pack(">H", header._crc16(bytes(raw[:22])))
    return fec.encode_short(bytes(raw), header.HEADER_PARITY)


@pytest.mark.parametrize("w,h", [(65535, 65535), (0, 100), (8193, 10), (8192, 8192)])
def test_header_refuses_huge_or_empty_pictures(w, h):
    assert header.decode(_coded(Layout(1, w, h, 1, 1))) is None


def test_header_accepts_a_4k_picture():
    assert header.decode(_coded(Layout(1, 3840, 2160, 1, 1))) is not None


def test_unknown_modem_id_is_reported_as_newer():
    """PROTOCOL 16.2: a sound header of this version with a modem id this receiver does
    not know (a newer or experimental modem, or 255 = reserved) says "update the program"
    instead of "not decoded"; it is still not decoded."""
    from phonon import pipeline
    for modem_id in (len(header.MODEM_IDS), 200, 255):
        h = header.Header("narrow-bpsk", "ldpc12", 0, 4, 1, 0, 7, Layout(1, 320, 240, 1, 1))
        raw = bytearray(header.encode(h)[: header.PAYLOAD_SIZE])
        raw[1] = modem_id
        raw[22:24] = struct.pack(">H", header._crc16(bytes(raw[:22])))
        newer = []
        assert header.decode(fec.encode_short(bytes(raw), header.HEADER_PARITY), None, newer) is None
        assert newer == [f"modem id {modem_id}"]
        assert pipeline.newer_version(None, newer) == f"modem id {modem_id}"
    assert pipeline.newer_version(None, [header.VERSION + 1, "modem id 40"]) == f"header v{header.VERSION + 1}"


def test_newer_header_version_is_reported():
    newer = []
    assert header.decode(_coded(Layout(1, 320, 240, 1, 1), header.VERSION + 1), None, newer) is None
    assert newer == [header.VERSION + 1]


def test_receiver_drops_packets_of_a_huge_object():
    p = pipeline.ProtocolParams(modem="narrow-bpsk")
    st = pipeline._RxState()
    pkt = packets.build_packet(1, 7, 0, 0xFFFFFF, 0, bytes(p.symbol_size))
    assert not pipeline._add_codeword(pkt, 0, p, 7, st)
    assert not st.objects


def test_transmitter_refuses_a_huge_object():
    p = pipeline.ProtocolParams(modem="narrow-bpsk")
    with pytest.raises(ValueError, match="fountain symbols"):
        pipeline.schedule([(packets.MAX_K + 1) * p.symbol_size], [0.1], p)


def _prefix(flags, size, crc=0, name=b""):
    return struct.pack(">BBIIB", 1, flags, size, crc, len(name)) + name


@pytest.mark.parametrize("blob", [
    bytes([3, 0]) + bytes(20),                                 # a newer wrapped version
    bytes([2, 0, 9]) + bytes(20),                              # an unknown compression method
    _prefix(1, 10) + b"\x78\x9cgarbage",                       # broken zlib
    bytes([0x81, 9]) + bytes(70),                              # sealed, unknown KDF
    bytes([0x82, 200]) + bytes(120),                           # signed, damaged
    _prefix(1, filedata.MAX_FILE_BYTES + 1) + zlib.compress(bytes(1000)),   # a bomb
    b"\x01",                                                   # too short
])
def test_unwrap_raises_only_badfile(blob):
    with pytest.raises(filedata.BadFile):
        filedata.unwrap(blob, "passphrase")


def test_passphrase_errors_stay_what_they_are():
    sealed = crypto.seal(filedata.wrap(b"hello", "a.txt"), "right", ops=1, mem_log2=13)
    with pytest.raises(crypto.NeedPassphrase):
        filedata.unwrap(sealed)
    with pytest.raises(crypto.WrongPassphrase):
        filedata.unwrap(sealed, "wrong")


def test_analog_meta_symbol_count_must_match_the_picture():
    m = analog.get_modem("air-scan-analog")
    lay = Layout(1, 64, 48, 1, 1)
    good = analog.n_symbols(m, analog._reals_per_channel(64, 48, False, 32))
    for n_sym, ok in ((good, True), (0, False), (good + 1, False), (65535, False)):
        meta = analog.Meta(False, n_sym, 32, tuple([64] * 18))
        assert (analog._expected_symbols(m, lay, meta) == meta.n_sym) is ok
