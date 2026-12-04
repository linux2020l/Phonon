"""The Rust core (core/, docs/ARCHITECTURE.md) against the Python reference, on random inputs:
every function the core has so far must give exactly what phonon gives. Skipped when
the core's Python module is not built (from core/: maturin develop --release -m
phonon-py/Cargo.toml, into this venv)."""
import binascii
import json
import zlib
from pathlib import Path

import numpy as np
import pytest

from phonon import fec, fountain, packets

core = pytest.importorskip("phonon_core")
RNG = np.random.default_rng(2026)


def _bytes(n):
    return RNG.integers(0, 256, n, dtype=np.uint8).tobytes()


def test_fmix32():
    for h in [0, 1, 0xFFFFFFFF, *RNG.integers(0, 2**32, 2000, dtype=np.uint64).tolist()]:
        assert core.fmix32(h) == fountain.fmix32(h)


def test_crcs():
    for n in (0, 1, 7, 255, 1000):
        d = _bytes(n)
        assert core.crc32(d) == zlib.crc32(d)
        assert core.crc32(d, 12345) == zlib.crc32(d, 12345)
        assert core.crc16_ccitt(d, 0xFFFF) == binascii.crc_hqx(d, 0xFFFF)
        assert core.crc16_ccitt(d, 0) == binascii.crc_hqx(d, 0)


@pytest.mark.parametrize("depth", [1, 4, 24, 48])
def test_interleave(depth):
    cws = [_bytes(255) for _ in range(depth)]
    block = fec.interleave(cws)
    assert core.interleave(cws) == block
    assert core.deinterleave(block, depth) == fec.deinterleave(block, depth)


def test_packets():
    for _ in range(200):
        codec, iid, obj = int(RNG.integers(1, 3)), int(RNG.integers(0, 2**16)), int(RNG.integers(0, 256))
        obj_len, esi = int(RNG.integers(0, 2**24)), int(RNG.integers(0, 2**16))
        data = _bytes(int(RNG.integers(0, 300)))
        raw = packets.build_packet(codec, iid, obj, obj_len, esi, data)
        assert core.build_packet(codec, iid, obj, obj_len, esi, data) == raw
        p = packets.parse_packet(raw)
        assert core.parse_packet(raw) == (p.codec, p.image_id, p.obj, p.obj_len, p.esi, p.data)
        bad = bytearray(raw)
        bad[int(RNG.integers(0, len(raw)))] ^= 1 << int(RNG.integers(0, 8))
        assert core.parse_packet(bytes(bad)) is None is packets.parse_packet(bytes(bad))
    with pytest.raises(ValueError):
        core.build_packet(1, 0, 0, 0, 70000, b"")
    assert core.parse_packet(b"\x04\x01") is None          # too short: invalid, no crash


@pytest.mark.parametrize("k", [1, 2, 31, 32, 33, 63, 64, 65, 100, 300])
def test_fountain_coefficients(k):
    for esi in [0, k - 1, k, k + 1, *RNG.integers(0, 2**16, 50).tolist()]:
        iid = int(RNG.integers(0, 2**16))
        assert core.fountain_coefficients(iid, esi, k) == fountain.coefficients(iid, esi, k).tolist()


def test_fountain_encode_symbol():
    for _ in range(50):
        payload = _bytes(int(RNG.integers(1, 5000)))
        size, iid = int(RNG.integers(20, 240)), int(RNG.integers(0, 2**16))
        esi = int(RNG.integers(0, 400))
        ref = fountain.encode_symbol(fountain.split_source(payload, size), iid, esi)
        assert core.fountain_encode_symbol(payload, size, iid, esi) == ref


@pytest.mark.parametrize("received", [0.5, 0.9, 1.0, 1.1])
def test_fountain_decoder(received):
    """Random losses: the same symbols recovered (also a partial result) as Python."""
    for trial in range(5):
        payload, size, iid = _bytes(int(RNG.integers(500, 20000))), 113, int(RNG.integers(0, 2**16))
        src = fountain.split_source(payload, size)
        k = len(src)
        esis = RNG.choice(int(1.5 * k) + 10, int(received * k) + 1, replace=False)
        ref, ours = fountain.Decoder(k, size, iid), core.FountainDecoder(k, size, iid)
        for e in esis.tolist():
            sym = fountain.encode_symbol(src, iid, e)
            ref.add(e, sym)
            ours.add(e, sym)
        r_src, r_known = ref.solve()
        o_src, o_known = ours.solve()
        assert o_known == r_known.tolist()
        assert o_src == [row.tobytes() for row in r_src]


def test_fountain_decoder_limits():
    with pytest.raises(ValueError):
        core.FountainDecoder(packets.MAX_K + 1, 113, 0)


# --- stage 2: FEC -------------------------------------------------------------------

from phonon import ldpc  # noqa: E402


