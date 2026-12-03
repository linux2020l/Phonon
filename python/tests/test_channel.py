"""Tests for the channel simulator: each stage does what it claims.

The most important one is test_fsk_ber_matches_theory: if the measured BER on
the ideal channel matches the textbook formula, then the noise level (SNR
definition) and the demodulator are both correct.
"""

import dataclasses

import numpy as np
from scipy import signal as sps
import pytest

from phonon import channel, measure, modem_fsk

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


def test_rs_codeword_failure_matches_theory():
    """RS(255,223) on the ideal channel at -1.4 dB: measured codeword failure rate
    must agree with the binomial theory (validates the FEC layer end to end)."""
    from phonon import pipeline
    # fsk4 pinned: the theory below is for its BER (the default modem is narrow-bpsk since 2026-11-26)
    params = pipeline.ProtocolParams(modem="fsk4", fec="rs", rs_parity=32, interleave_depth=1,
                                     use_erasures=False)
    rng = np.random.default_rng(11)
    total = failed = 0
    for _ in range(4):
        r = measure.run_trial(channel.MODELS["ideal"], -1.4, 8000, rng, params)
        total += r.codewords_total
        failed += r.codewords_failed
    theory = float(measure.theory_codeword_failure(-1.4, 32))
    assert 0.1 < theory < 0.9                       # a point where both can be measured
    assert failed / total == pytest.approx(theory, abs=0.12)


def test_fsk_ber_matches_theory():
    """At 0 dB SNR theory gives BER ~2.3e-3; measured must be within +-25 %."""
    rng = np.random.default_rng(5)
    data = rng.bytes(20000)  # 160k bits -> ~360 errors expected, ~5 % std
    x = 0.5 * modem_fsk.modulate(data)
    y = channel.add_noise(x, 0.0, FS, rng)
    errors = measure.count_bit_errors(data, modem_fsk.demodulate(y, len(data)))
    ber = errors / (len(data) * 8)
    assert ber == pytest.approx(measure.theory_ber(0.0, 'fsk4'), rel=0.25)


@pytest.mark.parametrize("offset_hz", [-300.0, -80.0, -20.0, 0.0, 35.0, 100.0, 210.0, 300.0])
def test_preamble_timing_and_offset_estimate(offset_hz):
    """Timing must not depend on frequency offset, and the offset must be measured
    (also beyond one tone step, which a Costas array resolves)."""
    from phonon import pipeline, sync
    tx = pipeline.transmit(b"x" * 50)
    rx = channel.frequency_shift(tx, offset_hz, FS)
    s = sync.find_preamble(rx, FS)
    true_start = int(pipeline.LEAD_SILENCE_S * FS)
    assert abs(s.start - true_start) <= 2                     # samples
    assert s.freq_offset_hz == pytest.approx(offset_hz, abs=0.5)


@pytest.mark.parametrize("snr_db", [-3.0])
def test_preamble_found_in_wideband_noise(snr_db):
    """At -3 dB in 3 kHz (= -12 dB over the full 24 kHz) sync must still work.
    The detection limit (score 0.3) is ~-4.5 dB; the most sensitive data mode
    (fsk4 + LDPC) needs -2 dB, so detection is never the bottleneck. The timing
    itself stays within 2 samples down to -8 dB."""
    from phonon import pipeline
    # no postamble: find_data_start takes the strongest preamble, at -3 dB either one
    tx = pipeline.transmit(b"x" * 50, params=pipeline.ProtocolParams(postamble=False))
    rx = channel.add_noise(tx, snr_db, FS, np.random.default_rng(4))
    data_start, s = pipeline.find_data_start(rx)
    assert abs(s.start - int(pipeline.LEAD_SILENCE_S * FS)) <= 5


@pytest.mark.parametrize("which", ["first", "last"])
def test_preamble_survives_three_destroyed_tones(which):
    """A dropout wiping out 3 of the 7 tones must not lose the whole image."""
    from phonon import pipeline, sync
    payload = b"fade" * 100
    tx = pipeline.transmit(payload)
    slot = int(sync.SLOT_SECONDS * FS)
    lead = int(pipeline.LEAD_SILENCE_S * FS)
    first = lead if which == "first" else lead + 4 * slot
    tx[first : first + 3 * slot] = 0.0
    rx = channel.add_noise(tx, 10.0, FS, np.random.default_rng(6))
    r = pipeline.receive(rx)
    assert r.ok and r.payload == payload


