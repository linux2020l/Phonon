"""Voice messages: speech <-> a small Ogg/Opus file (2026-11-26).

A voice message is sent like any file (filedata.py, FLAG_VOICE set, name
"voice_<time>.opus"); this module only turns audio into those bytes and back.

Why Opus at 6 kbit/s: it is the lowest rate Opus offers, it is built into
Android (MediaRecorder writes Ogg/Opus since Android 10) and into PyAV on the
PC, and the result is a standard .opus file any player opens. 10 s of speech
= ~7.5 kB: ~2 s on air-16qam, ~60 s on narrow-qpsk. Codec2 (1.2-3.2 kbit/s,
the radio amateurs' codec) would be 2-5x smaller but needs a native build on
Android; the receiver tells codecs apart by the file itself (Ogg signature),
so it can be added later without a format change.

Opus is fed 16 kHz mono ("wideband": speech up to 8 kHz); at 6 kbit/s the
encoder itself narrows it as needed.
"""

import io

import numpy as np

SAMPLE_RATE = 16000          # Opus input rate used here (wideband speech)
BITRATE = 6000               # bit/s, the lowest Opus rate
FRAME = 320                  # 20 ms at 16 kHz: Opus's usual frame


def encode(audio: np.ndarray, rate: int, bitrate: int = BITRATE) -> bytes:
    """Mono float audio (-1..1) at `rate` -> Ogg/Opus bytes."""
    import av
    from . import audio_io
    x = np.asarray(audio, dtype=np.float64)
    if rate != SAMPLE_RATE:
        x = audio_io.resample(x, rate, SAMPLE_RATE)
    pcm = (np.clip(x, -1.0, 1.0) * 32767).astype(np.int16)
    pcm = np.concatenate([pcm, np.zeros(-len(pcm) % FRAME, np.int16)])   # whole frames
    buf = io.BytesIO()
    with av.open(buf, "w", format="ogg") as out:
        st = out.add_stream("libopus", rate=SAMPLE_RATE)
        st.bit_rate = bitrate
        st.layout = "mono"
        for i in range(0, len(pcm), FRAME):
            frame = av.AudioFrame.from_ndarray(pcm[None, i:i + FRAME], format="s16", layout="mono")
            frame.sample_rate = SAMPLE_RATE
            frame.pts = i
            for packet in st.encode(frame):
                out.mux(packet)
        for packet in st.encode(None):                   # flush the encoder
            out.mux(packet)
    return buf.getvalue()


def decode(data: bytes, rate: int = 48000) -> np.ndarray:
    """Ogg/Opus (or any audio PyAV reads) bytes -> mono float audio at `rate`."""
    import av
    from . import audio_io
    chunks, src_rate = [], None
    with av.open(io.BytesIO(data), "r") as f:
        for frame in f.decode(audio=0):
            a = frame.to_ndarray().astype(np.float64)
            if frame.format.name.startswith("s16"):
                a /= 32768.0
            chunks.append(a.reshape(frame.layout.nb_channels if not frame.format.is_planar
                                    else a.shape[0], -1).mean(axis=0) if a.ndim == 2 else a)
            src_rate = frame.sample_rate
    x = np.concatenate(chunks) if chunks else np.zeros(0)
    return audio_io.resample(x, src_rate, rate) if src_rate and src_rate != rate else x


# --- compact Ogg pages ---------------------------------------------------------
# Android's MediaRecorder writes every 20 ms Opus packet into its own Ogg page:
# 27 + 1 bytes of page header for ~10 bytes of speech (live, 2026-11-26: 32 s
# = 61 kB, of which 16 kB Opus). compact_ogg() repacks the packets into full
# pages (up to 255 lacing values), the standard Ogg Opus file any player reads.
# Ogg page: "OggS", version 0, flags (1 continued, 2 first, 4 last), granule
# position (int64 LE, samples at 48 kHz up to the last packet that ends on the
# page), serial, page number, CRC-32 (poly 0x04C11DB7, not reflected, init 0,
# over the page with the CRC field zero), segment count, lacing values, data.

def _ogg_crc_table():
    t = []
    for i in range(256):
        c = i << 24
        for _ in range(8):
            c = ((c << 1) ^ 0x04C11DB7) if c & 0x80000000 else (c << 1)
        t.append(c & 0xFFFFFFFF)
    return t


_OGG_CRC = _ogg_crc_table()


def _ogg_crc(data: bytes) -> int:
    c = 0
    for b in data:
        c = ((c << 8) & 0xFFFFFFFF) ^ _OGG_CRC[((c >> 24) & 0xFF) ^ b]
    return c


def _ogg_pages(data: bytes):
    """(flags, granule, serial, [(packet bytes, complete?)...]) per page."""
    import struct
    pos = 0
    while pos + 27 <= len(data) and data[pos:pos + 4] == b"OggS":
        flags, granule, serial, _seq, _crc, nseg = struct.unpack_from("<BqIIIB", data, pos + 5)
        lacing = data[pos + 27:pos + 27 + nseg]
        body = pos + 27 + nseg
        parts, start, size = [], body, 0
        for lv in lacing:
            size += lv
            if lv < 255:                     # a packet ends here
                parts.append((data[start:start + size], True))
                start, size = start + size, 0
        if size:
            parts.append((data[start:start + size], False))   # continues on the next page
        yield flags, granule, serial, parts
        pos = body + sum(lacing)


def _ogg_page(flags, granule, serial, seq, packets) -> bytes:
    import struct
    lacing = bytearray()
    for p in packets:
        lacing += bytes([255] * (len(p) // 255) + [len(p) % 255])
    head = struct.pack("<4sBBqIIIB", b"OggS", 0, flags, granule, serial, seq, 0, len(lacing))
    page = head + bytes(lacing) + b"".join(packets)
    return page[:22] + struct.pack("<I", _ogg_crc(page)) + page[26:]


def compact_ogg(data: bytes) -> bytes:
    """Ogg Opus with one packet per page -> the same packets in full pages.
    Anything else (already compact, not Ogg, packets spanning pages) is
    returned unchanged."""
    pages = list(_ogg_pages(data))
    if len(pages) < 3 or any(not c for _, _, _, parts in pages for _, c in parts):
        return data
    packets = [(p, g) for _, g, _, parts in pages for p, _ in parts]
    if len(packets) > 1.5 * len(pages):          # already several packets per page
        return data
    serial = pages[0][2]
    out = [_ogg_page(2, 0, serial, 0, [packets[0][0]]),   # OpusHead, alone (spec)
           _ogg_page(0, 0, serial, 1, [packets[1][0]])]   # OpusTags
    seq, page, segs = 2, [], 0
    audio = packets[2:]
    for i, (p, g) in enumerate(audio):
        n = len(p) // 255 + 1
        if page and segs + n > 255:
            out.append(_ogg_page(0, granule, serial, seq, page))
            seq, page, segs = seq + 1, [], 0
        page.append(p)
        segs += n
        granule = g
    out.append(_ogg_page(4, granule, serial, seq, page))  # last page
    return b"".join(out)


def is_voice_file(data: bytes) -> bool:
    """An Ogg file (the container of Opus voice messages)."""
    return data[:4] == b"OggS"
