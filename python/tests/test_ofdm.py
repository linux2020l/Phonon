"""Tests for the OFDM modem and for clock-drift tracking (both modems)."""

import dataclasses

import numpy as np
import pytest

from imgsound import channel, measure, packets, pipeline
from imgsound.modem import MODEMS, get_modem

FS = 48000
OFDM = [m for m in MODEMS if m != "fsk4"]


@pytest.mark.parametrize("name", OFDM)
def test_block_roundtrip_with_timing_error(name):
    """Clean signal, block start misjudged within the profile's tolerance
    (-backoff ... +(prefix - backoff)): bit-exact, and the timing error is
    measured to within a sample. Blocks at least as long as the protocol sends
    (air: >= 8 symbols; one symbol of 1024QAM is too little to estimate the channel
    to the precision 32 levels per axis need)."""
    m = get_modem(name)
    p = m.profile
    data = np.random.default_rng(0).bytes(max(1020, pipeline.ProtocolParams(modem=name).block_bytes))
    sig = np.concatenate([np.zeros(3000), m.modulate_block(data), np.zeros(3000)])
    for shift in (0, 40, -(p.backoff - 10), min(150, p.cp - p.backoff - 10)):
        r = m.demodulate_block(sig, 3000 - shift, len(data))
        if m.modulation in ("1024qam", "4096qam"):
            # the rare peaks the DAC limit (CLIP) cuts leave a raw BER ~6e-5 at 32
            # levels per axis (E12); the LDPC removes it (live: complete pictures)
            limit = 1e-4 if m.modulation == "1024qam" else 2e-2   # 4096QAM: 1e-2 (E12)
            assert _block_ber(name, data, sig, 3000 - shift) < limit
        else:
            assert r.data == data
        assert r.timing_offset == pytest.approx(shift, abs=1.0)


@pytest.mark.parametrize("name, snr_db", [("narrow-bpsk", 0), ("narrow-qpsk", 4), ("narrow-16qam", 12)])
def test_ber_within_1_5_db_of_theory(name, snr_db):
    """Implementation loss (pilot-based channel estimation) must stay small:
    the measured BER must be no worse than theory at 1.5 dB lower SNR.
    PAPR reduction is off here: its clipping noise is a separate, deliberate cost."""
    from imgsound.modem_ofdm import PROFILES, OfdmModem
    profile, _, modulation = name.partition("-")
    m = OfdmModem(PROFILES[profile], modulation, papr_db=None)
    rng = np.random.default_rng(1)
    data = rng.bytes(4080)
    x = np.concatenate([np.zeros(5000), 0.5 * m.modulate_block(data), np.zeros(5000)])
    y = channel.add_noise(x, snr_db, FS, rng)
    r = m.demodulate_block(y, 5000, len(data))
    ber = measure.count_bit_errors(data, r.data) / (len(data) * 8)
    assert m.theory_ber(snr_db) < ber < m.theory_ber(snr_db - 1.5)


@pytest.mark.parametrize("name", OFDM)
def test_pipeline_loopback(name):
    params = pipeline.ProtocolParams(modem=name)
    payload = np.random.default_rng(2).bytes(3000)
    r = pipeline.receive(pipeline.transmit(payload, params=params), params)
    assert r.ok and r.payload == payload


@pytest.mark.parametrize("model_name, snr", [("ssb", 15), ("acoustic", 20), ("fm", 15)])
def test_qpsk_through_channels(model_name, snr):
    """Frequency offset (ssb), echoes (acoustic), emphasis + limiter (fm)."""
    params = pipeline.ProtocolParams(modem="narrow-qpsk")
    r = measure.run_trial(channel.MODELS[model_name], snr, 3000, np.random.default_rng(3), params)
    assert r.image_ok


@pytest.mark.parametrize("modem", ["fsk4", "narrow-qpsk"])
@pytest.mark.parametrize("ppm", [-80, 50])
def test_clock_drift_is_tracked(modem, ppm):
    """Sound cards of two devices differ by tens of ppm. Before M5 the receiver
    lost the image already at 25 ppm. Now 4000-byte images must survive 50-80 ppm."""
    params = pipeline.ProtocolParams(modem=modem)
    model = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=ppm)
    r = measure.run_trial(model, 15.0, 4000, np.random.default_rng(4), params)
    assert r.image_ok


