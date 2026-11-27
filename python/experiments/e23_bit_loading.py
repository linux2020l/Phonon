"""E23: uneven QAM ("bit loading", like DSL / 5G's frequency-selective scheduling) on the
MEASURED live channel instead of a simulated one (E10).

Step 1 (measure): the morning's live air-1024qam recordings (2026-11-27, laptop -> S23+,
left speaker) are decoded, and every data point the receiver equalized is compared with
the point that was SENT (the transmission is regenerated from the same seed). Per carrier
that gives the effective SNR the decoder really had: noise, echo, clock, channel-estimate
error and dropouts included.

Step 2 (what would fit): BICM mutual information (Gray square QAM = two Gray PAMs) per
carrier at that SNR. A code of rate R decodes when the carriers' information, summed over
a codeword, reaches (R + GAP) x the bits sent (one code across all carriers, as ours: the
interleaver spreads each codeword over the band). GAP is fixed by the live result itself
(the 1024QAM runs that decoded and those that did not). Compared, net bits per OFDM
symbol at code rate R:
  uniform    the best single QAM for the whole band (today's modems)
  bands      one QAM per band of N_BANDS (a header field would carry them)
  carriers   one QAM per carrier (upper bound; DSL-style)

    python experiments/e23_bit_loading.py            # ~4 min (all cores) -> out/e23/
    python experiments/e23_bit_loading.py --analyze  # step 2 only, from out/e23/snr.npz
"""
from __future__ import annotations

import argparse
import itertools
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
OUT = ROOT.parent / "out" / "e23"
SR = 48000
MODEM = "air-1024qam"

# (recording, transmission index in it, label, depth, gain dB) of the morning's plans:
# rec.wav = live_left.py (scratchpad, 08:4x), rec2.wav = live_depth.py (09:09); all
# left speaker except rec.wav #5 (both speakers, left out). Payload rng(42).bytes(30000).
RUNS = [("rec2.wav", 0, "d48 pilot", None, 0.0),
        ("rec2.wav", 1, "d48 no pilot", None, 0.0),
        ("rec2.wav", 2, "d24 pilot", 24, 0.0),
        ("rec2.wav", 4, "d96 pilot", 96, 0.0),
        ("rec2.wav", 5, "d96 no pilot", 96, 0.0),
        ("rec2.wav", 6, "d48 pilot +3 dB", None, 3.0),
        ("rec2.wav", 7, "d48 pilot -6 dB", None, 0.0),
        ("rec.wav", 0, "08:4x d48 pilot", None, 0.0),
        ("rec.wav", 1, "08:4x d48 no pilot", None, 0.0),
        ("rec.wav", 4, "08:4x d48 pilot (2)", None, 0.0)]


def _sent_points(depth):
    """The data points of every block, as sent (block order)."""
    from imgsound import pipeline
    from imgsound.modem import get_modem
    m = get_modem(MODEM)
    sent = []
    orig = m._map
    m._map = lambda bits: (sent.append(orig(bits)), sent[-1])[1]
    try:
        payload = np.random.default_rng(42).bytes(30000)
        pipeline.transmit(payload, params=pipeline.ProtocolParams(modem=MODEM,
                                                                  interleave_depth=depth))
    finally:
        m._map = orig
    return sent


def run_audio(run):
    """The recorded audio of one transmission of RUNS (from 0.5 s before its header)."""
    rec, idx = run[0], run[1]
    sys.path.insert(0, str(ROOT))
    import live_regress as lr
    from imgsound import audio_io
    x, _ = audio_io.load_recording(ROOT.parent / "out" / "live" / "morning" / rec)
    st = lr._starts(x)
    a = st[idx] - 24000
    b = st[idx + 1] - 24000 if idx + 1 < len(st) else len(x)
    return x[a:b]


