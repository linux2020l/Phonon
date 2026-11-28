"""Bridge between the Kotlin app and the imgsound package (run by Chaquopy).

Kotlin calls these functions from background threads. Everything crosses the
border as plain types: str (JSON for anything structured), bytes, numbers.
The picture and the built signal stay here, in module state, between calls
(one transmit screen, so one of each).

Transmit:  encode_picture() -> build() -> signal_pcm16() / timeline in build()'s JSON
Receive:   Receiver(listener).feed_pcm16(bytes) ...; listener.onEvent(kind, json)
           is called back (on the feeding thread) for every receiver event.
"""

import base64
import io
import json
import platform
import time
from pathlib import Path

import numpy as np

from imgsound import analog, audio_io, crypto, filedata, signing, image_codec, packets, pipeline, rx_status, stream, voice
from imgsound.image_codec import LAYOUT_PREVIEW
from imgsound import modem as modem_lib
from imgsound.modem import MODEMS, get_modem

FS = 48000
RANK_BYTES = 4000
_tx = {"layout": None, "objects": None, "signal": None, "params": None}


# --- WebP through Android ---------------------------------------------------------
# The only Pillow built for Android (Chaquopy, 11.0) has no WebP codec, and the
# picture travels as WebP. Android itself has libwebp: encode and decode through
# android.graphics (Bitmap.compress / BitmapFactory), handing the pixels over as
# lossless PNG. The bitstream is standard WebP, so PC and phone understand each
# other; only the encoder's effort setting differs (files a little larger).

def _use_android_webp() -> None:
    from PIL import Image, features
    if features.check("webp"):
        return                                # a Pillow with WebP: nothing to do
    from java import jclass
    BitmapFactory = jclass("android.graphics.BitmapFactory")
    CompressFormat = jclass("android.graphics.Bitmap$CompressFormat")
    Stream = jclass("java.io.ByteArrayOutputStream")
    Build = jclass("android.os.Build$VERSION")
    lossy = CompressFormat.WEBP_LOSSY if Build.SDK_INT >= 30 else CompressFormat.WEBP

    def to_bitmap(data: bytes):
        bmp = BitmapFactory.decodeByteArray(data, 0, len(data))
        if bmp is None:
            raise ValueError("Android cannot decode this image")
        return bmp

    def compress(bmp, fmt, quality: int) -> bytes:
        out = Stream()
        bmp.compress(fmt, int(quality), out)
        return bytes(out.toByteArray())

    def webp(img, quality: int) -> bytes:
        buf = io.BytesIO()
        img.convert("RGB").save(buf, "PNG")
        return compress(to_bitmap(buf.getvalue()), lossy, quality)

    def decode(data: bytes):
        png = compress(to_bitmap(bytes(data)), CompressFormat.PNG, 100)
        return Image.open(io.BytesIO(png)).convert("RGB")

    image_codec._webp = webp
    image_codec.decode_image = decode

    # A partly received picture (image_codec.decode_partial). BitmapFactory
    # refuses the zero-padded file the PC version decodes (seen live
    # 2026-11-25: 108/141 packets, nothing shown). ImageDecoder (Android 9+)
    # is made for this: given the file's first bytes only, it reports
    # "incomplete input", and when the listener accepts that it returns the
    # rows it could decode, the rest left transparent. Decoded rows are exact,
    # so the boundary is the first row that is transparent all across.
    if Build.SDK_INT >= 28:
        from java import dynamic_proxy
        ImageDecoder = jclass("android.graphics.ImageDecoder")
        ByteBuffer = jclass("java.nio.ByteBuffer")

        class _Partial(dynamic_proxy(ImageDecoder.OnPartialImageListener)):
            def onPartialImage(self, exception):
                return True                   # show what was decoded

        class _Header(dynamic_proxy(ImageDecoder.OnHeaderDecodedListener)):
            def onHeaderDecoded(self, decoder, info, source):
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE)  # readable pixels
                decoder.setOnPartialImageListener(_Partial())

        def decode_partial(prefix: bytes, total_len: int):
            if not prefix or len(prefix) >= total_len:
                return None
            try:
                src = ImageDecoder.createSource(ByteBuffer.wrap(bytes(prefix)))
                bmp = ImageDecoder.decodeBitmap(src, _Header())
            except Exception as e:
                print(f"decode_partial: {len(prefix)}/{total_len} B: {e!r}")  # -> logcat
                return None
            png = compress(bmp, CompressFormat.PNG, 100)
            img = Image.open(io.BytesIO(png)).convert("RGBA")
            px = np.asarray(img)
            # Rows not decoded come back empty: transparent, or (seen on the
            # S23+, an opaque picture) pure black. The boundary is where the
            # run of such rows at the bottom begins. A picture whose real
            # bottom is pure black only loses those rows (shown grey).
            empty_row = (px[..., 3].max(axis=1) == 0) | (px[..., :3].max(axis=(1, 2)) == 0)
            filled = np.flatnonzero(~empty_row)
            rows = int(filled[-1]) + 1 if len(filled) else 0
            below = (np.arange(len(px)) >= rows)[:, None, None]    # only the run at the bottom
            img = Image.fromarray(np.where(below, 0, px).astype(np.uint8), "RGBA")
            print(f"decode_partial: {len(prefix)}/{total_len} B -> {rows}/{img.height} rows")
            if rows == 0:
                return None
            # Rows below the boundary: mid grey (compose dims / covers them).
            grey = Image.new("RGB", img.size, (128, 128, 128))
            grey.paste(img.convert("RGB"), (0, 0), img)
            return grey, rows

        image_codec.decode_partial = decode_partial


