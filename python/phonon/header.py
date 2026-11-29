"""Segment header: tells the receiver how to decode the blocks that follow (M6, v2 in M7, v3 H).

Every segment of a transmission starts with the preamble and this header:

    | preamble 0.4 s | gap | header (4-FSK, hopping) | gap | block | block | ... |

so a receiver can start at ANY segment (join late, survive a destroyed
preamble) and needs no settings: the header names the modem, the FEC and how
the received objects form the picture.

Header format (big-endian), 24 bytes:

    offset  size  field
    0       1     version       header format version, currently 8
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
    16      1     band_lo       custom band, low edge / 100 Hz (v5); 0 = the profile's band
    17      1     band_hi       custom band, high edge / 100 Hz (v5); 0 with band_lo = 0
    18      2     total_blocks  blocks in the whole transmission, all parts (v6); 0 = unknown
    20      1     flags         bit 0: postamble = this header describes the segment that
                                ENDS here (PROTOCOL 3.5); other bits 0, ignored (v7)
    21      1     round         0 = the transmission itself, r = "send more" round r; an
                                identical repeat keeps it (Chase combining, v7)
    22      2     crc16         CRC-16/CCITT-FALSE of bytes 0..21

total_blocks lets the receiver show its progress and tell "the transmitter
stopped" from "a fade" (it knows where the transmission ends); a header whose
first_block + n_blocks exceeds a non-zero total_blocks is rejected as garbage.

A custom band (modem.split_band: "narrow-qpsk@1000-2000") is only allowed for
the OFDM data modems and must pass modem.band_problem; a header with any other
band is rejected as garbage.

It is protected by Reed-Solomon with HEADER_PARITY = 16 parity bytes (40 bytes
total, corrects 8 bad bytes or 16 erasures) and always sent with HEADER_MODEM,
so the header decodes wherever any data mode could work.

Modulation: the robust header (v3) or, since v4, a fast one (FAST_HEADER_MODEM,
below) for the modes that need a good channel anyway; the preamble tells which.
Robust (v3): "header-fsk4" = 4-FSK at 62.5 baud (16 ms symbols) with
frequency hopping, see modem_fsk.HEADER_PARAMS; 160 symbols = 2.56 s (v4, 18 bytes: 2.18 s;
v5, 20 bytes: 2.30 s). The fast header stays 5 OFDM symbols = 0.24 s.
v2 used plain 4-FSK at 250 baud (0.54 s). Hardware tests showed why it had to
change: in real rooms the 4 ms symbols drown in echoes, and a tone that falls
into a notch of the room's frequency response is lost every time. Without a
header nothing at all is received, so the header must be the most robust part
of the signal. Measured (DESIGN.md, hardware tests): v3 decodes 100 % on both
recorded room responses where v2 got 0-87 %, ~95 % on very reverberant random
rooms, and 4-6 dB lower SNR on AWGN / FM / SSB. Cost: +1.6 s per segment.
"""

import binascii
import dataclasses
import struct
from dataclasses import dataclass, field

import numpy as np

from . import fec
from .image_codec import Layout
from .modem import BAND_STEP_HZ, band_problem, get_modem, split_band, supports_band, with_band

# 4: 30 s segments (pipeline.SYNC_INTERVAL_S); 5: custom band; 6: total_blocks
# + 2 reserved bytes (both 2026-11-26). No receiver for older ones.
# 7 (2026-11-26): flags (postamble) and round instead of the reserved bytes.
VERSION = 8          # 8 (2026-11-27): the same fields; the air modems' header in the air kind (AIR)
HEADER_PARITY = 16

# Fixed numbering for the header (part of the specification: never reorder).
# None = a retired id (the modem was removed on 2026-11-26): never reused, a
# header with it is rejected. Their names, for old recordings and documents:
# 4-6 acoustic-bpsk/qpsk/16qam, 7-9 wide-bpsk/qpsk/16qam, 16 wide-64qam.
MODEM_IDS = ["fsk4",
             "narrow-bpsk", "narrow-qpsk", "narrow-16qam",
             None, None, None,                             # retired: acoustic-*
             None, None, None,                             # retired: wide-*
             "room-bpsk", "room-qpsk", "room-16qam",
             "air-bpsk", "air-qpsk", "air-16qam",          # since 2026-11-25
             None, "air-64qam",                            # wide-64qam retired; air-64qam experimental
             None, None,                                   # retired 2026-11-26: narrow-analog, the DCT air-analog (E4; the name now = the line scan, 2026-11-29)
             "air-256qam", "air-1024qam",                  # experimental (E12, 2026-11-26)
             "air-4096qam",                                # experimental (E12)
             "ultra-bpsk", "ultra-qpsk", "ultra-16qam",    # experimental: near ultrasound
             "ultra-64qam", "ultra-256qam",                # (phonon.ultra, 2026-11-26)
             "air-analog",                            # analog line scan (phonon.analog, E15)
             "air-1024qam-lo64",                           # experimental: 1024QAM, < 2.7 kHz 64QAM (E23)
             "air-jscc-c16-ml", "air-jscc-h16-ml"]         # experimental: neural pictures (phonon.jscc, E27, 2026-11-29)
