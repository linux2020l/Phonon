"""Round-trip tests: encode -> (WAV / small impairments) -> decode -> compare.

Run from the python/ folder:   python -m pytest
"""

import numpy as np
import pytest
from PIL import Image

from imgsound import audio_io, image_codec, modem_fsk, pipeline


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
    """Full chain through a real WAV file must be bit-exact."""
    payload, _ = image_codec.encode_image(make_test_image())
    wav = tmp_path / "out.wav"
    audio_io.write_wav(wav, pipeline.transmit(payload), 48000)

    samples, sr = audio_io.read_wav(wav)
    result = pipeline.receive(samples)

    assert sr == 48000
    assert result.ok and result.payload == payload
    assert result.codewords_failed == 0 and result.bytes_corrected == 0
    assert image_codec.decode_image(result.payload).size == (320, 240)


@pytest.mark.parametrize("params", [
    pipeline.ProtocolParams(rs_parity=0, interleave_depth=1),
    pipeline.ProtocolParams(rs_parity=16, interleave_depth=1),
    pipeline.ProtocolParams(rs_parity=32, interleave_depth=4),
    pipeline.ProtocolParams(rs_parity=64, interleave_depth=8),
])
def test_loopback_all_configs(params):
    """Every FEC / interleaving setting must round-trip; sizes that are not a
    multiple of the packet size or of the block size included."""
    payload = np.random.default_rng(9).bytes(1000)
    r = pipeline.receive(pipeline.transmit(payload, params=params), params)
    assert r.ok and r.payload == payload


def test_offset_scaling_inversion_noise():
    """Unknown start time, low level, inverted polarity and mild noise."""
    payload = b"hello, radio" * 20
    signal = pipeline.transmit(payload)

    rng = np.random.default_rng(2)
    # 12345 extra samples: deliberately NOT a multiple of the symbol length.
    rx = np.concatenate([np.zeros(12345), signal]) * -0.1
    rx += rng.normal(0, 0.01, len(rx))

    result = pipeline.receive(rx)
    assert result.ok and result.payload == payload


def test_no_signal_is_reported():
    """Pure noise must give a clear error, not garbage."""
    noise = np.random.default_rng(3).normal(0, 0.1, 48000 * 2)
    with pytest.raises(pipeline.ReceiveError):
        pipeline.receive(noise)


def test_truncated_recording_reports_missing_packets():
    """Recording stopped early: the packets that arrived are kept, the rest listed."""
    params = pipeline.ProtocolParams(rs_parity=32, interleave_depth=1)
    payload = np.random.default_rng(4).bytes(2000)   # 10 packets, 10 blocks
    tx = pipeline.transmit(payload, params=params)
    cut = len(tx) // 2
    r = pipeline.receive(tx[:cut], params)
    assert not r.ok
    assert 0 < len(r.packets_missing) < r.packets_needed
    assert r.packets_missing == sorted(r.packets_missing)
    assert r.packets_missing[-1] == r.packets_needed - 1  # the tail is what is missing
