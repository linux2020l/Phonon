"""OFDM modem: many slow, closely spaced carriers in parallel (M5).

Why OFDM
--------
4-FSK sends one tone at a time: ~0.5 bit/s per Hz. OFDM fills the whole band
with carriers that each carry a QAM symbol, all at once. Each carrier is slow
(one symbol per 48 ms), so echoes shorter than the cyclic prefix do no harm,
and the receiver equalizes each carrier with a single complex gain.

Parameters (NARROW profile, for FM / SSB radios)
------------------------------------------------
* fs = 48 kHz, FFT size N = 1920 -> carrier spacing 25 Hz, useful symbol 40 ms.
* Cyclic prefix 384 samples (8 ms) -> symbol period 48 ms. Absorbs echoes and
  filter group-delay spread up to ~4 ms, and gives +-4 ms of timing tolerance:
  the receiver starts its FFT window in the MIDDLE of the prefix.
* Carriers 16..104 = 400..2600 Hz (89 carriers), 100-200 Hz inside the band edges.
* Every 4th carrier is a pilot (known BPSK value, pseudo-random sign): 23 pilots,
  66 data carriers.
* Data carriers: BPSK (1 bit), QPSK (2), 16QAM (4), Gray mapped.
  -> 1375 / 2750 / 5500 bit/s raw (vs 500 bit/s for 4-FSK).

Receiver, per block
-------------------
1. Correct the frequency offset measured by the preamble (Hilbert shift).
2. FFT every symbol (window starts mid-prefix).
3. Channel at the pilots: H_p = Y_p / P.
4. Timing: a time shift of d samples rotates carrier k by -2*pi*k*d/N, i.e. a
   phase SLOPE across carriers. Estimate it from neighbouring pilots, average
   over the block, remove it before interpolating (else the phase would wrap
   between pilots), put it back afterwards. The slope also tells the pipeline
   how far the block start has drifted (clock error), to correct the next block.
5. Interpolate H between pilots (per symbol, so a residual frequency offset
   that slowly rotates all carriers is followed automatically).
6. Equalize Z = Y / H, decide the nearest constellation point -> bits.
7. Quality per byte = |H| / median |H| of its weakest carrier: ~0 in a dropout.

A scrambler (XOR with a fixed pseudo-random byte sequence) makes the data look
random, so long runs of equal bytes (zero padding) do not line up all carriers
in phase and create huge peaks.

Known limitation: OFDM has a high peak-to-average power ratio (PAPR ~10 dB).
At the same PEAK level as constant-envelope FSK its average power is lower,
and a radio's limiter clips its peaks. The output RMS is fixed at 0.3 of full
scale; measured and discussed in M5.
"""

import numpy as np
from scipy.fft import irfft, rfft
from scipy.signal import hilbert

from .fountain import fmix32
from .modem import DemodResult, Modem

SAMPLE_RATE = 48000
FFT_SIZE = 1920                     # 25 Hz carrier spacing
CP = 384                            # cyclic prefix, 8 ms
SYMBOL = FFT_SIZE + CP              # 2304 samples = 48 ms
BAND_HZ = (400.0, 2600.0)
PILOT_SPACING = 4
OUTPUT_RMS = 0.3                    # peak ~1.0 for PAPR ~10 dB
CLIP = 1.0                          # hard limit, reached only by rare peaks

