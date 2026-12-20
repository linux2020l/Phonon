"""E75 next step: turbo equalization for plain M-FSK in a room's echo.

The sequence estimator (e75_fsk_mlse.bcjr_psp) and the LDPC decoder exchange soft
information: the BCJR's extrinsic bit LLRs go to the LDPC; after a few iterations the LDPC's
extrinsic LLRs come back as a priori symbol probabilities into the BCJR, which then knows
better whose echo lies in each row, and so on (Douillard et al. 1995, "Iterative correction
of intersymbol interference: turbo-equalization"; Koetter, Singer, Tuechler 2004).

The core's ldpc_decode gives only the final message, so the LDPC here is a sum-product
decoder in numpy on the core's H (ldpc_edges('ldpc12')); `check` compares it with the core.

    & $py lab/experiments/e75_turbo.py check        the numpy LDPC vs the core on live blocks
    & $py lab/experiments/e75_turbo.py live         turbo on the live fsk64 blocks (runs 36-40)
    & $py lab/experiments/e75_turbo.py sim [sf]     E74's rooms + white noise: BCJR + PSP once vs
                                                    turbo (only where once fails), all cores
    ... live core / sim [sf] core                   the same with the core's math: max-log BCJR,
                                                    layered min-sum (DESIGN E75 8)
    $env:E75_ONCE_SCALE = 0.3                       sim's first-pass LLRs times this before the
                                                    core's clip to +-50
Parameters fixed from run 40 (TEMP, ITERS, CLIP, ROUNDS below); sim checks them elsewhere.
"""
import os
import sys
from pathlib import Path

import numpy as np
from scipy import special

sys.path.insert(0, str(Path(__file__).resolve().parent))
import e75_fsk_mlse as e  # noqa: E402

pc = e.pc
NB = e.NBITS
TEMP, ITERS, CLIP, ROUNDS = 0.04, 15, 3.0, 10
# The calibration the channel evidence needs depends on the channel (the scale that best
# explains the true bits: 0.02-0.07 on live runs 36-40, 0.1-0.3 in E74's simulated rooms):
# turbo tries these in turn, each up to ROUNDS rounds.
TEMPS = (0.3, 0.1, 0.04)


