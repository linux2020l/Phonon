"""Glue between the layers: payload bytes <-> complete audio signal.

Transmitted signal layout (M1):

    | lead silence | preamble (chirp) | gap | 4-FSK: header + payload | tail silence |
       0.3 s          0.2 s             20 ms  depends on size           0.3 s

The silences are not strictly needed for WAV files. They imitate a real
transmission, where the receiver starts recording before the signal arrives
and the radio needs a moment after PTT is pressed.
"""

from dataclasses import dataclass

import numpy as np

from . import framing, modem_fsk, sync

LEAD_SILENCE_S = 0.3
GAP_S = 0.02
TAIL_SILENCE_S = 0.3

# Output level. 0.5 = -6 dBFS of headroom, so the signal is not clipped by
# sound cards or by the receiver's input stage.
AMPLITUDE = 0.5

# Below this normalized-correlation score we say "no signal found".
MIN_PREAMBLE_SCORE = 0.3


class ReceiveError(Exception):
    """The signal could not be received (no preamble, bad header, too short)."""


@dataclass
class ReceiveResult:
    payload: bytes
    header: framing.Header
    crc_ok: bool
    preamble_start_s: float  # where the preamble was found, seconds from start
    preamble_score: float    # 0..1, how clean the preamble looked


def transmit(
    payload: bytes,
    codec: int = framing.CODEC_WEBP,
    params: modem_fsk.FskParams = modem_fsk.FskParams(),
) -> np.ndarray:
    """Build the complete audio signal for one image payload."""
    sr = params.sample_rate
    frame = framing.build_frame(payload, codec)

    parts = [
        np.zeros(int(LEAD_SILENCE_S * sr)),
        sync.make_preamble(sr),
        np.zeros(int(GAP_S * sr)),
        modem_fsk.modulate(frame, params),
        np.zeros(int(TAIL_SILENCE_S * sr)),
    ]
    return AMPLITUDE * np.concatenate(parts)


def receive(
    samples: np.ndarray,
    params: modem_fsk.FskParams = modem_fsk.FskParams(),
) -> ReceiveResult:
    """Find the signal in a recording and recover the payload."""
    sr = params.sample_rate

    try:
        start, score = sync.find_preamble(samples, sr)
    except ValueError as e:
        raise ReceiveError(str(e)) from e
    if score < MIN_PREAMBLE_SCORE:
        raise ReceiveError(f"No preamble found (best score {score:.2f})")

    # The data starts right after the preamble and the gap.
    data_start = start + len(sync.make_preamble(sr)) + int(GAP_S * sr)

    try:
        header_bytes = modem_fsk.demodulate(samples[data_start:], framing.HEADER_SIZE, params)
        header = framing.parse_header(header_bytes)
        payload_start = data_start + params.samples_for_bytes(framing.HEADER_SIZE)
        payload = modem_fsk.demodulate(samples[payload_start:], header.payload_len, params)
    except (ValueError, framing.FrameError) as e:
        raise ReceiveError(str(e)) from e

    return ReceiveResult(
        payload=payload,
        header=header,
        crc_ok=framing.payload_crc_ok(payload, header),
        preamble_start_s=start / sr,
        preamble_score=score,
    )


def airtime_seconds(payload_len: int, params: modem_fsk.FskParams = modem_fsk.FskParams()) -> float:
    """Total duration of the transmitted signal for a payload of this size."""
    data = params.samples_for_bytes(framing.HEADER_SIZE + payload_len) / params.sample_rate
    return LEAD_SILENCE_S + sync.PREAMBLE_SECONDS + GAP_S + data + TAIL_SILENCE_S
