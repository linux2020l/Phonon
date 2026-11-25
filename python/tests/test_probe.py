"""Tests for the hardware-test tools: the channel probe and reading real recordings.

The probe is checked against channels whose answer is known analytically:
echoes with fixed gains (exact frequency response and echo energy), white noise
with a known sigma (exact noise density), and a known clock error.
"""

import numpy as np
import pytest

from imgsound import audio_io, channel, image_codec, pipeline, probe

FS = 48000
ECHOES = ((0.0015, 0.4), (0.006, 0.25), (0.015, 0.1))  # same as channel.MODELS["acoustic"]


def _expected_snr(band, sigma):
    """Peak-reference SNR in 3 kHz for the ECHOES response and white noise sigma."""
    f = np.arange(band[0], band[1], 5.0)
    h = 1 + sum(g * np.exp(-2j * np.pi * f * d) for d, g in ECHOES)
    n0 = 2 * sigma ** 2 / FS  # one-sided density of white noise
    return 10 * np.log10(np.mean(np.abs(h) ** 2) * probe.P_REF / (n0 * channel.NOISE_REF_BW_HZ))


@pytest.fixture(scope="module")
def echo_report():
    x = np.concatenate([np.zeros(20000), probe.make_probe()])  # recording starts early
    y = channel.add_echoes(x, ECHOES, FS)
    y = channel.clock_offset(y, -40.0)
    y = y + np.random.default_rng(3).normal(0.0, 0.03, len(y))
    return probe.analyze(y)


def test_probe_snr_matches_known_noise(echo_report):
    # The wide band (up to 15 kHz) gets 1.5 dB: the SIMULATED clock error
    # (channel.clock_offset, linear interpolation) itself dulls the top of the
    # band by ~1 dB on average, and the probe measures that loss correctly
    # (without the clock error it is within 0.05 dB).
    # air reaches 20 kHz, where the interpolation dulls more: 2.0 dB.
    # (Tolerances set while channel.clock_offset used linear interpolation; it is
    # band-limited since 2026-11-25, so they are now generous, not tight.)
    for b in echo_report.bands:
        tol = 2.0 if b.band_hz[1] > 16000 else 1.5 if b.band_hz[1] > 8000 else 1.0
        assert b.snr_db == pytest.approx(_expected_snr(b.band_hz, 0.03), abs=tol), b.name


def test_probe_measures_clock_error(echo_report):
    # Same sign convention as simulate.py --ppm / channel.clock_offset.
    assert echo_report.clock_ppm == pytest.approx(-40.0, abs=3.0)


def test_probe_echo_energy_outside_prefix(echo_report):
    """narrow tolerates 4 ms of echo: the 6 and 15 ms echoes are interference.
    acoustic tolerates 17 ms: all three echoes are inside its prefix."""
    useful, late = 1 + 0.4 ** 2, 0.25 ** 2 + 0.1 ** 2
    bands = {b.name: b for b in echo_report.bands}
    assert bands["narrow"].sir_db == pytest.approx(10 * np.log10(useful / late), abs=1.0)
    assert bands["acoustic"].sir_db > 28


def test_probe_linear_path_has_no_warnings(echo_report):
    assert max(abs(d) for d in echo_report.steps_deviation_db) < 0.5
    assert echo_report.warnings == []


def test_probe_detects_limiter():
    y = channel.soft_limit(1.6 * probe.make_probe(), 0.5)
    r = probe.analyze(y)
    assert r.steps_deviation_db[0] > 2.0          # quiet steps come out relatively louder
    assert r.steps_thd_pct[-1] > 5.0
    assert any("not linear" in w for w in r.warnings)


def test_probe_rejects_unrelated_audio():
    noise = np.random.default_rng(0).normal(0, 0.1, 15 * FS)
    with pytest.raises(probe.ProbeError):
        probe.analyze(noise)


def _tone(freq, seconds, rate):
    t = np.arange(int(seconds * rate)) / rate
    return 0.5 * np.sin(2 * np.pi * freq * t)


def _peak_freq(x, rate):
    spectrum = np.abs(np.fft.rfft(x * np.hanning(len(x))))
    return np.fft.rfftfreq(len(x), 1 / rate)[np.argmax(spectrum)]


def test_load_recording_resamples_44k(tmp_path):
    path = tmp_path / "rec.wav"
    audio_io.write_wav(path, _tone(1000, 1.0, 44100), 44100)
    x, rate_in = audio_io.load_recording(path)
    assert rate_in == 44100
    assert len(x) == 48000
    assert _peak_freq(x, 48000) == pytest.approx(1000, abs=2)


def _write_m4a(path, x, rate):
    """Imitate a phone voice recorder: AAC in an M4A container."""
    av = pytest.importorskip("av")
    with av.open(str(path), "w") as c:
        s = c.add_stream("aac", rate=rate, layout="mono")
        s.bit_rate = 128000
        y = x.astype(np.float32)
        for i in range(0, len(y), 1024):
            f = av.AudioFrame.from_ndarray(y[None, i:i + 1024], format="fltp", layout="mono")
            f.rate = rate
            for p in s.encode(f):
                c.mux(p)
        for p in s.encode(None):
            c.mux(p)


def test_load_recording_m4a(tmp_path):
    path = tmp_path / "rec.m4a"
    _write_m4a(path, _tone(1500, 1.0, 44100), 44100)
    x, rate_in = audio_io.load_recording(path)
    assert rate_in == 44100
    assert len(x) == pytest.approx(48000, abs=3000)  # AAC adds priming/padding samples
    assert _peak_freq(x, 48000) == pytest.approx(1500, abs=2)


