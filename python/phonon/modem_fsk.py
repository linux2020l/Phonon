"""4-FSK modem: the simplest modulation, used for milestone M1.

How it works
------------
* Every symbol carries 2 bits, so there are 4 possible symbols.
* Each symbol is sent as one of 4 audio tones for a fixed time (1 / baud seconds).
* The receiver cuts the audio into symbol-long blocks, measures how much energy
  each block has at each of the 4 tone frequencies, and picks the strongest.

Design choices
--------------
* Continuous phase (CPFSK): the sine wave's phase never jumps between symbols,
  only its frequency changes. Constant envelope and no phase jumps give a compact
  spectrum, and a radio's limiter has nothing to clip.
* Tone spacing is an integer multiple of the baud rate. Then the tones are
  orthogonal over one symbol: a pure tone k gives (almost) zero output in the
  detector for tone j != k.
* Non-coherent detection: only the magnitude of the correlation is used, so the
  receiver does not need to know the carrier phase.
* Gray mapping: adjacent tones differ in only one bit, so the most likely error
  (mixing up neighbouring tones, e.g. from a frequency offset) costs one bit.

Default parameters: 250 baud x 2 bits = 500 bit/s, tones 1000/1250/1500/1750 Hz
(inside the 800-2000 Hz common band). This is deliberately slow and simple:
M1 is about a correct end-to-end chain. Speed comes later from OFDM (M5).

Frequency hopping (used by the segment header, HEADER_PARAMS)
-------------------------------------------------------------
Hardware tests (docs/HARDWARE_TESTS.md) showed that a room's frequency response
has deep notches. Plain FSK puts every symbol on one frequency, so a tone that
falls into a notch is lost EVERY time it is sent (98 % errors on one tone in
run 1), and all bytes using it fail together. With hopping, symbol k is
shifted by hop[k mod len(hop)] Hz: a notch now hits only one tone of one hop
position, i.e. 1/16 of the symbols, spread over many bytes - which the
Reed-Solomon code corrects. The hop offsets are multiples of the baud rate, so
the tones stay orthogonal within each symbol.

    tone of symbol k = base_freq + spacing * GRAY[value_k] + hop[k mod len(hop)]

HEADER_PARAMS: 62.5 baud (16 ms symbols, robust against echoes that a 4 ms
symbol cannot ride out), tones 1000-1750 Hz + hops 0/62.5/125/187.5 Hz, so
everything stays within 1000-1937.5 Hz (the common band). Chosen in a
comparison of header variants on measured and random room responses, FM, SSB
and AWGN (DESIGN.md, hardware tests).
"""

from dataclasses import dataclass

import numpy as np

BITS_PER_SYMBOL = 2
SYMBOLS_PER_BYTE = 8 // BITS_PER_SYMBOL  # 4

# Gray mapping: 2-bit value -> tone index. Values 0,1,2,3 = 00,01,10,11 go to
# tones 0,1,3,2, so tones next to each other always differ by exactly one bit.
GRAY = np.array([0, 1, 3, 2])
GRAY_INV = np.argsort(GRAY)  # tone index -> 2-bit value


@dataclass(frozen=True)
class FskParams:
    sample_rate: int = 48000
    baud: float = 250.0          # symbols per second (may be fractional, e.g. 62.5)
    base_freq: float = 1000.0    # Hz, frequency of tone 0
    spacing: float = 250.0       # Hz, distance between adjacent tones
    hop: tuple[float, ...] = ()  # Hz, frequency hop per symbol (k mod len), () = none

    def __post_init__(self):
        def whole(x):  # x is (numerically) an integer
            return abs(x - round(x)) < 1e-9
        if not whole(self.sample_rate / self.baud):
            raise ValueError("sample_rate must be a multiple of baud "
                             "(each symbol must be a whole number of samples)")
        if not whole(self.spacing / self.baud) or not all(whole(h / self.baud) for h in self.hop):
            raise ValueError("spacing and hops must be multiples of baud (orthogonal tones)")

    @property
    def samples_per_symbol(self) -> int:
        return int(round(self.sample_rate / self.baud))

    def hop_of(self, symbols: np.ndarray) -> np.ndarray:
        """Frequency shift (Hz) of each symbol index."""
        if not self.hop:
            return np.zeros(len(symbols))
        return np.asarray(self.hop)[np.asarray(symbols) % len(self.hop)]

    @property
    def tones(self) -> np.ndarray:
        return self.base_freq + self.spacing * np.arange(2**BITS_PER_SYMBOL)

    @property
    def bit_rate(self) -> float:
        return self.baud * BITS_PER_SYMBOL

    def samples_for_bytes(self, n_bytes: int) -> int:
        """Number of audio samples that n_bytes of data occupy."""
        return n_bytes * SYMBOLS_PER_BYTE * self.samples_per_symbol


