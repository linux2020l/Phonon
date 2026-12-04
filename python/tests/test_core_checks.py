"""The core against well-tested libraries and its generated files (DECISIONS I4: the Python
twin of the protocol is gone, tag python-reference-last; these checks never compare the
core with another implementation of ours, only with the spec's formats built here from
libsodium (PyNaCl) and Pillow):

- tables.rs and table.json are what their generators make now;
- the "Np" size limits give Pillow's thumbnail size, within the header's caps;
- sealed files (PROTOCOL 11): the same bytes as Argon2id + XChaCha20-Poly1305 from
  libsodium, both ways; wrong passphrase, a changed byte and a refused cost refused;
- signatures (PROTOCOL 11): the same bytes as an Ed25519 signature from libsodium over the
  signed format; verify's statuses; key file, line and fingerprint (BLAKE2b-64);
- compact_ogg as voice.py (the PC's voice recorder).

Skipped when the core's Python module is not built (from core/: maturin develop
--release -m phonon-py/Cargo.toml, into this venv)."""
import base64
import json
import math
import unicodedata
from pathlib import Path

import numpy as np
import pytest

core = pytest.importorskip("phonon_core")

ROOT = Path(__file__).resolve().parents[2]


def _load(path: Path, name: str):
    import importlib.util
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def test_core_tables_are_up_to_date():
    """core/phonon-core/src/tables.rs = what core/make_filter_tables.py makes now (a changed
    filter design must be regenerated for the core)."""
    mt = _load(ROOT / "core" / "make_filter_tables.py", "make_filter_tables")
    assert mt.OUT.read_text(encoding="utf-8") == mt.render()


def test_modem_table_current():
    """core/phonon-jni/src/table.json is what make_modem_table.py writes now."""
    mt = _load(ROOT / "core" / "phonon-jni" / "make_modem_table.py", "make_modem_table")
    assert json.loads(mt.OUT.read_text(encoding="utf-8")) == json.loads(json.dumps(mt.table())), \
        "run: python ../core/phonon-jni/make_modem_table.py"


# --- picture sizes -----------------------------------------------------------------------

MAX_SIDE, MAX_PIXELS = 8192, 1 << 25      # PROTOCOL 16: what a header can carry


def _limit_box(size, box):
    """The size limit turned to the picture's orientation, then capped by the header
    (each side <= MAX_SIDE, width x height <= MAX_PIXELS: the largest size that fits)."""
    if (size[1] > size[0]) != (box[1] > box[0]):
        box = (box[1], box[0])
    bx, by = min(box[0], MAX_SIDE), min(box[1], MAX_SIDE)
    w, h = size
    s = min(1.0, bx / w, by / h)
    if w * h * s * s > MAX_PIXELS:
        k = math.sqrt(MAX_PIXELS / (w * h))
        bx, by = max(1, math.floor(w * k)), max(1, math.floor(h * k))
    return bx, by


def test_size_presets_give_pillows_thumbnail():
    """Every "Np" size limit and "original" in the core give the size Pillow's thumbnail
    gives for the same box, up to 8K and pictures larger than a header can carry."""
    from PIL import Image
    got = json.loads(core.app_call("size_presets"))
    assert got["default"] in [s["name"] for s in got["sizes"]]
    boxes = [tuple(s["box"]) for s in got["sizes"]]
    for size in [(640, 480), (1920, 1080), (1080, 2400), (8160, 6120), (20000, 100), (100, 20000), (9000, 9000)]:
        img = Image.new("RGB", size)
        for box in boxes:
            t = img.copy()
            t.thumbnail(_limit_box(size, box))
            assert core.picture_plan(size, box, "whole")[0] == t.size, (size, box)
            assert t.size[0] <= MAX_SIDE and t.size[1] <= MAX_SIDE and t.size[0] * t.size[1] <= MAX_PIXELS


# --- sealed files (PROTOCOL 11), built here from libsodium --------------------------------

_OPS, _MEM_LOG2 = 1, 13                   # a fast KDF for tests (the format carries the cost)


def _seal(plain: bytes, pw: str, salt: bytes, nonce: bytes, ops=_OPS, mem_log2=_MEM_LOG2) -> bytes:
    """magic 0x81, kdf 1 (Argon2id), ops, mem_log2, salt 16, nonce 24, then XChaCha20-
    Poly1305 of the plain bytes with the 44-byte head as AAD; key = Argon2id(NFC UTF-8
    passphrase, salt, ops, 2^mem_log2), 32 bytes."""
    from nacl import bindings, pwhash
    key = pwhash.argon2id.kdf(32, unicodedata.normalize("NFC", pw).encode("utf-8"), salt,
                              opslimit=ops, memlimit=1 << mem_log2)
    head = bytes([0x81, 1, ops, mem_log2]) + salt + nonce
    return head + bindings.crypto_aead_xchacha20poly1305_ietf_encrypt(plain, head, nonce, key)


