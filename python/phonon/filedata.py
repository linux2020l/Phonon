"""Files and text messages over the same protocol as pictures (codec CODEC_FILE).

The protocol below this layer only moves objects (byte strings) with fountain
codes; a picture is one WebP object or several tiles. A file is the same:

1. The file is WRAPPED: a small prefix (name, size, CRC-32 of the content, flags,
   compression method) followed by the content, compressed when that makes it smaller
   (photos, ZIP, PDF are already compressed and stay as they are).
2. The wrapped bytes are cut into objects of at most MAX_OBJECT_SYMBOLS fountain
   symbols each. Why not one object: decoding the fountain code costs O(K^3);
   K = 2048 takes ~0.2 s on a PC, a 10 MB file in one object (~64 000 symbols)
   would take hours, and the symbol ID (esi) is only 16 bits anyway.
3. The segment header says "file" (Layout mode LAYOUT_FILE, width = number of
   objects), so a receiver knows before any packet arrives.

Wrapped format (version 2 since 2026-11-29, integers big-endian):

    offset  size  field
    0       1     version       2
    1       1     flags         bit 0: 0 (was "zlib" in version 1; now the method byte)
                                bit 1: a text message (UTF-8), shown, not only saved
                                bit 2: a voice message (Ogg/Opus, voice.py): playable
                                bit 3: a picture, shown as the picture: a format the
                                       receiver knows by its signature (WebP today;
                                       only sent this way when signed or sealed, below)
                                bits 4-7: 0 (reserved)
    2       1     method        compression of the content (METHODS): 0 stored,
                                1 zlib (RFC 1950); 2-255 reserved for later methods
                                (LZMA, Zstandard, Brotli, a dictionary for short
                                messages, neural); an unknown one: BadFile "update"
    3       4     size          content size in bytes, before compression
    7       4     crc32         CRC-32 of the content, before compression
    11      1     name_len      N, UTF-8 bytes of the name (<= MAX_NAME_BYTES)
    12      N     name          file name only, no directories (the receiver
                                cleans it again: never trust what came over the air)
    12+N    ...   content

Version 1 (2026-11-25 .. 11-28) is still read: no method byte, flags bit 0 = zlib.

Objects: the wrapped bytes cut into n nearly equal pieces, object i = piece i.

Receiver safety: a received file is never opened or run automatically, its name
is cleaned (safe_name) and an existing file is never overwritten (save).

Sealed (encrypted, crypto.py; NOT allowed on amateur bands, off by default): the
wrapped bytes are sealed as a whole BEFORE they are cut into objects, so the
objects carry crypto.seal(wrapped) instead (first byte 0x81, not a version 1).
The name, the flags and the size are then hidden too. A sealed picture is sent
as a file with bit 3 (codec CODEC_FILE, layout LAYOUT_FILE like any file), so an
eavesdropper cannot tell a picture from a text either.

Signed (signing.py, Ed25519; LEGAL on amateur bands, the content stays readable):
the wrapped bytes are put inside a signed blob (first byte 0x83, the signing time, the callsign
and the public key in the clear, the signature at the end) before sealing / cutting
into objects. Signed and sealed: seal(sign(wrapped)). A signed picture is sent as a
file with bit 3, like a sealed one.
"""

from __future__ import annotations

import re
import struct
import unicodedata
import zlib
from dataclasses import dataclass
from pathlib import Path

from . import crypto, packets, signing
from .image_codec import LAYOUT_FILE, Layout

VERSION = 2
FLAG_ZLIB_V1 = 1                   # version 1 only: the content is zlib (now METHOD_ZLIB)
FLAG_TEXT = 2
FLAG_VOICE = 4
FLAG_IMAGE = 8
MAX_NAME_BYTES = 200
MAX_OBJECT_SYMBOLS = 2048          # fountain symbols per object (see 2. above)
MAX_OBJECTS = 255                  # object number is 8 bits in every packet
TEXT_NAME = "message.txt"
_PREFIX = struct.Struct(">BBBIIB")    # version, flags, method, size, crc32, name_len
_PREFIX_V1 = struct.Struct(">BBIIB")  # version 1: no method byte
# Compression methods (the method byte). A new method = a new number here, a decoder
# in every receiver, and PROTOCOL 11.1; receivers without it say "update".
METHOD_STORED = 0
METHOD_ZLIB = 1
METHODS = {METHOD_STORED: "stored", METHOD_ZLIB: "zlib"}

