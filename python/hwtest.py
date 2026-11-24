"""Hardware test in one file: play it, record it, check the recording.

Usage:
    python hwtest.py make [--image IMG] [--out ../out/hwtest/hwtest.wav] [--modems M1 M2 ...]
    python hwtest.py check RECORDING [--schedule ../out/hwtest/hwtest.json]

`make` writes the test WAV (probe + one transmission per modem) and,
next to it, a schedule (.json) that says where each part is. Play the WAV
through the path under test while recording (start recording BEFORE playback,
stop AFTER it ends). `check` reads the recording (WAV, M4A, MP3, any sample
rate), prints the channel report and a table of what each modem received, and
saves the pictures that arrived next to the recording.
See imgsound/hwtest.py and docs/HARDWARE_TESTS.md.

Example:
    python hwtest.py make
    python hwtest.py check ../out/hwtest/rec_1m.m4a
"""

import argparse
import sys
from pathlib import Path

from imgsound import audio_io, hwtest, pipeline, probe
import probe as probe_cli  # the probe.py script next to this one: report + plot


def _spec(text: str) -> str:
    """argparse check of a MODEM or MODEM/FEC name."""
    try:
        pipeline.params_from_spec(text)
    except ValueError as e:
        raise argparse.ArgumentTypeError(str(e))
    return text


def main() -> int:
    ap = argparse.ArgumentParser(description="One-file hardware test")
    sub = ap.add_subparsers(dest="cmd", required=True)
    mk = sub.add_parser("make", help="write the test WAV and its schedule")
    mk.add_argument("--image", type=Path, default=Path("../samples/test_card.png"))
    mk.add_argument("--out", type=Path, default=Path("../out/hwtest/hwtest.wav"))
    mk.add_argument("--modems", nargs="+", type=_spec, default=hwtest.MODEMS,
                    help="modems to include, MODEM or MODEM/FEC, e.g. narrow-qpsk/ldpc12 "
                         "(default: the acoustic set %(default)s)")
    mk.add_argument("--speaker", choices=audio_io.SPEAKERS, default="left",
                    help="left (default): stereo file, right channel silent, so a laptop "
                         "plays it from ONE speaker (two speakers = comb filter, run 5); "
                         "right; both: mono, every speaker")
    ck = sub.add_parser("check", help="analyze a recording of the test WAV")
    ck.add_argument("recording", type=Path)
    ck.add_argument("--schedule", type=Path, default=Path("../out/hwtest/hwtest.json"))
    args = ap.parse_args()

    if args.cmd == "make":
        x, schedule = hwtest.build(args.image, args.modems)
        args.out.parent.mkdir(parents=True, exist_ok=True)
        audio_io.write_wav(args.out, x, hwtest.FS, args.speaker)
        sched_path = args.out.with_suffix(".json")
        hwtest.save_schedule(sched_path, schedule)
        print(f"Image:     {args.image} ({schedule['image_bytes']} bytes as WebP)")
        print(f"  probe            {len(probe.make_probe()) / hwtest.FS:6.1f} s")
        for s in schedule["sections"]:
            print(f"  {s['modem']:22s} {s['length'] / hwtest.FS:6.1f} s")
        print(f"Written:   {args.out} ({len(x) / hwtest.FS / 60:.1f} min, speaker: "
              f"{args.speaker}) and {sched_path}")
        return 0

    if not args.schedule.exists():
        print(f"ERROR: schedule {args.schedule} not found: run 'python hwtest.py make' first "
              "(the same one whose WAV you played)")
        return 2
    schedule = hwtest.load_schedule(args.schedule)
    x, rate_in = audio_io.load_recording(args.recording, hwtest.FS)
    try:
        report, results = hwtest.check(x, schedule)
    except probe.ProbeError as e:
        print(f"ERROR: {e}")
        return 2

    probe_cli.print_report(report, rate_in)
    plot_path = args.recording.with_name(args.recording.stem + "_probe.png")
    if probe_cli.plot(report, args.recording.name, plot_path):
        print(f"Plot:      {plot_path}")
    ir_path = args.recording.with_name(args.recording.stem + "_ir.wav")
    probe.save_impulse_response(ir_path, report)
    print(f"Impulse:   {ir_path}  (for simulate.py / sweep.py --ir)")
    print()
    print("Modem            Result")
    for r in results:
        if not r.found:
            line = f"nothing received ({r.error})"
        elif r.ok:
            line = "OK, picture intact"
        else:
            line = (f"FAILED: {r.codewords_ok}/{r.codewords_total} codewords OK, "
                    f"{r.objects_complete}/{r.objects_total} objects complete")
        if r.picture is not None:
            tag = r.modem.replace("/", "_")   # "acoustic-qpsk/ldpc12" -> a file name
            out = args.recording.with_name(f"{args.recording.stem}_{tag}.png")
            r.picture.image.save(out)
            line += f"  -> {out.name}"
        print(f"  {r.modem:22s} {line}")
    return 0 if all(r.ok for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
