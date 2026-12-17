"""E59: a LoRa-like chirp text mode against M-FSK and fsk4 (ROADMAP 4, stage 1: is it worth it?).

Three variants with the SAME symbol alphabet (M = 2^SF symbols of T = M / B seconds in a
band B) and the same 127-byte payload (one ldpc12 codeword):

- "lora":  a reference LoRa PHY as specified (Semtech AN1200.22; Knight & Seeber 2016;
           Tapparel et al. 2020): whitening, Hamming 4/8 (CR 4/8, rate 1/2), the diagonal
           interleaver (SF codewords -> 8 symbols), Gray-coded chirp symbols, hard decisions
           (argmax of the dechirped FFT) and a hard Hamming decoder, as a LoRa chip does.
           Implicit header (the length and CR known), no LDRO (SF <= 10 here). The whitening
           sequence is a PN9, not Semtech's table: it changes nothing on these channels.
- "css":   the same chirps, the core's LDPC 1/2 (ldpc12) on soft bit LLRs instead of Hamming.
- "mfsk":  M-FSK tones (one FFT bin each) with the same LDPC: chirp vs tone, all else equal.

Orthogonal noncoherent M-ary signalling either way: on AWGN chirps and tones are the same
(the measured symbol error rate is checked against theory, `theory`), they differ where the
channel is not flat (a chirp sweeps the whole band in every symbol, a tone sits in one
place) and in what an offset does (a chirp turns a frequency offset into a timing one).

Stage 1 gives every receiver ideal timing and the channel's frequency offset (genie sync):
the modulation and the code alone. Sync at the threshold (preamble, header) and clock drift
are stage 2's questions if this wins (a 30 ppm drift is ~3 chips over a 100 s SF10 packet).

Audio at 8 kHz (the band, 500-2500 Hz, needs no more; the channel models take any rate).
Run from python/:  & $py lab/experiments/e59_chirp.py theory | run [--quick]
"""
import sys
import time
import zlib
from multiprocessing import Pool

import numpy as np
from scipy.signal import resample_poly
from scipy.special import i0e, logsumexp

sys.path.insert(0, ".")
from phonon import channel  # noqa: E402

FS = 8000          # audio rate of this experiment
B = 2000.0         # chirp / tone band, Hz
FC = 1500.0        # band centre: 500-2500 Hz, inside SSB's 300-2700
OS = int(FS / B)   # audio samples per chip
LEAD = 0.25        # s of silence before and after
PAYLOAD = 127      # bytes: one ldpc12 codeword's message
FEC = "ldpc12"

# ---------------------------------------------------------------- symbols <-> audio