@pytest.mark.parametrize("name", OFDM)
def test_papr_reduction(name):
    """Default OFDM modems keep their peak-to-average ratio near the target,
    and the clipping noise must not break a clean round trip."""
    from imgsound.modem_ofdm import default_papr_db
    m = get_modem(name)
    data = np.random.default_rng(6).bytes(max(4080, pipeline.ProtocolParams(modem=name).block_bytes))
    x = m.modulate_block(data)
    papr_db = 20 * np.log10(np.max(np.abs(x)) / np.sqrt(np.mean(x ** 2)))
    target = default_papr_db(m.profile.name, m.modulation)
    assert papr_db < (target + 1.0 if target is not None else 16.0)   # None: not clipped (1024QAM)
    y = np.concatenate([np.zeros(100), x])
    if m.modulation in ("1024qam", "4096qam"):     # the DAC-limit floor (E12)
        assert _block_ber(name, data, y, 100) < (1e-4 if m.modulation == "1024qam" else 2e-2)
    else:
        assert m.demodulate_block(y, 100, len(data)).data == data


def test_ofdm_is_much_faster():
    """The point of M5: airtime for the same image (same code for all three;
    the default codes differ by modem since header v4)."""
    fsk = pipeline.ProtocolParams(modem="fsk4", fec="ldpc").airtime_s(4000)
    qpsk = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc").airtime_s(4000)
    qam16 = pipeline.ProtocolParams(modem="narrow-16qam", fec="ldpc").airtime_s(4000)
    assert qpsk < fsk / 4 and qam16 < fsk / 8


# --- room profile and the receiver fixes that came with it (hardware tests) ---

def _block_ber(name, data, y, start):
    r = get_modem(name).demodulate_block(y, start, len(data))
    sent = np.unpackbits(np.frombuffer(data, np.uint8))
    got = np.unpackbits(np.frombuffer(r.data, np.uint8))
    return np.mean(sent != got)


@pytest.mark.parametrize("name", ["room-16qam", "air-16qam"])
def test_block_shorter_than_pilot_period(name):
    """255 bytes = 1-2 symbols of room-16qam / air-16qam: half the carriers never
    see a pilot in the block. They used to be equalized with a zero channel
    estimate (BER ~0.3); now they are interpolated from their neighbours."""
    m = get_modem(name)
    data = np.random.default_rng(1).bytes(255)
    assert m.n_symbols(len(data)) < m.profile.pilot_spacing
    x = np.concatenate([np.zeros(3000), m.modulate_block(data), np.zeros(3000)])
    y = channel.add_echoes(x, ((0.002, 0.3),), FS) + np.random.default_rng(2).normal(0, 1e-3, len(x))
    assert _block_ber(name, data, y, 3000) < 1e-3


def test_clock_drift_inside_short_blocks(monkeypatch):
    """room-16qam blocks are 7 symbols of 80 ms. A moving average of the timing
    over +-12 symbols cannot follow the drift inside such a block (BER 3e-3 at
    30 ppm on an ideal channel). With several segments the pipeline measures
    the clock ratio from the preambles and passes it to the demodulator: no
    errors. With one segment it is measured from the blocks decoded so far, so
    only the first two blocks see the drift (rare bit errors, LDPC fixes them)."""
    monkeypatch.setattr(pipeline, "SYNC_INTERVAL_S", 10.0)  # several segments, short test
    model = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=30)
    # the layout this was measured with (rate 7/8, 20 % repair)
    params = pipeline.ProtocolParams(modem="room-16qam", fec="ldpc", repair_fraction=0.2)
    multi = measure.run_trial(model, 40, 12000, np.random.default_rng(1), params, "peak")
    # Was "no raw bit error at all"; with the band-limited clock simulation (since
    # 2026-11-25) 1 noise error in 147 kbit appeared: what matters is no codeword lost.
    assert multi.bit_errors / multi.n_bits < 1e-4 and multi.codewords_failed == 0 and multi.image_ok
    single = measure.run_trial(model, 40, 4000, np.random.default_rng(1), params, "peak")
    assert single.bit_errors / single.n_bits < 1e-3 and single.image_ok


@pytest.mark.parametrize("name", ["room-bpsk", "room-qpsk", "air-qpsk", "narrow-qpsk"])
def test_residual_frequency_offset(name):
    """An offset the preamble did not catch (0.3-0.9 Hz, e.g. its bias in a
    reverberant room) turns the common phase a full cycle within a long block
    (room-bpsk: 3.4 s). The per-carrier average over the block then faded out
    (room-bpsk at 0.3 Hz: BER 0.49); the common-phase rate is now removed first.
    Blocks as the protocol sends them (default depth): for air that is >= 8
    symbols (min_block_symbols); a 2-4 symbol air block cannot measure 0.5 Hz
    (BER 0.09 at 4 symbols), at 11 symbols it is error-free."""
    m = get_modem(name)
    data = np.random.default_rng(3).bytes(pipeline.ProtocolParams(modem=name).block_bytes)
    x = np.concatenate([np.zeros(3000), m.modulate_block(data), np.zeros(3000)])
    for df in (0.3, 0.5, 0.9):
        assert _block_ber(name, data, channel.frequency_shift(x, df, FS), 3000) == 0, df


