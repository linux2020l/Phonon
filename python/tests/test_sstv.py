"""Classic SSTV (phonon/sstv.py): the mode table against two independent programs, and
the receiver on our own and on pySSTV's transmissions, clean, noisy, detuned, with a
clock error, without a VIS.

Receiving is slow-ish in Python (a 36 s picture ~3 s), so the receive tests use the
short modes; tests/test_sstv.py takes about a minute."""
from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest
from PIL import Image

from phonon import sstv

CARD = Path(__file__).resolve().parents[2] / "samples" / "test_card.png"
SR = sstv.SR


def luma_psnr(a: np.ndarray, b: np.ndarray) -> float:
    ya = np.asarray(Image.fromarray(a).convert("L"), float)
    yb = np.asarray(Image.fromarray(b).convert("L"), float)
    return float(10 * np.log10(255 ** 2 / max(np.mean((ya - yb) ** 2), 1e-9)))


def noisy(x: np.ndarray, snr_db: float, seed: int = 1) -> np.ndarray:
    """AWGN at snr_db in 3 kHz (the project's reference): the noise over the whole
    24 kHz band is 8x the noise in 3 kHz."""
    rng = np.random.default_rng(seed)
    p = np.mean(x.astype(float) ** 2)
    return (x + rng.normal(0, np.sqrt(p / 10 ** (snr_db / 10) * SR / 2 / 3000), len(x))
            ).astype(np.float32)


def pad(x: np.ndarray, before_s: float = 0.5, after_s: float = 0.5) -> np.ndarray:
    return np.concatenate([np.zeros(int(before_s * SR), np.float32), x,
                           np.zeros(int(after_s * SR), np.float32)])


@pytest.fixture(scope="module")
def robot36():
    return sstv.transmit(CARD, "robot-36"), sstv._fit(CARD, sstv.MODES["robot-36"])


# --- the table ---------------------------------------------------------------------

def test_every_mode_lasts_what_qsstv_says():
    """The scan lengths reproduce QSSTV's image time (sstvparam.cpp) for every mode it
    lists, to 20 ms in up to 400 s: a wrong porch or sync would show here."""
    checked = 0
    for m in sstv.MODES.values():
        if m.qsstv_s is None:
            continue
        # 20 ms, or 100 ppm of the longest (QSSTV rounds its Pasokon times)
        assert abs(m.seconds - m.qsstv_s) < max(0.02, 1e-4 * m.qsstv_s), (m.key, m.seconds)
        checked += 1
    assert checked >= 30


def test_transmission_length_is_vis_plus_picture():
    m = sstv.MODES["bw-8"]
    x = sstv.transmit(CARD, m)
    vis_s = sum(ms for _, ms in sstv.vis_segments(m.vis)) / 1000
    assert abs(len(x) / SR - (vis_s + m.seconds)) < 0.002


def test_vis_codes_match_pysstv():
    """pySSTV (an independent implementation) writes the 7-bit code + the parity bit."""
    color = pytest.importorskip("pysstv.color")
    import pysstv.grayscale as grey
    pairs = {
        color.MartinM1: "martin-m1",
        color.ScottieS1: "scottie-s1", color.ScottieS2: "scottie-s2",
        color.ScottieDX: "scottie-dx", color.Robot36: "robot-36",
        color.PD90: "pd-90", color.PD120: "pd-120", color.PD160: "pd-160",
        color.PD180: "pd-180", color.PD240: "pd-240", color.PD290: "pd-290",
        color.PasokonP3: "pasokon-p3", color.PasokonP5: "pasokon-p5",
        color.PasokonP7: "pasokon-p7", color.WraaseSC2120: "sc2-120",
        color.WraaseSC2180: "sc2-180", grey.Robot8BW: "bw-8", grey.Robot24BW: "bw-24",
    }
    for cls, key in pairs.items():
        m = sstv.MODES[key]
        assert cls.VIS_CODE & 0x7F == m.vis, key
        assert (cls.WIDTH, cls.HEIGHT) == (m.width, m.height), key
    # Martin M2: pySSTV sends 160 pixels per line; MMSSTV, QSSTV and slowrx 320 (ours)
    assert color.MartinM2.VIS_CODE == sstv.MODES["martin-m2"].vis


def test_vis_codes_are_unique_and_extended_ones_marked():
    assert len(sstv.BY_VIS) == len(sstv.MODES)
    for m in sstv.MODES.values():
        if m.vis > 0x7F:
            assert m.vis & 0xFF == sstv.EXT_VIS, m.key
            assert m.family.startswith("MMSSTV")


