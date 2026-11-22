"""Decode a WAV file back into an image.

Usage:
    python decode.py IN.wav OUT_IMAGE

If OUT_IMAGE ends in .webp, the received bytes are written as-is (bit-exact).
Any other extension (.png, .jpg, ...) converts the image to that format.

Exit codes: 0 = OK, 1 = received but CRC mismatch (image corrupted),
            2 = nothing could be received.

Example:
    python decode.py ../out/test_card.wav ../out/test_card_rx.webp
"""

import argparse
import sys
from pathlib import Path

from imgsound import audio_io, framing, image_codec, pipeline
from imgsound.modem_fsk import FskParams


def main() -> int:
    ap = argparse.ArgumentParser(description="WAV -> image (Image Over Sound, M1: 4-FSK)")
    ap.add_argument("in_wav", type=Path, help="input WAV file (recording)")
    ap.add_argument("out_image", type=Path, help="output image (.webp = raw bytes)")
    args = ap.parse_args()

    samples, sample_rate = audio_io.read_wav(args.in_wav)
    params = FskParams()
    if sample_rate != params.sample_rate:
        print(f"ERROR: WAV is {sample_rate} Hz, M1 supports only {params.sample_rate} Hz")
        return 2

    try:
        result = pipeline.receive(samples, params)
    except pipeline.ReceiveError as e:
        print(f"ERROR: {e}")
        return 2

    codec = framing.CODEC_NAMES.get(result.header.codec, f"unknown({result.header.codec})")
    print(f"Preamble: found at {result.preamble_start_s:.3f} s, score {result.preamble_score:.2f}, "
          f"freq offset {result.freq_offset_hz:+.1f} Hz")
    print(f"Header:   v{result.header.version}, codec {codec}, {result.header.payload_len} bytes")
    print(f"CRC:      {'OK' if result.crc_ok else 'MISMATCH - image is corrupted'}")

    args.out_image.parent.mkdir(parents=True, exist_ok=True)
    if args.out_image.suffix.lower() == ".webp":
        args.out_image.write_bytes(result.payload)
    else:
        try:
            image_codec.decode_image(result.payload).save(args.out_image)
        except Exception as e:  # corrupted data may not decode at all
            print(f"ERROR: cannot decode image: {e}")
            return 1
    print(f"Written:  {args.out_image}")

    return 0 if result.crc_ok else 1


if __name__ == "__main__":
    sys.exit(main())
