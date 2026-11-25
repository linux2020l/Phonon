"""Common modem interface, so the pipeline works with any modem.

The pipeline hands the modem one interleaver block at a time (D x 255 bytes).
A modem must:
  * map a block to a fixed number of samples (samples_for_bytes), so the
    receiver knows where every block starts;
  * demodulate a block starting at a given sample index, and report
      - the bytes,
      - a per-byte quality (~1 normal, ~0 = no signal; used for RS erasures),
      - how many samples later than expected the block really started
        (timing drift between TX and RX clocks). The pipeline adds this to
        the start of the next block, so the receiver tracks the drift.

Available modems: see MODEMS / get_modem().
"""

from dataclasses import dataclass
from functools import lru_cache

import numpy as np


@dataclass
class DemodResult:
    data: bytes
    quality: np.ndarray          # one value per byte
    timing_offset: float         # samples; > 0 = block started later than expected
    # Soft bits for LDPC: one log-likelihood ratio per bit (positive = 0 more
    # likely), in the same bit order as `data`. Only the RELATIVE size matters.
    llr: np.ndarray | None = None
    # OFDM only (None / 0 for FSK), for the receiver's second pass over a
    # segment (pipeline._decode_segment): the frequency offset still left after
    # the caller's freq_offset_hz, measured from the pilots (Hz), and this
    # block's channel per carrier with timing and common phase removed, plus
    # the number of pilot looks behind each value (0 = not seen).
    freq_residual_hz: float = 0.0
    channel: np.ndarray | None = None
    channel_looks: np.ndarray | None = None


class Modem:
    """Base class. Subclasses: modem_fsk.FskModem, modem_ofdm.OfdmModem."""

    name: str = "?"
    description: str = ""
    sample_rate: int = 48000

    @property
    def bit_rate(self) -> float:
        """Raw modem bit rate in bit/s (before FEC and packet overhead)."""
        raise NotImplementedError

    def samples_for_bytes(self, n_bytes: int) -> int:
        raise NotImplementedError

    def modulate_block(self, data: bytes) -> np.ndarray:
        """One block -> samples (peak amplitude <= 1.0)."""
        raise NotImplementedError

    def modulate_blocks(self, blocks: list[bytes]) -> np.ndarray:
        return np.concatenate([self.modulate_block(b) for b in blocks])

    def demodulate_block(self, samples: np.ndarray, start: int, n_bytes: int,
                         freq_offset_hz: float = 0.0,
                         clock_ratio: float | None = None) -> DemodResult:
        """clock_ratio: recording samples per sent sample (clock error), if the
        caller knows it; None = unknown."""
        raise NotImplementedError

    # Theory on the AWGN channel, used by measure/sweep to check the implementation.
    def theory_ber(self, snr_db):
        raise NotImplementedError

    def theory_byte_error(self, snr_db):
        """Probability that a byte has at least one bit error (independent bits)."""
        return 1 - (1 - self.theory_ber(snr_db)) ** 8


# fsk4, then "<profile>-<modulation>" for the OFDM profiles (see modem_ofdm.py).
MODEMS = ["fsk4"] + [f"{p}-{m}" for p in ("narrow", "acoustic", "wide", "room", "air")
                     for m in ("bpsk", "qpsk", "16qam")]
# EXPERIMENTAL (2026-11-25): 64QAM for very clean channels only. Simulated 31-41
# kbit/s on air; live acoustically at ~1 m it failed (carrier SNR 9-15 dB, needs
# 19-24): for the audio cable (wide) or the phone right at the speaker.
MODEMS += ["wide-64qam", "air-64qam"]


@lru_cache(maxsize=None)
def get_modem(name: str) -> Modem:
    """Modem by name (cached: building an OFDM modem precomputes tables)."""
    from . import modem_fsk, modem_ofdm  # local import avoids a circular import
    if name == "fsk4":
        return modem_fsk.FskModem()
    if name.endswith("-analog"):  # analog picture modems (imgsound.analog, not in MODEMS)
        from . import analog
        return analog.get_modem(name)
    if name == "header-fsk4":  # header only, not a data modem (not in MODEMS)
        return modem_fsk.FskModem(modem_fsk.HEADER_PARAMS, "header-fsk4",
                                  "4-FSK, 62.5 baud, frequency hopping (segment header)")
    profile, _, modulation = name.partition("-")
    if profile in modem_ofdm.PROFILES and modulation in modem_ofdm.MODULATIONS:
        return modem_ofdm.OfdmModem(modem_ofdm.PROFILES[profile], modulation,
                                    modem_ofdm.DEFAULT_PAPR_DB[modulation])
    raise ValueError(f"Unknown modem {name!r}; choose from {MODEMS}")
