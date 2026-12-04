"""Decode a recording back into the picture, file or text message it carries.

Usage:
    python tools/decode.py IN.wav|IN.m4a OUT_IMAGE [--passphrase P] [--sstv]

The recording goes through the apps' receiver on the Rust core (phonon/app.py: the same
calls as the phone and PC apps), which listens for Phonon and classic SSTV at once.
No modem / FEC / image-mode settings are needed: every segment header announces them.
The recording may start in the middle of a transmission.

The input may be a WAV (read in pieces: it is never whole in memory) or a compressed
phone recording (M4A, MP3, ...) at any sample rate; it is converted to 48 kHz.

What is written, per transmission (several: OUT_1.png, OUT_2.png, ...):
  * a picture: the best one that can be built from what arrived (everything: the full
    picture; hybrid: the blurry preview with every tile that did arrive on top; tiles:
    the tiles that arrived, grey where one is missing). A complete single picture and an
    OUT_IMAGE ending in .webp: the received WebP bytes as they are (bit-exact);
  * a file or a text message: under its own (cleaned) name into OUT_IMAGE if that is a
    folder (an existing one, or a path without an extension: created), else into
    OUT_IMAGE's folder; never over an existing file. A text message is also printed.
    Received files are never opened or run;
  * an encrypted transmission (encode.py --encrypt) asks for the passphrase (or
    --passphrase); an encrypted or signed picture is written to OUT_IMAGE like any picture;
  * a classic SSTV picture (--sstv: only those).

Exit codes: 0 = everything complete, 1 = partly received or not opened (or nothing
usable), 2 = nothing could be received.

Example:
    python tools/decode.py ../out/test_card.wav ../out/test_card_rx.png
"""

import argparse
import io
import sys
import tempfile
from pathlib import Path

from phonon import app, pictures

OK, PARTIAL, NOTHING = 0, 1, 2


class Result:
    """One transmission's outcome, kept until the end (the outputs are named then)."""

    def __init__(self, kind: str, code: int, note: str, write):
        self.kind, self.code, self.note, self.write = kind, code, note, write


def main() -> int:
    ap = argparse.ArgumentParser(description="recording -> picture / file (Phonon, SSTV)")
    ap.add_argument("in_wav", type=Path, help="recording: WAV, M4A, MP3, ...")
    ap.add_argument("out_image", type=Path, help="output picture (.png, .jpg, .webp) or folder")
    ap.add_argument("--passphrase", default=None,
                    help="for an encrypted transmission (else asked for when one arrives)")
    ap.add_argument("--sstv", action="store_true", help="classic SSTV pictures only")
    args = ap.parse_args()
    if not args.in_wav.exists():
        print(f"ERROR: {args.in_wav} not found")
        return NOTHING
    app.use_keys()          # a signature is checked against the trusted keys
    app.load_nets("dec")    # the neural pictures' decoders (if the models are there)

    results: list[Result] = []
    with app.Receiver() as rx, tempfile.TemporaryDirectory() as tmp:
        for kind, e in events(rx, args.in_wav):
            if kind == "layout" and not args.sstv:
                what = f"a file in {e['n']} part(s)" if e["file"] else \
                       f"a picture {e['size'][0]}x{e['size'][1]} in {e['n']} part(s)"
                print(f"Found:    {what}")
            elif kind == "done" and not args.sstv:
                print(f"Received: {e['text']}")
                r = phonon_result(rx, e, args, tmp)
                if r is not None:
                    results.append(r)
            elif kind == "sstv_done":
                results.append(sstv_result(rx, e))
    if not results:
        print("RESULT:   nothing received (no Phonon transmission"
              + ("" if args.sstv else " and no SSTV picture") + ")")
        return NOTHING
    code = OK
    for i, r in enumerate(results, 1):
        out = args.out_image if len(results) == 1 or r.kind == "file" else \
            args.out_image.with_name(f"{args.out_image.stem}_{i}{args.out_image.suffix}")
        written = r.write(out) if r.write else None
        print(f"RESULT:   {r.note}" + (f", written {written}" if written else ", nothing written"))
        code = max(code, r.code)
    return code


def events(rx: app.Receiver, path: Path):
    """The receiver's events for a recording: a WAV in pieces, anything else (a phone's
    M4A / MP3) decoded by PyAV and handed over as a 48 kHz WAV."""
    if path.suffix.lower() == ".wav":
        yield from rx.wav_file(path)
        return
    from phonon import audio_io
    x, rate_in = audio_io.load_recording(path)
    print(f"Input:    {path.suffix} at {rate_in} Hz, converted to a 48 kHz WAV")
    buf = io.BytesIO()
    audio_io.write_wav(buf, x, 48000)
    data = buf.getvalue()
    for i in range(0, len(data), app.CHUNK):
        yield from rx.wav_bytes(data[i:i + app.CHUNK])
    yield from rx.wav_bytes(b"", end=True)


