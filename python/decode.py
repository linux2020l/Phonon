"""Decode a WAV file back into an image.

Usage:
    python decode.py IN.wav OUT_IMAGE [--rs-parity 32] [--depth 4]

If OUT_IMAGE ends in .webp, the received bytes are written as-is (bit-exact).
Any other extension (.png, .jpg, ...) converts the image to that format.

Exit codes: 0 = image complete, 1 = not enough packets (no image written),
            2 = nothing could be received.

Example:
    python decode.py ../out/test_card.wav ../out/test_card_rx.png
"""

import argparse
import sys
from pathlib import Path

from encode import add_protocol_args, protocol_params
from imgsound import audio_io, image_codec, packets, pipeline


def main() -> int:
    ap = argparse.ArgumentParser(description="WAV -> image (Image Over Sound, 4-FSK + RS FEC)")
    ap.add_argument("in_wav", type=Path, help="input WAV file (recording)")
    ap.add_argument("out_image", type=Path, help="output image (.webp = raw bytes)")
    add_protocol_args(ap)
    ap.add_argument("--no-erasures", action="store_true",
                    help="do not mark weak bytes as RS erasures (for comparison)")
    args = ap.parse_args()

    params = protocol_params(args)
    samples, sample_rate = audio_io.read_wav(args.in_wav)
    if sample_rate != params.sample_rate:
        print(f"ERROR: WAV is {sample_rate} Hz, only {params.sample_rate} Hz is supported")
        return 2

    try:
        r = pipeline.receive(samples, params)
    except pipeline.ReceiveError as e:
        print(f"ERROR: {e}")
        return 2

    codec = packets.CODEC_NAMES.get(r.codec, f"unknown({r.codec})")
    print(f"Preamble: found at {r.preamble_start_s:.3f} s, score {r.preamble_score:.2f}, "
          f"freq offset {r.freq_offset_hz:+.1f} Hz, clock drift tracked {r.timing_drift:+.0f} samples")
    print(f"Image:    ID {r.image_id:04x}, codec {codec}, {r.payload_len} bytes")
    print(f"FEC:      {params.label()}: {r.codewords_total - r.codewords_failed}/"
          f"{r.codewords_total} codewords OK, {r.bytes_corrected} bytes corrected")
    print(f"Fountain: {r.symbols_received} symbols received, K = {r.k} needed, "
          f"{r.k - len(r.source_missing)}/{r.k} source symbols recovered")

    if not r.ok:
        print("RESULT:   incomplete image, nothing written")
        return 1

    args.out_image.parent.mkdir(parents=True, exist_ok=True)
    if args.out_image.suffix.lower() == ".webp":
        args.out_image.write_bytes(r.payload)
    else:
        image_codec.decode_image(r.payload).save(args.out_image)
    print(f"RESULT:   OK, written {args.out_image}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
