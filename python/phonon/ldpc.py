"""LDPC codes with soft-decision decoding (after M7): an alternative to Reed-Solomon.

Why
---
Reed-Solomon works on bytes the demodulator has already decided ("hard
decisions"). The demodulator knows more than that: how SURE it is about every
bit. A log-likelihood ratio (LLR) per bit carries this: large positive = surely
0, large negative = surely 1, near 0 = no idea (e.g. inside a dropout). An LDPC
decoder uses these soft values and typically gains 2-3 dB over hard-decision RS
at the same code rate.

The codes
---------
All codewords are N = 2040 bits = 255 bytes, so blocks, interleaving and the
segment layout are the same for every FEC. The code rate is set by the number
of message bits K (CODES, by FEC name):

    "ldpc"    LDPC(2040, 1784)  rate 7/8  223-byte packets (= RS(255,223) sizes)
    "ldpc23"  LDPC(2040, 1360)  rate 2/3  170-byte packets
    "ldpc12"  LDPC(2040, 1016)  rate 1/2  127-byte packets

Rate 7/8 corrects only a few % of wrong bits. On channels with deep notches
(echoes: some carriers are almost gone) or at low SNR the lower rates win by
several dB (comparison with codec2's rate-1/2 DATAC modes, DESIGN.md M-H).

M = N - K parity checks; every code bit takes part in 3 checks (column weight
3), every check covers about 3N/M bits. The parity-check matrix H is built
deterministically for every K (specification, so ports produce the same code;
PROTOCOL.md 7.2 has the exact steps):
  * variable (bit) v = 0..N-1 in order gets 3 distinct checks, edge e = 0, 1, 2;
  * for the 2nd and 3rd check of v, checks that already share a bit with v's
    chosen checks are removed first, unless none would remain (this prevents
    4-cycles, which hurt the decoder); THEN the lowest current degree among the
    rest (this order matters: the other one gives another rate-7/8 code);
  * ties are broken by fmix32((v << 16) | (c << 2) | e) (smallest wins).
tests/test_ldpc.py locks the result with a checksum per code, tests/test_spec.py
rebuilds it independently.

Encoding is systematic: a column is a pivot if it is not a sum of the columns
before it (whatever the elimination order: these are the pivots of the reduced row
echelon form); all three H have full rank. The message bits go into the non-pivot
positions in ascending order, the parity bits follow from H x = 0 (computed here
once per code by Gauss-Jordan elimination).

Decoding: normalized min-sum belief propagation (factor 0.75), up to 50
iterations, stopping as soon as all parity checks are satisfied. Min-sum is
scale-invariant, so the LLRs only need the right RELATIVE size; no noise
level estimate is needed.
"""

from functools import lru_cache

import numpy as np
from scipy import sparse

from . import native
from .fountain import fmix32

N = 2040                 # code bits (255 bytes), the same for every code
COL_WEIGHT = 3
NORMALIZATION = 0.75
MAX_ITERATIONS = 50
CODEWORD_BYTES = N // 8  # 255

# Message bits per FEC name (the FEC names are on air, see header.FEC_IDS).
CODES = {"ldpc": 1784, "ldpc23": 1360, "ldpc12": 1016}

# The original rate-7/8 code: module-level names kept for it.
K = CODES["ldpc"]        # 1784 message bits (223 bytes)
M = N - K                # 256 parity checks
MESSAGE_BYTES = K // 8   # 223


def message_bytes(k: int = K) -> int:
    return k // 8


def rate_name(k: int = K) -> str:
    return f"LDPC({N},{k})"


def _fmix32_np(h: np.ndarray) -> np.ndarray:
    """fountain.fmix32 on an array (inputs < 2^32; uint64 keeps the products exact)."""
    h = h.astype(np.uint64)
    h ^= h >> np.uint64(16)
    h = (h * np.uint64(0x85EBCA6B)) & np.uint64(0xFFFFFFFF)
    h ^= h >> np.uint64(13)
    h = (h * np.uint64(0xC2B2AE35)) & np.uint64(0xFFFFFFFF)
    h ^= h >> np.uint64(16)
    return h