def bytes_to_symbols(data: bytes) -> np.ndarray:
    """Split bytes into 2-bit values (0..3), most significant bits first."""
    bits = np.unpackbits(np.frombuffer(data, dtype=np.uint8))
    return bits[0::2] * 2 + bits[1::2]  # pair up bits: (b1, b0) -> 2*b1 + b0


def symbols_to_bytes(values: np.ndarray) -> bytes:
    """Inverse of bytes_to_symbols."""
    values = np.asarray(values, dtype=np.uint8)
    bits = np.empty(len(values) * 2, dtype=np.uint8)
    bits[0::2] = values >> 1
    bits[1::2] = values & 1
    return np.packbits(bits).tobytes()


def modulate(data: bytes, p: FskParams = FskParams()) -> np.ndarray:
    """Turn bytes into a 4-FSK audio signal (peak amplitude 1.0)."""
    if not data:
        raise ValueError("Nothing to modulate")

    tone_index = GRAY[bytes_to_symbols(data)]
    freq_per_symbol = p.tones[tone_index] + p.hop_of(np.arange(len(tone_index)))
    # The frequency for every single sample (each symbol repeated sps times).
    inst_freq = np.repeat(freq_per_symbol, p.samples_per_symbol)

    # Continuous phase: phase is the running sum (integral) of frequency.
    # Changing the frequency changes only the slope of the phase, never jumps it.
    phase = 2 * np.pi * np.cumsum(inst_freq) / p.sample_rate
    signal = np.sin(phase)

    # 1 ms raised-cosine fade in/out so the burst does not start or end with a
    # click. Short compared with a 4 ms symbol, so detection is unaffected.
    ramp_len = int(0.001 * p.sample_rate)
    ramp = 0.5 - 0.5 * np.cos(np.pi * np.arange(ramp_len) / ramp_len)
    signal[:ramp_len] *= ramp
    signal[-ramp_len:] *= ramp[::-1]
    return signal


def _tone_magnitudes(samples, n_bytes, p, freq_offset_hz, first_symbol=0) -> np.ndarray:
    """Correlation magnitude of every symbol with every tone: shape (n_symbols, 4).

    first_symbol: index of the first symbol within the block (sets the hops).
    """
    n_symbols = n_bytes * SYMBOLS_PER_BYTE
    sps = p.samples_per_symbol
    needed = n_symbols * sps
    if len(samples) < needed:
        raise ValueError(f"Audio ends too early: need {needed} samples, have {len(samples)}")

    # One row per symbol: shape (n_symbols, sps).
    blocks = samples[:needed].reshape(n_symbols, sps)

    # Reference complex tones e^(-j*2*pi*f*n/fs), one row per tone: shape (4, sps).
    # freq_offset_hz moves them to where the received tones actually are.
    n = np.arange(sps)
    hops = p.hop_of(first_symbol + np.arange(n_symbols))
    out = np.empty((n_symbols, len(p.tones)))
    for h in np.unique(hops):  # one set of reference tones per hop position
        refs = np.exp(-2j * np.pi * np.outer(p.tones + h + freq_offset_hz, n) / p.sample_rate)
        # Matrix product = correlate every block with every tone at once
        # (equivalent to 4 Goertzel filters per symbol).
        sel = hops == h
        out[sel] = np.abs(blocks[sel] @ refs.T)
    return out


