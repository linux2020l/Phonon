"""LDPC code with soft-decision decoding (after M7): an alternative to Reed-Solomon.

Why
---
Reed-Solomon works on bytes the demodulator has already decided ("hard
decisions"). The demodulator knows more than that: how SURE it is about every
bit. A log-likelihood ratio (LLR) per bit carries this: large positive = surely
0, large negative = surely 1, near 0 = no idea (e.g. inside a dropout). An LDPC
decoder uses these soft values and typically gains 2-3 dB over hard-decision RS
at the same code rate.

The code
--------
LDPC(2040, 1784): 2040 code bits = 255 bytes, 1784 message bits = 223 bytes,
rate 7/8 - exactly the sizes of RS(255,223), so packets and interleaving stay
the same. 256 parity checks; every code bit takes part in 3 checks (column
weight 3), every check covers ~24 bits.

The parity-check matrix H is built deterministically (specification, so ports
produce the same code):
  * variable (bit) v = 0..2039 in order gets 3 distinct checks;
  * each check is chosen among the checks with the lowest current degree, and
    for the 2nd and 3rd check of v, checks that already share a bit with v's
    chosen checks are avoided when possible (this prevents 4-cycles, which
    hurt the decoder);
  * ties are broken by fmix32((v << 16) | (c << 2) | e) (smallest wins),
    e = edge number 0..2 of v.
tests/test_ldpc.py locks the result with a checksum.

Encoding is systematic via Gaussian elimination of H (done once): the message
bits go into the non-pivot positions, the parity bits are computed from the
reduced matrix. If H is rank-deficient, the extra free positions are fixed to 0.

Decoding: normalized min-sum belief propagation (factor 0.75), up to 50
iterations, stopping as soon as all parity checks are satisfied. Min-sum is
scale-invariant, so the LLRs only need the right RELATIVE size; no noise
level estimate is needed.
"""

from functools import lru_cache

import numpy as np
from scipy import sparse

from .fountain import fmix32

N = 2040                 # code bits (255 bytes)
K = 1784                 # message bits (223 bytes)
M = N - K                # 256 parity checks
COL_WEIGHT = 3
NORMALIZATION = 0.75
MAX_ITERATIONS = 50

MESSAGE_BYTES = K // 8   # 223
CODEWORD_BYTES = N // 8  # 255


@lru_cache(maxsize=1)
def parity_check_edges() -> tuple[np.ndarray, np.ndarray]:
    """(check index, variable index) of every 1 in H, built as described above."""
    check_deg = np.zeros(M, dtype=int)
    check_vars: list[set[int]] = [set() for _ in range(M)]
    var_checks: list[list[int]] = []
    for v in range(N):
        chosen: list[int] = []
        for e in range(COL_WEIGHT):
            # checks that already share a bit with v's chosen checks -> 4-cycle
            near = set()
            for c in chosen:
                for u in check_vars[c]:
                    near.update(var_checks[u])
            candidates = [c for c in range(M) if c not in chosen and c not in near]
            if not candidates:
                candidates = [c for c in range(M) if c not in chosen]
            low = min(check_deg[c] for c in candidates)
            best = min((c for c in candidates if check_deg[c] == low),
                       key=lambda c: fmix32((v << 16) | (c << 2) | e))
            chosen.append(best)
            check_deg[best] += 1
        for c in chosen:
            check_vars[c].add(v)
        var_checks.append(chosen)
    chk = np.array([c for v in range(N) for c in var_checks[v]])
    var = np.repeat(np.arange(N), COL_WEIGHT)
    order = np.lexsort((var, chk))  # sort edges by check, then variable
    return chk[order], var[order]


