"""E75: plain M-FSK through a room's echo, decoded by a sequence estimator (BCJR) instead of
symbol by symbol.

Live runs 36 / 38 / 39 (the phone in the far room): fsk64 had 27-38 % symbol errors and
decoded no block, though every symbol was clear on the waterfall; ~60 % of the errors were
the previous symbol's tone (its echo, ~8 dB under the own one). Leaving the previous TRUE
tone out (a genie) only reached 20-24 %. The eye judges a symbol with its neighbours: so can
the receiver. The echo of symbol n-1 is predictable given n-1: a trellis over the previous
symbol (M states) explains every row by (x[n-1], x[n]); the echo is then evidence for x[n-1]
instead of a rival of x[n] (E68's RAKE on plain M-FSK lost because the next symbol's own
tone sat in the bins it added: the trellis knows which tone is whose).

Model (noncoherent, a tone bin's power y given its expected signal power lam and noise N):
    ln f(y) = -(y + lam) / N + ln I0(2 sqrt(y lam) / N);  lam = A at x[n], A w1 at x[n-1],
    A (1 + w1) when x[n] = x[n-1]; w1 the echo profile from the block's Costas cells.
Forward-backward over the frame (Costas positions fixed to their tones), symbol APPs -> Gray
bit LLRs -> the core's ldpc12 decoder. Echo two or more symbols back: not modelled (v1).

    & $py lab/experiments/e75_fsk_mlse.py live      the live blocks: symbol errors + decoded (~20 s)
    & $py lab/experiments/e75_fsk_mlse.py sim       E74's measured rooms + white noise, thresholds (all cores)
"""
import sys
from pathlib import Path

import numpy as np
from scipy import special

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
import phonon_core as pc  # noqa: E402

SR = 48000
NBITS = 2040
M32 = 0xFFFFFFFF
COSTAS = ((3, 1, 4, 0, 6, 5, 2), (2, 5, 6, 0, 4, 1, 3), (6, 4, 0, 1, 3, 2, 5), (1, 4, 5, 0, 2, 6, 3))
HW = ROOT / "out" / "hwtest"

# (name, recording, TX file, the detector's block starts in the recording, s)
LIVE = [
    ("run36", HW / "run36/live_20261220_022148.wav", HW / "run36/zoom_fsk64c.wav", [17.26, 29.04, 40.82]),
    ("run38", HW / "run38/live_20261220_101542.wav", HW / "run38/tx_fsk64.wav", [3.60, 15.38, 27.16]),
    ("run39", HW / "run39/live_20261220_111637.wav", HW / "run39/tx_fsk64.wav", [3.81, 15.59, 27.34]),
    # run 40: the far bedroom, through three rooms (the phone's recording, renamed)
    ("run40", HW / "run40/bedroom.wav", HW / "run40/tx_fsk64.wav", [23.78, 35.56, 47.34]),
]


def permutation(n=NBITS):
    """PROTOCOL 19.2's bit interleaver (xorshift32 Fisher-Yates)."""
    perm, x = list(range(n)), (0xE60 * 2654435761 + n) % 2 ** 32
    for i in range(n - 1, 0, -1):
        x ^= (x << 13) & M32
        x ^= x >> 17
        x ^= (x << 5) & M32
        j = x % (i + 1)
        perm[i], perm[j] = perm[j], perm[i]
    return np.array(perm)