@pytest.mark.parametrize("name", sorted(ldpc.CODES))
def test_ldpc_matrix_and_encoder(name):
    k = ldpc.CODES[name]
    chk, var = ldpc.parity_check_edges(k)
    c_chk, c_var = core.ldpc_edges(k)
    assert c_chk == chk.tolist() and c_var == var.tolist()
    for _ in range(20):
        msg = _bytes(k // 8)
        assert core.ldpc_encode(msg, k) == ldpc.encode(msg, k)


@pytest.mark.parametrize("name", sorted(ldpc.CODES))
def test_ldpc_decoder_not_worse_than_reference(name):
    """BPSK + noise from clean to hopeless: the core (layered, DECISIONS D1) decodes
    only the sent messages and at least as many codewords as the numpy decoder."""
    k = ldpc.CODES[name]
    msgs = [_bytes(k // 8) for _ in range(48)]
    bits = np.array([np.unpackbits(np.frombuffer(ldpc.encode(m, k), np.uint8)) for m in msgs])
    for sigma in (0.3, 0.6, 0.8, 0.9, 1.0, 1.5):
        y = (1 - 2.0 * bits) + sigma * RNG.standard_normal(bits.shape)
        llr = 2 * y / sigma**2
        ref = ldpc.decode_python(llr, k)
        ours = core.ldpc_decode(llr.ravel().tolist(), k)
        assert all(m is None or m == sent for (m, _), sent in zip(ours, msgs)), sigma
        assert sum(m is not None for m, _ in ours) >= sum(m is not None for m, _ in ref), sigma


def test_rs_encode():
    for nsym in (0, 2, 16, 32, 64):
        for n in (1, 24, 255 - nsym):
            msg = _bytes(n)
            ref = fec.encode(msg, nsym) if n == 255 - nsym else fec.encode_short(msg, nsym)
            assert core.rs_encode(msg, nsym) == ref


@pytest.mark.parametrize("nsym,n", [(32, 255), (16, 40), (64, 255)])
def test_rs_decode_equals_reference(nsym, n):
    """Random errors and erasures, within and beyond the capacity: the same message,
    count or failure as fec.decode (reedsolo)."""
    cw = fec.encode_short(_bytes(n - nsym), nsym)
    for _ in range(300):
        bad = bytearray(cw)
        n_err = int(RNG.integers(0, nsym))
        for p in RNG.choice(n, n_err, replace=False):
            bad[p] ^= int(RNG.integers(1, 256))
        er = None
        if RNG.random() < 0.5:
            er = sorted(RNG.choice(n, int(RNG.integers(1, nsym + 4)), replace=False).tolist())
        ref = fec.decode(bytes(bad), nsym, er)
        assert core.rs_decode(bytes(bad), nsym, er) == ref


# --- stage 3: OFDM transmitter --------------------------------------------------------

from phonon import modem as modem_lib  # noqa: E402


def _ofdm_names():
    names = [m for m in modem_lib.MODEMS if not m.endswith("-analog") and m != "fsk4"]
    return names + ["narrow-qpsk@1000-2000", "room-16qam@800-7500", "air-16qam@1000-12000"]


@pytest.mark.parametrize("name", _ofdm_names())
def test_ofdm_transmitter(name):
    """Every OFDM modem with its default PAPR reduction (and custom bands): the same
    samples as the reference within float tolerance (FFT rounding)."""
    m = modem_lib.get_modem(name)
    for n in (1, 255, 24 * 255):
        data = _bytes(n)
        ref = m.modulate_block(data)
        ours = np.array(core.ofdm_modulate_block(name, data))
        assert core.ofdm_samples_for_bytes(name, n) == m.samples_for_bytes(n) == len(ref)
        assert np.max(np.abs(ours - ref)) < 1e-9, name


# --- 4-FSK ------------------------------------------------------------------------------

@pytest.mark.parametrize("header_kind", [False, True])
def test_fsk_receiver(header_kind):
    """fsk4 and the robust header's hopping 4-FSK: noisy, delayed, frequency-shifted
    signals give the same bytes, quality and soft bits (within float tolerance) and the
    same timing as FskModem.demodulate_block."""
    from phonon import channel, modem_fsk
    p = modem_fsk.HEADER_PARAMS if header_kind else modem_fsk.FskParams()
    m = modem_fsk.FskModem(p)
    for snr, df in ((30, 0.0), (8, 3.0), (2, -2.0)):
        data = _bytes(150)
        tx = np.concatenate([np.zeros(61), m.modulate_block(data), np.zeros(800)])
        assert np.max(np.abs(np.array(core.fsk_modulate(data, header_kind)) - m.modulate_block(data))) < 1e-9
        x = channel.add_noise(tx, snr, 48000, RNG)
        ref = m.demodulate_block(x, 40, len(data), df)
        d, q, t, llr = core.fsk_demodulate_block(x.tolist(), 40, len(data), header_kind, df)
        assert d == ref.data and t == ref.timing_offset
        assert np.allclose(q, ref.quality, rtol=1e-9) and np.allclose(llr, ref.llr, rtol=1e-9, atol=1e-6)


def test_core_tables_are_up_to_date():
    """core/phonon-core/src/tables.rs = what core/make_filter_tables.py makes from the
    reference now (a changed filter in Python must be regenerated for the core)."""
    import importlib.util
    from pathlib import Path
    path = Path(__file__).resolve().parents[2] / "core" / "make_filter_tables.py"
    spec = importlib.util.spec_from_file_location("make_filter_tables", path)
    mt = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mt)
    assert mt.OUT.read_text(encoding="utf-8") == mt.render()


@pytest.mark.parametrize("modem", ["narrow-qpsk", "air-16qam", "room-bpsk"])
def test_preamble_search(modem):
    """sync.find_all_preambles in Rust: the same starts, header kinds and offsets."""
    from phonon import channel, pipeline, sync
    tx = pipeline.transmit(_bytes(3000), params=pipeline.ProtocolParams(modem=modem))
    for snr in (30, 5, 0):
        x = channel.add_noise(np.concatenate([np.zeros(9000), tx, np.zeros(9000)]), snr, 48000, RNG)
        ref = sync.find_all_preambles_python(x, 48000)
        ours = core.find_all_preambles(x.tolist(), sync.DETECT_THRESHOLD)
        assert [(r.start, r.fast_header) for r in ref] == [(s[0], s[3]) for s in ours]
        assert np.allclose([r.freq_offset_hz for r in ref], [s[2] for s in ours], atol=1e-9)
        assert np.allclose([r.score for r in ref], [s[1] for s in ours], atol=1e-9)


@pytest.mark.parametrize("kind", ["robust", "fast", "air"])
def test_header_receiver(kind):
    """header.demodulate in Rust: from clean to beyond the limit, the same header (or
    none) as the reference."""
    from phonon import channel, header
    from phonon.image_codec import Layout
    fast = {"robust": False, "fast": True, "air": header.AIR}[kind]
    h = header.Header("narrow-qpsk@1000-2000" if kind != "air" else "air-256qam", "ldpc23", 0, 24,
                      5, 10, 0xABCD, Layout(1, 1920, 1080, 1, 1), 20)
    found = 0
    for snr in (30, 10, 4, 0, -4, -8):
        x = channel.add_noise(np.concatenate([np.zeros(700), header.modulate(h, fast), np.zeros(4000)]),
                              snr, 48000, RNG)
        ref, t = header.demodulate(x, 700, 0.0, fast)
        ours, t2 = core.header_demodulate(x.tolist(), 700, 0.0, kind)
        assert (ours is None) == (ref is None), snr
        if ref is not None:
            found += 1
            assert ours == header.encode(ref) and abs(t - t2) < 1e-6
    assert found >= 2


def test_dewarper():
    """doppler.Dewarper in Rust, whole and in 100 ms pieces, with a 35 ppm clock: the
    same output as the reference fed the same way (the delay track's float rounding:
    < 1e-9). Whole and pieces differ at the start in the reference too: until the pilot
    is confirmed, the audio passes through unchanged."""
    from phonon import channel, doppler, pipeline
    tx = pipeline.transmit(_bytes(8000), params=pipeline.ProtocolParams(modem="air-16qam"))
    x = channel.add_noise(channel.clock_offset(np.concatenate([np.zeros(20000), tx, np.zeros(20000)]), 35),
                          25, 48000, RNG)
    ref = doppler.dewarp_python(x)
    whole, _ = core.dewarp(x.tolist(), doppler.AIR_PILOT_HZ, 0)
    pieces, active = core.dewarp(x.tolist(), doppler.AIR_PILOT_HZ, 4800)
    d = doppler.Dewarper()
    ref_pieces = np.concatenate([d.process(x[i:i + 4800]) for i in range(0, len(x), 4800)]
                                + [d.flush()])[: len(x)]
    assert active and np.max(np.abs(np.array(whole) - ref)) < 1e-9
    assert np.max(np.abs(np.array(pieces) - ref_pieces)) < 1e-9


def _random_names(n):
    """Names that stress safe_name: paths, reserved devices, dots, controls, format
    characters, Cyrillic, combining marks (NFC), unassigned code points, long ones."""
    rng = np.random.default_rng(99)
    parts = ["a", "Фото", "e\u0301", ".", "..", " ", "/", "\\", "CON", "lpt1", "<", "|", "\x07",
             "\u200b", "\ue000", "\U000e0001", "\u0378", "x" * 50, "txt", "Ω", "😀", ":"]
    fixed = ["", "..", "CON", "con.txt", "a" * 200 + ".jpeg", "b" * 130, "c" * 115 + ".verylongext",
             "Фото" * 40 + ".png", "dir/sub\name.txt", " .hidden. "]
    return fixed + ["".join(rng.choice(parts, rng.integers(1, 9))) for _ in range(n)]


def test_safe_name_and_wrap():
    """filedata.safe_name / wrap / unwrap / split in Rust == Python, byte for byte."""
    from phonon import filedata
    for name in _random_names(400):
        assert core.safe_name(name) == filedata.safe_name(name), repr(name)
    rng = np.random.default_rng(5)
    for i, name in enumerate(_random_names(60)):
        data = (bytes(rng.integers(0, 256, int(rng.integers(0, 3000)), dtype=np.uint8)) if i % 2
                else ("hello " * int(rng.integers(0, 500))).encode())
        flags = dict(text=bool(i & 1), voice=bool(i & 2), image=bool(i & 4))
        w = filedata.wrap(data, name, **flags)
        assert core.file_wrap(data, name, **flags) == w, repr(name)
        f = filedata.unwrap(w)
        assert core.file_unwrap(w) == _file_tuple(f)
        for sym in (113, 600):
            assert core.file_split(w, sym) == filedata.split(w, sym)
    assert core.file_split(b"x" * (256 * 2048 * 2), 2) is None


@pytest.mark.parametrize("fec_name", ["rs", "ldpc", "ldpc23", "ldpc12"])
def test_receive_chain(fec_name):
    """pipeline._fec_decode_block + _add_codeword (+ _RxState, _ObjectState) in Rust:
    the same messages, corrected counts, events (packet / object / partial), counters,
    object data and prefixes as the reference, from noisy soft bits of a real
    transmission's blocks (some codewords fail, so objects stay incomplete too)."""
    from phonon import pipeline
    from phonon.modem import DemodResult
    p = pipeline.ProtocolParams(modem="air-16qam", fec=fec_name, repair_fraction=0.05)
    rng = np.random.default_rng(len(fec_name))
    objs = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in (900, 5000)]
    image_id = packets.make_image_id(*objs)
    blocks = pipeline.build_blocks_objects(objs, [0.05, 0.05], packets.CODEC_WEBP, p, image_id)
    ref_st, ref_ev = pipeline._RxState(), []
    ref_st.emit = lambda kind, **d: ref_ev.append((kind, *d.values()))
    ours = core.RxState(True)
    for b, blk in enumerate(blocks):
        bits = np.unpackbits(np.frombuffer(blk, np.uint8)).astype(float)
        sigma = [0.3, 0.9, 1.3][b % 3]                     # clean, marginal, mostly failing
        y = (1 - 2 * bits) + sigma * rng.standard_normal(len(bits))
        llr = 2 * y / sigma ** 2
        data = np.packbits(y < 0).tobytes()
        quality = rng.uniform(0, 1, len(blk))
        d = DemodResult(data, quality, 0.0, llr)
        ref = pipeline._fec_decode_block(d, p)
        got = core.fec_decode_block(data, quality.tolist(), llr.tolist(), p.fec, p.rs_parity,
                                    p.interleave_depth)
        assert got == ref
        for msg, fixed in ref:
            a = pipeline._add_codeword(msg, max(fixed, 0), p, image_id, ref_st, block=b)
            assert ours.add_codeword(msg, max(fixed, 0), p.fec, p.rs_parity, p.interleave_depth,
                                     image_id, b) == a
        assert ours.take_events() == ref_ev
        ref_ev.clear()
    corrected, summary = ours.summary()
    assert corrected == ref_st.corrected
    assert sorted(summary) == sorted(ref_st.objects)
    for o, (k, n, data, prefix) in summary.items():
        r = ref_st.objects[o]
        r.try_solve()
        assert (k, n) == (r.decoder.k, len(r.decoder.symbols))
        assert data == r.data()
        if data is None:
            assert prefix == r.prefix()


def _segment_checker(monkeypatch, seen):
    """Wrap pipeline._decode_segment: every segment the real receiver decodes is also
    decoded by the reference and by the core on a fresh state, and compared (events in
    order with the block SNR to 1e-9, counters, raw blocks); then the real call goes on."""
    from phonon import pipeline
    orig = pipeline._decode_segment

    def both(samples, start, n_blocks, first_block, df, p, image_id, st, clock_ratio=None,
             clock_guess=None):
        ref_st, ev = pipeline._RxState(), []
        ref_st.emit = lambda kind, **d: ev.append((kind, *d.values()))
        orig(samples, start, n_blocks, first_block, df, p, image_id, ref_st, clock_ratio, clock_guess)
        got = core.decode_segment(np.asarray(samples, float).tolist(), int(start), n_blocks, first_block,
                                  float(df), p.modem, p.fec, p.rs_parity, p.interleave_depth, image_id,
                                  clock_ratio, clock_guess)
        events, total, failed, corrected, drift, raw = got
        assert len(events) == len(ev)
        for a, b in zip(events, ev):
            if a[0] == "block":
                assert a[:4] == b[:4] and a[5:] == b[5:] and (a[4] is None) == (b[4] is None)
                assert a[4] is None or abs(a[4] - b[4]) < 1e-6      # dB; float rounding over long streams
            else:
                assert a == b, (a[:2], b[:2])
        assert (total, failed, corrected, drift) == (ref_st.total, ref_st.failed, ref_st.corrected,
                                                      ref_st.max_drift)
        assert raw == ref_st.raw_blocks
        seen.append((p.modem, n_blocks, failed, sum(e[0] == "codeword_failed" for e in ev)))
        return orig(samples, start, n_blocks, first_block, df, p, image_id, st, clock_ratio, clock_guess)

    monkeypatch.setattr(pipeline, "_decode_segment", both)


def _room(x, rng, echo_ms=60.0, level=0.25):
    """A crude room: the direct path plus a decaying random tail (echo beyond the
    prefix, so the second pass and the echo canceller have work)."""
    n = int(echo_ms * 48)
    tail = rng.standard_normal(n) * np.exp(-np.arange(n) / (n / 4)) * level / np.sqrt(n / 8)
    h = np.concatenate([[1.0], tail])
    from scipy.signal import fftconvolve
    return fftconvolve(x, h)[: len(x)]


# SNRs where some codewords fail and the picture still arrives (calibrated 2026-11-28:
# air-16qam 1 of 48 lost, air-64qam with the room 14 of 64, air-256qam 3 of 48)
@pytest.mark.parametrize("modem,snr,echo", [("air-16qam", 20, False), ("air-64qam", 26, True),
                                            ("air-256qam", 34, True), ("fsk4", 6, False),
                                            ("narrow-qpsk", 4, False), ("ultra-qpsk", 12, False)])
def test_segment_decoder(monkeypatch, modem, snr, echo):
    """_SegmentDecoder + _second_pass (+ echo.cancel) in Rust == the reference on every
    segment pipeline.receive decodes: clock error, noise, and for dense QAM a room tail
    beyond the prefix (first-pass failures, second pass and echo canceller at work)."""
    from phonon import channel, pipeline
    rng = np.random.default_rng(abs(hash(modem)) % 1000 + snr)
    p = pipeline.ProtocolParams(modem=modem)
    data = bytes(rng.integers(0, 256, 6000 if "qam" in modem else 1500, dtype=np.uint8))
    tx = pipeline.transmit(data, params=p)
    x = np.concatenate([np.zeros(24000), tx, np.zeros(24000)])
    if echo:
        x = _room(x, rng)
    x = channel.add_noise(channel.clock_offset(x, 30), snr, 48000, rng)
    seen = []
    _segment_checker(monkeypatch, seen)
    pipeline.receive(x)
    assert seen, "no segment decoded"


def _py_event(kind, d):
    """A pipeline event as the core's tuple (see phonon-py events_py)."""
    from phonon import header
    if kind == "preamble":
        s, h = d["sync"], d["header"]
        return ("preamble", s.start, s.score, s.freq_offset_hz,
                header.encode(h) if h is not None else None, d["newer"], s.fast_header)
    if kind == "layout":
        l = d["layout"]
        return ("layout", (l.mode, l.width, l.height, l.cols, l.rows))
    if kind == "memory":
        return ("memory", d["image_id"], d["packets"], [tuple(x) for x in d["known"]],
                sorted(d["k"].items()))
    if kind == "block":
        return ("block", d["block"], d["ok"], d["n"], d["snr_db"], d["modem"], d["fec"])
    return (kind, *d.values())


def _png_close(a, b, tol=3):
    """Two PNG pictures (the core's and PIL's encoder: other bytes) with pixels within tol."""
    import io
    from PIL import Image
    pa = np.asarray(Image.open(io.BytesIO(a)).convert("RGB"), dtype=float)
    pb = np.asarray(Image.open(io.BytesIO(b)).convert("RGB"), dtype=float)
    return pa.shape == pb.shape and np.max(np.abs(pa - pb)) <= tol


def _same_events(ours, ref, analog=False):
    assert [e[0] for e in ours] == [e[0] for e in ref]
    for a, b in zip(ours, ref):
        if a[0] == "analog_progress" or (analog and a[0] == "object"):
            assert a[1] == b[1] and _png_close(a[2], b[2])
        elif a[0] == "block":
            assert a[:4] == b[:4] and a[5:] == b[5:] and (a[4] is None) == (b[4] is None)
            assert a[4] is None or abs(a[4] - b[4]) < 1e-6      # dB; float rounding over long streams
        elif a[0] == "preamble":
            assert (a[1], a[4], a[5], a[6]) == (b[1], b[4], b[5], b[6])
            assert abs(a[2] - b[2]) < 1e-9 and abs(a[3] - b[3]) < 1e-9
        else:
            assert a == b, (a[:2], b[:2])


def _compare_receive(x, memory=None, core_memory=None):
    """pipeline.receive vs core.receive on the same audio: the same result (every field)
    or the same error, and the same events in the same order. Returns the reference's
    result (None for an error)."""
    from phonon import pipeline
    ev = []
    try:
        ref, err = pipeline.receive(x, events=lambda kind_, **d: ev.append(_py_event(kind_, d)),
                                    memory=memory), None
    except pipeline.ReceiveError as e:
        ref, err = None, str(e)
    got, got_err, events = core.receive(np.asarray(x, float).tolist(), memory=core_memory)
    _same_events(events, ev, analog=ref is not None and ref.fec == "analog")
    assert got_err == err
    if ref is None:
        assert got is None
        return None
    _same_result(got, ref)
    return ref


def _same_result(got, ref):
    """A core result dict == a pipeline.ReceiveResult, field by field (an analog
    picture: its PNG by pixels, its SNR to 1e-6)."""
    if ref.fec == "analog":
        assert _png_close(got["objects"][0], ref.objects[0])
        assert abs(got["analog_snr_db"] - ref.analog_snr_db) < 1e-6
        got = dict(got, objects=ref.objects, payload_len=ref.payload_len)
    else:
        assert got["analog_snr_db"] is None
    l = ref.layout
    want = dict(objects=ref.objects, layout=(l.mode, l.width, l.height, l.cols, l.rows),
                codec=ref.codec, image_id=ref.image_id, payload_len=ref.payload_len, modem=ref.modem,
                fec=ref.fec, rs_parity=ref.rs_parity, interleave_depth=ref.interleave_depth, k=ref.k,
                symbols_received=ref.symbols_received, source_missing=ref.source_missing,
                codewords_total=ref.codewords_total, codewords_failed=ref.codewords_failed,
                bytes_corrected=ref.bytes_corrected, syncs_found=ref.syncs_found,
                # (no raw_blocks: the core keeps none, stability plan 5.5; decode_segment does)
                headers_ok=ref.headers_ok, timing_drift=ref.timing_drift, raw_blocks={},
                earlier_packets=ref.earlier_packets, partial=ref.partial)
    for k, v in want.items():
        assert got[k] == v, k
    for k in ("preamble_start_s", "preamble_score", "freq_offset_hz"):
        assert abs(got[k] - getattr(ref, k)) < 1e-9, k


def _noisy(tx, snr, rng, ppm=30.0, lead=24000):
    from phonon import channel
    x = np.concatenate([np.zeros(lead), tx, np.zeros(24000)])
    return channel.add_noise(channel.clock_offset(x, ppm), snr, 48000, rng)


def test_receive_simple_and_rs():
    """One picture, then the same with Reed-Solomon (erasures), with noise and a clock error."""
    from phonon import pipeline
    rng = np.random.default_rng(1)
    data = bytes(rng.integers(0, 256, 5000, dtype=np.uint8))
    for p, snr in ((pipeline.ProtocolParams(modem="air-16qam"), 20),
                   (pipeline.ProtocolParams(modem="narrow-qpsk", fec="rs"), 9)):
        assert _compare_receive(_noisy(pipeline.transmit(data, params=p), snr, rng)) is not None


def test_receive_long_with_a_lost_preamble():
    """A transmission of several 30 s segments whose second preamble is destroyed and
    whose start was not heard: inferred segments, late joining, the clock from the
    preambles' line."""
    from phonon import pipeline
    rng = np.random.default_rng(2)
    p = pipeline.ProtocolParams(modem="narrow-qpsk")
    data = bytes(rng.integers(0, 256, 30000, dtype=np.uint8))
    tx = pipeline.transmit(data, params=p)
    from phonon import sync
    starts = [s.start for s in sync.find_all_preambles_python(tx, 48000)]
    assert len(starts) >= 4
    tx[starts[2] - 2000: starts[2] + 30000] = 0        # the third preamble and header gone
    x = _noisy(tx[starts[0] + 20000:], 12, rng)        # the first preamble missed too
    r = _compare_receive(x)
    assert r is not None and r.syncs_found == len(starts) - 2


def test_receive_hybrid_and_file():
    """A hybrid picture (robust preview part + tiles part: two parts) and a file in
    several objects with fsk4 (robust headers)."""
    from phonon import pipeline
    from phonon.image_codec import LAYOUT_FILE, LAYOUT_PREVIEW, Layout
    rng = np.random.default_rng(3)
    objs = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in (300, 2500, 2400, 2600, 2500)]
    lay = Layout(LAYOUT_PREVIEW, 640, 480, 2, 2)
    tx = pipeline.transmit_objects(objs, lay, params=pipeline.ProtocolParams(modem="air-16qam"))
    r = _compare_receive(_noisy(tx, 22, rng))
    assert r is not None
    files = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in (400, 380)]
    tx = pipeline.transmit_objects(files, Layout(LAYOUT_FILE, 2, 0), codec=packets.CODEC_FILE,
                                   params=pipeline.ProtocolParams(modem="fsk4"))
    assert _compare_receive(_noisy(tx, 8, rng)) is not None


