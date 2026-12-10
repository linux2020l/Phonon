"""E36: which other modulations are worth a new Phonon modem? Numbers before code.

Four candidates from the 2026-12-10 overview, each measured on our own terms (rates per
OFDM cell, SNR per carrier or in 3 kHz as the project quotes it). Not normative; nothing
here changes the protocol.

  1. hierarchical: two layers in one signal (a robust base for a weak receiver, a dense
     enhancement for a strong one) against what Phonon does now, the two sent one after
     the other (time sharing: robust preview, then the tiles).
  2. constant envelope (GMSK / CPM / MFSK) for FM radios: how much a peak-limited radio
     could gain over narrow OFDM, from the measured peak-referenced thresholds
     (out/e36/peak.csv, sweep.py --snr-ref peak) against the best ANY constant-envelope
     signal can do (Shannon in the same band, a sine's 3 dB crest).
  3. probabilistic shaping (Maxwell-Boltzmann QAM, bit-metric decoding as our LDPC does)
     against uniform QAM at our dense modems' operating rates.
  4. chirp spread spectrum (LoRa-like) for short texts far below fsk4's threshold.

Every rate is an achievable rate of bit-metric decoding (BICM, Gray labels): what an ideal
code reaches with our receiver's structure. A real LDPC sits a fixed gap above it, the
same for both sides of each comparison, so the DIFFERENCES are what count here.
Self-check first: uniform-QAM BICM rates must match the textbook (QPSK = 2 x BPSK; 16QAM
at 10 dB ~ 2.9 bit) or nothing after it is trusted (CLAUDE.md 6).

    python lab/experiments/e36_modulations.py             # all parts -> out/e36/report.md
    python lab/experiments/e36_modulations.py --part 3    # one part

Monte Carlo with fixed seeds; the whole run takes about two minutes on one core.
"""
from __future__ import annotations

import argparse
import csv
import math
from pathlib import Path

import numpy as np

from phonon import ROOT

OUT = ROOT / "out" / "e36"
RNG_SEED = 36
N_MC = 200_000             # noise samples per point (1-D parts), enough for ~0.01 bit


# ------------------------------------------------------------------ 1-D building blocks

def gray(n_bits: int) -> np.ndarray:
    """Gray labels 0..2^n-1 in the order of the PAM levels (lowest level first)."""
    i = np.arange(1 << n_bits)
    return i ^ (i >> 1)


def pam(n_bits: int) -> np.ndarray:
    """Uniform PAM levels -(M-1)..(M-1) step 2 (unnormalised)."""
    m = 1 << n_bits
    return np.arange(-(m - 1), m, 2, dtype=float)


def bmd_rate_1d(levels: np.ndarray, labels: np.ndarray, n_bits: int, probs: np.ndarray,
                snr_db: float, rng: np.random.Generator, n: int = N_MC) -> float:
    """Bit-metric decoding rate of one real dimension, bits per dimension:
    H(X) - sum_i H(B_i | Y) (Boecherer; = sum of bitwise MI for uniform X).
    levels: amplitudes, normalised here so that E[x^2] = 1/2 (a complex symbol of energy 1);
    snr_db: Es/N0 of the complex symbol, so the noise per dimension has variance N0/2."""
    e = float(np.sum(probs * levels ** 2))
    x = levels / math.sqrt(2 * e)
    n0 = 10 ** (-snr_db / 10)
    sigma = math.sqrt(n0 / 2)
    idx = rng.choice(len(x), size=n, p=probs)
    y = x[idx] + sigma * rng.standard_normal(n)
    # log p(y|x_j) + log P(x_j), stable in log domain
    ll = -(y[:, None] - x[None, :]) ** 2 / (2 * sigma ** 2) + np.log(probs)[None, :]
    mx = ll.max(axis=1, keepdims=True)
    w = np.exp(ll - mx)
    tot = w.sum(axis=1)
    hx = -float(np.sum(probs * np.log2(probs)))
    h_cond = 0.0
    for b in range(n_bits):
        bit_of = (labels >> b) & 1
        p1 = w[:, bit_of == 1].sum(axis=1) / tot
        sent = bit_of[idx]
        p_sent = np.where(sent == 1, p1, 1 - p1)
        h_cond += float(np.mean(-np.log2(np.clip(p_sent, 1e-300, 1.0))))
    return max(hx - h_cond, 0.0)


