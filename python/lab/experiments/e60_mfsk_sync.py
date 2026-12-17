"""E60: M-FSK family, stage 2a: real sync at the data's threshold (ROADMAP 4, DESIGN E59 stage 2).

E59 measured M-FSK + ldpc12 with genie sync (known timing, frequency, per-packet noise level).
This experiment replaces the genie with a real receiver and asks: how much of the threshold
is lost to sync, and how often does the sync fire on noise or on the live corpus?

Frame (one block = one ldpc12 codeword, 2040 coded bits = N symbols of SF bits):

    | Costas A (7 sym) | data N//2 | Costas B (7 sym) | data N - N//2 |

- The Costas arrays are made of the mode's OWN symbols (T = M / B), so their energy grows
  with SF like the data's: at the data threshold every symbol has Es/N0 ~ 8-11 dB for all SF,
  and 14 sync symbols give ~20 dB. Pattern A is FT8's (3,1,4,0,6,5,2), B its time reverse
  (also a Costas array): the two are told apart, so a receiver that hears only B knows where
  it is. Their 7 tones are spread over the whole band (tone index (c + 0.5) * M / 7): a
  frequency-selective fade does not take them all.
- Header option H2 (agreed 2026-12-17): the segment header travels inside the codeword, so
  it has the data's threshold by construction; the preamble's pattern (and its symbol
  length) names the mode, fec (ldpc12) and depth (1) are fixed, so the block length is known
  without a header. Here every block carries a random 127-byte payload: "decoded" = header
  and data both arrived.

Receiver (`receive`):
1. coarse: |STFT|^2 at T/4 hops and half-bin steps, each frame divided by its median (noise
   level, robust to the one tone present); score J(t, f) = sum of the 14 Costas cells
   (A at t, B at t + D), offsets +-300 Hz; the best (t, f) over the whole recording.
2. fine: A and B each refined on their own (time T/32 steps, frequency 1/32 bin): two
   anchors. Symbol times are interpolated between them (this absorbs the clock error),
   the frequency is a line through them (this absorbs a linear drift).
3. demodulation as E59 (one FFT per symbol, the M tone bins), soft bits (noncoherent ML) with
   either the whole block's signal and noise level ("block", as E59) or local ones ("local":
   the noise from the median of each symbol's M bins smoothed over ~2 s, the signal from the
   strongest bin smoothed over ~0.25 s: fading changes the signal, not the noise).

Variants on the SAME received signal: genie (E59's sync, block levels), real_block,
real_local. Channels as E59 plus impairments: clock 30 ppm on all; on the SSB / HF ones a
random tuning offset (+-200 Hz) and a drift (DRIFT_HZ_PER_MIN) instead of ssb's fixed 20 Hz.

Run from python/ (results in ../out/e60/):
  & $py lab/experiments/e60_mfsk_sync.py theory          # SER vs theory, rect and GFSK; sync accuracy
  & $py lab/experiments/e60_mfsk_sync.py run [--quick] [--shape gauss2]   # thresholds
  & $py lab/experiments/e60_mfsk_sync.py noise [hours]   # false sync on white noise
  & $py lab/experiments/e60_mfsk_sync.py corpus          # false sync on the live recordings
  & $py lab/experiments/e60_mfsk_sync.py spectrum        # GFSK vs rect: splatter
  & $py lab/experiments/e60_mfsk_sync.py scores --arrays 4   # the true frame's score at threshold
"""
import glob
import sys
import time
import zlib
from dataclasses import replace
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from scipy.signal import resample_poly
from scipy.special import i0e, logsumexp

sys.path.insert(0, ".")
sys.path.insert(0, str(Path(__file__).parent))
from phonon import channel  # noqa: E402
import e59_chirp as e59     # noqa: E402  (Gray labels, ldpc12 bit interleaver, theory_ser)

FS = 8000                 # audio rate of the experiment (as E59)
B = 2000.0                # tone band, Hz: 500-2500
FC = 1500.0
FS4 = 4000                # complex baseband rate after decimation (2 B: nothing at the band edge lost)
COSTAS_A = (3, 1, 4, 0, 6, 5, 2)
COSTAS_B = COSTAS_A[::-1]
K = len(COSTAS_A)
SEARCH_HZ = 300.0         # offset search range (as today's preamble)
OFFSET_HZ = 200.0         # random tuning offset on SSB / HF channels (uniform +-)
DRIFT_HZ_PER_MIN = 1.0    # linear drift on SSB / HF channels (random sign)
PPM = 30.0
PAYLOAD = 127
OUT = Path("../out/e60")