def test_receive_ultra_postamble_and_errors():
    """Ultra (the shifted-down band), a single short segment with its postamble (the
    clock guess), and the errors: silence, noise only."""
    from phonon import pipeline
    rng = np.random.default_rng(4)
    data = bytes(rng.integers(0, 256, 1500, dtype=np.uint8))
    tx = pipeline.transmit(data, params=pipeline.ProtocolParams(modem="ultra-qpsk"))
    assert _compare_receive(_noisy(tx, 14, rng)) is not None
    tx = pipeline.transmit(data, params=pipeline.ProtocolParams(modem="air-64qam", postamble=True))
    _compare_receive(_noisy(tx, 26, rng, ppm=40))
    assert _compare_receive(np.zeros(96000)) is None
    assert _compare_receive(rng.standard_normal(200000) * 0.1) is None


def test_receive_memory():
    """Two transmissions of the same picture, each half heard: the second completes it
    with the packets the first left in RxMemory (the "memory" event, earlier_packets)."""
    from phonon import pipeline
    rng = np.random.default_rng(5)
    data = bytes(rng.integers(0, 256, 8000, dtype=np.uint8))
    p = pipeline.ProtocolParams(modem="air-16qam")
    tx = pipeline.transmit(data, params=p)
    mem, cmem = pipeline.RxMemory(), core.RxMemory()
    cut = tx.copy()
    cut[len(tx) // 2:] = 0
    _compare_receive(_noisy(cut, 20, rng), mem, cmem)
    assert mem.packets(packets.make_image_id(data)) == cmem.packets(packets.make_image_id(data)) > 0
    tx2 = pipeline.transmit_objects([data], pipeline.Layout(), params=p, more=1)
    r = _compare_receive(_noisy(tx2, 20, rng), mem, cmem)
    assert r is not None and r.earlier_packets > 0


def _compare_stream(x, chunk=4800):
    """stream.StreamReceiver vs core.StreamReceiver fed the same pieces: the same events
    in the same order, each "done" with the same result (or None, the same reason) and
    the same source (live / batch). Returns the reference's "done" results."""
    from phonon import stream
    ev = []

    def emit(kind, **d):
        if kind == "done":
            ev.append(("done", d["result"], d["reason"]))
        else:
            ev.append(_py_event(kind, d))

    ref = stream.StreamReceiver(events=emit)
    ours = core.StreamReceiver()
    got = []
    x = np.asarray(x, float)
    for i in range(0, len(x), chunk):
        ref.feed(x[i:i + chunk])
        ours.feed(x[i:i + chunk].tolist())
        got += ours.take_events()
    ref.flush()
    ours.flush()
    tail = ours.take_events()
    # RX-14 (DECISIONS C10): at the end of the input the core also searches the front
    # end's delayed tail, and may find there the POSTAMBLE of a picture it has already
    # completed (skipped, but reported as a preamble, as it would be live). The reference
    # never searches there. Only these extra events are allowed, and only when they are
    # exactly the difference; everything else must still match event by event.
    from phonon import header
    done_ids = {e[1]["image_id"] for e in got + tail if e[0] == "done" and _complete(e[1])}

    def known_postamble(e):
        h = header.decode(e[4]) if e[0] == "preamble" and e[4] is not None else None
        return h is not None and h.postamble and h.image_id in done_ids
    extra = [e for e in tail if known_postamble(e)]
    if extra and len(got) + len(tail) - len(extra) == len(ev):
        tail = [e for e in tail if not known_postamble(e)]
    got += tail
    assert [e[0] for e in got] == [e[0] for e in ev]
    dones = [e for e in got if e[0] == "done"]
    _same_events([e for e in got if e[0] != "done"], [e for e in ev if e[0] != "done"],
                 analog=any(e[0] == "analog_progress" for e in ev))
    ref_dones = [e for e in ev if e[0] == "done"]
    for (_, r, reason, batch), (_, rr, rreason), src in zip(dones, ref_dones, ref.sources):
        assert reason == rreason and batch == (src == "batch")
        assert (r is None) == (rr is None)
        if r is not None:
            _same_result(r, rr)
    return [e[1] for e in ref_dones]


def _stream_not_worse(x, chunk=4800):
    """stream.StreamReceiver vs core.StreamReceiver fed the same pieces, judged on the
    outcome. Since 2026-11-30 the core is the reference (DECISIONS H1): when and how often
    its events come is its own (second pass and post-processing on threads, results once),
    so only this is required: every transmission the old reference received complete, the
    core receives complete too, with the same objects. Returns the core's results."""
    from phonon import stream
    ref_done = []

    def emit(kind, **d):
        if kind == "done":
            ref_done.append(d["result"])

    ref = stream.StreamReceiver(events=emit)
    ours = core.StreamReceiver()
    got = []
    x = np.asarray(x, float)
    for i in range(0, len(x), chunk):
        ref.feed(x[i:i + chunk])
        ours.feed(x[i:i + chunk].tolist())
        got += ours.take_events()
    ref.flush()
    ours.flush()
    got += ours.take_events()
    dones = [e[1] for e in got if e[0] == "done" and e[1] is not None]
    # (a core result is complete when every object arrived, as ReceiveResult.ok)
    complete = [r for r in dones if all(v is not None for v in r["objects"].values())]
    for rr in ref_done:
        if rr is not None and rr.ok:
            assert any(r["objects"] == rr.objects for r in complete),                 "the old reference received a transmission complete that the core did not"
    return dones


def _complete(r) -> bool:
    return r is not None and all(v is not None for v in r["objects"].values())


def test_stream_simple_long_and_hybrid():
    """A picture; a long transmission whose third preamble is lost (the segment is
    decoded at the predicted place); a hybrid picture (the part changes)."""
    from phonon import pipeline, sync
    from phonon.image_codec import LAYOUT_PREVIEW, Layout
    rng = np.random.default_rng(11)
    data = bytes(rng.integers(0, 256, 5000, dtype=np.uint8))
    r = _compare_stream(_noisy(pipeline.transmit(data, params=pipeline.ProtocolParams(modem="air-16qam")), 24, rng))
    assert r and r[-1] is not None and r[-1].ok
    tx = pipeline.transmit(bytes(rng.integers(0, 256, 30000, dtype=np.uint8)),
                           params=pipeline.ProtocolParams(modem="narrow-qpsk"))
    starts = [s.start for s in sync.find_all_preambles_python(tx, 48000)]
    tx[starts[2] - 2000: starts[2] + 30000] = 0
    r = _compare_stream(_noisy(tx, 12, rng), chunk=9600)
    assert r and r[-1] is not None
    objs = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in (300, 2500, 2400, 2600, 2500)]
    tx = pipeline.transmit_objects(objs, Layout(LAYOUT_PREVIEW, 640, 480, 2, 2),
                                   params=pipeline.ProtocolParams(modem="air-16qam"))
    r = _compare_stream(_noisy(tx, 24, rng))
    assert r and r[-1] is not None


