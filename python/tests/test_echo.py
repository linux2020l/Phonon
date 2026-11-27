"""Late-echo canceller (imgsound.echo, DESIGN E26): a second-pass try that subtracts the
room's echo beyond the cyclic prefix, rebuilt from the receiver's own decisions."""
import numpy as np
import pytest
from scipy.signal import fftconvolve

from imgsound import echo, pipeline

PAYLOAD = np.random.default_rng(1).bytes(12000)


@pytest.fixture(scope="module")
def tx():
    return pipeline.transmit(PAYLOAD, params=pipeline.ProtocolParams(modem="air-256qam"))


def _room(x, taps, snr_db=38.0, seed=2):
    """x through a direct path + (gain dB, delay ms) echoes, plus white noise."""
    h = np.zeros(48 * 100)
    h[0] = 1.0
    for db, ms in taps:
        h[48 * ms] += 10 ** (db / 20)
    y = fftconvolve(x, h)[: len(x)]
    return y + np.random.default_rng(seed).normal(0, np.std(y) * 10 ** (-snr_db / 20), len(y))


def _receive(y, monkeypatch, on):
    monkeypatch.setattr(pipeline, "ECHO_CANCEL", on)
    try:
        return pipeline.receive(y)
    except pipeline.ReceiveError:
        return None


def test_cancels_an_echo_beyond_the_prefix(tx, monkeypatch):
    """air's usable prefix is 18 ms: an echo at 40 ms, -17 dB, puts ~23 % of its energy
    into the next symbol (SIR ~23 dB), too much for 256QAM 2/3 at 38 dB SNR. Measured:
    22 of 96 codewords lost without the canceller, none with it."""
    y = _room(tx, [(-17, 40)])
    off = _receive(y, monkeypatch, False)
    on = _receive(y, monkeypatch, True)
    assert off is not None and off.codewords_failed > 10, off and off.codewords_failed
    assert on is not None and on.ok and on.payload == PAYLOAD
    assert on.codewords_failed == 0


def test_never_loses_what_decoded(tx, monkeypatch):
    """The canceller only adds codewords that are still lost (LDPC + packet CRC): with it,
    never fewer decode, on channels it helps, cannot help, or has nothing to do."""
    for taps in ([(-14, 30)], [(-20, 40)], [], [(-12, 4), (-25, 60)]):
        y = _room(tx, taps)
        off = _receive(y, monkeypatch, False)
        on = _receive(y, monkeypatch, True)
        if off is None:
            continue
        assert on is not None, taps
        assert on.codewords_failed <= off.codewords_failed, (taps, off.codewords_failed,
                                                              on.codewords_failed)


def test_the_recording_is_not_modified(tx, monkeypatch):
    y = _room(tx, [(-17, 40)])
    before = y.copy()
    _receive(y, monkeypatch, True)
    assert np.array_equal(y, before)


def _blocks_seen(y, monkeypatch):
    """(start, ratio, DemodResult) of every block the receiver demodulated on y (the
    last try per start wins), via a spy on the modem."""
    from imgsound.modem import get_modem
    m = get_modem("air-256qam")
    seen = {}
    orig = m.demodulate_block

    def spy(samples, start, n_bytes, df=0.0, ratio=None, **kw):
        d = orig(samples, start, n_bytes, df, ratio, **kw)
        if len(samples) == len(y):            # the recording, not a cleaned copy
            seen[start] = (start, ratio, d)
        return d
    monkeypatch.setattr(m, "demodulate_block", spy)
    # receive_band: the audio as it is (receive() would dewarp it first: no pilot here,
    # but a copy, on whose timeline the positions would then be)
    assert pipeline.receive_band(y).ok
    monkeypatch.setattr(m, "demodulate_block", orig)
    return m, list(seen.values())


def test_without_late_echo_nothing_is_subtracted(tx, monkeypatch):
    """A path whose echo stays inside the prefix: the late part of the estimated impulse
    response is ~0, so the cleaned audio is the recording: the difference is the estimate's
    own noise (measured -39 dB at 40 dB SNR), far below the echo it removes otherwise."""
    y = _room(tx, [(-10, 3)], snr_db=40.0)
    m, blocks = _blocks_seen(y, monkeypatch)
    bs = pipeline.ProtocolParams(modem="air-256qam").block_samples
    a, cleaned = echo.cancel(y, blocks, blocks, m, bs)
    part = y[a:a + len(cleaned)]
    assert 10 * np.log10(np.sum((cleaned - part) ** 2) / np.sum(part ** 2)) < -35


def test_finds_the_late_echo(tx, monkeypatch):
    """With an echo at 40 ms, -17 dB: what the canceller subtracts is that echo (the
    cleaned audio is closer to the direct path alone than the recording is). Right
    decisions are given here (those of the direct path: same positions); with the
    first pass's own decisions (7 % bit errors at this echo) one round removes only
    ~8 dB, hence pipeline.ECHO_ITERATIONS."""
    y = _room(tx, [(-17, 40)], snr_db=60.0)
    direct = _room(tx, [], snr_db=60.0)
    m, blocks = _blocks_seen(direct, monkeypatch)
    bs = pipeline.ProtocolParams(modem="air-256qam").block_samples
    a, cleaned = echo.cancel(y, blocks, blocks, m, bs)
    ref = direct[a:a + len(cleaned)]
    # inside the blocks only (before the first block: the preamble and header, not rebuilt)
    s = slice(int(min(b[0] for b in blocks)) - a + 48 * 60, int(max(b[0] for b in blocks)) - a)
    from imgsound.modem_ofdm import PILOT_NOTCH_HZ

    def on_carriers(e):
        # the Doppler pilot's tone in its notch is not rebuilt (it carries no data, the
        # receiver ignores it): its echo stays, so it is left out of the comparison
        f = np.fft.rfftfreq(len(e), 1 / 48000)
        spec = np.abs(np.fft.rfft(e)) ** 2
        return spec[(f >= 300) & ((f < PILOT_NOTCH_HZ[0] - 50) | (f > PILOT_NOTCH_HZ[1] + 50))].sum()
    err_before = on_carriers(y[a:a + len(cleaned)][s] - ref[s])
    err_after = on_carriers(cleaned[s] - ref[s])
    assert 10 * np.log10(err_after / err_before) < -10
