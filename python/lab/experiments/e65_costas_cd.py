"""E65: Costas patterns C / D for the short M-FSK block (ROADMAP "Short texts" (b), DESIGN E63).

The short block (K 192, rate 1/3: 576 sent bits) is framed like PROTOCOL 19.2's long block
(4 Costas arrays of 7 symbols, each followed by a quarter of the data) but with its OWN
patterns C D C D, so that the receiver knows the block's length from the pattern before it
decodes, and a strong block of one kind does not make candidates for the other.

Why it matters, in numbers: the detector's score is the mean of the 28 Costas cells (each
capped at 20 x the noise) x ln 2, threshold 3.5. One cell at the cap adds 20 ln 2 / 28 ~ 0.5,
so ~7 coinciding cells reach the threshold on their own. With the same A / B in both blocks
a long-block template laid over a short block lines up a whole array (7 cells) or two.

Two parts:

`search`: every Costas array of order 7 (200 of the 5040 permutations), every pair (C, D)
(D free, and D = C reversed as B = A reversed), counted on the detector's grid: the cells of
one template (the 4 arrays at their places in their block) against the Costas cells of a
signal of two blocks back to back (long + long, short + short, long + short, short + long),
every symbol shift and every whole-tone shift within the search (+-300 Hz), tones as
PROTOCOL 19.2 (floor((2 c + 1) M / 14)), SF 4 / 6 / 8; only the coincidences with the OTHER
kind's cells count (pair_figure says why). A pair's figure: the most coinciding cells
anywhere (`worst`), then how many (shift, case) points reach it. Data cells are not counted
here (a random tone hits a template cell 1 time in M): the simulation has them.

Check of the counting: A against itself must give at most 1 coinciding cell at every
non-zero shift of one array (the Costas property), printed first.

`orders`: the order of the 4 arrays in a block. P Q P Q repeats every half block, so a
template half a block off matches 14 cells of one block of its own kind and 28 over two back
to back, whatever the patterns. Compared: A B A B / C D C D, C D D C, A B B A, and 4 distinct
arrays per block found by coordinate descent; self (a template over two blocks of its own
kind, the true alignments left out) and cross (the other kind's cells) -> configs.json.

`sim`: every configuration of configs.json and today's (A B A B for both), with real
signals: two blocks of one kind back to back, random data symbols, clock 30 ppm, channels
ideal and hf_moderate (offset +-200 Hz, drift), E60's spectrogram and normalisation, scored
with BOTH templates. Per trial: the other kind's template's best score anywhere (`cross`),
the own template's best score at least one symbol from both true frames (`side`), and the
true frames' score. Against the threshold 3.5. SNR +10 dB (every Costas cell at the cap),
0 dB, or "near" (3 dB over the short block's ideal threshold).

Run from python/ (results in ../out/e65/):
  & $py lab/experiments/e65_costas_cd.py search        # seconds
  & $py lab/experiments/e65_costas_cd.py orders        # orders of the 4 arrays (C D D C, 4 distinct), seconds
  & $py lab/experiments/e65_costas_cd.py sim [N] [--snr DB|near]   # N trials a case (default 20, +10 dB), ~2 min
"""
import itertools
import json
import sys
import time
import zlib
from multiprocessing import Pool
from pathlib import Path

import numpy as np

sys.path.insert(0, ".")
sys.path.insert(0, str(Path(__file__).parent))
from phonon import channel  # noqa: E402
import e60_mfsk_sync as e60  # noqa: E402

OUT = Path("../out/e65")
A = (3, 1, 4, 0, 6, 5, 2)
B = A[::-1]
K = 7
SFS = (4, 6, 8)
N_TX = {"long": 2040, "short": 576}
THRESHOLD = 3.5


def costas_arrays() -> list[tuple]:
    """Every Costas array of order 7: all displacement vectors (dt, dv) distinct."""
    out = []
    for p in itertools.permutations(range(K)):
        seen = set()
        ok = True
        for i in range(K):
            for j in range(i + 1, K):
                d = (j - i, p[j] - p[i])
                if d in seen:
                    ok = False
                    break
                seen.add(d)
            if not ok:
                break
        if ok:
            out.append(p)
    return out