try:
    _use_android_webp()
except ImportError:                           # not on Android (tests on the PC)
    pass


# --- general ---------------------------------------------------------------------

def self_test() -> str:
    """Toolchain check: versions + a short transmit -> receive loopback."""
    import scipy
    t0 = time.time()
    payload = bytes(range(256)) * 4
    params = pipeline.ProtocolParams(modem="room-16qam")
    tx = pipeline.transmit(payload, params=params)
    r = pipeline.receive(tx)
    return (f"Python {platform.python_version()}, numpy {np.__version__}, "
            f"scipy {scipy.__version__}\n"
            f"loopback {params.modem}: {'OK' if r.ok and r.payload == payload else 'FAILED'}, "
            f"{len(tx) / FS:.1f} s of audio in {time.time() - t0:.1f} s\n" + _crypto_test())


def _crypto_test() -> str:
    """libsodium present, and how long one key derivation takes here."""
    import nacl
    t0 = time.time()
    ok = crypto.open_sealed(crypto.seal(b"test", "pw"), "pw") == b"test"
    return (f"encryption (PyNaCl {nacl.__version__}): {'OK' if ok else 'FAILED'}, "
            f"seal + open {time.time() - t0:.2f} s (2 key derivations)")


def about() -> str:
    """One line for the top of the screen: program, TX / RX versions, native core."""
    from imgsound import native, versions
    core = "native core on" if native.available() else "native core OFF (Python only)"
    return f"Phonon {versions.TX_VERSION} / {versions.RX_VERSION} · {core}"


def modem_choices() -> str:
    """JSON [[modem, label], ...] fastest first (as the desktop app)."""
    ranked = sorted((pipeline.ProtocolParams(modem=m).airtime_s(RANK_BYTES), m) for m in MODEMS)
    return json.dumps([[m, f"{m}  ({get_modem(m).bit_rate / 1000:.1f} kbit/s, ~{t:.0f} s/4 kB)"]
                       for t, m in ranked]
                      + [[m, f"{m}  (ANALOG, experimental; quality = % of detail)"]
                         for m in analog.ANALOG_MODEMS])


def takes_band(modem: str) -> bool:
    """Whether the modem can be moved to a custom band (the OFDM data modems)."""
    return modem_lib.supports_band(modem)


def modem_with_band(modem: str, lo: int, hi: int) -> str:
    """The modem name to send with: "narrow-qpsk@1000-2000"; lo = hi = 0, or a
    modem without bands, gives the modem's own band. The UI keeps lo / hi valid
    (100 Hz steps, lo <= 1000, hi >= 2000); an invalid band raises here."""
    if not (lo or hi) or not modem_lib.supports_band(modem):
        return modem
    name = modem_lib.with_band(modem, (int(lo), int(hi)))
    get_modem(name)                       # raises ValueError for a band it cannot use
    return name