def test_preamble_test_vector():
    """Bit-exact on-air format, written out here independently from the
    specification (sync.py docstring): slot i carries TONE_HZ[COSTAS[i]]
    (checked as the strongest frequency of each 50 ms slot), then 10 ms of
    silence, then the blip sin(2*pi*(800 t + 20000 t^2)) for 30 ms with 2 ms
    raised-cosine fades (checked sample by sample)."""
    from phonon import sync
    expected = [1425, 1010, 1595, 775, 1960, 1745, 1245]   # Hz, slots 0..6
    x = sync.make_preamble(FS)
    slot = FS * 50 // 1000
    assert len(x) == 7 * slot + 480 + 1440                 # 350 + 10 + 30 ms
    for i, f in enumerate(expected):
        seg = x[i * slot + 480: (i + 1) * slot - 480]      # skip the 5 ms fades
        spectrum = np.abs(np.fft.rfft(seg, FS))             # 1 Hz bins
        assert abs(np.argmax(spectrum) - f) <= 2, i
    assert np.all(x[7 * slot: 7 * slot + 480] == 0)
    t = np.arange(1440) / FS
    blip = np.sin(2 * np.pi * (800 * t + 0.5 * (1200 / 0.03) * t ** 2))
    fade = 0.5 - 0.5 * np.cos(np.pi * np.arange(96) / 96)  # 2 ms
    blip[:96] *= fade
    blip[-96:] *= fade[::-1]
    assert np.allclose(x[7 * slot + 480:], blip, atol=1e-9)


def test_preamble_timing_in_reverberant_room():
    """A reverberant room (direct sound + a 60 ms noise-like tail as strong as
    the direct sound): the preamble start must be the DIRECT sound within 1 ms.
    (The Costas tones alone were up to 6-10 ms off in recorded rooms; the blip
    fixes that.)"""
    from phonon import pipeline, sync
    rng = np.random.default_rng(5)
    tx = pipeline.transmit(b"x" * 50)
    true = int(pipeline.LEAD_SILENCE_S * FS)
    errors = []
    for trial in range(5):
        n = int(0.3 * FS)
        tail = rng.normal(size=n) * np.exp(-np.arange(n) / (0.06 * FS))
        tail[: int(0.001 * FS)] = 0
        tail *= 1 / np.sqrt(np.sum(tail ** 2))             # tail energy = direct energy
        tail[0] = 1.0
        rx = channel.add_noise(sps_fftconvolve(tx, tail)[: len(tx)], 25.0, FS, rng)
        errors.append(sync.find_preamble(rx, FS).start - true)
    assert max(abs(e) for e in errors) <= 48, errors       # 1 ms


def sps_fftconvolve(a, b):
    from scipy.signal import fftconvolve
    return fftconvolve(a, b)


def test_no_false_preambles():
    """Noise, a steady tone, a slow sweep (like the old siren-like preamble) and
    every data modem must stay well below the detection threshold."""
    from scipy.signal import chirp
    from phonon import sync
    from phonon.modem import MODEMS, get_modem
    rng = np.random.default_rng(0)
    t = np.arange(10 * FS) / FS
    signals = {"noise": rng.normal(0, 0.1, 20 * FS),
               "tone": np.sin(2 * np.pi * 1425 * t),
               "sweep": np.tile(chirp(t[:FS], 800, 1, 2000), 5)}
    for m in MODEMS + ["header-fsk4"]:
        # at least 1 s of each (64QAM packs 2 x 1020 bytes into less than a preamble)
        parts = []
        while sum(map(len, parts)) < FS:
            parts.append(get_modem(m).modulate_block(rng.bytes(1020)))
        signals[m] = np.concatenate(parts) + rng.normal(0, 1e-3, 1)
    for name, x in signals.items():
        assert sync.find_all_preambles(x, FS) == [], name
        assert sync._coarse_scores(x, FS)[0].max() < 0.25, name


@pytest.mark.parametrize("name", list(channel.MODELS))
def test_every_channel_passes_clean_signal(name):
    """Without noise, the image must get through every channel model intact.
    Raw bit errors are allowed only where the channel has dropouts (FEC fixes them)."""
    from phonon import pipeline
    model = channel.MODELS[name]
    # fm_mobile (15 % of the time muted) is too harsh for the default RS(255,223):
    # it needs the robust setting measured in M4 (RS(255,191) + 50 % repair).
    # fsk4 pinned (the default before 2026-11-26): a clean signal through every channel, 0 bit errors.
    params = (pipeline.ProtocolParams(modem="fsk4", fec="rs", rs_parity=64, repair_fraction=0.5)
              if name == "fm_mobile" else pipeline.ProtocolParams(modem="fsk4"))
    # HF fading: fsk4 (4 ms symbols, no guard) fails from hf_poor on even without
    # noise (2 ms echo; DESIGN 6, HF study); the narrow OFDM modes are the HF ones.
    if model.hf_fading:
        params = pipeline.ProtocolParams(modem="narrow-bpsk")
    if name == "ultrasonic":                             # nothing passes below 16.5 kHz
        params = pipeline.ProtocolParams(modem="ultra-qpsk")
    r = measure.run_trial(model, None, 2000, np.random.default_rng(7), params)
    assert r.image_ok
    if not model.dropouts and not model.hf_fading:      # fading: FEC fixes the deep fades
        assert r.bit_errors == 0