# Append only: the index is on air. ldpc = rate 7/8, ldpc23 = 2/3, ldpc12 = 1/2.
FEC_IDS = ["rs", "ldpc", "ldpc23", "ldpc12"]

_FIELDS = struct.Struct(">BBBBBBHHBHHBBBHBB")
_CRC = struct.Struct(">H")
PAYLOAD_SIZE = _FIELDS.size + _CRC.size          # 24
CODED_SIZE = PAYLOAD_SIZE + HEADER_PARITY        # 40 bytes on air

HEADER_MODEM = "header-fsk4"
# Fast header (since v4): the same 34 bytes in OFDM BPSK, 400-2600 Hz (passes a
# radio as well as a speaker), 5 symbols = 0.24 s instead of 2.56 s (v6). For the
# modes that need a good channel anyway (pipeline.ProtocolParams.fast_header);
# the preamble's blip direction says which header follows (sync.py).
FAST_HEADER_MODEM = "narrow-bpsk"
FAST_HEADER_BAND_HZ = (400, 2600)    # = the narrow profile's band (modem_ofdm.PROFILES)


# Receiver limits (PROTOCOL 16.3): a header that passes RS and CRC can still come from a
# hostile or broken sender; the receiver must not allocate from it without a bound
# (REVIEW-2026-11-26: 65535 x 65535 made the picture composer ask for 12.9 GB).
MAX_SIDE = 8192                  # picture width / height, pixels
MAX_PIXELS = 1 << 25             # width * height (33.5 Mpx: a 4K photo is 8.3)


def layout_problem(mode: int, width: int, height: int) -> str:
    """Why a layout from a header is refused ("" = fine)."""
    if mode in (1, 2):           # a picture
        if not (1 <= width <= MAX_SIDE and 1 <= height <= MAX_SIDE):
            return f"picture size {width} x {height} outside 1..{MAX_SIDE}"
        if width * height > MAX_PIXELS:
            return f"picture of {width * height} pixels (at most {MAX_PIXELS})"
    if mode == 3 and not (1 <= width <= 255 and height == 0):
        return f"file of {width} objects"
    return ""


# Air header (v8, 2026-11-27, DESIGN E28): the air profile's modems (default band) send
# their header, meta frame and postamble as AIR_HEADER_SYMBOLS of OFDM BPSK on ALL the
# air carriers (300 Hz - 20 kHz, 20 ms prefix): the 40 coded bytes repeated
# AIR_HEADER_COPIES times in sending order, the rest of the block zero bytes; the
# receiver adds the copies' soft bits. Why: at 50 cm from a laptop speaker the room's
# echo beyond 8 ms is only 12 dB below the direct sound (2026-11-27 live); the fast
# header's 8 ms prefix and narrow 400-2600 Hz band (where a laptop speaker radiates
# least) left 20 of 40 bytes wrong at any SNR. 8 symbols: the air profile's
# min_block_symbols (every carrier sees two pilots). 0.8 s instead of 0.24 s (+2 % of
# a 30 s segment). The kind value "air" (not a bool) runs through the code that passes
# `fast` around: truthy, so everything "fast" (the blip direction) applies to it too.
AIR = "air"
AIR_HEADER_MODEM = "air-bpsk"
AIR_HEADER_SYMBOLS = 8


def _air():
    m = get_modem(AIR_HEADER_MODEM)
    n_bytes = AIR_HEADER_SYMBOLS * m.bits_per_symbol // 8
    return m, n_bytes, n_bytes // CODED_SIZE


def _modem(fast):
    return get_modem(AIR_HEADER_MODEM if fast == AIR else FAST_HEADER_MODEM if fast else HEADER_MODEM)


def modulate_coded(coded: bytes, fast=False) -> np.ndarray:
    """40 coded bytes (a header or analog's meta frame) in header kind `fast`."""
    if fast == AIR:
        m, n_bytes, copies = _air()
        return m.modulate_block((coded * copies).ljust(n_bytes, b"\0"))
    return _modem(fast).modulate_block(coded)


def demodulate_coded(samples, start: int, freq_offset_hz: float, fast=False):
    """-> modem.DemodResult of the 40 coded bytes (raises ValueError past the end).
    Air kind: the copies' soft bits added; quality per byte = its weakest bit's
    |sum| / the median (as the OFDM modem's own quality)."""
    if fast != AIR:
        return _modem(fast).demodulate_block(samples, start, CODED_SIZE, freq_offset_hz)
    m, n_bytes, copies = _air()
    d = m.demodulate_block(samples, start, n_bytes, freq_offset_hz)
    llr = d.llr[: copies * CODED_SIZE * 8].reshape(copies, CODED_SIZE * 8).sum(axis=0)
    data = np.packbits(llr < 0).tobytes()            # llr > 0: bit 0 more likely
    weakest = np.abs(llr).reshape(CODED_SIZE, 8).min(axis=1)
    quality = np.clip(weakest / max(float(np.median(weakest)), 1e-12), 0.0, 1.0)
    return dataclasses.replace(d, data=data, quality=quality, llr=llr)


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
    total_blocks: int = 0         # blocks in the whole transmission (v6); 0 = unknown
    postamble: bool = False       # describes the segment that ends here (v7, PROTOCOL 3.5)
    round: int = 0                # "send more" round (v7)