# E59's genie thresholds (mfsk, dB): the grid of `run` starts 2 dB below them.
E59 = {4: (-6, -3, -6, 0, -2, -1, 2), 6: (-11, -8, -11, -5, -8, -7, -7),
       8: (-16, -13, -16, -13, -13, -13, -12), 10: (-21, -17, -22, -18, -18, -18, -17)}
CHANNELS = ("ideal", "fm", "ssb", "hf_good", "hf_moderate", "hf_poor", "hf_disturbed")
RADIO_OFFSET = {"ssb", "hf_good", "hf_moderate", "hf_poor", "hf_disturbed"}


# ---------------------------------------------------------------- frame and modulator


def costas_tones(pattern, m: int) -> np.ndarray:
    return np.array([int((c + 0.5) * m / K) for c in pattern])


def n_data(sf: int) -> int:
    return -(-2040 // sf)


N_ARRAYS = 2    # Costas arrays per block (A, B, A, B, ...), each followed by a data chunk; --arrays


def layout(sf: int):
    """[(pattern, first symbol)] of the arrays and the frame positions of the data symbols."""
    n = n_data(sf)
    cuts = [n * i // N_ARRAYS for i in range(N_ARRAYS + 1)]
    arrays, data, p = [], [], 0
    for i in range(N_ARRAYS):
        arrays.append((COSTAS_A if i % 2 == 0 else COSTAS_B, p))
        p += K
        data.extend(range(p, p + cuts[i + 1] - cuts[i]))
        p += cuts[i + 1] - cuts[i]
    return arrays, np.array(data)


def frame_symbols(data: np.ndarray, sf: int) -> np.ndarray:
    m = 1 << sf
    arrays, pos = layout(sf)
    out = np.zeros(len(pos) + K * len(arrays), dtype=np.int64)
    out[pos] = data
    for pat, p0 in arrays:
        out[p0:p0 + K] = costas_tones(pat, m)
    return out


def modulate(sym: np.ndarray, sf: int, shape: str = "rect") -> np.ndarray:
    """Real audio of power 1, continuous phase. Tone s at FC + (s - M/2) B / M.

    The phase is the running sum of the per-sample frequency (exact for tones: a symbol
    advances the phase by a whole number of turns relative to FC's). GFSK ("gaussN"): the
    frequency steps are smoothed by a Gaussian of bandwidth-time product N (FT8: 2), which
    narrows the spectrum's skirts; the cost is a little energy leaking between symbols."""
    m = 1 << sf
    ns = m * FS // int(B)                          # audio samples per symbol
    f = np.repeat((sym - m / 2) * B / m, ns)
    if shape.startswith("gauss"):
        bt = float(shape[5:])
        sigma = np.sqrt(np.log(2)) / (2 * np.pi * bt) * ns   # in samples (T = ns)
        t = np.arange(-int(4 * sigma), int(4 * sigma) + 1)
        g = np.exp(-t * t / (2 * sigma * sigma))
        f = np.convolve(np.pad(f, len(t) // 2, mode="edge"), g / g.sum(), mode="valid")
    phase = 2 * np.pi * np.cumsum(FC + f) / FS
    return np.sqrt(2) * np.cos(phase)


def offset_drift(x: np.ndarray, f0: float, hz_per_s: float) -> np.ndarray:
    """Shift by f0 + hz_per_s * t (an SSB radio's tuning offset and its drift)."""
    from scipy.signal import hilbert
    t = np.arange(len(x)) / FS
    return np.real(hilbert(x) * np.exp(2j * np.pi * (f0 * t + 0.5 * hz_per_s * t * t)))


# ---------------------------------------------------------------- receiver


def baseband(y: np.ndarray) -> np.ndarray:
    t = np.arange(len(y)) / FS
    return resample_poly(y * np.exp(-2j * np.pi * FC * t), 1, FS // FS4)


CELL_CAP = 20.0     # a cell counts at most 13 dB above the noise (E60 corpus: see stft_power)


def stft_power(z4: np.ndarray, sf: int) -> np.ndarray:
    """|FFT|^2 of one-symbol windows (L = 2M samples at 4 kHz), hop L/4, FFT 2L (half-bin
    steps), centre frequency at index L, divided by a noise reference and capped.

    The reference is the LARGEST of three (E60, live corpus: with the frame's median alone
    the detector fired on every block of 7.45 h of real recordings, scores up to 2e5):
    - the frame's median over +-1100 Hz: a broadband burst (speech, a click) lifts it;
    - each bin's median over ~2 s: a steady tone (fsk4, an OFDM pilot, a lead-in, hum) lifts
      its own bin (an M-FSK tone sits in a bin for one symbol in M, so its own median stays
      at the noise);
    - a floor 30 dB under the recording's typical frame median: digital silence or a
      filtered-out band, where both medians are ~0 and any speck looked enormous.
    Then each cell is capped (CELL_CAP): a few very strong cells (speech harmonics, a burst
    of data on a fading peak) cannot make a score alone."""
    m = 1 << sf
    L = 2 * m
    hop = L // 4
    nf = (len(z4) - L) // hop + 1
    if nf <= 0:
        return np.zeros((0, 2 * L))
    idx = np.arange(nf)[:, None] * hop + np.arange(L)[None, :]
    p = np.abs(np.fft.fftshift(np.fft.fft(z4[idx], 2 * L, axis=1), axes=1)) ** 2
    lo, hi = L - int(1.1 * m), L + int(1.1 * m)
    frame = np.median(p[:, lo:hi], axis=1, keepdims=True)
    blk = max(16, int(round(2.0 / (m / B) * 4)))          # frames in ~2 s (4 frames a symbol)
    nb = -(-nf // blk)
    padded = np.concatenate([p, np.repeat(p[-1:], nb * blk - nf, axis=0)])
    col = np.median(padded.reshape(nb, blk, -1), axis=1)  # (blocks, bins)
    col = np.repeat(col, blk, axis=0)[:nf]
    floor = 1e-3 * max(float(np.median(frame)), 1e-30)
    ref = np.maximum(np.maximum(frame, col), floor)
    return np.minimum(p / ref, CELL_CAP)


def costas_score(pn: np.ndarray, sf: int) -> tuple[np.ndarray, int]:
    """J(frame, offset): every array's cells (at its place after the frame), normalised so that noise
    alone averages 1 per cell (a median-normalised exponential has mean 1 / ln 2).
    Returns (score[frames, offsets], nu_max); offset index i = nu + nu_max half-bins."""
    m = 1 << sf
    L = 2 * m
    nu = int(np.ceil(SEARCH_HZ / (B / m / 2)))
    arrays, _ = layout(sf)
    nv = len(pn) - 4 * (arrays[-1][1] + K)
    if nv <= 0:
        return np.zeros((0, 2 * nu + 1)), nu
    j = np.zeros((nv, 2 * nu + 1))
    for pat, p0 in arrays:
        t0 = 4 * p0
        for k, s in enumerate(costas_tones(pat, m)):
            c = L + 2 * (s - m // 2)
            j += pn[t0 + 4 * k: t0 + 4 * k + nv, c - nu: c + nu + 1]
    return j * np.log(2) / (len(arrays) * K), nu


def refine(z4: np.ndarray, t0: int, f0: float, pattern, sf: int) -> tuple[float, float, float]:
    """Best (start sample at 4 kHz, offset Hz) near (t0, f0) for one Costas array: time in
    T/32 steps over +-T/4, frequency in 1/32-bin steps over +-1 bin; the energy as well."""
    m = 1 << sf
    L = 2 * m
    bin_hz = B / m
    tones = (costas_tones(pattern, m) - m / 2) * bin_hz
    n = np.arange(L)
    fg = f0 + np.linspace(-bin_hz, bin_hz, 65)
    w = np.exp(-2j * np.pi * fg[:, None] * n[None, :] / FS4)          # (G, L)
    best = (-1.0, t0, f0)
    step = max(1, L // 32)
    for t in range(t0 - L // 4, t0 + L // 4 + 1, step):
        if t < 0 or t + K * L > len(z4):
            continue
        seg = z4[t + np.arange(K)[:, None] * L + n[None, :]]           # (K, L)
        seg = seg * np.exp(-2j * np.pi * tones[:, None] * n[None, :] / FS4)
        e = (np.abs(seg @ w.T) ** 2).sum(axis=0)                        # (G,)
        g = int(np.argmax(e))
        if e[g] > best[0]:
            best = (float(e[g]), t, float(fg[g]))
    return best[1], best[2], best[0]


def symbol_powers(z4, sf, t_of, f_of, positions) -> np.ndarray:
    """(len(positions), M) tone powers; t_of / f_of give each frame position's start sample
    and offset (interpolated between the anchors)."""
    m = 1 << sf
    L = 2 * m
    n = np.arange(L)
    starts = np.clip(np.round(t_of(positions)).astype(int), 0, len(z4) - L)
    seg = z4[starts[:, None] + n[None, :]] * np.exp(-2j * np.pi * f_of(positions)[:, None] * n[None, :] / FS4)
    k = np.arange(m) - m // 2
    return np.abs(np.fft.fft(seg, axis=1)[:, k % L]) ** 2


def rolling(x: np.ndarray, w: int, fn) -> np.ndarray:
    w = max(1, min(w, len(x)) | 1)
    pad = np.pad(x, w // 2, mode="edge")
    win = np.lib.stride_tricks.sliding_window_view(pad, w)
    return fn(win, axis=1)


def soft_bits(power: np.ndarray, sf: int, est: str) -> np.ndarray:
    """Bit LLRs (positive = 0), noncoherent ML per symbol as E59, with block or local levels."""
    m = 1 << sf
    T = m / B
    if est == "block":
        s2 = np.full(len(power), np.median(power) / np.log(2))
        a2 = np.full(len(power), max(power.sum(axis=1).mean() - m * s2[0], 1e-12 * s2[0]))
    else:
        s2 = rolling(np.median(power, axis=1) / np.log(2), int(round(2.0 / T)) | 9, np.median)
        a2 = rolling(np.maximum(power.max(axis=1) - s2, 0.01 * s2), int(round(0.25 / T)), np.mean)
    x = 2 * np.sqrt(a2[:, None] * power) / s2[:, None]
    ll = np.log(i0e(x)) + x
    labels = e59.gray(np.arange(m))
    llr = np.empty((len(power), sf))
    for b in range(sf):
        one = ((labels >> (sf - 1 - b)) & 1).astype(bool)
        llr[:, b] = logsumexp(ll[:, ~one], axis=1) - logsumexp(ll[:, one], axis=1)
    return llr.ravel()


def decode(power: np.ndarray, sf: int, est: str) -> bytes | None:
    import phonon_core as core
    llr = np.clip(soft_bits(power, sf, est)[:2040], -50, 50)
    cw = np.empty(2040)
    cw[e59._PERM] = llr
    return core.ldpc_decode(cw.tolist(), "ldpc12")[0]


N_CAND = 8   # candidates tried per block, best score first (the codeword's check confirms)


def receive(z4: np.ndarray, sf: int, n_cand: int = N_CAND):
    """The real receiver: up to n_cand candidates [(anchors (tA, fA, tB, fB), score)], best
    first. More than one because the DATA can mimic the Costas cells: on a fading channel
    some data symbols are strong and a few of them in the right places can outscore a sync
    that sits in a fade (E60: SF6 hf_moderate lost 3-4 blocks in 10 to that with one
    candidate). Candidates are at least one symbol apart; a wrong one costs one LDPC decode."""
    m = 1 << sf
    L = 2 * m
    pn = stft_power(z4, sf)
    j, nu = costas_score(pn, sf)
    if j.size == 0:
        return []
    best_o = np.argmax(j, axis=1)
    best = j[np.arange(len(j)), best_o]
    order = np.argsort(best)[::-1]
    picked = []
    for fr in order:
        if all(abs(int(fr) - q) >= 4 for q in picked):
            picked.append(int(fr))
            if len(picked) == n_cand:
                break
    arrays, _ = layout(sf)
    out = []
    for fr in picked:
        t0, f0 = fr * (L // 4), (best_o[fr] - nu) * B / m / 2
        est = [refine(z4, t0 + p0 * L, f0, pat, sf) for pat, p0 in arrays]
        out.append((fit_anchors(est, arrays, sf), float(best[fr])))
    return out


MAX_DRIFT_HZ_PER_S = 3.0 / 60   # a radio drifting faster is out of scope (and SF10 would suffer)
MAX_PPM = 200.0


def fit_anchors(est, arrays, sf):
    """Time and offset of the frame as lines over the frame position p, from every array's
    (start, offset, energy). Weighted by energy (an array in a fade says little), slopes
    clamped to what radios do: a lone noisy anchor cannot tilt the line (E60: SF6 hf_moderate,
    two anchors 9 Hz apart in 11 s)."""
    m = 1 << sf
    L = 2 * m
    t = np.array([e[0] for e in est], float)
    f = np.array([e[1] for e in est])
    w = np.array([e[2] for e in est])
    w = w / w.sum()
    p = np.array([p0 for _, p0 in arrays], float)
    pc = p + (K - 1) / 2
    if len(est) == 1:
        return (t[0], 0.0, f[0], 0.0)

    def line(x, y, lo, hi):
        xm, ym = (w * x).sum(), (w * y).sum()
        b = (w * (x - xm) * (y - ym)).sum() / max((w * (x - xm) ** 2).sum(), 1e-12)
        b = min(max(b, lo), hi)
        return ym - b * xm, b
    ta, tb = line(p, t, L * (1 - MAX_PPM * 1e-6), L * (1 + MAX_PPM * 1e-6))
    t_sym = m / B
    fa, fb = line(pc, f, -MAX_DRIFT_HZ_PER_S * t_sym, MAX_DRIFT_HZ_PER_S * t_sym)
    return (ta, tb, fa, fb)      # t(p) = ta + tb p, f(p) = fa + fb p


def demod(z4, sf, anchors, est) -> bytes | None:
    ta, tb, fa, fb = anchors
    _, pos = layout(sf)
    return decode(symbol_powers(z4, sf, lambda p: ta + tb * p, lambda p: fa + fb * p, pos), sf, est)


# ---------------------------------------------------------------- one trial


def model_for(ch: str):
    m = channel.MODELS[ch]
    return replace(m, freq_offset_hz=0.0, clock_ppm=PPM)


def trial(sf: int, ch: str, snr: float, seed: int, shape: str = "rect") -> dict:
    rng = np.random.default_rng(seed)
    m = 1 << sf
    L = 2 * m
    payload = rng.bytes(PAYLOAD)
    sym = frame_symbols(e59.ldpc_encode(payload, sf), sf)
    lead = int(rng.uniform(1.0, 2.0) * FS)
    x = np.concatenate([np.zeros(lead), modulate(sym, sf, shape), np.zeros(FS)])
    f0, drift = 0.0, 0.0
    if ch in RADIO_OFFSET:
        f0 = rng.uniform(-OFFSET_HZ, OFFSET_HZ)
        drift = rng.choice([-1, 1]) * DRIFT_HZ_PER_MIN / 60
        x = offset_drift(x, f0, drift)
    y = channel.simulate(x, model_for(ch), FS, snr, rng)
    z4 = baseband(y)
    out = {"snr": snr}

    # genie: true start (lead + the channel's delay, E59's xcorr), true offset and drift
    y0 = offset_drift(y, -f0, -drift) if ch in RADIO_OFFSET else y
    delay = e59.genie_delay(x if not f0 else offset_drift(x, -f0, -drift), y0)
    r = 1 / (1 + PPM * 1e-6)
    tA = (lead + delay) * r / (FS // FS4)
    ns = m * FS4 // int(B)

    def g_t(p):
        return tA + p * ns * r

    def g_f(p):
        t = (lead + delay + (p + 0.5) * m * FS / B) / FS
        return f0 + drift * t
    out["genie"] = decode(symbol_powers(z4, sf, g_t, g_f, layout(sf)[1]), sf, "block") == payload

    cands = receive(z4, sf)
    out["score"] = cands[0][1] if cands else 0.0
    ok_at = [abs(a[0] - tA) < L / 4 for a, _ in cands]
    out["sync_ok"] = bool(ok_at and ok_at[0])
    out["rank"] = ok_at.index(True) if any(ok_at) else -1     # where the true frame was
    for est in ("block", "local"):
        out["real_" + est] = False
        for a, _ in cands:                                   # first that decodes wins
            if demod(z4, sf, a, est) == payload:
                out["real_" + est] = True
                break
    if cands:
        a = cands[0][0]
        out["dt_sym"] = (a[0] - tA) / L
        out["df_bin"] = (a[2] + a[3] * (K - 1) / 2 - g_f((K - 1) / 2)) / (B / m)
    return out


VARIANTS = ("genie", "real_block", "real_local")


def point(args):
    global N_ARRAYS
    sf, ch, snr, n, shape, N_ARRAYS = args
    seed0 = zlib.crc32(f"e60 {sf} {ch} {snr}".encode()) % 100000 * 1000
    rs = [trial(sf, ch, snr, seed0 + k, shape) for k in range(n)]
    return sf, ch, snr, rs


# ---------------------------------------------------------------- modes


def run(quick: bool, shape: str):
    sfs = [6, 8] if quick else [4, 6, 8, 10]
    chs = ["ideal", "ssb", "hf_moderate"] if quick else list(CHANNELS)
    n = 10 if quick else 20
    OUT.mkdir(parents=True, exist_ok=True)
    log = open(OUT / f"run_{shape}_a{N_ARRAYS}{'_quick' if quick else ''}.txt", "w")

    def say(s):
        print(s, flush=True)
        log.write(s + "\n")
        log.flush()
    say(f"E60 run: shape {shape}, {N_ARRAYS} Costas arrays, {n} blocks a point, clock {PPM} ppm, SSB/HF offset +-{OFFSET_HZ} Hz "
        f"drift {DRIFT_HZ_PER_MIN} Hz/min")
    t0 = time.time()
    # every (sf, ch) walks up from E59's threshold - 2 dB until all variants pass twice
    state = {(sf, ch): {"next": E59[sf][CHANNELS.index(ch)] - 2.0, "res": {}, "done": False}
             for sf in sfs for ch in chs}
    with Pool(15) as pool:
        while not all(s["done"] for s in state.values()):
            jobs = [(sf, ch, s["next"], n, shape, N_ARRAYS) for (sf, ch), s in state.items() if not s["done"]]
            for sf, ch, snr, rs in pool.imap_unordered(point, jobs):
                s = state[(sf, ch)]
                s["res"][snr] = rs
                ok = {v: sum(r[v] for r in rs) >= 0.9 * n for v in VARIANTS}
                sy = np.mean([r["sync_ok"] for r in rs])
                sc = np.median([r["score"] for r in rs])
                rk = max(r["rank"] for r in rs)
                say(f"  SF{sf:2d} {ch:13s} {snr:6.1f}  " + " ".join(
                    f"{v}={sum(r[v] for r in rs):2d}" for v in VARIANTS) + f"  sync_ok={sy:.2f} worst_rank={rk} score_med={sc:.1f}")
                passed = [all(sum(r[v] for r in s["res"][x]) >= 0.9 * n for v in VARIANTS) for x in sorted(s["res"])]
                if (len(passed) >= 2 and passed[-1] and passed[-2]) or snr >= E59[sf][CHANNELS.index(ch)] + 12:
                    s["done"] = True
                s["next"] = snr + 1.0
    say(f"\n{time.time() - t0:.0f} s. SNR (dB, 3 kHz) from which >= 90 % of {n} blocks decode "
        f"(and every higher point); E59 = genie without the impairments")
    say(f"{'SF':>3} {'channel':13} {'E59':>5} " + " ".join(f"{v:>10}" for v in VARIANTS))
    for (sf, ch), s in sorted(state.items()):
        cells = []
        for v in VARIANTS:
            pts = sorted(s["res"])
            best = None
            for x in reversed(pts):
                if sum(r[v] for r in s["res"][x]) >= 0.9 * n:
                    best = x
                else:
                    break
            cells.append(f"{best if best is not None else 'never':>10}")
        say(f"{sf:3d} {ch:13} {E59[sf][CHANNELS.index(ch)]:5d} " + " ".join(cells))


def theory():
    print("SER on AWGN, genie timing: measured (rect / gauss2 / gauss1) vs theory")
    for sf, snr in [(4, -4), (6, -9), (8, -14), (10, -19)]:
        m = 1 << sf
        rng = np.random.default_rng(60)
        n_sym = max(300, 200000 // m)
        sym = rng.integers(0, m, n_sym)
        cells = []
        for shape in ("rect", "gauss2", "gauss1"):
            x = np.concatenate([np.zeros(FS), modulate(sym, sf, shape), np.zeros(FS)])
            y = channel.simulate(x, channel.MODELS["ideal"], FS, snr, np.random.default_rng(1))
            z4 = baseband(y)
            ns = m * FS4 // int(B)
            p = symbol_powers(z4, sf, lambda q: FS4 + q * ns, lambda q: 0 * q, np.arange(n_sym))
            cells.append(np.mean(np.argmax(p, axis=1) != sym))
        print(f"SF{sf:2d} {snr:4d} dB  rect {cells[0]:.4f}  gauss2 {cells[1]:.4f}  gauss1 {cells[2]:.4f}  "
              f"theory {e59.theory_ser(snr, sf):.4f}", flush=True)
    print("\nsync accuracy at E59's ideal threshold (20 blocks): time error in symbols, offset error in bins")
    for sf in (4, 6, 8, 10):
        rs = [trial(sf, "ssb", E59[sf][0], 900 + k) for k in range(20)]
        dt = np.array([r.get("dt_sym", np.nan) for r in rs])
        df = np.array([r.get("df_bin", np.nan) for r in rs])
        print(f"SF{sf:2d} ssb {E59[sf][0]} dB: sync_ok {np.mean([r['sync_ok'] for r in rs]):.2f}  "
              f"|dt| med {np.nanmedian(np.abs(dt)):.3f} max {np.nanmax(np.abs(dt)):.3f}  "
              f"|df| med {np.nanmedian(np.abs(df)):.3f} max {np.nanmax(np.abs(df)):.3f}  "
              f"decoded {sum(r['real_local'] for r in rs)}/20 (genie {sum(r['genie'] for r in rs)})", flush=True)


def false_scores(z4: np.ndarray, sf: int) -> np.ndarray:
    """Per frame the best score over offsets: what a free-running search sees."""
    j, _ = costas_score(stft_power(z4, sf), sf)
    return j.max(axis=1) if j.size else np.zeros(0)


def events_per_hour(best: np.ndarray, sf: int, hours: float, thr: float) -> float:
    """Threshold crossings, one per block length at most (a receiver decodes one candidate
    and moves on)."""
    m = 1 << sf
    gap = 4 * (N_ARRAYS * K + n_data(sf))    # frames per block
    idx = np.flatnonzero(best > thr)
    n, last = 0, -gap
    for i in idx:
        if i - last >= gap:
            n += 1
            last = i
    return n / hours


THRS = (1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0)


def _noise_chunk(args):
    global N_ARRAYS
    sf, seed, secs, N_ARRAYS = args
    rng = np.random.default_rng(seed)
    z4 = baseband(rng.normal(0, 1, int(secs * FS)))
    return false_scores(z4, sf)


def noise(hours: float):
    OUT.mkdir(parents=True, exist_ok=True)
    print(f"false sync on {hours} h of white noise per SF: crossings per hour at score thresholds")
    print("SF  " + " ".join(f"{t:>6}" for t in THRS) + "   max")
    with Pool(15) as pool:
        for sf in (4, 6, 8, 10):
            chunk = max(120.0, 3 * (N_ARRAYS * K + n_data(sf)) * (1 << sf) / B)
            n = int(np.ceil(hours * 3600 / chunk))
            parts = pool.map(_noise_chunk, [(sf, 6000 + sf * 1000 + i, chunk, N_ARRAYS) for i in range(n)])
            h = n * chunk / 3600
            rates = [sum(events_per_hour(p, sf, 1.0, t) for p in parts) / h for t in THRS]
            mx = max(float(p.max()) if p.size else 0 for p in parts)
            print(f"{sf:2d}  " + " ".join(f"{r:6.1f}" for r in rates) + f"  {mx:5.2f}", flush=True)


GLOBS = ["../out/live/live_*.wav", "../out/live/phone/*live_*.wav", "../out/live/morning/rec*.wav",
         "../out/live/ab_pilot/rec*.wav", "../out/live/ab_pilot/*_rec.wav"]


def _corpus_file(args):
    import soundfile as sf_
    global N_ARRAYS
    path, sf, N_ARRAYS = args
    x, fs = sf_.read(path, dtype="float32", always_2d=True)
    x = resample_poly(x[:, 0].astype(np.float64), FS, fs)
    return len(x) / FS / 3600, false_scores(baseband(x), sf)


def corpus():
    files = sorted({f for g in GLOBS for f in glob.glob(g) if "probe" not in f and not f.endswith("_ir.wav")})
    print(f"false sync on the live corpus ({len(files)} recordings: speech, music, fsk4 / OFDM transmissions)")
    print("SF  " + " ".join(f"{t:>6}" for t in THRS) + "   max  hours")
    with Pool(2) as pool:                         # 48 kHz files: memory, not CPU, limits (8 ran out)
        for sf in (4, 6, 8, 10):
            parts = pool.map(_corpus_file, [(f, sf, N_ARRAYS) for f in files])
            h = sum(p[0] for p in parts)
            rates = [sum(events_per_hour(p[1], sf, 1.0, t) for p in parts) / h for t in THRS]
            mx = max(float(p[1].max()) if p[1].size else 0 for p in parts)
            print(f"{sf:2d}  " + " ".join(f"{r:6.1f}" for r in rates) + f"  {mx:5.2f}  {h:.2f}", flush=True)


def spectrum():
    from scipy.signal import welch
    print("splatter: share of power outside the tone band +- margin (dB), and the -40 dB width (Hz)")
    for sf in (4, 8):
        m = 1 << sf
        sym = np.random.default_rng(3).integers(0, m, max(400, 100000 // m))
        for shape in ("rect", "gauss2", "gauss1"):
            x = modulate(sym, sf, shape)
            f, p = welch(x, FS, nperseg=8192)
            lo, hi = FC - B / 2, FC + B / 2 - B / m
            tot = p.sum()
            cells = []
            for marg in (50, 100, 200, 400):
                out = p[(f < lo - marg) | (f > hi + marg)].sum()
                cells.append(10 * np.log10(max(out / tot, 1e-12)))
            above = f[p > p.max() * 1e-4]
            print(f"SF{sf} {shape:6s} outside +-50/100/200/400 Hz: " + " ".join(f"{c:6.1f}" for c in cells)
                  + f"   -40 dB width {above.max() - above.min():.0f} Hz", flush=True)


def _score_job(a):
    global N_ARRAYS
    sf, ch, snr, k, N_ARRAYS = a
    r = trial(sf, ch, snr, 77000 + k)
    return (sf, ch, snr), (r["score"] if r["rank"] == 0 else None), r["real_local"]


def scores():
    """The true frame's score at the data threshold (40 blocks a point): where the detector's
    threshold can go without losing blocks that would decode."""
    pts = [(4, "ideal", -6), (4, "hf_poor", -1), (6, "ideal", -11), (6, "hf_moderate", -8),
           (8, "ideal", -16), (8, "hf_poor", -13), (10, "ideal", -21), (10, "hf_poor", -18)]
    with Pool(15) as pool:
        res = pool.map(_score_job, [(sf, ch, s, k, N_ARRAYS) for sf, ch, s in pts for k in range(40)])
    print(f"true frame's score at the threshold ({N_ARRAYS} arrays; None = not the best candidate)")
    for pt in pts:
        sc = np.array([r[1] for r in res if r[0] == pt and r[1] is not None])
        dec = sum(r[2] for r in res if r[0] == pt)
        print(f"SF{pt[0]:2d} {pt[1]:12s} {pt[2]:4d} dB: decoded {dec}/40, true frame best {len(sc)}/40, "
              f"score min {sc.min():.1f} p5 {np.percentile(sc, 5):.1f} median {np.median(sc):.1f}; "
              f"below 3.5: {(sc < 3.5).sum()}, below 5: {(sc < 5).sum()}", flush=True)


def main():
    global N_ARRAYS
    if "--arrays" in sys.argv:
        N_ARRAYS = int(sys.argv[sys.argv.index("--arrays") + 1])
    mode = sys.argv[1] if len(sys.argv) > 1 else "run"
    shape = sys.argv[sys.argv.index("--shape") + 1] if "--shape" in sys.argv else "rect"
    if mode == "theory":
        theory()
    elif mode == "run":
        run("--quick" in sys.argv, shape)
    elif mode == "noise":
        noise(float(sys.argv[2]) if len(sys.argv) > 2 else 1.0)
    elif mode == "corpus":
        corpus()
    elif mode == "scores":
        scores()
    elif mode == "spectrum":
        spectrum()


if __name__ == "__main__":
    main()
