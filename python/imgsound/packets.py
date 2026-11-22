"""Packet layer: split the image bytes into self-describing packets with a CRC.

Packet format (all integers big-endian), total size = packet_size bytes:

    offset  size  field
    0       1     version       protocol version, currently 2
    1       1     codec         image codec ID (1 = WebP)
    2       2     image_id      identifies the image (receivers ignore packets of others)
    4       4     payload_len   total length of the image in bytes
    8       2     seq           packet number, 0 .. n_packets-1
    10      ...   data          a slice of the image (the last one is zero-padded)
    -4      4     crc           CRC-32 of everything before it

Every packet carries the full image description. So the receiver needs no
separate header: ANY correctly received packet tells it how big the image is
and how many packets to expect. That is what a one-way broadcast link needs
(a receiver may tune in late) and what fountain codes (M4) will build on.

The CRC is still needed on top of the Reed-Solomon code: when a codeword has
more errors than RS can fix, RS usually notices, but occasionally it
"corrects" to a wrong codeword. The CRC catches those cases.
"""

import struct
import zlib
from dataclasses import dataclass

VERSION = 2
CODEC_WEBP = 1
CODEC_NAMES = {CODEC_WEBP: "webp"}

_HEADER = struct.Struct(">BBHIH")  # version, codec, image_id, payload_len, seq
HEADER_SIZE = _HEADER.size         # 10
CRC_SIZE = 4
OVERHEAD = HEADER_SIZE + CRC_SIZE  # 14 bytes per packet

MAX_PACKETS = 65536  # seq is 16 bits


@dataclass(frozen=True)
class Packet:
    codec: int
    image_id: int
    payload_len: int
    seq: int
    data: bytes  # always data_size(packet_size) bytes, last one zero-padded


def data_size(packet_size: int) -> int:
    """Image bytes carried by one packet."""
    return packet_size - OVERHEAD


def n_packets(payload_len: int, packet_size: int) -> int:
    """How many packets an image of payload_len bytes needs (ceil division)."""
    return max(1, -(-payload_len // data_size(packet_size)))


def make_image_id(payload: bytes) -> int:
    """16-bit image ID derived from the content: the same image gives the same ID."""
    return zlib.crc32(payload) & 0xFFFF


def build_packets(payload: bytes, packet_size: int, codec: int = CODEC_WEBP) -> list[bytes]:
    """Split payload into packets of exactly packet_size bytes each."""
    ds = data_size(packet_size)
    count = n_packets(len(payload), packet_size)
    if count > MAX_PACKETS:
        raise ValueError(f"Image too large: {count} packets > {MAX_PACKETS}")
    image_id = make_image_id(payload)

    packets = []
    for seq in range(count):
        chunk = payload[seq * ds : (seq + 1) * ds].ljust(ds, b"\x00")
        body = _HEADER.pack(VERSION, codec, image_id, len(payload), seq) + chunk
        packets.append(body + struct.pack(">I", zlib.crc32(body)))
    return packets


def parse_packet(raw: bytes) -> Packet | None:
    """Return the packet, or None if the CRC or the fields are invalid."""
    body, crc = raw[:-CRC_SIZE], raw[-CRC_SIZE:]
    if struct.unpack(">I", crc)[0] != zlib.crc32(body):
        return None
    version, codec, image_id, payload_len, seq = _HEADER.unpack(body[:HEADER_SIZE])
    if version != VERSION or seq >= n_packets(payload_len, len(raw)):
        return None
    return Packet(codec, image_id, payload_len, seq, body[HEADER_SIZE:])


def reassemble(received: dict[int, bytes], payload_len: int, packet_size: int) -> bytes | None:
    """Join packet data in order. None if any packet is missing."""
    count = n_packets(payload_len, packet_size)
    if any(seq not in received for seq in range(count)):
        return None
    return b"".join(received[seq] for seq in range(count))[:payload_len]