def demodulate(
    samples: np.ndarray,
    n_bytes: int,
    p: FskParams = FskParams(),
    freq_offset_hz: float = 0.0,
    first_symbol: int = 0,
) -> bytes:
    """Recover n_bytes from audio that starts exactly at the first symbol.

    freq_offset_hz: known shift of the received tones (estimated by the
    preamble). The reference tones are moved by the same amount.
    """
    mags = _tone_magnitudes(samples, n_bytes, p, freq_offset_hz, first_symbol)
    tone_index = np.argmax(mags, axis=1)  # strongest tone in each symbol
    return symbols_to_bytes(GRAY_INV[tone_index])


def demodulate_with_quality(
    samples: np.ndarray,
    n_bytes: int,
    p: FskParams = FskParams(),
    freq_offset_hz: float = 0.0,
    first_symbol: int = 0,
) -> tuple[bytes, np.ndarray]:
    """Like demodulate(), plus a reliability number for every byte.

    quality[i] = level of the weakest of byte i's 4 symbols, relative to the
    median symbol level of this stretch of audio. ~1.0 = normal signal,
    near 0 = no signal there (a dropout). It is used to mark RS erasures.
    """
    mags = _tone_magnitudes(samples, n_bytes, p, freq_offset_hz, first_symbol)
    tone_index = np.argmax(mags, axis=1)
    strongest = mags[np.arange(len(mags)), tone_index]   # level of each symbol
    level = strongest / max(np.median(strongest), 1e-12)  # relative to typical
    quality = level.reshape(n_bytes, SYMBOLS_PER_BYTE).min(axis=1)
    return symbols_to_bytes(GRAY_INV[tone_index]), quality


# --- Modem interface (see modem.py) -----------------------------------------

from math import comb  # noqa: E402  (kept next to the theory code that uses it)

from .modem import DemodResult, Modem  # noqa: E402

# Timing tracking. A 16 s block drifts by up to 77 samples at 100 ppm, too much
# for one fixed alignment, so the block is demodulated in segments of
# SEGMENT_BYTES (64 bytes = 256 symbols = ~1 s). The first segment searches
# +-48 samples around the expected start; every following segment searches only
# +-8 samples around where the previous one was found. Step 2 samples = 1 % of
# a symbol, a negligible misalignment.
SEGMENT_BYTES = 64
FIRST_SEARCH = range(-48, 49, 4)
TRACK_SEARCH = range(-8, 9, 2)
# Loop filter: move only half-way towards each new estimate. The energy peak is
# flat (4 samples off costs ~2 % energy), so single estimates jitter with noise
# by +-10 samples; averaging removes that, while a clock drift of at most ~5
# samples per segment (100 ppm) is still followed with a lag of a few samples.
TRACK_GAIN = 0.5


def soft_bits(mags: np.ndarray) -> np.ndarray:
    """Soft bits (LLRs, positive = 0) from the tone magnitudes, shape (n_symbols, 4).

    Max-log approximation for non-coherent FSK: for every bit of the 2-bit
    symbol, (strongest tone energy among symbols with that bit = 0) minus
    (strongest among those with bit = 1). A clear tone gives a large value; a
    dropout (all tones weak) or a tie gives a value near 0. Bit order matches
    demodulate(): high bit first.
    """
    energy = mags ** 2
    values = GRAY_INV[np.arange(4)]          # 2-bit value carried by each tone
    out = np.empty((len(mags), 2))
    for j, shift in enumerate((1, 0)):       # high bit, then low bit
        zero = ((values >> shift) & 1) == 0
        out[:, j] = energy[:, zero].max(axis=1) - energy[:, ~zero].max(axis=1)
    return out.ravel()


# The segment header's modulation (see the module docstring and header.py).
HEADER_PARAMS = FskParams(baud=62.5, hop=(0.0, 62.5, 125.0, 187.5))


