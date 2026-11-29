"""Encode an image, any file or a text message into a WAV file.

Usage:
    python encode.py IMAGE OUT.wav [--modem fsk4] [--mode whole|tiles|strips|hybrid]
                     [--fec ldpc|rs] [--quality 50] [--grey] [--size 720p] [--width W --height H]
                     [--rs-parity 32] [--depth N] [--repair 10] [--fm-comp] [--band 1000-2000]
    python encode.py ANY_FILE OUT.wav --file [--modem ...]        # the file as it is
    python encode.py "message text" OUT.wav --text [--modem ...]  # a text message
    python encode.py SPEECH.wav OUT.wav --voice [--modem ...]     # a voice message (Opus 6 kbit/s)
    python encode.py IMAGE OUT.wav --sstv pd-120 [--no-vis]       # classic SSTV (not Phonon)

Modems: fsk4 (robust, 500 bit/s) or <profile>-<bpsk|qpsk|16qam> with profile
narrow (FM/SSB radio), acoustic (speaker -> mic), wide (audio cable), room
(speaker -> mic across a room), air (fast speaker -> mic up to 20 kHz, close).
--band LO-HI moves an OFDM modem to a custom band (Hz, 100 Hz steps, must
contain 1000-2000 Hz), e.g. a radio whose filter passes only 1000-2000 Hz.

Examples:
    python encode.py ../samples/test_card.png ../out/test_card.wav
    python encode.py ../samples/test_card.png ../out/fast.wav --modem narrow-qpsk
    python encode.py ../samples/test_card.png ../out/loop.wav --repair 100   # broadcast
    python encode.py ../docs/DESIGN.md ../out/design.wav --file --modem air-16qam
    python encode.py "Test, test" ../out/msg.wav --text --modem narrow-qpsk
    python encode.py ../samples/test_card.png ../out/band.wav --modem narrow-qpsk --band 1000-2000

--sstv MODE sends a classic analog SSTV picture instead (phonon/sstv.py: Martin, Scottie,
Wraase SC2, Pasokon, Robot, B/W, PD, MMSSTV MP / MR / ML; MMSSTV, QSSTV, slowrx and
Robot36 receive it); the picture is scaled and cropped to the mode's size.

decode.py needs none of these settings: every segment header announces them.
"""

import argparse
import dataclasses
import sys
from pathlib import Path

from phonon import audio_io, filedata, image_codec, ldpc, packets, pipeline, voice
from phonon.modem import MODEMS, band_problem, split_band, supports_band, with_band


def add_protocol_args(ap: argparse.ArgumentParser) -> None:
    """Options shared by encode.py and decode.py."""
    ap.add_argument("--modem", choices=MODEMS, default=pipeline.DEFAULT_PARAMS.modem,
                    help="modulation (default %(default)s)")
    ap.add_argument("--band", type=_band, default=None, metavar="LO-HI",
                    help="custom band in Hz for an OFDM modem, e.g. 1000-2000 (100 Hz steps, "
                         "must contain 1000-2000; default: the modem's own band)")
    ap.add_argument("--fec", choices=["rs", *ldpc.CODES], default=None,
                    help="ldpc: LDPC(2040,1784) rate 7/8 with soft decisions; ldpc23 / ldpc12: "
                         "rate 2/3 / 1/2, slower but several dB more robust; rs: Reed-Solomon "
                         "(hard bytes, erasures), 2-4 dB worse on OFDM (default: by modem, "
                         "fsk4 7/8, BPSK/QPSK 1/2, 16QAM 2/3)")
    ap.add_argument("--rs-parity", type=int, default=pipeline.DEFAULT_PARAMS.rs_parity,
                    help="with --fec rs only: Reed-Solomon parity bytes per 255-byte "
                         "codeword, 0 = no FEC (default %(default)s)")
    ap.add_argument("--depth", type=int, default=None,
                    help="interleaving depth in codewords, 1 = none (default: by modem, 4; "
                         "air: enough for 8 OFDM symbols per block)")


def _band(text: str) -> tuple[int, int]:
    """argparse type for --band: "1000-2000" -> (1000, 2000), or an error message."""
    try:
        band = split_band("x@" + text)[1]
    except ValueError:
        raise argparse.ArgumentTypeError("expected LO-HI in Hz, e.g. 1000-2000") from None
    problem = band_problem(band)
    if problem:
        raise argparse.ArgumentTypeError(problem)
    return band


