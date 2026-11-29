"""Decode a WAV file back into an image (or the file / text message it carries).

Usage:
    python decode.py IN.wav|IN.m4a OUT_IMAGE [--no-erasures]

If the transmission is a file or a text message (encode.py --file / --text),
it is written under its own (cleaned) name into OUT_IMAGE if that is a folder
(an existing one, or a path without an extension: created), else into
OUT_IMAGE's folder; never over an existing file.
A text message is also printed. Received files are never opened or run.
An encrypted transmission (encode.py --encrypt) asks for the passphrase (or
--passphrase); an encrypted picture is written to OUT_IMAGE like any picture.

The input may be a WAV or a compressed phone recording (M4A, MP3, ...) at any
sample rate (e.g. 44.1 kHz); it is converted to 48 kHz.

No modem / FEC / image-mode settings are needed: every segment header
announces them. The recording may start in the middle of a transmission.

The best picture that can be built from what arrived is written:
  * everything arrived: the full picture;
  * hybrid mode, not everything: the blurry preview with every tile that did
    arrive pasted on top;
  * tiles mode: the tiles that arrived, grey where a tile is missing.
For a complete single-picture transmission and an OUT_IMAGE ending in .webp,
the received WebP bytes are written as they are (bit-exact).

A recording with no Phonon transmission is tried as classic SSTV (phonon/sstv.py:
every picture with its VIS, or one found from its sync pulses); --sstv skips Phonon.
Several SSTV pictures are written as OUT_1.png, OUT_2.png, ...

Exit codes: 0 = complete picture, 1 = partial picture written (or nothing
usable), 2 = nothing could be received.

Example:
    python decode.py ../out/test_card.wav ../out/test_card_rx.png
"""

import argparse
import sys
from pathlib import Path

from phonon import audio_io, filedata, image_codec, ldpc, packets, pipeline


def main() -> int:
    ap = argparse.ArgumentParser(description="WAV -> image (Phonon)")
    ap.add_argument("in_wav", type=Path, help="recording: WAV, M4A, MP3, ...")
    ap.add_argument("out_image", type=Path, help="output image (.png, .jpg, .webp)")
    ap.add_argument("--no-erasures", action="store_true",
                    help="do not mark weak bytes as RS erasures (for comparison)")
    ap.add_argument("--passphrase", default=None,
                    help="for an encrypted transmission (else asked for when one arrives)")
    ap.add_argument("--sstv", action="store_true",
                    help="classic SSTV only (else tried when no Phonon transmission is found)")
    args = ap.parse_args()
    from phonon import rust_core
    rust_core.enable()                 # the Rust core receives (PHONON_CORE=0: Python)

    # Any format (WAV, or M4A from a phone recorder) at any sample rate:
    # converted to the protocol's 48 kHz here.
    samples, rate_in = audio_io.load_recording(args.in_wav)
    if rate_in != 48000:
        print(f"Input:    {rate_in} Hz, resampled to 48000 Hz")

    if args.sstv:
        return decode_sstv(samples, args.out_image)
    rx_options = pipeline.ProtocolParams(use_erasures=not args.no_erasures)
    try:
        r = pipeline.receive(samples, rx_options)
    except pipeline.ReceiveError as e:
        print(f"Phonon:   {e}; trying classic SSTV")
        code = decode_sstv(samples, args.out_image)
        return code if code != 2 else 2

    lay = r.layout
    mode = {0: "raw", 1: "tiles" if lay.n_tiles > 1 else "whole", 2: "hybrid",
            3: "file"}[lay.mode]
    codec = packets.CODEC_NAMES.get(r.codec, f"unknown({r.codec})")
    print(f"Sync:     {r.syncs_found} preambles found, {r.headers_ok} headers decoded; "
          f"freq offset {r.freq_offset_hz:+.1f} Hz, "
          f"clock drift up to {r.timing_drift:.0f} samples per segment")
    fec_name = (ldpc.rate_name(ldpc.CODES[r.fec]) if r.fec in ldpc.CODES
                else f"RS(255,{255 - r.rs_parity})" if r.rs_parity else "no FEC")
    print(f"Mode:     {r.modem}, {fec_name}, D={r.interleave_depth} (from headers)")
    if filedata.is_file(lay):
        print(f"Content:  ID {r.image_id:04x}, {codec}, {lay.n_objects} object(s)")
    else:
        print(f"Image:    ID {r.image_id:04x}, {codec}, {lay.width}x{lay.height}, mode {mode}, "
              f"grid {lay.cols}x{lay.rows}")
    print(f"FEC:      {r.codewords_total - r.codewords_failed}/{r.codewords_total} codewords OK, "
          f"{r.bytes_corrected} bytes corrected")
    print(f"Objects:  {r.objects_complete}/{len(r.objects)} complete "
          f"({r.symbols_received} symbols received, {r.k} needed in total)")

    if filedata.is_file(lay):
        return save_file(r, args.out_image, args.passphrase)
    args.out_image.parent.mkdir(parents=True, exist_ok=True)
    if lay.mode == image_codec.LAYOUT_RAW:
        if not r.ok:
            print("RESULT:   incomplete payload, nothing written")
            return 1
        args.out_image.write_bytes(r.payload)
        print(f"RESULT:   OK, raw payload written to {args.out_image}")
        return 0

    single = lay.mode == image_codec.LAYOUT_IMAGE and lay.n_tiles == 1
    if r.ok and single and args.out_image.suffix.lower() == ".webp":
        args.out_image.write_bytes(r.objects[0])  # bit-exact WebP
        print(f"RESULT:   OK, written {args.out_image}")
        return 0

    pic = image_codec.compose(lay, r.objects)
    if pic is None:
        print("RESULT:   nothing usable arrived, nothing written")
        return 1
    pic.image.save(args.out_image)
    if pic.complete:
        print(f"RESULT:   OK, written {args.out_image}")
        return 0
    what = "preview" + (" + " if pic.coverage else "") if pic.has_preview else ""
    print(f"RESULT:   PARTIAL, written {args.out_image}: {what}"
          f"{pic.coverage:.0%} of the picture in full detail")
    return 1


