"""Near-ultrasonic transmissions (imgsound.ultra, ultra-* modems)."""

import dataclasses

import numpy as np
import pytest

from imgsound import channel, header, pipeline, stream, ultra

FS = 48000


def _spectrum_share(x, lo, hi):
    f = np.fft.rfftfreq(len(x), 1 / FS)
    p = np.abs(np.fft.rfft(x)) ** 2
    return p[(f >= lo) & (f < hi)].sum() / p.sum()


def _no_pilot(x):
    """x without its 17.2 kHz pilot (and the pilot's remnant at 200 Hz after the
    shift down): FFT bins within 60 Hz of either removed."""
    f = np.fft.rfftfreq(len(x), 1 / FS)
    s = np.fft.rfft(x)
    s[(np.abs(f - ultra.PILOT_HZ) < 60) | (np.abs(f - (ultra.PILOT_HZ - ultra.SHIFT_HZ)) < 60)] = 0
    return np.fft.irfft(s, len(x))


def test_shift_up_and_down_gives_the_baseband_back():
    """Baseband -> on air (+ the Doppler pilot) -> baseband gives the signal back
    at the same time (no delay), the same in pieces as in one go (the stream and
    the batch receiver agree)."""
    rng = np.random.default_rng(0)
    t = np.arange(FS) / FS
    x = sum(np.sin(2 * np.pi * f * t + rng.uniform(0, 6)) for f in (437.0, 1500.0, 3300.0))
    y = ultra.shift_up(x)
    assert _spectrum_share(y, ultra.PILOT_HZ - 50, ultra.ON_AIR_HZ[1]) > 0.999
    # the mirror is gone: -50 dB (here mostly the abrupt start and end of the tones)
    assert _spectrum_share(y, 0, 16700) < 1e-5
    assert np.isclose(np.std(_no_pilot(y)), np.std(x), rtol=0.01)
    whole = ultra.to_baseband(y)
    assert len(whole) == len(y)
    d = ultra.Downconverter()
    pieces = np.concatenate([d.process(y[i:i + 777]) for i in range(0, len(y), 777)] + [d.flush()])
    assert np.abs(pieces[: len(y)] - whole).max() < 1e-9
    # The pilot track starts with a tiny offset (its filters settling): a constant
    # phase, which the OFDM receiver's channel estimate takes out. Fit it here too.
    back, ref = _no_pilot(whole)[3000:-3000], x[3000:-3000]
    assert np.abs(_fit(back, ref) - ref).max() < 0.02


def _fit(y, ref):
    """y with the constant complex gain (phase) that best matches ref removed."""
    from scipy.signal import hilbert
    ya, ra = hilbert(y), hilbert(ref)
    g = np.vdot(ya, ra) / np.vdot(ya, ya)
    return np.real(ya * g)


@pytest.mark.parametrize("modem", ["ultra-bpsk", "ultra-16qam"])
def test_a_moving_phone_loses_nothing(modem):
    """Live: ultra-bpsk lost packets only while the phone moved. The phone moving
    +-10 cm at 1 Hz (0.63 m/s, +-35 Hz at 19 kHz): without the Doppler pilot
    nothing decoded from 0.31 m/s (ultra-16qam from 0.13 m/s); with it every
    codeword."""
    payload = np.random.default_rng(5).bytes(4000)
    x = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem=modem))
    model = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=30, moving_source=(0.10, 1.0))
    y = channel.simulate(np.concatenate([np.zeros(4000), x]), model, FS, 25, np.random.default_rng(6))
    r = pipeline.receive(y)
    assert r.payload == payload and r.codewords_failed == 0


