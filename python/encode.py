"""Encode an image into a WAV file.

Usage:
    python encode.py IMAGE OUT.wav [--quality 50] [--width 320] [--height 240]
                     [--rs-parity 32] [--depth 4]

Example:
    python encode.py ../samples/test_card.png ../out/test_card.wav

--rs-parity and --depth must be the same for decode.py (until M6 adds
automatic mode detection).
"""

import argparse
import sys
from pathlib import Path

from imgsound import audio_io, image_codec, packets, pipeline
from imgsound.modem import MODEMS


def add_protocol_args(ap: argparse.ArgumentParser) -> None:
    """Options shared by encode.py and decode.py."""
    ap.add_argument("--modem", choices=MODEMS, default=pipeline.DEFAULT_PARAMS.modem,
                    help="modulation (default %(default)s)")
    ap.add_argument("--rs-parity", type=int, default=pipeline.DEFAULT_PARAMS.rs_parity,
                    help="Reed-Solomon parity bytes per 255-byte codeword, 0 = no FEC "
                         "(default %(default)s)")
    ap.add_argument("--depth", type=int, default=pipeline.DEFAULT_PARAMS.interleave_depth,
                    help="interleaving depth in codewords, 1 = none (default %(default)s)")


def protocol_params(args) -> pipeline.ProtocolParams:
    # Some options exist only in encode.py (--repair) or decode.py (--no-erasures).
    erasures = not getattr(args, "no_erasures", False)
    repair = getattr(args, "repair", pipeline.DEFAULT_PARAMS.repair_fraction * 100) / 100
    return pipeline.ProtocolParams(modem=args.modem, rs_parity=args.rs_parity,
                                   interleave_depth=args.depth, use_erasures=erasures,
                                   repair_fraction=repair)


def main() -> int:
    ap = argparse.ArgumentParser(description="Image -> WAV (Image Over Sound, 4-FSK + RS FEC)")
    ap.add_argument("image", type=Path, help="input image (jpg, png, webp, ...)")
    ap.add_argument("out_wav", type=Path, help="output WAV file")
    ap.add_argument("--quality", type=int, default=image_codec.DEFAULT_QUALITY,
                    help="WebP quality 0..100 (default %(default)s)")
    ap.add_argument("--width", type=int, default=image_codec.DEFAULT_MAX_SIZE[0])
    ap.add_argument("--height", type=int, default=image_codec.DEFAULT_MAX_SIZE[1])
    add_protocol_args(ap)
    ap.add_argument("--repair", type=float,
                    default=pipeline.DEFAULT_PARAMS.repair_fraction * 100,
                    help="fountain repair symbols, %% of K (default %(default)g). More = "
                         "survives more packet loss, costs the same %% of airtime")
    args = ap.parse_args()

    params = protocol_params(args)
    payload, size = image_codec.encode_image(args.image, (args.width, args.height), args.quality)
    signal = pipeline.transmit(payload, params=params)

    args.out_wav.parent.mkdir(parents=True, exist_ok=True)
    audio_io.write_wav(args.out_wav, signal, params.sample_rate)

    k = packets.n_source(len(payload), params.packet_size)
    n = params.n_symbols_sent(len(payload))
    print(f"Image:    {size[0]}x{size[1]} px, WebP quality {args.quality}")
    print(f"Payload:  {len(payload)} bytes, image ID {packets.make_image_id(payload):04x}")
    print(f"Fountain: K = {k} source symbols x {params.symbol_size} bytes, "
          f"sending {n} ({n - k} repair); any ~{k}-{k + 3} of them are enough")
    print(f"FEC:      {params.label()}")
    print(f"Modem:    {params.m.description}, {params.m.bit_rate:.0f} bit/s raw")
    print(f"Airtime:  {len(signal) / params.sample_rate:.1f} s")
    print(f"Written:  {args.out_wav}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