def qam_rate(bits_per_symbol: int, snr_db: float, nu: float = 0.0, seed: int = RNG_SEED) -> float:
    """Square QAM (Gray per dimension), bits per complex symbol; nu > 0: Maxwell-Boltzmann
    shaping P(x) ~ exp(-nu |x|^2), a product of the same law per dimension."""
    if bits_per_symbol == 1:     # BPSK: one dimension used, all the energy in it
        rng = np.random.default_rng(seed)
        return bmd_rate_1d(np.array([-1.0, 1.0]), np.array([0, 1]), 1, np.array([.5, .5]),
                           snr_db + 10 * math.log10(2), rng)  # +3 dB: Es in one dimension
    k = bits_per_symbol // 2
    lv = pam(k)
    p = np.exp(-nu * lv ** 2)
    p /= p.sum()
    rng = np.random.default_rng(seed)
    return 2 * bmd_rate_1d(lv, gray(k), k, p, snr_db, rng)


def snr_for_rate(rate_fn, target: float, lo: float = -10.0, hi: float = 50.0, tol: float = 0.02) -> float:
    """Smallest SNR (dB) where rate_fn(snr) >= target (bisection; rate_fn rises with SNR)."""
    if rate_fn(hi) < target:
        return float("inf")
    while hi - lo > tol:
        mid = (lo + hi) / 2
        if rate_fn(mid) >= target:
            hi = mid
        else:
            lo = mid
    return hi


# ------------------------------------------------------------------ part 0: self-check

def bpsk_mi_quadrature(snr_db: float) -> float:
    """BPSK mutual information by numerical integration, independent of the Monte Carlo:
    I = 1 - E_n[log2(1 + exp(-2 a (a + n) / s^2))], x = +-a, n ~ N(0, s^2), with a^2 / s^2 =
    2 Es/N0 (all the energy in one real dimension)."""
    g = 2 * 10 ** (snr_db / 10)          # a^2 / sigma^2
    a, sig = math.sqrt(g), 1.0
    n = np.linspace(-12, 12, 200001)
    pdf = np.exp(-n ** 2 / 2) / math.sqrt(2 * math.pi)
    f = np.logaddexp(0, -2 * a * (a + n) / sig ** 2) / math.log(2)
    return 1 - float(np.trapezoid(pdf * f, n))


def self_check() -> list[str]:
    """The Monte Carlo against an independent integral and against Shannon; a mismatch
    stops the run (CLAUDE.md 6: then the measurement is wrong, not the theory)."""
    lines = ["## 0. Self-check", ""]
    ok = True
    for snr in (-5.0, 0.0, 5.0):
        mc, qd = qam_rate(1, snr), bpsk_mi_quadrature(snr)
        good = abs(mc - qd) < 0.01
        ok &= good
        lines.append(f"- BPSK at {snr:+.0f} dB: Monte Carlo {mc:.4f}, integral {qd:.4f} {'ok' if good else 'MISMATCH'}")
    # QPSK = two BPSK, each with half the energy (3 dB less)
    q, b = qam_rate(2, 6.0), bpsk_mi_quadrature(6.0 - 10 * math.log10(2))
    good = abs(q - 2 * b) < 0.02
    ok &= good
    lines.append(f"- QPSK at +6 dB = 2 x BPSK at +3 dB: {q:.4f} vs {2 * b:.4f} {'ok' if good else 'MISMATCH'}")
    for bits, snr in ((4, 10.0), (6, 18.0), (8, 24.0), (12, 40.0)):
        r, cap = qam_rate(bits, snr), math.log2(1 + 10 ** (snr / 10))
        good = r <= cap + 0.01 and r > 0.8 * min(bits, cap)
        ok &= good
        lines.append(f"- {1 << bits}QAM at {snr:.0f} dB: {r:.3f} bit <= Shannon {cap:.3f}, near it {'ok' if good else 'MISMATCH'}")
    if not ok:
        raise SystemExit("\n".join(lines) + "\nself-check failed: the measurement is wrong, not the theory")
    return lines + [""]


# ------------------------------------------------------------------ part 1: hierarchical