SPACING_HZ = SAMPLE_RATE / FFT_SIZE
CARRIERS = np.arange(int(np.ceil(BAND_HZ[0] / SPACING_HZ)), int(BAND_HZ[1] // SPACING_HZ) + 1)
_IS_PILOT = (np.arange(len(CARRIERS)) % PILOT_SPACING == 0)
_IS_PILOT[-1] = True                # a pilot at both edges: no extrapolation needed
PILOTS = CARRIERS[_IS_PILOT]
DATA = CARRIERS[~_IS_PILOT]

# --- constellations: per-axis Gray-coded PAM levels --------------------------
# QPSK = 2-PAM on I and on Q; 16QAM = 4-PAM on I and on Q.
_PAM2 = (np.array([1.0, -1.0]), np.array([[0], [1]]))                 # bit 0 -> +1
_PAM4 = (np.array([-3.0, -1.0, 1.0, 3.0]), np.array([[0, 0], [0, 1], [1, 1], [1, 0]]))

SCHEMES = {
    # name: (bits per carrier, per-axis PAM table or None for BPSK, scale to unit energy)
    "ofdm-bpsk": (1, None, 1.0),
    "ofdm-qpsk": (2, _PAM2, 1 / np.sqrt(2)),
    "ofdm-16qam": (4, _PAM4, 1 / np.sqrt(10)),
}


SMOOTH = 4  # channel estimate averaged over +-4 symbols (9 x 48 ms = 0.43 s)


def _smooth(x: np.ndarray, good: np.ndarray) -> np.ndarray:
    """Moving average over +-SMOOTH symbols (axis 0), using only `good` symbols.

    A symbol with no good neighbour keeps its own value.
    """
    from scipy.ndimage import convolve1d
    kernel = np.ones(2 * SMOOTH + 1)
    w = good.astype(float)
    wx = x * (w[:, None] if x.ndim == 2 else w)
    num = (convolve1d(wx.real, kernel, axis=0, mode="nearest")
           + 1j * convolve1d(wx.imag, kernel, axis=0, mode="nearest"))
    den = convolve1d(w, kernel, mode="nearest")
    den = den[:, None] if x.ndim == 2 else den
    return np.where(den > 0, num / np.maximum(den, 1e-12), x)


PAPR_ITERATIONS = 4

# Default PAPR targets, chosen by measuring BER at equal PEAK power (M5):
# QPSK gains ~3.5 dB at 6 dB; 16QAM is best around 7-8 dB, below that the
# clipping noise on the carriers costs more than the extra power brings.
DEFAULT_PAPR_DB = {"ofdm-bpsk": 6.0, "ofdm-qpsk": 6.0, "ofdm-16qam": 8.0}


def _reduce_papr(body: np.ndarray) -> np.ndarray:
    """Clipping and filtering (iterative), on the symbol bodies (n_sym, N).

    Clip the peaks at full scale (CLIP), then remove everything the clipping
    put OUTSIDE our carriers (FFT, zero other bins, inverse FFT). Filtering
    makes the peaks grow back a little, so repeat a few times. What remains
    is a small amount of clipping noise ON our carriers (it raises the error
    floor, mostly for 16QAM), in exchange for several dB more average power at
    the same peak level. The cyclic prefix is taken from the result, so it
    stays an exact copy.
    """
    mask = np.zeros(FFT_SIZE // 2 + 1, dtype=bool)
    mask[CARRIERS] = True
    for _ in range(PAPR_ITERATIONS):
        body = np.clip(body, -CLIP, CLIP)
        spec = rfft(body, axis=1)
        spec[:, ~mask] = 0
        body = irfft(spec, n=FFT_SIZE, axis=1)
    return body


def _pilot_values(n_symbols: int) -> np.ndarray:
    """Known pilot symbols (+1/-1), pseudo-random so the pilots do not add up
    to periodic peaks. Spec: sign of pilot i in symbol s = 1 - 2*(fmix32(s*256 + i) & 1)."""
    s, i = np.meshgrid(np.arange(n_symbols), np.arange(len(PILOTS)), indexing="ij")
    keys = (s * 256 + i).ravel()
    bits = np.array([fmix32(int(k)) & 1 for k in keys]).reshape(s.shape)
    return 1.0 - 2.0 * bits


def _scramble_sequence(n_bytes: int) -> np.ndarray:
    """Spec: scrambler byte j = fmix32(j + 0xA5A5) & 0xFF, restarted every block."""
    return np.array([fmix32(j + 0xA5A5) & 0xFF for j in range(n_bytes)], dtype=np.uint8)


class OfdmModem(Modem):

    def __init__(self, name: str = "ofdm-qpsk", papr_db: float | None = None):
        """papr_db: target peak-to-average ratio for clipping + filtering
        (None = off, RMS fixed at OUTPUT_RMS, natural PAPR ~10.5 dB)."""
        self.name = name
        self.papr_db = papr_db
        self.bpc, self.pam, self.scale = SCHEMES[name]
        self.sample_rate = SAMPLE_RATE
        self.bits_per_symbol = len(DATA) * self.bpc
        self.description = (f"OFDM {name[5:].upper()}, {len(CARRIERS)} carriers x 25 Hz "
                            f"({len(DATA)} data), {BAND_HZ[0]:.0f}-{BAND_HZ[1]:.0f} Hz")
        self._pilots_cache = _pilot_values(512)
        self._scramble_cache = _scramble_sequence(8192)

    # --- sizes ---

    @property
    def bit_rate(self) -> float:
        return self.bits_per_symbol * SAMPLE_RATE / SYMBOL

    def n_symbols(self, n_bytes: int) -> int:
        return -(-n_bytes * 8 // self.bits_per_symbol)

    def samples_for_bytes(self, n_bytes: int) -> int:
        return self.n_symbols(n_bytes) * SYMBOL

    def _pilots(self, n_symbols):
        if n_symbols > len(self._pilots_cache):
            self._pilots_cache = _pilot_values(n_symbols)
        return self._pilots_cache[:n_symbols]

    def _scrambler(self, n_bytes):
        if n_bytes > len(self._scramble_cache):
            self._scramble_cache = _scramble_sequence(n_bytes)
        return self._scramble_cache[:n_bytes]

    # --- bits <-> constellation points ---

    def _map(self, bits: np.ndarray) -> np.ndarray:
        if self.pam is None:                       # BPSK
            return 1.0 - 2.0 * bits
        levels, gray = self.pam
        b = bits.reshape(-1, self.bpc)
        half = self.bpc // 2
        # Look up the PAM level whose Gray code equals the bit group.
        codes = gray @ (1 << np.arange(half)[::-1])          # code value of each level
        lut = np.empty(len(levels))
        lut[codes] = levels
        weights = 1 << np.arange(half)[::-1]
        i_axis = lut[b[:, :half] @ weights]
        q_axis = lut[b[:, half:] @ weights]
        return (i_axis + 1j * q_axis) * self.scale

    def _demap(self, z: np.ndarray) -> np.ndarray:
        """Hard decision: nearest level on each axis -> its Gray bits."""
        if self.pam is None:
            return (z.real < 0).astype(np.uint8)
        levels, gray = self.pam
        zs = z / self.scale
        i_idx = np.argmin(np.abs(zs.real[:, None] - levels[None, :]), axis=1)
        q_idx = np.argmin(np.abs(zs.imag[:, None] - levels[None, :]), axis=1)
        return np.concatenate([gray[i_idx], gray[q_idx]], axis=1).astype(np.uint8).ravel()

    # --- transmitter ---

    def modulate_block(self, data: bytes) -> np.ndarray:
        n_sym = self.n_symbols(len(data))
        scrambled = np.frombuffer(data, np.uint8) ^ self._scrambler(len(data))
        bits = np.unpackbits(scrambled)
        bits = np.concatenate([bits, np.zeros(n_sym * self.bits_per_symbol - len(bits), np.uint8)])

        spectrum = np.zeros((n_sym, FFT_SIZE // 2 + 1), dtype=complex)
        spectrum[:, DATA] = self._map(bits).reshape(n_sym, len(DATA))
        spectrum[:, PILOTS] = self._pilots(n_sym)
        body = irfft(spectrum, n=FFT_SIZE, axis=1)
        rms = OUTPUT_RMS if self.papr_db is None else 10 ** (-self.papr_db / 20)
        body *= rms * FFT_SIZE / np.sqrt(2 * len(CARRIERS))         # -> RMS = rms
        if self.papr_db is not None:
            body = _reduce_papr(body)
        symbols = np.concatenate([body[:, -CP:], body], axis=1)     # prepend cyclic prefix
        return np.clip(symbols.ravel(), -CLIP, CLIP)

    # --- receiver ---

    def demodulate_block(self, samples, start, n_bytes, freq_offset_hz=0.0) -> DemodResult:
        n_sym = self.n_symbols(n_bytes)
        seg = samples[start : start + n_sym * SYMBOL]
        if len(seg) < n_sym * SYMBOL:
            raise ValueError("Audio ends too early for this block")

        if freq_offset_hz:
            t = np.arange(len(seg)) / SAMPLE_RATE
            seg = np.real(hilbert(seg) * np.exp(-2j * np.pi * freq_offset_hz * t))

        # FFT windows start in the middle of each cyclic prefix (backoff b):
        # +-CP/2 samples of timing error are then harmless.
        b = CP // 2
        idx = (np.arange(n_sym) * SYMBOL + CP - b)[:, None] + np.arange(FFT_SIZE)[None, :]
        y = rfft(seg[idx], axis=1)                       # (n_sym, bins)
        # Starting b samples early delays the signal by b inside the window, i.e.
        # rotates carrier k by -2*pi*k*b/N. Undo this KNOWN part right away, so the
        # slope measured below is only the unknown timing error (the phase between
        # pilots 4 carriers apart then stays within +-pi for errors up to +-N/8).
        y *= np.exp(2j * np.pi * np.arange(y.shape[1]) * b / FFT_SIZE)[None, :]

        h_p = y[:, PILOTS] / self._pilots(n_sym)          # channel at the pilots, (n_sym, P)

        # Symbols inside a dropout (pilot level far below typical) must not be
        # averaged into the estimate of their neighbours.
        level = np.sqrt(np.mean(np.abs(h_p) ** 2, axis=1))           # per symbol
        rel_level = level / max(np.median(level), 1e-12)
        good = rel_level > 0.4

        # 1) Phase slope across carriers = timing. From neighbouring pilot pairs,
        #    per symbol, smoothed over +-SMOOTH symbols (complex averaging).
        regular = np.diff(PILOTS) == PILOT_SPACING
        pairs = (h_p[:, 1:][:, regular] * np.conj(h_p[:, :-1][:, regular])).sum(axis=1)
        slope = np.angle(_smooth(pairs, good)) / PILOT_SPACING        # rad per carrier
        block_slope = np.angle(pairs[good].sum() if good.any() else pairs.sum()) / PILOT_SPACING
        # A delay of d samples rotates carrier k by -2*pi*k*d/N.
        timing_offset = -block_slope * FFT_SIZE / (2 * np.pi)
        h_flat = h_p * np.exp(-1j * slope[:, None] * PILOTS[None, :])

        # 2) Common phase per symbol (residual frequency offset rotates every
        #    carrier equally): measure against the block average, remove it.
        ref = h_flat[good].mean(axis=0) if good.any() else h_flat.mean(axis=0)
        cpe = np.angle((h_flat * np.conj(ref)[None, :]).sum(axis=1))
        h_aligned = h_flat * np.exp(-1j * cpe)[:, None]

        # 3) The channel itself is (nearly) static: average over +-SMOOTH symbols.
        #    This cuts the noise of the estimate ~9x (about 2 dB better BER).
        h_smooth = _smooth(h_aligned, good) * np.exp(1j * cpe)[:, None]

        # 4) Interpolate between pilots (on the slope-free version, so the
        #    phase does not wrap between pilots), then restore the slope.
        h_data = np.empty((n_sym, len(DATA)), dtype=complex)
        for s in range(n_sym):
            h_data[s] = (np.interp(DATA, PILOTS, h_smooth[s].real)
                         + 1j * np.interp(DATA, PILOTS, h_smooth[s].imag))
        h_data *= np.exp(1j * slope[:, None] * DATA[None, :])

        z = y[:, DATA] / np.where(np.abs(h_data) > 1e-12, h_data, 1e-12)
        bits = self._demap(z.ravel())[: n_bytes * 8]
        data = (np.packbits(bits) ^ self._scrambler(n_bytes)).tobytes()

        # Quality per carrier and symbol: how strong this carrier is (frequency
        # notches, e.g. echoes) times how strong this symbol is (dropouts).
        mag = np.abs(h_data)
        rel = mag / max(np.median(mag), 1e-12) * np.minimum(rel_level, 1.0)[:, None]
        per_bit = np.repeat(rel.ravel(), self.bpc)[: n_bytes * 8]
        quality = per_bit.reshape(n_bytes, 8).min(axis=1)
        return DemodResult(data, quality, float(timing_offset))

    # --- theory (coherent detection, perfect channel knowledge, AWGN) ---

    def ebn0(self, snr_db):
        """SNR in 3 kHz -> Eb/N0 of the data bits.
        Power is shared equally by all carriers (pilots included) and the cyclic
        prefix carries no new information:
            Eb/N0 = SNR * 3000 * T_symbol / (n_carriers * bits_per_carrier)."""
        snr = 10 ** (np.asarray(snr_db, dtype=float) / 10)
        return snr * 3000.0 * (SYMBOL / SAMPLE_RATE) / (len(CARRIERS) * self.bpc)

    def theory_ber(self, snr_db):
        from scipy.special import erfc
        e = self.ebn0(snr_db)
        if self.bpc <= 2:                      # BPSK and Gray QPSK: Q(sqrt(2 Eb/N0))
            return 0.5 * erfc(np.sqrt(e))
        return 3 / 8 * erfc(np.sqrt(0.4 * e))  # Gray 16QAM (nearest-neighbour approx.)
