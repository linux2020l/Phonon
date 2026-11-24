"""Audio output for the GUI (sounddevice = PortAudio).

The packet map must show which block is on air, so the player counts the
samples it has handed to the sound card (`pos`). It does that in a callback:
PortAudio calls `_callback` from its own thread every few milliseconds and asks
for the next `frames` samples. (The sound card's own buffer adds ~10-50 ms of
latency; the display can lag by that much, which does not matter here.)
"""

import numpy as np
import sounddevice as sd


def output_devices() -> list[tuple[int | None, str]]:
    """(device index, label) for every output; first entry = the system default.

    Windows lists every device once per audio API (MME, DirectSound, WASAPI,
    ...); the label says which, since only some of them accept 48 kHz as is."""
    apis = sd.query_hostapis()
    out = [(None, "System default")]
    for i, d in enumerate(sd.query_devices()):
        if d["max_output_channels"] > 0:
            out.append((i, f"{d['name']}  [{apis[d['hostapi']]['name']}]"))
    return out


class Player:
    """Plays one signal; `pos` = samples played so far, `active` while playing."""

    def __init__(self):
        self._stream = None
        self._data = None
        self.pos = 0

    def play(self, samples: np.ndarray, sample_rate: int, device: int | None = None,
             speaker: str = "both", level: float = 1.0) -> None:
        """speaker: "both", "left" or "right" (the other channel silent: a laptop
        then plays from one speaker only, see audio_io.write_wav)."""
        self.stop()
        x = np.clip(samples * level, -1.0, 1.0).astype(np.float32)
        data = np.zeros((len(x), 2), dtype=np.float32)   # (samples, channels)
        if speaker in ("both", "left"):
            data[:, 0] = x
        if speaker in ("both", "right"):
            data[:, 1] = x
        self._data, self.pos = data, 0
        self._stream = sd.OutputStream(samplerate=sample_rate, channels=2, dtype="float32",
                                       device=device, callback=self._callback)
        self._stream.start()

    def _callback(self, outdata, frames, time, status) -> None:
        chunk = self._data[self.pos: self.pos + frames]
        outdata[: len(chunk)] = chunk
        outdata[len(chunk):] = 0
        self.pos += len(chunk)
        if len(chunk) < frames:
            raise sd.CallbackStop  # end of the signal: the stream stops by itself

    @property
    def active(self) -> bool:
        return self._stream is not None and self._stream.active

    def stop(self) -> None:
        if self._stream is not None:
            self._stream.abort()   # abort = stop now, do not play out the buffer
            self._stream.close()
            self._stream = None
