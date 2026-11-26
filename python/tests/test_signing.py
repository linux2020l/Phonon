"""Signatures (imgsound/signing.py) and signed files (filedata)."""
import pytest
from nacl import signing as nsign

from imgsound import crypto, filedata, packets, pipeline, signing

# Computed by running signing.sign (signed v2) with this fixed key and time, 2026-11-26
# (Ed25519 is deterministic); a port must produce the same bytes.
VECTOR_SEED = bytes(range(32))
VECTOR_TIME = 1764115200          # 2025-11-26 00:00 UTC
VECTOR_HEX = "8369264300075552305445535403a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b8496d616765204f76657220536f756e64207369676e656420766563746f728fc29f774a46d7346fc68e96a82cfb0decfab541a8b45502772ebc950fe653b835ec7c8d7f772d43ffd4c344ae52848fb86fc653cdcb9d328da9f88bd1d22302"


@pytest.fixture(autouse=True)
def own_home(tmp_path, monkeypatch):
    monkeypatch.setenv("IMGSOUND_HOME", str(tmp_path / "home"))


def fixed_signer(call="UR0TEST"):
    return signing.Signer(call, nsign.SigningKey(VECTOR_SEED))


def test_vector():
    blob = signing.sign(b"Image Over Sound signed vector", fixed_signer(), when=VECTOR_TIME)
    assert blob.hex() == VECTOR_HEX
    body, sig = signing.verify(bytes.fromhex(VECTOR_HEX))
    assert body == b"Image Over Sound signed vector" and sig.valid and sig.callsign == "UR0TEST"
    assert sig.time == VECTOR_TIME and sig.when == "2025-11-26 00:00 UTC"
    # Independently of signing.verify: the layout of PROTOCOL 11.2 and libsodium itself.
    raw = bytes.fromhex(VECTOR_HEX)
    assert raw[0] == 0x83 and int.from_bytes(raw[1:5], "big") == VECTOR_TIME and raw[5] == 7
    nsign.VerifyKey(raw[13:45]).verify(raw[:-64], raw[-64:])


def test_time_is_signed():
    blob = bytearray(signing.sign(b"msg", fixed_signer(), when=VECTOR_TIME))
    blob[4] ^= 1                                        # a replay claiming another time
    assert not signing.verify(bytes(blob))[1].valid


def test_round_trip_and_overhead():
    s = signing.Signer.new("ur0abc")
    blob = signing.sign(b"x" * 1000, s)
    assert len(blob) == 1000 + 102 + len("UR0ABC")
    body, sig = signing.verify(blob)
    assert body == b"x" * 1000 and sig.valid and sig.callsign == "UR0ABC"
    assert sig.public_key == s.public_key and len(sig.fingerprint) == 19


@pytest.mark.parametrize("pos", [2, 10, 60, -1])     # callsign, key, content, signature
def test_any_change_makes_it_invalid(pos):
    blob = bytearray(signing.sign(b"content of the message", fixed_signer()))
    blob[pos] ^= 1
    try:
        _, sig = signing.verify(bytes(blob))
    except ValueError:
        return                                          # damaged beyond parsing: also refused
    assert not sig.valid


def test_bad_callsign():
    for bad in ("", "UR 0ABC", "А1Б", "X" * 17):
        with pytest.raises(ValueError):
            signing.Signer.new(bad)


def test_key_file_round_trip():
    s = signing.Signer.new("UR0ABC")
    path = s.save()
    assert path.parent == signing.home()
    t = signing.Signer.load()
    assert t.callsign == "UR0ABC" and t.public_key == s.public_key


def test_keyring_statuses():
    me, other = signing.Signer.new("UR0ABC"), signing.Signer.new("UR0ABC")
    ring = signing.KeyRing()
    _, sig = signing.verify(signing.sign(b"m", me))
    assert ring.status(sig) == "unknown"
    assert ring.trust(me.line()) == "UR0ABC"
    assert signing.KeyRing().status(sig) == "trusted"          # saved to the file
    _, fake = signing.verify(signing.sign(b"m", other))
    assert signing.KeyRing().status(fake) == "mismatch"
    st, text = signing.describe(fake)
    assert st == "mismatch" and fake.fingerprint in text


@pytest.mark.parametrize("kind", ["text", "image", "file"])
def test_signed_file_kinds(kind):
    p = pipeline.ProtocolParams(modem="air-16qam")
    s = fixed_signer()
    if kind == "text":
        layout, objs = filedata.encode_text("CQ CQ de UR0TEST", p, signer=s)
    elif kind == "image":
        layout, objs = filedata.encode_image(b"RIFF....WEBP" * 50, p, signer=s)
    else:
        layout, objs = filedata.encode(b"data" * 300, "log.txt", p, signer=s)
    objects = dict(enumerate(objs))
    assert signing.is_signed(objs[0]) and not filedata.is_sealed(objs[0])
    if kind == "file":
        assert filedata.peek(objs[0])[0] == "log.txt"            # readable: not hidden
    f = filedata.decode(layout, objects)
    assert f.signature is not None and f.signature.valid and f.signature.callsign == "UR0TEST"
    assert (f.text, f.image) == (kind == "text", kind == "image")


def test_signed_and_sealed(monkeypatch):
    monkeypatch.setattr(crypto.seal, "__kwdefaults__",
                        {**crypto.seal.__kwdefaults__, "ops": 1, "mem_log2": 13})
    p = pipeline.ProtocolParams(modem="air-16qam")
    layout, objs = filedata.encode_text("secret", p, passphrase="pw", signer=fixed_signer())
    assert filedata.is_sealed(objs[0]) and b"UR0TEST" not in b"".join(objs)   # signer hidden too
    f = filedata.decode(layout, dict(enumerate(objs)), "pw")
    assert f.sealed and f.signature.valid and f.message == "secret"


def test_plain_file_has_no_signature():
    p = pipeline.ProtocolParams(modem="air-16qam")
    layout, objs = filedata.encode(b"hello", "a.txt", p)
    assert filedata.decode(layout, dict(enumerate(objs))).signature is None


def test_signed_over_the_protocol():
    p = pipeline.ProtocolParams(modem="air-16qam")
    layout, objs = filedata.encode_text("73 de UR0TEST", p, signer=fixed_signer())
    rx = pipeline.receive(pipeline.transmit_objects(objs, layout, codec=packets.CODEC_FILE, params=p))
    f = filedata.decode(rx.layout, rx.objects)
    assert f.signature.valid and f.message == "73 de UR0TEST"