def layout(sf):
    """The long block: 4 x (7 Costas + a quarter of the data). -> (frame length, known tone
    per position or -1, data positions)."""
    m, n = 1 << sf, -(-NBITS // sf)
    known, pos, p = [], [], 0
    for a in range(4):
        known += [(2 * c + 1) * m // 14 for c in COSTAS[a]]
        q = n * (a + 1) // 4 - n * a // 4
        pos += list(range(len(known), len(known) + q))
        known += [-1] * q
    return len(known), np.array(known), np.array(pos)


class Frame:
    """Tone powers of a block's symbols in a recording: one FFT of a symbol (tones on its bins)."""

    def __init__(self, x, sf):
        self.x, self.sf, self.m = x, sf, 1 << sf
        self.ns = self.m * SR // 2000
        self.k0 = int(round(500 * self.ns / SR))          # tone 0 at 500 Hz
        self.n = np.arange(self.ns)

    def row(self, at, df):
        a = int(round(at))
        seg = self.x[a:a + self.ns] if a >= 0 else np.zeros(0)
        if len(seg) < self.ns:
            return np.zeros(self.m)
        if df:
            seg = seg * np.exp(-2j * np.pi * df * self.n / SR)
        return np.abs(np.fft.fft(seg))[self.k0:self.k0 + self.m] ** 2

    def sync(self, start):
        """Each Costas array's best (time, frequency) near the nominal place, then a line through
        the four: the core's anchors (mfsk.rs fit_anchors), without the core's coarse search."""
        nf, known, _ = layout(self.sf)
        anchors = []
        for a in range(4):
            p0 = a * (nf // 4)
            cells = [(p0 + k, known[p0 + k]) for k in range(7)]
            best = None
            for dt in np.arange(-self.ns / 2, self.ns / 2 + 1, self.ns / 32):
                for df in np.arange(-4, 4.01, 0.25):
                    v = 0.0
                    for p, t in cells:
                        r = self.row(start + p * self.ns + dt, df)
                        v += r[t] / (np.median(r) + 1e-30)
                    if best is None or v > best[0]:
                        best = (v, dt, df)
            anchors.append((p0, start + p0 * self.ns + best[1], best[2]))
        p = np.array([a[0] for a in anchors], float)
        t = np.array([a[1] for a in anchors])
        tb, ta = np.polyfit(p, t, 1)
        f = float(np.median([a[2] for a in anchors]))
        return ta, tb, f

    def powers(self, ta, tb, f, nrows):
        return np.array([self.row(ta + tb * p, f) for p in range(nrows)])


def lnf(y, lam, noise):
    """ln f(y | lam) - ln f(y | 0): the evidence of expected power lam in a bin of power y."""
    z = 2 * np.sqrt(np.maximum(y, 0) * lam) / noise
    return np.log(special.ive(0, z)) + z - lam / noise


def noise_rows(P):
    return np.median(P, 1) / np.log(2)


def echo_profile(P, known, d_max=3):
    noise = noise_rows(P)
    num = np.zeros(d_max + 1)
    for p in np.where(known >= 0)[0]:
        for d in range(d_max + 1):
            if p + d < len(P):
                num[d] += P[p + d, known[p]] - noise[p + d]
    return np.clip(num / num[0], 0, 1) if num[0] > 0 else np.eye(d_max + 1)[0]


def amplitude(P, known):
    noise = noise_rows(P)
    v = [P[p, known[p]] - noise[p] for p in np.where(known >= 0)[0]]
    return max(float(np.mean(v)), 1e-30)


def bits_from_logp(logp, sf):
    """Symbol log-probabilities (n x M) -> Gray bit LLRs (positive = 0), SF bits a symbol."""
    m = 1 << sf
    gray = np.arange(m) ^ (np.arange(m) >> 1)
    out = np.empty((len(logp), sf))
    for b in range(sf):
        one = ((gray >> (sf - 1 - b)) & 1).astype(bool)
        out[:, b] = special.logsumexp(logp[:, ~one], 1) - special.logsumexp(logp[:, one], 1)
    return out.reshape(-1)


def symbolwise(P, known, sf, ceil=100.0):
    """The present receiver's model, symbol by symbol: lam = A at x[n] only."""
    a = amplitude(P, known)
    noise = np.maximum(noise_rows(P), a / ceil)[:, None]
    return lnf(P, a, noise)


def bcjr(P, known, sf, ceil=100.0, w1=None):
    """Symbol log-APPs of the frame through a trellis over the previous symbol."""
    m = 1 << sf
    a = amplitude(P, known)
    w = echo_profile(P, known)[1] if w1 is None else w1
    noise = np.maximum(noise_rows(P), a / ceil)[:, None]
    n = len(known)
    f1 = lnf(P[:n], a, noise[:n])                 # x[n] here
    f2 = lnf(P[:n], a * w, noise[:n])             # x[n-1]'s echo here
    f3 = lnf(P[:n], a * (1 + w), noise[:n])       # both on the same tone
    allowed = np.zeros((n, m), bool)
    for p in range(n):
        if known[p] >= 0:
            allowed[p, known[p]] = True
        else:
            allowed[p] = True
    neg = -1e30
    # gamma[p][i, j] = f1[p, j] + f2[p, i] (i != j), f3[p, i] (i == j)
    alpha = np.full((n, m), neg)
    alpha[0] = np.where(allowed[0], f1[0], neg)
    eye = np.eye(m, dtype=bool)

    def gamma(p):
        g = f1[p][None, :] + f2[p][:, None]
        g[eye] = f3[p]
        g[:, ~allowed[p]] = neg
        return g

    for p in range(1, n):
        alpha[p] = special.logsumexp(alpha[p - 1][:, None] + gamma(p), 0)
        alpha[p] -= alpha[p].max()
    beta = np.zeros((n, m))
    for p in range(n - 2, -1, -1):
        beta[p] = special.logsumexp(gamma(p + 1) + beta[p + 1][None, :], 1)
        beta[p] -= beta[p].max()
    post = alpha + beta
    return post - special.logsumexp(post, 1, keepdims=True)


def bcjr_psp(P, known, sf, ceil=100.0, w_min=0.0, depth=3):
    """bcjr with the echo of 2 and 3 symbols back too: each state (x[n-1]) keeps its forward
    survivor's earlier symbols (per-survivor processing), whose echoes then join the row's
    expected powers (lam A w2 at x[n-2], A w3 at x[n-3]; bins that coincide add). The
    backward pass uses the same survivors. w below w_min counts as 0 (a clean path's profile
    is noise)."""
    m = 1 << sf
    a = amplitude(P, known)
    w = echo_profile(P, known, depth)
    w = np.where(w < w_min, 0.0, w)
    w[0] = 1.0
    noise = np.maximum(noise_rows(P), a / ceil)
    n = len(known)
    allowed = np.zeros((n, m), bool)
    for p in range(n):
        if known[p] >= 0:
            allowed[p, known[p]] = True
        else:
            allowed[p] = True
    neg = -1e30
    surv = np.full((n, m, depth), -1, int)     # surv[p, i] = (x[p-1], x[p-2], ...) of state x[p] = i's survivor
    ii, jj = np.meshgrid(np.arange(m), np.arange(m), indexing="ij")

    def gamma(p):
        """(i = x[p-1], j = x[p]) -> ln evidence of row p."""
        y, nz = P[p], noise[p]
        lam = {}                                # per (i, j) a few (bin, lam) terms: as arrays
        bins = [jj, ii]
        lams = [np.full((m, m), a), np.full((m, m), a * w[1])]
        for d in range(2, depth + 1):
            if w[d] > 0 and p - 1 >= 0:
                b = surv[p - 1, :, d - 2]       # x[p-d] of state i's survivor
                bins.append(np.broadcast_to(b[:, None], (m, m)))
                lams.append(np.where(b[:, None] >= 0, a * w[d], 0.0) * np.ones((1, m)))
        # merge coinciding bins: add each later term's lam into the first equal bin
        B = np.stack(bins)                      # (k, m, m)
        L = np.stack(lams).astype(float)
        for u in range(1, len(B)):
            for v in range(u):
                same = (B[u] == B[v]) & (L[u] > 0)
                L[v] = np.where(same, L[v] + L[u], L[v])
                L[u] = np.where(same, 0.0, L[u])
        Y = y[np.clip(B, 0, m - 1)]
        z = 2 * np.sqrt(np.maximum(Y, 0) * L) / nz
        g = np.where(L > 0, np.log(special.ive(0, z)) + z - L / nz, 0.0).sum(0)
        g[:, ~allowed[p]] = neg
        return g

    alpha = np.full((n, m), neg)
    alpha[0] = np.where(allowed[0], lnf(P[0], a, noise[0]), neg)
    gs = [None] * n
    for p in range(1, n):
        g = gamma(p)
        gs[p] = g
        t = alpha[p - 1][:, None] + g
        best = np.argmax(t, 0)                  # each state j's best predecessor
        surv[p, :, 0] = best
        surv[p, :, 1:] = surv[p - 1, best, :-1]
        alpha[p] = special.logsumexp(t, 0)
        alpha[p] -= alpha[p].max()
    beta = np.zeros((n, m))
    for p in range(n - 2, -1, -1):
        beta[p] = special.logsumexp(gs[p + 1] + beta[p + 1][None, :], 1)
        beta[p] -= beta[p].max()
    post = alpha + beta
    return post - special.logsumexp(post, 1, keepdims=True)


def decode(logp, pos, sf, perm):
    llr = bits_from_logp(logp[pos], sf)[:NBITS]
    cw = np.empty(NBITS)
    cw[perm] = np.clip(llr, -50, 50)
    out = pc.ldpc_decode(list(cw), "ldpc12")
    out = out[0] if isinstance(out, list) else out
    return out is not None


def true_symbols(tx, sf, k):
    """The transmitted frame of block k, from the TX file (its onset + k blocks)."""
    fr = Frame(tx, sf)
    nf, _, _ = layout(sf)
    on = int(np.argmax(np.abs(tx) > 0.05 * np.abs(tx).max()))
    a0 = max(range(on - fr.ns // 2, on + fr.ns // 2, fr.ns // 64), key=lambda s: fr.row(s, 0).max() / (fr.row(s, 0).sum() + 1e-30))
    return np.array([int(np.argmax(fr.row(a0 + (k * nf + p) * fr.ns, 0))) for p in range(nf)])


def live():
    import soundfile as sf_
    sf, perm = 6, permutation()
    nf, known, pos = layout(sf)
    print("fsk64 live blocks: symbol errors (data symbols) and decoded, per receiver")
    print(f"{'block':14} {'w1':>5}  {'symbolwise':>16}  {'BCJR':>16}  {'BCJR+PSP':>16}")
    tot = {"s": 0, "b": 0, "p": 0}
    for name, rec, txf, starts in LIVE:
        x, _ = sf_.read(rec)
        x = x[:, 0] if x.ndim > 1 else x
        tx, _ = sf_.read(txf)
        tx = tx[:, 0] if tx.ndim > 1 else tx
        fr = Frame(x, sf)
        for k, s0 in enumerate(starts):
            truth = true_symbols(tx, sf, k)
            ta, tb, f = fr.sync(s0 * SR)
            P = fr.powers(ta, tb, f, nf + 3)
            w = echo_profile(P, known)
            res = []
            for kind, fn in (("s", symbolwise), ("b", bcjr), ("p", bcjr_psp)):
                lp = fn(P, known, sf)[:nf]
                ser = np.mean(np.argmax(lp[pos], 1) != truth[pos])
                ok = decode(lp, pos, sf, perm)
                tot[kind] += ok
                res.append(f"{100 * ser:5.1f} % {'OK  ' if ok else 'fail'}")
            print(f"{name} block {k}  {w[1]:5.2f}  {res[0]:>16}  {res[1]:>16}  {res[2]:>16}   w2 {w[2]:.2f} w3 {w[3]:.2f} (sync {tb / fr.ns - 1:+.1e}, {f:+.2f} Hz)")
    print(f"decoded: symbolwise {tot['s']}, BCJR {tot['b']}, BCJR+PSP {tot['p']} of {sum(len(s) for *_, s in LIVE)}")


RECEIVERS = {
    "symbolwise": symbolwise,
    "BCJR": bcjr,
    "PSP": bcjr_psp,
    "PSP w>=0.1": lambda P, k, sf: bcjr_psp(P, k, sf, w_min=0.1),
}
if len(sys.argv) > 3 and sys.argv[3] == "depth":       # fsk16: a longer memory (E75)
    RECEIVERS = {
        "symbolwise": symbolwise,
        "PSP 3": bcjr_psp,
        "PSP 8": lambda P, k, sf: bcjr_psp(P, k, sf, depth=8),
        "PSP 16": lambda P, k, sf: bcjr_psp(P, k, sf, depth=16),
        "PSP 32": lambda P, k, sf: bcjr_psp(P, k, sf, depth=32),
    }
SIM_PLACES = ["white", "touching", "1 m", "room 2-3 m", "3 rooms"]
SIM_SNRS = list(range(-16, 32, 2))
SIM_BLOCKS = 12


def sim_block(args):
    """One block through E74's channel: (place, sf, snr, seed) -> (symbolwise ok, BCJR ok)."""
    import e74_room_hop as e74
    from scipy import signal as sps
    place, sf, snr, seed = args
    rng = np.random.default_rng(seed)
    m = 1 << sf
    nf, known, pos = layout(sf)
    msg = bytes(rng.integers(0, 256, 127, dtype=np.uint8))
    cw = np.unpackbits(np.frombuffer(pc.ldpc_encode(msg, "ldpc12"), np.uint8))[:NBITS]
    perm = permutation()
    air = np.concatenate([cw[perm], np.zeros(len(pos) * sf - NBITS, int)])
    data = e74.gray_symbols(air, sf)
    frame = known.copy()
    frame[pos] = data
    sym = np.concatenate([frame, [0, 0, 0]])
    x = e74.modulate(sym, m)
    x[-3 * 24 * m:] = 0                                  # silence after the block
    if place == "white":
        y = x.copy()
    else:
        y = sps.fftconvolve(x, e74.load_ir(place))[48:48 + len(x)]
    ps = np.mean(y[:nf * 24 * m] ** 2)
    y = y + rng.normal(0, np.sqrt(ps * 8 / 10 ** (snr / 10)), len(y))
    P = e74.powers(y, m, len(sym))
    out = []
    for fn in RECEIVERS.values():
        lp = fn(P, known, sf)[:nf]
        llr = bits_from_logp(lp[pos], sf)[:NBITS]
        c = np.empty(NBITS)
        c[perm] = np.clip(llr, -50, 50)
        r = pc.ldpc_decode(list(c), "ldpc12")
        r = r[0] if isinstance(r, list) else r
        out.append(r is not None and bytes(r) == msg)
    return out


def sim():
    """Thresholds (the lowest SNR from which all blocks decode) of fsk64 / fsk256, symbol by
    symbol vs BCJR, on E74's rooms (its Python channel: ~4 dB pessimistic in absolute terms,
    the comparison holds) and white noise; the higher SNRs too (no strong-signal failure)."""
    from multiprocessing import Pool
    sys.path.insert(0, str(Path(__file__).parent))
    sfs = [int(v) for v in (sys.argv[2].split(",") if len(sys.argv) > 2 else ["6", "8"])]
    jobs = [(pl, sf, snr, 1000 * i + snr + 100) for pl in SIM_PLACES for sf in sfs for snr in SIM_SNRS
            for i in range(SIM_BLOCKS)]
    with Pool() as pool:
        res = []
        for i, r in enumerate(pool.imap(sim_block, jobs, chunksize=4)):
            res.append(r)
            if (i + 1) % 200 == 0:
                print(f"  {i + 1} / {len(jobs)} blocks", file=sys.stderr, flush=True)
    tab = {}
    for (pl, sf, snr, _), r in zip(jobs, res):
        t = tab.setdefault((pl, sf), {}).setdefault(snr, [0] * len(RECEIVERS))
        for i, v in enumerate(r):
            t[i] += v

    def thr(d, i):
        ok = [s for s in SIM_SNRS if all(d[t][i] == SIM_BLOCKS for t in SIM_SNRS if t >= s)]
        return f"{min(ok):+d}" if ok else "-"

    print(f"threshold dB (3 kHz average; all {SIM_BLOCKS} decode from it up)")
    print(f"{'modem':8} {'receiver':12} " + " ".join(f"{p:>11}" for p in SIM_PLACES))
    for sf in sfs:
        for i, rname in enumerate(RECEIVERS):
            print(f"fsk{1 << sf:<5} {rname:12} " + " ".join(f"{thr(tab[(p, sf)], i):>11}" for p in SIM_PLACES))
    print("\ndecoded per SNR (" + " | ".join(RECEIVERS) + "):")
    for (pl, sf), d in tab.items():
        print(f"  {pl:11} fsk{1 << sf:<4} " + " ".join("|".join(f"{v:d}" for v in d[s]) for s in SIM_SNRS))
    print("  SNR " + " ".join(f"{s:+d}" for s in SIM_SNRS))


if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).parent))
    {"live": live, "sim": sim}[sys.argv[1] if len(sys.argv) > 1 else "live"]()
