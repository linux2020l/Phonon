"""Round-trip tests: encode -> (WAV / small impairments) -> decode -> compare.

Run from the python/ folder:   python -m pytest
"""

import numpy as np
import pytest
from PIL import Image

from imgsound import audio_io, framing, image_codec, modem_fsk, pipeline


def make_test_image(w=320, h=240) -> Image.Image:
    """A synthetic image (gradients), so tests need no external files."""
    x = np.linspace(0, 255, w, dtype=np.uint8)
    y = np.linspace(0, 255, h, dtype=np.uint8)
    rgb = np.zeros((h, w, 3), dtype=np.uint8)
    rgb[..., 0] = x[None, :]          # red grows left -> right
    rgb[..., 1] = y[:, None]          # green grows top -> bottom
    rgb[..., 2] = 255 - x[None, :]    # blue opposite to red
    return Image.fromarray(rgb)


def test_modem_roundtrip_random_bytes():
    """The modem alone: random bytes in, identical bytes out."""
    data = np.random.default_rng(1).integers(0, 256, 1000, dtype=np.uint8).tobytes()
    signal = modem_fsk.modulate(data)
    assert modem_fsk.demodulate(signal, len(data)) == data


def test_wav_loopback(tmp_path):
    """Full M1 chain through a real WAV file must be bit-exact."""
    payload, _ = image_codec.encode_image(make_test_image())
    wav = tmp_path / "out.wav"
    audio_io.write_wav(wav, pipeline.transmit(payload), 48000)

    samples, sr = audio_io.read_wav(wav)
    result = pipeline.receive(samples)

    assert sr == 48000
    assert result.crc_ok
    assert result.payload == payload
    assert image_codec.decode_image(result.payload).size == (320, 240)


def test_offset_scaling_inversion_noise():
    """Unknown start time, low level, inverted polarity and mild noise."""
    payload = b"hello, radio" * 20
    signal = pipeline.transmit(payload)

    rng = np.random.default_rng(2)
    # 12345 extra samples: deliberately NOT a multiple of the symbol length.
    rx = np.concatenate([np.zeros(12345), signal]) * -0.1
    rx += rng.normal(0, 0.01, len(rx))

    result = pipeline.receive(rx)
    assert result.crc_ok
    assert result.payload == payload


def test_no_signal_is_reported():
    """Pure noise must give a clear error, not garbage."""
    noise = np.random.default_rng(3).normal(0, 0.1, 48000 * 2)
    with pytest.raises(pipeline.ReceiveError):
        pipeline.receive(noise)


def test_corrupted_header_is_detected():
    frame = bytearray(framing.build_frame(b"abc"))
    frame[5] ^= 0x01  # flip one bit in the length field
    with pytest.raises(framing.FrameError):
        framing.parse_header(bytes(frame))