class FskModem(Modem):
    name = "fsk4"
    description = "4-FSK, 250 baud, tones 1000-1750 Hz, constant envelope"

    def __init__(self, params: FskParams = FskParams(), name: str | None = None,
                 description: str | None = None):
        self.p = params
        self.sample_rate = params.sample_rate
        if name:
            self.name = name
        if description:
            self.description = description

    @property
    def bit_rate(self) -> float:
        return self.p.bit_rate

    def samples_for_bytes(self, n_bytes: int) -> int:
        return self.p.samples_for_bytes(n_bytes)

    def modulate_block(self, data: bytes) -> np.ndarray:
        return modulate(data, self.p)

    def modulate_blocks(self, blocks: list[bytes]) -> np.ndarray:
        # FSK blocks are byte-aligned anyway: modulate everything as one
        # continuous-phase signal, so there are no phase jumps (clicks) between blocks.
        return modulate(b"".join(blocks), self.p)

    def _best_offset(self, samples, seg_start, n_bytes, around, search, df, k0=0):
        """Shift (relative to seg_start) where the chosen tones are strongest."""
        need = self.p.samples_for_bytes(n_bytes)
        best_off, best_score = None, -1.0
        for off in (around + o for o in search):
            s = seg_start + off
            if s < 0 or s + need > len(samples):
                continue
            mags = _tone_magnitudes(samples[s:], n_bytes, self.p, df, k0)
            score = mags.max(axis=1).sum()  # total energy of the chosen tones
            if score > best_score:
                best_off, best_score = off, score
        if best_off is None:
            raise ValueError("Audio ends too early for this block")
        return best_off

    def demodulate_block(self, samples, start, n_bytes, freq_offset_hz=0.0,
                         clock_ratio=None) -> DemodResult:
        # clock_ratio is not needed: the segment-wise timing search follows the drift.
        data, quality, llrs = [], [], []
        off = None
        for first in range(0, n_bytes, SEGMENT_BYTES):
            n = min(SEGMENT_BYTES, n_bytes - first)
            seg_start = start + self.p.samples_for_bytes(first)
            k0 = first * SYMBOLS_PER_BYTE  # symbol index of this segment (for the hops)
            if off is None:
                off = self._best_offset(samples, seg_start, n, 0, FIRST_SEARCH, freq_offset_hz, k0)
            else:
                best = self._best_offset(samples, seg_start, n, off, TRACK_SEARCH,
                                         freq_offset_hz, k0)
                off = off + int(round(TRACK_GAIN * (best - off)))
            seg = samples[seg_start + off:]
            d, q = demodulate_with_quality(seg, n, self.p, freq_offset_hz, k0)
            data.append(d)
            quality.append(q)
            llrs.append(soft_bits(_tone_magnitudes(seg, n, self.p, freq_offset_hz, k0)))
        # Report the drift at the END of the block: that is where the next block starts.
        return DemodResult(b"".join(data), np.concatenate(quality), float(off),
                           np.concatenate(llrs))

    # --- theory: non-coherent orthogonal 4-FSK in AWGN ---

    def theory_ser(self, snr_db):
        """Symbol error rate. SNR (3 kHz) -> Es/N0 = SNR * 3000 / baud.
        Ps = sum_{k=1}^{M-1} (-1)^(k+1) C(M-1,k)/(k+1) exp(-k/(k+1) Es/N0)."""
        m = 4
        esn0 = 10 ** (np.asarray(snr_db, dtype=float) / 10) * 3000.0 / self.p.baud
        return sum((-1) ** (k + 1) * comb(m - 1, k) / (k + 1) * np.exp(-k / (k + 1) * esn0)
                   for k in range(1, m))

    def theory_ber(self, snr_db):
        """All 3 wrong symbols are equally likely; BER = Ps * (M/2)/(M-1) = Ps * 2/3."""
        return self.theory_ser(snr_db) * 2 / 3

    def theory_byte_error(self, snr_db):
        """A byte = 4 symbols; it is wrong if any of them is wrong."""
        return 1 - (1 - self.theory_ser(snr_db)) ** SYMBOLS_PER_BYTE
