"""Packet layer: self-describing packets with a CRC.

Packet format (all integers big-endian), total size = packet_size bytes:

    offset  size  field
    0       1     version       protocol version, currently 3
    1       1     codec         image codec ID (1 = WebP)
    2       2     image_id      identifies the image (receivers ignore packets of others)
    4       4     payload_len   total length of the image in bytes
    8       2     esi           encoded symbol ID (fountain code, see fountain.py):
                                < K: source symbol esi itself, >= K: repair symbol
    10      ...   data          one fountain-encoded symbol
    -4      4     crc           CRC-32 of everything before it

Every packet carries the full image description. So the receiver needs no
separate header: ANY correctly received packet tells it the image size and K
(the number of source symbols). That is what a one-way broadcast link needs.

The CRC is still needed on top of the Reed-Solomon code: when a codeword has
more errors than RS can fix, RS usually notices, but occasionally it
"corrects" to a wrong codeword. The CRC catches those cases.
"""

import struct
import zlib
from dataclasses import dataclass

VERSION = 3
CODEC_WEBP = 1
CODEC_NAMES = {CODEC_WEBP: "webp"}

_HEADER = struct.Struct(">BBHIH")  # version, codec, image_id, payload_len, esi
HEADER_SIZE = _HEADER.size         # 10
CRC_SIZE = 4
OVERHEAD = HEADER_SIZE + CRC_SIZE  # 14 bytes per packet

MAX_ESI = 0xFFFF  # esi is 16 bits


@dataclass(frozen=True)
class Packet:
    codec: int
    image_id: int
    payload_len: int
    esi: int
    data: bytes


def data_size(packet_size: int) -> int:
    """Symbol bytes carried by one packet."""
    return packet_size - OVERHEAD


def n_source(payload_len: int, packet_size: int) -> int:
    """K = number of source symbols for an image of payload_len bytes (ceil division)."""
    return max(1, -(-payload_len // data_size(packet_size)))


def make_image_id(payload: bytes) -> int:
    """16-bit image ID derived from the content: the same image gives the same ID."""
    return zlib.crc32(payload) & 0xFFFF


def build_packet(codec: int, image_id: int, payload_len: int, esi: int, data: bytes) -> bytes:
    if not 0 <= esi <= MAX_ESI:
        raise ValueError(f"esi {esi} out of range")
    body = _HEADER.pack(VERSION, codec, image_id, payload_len, esi) + data
    return body + struct.pack(">I", zlib.crc32(body))


def parse_packet(raw: bytes) -> Packet | None:
    """Return the packet, or None if the CRC or the fields are invalid."""
    body, crc = raw[:-CRC_SIZE], raw[-CRC_SIZE:]
    if struct.unpack(">I", crc)[0] != zlib.crc32(body):
        return None
    version, codec, image_id, payload_len, esi = _HEADER.unpack(body[:HEADER_SIZE])
    if version != VERSION:
        return None
    return Packet(codec, image_id, payload_len, esi, body[HEADER_SIZE:])
