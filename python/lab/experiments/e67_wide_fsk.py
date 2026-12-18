"""E67: wide-spaced 64-FSK (64 tones 31.25 Hz apart, 128 ms symbols: spacing 4 / T, as
JT65B/C and Q65-B..E) against fsk64 / fsk256 (spacing 1 / T), phone still and moving.

A numpy prototype, NOT the core's receiver: the three signals are built and received here
by the SAME simplified chain, so their DIFFERENCES are fair; the absolute numbers are
checked against the core's (E66: ultra-fsk64 -12.1, ultra-fsk256 -17.1 dB still).

Signal (as PROTOCOL 19.3 / 19.5 apart from the spacing): the short block, one short192
codeword (24 message bytes, 576 bits sent), a seeded random interleaver, SF bits per
symbol MSB first = a Gray label; 4 Costas arrays of 7 symbols (A, B, E, F of mfsk.rs, value
c -> tone floor((2 c + 1) M / 14)), each before a quarter of the data. Tone s at
fc + (s - M / 2) * 2000 / M Hz for every mode: the band is 2000 Hz wide; only the symbol
T = K M / 2000 differs (K = 1: fsk64 32 ms, fsk256 128 ms; K = 4: wfsk64 128 ms).

Receiver: baseband at 4 kHz; sync = the 28 Costas cells over a (time, frequency) grid,
then refined; per symbol a 4x zero-padded spectrum. Variants (all on the same audio):
  track  none = the sync's one offset for the whole block;
         dp   = a per-symbol offset (+-40 Hz), chosen by dynamic programming over the
                symbols (score: the known tone on the Costas symbols, the strongest tone
                on the data, normalised by the noise; penalty C (Hz per symbol)^2 on
                changes; dp-lo / dp-hi: C / 3.3 and C x 4);
         any  = none, and dp if none failed (the LDPC tells which passed);
  metric bin  = the tone's power in one bin of 1 / T;
         sum3 = the sum of its bins at -1 / T, 0, +1 / T (wfsk64 only: its tones are
                4 bins apart): the energy a symbol smeared by Doppler spreads into.
LLRs as mfsk.rs soft_bits (local noise from the median bin, signal from the strongest
tone), with the noncentral chi-square of 2L degrees of freedom for a sum of L bins (L = 1:
ln I0, the core's). LDPC = the core's (phonon_core.ldpc_decode).

    & $py lab/experiments/e67_wide_fsk.py run [--scenarios ultra,ultra_moving] [--trials 40]
        (DESIGN E67: ultra + ultra_moving ~7 min, ssb,fm,hf_moderate,hf_poor ~7 min, 16 cores)
    & $py lab/experiments/e67_wide_fsk.py check     # no noise: every mode and variant decodes

Results: ../out/e67/NAME.csv (one row per mode, scenario, SNR, variant).
"""
import argparse
import csv
import dataclasses
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from scipy import signal as sps
from scipy import special

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from phonon import channel  # noqa: E402
import phonon_core as pc     # noqa: E402

FS, FS4, BAND = 48000, 4000, 2000.0
COSTAS = [(3, 1, 4, 0, 6, 5, 2), (2, 5, 6, 0, 4, 1, 3), (6, 4, 0, 1, 3, 2, 5), (1, 4, 5, 0, 2, 6, 3)]
CODED, MSG = 576, 24          # short192
MESSAGE = bytes(np.random.default_rng(67).integers(0, 256, MSG, dtype=np.uint8))
PERM = np.random.default_rng(670).permutation(CODED)   # air bit i = codeword bit PERM[i]
MOVE = (0.05, 1.0)            # +-5 cm at 1 Hz, as E66 / T9
DP_COST = {"dp": 0.005, "dp-lo": 0.0015, "dp-hi": 0.02}   # penalty per (Hz / symbol)^2


@dataclasses.dataclass(frozen=True)
class Mode:
    name: str
    sf: int
    k: int                    # tone spacing in bins of 1 / T

    @property
    def m(self) -> int:
        return 1 << self.sf

    @property
    def ns(self) -> int:      # samples a symbol at 4 kHz
        return 2 * self.m * self.k

    @property
    def t(self) -> float:
        return self.ns / FS4


