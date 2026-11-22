"""Tests for the channel simulator: each stage does what it claims.

The most important one is test_fsk_ber_matches_theory: if the measured BER on
the ideal channel matches the textbook formula, then the noise level (SNR
definition) and the demodulator are both correct.
"""

import numpy as np
import pytest

from imgsound import channel, measure, modem_fsk

FS = 48000


def tone(freq, seconds=1.0, amp=0.5):
    t = np.arange(int(FS * seconds)) / FS
    return amp * np.sin(2 * np.pi * freq * t)


def peak_freq(x):
    spectrum = np.abs(np.fft.rfft(x * np.hanning(len(x))))
    return np.fft.rfftfreq(len(x), 1 / FS)[np.argmax(spectrum)]


def rms(x):
    return np.sqrt(np.mean(x**2))


def test_ideal_without_noise_is_transparent():
    x = tone(1000)
    assert np.array_equal(channel.simulate(x, channel.MODELS["ideal"], FS), x)


def test_noise_level_matches_snr_definition():
    """Noise power in 3 kHz must be signal power / SNR."""
    x = tone(1000, seconds=4)
    snr_db = 10.0
    y = channel.add_noise(x, snr_db, FS, np.random.default_rng(0))
    noise_total = np.mean((y - x) ** 2)            # spread over 0..24 kHz
    noise_in_3k = noise_total * 3000 / (FS / 2)    # white noise: scale by bandwidth
    measured = 10 * np.log10(np.mean(x**2) / noise_in_3k)
    assert measured == pytest.approx(snr_db, abs=0.1)


def test_pre_and_de_emphasis_cancel():
    x = tone(1500)
    pre = channel.emphasis(x, 750e-6, FS)
    back = channel.emphasis(pre, 750e-6, FS, inverse=True)
    assert np.max(np.abs(back - x)) < 1e-9


def test_pre_emphasis_slope():
    """+6 dB/octave: 2 kHz should be ~6 dB louder than 1 kHz (well above the corner)."""
    g1 = rms(channel.emphasis(tone(1000), 750e-6, FS)[FS // 2 :])
    g2 = rms(channel.emphasis(tone(2000), 750e-6, FS)[FS // 2 :])
    assert 20 * np.log10(g2 / g1) == pytest.approx(5.5, abs=0.7)  # ~6 dB minus corner effect


def test_bandpass_rejects_out_of_band():
    model = channel.MODELS["fm"]
    out = channel.bandpass(tone(100), model.band_hz, FS, model.filter_order)
    inside = channel.bandpass(tone(1500), model.band_hz, FS, model.filter_order)
    assert 20 * np.log10(rms(out[FS // 2 :]) / rms(inside[FS // 2 :])) < -30


def test_frequency_shift():
    assert peak_freq(channel.frequency_shift(tone(1000), 50.0, FS)) == pytest.approx(1050, abs=2)


def test_limiter_caps_peaks():
    assert np.max(np.abs(channel.soft_limit(tone(1000, amp=2.0), 0.4))) <= 0.4


def test_fsk_ber_matches_theory():
    """At 0 dB SNR theory gives BER ~2.3e-3; measured must be within +-25 %."""
    rng = np.random.default_rng(5)
    data = rng.bytes(20000)  # 160k bits -> ~360 errors expected, ~5 % std
    x = 0.5 * modem_fsk.modulate(data)
    y = channel.add_noise(x, 0.0, FS, rng)
    errors = measure.count_bit_errors(data, modem_fsk.demodulate(y, len(data)))
    ber = errors / (len(data) * 8)
    assert ber == pytest.approx(measure.theory_ber_4fsk(0.0), rel=0.25)


@pytest.mark.parametrize("offset_hz", [-80.0, -20.0, 0.0, 35.0, 100.0])
def test_preamble_timing_and_offset_estimate(offset_hz):
    """Timing must not depend on frequency offset, and the offset must be measured."""
    from imgsound import pipeline, sync
    tx = pipeline.transmit(b"x" * 50)
    rx = channel.frequency_shift(tx, offset_hz, FS)
    s = sync.find_preamble(rx, FS)
    true_start = int(pipeline.LEAD_SILENCE_S * FS)
    assert abs(s.start - true_start) <= 2                     # samples
    assert s.freq_offset_hz == pytest.approx(offset_hz, abs=1.0)


def test_preamble_found_in_wideband_noise():
    """At -2 dB in 3 kHz (= -11 dB over the full 24 kHz) sync must still work."""
    from imgsound import pipeline
    tx = pipeline.transmit(b"x" * 50)
    rx = channel.add_noise(tx, -2.0, FS, np.random.default_rng(4))
    data_start, s = pipeline.find_data_start(rx)
    assert abs(s.start - int(pipeline.LEAD_SILENCE_S * FS)) <= 5


@pytest.mark.parametrize("name", list(channel.MODELS))
def test_every_channel_passes_clean_signal(name):
    """Without noise, M1's 4-FSK must get through every channel model intact."""
    r = measure.run_trial(channel.MODELS[name], None, 300, np.random.default_rng(7))
    assert r.image_ok and r.bit_errors == 0
