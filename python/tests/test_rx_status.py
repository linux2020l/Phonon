"""Receiver status display (phonon/rx_status.py): the SNR estimate per block, the
thresholds it is compared with, and the lamps over a real streamed transmission."""
import numpy as np

from phonon import channel, pipeline, rx_status, stream
from phonon.modem import get_modem


def test_need_db_by_modulation_and_rate():
    assert rx_status.need_db("air-16qam", "ldpc23") == 11.0
    assert rx_status.need_db("narrow-qpsk", "ldpc12") == 1.7
    assert abs(rx_status.need_db("narrow-qpsk", "ldpc23") - 4.2) < 1e-9   # 2/3 needs more
    assert rx_status.need_db("narrow-qpsk@1000-2000", "ldpc12") == 1.7    # custom band
    assert rx_status.need_db("fsk4", "ldpc") is None                       # no pilots
    assert rx_status.need_db("air-scan-analog", "") is None


def test_block_snr_matches_the_channel():
    """DemodResult.snr_db on AWGN: SNR (3 kHz) 20 dB over air's ~20 kHz of carriers is
    ~10 dB per carrier (calibrated 2026-11-27); 6 dB more noise, ~6 dB less."""
    m = get_modem("air-qpsk")
    rng = np.random.default_rng(3)
    data = rng.integers(0, 256, 6000, dtype=np.uint8).tobytes()
    x = m.modulate_block(data)
    got = []
    for snr in (20.0, 14.0):
        n0 = np.mean(x ** 2) / 10 ** (snr / 10) * (24000 / 3000)
        y = np.concatenate([np.zeros(4000), x, np.zeros(4000)])
        y = y + rng.normal(0, np.sqrt(n0), len(y))
        got.append(m.demodulate_block(y, 4000, len(data)).snr_db)
    assert 8.5 < got[0] < 11.5
    assert 4.5 < got[0] - got[1] < 7.5


def test_lamps_follow_a_transmission():
    s = rx_status.RxStatus()
    assert s.lamps(-80.0, False)["input"] == "off"
    assert s.lamps(-20.0, True)["input"] == "ok" and s.lamps(-20.0, True)["pilot"] == "ok"
    assert s.lamps(-0.5, False)["input"] == "bad"                      # clipping
    s.event("preamble", sync=None, header=None)
    assert (s.preamble, s.header) == ("ok", "bad")                      # header not read
    s.event("preamble", sync=None, header=object())
    assert s.header == "ok"
    s.event("block", block=0, ok=20, n=24, snr_db=12.0, modem="air-16qam", fec="ldpc23")
    assert s.data == "warn" and s.picture == "warn"
    assert "margin +1.0" in s.text()
    s.event("block", block=1, ok=24, n=24, snr_db=13.0, modem="air-16qam", fec="ldpc23")
    assert s.data == "ok"

    class R:
        ok = True
    s.event("done", result=R())
    assert s.picture == "ok"
    s.event("preamble", sync=None, header=object())                    # the next one
    assert (s.data, s.picture, s.snr_db) == ("off", "off", None)



def test_another_picture_resets_the_lamps():
    """A new picture starting before the last one ended (no done: cut off) starts the row
    again (the author, 2026-11-29: the lamps stayed at the old picture's state); the same
    picture's next header keeps them."""
    class H:
        def __init__(self, image_id):
            self.image_id, self.postamble, self.layout = image_id, False, None
    s = rx_status.RxStatus()
    s.event("preamble", sync=None, header=H(7))
    s.event("block", block=0, ok=24, n=24, snr_db=13.0, modem="air-16qam", fec="ldpc23")
    s.event("preamble", sync=None, header=H(7))                        # the same picture
    assert (s.data, s.picture) == ("ok", "warn")
    s.event("preamble", sync=None, header=H(8))                        # another one
    assert (s.data, s.picture, s.snr_db) == ("off", "off", None) and s.header == "ok"

def test_stream_shows_status():
    """A streamed air-16qam transmission (with its Doppler pilot): block events carry
    an SNR above what 16QAM needs, the pilot is followed, every lamp ends green."""
    payload = np.random.default_rng(5).bytes(3000)
    tx = pipeline.transmit(payload, params=pipeline.ProtocolParams(modem="air-16qam"))
    rx = channel.simulate(tx, channel.ChannelModel("t", clock_ppm=20.0), 48000, 35.0,
                          np.random.default_rng(6))
    status = rx_status.RxStatus()
    blocks = []

    def events(kind, **d):
        status.event(kind, **d)
        if kind == "block":
            blocks.append(d)

    r = stream.StreamReceiver(events=events, ultra=False)
    locked = False
    for i in range(0, len(rx), 4800):
        r.feed(rx[i:i + 4800])
        locked = locked or r.pilot_locked
    r.flush()
    assert locked
    assert blocks and all(b["snr_db"] is not None for b in blocks)
    need = rx_status.need_db("air-16qam", "ldpc23")
    assert min(b["snr_db"] for b in blocks) > need + 3
    lamps = status.lamps(-20.0, True)
    assert [lamps[k] for k in ("preamble", "header", "data", "picture")] == ["ok"] * 4