MODES = {m.name: m for m in [Mode("fsk64", 6, 1), Mode("fsk256", 8, 1), Mode("wfsk64", 6, 4)]}
VARIANTS = {"fsk64": [("bin", "none"), ("bin", "dp"), ("bin", "dp-lo"), ("bin", "dp-hi")],
            "fsk256": [("bin", "none"), ("bin", "dp")],
            "wfsk64": [("bin", "none"), ("bin", "dp"), ("bin", "dp-lo"), ("bin", "dp-hi"),
                       ("sum3", "none"), ("sum3", "dp")]}

# scenario -> (channel model, carrier of the tones' centre); 30 ppm clock everywhere
SCENARIOS = {
    "ultra": ("ultrasonic", 18500.0, False), "ultra_moving": ("ultrasonic", 18500.0, True),
    "ssb": ("ssb", 1500.0, False), "fm": ("fm", 1500.0, False),
    "hf_moderate": ("hf_moderate", 1500.0, False), "hf_poor": ("hf_poor", 1500.0, False),
}
GRIDS = {  # SNR (dB, 3 kHz, average) per mode
    "fsk64": range(-16, -3), "fsk256": range(-21, -5), "wfsk64": range(-21, -5),
}


def gray(s):
    return s ^ (s >> 1)


def layout(mode: Mode):
    """Symbol kinds: per position either ('c', tone) or ('d', data index)."""
    n = -(-CODED // mode.sf)
    out = []
    for i in range(4):
        out += [("c", (2 * c + 1) * mode.m // 14) for c in COSTAS[i]]
        out += [("d", j) for j in range(n * i // 4, n * (i + 1) // 4)]
    return out, n


def transmit(mode: Mode, fc: float) -> np.ndarray:
    cw = np.unpackbits(np.frombuffer(pc.ldpc_encode(MESSAGE, "short192"), np.uint8))
    lay, n = layout(mode)
    air = np.zeros(n * mode.sf, np.uint8)
    air[:CODED] = cw[PERM]
    labels = air.reshape(n, mode.sf) @ (1 << np.arange(mode.sf - 1, -1, -1))
    inv = np.empty(mode.m, int)
    inv[gray(np.arange(mode.m))] = np.arange(mode.m)
    tones = [v if k == "c" else inv[labels[v]] for k, v in lay]
    sym = int(round(mode.t * FS))
    t = np.arange(sym) / FS
    x = np.concatenate([np.cos(2 * np.pi * (fc + (s - mode.m / 2) * BAND / mode.m) * t) for s in tones])
    r = FS // 1000      # 1 ms raised-cosine fades
    w = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / r)
    x[:r] *= w
    x[-r:] *= w[::-1]
    return x


def baseband(y: np.ndarray, fc: float) -> np.ndarray:
    z = y * np.exp(-2j * np.pi * fc * np.arange(len(y)) / FS)
    return sps.resample_poly(z, 1, FS // FS4)


def spectra(z4, mode: Mode, starts, offset_hz, pad: int) -> np.ndarray:
    """|FFT|^2 (pad x zero-padded, fftshifted: bin 0 = DC at index pad * ns / 2) of the
    symbols starting at the given baseband samples, derotated by offset_hz."""
    ns = mode.ns
    idx = np.asarray(starts, int)[:, None] + np.arange(ns)[None, :]
    ok = (idx >= 0) & (idx < len(z4))
    seg = np.where(ok, z4[np.clip(idx, 0, len(z4) - 1)], 0)
    seg = seg * np.exp(-2j * np.pi * offset_hz * np.arange(ns) / FS4)[None, :]
    return np.abs(np.fft.fftshift(np.fft.fft(seg, pad * ns, axis=1), axes=1)) ** 2


def tone_bin(mode: Mode, s, pad: int):
    """Index of tone s's centre in a spectra(pad) row."""
    return pad * mode.ns // 2 + (np.asarray(s) - mode.m // 2) * mode.k * pad


def sync(z4, mode: Mode):
    """Block start (baseband sample) and offset (Hz) from the 28 Costas cells."""
    lay, _ = layout(mode)
    cells = [(p, v) for p, (k, v) in enumerate(lay) if k == "c"]
    hop = mode.ns // 4
    nframes = (len(z4) - mode.ns) // hop
    sp = spectra(z4, mode, np.arange(nframes) * hop, 0.0, 2)
    sp /= np.median(sp, axis=1, keepdims=True)
    width = [0] if mode.k == 1 else [-2, -1, 0, 1, 2]       # half-bins summed per cell
    rng = int(np.ceil(60.0 * 2 * mode.t))                     # +-60 Hz in half-bins
    offs = np.arange(-rng, rng + 1)
    span = 4 * (len(lay) - 1)
    nj = nframes - span
    score = np.zeros((nj, len(offs)))
    for p, v in cells:
        b = tone_bin(mode, v, 2)
        for w in width:
            score += sp[4 * p: 4 * p + nj][:, b + offs + w]
    j, o = np.unravel_index(np.argmax(score), score.shape)
    start, off = j * hop, offs[o] / (2 * mode.t)
    # refine: time in ns / 32, frequency in 1 / (8 T) over +-K / 2 bins (the coarse
    # search summed K + 1 half-bins a cell, so a wide-spaced mode can be a bin off), on
    # the tone's own bin only
    cs = np.array([p for p, _ in cells])
    ct = np.array([v for _, v in cells])
    best = (-1.0, start, off)
    for dt in range(-mode.ns // 8, mode.ns // 8 + 1, max(1, mode.ns // 32)):
        for df in np.arange(-4 * mode.k, 4 * mode.k + 1) / (8 * mode.t):
            g = spectra(z4, mode, start + dt + cs * mode.ns, off + df, 1)
            e = g[np.arange(len(cs)), tone_bin(mode, ct, 1)].sum()
            if e > best[0]:
                best = (e, start + dt, off + df)
    return best[1], best[2]


def rolling(x, w, f):
    w = max(1, min(w, len(x))) | 1
    h = w // 2
    xp = np.pad(x, h, mode="edge")
    return np.array([f(xp[i: i + w]) for i in range(len(x))])


def receive(y, mode: Mode, fc: float, variants) -> dict:
    z4 = baseband(y, fc)
    start, off = sync(z4, mode)
    lay, n = layout(mode)
    pad = 4
    g = spectra(z4, mode, start + np.arange(len(lay)) * mode.ns, off, pad)
    lo, hi = tone_bin(mode, 0, pad) - 2 * pad, tone_bin(mode, mode.m - 1, pad) + 2 * pad
    noise = np.median(g[:, lo:hi:pad], axis=1) / np.log(2)    # independent bins only
    noise = rolling(noise, int(round(2.0 / mode.t)) | 9, np.median)
    df_hz = 1.0 / (pad * mode.t)                              # Hz per spectrum index
    dmax = int(np.ceil(40.0 / df_hz))   # +-40 Hz: the sync may sit on a Doppler peak (+-17)
    ds = np.arange(-dmax, dmax + 1)
    tb = tone_bin(mode, np.arange(mode.m), pad)
    kind = np.array([k == "c" for k, _ in lay])
    known = np.array([v if k == "c" else 0 for k, v in lay])
    out = {}
    for metric, track in variants:
        shifts = [0] if metric == "bin" else [-pad, 0, pad]
        nl = len(shifts)
        # stat[p, d, s]: tone s of symbol p at offset ds[d]
        idx = tb[None, :] + ds[:, None]
        stat = sum(g[:, idx + sh] for sh in shifts)
        if track.startswith("dp"):
            # (stat[arange, :, known] is p x d: symbol p's known tone at every offset)
            sc = np.where(kind[:, None], stat[np.arange(len(lay)), :, known],
                          stat.max(axis=2)) / noise[:, None]
            cost = DP_COST[track] * ((ds[:, None] - ds[None, :]) * df_hz) ** 2
            acc = sc[0].copy()
            back = np.zeros((len(lay), len(ds)), int)
            for p in range(1, len(lay)):
                tot = acc[None, :] - cost              # [d_now, d_prev]
                back[p] = np.argmax(tot, axis=1)
                acc = tot[np.arange(len(ds)), back[p]] + sc[p]
            path = np.zeros(len(lay), int)
            path[-1] = np.argmax(acc)
            for p in range(len(lay) - 1, 0, -1):
                path[p - 1] = back[p, path[p]]
        else:
            path = np.full(len(lay), dmax)
        pw = stat[np.arange(len(lay)), path, :][~kind]           # data rows, n x M
        nz = noise[~kind]
        sig = np.maximum(pw.max(axis=1) - nl * nz, 0.01 * nz)
        a = rolling(sig, int(round(0.25 / mode.t)), np.mean)
        x = 2 * np.sqrt(a[:, None] * pw) / nz[:, None]
        ll = np.log(special.ive(nl - 1, x) + 1e-300) + x - 0.5 * (nl - 1) * np.log(np.maximum(pw, 1e-300))
        llr = bit_llrs(ll, mode.sf)[:CODED]
        cw = np.empty(CODED)
        cw[PERM] = np.clip(llr, -50, 50)
        # the binding takes only a multiple of 2040 LLRs (its check uses ldpc::N, not the
        # code's length): pad with 84 sure all-zero codewords, 85 x 576 = 24 x 2040
        batch = np.concatenate([cw, np.full(CODED * 84, 30.0)])
        out[f"{metric}/{track}"] = pc.ldpc_decode(list(batch), "short192")[0] == MESSAGE
    # "any": decode without and with the tracker, keep what passes (the LDPC / CRC tells)
    for metric in {m for m, _ in variants}:
        if f"{metric}/none" in out and f"{metric}/dp" in out:
            out[f"{metric}/any"] = out[f"{metric}/none"] or out[f"{metric}/dp"]
    return out


def bit_llrs(ll, sf):
    labels = gray(np.arange(1 << sf))
    res = np.empty((ll.shape[0], sf))
    for b in range(sf):
        one = ((labels >> (sf - 1 - b)) & 1).astype(bool)
        res[:, b] = special.logsumexp(ll[:, ~one], axis=1) - special.logsumexp(ll[:, one], axis=1)
    return res.reshape(-1)


def model_of(scn: str):
    name, fc, moving = SCENARIOS[scn]
    m = dataclasses.replace(channel.MODELS[name], clock_ppm=30)
    return (dataclasses.replace(m, moving_source=MOVE) if moving else m), fc


def point(mode_name: str, scn: str, snr, trials: int) -> list[dict]:
    mode = MODES[mode_name]
    model, fc = model_of(scn)
    x = transmit(mode, fc)
    x = np.concatenate([np.zeros(FS), x, np.zeros(FS)])
    ok = {}
    for t in range(trials):
        rng = np.random.default_rng([67, int(round((snr if snr is not None else 99) * 10)) + 1000, t,
                                     list(SCENARIOS).index(scn)])
        y = channel.simulate(x, model, FS, snr, rng)
        for k, v in receive(y, mode, fc, VARIANTS[mode_name]).items():
            ok[k] = ok.get(k, 0) + v
    return [dict(mode=mode_name, scenario=scn, snr=snr, variant=k, ok=v, trials=trials,
                 airtime=round(len(x) / FS - 2, 2)) for k, v in ok.items()]


def run(plan, out: Path) -> None:
    rows = []
    t0 = time.time()
    with ProcessPoolExecutor() as pool:
        for r in pool.map(point, *zip(*plan)):
            for row in r:
                print(row, flush=True)
            rows += r
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    print(f"-> {out} ({time.time() - t0:.0f} s)")
    summary(rows)


def summary(rows) -> None:
    """SNR at 90 %, interpolated between grid points (as E66)."""
    keys = sorted({(r["scenario"], r["mode"], r["variant"]) for r in rows})
    for scn, mode, var in keys:
        pts = sorted((r["snr"], r["ok"] / r["trials"]) for r in rows
                     if (r["scenario"], r["mode"], r["variant"]) == (scn, mode, var))
        th = None
        for (s0, p0), (s1, p1) in zip(pts[::-1][1:], pts[::-1]):   # from the top down
            if p1 >= 0.9 > p0:
                th = s0 + (0.9 - p0) / (p1 - p0) * (s1 - s0)
                break
        if th is None and pts and pts[0][1] >= 0.9:
            th = f"<= {pts[0][0]}"
        print(f"{scn:13s} {mode:7s} {var:10s} 90 % at {th if th is not None else 'not reached'}")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("what", choices=["run", "check"])
    ap.add_argument("--scenarios", default="ultra,ultra_moving")
    ap.add_argument("--modes", default=",".join(MODES))
    ap.add_argument("--trials", type=int, default=20)
    ap.add_argument("--out", type=Path)
    a = ap.parse_args()
    scns, modes = a.scenarios.split(","), a.modes.split(",")
    if a.what == "check":
        for scn in scns:
            for m in modes:
                for r in point(m, scn, None, 1):
                    print(scn, m, r["variant"], "OK" if r["ok"] else "FAIL", f"{r['airtime']} s")
        return 0
    # fading HF needs more SNR: its grid goes 8 dB higher
    plan = [(m, s, float(v), a.trials) for s in scns for m in modes
            for v in range(GRIDS[m].start, GRIDS[m].stop + (8 if s.startswith("hf") else 0))]
    print(f"{len(plan)} points x {a.trials} trials")
    run(plan, a.out or Path("../out/e67/run.csv"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
