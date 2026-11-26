"""Pass a WAV file through a simulated channel (so you can listen to / decode it).

Usage:
    python simulate.py IN.wav OUT.wav --channel fm [--snr 6] [--offset 30] [--seed 1]

Channels: ideal, cable, fm, ssb, acoustic (see imgsound/channel.py).
--ir REC_ir.wav adds a MEASURED impulse response (written by probe.py / hwtest.py).
--snr is in dB, in a 3 kHz bandwidth. Without --snr no noise is added.

Example:
    python simulate.py ../out/test.wav ../out/test_fm.wav --channel fm --snr 8
    python decode.py ../out/test_fm.wav ../out/test_fm_rx.png
"""

import argparse
import dataclasses
import sys
from pathlib import Path

import numpy as np

from imgsound import audio_io, channel


def main() -> int:
    ap = argparse.ArgumentParser(description="Simulate a radio/acoustic channel on a WAV file")
    ap.add_argument("in_wav", type=Path)
    ap.add_argument("out_wav", type=Path)
    ap.add_argument("--channel", choices=channel.MODELS, default="fm")
    ap.add_argument("--snr", type=float, default=None, help="SNR in dB (3 kHz bandwidth)")
    ap.add_argument("--offset", type=float, default=None,
                    help="override frequency offset, Hz (any channel)")
    ap.add_argument("--seed", type=int, default=None, help="noise seed (repeatable runs)")
    ap.add_argument("--ppm", type=float, default=None,
                    help="sound-card clock error between TX and RX, ppm")
    ap.add_argument("--ir", type=Path, default=None,
                    help="measured impulse response WAV (REC_ir.wav from probe.py/hwtest.py); "
                         "replaces the channel's echoes, use with --channel ideal")
    ap.add_argument("--snr-ref", choices=["average", "peak"], default="average",
                    help="SNR against mean power or against the peak level")
    ap.add_argument("--hand", default=None, metavar="DELAY_MS,GAIN,AMP_CM,HZ",
                    help="a moving reflector (a hand waved near speaker or mic): echo at "
                         "DELAY_MS with relative GAIN, moving +-AMP_CM at HZ; e.g. 0.5,0.32,10,1")
    ap.add_argument("--move", default=None, metavar="AMP_CM,HZ",
                    help="the phone itself moves +-AMP_CM at HZ (Doppler of the whole signal); "
                         "e.g. 5,1 = 0.31 m/s")
    args = ap.parse_args()

    model = channel.MODELS[args.channel]
    if args.ir is not None:
        model = channel.measured_model(args.ir, model)
    if args.hand is not None:
        d_ms, gain, amp_cm, hz = (float(v) for v in args.hand.split(","))
        model = dataclasses.replace(model, moving_echo=(d_ms / 1000, gain, amp_cm / 100, hz))
    if args.move is not None:
        amp_cm, hz = (float(v) for v in args.move.split(","))
        model = dataclasses.replace(model, moving_source=(amp_cm / 100, hz))
    if args.offset is not None:
        model = dataclasses.replace(model, freq_offset_hz=args.offset)
    if args.ppm is not None:
        model = dataclasses.replace(model, clock_ppm=args.ppm)

    x, fs = audio_io.read_wav(args.in_wav)
    y = channel.simulate(x, model, fs, args.snr, np.random.default_rng(args.seed), args.snr_ref)

    # Keep the output inside -1..1 so the WAV is not clipped on writing.
    # (Gain does not matter to the receiver; clipping would.)
    peak = np.max(np.abs(y))
    if peak > 0.99:
        y = y * (0.99 / peak)

    args.out_wav.parent.mkdir(parents=True, exist_ok=True)
    audio_io.write_wav(args.out_wav, y, fs)
    snr = "no noise" if args.snr is None else f"SNR {args.snr:g} dB"
    print(f"Channel:  {model.name} ({model.description}), offset {model.freq_offset_hz:g} Hz, {snr}")
    print(f"Written:  {args.out_wav}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