def _open(blob: bytes, pw: str) -> bytes:
    from nacl import bindings, pwhash
    salt, nonce = blob[4:20], blob[20:44]
    key = pwhash.argon2id.kdf(32, unicodedata.normalize("NFC", pw).encode("utf-8"), salt,
                              opslimit=blob[2], memlimit=1 << blob[3])
    return bindings.crypto_aead_xchacha20poly1305_ietf_decrypt(blob[44:], blob[:44], nonce, key)


def test_crypto_both_ways():
    """The core seals the same bytes as libsodium from the same salt / nonce, and each side
    opens what the other sealed; wrong passphrase, changed bytes and a refused cost are
    refused; a decomposed passphrase opens what the composed one sealed (NFC)."""
    rng = np.random.default_rng(3)
    for plain, pw in [(b"", "x"), (b"hello", "Reyni"), (rng.bytes(5000), "páss"),
                      (b"abc", "Иван")]:
        salt, nonce = rng.bytes(16), rng.bytes(24)
        ref = _seal(plain, pw, salt, nonce)
        assert core.crypto_seal(plain, pw, _OPS, _MEM_LOG2, salt, nonce) == ref
        assert core.crypto_open(ref, pw) == plain
        assert _open(core.crypto_seal(plain, pw, _OPS, _MEM_LOG2, rng.bytes(16), rng.bytes(24)), pw) == plain
        with pytest.raises(ValueError, match="wrong"):
            core.crypto_open(ref, pw + "!")
        bad = bytearray(ref)
        bad[-1] ^= 1
        with pytest.raises(ValueError, match="wrong"):
            core.crypto_open(bytes(bad), pw)
    s = _seal(b"x", "páss", rng.bytes(16), rng.bytes(24))
    assert core.crypto_open(s, "páss") == b"x"
    cost = bytearray(s)
    cost[3] = 40                          # 2^40 bytes of memory: refused before any work
    with pytest.raises(ValueError, match="refused"):
        core.crypto_open(bytes(cost), "páss")


# --- signatures (PROTOCOL 11), built here from libsodium ----------------------------------

def _sign(data: bytes, call: str, seed: bytes, when: int) -> bytes:
    """magic 0x83, time (4 bytes, big-endian), N, callsign (N bytes), public key 32, the
    data, then the Ed25519 signature (64) over every byte before it."""
    from nacl import signing as nsign
    key = nsign.SigningKey(seed)
    c = call.upper().encode("ascii")
    body = bytes([0x83]) + when.to_bytes(4, "big") + bytes([len(c)]) + c + bytes(key.verify_key) + data
    return body + key.sign(body).signature


def _fingerprint(public_key: bytes) -> str:
    """16 hex digits in 4 groups: BLAKE2b with an 8-byte digest of the key."""
    from nacl import encoding, hash as nhash
    h = nhash.blake2b(public_key, digest_size=8, encoder=encoding.RawEncoder).hex()
    return " ".join(h[i:i + 4] for i in range(0, 16, 4)).upper()


def test_signing_equal_to_libsodium():
    """The same signed bytes from the same key and time; verify reads callsign, key, time,
    fingerprint and the trust status (trusted / unknown / mismatch / invalid); the key
    file, its trusted-keys line and the fingerprint."""
    from nacl import signing as nsign
    rng = np.random.default_rng(4)
    for call, data, when in [("UR0TEST", b"Image", 1764115200), ("ab1cd/p", rng.bytes(3000), 0),
                             ("X", b"", 4_000_000_000)]:
        seed = rng.bytes(32)
        pub = bytes(nsign.SigningKey(seed).verify_key)
        ref = _sign(data, call, seed, when)
        assert core.sign_blob(data, call, seed, when) == ref
        line = f"{call.upper()} {base64.b64encode(pub).decode()}"
        other = f"UR0OTHER {base64.b64encode(rng.bytes(32)).decode()}"
        trusted = f"# keys\n{line}\n{other}  # a comment\n"
        bad = bytearray(ref)
        bad[len(bad) // 2] ^= 4
        impostor = _sign(data, call, rng.bytes(32), when)
        for blob, ring, status, valid in [(ref, trusted, "trusted", True), (ref, other, "unknown", True),
                                          (impostor, trusted, "mismatch", True), (bytes(bad), trusted, "invalid", False)]:
            got = core.verify_blob(blob, ring)
            if valid:
                assert got[0] == data             # (a changed byte may sit in the data)
            assert got[1] == call.upper() and got[3] is valid and got[7] == status, (call, status, got[1:8])
            if blob is ref:
                assert (got[2], got[4], got[6]) == (pub, when, _fingerprint(pub))
        file_text, key_line, fp = core.signer_texts(call, seed)
        assert (key_line, fp) == (line, _fingerprint(pub))
        assert file_text == f"{call.upper()}\n{base64.b64encode(seed).decode()}\n"


# --- voice -----------------------------------------------------------------------------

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