def hier_rates(enh_bits_dim: int, rho_db: float, snr_weak: float, snr_strong: float,
               seed: int = RNG_SEED) -> tuple[float, float] | None:
    """Hierarchical square QAM: per dimension x = s A + e B, s = +-1 the base bit (the
    quadrant), e a Gray PAM (+-1, +-3, ...) of enh_bits_dim bits, the enhancement; rho =
    enhancement power / base power = B^2 E[e^2] / A^2. None when the two halves overlap
    (B (M-1) >= A). Returns (base rate at the weak receiver with the enhancement as noise,
    enhancement rate at the strong one with the base known), bits per complex symbol."""
    e_lv = pam(enh_bits_dim)
    a = 1.0
    b = a * math.sqrt(10 ** (rho_db / 10) / float(np.mean(e_lv ** 2)))
    if b * (len(e_lv) - 1) >= a:
        return None
    levels = np.array([s * a + e * b for s in (-1, 1) for e in e_lv])
    lab = np.array([(si << enh_bits_dim) | g for si in (0, 1) for g in gray(enh_bits_dim)])
    order = np.argsort(levels)
    levels, lab = levels[order], lab[order]
    x = levels / math.sqrt(2 * float(np.mean(levels ** 2)))
    rng = np.random.default_rng(seed)
    sigma = math.sqrt(10 ** (-snr_weak / 10) / 2)
    idx = rng.integers(0, len(x), N_MC)
    y = x[idx] + sigma * rng.standard_normal(N_MC)
    ll = -(y[:, None] - x[None, :]) ** 2 / (2 * sigma ** 2)
    w = np.exp(ll - ll.max(axis=1, keepdims=True))
    msb = (lab >> enh_bits_dim) & 1
    p1 = w[:, msb == 1].sum(axis=1) / w.sum(axis=1)
    ps = np.where(msb[idx] == 1, p1, 1 - p1)
    base = 1.0 - float(np.mean(-np.log2(np.clip(ps, 1e-300, 1))))
    # the strong receiver, the base decoded and taken off: the enhancement PAM alone with its
    # share of the symbol's energy
    share = float(np.mean((e_lv * b) ** 2)) / float(np.mean(levels ** 2))
    enh = bmd_rate_1d(e_lv, gray(enh_bits_dim), enh_bits_dim, np.full(len(e_lv), 1 / len(e_lv)),
                      snr_strong + 10 * math.log10(share), np.random.default_rng(seed + 1))
    return 2 * max(base, 0.0), 2 * enh


def best_uniform(snr_db: float) -> float:
    return max(qam_rate(b, snr_db) for b in (1, 2, 4, 6, 8, 10, 12))


def part_hierarchical() -> list[str]:
    lines = ["## 1. Hierarchical modulation vs time sharing", "",
             "Two receivers, SNR per carrier (narrow: 3 kHz SNR + 2.1 dB). The base (the picture's",
             "preview) must reach both; the enhancement (the detail) only the strong one. Time",
             "sharing = today's robust preview then tiles: a fraction t of the cells carries the base",
             "at the best uniform QAM the weak receiver takes, the rest the enhancement at the best",
             "one the strong takes. Hierarchical: every cell carries both (base bit = the quadrant,",
             "QPSK; enhancement = 4- to 1024-QAM inside it), the power split rho swept.",
             "For the same base rate, the enhancement rate each way (bits per cell), and the gain.",
             ""]
    pairs = [(3, 15), (5, 20), (8, 25), (10, 30), (15, 30)]
    lines.append("| weak / strong dB | base bit/cell | time sharing: enh | hierarchical: enh (rho) | gain |")
    lines.append("|---|---|---|---|---|")
    rows = []
    for w, s in pairs:
        cw, cs = best_uniform(w), best_uniform(s)
        # hierarchical frontier over both enhancement sizes and the power split
        frontier = []
        # the enhancement inside the quadrant: 4QAM ... 1024QAM (1-5 bits per dimension)
        for eb in (1, 2, 3, 4, 5):
            for rho in np.arange(-36.0, 0.0, 1.0):
                r = hier_rates(eb, rho, w, s)
                if r is not None:
                    frontier.append((r[0], r[1], eb, rho))
        for base_target in (0.5, 1.0):
            if base_target > cw:
                continue
            t = base_target / cw
            ts_enh = (1 - t) * cs
            cand = [f for f in frontier if f[0] >= base_target]
            if not cand:
                lines.append(f"| {w} / {s} | {base_target} | {ts_enh:.2f} | (base not reached) | - |")
                continue
            b_rate, e_rate, eb, rho = max(cand, key=lambda f: f[1])
            gain = e_rate / ts_enh - 1 if ts_enh > 0 else float("inf")
            lines.append(f"| {w} / {s} | {base_target} | {ts_enh:.2f} | {e_rate:.2f} ({1 << (2 * eb)}QAM, {rho:.0f} dB) | {gain:+.0%} |")
            rows.append((w, s, base_target, ts_enh, e_rate, gain))
    lines.append("")
    return lines, rows


# ------------------------------------------------------------------ part 2: constant envelope

