"""Forward error correction (FEC): Reed-Solomon over bytes, plus interleaving.

Reed-Solomon RS(255, 255-p)
---------------------------
* A codeword is 255 bytes: 255-p bytes of data + p parity bytes.
* It corrects up to p/2 wrong BYTES anywhere in the codeword, no matter how
  many bits inside each byte are wrong. With 4-FSK one wrong symbol damages
  2 bits of the same byte, so a byte-oriented code is a natural fit.
* Default p = 32: RS(255,223), corrects 16 bytes = 6.3 % of the codeword, at a
  cost of 12.5 % extra airtime. (The same code as in CCSDS space links / CDs.)
* p = 0 means "no FEC": the codeword is just the packet itself.

The library (reedsolo) is used as-is: FEC is not where this project innovates.

Block interleaving
------------------
Without interleaving, a burst of errors (a fade, a squelch click) lands in ONE
codeword and can exceed its 16-byte budget. The interleaver takes D codewords
and sends them column by column:

    codewords (rows)          sent order
    A0 A1 A2 ... A254         A0 B0 C0 D0  A1 B1 C1 D1  A2 ...
    B0 B1 B2 ... B254
    C0 ...
    D0 ...

A burst of 40 consecutive bytes then hits each codeword only 10 times.
It costs no extra airtime, only delay (the receiver needs a whole block of D
codewords before it can decode any of them). On pure random noise it neither
helps nor hurts.
"""

import numpy as np
from reedsolo import ReedSolomonError, RSCodec

CODEWORD_SIZE = 255

_codecs: dict[int, RSCodec] = {}


def _rs(parity: int) -> RSCodec:
    # Building an RSCodec computes tables; cache one per parity size.
    if parity not in _codecs:
        _codecs[parity] = RSCodec(parity, nsize=CODEWORD_SIZE)
    return _codecs[parity]


def message_size(parity: int) -> int:
    """Data bytes per codeword (= packet size) for a given parity size."""
    return CODEWORD_SIZE - parity


def encode(message: bytes, parity: int) -> bytes:
    """message (255-parity bytes) -> codeword (255 bytes)."""
    if len(message) != message_size(parity):
        raise ValueError(f"message must be {message_size(parity)} bytes, got {len(message)}")
    if parity == 0:
        return bytes(message)
    return bytes(_rs(parity).encode(message))


def decode(codeword: bytes, parity: int) -> tuple[bytes | None, int]:
    """codeword -> (message, number of corrected bytes), or (None, -1) if uncorrectable."""
    if parity == 0:
        return bytes(codeword), 0
    try:
        message, _, errata = _rs(parity).decode(bytearray(codeword))
    except ReedSolomonError:
        return None, -1
    return bytes(message), len(errata)


def interleave(codewords: list[bytes]) -> bytes:
    """Send D equal-length codewords column by column."""
    matrix = np.frombuffer(b"".join(codewords), dtype=np.uint8).reshape(len(codewords), -1)
    return matrix.T.tobytes()  # transpose = read column by column


def deinterleave(data: bytes, depth: int) -> list[bytes]:
    """Inverse of interleave(): split a block back into `depth` codewords."""
    matrix = np.frombuffer(data, dtype=np.uint8).reshape(-1, depth)
    return [row.tobytes() for row in matrix.T]