def block_points(run, audio=None):
    """Decode one transmission (the recording, or `audio` instead) and return, per block,
    the points the receiver equalized and the points that were sent:
    (label, decode result, [(z, s), ...] in block order or None, note, data positions
    (symbol, carrier) of a block as two index arrays, [(channel, looks) per carrier] of
    the same blocks)."""
    _, _, label, depth, _ = run
    from imgsound import pipeline
    from imgsound.modem import get_modem
    x = run_audio(run) if audio is None else audio
    sent = _sent_points(depth)
    m = get_modem(MODEM)
    log = []                      # [start, z, decoded codewords, (channel, looks)]
    o_dem, o_demap, o_fec = m.demodulate_block, m._demap, pipeline._fec_decode_block

    def dem(samples, start, *args, **kw):
        log.append([start, None, -1, None])
        r = o_dem(samples, start, *args, **kw)
        log[-1][3] = (r.channel, r.channel_looks)
        return r

    def demap(z):
        log[-1][1] = z.copy()
        return o_demap(z)

    def fec(d, p):
        r = o_fec(d, p)
        if log and p.modem == MODEM:
            log[-1][2] = sum(mm is not None for mm, _ in r)
        return r
    m.demodulate_block, m._demap, pipeline._fec_decode_block = dem, demap, fec
    try:
        r = pipeline.receive(x)
        result = f"lost {r.codewords_failed}/{r.codewords_total}"
    except pipeline.ReceiveError as e:
        result = str(e)[:40]
    finally:
        m.demodulate_block, m._demap, pipeline._fec_decode_block = o_dem, o_demap, o_fec
    # One entry per block: demodulations within 1/4 block of each other are the same
    # block (searches, retries, second pass); the one that decoded most wins (ties: the
    # last, i.e. the second pass with the segment's channel, the best estimate).
    params = pipeline.ProtocolParams(modem=MODEM, interleave_depth=depth)
    bs = params.block_samples
    log = [e for e in log if e[1] is not None]
    log.sort(key=lambda e: e[0])
    blocks = []
    for e in log:
        if blocks and e[0] - blocks[-1][-1][0] < bs // 4:
            blocks[-1].append(e)
        else:
            blocks.append([e])
    best = [max(reversed(g), key=lambda e: e[2]) for g in blocks]
    n_sym = m.n_symbols(params.block_bytes)
    pos = np.nonzero(~m._pilot_mask(n_sym))
    if len(best) != len(sent):
        return label, result, None, f"{len(best)} blocks heard, {len(sent)} sent", pos, None
    pairs = [(z[:min(len(z), len(s))], s[:min(len(z), len(s))]) for (_, z, _, _), s in zip(best, sent)]
    return (label, result, pairs, f"{len(best)} blocks, {n_sym} symbols each", pos,
            [e[3] for e in best])


def measure(run):
    """Per-carrier effective SNR (dB) of one live transmission, plus its decode result."""
    from imgsound.modem import get_modem
    label, result, pairs, note, (_, carrier), _ = block_points(run)
    if pairs is None:
        return label, result, None, note
    n_car = len(get_modem(MODEM).carriers)
    err = np.zeros(n_car)
    sig = np.zeros(n_car)
    # The receiver's points are in PAM-level units, the sender's at unit power: one
    # common gain for the whole run (least squares) puts them on the same scale.
    g = (sum(np.vdot(s, z) for z, s in pairs) / sum(np.vdot(s, s) for _, s in pairs))
    for z, s in pairs:
        c = carrier[:len(z)]
        err += np.bincount(c, np.abs(z / g - s) ** 2, n_car)
        sig += np.bincount(c, np.abs(s) ** 2, n_car)
    with np.errstate(divide="ignore", invalid="ignore"):
        snr = 10 * np.log10(sig / err)
    return label, result, snr, note


# --- step 2 ---------------------------------------------------------------------------

QAM_BITS = (0, 2, 4, 6, 8, 10)          # 0 = carrier unused; QPSK ... 1024QAM


def _gray_pam(bits):
    """Gray PAM levels (unit average power per axis is applied by the caller)."""
    n = 2 ** bits
    levels = np.arange(-(n - 1), n, 2, dtype=float)
    gray = np.arange(n) ^ (np.arange(n) >> 1)
    return levels, gray