@lru_cache(maxsize=1)
def _encoder():
    """Systematic encoder from H by Gaussian elimination over GF(2).

    Returns (info_positions, parity_positions, P) such that for a message u
    placed at info_positions (rest of the free positions = 0), the parity bits
    at parity_positions are (P @ x_free) mod 2.
    """
    chk, var = parity_check_edges()
    h = np.zeros((M, N), dtype=np.uint8)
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
        if row == M:
            break
    pivots = np.array(pivots)
    free = np.setdiff1d(np.arange(N), pivots)
    # Reduced rows: x[pivot_i] = sum_j h[i, free_j] * x[free_j]  (mod 2)
    p_matrix = h[: len(pivots)][:, free]
    return free[:K], free, pivots, p_matrix


def encode(message: bytes) -> bytes:
    """223 message bytes -> 255 codeword bytes."""
    info, free, pivots, p_matrix = _encoder()
    u = np.unpackbits(np.frombuffer(message, dtype=np.uint8))
    if len(u) != K:
        raise ValueError(f"LDPC message must be {MESSAGE_BYTES} bytes")
    x = np.zeros(N, dtype=np.uint8)
    x[info] = u
    x[pivots] = (p_matrix.astype(np.int64) @ x[free]) % 2
    return np.packbits(x).tobytes()


@lru_cache(maxsize=1)
def _decoder_tables():
    chk, var = parity_check_edges()
    starts = np.flatnonzero(np.r_[True, chk[1:] != chk[:-1]])   # first edge of every check
    # Sum of edge messages into each variable: sparse (N x E) matrix.
    to_var = sparse.csr_matrix((np.ones(len(var)), (var, np.arange(len(var)))), shape=(N, len(var)))
    return chk, var, starts, to_var


def decode(llr: np.ndarray) -> tuple[bytes | None, int]:
    """Soft decode. llr: N values per codeword (positive = bit 0), shape (N,) or
    (B, N) for several codewords at once. Returns (message bytes or None,
    iterations) for a single codeword, or a list of those for a batch."""
    single = llr.ndim == 1
    l_ch = np.atleast_2d(np.asarray(llr, dtype=float))
    chk, var, starts, to_var = _decoder_tables()
    info = _encoder()[0]
    b = l_ch.shape[0]
    r = np.zeros((b, len(chk)))            # check -> variable messages, per edge
    total = l_ch.copy()
    done = np.zeros(b, dtype=bool)
    iters = np.zeros(b, dtype=int)
    for it in range(1, MAX_ITERATIONS + 1):
        q = total[:, var] - r              # variable -> check (extrinsic)
        mag = np.abs(q)
        neg = (q < 0).astype(np.int64)
        # Per check: parity of negatives, smallest and second smallest |q|.
        sign_par = np.add.reduceat(neg, starts, axis=1) % 2
        min1 = np.minimum.reduceat(mag, starts, axis=1)
        min1_e = min1[:, chk]
        is_min = mag == min1_e
        n_min = np.add.reduceat(is_min.astype(np.int64), starts, axis=1)
        min2 = np.minimum.reduceat(np.where(is_min, np.inf, mag), starts, axis=1)
        min2 = np.where(n_min >= 2, min1, min2)              # tied minimum: min2 = min1
        other_min = np.where(is_min & (n_min[:, chk] == 1), min2[:, chk], min1_e)
        sign = 1 - 2 * ((sign_par[:, chk] + neg) % 2)        # product of the OTHER signs
        r_new = NORMALIZATION * sign * other_min
        r = np.where(done[:, None], r, r_new)
        total = l_ch + (to_var @ r.T).T
        hard = (total < 0).astype(np.int64)
        syndrome = np.add.reduceat(hard[:, var], starts, axis=1) % 2
        ok = ~syndrome.any(axis=1)
        newly = ok & ~done
        iters[newly] = it
        done |= ok
        if done.all():
            break
    out = []
    for i in range(b):
        if done[i]:
            bits = (total[i] < 0).astype(np.uint8)[info]
            out.append((np.packbits(bits).tobytes(), int(iters[i])))
        else:
            out.append((None, MAX_ITERATIONS))
    return out[0] if single else out