def crest_db(modem: str) -> float:
    """The transmitted signal's peak (99.99th percentile, as sweep.py's --snr-ref peak) over
    its mean power, dB: what a peak-limited radio takes from an OFDM modem. A sine = 3.01."""
    from phonon import measure
    x = measure.transmit_payload(np.random.default_rng(RNG_SEED).bytes(4000), modem)
    x = x[np.abs(x) > 0]
    peak = float(np.quantile(np.abs(x), 0.9999))
    return 10 * math.log10(peak ** 2 / float(np.mean(x ** 2)))


def part_constant_envelope() -> list[str]:
    lines = ["## 2. Constant envelope for FM radios", "",
             "A peak-limited radio (FM deviation) sees the PEAK. Measured thresholds (out/e36/peak.csv:",
             "sweep.py --snr-ref peak, 4000 bytes, 2 trials, 30 ppm, every picture decoded from this",
             "3 kHz SNR up) on the ideal channel and on the FM model (emphasis, limiter, filter).",
             "What a constant-envelope modem (GMSK / CPM / MFSK) could win is its crest: the OFDM",
             "signal's peak-to-mean (crest, measured on the transmitted audio) minus a sine's 3 dB.",
             "That is the MOST, for a CE modem as efficient as the OFDM one at the same rate; above",
             "~1 bit/s/Hz real CE modems are less efficient (they give some of it back).",
             ""]
    path = OUT / "peak.csv"
    if not path.exists():
        return lines + ["(out/e36/peak.csv missing: run the sweep first)", ""], []
    by = {}
    with open(path, newline="") as f:
        for r in csv.DictReader(f):
            by.setdefault(r["modem"], {}).setdefault(r["channel"], []).append(
                (float(r["snr_db"]), float(r["image_ok_rate"])))

    def threshold(pts):
        pts = sorted(pts)
        for snr, okr in pts:
            if okr >= 1.0 and all(o >= 1.0 for s2, o in pts if s2 >= snr):
                return snr
        return None

    lines.append("| modem | ideal (peak) | FM model (peak) | crest | most a CE modem gains |")
    lines.append("|---|---|---|---|---|")
    rows = []
    for modem in ["fsk4", "narrow-bpsk", "narrow-qpsk", "narrow-16qam", "narrow-64qam"]:
        if modem not in by:
            continue
        ti, tf = threshold(by[modem].get("ideal", [])), threshold(by[modem].get("fm", []))
        c = crest_db(modem)
        f = lambda t: f"{t:+.0f} dB" if t is not None else "not reached (<= +24)"
        lines.append(f"| {modem} | {f(ti)} | {f(tf)} | {c:.1f} dB | {max(c - 3.01, 0):.1f} dB |")
        rows.append((modem, ti, tf, c))
    lines.append("")
    return lines, rows


# ------------------------------------------------------------------ part 3: shaping

def shaped_rate(bits: int, snr_db: float) -> tuple[float, float]:
    """The best Maxwell-Boltzmann shaping of square 2^bits-QAM at this SNR: (rate, nu)."""
    best = (qam_rate(bits, snr_db), 0.0)
    k = bits // 2
    lv = pam(k)
    for nu_scaled in np.linspace(0.05, 3.0, 24):
        nu = nu_scaled / np.mean(lv ** 2)      # scale-free: nu relative to the levels' energy
        r = qam_rate(bits, snr_db, nu)
        if r > best[0]:
            best = (r, nu)
    return best


def part_shaping() -> list[str]:
    lines = ["## 3. Probabilistic shaping at the dense modems' rates", "",
             "Net rate per cell = code rate x bits (our defaults: LDPC 2/3 for 16QAM and denser).",
             "The SNR per cell a uniform QAM needs for it (bit-metric decoding) against the best",
             "Maxwell-Boltzmann shaping of the same QAM at the same net rate; Shannon for scale.",
             ""]
    lines.append("| QAM | code rate | net bit/cell | uniform | shaped | gain | Shannon |")
    lines.append("|---|---|---|---|---|---|---|")
    rows = []
    for bits in (4, 6, 8, 10, 12):
        for cr in (2 / 3, 7 / 8):
            target = cr * bits
            u = snr_for_rate(lambda s: qam_rate(bits, s), target, 0, 50)
            sh = snr_for_rate(lambda s: shaped_rate(bits, s)[0], target, 0, 50, tol=0.05)
            shannon = 10 * math.log10(2 ** target - 1)
            lines.append(f"| {1 << bits} | {cr:.3g} | {target:.2f} | {u:.2f} dB | {sh:.2f} dB | {u - sh:.2f} dB | {shannon:.2f} dB |")
            rows.append((1 << bits, cr, target, u, sh, shannon))
    lines.append("")
    return lines, rows