def test_vis_bits_and_parity():
    seg = sstv.vis_segments(0x5F)                      # PD 120: 1011111, parity 0
    bits = [1 if hz == sstv.F_BIT1 else 0 for hz, ms in seg[4:12]]
    assert bits == [1, 1, 1, 1, 1, 0, 1, 0]
    assert len(sstv.vis_segments(0x2523)) == 4 + 16 + 1   # extended: 16 bits


# --- the receiver ------------------------------------------------------------------

def test_loopback_clean(robot36):
    x, ref = robot36
    pics = sstv.receive(pad(x))
    assert len(pics) == 1
    p = pics[0]
    assert p.mode.key == "robot-36" and p.vis
    assert p.rows == 240
    assert luma_psnr(p.image, ref) > 30
    assert p.snr_db > 35


def test_recording_that_starts_with_the_vis(robot36):
    """No silence before the VIS (a file written by a transmitter): the leader's edge
    may be refined to just before 0 s and must still count."""
    x, ref = robot36
    pics = sstv.receive(x)
    assert len(pics) == 1 and pics[0].mode.key == "robot-36"


def test_noise_offset_and_clock(robot36):
    """15 dB in 3 kHz, tuned 60 Hz off (SSB), a sound card 2000 ppm slow: the AFC and
    the slant fit take both out, the SNR estimate reads the noise."""
    from scipy.signal import resample_poly
    x, ref = robot36
    n = np.arange(len(x))
    from scipy.signal import hilbert
    analytic = hilbert(x)
    shifted = np.real(analytic * np.exp(2j * np.pi * 60 * n / SR)).astype(np.float32)
    slow = resample_poly(shifted, 1002, 1000).astype(np.float32)     # +2000 ppm long
    p = sstv.receive(pad(noisy(slow, 15)))[0]
    assert p.mode.key == "robot-36"
    # resampling stretches the frequencies too: 1960 Hz becomes 1960 / 1.002
    assert abs(p.offset_hz - ((sstv.F_LEADER + 60) / 1.002 - sstv.F_LEADER)) < 3
    assert abs(p.clock_ppm - 2000) < 100
    assert abs(p.snr_db - 15) < 1.5
    assert luma_psnr(p.image, ref) > 18


def test_without_vis(robot36):
    """Tuned in late: no VIS, the first 3 s of the picture missing; the mode comes from
    the sync pulses (line period + pulse width)."""
    x = sstv.transmit(CARD, "robot-36", vis=False)
    p = sstv.receive(x[3 * SR:])[0]
    assert p.mode.key == "robot-36" and not p.vis


def test_extended_vis_is_read():
    """MMSSTV's 16-bit VIS (0x23 first): read from the VIS alone, the picture after it
    cut short (MP73 is 73 s)."""
    m = sstv.MODES["mp-73"]
    x = sstv.transmit(CARD, m)
    vis_s = sum(ms for _, ms in sstv.vis_segments(m.vis)) / 1000
    bb = sstv._Baseband(pad(x[: int((vis_s + 2) * SR)]), SR)
    found = sstv._find_vis(bb)
    assert found
    mode, start, note = sstv._read_vis(bb, *found[0])
    assert mode is m, note
    assert abs(start - (0.5 + vis_s)) < 0.002


@pytest.mark.parametrize("cls_name,key,min_psnr", [
    ("Robot8BW", "bw-8", 20),
    ("Robot36", "robot-36", 25),
    # pySSTV's Scottie places the scans 2-3 pixels later in the line than the spec
    # (and QSSTV, our transmitter): the picture is right but shifted, hence 18 dB
    ("ScottieS2", "scottie-s2", 18),
])
def test_pysstv_transmission(cls_name, key, min_psnr):
    """Another program's transmitter: pySSTV's output decodes (its own timing
    rounding, its own colour conversion)."""
    pysstv = pytest.importorskip("pysstv")
    import pysstv.color
    import pysstv.grayscale
    cls = getattr(pysstv.color, cls_name, None) or getattr(pysstv.grayscale, cls_name)
    m = sstv.MODES[key]
    img = Image.fromarray(sstv._fit(CARD, m))
    s = cls(img, SR, 16)
    x = np.fromiter(s.gen_values(), np.float32) * 0.5
    p = sstv.receive(pad(x))[0]
    assert p.mode.key == key
    assert luma_psnr(p.image, np.asarray(img)) > min_psnr


# --- the live receiver (the apps) ----------------------------------------------------