@lru_cache(maxsize=None)
def parity_check_edges(k: int = K) -> tuple[np.ndarray, np.ndarray]:
    """(check index, variable index) of every 1 in H, built as described above.

    The same steps as the plain loop over the checks (PROTOCOL 7.2; test_spec rebuilds
    it that way), with the checks of one step as numpy arrays: the phone spent seconds
    here at its first reception (2026-11-27: 2.5 s on the PC per code). Ties: argmin
    takes the first of equal keys, as min() over ascending c does."""
    m = N - k
    check_deg = np.zeros(m, dtype=np.int64)
    check_vars: list[set[int]] = [set() for _ in range(m)]
    var_checks: list[list[int]] = []
    all_c = np.arange(m, dtype=np.uint64)
    for v in range(N):
        chosen: list[int] = []
        for e in range(COL_WEIGHT):
            # checks that already share a bit with v's chosen checks -> 4-cycle
            allowed = np.ones(m, dtype=bool)
            allowed[chosen] = False
            free = allowed.copy()
            for c in chosen:
                for u in check_vars[c]:
                    allowed[var_checks[u]] = False
            cand = np.flatnonzero(allowed)
            if not len(cand):
                cand = np.flatnonzero(free)
            low = check_deg[cand].min()
            ties = cand[check_deg[cand] == low]
            keys = _fmix32_np((np.uint64(v) << np.uint64(16)) | (all_c[ties] << np.uint64(2))
                              | np.uint64(e))
            best = int(ties[np.argmin(keys)])
            chosen.append(best)
            check_deg[best] += 1
        for c in chosen:
            check_vars[c].add(v)
        var_checks.append(chosen)
    chk = np.array([c for v in range(N) for c in var_checks[v]])
    var = np.repeat(np.arange(N), COL_WEIGHT)
    order = np.lexsort((var, chk))  # sort edges by check, then variable
    return chk[order], var[order]


@lru_cache(maxsize=None)
def _encoder(k: int = K):
    """Systematic encoder from H by Gaussian elimination over GF(2).

    Returns (info_positions, free_positions, pivots, P) such that for a message
    u placed at info_positions (rest of the free positions = 0), the parity
    bits at the pivot positions are (P @ x_free) mod 2.
    """
    m = N - k
    chk, var = parity_check_edges(k)
    h = np.zeros((m, N), dtype=np.uint8)
    h[chk, var] = 1
    pivots = []
    row = 0
    for col in range(N):
        rows = np.flatnonzero(h[row:, col]) + row
        if len(rows) == 0:
            continue
        p = rows[0]
        h[[row, p]] = h[[p, row]]
        others = np.flatnonzero(h[:, col])
        others = others[others != row]
        h[others] ^= h[row]
        pivots.append(col)
        row += 1
        if row == m:
            break
    pivots = np.array(pivots)
    free = np.setdiff1d(np.arange(N), pivots)
    # Reduced rows: x[pivot_i] = sum_j h[i, free_j] * x[free_j]  (mod 2)
    p_matrix = h[: len(pivots)][:, free]
    return free[:k], free, pivots, p_matrix


def info_positions(k: int = K) -> np.ndarray:
    """Where the message bits sit in a codeword."""
    return _encoder(k)[0]


def encode(message: bytes, k: int = K) -> bytes:
    """k/8 message bytes -> 255 codeword bytes."""
    info, free, pivots, p_matrix = _encoder(k)
    u = np.unpackbits(np.frombuffer(message, dtype=np.uint8))
    if len(u) != k:
        raise ValueError(f"LDPC({N},{k}) message must be {k // 8} bytes")
    x = np.zeros(N, dtype=np.uint8)
    x[info] = u
    x[pivots] = (p_matrix.astype(np.int64) @ x[free]) % 2
    return np.packbits(x).tobytes()


@lru_cache(maxsize=None)
def _decoder_tables(k: int = K):
    chk, var = parity_check_edges(k)
    starts = np.flatnonzero(np.r_[True, chk[1:] != chk[:-1]])   # first edge of every check
    # Sum of edge messages into each variable: sparse (N x E) matrix.
    to_var = sparse.csr_matrix((np.ones(len(var)), (var, np.arange(len(var)))), shape=(N, len(var)))
    return chk, var, starts, to_var


