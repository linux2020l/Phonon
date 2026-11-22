"""Segment header: tells the receiver how to decode the blocks that follow (M6).

Every segment of a transmission starts with the preamble and this header:

    | preamble 0.4 s | gap | header (4-FSK) | gap | block | block | ... |

so a receiver can start at ANY segment (join late, survive a destroyed
preamble) and needs no settings: the header names the modem and FEC.

Header format (big-endian), 11 bytes:

    offset  size  field
    0       1     version       header format version, currently 1
    1       1     modem_id      index into MODEM_IDS (below)
    2       1     rs_parity     Reed-Solomon parity bytes per codeword
    3       1     depth         interleaving depth (codewords per block)
    4       1     n_blocks      number of blocks in THIS segment
    5       2     first_block   index of this segment's first block in the transmission
    7       2     image_id      same as in every packet
    9       2     crc16         CRC-16/CCITT-FALSE of bytes 0..8

It is protected by Reed-Solomon with HEADER_PARITY = 16 parity bytes (27 bytes
total, corrects 8 bad bytes or 16 erasures) and always sent with 4-FSK, the
most robust modem, so the header decodes wherever any data mode could work.
"""

import binascii
import struct
from dataclasses import dataclass

import numpy as np

from . import fec
from .modem import get_modem

VERSION = 1
HEADER_PARITY = 16

# Fixed numbering for the header (part of the specification: never reorder).
MODEM_IDS = ["fsk4",
             "narrow-bpsk", "narrow-qpsk", "narrow-16qam",
             "acoustic-bpsk", "acoustic-qpsk", "acoustic-16qam",
             "wide-bpsk", "wide-qpsk", "wide-16qam"]

_FIELDS = struct.Struct(">BBBBBHH")
_CRC = struct.Struct(">H")
PAYLOAD_SIZE = _FIELDS.size + _CRC.size          # 11
CODED_SIZE = PAYLOAD_SIZE + HEADER_PARITY        # 27 bytes on air

HEADER_MODEM = "fsk4"


@dataclass(frozen=True)
class Header:
    modem: str
    rs_parity: int
    depth: int
    n_blocks: int
    first_block: int
    image_id: int


def _crc16(data: bytes) -> int:
    return binascii.crc_hqx(data, 0xFFFF)


def encode(h: Header) -> bytes:
    fields = _FIELDS.pack(VERSION, MODEM_IDS.index(h.modem), h.rs_parity, h.depth,
                          h.n_blocks, h.first_block, h.image_id)
    payload = fields + _CRC.pack(_crc16(fields))
    return fec.encode_short(payload, HEADER_PARITY)


def decode(coded: bytes, quality: np.ndarray | None = None) -> Header | None:
    """Reed-Solomon decode (weak bytes as erasures), check CRC and fields."""
    erasures = None if quality is None else np.flatnonzero(quality < 0.4)
    payload = fec.decode_short(coded, HEADER_PARITY, erasures)
    if payload is None:
        return None
    fields, crc = payload[: _FIELDS.size], payload[_FIELDS.size :]
    if _CRC.unpack(crc)[0] != _crc16(fields):
        return None
    version, modem_id, rs_parity, depth, n_blocks, first_block, image_id = _FIELDS.unpack(fields)
    if version != VERSION or modem_id >= len(MODEM_IDS) or depth == 0 or rs_parity > 128:
        return None
    return Header(MODEM_IDS[modem_id], rs_parity, depth, n_blocks, first_block, image_id)


def modulate(h: Header) -> np.ndarray:
    return get_modem(HEADER_MODEM).modulate_block(encode(h))


def n_samples() -> int:
    return get_modem(HEADER_MODEM).samples_for_bytes(CODED_SIZE)


def demodulate(samples: np.ndarray, start: int, freq_offset_hz: float) -> tuple[Header | None, float]:
    """Decode the header that should start at `start`. Returns (header or None, timing offset)."""
    try:
        d = get_modem(HEADER_MODEM).demodulate_block(samples, start, CODED_SIZE, freq_offset_hz)
    except ValueError:
        return None, 0.0
    return decode(d.data, d.quality), d.timing_offset