def live(x: np.ndarray, piece: int = 4800, **kw) -> list:
    rx = sstv.LiveReceiver(**kw)
    ev = []
    for i in range(0, len(x), piece):
        rx.feed(x[i:i + piece])
        ev += rx.take_events()
    rx.flush()
    return ev + rx.take_events()


def test_live_equals_batch(robot36):
    """Fed in 100 ms pieces: a start, the picture growing, and at the end the batch
    receiver's picture (drawn again in pieces with the final line fit)."""
    x, ref = robot36
    x = pad(noisy(x, 15), 0.7, 3.0)
    batch = sstv.receive(x)[0]
    ev = live(x)
    kinds = [k for k, _ in ev]
    assert kinds[0] == "start" and kinds[-1] == "done" and kinds.count("done") == 1
    rows = [p.rows for k, p in ev if k == "progress"]
    assert len(rows) > 10 and rows == sorted(rows)
    p = ev[-1][1]
    assert p.mode.key == "robot-36" and p.rows == batch.rows
    assert abs(p.snr_db - batch.snr_db) < 0.2
    diff = np.abs(p.image.astype(int) - batch.image.astype(int))
    assert diff.max() <= 3 and diff.mean() < 0.05


def test_live_without_vis():
    x = sstv.transmit(CARD, "robot-36", vis=False)
    ev = live(np.concatenate([np.zeros(SR, np.float32), x[5 * SR:], np.zeros(3 * SR, np.float32)]))
    done = [p for k, p in ev if k == "done"]
    assert len(done) == 1 and done[0].mode.key == "robot-36" and not done[0].vis
    assert done[0].rows > 150


def test_live_two_pictures_and_an_early_stop(robot36):
    """Two pictures back to back; the second stops after 15 s (the sender gave up):
    it ends early, with the rows that came."""
    x, _ = robot36
    y = np.concatenate([np.zeros(SR // 2, np.float32), x, np.zeros(SR, np.float32),
                        x[:15 * SR], np.zeros(5 * SR, np.float32)])
    done = [p for k, p in live(y) if k == "done"]
    assert len(done) == 2
    assert done[0].rows == 240 and 60 < done[1].rows < 120


def test_live_dropout_does_not_end_the_picture(robot36):
    """5 s without signal in the middle (live: a phone speaker, noise, echo): the picture
    goes on to its last row instead of closing early (the author, 2026-11-29)."""
    x, _ = robot36
    y = np.concatenate([np.zeros(SR // 2, np.float32), x, np.zeros(SR, np.float32)])
    y[SR // 2 + 12 * SR: SR // 2 + 17 * SR] = 0
    done = [p for k, p in live(y) if k == "done"]
    assert len(done) == 1 and done[0].rows == 240


def test_live_new_vis_ends_the_old_picture(robot36):
    """A sender that gave up after 15 s and started again at once: the new VIS ends the
    first picture (its rows up to its last pulse) and the second comes whole."""
    x, _ = robot36
    y = np.concatenate([np.zeros(SR // 2, np.float32), x[:15 * SR], x, np.zeros(SR, np.float32)])
    done = [p for k, p in live(y) if k == "done"]
    assert len(done) == 2
    assert 60 < done[0].rows < 120 and done[1].rows == 240


def test_live_ignores_phonon_and_noise():
    """Our own modems and plain noise never start an SSTV picture."""
    from phonon import pipeline
    sig = pipeline.transmit(bytes(range(256)) * 8, params=pipeline.ProtocolParams(
        modem="narrow-qpsk"))
    rng = np.random.default_rng(3)
    y = np.concatenate([sig, rng.normal(0, 0.05, 25 * SR)]).astype(np.float32)
    assert [k for k, _ in live(y)] == []


def test_mmsstv_preamble_before_the_vis(robot36):
    """MMSSTV sends 8 tones of 100 ms before the VIS (1900 1500 1900 1500 2300 1500 2300
    1500 Hz): the VIS is still found, the picture still decodes."""
    x, ref = robot36
    t = np.arange(int(0.1 * SR)) / SR
    pre, ph = [], 0.0
    for hz in (1900, 1500, 1900, 1500, 2300, 1500, 2300, 1500):
        pre.append(0.5 * np.sin(ph + 2 * np.pi * hz * t))
        ph += 2 * np.pi * hz * len(t) / SR
    y = pad(np.concatenate([np.concatenate(pre).astype(np.float32), x]))
    p = sstv.receive(y)[0]
    assert p.mode.key == "robot-36" and p.vis and p.rows == 240
    assert luma_psnr(p.image, ref) > 30
