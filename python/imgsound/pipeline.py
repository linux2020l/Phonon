"""Glue between the layers: image bytes <-> complete audio signal.

TX chain:
    payload -> K source symbols -> fountain: K source + R repair symbols
            -> packets (header + CRC) -> Reed-Solomon codewords
            -> blocks of D interleaved codewords -> modem -> audio

Transmitted signal (M6): a sequence of SEGMENTS, each ~SYNC_INTERVAL_S long:

    | lead | preamble | gap | header | gap | block .. block | preamble | gap | header | ... | tail |
      0.3 s   0.4 s          0.43 s          (n blocks)                                       0.3 s

Every segment starts with the preamble (timing + frequency offset) and a
header (4-FSK, Reed-Solomon protected) that names the modem, FEC settings,
the number of blocks in the segment and the image ID. Consequences:
  * the receiver needs no settings (automatic mode detection);
  * a destroyed preamble or header costs one segment, not the whole image;
  * a receiver can join in the middle of a transmission: the fountain code
    accepts ANY ~K packets, from whichever segments arrive.

R = ceil(K * repair_fraction), rounded up to whole interleaver blocks.
"""

from dataclasses import dataclass, field

import numpy as np

from . import fec, fountain, header, packets, sync
from .modem import Modem, get_modem

LEAD_SILENCE_S = 0.3
GAP_S = 0.02
TAIL_SILENCE_S = 0.3

# Target time between two preambles. Shorter = less lost per destroyed sync and
# quicker joining, longer = less overhead (preamble + header = ~0.87 s each).
SYNC_INTERVAL_S = 10.0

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

# Largest timing correction applied per block, in samples. Protects against a
# wild estimate from a bad block; the next block picks up the rest.
MAX_TIMING_STEP = 48


