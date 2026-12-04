"""Encode an image, any file or a text message into a WAV file.

Usage:
    python tools/encode.py IMAGE OUT.wav [--modem narrow-bpsk] [--mode whole|tiles|strips|hybrid]
                     [--fec ldpc|ldpc23|ldpc12|rs] [--quality 50] [--grey] [--size 720p]
                     [--width W --height H] [--rs-parity 32] [--depth N] [--repair 10]
                     [--fm-comp] [--band 1000-2000]
    python tools/encode.py ANY_FILE OUT.wav --file [--modem ...]        # the file as it is
    python tools/encode.py "message text" OUT.wav --text [--modem ...]  # a text message
    python tools/encode.py SPEECH.wav OUT.wav --voice [--modem ...]     # a voice message (Opus 6 kbit/s)
    python tools/encode.py IMAGE OUT.wav --modem sstv-pd-120            # classic SSTV (not Phonon)
    python tools/encode.py IMAGE OUT.wav --modem air-analog             # the analog line scan

The modems are the apps' list (python tools/encode.py --help shows it), fastest first:
air (speaker -> mic, close, up to 20 kHz), ultra (above most people's hearing), room
(across a room), narrow (FM / SSB radio), fsk4 (the most robust), the analog and neural
picture modems, and the classic SSTV modes (sstv-...). --band LO-HI moves an OFDM modem
to a custom band (Hz, 100 Hz steps, must contain 1000-2000 Hz), e.g. a radio whose
filter passes only 1000-2000 Hz.

The work is done by the same calls on the Rust core as in the phone and PC apps
(phonon/app.py); here only the picture is scaled and compressed (Pillow) and a voice
recording turned into Opus (PyAV).

Examples:
    python tools/encode.py ../samples/test_card.png ../out/test_card.wav
    python tools/encode.py ../samples/test_card.png ../out/fast.wav --modem narrow-qpsk
    python tools/encode.py ../samples/test_card.png ../out/loop.wav --repair 100   # broadcast
    python tools/encode.py ../docs/DESIGN.md ../out/design.wav --file --modem air-16qam
    python tools/encode.py "Test, test" ../out/msg.wav --text --modem narrow-qpsk
    python tools/encode.py ../samples/test_card.png ../out/band.wav --modem narrow-qpsk --band 1000-2000

decode.py needs none of these settings: every segment header announces them.
"""

import argparse
import sys
import time
from pathlib import Path

from phonon import app, pictures

DEFAULT_MODEM = "narrow-bpsk"
SPEAKERS = ("both", "left", "right")


def _band(text: str) -> tuple[int, int]:
    """argparse type for --band: "1000-2000" -> (1000, 2000)."""
    try:
        lo, hi = (int(v) for v in text.split("-"))
    except ValueError:
        raise argparse.ArgumentTypeError("expected LO-HI in Hz, e.g. 1000-2000") from None
    return lo, hi