def decode(llr: np.ndarray, k: int = K) -> tuple[bytes | None, int]:
    """Soft decode. llr: N values per codeword (positive = bit 0), shape (N,) or
    (B, N) for several codewords at once. Returns (message bytes or None,
    iterations) for a single codeword, or a list of those for a batch.

    Runs in the native core (phonon.native, Rust: ~10-50x faster on failing codewords)
    when its library is there, else in numpy below. Since 2026-12-02 the core decodes
    LAYERED (DECISIONS D1): the same or more codewords decoded, in fewer iterations,
    so the results and iteration counts are no longer identical to numpy's."""
    llr = np.asarray(llr, dtype=float)
    if native.available():
        out = native.ldpc_decode(np.atleast_2d(llr), k)
        return out[0] if llr.ndim == 1 else out
    return decode_python(llr, k)


def decode_python(llr: np.ndarray, k: int = K) -> tuple[bytes | None, int]:
    """The reference decoder (numpy): what decode() does without the native core."""
    single = llr.ndim == 1
    l_ch = np.atleast_2d(np.asarray(llr, dtype=float))
    chk, var, starts, to_var = _decoder_tables(k)
    info = _encoder(k)[0]
    b = l_ch.shape[0]
    total = l_ch.copy()
    done = np.zeros(b, dtype=bool)
    iters = np.zeros(b, dtype=int)
    # Only the codewords not decoded yet are iterated (`act`): one bad codeword used to
    # keep a whole batch of 24-48 iterating up to MAX_ITERATIONS times (2026-11-26:
    # 66 of 70 s of a 1024QAM 4K reception). Each codeword's iterations are independent
    # of the others', so the results are the same.
    # A codeword whose hard decisions already satisfy every check needs no iteration
    # (most of them on a good channel): iterations = 0. Parities as XOR of uint8.
    hard0 = (l_ch < 0).view(np.uint8)
    clean = ~np.bitwise_xor.reduceat(hard0[:, var], starts, axis=1).any(axis=1)
    done[clean] = True
    act = np.flatnonzero(~clean)
    # The working arrays hold only the active codewords and shrink as codewords finish
    # (picking and writing back rows of the full arrays every iteration cost ~30 %;
    # 2026-11-27, same results bit for bit).
    lw = l_ch[act]                          # channel LLRs
    tw = lw.copy()                          # current total per variable
    rw = np.zeros((len(act), len(chk)))     # check -> variable messages, per edge
    for it in range(1, MAX_ITERATIONS + 1):
        if not len(act):
            break
        q = tw[:, var] - rw                 # variable -> check (extrinsic)
        mag = np.abs(q)
        neg = (q < 0).view(np.uint8)
        # Per check: parity of negatives, smallest and second smallest |q|.
        sign_par = np.bitwise_xor.reduceat(neg, starts, axis=1)
        min1 = np.minimum.reduceat(mag, starts, axis=1)
        min1_e = min1[:, chk]
        is_min = mag == min1_e
        n_min = np.add.reduceat(is_min.view(np.uint8), starts, axis=1)   # check degree < 256
        min2 = np.minimum.reduceat(np.where(is_min, np.inf, mag), starts, axis=1)
        min2 = np.where(n_min >= 2, min1, min2)              # tied minimum: min2 = min1
        other_min = np.where(is_min & (n_min[:, chk] == 1), min2[:, chk], min1_e)
        sign = np.where(sign_par[:, chk] ^ neg, -1.0, 1.0)   # product of the OTHER signs
        rw = NORMALIZATION * sign * other_min
        tw = lw + (to_var @ rw.T).T
        hard = (tw < 0).view(np.uint8)
        ok = ~np.bitwise_xor.reduceat(hard[:, var], starts, axis=1).any(axis=1)
        if ok.any():
            iters[act[ok]] = it
            done[act[ok]] = True
            total[act[ok]] = tw[ok]
            keep = ~ok
            act, lw, tw, rw = act[keep], lw[keep], tw[keep], rw[keep]
    out = []
    for i in range(b):
        if done[i]:
            bits = (total[i] < 0).astype(np.uint8)[info]
            out.append((np.packbits(bits).tobytes(), int(iters[i])))
        else:
            out.append((None, MAX_ITERATIONS))
    return out[0] if single else out
