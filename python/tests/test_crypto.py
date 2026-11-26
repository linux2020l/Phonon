"""Passphrase encryption (imgsound/crypto.py) and sealed files (filedata)."""
import numpy as np
import pytest

from imgsound import crypto, filedata, packets, pipeline

# Low KDF cost for the tests (the format allows it; real messages use the defaults).
FAST = dict(ops=1, mem_log2=13)

# Computed by running crypto.seal (libsodium) with these fixed inputs, 2026-11-26;
# a port must produce the same bytes (Argon2id v1.3 + XChaCha20-Poly1305 IETF).
VECTOR_PLAIN = b"Image Over Sound test vector"
VECTOR_PASS = "Reyni"
VECTOR_SALT = bytes(range(16))
VECTOR_NONCE = bytes(range(100, 124))
VECTOR_HEX = "8101010d000102030405060708090a0b0c0d0e0f6465666768696a6b6c6d6e6f707172737475767778797a7b3e4db5f59bf54c0b62711e29d47a574324d4fb0b2720285dfffd72b6e39d683a8c49850d0ecbeb014c051acd"


def test_vector():
    b = crypto.seal(VECTOR_PLAIN, VECTOR_PASS, salt=VECTOR_SALT, nonce=VECTOR_NONCE, **FAST)
    assert b.hex() == VECTOR_HEX
    assert crypto.open_sealed(bytes.fromhex(VECTOR_HEX), VECTOR_PASS) == VECTOR_PLAIN


def test_round_trip_and_overhead():
    plain = bytes(range(256)) * 40
    b = crypto.seal(plain, "correct horse", **FAST)
    assert len(b) == len(plain) + crypto.OVERHEAD == len(plain) + 60
    assert crypto.is_sealed(b)
    assert crypto.open_sealed(b, "correct horse") == plain


def test_default_cost_round_trip():
    b = crypto.seal(b"x", "pw")
    assert (b[2], b[3]) == (crypto.KDF_OPS, crypto.KDF_MEM_LOG2)
    assert crypto.open_sealed(b, "pw") == b"x"


def test_random_salt_and_nonce():
    a, b = crypto.seal(b"same", "pw", **FAST), crypto.seal(b"same", "pw", **FAST)
    assert a != b and a[4:44] != b[4:44]


def test_wrong_passphrase():
    b = crypto.seal(b"secret", "pw1", **FAST)
    with pytest.raises(crypto.WrongPassphrase):
        crypto.open_sealed(b, "pw2")


@pytest.mark.parametrize("pos", [4, 20, 44, -1])   # salt, nonce, ciphertext, tag
def test_any_changed_byte_is_detected(pos):
    b = bytearray(crypto.seal(b"secret message", "pw", **FAST))
    b[pos] ^= 1
    with pytest.raises(crypto.WrongPassphrase):
        crypto.open_sealed(bytes(b), "pw")


def test_cost_fields_are_authenticated_and_bounded():
    b = bytearray(crypto.seal(b"m", "pw", **FAST))
    b[2] += 1                                   # another (valid) ops: other key, AAD differs
    with pytest.raises(crypto.WrongPassphrase):
        crypto.open_sealed(bytes(b), "pw")
    b[3] = 40                                   # 1 TB of memory: refused before any work
    with pytest.raises(ValueError, match="refused"):
        crypto.open_sealed(bytes(b), "pw")


def test_unicode_passphrase_is_normalized():
    composed, decomposed = "їжак", "їжак"  # ї as one / two code points
    b = crypto.seal(b"m", composed, **FAST)
    assert crypto.open_sealed(b, decomposed) == b"m"


def test_empty_passphrase_refused():
    with pytest.raises(ValueError):
        crypto.seal(b"m", "")


def test_not_sealed():
    with pytest.raises(ValueError, match="not a sealed"):
        crypto.open_sealed(filedata.wrap(b"plain", "a.txt"), "pw")


# --- sealed files -----------------------------------------------------------------

@pytest.fixture
def fast_kdf(monkeypatch):
    # seal() took its default cost at import time: patch it there
    monkeypatch.setattr(crypto.seal, "__kwdefaults__", {**crypto.seal.__kwdefaults__, **FAST})


@pytest.mark.parametrize("kind", ["file", "text", "voice", "image"])
def test_sealed_file_kinds(kind, fast_kdf):
    p = pipeline.ProtocolParams(modem="air-16qam")
    data = bytes(np.random.default_rng(1).integers(0, 256, 5000, dtype=np.uint8))
    if kind == "text":
        layout, objs = filedata.encode_text("Привіт, Reyni", p, passphrase="pw")
    elif kind == "voice":
        layout, objs = filedata.encode_voice(data, p, name="v.opus", passphrase="pw")
    elif kind == "image":
        layout, objs = filedata.encode_image(data, p, passphrase="pw")
    else:
        layout, objs = filedata.encode(data, "report.pdf", p, passphrase="pw")
    objects = dict(enumerate(objs))
    assert filedata.is_sealed(objects[0])
    assert filedata.peek(objects[0]) is None            # name and size are hidden
    assert b"report" not in b"".join(objs)
    with pytest.raises(crypto.NeedPassphrase):
        filedata.decode(layout, objects)
    with pytest.raises(crypto.WrongPassphrase):
        filedata.decode(layout, objects, "wrong")
    f = filedata.decode(layout, objects, "pw")          # the objects survive a wrong try
    assert f.sealed and f.crc_ok
    assert (f.text, f.voice, f.image) == (kind == "text", kind == "voice", kind == "image")
    if kind == "text":
        assert f.message == "Привіт, Reyni"
    else:
        assert f.data == data


def test_plain_file_not_sealed():
    p = pipeline.ProtocolParams(modem="air-16qam")
    layout, objs = filedata.encode(b"hello", "a.txt", p)
    assert not filedata.is_sealed(objs[0])
    f = filedata.decode(layout, dict(enumerate(objs)), "ignored")
    assert not f.sealed and f.data == b"hello"


def test_sealed_over_the_protocol(fast_kdf):
    """Through modulation and the receiver: a sealed text arrives and opens."""
    p = pipeline.ProtocolParams(modem="air-16qam")
    layout, objs = filedata.encode_text("meet at noon", p, passphrase="pw")
    rx = pipeline.receive(pipeline.transmit_objects(objs, layout, codec=packets.CODEC_FILE, params=p))
    assert filedata.is_file(rx.layout)
    f = filedata.decode(rx.layout, rx.objects, "pw")
    assert f.sealed and f.message == "meet at noon"
