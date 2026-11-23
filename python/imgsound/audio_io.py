"""WAV file input/output.

Inside the library, audio is always a 1-D numpy array of float64 samples in the
range -1.0 ... +1.0. This module converts between that and WAV files on disk.
"""

from pathlib import Path

import numpy as np
from scipy.io import wavfile


def write_wav(path: str | Path, samples: np.ndarray, sample_rate: int) -> None:
    """Write mono float samples (-1..1) as a 16-bit PCM WAV file."""
    # Clip first: values outside -1..1 would wrap around when cast to int16,
    # which sounds like loud clicks (and is a nasty bug to find later).
    clipped = np.clip(samples, -1.0, 1.0)
    pcm = np.round(clipped * 32767).astype(np.int16)
    wavfile.write(str(path), sample_rate, pcm)


def read_wav(path: str | Path) -> tuple[np.ndarray, int]:
    """Read a WAV file and return (mono float samples in -1..1, sample_rate).

    Accepts 8/16/32-bit integer and float WAVs. For stereo files only the first
    (left) channel is used.
    """
    sample_rate, data = wavfile.read(str(path))

    if data.ndim == 2:
        data = data[:, 0]

    # Different WAV formats store samples differently; normalize all to -1..1.
    if data.dtype == np.int16:
        samples = data / 32768.0
    elif data.dtype == np.int32:
        samples = data / 2147483648.0
    elif data.dtype == np.uint8:  # 8-bit WAV is unsigned, centered at 128
        samples = (data.astype(np.float64) - 128.0) / 128.0
    elif np.issubdtype(data.dtype, np.floating):
        samples = data.astype(np.float64)
    else:
        raise ValueError(f"Unsupported WAV sample format: {data.dtype}")

    return samples, int(sample_rate)


# --- real recordings ---------------------------------------------------------

def _read_compressed(path: Path) -> tuple[np.ndarray, int]:
    """Decode M4A/AAC, MP3, OGG, ... with PyAV (FFmpeg bundled in the wheel).

    Phone voice recorders (e.g. the stock Samsung one) save M4A, not WAV.
    Imported here, not at the top, so the rest of the library works without PyAV.
    """
    import av

    with av.open(str(path)) as container:
        stream = container.streams.audio[0]
        chunks = []
        for frame in container.decode(stream):
            # to_ndarray(): planar float -> shape (channels, n); packed -> (1, n*channels)
            a = frame.to_ndarray()
            if frame.format.is_planar:
                chunks.append(a[0])                       # first channel only
            else:
                chunks.append(a.reshape(-1, len(frame.layout.channels))[:, 0])
        rate = stream.rate
    x = np.concatenate(chunks)
    if np.issubdtype(x.dtype, np.integer):                # s16 / s32 sample formats
        x = x / float(np.iinfo(x.dtype).max + 1)
    return x.astype(np.float64), int(rate)


def resample(samples: np.ndarray, rate_in: int, rate_out: int) -> np.ndarray:
    """Change the sample rate by an exact rational factor (polyphase filter).

    44100 -> 48000 is 160/147. resample_poly applies a proper anti-alias
    low-pass, unlike plain linear interpolation, which would dull the top of
    the band (~-6 dB at 16 kHz for half-sample shifts).
    """
    if rate_in == rate_out:
        return samples
    from math import gcd
    from scipy.signal import resample_poly
    g = gcd(rate_in, rate_out)
    return resample_poly(samples, rate_out // g, rate_in // g)


def load_recording(path: str | Path, rate: int = 48000) -> tuple[np.ndarray, int]:
    """Read any recording (WAV, M4A, MP3, ...) as mono float at `rate` Hz.

    Returns (samples, original sample rate). The original rate is only for
    reporting; the samples are always converted to `rate`.
    A 44.1 kHz recording is converted exactly (the nominal ratio). The small
    clock error between the two devices (ppm) remains, and the receiver
    tracks it as it does for any recording.
    """
    path = Path(path)
    if path.suffix.lower() == ".wav":
        x, rate_in = read_wav(path)
    else:
        x, rate_in = _read_compressed(path)
    return resample(x, rate_in, rate), rate_in
