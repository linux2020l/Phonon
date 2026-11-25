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
    """Plays one signal; `pos` = samples played so far, `active` while playing.
    With loop=True (beacon) it starts over after a pause until stop(); `pos`
    keeps growing, `pos % period` is the place in the signal."""

    def __init__(self):
        self._stream = None
        self._data = None
        self.pos = 0
        self.loop = False

    def play(self, samples: np.ndarray, sample_rate: int, device: int | None = None,
              speaker: str = "both", level: float = 1.0, loop: bool = False,
             loop_gap_s: float = 1.0) -> None:
        """speaker: "both", "left" or "right" (the other channel silent: a laptop
        then plays from one speaker only, see audio_io.write_wav)."""
        self.stop()
        x = np.clip(samples * level, -1.0, 1.0).astype(np.float32)
        data = np.zeros((len(x), 2), dtype=np.float32)   # (samples, channels)
        if speaker in ("both", "left"):
            data[:, 0] = x
        if speaker in ("both", "right"):
            data[:, 1] = x
        if loop:   # a pause between repeats, so each repeat starts with silence
            data = np.concatenate([data, np.zeros((int(loop_gap_s * sample_rate), 2), np.float32)])
        self._data, self.pos, self.loop = data, 0, loop
        self._stream = sd.OutputStream(samplerate=sample_rate, channels=2, dtype="float32",
                                       device=device, callback=self._callback)
        self._stream.start()

    @property
    def period(self) -> int:
        return len(self._data) if self._data is not None else 0

    def _callback(self, outdata, frames, time, status) -> None:
        if self.loop:
            i = (self.pos + np.arange(frames)) % len(self._data)
            outdata[:] = self._data[i]
            self.pos += frames
            return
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


def input_devices() -> list[tuple[int | None, str]]:
    """(device index, label) for every input; first entry = the system default."""
    apis = sd.query_hostapis()
    out = [(None, "System default")]
    for i, d in enumerate(sd.query_devices()):
        if d["max_input_channels"] > 0:
            out.append((i, f"{d['name']}  [{apis[d['hostapi']]['name']}]"))
    return out


class Recorder:
    """Microphone / line input at 48 kHz, mono. Every block of samples goes to
    on_chunk(float32 array) FROM THE AUDIO THREAD: keep it short (put it in a
    queue). `level_db` = peak of the latest block, dBFS (for a level meter)."""

    def __init__(self, on_chunk):
        self.on_chunk = on_chunk
        self._stream = None
        self.level_db = -120.0

    def start(self, device: int | None = None, sample_rate: int = 48000) -> None:
        self.stop()
        self._stream = sd.InputStream(samplerate=sample_rate, channels=1, dtype="float32",
                                      device=device, blocksize=sample_rate // 10,
                                      callback=self._callback)
        self._stream.start()

    def _callback(self, indata, frames, time, status) -> None:
        x = indata[:, 0].copy()      # the buffer is reused by PortAudio: copy it
        peak = float(np.max(np.abs(x))) if len(x) else 0.0
        self.level_db = 20 * np.log10(max(peak, 1e-6))
        self.on_chunk(x)

    @property
    def active(self) -> bool:
        return self._stream is not None and self._stream.active

    def stop(self) -> None:
        if self._stream is not None:
            self._stream.stop()
            self._stream.close()
            self._stream = None