def modem_info(modem: str) -> str:
    p = pipeline.ProtocolParams(modem=modem)
    if analog.is_analog(modem):
        return (f"{get_modem(modem).description}\nNo FEC, no packets: the quality slider sets "
                "the % of the picture's detail sent (airtime grows with it)")
    return (f"{get_modem(modem).description}\nFEC by default: {pipeline.default_fec(modem)}, "
            f"{'fast' if p.fast_header else 'robust'} header, depth {p.interleave_depth}, "
            f"repair {p.repair_fraction:.0%}"
            + (f"\n{pipeline.modem_hint(modem)}" if pipeline.modem_hint(modem) else ""))


def object_label(layout, obj: int) -> str:
    if layout is None:
        return f"object {obj}"
    if filedata.is_file(layout):
        return "file" if layout.n_objects == 1 else f"part {obj + 1}"
    if layout.mode == LAYOUT_PREVIEW:
        if obj == 0:
            return "preview"
        obj -= 1
    if layout.n_tiles == 1:
        return "picture"
    return f"tile {obj // layout.cols + 1},{obj % layout.cols + 1}"


def _png(img) -> bytes:
    buf = io.BytesIO()
    img.save(buf, "PNG")
    return buf.getvalue()


# --- signing keys (signing.py) -------------------------------------------------------

def set_home(path: str) -> None:
    """Where the signing key and the trusted keys live: the app's private storage
    (Kotlin passes filesDir/keys once at start)."""
    import os
    os.environ["IMGSOUND_HOME"] = str(path)


def key_info() -> str:
    """JSON {} (no key yet) or {"callsign", "fingerprint", "line"} of your key."""
    try:
        s = signing.Signer.load()
    except (OSError, ValueError):
        return "{}"
    return json.dumps({"callsign": s.callsign, "fingerprint": signing.fingerprint(s.public_key),
                       "line": s.line()})


def make_key(callsign: str) -> str:
    """Make your key pair (refuses to replace one). Returns key_info(); raises
    ValueError for a callsign that is not A-Z 0-9 / -."""
    if key_info() != "{}":
        raise ValueError("there is a key already")
    signing.Signer.new(callsign).save()
    return key_info()


def trust_key(line: str) -> str:
    """Add 'CALLSIGN KEY' to the trusted keys; returns the callsign."""
    return signing.KeyRing().trust(line)


def _signature_json(sig) -> dict | None:
    if sig is None:
        return None
    status, text = signing.describe(sig)
    return {"status": status, "text": text, "callsign": sig.callsign, "time": sig.when,
            "line": f"{sig.callsign} {signing.key_text(sig.public_key)}"}


# --- transmit ------------------------------------------------------------------------

def encode_picture(image_bytes, mode: str, cols: int, rows: int, max_w: int, max_h: int,
                   quality: int, grey: bool = False, modem: str = "") -> str:
    """Encode the picture (kept here) and describe it: JSON with sizes and the
    preview as base64 PNG (what the receiver will see)."""
    from PIL import Image, ImageOps
    img = ImageOps.exif_transpose(Image.open(io.BytesIO(bytes(image_bytes))))
    if analog.is_analog(modem):              # analog: what the receiver sees with no noise
        layout, objects, note = analog.preview(img, (max_w, max_h), bool(grey), quality, modem)
        _tx.update(layout=layout, objects=objects, signal=None,
                   analog=(img, (max_w, max_h), bool(grey), quality))
        return json.dumps({"orig": list(img.size), "sent": [layout.width, layout.height],
                           "bytes": 0, "parts": [], "size_text": note,
                           "preview": base64.b64encode(objects[0]).decode()})
    grid = (cols, rows) if mode != "whole" else None
    layout, objects = image_codec.encode_layers(img, mode, (max_w, max_h), quality, grid,
                                                bool(grey))
    _tx.update(layout=layout, objects=objects, signal=None, codec=packets.CODEC_WEBP,
               plain=(layout, objects, packets.CODEC_WEBP),
               img_src=(img, (max_w, max_h), quality, bool(grey)))
    composed = image_codec.compose(layout, dict(enumerate(objects)))
    return json.dumps({
        "orig": list(img.size), "sent": [layout.width, layout.height],
        "bytes": sum(map(len, objects)),
        "parts": [[object_label(layout, o), len(b)] for o, b in enumerate(objects)],
        "preview": base64.b64encode(_png(composed.image)).decode() if composed else "",
    })