def symbols_to_audio(sym: np.ndarray, sf: int, kind: str) -> np.ndarray:
    """Real audio of power 1: chirps (kind "chirp") or tones ("tone"), continuous phase.

    A chirp for symbol s sweeps -B/2 .. B/2 once per symbol, starting s / M of the way
    along (wrapping at B/2); a tone sits at FFT bin s of the chip-rate symbol."""
    m = 1 << sf
    n = m * OS                                   # audio samples per symbol
    t = np.arange(n) / FS
    T = m / B
    # The phase in closed form (a running sum of the frequency is off by one sample, which
    # for a chirp is a quarter-bin frequency error: 0.67-0.94 of the energy in its bin).
    s_ = sym[:, None].astype(float)
    if kind == "chirp":
        f0 = -B / 2 + B * s_ / m                 # start frequency
        tw = T * (1 - s_ / m)                    # when it wraps from +B/2 to -B/2
        ph = 2 * np.pi * (f0 * t + B * t * t / (2 * T) - B * np.maximum(t - tw, 0))
        dur_end = 2 * np.pi * (f0[:, 0] * T + B * T / 2 - B * (T - tw[:, 0]))
    else:
        f = np.where(sym < m // 2, sym, sym - m)[:, None] * B / m
        ph = 2 * np.pi * f * t
        dur_end = 2 * np.pi * f[:, 0] * T
    start = np.concatenate([[0.0], np.cumsum(dur_end)[:-1]])   # continuous across symbols
    phase = (ph + start[:, None]).ravel()
    lead = np.zeros(int(LEAD * FS))
    tt = np.arange(len(phase)) / FS
    x = np.sqrt(2) * np.cos(2 * np.pi * FC * tt + phase)
    return np.concatenate([lead, x, lead])


def audio_to_power(y: np.ndarray, n_sym: int, sf: int, kind: str, cfo: float) -> np.ndarray:
    """Per symbol the |FFT|^2 of the M symbol bins (dechirped first for chirps).

    Taken at twice the chip rate so that nothing near the band edges is lost (decimating
    straight to B attenuated the tones and chirp parts near +-B/2 by up to 6 dB, and the
    symbol error rate missed theory by ~1.5 dB):
    - tones: a 2M-point FFT, the M bins of the tones (the rest is noise only);
    - chirps: a sharp low-pass at B/2 (the noise outside the chirp's band), dechirp with
      the up-chirp at 2B, then every other sample: the parts before and after the chirp's
      wrap (f and f - B) land on the same bin, coherently (continuous phase)."""
    m = 1 << sf
    t = np.arange(len(y)) / FS
    z = y * np.exp(-2j * np.pi * (FC + cfo) * t)
    z2 = resample_poly(z, 1, OS // 2)            # rate 2B, flat far beyond +-B/2
    start = int(LEAD * FS) // (OS // 2)
    if kind == "chirp":
        from scipy.signal import firwin
        h = firwin(401, 1.03 * B / 2, fs=2 * B)  # linear phase: 'same' keeps the timing
        z2 = np.convolve(z2, h, mode="same")
    seg = z2[start:start + n_sym * 2 * m].reshape(n_sym, 2 * m)
    if kind == "chirp":
        tt = np.arange(2 * m) / (2 * B)
        T = m / B
        ref = np.exp(2j * np.pi * (-B / 2 * tt + B * tt * tt / (2 * T)))
        return np.abs(np.fft.fft((seg * np.conj(ref)[None, :])[:, ::2], axis=1)) ** 2
    k = np.arange(m)
    bins = np.where(k < m // 2, k, k + m)
    return np.abs(np.fft.fft(seg, axis=1)[:, bins]) ** 2


# ---------------------------------------------------------------- Gray, whitening, Hamming


def gray(v):
    return v ^ (v >> 1)


def gray_inv(g):
    g = np.array(g, dtype=np.int64)
    v = g.copy()
    shift = g >> 1
    while shift.any():
        v ^= shift
        shift >>= 1
    return v


def pn9(n: int) -> np.ndarray:
    """n whitening bytes from a PN9 LFSR (x^9 + x^5 + 1, seed all ones)."""
    state, out = 0x1FF, []
    for _ in range(n):
        byte = 0
        for b in range(8):
            byte |= (state & 1) << b
            fb = (state ^ (state >> 5)) & 1
            state = (state >> 1) | (fb << 8)
        out.append(byte)
    return np.array(out, dtype=np.uint8)


def hamming48_codebook() -> np.ndarray:
    """16 x 8 bits: d0..d3 then LoRa's CR 4/8 parities (Knight & Seeber 2016)."""
    cb = []
    for v in range(16):
        d = [(v >> i) & 1 for i in range(4)]
        p0 = d[0] ^ d[1] ^ d[2]
        p1 = d[1] ^ d[2] ^ d[3]
        p2 = d[0] ^ d[1] ^ d[3]
        p3 = d[0] ^ d[2] ^ d[3]
        cb.append(d + [p0, p1, p2, p3])
    cb = np.array(cb, dtype=np.uint8)
    dmin = min(int((cb[a] ^ cb[b]).sum()) for a in range(16) for b in range(a + 1, 16))
    assert dmin == 4, f"Hamming 4/8 distance {dmin}"
    return cb


CB = hamming48_codebook()

# ---------------------------------------------------------------- the three coders


def lora_encode(payload: bytes, sf: int) -> np.ndarray:
    data = np.frombuffer(payload, np.uint8) ^ pn9(len(payload))
    nib = np.stack([data & 15, data >> 4], axis=1).ravel()          # low nibble first
    cw = CB[nib]                                                     # (n_cw, 8)
    pad = (-len(cw)) % sf
    cw = np.concatenate([cw, np.zeros((pad, 8), np.uint8)])
    sym = []
    for blk in cw.reshape(-1, sf, 8):                                # SF codewords -> 8 symbols
        for c in range(8):
            v = 0
            for j in range(sf):                                      # diagonal: bit j from cw (j + c) % SF
                v |= int(blk[(j + c) % sf, c]) << j
            sym.append(v)
    return gray_inv(np.array(sym))


def lora_decode(power: np.ndarray, sf: int, n_bytes: int) -> bytes:
    bits = gray(np.argmax(power, axis=1))                            # hard symbols, as a chip
    out = []
    for blk in bits.reshape(-1, 8):
        cw = np.zeros((sf, 8), np.uint8)
        for c in range(8):
            for j in range(sf):
                cw[(j + c) % sf, c] = (blk[c] >> j) & 1
        out.append(cw)
    cw = np.concatenate(out)[: 2 * n_bytes]
    nib = np.argmin((cw[:, None, :] ^ CB[None, :, :]).sum(axis=2), axis=1)   # nearest codeword
    data = (nib[0::2] | (nib[1::2] << 4)).astype(np.uint8)
    return (data ^ pn9(n_bytes)).tobytes()


_PERM = np.random.default_rng(59).permutation(2040)    # bit interleaver of the LDPC variants


def ldpc_encode(payload: bytes, sf: int) -> np.ndarray:
    import phonon_core as core
    bits = np.unpackbits(np.frombuffer(core.ldpc_encode(payload, FEC), np.uint8))[_PERM]
    bits = np.concatenate([bits, np.zeros((-len(bits)) % sf, np.uint8)]).reshape(-1, sf)
    vals = (bits.astype(np.int64) << np.arange(sf - 1, -1, -1)).sum(axis=1)   # MSB first
    return gray_inv(vals)


def soft_bits(power: np.ndarray, sf: int) -> np.ndarray:
    """Bit LLRs (positive = 0) of the Gray-labelled symbols, noncoherent ML per symbol:
    log p(Y | s) = ln I0(2 A |Y_s| / sigma2) + const, A and sigma2 from the packet."""
    m = 1 << sf
    sigma2 = np.median(power) / np.log(2)              # noise bins are exponential
    a2 = max(power.sum(axis=1).mean() - m * sigma2, 1e-12 * sigma2)
    x = 2 * np.sqrt(a2 * power) / sigma2
    ll = np.log(i0e(x)) + x                            # ln I0, stable
    labels = gray(np.arange(m))
    llr = np.empty((len(power), sf))
    for b in range(sf):
        one = ((labels >> (sf - 1 - b)) & 1).astype(bool)
        llr[:, b] = logsumexp(ll[:, ~one], axis=1) - logsumexp(ll[:, one], axis=1)
    return llr.ravel()


def ldpc_decode(power: np.ndarray, sf: int) -> bytes | None:
    import phonon_core as core
    llr = np.clip(soft_bits(power, sf)[:2040], -50, 50)
    cw = np.empty(2040)
    cw[_PERM] = llr
    return core.ldpc_decode(cw.tolist(), FEC)[0]


VARIANTS = {   # name: (waveform, encoder, decoder, information rate factor)
    "lora": ("chirp", lora_encode, lambda p, sf: lora_decode(p, sf, PAYLOAD)),
    "css": ("chirp", ldpc_encode, ldpc_decode),
    "mfsk": ("tone", ldpc_encode, ldpc_decode),
}

# ---------------------------------------------------------------- channels, trials


def channels():
    m = channel.MODELS
    return {"ideal": m["ideal"], "fm": m["fm"], "ssb": m["ssb"], "hf_good": m["hf_good"],
            "hf_moderate": m["hf_moderate"], "hf_poor": m["hf_poor"], "hf_disturbed": m["hf_disturbed"]}


def genie_delay(x: np.ndarray, y: np.ndarray, fs: int = FS) -> int:
    """The channel's delay in samples (its strongest path): the peak of |xcorr| of the
    analytic signals. Genie: it knows x. A real receiver gets it from the preamble; a
    chirp needs it (0.5 ms = 1 chip = 1 bin of shift, and a radio's band filter alone
    delays ~1-2 ms), a tone hardly does."""
    from scipy.signal import fftconvolve, hilbert
    r = fftconvolve(hilbert(y), np.conj(hilbert(x))[::-1], mode="full")
    zero = len(x) - 1                    # index of lag 0
    window = np.abs(r[zero:zero + int(0.05 * fs)])   # a real path is 0-50 ms late; far
    return int(np.argmax(window))                    # lags are noise at low SNR


def trial(variant: str, sf: int, ch: str, snr: float, seed: int) -> bool:
    kind, enc, dec = VARIANTS[variant]
    rng = np.random.default_rng(seed)
    payload = rng.bytes(PAYLOAD)
    sym = enc(payload, sf)
    x = symbols_to_audio(sym, sf, kind)
    model = channels()[ch]
    y = channel.simulate(x, model, FS, snr, rng)
    # delay found with the offset taken out: a chirp turns an offset into a timing shift
    d = genie_delay(x, channel.frequency_shift(y, -model.freq_offset_hz, FS) if model.freq_offset_hz else y)
    y = np.concatenate([y[d:], np.zeros(FS)])
    p = audio_to_power(y, len(sym), sf, kind, model.freq_offset_hz)
    return dec(p, sf) == payload


def info_rate(sf: int) -> float:
    """bit/s of payload: SF bits per symbol of M / B s, code rate 1/2."""
    return sf * B / (1 << sf) / 2


def threshold(args):
    """Lowest SNR (1 dB steps) where >= 90 % of N packets arrive; search from a guess."""
    variant, sf, ch, n = args
    guess = -4.0 - 2.5 * (sf - 6) + (6 if ch.startswith("hf") else 0)
    seed0 = zlib.crc32(f"{variant} {sf} {ch}".encode()) % 100000 * 1000   # not hash(): salted per process

    def passes(snr):
        bad = 0
        for k in range(n):
            bad += not trial(variant, sf, ch, snr, seed0 + int(snr * 10) * 50 + k)
            if bad > n // 10:
                return False
        return True

    snr, best = guess, None
    if passes(snr):
        while snr > guess - 15 and passes(snr - 1):
            snr -= 1
        best = snr
    else:
        while snr < guess + 25:
            snr += 1
            if passes(snr):
                best = snr
                break
    return variant, sf, ch, best


# ---------------------------------------------------------------- theory check


def theory_ser(snr_db: float, sf: int) -> float:
    """Noncoherent orthogonal M-ary symbol error rate at Es/N0 = SNR(3 kHz) * 3000 * T."""
    m = 1 << sf
    es_n0 = 10 ** (snr_db / 10) * 3000 * m / B
    a = np.sqrt(2 * es_n0)
    r = np.linspace(0, a + 12, 20000)
    pdf = r * np.exp(-(r - a) ** 2 / 2) * i0e(a * r)        # Rician, sigma 1
    pc = np.trapezoid(pdf * (1 - np.exp(-r * r / 2)) ** (m - 1), r)
    return 1 - pc


def measured_ser(sf: int, kind: str, snr: float, n_sym: int = 3000) -> float:
    rng = np.random.default_rng(7)
    sym = rng.integers(0, 1 << sf, n_sym)
    y = channel.simulate(symbols_to_audio(sym, sf, kind), channel.MODELS["ideal"], FS, snr, rng)
    return float(np.mean(np.argmax(audio_to_power(y, n_sym, sf, kind, 0.0), axis=1) != sym))


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "run"
    quick = "--quick" in sys.argv
    if mode == "theory":
        print("symbol error rate on AWGN: measured (chirp / tone) vs theory (noncoherent orthogonal)")
        for sf, snr in [(6, -8), (6, -7), (8, -13), (8, -12), (10, -18), (10, -17)]:
            print(f"SF{sf:2d} {snr:4d} dB  chirp {measured_ser(sf, 'chirp', snr):.4f}  "
                  f"tone {measured_ser(sf, 'tone', snr):.4f}  theory {theory_ser(snr, sf):.4f}", flush=True)
        return
    sfs = [6, 8] if quick else [6, 7, 8, 9, 10]
    chs = ["ideal", "hf_moderate"] if quick else list(channels())
    n = 10 if quick else 20
    jobs = [(v, sf, ch, n) for sf in sorted(sfs, reverse=True) for ch in chs for v in VARIANTS]
    t0 = time.time()
    res = {}
    with Pool(12) as pool:
        for v, sf, ch, best in pool.imap_unordered(threshold, jobs):
            res[(v, sf, ch)] = best
            print(f"  {v:5s} SF{sf:2d} {ch:13s} {best}", flush=True)
    print(f"\n{time.time() - t0:.0f} s. SNR (dB, 3 kHz) from which >= 90 % of {n} packets of "
          f"{PAYLOAD} bytes arrive; genie sync; band {B:.0f} Hz")
    print(f"{'SF':>3} {'bit/s':>6} {'airtime':>8} {'channel':13} " + " ".join(f"{v:>6}" for v in VARIANTS))
    for sf in sfs:
        r = info_rate(sf)
        for ch in chs:
            cells = " ".join(f"{res[(v, sf, ch)] if res[(v, sf, ch)] is not None else 'never':>6}" for v in VARIANTS)
            print(f"{sf:3d} {r:6.1f} {PAYLOAD * 8 / r:7.0f}s {ch:13} {cells}")


if __name__ == "__main__":
    main()
