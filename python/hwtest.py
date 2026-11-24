"""Hardware test in one file: play it, record it, check the recording.

Usage:
    python hwtest.py make [--image IMG] [--out ../out/hwtest/hwtest.wav] [--modems M1 M2 ...]
    python hwtest.py check RECORDING [--schedule ../out/hwtest/hwtest.json]
    python hwtest.py watch FOLDER [--schedule ...] [--into ../out/hwtest]

`make` writes the test WAV (probe + one transmission per modem) and,
next to it, a schedule (.json) that says where each part is. Play the WAV
through the path under test while recording (start recording BEFORE playback,
stop AFTER it ends). `check` reads the recording (WAV, M4A, MP3, any sample
rate), prints the channel report and a table of what each modem received, and
saves the pictures that arrived next to the recording. `watch` waits for new
recordings to appear in a folder (e.g. where the phone's files arrive) and runs
`check` on each: copied to out/hwtest/runN/ (the next free N), impulse response
to out/hwtest/ir/runN_ir.wav. Files already in the folder are ignored.
See imgsound/hwtest.py and docs/HARDWARE_TESTS.md.

Example:
    python hwtest.py make
    python hwtest.py check ../out/hwtest/rec_1m.m4a
    python hwtest.py watch "C:/path/to/folder/with/recordings"
"""

import argparse
import re
import shutil
import sys
import time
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
    wa = sub.add_parser("watch", help="check every new recording that appears in a folder")
    wa.add_argument("folder", type=Path)
    wa.add_argument("--schedule", type=Path, default=Path("../out/hwtest/hwtest.json"))
    wa.add_argument("--into", type=Path, default=Path("../out/hwtest"),
                    help="where runN/ and ir/ are (default: %(default)s)")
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
    if args.cmd == "watch":
        return watch(args.folder, args.schedule, args.into)
    return check(args.recording, args.schedule)


AUDIO_SUFFIXES = {".wav", ".m4a", ".mp3", ".ogg", ".aac", ".flac"}
POLL_S = 2.0


def _recordings(folder: Path) -> list[Path]:
    return sorted(p for p in folder.iterdir() if p.suffix.lower() in AUDIO_SUFFIXES)


def _next_run_dir(root: Path) -> Path:
    """root/runN for the first N above every existing runN folder."""
    numbers = [int(m.group(1)) for d in root.glob("run*")
               if (m := re.fullmatch(r"run(\d+)", d.name))]
    return root / f"run{max(numbers, default=0) + 1}"


def watch(folder: Path, schedule: Path, root: Path) -> int:
    """Poll `folder`; check every recording that appears after the start.

    A file counts as complete when its size has not changed between two polls
    (a download or a copy writes it piece by piece). Ctrl+C stops."""
    if not folder.is_dir():
        print(f"ERROR: folder {folder} not found")
        return 2
    seen = set(_recordings(folder))      # already there: not new
    sizes: dict[Path, int] = {}
    print(f"Watching {folder} for new recordings ({', '.join(sorted(AUDIO_SUFFIXES))}); "
          f"{len(seen)} existing files ignored. Ctrl+C to stop.", flush=True)
    try:
        while True:
            for p in _recordings(folder):
                if p in seen:
                    continue
                size = p.stat().st_size
                if size == 0 or sizes.get(p) != size:
                    sizes[p] = size      # still being written: look again next poll
                    continue
                seen.add(p)
                run_dir = _next_run_dir(root)
                run_dir.mkdir(parents=True)
                dst = run_dir / p.name
                shutil.copy2(p, dst)
                print(f"\n=== New recording {p.name} -> {dst}", flush=True)
                ir_path = root / "ir" / f"{run_dir.name}_ir.wav"
                ir_path.parent.mkdir(exist_ok=True)
                try:
                    check(dst, schedule, ir_path)
                except Exception as e:   # a bad file must not stop the watcher
                    print(f"ERROR while checking {dst}: {e!r}")
                print(f"=== Done; watching {folder} again.", flush=True)
            time.sleep(POLL_S)
    except KeyboardInterrupt:
        print("Stopped.")
        return 0


def check(recording: Path, schedule_path: Path, ir_path: Path | None = None) -> int:
    """Analyze one recording; print the report and the table of modems.
    ir_path: where to save the impulse response (default: next to the recording)."""
    schedule = hwtest.load_schedule(schedule_path)
    x, rate_in = audio_io.load_recording(recording, hwtest.FS)
    try:
        report, results = hwtest.check(x, schedule)
    except probe.ProbeError as e:
        print(f"ERROR: {e}")
        return 2

    probe_cli.print_report(report, rate_in)
    plot_path = recording.with_name(recording.stem + "_probe.png")
    if probe_cli.plot(report, recording.name, plot_path):
        print(f"Plot:      {plot_path}")
    ir_path = ir_path or recording.with_name(recording.stem + "_ir.wav")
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
            out = recording.with_name(f"{recording.stem}_{tag}.png")
            r.picture.image.save(out)
            line += f"  -> {out.name}"
        print(f"  {r.modem:22s} {line}")
    return 0 if all(r.ok for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
