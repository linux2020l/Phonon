"""Framing layer: wraps the image bytes into a frame = header + payload.

M1 frame format (all integers big-endian):

    offset  size  field
    0       2     magic         b"IS" ("Image over Sound")
    2       1     version       protocol version, currently 1
    3       1     codec         image codec ID (1 = WebP)
    4       4     payload_len   number of payload bytes that follow the header
    8       4     payload_crc   CRC-32 of the payload
    12      2     header_crc    CRC-16/CCITT of bytes 0..11
    14      ...   payload

There is no FEC in M1, so a single bit error breaks the image. The two CRCs do
not fix errors, but they let the receiver *detect* them and say so clearly,
instead of silently producing garbage. Packets, FEC and fountain codes replace
this simple format in later milestones (M3, M4).
"""

import binascii
import struct
import zlib
from dataclasses import dataclass

MAGIC = b"IS"
VERSION = 1
CODEC_WEBP = 1

CODEC_NAMES = {CODEC_WEBP: "webp"}

# Sanity limit. A corrupted length field could otherwise ask the receiver
# to demodulate hours of audio. 1 MB is far above any realistic image here.
MAX_PAYLOAD_LEN = 1_000_000

# struct format: ">" big-endian, "2s" 2-byte string, "B" uint8, "I" uint32, "H" uint16
_FIELDS = struct.Struct(">2sBBII")      # everything covered by header_crc
_HEADER_CRC = struct.Struct(">H")
HEADER_SIZE = _FIELDS.size + _HEADER_CRC.size  # 14 bytes


class FrameError(Exception):
    """The received bytes are not a valid frame header."""


@dataclass(frozen=True)
class Header:
    version: int
    codec: int
    payload_len: int
    payload_crc: int


def _crc16(data: bytes) -> int:
    # binascii.crc_hqx is CRC-16/CCITT (poly 0x1021). Initial value 0xFFFF
    # (the common "CCITT-FALSE" variant) so that all-zero data does not give 0.
    return binascii.crc_hqx(data, 0xFFFF)


def build_frame(payload: bytes, codec: int = CODEC_WEBP) -> bytes:
    """Return header + payload, ready to be modulated."""
    if len(payload) > MAX_PAYLOAD_LEN:
        raise ValueError(f"Payload too large: {len(payload)} > {MAX_PAYLOAD_LEN} bytes")
    fields = _FIELDS.pack(MAGIC, VERSION, codec, len(payload), zlib.crc32(payload))
    return fields + _HEADER_CRC.pack(_crc16(fields)) + payload


def parse_header(data: bytes) -> Header:
    """Parse and validate the first HEADER_SIZE bytes. Raises FrameError if invalid."""
    if len(data) < HEADER_SIZE:
        raise FrameError(f"Need {HEADER_SIZE} header bytes, got {len(data)}")

    fields = data[: _FIELDS.size]
    (received_crc,) = _HEADER_CRC.unpack(data[_FIELDS.size : HEADER_SIZE])
    if _crc16(fields) != received_crc:
        raise FrameError("Header CRC mismatch (header was corrupted)")

    magic, version, codec, payload_len, payload_crc = _FIELDS.unpack(fields)
    if magic != MAGIC:
        raise FrameError(f"Bad magic {magic!r}, expected {MAGIC!r}")
    if version != VERSION:
        raise FrameError(f"Unsupported protocol version {version}")
    if payload_len > MAX_PAYLOAD_LEN:
        raise FrameError(f"Implausible payload length {payload_len}")

    return Header(version, codec, payload_len, payload_crc)


def payload_crc_ok(payload: bytes, header: Header) -> bool:
    """True if the payload matches the CRC-32 stored in the header."""
    return zlib.crc32(payload) == header.payload_crc
