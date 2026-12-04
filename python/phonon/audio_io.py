"""WAV file input/output.

Inside the library, audio is always a 1-D numpy array of float64 samples in the
range -1.0 ... +1.0. This module converts between that and WAV files on disk.
"""

from pathlib import Path

import numpy as np
from scipy.io import wavfile


SPEAKERS = ("both", "left", "right")


def write_wav(path: str | Path, samples: np.ndarray, sample_rate: int,
              speaker: str = "both") -> None:
    """Write float samples (-1..1) as a 16-bit PCM WAV file.

    speaker: "both" = a mono file (every speaker plays it); "left" / "right" =
    a stereo file with the other channel silent. A laptop's two speakers a few
    cm apart make a two-path channel (comb filter, ~20 dB notches every ~2 kHz,
    hardware run 5), so acoustic tests play from one speaker only.
    """
    if speaker not in SPEAKERS:
        raise ValueError(f"speaker must be one of {SPEAKERS}, not {speaker!r}")
    # Clip first: values outside -1..1 would wrap around when cast to int16,
    # which sounds like loud clicks (and is a nasty bug to find later).
    clipped = np.clip(samples, -1.0, 1.0)
    pcm = np.round(clipped * 32767).astype(np.int16)
    if speaker != "both":
        stereo = np.zeros((len(pcm), 2), dtype=np.int16)  # (samples, channels)
        stereo[:, SPEAKERS.index(speaker) - 1] = pcm
        pcm = stereo
    # path: a file name, or an open binary file (io.BytesIO: WAV bytes in memory)
    wavfile.write(path if hasattr(path, "write") else str(path), sample_rate, pcm)


class WavWriter:
    """Write audio to a 16-bit WAV file piece by piece, never whole in memory.

    speaker as write_wav's: "both" = mono, "left" / "right" = stereo with the other
    channel silent. Used for recordings kept while they are heard (replayed later with
    decode.py) and for long test files (hwtest.py, abtest.py). The standard-library `wave`
    module rewrites the header's length fields after every write, so the file stays
    readable even if the program is killed in the middle.
    """

    def __init__(self, path: str | Path, sample_rate: int = 48000, speaker: str = "both"):
        import wave
        if speaker not in SPEAKERS:
            raise ValueError(f"speaker must be one of {SPEAKERS}, not {speaker!r}")
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        self.path = Path(path)
        self.frames = 0            # samples per channel written so far
        self._rate = sample_rate
        self._side = None if speaker == "both" else SPEAKERS.index(speaker) - 1
        self._w = wave.open(str(path), "wb")
        self._w.setnchannels(1 if self._side is None else 2)
        self._w.setsampwidth(2)
        self._w.setframerate(sample_rate)

    @property
    def seconds(self) -> float:
        return self.frames / self._rate

    def write(self, samples: np.ndarray) -> None:
        """Float samples (-1..1)."""
        pcm = np.round(np.clip(samples, -1.0, 1.0) * 32767).astype("<i2")
        self.write_pcm16(pcm.tobytes())

    def write_pcm16(self, data: bytes) -> None:
        """Raw 16-bit little-endian mono samples (as a microphone or the core gives them)."""
        mono = np.frombuffer(data, "<i2")
        if self._side is not None:
            st = np.zeros((len(mono), 2), "<i2")
            st[:, self._side] = mono
            data = st.tobytes()
        self._w.writeframes(data)
        self.frames += len(mono)

    def close(self) -> None:
        self._w.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


def _loudest_channel(data: np.ndarray) -> np.ndarray:
    """(n, channels) -> the channel with the most energy. A one-speaker file has
    the signal in one channel only, the other silent; for a stereo recording
    the louder channel is as good as the first one was."""
    energy = (data.astype(np.float64) ** 2).sum(axis=0)
    return data[:, int(np.argmax(energy))]


def read_wav(path: str | Path) -> tuple[np.ndarray, int]:
    """Read a WAV file and return (mono float samples in -1..1, sample_rate).

    Accepts 8/16/32-bit integer and float WAVs. For stereo files only the
    louder channel is used (see _loudest_channel).
    """
    sample_rate, data = wavfile.read(str(path))

    if data.ndim == 2:
        data = _loudest_channel(data)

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
                chunks.append(a.T)                        # -> (n, channels)
            else:
                chunks.append(a.reshape(-1, len(frame.layout.channels)))
        rate = stream.rate
    x = _loudest_channel(np.concatenate(chunks))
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
