"""The apps' calls on the Rust core, from Python (DECISIONS I4).

The command-line tools (encode.py, decode.py, keys.py) are a third shell next to the phone
app and the PC app: they make the SAME calls on the core (core/phonon-jni app.rs and
rxapp.rs, reached through phonon_core.app_call and rx_*), so running a tool runs exactly
the code the apps run. What the apps keep in Kotlin, the tools keep here: the pixels
(pictures.py, Pillow), the audio formats a phone records in (PyAV), the console.

    use_keys()                               the signing keys' folder (~/.phonon, as the PC app)
    set_picture(img, modem, ...)            a picture to send (or set_file for a file / text / voice)
    build(modem, ...)                        the transmission planned: airtime, text
    save_signal(path)                        the sound into a WAV file, piece by piece
    Receiver().wav_file(path)               a recording through the apps' receiver: its events

The calls answer JSON (as text) or bytes; a refused call raises ValueError with the core's
message (for the user: "nothing to send: choose a picture or a file").
"""
from __future__ import annotations

import json
import os
from pathlib import Path

import phonon_core as _core

from . import pictures

ROOT = Path(__file__).resolve().parents[2]
MODELS = ROOT / "android" / "models"       # the neural modems' networks (ONNX, in git: F5)
CHUNK = 65536                              # bytes of a recording read at a time


def call(name: str, *args, blobs=()) -> str | bytes:
    """One call by name with JSON-able arguments and byte arguments (blobs)."""
    return _core.app_call(name, json.dumps(list(args)), [bytes(b) for b in blobs])


def call_json(name: str, *args, blobs=()):
    return json.loads(call(name, *args, blobs=blobs))


# --- choices -------------------------------------------------------------------------------

def modems() -> list[str]:
    """Every modem the apps offer, fastest first (the core's modem table)."""
    return [m for m, _ in call_json("modem_choices")]


def sstv_modes() -> list[str]:
    """Classic SSTV modes as the apps name them: "sstv-pd-120", ..."""
    return [m for m, _ in call_json("sstv_choices")]


def fec_names() -> list[str]:
    return ["rs", *_core.protocol_tables()["ldpc_codes"]]


def size_presets() -> dict:
    """{"default": "240p", "sizes": {name: (w, h)}} ("original" included)."""
    p = call_json("size_presets")
    return {"default": p["default"], "sizes": {s["name"]: tuple(s["box"]) for s in p["sizes"]}}


def is_analog(modem: str) -> bool:
    return modem.endswith("-analog")


def is_neural(modem: str) -> bool:
    return modem.startswith("air-jscc-")


def with_band(modem: str, band: tuple[int, int] | None) -> str:
    """The modem moved to a custom band ("narrow-qpsk@1000-2000"); ValueError if it cannot."""
    if band is None:
        return modem
    if call("takes_band", modem) != "True":
        raise ValueError(f"{modem} takes no custom band (only the OFDM modems)")
    return call("modem_with_band", modem, band[0], band[1])


def split_spec(spec: str) -> tuple[str, str | None]:
    """"MODEM/FEC" or "MODEM" -> (modem, fec or None); ValueError if unknown."""
    modem, _, fec = spec.partition("/")
    if modem not in modems() or is_analog(modem) or is_neural(modem):
        raise ValueError(f"{modem!r}: not one of the digital modems ({', '.join(modems())})")
    if fec and fec not in fec_names():
        raise ValueError(f"{fec!r}: FEC is one of {', '.join(fec_names())}")
    return modem, fec or None


# --- keys ----------------------------------------------------------------------------------

def keys_home() -> Path:
    """Where the signing keys live: never inside the project. The PC app uses the same
    folder (Platform.desktop.kt keysDir); PHONON_HOME moves it (the tests)."""
    return Path(os.environ.get("PHONON_HOME") or Path.home() / ".phonon")


def use_keys() -> Path:
    home = keys_home()
    call("set_home", str(home))
    return home


# --- the neural modems' networks -------------------------------------------------------------

def load_nets(part: str = "dec") -> list[str]:
    """Load the neural networks of this kind ("enc" / "dec") found in android/models (once
    per process); the names loaded. Without them a neural picture is not decoded."""
    done = []
    for f in sorted(MODELS.glob(f"jscc_*_{part}.onnx")):
        name = f.stem.removeprefix("jscc_")                 # "h16_dec"
        if call("jscc_loaded", name) != "True":
            call("jscc_load", name, blobs=[f.read_bytes()])
        done.append(name)
    return done


# --- transmit --------------------------------------------------------------------------------

