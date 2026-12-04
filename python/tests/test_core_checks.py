"""What stays of the core-vs-Python comparison (the rest went with DECISIONS I4 step 3a;
tag python-reference-last): generated files are current, and the core agrees with
well-tested libraries and with the Python tools that still make or read its data.

- tables.rs and table.json are what their generators make now;
- the "Np" size table and the sent size equal Pillow's thumbnail;
- crypto and signatures: the same bytes as libsodium (PyNaCl) through crypto.py /
  signing.py, both ways; the file format's seal / sign / unwrap as filedata.py;
- compact_ogg as voice.py.

Skipped when the core's Python module is not built (from core/: maturin develop
--release -m phonon-py/Cargo.toml, into this venv)."""
import json
from pathlib import Path

import numpy as np
import pytest

core = pytest.importorskip("phonon_core")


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

def test_modem_table_current():
    """core/phonon-jni/src/table.json is what make_modem_table.py writes now."""
    import importlib.util
    path = Path(__file__).parents[2] / "core/phonon-jni/make_modem_table.py"
    spec = importlib.util.spec_from_file_location("make_modem_table", path)
    mt = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mt)
    assert json.loads(mt.OUT.read_text(encoding="utf-8")) == json.loads(json.dumps(mt.table())), \
        "run: python ../core/phonon-jni/make_modem_table.py"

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