def test_transmission_survives_phone_recorder(tmp_path):
    """OFDM through what a phone recorder does: 44.1 kHz, AAC 128 kbit/s."""
    rng = np.random.default_rng(5)
    payload = rng.integers(0, 256, 600, dtype=np.uint8).tobytes()
    params = pipeline.ProtocolParams(modem="acoustic-qpsk")
    tx = pipeline.transmit(payload, params=params)
    path = tmp_path / "rec.m4a"
    _write_m4a(path, audio_io.resample(tx, FS, 44100), 44100)
    x, _ = audio_io.load_recording(path)
    r = pipeline.receive(x)
    assert r.ok and r.payload == payload


def test_hwtest_finds_every_section(tmp_path):
    """One-file test: a recording that starts early, through an echoey channel
    with a clock error, is cut into sections and every modem decodes."""
    from PIL import Image
    from imgsound import hwtest

    img = tmp_path / "small.png"
    Image.fromarray(np.random.default_rng(2).integers(0, 256, (24, 32, 3), dtype=np.uint8)).save(img)
    x, schedule = hwtest.build(img, ["acoustic-qpsk", "fsk4"])
    y = np.concatenate([np.zeros(3 * FS), x])          # recorder started 3 s early
    y = channel.add_echoes(y, ECHOES, FS)
    y = channel.clock_offset(y, 30.0)
    y = y + np.random.default_rng(4).normal(0.0, 0.003, len(y))
    report, results = hwtest.check(y, schedule)
    assert report.clock_ppm == pytest.approx(30.0, abs=3.0)
    assert [r.modem for r in results] == ["acoustic-qpsk", "fsk4"]
    assert all(r.ok for r in results), results


def test_measured_impulse_response_roundtrip(tmp_path, echo_report):
    """The probe's impulse response, saved and loaded as a channel, reproduces
    the echo structure it was measured on (SIR per profile within 1 dB)."""
    path = tmp_path / "rec_ir.wav"
    probe.save_impulse_response(path, echo_report)
    model = channel.measured_model(path)
    y = channel.simulate(np.concatenate([np.zeros(20000), probe.make_probe()]), model, FS,
                         snr_db=40, rng=np.random.default_rng(1))
    again = probe.analyze(y)
    # Above ~25 dB the probe hits its own measurement floor (deconvolution
    # residue in the saved response gets measured a second time), so there we
    # only require "still clean"; the range that decides decoding must match.
    for b1, b2 in zip(echo_report.bands, again.bands):
        if b1.sir_db < 25:
            assert b2.sir_db == pytest.approx(b1.sir_db, abs=1.0), b1.name
        else:
            assert b2.sir_db > 25, b1.name


def test_suggestions_come_from_real_runs():
    """The hint lists every mode whose band is at least as good as in the real run
    where it worked, fastest first; on run 6's path (effective acoustic 16.5,
    room 21.8, narrow 13.4 dB) that is every mode in the table."""
    from types import SimpleNamespace as NS
    bands = [NS(name="narrow", effective_db=13.4), NS(name="acoustic", effective_db=16.5),
             NS(name="wide", effective_db=11.6), NS(name="room", effective_db=21.8)]
    got = [m for m, *_ in probe.suggest_modems(NS(bands=bands))]
    assert got == [m for m, *_ in probe.KNOWN_WORKING_DB]
    poor = [NS(name=b.name, effective_db=5.0) for b in bands]
    assert probe.suggest_modems(NS(bands=poor)) == []


def test_high_bands_and_old_probes(echo_report, monkeypatch):
    """The sweep reaches 22 kHz, so the bands above the profiles are measured:
    with white noise and the ECHOES path their SNR matches the known answer.
    A path that cuts above 17 kHz shows it. A probe made before the change
    (sweep to 16 kHz) is recognised and gives no high bands, only a warning."""
    assert echo_report.sweep_hz == probe.SWEEP_F
    assert {b.name for b in echo_report.extra_bands} == {name for name, _ in probe.CANDIDATE_BANDS}

    # Without a clock error: channel.clock_offset's linear interpolation would
    # itself dull 15-20 kHz by several dB (correctly measured, but not the
    # known answer).
    rng = np.random.default_rng(4)
    x = np.concatenate([np.zeros(20000), probe.make_probe()])
    y = channel.add_echoes(x, ECHOES, FS) + rng.normal(0.0, 0.03, len(x))
    extra = {b.name: b for b in probe.analyze(y).extra_bands}
    for name in ("15-18k", "18-20k", "20-21.3k"):
        assert extra[name].snr_db == pytest.approx(_expected_snr(extra[name].band_hz, 0.03), abs=1.0)

    cut = channel.bandpass(x, (50.0, 17000.0), FS, 8) + rng.normal(0.0, 0.01, len(x))
    hi = {b.name: b.snr_db for b in probe.analyze(cut).extra_bands}
    # 8th-order roll-off from 17 kHz: ~4 dB at 18 kHz, ~11 at 20, ~16 at 21.3
    assert hi["18-20k"] < hi["15-18k"] - 10
    assert hi["20-21.3k"] < hi["18-20k"] - 5

    monkeypatch.setattr(probe, "SWEEP_F", probe.LEGACY_SWEEP_F)
    old = probe.make_probe()                 # as probes were made before the change
    monkeypatch.undo()
    old = np.concatenate([np.zeros(20000), old])
    r_old = probe.analyze(old + rng.normal(0.0, 0.01, len(old)))
    assert r_old.sweep_hz == probe.LEGACY_SWEEP_F
    assert r_old.extra_bands == [] and any("old probe" in w for w in r_old.warnings)
