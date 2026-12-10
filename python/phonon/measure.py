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
                     lead_in_s: float = 0.0, depth: int | None = None,
                     papr_db: float | None = None) -> np.ndarray:
    """One opaque payload (raw layout, one object) with the modem's default FEC, depth and
    repair, by the core's transmitter (the apps'): what E32 / E33 send through a channel.
    lead_in_s: a tone before the first preamble (a radio's VOX opening, E33); depth: the
    interleaving depth (None: the modem's default); papr_db: the data blocks' PAPR target
    instead of the modem's default (live A/B only, abtest.py plan "papr"; headers unchanged)."""
    sig, _ = core.transmit_objects_bytes([payload], (0, 0, 0, 1, 1), 1, modem, lead_in_s=lead_in_s,
                                         fm_emphasis_comp=fm_emphasis_comp, depth=depth, papr_db=papr_db)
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

def _fsk_ser(snr_db, baud: float):
    """4-FSK (non-coherent, orthogonal tones) symbol error rate. SNR (3 kHz) -> Es/N0 =
    SNR * 3000 / baud. Ps = sum_{k=1}^{M-1} (-1)^(k+1) C(M-1,k)/(k+1) exp(-k/(k+1) Es/N0)."""
    from math import comb
    m = 4
    esn0 = 10 ** (np.asarray(snr_db, dtype=float) / 10) * 3000.0 / baud
    return sum((-1) ** (k + 1) * comb(m - 1, k) / (k + 1) * np.exp(-k / (k + 1) * esn0)
               for k in range(1, m))


def _ofdm_ebn0(snr_db, layout: dict):
    """SNR in 3 kHz -> Eb/N0 of the data bits. Power is shared equally by all carriers
    (pilots included) and the cyclic prefix carries no new information:
        Eb/N0 = SNR * 3000 * T_symbol / (n_carriers * bits_per_carrier)."""
    snr = 10 ** (np.asarray(snr_db, dtype=float) / 10)
    return snr * 3000.0 * (layout["symbol"] / SAMPLE_RATE) / (len(layout["carriers"]) * layout["bpc"])


def theory_ber(snr_db, modem: str = "fsk4"):
    """Raw BER of the modem in AWGN at this SNR (in 3 kHz). fsk4: all 3 wrong symbols
    equally likely, BER = Ps * 2/3. OFDM (coherent, perfect channel knowledge): BPSK and
    Gray QPSK Q(sqrt(2 Eb/N0)); denser: square Gray M-QAM, nearest neighbours,
    BER = 4/k (1 - 1/sqrt(M)) Q(sqrt(3 k Eb/N0 / (M - 1))), k = bits per carrier, M = 2^k
    (16QAM: 3/8 erfc(sqrt(0.4 Eb/N0)), the formula used here before 64QAM+ narrow / room)."""
    from scipy.special import erfc
    if modem == "fsk4":
        return _fsk_ser(snr_db, core.modem_facts(modem)["bit_rate"] / 2) * 2 / 3
    lay = core.ofdm_layout(modem)
    e = _ofdm_ebn0(snr_db, lay)
    k = lay["bpc"]
    if k <= 2:
        return 0.5 * erfc(np.sqrt(e))
    m = 2 ** k
    q = 0.5 * erfc(np.sqrt(3 * k * e / (m - 1) / 2))      # Q(x) = erfc(x / sqrt 2) / 2
    return 4 / k * (1 - 1 / np.sqrt(m)) * q


def theory_byte_error(snr_db, modem: str = "fsk4"):
    """Probability that a byte is wrong: fsk4 = 4 symbols, any of them wrong; OFDM = at
    least one of 8 independent bits wrong."""
    if modem == "fsk4":
        return 1 - (1 - _fsk_ser(snr_db, core.modem_facts(modem)["bit_rate"] / 2)) ** 4
    return 1 - (1 - theory_ber(snr_db, modem)) ** 8


def theory_codeword_failure(snr_db, rs_parity: int, modem: str = "fsk4"):
    """Probability that a 255-byte RS codeword has more than parity/2 bad bytes.

    Byte errors are taken as independent (true for AWGN), so the number of bad
    bytes in a codeword is binomial(255, p_byte).
    """
    p_byte = theory_byte_error(snr_db, modem)
    return binom.sf(rs_parity // 2, CODEWORD_SIZE, p_byte)  # P(errors > t)