def encode_file(data, name: str, is_text: bool, modem: str, is_voice: bool = False) -> str:
    """A file or a text message (UTF-8 bytes) to send (kept here for build):
    JSON like encode_picture's, without a preview; size_text says the sizes and
    whether it is over this modem's warning / limit (filedata.limits)."""
    data = bytes(data)
    if is_voice:      # Android's recorder: one Ogg page per 20 ms packet -> full pages (voice.py)
        data = voice.compact_ogg(data)
    params = pipeline.ProtocolParams(modem=modem if not analog.is_analog(modem) else "air-16qam")
    layout, objects = filedata.encode(data, name, params, bool(is_text), check_limit=False,
                                      voice=bool(is_voice))
    _tx.update(layout=layout, objects=objects, signal=None, codec=packets.CODEC_FILE,
               plain=(layout, objects, packets.CODEC_FILE),
               file_src=(data, name, bool(is_text), bool(is_voice)))
    on_air = sum(map(len, objects))
    warn, hard = filedata.limits(params.modem)
    what = "Text message" if is_text else "Voice message" if is_voice else filedata.safe_name(name)
    text = (f"{what}: {filedata.describe_size(len(data))}, on air {filedata.describe_size(on_air)}"
            f"{' (zlib)' if on_air < len(data) else ''}, {len(objects)} part(s)")
    if analog.is_analog(modem):
        text += "\nThe analog modems carry pictures only: choose a digital modem."
    elif on_air > hard:
        text += f"\nTOO LARGE for {modem}: at most {filedata.describe_size(hard)}"
    elif on_air > warn:
        text += f"\nLarge for {modem} (over {filedata.describe_size(warn)}): long airtime"
    return json.dumps({"orig": [0, 0], "sent": [0, 0], "bytes": on_air, "parts": [],
                       "size_text": text, "preview": ""})


def build(modem: str, fec: str, rs_parity: int, depth: int, repair_pct: float,
          fm_comp: bool, passphrase: str = "", sign: bool = False, lead_in_s: float = 0.0) -> str:
    """Build the signal for the encoded picture (kept here). JSON: airtime,
    description, packet map rows and the block timeline (seconds).
    passphrase: seal the content (crypto.py; NOT on amateur bands). A picture is
    then one WebP sent as a file (filedata.encode_image). sign: sign with your
    key (signing.py; legal on amateur bands), also one WebP file for a picture."""
    params = pipeline.ProtocolParams(
        modem=modem, rs_parity=rs_parity if fec == "rs" else 0, interleave_depth=depth,
        # repair_pct < 0 = auto (by modem: pipeline.default_repair)
        repair_fraction=None if repair_pct < 0 else repair_pct / 100, fm_emphasis_comp=bool(fm_comp),
        fec=None if fec in ("", "auto") else fec,
        # a lead-in tone for a radio's VOX (PROTOCOL 3.1); not for ultra / analog
        lead_in_s=0.0 if (modem.startswith("ultra-") or analog.is_analog(modem)) else float(lead_in_s))
    if (passphrase or sign) and analog.is_analog(modem):
        raise ValueError("the analog modems cannot be encrypted or signed: choose a digital modem")
    signer = signing.Signer.load() if sign else None   # FileNotFoundError: no key yet
    if not analog.is_analog(modem) and "plain" in _tx:
        # Always from the plain content (a build without encryption after one with).
        layout, objects, codec = _tx["plain"]
        if passphrase or signer:
            if codec == packets.CODEC_WEBP:
                img, size, quality, grey = _tx["img_src"]
                _, webp = image_codec.encode_layers(img, "whole", size, quality, None, grey)
                layout, objects = filedata.encode_image(webp[0], params, passphrase=passphrase or None,
                                                        signer=signer)
            else:
                data, name, text, is_voice = _tx["file_src"]
                layout, objects = filedata.encode(data, name, params, text, check_limit=False,
                                                  voice=is_voice, passphrase=passphrase or None,
                                                  signer=signer)
            codec = packets.CODEC_FILE
        _tx.update(layout=layout, objects=objects, codec=codec)
    if analog.is_analog(modem):
        img, size, grey, quality = _tx["analog"]
        sig, _, _ = analog.transmit(img, size, grey, quality, params)
        _tx.update(signal=sig, params=params)
        note = analog.preview(img, size, grey, quality, modem)[2]
        return json.dumps({"airtime": len(sig) / FS, "rows": [], "blocks": [],
                           "text": f"Airtime {len(sig) / FS:.1f} s\n{note}\n"
                                   f"{get_modem(modem).description}"})
    codec = _tx.get("codec", packets.CODEC_WEBP)
    if codec == packets.CODEC_FILE:
        if analog.is_analog(modem):
            raise ValueError("the analog modems carry pictures only")
        hard = filedata.limits(modem)[1]
        if sum(map(len, _tx["objects"])) > hard:
            raise filedata.FileTooLarge(f"too large for {modem}: at most "
                                        f"{filedata.describe_size(hard)} on air")
    timeline = []
    sig = pipeline.transmit_objects(_tx["objects"], _tx["layout"], codec=codec, params=params,
                                    timeline=timeline)
    _tx.update(signal=sig, params=params)
    k_of, n_of = {}, {}
    for b in timeline:
        for obj, esi in b.packets:
            k_of[obj] = b.n_source[obj]
            n_of[obj] = max(n_of.get(obj, 0), esi + 1)
    modems = []
    for b in timeline:
        if not modems or modems[-1] != b.modem:
            modems.append(b.modem)
    airtime = len(sig) / FS
    payload = sum(map(len, _tx["objects"]))
    return json.dumps({
        "airtime": airtime,
        "text": (f"Airtime {airtime:.1f} s ({payload * 8 / airtime:.0f} bit/s of "
                 f"{'content' if codec == packets.CODEC_FILE else 'picture'})\n"
                 + (f"parts: {' then '.join(modems)}\n" if len(modems) > 1 else "")
                 + f"{params.label()}\n{timeline[-1].segment + 1} segment(s), {len(timeline)} "
                 f"blocks, {sum(n_of.values())} packets ({sum(k_of.values())} source)"),
        "rows": [[o, object_label(_tx["layout"], o), k_of[o], n_of[o]] for o in sorted(k_of)],
        "blocks": [[b.start / FS, b.end / FS, [list(p) for p in b.packets]] for b in timeline],
    })