def test_room_profile_rides_out_long_echoes():
    """A 35 ms echo: beyond air's 18 ms guard, inside room's 42 ms."""
    data = np.random.default_rng(3).bytes(1020)
    ber = {}
    for name in ("air-qpsk", "room-qpsk"):
        m = get_modem(name)
        x = np.concatenate([np.zeros(3000), m.modulate_block(data), np.zeros(6000)])
        y = channel.add_echoes(x, ((0.035, 0.5),), FS)
        ber[name] = _block_ber(name, data, y, 3000)
    assert ber["room-qpsk"] == 0
    assert ber["air-qpsk"] > 0.01


# --- second receiver pass over a segment (pipeline._second_pass) ---

def test_residual_offset_is_measured():
    """Each block reports the frequency offset left after the caller's estimate;
    the second pass adds the segment's average to the preamble's offset."""
    m = get_modem("room-qpsk")
    data = np.random.default_rng(0).bytes(1020)
    x = np.concatenate([np.zeros(3000), m.modulate_block(data), np.zeros(3000)])
    y = channel.frequency_shift(x, 0.3, FS)
    for df in (0.0, 0.3, 0.6):
        r = m.demodulate_block(y, 3000, len(data), df)
        assert r.data == data
        assert r.freq_residual_hz == pytest.approx(0.3 - df, abs=0.03)


def test_channel_prior_lowers_ber_of_short_blocks():
    """room-16qam blocks (7 symbols) see each carrier's pilot 1-2 times. With the
    channel averaged over 12 blocks as a prior the estimate is far less noisy."""
    m = get_modem("room-16qam")
    rng = np.random.default_rng(8)
    blocks = [rng.bytes(1020) for _ in range(12)]
    x = np.concatenate([m.modulate_block(b) for b in blocks])
    n = len(x) // len(blocks)
    y = channel.add_noise(np.concatenate([np.zeros(3000), x, np.zeros(3000)]), 22, FS, rng)
    first = [m.demodulate_block(y, 3000 + i * n, 1020) for i in range(len(blocks))]
    acc = sum(d.channel * d.channel_looks for d in first)  # no echoes: no phase to align
    looks = sum(d.channel_looks for d in first).astype(float)
    prior = (acc / looks, looks)
    def ber(results):
        return np.mean([measure.count_bit_errors(b, d.data) for b, d in zip(blocks, results)]) / 8160
    second = [m.demodulate_block(y, 3000 + i * n, 1020, channel_prior=prior)
              for i in range(len(blocks))]
    assert ber(second) < 0.3 * ber(first)  # measured: 1.8e-3 -> 1.7e-4


def test_second_pass_corrects_the_offset_and_adds_codewords(monkeypatch):
    """Blocks with a true 0.4 Hz offset, demodulated with the preamble's df = 0
    and marked failed: the second pass must re-demodulate them at ~0.4 Hz and
    hand every codeword to the fountain decoder (counted as no longer failed)."""
    params = pipeline.params_from_spec("room-qpsk/ldpc12")
    payload = np.random.default_rng(9).bytes(1500)
    blocks = pipeline.build_blocks(payload, params=params)
    m = params.m
    x = np.concatenate([np.zeros(3000)] + [m.modulate_block(b) for b in blocks]
                       + [np.zeros(3000)])
    y = channel.frequency_shift(x, 0.4, FS)
    n = params.block_samples
    done = [(i, 3000 + i * n, None, m.demodulate_block(y, 3000 + i * n, len(b)),
             [False] * params.interleave_depth) for i, b in enumerate(blocks)]
    used_df = []
    orig = type(m).demodulate_block
    def spy(self, samples, start, n_bytes, df=0.0, ratio=None, channel_prior=None):
        used_df.append(df)
        return orig(self, samples, start, n_bytes, df, ratio, channel_prior)
    monkeypatch.setattr(type(m), "demodulate_block", spy)
    st = pipeline._RxState()
    st.failed = len(blocks) * params.interleave_depth
    pipeline._second_pass(y, done, 0, 0.0, params, packets.make_image_id(payload), st)
    assert used_df and all(abs(df - 0.4) < 0.03 for df in used_df)
    assert st.failed == 0
    assert st.objects[0].try_solve()