# Size limits by modem speed (the author's choice, 2026-11-25): bytes ON AIR
# (after compression). Fast modems: warn above 1 MB, refuse above 10 MB; slower
# ones: warn above 100 kB, refuse above 1 MB. "Fast" = air-qpsk and
# up: net >= FAST_KBPS with headers, segments and fountain repair counted
# (air-qpsk 7.8, air-16qam ~19, air-64qam 29.6; room-16qam ~5 is slow).
FAST_KBPS = 7.0
LIMITS_FAST = (1_000_000, 10_000_000)
LIMITS_SLOW = (100_000, 1_000_000)


class FileTooLarge(ValueError):
    pass


class BadFile(ValueError):
    """Received objects that this receiver cannot open as a file: damaged, hostile,
    or a newer format. The ONLY error decode / unwrap raise besides
    crypto.NeedPassphrase / WrongPassphrase (callers catch these three)."""


# Receiver limit (PROTOCOL 16.3): the content after decompression. The size field
# allows 4 GiB, and 48 kB of zlib on air inflate to 50 MB in 0.1 s (REVIEW 3).
MAX_FILE_BYTES = 100_000_000


@dataclass(frozen=True)
class FileData:
    name: str          # cleaned (safe_name)
    data: bytes        # the content
    text: bool         # a text message
    crc_ok: bool       # content matches the CRC-32 the sender computed
    voice: bool = False  # a voice message (Ogg/Opus): offer to play it
    image: bool = False  # a picture (WebP bytes): show it (sealed pictures)
    sealed: bool = False  # it arrived encrypted (and the passphrase opened it)
    signature: "signing.Signature | None" = None   # signed: who, and whether valid

    @property
    def message(self) -> str:
        return self.data.decode("utf-8", errors="replace")


def net_kbps(modem: str) -> float:
    """Net payload rate of a modem with its default settings, kbit/s."""
    from . import pipeline
    n = 64_000
    return 8 * n / pipeline.ProtocolParams(modem=modem).airtime_s(n) / 1000


def limits(modem: str) -> tuple[int, int]:
    """(warn above, refuse above) bytes on air for this modem."""
    return LIMITS_FAST if net_kbps(modem) >= FAST_KBPS else LIMITS_SLOW


def wrap(data: bytes, name: str, text: bool = False, voice: bool = False,
         image: bool = False) -> bytes:
    """Content -> the wrapped bytes (prefix + content, compressed if smaller)."""
    flags = (FLAG_TEXT if text else 0) | (FLAG_VOICE if voice else 0) | (FLAG_IMAGE if image else 0)
    method, body = METHOD_STORED, data
    packed = zlib.compress(data, 9)
    if len(packed) < len(data):
        method, body = METHOD_ZLIB, packed
    raw_name = safe_name(name).encode("utf-8")[:MAX_NAME_BYTES]
    raw_name = raw_name.decode("utf-8", errors="ignore").encode("utf-8")   # no cut character
    return (_PREFIX.pack(VERSION, flags, method, len(data), zlib.crc32(data), len(raw_name))
            + raw_name + body)


def _prefix(wrapped: bytes) -> tuple[int, int, int, int, int, int] | None:
    """(flags, method, size, crc, name_len, prefix size) of a version 1 or 2 file; None:
    too short. Raises BadFile for another version."""
    if not wrapped:
        return None
    version = wrapped[0]
    if version == 1:
        if len(wrapped) < _PREFIX_V1.size:
            return None
        _, flags, size, crc, n = _PREFIX_V1.unpack_from(wrapped)
        method = METHOD_ZLIB if flags & FLAG_ZLIB_V1 else METHOD_STORED
        return flags & ~FLAG_ZLIB_V1, method, size, crc, n, _PREFIX_V1.size
    if version == VERSION:
        if len(wrapped) < _PREFIX.size:
            return None
        _, flags, method, size, crc, n = _PREFIX.unpack_from(wrapped)
        return flags, method, size, crc, n, _PREFIX.size
    raise BadFile(f"file format version {version} (this program reads 1 and {VERSION}"
                  + ("; update it)" if version > VERSION else ")"))