def test_stream_back_to_back_and_cut_off():
    """Two pictures one after the other; a transmission cut off half-way and a "send
    more" round right after it (the cut-off rule, memory across transmissions)."""
    from phonon import pipeline
    rng = np.random.default_rng(12)
    p = pipeline.ProtocolParams(modem="air-16qam")
    a, b = (bytes(rng.integers(0, 256, 4000, dtype=np.uint8)) for _ in range(2))
    tx = np.concatenate([pipeline.transmit(a, params=p), np.zeros(9600), pipeline.transmit(b, params=p)])
    r = _stream_not_worse(_noisy(tx, 20, rng))
    assert [x["objects"] for x in r if _complete(x)] == [{0: a}, {0: b}]
    data = bytes(rng.integers(0, 256, 9000, dtype=np.uint8))
    first = pipeline.transmit(data, params=p)
    more = pipeline.transmit_objects([data], pipeline.Layout(), params=p, more=1)
    tx = np.concatenate([first[: len(first) * 2 // 3], more])
    r = _stream_not_worse(_noisy(tx, 20, rng))
    # a result for the cut-off transmission (complete or not: neither receiver completes it
    # from these two pieces alone; the app's RxMemory does, test_receive_memory)
    assert r and r[-1]["image_id"] == packets.make_image_id(data)


def test_stream_ultra_and_late_join():
    """An ultra transmission (the second band), and a transmission heard only from the
    middle on with its postamble (the late join's batch pass)."""
    from phonon import pipeline
    rng = np.random.default_rng(13)
    data = bytes(rng.integers(0, 256, 1500, dtype=np.uint8))
    tx = pipeline.transmit(data, params=pipeline.ProtocolParams(modem="ultra-qpsk"))
    r = _stream_not_worse(_noisy(tx, 14, rng))
    assert r and _complete(r[-1]) and r[-1]["objects"] == {0: data}
    tx = pipeline.transmit(bytes(rng.integers(0, 256, 6000, dtype=np.uint8)),
                           params=pipeline.ProtocolParams(modem="air-16qam", postamble=True))
    # heard from a third in: whatever the old reference made of it, the core at least
    _stream_not_worse(_noisy(tx[len(tx) // 3:], 20, rng))


_TX_CASES = [
    # (modem, extra ProtocolParams, layout, object sizes, codec, more)
    ("air-16qam", {}, (0, 0, 0, 1, 1), [5000], 1, 0),
    ("narrow-qpsk", {"fec": "rs"}, (0, 0, 0, 1, 1), [3000], 1, 0),
    ("narrow-qpsk", {}, (0, 0, 0, 1, 1), [40000], 1, 0),              # several segments
    ("fsk4", {}, (3, 2, 0, 1, 1), [400, 380], 2, 0),                   # a file, robust header
    ("air-16qam", {}, (2, 640, 480, 2, 2), [300, 2500, 2400, 2600, 2500], 1, 0),   # hybrid
    ("narrow-16qam", {}, (2, 320, 240, 2, 1), [200, 1500, 1400], 1, 0),            # hybrid, preview on narrow-qpsk
    ("room-qpsk", {"sequential": False}, (1, 320, 240, 3, 2), [700] * 6, 1, 0),    # spread
    ("air-1024qam-lo64", {}, (0, 0, 0, 1, 1), [9000], 1, 0),
    ("air-64qam", {"postamble": True}, (0, 0, 0, 1, 1), [2000], 1, 0),
    ("narrow-qpsk@1000-2000", {}, (0, 0, 0, 1, 1), [1500], 1, 0),      # custom band: robust header
    ("narrow-bpsk", {"lead_in_s": 1.5, "fm_emphasis_comp": True}, (0, 0, 0, 1, 1), [800], 1, 0),
    ("ultra-qpsk", {}, (0, 0, 0, 1, 1), [1500], 1, 0),
    ("air-16qam", {}, (1, 640, 480, 2, 2), [2000, 2100, 1900, 2000], 1, 2),        # send more, round 2
]


@pytest.mark.parametrize("case", range(len(_TX_CASES)))
def test_transmit_objects(case):
    """pipeline.transmit_objects in Rust: the same signal (to float rounding), the same
    timeline (where each block sits, its packets) and the same airtime, for single
    pictures, several segments, files, hybrid (two parts), spread scheduling, uneven
    QAM, postamble, a custom band, lead-in + FM compensation, ultra and "send more"."""
    from phonon import pipeline
    from phonon.image_codec import Layout
    modem, extra, lay, sizes, codec, more = _TX_CASES[case]
    rng = np.random.default_rng(case)
    objs = [bytes(rng.integers(0, 256, n, dtype=np.uint8)) for n in sizes]
    p = pipeline.ProtocolParams(modem=modem, **extra)
    layout = Layout(*lay)
    tl = []
    ref = pipeline.transmit_objects(objs, layout, codec, p, timeline=tl, more=more)
    kw = dict(fec=p.fec, rs_parity=p.rs_parity, depth=p.interleave_depth, repair=p.repair_fraction,
              postamble=p.postamble, lead_in_s=p.lead_in_s)
    sig, got_tl = core.transmit_objects(objs, lay, codec, modem, robust_preview=p.robust_preview,
                                        sequential=p.sequential, fm_emphasis_comp=p.fm_emphasis_comp,
                                        more=more, **kw)
    assert len(sig) == len(ref)
    assert np.max(np.abs(np.array(sig) - ref)) < 1e-9
    want = [(b.start, b.end, b.block, b.segment, b.modem, [tuple(x) for x in b.packets],
             sorted(b.n_source.items())) for b in tl]
    assert [(a, b, c, d, e, f, sorted(g)) for a, b, c, d, e, f, g in got_tl] == want
    at = core.airtime_objects(objs, lay, modem, more=more, **kw)
    assert abs(at - pipeline.airtime_objects(objs, layout, p, more=more)) < 1e-9


def _analog_picture(w=200, h=151, seed=0):
    """A small test picture with structure (gradients, edges, noise); odd height."""
    from PIL import Image
    rng = np.random.default_rng(seed)
    y, x = np.mgrid[0:h, 0:w]
    rgb = np.stack([(x * 255 // w), (y * 255 // h), ((x // 20 + y // 20) % 2) * 200 + 20], -1).astype(float)
    rgb += rng.normal(0, 8, rgb.shape)
    return Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8), "RGB")


@pytest.mark.parametrize("grey,quality", [(False, 100), (False, 40), (True, 70)])
def test_analog_encode_and_transmit(grey, quality):
    """analog.encode / transmit in Rust from the same row groups: the same meta frame,
    body grid and preview groups (float rounding), the same signal."""
    from phonon import analog, packets
    img = _analog_picture()
    w, h = img.size
    groups = analog._groups(img, grey)
    meta, grid, _ = analog.encode(img, grey, quality, "air-analog")
    mb, re, im, prev = core.analog_encode(groups.ravel().tolist(), w, h, grey, quality)
    assert mb == meta.pack()
    assert np.max(np.abs(np.array(re) + 1j * np.array(im) - grid.ravel())) < 1e-9
    n_groups = -(-h // 2)
    kept = analog.dct(groups.reshape(n_groups, -1, analog.SEG), norm="ortho", axis=2)
    kept[:, :, analog.keep_for(quality):] = 0
    want = analog.idct(kept, norm="ortho", axis=2).ravel()
    assert np.max(np.abs(np.array(prev) - want)) < 1e-9
    sig, layout, _ = analog.transmit(img, max_size=(4096, 4096), grey=grey, quality=quality,
                                     params=type("P", (), {"modem": "air-analog"})())
    iid = packets.make_image_id(meta.pack(), np.asarray(img.resize((16, 12))).tobytes())
    ours = core.analog_transmit(groups.ravel().tolist(), w, h, grey, quality, iid)
    assert len(ours) == len(sig) and np.max(np.abs(np.array(ours) - sig)) < 1e-9


def test_analog_picture_planes():
    """Picture <-> row groups (not normative): Rust's colour conversion and PIL-style
    resampling within a few levels of PIL's."""
    from phonon import analog
    img = _analog_picture(seed=1)
    w, h = img.size
    for grey in (False, True):
        ref = analog._groups(img, grey)
        ours = np.array(core.analog_image_to_groups(img.tobytes(), w, h, grey)).reshape(ref.shape)
        assert np.max(np.abs(ours - ref)) <= 2.5
        pic = np.asarray(analog._picture(ref, w, h, grey), dtype=float)
        mine = np.frombuffer(core.analog_picture(ref.ravel().tolist(), w, h, grey), np.uint8).reshape(h, w, 3)
        assert np.max(np.abs(mine - pic)) <= 3 and np.mean(np.abs(mine - pic)) < 0.6


def test_analog_receiver(monkeypatch):
    """analog.Receiver in Rust == the reference on a noisy, clock-shifted transmission:
    every partial picture while the body arrives and the final one (row groups to 1e-6,
    SNR to 1e-6), fed the same growing prefixes; and a lost meta frame."""
    from phonon import analog, channel, header, pipeline, sync
    rng = np.random.default_rng(3)
    img = _analog_picture(480, 320, seed=2)
    sig, layout, _ = analog.transmit(img, max_size=(4096, 4096), quality=60,
                                     params=type("P", (), {"modem": "air-analog"})())
    x = channel.add_noise(channel.clock_offset(np.concatenate([np.zeros(9000), sig]), 35), 22, 48000, rng)
    s = sync.find_all_preambles_python(x, 48000)[0]
    h, timing = pipeline._read_header(x, s, 48000)
    data = s.start + pipeline._sync_samples(48000, pipeline.uses_fast_header(h.modem)) + int(round(
        np.clip(timing, -48, 48)))
    df = pipeline.data_freq_offset(h.modem, s.freq_offset_hz)
    seen = []
    orig = analog._picture
    monkeypatch.setattr(analog, "_picture", lambda g, *a: (seen.append(g.copy()), orig(g, *a))[1])
    rx = analog.Receiver(h, data, df)
    cuts = list(range(data + 20000, len(x), 4800)) + [len(x)]
    ref = []
    for c in cuts:
        p = rx.step(x[:c])
        if p is not None:
            ref.append((seen[-1], rx.finished))
    got, state = core.analog_receive(x.tolist(), data, header.encode(h), df, cuts)
    assert state == "finished" and rx.finished
    assert len(got) == len(ref) >= 3
    for (g, rgb, snr, fin), (rg, rfin) in zip(got, ref):
        assert fin == rfin and np.max(np.abs(np.array(g) - rg.ravel())) < 1e-6
    assert abs(got[-1][2] - rx.result[1]) < 1e-6
    lost, state = core.analog_receive((x * 0).tolist(), data, header.encode(h), df, [len(x)])
    assert state == "lost" and not lost


def test_analog_in_the_receivers():
    """An analog picture through core.receive and core.StreamReceiver == the reference:
    the result (picture by pixels, SNR), the events (progress pictures while the body
    arrives), a cut-off body (stream) and a lost meta frame."""
    from phonon import analog, channel
    rng = np.random.default_rng(21)
    img = _analog_picture(480, 320, seed=4)
    sig, _, _ = analog.transmit(img, max_size=(4096, 4096), quality=60,
                                params=type("P", (), {"modem": "air-analog"})())
    x = channel.add_noise(channel.clock_offset(np.concatenate([np.zeros(20000), sig, np.zeros(20000)]), 30),
                          24, 48000, rng)
    r = _compare_receive(x)
    assert r is not None and r.fec == "analog"
    d = _compare_stream(x)
    assert d and d[-1] is not None and d[-1].fec == "analog"
    _compare_stream(x[: len(x) * 2 // 3])                 # the body cut off: "analog picture cut off"



# --- step 9, part A: what the app still took from Python ---------------------------------

_FAST_KDF = dict(ops=1, mem_log2=13)


def test_crypto_both_ways():
    """A blob sealed by one side opens on the other; the same bytes from the same salt /
    nonce; wrong passphrase, changed bytes and a refused cost are refused alike."""
    from phonon import crypto
    rng = np.random.default_rng(3)
    for plain, pw in [(b"", "x"), (b"hello", "Reyni"), (rng.bytes(5000), "pa\u0301ss"),
                      (b"abc", "\u0418\u0432\u0430\u043d")]:
        salt, nonce = rng.bytes(16), rng.bytes(24)
        ref = crypto.seal(plain, pw, salt=salt, nonce=nonce, **_FAST_KDF)
        assert core.crypto_seal(plain, pw, 1, 13, salt, nonce) == ref
        assert core.crypto_open(crypto.seal(plain, pw, **_FAST_KDF), pw) == plain
        assert crypto.open_sealed(core.crypto_seal(plain, pw, 1, 13, salt, nonce), pw) == plain
        with pytest.raises(ValueError, match="wrong"):
            core.crypto_open(ref, pw + "!")
        bad = bytearray(ref)
        bad[-1] ^= 1
        with pytest.raises(ValueError, match="wrong"):
            core.crypto_open(bytes(bad), pw)
    # NFC: a decomposed passphrase opens what the composed one sealed
    s = crypto.seal(b"x", "p\u00e1ss", **_FAST_KDF)
    assert core.crypto_open(s, "pa\u0301ss") == b"x"
    cost = bytearray(s)
    cost[3] = 40
    with pytest.raises(ValueError, match="refused"):
        core.crypto_open(bytes(cost), "p\u00e1ss")


def test_signing_equal():
    """The same signed bytes from the same key and time; verify / describe / key file /
    fingerprint equal to the reference, for every trust status."""
    from nacl import signing as nsign
    from phonon import signing
    rng = np.random.default_rng(4)
    for call, data, when in [("UR0TEST", b"Image", 1764115200), ("ab1cd/p", rng.bytes(3000), 0),
                             ("X", b"", 4_000_000_000)]:
        seed = rng.bytes(32)
        s = signing.Signer(signing.clean_callsign(call), nsign.SigningKey(seed))
        ref = signing.sign(data, s, when=when)
        assert core.sign_blob(data, call, seed, when) == ref
        other = signing.Signer("UR0OTHER", nsign.SigningKey(rng.bytes(32)))
        impostor = signing.Signer(s.callsign, nsign.SigningKey(rng.bytes(32)))
        trusted = f"# keys\n{s.line()}\n{other.line()}  # a comment\n"
        bad = bytearray(ref)
        bad[len(bad) // 2] ^= 4
        for blob, ring_text in [(ref, trusted), (ref, other.line()), (signing.sign(data, impostor, when), trusted),
                                (bytes(bad), trusted)]:
            inner, sig = signing.verify(blob)
            ring = signing.KeyRing.__new__(signing.KeyRing)
            ring.keys = {}
            for line in ring_text.splitlines():
                line = line.split("#", 1)[0].strip()
                if line:
                    ring._add(line)
            st, text = signing.describe(sig, ring)
            assert core.verify_blob(blob, ring_text) == (inner, sig.callsign, sig.public_key, sig.valid, sig.time,
                                                         sig.when, sig.fingerprint, st, text)
        file_text, line, fp = core.signer_texts(call, seed)
        assert (line, fp) == (s.line(), signing.fingerprint(s.public_key))
        assert file_text == f"{s.callsign}\n{__import__('base64').b64encode(seed).decode()}\n"


def _file_tuple(f):
    sig = None if f.signature is None else (f.signature.callsign, f.signature.public_key,
                                            f.signature.valid, f.signature.time)
    return (f.name, f.data, f.text, f.crc_ok, f.voice, f.image, f.sealed, sig)


def test_files_sealed_and_signed(monkeypatch):
    """filedata.unwrap / peek / encode in the core == the reference for plain, signed,
    sealed and signed + sealed files, with the three errors the app tells apart."""
    from nacl import signing as nsign
    from phonon import crypto, filedata, pipeline, signing
    monkeypatch.setattr(crypto, "KDF_OPS", 1)
    monkeypatch.setattr(crypto, "KDF_MEM_LOG2", 13)
    rng = np.random.default_rng(5)
    seed = rng.bytes(32)
    signer = signing.Signer("UR0TEST", nsign.SigningKey(seed))
    params = pipeline.ProtocolParams(modem="air-16qam")
    for data, name, kind in [(b"hello " * 50, "a.txt", {"text": True}), (rng.bytes(20000), "x.bin", {}),
                             (rng.bytes(900), "v.opus", {"voice": True}), (rng.bytes(3000), "p.webp", {"image": True})]:
        for pw, sg in [(None, None), (None, signer), ("pw", None), ("pw", signer)]:
            monkeypatch.setattr("time.time", lambda: 1764115200.7)
            layout, objs = filedata.encode(data, name, params, passphrase=pw, signer=sg, **kind)
            wrapped = b"".join(objs)
            ref = filedata.decode(layout, dict(enumerate(objs)), pw)
            assert core.file_unwrap(wrapped, pw) == _file_tuple(ref)
            assert core.file_peek(objs[0]) == filedata.peek(objs[0])
            if pw:
                for given, err in [(None, "need"), ("nope", "wrong")]:
                    with pytest.raises(ValueError, match=err):
                        core.file_unwrap(wrapped, given)
            # the core's encode: same objects when nothing is random, else opened by the reference
            got = core.file_encode(data, name, params.symbol_size, passphrase=pw,
                                   signer=(signer.callsign, seed, 1764115200) if sg else None, **kind)
            if not pw:
                assert got == objs
            back = filedata.decode(type(layout)(layout.mode, len(got), 0, 1, 1), dict(enumerate(got)), pw)
            assert _file_tuple(back) == _file_tuple(ref)
    # damaged: the reference's BadFile text
    for blob in [bytes([2]) * 20, bytes([0x83, 0, 0, 0, 0, 40]) + bytes(200)]:
        with pytest.raises(filedata.BadFile) as e:
            filedata.unwrap(blob)
        with pytest.raises(ValueError, match="bad: " + __import__("re").escape(str(e.value))):
            core.file_unwrap(blob)


def test_rx_status_equal():
    """The SNR bar's marks (need_db) == rx_status.need_db. The lamps themselves are the
    core's since 2026-12-02 (hold / pale / out after a transmission, the last lamp named by
    its content, the pilot merged): tested in rx_status.rs, no longer equal to the Python
    display (the Python reference was given up on 2026-11-30)."""
    from phonon import rx_status
    modems = ["air-16qam", "narrow-bpsk", "air-1024qam-lo64", "narrow-qpsk@1000-2000", "fsk4", "air-analog",
              "room-16qam", "air-4096qam"]
    fecs = ["ldpc12", "ldpc23", "ldpc", "rs", "analog"]
    for m in modems:
        for f in fecs:
            ref = rx_status.need_db(m, f)
            assert core.need_db(m, f) == (None if ref is None else pytest.approx(ref, abs=1e-12))


def test_picture_geometry(monkeypatch):
    """Sizes (Pillow's thumbnail), layouts, tile boxes, preview sizes and object labels ==
    image_codec.encode_layers and android_bridge.object_label (WebP itself not run: only the
    geometry is compared)."""
    import sys
    from pathlib import Path
    from PIL import Image
    from phonon import image_codec
    sys.path.insert(0, str(Path(__file__).parent))   # android_bridge.py lives next to this file
    monkeypatch.setattr(image_codec, "_webp", lambda img, q: b"w")
    import android_bridge
    rng = np.random.default_rng(7)
    sizes = [(320, 240), (240, 320), (1080, 2400), (4000, 3000), (100, 50), (641, 479), (333, 1), (1, 900)]
    sizes += [tuple(int(v) for v in rng.integers(1, 3000, 2)) for _ in range(30)]
    boxes = [(320, 240), (640, 480), (1280, 960), (100, 100)]
    for size in sizes:
        img = Image.new("RGB", size)
        for box in boxes:
            for mode, grid in [("whole", None), ("tiles", None), ("tiles", (3, 2)), ("strips", None),
                               ("strips", (1, 5)), ("hybrid", None), ("hybrid", (2, 2))]:
                layout, objs = image_codec.encode_layers(img, mode, box, 10, grid)
                got = core.picture_plan(size, box, mode, grid)
                assert got[0] == (layout.width, layout.height)
                assert got[1] == (layout.mode, layout.width, layout.height, layout.cols, layout.rows)
                assert got[2] == layout.tile_boxes()
                assert got[3] == layout.preview_size
                assert got[4] == [android_bridge.object_label(layout, o) for o in range(layout.n_objects)]
    with pytest.raises(ValueError):
        core.picture_plan((100, 100), (320, 240), "tiles", (16, 1))


def test_size_presets_equal():
    """The "Np" size limits (image_codec.SIZE_PRESETS) and the header cap (limit_box) in the
    core: the same table, and the same sent size as Pillow's thumbnail, up to 8K and
    "original" pictures larger than the header can carry."""
    from PIL import Image
    from phonon import image_codec
    got = json.loads(core.app_call("size_presets"))
    assert got["default"] == image_codec.DEFAULT_SIZE
    assert [(s["name"], tuple(s["box"]), s["label"]) for s in got["sizes"][:-1]] ==         [(n, b, image_codec.size_label(n)) for n, b in image_codec.SIZE_PRESETS.items()]
    assert tuple(got["sizes"][-1]["box"]) == image_codec.ORIGINAL_SIZE
    boxes = list(image_codec.SIZE_PRESETS.values()) + [image_codec.ORIGINAL_SIZE]
    for size in [(640, 480), (1920, 1080), (1080, 2400), (8160, 6120), (20000, 100), (100, 20000), (9000, 9000)]:
        img = Image.new("RGB", size)
        for box in boxes:
            t = img.copy()
            t.thumbnail(image_codec.limit_box(size, box))
            assert core.picture_plan(size, box, "whole")[0] == t.size, (size, box)
            assert t.size[0] <= 8192 and t.size[1] <= 8192 and t.size[0] * t.size[1] <= 1 << 25


def test_compact_ogg_equal():
    """voice.compact_ogg in the core: the same bytes (one packet per page, as Android's
    recorder writes; already compact or not Ogg: unchanged)."""
    from phonon import voice
    rng = np.random.default_rng(8)
    pk = [b"OpusHead" + rng.bytes(11), b"OpusTags" + rng.bytes(20)]
    pk += [rng.bytes(int(rng.integers(1, 600))) for _ in range(700)]
    pages = [voice._ogg_page(2 if i == 0 else 4 if i == len(pk) - 1 else 0, 960 * max(0, i - 1), 77, i, [p])
             for i, p in enumerate(pk)]
    raw = b"".join(pages)
    ref = voice.compact_ogg(raw)
    assert ref != raw and core.compact_ogg(raw) == ref
    assert core.compact_ogg(ref) == voice.compact_ogg(ref) == ref
    for junk in [b"", b"not ogg at all", raw[:5000]]:
        assert core.compact_ogg(junk) == voice.compact_ogg(junk)



# --- step 9, part B: the Android layer (phonon-jni) == android_bridge.py ------------------

def _bridge():
    import sys
    sys.path.insert(0, str(Path(__file__).parent))   # android_bridge.py lives next to this file
    import android_bridge
    return android_bridge


def test_modem_table_current():
    """core/phonon-jni/src/table.json is what make_modem_table.py writes now."""
    import importlib.util
    path = Path(__file__).parents[2] / "core/phonon-jni/make_modem_table.py"
    spec = importlib.util.spec_from_file_location("make_modem_table", path)
    mt = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mt)
    assert json.loads(mt.OUT.read_text(encoding="utf-8")) == json.loads(json.dumps(mt.table())), \
        "run: python ../core/phonon-jni/make_modem_table.py"


def test_bridge_static_calls():
    """modem_choices, takes_band, modem_info, modem_with_band: the same answers."""
    from phonon import analog
    from phonon.modem import MODEMS
    b = _bridge()
    # the neural modems are the core's alone (the Python bridge was retired before them)
    got = json.loads(core.app_call("modem_choices"))
    assert [c for c in got if not c[0].endswith("-ml")] == json.loads(b.modem_choices())
    assert {c[0] for c in got if c[0].endswith("-ml")} == {"air-jscc-h16-ml", "air-jscc-c16-ml"}
    for m in list(MODEMS) + list(analog.ANALOG_MODEMS):
        assert core.app_call("takes_band", json.dumps([m])) == str(b.takes_band(m))
        assert core.app_call("modem_info", json.dumps([m])) == b.modem_info(m)
        for lo, hi in [(0, 0), (500, 2500), (1000, 2000), (300, 3000), (1100, 2000), (900, 1400)]:
            try:
                ref = b.modem_with_band(m, lo, hi)
            except ValueError:
                ref = None
            try:
                got = core.app_call("modem_with_band", json.dumps([m, lo, hi]))
            except ValueError:
                got = None
            assert got == ref, (m, lo, hi)


def test_wav_and_labels():
    """read_wav + resample, write_wav, segment_label, ProtocolParams.label / airtime."""
    import io
    from scipy.io import wavfile
    from phonon import audio_io, header, pipeline
    rng = np.random.default_rng(9)
    x = rng.normal(0, 0.2, (3000, 2))
    x[:, 1] *= 0.3
    for rate in (44100, 48000, 8000, 96000):
        for data in [np.round(x * 32767).astype(np.int16), x.astype(np.float32), np.round(x * 2**31 * 0.9).astype(np.int32),
                     np.round(x[:, 0] * 32767).astype(np.int16)]:
            buf = io.BytesIO()
            wavfile.write(buf, rate, data)
            got_x, got_r, got_y = core.wav_read_resample(buf.getvalue(), 48000)
            path = Path(__import__("tempfile").mkdtemp()) / "t.wav"
            path.write_bytes(buf.getvalue())
            ref_x, ref_r = audio_io.read_wav(path)
            assert got_r == ref_r and np.allclose(got_x, ref_x, atol=1e-12)
            assert np.allclose(got_y, audio_io.resample(ref_x, ref_r, 48000), atol=1e-9)
    for sp in ("both", "left", "right"):
        buf = io.BytesIO()
        audio_io.write_wav(buf, x[:, 0] * 3, 48000, sp)
        assert core.wav_write(list(x[:, 0] * 3), 48000, sp) == buf.getvalue()
    for m, fec, rsp, depth, rep, lead in [("air-16qam", None, 32, None, None, 0.0), ("narrow-bpsk", "rs", 32, 4, 0.25, 1.5),
                                         ("fsk4", None, 32, 6, 0.0, 0.0), ("narrow-qpsk@1000-2000", "ldpc", 32, None, None, 0.7),
                                         ("ultra-16qam", None, 16, None, None, 0.0), ("narrow-bpsk", "rs", 0, 4, None, 0.0)]:
        pp = pipeline.ProtocolParams(modem=m, fec=fec, rs_parity=rsp if fec == "rs" else 32, interleave_depth=depth,
                                     repair_fraction=rep, lead_in_s=lead)
        for n in (1, 7, 40, 300):
            label, air, sym = core.params_label(m, fec, rsp if fec == "rs" else 32, depth, rep, lead, n)
            assert label == pp.label() and sym == pp.symbol_size and abs(air - pp.airtime_for_blocks(n)) < 1e-12
        for first, nb, total in [(0, 5, 0), (0, 10, 40), (30, 10, 40), (12, 12, 96)]:
            h = header.Header(m, pp.fec, pp.rs_parity, pp.interleave_depth, nb, first, 7,
                              __import__("phonon.image_codec", fromlist=["Layout"]).Layout(1, 320, 240, 1, 1),
                              total_blocks=total)
            assert core.segment_label(header.encode(h)) == pipeline.segment_label(h)


def _keys_both(tmp_path):
    """One home for both sides (the files are the same format)."""
    b = _bridge()
    home = tmp_path / "keys"
    b.set_home(str(home))
    core.app_call("set_home", json.dumps([str(home)]))
    return b


def test_bridge_keys(tmp_path):
    """make_key / key_info / trust_key: one side's files read by the other."""
    b = _keys_both(tmp_path)
    assert core.app_call("key_info") == b.key_info() == "{}"
    with pytest.raises(ValueError):
        core.app_call("make_key", json.dumps(["bad call!"]))
    got = json.loads(core.app_call("make_key", json.dumps(["ur0test"])))
    assert got == json.loads(b.key_info()) and got["callsign"] == "UR0TEST"
    with pytest.raises(ValueError):
        b.make_key("OTHER")
    with pytest.raises(ValueError):
        core.app_call("make_key", json.dumps(["OTHER"]))
    assert core.app_call("trust_key", json.dumps([got["line"]])) == "UR0TEST"
    from phonon import signing
    assert signing.KeyRing().keys == {"UR0TEST": {__import__("base64").b64decode(got["line"].split()[1])}}
    assert b.trust_key("ab1cd " + got["line"].split()[1]) == "AB1CD"


def _same_build(got: str, ref: str):
    g, r = json.loads(got), json.loads(ref)
    assert g.keys() == r.keys()
    assert abs(g["airtime"] - r["airtime"]) < 1e-9
    assert g["text"] == r["text"] and g["rows"] == r["rows"]
    assert len(g["blocks"]) == len(r["blocks"])
    for a, c in zip(g["blocks"], r["blocks"]):
        assert abs(a[0] - c[0]) < 1e-9 and abs(a[1] - c[1]) < 1e-9 and a[2] == c[2]


def _same_pcm(got: bytes, ref: bytes):
    """16-bit audio from the core and the bridge: the signals agree to ~1e-12, so a sample
    on a rounding boundary may come out 1 apart, never more."""
    g, r = np.frombuffer(got, "<i2").astype(int), np.frombuffer(ref, "<i2").astype(int)
    assert len(g) == len(r) and np.max(np.abs(g - r), initial=0) <= 1 and np.mean(g != r) < 1e-4


_BUILDS = [("air-16qam", "auto", 32, 0, -1, False, 0.0), ("narrow-bpsk", "rs", 32, 4, 25, True, 1.0),
           ("room-16qam", "ldpc12", 32, 6, 0, False, 0.0), ("narrow-qpsk@1000-2000", "auto", 32, 0, 10, False, 0.5),
           ("ultra-qpsk", "auto", 32, 0, -1, False, 2.0)]


def test_bridge_transmit_file(tmp_path, monkeypatch):
    """encode_file + build (+ build_more, signal_pcm16, signal_wav): the same JSON and
    the same audio; sealed / signed: the same sizes and plan (other random bytes)."""
    from phonon import crypto
    monkeypatch.setattr(crypto, "KDF_OPS", 1)
    monkeypatch.setattr(crypto, "KDF_MEM_LOG2", 13)
    b = _keys_both(tmp_path)
    core.app_call("make_key", json.dumps(["UR0TEST"]))
    rng = np.random.default_rng(10)
    for data, name, is_text, is_voice, modem in [(b"CQ CQ de UR0TEST " * 3, "message.txt", True, False, "air-16qam"),
                                                 (rng.bytes(9000), "data.bin", False, False, "narrow-bpsk"),
                                                 (rng.bytes(300_000), "big.bin", False, False, "room-16qam"),
                                                 (b"x" * 10, "a.txt", False, False, "air-analog")]:
        ref = b.encode_file(data, name, is_text, modem, is_voice)
        got = core.app_call("encode_file", json.dumps([name, is_text, modem, is_voice]), [data])
        assert json.loads(got) == json.loads(ref)
        if modem == "air-analog":
            continue
        for bp in _BUILDS[:3] if len(data) < 100_000 else _BUILDS[2:3]:
            for pw, sign in [("", False), ("pw", False), ("", True), ("pw", True)]:
                args = list(bp[:6]) + [pw, sign, bp[6]]
                try:
                    ref = b.build(*args)
                except ValueError as e:
                    with pytest.raises(ValueError, match=__import__("re").escape(str(e)[:20])):
                        core.app_call("build", json.dumps(args))
                    continue
                got = core.app_call("build", json.dumps(args))
                _same_build(got, ref)
                if not pw and not sign:
                    _same_pcm(core.app_call("signal_pcm16", json.dumps(["left", 0.7, False])), b.signal_pcm16("left", 0.7))
                    w1, w2 = core.app_call("signal_wav", json.dumps(["both", 1.3])), b.signal_wav("both", 1.3)
                    assert w1[:44] == w2[:44]
                    _same_pcm(w1[44:], w2[44:])
                    assert json.loads(core.app_call("build_more", json.dumps([2]))) == json.loads(b.build_more(2))
                    _same_pcm(core.app_call("signal_pcm16", json.dumps(["both", 1.0, True])), b.signal_pcm16("both", 1.0, True))


def _picture_objects(img, mode, cols, rows, size, quality, grey):
    """What the app's Kotlin side would hand over: the objects of encode_layers and the
    whole picture as one WebP (here made by Pillow, as the bridge on the PC does)."""
    from phonon import image_codec
    grid = (cols, rows) if mode != "whole" else None
    layout, objects = image_codec.encode_layers(img, mode, size, quality, grid, grey)
    _, whole = image_codec.encode_layers(img, "whole", size, quality, None, grey)
    return layout, objects, whole[0]


def test_signal_in_pieces(tmp_path):
    """signal_open + signal_read (the apps' streamed playback) == signal_pcm16 byte for
    byte, and signal_save's WAV file == signal_wav, for a digital, an FM + lead-in and an
    ultra signal and a "Send more" round: a long transmission is never built whole."""
    for modem, fm, lead in [("narrow-bpsk", False, 0.0), ("narrow-qpsk", True, 1.0), ("ultra-qpsk", False, 0.0)]:
        core.app_call("encode_file", json.dumps(["data.bin", False, modem, False]), [bytes(range(256)) * 12])
        core.app_call("build", json.dumps([modem, "auto", 32, 0, -1.0, fm, "", False, lead]))
        core.app_call("build_more", json.dumps([1]))
        for speaker, level, more in [("both", 0.8, False), ("left", 1.3, False), ("right", 1.0, True)]:
            whole = core.app_call("signal_pcm16", json.dumps([speaker, level, more]))
            info = json.loads(core.app_call("signal_open", json.dumps([speaker, level, more])))
            assert info["frames"] * 4 == len(whole)
            got, step = b"", 1
            while True:
                piece = core.app_call("signal_read", json.dumps([step]))
                if not piece:
                    break
                got += piece
                step = step * 7 % 50021 + 1
            assert got == whole, (modem, speaker, more)
        f = tmp_path / f"{modem}.wav"
        core.app_call("signal_save", json.dumps([str(f), "left", 0.9, False]))
        assert f.read_bytes() == core.app_call("signal_wav", json.dumps(["left", 0.9]))


def test_bridge_transmit_picture():
    """A picture: picture_plan gives the bridge's layout; set_picture + build the same
    JSON and audio. An analog picture: the same note, preview within 3 levels, audio."""
    import io
    from PIL import Image
    from phonon import image_codec
    b = _bridge()
    img = _analog_picture(400, 300, seed=11)
    buf = io.BytesIO()
    img.save(buf, "PNG")
    for mode, cols, rows in [("whole", 1, 1), ("tiles", 2, 2), ("strips", 1, 4), ("hybrid", 1, 1), ("hybrid", 2, 2)]:
        size = (320, 240)
        ref = json.loads(b.encode_picture(buf.getvalue(), mode, cols, rows, *size, 40, False, "air-16qam"))
        plan = json.loads(core.app_call("picture_plan", json.dumps([img.width, img.height, mode, cols, rows, *size])))
        layout, objects, whole = _picture_objects(img, mode, cols, rows, size, 40, False)
        assert plan["sent"] == ref["sent"] == [layout.width, layout.height]
        L = plan["layout"]
        assert (L["mode"], L["width"], L["height"], L["cols"], L["rows"]) == (layout.mode, layout.width, layout.height,
                                                                             layout.cols, layout.rows)
        got = json.loads(core.app_call("set_picture", json.dumps([L["mode"], L["width"], L["height"], L["cols"], L["rows"]]),
                                       objects + [whole]))
        assert got == {"bytes": ref["bytes"], "parts": ref["parts"]}
        for bp in _BUILDS[:2]:
            args = list(bp[:6]) + ["", False, bp[6]]
            _same_build(core.app_call("build", json.dumps(args)), b.build(*args))
            _same_pcm(core.app_call("signal_pcm16", json.dumps(["both", 1.0, False])), b.signal_pcm16("both", 1.0))
    # analog: Kotlin hands over RGB at the sent size (here: image_codec._load, as the bridge)
    ref = json.loads(b.encode_picture(buf.getvalue(), "whole", 1, 1, 320, 240, 30, False, "air-analog"))
    small = image_codec._load(img, (320, 240))
    got = json.loads(core.app_call("set_analog", json.dumps([small.width, small.height, False, 30]),
                                   [small.convert("RGB").tobytes()]))
    assert got["sent"] == ref["sent"] and got["size_text"] == ref["size_text"]
    import base64
    # picture -> planes and planes -> picture are each within 2.5 levels of PIL (A7): together
    # up to ~6 here, 1.3 on average
    from PIL import Image
    pa, pb = (np.asarray(Image.open(io.BytesIO(base64.b64decode(x["preview"]))), float) for x in (got, ref))
    assert pa.shape == pb.shape and np.max(np.abs(pa - pb)) <= 8 and np.mean(np.abs(pa - pb)) < 2
    args = ["air-analog", "auto", 32, 0, -1, False, "", False, 0.0]
    g, r = json.loads(core.app_call("build", json.dumps(args))), json.loads(b.build(*args))
    assert g["text"] == r["text"] and abs(g["airtime"] - r["airtime"]) < 1e-9
    # the analog signal carries the pixel values, whose planes differ by the 2.5 levels above
    # (and so the image id and meta frame): not equal to the bridge's (from the same row
    # groups it is: test_analog_*). The reference receiver decodes it to the preview.
    from phonon import pipeline
    sg = np.frombuffer(core.app_call("signal_pcm16", json.dumps(["both", 1.0, False])), "<i2")[::2] / 32768.0
    assert len(sg) == len(b._tx["signal"])
    r = pipeline.receive(sg)
    assert r.fec == "analog"
    pr = np.asarray(Image.open(io.BytesIO(r.objects[0])).convert("RGB"), float)
    assert np.mean(np.abs(pr - pa)) < 2


class _Listener:
    def __init__(self):
        self.events = []

    def onEvent(self, kind, js):
        self.events.append((kind, js))


def _same_bridge_events(got, ref):
    assert [k for k, _ in got] == [k for k, _ in ref]
    for (k, a), (_, c) in zip(got, ref):
        a, c = json.loads(a), json.loads(c)
        if k == "preamble":
            for f in ("t", "score", "df"):
                assert abs(a.pop(f) - c.pop(f)) < 1e-9
        assert a == c, (k, a, c)


def _rx_both(b, pcm_pieces, tmp_path, passphrase=""):
    """Feed the same 16-bit pieces to the bridge's Receiver and to the core's; compare the
    outcome: a transmission the bridge received complete is complete in the core too, and
    at the end file_info, the file and the parts are the same. The events on the way (when
    and how often) and the lamps are the core's own since it is the reference (DECISIONS H1,
    2026-11-30); rx_status has its own Rust tests."""
    lis = _Listener()
    ref = b.Receiver(lis)
    h = core.rx_new()
    got = []
    for piece in pcm_pieces:
        ref.feed_pcm16(piece)
        got += core.rx_feed(h, piece)
    ref.flush()
    got += core.rx_flush(h)

    def ok_dones(ev):
        return sum(1 for k, j in ev if k == "done" and json.loads(j).get("ok"))

    assert ok_dones(got) >= ok_dones(lis.events)
    assert core.rx_call(h, "receiving") == str(ref.receiving)
    d1, d2 = tmp_path / "a", tmp_path / "b"
    for pw in ["", passphrase] if passphrase else [""]:
        fi_got = json.loads(core.rx_call(h, "file_info", json.dumps([str(d1), pw])))
        fi_ref = json.loads(ref.file_info(str(d2), pw))
        if fi_got.get("saved"):
            assert Path(fi_got.pop("saved")).name == Path(fi_ref.pop("saved")).name
        assert fi_got == fi_ref
    assert core.rx_call(h, "file_bytes") == ref.file_bytes()
    parts = json.loads(core.rx_call(h, "parts"))
    import base64
    objs = {int(o): base64.b64decode(v) for o, v in parts["objects"].items()}
    assert objs.keys() == ref.objects.keys()
    for o, v in objs.items():          # an analog picture is a PNG: other encoder, same pixels
        assert v == ref.objects[o] or (v[1:4] == b"PNG" and _png_close(v, ref.objects[o]))
    assert {int(o): (base64.b64decode(v[0]), v[1]) for o, v in parts["partial"].items()} == ref.partial
    core.rx_free(h)
    return got


def test_bridge_receive(tmp_path, monkeypatch):
    """The receive screen: a signed + sealed file, a hybrid picture cut short and then
    completed by a second transmission (memory), an analog picture; events, lamps,
    file_info (locked, wrong passphrase, opened, saved) and parts equal."""
    from phonon import analog, channel, crypto, filedata, image_codec, pipeline
    monkeypatch.setattr(crypto, "KDF_OPS", 1)
    monkeypatch.setattr(crypto, "KDF_MEM_LOG2", 13)
    b = _keys_both(tmp_path)
    core.app_call("make_key", json.dumps(["UR0TEST"]))
    rng = np.random.default_rng(12)

    def pieces(sig, snr=30):
        x = channel.add_noise(channel.clock_offset(np.concatenate([np.zeros(9000), sig, np.zeros(30000)]), 20),
                              snr, 48000, rng)
        pcm = np.round(np.clip(x, -1, 1) * 32767).astype("<i2").tobytes()
        step = 2 * 4800
        return [pcm[i:i + step] for i in range(0, len(pcm), step)]

    # a sealed + signed text message
    b.encode_file(b"meet at the hill, 15:00", "message.txt", True, "air-16qam")
    b.build("air-16qam", "auto", 32, 0, -1, False, "pw", True, 0.0)
    ev = _rx_both(b, pieces(b._tx["signal"]), tmp_path / "m", passphrase="pw")
    assert any(k == "done" and json.loads(j)["ok"] for k, j in ev)
    # a hybrid picture: the first half heard, then the whole (the memory completes it)
    img = _analog_picture(320, 240, seed=13)
    layout, objects = image_codec.encode_layers(img, "hybrid", (320, 240), 40, (2, 2))
    params = pipeline.ProtocolParams(modem="air-16qam")
    sig = pipeline.transmit_objects(objects, layout, params=params)
    p = pieces(sig, snr=25)
    _rx_both(b, p[: len(p) // 2], tmp_path / "h1")
    _rx_both(b, p, tmp_path / "h2")
    # an analog picture
    sig, _, _ = analog.transmit(img, (320, 240), False, 40, type("P", (), {"modem": "air-analog"})())
    _rx_both(b, pieces(sig, snr=28), tmp_path / "an")


def test_bridge_feed_wav(tmp_path):
    """Open file: a 44.1 kHz stereo WAV through feed_wav == the bridge's (resampled the same)."""
    import io
    from scipy.io import wavfile
    from phonon import audio_io
    b = _bridge()
    b.encode_file(b"hello from a file " * 20, "hello.txt", False, "narrow-qpsk")
    b.build("narrow-qpsk", "auto", 32, 0, -1, False, "", False, 0.0)
    x = audio_io.resample(np.concatenate([np.zeros(4800), b._tx["signal"], np.zeros(4800)]), 48000, 44100)
    st = np.zeros((len(x), 2))
    st[:, 1] = x * 0.8
    buf = io.BytesIO()
    wavfile.write(buf, 44100, np.round(st * 32767).astype(np.int16))
    lis = _Listener()
    ref = b.Receiver(lis)
    ref.feed_wav(buf.getvalue())
    h = core.rx_new()
    got = core.rx_feed_wav(h, buf.getvalue())
    _same_bridge_events(got, lis.events)
    assert any(k == "done" and json.loads(j)["ok"] for k, j in got)
    core.rx_free(h)


# --- the channel probe (core/phonon-core/src/probe.rs; ROADMAP 24) -------------------------

_PROBE_RECORDINGS = ["out/live/phone/probe_live_20261125_200312.wav",   # full sweep, phone
                     "out/hwtest/run9/hwtest9.wav",                      # old 16 kHz sweep
                     "out/hwtest/run5/digital image.new.wav"]


def _close(a, b, tol):
    a, b = np.asarray(a, dtype=float), np.asarray(b, dtype=float)
    assert a.shape == b.shape, (a.shape, b.shape)
    assert np.allclose(a, b, rtol=tol, atol=tol, equal_nan=True), float(np.nanmax(np.abs(a - b)))


def _same_probe(got: dict, ref):
    """Core report == reference report (floating rounding only)."""
    assert got["start"] == ref.start
    for k in ("clock_ratio", "clock_ppm", "freq_offset_hz", "rec_peak_dbfs", "noise_dbfs_3k"):
        _close(got[k], getattr(ref, k), 1e-6)
    assert got["clipped_samples"] == ref.clipped_samples
    assert tuple(got["sweep_hz"]) == tuple(ref.sweep_hz)
    for k in ("freqs", "response_db", "snr_density_db", "ir_t_ms", "steps_rx_db", "steps_thd_pct"):
        _close(got[k], getattr(ref, k), 1e-6)
    _close(got["noise_psd"], ref.noise_psd, 1e-6)
    _close(got["ir_db"], ref.ir_db, 1e-5)
    _close(got["impulse_response"], ref.impulse_response, 1e-6)
    for gb, rb in ((got["bands"], ref.bands), (got["extra_bands"], ref.extra_bands)):
        assert [b["name"] for b in gb] == [b.name for b in rb]
        for g, r in zip(gb, rb):
            assert tuple(g["band_hz"]) == tuple(r.band_hz)
            _close([g["snr_db"], g["sir_db"], g["effective_db"]], [r.snr_db, r.sir_db, r.effective_db], 1e-6)
    assert got["warnings"] == ref.warnings


def test_probe_signal_equal():
    from phonon import probe
    _close(core.probe_make(), probe.make_probe(), 1e-12)


@pytest.mark.filterwarnings("ignore::RuntimeWarning")       # nan SIR of a band the old sweep missed
@pytest.mark.parametrize("rec", _PROBE_RECORDINGS)
def test_probe_analyze_equal(rec):
    from phonon import audio_io, probe
    path = Path(__file__).resolve().parents[2] / rec
    if not path.exists():
        pytest.skip(f"{rec} not here (out/ is not in git)")
    x, _ = audio_io.load_recording(path)
    x = x[: 48000 * 20]
    _same_probe(core.probe_analyze(x.tolist()), probe.analyze(x))


def test_probe_analyze_simulated_room():
    """A probe through a simulated echoing room with a clock error: same report."""
    from phonon import channel, probe
    rng = np.random.default_rng(5)
    x = np.concatenate([np.zeros(30000), probe.make_probe(), np.zeros(20000)])
    model = channel.ChannelModel("room", echoes=((0.012, 0.4), (0.045, 0.2)), clock_ppm=30.0)
    y = channel.simulate(x, model, 48000, 25.0, rng)
    _same_probe(core.probe_analyze(y.tolist()), probe.analyze(y))


# --- classic SSTV (core sstv.rs vs phonon/sstv.py) ----------------------------------

_SSTV_CARD = Path(__file__).resolve().parents[2] / "samples" / "test_card.png"


def test_sstv_mode_table():
    from phonon import sstv
    ours = core.sstv_modes()
    assert [m[0] for m in ours] == list(sstv.MODES)
    for key, name, family, vis, w, h, sec in ours:
        m = sstv.MODES[key]
        assert (name, family, vis, w, h) == (m.name, m.family, m.vis, m.width, m.height)
        assert abs(sec - m.seconds) < 1e-9


@pytest.mark.parametrize("key", ["robot-36", "martin-m4", "scottie-s2", "pd-50", "mp-73",
                                 "mr-73", "bw-8", "robot-72", "sc2-60"])
def test_sstv_transmit(key):
    """The same audio from the same pixels: every edge, every phase (float32)."""
    from phonon import sstv
    m = sstv.MODES[key]
    rgb = sstv._fit(_SSTV_CARD, m)
    ref = sstv.transmit(_SSTV_CARD, m)
    ours = np.array(core.sstv_transmit(rgb.tobytes(), key), np.float32)
    assert len(ours) == len(ref)
    assert np.max(np.abs(ours - ref)) < 1e-5


@pytest.mark.parametrize("key,snr,vis", [("robot-36", None, True), ("robot-36", 12, True),
                                          ("martin-m2", 20, True), ("pd-50", 15, True),
                                          ("robot-36", 20, False)])
def test_sstv_receive(key, snr, vis):
    """The core's receiver == the reference on the same audio: mode, timing, tuning,
    SNR and the picture (float sums in another order: a level or two on a few pixels)."""
    from phonon import sstv
    m = sstv.MODES[key]
    x = sstv.transmit(_SSTV_CARD, m, vis=vis).astype(np.float64)
    if snr is not None:
        rng = np.random.default_rng(5)
        x = x + rng.normal(0, np.sqrt(np.mean(x ** 2) / 10 ** (snr / 10) * 8), len(x))
    if not vis:
        x = x[2 * 48000:]
    else:
        x = np.concatenate([np.zeros(12000), x])
    ref = sstv.receive(x)
    ours = core.sstv_receive(x.tolist(), 48000)
    assert len(ours) == len(ref) == 1
    k, rgb, start, v, off, ppm, syncs, rows, snr_db, notes = ours[0]
    p = ref[0]
    assert (k, v, rows, syncs) == (p.mode.key, p.vis, p.rows, p.syncs)
    assert abs(start - p.start_s) < 1e-6 and abs(off - p.offset_hz) < 1e-6
    assert abs(ppm - p.clock_ppm) < 0.01 and abs(snr_db - p.snr_db) < 1e-6
    img = np.frombuffer(rgb, np.uint8).reshape(p.image.shape).astype(int)
    diff = np.abs(img - p.image.astype(int))
    assert diff.max() <= 2 and diff.mean() < 0.01


# (no-VIS case with a little noise: lines in exact digital silence have a random phase,
# which two implementations draw differently)
@pytest.mark.parametrize("key,snr,vis", [("robot-36", 15, True), ("scottie-s2", None, True),
                                          ("robot-36", 40, False)])
def test_sstv_live(key, snr, vis):
    """sstv.LiveReceiver in Rust == the reference fed the same 100 ms pieces: the same
    events (start, every progress step, done) with the same rows, and the same pictures
    (float sums in another order: a level or two on a few pixels)."""
    from phonon import sstv
    x = sstv.transmit(_SSTV_CARD, key, vis=vis).astype(np.float64)
    p_sig = np.mean(x ** 2)
    if not vis:
        x = x[3 * 48000:]
    x = np.concatenate([np.zeros(30000), x, np.zeros(3 * 48000)])
    if snr is not None:                 # over the silence too
        rng = np.random.default_rng(6)
        x = x + rng.normal(0, np.sqrt(p_sig / 10 ** (snr / 10) * 8), len(x))
    # 16-bit audio, as the apps give it (microphone, WAV): the core keeps the live SSTV
    # buffer as i16 (sstv.rs to_i16), so a float64 input would be rounded on its side only
    # and the two receivers would not see the same samples. Same rounding as to_i16.
    x = np.clip(np.round(x * 32768.0), -32768, 32767) / 32768.0
    rx = sstv.LiveReceiver()
    ref = []
    for i in range(0, len(x), 4800):
        rx.feed(x[i:i + 4800])
        ref += rx.take_events()
    rx.flush()
    ref += rx.take_events()
    ours = core.sstv_live(x.tolist(), 4800)
    assert [(k, p.mode.key, p.rows, p.vis) for k, p in ref] == [(o[0], o[1], o[3], o[7]) for o in ours]
    assert ref[-1][0] == "done"
    for (k, p), o in zip(ref, ours):
        img = np.frombuffer(o[2], np.uint8).reshape(p.image.shape).astype(int)
        diff = np.abs(img - p.image.astype(int))
        assert diff.max() <= 2 and diff.mean() < 0.01, k
        assert abs(o[5] - p.clock_ppm) < 0.01 and abs(o[6] - p.offset_hz) < 1e-6
        if np.isfinite(p.snr_db):
            assert abs(o[4] - p.snr_db) < 1e-6


@pytest.mark.parametrize("modem", ["air-jscc-h16-ml", "air-jscc-c16-ml"])
def test_jscc_transmit_and_receive(modem, monkeypatch):
    """Neural modems (phonon/jscc.py vs jscc.rs): the same signal from the same values, and
    after a simulated room the core's receiver builds the same decoder input as the
    reference's (the networks are not compared here: nets.rs is checked against
    onnxruntime in its own test)."""
    from phonon import channel, jscc
    w, h = 320, 240
    rng = np.random.default_rng(4)
    v = jscc.values_from_latent(rng.normal(size=(16, h // 16, w // 16)).astype(np.float32))
    x, _ = jscc.transmit(v, w, h, modem)
    xr = np.array(core.jscc_transmit(modem, v.real.tolist(), v.imag.tolist(), w, h))
    assert len(xr) == len(x) and np.max(np.abs(xr - x)) < 1e-9
    y = channel.simulate(channel.clock_offset(x, 30.0), channel.MODELS["ideal"], 48000, snr_db=30,
                         rng=np.random.default_rng(5))
    seen = {}
    def decoder(m, inp):
        seen["inp"] = inp
        return np.full((3, h, w), 0.5, np.float32)
    monkeypatch.setattr(jscc, "DECODER", decoder)
    from phonon import pipeline
    assert pipeline.receive(y).ok
    got = np.array(core.jscc_decoder_input(y.tolist()), np.float32)
    ref = seen["inp"].ravel()
    assert got.shape == ref.shape
    n = 16 * (h // 16) * (w // 16)                     # the values (re, im); then log10 reliability
    assert np.max(np.abs(got[:n] - ref[:n])) < 1e-3
    assert np.max(np.abs(got[n:] - ref[n:])) < 1e-3
