"""phonon/recordings.py (live recordings through the apps' stream receiver) and
measure.transmit_payload (one payload by the core's transmitter): the lab's helpers."""
import numpy as np

from phonon import channel, measure, recordings

FS = 48000


def test_every_transmission_of_a_recording_on_its_own():
    """Two transmissions with a gap, noise and a clock error: two results, in order,
    each with its blocks and SNR; the payloads come out byte-exact."""
    rng = np.random.default_rng(7)
    a, b = rng.bytes(1500), rng.bytes(3000)
    x = np.concatenate([np.zeros(FS), measure.transmit_payload(a, "air-qpsk"), np.zeros(2 * FS),
                        measure.transmit_payload(b, "air-16qam"), np.zeros(FS)])
    x = channel.clock_offset(x, 30.0)
    x = x + rng.normal(0, 0.002, len(x))
    t = recordings.transmissions(x)
    assert [r["modem"] for r in t] == ["air-qpsk", "air-16qam"]
    assert all(r["ok"] and r["lost"] == 0 and r["blocks"] for r in t), t
    assert t[0]["result"]["objects"][0] == a and t[1]["result"]["objects"][0] == b
    assert t[0]["at_s"] < t[1]["at_s"]
    assert t[1]["snr_med"] > 18   # air-16qam's PAPR clipping noise (7 dB target, TX-10): ~19.3


def test_lead_in_and_fm_comp_change_the_sound():
    p = bytes(range(200))
    plain = measure.transmit_payload(p, "narrow-qpsk")
    lead = measure.transmit_payload(p, "narrow-qpsk", lead_in_s=0.3)
    comp = measure.transmit_payload(p, "narrow-qpsk", fm_emphasis_comp=True)
    assert len(lead) > len(plain) and not np.array_equal(comp, plain)