def main() -> int:
    presets = app.size_presets()
    ap = argparse.ArgumentParser(description="Image / file / text -> WAV (Phonon)")
    ap.add_argument("image", help="input image (jpg, png, webp, ...); with --file any file; "
                                  "with --text the message itself")
    ap.add_argument("out_wav", type=Path, help="output WAV file")
    ap.add_argument("--modem", default=DEFAULT_MODEM, metavar="MODEM",
                    choices=app.modems() + app.sstv_modes(),
                    help="default %(default)s; one of: " + ", ".join(app.modems()) + ", sstv-MODE ("
                         + ", ".join(m.removeprefix("sstv-") for m in app.sstv_modes()) + ")")
    ap.add_argument("--band", type=_band, default=None, metavar="LO-HI",
                    help="custom band in Hz for an OFDM modem, e.g. 1000-2000 (100 Hz steps, "
                         "must contain 1000-2000; default: the modem's own band)")
    ap.add_argument("--fec", choices=app.fec_names(), default=None,
                    help="ldpc: LDPC(2040,1784) rate 7/8 with soft decisions; ldpc23 / ldpc12: "
                         "rate 2/3 / 1/2, slower but several dB more robust; rs: Reed-Solomon "
                         "(default: by modem)")
    ap.add_argument("--rs-parity", type=int, default=32,
                    help="with --fec rs only: Reed-Solomon parity bytes per 255-byte "
                         "codeword, 0 = no FEC (default %(default)s)")
    ap.add_argument("--depth", type=int, default=None,
                    help="interleaving depth in codewords, 1 = none (default: by modem)")
    ap.add_argument("--repair", type=float, default=None,
                    help="fountain repair symbols, %% of K (default: by modem, 10, air 20). More = "
                         "survives more packet loss, costs the same %% of airtime")
    ap.add_argument("--fm-comp", action="store_true",
                    help="pre-tilt the audio for an FM radio's pre-emphasis: removes the "
                         "limiter's error floor at high SNR, costs ~3 dB at the threshold")
    ap.add_argument("--quality", type=int, default=pictures.DEFAULT_QUALITY,
                    help="WebP quality 0..100 (analog: %% of the detail; default %(default)s)")
    ap.add_argument("--grey", action="store_true",
                    help="send the picture in greyscale: 11-30 %% fewer bytes on photos")
    ap.add_argument("--size", default=presets["default"], choices=list(presets["sizes"]),
                    help="size limit like a video resolution: the shorter side at most N, the "
                         "longer at most N*16/9; never enlarged (default %(default)s)")
    ap.add_argument("--width", type=int, help="exact size limit instead of --size (with --height)")
    ap.add_argument("--height", type=int)
    ap.add_argument("--mode", choices=("whole", "tiles", "strips", "hybrid"), default="whole",
                    help="whole: one WebP, shortest airtime (default); tiles: independent "
                         "tiles, a lost tile is a hole; strips: from the top down, like a scan; "
                         "hybrid: a preview with a more robust modem + the picture")
    ap.add_argument("--grid", default=None,
                    help="tiles as COLSxROWS, e.g. 2x2 (default: 2x2 for tiles, 1x1 for hybrid, "
                         "about 64 rows per strip)")
    ap.add_argument("--speaker", choices=SPEAKERS, default="both",
                    help="both: mono file (default); left/right: stereo with the other "
                         "channel silent (acoustic tests from a laptop: one speaker only)")
    what = ap.add_mutually_exclusive_group()
    what.add_argument("--file", action="store_true",
                      help="send IMAGE as a file, byte for byte (any type; zlib if it helps)")
    what.add_argument("--text", action="store_true", help="IMAGE is a text message to send")
    what.add_argument("--voice", action="store_true",
                      help="IMAGE is a recording (any audio format): send it as a voice message "
                           "(Ogg/Opus 6 kbit/s, ~0.8 kB per second of speech)")
    ap.add_argument("--encrypt", action="store_true",
                    help="encrypt with a passphrase (asked for; NOT allowed on amateur bands): "
                         "Argon2id + XChaCha20-Poly1305, the name, type and content are hidden")
    ap.add_argument("--passphrase", default=None,
                    help="the passphrase for --encrypt without asking (visible in the shell history)")
    ap.add_argument("--sign", action="store_true",
                    help="sign with your key (keys.py new CALLSIGN first): legal on amateur "
                         "bands, the receiver sees who sent it and that nothing was changed")
    args = ap.parse_args()

    try:
        modem = app.with_band(args.modem, args.band)
    except ValueError as e:
        print(f"ERROR: --band: {e}")
        return 2
    max_size = ((args.width or args.height, args.height or args.width) if args.width or args.height
                else presets["sizes"][args.size])
    passphrase = ask_passphrase(args) if args.encrypt or args.passphrase else ""
    if args.sign:
        key = app.use_keys()
        signer = app.call_json("key_info")
        if not signer:
            print(f"ERROR: no signing key yet in {key}: python tools/keys.py new CALLSIGN")
            return 2
        print(f"Signed:   by {signer['callsign']}, fingerprint {signer['fingerprint']}")

    try:
        if args.file or args.text or args.voice:
            info = set_file(args, modem)
        else:
            img = pictures.open_upright(args.image)
            grid = tuple(int(v) for v in args.grid.lower().split("x")) if args.grid else None
            info = app.set_picture(img, modem, args.mode, grid, max_size, args.quality, args.grey)
            describe_picture(info, img, args)
        built = app.build(modem, args.fec, args.rs_parity, args.depth, args.repair,
                          args.fm_comp, passphrase, args.sign)
        saved = app.save_signal(args.out_wav, args.speaker)
    except (ValueError, OSError) as e:
        print(f"ERROR: {e}")
        return 2
    if passphrase:
        print("Content:  ENCRYPTED (sent as a file: no tiles or preview, shown once complete)")
    for row in built["rows"]:
        obj, label, k, n = row
        print(f"Object {obj}: {label:10s} K = {k:4d}, {n} packets")
    print(built["text"])
    print(f"Written:  {args.out_wav} ({saved['seconds']:.1f} s)")
    return 0


def describe_picture(info: dict, img, args) -> None:
    if info.get("size_text"):                     # SSTV, analog, neural: the core's line
        print(f"Image:    {img.width}x{img.height} -> {info['size_text']}")
        return
    w, h = info["sent"]
    lay = info["layout"]
    print(f"Image:    {img.width}x{img.height} -> {w}x{h} px, WebP quality {args.quality}"
          f"{' grey' if args.grey else ''}, mode {args.mode}, grid {lay['cols']}x{lay['rows']}")
    for label, size in info["parts"]:
        print(f"          {label:10s} {size:7d} bytes")
    print(f"Total:    {info['bytes']} bytes")


def set_file(args, modem: str) -> dict:
    if args.text:
        data, name = args.image.encode("utf-8"), "message.txt"
    elif args.voice:
        from phonon import audio_io, voice
        audio = audio_io.load_recording(args.image)[0]            # always 48 kHz
        data, name = voice.encode(audio, 48000), time.strftime("voice_%Y%m%d_%H%M%S.opus")
        print(f"Voice:    {len(audio) / 48000:.1f} s of audio -> {len(data)} B Ogg/Opus")
    else:
        path = Path(args.image)
        data, name = path.read_bytes(), path.name
    info = app.set_file(data, name, modem, text=args.text, voice=args.voice)
    print(info["size_text"])
    return info


def ask_passphrase(args) -> str:
    """--passphrase, or asked twice without echo."""
    print("WARNING:  encryption is NOT allowed on amateur bands; acoustic / cable / bands "
          "whose rules allow it only")
    if args.passphrase:
        return args.passphrase
    import getpass
    while True:
        a = getpass.getpass("Passphrase: ")
        if a and a == getpass.getpass("Again:      "):
            return a
        print("Empty, or the two did not match: again.")


if __name__ == "__main__":
    sys.exit(main())
