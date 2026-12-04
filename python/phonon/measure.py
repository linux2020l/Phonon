"""Measurements: bit error rate, packet loss and image success over a channel,
with the Rust core sending and receiving (DECISIONS I4: what the apps run).

Per trial:
* BER (raw, before FEC): the bytes the core's receiver demodulated, compared bit by
  bit with the blocks the core's transmitter put into the modem. (The receiver stops
  early once the image is recovered, so BER covers the blocks it actually demodulated.)
* Codeword (packet) failure rate - codewords the FEC could not fix or whose CRC
  failed. This is what the fountain code has to cover.
* image_ok - the receiver recovered the payload bit-exactly.

Only the channel is Python (channel.py: the radio and room models, a lab tool, not
the protocol). Theory functions give the expected values on the ideal (AWGN) channel.
If the measurement disagrees with them, the measurement or the code is wrong.
"""

from dataclasses import dataclass
from functools import lru_cache

import numpy as np
from scipy.stats import binom

import phonon_core as core

from . import channel
from .modem import get_modem   # theory formulas only (to move here with I4 step 4)

SAMPLE_RATE = 48000
CODEWORD_SIZE = 255   # bytes of one FEC codeword (RS(255, k); LDPC codewords are as long)


@dataclass(frozen=True)
class Config:
    """The transmission settings a measurement compares (the core's TxParams).

    fec None = the modem's default; depth None = the default depth; repair = the
    fraction of fountain repair symbols (0.2 = +20 %); fm_emphasis_comp = the
    transmitter's FM pre-emphasis compensation."""
    modem: str = "fsk4"
    fec: str | None = None
    rs_parity: int = 32
    depth: int | None = None
    repair: float = 0.2
    use_erasures: bool = True
    fm_emphasis_comp: bool = False

    @staticmethod
    def of(params) -> "Config":
        """A Config, or the same settings from anything with pipeline.ProtocolParams'
        fields (the older tests and experiments pass those)."""
        if isinstance(params, Config):
            return params
        return Config(modem=params.modem, fec=params.fec, rs_parity=params.rs_parity,
                      depth=params.interleave_depth, repair=params.repair_fraction,
                      use_erasures=params.use_erasures,
                      fm_emphasis_comp=getattr(params, "fm_emphasis_comp", False))

    def transmit(self, payload: bytes) -> tuple[np.ndarray, list[bytes], dict]:
        """(signal, the blocks as they go into the modem, info) from the core;
        info: label, airtime_s, bit_rate, fec, rs_parity, depth, repair."""
        sig, blocks, info = core.transmit_measured(payload, self.modem, self.fec, self.rs_parity,
                                                   self.depth, self.repair, self.fm_emphasis_comp)
        return np.frombuffer(sig, dtype="<f8"), blocks, info

    def info(self, n_bytes: int) -> dict:
        """label, airtime_s for an n_bytes payload, bit_rate (data bits per second of
        the modem), and the settings with the defaults filled in."""
        return _info(self, n_bytes)


def transmit_payload(payload: bytes, modem: str, fm_emphasis_comp: bool = False,
                     lead_in_s: float = 0.0, depth: int | None = None) -> np.ndarray:
    """One opaque payload (raw layout, one object) with the modem's default FEC, depth and
    repair, by the core's transmitter (the apps'): what E32 / E33 send through a channel.
    lead_in_s: a tone before the first preamble (a radio's VOX opening, E33); depth: the
    interleaving depth (None: the modem's default)."""
    sig, _ = core.transmit_objects_bytes([payload], (0, 0, 0, 1, 1), 1, modem, lead_in_s=lead_in_s,
                                         fm_emphasis_comp=fm_emphasis_comp, depth=depth)
    return np.frombuffer(sig, dtype="<f8").copy()


@lru_cache(maxsize=64)
def _info(cfg: Config, n_bytes: int) -> dict:
    return cfg.transmit(bytes(n_bytes))[2]


@dataclass
class TrialResult:
    bit_errors: int
    n_bits: int
    codewords_total: int
    codewords_failed: int
    image_ok: bool


def count_bit_errors(a: bytes, b: bytes) -> int:
    """Number of differing bits between two equal-length byte strings."""
    diff = np.frombuffer(a, np.uint8) ^ np.frombuffer(b, np.uint8)
    return int(np.unpackbits(diff).sum())


def run_trial(
    model: channel.ChannelModel,
    snr_db: float | None,
    payload_len: int,
    rng: np.random.Generator,
    config=Config(),
    snr_reference: str = "average",
) -> TrialResult:
    """Send one random payload through the channel and measure the result.

    config: a Config (or ProtocolParams-like settings, Config.of).
    snr_reference: "average" or "peak", see channel.simulate().
    """
    cfg = Config.of(config)
    payload = rng.bytes(payload_len)  # random bytes behave like compressed data
    tx, blocks, info = cfg.transmit(payload)
    rx = channel.simulate(tx, model, SAMPLE_RATE, snr_db, rng, snr_reference)
    result, error, raw = core.receive_measured(np.ascontiguousarray(rx, dtype="<f8").tobytes(),
                                               cfg.use_erasures)

    # BER over the blocks the receiver demodulated (by block number)
    errors = bits = 0
    for i, data in raw.items():
        if 0 <= i < len(blocks):
            errors += count_bit_errors(blocks[i], data)
            bits += len(data) * 8

    if result is None:
        n_codewords = len(blocks) * info["depth"]
        if bits:  # demodulated, but no packet survived: the raw BER is still real
            return TrialResult(errors, bits, n_codewords, n_codewords, False)
        # Nothing demodulated (no preamble / header): as bad as guessing every bit.
        n_stream = sum(len(b) for b in blocks)
        return TrialResult(n_stream * 4, n_stream * 8, n_codewords, n_codewords, False)

    objects = dict(result["objects"])
    ok = len(objects) == 1 and objects.get(0) == payload
    return TrialResult(errors, max(bits, 1), result["codewords_total"], result["codewords_failed"], ok)


# --- theory for the ideal AWGN channel --------------------------------------

def theory_ber(snr_db, modem: str = "fsk4"):
    """Raw BER of the modem in AWGN at this SNR (in 3 kHz)."""
    return get_modem(modem).theory_ber(snr_db)


def theory_codeword_failure(snr_db, rs_parity: int, modem: str = "fsk4"):
    """Probability that a 255-byte RS codeword has more than parity/2 bad bytes.

    Byte errors are taken as independent (true for AWGN), so the number of bad
    bytes in a codeword is binomial(255, p_byte).
    """
    p_byte = get_modem(modem).theory_byte_error(snr_db)
    return binom.sf(rs_parity // 2, CODEWORD_SIZE, p_byte)  # P(errors > t)
