"""Fountain code: a systematic random linear code over GF(2).

Problem: the link is one-way. Some packets are always lost (fades, noise), and
the receiver cannot ask for them again.

Idea: cut the image into K equal source symbols s_0 .. s_{K-1}. The transmitter
can then produce as many encoded symbols as it likes, each with an ID (esi):

    esi <  K : the source symbol itself (systematic part: no decoding needed
               when nothing is lost)
    esi >= K : a repair symbol = XOR of a pseudo-random subset of source symbols

Every encoded symbol is one linear equation over GF(2) (bits, XOR = addition):

    c_0*s_0 xor c_1*s_1 xor ... xor c_{K-1}*s_{K-1} = received data

Any K linearly independent equations determine all K unknowns, so the receiver
can use ANY K (or a few more) received symbols, no matter which ones were
lost. It solves the system with Gaussian elimination.

With random coefficients (each 0 or 1 with probability 1/2) a set of K + m
received symbols fails to determine everything with probability < 2^-m.
For example, 10 symbols more than K -> failure < 0.1 %.

Why not LT codes: they are fast for huge K, but need 30-50 % extra symbols
for small K. Our images have tens to hundreds of symbols. Cost of this code:
O(K^3) bit operations to decode, which is instant for K up to ~1000.

The subset for each repair symbol comes from a hash function defined here
exactly (not numpy's random), so a C / Rust / Kotlin port produces identical
symbols. tests/test_fountain.py holds a test vector for this.

Pitfall (found the hard way): the generator must NOT be linear over GF(2).
A first version used xorshift32, which is only XORs and shifts, i.e. a linear
map over GF(2). Coefficient vectors of nearby esi values were then linear
combinations of a handful of basis vectors, the system never reached rank K,
and decoding failed whatever the number of symbols received. The MurmurHash3
finalizer below uses integer multiplication, which is non-linear over GF(2).
"""

import numpy as np

_MASK32 = 0xFFFFFFFF


def fmix32(h: int) -> int:
    """MurmurHash3 32-bit finalizer: a fast, well-mixing, non-linear bijection."""
    h ^= h >> 16
    h = (h * 0x85EBCA6B) & _MASK32
    h ^= h >> 13
    h = (h * 0xC2B2AE35) & _MASK32
    h ^= h >> 16
    return h


def coefficients(image_id: int, esi: int, k: int) -> np.ndarray:
    """Which source symbols are XORed into encoded symbol `esi` (bool array of length k).

    Specification (keep in sync with ports; all arithmetic mod 2^32):
      * esi < k: only source symbol esi.
      * esi >= k: key = (image_id << 16) | esi.
        For each 32-bit word w = 0, 1, ...:
            word = fmix32(key + (w + 1) * 0x9E3779B9)
        bit j of `word` (LSB first) is the coefficient of source symbol 32*w + j.
        If all k coefficients are 0, coefficient (esi mod k) is set to 1.
    """
    c = np.zeros(k, dtype=bool)
    if esi < k:
        c[esi] = True
        return c

    key = ((image_id & 0xFFFF) << 16) | (esi & 0xFFFF)
    for w in range(-(-k // 32)):
        word = fmix32((key + (w + 1) * 0x9E3779B9) & _MASK32)
        for j in range(min(32, k - 32 * w)):
            c[32 * w + j] = (word >> j) & 1
    if not c.any():
        c[esi % k] = True
    return c


def split_source(payload: bytes, symbol_size: int) -> np.ndarray:
    """Cut payload into K source symbols (zero-padded): array of shape (K, symbol_size)."""
    k = max(1, -(-len(payload) // symbol_size))
    padded = payload.ljust(k * symbol_size, b"\x00")
    return np.frombuffer(padded, dtype=np.uint8).reshape(k, symbol_size)


def encode_symbol(source: np.ndarray, image_id: int, esi: int) -> bytes:
    """Encoded symbol number esi: XOR of the selected source symbols."""
    c = coefficients(image_id, esi, len(source))
    return np.bitwise_xor.reduce(source[c], axis=0).tobytes()


class Decoder:
    """Collects encoded symbols and solves for the source symbols."""

    def __init__(self, k: int, symbol_size: int, image_id: int):
        self.k, self.symbol_size, self.image_id = k, symbol_size, image_id
        self.symbols: dict[int, bytes] = {}  # esi -> data (duplicates ignored)

    def add(self, esi: int, data: bytes) -> None:
        self.symbols.setdefault(esi, data)

    def solve(self) -> tuple[np.ndarray, np.ndarray]:
        """Gaussian elimination over GF(2).

        Returns (source, known):
          source - (K, symbol_size) array; rows that could not be determined are 0
          known  - bool array of length K: which source symbols were recovered
        All K known = complete image. Fewer = partial (useful for tiles, M7).
        """
        k = self.k
        esis = sorted(self.symbols)
        # Augmented system [A | B]: A = coefficients (n x K), B = data (n x T).
        a = np.array([coefficients(self.image_id, e, k) for e in esis], dtype=bool).reshape(-1, k)
        b = np.array([np.frombuffer(self.symbols[e], np.uint8) for e in esis],
                     dtype=np.uint8).reshape(-1, self.symbol_size)

        # Reduce to reduced row echelon form. In GF(2), "subtract a row" = XOR it.
        pivot_row_of = {}
        row = 0
        for col in range(k):
            candidates = np.flatnonzero(a[row:, col]) + row if row < len(a) else []
            if len(candidates) == 0:
                continue                      # this unknown cannot be pinned down (yet)
            p = candidates[0]
            a[[row, p]], b[[row, p]] = a[[p, row]], b[[p, row]]  # swap pivot into place
            others = np.flatnonzero(a[:, col])
            others = others[others != row]
            a[others] ^= a[row]               # eliminate this column everywhere else
            b[others] ^= b[row]
            pivot_row_of[col] = row
            row += 1

        source = np.zeros((k, self.symbol_size), dtype=np.uint8)
        known = np.zeros(k, dtype=bool)
        for col, r in pivot_row_of.items():
            # Determined only if the pivot row has no other unknowns left in it.
            if a[r].sum() == 1:
                source[col] = b[r]
                known[col] = True
        return source, known
