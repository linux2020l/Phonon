"""Packet layer: self-describing packets with a CRC.

A transmission carries one or more OBJECTS (M7): the whole image, or tiles of
it, or a small preview plus the image (see image_codec.Layout). Every object
has its own fountain code; a packet carries one encoded symbol of one object.

Packet format (all integers big-endian), total size = packet_size bytes:

    offset  size  field
    0       1     version       packet format version, currently 4
    1       1     codec         content codec ID (registry below; PROTOCOL 8.1)
    2       2     image_id      identifies the transmission (all its objects)
    4       1     obj           object number (meaning: see image_codec.Layout)
    5       3     obj_len       length of this object in bytes
    8       2     esi           encoded symbol ID (fountain code, see fountain.py):
                                < K: source symbol esi itself, >= K: repair symbol
    10      ...   data          one fountain-encoded symbol
    -4      4     crc           CRC-32 of everything before it

Every packet carries its object's size, so ANY correctly received packet tells
the receiver K for that object. That is what a one-way broadcast link needs.

The CRC is still needed on top of the FEC: when a codeword has more errors than
the code can fix, the decoder usually notices, but occasionally it "corrects"
to a wrong codeword. The CRC catches those cases.
"""

import struct
import zlib
from dataclasses import dataclass

VERSION = 4
# Content codec registry (PROTOCOL 8.1): what every object of the transmission is.
# 1 WebP picture objects (image_codec), 2 a wrapped file (filedata.py, since 2026-11-25);
# 3-254 reserved for later codecs (picture codecs such as JPEG XL, neural image codecs);
# 0 and 255 are never used. A receiver decodes only the ids it knows: a packet with
# another id is dropped (never shown as WebP) and the transmission reported as "a newer
# format: update" (unknown_codec_text). The saved audio lets a newer version open it.
CODEC_WEBP = 1
CODEC_FILE = 2
KNOWN_CODECS = frozenset({CODEC_WEBP, CODEC_FILE})
CODEC_NAMES = {CODEC_WEBP: "webp", CODEC_FILE: "file"}


def unknown_codec_text(codec: int) -> str:
    """What a receiver says about content in a codec it does not know."""
    return f"content in a newer format (codec {codec}): update Phonon"

_HEADER = struct.Struct(">BBHB3sH")  # version, codec, image_id, obj, obj_len (24 bit), esi
HEADER_SIZE = _HEADER.size           # 10
CRC_SIZE = 4
OVERHEAD = HEADER_SIZE + CRC_SIZE    # 14 bytes per packet

MAX_ESI = 0xFFFF       # esi is 16 bits
MAX_OBJ_LEN = 0xFFFFFF  # obj_len is 24 bits
# Source symbols per object (PROTOCOL 16.3): the fountain decoder costs O(K^3), and
# esi is 16 bits anyway. A receiver drops packets of a larger object (a hostile or
# broken sender must not make it allocate K x K); a transmitter refuses to send one
# (files are cut into objects of 2048 symbols, filedata.MAX_OBJECT_SYMBOLS).
MAX_K = 8192


@dataclass(frozen=True)
class Packet:
    codec: int
    image_id: int
    obj: int
    obj_len: int
    esi: int
    data: bytes


def data_size(packet_size: int) -> int:
    """Symbol bytes carried by one packet."""
    return packet_size - OVERHEAD


def n_source(obj_len: int, packet_size: int) -> int:
    """K = number of source symbols for an object of obj_len bytes (ceil division)."""
    return max(1, -(-obj_len // data_size(packet_size)))


def make_image_id(*objects: bytes) -> int:
    """16-bit ID derived from the content: the same image gives the same ID."""
    crc = 0
    for o in objects:
        crc = zlib.crc32(o, crc)
    return crc & 0xFFFF


def build_packet(codec: int, image_id: int, obj: int, obj_len: int, esi: int,
                 data: bytes) -> bytes:
    if not 0 <= esi <= MAX_ESI:
        raise ValueError(f"esi {esi} out of range")
    if not 0 <= obj_len <= MAX_OBJ_LEN:
        raise ValueError(f"object too large: {obj_len} bytes")
    body = _HEADER.pack(VERSION, codec, image_id, obj, obj_len.to_bytes(3, "big"), esi) + data
    return body + struct.pack(">I", zlib.crc32(body))


def parse_packet(raw: bytes) -> Packet | None:
    """Return the packet, or None if the CRC or the fields are invalid."""
    body, crc = raw[:-CRC_SIZE], raw[-CRC_SIZE:]
    if struct.unpack(">I", crc)[0] != zlib.crc32(body):
        return None
    version, codec, image_id, obj, obj_len, esi = _HEADER.unpack(body[:HEADER_SIZE])
    if version != VERSION:
        return None
    return Packet(codec, image_id, obj, int.from_bytes(obj_len, "big"), esi, body[HEADER_SIZE:])
