"""M6: segment headers, automatic mode detection, late joining, lost syncs."""

import numpy as np
import pytest

from phonon import channel, header, pipeline, sync
from phonon.image_codec import Layout

FS = 48000


@pytest.fixture(autouse=True)
def short_segments(monkeypatch):
    """These tests need several segments in a short transmission. Since header v4
    segments are 30 s; the mechanics (grid, late join, lost syncs) are the same
    with 10 s, which keeps the tests fast. TX and RX both read the constant."""
    monkeypatch.setattr(pipeline, "SYNC_INTERVAL_S", 10.0)


def segment_bounds(params, payload_len):
    """(sync start, data start, data end) sample positions of every segment."""
    sync_len = (int(sync.PREAMBLE_SECONDS * FS) + 2 * int(pipeline.GAP_S * FS)
                + header.n_samples())
    pos = int(pipeline.LEAD_SILENCE_S * FS)
    n_blocks = params.n_blocks(payload_len)
    out = []
    for first in range(0, n_blocks, params.blocks_per_segment):
        n = min(params.blocks_per_segment, n_blocks - first)
        out.append((pos, pos + sync_len, pos + sync_len + n * params.block_samples))
        pos = out[-1][2]
    return out


def test_header_roundtrip_and_protection():
    from phonon.image_codec import Layout
    h = header.Header("narrow-qpsk", "rs", 32, 4, 3, 1234, 0xBEEF, Layout(2, 320, 240, 2, 3))
    coded = header.encode(h)
    assert len(coded) == header.CODED_SIZE == 40
    assert header.decode(coded) == h
    bad = bytearray(coded)
    for i in (0, 5, 9, 13, 17, 20, 24, 33):          # 8 bad bytes = RS limit
        bad[i] ^= 0x5A
    assert header.decode(bytes(bad)) == h
    bad[2] ^= 0x01                                    # 9th: must fail, not lie
    assert header.decode(bytes(bad)) is None


@pytest.mark.parametrize("modem", ["fsk4", "narrow-qpsk", "air-bpsk", "air-16qam"])
def test_receiver_detects_the_mode(modem):
    """decode needs no settings: modem, RS and depth come from the headers."""
    params = pipeline.ProtocolParams(modem=modem, fec="rs", rs_parity=48, interleave_depth=2)
    payload = np.random.default_rng(1).bytes(2500)
    r = pipeline.receive(pipeline.transmit(payload, params=params))   # no params given
    assert r.ok and r.payload == payload
    assert (r.modem, r.rs_parity, r.interleave_depth) == (modem, 48, 2)


def test_all_preambles_are_found():
    params = pipeline.ProtocolParams(modem="narrow-qpsk", repair_fraction=1.0)
    payload = np.random.default_rng(2).bytes(4000)
    tx = pipeline.transmit(payload, params=params)
    found = sync.find_all_preambles(channel.add_noise(tx, 10, FS, np.random.default_rng(3)), FS)
    bounds = segment_bounds(params, len(payload))
    expected = [s for s, _, _ in bounds]
    assert [abs(f.start - e) <= 3 for f, e in zip(found, expected)] == [True] * len(expected)
    # + the postamble right after the last block (PROTOCOL 3.5): a long robust
    # transmission ends with a fast-header end marker
    assert len(found) == len(expected) + 1 and len(expected) >= 3
    assert abs(found[-1].start - bounds[-1][2]) <= 3 and found[-1].fast_header is True


def test_late_join():
    """The receiver starts listening 40 % into the transmission (no first
    preamble at all). With 100 % repair symbols the image still arrives."""
    params = pipeline.ProtocolParams(modem="narrow-qpsk", repair_fraction=1.0)
    payload = np.random.default_rng(4).bytes(4000)
    tx = pipeline.transmit(payload, params=params)
    rx = channel.add_noise(tx[int(0.4 * len(tx)):], 12, FS, np.random.default_rng(5))
    r = pipeline.receive(rx)
    assert r.ok and r.payload == payload