def unwrap(wrapped: bytes, passphrase: str | None = None) -> FileData:
    """Wrapped bytes -> FileData. Raises BadFile if they are not a file it can open;
    sealed bytes: crypto.NeedPassphrase without a passphrase, crypto.WrongPassphrase."""
    sealed = crypto.is_sealed(wrapped)
    try:
        if sealed:
            if not passphrase:
                raise crypto.NeedPassphrase("encrypted: a passphrase is needed")
            wrapped = crypto.open_sealed(wrapped, passphrase)
        signature = None
        if signing.is_signed(wrapped):
            wrapped, signature = signing.verify(wrapped)
    except (crypto.NeedPassphrase, crypto.WrongPassphrase):
        raise
    except ValueError as e:                      # unknown KDF, refused cost, damaged signed blob
        raise BadFile(str(e)) from None
    pre = _prefix(wrapped)
    if pre is None:
        raise BadFile("too short for a file")
    flags, method, size, crc, n, head = pre
    if method not in METHODS:
        raise BadFile(f"compressed with method {method}, newer than this program: update it")
    if size > MAX_FILE_BYTES:
        raise BadFile(f"a file of {size} bytes (at most {MAX_FILE_BYTES})")
    start = head + n
    name = safe_name(wrapped[head:start].decode("utf-8", errors="replace"))
    body = wrapped[start:]
    if method == METHOD_ZLIB:
        d = zlib.decompressobj()
        try:
            body = d.decompress(body, size + 1)  # never more than announced (+1 to notice)
        except zlib.error as e:
            raise BadFile(f"damaged compressed content ({e})") from None
    return FileData(name, body, bool(flags & FLAG_TEXT),
                    len(body) == size and zlib.crc32(body) == crc, bool(flags & FLAG_VOICE),
                    bool(flags & FLAG_IMAGE), sealed, signature)


def peek(first_object: bytes) -> tuple[str, int, bool] | None:
    """(name, size, text) from object 0 alone, before the whole file is there.
    None for a sealed file (is_sealed): its name and size are encrypted."""
    if signing.is_signed(first_object) and len(first_object) > 2:
        first_object = first_object[signing.inner_offset(first_object):]
    try:
        pre = _prefix(first_object)
    except BadFile:
        return None
    if pre is None:
        return None
    flags, _, size, _, n, head = pre
    if len(first_object) < head + n:
        return None
    name = first_object[head:head + n].decode("utf-8", errors="replace")
    return safe_name(name), size, bool(flags & FLAG_TEXT)


def is_sealed(first_object: bytes | None) -> bool:
    """Object 0 of a file starts a sealed (encrypted) one."""
    return first_object is not None and crypto.is_sealed(first_object)