def pam_mi(bits, snr_axis_db, n=40000, rng=None):
    """BICM information (bits per PAM symbol) of a Gray 2^bits-PAM at per-axis SNR:
    sum over its bits of I(b; y) = E[log2 p(y|b) / p(y)] = 1 + E[l_same - l_all] / ln 2,
    with exact log-sums over the levels (Monte Carlo over the noise)."""
    rng = rng or np.random.default_rng(0)
    levels, gray = _gray_pam(bits)
    levels = levels / np.sqrt(np.mean(levels ** 2))
    sigma = np.sqrt(10 ** (-snr_axis_db / 10))
    sym = rng.integers(0, len(levels), n)
    y = levels[sym] + rng.normal(0, sigma, n)
    d = -(y[:, None] - levels[None, :]) ** 2 / (2 * sigma ** 2)        # log p(y|level) + c
    l_all = np.logaddexp.reduce(d, axis=1)
    total = 0.0
    for k in range(bits):
        same = ((gray[None, :] >> k) & 1) == ((gray[sym] >> k) & 1)[:, None]
        l_same = np.logaddexp.reduce(np.where(same, d, -np.inf), axis=1)
        total += np.mean(1 + (l_same - l_all) / np.log(2))
    return total


def qam_mi_table():
    """{bits: (snr_grid_db, information per carrier in bits)} for square Gray QAM: two
    PAMs of bits / 2 each, each axis at the carrier's SNR (Es/N0 per carrier; per axis
    the same ratio)."""
    grid = np.arange(-10.0, 50.01, 0.5)
    tab = {0: (grid, np.zeros_like(grid))}
    for b in QAM_BITS[1:]:
        tab[b] = (grid, np.array([2 * pam_mi(b // 2, g) for g in grid]))
    return tab


def _mi(tab, bits, snr_db):
    g, v = tab[bits]
    return np.interp(snr_db, g, v)


def fits(tab, bits, snr, rate, gap):
    """One code over carriers with `bits` each (array) at `snr` decodes?"""
    sent = bits.sum()
    return sent > 0 and sum(_mi(tab, b, s) for b, s in zip(bits, snr)) >= (rate + gap) * sent


def best_uniform(tab, snr, rate, gap):
    for b in QAM_BITS[::-1][:-1]:
        if fits(tab, np.full(len(snr), b), snr, rate, gap):
            return b * len(snr)
    return 0


def best_bands(tab, snr, rate, gap, n_bands):
    """Brute force over one QAM per band (6^n_bands choices, n_bands <= 8)."""
    edges = np.linspace(0, len(snr), n_bands + 1).astype(int)
    parts = [snr[edges[i]:edges[i + 1]] for i in range(n_bands)]
    # information of each band for each choice, once
    info = [{b: _mi(tab, b, p).sum() for b in QAM_BITS} for p in parts]
    size = [len(p) for p in parts]
    best, best_choice = 0, None
    for choice in itertools.product(QAM_BITS, repeat=n_bands):
        sent = sum(b * n for b, n in zip(choice, size))
        if sent <= best:
            continue
        if sum(info[i][b] for i, b in enumerate(choice)) >= (rate + gap) * sent:
            best, best_choice = sent, choice
    return best, best_choice


def best_carriers(tab, snr, rate, gap):
    """Greedy (water-filling like): start from 1024QAM everywhere and lower the carrier
    whose information is furthest below its bits until the code fits."""
    bits = np.full(len(snr), QAM_BITS[-1])
    order = list(QAM_BITS)
    while bits.sum() and not fits(tab, bits, snr, rate, gap):
        deficit = np.array([b * (rate + gap) - _mi(tab, b, s) if b else -1e9
                            for b, s in zip(bits, snr)])
        k = int(np.argmax(deficit))
        bits[k] = order[order.index(bits[k]) - 1]
    return int(bits.sum())


RATES = (1 / 2, 3 / 5, 2 / 3, 3 / 4, 5 / 6, 7 / 8)   # a finer LDPC ladder (today: 1/2, 2/3, 7/8)


def best_uniform_rate(tab, snr, gap, rates=RATES):
    """Net bits per OFDM symbol: the best single QAM AND code rate from `rates` (the same
    GAP above the rate for every rate: an approximation)."""
    best = 0.0
    for b in QAM_BITS[1:]:
        per_bit = np.mean(_mi(tab, b, snr)) / b
        ok = [r for r in rates if per_bit >= r + gap]
        if ok:
            best = max(best, max(ok) * b * len(snr))
    return best


def analyze():
    d = np.load(OUT / "snr.npz", allow_pickle=True)
    labels, results, snrs = list(d["labels"]), list(d["results"]), d["snr"]
    print("building the BICM information table ...", flush=True)
    tab = qam_mi_table()
    rate = 2 / 3
    # GAP from the live outcome of uniform 1024QAM 2/3: the largest gap that still says
    # "decodes" for every run that decoded completely, the smallest for those that did not.
    from imgsound.modem import get_modem
    car_hz = get_modem(MODEM).carriers * get_modem(MODEM).profile.spacing_hz
    print("\nper run: effective SNR per carrier (median, 10th percentile; per 2 kHz band)")
    norm = []
    for lab, res, s in zip(labels, results, snrs):
        ok = np.isfinite(s)
        info = np.mean([_mi(tab, 10, v) for v in s[ok]]) / 10
        norm.append(info)
        bands = [np.median(s[ok & (car_hz >= lo) & (car_hz < lo + 2000)]) for lo in range(0, 20000, 2000)]
        print(f"  {lab:22} {res:18} med {np.median(s[ok]):5.1f} p10 {np.percentile(s[ok], 10):5.1f}"
              f"  1024QAM info/bit {info:.3f}  bands " + " ".join(f"{v:4.0f}" for v in bands))
    print("\n(1024QAM 2/3 decodes when info/bit >= 2/3 + GAP; the runs above fix GAP)")
    gap = float(input_gap(labels, results, norm))
    print(f"GAP = {gap:.3f}\n")
    print(f"net bits per OFDM symbol at rate 2/3 (all {len(snrs[0])} carriers; % of uniform);")
    print("last columns: ONE QAM for the band but the best code rate, today's rates (1/2, 2/3,")
    print("7/8) and a finer ladder (1/2, 3/5, 2/3, 3/4, 5/6, 7/8):")
    print(f"  {'run':22} {'uniform':>8} {'4 bands':>14} {'8 bands':>14} {'per carrier':>14}"
          f" {'rates now':>14} {'finer rates':>14}")
    for lab, s in zip(labels, snrs):
        s = np.where(np.isfinite(s), s, -10.0)
        u = best_uniform(tab, s, rate, gap)
        b4, c4 = best_bands(tab, s, rate, gap, 4)
        b8, c8 = best_bands(tab, s, rate, gap, 8)
        pc = best_carriers(tab, s, rate, gap)
        now = best_uniform_rate(tab, s, gap, (1 / 2, 2 / 3, 7 / 8)) / rate
        fine = best_uniform_rate(tab, s, gap) / rate
        pct = lambda v: f"{v * rate:6.0f} ({100 * v / u - 100:+4.0f}%)" if u else f"{v * rate:6.0f}"
        print(f"  {lab:22} {u * rate:8.0f} {pct(b4):>14} {pct(b8):>14} {pct(pc):>14}"
              f" {pct(now):>14} {pct(fine):>14}   8 bands: "
              + " ".join(str(2 ** b) if b else "-" for b in c8))


def input_gap(labels, results, norm):
    good = [n for r, n in zip(results, norm) if r.startswith("lost 0/")]
    bad = [n for r, n in zip(results, norm) if not r.startswith("lost") or
           int(r.split()[1].split("/")[0]) > 0.1 * int(r.split("/")[1])]
    lo = max(bad) - 2 / 3 if bad else 0.0
    hi = min(good) - 2 / 3 if good else 0.1
    print(f"  decoded completely: info/bit {', '.join(f'{v:.3f}' for v in good)}; "
          f"lost > 10 %: {', '.join(f'{v:.3f}' for v in bad)}")
    return (lo + hi) / 2 if lo < hi else hi


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--analyze", action="store_true")
    args = ap.parse_args()
    if not args.analyze:
        OUT.mkdir(parents=True, exist_ok=True)
        with ProcessPoolExecutor(len(RUNS)) as ex:
            got = list(ex.map(measure, RUNS))
        for lab, res, s, note in got:
            print(f"{lab:22} {res:20} {note}" + ("" if s is None else f"  median SNR {np.nanmedian(s):.1f} dB"))
        got = [g for g in got if g[2] is not None]
        np.savez(OUT / "snr.npz", labels=np.array([g[0] for g in got]),
                 results=np.array([g[1] for g in got]), snr=np.array([g[2] for g in got]))
    analyze()


if __name__ == "__main__":
    main()