def tones(pat, m: int) -> np.ndarray:
    return np.array([(2 * c + 1) * m // 14 for c in pat])


def array_starts(n_tx: int, sf: int) -> list[int]:
    """First symbol of each of the 4 arrays (PROTOCOL 19.2's frame)."""
    n = -(-n_tx // sf)
    starts, p = [], 0
    for i in range(4):
        starts.append(p)
        p += K + n * (i + 1) // 4 - n * i // 4
    return starts


def block_len(n_tx: int, sf: int) -> int:
    return 4 * K + -(-n_tx // sf)


def cells(pats, n_tx: int, sf: int, t0: int = 0) -> np.ndarray:
    """(symbol, tone) of the 28 Costas cells of a block starting at symbol t0; pats = (P, Q)
    for the arrays P Q P Q, or the 4 arrays in their order."""
    m = 1 << sf
    out = []
    for i, s in enumerate(array_starts(n_tx, sf)):
        tt = tones(pats[i % len(pats)], m)
        out += [(t0 + s + k, int(tt[k])) for k in range(K)]
    return np.array(out)


def max_tone_shift(sf: int) -> int:
    """Whole tones within the search: +-300 Hz, the tone spacing B / M."""
    return int(300.0 / (2000.0 / (1 << sf)))


def coincide(tmpl: np.ndarray, sig: np.ndarray, sf: int, exclude: set) -> tuple[int, int]:
    """(most coinciding cells over all shifts, how many shifts reach it), shifts in `exclude`
    left out. A shift (ds, dv) puts template cell (s, v) on signal cell (s + ds, v + dv)."""
    w = max_tone_shift(sf)
    ds = sig[None, :, 0] - tmpl[:, None, 0]
    dv = sig[None, :, 1] - tmpl[:, None, 1]
    keep = np.abs(dv) <= w
    key = ds[keep] * 4096 + dv[keep]
    u, c = np.unique(key, return_counts=True)
    if exclude:
        mask = np.array([int(k) not in exclude for k in u])
        u, c = u[mask], c[mask]
    if not len(c):
        return 0, 0
    best = int(c.max())
    return best, int((c == best).sum())


def pair_figure(cd) -> tuple[int, int, list]:
    """A pair's worst coincidence over every SF and case, how many points reach it, and the
    per-case worst. Only the signal's cells of the OTHER kind count: a template laid half a
    block off over two blocks of its own kind back to back matches all 28 cells whatever the
    patterns (P Q P Q | P Q P Q repeats every half block), and half of them over one block of
    its own kind; that is the frame's, not the patterns' (reported once, `periodicity`)."""
    kinds = {"long": (A, B), "short": cd}
    worst, count, detail = 0, 0, []
    for sf in SFS:
        for tk in ("long", "short"):
            tmpl = cells(kinds[tk], N_TX[tk], sf)
            ok = "short" if tk == "long" else "long"
            for a, b in (("long", "short"), ("short", "long"), (ok, ok)):
                la = block_len(N_TX[a], sf)
                parts = []
                if a == ok:
                    parts.append(cells(kinds[a], N_TX[a], sf, 0))
                if b == ok:
                    parts.append(cells(kinds[b], N_TX[b], sf, la))
                w, c = coincide(tmpl, np.concatenate(parts), sf, set())
                detail.append((sf, tk, a + "+" + b, w))
                if w > worst:
                    worst, count = w, c
                elif w == worst:
                    count += c
    return worst, count, detail


def config_figure(cfg) -> tuple[int, int, int, int]:
    """(self worst, its points, cross worst, its points) of a configuration {kind: arrays}:
    self = a template over two blocks of its own kind back to back, the two true alignments
    left out (the half-block repeat of P Q P Q shows here); cross = as pair_figure, the other
    kind's cells only."""
    sw = sc = cw = cc = 0
    for sf in SFS:
        for tk in ("long", "short"):
            ok = "short" if tk == "long" else "long"
            tmpl = cells(cfg[tk], N_TX[tk], sf)
            la = block_len(N_TX[tk], sf)
            sig = np.concatenate([cells(cfg[tk], N_TX[tk], sf, 0), cells(cfg[tk], N_TX[tk], sf, la)])
            w, c = coincide(tmpl, sig, sf, {0, la * 4096})
            if w > sw:
                sw, sc = w, c
            elif w == sw:
                sc += c
            for a, b in (("long", "short"), ("short", "long"), (ok, ok)):
                lb = block_len(N_TX[a], sf)
                parts = []
                if a == ok:
                    parts.append(cells(cfg[a], N_TX[a], sf, 0))
                if b == ok:
                    parts.append(cells(cfg[b], N_TX[b], sf, lb))
                w, c = coincide(tmpl, np.concatenate(parts), sf, set())
                if w > cw:
                    cw, cc = w, c
                elif w == cw:
                    cc += c
    return sw, sc, cw, cc


def objective(fig) -> tuple:
    """The worse of self and cross first, then how many points reach it, then the other one."""
    sw, sc, cw, cc = fig
    worst = max(sw, cw)
    return worst, (sc if sw == worst else 0) + (cc if cw == worst else 0), min(sw, cw)


def _cfg_job(cfg):
    return cfg, config_figure(cfg)


def descend(cfg, slots, arrays, pool, say) -> dict:
    """Coordinate descent: each free slot (kind, index) in turn tries every array not used
    elsewhere; keep the best; until a pass changes nothing."""
    best = objective(config_figure(cfg))
    changed = True
    while changed:
        changed = False
        for kind, i in slots:
            used = {a for k in cfg for j, a in enumerate(cfg[k]) if (k, j) != (kind, i)}
            trials = []
            for a in arrays:
                if a in used:
                    continue
                t = {k: list(v) for k, v in cfg.items()}
                t[kind][i] = a
                trials.append({k: tuple(v) for k, v in t.items()})
            for t, fig in pool.map(_cfg_job, trials, chunksize=8):
                o = objective(fig)
                if o < best:
                    best, cfg, changed = o, t, True
        say(f"    pass: worst {best[0]} cells ({best[1]} points), the other figure {best[2]}")
    return cfg


def show(name, cfg, say):
    sw, sc, cw, cc = config_figure(cfg)
    say(f"  {name:28s} self {sw:2d} ({sc:3d} points)   cross {cw:2d} ({cc:3d} points)")
    say(f"      long {cfg['long']}   short {cfg['short']}")


C1, D1 = (5, 0, 4, 2, 1, 3, 6), (6, 3, 1, 2, 4, 0, 5)


def orders():
    OUT.mkdir(parents=True, exist_ok=True)
    log = open(OUT / "orders.txt", "w")

    def say(s):
        print(s, flush=True)
        log.write(s + "\n")
    t0 = time.time()
    arrays = costas_arrays()
    say("E65 orders: the worst coinciding cells, self (a template over two blocks of its own kind "
        "back to back, true alignments left out) and cross (the other kind's cells), SF 4 / 6 / 8")
    fixed = {
        "ABAB / CDCD": {"long": (A, B), "short": (C1, D1)},
        "ABAB / CDDC": {"long": (A, B), "short": (C1, D1, D1, C1)},
        "ABBA / CDDC": {"long": (A, B, B, A), "short": (C1, D1, D1, C1)},
    }
    for name, cfg in fixed.items():
        show(name, cfg, say)
    e, f = (4, 6, 3, 2, 0, 5, 1), (1, 5, 0, 2, 3, 6, 4)
    g, h = (4, 2, 6, 3, 5, 0, 1), (1, 0, 5, 3, 6, 2, 4)
    found = {}
    with Pool(15) as pool:
        say("  descent, long kept A B A B, the short block's 4 arrays free:")
        cfg = descend({"long": (A, B, A, B), "short": (C1, D1, e, f)},
                      [("short", i) for i in range(4)], arrays, pool, say)
        found["ABAB / 4 distinct"] = cfg
        say("  descent, long A B + 2 free, short 4 free:")
        cfg = descend({"long": (A, B, g, h), "short": (C1, D1, e, f)},
                      [("long", 2), ("long", 3)] + [("short", i) for i in range(4)], arrays, pool, say)
        found["4 distinct / 4 distinct"] = cfg
    for name, cfg in found.items():
        show(name, cfg, say)
    allc = {**fixed, **found}
    (OUT / "configs.json").write_text(json.dumps({k: {kk: [list(a) for a in vv] for kk, vv in v.items()}
                                                  for k, v in allc.items()}))
    say(f"{time.time() - t0:.0f} s")


def _pair_job(cd):
    w, c, _ = pair_figure(cd)
    return cd, w, c


def check_costas():
    """The Costas property on our grid: one array against itself, any non-zero shift."""
    for sf in SFS:
        m = 1 << sf
        t = tones(A, m)
        c = np.array([(k, int(t[k])) for k in range(K)])
        w, _ = coincide(c, c, sf, {0})
        print(f"  check: A against itself, SF {sf}, every non-zero shift: at most {w} cell(s) (must be 1)")
        assert w <= 1


def search():
    OUT.mkdir(parents=True, exist_ok=True)
    log = open(OUT / "search.txt", "w")

    def say(s):
        print(s, flush=True)
        log.write(s + "\n")
    t0 = time.time()
    arrays = costas_arrays()
    say(f"E65 search: {len(arrays)} Costas arrays of order 7 (must be 200)")
    check_costas()
    for sf in SFS:
        for kind in ("long", "short"):
            t = cells((A, B), N_TX[kind], sf)
            la = block_len(N_TX[kind], sf)
            sig = np.concatenate([t, cells((A, B), N_TX[kind], sf, la)])
            w, c = coincide(t, sig, sf, {0, la * 4096})
            say(f"  periodicity: {kind} template on two {kind} blocks back to back, SF {sf}: {w} cells "
                f"at {c} shift(s) (half a block; any patterns)")
    base_w, base_c, base_d = pair_figure((A, B))
    say(f"baseline C, D = A, B: worst {base_w} cells ({base_c} points)")
    others = [p for p in arrays if p not in (A, B)]
    rev = [(p, p[::-1]) for p in others if p[::-1] not in (A, B)]
    free = [(c, d) for c in others for d in others if c != d]
    with Pool(15) as pool:
        r_rev = pool.map(_pair_job, rev, chunksize=8)
        r_free = pool.map(_pair_job, free, chunksize=64)
    for name, res in (("D = C reversed", r_rev), ("D free", r_free)):
        res.sort(key=lambda r: (r[1], r[2]))
        hist = {}
        for _, w, _ in res:
            hist[w] = hist.get(w, 0) + 1
        say(f"\n{name}: {len(res)} pairs; worst coincidence -> pairs: {dict(sorted(hist.items()))}")
        for cd, w, c in res[:8]:
            say(f"  C {cd[0]}  D {cd[1]}  worst {w} ({c} points)")
    best = [r[0] for r in r_rev[:3]] + [r[0] for r in r_free[:3]]
    say("\nper-case worst of the best pairs (SF, template, signal: cells):")
    for cd in best:
        _, _, d = pair_figure(cd)
        say(f"  C {cd[0]} D {cd[1]}: " + ", ".join(f"{sf}/{tk}/{s}:{w}" for sf, tk, s, w in d if w >= 2))
    (OUT / "best.json").write_text(json.dumps([[list(c), list(d)] for c, d in best]))
    say(f"\n{time.time() - t0:.0f} s")


# ---------------------------------------------------------------- simulation

def frame(pats, n_tx: int, sf: int, rng) -> np.ndarray:
    m = 1 << sf
    sym = rng.integers(0, m, block_len(n_tx, sf))
    for i, s in enumerate(array_starts(n_tx, sf)):
        sym[s:s + K] = tones(pats[i % len(pats)], m)
    return sym


def scores(pn: np.ndarray, pats, n_tx: int, sf: int) -> tuple[np.ndarray, int]:
    """Score[frame, offset] of a template (as e60.costas_score, any patterns / length)."""
    m = 1 << sf
    L = 2 * m
    nu = int(np.ceil(300.0 / (2000.0 / m / 2)))
    starts = array_starts(n_tx, sf)
    nv = len(pn) - 4 * (starts[-1] + K)
    j = np.zeros((max(nv, 0), 2 * nu + 1))
    for i, p0 in enumerate(starts):
        for k, s in enumerate(tones(pats[i % len(pats)], m)):
            c = L + 2 * (s - m // 2)
            j += pn[4 * (p0 + k): 4 * (p0 + k) + nv, c - nu: c + nu + 1]
    return j * np.log(2) / (4 * K), nu


def _sim(args):
    name, kinds, sf, ch, kind, n, seed, snr = args
    other = "short" if kind == "long" else "long"
    rng = np.random.default_rng(seed)
    m = 1 << sf
    hop = 2 * m // 4                                   # frame hop at 4 kHz
    out = []
    for _ in range(n):
        lead = int(rng.uniform(1.0, 2.0) * e60.FS)
        # silence after: at least a long block, so the long template also fits over a short block
        tail = block_len(N_TX["long"], sf) * m * e60.FS // 2000 + 2 * e60.FS
        # two blocks of this kind back to back (the half-block repeat of P Q P Q shows there)
        two = np.concatenate([frame(kinds[kind], N_TX[kind], sf, rng), frame(kinds[kind], N_TX[kind], sf, rng)])
        x = np.concatenate([np.zeros(lead), e60.modulate(two, sf), np.zeros(tail)])
        if ch in e60.RADIO_OFFSET:
            x = e60.offset_drift(x, rng.uniform(-e60.OFFSET_HZ, e60.OFFSET_HZ),
                                 rng.choice([-1, 1]) * e60.DRIFT_HZ_PER_MIN / 60)
        y = channel.simulate(x, e60.model_for(ch), e60.FS, snr_of(snr, sf), rng)
        pn = e60.stft_power(e60.baseband(y), sf)
        t1 = lead * e60.FS4 / e60.FS / hop
        t2 = t1 + 4 * block_len(N_TX[kind], sf)
        own, _ = scores(pn, kinds[kind], N_TX[kind], sf)
        oth, _ = scores(pn, kinds[other], N_TX[other], sf)
        best_t = own.max(axis=1)
        idx = np.arange(len(best_t))
        n1, n2 = np.abs(idx - t1) < 4, np.abs(idx - t2) < 4
        far = ~(n1 | n2)
        out.append((float(oth.max()) if oth.size else 0.0,
                    float(best_t[far].max()) if far.any() else 0.0,
                    min(float(best_t[n1].max()), float(best_t[n2].max()))))
    return name, sf, ch, kind, out


# "near": 3 dB above the short block's ideal threshold (E63: -7.5 / -12 / -17)
NEAR = {4: -4.5, 6: -9.0, 8: -14.0}


def snr_of(snr: str, sf: int) -> float:
    return NEAR[sf] if snr == "near" else float(snr)


def sim(n: int, snr: str = "10"):
    OUT.mkdir(parents=True, exist_ok=True)
    raw = json.loads((OUT / "configs.json").read_text())
    configs = {k: {kk: tuple(tuple(a) for a in vv) for kk, vv in v.items()} for k, v in raw.items()}
    configs = {"ABAB / ABAB (today's patterns)": {"long": (A, B), "short": (A, B)}, **configs}
    log = open(OUT / f"sim_n{n}{'' if snr == '10' else '_snr' + snr}.txt", "w")

    def say(s):
        print(s, flush=True)
        log.write(s + "\n")
    say(f"E65 sim: {n} blocks a case, SNR {snr} dB (3 kHz, average; near = {NEAR}), clock {e60.PPM} ppm; threshold {THRESHOLD}")
    per = max(1, n // 5)
    jobs = [(name, cfg, sf, ch, kind, per, zlib.crc32(f"e65 {name} {sf} {ch} {kind} {i}".encode()), snr)
            for name, cfg in configs.items() for sf in SFS for ch in ("ideal", "hf_moderate") for kind in ("long", "short")
            for i in range(-(-n // per))]
    t0 = time.time()
    tot: dict = {}
    with Pool(15) as pool:
        for cd, sf, ch, kind, out in pool.imap_unordered(_sim, jobs):
            tot.setdefault((cd, sf, ch, kind), []).extend(out)
    say(f"{time.time() - t0:.0f} s. Two blocks of a kind back to back. Per case the max over its trials: cross = "
        f"the other kind's template anywhere, side = the own template >= 1 symbol off both true frames, "
        f"true = the true frames (min over trials)")
    say(f"{'configuration':32s} {'SF':>3} {'channel':12s} {'signal':6s} {'cross':>6} {'side':>6} {'true min':>8}")
    summary = {}
    for name in configs:
        for sf in SFS:
            for ch in ("ideal", "hf_moderate"):
                for kind in ("long", "short"):
                    r = np.array(tot[(name, sf, ch, kind)])
                    say(f"{name:32s} {sf:3d} {ch:12s} {kind:6s} {r[:, 0].max():6.2f} "
                        f"{r[:, 1].max():6.2f} {r[:, 2].min():8.2f}")
                    sm = summary.setdefault(name, [0.0, 0.0, 99.0, 0, 0, 0])
                    sm[0] = max(sm[0], r[:, 0].max())
                    sm[1] = max(sm[1], r[:, 1].max())
                    sm[2] = min(sm[2], r[:, 2].min())
                    sm[3] += int((r[:, 0] >= THRESHOLD).sum())
                    sm[4] += int((r[:, 1] >= THRESHOLD).sum())
                    sm[5] += len(r)
    say(f"\nsummary (max over SF, channels, kinds; trials over the threshold {THRESHOLD}):")
    for name, (c, sd, t, nc, ns, n_all) in summary.items():
        say(f"  {name:32s} cross {c:5.2f} ({nc:3d}/{n_all})   side {sd:5.2f} ({ns:3d}/{n_all})   true min {t:5.2f}")


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "search"
    if mode == "search":
        search()
    elif mode == "orders":
        orders()
    elif mode == "sim":
        snr = sys.argv[sys.argv.index("--snr") + 1] if "--snr" in sys.argv else "10"
        sim(int(sys.argv[2]) if len(sys.argv) > 2 and sys.argv[2] != "--snr" else 20, snr)


if __name__ == "__main__":
    main()
