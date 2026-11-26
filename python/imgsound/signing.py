"""Digital signatures (Ed25519): who sent it, and that nothing was changed.

LEGAL ON AMATEUR BANDS: the content stays readable to everyone (unlike
crypto.py); the signature only proves that the owner of a key sent exactly
these bytes. The callsign itself travels in the clear, as the rules require; the
signature makes it hard to fake (anyone can SAY a callsign).

Keys: one Ed25519 key pair per station, made once (`keys.py new CALLSIGN`) and
kept OUTSIDE the project (`%USERPROFILE%\\.imgsound\\signing_key`, the app's private
storage). The public key is shared (a website, a QR code, read out over the air
as its fingerprint); a receiver keeps the keys it trusts in `trusted_keys.txt`.

Signed format (version 2, since 2026-11-26), wrapping the wrapped file (filedata.wrap):

    offset  size  field
    0       1     magic        0x83 (sealed is 0x81, a plain file starts with 1)
    1       4     time         signing time, seconds since 1970-01-01 UTC (sender's clock)
    5       1     N            callsign length, 1..MAX_CALLSIGN
    6       N     callsign     ASCII: A-Z 0-9 / -
    6+N     32    public key   Ed25519 (so an unknown signer still shows a fingerprint)
    38+N    ...   the wrapped file, readable
    end-64  64    signature    Ed25519 over every byte before it

Overhead: 102 + N bytes. The time is signed: a message recorded and sent again later (a
replay) shows when it was really signed. Version 1 (magic 0x82) had no time.
Signed and encrypted: the signed bytes are sealed
(crypto.seal(signed)): the signer is then hidden as well.

Trust (verify): "trusted" (the callsign's key is in the list), "unknown" (a valid
signature, the key is not in the list: compare the fingerprint), "mismatch" (the
list has ANOTHER key for this callsign: someone else may be using it), "invalid"
(changed bytes, or a forged signature).
"""

from __future__ import annotations

import base64
import os
import re
from dataclasses import dataclass
from pathlib import Path

from nacl import encoding, exceptions, hash as nhash, signing

MAGIC = 0x83            # signed v2 (v1 = 0x82, without the time, retired 2026-11-26)
MAX_CALLSIGN = 16
KEY_SIZE = 32
SIG_SIZE = 64
_HEAD = 5                       # magic + time
_CALL = re.compile(r"^[A-Z0-9/\-]{1,16}$")


def home() -> Path:
    """Where keys live: never inside the project (IMGSOUND_HOME for tests)."""
    return Path(os.environ.get("IMGSOUND_HOME") or Path.home() / ".imgsound")


def clean_callsign(callsign: str) -> str:
    c = callsign.strip().upper()
    if not _CALL.match(c):
        raise ValueError(f"callsign {callsign!r}: 1-{MAX_CALLSIGN} of A-Z 0-9 / -")
    return c


def fingerprint(public_key: bytes) -> str:
    """16 hex digits in 4 groups (BLAKE2b-64 of the key): short enough to read out."""
    h = nhash.blake2b(bytes(public_key), digest_size=8, encoder=encoding.RawEncoder).hex()
    return " ".join(h[i:i + 4] for i in range(0, 16, 4)).upper()


def key_text(public_key: bytes) -> str:
    return base64.b64encode(bytes(public_key)).decode()


@dataclass(frozen=True)
class Signer:
    callsign: str
    key: signing.SigningKey

    @property
    def public_key(self) -> bytes:
        return bytes(self.key.verify_key)

    @classmethod
    def new(cls, callsign: str) -> "Signer":
        return cls(clean_callsign(callsign), signing.SigningKey.generate())

    def line(self) -> str:
        """'CALLSIGN KEY' for a receiver's trusted_keys.txt."""
        return f"{self.callsign} {key_text(self.public_key)}"

    # --- the key file: "CALLSIGN\nbase64(seed)\n" -----------------------------
    def save(self, path: Path | None = None) -> Path:
        path = path or home() / "signing_key"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"{self.callsign}\n{base64.b64encode(bytes(self.key)).decode()}\n",
                        encoding="ascii")
        return path

    @classmethod
    def load(cls, path: Path | None = None) -> "Signer":
        path = path or home() / "signing_key"
        call, seed = path.read_text(encoding="ascii").split()
        return cls(clean_callsign(call), signing.SigningKey(base64.b64decode(seed)))


def is_signed(blob: bytes | None) -> bool:
    return bool(blob) and blob[0] == MAGIC