class Ldpc:
    """Sum-product on H's edges (check, variable), log domain with phi(x) = -ln tanh(x / 2).
    ldpc12 (PROTOCOL 7.2, 5G NR BG2, Z 104, K 1016): H has 22 Z columns; the sent 2040 bits
    are the columns from 2 Z on, the fillers K .. 10 Z - 1 skipped (known 0); the first 2 Z
    and the parity past the last sent bit are punctured (LLR 0)."""

    def __init__(self, z=104, k=1016, kb=10):
        c, v = (np.array(a) for a in pc.ldpc_edges("ldpc12"))
        order = np.argsort(c, kind="stable")
        self.c, self.v = c[order], v[order]
        self.n = int(self.v.max()) + 1
        self.starts = np.r_[0, np.flatnonzero(np.diff(self.c)) + 1]
        self.sent = np.array([col for col in range(2 * z, self.n) if not k <= col < kb * z][:NB])
        self.filler = np.arange(k, kb * z)

    @staticmethod
    def phi(x):
        x = np.clip(x, 1e-9, 40)
        return -np.log(np.tanh(x / 2))

    def run(self, ch_sent, iters):
        """ch_sent: channel LLRs (positive = 0) of the 2040 sent bits -> (ok, their posterior
        LLRs)."""
        ch = np.zeros(self.n)
        ch[self.sent] = ch_sent
        ch[self.filler] = 30.0
        NB_ = self.n
        r = np.zeros(len(self.c))
        for _ in range(iters):
            tot = ch + np.bincount(self.v, r, NB_)
            q = tot[self.v] - r
            mag = self.phi(np.abs(q))
            neg = (q < 0).astype(int)
            smag = np.add.reduceat(mag, self.starts)[self.c]
            sneg = np.add.reduceat(neg, self.starts)[self.c]
            r = (1 - 2 * ((sneg - neg) & 1)) * self.phi(smag - mag)
            post = ch + np.bincount(self.v, r, NB_)
            hard = (post < 0).astype(int)
            if not np.any(np.add.reduceat(hard[self.v], self.starts) & 1):
                return True, post[self.sent]
        return False, (ch + np.bincount(self.v, r, NB_))[self.sent]

    def run_minsum(self, ch_sent, iters, factor=0.75, z=104):
        """The core's decoder (ldpc.rs): LAYERED normalized min-sum, ldpc12's factor 0.75.
        A layer = one block row of Z checks: a QC code's block row touches each bit at most
        once, so its Z checks update together. -> (ok, posterior LLRs of the sent bits)."""
        if not hasattr(self, "layers"):
            self.layers = []
            for rb in range(int(self.c.max()) // z + 1):
                idx = np.flatnonzero(self.c // z == rb)
                cc = self.c[idx]
                st = np.r_[0, np.flatnonzero(np.diff(cc)) + 1]
                self.layers.append((idx, self.v[idx], st, np.repeat(np.arange(len(st)), np.diff(np.r_[st, len(idx)]))))
        tot = np.zeros(self.n)
        tot[self.sent] = ch_sent
        tot[self.filler] = 1000.0
        r = np.zeros(len(self.c))
        for _ in range(iters):
            for idx, v, st, grp in self.layers:
                q = tot[v] - r[idx]
                mag = np.abs(q)
                m1 = np.minimum.reduceat(mag, st)
                eq = mag == m1[grp]
                m2 = np.minimum.reduceat(np.where(eq, np.inf, mag), st)
                ties = np.add.reduceat(eq.astype(int), st)
                m2 = np.where(ties > 1, m1, m2)
                par = np.add.reduceat((q < 0).astype(int), st)
                other = np.where(eq, m2[grp], m1[grp])
                sign = 1 - 2 * ((par[grp] - (q < 0)) & 1)
                rn = factor * sign * other
                r[idx] = rn
                tot[v] = q + rn
            hard = (tot < 0).astype(int)
            if not np.any(np.add.reduceat(hard[self.v], self.starts) & 1):
                return True, tot[self.sent]
        return False, tot[self.sent]


# The variant measured (CORE = the core's math: max-log BCJR, layered min-sum; else E75 7's
# exact log-sum BCJR and sum-product LDPC). "core" on the command line; an environment
# variable so that sim's worker processes (spawned, they re-import this file) see it too.
if "core" in sys.argv:
    os.environ["E75_CORE"] = "1"
    sys.argv.remove("core")
CORE = os.environ.get("E75_CORE") == "1"
# sim's first pass: its LLRs times this before the core's clip to +-50 (E75 8: the model's
# LLRs reach +-500, 70-80 % of them beyond the clip, which then erases their reliability)
ONCE_SCALE = float(os.environ.get("E75_ONCE_SCALE", "1"))


def once_logp(P, known, sf):
    """The first pass, no prior: the core's max-log or E75's exact BCJR + PSP."""
    if CORE:
        return bcjr_psp_prior(P, known, sf, np.zeros((1, 1 << sf)), temp=1.0)
    return e.bcjr_psp(P, known, sf)


def bcjr_psp_prior(P, known, sf, prior, temp=TEMP, ceil=100.0, depth=3, maxlog=None):
    """e75_fsk_mlse.bcjr_psp with a priori symbol log-probabilities (frame x M) added to every
    state's evidence (the survivors follow them too). The channel evidence is multiplied by
    temp: the model's LLRs are ~15x overconfident on live audio (wrong bits at |LLR| ~30;
    the scale that best explains the true bits is 0.05-0.07 on runs 36-40), harmless for the
    core's min-sum (scale-free) but not for a sum-product LDPC or a prior exchange."""
    if maxlog is None:
        maxlog = CORE
    red = (lambda t, ax: t.max(ax)) if maxlog else special.logsumexp
    m = 1 << sf
    a = e.amplitude(P, known)
    w = e.echo_profile(P, known, depth)
    w[0] = 1.0
    noise = np.maximum(e.noise_rows(P), a / ceil)
    n = len(known)
    allowed = np.ones((n, m), bool)
    for p in range(n):
        if known[p] >= 0:
            allowed[p] = False
            allowed[p, known[p]] = True
    neg = -1e30
    pri = np.zeros((n, m))
    pri[:len(prior)] = prior
    surv = np.full((n, m, depth), -1, int)
    ii, jj = np.meshgrid(np.arange(m), np.arange(m), indexing="ij")

    def gamma(p):
        y, nz = P[p], noise[p]
        bins = [jj, ii]
        lams = [np.full((m, m), a), np.full((m, m), a * w[1])]
        for d in range(2, depth + 1):
            if w[d] > 0:
                b = surv[p - 1, :, d - 2]
                bins.append(np.broadcast_to(b[:, None], (m, m)))
                lams.append(np.where(b[:, None] >= 0, a * w[d], 0.0) * np.ones((1, m)))
        B = np.stack(bins)
        L = np.stack(lams).astype(float)
        for u in range(1, len(B)):
            for v in range(u):
                same = (B[u] == B[v]) & (L[u] > 0)
                L[v] = np.where(same, L[v] + L[u], L[v])
                L[u] = np.where(same, 0.0, L[u])
        Y = y[np.clip(B, 0, m - 1)]
        z = 2 * np.sqrt(np.maximum(Y, 0) * L) / nz
        g = temp * np.where(L > 0, np.log(special.ive(0, z)) + z - L / nz, 0.0).sum(0)
        g = g + pri[p][None, :]
        g[:, ~allowed[p]] = neg
        return g

    alpha = np.full((n, m), neg)
    alpha[0] = np.where(allowed[0], temp * e.lnf(P[0], a, noise[0]) + pri[0], neg)
    gs = [None] * n
    for p in range(1, n):
        g = gamma(p)
        gs[p] = g
        t = alpha[p - 1][:, None] + g
        best = np.argmax(t, 0)
        surv[p, :, 0] = best
        surv[p, :, 1:] = surv[p - 1, best, :-1]
        alpha[p] = red(t, 0)
        alpha[p] -= alpha[p].max()
    beta = np.zeros((n, m))
    for p in range(n - 2, -1, -1):
        beta[p] = red(gs[p + 1] + beta[p + 1][None, :], 1)
        beta[p] -= beta[p].max()
    post = alpha + beta
    return post - special.logsumexp(post, 1, keepdims=True)


def symbol_prior(bit_llr, sf):
    """Bit LLRs (positive = 0, Gray labels, SF a symbol) -> symbol log-priors (n x M)."""
    m = 1 << sf
    gray = np.arange(m) ^ (np.arange(m) >> 1)
    L = bit_llr.reshape(-1, sf)
    out = np.zeros((len(L), m))
    for b in range(sf):
        bit = (gray >> (sf - 1 - b)) & 1
        out += np.where(bit[None, :] == 0, L[:, b:b + 1] / 2, -L[:, b:b + 1] / 2)
    return out - special.logsumexp(out, 1, keepdims=True)


def turbo(P, known, pos, sf, perm, ldpc, rounds=ROUNDS, iters=ITERS, clip=CLIP, trace=None, temp=TEMP):
    """-> (decoded, the round it decoded in or None, symbol errors per round if trace given)."""
    nf = len(known)
    prior_bits = np.zeros(NB)
    sers = []
    for rnd in range(rounds):
        prior = np.zeros((nf, 1 << sf))
        prior[pos] = symbol_prior(prior_bits, sf)
        lp = bcjr_psp_prior(P, known, sf, prior, temp=temp)[:nf]
        if trace is not None:
            sers.append(np.mean(np.argmax(lp[pos], 1) != trace[pos]))
        post_bits = e.bits_from_logp(lp[pos], sf)[:NB]
        ext = np.clip(post_bits - prior_bits, -50, 50)    # what the channel says beyond the prior
        ch = np.empty(NB)
        ch[perm] = ext
        ok, post = ldpc.run_minsum(ch, iters) if CORE else ldpc.run(ch, iters)
        if ok:
            if trace is None:
                return post, rnd, sers          # sim: the caller checks the message
            return True, rnd, sers
        prior_bits = np.clip((post - ch)[perm], -clip, clip)  # the LDPC's extrinsic, air order
    return False, None, sers


def turbo_temps(P, known, pos, sf, perm, ldpc, trace=None):
    """turbo at each of TEMPS in turn -> (result, (temp, round) or None, symbol errors per round)."""
    allsers = []
    for temp in TEMPS:
        res, rnd, sers = turbo(P, known, pos, sf, perm, ldpc, trace=trace, temp=temp)
        allsers += sers
        if res is not False:
            return res, (temp, rnd), allsers
    return False, None, allsers


def blocks():
    """The live fsk64 blocks: (name, P, truth). Run 40 with the start that syncs (E75 6).
    Cached in out/e75/blocks.pkl (the sync takes a minute)."""
    import pickle
    cache = e.ROOT / "out" / "e75" / "blocks.pkl"
    if cache.exists():
        return pickle.load(open(cache, "rb"))
    import soundfile as sf_
    sf = 6
    nf, known, pos = e.layout(sf)
    out = []
    for name, rec, txf, starts in e.LIVE:
        x, _ = sf_.read(rec)
        x = x[:, 0] if x.ndim > 1 else x
        tx, _ = sf_.read(txf)
        tx = tx[:, 0] if tx.ndim > 1 else tx
        fr = e.Frame(x, sf)
        for k, s0 in enumerate(starts):
            at = s0 * e.SR
            if name == "run40":       # the detector's start lands 1248 samples late here
                at = 23.78 * e.SR - 1248 + k * nf * fr.ns
            ta, tb, f = fr.sync(at)
            out.append((f"{name} block {k}", fr.powers(ta, tb, f, nf + 3), e.true_symbols(tx, sf, k)))
    cache.parent.mkdir(parents=True, exist_ok=True)
    pickle.dump(out, open(cache, "wb"))
    return out


def check():
    sf, perm, ldpc = 6, e.permutation(), Ldpc()
    nf, known, pos = e.layout(sf)
    for name, P, truth in blocks():
        lp = e.bcjr_psp(P, known, sf)[:nf]
        llr = e.bits_from_logp(lp[pos], sf)[:NB]
        ch = np.empty(NB)
        ch[perm] = np.clip(llr, -50, 50)
        core = e.decode(lp, pos, sf, perm)
        mine, _ = ldpc.run(ch, 50)
        ms, _ = ldpc.run_minsum(ch, 50)
        print(f"{name}: core {'OK' if core else '-'}, numpy sum-product {'OK' if mine else '-'}, "
              f"numpy min-sum {'OK' if ms else '-'}{'' if ms == bool(core) else '  (DIFFERS from the core)'}")


def live():
    sf, perm, ldpc = 6, e.permutation(), Ldpc()
    nf, known, pos = e.layout(sf)
    print("block            core-like once  turbo (symbol errors per round)")
    n_once = n_turbo = 0
    for name, P, truth in blocks():
        once = e.decode(once_logp(P, known, sf)[:nf], pos, sf, perm)
        ok, rnd, sers = turbo_temps(P, known, pos, sf, perm, ldpc, trace=truth)
        n_once += once
        n_turbo += ok
        print(f"{name:16} {'OK' if once else '-':>4}            {'OK ' + str(rnd) if ok else '-':14}  "
              + " ".join(f"{100 * s:.0f}%" for s in sers), flush=True)
    print(f"decoded: once {n_once}, turbo {n_turbo}")


def sim_block(args):
    """(place, sf, snr, seed) -> (once ok, turbo ok, turbo wrong, rounds or -1)."""
    import e74_room_hop as e74
    from scipy import signal as sps
    place, sf, snr, seed = args
    rng = np.random.default_rng(seed)
    m = 1 << sf
    nf, known, pos = e.layout(sf)
    msg = bytes(rng.integers(0, 256, 127, dtype=np.uint8))
    cw = np.unpackbits(np.frombuffer(pc.ldpc_encode(msg, "ldpc12"), np.uint8))[:NB]
    perm = e.permutation()
    air = np.concatenate([cw[perm], np.zeros(len(pos) * sf - NB, int)])
    frame = known.copy()
    frame[pos] = e74.gray_symbols(air, sf)
    sym = np.concatenate([frame, [0, 0, 0]])
    x = e74.modulate(sym, m)
    x[-3 * 24 * m:] = 0
    y = x.copy() if place == "white" else sps.fftconvolve(x, e74.load_ir(place))[48:48 + len(x)]
    ps = np.mean(y[:nf * 24 * m] ** 2)
    y = y + rng.normal(0, np.sqrt(ps * 8 / 10 ** (snr / 10)), len(y))
    P = e74.powers(y, m, len(sym))
    lp = once_logp(P, known, sf)[:nf]
    llr = e.bits_from_logp(lp[pos], sf)[:NB]
    c = np.empty(NB)
    c[perm] = np.clip(llr * ONCE_SCALE, -50, 50)
    r = pc.ldpc_decode(list(c), "ldpc12")
    r = r[0] if isinstance(r, list) else r
    once = r is not None and bytes(r) == msg
    if once:
        return True, True, False, 0
    post, rnd, _ = turbo_temps(P, known, pos, sf, perm, Ldpc())
    if post is False:
        return False, False, False, -1
    rnd = int(10 * rnd[0]) * 100 + rnd[1]           # temp x 10, round: 301 = 0.3 round 1
    good = np.array_equal((post < 0).astype(int), cw)
    return False, good, not good, rnd


def sim():
    from multiprocessing import Pool
    sf = int(sys.argv[2]) if len(sys.argv) > 2 else 6
    places = ["white", "touching", "1 m", "room 2-3 m", "3 rooms"]
    snrs = list(range(-12, 18, 2)) if sf == 6 else list(range(-18, 12, 2))
    nb = 12
    jobs = [(pl, sf, snr, 1000 * i + snr + 100) for pl in places for snr in snrs for i in range(nb)]
    with Pool() as pool:
        res = []
        for i, r in enumerate(pool.imap(sim_block, jobs, chunksize=2)):
            res.append(r)
            if (i + 1) % 60 == 0:
                print(f"  {i + 1} / {len(jobs)} blocks", file=sys.stderr, flush=True)
    tab = {}
    for (pl, _, snr, _), r in zip(jobs, res):
        t = tab.setdefault(pl, {}).setdefault(snr, [0, 0, 0, []])
        t[0] += r[0]
        t[1] += r[1]
        t[2] += r[2]
        if r[3] > 0:
            t[3].append(r[3])

    def thr(d, i):
        ok = [s for s in snrs if all(d[t][i] == nb for t in snrs if t >= s)]
        return f"{min(ok):+d}" if ok else "-"

    print(f"fsk{1 << sf}: threshold dB (3 kHz average, E74's Python channel; all {nb} from it up)")
    print(f"{'receiver':14} " + " ".join(f"{p:>11}" for p in places))
    for i, name in enumerate(["BCJR + PSP", "turbo"]):
        print(f"{name:14} " + " ".join(f"{thr(tab[p], i):>11}" for p in places))
    print("\ndecoded per SNR (once | turbo | turbo WRONG), rounds used where turbo was needed:")
    for pl, d in tab.items():
        print(f"  {pl:11} " + " ".join(f"{d[s][0]}|{d[s][1]}|{d[s][2]}" for s in snrs))
        print(f"  {'':11} rounds: " + " ".join(f"{s:+d}:{','.join(map(str, d[s][3]))}" for s in snrs if d[s][3]))
    print("  SNR " + " ".join(f"{s:+d}" for s in snrs))


if __name__ == "__main__":
    {"check": check, "live": live, "sim": sim}[sys.argv[1] if len(sys.argv) > 1 else "live"]()