# ------------------------------------------------------------------ part 4: CSS

def noncoherent_orthogonal_rate(m: int, es_n0_db: float, seed: int = RNG_SEED, n: int = 20000) -> float:
    """Mutual information of M-ary orthogonal signalling with noncoherent (energy) detection,
    bits per symbol: LoRa's dechirp + FFT, and MFSK with M tones, are this channel."""
    rng = np.random.default_rng(seed)
    es_n0 = 10 ** (es_n0_db / 10)
    # unit noise per bin; the sent bin carries amplitude sqrt(Es/N0)
    r = (rng.standard_normal((n, m)) + 1j * rng.standard_normal((n, m))) / math.sqrt(2)
    r[:, 0] += math.sqrt(es_n0)
    # log P(k | r) ~ log I0(2 sqrt(Es/N0) |r_k|); log I0 via scipy-free asymptotics
    z = 2 * math.sqrt(es_n0) * np.abs(r)
    log_i0 = np.where(z < 20, np.log(np.i0(np.minimum(z, 20))), z - 0.5 * np.log(2 * np.pi * np.maximum(z, 1e-9)))
    mx = log_i0.max(axis=1, keepdims=True)
    post0 = np.exp(log_i0[:, 0] - mx[:, 0]) / np.exp(log_i0 - mx).sum(axis=1)
    return max(math.log2(m) + float(np.mean(np.log2(np.clip(post0, 1e-300, 1)))), 0.0)


def part_css() -> list[str]:
    lines = ["## 4. Chirp spread spectrum (LoRa-like) for texts below fsk4", "",
             "LoRa's symbol (a chirp, 2^SF positions, dechirp + FFT) is M-ary orthogonal signalling",
             "with noncoherent detection, as MFSK is: in white noise the two need the same SNR; CSS",
             "adds tolerance to a frequency error and a narrowband interferer. The 3 kHz SNR where",
             "an ideal code of rate 1/2 works (MI = SF / 2), the net rate, and a 100-character text",
             "(800 bits). fsk4 (500 bit/s raw, LDPC 7/8) the same way, for scale; measured, fsk4",
             "decodes from about -2 dB.",
             ""]
    lines.append("| mode | band | net bit/s | needs (3 kHz, ideal code) | 100 characters |")
    lines.append("|---|---|---|---|---|")
    rows = []

    def needed_snr3k(m: int, sym_rate: float, rate_bits: float) -> float:
        es = snr_for_rate(lambda s: noncoherent_orthogonal_rate(m, s), rate_bits, -10, 30, tol=0.05)
        # Es/N0 per symbol -> S/N in 3 kHz: S = Es * sym_rate, N = N0 * 3000
        return es + 10 * math.log10(sym_rate / 3000)

    fsk_sym = 250.0
    s = needed_snr3k(4, fsk_sym, 2 * 7 / 8)
    net = fsk_sym * 2 * 7 / 8
    lines.append(f"| fsk4 (ours) | 4 tones | {net:.0f} | {s:+.1f} dB | {800 / net:.1f} s |")
    rows.append(("fsk4", net, s))
    for bw in (500.0, 1000.0):
        for sf in (7, 8, 9, 10):
            m = 1 << sf
            sym_rate = bw / m
            s = needed_snr3k(m, sym_rate, sf / 2)
            net = sym_rate * sf / 2
            lines.append(f"| CSS SF{sf} | {bw:.0f} Hz | {net:.1f} | {s:+.1f} dB | {800 / net:.0f} s |")
            rows.append((f"CSS SF{sf} {bw:.0f} Hz", net, s))
    lines.append("")
    return lines, rows


# ------------------------------------------------------------------ main

def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--part", type=int, choices=[1, 2, 3, 4], default=None)
    args = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    report = ["# E36: other modulations, numbers before code", ""]
    report += self_check()
    parts = {1: part_hierarchical, 2: part_constant_envelope, 3: part_shaping, 4: part_css}
    for k, fn in parts.items():
        if args.part not in (None, k):
            continue
        res = fn()
        report += res[0] if isinstance(res, tuple) else res
        print("\n".join(res[0] if isinstance(res, tuple) else res), flush=True)
    (OUT / ("report.md" if args.part is None else f"report_part{args.part}.md")).write_text(
        "\n".join(report) + "\n", encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
