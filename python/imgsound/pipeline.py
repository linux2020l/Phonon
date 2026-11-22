"""Glue between the layers: image bytes <-> complete audio signal.

TX chain (M4):
    payload -> K source symbols -> fountain: K source + R repair symbols
            -> packets (header + CRC) -> Reed-Solomon codewords
            -> blocks of D interleaved codewords -> 4-FSK -> audio

Transmitted signal layout:

    | lead silence | preamble | gap | block 0 | block 1 | ... | tail silence |
       0.3 s          0.4 s    20 ms  D x 255 bytes each        0.3 s

R = ceil(K * repair_fraction), then the total is rounded up to a multiple of D
with more repair symbols. The receiver needs ANY ~K of the K+R symbols.

TX and RX must use the same rs_parity and interleave_depth. In M6 the preamble
header will carry them, so the receiver will detect them automatically.
repair_fraction is TX-only: the receiver simply uses whatever arrives.
"""

from dataclasses import dataclass, field

import numpy as np

from . import fec, fountain, modem_fsk, packets, sync

LEAD_SILENCE_S = 0.3
GAP_S = 0.02
TAIL_SILENCE_S = 0.3

# Output level. 0.5 = -6 dBFS of headroom, so the signal is not clipped by
# sound cards or by the receiver's input stage.
AMPLITUDE = 0.5

# Below this normalized-correlation score we say "no signal found".
MIN_PREAMBLE_SCORE = 0.3

# A byte whose weakest symbol is below this fraction of the typical symbol
# level is passed to Reed-Solomon as an erasure. 0.4 = -8 dB: a real dropout
# (only noise left) falls far below it at SNR >= ~3 dB, while normal symbols
# almost never do, even at 0 dB.
ERASURE_THRESHOLD = 0.4


@dataclass(frozen=True)
class ProtocolParams:
    fsk: modem_fsk.FskParams = field(default_factory=modem_fsk.FskParams)
    rs_parity: int = 32           # parity bytes per 255-byte codeword; 0 = no FEC
    interleave_depth: int = 4     # codewords per interleaved block; 1 = no interleaving
    use_erasures: bool = True     # receiver only: mark weak bytes as RS erasures
    repair_fraction: float = 0.2  # transmitter only: fountain repair symbols, x K

    @property
    def packet_size(self) -> int:
        return fec.message_size(self.rs_parity)

    @property
    def symbol_size(self) -> int:
        return packets.data_size(self.packet_size)

    @property
    def block_bytes(self) -> int:
        return self.interleave_depth * fec.CODEWORD_SIZE

    def n_symbols_sent(self, payload_len: int) -> int:
        """K source + repair symbols, rounded up to whole interleaver blocks."""
        k = packets.n_source(payload_len, self.packet_size)
        n = k + int(np.ceil(k * self.repair_fraction))
        d = self.interleave_depth
        return -(-n // d) * d

    def label(self) -> str:
        fec_name = f"RS(255,{self.packet_size})" if self.rs_parity else "no FEC"
        erasures = " +erasures" if self.rs_parity and self.use_erasures else ""
        repair = f", +{self.repair_fraction:.0%} repair" if self.repair_fraction else ""
        return f"{fec_name}, D={self.interleave_depth}{erasures}{repair}"


DEFAULT_PARAMS = ProtocolParams()


class ReceiveError(Exception):
    """Nothing could be received (no preamble, or not a single valid packet)."""


@dataclass
class ReceiveResult:
    payload: bytes | None       # None if the image could not be fully recovered
    codec: int
    image_id: int
    payload_len: int
    k: int                      # source symbols needed
    symbols_received: int       # distinct valid packets (source + repair)
    source_missing: list[int]   # source symbols that could not be recovered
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
    source = fountain.split_source(payload, params.symbol_size)
    image_id = packets.make_image_id(payload)
    n = params.n_symbols_sent(len(payload))
    if n - 1 > packets.MAX_ESI:
        raise ValueError(f"Image too large: {n} symbols > {packets.MAX_ESI + 1}")

    codewords = [
        fec.encode(packets.build_packet(codec, image_id, len(payload), esi,
                                        fountain.encode_symbol(source, image_id, esi)),
                   params.rs_parity)
        for esi in range(n)
    ]
    d = params.interleave_depth
    return b"".join(fec.interleave(codewords[i : i + d]) for i in range(0, n, d))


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
    """Find the signal in a recording and recover the image from whatever arrives."""
    fsk = params.fsk
    data_start, s = find_data_start(samples, params)
    block_samples = fsk.samples_for_bytes(params.block_bytes)

    first: packets.Packet | None = None  # first valid packet: describes the image
    decoder: fountain.Decoder | None = None
    total = failed = corrected = 0
    source = known = None

    # Decode block by block until the image is recovered or the recording ends.
    # The receiver does not need to know how many repair symbols were sent.
    start = data_start
    while start + block_samples <= len(samples):
        raw, quality = modem_fsk.demodulate_with_quality(
            samples[start:], params.block_bytes, fsk, s.freq_offset_hz)
        start += block_samples
        codewords = fec.deinterleave(raw, params.interleave_depth)
        qualities = fec.deinterleave_values(quality, params.interleave_depth)

        for cw, q in zip(codewords, qualities):
            total += 1
            erasures = np.flatnonzero(q < ERASURE_THRESHOLD) if params.use_erasures else None
            message, n_fixed = fec.decode(cw, params.rs_parity, erasures)
            pkt = packets.parse_packet(message) if message is not None else None
            if pkt is None or (first is not None and pkt.image_id != first.image_id):
                failed += 1
                continue
            corrected += n_fixed
            if first is None:
                first = pkt
                k = packets.n_source(pkt.payload_len, params.packet_size)
                decoder = fountain.Decoder(k, params.symbol_size, pkt.image_id)
            decoder.add(pkt.esi, pkt.data)

        # Enough symbols to possibly solve? Try; stop as soon as everything is known.
        if decoder is not None and len(decoder.symbols) >= decoder.k:
            source, known = decoder.solve()
            if known.all():
                break

    if first is None:
        raise ReceiveError(f"No valid packet in {total} codewords")
    if source is None or not known.all():
        # Recording ended before success: solve once more with everything that
        # arrived, to recover as many source symbols as possible.
        source, known = decoder.solve()

    payload = source.tobytes()[: first.payload_len] if known.all() else None
    return ReceiveResult(
        payload=payload,
        codec=first.codec,
        image_id=first.image_id,
        payload_len=first.payload_len,
        k=decoder.k,
        symbols_received=len(decoder.symbols),
        source_missing=[int(i) for i in np.flatnonzero(~known)],
        codewords_total=total,
        codewords_failed=failed,
        bytes_corrected=corrected,
        preamble_start_s=s.start / fsk.sample_rate,
        preamble_score=s.score,
        freq_offset_hz=s.freq_offset_hz,
    )
