"""Optional passphrase encryption of a whole object (a file, text, voice or picture).

ILLEGAL ON AMATEUR BANDS (and restricted elsewhere): off by default, the user must
choose it. Legal uses: acoustic, cable, and bands whose rules allow it.

What is protected: everything inside the wrapped file (filedata.wrap: the name, the
flags (picture / text / voice), the size, the content). What stays visible: that a
sealed object is being sent, its approximate size (number of blocks) and the
modem settings in the segment headers.

How (libsodium via PyNaCl; no cryptography of our own):

1. Key: Argon2id(passphrase, salt), 32 bytes. Argon2id is memory-hard: every
   guess of the passphrase costs KDF_MEM bytes of RAM and KDF_OPS passes over it,
   which makes guessing on graphics cards expensive. The salt is random per
   message, so every message has its own key (a precomputed table is useless).
   The cost is stored in the blob, so a later version can raise it.
2. Cipher: XChaCha20-Poly1305 (AEAD) with a random 24-byte nonce. It encrypts and
   authenticates: a wrong passphrase or ANY changed bit is detected (WrongPassphrase),
   nothing half-decrypted is ever shown. The 44 bytes before the ciphertext are
   the associated data, so the cost fields and the salt cannot be changed either.

Sealed format (version 1):

    offset  size  field
    0       1     magic        0x81 (bit 7 = sealed; a plain wrapped file starts
                               with its own version, 1)
    1       1     kdf          1 = Argon2id (libsodium crypto_pwhash, v1.3)
    2       1     ops          Argon2 passes (opslimit)
    3       1     mem_log2     memory = 2^mem_log2 bytes (memlimit)
    4       16    salt
    20      24    nonce
    44      n+16  XChaCha20-Poly1305 ciphertext of the wrapped file + 16-byte tag
                  (AAD = bytes 0..43)

Overhead: 60 bytes. The passphrase is Unicode-normalized (NFC) and UTF-8 encoded,
so the same visible passphrase gives the same key on every keyboard.
"""

from __future__ import annotations

import os
import unicodedata

from nacl import bindings, exceptions, pwhash

MAGIC = 0x81
KDF_ARGON2ID = 1
KDF_OPS = 3                     # libsodium "moderate" passes
KDF_MEM_LOG2 = 26               # 64 MiB (libsodium "interactive" memory)
# A receiver refuses costs above these: a forged or hostile blob must not make a phone
# allocate more than the transmitter's own 64 MiB or run Argon2 for long (16 / 2^28
# until 2026-12-02, DECISIONS E3).
MAX_OPS = 8
MAX_MEM_LOG2 = 26               # 64 MiB
SALT_SIZE = pwhash.argon2id.SALTBYTES                                      # 16
NONCE_SIZE = bindings.crypto_aead_xchacha20poly1305_ietf_NPUBBYTES        # 24
TAG_SIZE = bindings.crypto_aead_xchacha20poly1305_ietf_ABYTES             # 16
HEADER_SIZE = 4 + SALT_SIZE + NONCE_SIZE                                  # 44
OVERHEAD = HEADER_SIZE + TAG_SIZE                                         # 60


class WrongPassphrase(ValueError):
    """The passphrase is wrong, or the sealed bytes were changed."""


class NeedPassphrase(ValueError):
    """The object is sealed and no passphrase was given."""


def is_sealed(blob: bytes) -> bool:
    return len(blob) > 0 and blob[0] == MAGIC


def _key(passphrase: str, salt: bytes, ops: int, mem_log2: int) -> bytes:
    pw = unicodedata.normalize("NFC", passphrase).encode("utf-8")
    return pwhash.argon2id.kdf(32, pw, salt, opslimit=ops, memlimit=1 << mem_log2)


def seal(plain: bytes, passphrase: str, *, ops: int = KDF_OPS, mem_log2: int = KDF_MEM_LOG2,
         salt: bytes | None = None, nonce: bytes | None = None) -> bytes:
    """Encrypt plain with the passphrase. salt / nonce: only for test vectors
    (random by default: never reuse them)."""
    if not passphrase:
        raise ValueError("empty passphrase")
    salt = os.urandom(SALT_SIZE) if salt is None else salt
    nonce = os.urandom(NONCE_SIZE) if nonce is None else nonce
    head = bytes([MAGIC, KDF_ARGON2ID, ops, mem_log2]) + salt + nonce
    ct = bindings.crypto_aead_xchacha20poly1305_ietf_encrypt(
        plain, head, nonce, _key(passphrase, salt, ops, mem_log2))
    return head + ct


def open_sealed(blob: bytes, passphrase: str) -> bytes:
    """Decrypt a sealed blob. Raises WrongPassphrase (wrong passphrase / changed
    bytes) or ValueError (not a sealed blob, unknown version, refused cost)."""
    if len(blob) < OVERHEAD or blob[0] != MAGIC:
        raise ValueError("not a sealed object")
    kdf, ops, mem_log2 = blob[1], blob[2], blob[3]
    if kdf != KDF_ARGON2ID:
        raise ValueError(f"unknown key derivation {kdf} (update the program)")
    if not (1 <= ops <= MAX_OPS and 13 <= mem_log2 <= MAX_MEM_LOG2):
        raise ValueError(f"refused key derivation cost (ops {ops}, 2^{mem_log2} bytes)")
    salt = blob[4:4 + SALT_SIZE]
    nonce = blob[4 + SALT_SIZE:HEADER_SIZE]
    try:
        return bindings.crypto_aead_xchacha20poly1305_ietf_decrypt(
            blob[HEADER_SIZE:], blob[:HEADER_SIZE], nonce, _key(passphrase, salt, ops, mem_log2))
    except exceptions.CryptoError:
        raise WrongPassphrase("wrong passphrase, or the data was changed") from None
