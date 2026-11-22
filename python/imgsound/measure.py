"""Measurements: bit error rate, packet loss and image success over a channel.

Per trial:
* BER (raw, before FEC) - "genie-aided": the receiver finds the preamble
  itself, then we demodulate the whole stream using its KNOWN length and
  compare bit by bit with what was sent. This measures the modem alone.
* Codeword (packet) failure rate - codewords that Reed-Solomon could not fix
  or whose CRC failed. This is what the fountain code (M4) will have to cover.
* image_ok - the real receiver recovered every packet and the image is
  bit-exact.

Theory functions give the expected values on the ideal (AWGN) channel. If the
measurement disagrees with them, the measurement or the code is wrong.
"""

from dataclasses import dataclass
from math import comb

import numpy as np
from scipy.stats import binom

from . import channel, fec, modem_fsk, pipeline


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
) -> TrialResult:
    """Send one random payload through the channel and measure the result."""
    payload = rng.bytes(payload_len)  # random bytes behave like compressed data
    stream = pipeline.build_stream(payload, params=params)
    n_bits = len(stream) * 8
    n_codewords = len(stream) // fec.CODEWORD_SIZE

    tx = pipeline.transmit(payload, params=params)
    rx = channel.simulate(tx, model, params.fsk.sample_rate, snr_db, rng)

    try:
        data_start, s = pipeline.find_data_start(rx, params)
        rx_stream = modem_fsk.demodulate(rx[data_start:], len(stream), params.fsk,
                                         s.freq_offset_hz)
        bit_errors = count_bit_errors(stream, rx_stream)
    except (pipeline.ReceiveError, ValueError):
        bit_errors = n_bits // 2  # lost sync: no better than guessing

    try:
        r = pipeline.receive(rx, params)
        return TrialResult(bit_errors, n_bits, r.codewords_total, r.codewords_failed,
                           r.ok and r.payload == payload)
    except pipeline.ReceiveError:
        return TrialResult(bit_errors, n_bits, n_codewords, n_codewords, False)


# --- theory for the ideal AWGN channel --------------------------------------

def theory_ser_4fsk(snr_db, fsk: modem_fsk.FskParams = modem_fsk.FskParams()):
    """Symbol error rate of non-coherent orthogonal 4-FSK in AWGN.

    SNR (in 3 kHz) -> Es/N0 = SNR * 3000 / symbol_rate.
        Ps = sum_{k=1}^{M-1} (-1)^(k+1) * C(M-1, k) / (k+1) * exp(-k/(k+1) * Es/N0)
    """
    m = 4
    snr = 10 ** (np.asarray(snr_db, dtype=float) / 10)
    esn0 = snr * channel.NOISE_REF_BW_HZ / fsk.baud
    return sum((-1) ** (k + 1) * comb(m - 1, k) / (k + 1) * np.exp(-k / (k + 1) * esn0)
               for k in range(1, m))


def theory_ber_4fsk(snr_db, fsk: modem_fsk.FskParams = modem_fsk.FskParams()):
    """Bit error rate. With orthogonal tones all 3 wrong symbols are equally
    likely; on average they differ from the right one in 4/3 of 2 bits, so
    BER = Ps * (M/2) / (M-1) = Ps * 2/3."""
    return theory_ser_4fsk(snr_db, fsk) * 2 / 3


def theory_codeword_failure(snr_db, rs_parity: int,
                            fsk: modem_fsk.FskParams = modem_fsk.FskParams()):
    """Probability that a 255-byte RS codeword has more than parity/2 bad bytes.

    A byte = 4 symbols; it is bad if any of its symbols is wrong. Symbol errors
    are independent in AWGN, so the number of bad bytes is binomial(255, p_byte).
    """
    p_byte = 1 - (1 - theory_ser_4fsk(snr_db, fsk)) ** modem_fsk.SYMBOLS_PER_BYTE
    return binom.sf(rs_parity // 2, fec.CODEWORD_SIZE, p_byte)  # P(errors > t)