@dataclass(frozen=True)
class ProtocolParams:
    modem: str = "fsk4"           # see modem.MODEMS
    rs_parity: int = 32           # parity bytes per 255-byte codeword; 0 = no FEC
    interleave_depth: int = 4     # codewords per interleaved block; 1 = no interleaving
    use_erasures: bool = True     # receiver only: mark weak bytes as RS erasures
    repair_fraction: float = 0.2  # transmitter only: fountain repair symbols, x K
    fm_emphasis_comp: bool = False  # transmitter only: pre-tilt for an FM radio's pre-emphasis

    @property
    def m(self) -> Modem:
        """The modem object for self.modem."""
        return get_modem(self.modem)

    @property
    def sample_rate(self) -> int:
        return self.m.sample_rate

    @property
    def packet_size(self) -> int:
        return fec.message_size(self.rs_parity)

    @property
    def symbol_size(self) -> int:
        return packets.data_size(self.packet_size)

    @property
    def block_bytes(self) -> int:
        return self.interleave_depth * fec.CODEWORD_SIZE

    @property
    def block_samples(self) -> int:
        return self.m.samples_for_bytes(self.block_bytes)

    @property
    def blocks_per_segment(self) -> int:
        return max(1, min(255, round(SYNC_INTERVAL_S * self.sample_rate / self.block_samples)))

    def n_symbols_sent(self, payload_len: int) -> int:
        """K source + repair symbols, rounded up to whole interleaver blocks."""
        k = packets.n_source(payload_len, self.packet_size)
        n = k + int(np.ceil(k * self.repair_fraction))
        d = self.interleave_depth
        return -(-n // d) * d

    def n_blocks(self, payload_len: int) -> int:
        return self.n_symbols_sent(payload_len) // self.interleave_depth

    def label(self) -> str:
        fec_name = f"RS(255,{self.packet_size})" if self.rs_parity else "no FEC"
        erasures = " +erasures" if self.rs_parity and self.use_erasures else ""
        repair = f", +{self.repair_fraction:.0%} repair" if self.repair_fraction else ""
        return f"{self.modem}, {fec_name}, D={self.interleave_depth}{erasures}{repair}"

    def airtime_s(self, payload_len: int) -> float:
        """Duration of the whole transmission for an image of payload_len bytes."""
        n_blocks = self.n_blocks(payload_len)
        n_segments = -(-n_blocks // self.blocks_per_segment)
        sr = self.sample_rate
        sync_s = sync.PREAMBLE_SECONDS + 2 * GAP_S + header.n_samples() / sr
        return (LEAD_SILENCE_S + TAIL_SILENCE_S + n_segments * sync_s
                + n_blocks * self.block_samples / sr)


DEFAULT_PARAMS = ProtocolParams()


class ReceiveError(Exception):
    """Nothing could be received (no preamble/header, or not a single valid packet).

    raw_blocks: whatever was demodulated before giving up, so measurements can
    still compute the raw BER.
    """

    def __init__(self, message: str, raw_blocks: dict | None = None):
        super().__init__(message)
        self.raw_blocks = raw_blocks or {}


@dataclass
class ReceiveResult:
    payload: bytes | None       # None if the image could not be fully recovered
    codec: int
    image_id: int
    payload_len: int
    modem: str                  # detected from the headers
    rs_parity: int
    interleave_depth: int
    k: int                      # source symbols needed
    symbols_received: int       # distinct valid packets (source + repair)
    source_missing: list[int]   # source symbols that could not be recovered
    codewords_total: int        # codewords the receiver tried to decode
    codewords_failed: int       # ... of which could not be decoded / failed CRC
    bytes_corrected: int        # total bytes fixed by Reed-Solomon
    syncs_found: int            # preambles found
    headers_ok: int             # ... whose header decoded
    preamble_start_s: float     # first usable preamble
    preamble_score: float
    freq_offset_hz: float
    timing_drift: float         # samples drifted within the longest segment (clock error)
    raw_blocks: dict = field(default_factory=dict)  # block index -> demodulated bytes

    @property
    def ok(self) -> bool:
        return self.payload is not None


# --- transmitter ------------------------------------------------------------

def build_blocks(
    payload: bytes,
    codec: int = packets.CODEC_WEBP,
    params: ProtocolParams = DEFAULT_PARAMS,
) -> list[bytes]:
    """The interleaved blocks of codewords that go into the modem, in order."""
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
    return [fec.interleave(codewords[i : i + d]) for i in range(0, n, d)]


def build_stream(payload: bytes, codec: int = packets.CODEC_WEBP,
                 params: ProtocolParams = DEFAULT_PARAMS) -> bytes:
    """All blocks joined (what the modem carries, before modulation)."""
    return b"".join(build_blocks(payload, codec, params))


def transmit(
    payload: bytes,
    codec: int = packets.CODEC_WEBP,
    params: ProtocolParams = DEFAULT_PARAMS,
) -> np.ndarray:
    """Build the complete audio signal for one image payload."""
    sr = params.sample_rate
    blocks = build_blocks(payload, codec, params)
    image_id = packets.make_image_id(payload)
    gap = np.zeros(int(GAP_S * sr))
    per_seg = params.blocks_per_segment

    parts = [np.zeros(int(LEAD_SILENCE_S * sr))]
    for first in range(0, len(blocks), per_seg):
        seg_blocks = blocks[first : first + per_seg]
        h = header.Header(params.modem, params.rs_parity, params.interleave_depth,
                          len(seg_blocks), first, image_id)
        parts += [sync.make_preamble(sr), gap, header.modulate(h), gap,
                  params.m.modulate_blocks(seg_blocks)]
    parts.append(np.zeros(int(TAIL_SILENCE_S * sr)))
    signal = np.concatenate(parts)
    if params.fm_emphasis_comp:
        signal = _fm_emphasis_compensation(signal, sr)
    return AMPLITUDE * signal


FM_EMPHASIS_TAU_S = 750e-6  # NBFM pre-emphasis time constant (6 dB/octave above ~212 Hz)


def _fm_emphasis_compensation(signal: np.ndarray, sr: int) -> np.ndarray:
    """Tilt the spectrum down by 6 dB/octave (a de-emphasis filter) before it
    enters an FM radio, whose pre-emphasis then tilts it back up to flat.

    Without this, the radio's pre-emphasis lifts our top carriers (2.6 kHz) by
    ~8 dB relative to 1 kHz straight into its deviation limiter, which clips
    them. The result is rescaled to the same peak as before, so the comparison
    is at equal peak level. The receiver needs no change: the radio's
    de-emphasis tilts the received audio, and the OFDM per-carrier channel
    estimate (or FSK's tone detection) absorbs any remaining tilt.
    """
    from .channel import emphasis  # the same first-order filter the simulator uses
    peak_before = np.max(np.abs(signal))
    tilted = emphasis(signal, FM_EMPHASIS_TAU_S, sr, inverse=True)
    peak_after = np.max(np.abs(tilted))
    return tilted * (peak_before / peak_after) if peak_after > 0 else tilted


# --- receiver ---------------------------------------------------------------

def find_data_start(samples: np.ndarray, params: ProtocolParams = DEFAULT_PARAMS):
    """Strongest preamble: (start of its header, sync result). Kept for tools/tests."""
    sr = params.sample_rate
    try:
        s = sync.find_preamble(samples, sr)
    except ValueError as e:
        raise ReceiveError(str(e)) from e
    if s.score < MIN_PREAMBLE_SCORE:
        raise ReceiveError(f"No preamble found (best score {s.score:.2f})")
    return s.start + int(round(sync.PREAMBLE_SECONDS * sr)) + int(GAP_S * sr), s


class _ImageState:
    """Everything the receiver has collected for one image."""

    def __init__(self, first: packets.Packet, params: ProtocolParams):
        self.first = first
        self.params = params
        k = packets.n_source(first.payload_len, params.packet_size)
        self.decoder = fountain.Decoder(k, params.symbol_size, first.image_id)
        self.solved = None  # (source, known) once solved


def _sync_samples(sr: int) -> int:
    """Length of the preamble + gap + header + gap at the start of every segment."""
    return int(round(sync.PREAMBLE_SECONDS * sr)) + 2 * int(GAP_S * sr) + header.n_samples()


def receive(samples: np.ndarray, params: ProtocolParams | None = None) -> ReceiveResult:
    """Find the transmission in a recording and recover the image.

    No settings are needed: each segment's header names the modem and FEC.
    `params` is only used for receiver options (use_erasures).

    How segments are located: segments follow each other without gaps and all
    have the same length (except the last), which follows from the header. So
    ONE good header fixes the layout of the whole transmission. Segment j
    (counted from that "anchor") starts near anchor + j * segment_length; where
    a preamble was found its exact position is used, elsewhere the position is
    interpolated from the preambles found (they also absorb the clock drift).
    This recovers segments whose preamble was destroyed, and the part of the
    transmission before the first preamble the receiver heard (late joining).
    """
    use_erasures = params.use_erasures if params is not None else True
    sr = get_modem(header.HEADER_MODEM).sample_rate
    syncs = [s for s in sync.find_all_preambles(samples, sr) if s.score >= MIN_PREAMBLE_SCORE]
    if not syncs:
        raise ReceiveError("No preamble found")

    pre_gap = int(round(sync.PREAMBLE_SECONDS * sr)) + int(GAP_S * sr)
    headers = [header.demodulate(samples, s.start + pre_gap, s.freq_offset_hz) for s in syncs]
    headers_ok = sum(h is not None for h, _ in headers)
    anchor_i = next((i for i, (h, _) in enumerate(headers) if h is not None), None)
    if anchor_i is None:
        raise ReceiveError(f"{len(syncs)} preambles found, but no header could be decoded")

    anchor_sync, (anchor_h, _) = syncs[anchor_i], headers[anchor_i]
    tx_params = ProtocolParams(anchor_h.modem, anchor_h.rs_parity, anchor_h.depth, use_erasures)
    bps = tx_params.blocks_per_segment
    block_samples = tx_params.block_samples
    seg_len = _sync_samples(sr) + bps * block_samples

    # Segment index of every preamble found, relative to the anchor; then a
    # straight-line fit start(j) = a + b*j (b absorbs the clock error).
    # A preamble must have a good header or sit on the anchor's grid (within
    # the drift that 200 ppm of clock error could cause); anything else is a
    # false detection and would bend the fit.
    found: dict[int, int] = {}
    for i, s in enumerate(syncs):
        offset = s.start - anchor_sync.start
        j = int(round(offset / seg_len))
        on_grid = abs(offset - j * seg_len) <= max(200, 200e-6 * abs(offset))
        if headers[i][0] is None and not on_grid:
            continue
        if j not in found or s.score > syncs[found[j]].score:
            found[j] = i
    js = np.array(sorted(found))
    starts = np.array([syncs[found[j]].start for j in js], dtype=float)
    if len(js) >= 2:
        b, a = np.polyfit(js, starts, 1)
    else:
        a, b = starts[0] - js[0] * seg_len, float(seg_len)

    # Which segments to try: every one from the start of the recording up to
    # one past the last preamble found (in case the last preamble was lost).
    j_first = int(np.floor(-a / b))
    j_last = int(js.max()) + 1
    order = sorted(range(j_first, j_last + 1), key=lambda j: (j not in found, abs(j)))

    images: dict[int, _ImageState] = {}
    raw_blocks: dict[int, bytes] = {}
    total = failed = corrected = 0
    max_drift = 0.0

    for j in order:  # segments with a preamble first, then the inferred ones
        if j in found:
            s = syncs[found[j]]
            h, h_timing = headers[found[j]]
            seg_start, df = s.start, s.freq_offset_hz
        else:
            h, h_timing = None, 0.0
            seg_start, df = int(round(a + b * j)), anchor_sync.freq_offset_hz
        if h is not None:
            seg_params = ProtocolParams(h.modem, h.rs_parity, h.depth, use_erasures)
            n_blocks, first_block = h.n_blocks, h.first_block
        else:  # header lost or never heard: the layout is known from the anchor
            seg_params = tx_params
            n_blocks, first_block = bps, anchor_h.first_block + j * bps
        if first_block < 0:
            continue

        start = seg_start + _sync_samples(sr)
        start += int(round(np.clip(h_timing, -MAX_TIMING_STEP, MAX_TIMING_STEP)))
        drift = 0.0
        for blk in range(n_blocks):
            if start < 0:
                start += block_samples  # this block began before the recording did
                continue
            if start + block_samples > len(samples):
                break
            try:
                d = seg_params.m.demodulate_block(samples, start, seg_params.block_bytes, df)
            except ValueError:
                break
            raw_blocks[first_block + blk] = d.data
            codewords = fec.deinterleave(d.data, seg_params.interleave_depth)
            qualities = fec.deinterleave_values(d.quality, seg_params.interleave_depth)

            block_ok = 0
            for cw, q in zip(codewords, qualities):
                total += 1
                erasures = np.flatnonzero(q < ERASURE_THRESHOLD) if use_erasures else None
                message, n_fixed = fec.decode(cw, seg_params.rs_parity, erasures)
                pkt = packets.parse_packet(message) if message is not None else None
                if pkt is None:
                    failed += 1
                    continue
                block_ok += 1
                corrected += n_fixed
                state = images.get(pkt.image_id)
                if state is None:
                    state = images[pkt.image_id] = _ImageState(pkt, seg_params)
                state.decoder.add(pkt.esi, pkt.data)

            # Clock tracking within the segment (see M5); only from decoded blocks.
            step = 0
            if block_ok:
                step = int(round(np.clip(d.timing_offset, -MAX_TIMING_STEP, MAX_TIMING_STEP)))
            drift += step
            start += block_samples + step
        max_drift = max(max_drift, abs(drift))

        # Stop as soon as an image is complete.
        done = False
        for state in images.values():
            if len(state.decoder.symbols) >= state.decoder.k:
                state.solved = state.decoder.solve()
                done = done or state.solved[1].all()
        if done:
            break

    first_sync = anchor_sync
    if not images:
        raise ReceiveError(f"No valid packet in {total} codewords "
                           f"({len(syncs)} preambles, {headers_ok} headers)", raw_blocks)

    # The image with the most progress (normally the only one).
    state = max(images.values(), key=lambda st: len(st.decoder.symbols))
    if state.solved is None or not state.solved[1].all():
        state.solved = state.decoder.solve()
    source, known = state.solved
    p, first = state.params, state.first
    return ReceiveResult(
        payload=source.tobytes()[: first.payload_len] if known.all() else None,
        codec=first.codec,
        image_id=first.image_id,
        payload_len=first.payload_len,
        modem=p.modem,
        rs_parity=p.rs_parity,
        interleave_depth=p.interleave_depth,
        k=state.decoder.k,
        symbols_received=len(state.decoder.symbols),
        source_missing=[int(i) for i in np.flatnonzero(~known)],
        codewords_total=total,
        codewords_failed=failed,
        bytes_corrected=corrected,
        syncs_found=len(syncs),
        headers_ok=headers_ok,
        preamble_start_s=first_sync.start / sr,
        preamble_score=first_sync.score,
        freq_offset_hz=first_sync.freq_offset_hz,
        timing_drift=max_drift,
        raw_blocks=raw_blocks,
    )
