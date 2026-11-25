"""Segment header: tells the receiver how to decode the blocks that follow (M6, v2 in M7, v3 H).

Every segment of a transmission starts with the preamble and this header:

    | preamble 0.4 s | gap | header (4-FSK, hopping) | gap | block | block | ... |

so a receiver can start at ANY segment (join late, survive a destroyed
preamble) and needs no settings: the header names the modem, the FEC and how
the received objects form the picture.

Header format (big-endian), 18 bytes:

    offset  size  field
    0       1     version       header format version, currently 4
    1       1     modem_id      index into MODEM_IDS (below)
    2       1     fec_id        0 = Reed-Solomon, 1/2/3 = LDPC rate 7/8, 2/3, 1/2 (FEC_IDS)
    3       1     fec_param     RS: parity bytes per codeword; LDPC: 0
    4       1     depth         interleaving depth (codewords per block)
    5       1     n_blocks      number of blocks in THIS segment
    6       2     first_block   index of this segment's first block in the transmission
    8       2     image_id      same as in every packet
    10      1     layout_mode   image_codec.Layout.mode (0 raw, 1 image, 2 preview + image,
                                3 file: width = number of objects, height 0)
    11      2     width         picture width, pixels
    13      2     height        picture height, pixels
    15      1     grid          (cols << 4) | rows
    16      2     crc16         CRC-16/CCITT-FALSE of bytes 0..15

It is protected by Reed-Solomon with HEADER_PARITY = 16 parity bytes (34 bytes
total, corrects 8 bad bytes or 16 erasures) and always sent with HEADER_MODEM,
so the header decodes wherever any data mode could work.

Modulation: the robust header (v3) or, since v4, a fast one (FAST_HEADER_MODEM,
below) for the modes that need a good channel anyway; the preamble tells which.
Robust (v3): "header-fsk4" = 4-FSK at 62.5 baud (16 ms symbols) with
frequency hopping, see modem_fsk.HEADER_PARAMS; 136 symbols = 2.18 s.
v2 used plain 4-FSK at 250 baud (0.54 s). Hardware tests showed why it had to
change: in real rooms the 4 ms symbols drown in echoes, and a tone that falls
into a notch of the room's frequency response is lost every time. Without a
header nothing at all is received, so the header must be the most robust part
of the signal. Measured (DESIGN.md, hardware tests): v3 decodes 100 % on both
recorded room responses where v2 got 0-87 %, ~95 % on very reverberant random
rooms, and 4-6 dB lower SNR on AWGN / FM / SSB. Cost: +1.6 s per segment.
"""

import binascii
import struct
from dataclasses import dataclass, field

import numpy as np

from . import fec
from .image_codec import Layout
from .modem import get_modem

VERSION = 4  # 4: 30 s segments (pipeline.SYNC_INTERVAL_S); no receiver for older ones
HEADER_PARITY = 16

# Fixed numbering for the header (part of the specification: never reorder).
MODEM_IDS = ["fsk4",
             "narrow-bpsk", "narrow-qpsk", "narrow-16qam",
             "acoustic-bpsk", "acoustic-qpsk", "acoustic-16qam",
             "wide-bpsk", "wide-qpsk", "wide-16qam",
             "room-bpsk", "room-qpsk", "room-16qam",
             "air-bpsk", "air-qpsk", "air-16qam",          # since 2026-11-25
             "wide-64qam", "air-64qam",                    # experimental, 2026-11-25
             "narrow-analog", "air-analog"]                # experimental (imgsound.analog)
# Append only: the index is on air. ldpc = rate 7/8, ldpc23 = 2/3, ldpc12 = 1/2.
FEC_IDS = ["rs", "ldpc", "ldpc23", "ldpc12"]

_FIELDS = struct.Struct(">BBBBBBHHBHHB")
_CRC = struct.Struct(">H")
PAYLOAD_SIZE = _FIELDS.size + _CRC.size          # 18
CODED_SIZE = PAYLOAD_SIZE + HEADER_PARITY        # 34 bytes on air