def test_receiver_ignores_audio_below_the_band():
    """Speech / music up to 16.6 kHz must not fold into the band the modems use
    (400-3400 Hz after the shift down): below -60 dB."""
    rng = np.random.default_rng(1)
    spec = np.fft.rfft(rng.normal(0, 0.3, 4 * FS))
    f = np.fft.rfftfreq(4 * FS, 1 / FS)
    spec[(f < 300) | (f > 16600)] = 0                    # brick-wall: everything audible
    loud = np.fft.irfft(spec)
    out = ultra.to_baseband(loud)[ultra.HP_TAPS:]
    fo = np.fft.rfftfreq(len(out), 1 / FS)
    po = np.abs(np.fft.rfft(out)) ** 2
    band_power = po[(fo >= 400) & (fo <= 3400)].sum() / len(out) ** 2
    pi = np.abs(spec) ** 2
    in_power = pi[(f >= 300) & (f <= 16600)].sum() / (4 * FS) ** 2
    assert 10 * np.log10(band_power / in_power) < -60


@pytest.mark.parametrize("modem, snr", [("ultra-bpsk", 6), ("ultra-qpsk", 12), ("ultra-16qam", 20)])
def test_ultra_through_the_ultrasonic_channel(modem, snr):
    """A whole transmission, 17.4-20.4 kHz on air, through the simulated near-
    ultrasonic path with a 30 ppm clock error; nothing audible is sent, and
    the plain-audio receiver does not see it (pipeline.receive finds it)."""
    payload = np.random.default_rng(2).bytes(3000)
    p = pipeline.ProtocolParams(modem=modem)
    x = pipeline.transmit(payload, params=p)
    assert _spectrum_share(x, 0, 16500) < 1e-4
    model = dataclasses.replace(channel.MODELS["ultrasonic"], clock_ppm=30)
    y = channel.simulate(x, model, FS, snr, np.random.default_rng(3))
    y = np.concatenate([np.zeros(4321), y])
    with pytest.raises(pipeline.ReceiveError, match="No preamble"):
        pipeline.receive_band(y)
    r = pipeline.receive(y)
    assert r.payload == payload
    assert r.modem == modem


def test_hybrid_preview_stays_ultrasonic():
    for m in [m for m in pipeline.MORE_ROBUST if ultra.is_ultra(m)]:
        assert ultra.is_ultra(pipeline.MORE_ROBUST[m])


def test_ultra_header_only_counts_in_the_shifted_copy():
    """A header naming an ultra modem read from plain audio (or the other way
    round) would put the receiver in the wrong band: taken as garbage."""
    h = header.Header("ultra-qpsk", "ldpc12", 0, 4, 3, 0, 77)
    x = pipeline.AMPLITUDE * np.concatenate([np.zeros(FS // 4), _segment_start(h), np.zeros(FS)])
    from imgsound import sync
    s = sync.find_preamble(x, FS)
    assert pipeline._read_header(x, s, FS, ultra=True)[0] == h
    assert pipeline._read_header(x, s, FS, ultra=False)[0] is None


def _segment_start(h):
    fast = pipeline.uses_fast_header(h.modem)
    gap = np.zeros(int(pipeline.GAP_S * FS))
    from imgsound import sync
    return np.concatenate([sync.make_preamble(FS, fast), gap, header.modulate(h, fast), gap])


def test_stream_hears_both_bands():
    """One StreamReceiver: an ultra transmission, then an audible one."""
    payload = np.random.default_rng(4).bytes(2000)
    a = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem="ultra-16qam"))
    b = pipeline.transmit(payload[:1000], params=pipeline.ProtocolParams(modem="narrow-qpsk"))
    y = np.concatenate([a, b]) + np.random.default_rng(5).normal(0, 1e-3, len(a) + len(b))
    rx = stream.StreamReceiver()
    for i in range(0, len(y), 4800):
        rx.feed(y[i:i + 4800])
    rx.flush()
    assert [(r.modem, r.payload) for r in rx.results] == [("ultra-16qam", payload),
                                                           ("narrow-qpsk", payload[:1000])]
    assert rx.sources == ["live", "live"]


def test_ultra_has_no_custom_band():
    from imgsound.modem import get_modem
    with pytest.raises(ValueError, match="custom band"):
        get_modem("ultra-qpsk@1000-3000")
