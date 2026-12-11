"""COFDMTV (aicodix) as a comparison system for compare.py.

A test tool only, NOT part of our protocol. COFDMTV is the picture mode of aicodix's
Android apps shredpix (TX) and assempix (RX), 0BSD, by Ahmet Inan: OFDM with 6.25 Hz
carriers, differential QPSK / 8PSK, a systematic polar code of rate ~2/3, ONE frame of
exactly 5380 bytes (a smaller picture is padded with zeros, as the app does), modes 6-13
from 1600 to 3200 Hz wide and 8-24 s long.

The apps' modem is plain C++ headers; python/lab/cofdmtv/cofdmtv_tx.cpp / _rx.cpp replace
their JNI file by a main() reading and writing raw int16 audio at 8 kHz, the app's
default rate (where its encoder runs 4 PAPR-reduction passes; 1 at 48 kHz): resampled to
and from our 48 kHz here, as bench_codec2.py does. Build once:

    python lab/bench_cofdmtv.py build

clones both apps into the repository's ignored lab/cofdmtv/ and compiles the two tools
into lab/cofdmtv/bin/ with clang-cl from the Android NDK (MSVC's cl cannot compile the
GCC-style vector casts of their SIMD headers) and MSVC's headers and linker.

    python lab/bench_cofdmtv.py check

sends random 5380 bytes in every mode through no channel: every mode must decode them.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from phonon import audio_io  # noqa: E402

FS = 48000
FS_MODEM = 8000   # the app's default sample rate
# The app's modes: name -> (mode number, bandwidth Hz). Bandwidths: the apps' READMEs.
MODES = {
    "cofdmtv6": (6, 2700), "cofdmtv7": (7, 2500), "cofdmtv8": (8, 2500), "cofdmtv9": (9, 2250),
    "cofdmtv10": (10, 3200), "cofdmtv11": (11, 2400), "cofdmtv12": (12, 2400),
    "cofdmtv13": (13, 1600),
}
PAYLOAD = 5380
ROOT = Path(__file__).resolve().parents[2]
LAB = ROOT / "lab" / "cofdmtv"
BIN = LAB / "bin"
SRC = Path(__file__).resolve().parent / "cofdmtv"
NDK_CLANG = Path(os.path.expandvars(
    r"%LOCALAPPDATA%\Android\Sdk\ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin\clang-cl.exe"))
VCVARS = Path(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat")


def carrier_hz(mode: str) -> int:
    """The app's default centre, 1500 Hz, raised to bandwidth / 2 + 50 when the band
    would reach below 0 Hz (shredpix MainActivity: minCarrierFrequency)."""
    return max(1500, MODES[mode][1] // 2 + 50)


def _exe(name: str) -> Path:
    p = BIN / f"{name}.exe"
    if not p.exists():
        raise FileNotFoundError(f"{p} missing: run 'python lab/bench_cofdmtv.py build' first")
    return p


def transmit(data: bytes, mode: str) -> np.ndarray:
    """Float audio at 48 kHz (full scale 1.0) carrying data (at most 5380 bytes)."""
    if len(data) > PAYLOAD:
        raise ValueError(f"{len(data)} bytes: COFDMTV carries at most {PAYLOAD}")
    with tempfile.TemporaryDirectory() as d:
        pay, out = Path(d) / "p.bin", Path(d) / "tx.raw"
        pay.write_bytes(data)
        subprocess.run([_exe("cofdmtv_tx"), out, str(MODES[mode][0]), str(carrier_hz(mode)), pay],
                       check=True, capture_output=True)
        x = np.fromfile(out, dtype="<i2").astype(np.float64) / 32767
        return audio_io.resample(x, FS_MODEM, FS)


def receive(rx: np.ndarray, data: bytes, mode: str) -> bool:
    """True if the receiver decoded a frame whose payload starts with data.

    The audio is scaled to an RMS of -20 dBFS before the int16 conversion, as a sound
    card's input level would be set; peaks above full scale are clipped."""
    rx = audio_io.resample(np.asarray(rx, dtype=np.float64), FS, FS_MODEM)
    rms = float(np.sqrt(np.mean(np.square(rx)))) or 1.0
    pcm = np.clip(rx * (0.1 / rms) * 32767, -32768, 32767).astype("<i2")
    with tempfile.TemporaryDirectory() as d:
        inp, out = Path(d) / "rx.raw", Path(d) / "p.bin"
        pcm.tofile(inp)
        r = subprocess.run([_exe("cofdmtv_rx"), inp, out], capture_output=True)
        return r.returncode == 0 and out.exists() and out.read_bytes()[: len(data)] == data


def build() -> None:
    """Clone shredpix / assempix into lab/cofdmtv/ and compile the two tools."""
    LAB.mkdir(parents=True, exist_ok=True)
    for app in ("shredpix", "assempix"):
        if not (LAB / app).exists():
            subprocess.run(["git", "clone", "--depth", "1", f"https://github.com/aicodix/{app}.git",
                            str(LAB / app)], check=True)
    BIN.mkdir(exist_ok=True)
    # clang 18 (NDK) with MSVC 14.44's STL, which asks for clang 19: the check is switched
    # off; -fuse-ld=link: the NDK has no lld-link.
    flags = ("/nologo /std:c++17 /O2 /EHsc -mavx2 -mfma -ffast-math -Wno-everything "
             "-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH -fuse-ld=link")
    lines = ["@echo off", f'call "{VCVARS}" >nul', f'cd /d "{BIN}"']
    for tool, app in (("cofdmtv_tx", "shredpix"), ("cofdmtv_rx", "assempix")):
        lines.append(f'"{NDK_CLANG}" {flags} /I "{LAB / app / "app/src/main/cpp"}" '
                     f'"{SRC / (tool + ".cpp")}" /Fe:{tool}.exe || exit /b 1')
    bat = BIN / "build.bat"
    bat.write_text("\r\n".join(lines) + "\r\n")
    subprocess.run(["cmd", "/c", str(bat)], check=True)


def check() -> bool:
    data = np.random.default_rng(1).integers(0, 256, PAYLOAD, dtype=np.uint8).tobytes()
    ok = True
    for mode in MODES:
        x = transmit(data, mode)
        good = receive(x, data, mode)
        ok &= good
        print(f"{mode:10s} {len(x) / FS:5.1f} s  carrier {carrier_hz(mode)} Hz  "
              f"{'ok' if good else 'FAILED'}")
    return ok


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "check"
    if cmd == "build":
        build()
    sys.exit(0 if check() else 1)