def set_picture(img, modem: str, mode: str = "whole", grid: tuple[int, int] | None = None,
                max_size: tuple[int, int] = (426, 240), quality: int = pictures.DEFAULT_QUALITY,
                grey: bool = False) -> dict:
    """The picture to send (Pictures.encodePictureOnce in the apps). img: a PIL picture,
    upright. The core plans the size and the parts; here they are scaled and compressed.
    Returns the core's JSON plus "sent" (w, h), "objects" (the WebP parts) and "layout"."""
    if modem.startswith("sstv-"):
        size = tuple(call_json("sstv_size", modem))
        info = call_json("set_sstv", modem, blobs=[pictures.rgb_bytes(pictures.cover_crop(img, size))])
        return {**info, "objects": [], "layout": None}
    analog = is_analog(modem) or is_neural(modem)
    if is_neural(modem):
        max_size = (min(max_size[0], 854), min(max_size[1], 480))   # the networks' limit: 480p
    cols, rows = grid or (0, 0)                                     # 0: the mode's own grid
    plan = call_json("picture_plan", img.width, img.height, "whole" if analog else mode,
                     cols, rows, max_size[0], max_size[1])
    w, h = plan["sent"]
    scaled = pictures.scale(img, (w, h))
    if is_neural(modem):
        load_nets("enc")
        info = call_json("set_neural", modem, w, h, True, blobs=[pictures.rgb_bytes(scaled)])
        return {**info, "objects": [], "layout": None}
    if analog:
        info = call_json("set_analog", w, h, grey, quality, blobs=[pictures.rgb_bytes(scaled)])
        return {**info, "objects": [], "layout": None}
    pic = scaled.convert("L") if grey else scaled
    lay = plan["layout"]
    objects = [pictures.webp(pic.crop(tuple(b)), quality) for b in lay["boxes"]]
    if lay["mode"] == pictures.LAYOUT_PREVIEW:
        objects.insert(0, pictures.webp(pictures.scale(pic, lay["preview"]), plan["preview_quality"]))
    whole = objects[0] if mode == "whole" else pictures.webp(pic, quality)
    info = call_json("set_picture", lay["mode"], w, h, lay["cols"], lay["rows"], blobs=[*objects, whole])
    return {**info, "sent": (w, h), "objects": objects, "layout": lay}


def set_file(data: bytes, name: str, modem: str, text: bool = False, voice: bool = False) -> dict:
    """A file, a text message (name "message.txt") or a voice message (Ogg/Opus) to send."""
    return call_json("encode_file", name, text, modem, voice, blobs=[data])


def build(modem: str, fec: str | None = None, rs_parity: int = 32, depth: int | None = None,
          repair_pct: float | None = None, fm_comp: bool = False, passphrase: str = "",
          sign: bool = False) -> dict:
    """The transmission of what was set, with these settings (None: the modem's default):
    {"airtime", "text", "rows" (per part: obj, label, K, packets), "blocks"}. The sound
    itself is made while it is saved (save_signal). sign: with the key in use_keys()."""
    return call_json("build", modem, fec or "auto", rs_parity, depth or 0,
                     -1.0 if repair_pct is None else repair_pct, fm_comp, passphrase or "", sign, 0.0)


def save_signal(path, speaker: str = "both") -> dict:
    """The built sound into a 16-bit WAV file, piece by piece (never whole in memory):
    mono for "both", else stereo with the other side silent. {"bytes", "seconds"}."""
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    return json.loads(call("signal_save", str(path), speaker, 1.0, False))


def signal_pieces(n: int = 48000):
    """The built sound n samples at a time, as 16-bit mono PCM bytes (never whole in memory)."""
    import numpy as np
    call("signal_open", "both", 1.0, False)
    while piece := call("signal_read", n):
        # stereo L R from the core, both sides equal for "both": one of them
        yield np.frombuffer(piece, "<i2").reshape(-1, 2)[:, 0].tobytes()


# --- receive ---------------------------------------------------------------------------------

class Receiver:
    """One of the apps' receivers (rxapp.rs): Phonon and classic SSTV at once, events as
    (kind, dict). Close it (or use `with`): its state lives in the core."""

    def __init__(self):
        self.h = _core.rx_new()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def close(self) -> None:
        if self.h is not None:
            _core.rx_free(self.h)
            self.h = None

    @staticmethod
    def _events(raw) -> list[tuple[str, dict]]:
        return [(k, json.loads(v) if v else {}) for k, v in raw]

    def wav_bytes(self, data: bytes, end: bool = False) -> list[tuple[str, dict]]:
        """The next bytes of a WAV file (from its first byte on, any size); end=True after
        the last ones. File mode: nothing is skipped however slow the decoding is."""
        ev = self._events(_core.rx_wav_chunk(self.h, data)) if data else []
        return ev + (self._events(_core.rx_wav_end(self.h)) if end else [])

    def wav_file(self, path):
        """A WAV file read CHUNK bytes at a time; yields the events as they come."""
        with open(path, "rb") as f:
            while chunk := f.read(CHUNK):
                yield from self.wav_bytes(chunk)
        yield from self.wav_bytes(b"", end=True)

    def call(self, name: str, *args):
        return _core.rx_call(self.h, name, json.dumps(list(args)))

    def parts(self) -> dict:
        """What arrived of the current content: {"layout", "objects" {obj: bytes},
        "partial" {obj: (first bytes, length)}, "file", "file_image"}."""
        import base64
        p = json.loads(self.call("parts"))
        p["objects"] = {int(k): base64.b64decode(v) for k, v in p["objects"].items()}
        p["partial"] = {int(k): (base64.b64decode(v[0]), v[1]) for k, v in p["partial"].items()}
        return p

    def file_info(self, folder: str = "", passphrase: str = "") -> dict:
        """The file being received: {} for a picture; once complete it is opened (with the
        passphrase if sealed) and, with a folder, saved there under its clean name."""
        return json.loads(self.call("file_info", folder, passphrase))