def test_destroyed_sync_costs_one_segment_only():
    """Preamble + header of the 2nd segment wiped (and its data with it, as the
    receiver cannot place it): the fountain code covers the lost blocks."""
    params = pipeline.ProtocolParams(modem="narrow-qpsk", repair_fraction=0.6)
    payload = np.random.default_rng(6).bytes(4000)
    tx = pipeline.transmit(payload, params=params)
    s, d, _ = segment_bounds(params, len(payload))[1]
    tx[s:d] = 0.0
    r = pipeline.receive(channel.add_noise(tx, 12, FS, np.random.default_rng(7)))
    assert r.ok and r.payload == payload
    # every header but the wiped one, + the postamble (end marker, PROTOCOL 3.5)
    assert r.headers_ok == len(segment_bounds(params, len(payload))) - 1 + 1


@pytest.mark.parametrize("modem", ["fsk4", "narrow-qpsk"])
def test_fm_emphasis_compensation(modem):
    """TX-only option: the receiver decodes it unchanged, also through an FM radio."""
    from phonon import measure
    params = pipeline.ProtocolParams(modem=modem, fm_emphasis_comp=True)
    payload = np.random.default_rng(10).bytes(2000)
    tx = pipeline.transmit(payload, params=params)
    assert np.max(np.abs(tx)) <= pipeline.AMPLITUDE * 1.01   # same peak level as without
    r = pipeline.receive(tx)
    assert r.ok and r.payload == payload
    r = measure.run_trial(channel.MODELS["fm"], 30.0, 2000, np.random.default_rng(11), params, "peak")
    assert r.image_ok


def test_lost_header_uses_known_settings():
    """Only the HEADER of the 2nd segment is destroyed; its preamble survives.
    The receiver reuses the settings from another segment and still decodes that
    segment's blocks, so even with NO repair symbols the image is complete."""
    params = pipeline.ProtocolParams(modem="narrow-qpsk", repair_fraction=0.0)
    payload = np.random.default_rng(8).bytes(4000)
    tx = pipeline.transmit(payload, params=params)
    s, d, _ = segment_bounds(params, len(payload))[1]
    header_from = s + int(sync.PREAMBLE_SECONDS * FS) + int(pipeline.GAP_S * FS)
    tx[header_from : header_from + header.n_samples()] = 0.0
    r = pipeline.receive(channel.add_noise(tx, 12, FS, np.random.default_rng(9)))
    assert r.headers_ok == len(segment_bounds(params, len(payload))) - 1 + 1   # + postamble
    assert r.ok and r.payload == payload


# --- v3 header modulation: 4-FSK, 62.5 baud, frequency hopping -----------------

