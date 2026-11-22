"""Measurements: bit error rate, packet loss and image success over a channel.

Per trial:
* BER (raw, before FEC): the bytes the receiver demodulated, compared bit by
  bit with what was sent. (The receiver stops early once the image is
  recovered, so BER covers the blocks it actually demodulated.)
* Codeword (packet) failure rate - codewords that Reed-Solomon could not fix
  or whose CRC failed. This is what the fountain code has to cover.
* image_ok - the real receiver recovered the image bit-exactly.

Theory functions give the expected values on the ideal (AWGN) channel. If the
measurement disagrees with them, the measurement or the code is wrong.
"""

from dataclasses import dataclass

import numpy as np
from scipy.stats import binom

from . import channel, fec, pipeline
from .modem import get_modem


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
    params: pipeline.ProtocolParams = pipeline.DEFAULT_PARAMS,
    snr_reference: str = "average",
) -> TrialResult:
    """Send one random payload through the channel and measure the result.

    snr_reference: "average" or "peak", see channel.simulate().
    """
    payload = rng.bytes(payload_len)  # random bytes behave like compressed data
    stream = pipeline.build_stream(payload, params=params)

    tx = pipeline.transmit(payload, params=params)
    rx = channel.simulate(tx, model, params.sample_rate, snr_db, rng, snr_reference)

    try:
        r = pipeline.receive(rx, params)
    except pipeline.ReceiveError as e:
        n_codewords = len(stream) // fec.CODEWORD_SIZE
        n = len(e.raw_stream)
        if n:  # demodulated, but no packet survived: the raw BER is still real
            return TrialResult(count_bit_errors(stream[:n], e.raw_stream), n * 8,
                               n_codewords, n_codewords, False)
        # No preamble found: as bad as guessing every bit.
        return TrialResult(len(stream) * 4, len(stream) * 8, n_codewords, n_codewords, False)

    n = len(r.raw_stream)
    errors = count_bit_errors(stream[:n], r.raw_stream) if n else 0
    return TrialResult(errors, max(n, 1) * 8, r.codewords_total, r.codewords_failed,
                       r.ok and r.payload == payload)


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
    return binom.sf(rs_parity // 2, fec.CODEWORD_SIZE, p_byte)  # P(errors > t)