def split(wrapped: bytes, symbol_size: int) -> list[bytes]:
    """Wrapped bytes -> objects of at most MAX_OBJECT_SYMBOLS symbols, nearly equal."""
    per = MAX_OBJECT_SYMBOLS * symbol_size
    n = max(1, -(-len(wrapped) // per))
    if n > MAX_OBJECTS:
        raise FileTooLarge(f"{len(wrapped)} bytes need {n} objects (at most {MAX_OBJECTS})")
    step = -(-len(wrapped) // n)
    return [wrapped[i:i + step] for i in range(0, len(wrapped), step)] or [b""]


def encode(data: bytes, name: str, params, text: bool = False,
           check_limit: bool = True, voice: bool = False, image: bool = False,
           passphrase: str | None = None,
           signer: "signing.Signer | None" = None) -> tuple[Layout, list[bytes]]:
    """A file (or a text message) -> (Layout, objects) for pipeline.transmit_objects
    with codec=packets.CODEC_FILE. params: pipeline.ProtocolParams (symbol size,
    and the modem for the size limit). passphrase: seal it (crypto.py; not on
    amateur bands). signer: sign it (signing.py; fine on amateur bands)."""
    if len(data) > MAX_FILE_BYTES:
        raise FileTooLarge(f"{len(data)} bytes; a receiver opens at most {MAX_FILE_BYTES}")
    wrapped = wrap(data, name, text, voice, image)
    if signer is not None:
        wrapped = signing.sign(wrapped, signer)
    if passphrase:
        wrapped = crypto.seal(wrapped, passphrase)
    if check_limit:
        _, hard = limits(params.modem)
        if len(wrapped) > hard:
            raise FileTooLarge(f"{len(wrapped) / 1e6:.2f} MB on air; {params.modem} allows "
                               f"{hard / 1e6:g} MB (faster modems: up to "
                               f"{LIMITS_FAST[1] / 1e6:g} MB)")
    objects = split(wrapped, params.symbol_size)
    return Layout(LAYOUT_FILE, len(objects), 0, 1, 1), objects


def encode_text(message: str, params, passphrase: str | None = None,
                signer: "signing.Signer | None" = None) -> tuple[Layout, list[bytes]]:
    return encode(message.encode("utf-8"), TEXT_NAME, params, text=True, passphrase=passphrase,
                  signer=signer)


def encode_image(webp: bytes, params, name: str = "picture.webp",
                 passphrase: str | None = None,
                 signer: "signing.Signer | None" = None) -> tuple[Layout, list[bytes]]:
    """A picture (WebP bytes) as a file with FLAG_IMAGE: the way a picture is
    sent sealed (a plain picture goes as CODEC_WEBP objects, image_codec)."""
    return encode(webp, name, params, image=True, passphrase=passphrase, signer=signer)


def voice_name() -> str:
    """File name of a new voice message: voice_YYYYmmdd_HHMMSS.opus (sender's clock)."""
    import time
    return time.strftime("voice_%Y%m%d_%H%M%S.opus")


def encode_voice(opus: bytes, params, name: str | None = None,
                 passphrase: str | None = None,
                 signer: "signing.Signer | None" = None) -> tuple[Layout, list[bytes]]:
    """A recorded voice message (Ogg/Opus bytes, voice.encode) -> (Layout, objects)."""
    return encode(opus, name or voice_name(), params, voice=True, passphrase=passphrase,
                  signer=signer)


def decode(layout: Layout, objects: dict, passphrase: str | None = None) -> FileData | None:
    """Received objects -> FileData, or None while any object is missing.
    Sealed: raises crypto.NeedPassphrase / crypto.WrongPassphrase (the objects
    stay as they are: try again with another passphrase)."""
    parts = [objects.get(i) for i in range(layout.n_objects)]
    if any(p is None for p in parts):
        return None
    return unwrap(b"".join(parts), passphrase)


def is_file(layout: Layout | None) -> bool:
    return layout is not None and layout.mode == LAYOUT_FILE


# --- receiver side: names and saving ------------------------------------------------

_RESERVED = {"CON", "PRN", "AUX", "NUL", *(f"COM{i}" for i in range(1, 10)),
             *(f"LPT{i}" for i in range(1, 10))}


def safe_name(name: str) -> str:
    """A name that is safe to create in a folder on Windows, Linux and Android:
    the last path component only, no control or reserved characters, no leading
    dots (hidden / '..'), not a reserved Windows device name, at most 120
    characters. Unicode letters (Cyrillic etc.) are kept."""
    name = unicodedata.normalize("NFC", name)
    name = re.split(r"[\\/]", name)[-1]
    name = "".join("_" if (unicodedata.category(c).startswith("C") or c in '<>:"|?*') else c
                   for c in name)
    name = name.strip(" .")
    stem = name.split(".")[0].upper()
    if not name or stem in _RESERVED:
        name = "received_" + (name or "file.bin")
    if len(name) > 120:
        stem, dot, ext = name.rpartition(".")
        name = (stem[: 120 - len(ext) - 1] + "." + ext) if dot and len(ext) <= 10 else name[:120]
    return name


def save(folder: Path, f: FileData) -> Path:
    """Write the file into folder under its (clean) name; never overwrites:
    'name (1).ext', 'name (2).ext', ... Returns the path written."""
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / safe_name(f.name)
    stem, ext = path.stem, path.suffix
    i = 1
    while path.exists():
        path = folder / f"{stem} ({i}){ext}"
        i += 1
    path.write_bytes(f.data)
    return path


def describe_size(n: int) -> str:
    return f"{n} B" if n < 1000 else f"{n / 1000:.1f} kB" if n < 1_000_000 else f"{n / 1e6:.2f} MB"


CODEC = packets.CODEC_FILE