def build_more(rnd: int) -> str:
    """Build "send more" round rnd (1, 2, ...) of the current picture: only new
    repair packets (pipeline.MORE_FRACTION x K), for receivers that heard the
    first attempt partly. JSON: airtime, text. Played with signal_pcm16(..., True)."""
    p = _tx["params"]
    sig = pipeline.transmit_objects(_tx["objects"], _tx["layout"],
                                    codec=_tx.get("codec", packets.CODEC_WEBP), params=p,
                                    more=int(rnd))
    _tx["more_signal"] = sig
    return json.dumps({"airtime": len(sig) / FS,
                       "text": f"Send more round {int(rnd)}: {len(sig) / FS:.1f} s of new packets "
                               f"({pipeline.MORE_FRACTION:.0%} of K)"})


def signal_pcm16(speaker: str, level: float, more: bool = False) -> bytes:
    """The built signal (more=True: the last "send more" round) as 16-bit stereo
    PCM, little endian, interleaved L R (what AudioTrack plays); speaker
    "left" / "right" silences the other side."""
    x = np.clip(_tx["more_signal" if more else "signal"] * level, -1, 1)
    pcm = np.round(x * 32767).astype("<i2")
    out = np.zeros((len(pcm), 2), dtype="<i2")
    if speaker in ("both", "left"):
        out[:, 0] = pcm
    if speaker in ("both", "right"):
        out[:, 1] = pcm
    return out.tobytes()


def signal_wav(speaker: str, level: float) -> bytes:
    """The built signal as a WAV file (bytes), as Save WAV writes it."""
    buf = io.BytesIO()
    audio_io.write_wav(buf, np.clip(_tx["signal"] * level, -1, 1), FS, speaker)
    return buf.getvalue()


# --- receive -------------------------------------------------------------------------

_memory = pipeline.RxMemory()   # unfinished pictures by image_id (while the app runs)