def test_peak_reference_is_taken_at_the_transmitter():
    """Peak SNR on an echo channel: the noise follows the peak at the TRANSMITTER
    output (times the path's power gain), not the received peak. The echoes raise
    the received peak of an OFDM-like signal much more than a sine's; with the
    reference at the receiver that cost the OFDM-like signal several dB."""
    fs, n, snr_db = 48000, 48000, 10.0
    rng = np.random.default_rng(0)
    sine = 0.5 * np.sin(2 * np.pi * 1000 * np.arange(n) / fs)
    noisy = channel.bandpass(rng.standard_normal(n), (1500.0, 4500.0), fs, 8)
    noisy *= 0.5 / np.quantile(np.abs(noisy), 0.9999)
    model = channel.MODELS["acoustic"]
    gain = channel.propagation_gain(model, fs)
    assert gain == pytest.approx(1 + 0.4 ** 2 + 0.25 ** 2 + 0.1 ** 2, rel=0.01)  # band mean
    rx_papr = {}
    for k, x in (("sine", sine), ("noisy", noisy)):
        tx_out = channel.bandpass(x, model.band_hz, fs, model.filter_order)   # TX radio
        clean = channel.simulate(x, model, fs)
        y = channel.simulate(x, model, fs, snr_db, np.random.default_rng(1), "peak")
        noise = np.var(channel.bandpass(y - clean, (100.0, 20000.0), fs, 2)[2000:-2000])
        # expected: white noise of N0 = P_ref / (SNR * 3 kHz) over 0..fs/2, then the
        # RX band-pass keeps model.band_hz of it (approx. its width).
        p_ref = channel.peak_reference_power(tx_out) * gain
        width = model.band_hz[1] - model.band_hz[0]
        expected = p_ref / (10 ** (snr_db / 10) * 3000.0) * width
        assert noise == pytest.approx(expected, rel=0.1), k
        rx = clean[2000:-2000]
        rx_papr[k] = channel.peak_reference_power(rx) * 2 / np.mean(rx ** 2)
    assert 10 * np.log10(rx_papr["noisy"] / rx_papr["sine"]) > 4   # why it matters


