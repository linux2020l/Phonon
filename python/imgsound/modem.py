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
                         freq_offset_hz: float = 0.0) -> DemodResult:
        raise NotImplementedError

    # Theory on the AWGN channel, used by measure/sweep to check the implementation.
    def theory_ber(self, snr_db):
        raise NotImplementedError

    def theory_byte_error(self, snr_db):
        """Probability that a byte has at least one bit error (independent bits)."""
        return 1 - (1 - self.theory_ber(snr_db)) ** 8


MODEMS = ["fsk4", "ofdm-bpsk", "ofdm-qpsk", "ofdm-16qam"]


@lru_cache(maxsize=None)
def get_modem(name: str) -> Modem:
    """Modem by name (cached: building an OFDM modem precomputes tables)."""
    from . import modem_fsk, modem_ofdm  # local import avoids a circular import
    if name == "fsk4":
        return modem_fsk.FskModem()
    if name.startswith("ofdm-"):
        return modem_ofdm.OfdmModem(name, modem_ofdm.DEFAULT_PAPR_DB[name])
    raise ValueError(f"Unknown modem {name!r}; choose from {MODEMS}")