class Receiver:
    """A stream.StreamReceiver whose events go to a Kotlin listener as
    listener.onEvent(kind: String, json: String)."""

    def __init__(self, listener, record_path=None):
        """record_path: also write everything fed with feed_pcm16 to this WAV
        file (to replay a live failure on the PC); None = do not save."""
        self.listener = listener
        self.layout = None
        self.objects = {}
        self.partial = {}     # obj -> (first bytes, length): parts received only partly
        self.file = None      # filedata.FileData once a file / message is complete
        self.saved = ""       # where it was saved
        # The module-level memory outlives this Receiver: pictures heard partly
        # are completed by a later transmission even after Stop / Listen.
        self.rx = stream.StreamReceiver(events=self._event, memory=_memory)
        self.wav = audio_io.WavWriter(record_path, FS) if record_path else None
        self.status = rx_status.RxStatus()     # the lamps + SNR bar (status_json)

    def feed_pcm16(self, data) -> None:
        """16-bit mono PCM, little endian (AudioRecord)."""
        data = bytes(data)
        if self.wav is not None:
            self.wav.write_pcm16(data)     # before decoding: saved even if decoding fails
        x = np.frombuffer(data, dtype="<i2").astype(np.float64) / 32768.0
        self.rx.feed(x)

    def close_recording(self) -> str:
        """Close the WAV file; returns its path ("" if none)."""
        if self.wav is None:
            return ""
        self.wav.close()
        return str(self.wav.path)

    def feed_wav(self, data) -> None:
        """A whole WAV file (bytes): fed in 100 ms pieces, as if it were heard."""
        from scipy.io import wavfile
        rate, x = wavfile.read(io.BytesIO(bytes(data)))
        if x.ndim == 2:
            x = audio_io._loudest_channel(x)
        if x.dtype == np.int16:
            x = x / 32768.0
        elif x.dtype == np.int32:
            x = x / 2147483648.0
        x = audio_io.resample(np.asarray(x, dtype=np.float64), rate, FS)
        for i in range(0, len(x), FS // 10):
            self.rx.feed(x[i: i + FS // 10])
        self.rx.flush()

    def flush(self) -> None:
        self.rx.flush()

    @property
    def receiving(self) -> bool:
        return self.rx.receiving

    def status_json(self, level_db: float) -> str:
        """The receive screen's lamps + SNR bar (imgsound/rx_status.py): JSON with
        input / pilot / preamble / header / data / picture = "off" | "ok" | "warn" | "bad",
        snr_db, need_db (null = unknown) and a text line. level_db: the input peak
        (dBFS; below -119 = not listening, e.g. a file)."""
        level = float(level_db)
        return json.dumps(self.status.lamps(level if level > -119 else None,
                                            self.rx.pilot_locked))

    def file_info(self, save_dir: str, passphrase: str = "") -> str:
        """A file / text message: JSON {} (not a file), or what is known so far
        ({"name", "size", "text", "complete": false}), or once complete
        {"complete": true, "name", "size", "text", "message", "crc_ok", "saved"}:
        it is saved into save_dir at once (clean name, never overwriting, never
        opened). Encrypted and complete but not opened yet: {"complete": false,
        "locked": true, "wrong": the passphrase given was wrong}; the objects
        stay, call again with another passphrase. "image": an encrypted picture
        (picture_png shows it)."""
        if not filedata.is_file(self.layout):
            return "{}"
        sealed = filedata.is_sealed(self.objects.get(0))
        if self.file is None and len(self.objects) == self.layout.n_objects:
            try:
                f = filedata.decode(self.layout, self.objects, passphrase or None)
            except (crypto.NeedPassphrase, crypto.WrongPassphrase) as e:
                return json.dumps({"complete": False, "locked": True, "sealed": True,
                                   "wrong": isinstance(e, crypto.WrongPassphrase),
                                   "parts": len(self.objects), "n": self.layout.n_objects})
            except filedata.BadFile as e:      # damaged, hostile or a newer format
                return json.dumps({"complete": False, "bad": str(e), "sealed": sealed,
                                   "parts": len(self.objects), "n": self.layout.n_objects})
            if f is not None:
                self.file = f
                self.saved = str(filedata.save(Path(save_dir), f))
        if self.file is None:
            info = filedata.peek(self.objects[0]) if 0 in self.objects else None
            return json.dumps({"complete": False, "name": info[0] if info else "",
                               "size": info[1] if info else 0, "text": bool(info and info[2]),
                               "sealed": sealed,
                               "parts": len(self.objects), "n": self.layout.n_objects})
        f = self.file
        return json.dumps({"complete": True, "name": f.name, "size": len(f.data), "text": f.text,
                           "voice": f.voice, "image": f.image, "sealed": f.sealed,
                           "signature": _signature_json(f.signature),
                           "message": f.message if f.text else "", "crc_ok": f.crc_ok,
                           "saved": self.saved})

    def file_bytes(self) -> bytes:
        return self.file.data if self.file is not None else b""

    def picture_png(self) -> bytes:
        """The picture from the objects complete so far (empty if none)."""
        if filedata.is_file(self.layout):
            if self.file is not None and self.file.image:    # an encrypted / signed picture
                # Through image_codec.decode_image: on Android that is the WebP decoder
                # of android.graphics (Pillow there has no WebP; Image.open crashed the app).
                try:
                    return _png(image_codec.decode_image(self.file.data))
                except Exception as e:                    # a bad picture must not crash the app
                    print(f"picture_png: encrypted picture not decodable: {e!r}")
            return b""
        if self.layout is None or not (self.objects or self.partial):
            return b""
        composed = image_codec.compose(self.layout, self.objects, self.partial)
        return _png(composed.image) if composed else b""

    def _event(self, kind, **d) -> None:
        self.status.event(kind, **d)
        out = {}
        if kind == "preamble":
            s, h = d["sync"], d["header"]
            out = {"t": s.start / FS, "score": s.score, "df": s.freq_offset_hz,
                   "blip": {True: "fast", False: "robust", None: "?"}[s.fast_header],
                   "header": (f"NEWER protocol ({d['newer']}): update the app"
                              if d.get("newer") else None) if h is None else
                   f"{h.modem}, {h.fec}, depth {h.depth}, {pipeline.segment_label(h)}"}
        elif kind == "layout":
            self.layout, self.objects, self.partial = d["layout"], {}, {}
            self.file, self.saved = None, ""
            out = {"n": d["layout"].n_objects, "file": filedata.is_file(d["layout"]),
                   "size": [d["layout"].width, d["layout"].height]}
        elif kind == "packet":
            out = {"obj": d["obj"], "esi": d["esi"], "k": d["k"], "block": d["block"],
                   "label": object_label(self.layout, d["obj"])}
        elif kind == "codeword_failed":
            out = {"block": d["block"]}
        elif kind == "memory":             # packets kept from earlier transmissions
            out = {"packets": d["packets"], "cells": [list(c) for c in d["known"]],
                   "rows": [[o, object_label(self.layout, o), k] for o, k in d["k"].items()]}
        elif kind == "partial":            # the top of a part, while it arrives
            if d["obj"] not in self.objects:
                self.partial[d["obj"]] = (d["data"], d["length"])
            out = {"obj": d["obj"]}
        elif kind == "object":
            self.objects[d["obj"]] = d["data"]
            out = {"obj": d["obj"], "label": object_label(self.layout, d["obj"])}
        elif kind == "analog_progress":    # an analog picture growing (not complete yet)
            self.objects[d["obj"]] = d["data"]
            out = {"obj": d["obj"]}
        elif kind == "done":
            r = d["result"]
            if r is not None:
                self.objects.update({o: v for o, v in r.objects.items() if v is not None})
                self.partial = {o: p for o, p in r.partial.items() if o not in self.objects}
                out = {"ok": r.ok, "complete": r.objects_complete, "n": r.layout.n_objects,
                       "text": f"{r.modem}, {r.fec}, depth {r.interleave_depth}; "
                               f"{r.syncs_found} preambles, {r.headers_ok} headers, codewords "
                               f"{r.codewords_total - r.codewords_failed}/{r.codewords_total}, "
                               f"offset {r.freq_offset_hz:+.2f} Hz"
                               + (f"; analog, carrier SNR {r.analog_snr_db:.1f} dB"
                                  if r.analog_snr_db is not None else "")
                               + (f"; {r.earlier_packets} packets kept from an earlier "
                                  "transmission" if r.earlier_packets else "")
                               + ("" if r.ok else ". Kept: the next transmission of this "
                                  "picture (again, Send more, a beacon) adds what is missing")}
            else:
                out = {"ok": False, "complete": 0, "n": 0, "text": d.get("reason", "")}
        self.listener.onEvent(kind, json.dumps(out))