def protocol_params(args) -> pipeline.ProtocolParams:
    # Some options exist only in encode.py (--repair) or decode.py (--no-erasures).
    erasures = not getattr(args, "no_erasures", False)
    repair = getattr(args, "repair", None)          # None = by modem (default_repair)
    repair = None if repair is None else repair / 100
    band = getattr(args, "band", None)
    if band is not None and not supports_band(args.modem):
        raise SystemExit(f"--band: {args.modem} takes no custom band (only the OFDM modems)")
    return pipeline.ProtocolParams(modem=with_band(args.modem, band),
                                   rs_parity=0 if args.fec in ldpc.CODES else args.rs_parity,
                                   interleave_depth=args.depth, use_erasures=erasures,
                                   repair_fraction=repair, fec=args.fec)


def main() -> int:
    ap = argparse.ArgumentParser(description="Image / file / text -> WAV (Phonon)")
    ap.add_argument("image", help="input image (jpg, png, webp, ...); with --file any file; "
                                  "with --text the message itself")
    ap.add_argument("out_wav", type=Path, help="output WAV file")
    ap.add_argument("--quality", type=int, default=image_codec.DEFAULT_QUALITY,
                    help="WebP quality 0..100 (default %(default)s)")
    ap.add_argument("--grey", action="store_true",
                    help="send the picture in greyscale: 11-30 %% fewer bytes on photos")
    ap.add_argument("--size", default=image_codec.DEFAULT_SIZE,
                    choices=list(image_codec.SIZE_PRESETS) + ["original"],
                    help="size limit like a video resolution: the shorter side at most N, the "
                         "longer at most N*16/9; never enlarged (default %(default)s)")
    ap.add_argument("--width", type=int, help="exact size limit instead of --size (with --height)")
    ap.add_argument("--height", type=int)
    add_protocol_args(ap)
    ap.add_argument("--repair", type=float, default=None,
                    help="fountain repair symbols, %% of K (default: by modem, 10, air 20). More = "
                         "survives more packet loss, costs the same %% of airtime")
    ap.add_argument("--fm-comp", action="store_true",
                    help="pre-tilt the audio for an FM radio's pre-emphasis: removes the "
                         "limiter's error floor at high SNR, costs ~3 dB at the threshold")
    ap.add_argument("--mode", choices=image_codec.MODES, default="whole",
                    help="whole: one WebP, shortest airtime (default); tiles: independent "
                         "tiles, a lost tile is a hole; hybrid: a preview with a more robust "
                         "modem + the picture, ~+50%% airtime, a blurry picture ~4 dB earlier")
    ap.add_argument("--speaker", choices=audio_io.SPEAKERS, default="both",
                    help="both: mono file (default); left/right: stereo with the other "
                         "channel silent (acoustic tests from a laptop: one speaker only)")
    ap.add_argument("--grid", default=None,
                    help="tiles as COLSxROWS, e.g. 2x2 (default: 2x2 for tiles, 1x1 for hybrid)")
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
    from phonon import sstv
    ap.add_argument("--sstv", choices=list(sstv.MODES), default=None, metavar="MODE",
                    help="classic SSTV instead of Phonon: " + ", ".join(sstv.MODES))
    ap.add_argument("--no-vis", action="store_true",
                    help="with --sstv: no VIS code in front (receivers must find the mode)")
    args = ap.parse_args()
    if args.sstv:
        return encode_sstv(args)
    if args.width or args.height:
        args.max_size = (args.width or args.height, args.height or args.width)
    else:
        args.max_size = (image_codec.ORIGINAL_SIZE if args.size == "original"
                         else image_codec.SIZE_PRESETS[args.size])
    from phonon import rust_core
    rust_core.enable()                 # the Rust core builds the signal (PHONON_CORE=0: Python)

    params = dataclasses.replace(protocol_params(args), fm_emphasis_comp=args.fm_comp)
    args.passphrase = ask_passphrase(args) if args.encrypt or args.passphrase else None
    args.signer = None
    if args.sign:
        from phonon import signing
        try:
            args.signer = signing.Signer.load()
        except FileNotFoundError:
            print("ERROR: no signing key yet: python keys.py new CALLSIGN")
            return 2
        print(f"Signed:   by {args.signer.callsign}, fingerprint "
              f"{signing.fingerprint(args.signer.public_key)}")
    if args.file or args.text or args.voice:
        return send_file(args, params)
    grid = tuple(int(v) for v in args.grid.lower().split("x")) if args.grid else None
    if args.passphrase or args.signer:
        # A sealed / signed picture is one WebP sent as a file (filedata.encode_image):
        # no tiles or preview, it is shown only once it is complete (and opened).
        layout, objects = image_codec.encode_layers(Path(args.image), "whole",
                                                    args.max_size, args.quality,
                                                    None, grey=args.grey)
        print(f"Image:    {layout.width}x{layout.height} px, WebP quality {args.quality}, "
              f"{len(objects[0])} B, sent {'encrypted' if args.passphrase else 'signed'} as a file")
        args.picture_webp = objects[0]
        return send_file(args, params)
    layout, objects = image_codec.encode_layers(Path(args.image), args.mode,
                                                args.max_size, args.quality, grid,
                                                grey=args.grey)
    signal = pipeline.transmit_objects(objects, layout, params=params)

    args.out_wav.parent.mkdir(parents=True, exist_ok=True)
    audio_io.write_wav(args.out_wav, signal, params.sample_rate, args.speaker)

    sizes = [len(o) for o in objects]
    repairs = pipeline.object_repairs(layout, sizes, params)
    print(f"Image:    {layout.width}x{layout.height} px, WebP quality {args.quality}"
          f"{' grey' if args.grey else ''}, "
          f"mode {args.mode}, grid {layout.cols}x{layout.rows}")
    for o, (size, r) in enumerate(zip(sizes, repairs)):
        what = ("preview" if layout.mode == image_codec.LAYOUT_PREVIEW and o == 0
                else f"tile {o - layout.first_tile_obj}" if layout.n_tiles > 1 else "picture")
        k = packets.n_source(size, params.packet_size)
        print(f"Object {o}: {what:8s} {size:6d} bytes, K = {k:3d}, +{r:.0%} repair")
    print(f"Total:    {sum(sizes)} bytes, image ID {packets.make_image_id(*objects):04x}")
    print(f"FEC:      {params.label()}")
    print(f"Modem:    {params.m.description}, {params.m.bit_rate:.0f} bit/s raw")
    print(f"Airtime:  {len(signal) / params.sample_rate:.1f} s "
          f"(preamble + header every ~{pipeline.SYNC_INTERVAL_S:.0f} s)")
    print(f"Written:  {args.out_wav}")
    return 0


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