def sign(wrapped: bytes, signer: Signer, when: int | None = None) -> bytes:
    """when: signing time (Unix seconds); now by default (fixed only for test vectors)."""
    import time
    when = int(time.time()) if when is None else int(when)
    call = signer.callsign.encode("ascii")
    head = bytes([MAGIC]) + when.to_bytes(4, "big") + bytes([len(call)]) + call + signer.public_key
    body = head + wrapped
    return body + signer.key.sign(body).signature


def inner_offset(blob: bytes) -> int:
    """Where the wrapped file starts inside a signed blob (peek at its name)."""
    return _HEAD + 1 + blob[_HEAD] + KEY_SIZE


@dataclass(frozen=True)
class Signature:
    callsign: str
    public_key: bytes
    valid: bool               # the bytes are exactly what this key signed
    time: int = 0             # signing time (Unix seconds, the sender's clock; signed)

    @property
    def when(self) -> str:
        import time as _t
        return _t.strftime("%Y-%m-%d %H:%M UTC", _t.gmtime(self.time))

    @property
    def fingerprint(self) -> str:
        return fingerprint(self.public_key)


def verify(blob: bytes) -> tuple[bytes, Signature]:
    """(the wrapped file, its signature). Raises ValueError if not a signed blob."""
    if not is_signed(blob) or len(blob) < _HEAD + 2 + KEY_SIZE + SIG_SIZE:
        raise ValueError("not a signed object")
    when = int.from_bytes(blob[1:_HEAD], "big")
    n = blob[_HEAD]
    c0 = _HEAD + 1
    if not 1 <= n <= MAX_CALLSIGN or len(blob) < c0 + n + KEY_SIZE + SIG_SIZE:
        raise ValueError("damaged signed object")
    call = blob[c0:c0 + n].decode("ascii", errors="replace")
    pk = blob[c0 + n:c0 + n + KEY_SIZE]
    body, sig = blob[:-SIG_SIZE], blob[-SIG_SIZE:]
    try:
        signing.VerifyKey(pk).verify(body, sig)
        valid = True
    except (exceptions.BadSignatureError, exceptions.ValueError, ValueError):
        valid = False
    return body[c0 + n + KEY_SIZE:], Signature(call, bytes(pk), valid, when)


# --- trusted keys --------------------------------------------------------------------

class KeyRing:
    """Callsign -> trusted public keys, in a text file of 'CALLSIGN KEY' lines
    (# comments allowed)."""

    def __init__(self, path: Path | None = None):
        self.path = path or home() / "trusted_keys.txt"
        self.keys: dict[str, set[bytes]] = {}
        if self.path.exists():
            for line in self.path.read_text(encoding="utf-8").splitlines():
                line = line.split("#", 1)[0].strip()
                if line:
                    self._add(line)

    def _add(self, line: str) -> tuple[str, bytes]:
        call, key = line.split()
        pk = base64.b64decode(key, validate=True)
        if len(pk) != KEY_SIZE:
            raise ValueError("a public key is 32 bytes")
        call = clean_callsign(call)
        self.keys.setdefault(call, set()).add(pk)
        return call, pk

    def trust(self, line: str) -> str:
        """Add 'CALLSIGN KEY' (as printed by keys.py show) and save; returns the callsign."""
        call, pk = self._add(line)
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with self.path.open("a", encoding="utf-8") as f:
            f.write(f"{call} {key_text(pk)}\n")
        return call

    def status(self, sig: Signature) -> str:
        if not sig.valid:
            return "invalid"
        known = self.keys.get(sig.callsign.upper())
        if not known:
            return "unknown"
        return "trusted" if sig.public_key in known else "mismatch"


STATUS_TEXT = {
    "trusted": "signed by {call} at {when}: valid, trusted key",
    "unknown": "signed by {call} at {when}: valid, but the key is not in your list "
               "(fingerprint {fp})",
    "mismatch": "signed as {call} at {when} with ANOTHER key than the one you trust: someone "
                "else may be using this callsign (fingerprint {fp})",
    "invalid": "signature INVALID: the content was changed, or the signature is forged "
               "(claims {call})",
}


def describe(sig: Signature, ring: KeyRing | None = None) -> tuple[str, str]:
    """(status, one line for the user)."""
    st = (ring or KeyRing()).status(sig)
    return st, STATUS_TEXT[st].format(call=sig.callsign, fp=sig.fingerprint, when=sig.when)
