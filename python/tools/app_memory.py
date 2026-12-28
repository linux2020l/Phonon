"""Does the PC app's window leave memory behind at every frame? Asked of the BUILT program.

    & $py tools/app_memory.py [EXE] [--secs 30] [--java=-Dskiko.renderApi=DIRECT3D]     (from python/)

EXE: a Phonon.exe (default: the one of `gradlew :desktop:createDistributable`). It is started with a home folder of its
own (temporary: never the user's data or keys), does not listen or play, and draws its window at every frame of the
screen (-Dphonon.frames). After a warm-up its private memory is read for --secs seconds. Exit code 0: it does not
grow; 1: it does; 2: could not be measured.

Why the built program and not `gradlew run` or a test: the graphics driver treats a program without a console
differently, and a leak of 14.6 MB/s was seen only there (DESIGN E94). --java: more Java options, to compare ways of drawing.
"""
import argparse
import os
import pathlib
import statistics
import subprocess
import sys
import tempfile
import time

BUILT = pathlib.Path(__file__).parents[2] / "apps/desktop/build/compose/binaries/main/app/Phonon/Phonon.exe"
WARM_S = 25          # the start, the first collections of Java
MOST_MB_S = 1.0      # a leak at every frame was 14.6 MB/s


def private_mb(exe: pathlib.Path):
    """The largest process of this very file (the launcher starts itself once more), None: none runs."""
    ask = ("Get-Process -Name $env:PHONON_NAME -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:PHONON_EXE } | "
           "Measure-Object PrivateMemorySize64 -Maximum | ForEach-Object { $_.Maximum }")
    r = subprocess.run(["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True,
                       env={**os.environ, "PHONON_NAME": exe.stem, "PHONON_EXE": str(exe)})
    return int(r.stdout) / 2**20 if r.stdout.strip() else None


def main() -> int:
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("exe", nargs="?", type=pathlib.Path, default=BUILT)
    a.add_argument("--secs", type=int, default=30)
    a.add_argument("--java", default="")
    o = a.parse_args()
    exe = o.exe.resolve()
    if not exe.is_file():
        print(f"no {exe}: build it first (gradlew :desktop:createDistributable -Pdev, from apps/)")
        return 2
    if private_mb(exe) is not None:
        print("this program is running already: close it first")
        return 2
    with tempfile.TemporaryDirectory(prefix="phonon-memory-", ignore_cleanup_errors=True) as home:
        options = f'-Duser.home="{home}" -Dphonon.frames=1 {o.java}'
        # (_JAVA_OPTIONS wins over the program's own options, JAVA_TOOL_OPTIONS does not)
        p = subprocess.Popen([str(exe)], env={**os.environ, "_JAVA_OPTIONS": options},
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            time.sleep(WARM_S)
            seen = []
            t0 = time.monotonic()
            while time.monotonic() - t0 < o.secs:
                m = private_mb(exe)
                if m is None:
                    print("the program ended by itself")
                    return 2
                seen.append((time.monotonic() - t0, m))
                time.sleep(2)
        finally:
            subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
            time.sleep(1)
    # the median of the steps from look to look: a frame's leak is in every step, while Java gives tens or hundreds of MB
    # back in one (the two ends compared would hide a leak behind it, or see one that is not there)
    rate = statistics.median((b - a) / (tb - ta) for (ta, a), (tb, b) in zip(seen, seen[1:]))
    ok = rate < MOST_MB_S
    print(f"private memory {seen[0][1]:.0f} -> {seen[-1][1]:.0f} MB, usually {rate:+.2f} MB/s: " + ("OK" if ok else "FAIL, the window's frames leave memory behind"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
