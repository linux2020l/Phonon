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
