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

Custom band (header v5): an OFDM modem name may end in "@LO-HI" (Hz, multiples
of BAND_STEP_HZ), e.g. "narrow-qpsk@1000-2000": the same modem (carrier
spacing, prefix, receiver settings) on the carriers inside LO..HI. The band
travels in the segment header, so the receiver still needs no settings.
"""

import dataclasses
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
    # OFDM: the block's SNR per carrier (Es/N0, dB, median over the carriers) from the
    # pilots, for a receiver display (rx_status); None = not measured (FSK).
    snr_db: float | None = None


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


# fsk4, then "<profile>-<modulation>" for the OFDM profiles (see modem_ofdm.py):
# narrow = radio (25 Hz carriers, 8 ms prefix, follows HF fading), air = close
# acoustics and cable (12.5 Hz carriers, 20 ms prefix), room = speaker -> mic at
# a distance (12.5 Hz, 45 ms prefix: at ~2 m only room-bpsk decoded, hardware
# run 9). Any other band: a custom band ("@LO-HI", below). The acoustic and wide
# modems were removed on 2026-11-26 (air does their jobs better; DESIGN 4.2),
# their header ids retired.
MODEMS = ["fsk4"] + [f"{p}-{m}" for p in ("narrow", "room", "air")
                     for m in ("bpsk", "qpsk", "16qam")]
# EXPERIMENTAL (2026-11-25): 64QAM for very clean channels only. Simulated 31-41
# kbit/s on air; live with the phone right at the speaker it decoded a 4K picture,
# at ~1 m it failed (carrier SNR 9-15 dB, needs 19-24). Also for the audio cable.
MODEMS += ["air-64qam"]
# EXPERIMENTAL (2026-11-26, E12): 8 / 10 bits per carrier, for the audio cable only
# (simulated: all decoded from 33 / 39 dB in 3 kHz; the air path gives ~23 dB per carrier).
MODEMS += ["air-256qam", "air-1024qam", "air-4096qam"]
# EXPERIMENTAL (2026-11-26): near ultrasound, 17.4-20.4 kHz (phonon.ultra): the
# get_modem object is the BASEBAND modem (400-3400 Hz); pipeline.transmit_objects
# shifts the whole transmission up, pipeline.receive / stream shift it down.
# 1024QAM and up are left out: they need ~36 dB on every carrier, and a phone
# speaker at 19 kHz is 10-20 dB weaker than at 2 kHz (not measured yet).
MODEMS += [f"ultra-{m}" for m in ("bpsk", "qpsk", "16qam", "64qam", "256qam")]
# EXPERIMENTAL (2026-11-27, E23): 1024QAM with the carriers below 2.7 kHz at 64QAM.
MODEMS += ["air-1024qam-lo64"]


def base_modulation(name: str) -> str:
    """The (main) modulation of a modem name, for rules by modulation: "air-16qam" ->
    "16qam", "air-1024qam-lo64" -> "1024qam" (modem_ofdm.UNEVEN), "fsk4" -> "fsk4"."""
    from . import modem_ofdm
    base = split_band(name)[0]
    if base in modem_ofdm.UNEVEN:
        return modem_ofdm.UNEVEN[base][1]
    return base.partition("-")[2] or base


# --- custom band --------------------------------------------------------------
BAND_STEP_HZ = 100          # the header stores the edges in these units (one byte each)
MIN_BAND_WIDTH_HZ = 500
MAX_BAND_HZ = 20000
# The preamble (7 tones 775-1960 Hz, chirp 800-2000 Hz, sync.py) and the robust
# header (1000-1937.5 Hz, modem_fsk.HEADER_PARAMS) are not moved with the band:
# every band must contain this, or the receiver cannot find or read a segment.
# The preamble's 775 Hz tone may fall outside: it is one of 7 (see DESIGN).
SYNC_BAND_HZ = (1000, 2000)


def split_band(name: str) -> tuple[str, tuple[int, int] | None]:
    """"narrow-qpsk@1000-2000" -> ("narrow-qpsk", (1000, 2000)); no "@" -> (name, None)."""
    base, at, band = name.partition("@")
    if not at:
        return name, None
    lo, dash, hi = band.partition("-")
    if not dash or not lo.isdigit() or not hi.isdigit():
        raise ValueError(f"bad band in {name!r}: expected MODEM@LO-HI in Hz, e.g. @1000-2000")
    return base, (int(lo), int(hi))


def with_band(base: str, band: tuple[int, int] | None) -> str:
    """Inverse of split_band."""
    return base if band is None else f"{base}@{band[0]}-{band[1]}"


def band_problem(band: tuple[int, int]) -> str:
    """Why a custom band cannot be used ("" = it can)."""
    lo, hi = band
    if lo % BAND_STEP_HZ or hi % BAND_STEP_HZ:
        return f"band edges must be multiples of {BAND_STEP_HZ} Hz"
    if not 0 < lo < hi <= MAX_BAND_HZ:
        return f"band must lie within 0-{MAX_BAND_HZ} Hz, low edge below the high one"
    if hi - lo < MIN_BAND_WIDTH_HZ:
        return f"band must be at least {MIN_BAND_WIDTH_HZ} Hz wide"
    if lo > SYNC_BAND_HZ[0] or hi < SYNC_BAND_HZ[1]:
        return (f"band must contain {SYNC_BAND_HZ[0]}-{SYNC_BAND_HZ[1]} Hz "
                "(preamble and segment header)")
    return ""


def supports_band(base: str) -> bool:
    """Only the digital OFDM modems take a custom band (fsk4's tones are fixed,
    the analog modems not yet, the ultra modems not: their band is fixed)."""
    from . import modem_ofdm
    profile, _, modulation = base.partition("-")
    return (profile in modem_ofdm.PROFILES and profile != "ultra"
            and modulation in modem_ofdm.MODULATIONS)


def get_modem(name: str) -> Modem:
    """Modem by name, optionally with a custom band ("narrow-qpsk@1000-2000")."""
    base, band = split_band(name)
    return _get_modem(base, band)


@lru_cache(maxsize=None)
def _get_modem(name: str, band: tuple[int, int] | None) -> Modem:
    """Cached: building an OFDM modem precomputes tables."""
    from . import modem_fsk, modem_ofdm  # local import avoids a circular import
    if band is not None:
        if not supports_band(name):
            raise ValueError(f"{name} does not take a custom band (only OFDM: narrow-*, air-*, ...)")
        problem = band_problem(band)
        if problem:
            raise ValueError(f"{with_band(name, band)}: {problem}")
        profile, _, modulation = name.partition("-")
        p = dataclasses.replace(modem_ofdm.PROFILES[profile], band_hz=(float(band[0]), float(band[1])))
        m = modem_ofdm.OfdmModem(p, modulation, modem_ofdm.default_papr_db(profile, modulation))
        m.name = with_band(name, band)
        return m
    if name == "fsk4":
        return modem_fsk.FskModem()
    if name.endswith("-analog") or name.endswith("-ml"):  # analog / neural picture modems (phonon.analog / jscc, not in MODEMS)
        from . import analog
        return analog.get_modem(name)
    if name == "header-fsk4":  # header only, not a data modem (not in MODEMS)
        return modem_fsk.FskModem(modem_fsk.HEADER_PARAMS, "header-fsk4",
                                  "4-FSK, 62.5 baud, frequency hopping (segment header)")
    if name in modem_ofdm.UNEVEN:      # carriers below a frequency in another modulation (E23)
        profile, modulation, low, low_hz = modem_ofdm.UNEVEN[name]
        m = modem_ofdm.OfdmModem(modem_ofdm.PROFILES[profile], modulation,
                                 modem_ofdm.default_papr_db(profile, modulation),
                                 edge_modulation=low, core_hz=(low_hz, float("inf")))
        m.name = name
        return m
    profile, _, modulation = name.partition("-")
    if profile in modem_ofdm.PROFILES and modulation in modem_ofdm.MODULATIONS:
        return modem_ofdm.OfdmModem(modem_ofdm.PROFILES[profile], modulation,
                                    modem_ofdm.default_papr_db(profile, modulation))
    raise ValueError(f"Unknown modem {name!r}; choose from {MODEMS}")