def test_header_hopping_test_vector():
    """Bit-exact on-air format: every symbol's tone, computed independently from
    the specification (header.py / modem_fsk.py docstrings), must be the
    strongest frequency in that symbol of the modulated signal."""
    h = header.Header("narrow-qpsk", "ldpc", 0, 1, 7, 0, 0xBEEF, Layout(1, 320, 240, 1, 1))
    coded = header.encode(h)
    x = header.modulate(h)
    sym = 48000 * 16 // 1000                       # 16 ms = 768 samples
    assert len(x) == len(coded) * 4 * sym           # 2 bits per symbol, 4 symbols per byte
    gray = [0, 1, 3, 2]                              # 2-bit value -> tone index
    hops = [0.0, 62.5, 125.0, 187.5]
    bits = "".join(f"{b:08b}" for b in coded)
    for k in range(len(bits) // 2):
        expected = 1000.0 + 250.0 * gray[int(bits[2 * k: 2 * k + 2], 2)] + hops[k % 4]
        seg = x[k * sym: (k + 1) * sym]
        spectrum = np.abs(np.fft.rfft(seg, 48000))   # zero-padded: 1 Hz bins
        assert abs(np.argmax(spectrum) - expected) <= 2, k


def test_header_survives_notches_that_kill_plain_fsk():
    """h = delta - 0.95 * delta(2 ms) has nulls at every multiple of 500 Hz,
    i.e. exactly on the old header tones 1000 and 1500 Hz. Plain 4-FSK loses
    those tones every time; the hopping header moves 3 of 4 symbols off them."""
    from phonon import channel, modem_fsk
    from phonon.modem import get_modem
    ir = np.zeros(97)
    ir[0], ir[96] = 1.0, -0.95
    rng = np.random.default_rng(3)
    ok = {"fsk4": 0, "header-fsk4": 0}
    # Several headers: whether plain 4-FSK survives depends on how many of a header's
    # symbols happen to sit on the nulled tones (since v8 one of these decoded by luck).
    for image_id in range(8):
        h = header.Header("air-qpsk", "ldpc", 0, 1, 7, 0, 0x1234 + image_id, Layout(1, 320, 240, 1, 1))
        coded = header.encode(h)
        for name in ok:
            m = get_modem(name)
            x = np.concatenate([np.zeros(4800), m.modulate_block(coded), np.zeros(4800)])
            y = np.convolve(x, ir)[: len(x)] + rng.normal(0, 0.01, len(x))
            d = m.demodulate_block(y, 4800, len(coded))
            ok[name] += header.decode(d.data, d.quality) == h
    assert ok["fsk4"] <= 2, ok
    assert ok["header-fsk4"] == 8, ok


def test_fast_header_for_16qam():
    """16QAM and wide modes use the 0.24 s fast header (since v4): the
    transmission is ~1.9 s shorter per segment and still decodes; a preamble
    whose blip was misread (fast <-> robust) still finds its header, since the
    receiver tries the other kind too. (narrow-*: the room modems send the air
    header since TX-7, DECISIONS C9; that kind is locked by the header_kind vector.)"""
    import dataclasses
    fast = pipeline.ProtocolParams(modem="narrow-16qam")
    assert fast.fast_header is True and not pipeline.ProtocolParams(modem="narrow-qpsk").fast_header
    payload = np.random.default_rng(10).bytes(3000)
    tx = pipeline.transmit(payload, params=fast)
    robust_len = header.n_samples(False) - header.n_samples(True)
    assert robust_len > 1.9 * FS
    rx = channel.add_noise(tx, 30, FS, np.random.default_rng(11))
    r = pipeline.receive(rx)
    assert r.ok and r.payload == payload and r.modem == "narrow-16qam"
    orig = sync.find_all_preambles
    flipped = lambda *a, **k: [dataclasses.replace(s, fast_header=not s.fast_header)  # noqa: E731
                               for s in orig(*a, **k)]
    try:
        sync.find_all_preambles = flipped
        r = pipeline.receive(rx)
    finally:
        sync.find_all_preambles = orig
    assert r.ok and r.payload == payload


def test_header_of_the_wrong_kind_is_rejected():
    """A header that decodes in the robust modulation but names a fast-header
    modem (or the reverse) is garbage, not a segment."""
    h = header.Header("room-16qam", "ldpc23", 0, 4, 3, 0, 77, Layout())
    x = np.concatenate([np.zeros(4800), sync.make_preamble(FS), np.zeros(int(pipeline.GAP_S * FS)),
                        header.modulate(h, fast=False), np.zeros(4800)])
    s = sync.find_preamble(x, FS)
    assert pipeline._read_header(x, s, FS) == (None, 0.0)


def test_header_survives_wrongly_flagged_bytes():
    """Hardware run 8: 1 wrong byte, but 16 correct bytes flagged weak -> with all
    of them as erasures RS(34,18) fails. The decoder then retries with fewer
    erasures and with none."""
    h = header.Header("room-16qam", "ldpc23", 0, 4, 3, 0, 77, Layout(1, 320, 240, 1, 1))
    coded = bytearray(header.encode(h))
    coded[20] ^= 0x10                                   # the one real error
    quality = np.ones(len(coded))
    quality[[i for i in range(len(coded)) if i != 20][:16]] = 0.2   # 16 good bytes "weak"
    assert header.decode(bytes(coded), quality) == h
    coded[:9] = bytes(b ^ 0xFF for b in coded[:9])     # 9 more errors, unflagged: too many
    assert header.decode(bytes(coded), np.ones(len(coded))) is None


def test_transmit_timeline_matches_the_signal():
    """The block timeline (for the GUI's packet map) must match the signal: every
    block's samples, demodulated alone, give back that block's codewords, and
    the packets listed are the ones the receiver finds there."""
    from phonon import packets as pk
    params = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc")
    payload = np.random.default_rng(12).bytes(3000)
    timeline = []
    tx = pipeline.transmit(payload, params=params, timeline=timeline)
    assert len(timeline) == params.n_blocks(len(payload))
    assert timeline[-1].end <= len(tx)
    for b in (timeline[0], timeline[-1]):
        d = params.m.demodulate_block(tx / pipeline.AMPLITUDE, b.start, params.block_bytes)
        got = [pk.parse_packet(m) for m, _ in pipeline._fec_decode_block(d, params)]
        assert [(p.obj, p.esi) for p in got] == list(b.packets)


def test_receive_events_for_a_live_display():
    """receive(events=...) reports preambles, the layout, every packet, failed
    codewords and each object the moment it is complete - and the result is the
    same as without it."""
    from phonon import image_codec
    from phonon.image_codec import LAYOUT_IMAGE
    from PIL import Image
    img = Image.new("RGB", (160, 120), (200, 60, 40))
    layout, objects = image_codec.encode_layers(img, "tiles", (160, 120), 50, (2, 1))
    params = pipeline.ProtocolParams(modem="narrow-qpsk", fec="ldpc")
    rx = channel.add_noise(pipeline.transmit_objects(objects, layout, params=params), 20, FS,
                           np.random.default_rng(13))
    seen = []
    r = pipeline.receive(rx, events=lambda kind, **d: seen.append((kind, d)))
    kinds = [k for k, _ in seen]
    assert kinds[0] == "preamble" and "layout" in kinds
    assert next(d["layout"] for k, d in seen if k == "layout").mode == LAYOUT_IMAGE
    done = {d["obj"]: d["data"] for k, d in seen if k == "object"}
    assert done == {0: objects[0], 1: objects[1]}
    assert kinds.count("packet") == r.codewords_total - r.codewords_failed
    assert kinds.count("codeword_failed") == r.codewords_failed
    assert r.objects == pipeline.receive(rx).objects


def test_biased_preamble_offset_is_fixed_from_the_first_block(monkeypatch):
    """In a reverberant room the preamble's frequency estimate is biased (live
    2026-11-25: +0.27 Hz each segment, the pilots of every block said -0.27).
    The first block's pilots now correct it before the other blocks: at 35 dB
    with a 1 Hz bias the first pass decodes everything (a live display shows no
    holes; before: 3 codewords waited for the second pass), and at 25 dB with
    0.6 Hz the picture decodes at all (before: nothing)."""
    import dataclasses
    # No postamble: simulate.add_noise takes the SNR against the whole signal's mean
    # power, and the postamble's tones in this short signal raise it (the same "25 dB"
    # would be 0.8 dB more noise on the data); this test sits at that margin.
    p = pipeline.ProtocolParams(modem="air-64qam", postamble=False)
    payload = np.random.default_rng(12).bytes(6000)
    tx = pipeline.transmit(payload, params=p)
    orig = sync.find_all_preambles
    orig_second = pipeline._second_pass
    for snr, bias, first_pass_clean in ((35, 1.0, True), (25, 0.6, False)):
        rx = channel.add_noise(tx, snr, FS, np.random.default_rng(13))
        monkeypatch.setattr(sync, "find_all_preambles", lambda *a, b=bias, **k: [
            dataclasses.replace(s, freq_offset_hz=s.freq_offset_hz + b) for s in orig(*a, **k)])
        failed = []
        monkeypatch.setattr(pipeline, "_second_pass", lambda samples, done, *a: (
            failed.append(sum(not ok for x in done for ok in x[4])),
            orig_second(samples, done, *a))[1])
        r = pipeline.receive(rx)
        assert r.ok and r.payload == payload, (snr, bias)
        if first_pass_clean:
            assert sum(failed) == 0


def test_first_pass_uses_the_earlier_blocks_channel(monkeypatch):
    """Short blocks (room-16qam: 7 symbols) see each carrier's pilot 1-2 times: alone,
    many fail in the first pass and wait for the second pass's segment-wide channel
    (live 2026-11-27: air-1024qam at depth 24 failed EVERY block in the first pass).
    pipeline.FIRST_PASS_PRIOR retries such a block with the earlier blocks' channel.
    Measured at 14 dB: first-pass failures 36 -> 5, both end with all 60 decoded."""
    p = pipeline.ProtocolParams(modem="room-16qam", postamble=False)
    payload = np.random.default_rng(12).bytes(8000)
    tx = pipeline.transmit(payload, params=p)
    first = {}
    for flag in (False, True):
        monkeypatch.setattr(pipeline, "FIRST_PASS_PRIOR", flag)
        rx = channel.simulate(tx, channel.ChannelModel("t", clock_ppm=20.0), FS, 14.0,
                              np.random.default_rng(13))
        fails = []

        def events(kind, **d):
            if kind == "block":
                fails.append(d["n"] - d["ok"])
        r = pipeline.receive(rx, events=events)
        assert r.ok and r.payload == payload
        first[flag] = sum(fails)
    assert first[True] < 0.3 * first[False], first


def test_headers_announce_the_whole_transmission():
    """Header v6: every segment header carries total_blocks = the blocks of the
    whole transmission (all parts of a hybrid picture too); 0 = unknown. A header
    claiming blocks beyond its own total is garbage. Header v7: the flag bits other than
    the postamble's are sent as 0 and ignored on receive."""
    from phonon import fec
    from phonon.image_codec import Layout
    params = pipeline.ProtocolParams(modem="narrow-qpsk", repair_fraction=1.0)
    payload = np.random.default_rng(9).bytes(5000)
    timeline = []
    x = pipeline.transmit_objects([payload], Layout(), params=params, timeline=timeline)
    n = len({b.block for b in timeline})
    seen = []
    for s in sync.find_all_preambles(x, FS):
        h, _ = pipeline._read_header(x, s, FS)
        seen.append(h.total_blocks)
    assert len(seen) >= 2 and set(seen) == {n}
    h = header.Header("narrow-qpsk", "ldpc12", 0, 4, 3, 10, 7, Layout(1, 320, 240, 1, 1), 12)
    assert header.decode(header.encode(h)) is None                  # 10 + 3 > 12
    ok = header.Header("narrow-qpsk", "ldpc12", 0, 4, 3, 9, 7, Layout(1, 320, 240, 1, 1), 12)
    assert header.decode(header.encode(ok)) == ok
    # flag bits a later transmitter may set (all but bit 0): ignored (v7)
    fields = header._FIELDS.pack(header.VERSION, 2, 3, 0, 4, 3, 9, 7, 1, 320, 240, 0x11, 0, 0, 12, 0xFE, 0)
    coded = fec.encode_short(fields + header._CRC.pack(header._crc16(fields)), header.HEADER_PARITY)
    assert header.decode(coded) == ok
    # v7: postamble flag and round travel
    import dataclasses
    post = dataclasses.replace(ok, postamble=True, round=3)
    assert header.decode(header.encode(post)) == post


def test_robust_header_retried_at_earlier_timing(monkeypatch):
    """E14: in a reverberant room the preamble's timing lands late and the robust
    header reads only a few ms earlier. The receiver retries at those shifts and
    returns the shift as part of the timing (the data is read with it). The retry is
    for any robust header: narrow-bpsk, since the room modems send the air header
    (TX-7, DECISIONS C9) and a robust one naming them is rejected as the wrong kind."""
    h = header.Header(modem="narrow-bpsk", rs_parity=0, depth=4, fec="ldpc12", first_block=0,
                      n_blocks=3, image_id=0x1234, total_blocks=3)
    sig = header.modulate(h)
    true_at = 5000
    x = np.zeros(true_at + len(sig) + 5000)
    x[true_at:true_at + len(sig)] = sig
    pre = int(round(sync.PREAMBLE_SECONDS * 48000)) + int(pipeline.GAP_S * 48000)
    late = int(0.009 * 48000)                       # the preamble found 9 ms late
    s = sync.SyncResult(start=true_at - pre + late, score=1.0, freq_offset_hz=0.0,
                        fast_header=False)
    real = header.demodulate

    def picky(samples, start, df, fast=False, newer=None):   # only within 1 ms of the truth
        return real(samples, start, df, fast, newer) if abs(start - true_at) <= 48 else (None, 0.0)

    monkeypatch.setattr(header, "demodulate", picky)
    got, timing = pipeline._read_header(x, s, 48000)
    assert got == h
    assert abs(timing - (-late)) <= 48 + 1           # the shift used (-8 ms) ~ the true -9 ms
    monkeypatch.setattr(pipeline, "HEADER_RETRY_SHIFTS_MS", ())
    assert pipeline._read_header(x, s, 48000)[0] is None