def send_file(args, params) -> int:
    picture = getattr(args, "picture_webp", None)
    if picture is not None:
        data, name = picture, "picture.webp"
    elif args.text:
        data, name = args.image.encode("utf-8"), filedata.TEXT_NAME
    elif args.voice:
        audio, rate = audio_io.load_recording(args.image)[0], 48000   # always 48 kHz
        data, name = voice.encode(audio, rate), filedata.voice_name()
        print(f"Voice:    {len(audio) / rate:.1f} s of audio -> {len(data)} B Ogg/Opus")
    else:
        path = Path(args.image)
        data, name = path.read_bytes(), path.name
    try:
        layout, objects = filedata.encode(data, name, params, text=args.text,
                                          voice=args.voice, image=picture is not None,
                                          passphrase=args.passphrase,
                                          signer=getattr(args, "signer", None))
    except filedata.FileTooLarge as e:
        print(f"ERROR: {e}")
        return 2
    warn, _ = filedata.limits(params.modem)
    on_air = sum(len(o) for o in objects)
    signal = pipeline.transmit_objects(objects, layout, codec=packets.CODEC_FILE, params=params)
    args.out_wav.parent.mkdir(parents=True, exist_ok=True)
    audio_io.write_wav(args.out_wav, signal, params.sample_rate, args.speaker)
    kind = ("Picture" if picture is not None else "Text" if args.text
            else "Voice" if args.voice else "File")
    print(f"{kind + ':':9} {name}, {filedata.describe_size(len(data))}, "
          f"on air {filedata.describe_size(on_air)} (with its name"
          f"{', zlib' if on_air < len(data) else ''}"
          f"{', ENCRYPTED' if args.passphrase else ''}), {len(objects)} object(s)")
    if on_air > warn:
        print(f"WARNING:  more than {filedata.describe_size(warn)} for {params.modem}")
    print(f"FEC:      {params.label()}")
    print(f"Airtime:  {len(signal) / params.sample_rate:.1f} s")
    print(f"Written:  {args.out_wav}")
    return 0


def encode_sstv(args) -> int:
    """Classic SSTV: the picture as one FM tone, no protocol (phonon/sstv.py)."""
    from phonon import sstv
    m = sstv.MODES[args.sstv]
    signal = sstv.transmit(args.image, m, vis=not args.no_vis)
    args.out_wav.parent.mkdir(parents=True, exist_ok=True)
    audio_io.write_wav(args.out_wav, signal, sstv.SR, args.speaker)
    print(f"SSTV:     {m.name} ({m.family}), {m.width}x{m.height}, "
          f"{'no VIS' if args.no_vis else f'VIS {m.vis:#x}'}")
    print(f"Written:  {args.out_wav} ({len(signal) / sstv.SR:.1f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