def test_clock_search_for_long_wideband_blocks(monkeypatch):
    """A profile with long blocks reaching 20 kHz (12.5 Hz carriers, 45 ms
    prefix: a candidate for fast acoustic transfer) decodes NOTHING at 30 ppm
    unless the receiver searches the clock error on the first block
    (pipeline._SegmentDecoder._search_clock): the drift inside a 1.4 s block
    turns the top carriers by ~5 rad, and without a decoded block there is
    nothing to measure the drift from. Registered for this test only.
    Without the postamble: with it, preamble + postamble give the clock too (below)."""
    from imgsound import header, modem, modem_ofdm
    prof = modem_ofdm.OfdmProfile("tlong", (300.0, 20000.0), cp=2160, backoff=144,
                                  freq_smooth=0, fft_size=3840)
    monkeypatch.setitem(modem_ofdm.PROFILES, "tlong", prof)
    monkeypatch.setattr(header, "MODEM_IDS", header.MODEM_IDS + ["tlong-16qam"])
    monkeypatch.setattr(modem, "MODEMS", modem.MODEMS + ["tlong-16qam"])
    p = pipeline.ProtocolParams(modem="tlong-16qam", fec="ldpc23", interleave_depth=24,
                                postamble=False)
    payload = np.random.default_rng(1).integers(0, 256, 12000, dtype=np.uint8).tobytes()
    y = channel.clock_offset(pipeline.transmit(payload, params=p), 30)
    monkeypatch.setattr(pipeline, "CLOCK_SEARCH_BLOCKS", 0)
    with pytest.raises(pipeline.ReceiveError):
        pipeline.receive(y)
    monkeypatch.setattr(pipeline, "CLOCK_SEARCH_BLOCKS", 3)
    r = pipeline.receive(y)
    assert r.ok and r.codewords_failed == 0
    # The same with its postamble and no search: the clock from preamble + postamble
    # (pipeline._postamble_clock) is what the second pass then uses.
    p = dataclasses.replace(p, postamble=None)
    y = channel.clock_offset(pipeline.transmit(payload, params=p), 30)
    monkeypatch.setattr(pipeline, "CLOCK_SEARCH_BLOCKS", 0)
    r = pipeline.receive(y)
    assert r.ok and r.codewords_failed == 0


def test_noisy_band_is_weighted_down(monkeypatch):
    """E7: noise 15 dB stronger on 2100-2600 Hz (a quarter of narrow's carriers).
    Weighting by |H|^2 alone gave the LDPC confident garbage from those carriers
    and nothing decoded; the per-carrier noise from the pilots weights them down."""
    from scipy.signal import butter, sosfilt
    from imgsound import modem_ofdm
    payload = np.random.default_rng(7).bytes(1500)
    tx = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem="narrow-qpsk"))
    rng = np.random.default_rng(8)
    snr = 7.0
    rx = channel.add_noise(tx, snr, FS, rng)
    sigma = np.sqrt(channel.active_power(tx) / 10 ** (snr / 10) / 3000 * FS / 2)
    sos = butter(4, (2100, 2600), "bandpass", fs=FS, output="sos")
    rx = rx + sosfilt(sos, rng.normal(0.0, 10 ** (15 / 20) * sigma, len(rx)))
    assert modem_ofdm.NOISE_WEIGHTING == "pilot"                # the default
    r = pipeline.receive(rx)
    assert r.ok and r.payload == payload
    monkeypatch.setattr(modem_ofdm, "NOISE_WEIGHTING", "off")
    try:
        assert not pipeline.receive(rx).ok
    except pipeline.ReceiveError:
        pass


def test_dense_qam_tables_are_gray_and_unit_energy():
    """256QAM / 1024QAM (E12): 16- / 32-PAM per axis, Gray (neighbours differ in
    one bit, the same rule as the 8-PAM of 64QAM), mean energy 1."""
    from imgsound import modem_ofdm as mo
    assert (mo._gray_pam(3)[1] == mo._PAM8[1]).all() and (mo._gray_pam(2)[1] == mo._PAM4[1]).all()
    for name, levels in (("256qam", 16), ("1024qam", 32), ("4096qam", 64)):
        bpc, (lv, gray), scale = mo.MODULATIONS[name]
        assert bpc == 2 * gray.shape[1] and len(lv) == levels
        assert all(np.sum(gray[i] != gray[i + 1]) == 1 for i in range(levels - 1))
        pts = (lv[:, None] + 1j * lv[None, :]) * scale
        assert np.mean(np.abs(pts) ** 2) == pytest.approx(1.0)


@pytest.mark.parametrize("name, snr", [("air-256qam", 40), ("air-1024qam", 48), ("air-4096qam", 56)])
def test_dense_qam_over_a_cable(name, snr):
    """Through an ideal channel (a cable) with a clock error: the picture arrives."""
    model = dataclasses.replace(channel.MODELS["ideal"], clock_ppm=30)
    params = pipeline.ProtocolParams(modem=name)
    assert params.fec == "ldpc23" and params.fast_header
    payload = np.random.default_rng(4).bytes(12000)
    rx = channel.simulate(pipeline.transmit(payload, params=params), model, FS, snr,
                          np.random.default_rng(5))
    r = pipeline.receive(rx)
    assert r.ok and r.payload == payload and r.modem == name
