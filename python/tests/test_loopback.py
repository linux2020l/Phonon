"""Round-trip tests: encode -> (WAV / small impairments) -> decode -> compare.

Run from the python/ folder:   python -m pytest
"""

import numpy as np
import pytest
from PIL import Image

from imgsound import audio_io, channel, image_codec, modem_fsk, pipeline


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


@pytest.mark.parametrize("speaker, channel_index", [("left", 0), ("right", 1)])
def test_one_speaker_wav(tmp_path, speaker, channel_index):
    """A one-speaker file is stereo with the other channel silent, and reading
    it back (WAV here; recordings go the same way) takes the channel that has
    the signal, so even a right-only file decodes."""
    from scipy.io import wavfile
    payload = np.random.default_rng(5).bytes(500)
    wav = tmp_path / f"{speaker}.wav"
    audio_io.write_wav(wav, pipeline.transmit(payload), 48000, speaker)
    _, raw = wavfile.read(str(wav))
    assert raw.shape[1] == 2
    assert np.any(raw[:, channel_index]) and not np.any(raw[:, 1 - channel_index])
    samples, _ = audio_io.load_recording(wav)
    result = pipeline.receive(samples)
    assert result.ok and result.payload == payload


@pytest.mark.parametrize("params", [
    pipeline.ProtocolParams(fec="rs", rs_parity=0, interleave_depth=1),
    pipeline.ProtocolParams(fec="rs", rs_parity=16, interleave_depth=1),
    pipeline.ProtocolParams(fec="rs", rs_parity=32, interleave_depth=4),
    pipeline.ProtocolParams(fec="rs", rs_parity=64, interleave_depth=8),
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


@pytest.mark.parametrize("use_erasures, expect_ok", [(False, False), (True, True)])
def test_dropout_repaired_only_with_erasures(use_erasures, expect_ok):
    """A 400 ms dropout = 25 bytes in ONE codeword (D=1). As unknown errors that is
    more than RS(255,223) can fix (16); flagged as erasures it is fine (<= 32)."""
    from imgsound import channel, header, sync
    # repair_fraction=0: otherwise the fountain code replaces the lost packet
    # and the test would no longer show what the erasures alone do.
    params = pipeline.ProtocolParams(modem="fsk4", fec="rs", rs_parity=32, interleave_depth=1,
                                     use_erasures=use_erasures, repair_fraction=0)
    payload = np.random.default_rng(8).bytes(600)
    tx = pipeline.transmit(payload, params=params)
    # lead-in | preamble | gap | header | gap | data
    data_start = (int((pipeline.LEAD_SILENCE_S + sync.PREAMBLE_SECONDS) * 48000)
                  + 2 * int(pipeline.GAP_S * 48000) + header.n_samples())
    mute_from = data_start + params.m.samples_for_bytes(100)   # inside codeword 0
    tx[mute_from : mute_from + int(0.4 * 48000)] = 0.0
    rx = channel.add_noise(tx, 10.0, 48000, np.random.default_rng(9))
    r = pipeline.receive(rx, params)
    assert r.ok == expect_ok


def test_no_signal_is_reported():
    """Pure noise must give a clear error, not garbage."""
    noise = np.random.default_rng(3).normal(0, 0.1, 48000 * 2)
    with pytest.raises(pipeline.ReceiveError):
        pipeline.receive(noise)


def test_truncated_recording_reports_missing_source():
    """Recording stopped early (only source symbols sent, half of them arrive):
    the symbols that arrived are recovered, the rest are listed as missing."""
    params = pipeline.ProtocolParams(fec="rs", rs_parity=32, interleave_depth=1, repair_fraction=0)
    payload = np.random.default_rng(4).bytes(2000)   # K = 10
    tx = pipeline.transmit(payload, params=params)
    r = pipeline.receive(tx[: len(tx) // 2], params)
    assert not r.ok
    assert 0 < len(r.source_missing) < r.k
    assert r.source_missing[-1] == r.k - 1            # the tail is what is missing


def test_fountain_survives_lost_blocks():
    """Destroy 2 whole blocks = 8 packets, including 4 source symbols. K = 20,
    80 % repair -> 36 sent, 28 arrive: 8 more than K, so decoding fails with
    probability < 2^-8. The image must come back, whichever packets were lost."""
    from imgsound import header, sync
    params = pipeline.ProtocolParams(repair_fraction=0.8)
    payload = np.random.default_rng(5).bytes(4000)    # K = 20, 36 sent
    tx = pipeline.transmit(payload, params=params)
    # 4-FSK: one 16 s block per segment. Segment layout: preamble, gap, header, gap, block.
    sync_len = (int(sync.PREAMBLE_SECONDS * 48000) + 2 * int(pipeline.GAP_S * 48000)
                + header.n_samples())
    seg_len = sync_len + params.block_samples
    lead = int(pipeline.LEAD_SILENCE_S * 48000)
    for seg in (0, 3):                                # wipe the data of segments 0 and 3
        data_from = lead + seg * seg_len + sync_len
        tx[data_from : data_from + params.block_samples] = 0.0
    rx = channel.add_noise(tx, 10.0, 48000, np.random.default_rng(6))
    r = pipeline.receive(rx, params)
    assert r.ok and r.payload == payload
    assert r.codewords_failed >= 8