HEADER_MODEM = "header-fsk4"
# Fast header (since v4): the same 34 bytes in OFDM BPSK, 400-2600 Hz (passes a
# radio as well as a speaker), 5 symbols = 0.24 s instead of 2.18 s. For the
# modes that need a good channel anyway (pipeline.ProtocolParams.fast_header);
# the preamble's blip direction says which header follows (sync.py).
FAST_HEADER_MODEM = "narrow-bpsk"


def _modem(fast: bool):
    return get_modem(FAST_HEADER_MODEM if fast else HEADER_MODEM)


@dataclass(frozen=True)
class Header:
    modem: str
    fec: str
    rs_parity: int
    depth: int
    n_blocks: int
    first_block: int
    image_id: int
    layout: Layout = field(default_factory=Layout)


def _crc16(data: bytes) -> int:
    return binascii.crc_hqx(data, 0xFFFF)


def encode(h: Header) -> bytes:
    lay = h.layout
    fields = _FIELDS.pack(VERSION, MODEM_IDS.index(h.modem), FEC_IDS.index(h.fec),
                          h.rs_parity, h.depth, h.n_blocks, h.first_block, h.image_id,
                          lay.mode, lay.width, lay.height, (lay.cols << 4) | lay.rows)
    payload = fields + _CRC.pack(_crc16(fields))
    return fec.encode_short(payload, HEADER_PARITY)


def decode(coded: bytes, quality: np.ndarray | None = None) -> Header | None:
    """Reed-Solomon decode, check CRC and fields.

    Weak bytes (quality < 0.4) are tried as erasures first, then only the
    HEADER_PARITY // 2 weakest, then none. Hardware run 8: the fast (OFDM)
    header had 1 wrong byte but 16 bytes flagged weak (carriers below 0.4 x
    the median in a room's uneven response, still correct at 35 dB): 16
    erasures + 1 error is beyond RS(34,18), errors alone (up to 8) are not.
    The CRC-16 rejects a wrong correction."""
    tries = [None]
    if quality is not None:
        weak = np.flatnonzero(quality < 0.4)
        weakest = weak[np.argsort(quality[weak])][: HEADER_PARITY // 2]
        tries = [weak, np.sort(weakest), None]
    for erasures in tries:
        h = _decode_with(coded, erasures)
        if h is not None:
            return h
    return None


def _decode_with(coded: bytes, erasures) -> Header | None:
    payload = fec.decode_short(coded, HEADER_PARITY, erasures)
    if payload is None:
        return None
    fields, crc = payload[: _FIELDS.size], payload[_FIELDS.size :]
    if _CRC.unpack(crc)[0] != _crc16(fields):
        return None
    (version, modem_id, fec_id, rs_parity, depth, n_blocks, first_block, image_id,
     mode, width, height, grid) = _FIELDS.unpack(fields)
    if (version != VERSION or modem_id >= len(MODEM_IDS) or fec_id >= len(FEC_IDS)
            or depth == 0 or rs_parity > 128 or mode > 3):   # 3 = file (since 2026-11-25)
        return None
    layout = Layout(mode, width, height, max(1, grid >> 4), max(1, grid & 0xF))
    return Header(MODEM_IDS[modem_id], FEC_IDS[fec_id], rs_parity, depth, n_blocks,
                  first_block, image_id, layout)


def modulate(h: Header, fast: bool = False) -> np.ndarray:
    return _modem(fast).modulate_block(encode(h))


def n_samples(fast: bool = False) -> int:
    return _modem(fast).samples_for_bytes(CODED_SIZE)


def demodulate(samples: np.ndarray, start: int, freq_offset_hz: float,
               fast: bool = False) -> tuple[Header | None, float]:
    """Decode the header that should start at `start`. Returns (header or None, timing offset)."""
    try:
        d = _modem(fast).demodulate_block(samples, start, CODED_SIZE, freq_offset_hz)
    except ValueError:
        return None, 0.0
    return decode(d.data, d.quality), d.timing_offset
