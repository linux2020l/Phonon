"""codec2 data modes (FreeDV DATAC0/1/3, used by FreeDATA) as a comparison system.

A test tool for compare.py only, NOT part of our protocol. It needs
libcodec2.dll: compare.py looks for it in %USERPROFILE%/.venvs/codec2 (taken
from the FreeDATA package; or build codec2 yourself). Everything is called
through ctypes, the C functions of codec2's freedv_api.h:

    freedv_open(mode)                       -> modem state
    freedv_rawdatapreambletx / rawdatatx / rawdatapostambletx  -> int16 audio
    freedv_nin(f), freedv_rawdatarx(f, out, in)                -> received frames

The modems run at 8 kHz; the channel simulator runs at 48 kHz, so the audio is
resampled x6 on the way out and back.

How the picture is sent: the image bytes are cut into frames of the mode's
payload size. Each frame carries a 2-byte frame index and ends with the
CRC-16 codec2 computes (freedv_gen_crc16). All frames go in ONE burst:
preamble, frames, postamble (freedv_set_frames_per_burst). codec2 has no code
across frames, so the picture is complete only if EVERY frame arrives; FreeDATA
fixes lost frames with ARQ (asking again over a return channel), which a
one-way broadcast does not have. compare.py therefore reports both: whether
one pass delivered the picture, and the airtime an ideal ARQ would need
(airtime / fraction of frames received).
"""

import ctypes
import os
from pathlib import Path

import numpy as np
from scipy.signal import resample_poly

MODES = {"datac0": 14, "datac1": 10, "datac3": 12}
FS_MODEM = 8000
UP = 6  # 48000 / 8000

_api = None


def api():
    """Load libcodec2 once and declare the C function signatures."""
    global _api
    if _api is not None:
        return _api
    path = Path(os.path.expandvars(r"%USERPROFILE%\.venvs\codec2\libcodec2.dll"))
    if not path.exists():
        raise FileNotFoundError(f"{path} not found (see bench_codec2 docstring)")
    a = ctypes.CDLL(str(path))
    vp = ctypes.c_void_p
    a.freedv_open.restype, a.freedv_open.argtypes = vp, [ctypes.c_int]
    a.freedv_close.argtypes = [vp]
    for name in ("freedv_get_bits_per_modem_frame", "freedv_get_n_tx_modem_samples",
                 "freedv_get_n_tx_preamble_modem_samples", "freedv_get_n_tx_postamble_modem_samples",
                 "freedv_nin"):
        getattr(a, name).restype, getattr(a, name).argtypes = ctypes.c_int, [vp]
    a.freedv_rawdatatx.argtypes = [vp, vp, vp]
    a.freedv_rawdatapreambletx.argtypes = [vp, vp]
    a.freedv_rawdatapostambletx.argtypes = [vp, vp]
    a.freedv_rawdatarx.restype, a.freedv_rawdatarx.argtypes = ctypes.c_int, [vp, vp, vp]
    a.freedv_gen_crc16.restype, a.freedv_gen_crc16.argtypes = ctypes.c_ushort, [vp, ctypes.c_int]
    a.freedv_set_frames_per_burst.argtypes = [vp, ctypes.c_int]
    a.freedv_set_clip.argtypes = [vp, ctypes.c_int]
    a.freedv_set_tx_bpf.argtypes = [vp, ctypes.c_int]
    _api = a
    return a


def frame_bytes(mode: str) -> int:
    """Bytes per modem frame, CRC included."""
    a = api()
    f = a.freedv_open(MODES[mode])
    n = a.freedv_get_bits_per_modem_frame(f) // 8
    a.freedv_close(f)
    return n


def _frames(data: bytes, nbytes: int) -> list[np.ndarray]:
    """Cut data into frames: [index (2 bytes, big endian)] [chunk] [CRC-16]."""
    a = api()
    chunk = nbytes - 4
    out = []
    for i in range(0, max(len(data), 1), chunk):
        fr = np.zeros(nbytes, np.uint8)
        fr[0], fr[1] = (i // chunk) >> 8, (i // chunk) & 0xFF
        part = np.frombuffer(data[i:i + chunk], np.uint8)
        fr[2:2 + len(part)] = part
        crc = a.freedv_gen_crc16(fr.ctypes.data, nbytes - 2)
        fr[-2], fr[-1] = crc >> 8, crc & 0xFF
        out.append(fr)
    return out


def transmit(data: bytes, mode: str) -> tuple[np.ndarray, int]:
    """48 kHz float audio of one burst carrying data, and the number of frames.

    Clipping and the TX band-pass are switched ON, as FreeDV does for its OFDM
    modes: it lowers the peak-to-average ratio by a few dB, which matters for
    the peak-referenced SNR (our OFDM modems clip too).
    """
    a = api()
    f = a.freedv_open(MODES[mode])
    a.freedv_set_clip(f, 1)
    a.freedv_set_tx_bpf(f, 1)
    nbytes = a.freedv_get_bits_per_modem_frame(f) // 8
    frames = _frames(data, nbytes)
    a.freedv_set_frames_per_burst(f, len(frames))
    pre = np.zeros(a.freedv_get_n_tx_preamble_modem_samples(f), np.int16)
    post = np.zeros(a.freedv_get_n_tx_postamble_modem_samples(f), np.int16)
    a.freedv_rawdatapreambletx(f, pre.ctypes.data)
    parts = [np.zeros(FS_MODEM // 2, np.int16), pre]
    for fr in frames:
        buf = np.zeros(a.freedv_get_n_tx_modem_samples(f), np.int16)
        a.freedv_rawdatatx(f, buf.ctypes.data, fr.ctypes.data)
        parts.append(buf)
    a.freedv_rawdatapostambletx(f, post.ctypes.data)
    parts += [post, np.zeros(FS_MODEM, np.int16)]
    a.freedv_close(f)
    x = np.concatenate(parts).astype(float) / 32768
    return resample_poly(x, UP, 1), len(frames)


def receive(rx48: np.ndarray, data: bytes, mode: str) -> tuple[int, int]:
    """(frames received intact, frames sent) for a received 48 kHz signal."""
    a = api()
    f = a.freedv_open(MODES[mode])
    nbytes = a.freedv_get_bits_per_modem_frame(f) // 8
    sent = _frames(data, nbytes)
    a.freedv_set_frames_per_burst(f, len(sent))
    x = resample_poly(rx48, 1, UP)
    # The modem wants int16 at a sound-card level: peaks at ~0.5 of full scale.
    x = x / max(np.quantile(np.abs(x), 0.9999), 1e-12) * 16000
    pcm = np.clip(x, -32767, 32767).astype(np.int16)
    out = np.zeros(nbytes, np.uint8)
    got = set()
    pos = 0
    while True:
        nin = a.freedv_nin(f)
        if pos + nin > len(pcm):
            break
        chunk = np.ascontiguousarray(pcm[pos:pos + nin])
        n = a.freedv_rawdatarx(f, out.ctypes.data, chunk.ctypes.data)
        pos += nin
        if n == nbytes:
            idx = (int(out[0]) << 8) | int(out[1])
            if idx < len(sent) and np.array_equal(out, sent[idx]):
                got.add(idx)
    a.freedv_close(f)
    return len(got), len(sent)