def _crc16(data: bytes) -> int:
    return binascii.crc_hqx(data, 0xFFFF)


def encode(h: Header) -> bytes:
    lay = h.layout
    base, band = split_band(h.modem)
    lo, hi = (0, 0) if band is None else (band[0] // BAND_STEP_HZ, band[1] // BAND_STEP_HZ)
    fields = _FIELDS.pack(VERSION, MODEM_IDS.index(base), FEC_IDS.index(h.fec),
                          h.rs_parity, h.depth, h.n_blocks, h.first_block, h.image_id,
                          lay.mode, lay.width, lay.height, (lay.cols << 4) | lay.rows, lo, hi,
                          h.total_blocks, int(h.postamble), h.round)
    payload = fields + _CRC.pack(_crc16(fields))
    return fec.encode_short(payload, HEADER_PARITY)


def decode(coded: bytes, quality: np.ndarray | None = None,
           newer: list | None = None) -> Header | None:
    """Reed-Solomon decode, check CRC and fields.

    Weak bytes (quality < 0.4) are tried as erasures first, then only the
    HEADER_PARITY // 2 weakest, then none. Hardware run 8: the fast (OFDM)
    header had 1 wrong byte but 16 bytes flagged weak (carriers below 0.4 x
    the median in a room's uneven response, still correct at 35 dB): 16
    erasures + 1 error is beyond RS(34,18), errors alone (up to 8) are not.
    The CRC-16 rejects a wrong correction.

    newer: a list; a header whose RS and CRC are fine but whose version is
    NEWER than this receiver's appends that version (int) to it, one of this version
    with a modem id it does not know appends "modem id N" (the display then says
    "update the program" instead of "header not decoded")."""
    tries = [None]
    if quality is not None:
        weak = np.flatnonzero(quality < 0.4)
        weakest = weak[np.argsort(quality[weak])][: HEADER_PARITY // 2]
        tries = [weak, np.sort(weakest), None]
    for erasures in tries:
        h = _decode_with(coded, erasures, newer)
        if h is not None:
            return h
    return None


def _decode_with(coded: bytes, erasures, newer: list | None = None) -> Header | None:
    payload = fec.decode_short(coded, HEADER_PARITY, erasures)
    if payload is None:
        return None
    fields, crc = payload[: _FIELDS.size], payload[_FIELDS.size :]
    if _CRC.unpack(crc)[0] != _crc16(fields):
        return None
    (version, modem_id, fec_id, rs_parity, depth, n_blocks, first_block, image_id,
     mode, width, height, grid, lo, hi, total, flags, rnd) = _FIELDS.unpack(fields)
    if version > VERSION and newer is not None:
        newer.append(version)
    # A modem id this receiver does not know (a newer modem, an experimental one, or 255 =
    # reserved for an extension; PROTOCOL 16.2), in an otherwise sound header of its own
    # version: reported like a newer version ("update the program"), not as garbage.
    if (version == VERSION and modem_id >= len(MODEM_IDS) and newer is not None
            and fec_id < len(FEC_IDS) and depth and rs_parity <= 128 and mode <= 3):
        newer.append(f"modem id {modem_id}")
    if (version != VERSION or modem_id >= len(MODEM_IDS) or fec_id >= len(FEC_IDS)
            or depth == 0 or rs_parity > 128 or mode > 3      # 3 = file (since 2026-11-25)
            or layout_problem(mode, width, height)):
        return None
    if total and first_block + n_blocks > total:            # beyond its own end: garbage
        return None
    modem = MODEM_IDS[modem_id]
    if modem is None:                                       # a retired modem id
        return None
    if lo or hi:
        band = (lo * BAND_STEP_HZ, hi * BAND_STEP_HZ)
        if not supports_band(modem) or band_problem(band):
            return None
        modem = with_band(modem, band)
    layout = Layout(mode, width, height, max(1, grid >> 4), max(1, grid & 0xF))
    return Header(modem, FEC_IDS[fec_id], rs_parity, depth, n_blocks,
                  first_block, image_id, layout, total, bool(flags & 1), rnd)


def modulate(h: Header, fast=False) -> np.ndarray:
    return modulate_coded(encode(h), fast)


def n_samples(fast=False) -> int:
    if fast == AIR:
        m, n_bytes, _ = _air()
        return m.samples_for_bytes(n_bytes)
    return _modem(fast).samples_for_bytes(CODED_SIZE)


def demodulate(samples: np.ndarray, start: int, freq_offset_hz: float,
               fast=False, newer: list | None = None) -> tuple[Header | None, float]:
    """Decode the header that should start at `start`. Returns (header or None, timing offset)."""
    try:
        d = demodulate_coded(samples, start, freq_offset_hz, fast)
    except ValueError:
        return None, 0.0
    return decode(d.data, d.quality, newer), d.timing_offset