def decode_sstv(samples, out_image: Path) -> int:
    """Classic SSTV: every picture in the recording (0 = all complete, 1 = some rows
    missing, 2 = none)."""
    from phonon import sstv
    pics = sstv.receive(samples)
    if not pics:
        print("ERROR: no Phonon transmission and no SSTV picture found")
        return 2
    out_image.parent.mkdir(parents=True, exist_ok=True)
    code = 0
    for i, p in enumerate(pics, 1):
        path = out_image if len(pics) == 1 else out_image.with_name(
            f"{out_image.stem}_{i}{out_image.suffix}")
        sstv.save_picture(p, path)
        how = "VIS" if p.vis else "sync pulses (no VIS)"
        print(f"SSTV:     {p.mode.name} at {p.start_s:.1f} s (mode from {how}), "
              f"SNR {p.snr_db:.0f} dB, tuning {p.offset_hz:+.0f} Hz, clock {p.clock_ppm:+.0f} ppm")
        for n in p.notes:
            print(f"          {n}")
        full = p.rows >= p.mode.height
        print(f"RESULT:   {'OK' if full else 'PARTIAL'}, written {path}"
              + ("" if full else f" ({p.rows} of {p.mode.height} rows)"))
        code = max(code, 0 if full else 1)
    return code


def open_file(r, passphrase):
    """filedata.decode, asking for the passphrase of an encrypted one (3 tries).
    Only asks when none was given (--passphrase) and a console is attached:
    getpass on Windows reads the console itself, even with stdin redirected."""
    from phonon import crypto
    may_ask = passphrase is None and sys.stdin.isatty()
    for _ in range(3):
        try:
            return filedata.decode(r.layout, r.objects, passphrase)
        except crypto.NeedPassphrase:
            pass
        except crypto.WrongPassphrase:
            print("Wrong passphrase (or the data was changed).")
        except filedata.BadFile as e:
            print(f"Received, but it cannot be opened: {e}")
            return "bad"
        if not may_ask:
            return "locked"
        import getpass
        passphrase = getpass.getpass("Encrypted. Passphrase: ")
    return "locked"


def save_file(r, out: Path, passphrase: str | None = None) -> int:
    sealed = filedata.is_sealed(r.objects.get(0))
    if sealed:
        print("Content:  ENCRYPTED")
    f = open_file(r, passphrase)
    if f == "locked":
        print("RESULT:   ENCRYPTED, not opened (wrong or no passphrase: --passphrase), "
              "nothing written")
        return 1
    if f == "bad":
        print("RESULT:   NOT A FILE this program can open, nothing written")
        return 1
    if f is None:
        info = filedata.peek(r.objects.get(0) or b"")
        print("RESULT:   INCOMPLETE " + ("encrypted " if sealed else "") + "file"
              + (f" ({info[0]}, {filedata.describe_size(info[1])})" if info else "")
              + ", nothing written")
        return 1
    if f.signature is not None:
        from phonon import signing
        print("Signed:   " + signing.describe(f.signature)[1])
    if f.image and out.suffix:
        # An encrypted picture: written to OUT_IMAGE like a plain one.
        out.parent.mkdir(parents=True, exist_ok=True)
        if out.suffix.lower() == ".webp":
            out.write_bytes(f.data)
        else:
            import io
            from PIL import Image
            Image.open(io.BytesIO(f.data)).save(out)
        state = "OK" if f.crc_ok else "CRC MISMATCH (damaged)"
        print(f"RESULT:   {state}, {'encrypted' if f.sealed else 'signed'} picture, written {out}")
        return 0 if f.crc_ok else 1
    if f.text:
        print("Message:  " + f.message)
    if f.voice:
        print("Voice:    a voice message (Ogg/Opus): open it with any audio player")
    # A folder: an existing one, or a path without an extension (created if needed:
    # 'decode.py rec.wav ../out/received/' on a first run). Else: next to that file.
    folder = out if out.is_dir() or not out.suffix else out.parent
    path = filedata.save(folder, f)
    state = "OK" if f.crc_ok else "CRC MISMATCH (damaged)"
    print(f"RESULT:   {state}, {f.name}, {filedata.describe_size(len(f.data))}, written {path}")
    return 0 if f.crc_ok else 1


if __name__ == "__main__":
    sys.exit(main())
