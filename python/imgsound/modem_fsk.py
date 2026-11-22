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
    baud: int = 250              # symbols per second
    base_freq: float = 1000.0    # Hz, frequency of tone 0
    spacing: float = 250.0       # Hz, distance between adjacent tones

    def __post_init__(self):
        if self.sample_rate % self.baud != 0:
            raise ValueError("sample_rate must be a multiple of baud "
                             "(each symbol must be a whole number of samples)")
        if self.spacing % self.baud != 0:
            raise ValueError("spacing must be a multiple of baud (orthogonal tones)")

    @property
    def samples_per_symbol(self) -> int:
        return self.sample_rate // self.baud

    @property
    def tones(self) -> np.ndarray:
        return self.base_freq + self.spacing * np.arange(2**BITS_PER_SYMBOL)

    @property
    def bit_rate(self) -> int:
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
    freq_per_symbol = p.tones[tone_index]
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


def _tone_magnitudes(samples, n_bytes, p, freq_offset_hz) -> np.ndarray:
    """Correlation magnitude of every symbol with every tone: shape (n_symbols, 4)."""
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
    refs = np.exp(-2j * np.pi * np.outer(p.tones + freq_offset_hz, n) / p.sample_rate)

    # Matrix product = correlate every block with every tone at once
    # (equivalent to 4 Goertzel filters per symbol).
    return np.abs(blocks @ refs.T)


def demodulate(
    samples: np.ndarray,
    n_bytes: int,
    p: FskParams = FskParams(),
    freq_offset_hz: float = 0.0,
) -> bytes:
    """Recover n_bytes from audio that starts exactly at the first symbol.

    freq_offset_hz: known shift of the received tones (estimated by the
    preamble). The reference tones are moved by the same amount.
    """
    mags = _tone_magnitudes(samples, n_bytes, p, freq_offset_hz)
    tone_index = np.argmax(mags, axis=1)  # strongest tone in each symbol
    return symbols_to_bytes(GRAY_INV[tone_index])


def demodulate_with_quality(
    samples: np.ndarray,
    n_bytes: int,
    p: FskParams = FskParams(),
    freq_offset_hz: float = 0.0,
) -> tuple[bytes, np.ndarray]:
    """Like demodulate(), plus a reliability number for every byte.

    quality[i] = level of the weakest of byte i's 4 symbols, relative to the
    median symbol level of this stretch of audio. ~1.0 = normal signal,
    near 0 = no signal there (a dropout). It is used to mark RS erasures.
    """
    mags = _tone_magnitudes(samples, n_bytes, p, freq_offset_hz)
    tone_index = np.argmax(mags, axis=1)
    strongest = mags[np.arange(len(mags)), tone_index]   # level of each symbol
    level = strongest / max(np.median(strongest), 1e-12)  # relative to typical
    quality = level.reshape(n_bytes, SYMBOLS_PER_BYTE).min(axis=1)
    return symbols_to_bytes(GRAY_INV[tone_index]), quality
