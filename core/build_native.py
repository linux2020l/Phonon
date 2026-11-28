"""Build the native core's C library (core/phonon-ffi) for this PC and put it where
phonon/native.py finds it (python/phonon/_native/, not in git). Run from anywhere:

    python core/build_native.py

The Android build does its own (android/app/build.gradle.kts, task buildRustLibs)."""
import os
import shutil
import subprocess
import sys
from pathlib import Path

CORE = Path(__file__).resolve().parent
DEST = CORE.parent / "python" / "phonon" / "_native"
NAME = {"win32": "phonon_ffi.dll", "darwin": "libphonon_ffi.dylib"}.get(sys.platform,
                                                                          "libphonon_ffi.so")

cargo = shutil.which("cargo") or str(Path.home() / ".cargo" / "bin" / "cargo")
subprocess.run([cargo, "build", "--release", "-p", "phonon-ffi"], cwd=CORE, check=True)
target = Path(os.environ.get("CARGO_TARGET_DIR", CORE / "target"))
DEST.mkdir(exist_ok=True)
shutil.copy2(target / "release" / NAME, DEST / NAME)
print(f"-> {DEST / NAME}")
