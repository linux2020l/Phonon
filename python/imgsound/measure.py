"""Measurements: bit error rate (BER) and image success rate over a channel.

Two numbers per trial:
* BER - "genie-aided": the receiver finds the preamble itself, but then we
  demodulate the frame using its KNOWN length and compare bit by bit with what
  was sent. This measures the modem alone, even when the header is corrupted.
* image_ok - the real receiver (pipeline.receive) recovered the payload with a
  correct CRC. Without FEC this needs every single bit right, so it is the
  "cliff": it falls from 100 % to 0 % over a few dB.
"""

from dataclasses import dataclass
from math import comb

import numpy as np

from . import channel, framing, modem_fsk, pipeline


@dataclass
class TrialResult:
    bit_errors: int
    n_bits: int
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
    params: modem_fsk.FskParams = modem_fsk.FskParams(),
) -> TrialResult:
    """Send one random payload through the channel and measure the result."""
    payload = rng.bytes(payload_len)  # random bytes behave like compressed data
    frame = framing.build_frame(payload)
    n_bits = len(frame) * 8

    tx = pipeline.transmit(payload, params=params)
    rx = channel.simulate(tx, model, params.sample_rate, snr_db, rng)

    try:
        data_start, s = pipeline.find_data_start(rx, params)
        rx_frame = modem_fsk.demodulate(rx[data_start:], len(frame), params, s.freq_offset_hz)
        bit_errors = count_bit_errors(frame, rx_frame)
    except (pipeline.ReceiveError, ValueError):
        bit_errors = n_bits // 2  # lost sync: no better than guessing

    try:
        result = pipeline.receive(rx, params)
        image_ok = result.crc_ok and result.payload == payload
    except pipeline.ReceiveError:
        image_ok = False

    return TrialResult(bit_errors, n_bits, image_ok)


def theory_ber_4fsk(snr_db, params: modem_fsk.FskParams = modem_fsk.FskParams()):
    """Textbook BER of non-coherent orthogonal 4-FSK in AWGN.

    SNR (in 3 kHz) -> Eb/N0:  Eb/N0 = SNR * 3000 / bit_rate.
    Symbol error rate for non-coherent orthogonal M-FSK:
        Ps = sum_{k=1}^{M-1} (-1)^(k+1) * C(M-1, k) / (k+1) * exp(-k/(k+1) * Es/N0)
    With orthogonal tones every wrong symbol is equally likely, so
        BER = Ps * (M/2) / (M-1).
    """
    m = 4
    snr = 10 ** (np.asarray(snr_db, dtype=float) / 10)
    esn0 = snr * channel.NOISE_REF_BW_HZ / params.bit_rate * modem_fsk.BITS_PER_SYMBOL
    ps = sum((-1) ** (k + 1) * comb(m - 1, k) / (k + 1) * np.exp(-k / (k + 1) * esn0)
             for k in range(1, m))
    return ps * (m / 2) / (m - 1)