def phonon_result(rx: app.Receiver, done: dict, args, tmp: str) -> Result | None:
    """What a finished Phonon transmission gave (None: no content at all)."""
    parts = rx.parts()
    lay = parts["layout"]
    if lay is None:
        return None
    if parts["file"]:
        return file_result(rx, args, tmp)
    objects = parts["objects"]
    if lay["mode"] == pictures.LAYOUT_RAW:
        if not done["ok"]:
            return Result("raw", PARTIAL, "INCOMPLETE raw payload", None)
        return Result("raw", OK, "OK, raw payload", lambda out: _write(out, objects[0]))
    single = lay["mode"] == pictures.LAYOUT_IMAGE and lay["cols"] * lay["rows"] == 1
    if done["ok"] and single and objects.get(0):
        data = objects[0]
        return Result("picture", OK, "OK", lambda out: _write(out, data) if out.suffix.lower() == ".webp"
                      else _save(out, pictures.decode_image(data)))
    pic = pictures.compose(lay, objects, parts["partial"])
    if pic is None:
        return Result("picture", PARTIAL, "nothing usable of the picture arrived", None)
    if pic.complete:
        return Result("picture", OK, "OK", lambda out: _save(out, pic.image))
    what = "preview" + (" + " if pic.coverage else "") if pic.has_preview else ""
    return Result("picture", PARTIAL, f"PARTIAL picture: {what}{pic.coverage:.0%} in full detail",
                  lambda out: _save(out, pic.image))


def file_result(rx: app.Receiver, args, tmp: str) -> Result:
    """A file / text / voice message: opened (asking for the passphrase of an encrypted
    one: 3 tries, only when none was given and a console is attached)."""
    passphrase = args.passphrase or ""
    may_ask = args.passphrase is None and sys.stdin.isatty()
    for _ in range(3):
        f = rx.file_info(tmp, passphrase)
        if not f.get("locked"):
            break
        if f.get("wrong"):
            print("Wrong passphrase (or the data was changed).")
        if not may_ask:
            break
        import getpass
        passphrase = getpass.getpass("Encrypted. Passphrase: ")
    if f.get("locked"):
        return Result("file", PARTIAL, "ENCRYPTED, not opened (wrong or no passphrase: --passphrase)", None)
    if f.get("bad"):
        return Result("file", PARTIAL, f"NOT A FILE this program can open ({f['bad']})", None)
    if not f.get("complete"):
        what = f" ({f['name']}, {f['size']} B)" if f.get("name") else ""
        return Result("file", PARTIAL, f"INCOMPLETE {'encrypted ' if f.get('sealed') else ''}file"
                      f"{what}: {f.get('parts', 0)} of {f.get('n', '?')} parts", None)
    if f.get("signature"):
        print(f"Signed:   {f['signature']['text']}")
    if f.get("sealed"):
        print("Content:  ENCRYPTED (opened)")
    state, code = ("OK", OK) if f["crc_ok"] else ("CRC MISMATCH (damaged)", PARTIAL)
    saved = Path(f["saved"])
    if f["image"]:
        # an encrypted or signed picture: written to OUT_IMAGE like a plain one
        data = saved.read_bytes()
        how = "encrypted" if f["sealed"] else "signed"
        return Result("picture", code, f"{state}, {how} picture",
                      lambda out: _write(out, data) if out.suffix.lower() == ".webp"
                      else _save(out, pictures.decode_image(data)))
    if f["text"]:
        print("Message:  " + f["message"])
    if f["voice"]:
        print("Voice:    a voice message (Ogg/Opus): open it with any audio player")
    data, name = saved.read_bytes(), saved.name
    return Result("file", code, f"{state}, {f['name']}, {f['size']} B",
                  lambda out: _keep_file(out, name, data))


def sstv_result(rx: app.Receiver, e: dict) -> Result:
    png = rx.call("sstv_png")
    how = "VIS" if e["vis"] else "sync pulses (no VIS)"
    snr = f"SNR {e['snr_db']:.0f} dB, " if e.get("snr_db") is not None else ""
    print(f"SSTV:     {e['name']} (mode from {how}), {snr}tuning {e['offset_hz']:+.0f} Hz, "
          f"clock {e['clock_ppm']:+.0f} ppm")
    for n in e.get("notes", []):
        print(f"          {n}")
    full = e["complete"]
    note = "OK, SSTV picture" if full else f"PARTIAL SSTV picture ({e['rows']} of {e['height']} rows)"
    return Result("sstv", OK if full else PARTIAL, note, lambda out: _save(out, pictures.decode_image(png)))


def _write(out: Path, data: bytes) -> Path:
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(data)
    return out


def _save(out: Path, img) -> Path:
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out)
    return out


def _keep_file(out: Path, name: str, data: bytes) -> Path:
    """Into OUT if it is a folder (an existing one, or a path without an extension:
    created, e.g. 'decode.py rec.wav ../out/received/' on a first run), else next to that
    file; never over an existing file ("name (1).ext")."""
    folder = out if out.is_dir() or not out.suffix else out.parent
    folder.mkdir(parents=True, exist_ok=True)
    stem, ext = Path(name).stem, Path(name).suffix
    path, i = folder / name, 1
    while path.exists():
        path, i = folder / f"{stem} ({i}){ext}", i + 1
    path.write_bytes(data)
    return path


if __name__ == "__main__":
    sys.exit(main())
