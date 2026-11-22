"""Glue between the layers: image bytes <-> complete audio signal.

TX chain (M3):
    payload -> packets (header + CRC) -> Reed-Solomon codewords
            -> blocks of D interleaved codewords -> 4-FSK -> audio

Transmitted signal layout:

    | lead silence | preamble | gap | block 0 | block 1 | ... | tail silence |
       0.3 s          0.4 s    20 ms  D x 255 bytes each        0.3 s

The number of packets is rounded up to a multiple of D by sending the first
packets again. These repeats are not pure waste: if an original copy is lost,
its repeat can replace it. (In M4 fountain-code repair packets take this role.)

TX and RX must use the same ProtocolParams. In M6 the preamble header will
carry them, so the receiver will detect them automatically.
"""

from dataclasses import dataclass, field

import numpy as np

from . import fec, modem_fsk, packets, sync

LEAD_SILENCE_S = 0.3
GAP_S = 0.02
TAIL_SILENCE_S = 0.3

# Output level. 0.5 = -6 dBFS of headroom, so the signal is not clipped by
# sound cards or by the receiver's input stage.
AMPLITUDE = 0.5

# Below this normalized-correlation score we say "no signal found".
MIN_PREAMBLE_SCORE = 0.3


@dataclass(frozen=True)
class ProtocolParams:
    fsk: modem_fsk.FskParams = field(default_factory=modem_fsk.FskParams)
    rs_parity: int = 32        # parity bytes per 255-byte codeword; 0 = no FEC
    interleave_depth: int = 4  # codewords per interleaved block; 1 = no interleaving

    @property
    def packet_size(self) -> int:
        return fec.message_size(self.rs_parity)

    @property
    def block_bytes(self) -> int:
        return self.interleave_depth * fec.CODEWORD_SIZE

    def n_blocks(self, payload_len: int) -> int:
        n = packets.n_packets(payload_len, self.packet_size)
        return -(-n // self.interleave_depth)  # ceil division

    def label(self) -> str:
        fec_name = f"RS(255,{self.packet_size})" if self.rs_parity else "no FEC"
        return f"{fec_name}, D={self.interleave_depth}"


DEFAULT_PARAMS = ProtocolParams()


class ReceiveError(Exception):
    """Nothing could be received (no preamble, or not a single valid packet)."""


@dataclass
class ReceiveResult:
    payload: bytes | None       # None if some packets are missing
    codec: int
    image_id: int
    payload_len: int
    packets_needed: int
    packets_missing: list[int]  # seq numbers never received intact
    codewords_total: int        # codewords the receiver tried to decode
    codewords_failed: int       # ... of which could not be decoded / failed CRC
    bytes_corrected: int        # total bytes fixed by Reed-Solomon
    preamble_start_s: float
    preamble_score: float
    freq_offset_hz: float

    @property
    def ok(self) -> bool:
        return self.payload is not None


# --- transmitter ------------------------------------------------------------

def build_stream(
    payload: bytes,
    codec: int = packets.CODEC_WEBP,
    params: ProtocolParams = DEFAULT_PARAMS,
) -> bytes:
    """All bytes that go into the modem: interleaved blocks of codewords."""
    pkts = packets.build_packets(payload, params.packet_size, codec)

    d = params.interleave_depth
    n_total = params.n_blocks(len(payload)) * d
    pkts = [pkts[i % len(pkts)] for i in range(n_total)]  # pad by repeating

    codewords = [fec.encode(p, params.rs_parity) for p in pkts]
    blocks = [fec.interleave(codewords[i : i + d]) for i in range(0, n_total, d)]
    return b"".join(blocks)


def transmit(
    payload: bytes,
    codec: int = packets.CODEC_WEBP,
    params: ProtocolParams = DEFAULT_PARAMS,
) -> np.ndarray:
    """Build the complete audio signal for one image payload."""
    sr = params.fsk.sample_rate
    parts = [
        np.zeros(int(LEAD_SILENCE_S * sr)),
        sync.make_preamble(sr),
        np.zeros(int(GAP_S * sr)),
        modem_fsk.modulate(build_stream(payload, codec, params), params.fsk),
        np.zeros(int(TAIL_SILENCE_S * sr)),
    ]
    return AMPLITUDE * np.concatenate(parts)


def airtime_seconds(payload_len: int, params: ProtocolParams = DEFAULT_PARAMS) -> float:
    """Total duration of the transmitted signal for a payload of this size."""
    n_bytes = params.n_blocks(payload_len) * params.block_bytes
    data = params.fsk.samples_for_bytes(n_bytes) / params.fsk.sample_rate
    return LEAD_SILENCE_S + sync.PREAMBLE_SECONDS + GAP_S + data + TAIL_SILENCE_S


# --- receiver ---------------------------------------------------------------

def find_data_start(
    samples: np.ndarray,
    params: ProtocolParams = DEFAULT_PARAMS,
) -> tuple[int, sync.SyncResult]:
    """Find the preamble. Returns (data_start in samples, sync result)."""
    sr = params.fsk.sample_rate
    try:
        s = sync.find_preamble(samples, sr)
    except ValueError as e:
        raise ReceiveError(str(e)) from e
    if s.score < MIN_PREAMBLE_SCORE:
        raise ReceiveError(f"No preamble found (best score {s.score:.2f})")

    # The data starts right after the preamble and the gap.
    data_start = s.start + int(round(sync.PREAMBLE_SECONDS * sr)) + int(GAP_S * sr)
    return data_start, s


def receive(samples: np.ndarray, params: ProtocolParams = DEFAULT_PARAMS) -> ReceiveResult:
    """Find the signal in a recording and recover as many packets as possible."""
    fsk = params.fsk
    data_start, s = find_data_start(samples, params)
    block_samples = fsk.samples_for_bytes(params.block_bytes)

    first: packets.Packet | None = None  # first valid packet: describes the image
    received: dict[int, bytes] = {}
    total = failed = corrected = 0
    n_blocks = None                      # unknown until the first packet arrives
    b = 0

    # Decode block by block until the expected number of blocks is done or the
    # recording ends.
    while n_blocks is None or b < n_blocks:
        start = data_start + b * block_samples
        if start + block_samples > len(samples):
            break
        raw = modem_fsk.demodulate(samples[start:], params.block_bytes, fsk, s.freq_offset_hz)

        for cw in fec.deinterleave(raw, params.interleave_depth):
            total += 1
            message, n_fixed = fec.decode(cw, params.rs_parity)
            pkt = packets.parse_packet(message) if message is not None else None
            if pkt is None or (first is not None and pkt.image_id != first.image_id):
                failed += 1
                continue
            corrected += n_fixed
            if first is None:
                first = pkt
                n_blocks = params.n_blocks(pkt.payload_len)
            received.setdefault(pkt.seq, pkt.data)  # keep the first good copy
        b += 1

    if first is None:
        raise ReceiveError(f"No valid packet in {total} codewords")

    needed = packets.n_packets(first.payload_len, params.packet_size)
    return ReceiveResult(
        payload=packets.reassemble(received, first.payload_len, params.packet_size),
        codec=first.codec,
        image_id=first.image_id,
        payload_len=first.payload_len,
        packets_needed=needed,
        packets_missing=[q for q in range(needed) if q not in received],
        codewords_total=total,
        codewords_failed=failed,
        bytes_corrected=corrected,
        preamble_start_s=s.start / fsk.sample_rate,
        preamble_score=s.score,
        freq_offset_hz=s.freq_offset_hz,
    )