def test_fast_preamble_test_vector():
    """Since header v4 the blip direction tells the header kind: the fast-header
    preamble is the same Costas part, then the blip DOWN:
    sin(2*pi*(2000 t - 20000 t^2)) for 30 ms, same fades (written out here
    independently from sync.py)."""
    from phonon import sync
    x, robust = sync.make_preamble(FS, fast_header=True), sync.make_preamble(FS)
    n_costas = 7 * (FS * 50 // 1000) + 480
    assert np.array_equal(x[:n_costas], robust[:n_costas])
    t = np.arange(1440) / FS
    blip = np.sin(2 * np.pi * (2000 * t - 0.5 * (1200 / 0.03) * t ** 2))
    fade = 0.5 - 0.5 * np.cos(np.pi * np.arange(96) / 96)
    blip[:96] *= fade
    blip[-96:] *= fade[::-1]
    assert np.allclose(x[n_costas:], blip, atol=1e-9)


@pytest.mark.parametrize("fast", [False, True])
@pytest.mark.parametrize("model_name, snr", [("ssb", 0), ("acoustic", 0), ("fm", 2)])
def test_header_kind_from_blip(fast, model_name, snr):
    """The receiver reads the header kind from the blip direction; measured: no
    error on ssb / fm / acoustic and three recorded rooms from 0 dB (peak) on,
    where neither header decodes yet. Unclear (None) is allowed, wrong is not."""
    from phonon import pipeline, sync
    rng = np.random.default_rng(2)
    seg = np.concatenate([sync.make_preamble(FS, fast), np.zeros(FS)])
    x = pipeline.AMPLITUDE * np.concatenate([np.zeros(FS // 2), seg, seg, seg])
    model = dataclasses.replace(channel.MODELS[model_name], clock_ppm=30)
    found = sync.find_all_preambles(channel.simulate(x, model, FS, snr, rng, "peak"), FS)
    kinds = [s.fast_header for s in found if s.score >= pipeline.MIN_PREAMBLE_SCORE]
    assert len(kinds) == 3 and all(k in (fast, None) for k in kinds) and kinds.count(fast) >= 2


def test_moving_echo_doppler():
    """A reflector moving at constant speed v shifts its echo by f * 2v/c
    (there and back). Checked on a 12 kHz tone with the reflector in the middle
    of its sinusoidal swing, where the speed is the peak 2*pi*f_m*A; a still
    reflector (A = 0) is a plain delayed copy."""
    fs, f0 = 48000, 12000.0
    amp, fm = 0.10, 0.25                  # 10 cm at 0.25 Hz: peak 0.157 m/s
    t = np.arange(fs * 4) / fs
    x = np.sin(2 * np.pi * f0 * t)
    echo = channel.add_moving_echo(x, 0.001, 1.0, amp, fm, fs) - x
    # at t = 2 s (half a motion period) the delay falls at its fastest rate,
    # -d(delay)/dt = 2v/c: the reflector comes closer, the echo comes out higher
    seg = echo[2 * fs - fs // 4: 2 * fs + fs // 4] * np.hanning(fs // 2)
    spec = np.abs(np.fft.rfft(seg, 16 * fs))
    f_peak = np.argmax(spec) / 16
    v = 2 * np.pi * fm * amp
    expected = f0 * (1 + 2 * v / channel.SPEED_OF_SOUND)
    assert abs(f_peak - expected) < 1.5, (f_peak, expected)
    still = channel.add_moving_echo(x, 0.001, 0.5, 0.0, 1.0, fs)
    assert np.allclose(still[100:], x[100:] + 0.5 * x[52:-48])


def test_hf_fading_gain_has_the_specified_statistics():
    """Watterson fading gain: mean power 1, Rayleigh amplitude (|g|^2 below 0.1
    about 1 - e^-0.1 = 9.5 % of the time), Gaussian Doppler spectrum whose 2 sigma
    is the specified spread."""
    rng = np.random.default_rng(1)
    fs = 1000
    spread = 1.0
    g = channel.fading_gain(fs * 3000, spread, fs, rng)       # 3000 s
    p = np.abs(g) ** 2
    assert abs(p.mean() - 1) < 0.05
    assert abs(np.mean(p < 0.1) - (1 - np.exp(-0.1))) < 0.015
    spec = np.abs(np.fft.fft(g)) ** 2
    f = np.fft.fftfreq(len(g), 1 / fs)
    sigma = np.sqrt(np.sum(f ** 2 * spec) / np.sum(spec))
    assert abs(2 * sigma - spread) < 0.05 * spread


def test_hf_channel_keeps_mean_power_and_fades():
    rng = np.random.default_rng(2)
    fs = 48000
    t = np.arange(fs * 60) / fs
    x = np.sin(2 * np.pi * 1500 * t)                            # one tone, 60 s
    y = channel.watterson(x, 1e-3, 1.0, fs, rng)
    env = np.abs(sps.hilbert(y))[fs:-fs]
    ratio = np.mean(env ** 2) / np.mean(np.abs(sps.hilbert(x))[fs:-fs] ** 2)
    assert 0.6 < ratio < 1.4                                     # one realization of a fade
    assert np.percentile(env, 2) < 0.25 * np.median(env)        # deep fades happen


# --- FM radio link (E33) ----------------------------------------------------

def _rf_noise(z, cnr_db, bw, seed):
    n0 = 1.0 / (10 ** (cnr_db / 10) * bw)
    rng = np.random.default_rng(seed)
    return np.sqrt(n0 * FS / 2) * (rng.standard_normal(len(z)) + 1j * rng.standard_normal(len(z))), n0


def test_fm_modulate_then_discriminate_is_exact():
    """Without noise and filter the discriminator returns the audio sample for sample
    (the phase is the running sum of the audio, its step is the audio again)."""
    x = tone(1300, 0.2, amp=0.35)
    y = channel.fm_discriminate(channel.fm_modulate(x, 2500.0, 0.4, FS), 2500.0, 0.4, FS)
    assert np.allclose(y[1:], x[1:], atol=1e-9)


def test_fm_link_noise_matches_theory():
    """Above the FM threshold the discriminator's noise is parabolic: only the noise
    in quadrature with the carrier moves the phase (N0/2 per Hz of the C = 1 carrier),
    and frequency = d(phase)/dt multiplies its density by f^2. In 300-3000 Hz:
    (1/3)(3000^3 - 300^3) N0 Hz^2, i.e. that / deviation^2 in audio units."""
    dev, bw = 2500.0, 11000.0
    z = channel.fm_modulate(tone(1000, 4), dev, 1.0, FS)
    clean = channel.fm_discriminate(channel.if_filter(z, bw, FS), dev, 1.0, FS)
    noise, n0 = _rf_noise(z, 20.0, bw, 1)
    y = channel.fm_discriminate(channel.if_filter(z + noise, bw, FS), dev, 1.0, FS)
    e = channel.bandpass(y - clean, (300.0, 3000.0), FS, 8)[4800:-4800]
    theory = (3000.0 ** 3 - 300.0 ** 3) / 3 * n0 / dev ** 2
    assert 10 * np.log10(np.var(e) / theory) == pytest.approx(0.0, abs=0.3)


def test_fm_link_clicks_below_threshold():
    """The threshold effect: no clicks well above ~10 dB CNR, hundreds per second below."""
    dev, bw = 2500.0, 11000.0
    z = channel.fm_modulate(tone(1000, 2), dev, 1.0, FS)
    clean = channel.fm_discriminate(channel.if_filter(z, bw, FS), dev, 1.0, FS)
    clicks = {}
    for cnr in (20.0, 6.0):
        noise, _ = _rf_noise(z, cnr, bw, 2)
        y = channel.fm_discriminate(channel.if_filter(z + noise, bw, FS), dev, 1.0, FS)
        clicks[cnr] = np.sum(np.abs(y - clean) > 2.0) / 2     # spikes above 2x full scale, per s
    assert clicks[20.0] == 0
    assert clicks[6.0] > 100


def test_vox_mask_attack_hang_and_rekey():
    """The first ATTACK of the sound is lost; a pause shorter than HANG keeps the radio
    keyed; a longer one unkeys it and the next sound pays the attack again."""
    def on(a, b):
        return np.ones(int((b - a) * FS))
    def off(a, b):
        return np.zeros(int(round((b - a) * FS)))
    # sound 0.5-1.5 s, short pause (0.1 s), sound 1.6-2.0, long pause (0.6 s), sound 2.6-3.0
    x = 0.3 * np.concatenate([off(0, 0.5), on(0.5, 1.5), off(1.5, 1.6), on(1.6, 2.0),
                              off(2.0, 2.6), on(2.6, 3.0), off(3.0, 4.0)])
    k = channel.vox_mask(x, FS, attack_s=0.2, hang_s=0.3)
    at = lambda s: bool(k[int(s * FS)])
    assert not at(0.65) and at(0.75)          # keyed 0.2 s after the onset
    assert at(1.55) and at(2.25)              # 0.1 s pause bridged; hang after 2.0 s
    assert not at(2.35)                       # 0.3 s hang over: unkeyed
    assert not at(2.75) and at(2.85)          # attack again
    assert at(3.25) and not at(3.35)


def test_radio_link_vox_and_squelch_tail():
    """Silent until the VOX keys, the signal while keyed, then a noise burst of the
    squelch tail, then silence."""
    x = np.concatenate([np.zeros(FS // 2), tone(1000, 1.0, amp=0.3), np.zeros(2 * FS)])
    model = dataclasses.replace(channel.MODELS["fm_rf"], vox=(0.2, 0.3), squelch_tail_s=0.15)
    y = channel.radio_link(x, model, FS, None, np.random.default_rng(3), vox_input=x)
    seg = lambda a, b: y[int(a * FS): int(b * FS)]
    assert np.all(seg(0, 0.69) == 0)                         # before the key (VOX attack)
    assert rms(seg(0.75, 1.45)) == pytest.approx(0.3 / np.sqrt(2), rel=0.05)   # the tone
    assert rms(seg(1.81, 1.94)) > 0.3                        # squelch tail: loud noise
    assert np.all(seg(1.96, 3.5) == 0)                       # squelch closed


def test_rf_model_takes_cnr_not_snr():
    x = tone(1000, 0.2)
    with pytest.raises(ValueError):
        channel.simulate(x, channel.MODELS["fm_rf"], FS, snr_db=10.0)
    with pytest.raises(ValueError):
        channel.simulate(x, channel.MODELS["fm"], FS, cnr_db=10.0)
    with pytest.raises(ValueError):   # an audio path stage on an RF model is not ignored
        channel.simulate(x, dataclasses.replace(channel.MODELS["fm_rf"], freq_offset_hz=20.0), FS)
    a = channel.simulate(x, channel.MODELS["fm_rf"], FS, rng=np.random.default_rng(5), cnr_db=8.0)
    b = channel.simulate(x, channel.MODELS["fm_rf"], FS, rng=np.random.default_rng(5), cnr_db=8.0)
    assert np.array_equal(a, b)       # seeded: repeatable
