"""Encode an image into a WAV file.

Usage:
    python encode.py IMAGE OUT.wav [--quality 50] [--width 320] [--height 240]

Example:
    python encode.py ../samples/test_card.png ../out/test_card.wav
"""

import argparse
import sys
from pathlib import Path

from imgsound import audio_io, image_codec, pipeline
from imgsound.modem_fsk import FskParams


def main() -> int:
    ap = argparse.ArgumentParser(description="Image -> WAV (Image Over Sound, M1: 4-FSK)")
    ap.add_argument("image", type=Path, help="input image (jpg, png, webp, ...)")
    ap.add_argument("out_wav", type=Path, help="output WAV file")
    ap.add_argument("--quality", type=int, default=image_codec.DEFAULT_QUALITY,
                    help="WebP quality 0..100 (default %(default)s)")
    ap.add_argument("--width", type=int, default=image_codec.DEFAULT_MAX_SIZE[0])
    ap.add_argument("--height", type=int, default=image_codec.DEFAULT_MAX_SIZE[1])
    args = ap.parse_args()

    params = FskParams()
    payload, size = image_codec.encode_image(args.image, (args.width, args.height), args.quality)
    signal = pipeline.transmit(payload, params=params)

    args.out_wav.parent.mkdir(parents=True, exist_ok=True)
    audio_io.write_wav(args.out_wav, signal, params.sample_rate)

    print(f"Image:    {size[0]}x{size[1]} px, WebP quality {args.quality}")
    print(f"Payload:  {len(payload)} bytes")
    print(f"Modem:    4-FSK, {params.baud} baud, {params.bit_rate} bit/s")
    print(f"Airtime:  {len(signal) / params.sample_rate:.1f} s")
    print(f"Written:  {args.out_wav}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
